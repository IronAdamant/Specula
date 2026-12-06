//! The skeleton and the outline of a built body as numbers: the first slice of the nerve's N1
//! and N2 (docs/design/NERVUS.md, "The skeleton and the outline as numbers", where every bound
//! below is derived and every symbol defined).
//!
//! - [`skeleton`] reads each bone of a [`Skeleton`]: its name and parent, its head and tail,
//!   its length and direction, each a [`Measured`] whose bound covers the number the recipe
//!   asked for (the body is built on that number rounded to `f32`).
//! - [`section`] cuts a mesh by the plane through a station of a bone, square to it, and reads
//!   the loop that holds the bone (or lies nearest it): its breadth toward the bone's side, its
//!   depths in front of and behind the bone and its tape (a girth as a tape measures it: the
//!   perimeter of its hull, not the length of its curve where that has a concavity), each within
//!   a bound derived from `δ_P`, how far the mesh's cut is from the surface's in that plane, which
//!   the caller states for the mesh it gives (NERVUS.md says how it is had for the calibrations'
//!   meshes and for the engine's mesher). Its area is not measured from a mesh: nothing a mesh
//!   gives proves the surface's section convex, and without that the area has no bound (a gear
//!   read 1.5 times outside the bound it had); it waits for the field's instrument.
//!
//! Only this file mints these readings; [`calibrated`] lists the instruments with their cases.
//! Deterministic (F2): basic operations and square roots in `f64`, `dmath` for powers and angles,
//! ordered maps only.

use super::cujus;
use crate::caro;
use crate::dmath;
use crate::math3;
use crate::mesh::MeshData;
use specula_core::numerus::{not_measured, up, Calibrated, Instrument, Measured, NotMeasured, Readings, Unit, U};
use specula_core::Json;
use std::collections::BTreeMap;

/// Most bones a skeleton is read with: a body's most parts, twins counted.
pub const MAX_BONES: usize = caro::MAX_PARTS;
/// Most stations a bone is read at: a bone's most sections.
pub const MAX_STATIONS: usize = caro::MAX_STATIONS;
/// Where a bone with no sections of its own is read: its head, quarters and tail.
pub const FRACTIONS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// Longest name of a bone, bytes.
pub const MAX_NAME: usize = 64;
/// Most triangles a mesh is cut with (as [`super::MAX_TRIANGLES`]).
pub const MAX_TRIANGLES: usize = super::MAX_TRIANGLES;

/// A coordinate of a bone's head or tail ([`skeleton`]).
static POINT: Instrument = Instrument::new(
    "skeleton.point",
    Unit::M,
    "a skeleton's coordinate as the body is built on it (f32)",
    "the f32 the body is built on; within half its step, h(x) = 2^(E(x) - 24), of the number asked for (the f64 the recipe's JSON parsed to, which the recipe rounds to f32)",
);

/// A bone's length ([`skeleton`]).
static LENGTH: Instrument = Instrument::new(
    "skeleton.length",
    Unit::M,
    "a bone's head and tail as the body is built on them (f32)",
    "the length in f64; within |h(head)| + |h(tail)| (the rounding to f32 of each end, as vectors) and 4 u of itself (the arithmetic) of the length asked for",
);

/// A component of a bone's direction ([`skeleton`]).
static DIRECTION: Instrument = Instrument::new(
    "skeleton.direction",
    Unit::Ratio,
    "a bone's head and tail as the body is built on them (f32)",
    "(tail - head) / length in f64; within 2 (|h(head)| + |h(tail)|) / (length (1 - 4u)) and 6 u of itself of the direction asked for",
);

/// A loop's breadth toward the bone's side ([`section`]).
static BREADTH: Instrument = Instrument::new(
    "outline.breadth",
    Unit::M,
    "a mesh's cut by the plane square to a bone at a station, and how far that cut is from the surface's (delta_P)",
    "the greatest less the least coordinate toward the side; within 2 d (d = delta_P + 2^-28 (R + |c|1)) and its rounding: two support functions, each within the Hausdorff distance",
);

/// A loop's depth in front of or behind the bone ([`section`]).
static DEPTH: Instrument = Instrument::new(
    "outline.depth",
    Unit::M,
    "a mesh's cut by the plane square to a bone at a station, and how far that cut is from the surface's (delta_P)",
    "the greatest coordinate toward the front, or the least toward the back, from the bone; within d and its rounding: one support function",
);

/// The tape round a loop ([`section`]): what a tape measure drawn tight round the section reads,
/// the perimeter of its convex hull, which is not the length of the section's own curve wherever
/// that curve has a concavity.
static TAPE: Instrument = Instrument::new(
    "outline.tape",
    Unit::M,
    "a mesh's cut by the plane square to a bone at a station, and how far that cut is from the surface's (delta_P)",
    "the perimeter of the loop's convex hull (the tape round it, not the curve's length); within 2 pi d and (n + 4) u of itself: the hulls of two sets within Hausdorff distance d have support functions within d, and the perimeter is their integral (Cauchy); no convexity assumed",
);

/// π rounded up: the `f64` next above it.
const PI_UP: f64 = 3.141_592_653_589_793_6;

// ── the skeleton ────────────────────────────────────────────────────────────────────────

/// One bone of a skeleton as a body is built on it: its name, its parent (a bone before it),
/// its head and tail in `f32` (as the body stores them), the direction its breadth is measured
/// toward, and its own sections' places along it (`t`, 0 its head, 1 its tail).
#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonBone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: [f32; 3],
    pub tail: [f32; 3],
    pub side: Option<[f32; 3]>,
    pub stations: Vec<f32>,
}

/// A body's bones, checked: at most [`MAX_BONES`], names unique and at most [`MAX_NAME`] bytes,
/// each parent before its child, every number finite, at most [`MAX_STATIONS`] stations a bone
/// within caro's `ALONG`, rising and distinct.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    bones: Vec<SkeletonBone>,
}

impl Skeleton {
    /// The bones, checked (see [`Skeleton`]).
    pub fn new(bones: Vec<SkeletonBone>) -> Result<Skeleton, NotMeasured> {
        if bones.is_empty() || bones.len() > MAX_BONES {
            return Err(NotMeasured::new(format!("{} bones: a skeleton has 1 to {MAX_BONES}", bones.len())));
        }
        for (i, b) in bones.iter().enumerate() {
            if b.name.is_empty() || b.name.len() > MAX_NAME || bones[..i].iter().any(|o| o.name == b.name) {
                return Err(NotMeasured::new(format!("bone {i}: a name of 1 to {MAX_NAME} bytes, unique, is needed")));
            }
            if b.parent.is_some_and(|p| p >= i) {
                return Err(NotMeasured::new(format!("'{}': its parent comes after it", b.name)));
            }
            let finite = b.head.iter().chain(&b.tail).chain(b.side.iter().flatten()).all(|x| x.is_finite());
            if !finite {
                return Err(NotMeasured::new(format!("'{}': a number that is not finite", b.name)));
            }
            if b.stations.len() > MAX_STATIONS || b.stations.iter().any(|t| !(t.is_finite() && *t >= caro::ALONG.0 && *t <= caro::ALONG.1)) {
                return Err(NotMeasured::new(format!("'{}': at most {MAX_STATIONS} stations, each from {} to {} along it", b.name, caro::ALONG.0, caro::ALONG.1)));
            }
            // As caro asks of a bone's sections: each station after the one before it, so no two
            // are one place (and no two readings one name).
            if b.stations.windows(2).any(|w| w[1] <= w[0]) {
                return Err(NotMeasured::new(format!("'{}': its stations must rise along it, no two the same", b.name)));
            }
        }
        Ok(Skeleton { bones })
    }

    /// The skeleton of a `body` shape as its recipe gives it (the JSON of `{"op": "body",
    /// "bones": [...]}`, as `homo::Homo::recipe` writes it), read as the recipe reads it: each
    /// number rounded to `f32`, a bone marked `mirror` followed by its `*_r` twin across X = 0
    /// (its side mirrored, its parent the parent's twin where there is one). Numbers must be
    /// plain numbers (an expression is not read here).
    pub fn of_body(shape: &Json) -> Result<Skeleton, NotMeasured> {
        let Some(items) = shape.get("bones").and_then(Json::as_array) else {
            return Err(NotMeasured::new("the shape has no list of bones"));
        };
        if items.len() > MAX_BONES {
            return Err(NotMeasured::new(format!("{} bones: at most {MAX_BONES}", items.len())));
        }
        let v3 = |b: &Json, field: &str| -> Result<Option<[f32; 3]>, NotMeasured> {
            match b.get(field) {
                None => Ok(None),
                Some(v) => {
                    let xs = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| NotMeasured::new(format!("'{field}' is not three numbers")))?;
                    let mut out = [0f32; 3];
                    for (k, x) in xs.iter().enumerate() {
                        out[k] = x.as_f64().ok_or_else(|| NotMeasured::new(format!("'{field}' holds what is not a plain number")))? as f32;
                    }
                    Ok(Some(out))
                }
            }
        };
        let mut bones: Vec<SkeletonBone> = Vec::new();
        for b in items {
            let name = b.get("name").and_then(Json::as_str).ok_or_else(|| NotMeasured::new("a bone with no name"))?.to_string();
            let head = v3(b, "head")?.ok_or_else(|| NotMeasured::new(format!("'{name}' has no head")))?;
            let tail = v3(b, "tail")?.unwrap_or(head);
            let side = v3(b, "side")?;
            let mut stations = Vec::new();
            if let Some(rows) = b.get("sections").and_then(Json::as_array) {
                for row in rows {
                    let t = row.as_array().and_then(|r| r.first()).and_then(Json::as_f64).ok_or_else(|| NotMeasured::new(format!("'{name}': a section with no place")))?;
                    stations.push(t as f32);
                }
            }
            let parent_name = b.get("parent").and_then(Json::as_str);
            let parent = match parent_name {
                None => None,
                Some(p) => Some(bones.iter().position(|o| o.name == p).ok_or_else(|| NotMeasured::new(format!("'{name}' names '{p}' as its parent, not a bone before it")))?),
            };
            let bone = SkeletonBone { name: name.clone(), parent, head, tail, side, stations };
            bones.push(bone.clone());
            if b.get("mirror").and_then(Json::as_bool) == Some(true) {
                let Some(stem) = name.strip_suffix("_l") else { return Err(NotMeasured::new(format!("'{name}' is mirrored and not named *_l"))) };
                let m = |v: [f32; 3]| [-v[0], v[1], v[2]];
                let side = Some(m(side.unwrap_or_else(|| default_side(head, tail))));
                // A twin hangs from its parent's twin when there is one (as the recipe hangs it).
                let parent = match parent_name {
                    None => None,
                    Some(p) => {
                        let twin = p.strip_suffix("_l").map(|s| format!("{s}_r"));
                        twin.and_then(|t| bones.iter().position(|o| o.name == t)).or(parent)
                    }
                };
                bones.push(SkeletonBone { name: format!("{stem}_r"), parent, head: m(head), tail: m(tail), side, stations: bone.stations.clone() });
            }
        }
        Skeleton::new(bones)
    }

    /// The bones.
    pub fn bones(&self) -> &[SkeletonBone] {
        &self.bones
    }

    /// Where the bone of that name is.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }
}

/// The side a bone's breadth is measured toward when it names none, as the recipe gives its
/// twin one: X, or Z for a bone that runs nearly along X.
fn default_side(head: [f32; 3], tail: [f32; 3]) -> [f32; 3] {
    let d = math3::sub(tail, head);
    let l = math3::length(d);
    if l > 0.0 && (d[0] / l).abs() > 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// Half the step of the `f32` `y`: how far any number that rounds to `y` is from it.
pub fn half_step(y: f32) -> f64 {
    let e = (y.to_bits() >> 23) & 0xff;
    if e == 0 {
        two_to(-150)
    } else {
        two_to(i64::from(e) - 127 - 24)
    }
}

/// 2^k, exactly (normal range).
fn two_to(k: i64) -> f64 {
    f64::from_bits(((k + 1023) as u64) << 52)
}

/// One bone of [`skeleton`]'s answer.
#[derive(Clone, Debug)]
pub struct BoneRead {
    pub name: String,
    pub parent: Option<String>,
    pub head: [Measured; 3],
    pub tail: [Measured; 3],
    pub length: Measured,
    pub direction: [Measured; 3],
}

/// The skeleton as numbers (N1's first part): each bone's head, tail, length and direction,
/// each within the rounding of the number asked for to `f32` and the arithmetic.
pub fn skeleton(s: &Skeleton) -> Vec<BoneRead> {
    s.bones
        .iter()
        .map(|b| {
            let from = format!("the skeleton's {}", b.name);
            let point = |x: f32| POINT.within(f64::from(x), half_step(x), from.clone());
            let ha = b.head.map(half_step);
            let hb = b.tail.map(half_step);
            let norm = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let moved = up(norm(ha) + norm(hb), 2);
            let d = [0, 1, 2].map(|k| f64::from(b.tail[k]) - f64::from(b.head[k]));
            let l = norm(d);
            let length = LENGTH.within(l, up(moved + 4.0 * U * l, 3), from.clone());
            let direction = [0, 1, 2].map(|k| {
                if l < f64::from(caro::LEAST_LENGTH) {
                    return not_measured(format!("'{}' is shorter than caro's least length {}: no direction (the body gives it none)", b.name, caro::LEAST_LENGTH));
                }
                let c = d[k] / l;
                DIRECTION.within(c, up(2.0 * moved / (l * (1.0 - 4.0 * U)) + 6.0 * U * c.abs(), 3), from.clone())
            });
            BoneRead { name: b.name.clone(), parent: b.parent.map(|p| s.bones[p].name.clone()), head: b.head.map(point), tail: b.tail.map(point), length, direction }
        })
        .collect()
}

/// [`skeleton`]'s answer as one list of readings: `NAME.head.x` … `NAME.length`,
/// `NAME.direction.z` (at most [`MAX_BONES`] × 10). Not measured when two bones share a name.
pub fn skeleton_readings(reads: &[BoneRead]) -> Result<Readings, NotMeasured> {
    let mut out = Readings::new();
    for b in reads {
        for (part, v) in [("head", &b.head), ("tail", &b.tail), ("direction", &b.direction)] {
            for (axis, m) in ["x", "y", "z"].iter().zip(v.iter()) {
                put(&mut out, format!("{}.{part}.{axis}", b.name), m)?;
            }
        }
        put(&mut out, format!("{}.length", b.name), &b.length)?;
    }
    Ok(out)
}

/// One reading into a list; a name already there is an error, never dropped.
fn put(out: &mut Readings, name: String, m: &Measured) -> Result<(), NotMeasured> {
    out.push(name, m.clone()).map_err(|d| NotMeasured::new(format!("two readings named '{}'", d.0)))
}

// ── the outline ─────────────────────────────────────────────────────────────────────────

/// A mesh made ready to be cut: its points once each (by place, so a mesh split at its seams is
/// one surface) in `f64`, and its triangles on them.
#[derive(Clone, Debug)]
pub struct Welded {
    positions: Vec<[f64; 3]>,
    tris: Vec<[u32; 3]>,
}

impl Welded {
    /// A mesh's triangles, welded: not measured when it has none, more than [`MAX_TRIANGLES`],
    /// an index past its points or a point that is not finite.
    pub fn new(m: &MeshData) -> Result<Welded, NotMeasured> {
        if !m.indices.len().is_multiple_of(3) {
            return Err(NotMeasured::new("the indices are not whole triangles"));
        }
        Welded::of_triangles(&m.positions, m.indices.as_chunks::<3>().0)
    }

    /// [`Welded::new`] from points and triangles.
    pub fn of_triangles(positions: &[[f32; 3]], tris: &[[u32; 3]]) -> Result<Welded, NotMeasured> {
        if tris.is_empty() || tris.len() > MAX_TRIANGLES {
            return Err(NotMeasured::new(format!("{} triangles: 1 to {MAX_TRIANGLES} are cut", tris.len())));
        }
        let key = |p: [f32; 3]| p.map(|x| if x == 0.0 { 0u32 } else { x.to_bits() });
        let mut id: BTreeMap<[u32; 3], u32> = BTreeMap::new();
        let mut out = Welded { positions: Vec::new(), tris: Vec::with_capacity(tris.len()) };
        let mut of: Vec<u32> = vec![u32::MAX; positions.len()];
        for t in tris {
            let mut w = [0u32; 3];
            for (k, &i) in t.iter().enumerate() {
                let Some(p) = positions.get(i as usize) else { return Err(NotMeasured::new(format!("an index {i} past the {} points", positions.len()))) };
                if !p.iter().all(|x| x.is_finite()) {
                    return Err(NotMeasured::new("a point is not finite"));
                }
                if of[i as usize] == u32::MAX {
                    let next = out.positions.len() as u32;
                    of[i as usize] = *id.entry(key(*p)).or_insert_with(|| {
                        out.positions.push(p.map(f64::from));
                        next
                    });
                }
                w[k] = of[i as usize];
            }
            out.tris.push(w);
        }
        Ok(out)
    }
}

/// How a station's loop was chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chosen {
    /// The loop winds round the bone's point (the least in area of those that do).
    Holds,
    /// No loop winds round it: the nearest, at this distance from the bone's point, metres.
    Nearest(f64),
}

/// One station read ([`section`]).
#[derive(Clone, Debug)]
pub struct Section {
    pub bone: String,
    /// Where along the bone (0 its head, 1 its tail).
    pub t: f64,
    /// How many loops the plane cut.
    pub loops: usize,
    pub chosen: Chosen,
    pub breadth: Measured,
    pub front: Measured,
    pub back: Measured,
    /// The tape round the loop: its hull's perimeter, a girth as a tape measure reads it; not the
    /// length of the section's curve, which is longer wherever the section has a concavity.
    pub tape: Measured,
    /// Not measured from a mesh, always, with the reason ([`AREA_NOT_MEASURED`]).
    pub area: Measured,
    /// With the field beside the mesh ([`section_beside`]): each part whose join with the bone
    /// (or a point not certainly either's, `uncertain`) shapes some of the loop's points, with
    /// the arc they lie on and how many there are (at most [`super::ambitus::MAX_SPANS`]). Where
    /// any is given the readings are the body's section, the join's fill included, and each
    /// reading's source says so: of the limb's own section they are upper bounds only. Empty for
    /// [`section`].
    pub joined: Vec<super::ambitus::Span>,
    /// Joined parts past [`super::ambitus::MAX_SPANS`], counted (their points are read as the
    /// others'; the readings' source says how many).
    pub joined_left: usize,
    /// With the field beside the mesh: readings of the body's field taken (each point's slope,
    /// six, and its certified distance, at most fourteen).
    pub field_evals: usize,
    /// With the field beside the mesh: readings of single parts' fields (the labels).
    pub part_evals: usize,
    /// With the field beside the mesh: the loop's points labelled at the caller's `δ_P` (an
    /// estimate) because no distance under it could be certified from the field; the rest were
    /// labelled at a certified distance.
    pub at_delta_p: usize,
}

/// Why a section's area is not read from a mesh (NERVUS.md, "Why the area is not read from a
/// mesh"): its bound needs the surface's section convex (or the loop known to wind round the
/// inner parallel set), and nothing a mesh gives proves either.
pub const AREA_NOT_MEASURED: &str = "the area needs the field: nothing a mesh gives proves the section convex, and without that the area has no bound";

/// The stations a bone is read at: its own sections' places, or [`FRACTIONS`].
pub fn stations(bone: &SkeletonBone) -> Vec<f64> {
    if bone.stations.is_empty() {
        FRACTIONS.to_vec()
    } else {
        bone.stations.iter().map(|&t| f64::from(t)).collect()
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// A bone's frame as caro takes it, in `f64`: its direction, toward its side, and across
/// (`e × side`, the front). `None` for a bone of no length.
pub fn frame(bone: &SkeletonBone) -> Option<[[f64; 3]; 3]> {
    let along = sub(bone.tail.map(f64::from), bone.head.map(f64::from));
    let length = norm(along);
    if length < f64::from(caro::LEAST_LENGTH) {
        return None;
    }
    let e = scale(along, 1.0 / length);
    let fallback = if e[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let pick = |side: [f64; 3]| {
        let s = sub(side, scale(e, dot(side, e)));
        let l = norm(s);
        (l > 1e-6 * norm(side).max(1e-30)).then(|| scale(s, 1.0 / l))
    };
    let s = bone.side.map(|v| v.map(f64::from)).and_then(pick).or_else(|| pick(fallback)).unwrap_or([1.0, 0.0, 0.0]);
    Some([e, s, cross(e, s)])
}

/// The seeded faults the calibration is shown to fail on (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The plane tilted 5 degrees about the front.
    tilt: bool,
    /// The largest loop read in place of the one that holds the bone.
    wrong_loop: bool,
    /// An edge's crossing taken at its midpoint (λ = 0.5) in place of where it meets the plane.
    mid: bool,
    /// The tape taken as the loop's own length in place of its hull's perimeter.
    loop_length: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { tilt: false, wrong_loop: false, mid: false, loop_length: false }) };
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

/// A point of the cut: where a crossing edge meets the plane, and the most `|p − c|₁` of the
/// edge's ends.
struct Node {
    at: [f64; 2],
    reach: f64,
}

/// The cut of a mesh by the plane through bone `bone`'s station `t`, square to it, read at the
/// loop that holds the bone's point (or lies nearest it), each reading within a bound from
/// `delta_plane` (`δ_P`: how far the mesh's cut is from the surface's in that plane, both ways,
/// as the caller knows it for its mesh: NERVUS.md). Not measured for a bone of no length, a
/// `δ_P` that is not a distance, or a plane that cuts nothing.
pub fn section(mesh: &Welded, s: &Skeleton, bone: usize, t: f64, delta_plane: f64) -> Result<Section, NotMeasured> {
    cut(mesh, None, s, bone, t, delta_plane)
}

/// [`section`] of a mesh built from `flesh`, with the body's field beside it: the loop read is
/// **not measured** where any of its points is certainly another part's surface by the one rule of
/// both outline instruments (`nervus::cujus`, each point within `δ_P` of the surface; NERVUS.md,
/// "Whose surface"), each reading saying `fused with` the parts by name, how many of the loop's
/// points are theirs and the arc; points joined with another part, or not certainly either's, are
/// reported in [`Section::joined`] and read (NERVUS.md, "Known fault: a station where the limb is
/// fused with its neighbour": mended so). The skeleton numbers its bones
/// as the flesh does (`Skeleton::of_body` of the shape the flesh was built from); a bone with no
/// flesh of its own is not measured.
pub fn section_beside(mesh: &Welded, flesh: &caro::Flesh, s: &Skeleton, bone: usize, t: f64, delta_plane: f64) -> Result<Section, NotMeasured> {
    cut(mesh, Some(flesh), s, bone, t, delta_plane)
}

fn cut(mesh: &Welded, flesh: Option<&caro::Flesh>, s: &Skeleton, bone: usize, t: f64, delta_plane: f64) -> Result<Section, NotMeasured> {
    let b = s.bones.get(bone).ok_or_else(|| NotMeasured::new(format!("no bone {bone}")))?;
    if !(delta_plane.is_finite() && delta_plane >= 0.0) {
        return Err(NotMeasured::new(format!("delta_P {delta_plane} is not a distance")));
    }
    if !(t.is_finite() && t >= f64::from(caro::ALONG.0) && t <= f64::from(caro::ALONG.1)) {
        return Err(NotMeasured::new(format!("station {t} is not along the bone")));
    }
    let [mut e, s_axis, mut w] = frame(b).ok_or_else(|| NotMeasured::new(format!("'{}' has no length: no plane is square to it", b.name)))?;
    if faults().tilt {
        // (A seeded fault: the plane turned 5 degrees about the front.)
        let (sn, cs) = dmath::sin_cos_f64(5.0 * dmath::PI / 180.0);
        e = [0, 1, 2].map(|k| cs * e[k] + sn * s_axis[k]);
        w = cross(e, s_axis);
    }
    let head = b.head.map(f64::from);
    let along = sub(b.tail.map(f64::from), head);
    let c = [0, 1, 2].map(|k| head[k] + t * along[k]);
    // Each point's height over the plane and its place in it.
    let local: Vec<(f64, [f64; 2], f64)> = mesh
        .positions
        .iter()
        .map(|p| {
            let d = sub(*p, c);
            (dot(d, e), [dot(d, s_axis), dot(d, w)], d[0].abs() + d[1].abs() + d[2].abs())
        })
        .collect();
    let mut node_of: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut segments: Vec<(usize, usize)> = Vec::new();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut node = |i: u32, j: u32, nodes: &mut Vec<Node>, parent: &mut Vec<usize>| -> usize {
        let (lo, hi) = (i.min(j), i.max(j));
        *node_of.entry((lo, hi)).or_insert_with(|| {
            let (za, pa, ra) = local[lo as usize];
            let (zb, pb, rb) = local[hi as usize];
            // (`mid`: a seeded fault, the crossing at the edge's midpoint.)
            let lambda = if faults().mid { 0.5 } else { za / (za - zb) };
            nodes.push(Node { at: [pa[0] + lambda * (pb[0] - pa[0]), pa[1] + lambda * (pb[1] - pa[1])], reach: ra.max(rb) });
            parent.push(parent.len());
            nodes.len() - 1
        })
    };
    for tri in &mesh.tris {
        let above = tri.map(|i| local[i as usize].0 >= 0.0);
        let count = above.iter().filter(|&&a| a).count();
        if count == 0 || count == 3 {
            continue;
        }
        let k = (0..3).find(|&k| above[k] != above[(k + 1) % 3] && above[k] != above[(k + 2) % 3]).unwrap_or(0);
        let p = node(tri[k], tri[(k + 1) % 3], &mut nodes, &mut parent);
        let q = node(tri[(k + 2) % 3], tri[k], &mut nodes, &mut parent);
        if p == q {
            continue;
        }
        // The solid's section lies to the left of every segment seen from +e.
        segments.push(if above[k] { (p, q) } else { (q, p) });
        let (rp, rq) = (root(&mut parent, p), root(&mut parent, q));
        parent[rp] = rq;
    }
    if segments.is_empty() {
        return Err(NotMeasured::new(format!("the plane at '{}' {t} cuts nothing of the mesh", b.name)));
    }
    // Each loop: its winding round the bone's point, twice its area (to choose among the loops
    // that wind round it), how near it comes to the bone's point.
    struct Loop {
        winding: i64,
        area2: f64,
        near: f64,
    }
    let mut loops: BTreeMap<usize, Loop> = BTreeMap::new();
    for &(p, q) in &segments {
        let r = root(&mut parent, p);
        let (a, bb) = (nodes[p].at, nodes[q].at);
        let l = loops.entry(r).or_insert(Loop { winding: 0, area2: 0.0, near: f64::INFINITY });
        let x = cross2(a, bb);
        l.area2 += x;
        if a[1] <= 0.0 {
            if bb[1] > 0.0 && x > 0.0 {
                l.winding += 1;
            }
        } else if bb[1] <= 0.0 && x < 0.0 {
            l.winding -= 1;
        }
        let d = [bb[0] - a[0], bb[1] - a[1]];
        let dd = d[0] * d[0] + d[1] * d[1];
        let f = if dd > 0.0 { (-(a[0] * d[0] + a[1] * d[1]) / dd).clamp(0.0, 1.0) } else { 0.0 };
        let n = [a[0] + f * d[0], a[1] + f * d[1]];
        l.near = l.near.min((n[0] * n[0] + n[1] * n[1]).sqrt());
    }
    let holding = loops.iter().filter(|(_, l)| l.winding != 0).min_by(|x, y| x.1.area2.abs().total_cmp(&y.1.area2.abs()).then(x.0.cmp(y.0)));
    let nearest = || loops.iter().min_by(|x, y| x.1.near.total_cmp(&y.1.near).then(x.0.cmp(y.0)));
    let (mut id, mut chosen) = match holding {
        Some((r, _)) => (*r, Chosen::Holds),
        None => {
            let (r, l) = nearest().ok_or_else(|| NotMeasured::new("no loop"))?;
            (*r, Chosen::Nearest(l.near))
        }
    };
    if faults().wrong_loop {
        // (A seeded fault: the largest loop read.)
        if let Some((r, _)) = loops.iter().max_by(|x, y| x.1.area2.abs().total_cmp(&y.1.area2.abs())) {
            id = *r;
            chosen = Chosen::Holds;
        }
    }
    // The loop guard: the loop read must be one closed cycle, every node with exactly one
    // segment in and one out. A turned face (a node with two out), a missing one (one in, none
    // out) or a seam that does not meet breaks that, and then nothing about the loop is bounded.
    let mut degree: BTreeMap<usize, (u32, u32)> = BTreeMap::new();
    for i in 0..nodes.len() {
        if root(&mut parent, i) == id {
            degree.insert(i, (0, 0));
        }
    }
    for &(p, q) in &segments {
        if root(&mut parent, p) == id {
            degree.entry(p).or_default().1 += 1;
            degree.entry(q).or_default().0 += 1;
        }
    }
    if let Some((_, (din, dout))) = degree.iter().find(|(_, d)| **d != (1, 1)) {
        return Err(NotMeasured::new(format!(
            "the loop at '{}' {t} is not one closed cycle: a point of it has {din} segments in and {dout} out (a face turned, missing or not joined), so nothing about it is bounded",
            b.name
        )));
    }
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut reach = 0.0f64;
    for (i, n) in nodes.iter().enumerate() {
        if root(&mut parent, i) == id {
            points.push(n.at);
            reach = reach.max(n.reach);
        }
    }
    let eta = two_to(-28) * (reach + c[0].abs() + c[1].abs() + c[2].abs());
    let d = up(delta_plane + eta, 1);
    // With the flesh beside the mesh: whose surface each point of the loop is, by the one rule
    // of both outline instruments (NERVUS.md, "Whose surface"); each point is within `d` of the
    // surface's cut (and its rounding to `f32`).
    let mut joined = Vec::new();
    let (mut joined_left, mut field_evals, mut part_evals, mut at_delta_p) = (0usize, 0usize, 0usize, 0usize);
    let fused = match flesh {
        None => None,
        Some(flesh) => {
            let mut rule = cujus::Rule::of(flesh, bone).ok_or_else(|| NotMeasured::new(format!("'{}' has no flesh of its own to read", b.name)))?;
            let mut near = Vec::new();
            let mut theirs: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
            let mut shared: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
            for p in &points {
                let xd = [0, 1, 2].map(|k| c[k] + p[0] * s_axis[k] + p[1] * w[k]);
                let x = xd.map(|v| v as f32);
                // How far the surface is: certified from the field where it can be (across the
                // point along the field's slope in the plane, else along the ray from the bone's
                // point: `cujus::within`), else the caller's `δ_P`.
                let radial = norm(sub(xd, c));
                let mut dir = if radial > 0.0 { scale(sub(xd, c), 1.0 / radial) } else { s_axis };
                field_evals += 6;
                if let Some(n) = flesh.normal_at(xd, &mut near) {
                    let n = n.map(f64::from);
                    let flat = sub(n, scale(e, dot(n, e)));
                    if norm(flat) > 0.5 {
                        dir = scale(flat, 1.0 / norm(flat));
                    }
                }
                let delta = match cujus::within(flesh, xd, dir, d, &mut field_evals).map_err(NotMeasured::new)? {
                    cujus::Near::Certified(m) => m,
                    cujus::Near::Cap(m) => {
                        at_delta_p += 1;
                        m
                    }
                };
                let l = rule.label(x, delta + cujus::rounding(xd));
                let angle = dmath::atan2_f64(p[1], p[0]);
                match l.whose {
                    cujus::Whose::Another => theirs.entry(l.part).or_default().push(angle),
                    cujus::Whose::Joined => shared.entry(l.part).or_default().push(angle),
                    cujus::Whose::Own => {}
                }
            }
            part_evals = rule.evals;
            joined_left = shared.len().saturating_sub(super::ambitus::MAX_SPANS);
            for (&j, angles) in shared.iter().take(super::ambitus::MAX_SPANS) {
                let (from, to) = arc(angles);
                let part = if j == rule.bone_part() { "uncertain".to_owned() } else { super::ambitus::part_name(flesh, s, j) };
                joined.push(super::ambitus::Span { part, met: super::ambitus::Met::Joined, from, to, rays: angles.len() });
            }
            (!theirs.is_empty()).then(|| {
                let list: Vec<String> = theirs
                    .iter()
                    .map(|(&j, a)| {
                        let (from, to) = arc(a);
                        format!("'{}' ({} points, from {from:.4} to {to:.4} rad)", super::ambitus::part_name(flesh, s, j), a.len())
                    })
                    .collect();
                format!("fused with another part at '{}' {t}: of the loop's {} points, certainly another's surface: {}; not '{}''s own", b.name, points.len(), list.join(", "), b.name)
            })
        }
    };
    let from = format!("a mesh cut at '{}' {t}{}", b.name, super::ambitus::joined_note(&joined, joined_left, "points"));
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let breadth_v = hi[0] - lo[0];
    let breadth = BREADTH.within(breadth_v, up(2.0 * d + 2.0 * U * breadth_v, 2), from.clone());
    let front = DEPTH.within(hi[1], up(d + 2.0 * U * hi[1].abs(), 2), from.clone());
    let back = DEPTH.within(-lo[1], up(d + 2.0 * U * lo[1].abs(), 2), from.clone());
    let hull = hull(&points);
    let area = not_measured(format!("{AREA_NOT_MEASURED} (at '{}' {t})", b.name));
    let tape = if hull.len() < 3 {
        not_measured(format!("the loop at '{}' {t} is a line", b.name))
    } else {
        let n = hull.len();
        let g: f64 = (0..n)
            .map(|i| {
                let (a, bb) = (hull[i], hull[(i + 1) % n]);
                ((bb[0] - a[0]) * (bb[0] - a[0]) + (bb[1] - a[1]) * (bb[1] - a[1])).sqrt()
            })
            .sum();
        let value = if faults().loop_length {
            // (A seeded fault: the loop's own length.)
            segments
                .iter()
                .filter(|(p, _)| root(&mut parent, *p) == id)
                .map(|&(p, q)| {
                    let (a, bb) = (nodes[p].at, nodes[q].at);
                    ((bb[0] - a[0]) * (bb[0] - a[0]) + (bb[1] - a[1]) * (bb[1] - a[1])).sqrt()
                })
                .sum()
        } else {
            g
        };
        TAPE.within(value, up(2.0 * PI_UP * d + (n as f64 + 4.0) * U * g, 3), from.clone())
    };
    // A loop fused with another part is not this bone's section: nothing of it is read.
    let (breadth, front, back, tape) = match fused {
        Some(why) => (not_measured(why.clone()), not_measured(why.clone()), not_measured(why.clone()), not_measured(why)),
        None => (breadth, front, back, tape),
    };
    Ok(Section { bone: b.name.clone(), t, loops: loops.len(), chosen, breadth, front, back, tape, area, joined, joined_left, field_evals, part_evals, at_delta_p })
}

/// The arc a part's points lie on, as the angles about the bone's point (radians, from the side
/// toward the front): from the end of the widest gap between them round to its start.
fn arc(angles: &[f64]) -> (f64, f64) {
    let mut a = angles.to_vec();
    a.sort_by(f64::total_cmp);
    let n = a.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let mut widest = (a[0] + 2.0 * dmath::PI - a[n - 1], n - 1);
    for i in 0..n - 1 {
        if a[i + 1] - a[i] > widest.0 {
            widest = (a[i + 1] - a[i], i);
        }
    }
    let (from, to) = (a[(widest.1 + 1) % n], a[widest.1]);
    (from, to)
}

/// The convex hull of points, counter-clockwise (Andrew's chain), with no point on an edge.
pub(super) fn hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut at = points.to_vec();
    at.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    at.dedup();
    if at.len() < 3 {
        return at;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut out: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        let order: Vec<[f64; 2]> = if pass == 0 { at.clone() } else { at.iter().rev().copied().collect() };
        for p in order {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

/// Every station of the named bones (all bones when `bones` is empty): N2's first part. `delta`
/// gives `δ_P` for a bone and a station. At most [`MAX_BONES`] × [`MAX_STATIONS`] sections.
pub fn outline(mesh: &Welded, s: &Skeleton, bones: &[&str], delta: &dyn Fn(&SkeletonBone, f64) -> f64) -> Result<Vec<Section>, NotMeasured> {
    let mut out = Vec::new();
    for (i, b) in s.bones.iter().enumerate() {
        if (!bones.is_empty() && !bones.contains(&b.name.as_str())) || frame(b).is_none() {
            continue;
        }
        for t in stations(b) {
            match section(mesh, s, i, t, delta(b, t)) {
                Ok(sec) => out.push(sec),
                Err(why) => {
                    let m: Measured = Err(why);
                    out.push(Section { bone: b.name.clone(), t, loops: 0, chosen: Chosen::Nearest(f64::INFINITY), breadth: m.clone(), front: m.clone(), back: m.clone(), tape: m.clone(), area: m, joined: Vec::new(), joined_left: 0, field_evals: 0, part_evals: 0, at_delta_p: 0 });
                }
            }
        }
    }
    if out.is_empty() {
        return Err(NotMeasured::new("no bone of the skeleton was named and has a length"));
    }
    Ok(out)
}

/// [`outline`]'s answer as one list of readings: `BONE@T.breadth`, `.front`, `.back`, `.tape`,
/// `.area`. Not measured when two sections are of one bone at one station.
pub fn outline_readings(sections: &[Section]) -> Result<Readings, NotMeasured> {
    let mut out = Readings::new();
    for sec in sections {
        for (what, m) in [("breadth", &sec.breadth), ("front", &sec.front), ("back", &sec.back), ("tape", &sec.tape), ("area", &sec.area)] {
            put(&mut out, format!("{}@{}.{what}", sec.bone, sec.t), m)?;
        }
    }
    Ok(out)
}

/// The instruments of this file with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 6] = [
        Calibrated::new(&POINT, cases::point),
        Calibrated::new(&LENGTH, cases::length),
        Calibrated::new(&DIRECTION, cases::direction),
        Calibrated::new(&BREADTH, cases::breadth),
        Calibrated::new(&DEPTH, cases::depth),
        Calibrated::new(&TAPE, cases::tape),
    ];
    &LIST
}

mod cases;

#[cfg(test)]
mod tests {
    use super::*;

    /// How many stations the outline's calibration reads.
    const STATIONS: usize = 20;

    fn run_all() -> Vec<String> {
        let mut failures = Vec::new();
        for entry in calibrated() {
            failures.extend(entry.run().failures);
        }
        failures
    }

    /// Every instrument here holds its calibration (the gate runs the same list).
    #[test]
    fn every_outline_and_skeleton_instrument_holds_its_calibration() {
        let failures = run_all();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The seeded faults fail the calibration: the plane tilted 5 degrees, the largest loop read
    /// in place of the one that holds the bone, an edge's crossing taken at its midpoint, and the
    /// tape taken as the loop's own length (which only the zigzag catches: every other loop of the
    /// calibration is near its hull).
    #[test]
    fn every_seeded_fault_fails_the_calibration() {
        let none = Faults::default();
        // Each fault, and a case that must catch it (the one built for it, or the one review 2
        // found catches it).
        for (name, f, caught_by) in [
            ("tilt", Faults { tilt: true, ..none }, "capsule"),
            ("wrong loop", Faults { wrong_loop: true, ..none }, "bent limbs"),
            ("crossing at the midpoint", Faults { mid: true, ..none }, "capsule r 0.1, in its cap"),
            ("tape as the loop's length", Faults { loop_length: true, ..none }, "zigzag"),
        ] {
            FAULTS.with(|c| c.set(f));
            let failures = run_all();
            FAULTS.with(|c| c.set(Faults::default()));
            assert!(failures.iter().any(|f| f.starts_with("outline.") && f.contains(caught_by)), "{name}: no case of '{caught_by}' failed: {failures:?}");
        }
    }

    /// No station of the outline's calibration is dropped unseen (a mesh that failed to build
    /// returns before its stations): six of the capsule, six of the bent limbs, three of the
    /// shaped section, three of the mesher's capsule, the peanut and the zigzag, each read.
    #[test]
    fn every_outline_station_is_built_and_read() {
        let report = cases::report();
        assert_eq!(report.lines().count(), STATIONS, "{report}");
        let unread = cases::unread();
        assert!(unread.is_empty(), "{}", unread.join("\n"));
        for entry in calibrated().iter().filter(|e| e.name().starts_with("outline.")) {
            let per = if entry.name() == "outline.depth" { 2 * STATIONS } else { STATIONS };
            assert_eq!(entry.cases().len(), per, "{}", entry.name());
        }
    }

    /// A loop that is not one closed cycle (a node with other than one segment in and one out)
    /// is not measured: a cylinder with one face of its side turned or removed, on the ray the
    /// winding is counted along or across from it (review 2: unguarded, the area read 6.5 and 3.2
    /// times outside its bound and the turned loop was taken as holding the bone).
    #[test]
    fn a_loop_with_a_turned_or_missing_face_is_not_measured() {
        let (s, delta, meshes) = cases::damaged_cylinders();
        assert_eq!(meshes.len(), 5);
        for (name, mesh) in meshes {
            let w = Welded::new(&mesh).unwrap();
            let read = section(&w, &s, 0, 0.5, delta);
            if name == "intact" {
                let sec = read.unwrap_or_else(|e| panic!("intact: {}", e.why()));
                assert!(sec.tape.is_ok() && sec.breadth.is_ok(), "intact: {sec:?}");
            } else {
                let why = read.err().unwrap_or_else(|| panic!("{name}: read, where it must not be measured"));
                assert!(why.why().contains("not one closed cycle"), "{name}: {}", why.why());
            }
        }
    }

    /// Stations that do not rise are refused, and a name met twice in a list of readings is an
    /// error, never dropped.
    #[test]
    fn stations_rise_and_no_reading_is_dropped() {
        let bone = |stations: Vec<f32>| SkeletonBone { name: "b".into(), parent: None, head: [0.0; 3], tail: [0.0, 1.0, 0.0], side: None, stations };
        assert!(Skeleton::new(vec![bone(vec![0.2, 0.5])]).is_ok());
        for bad in [vec![0.5, 0.5], vec![0.5, 0.2]] {
            let why = Skeleton::new(vec![bone(bad.clone())]).err().unwrap_or_else(|| panic!("{bad:?} accepted"));
            assert!(why.why().contains("must rise"), "{}", why.why());
        }
        let s = Skeleton::new(vec![bone(vec![0.5])]).unwrap();
        let reads = skeleton(&s);
        assert_eq!(skeleton_readings(&reads).unwrap().len(), 10);
        let twice = [reads.clone(), reads].concat();
        let why = skeleton_readings(&twice).expect_err("a bone read twice");
        assert!(why.why().contains("two readings named"), "{}", why.why());
        let (sk, delta, meshes) = cases::damaged_cylinders();
        let w = Welded::new(&meshes[0].1).unwrap();
        let sec = section(&w, &sk, 0, 0.5, delta).unwrap();
        assert_eq!(outline_readings(std::slice::from_ref(&sec)).unwrap().len(), 5);
        assert!(outline_readings(&[sec.clone(), sec]).is_err());
    }

    #[test]
    fn half_steps() {
        assert_eq!(half_step(1.0), two_to(-24));
        assert_eq!(half_step(0.0), two_to(-150));
        assert_eq!(half_step(-3.0), two_to(-23));
        for x in [0.1f64, 1.0 / 3.0, 1234.5678, -0.000_123] {
            let y = x as f32;
            assert!((f64::from(y) - x).abs() <= half_step(y));
        }
    }
}
