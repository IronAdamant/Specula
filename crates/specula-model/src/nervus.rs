//! The nerve's measures of a mesh, with their instruments and calibration cases
//! (docs/design/NERVUS.md, "The number record" and "The calibration set").
//!
//! A mesh's [`volume`], [`area`] and [`extent`] are read from its positions and triangles alone,
//! as [`Reading`]s whose bounds are the rounding of the arithmetic, derived for each mesh from its
//! own terms (never a constant). They say what the mesh is: how far the mesh is from the form it
//! stands for (a faceted sphere from the sphere) is the input's, and a calibration case states it
//! as its allowance, derived for that case.
//!
//! The instruments are private statics: only this module mints their readings. [`calibrated`]
//! lists them with their cases; `crates/specula/tests/calibratio.rs` runs every crate's list (and
//! this crate's own tests run this one): every case must hold, and each instrument must have a
//! case that stresses its bound (the jagged meshes, whose truths are computed in integers and
//! double-double, apart from the instrument).
//!
//! The measures read the mesh where it lies, one triangle at a time: nothing is collected but
//! what [`volume`]'s test of closure needs (a map of the points and of the edges).

use crate::mesh::MeshData;
use specula_core::numerus::{not_measured, up, Calibrated, Case, Dd, Instrument, Measured, NotMeasured, Unit, U};

/// The skeleton and the outline of a built body as numbers (N1 and N2's first slice).
pub mod sectio;
/// The outline of a caro body read from its field, with no mesh (N2's second instrument).
pub mod ambitus;
/// Whose surface a point near a built body is: one rule for both outline instruments.
pub mod cujus;
/// Named nodes placed on a body's true surface from its field (the tie's first item; no mesh).
pub mod vinculum;
/// A plan's data (symmetry, digit chains, features, orders) and the feature nodes it emits.
pub mod planum;
/// JSON codec for `planum::Plan` and species-agnostic data-driven body generator (Rows 11 & 12).
pub mod planum_data;
/// The head-height gauge on the asked points of a person's nodes (FABRICA section 11, build item (i)).
pub mod caput;
/// The nearest point on a mesh, the first hit of a ray, the winding number (NERVUS.md 8a.1).
pub mod proximus;
/// The cover of a field's surface by cubes, and the sampler: the converse bound `D′` (NERVUS.md 8a.3).
pub mod tegmen;
/// Unified pure-CPU proportion, landmark node, and skeleton-alignment inspection (ANATOMY_HAIR_EXPRESSIONS.md §2.2).
pub mod inspect;
/// Pure-CPU numeric anomaly detectors for `sight_nodes` (REALISM_SIGHT_HANDLES.md §4.3).
pub mod anomalies;
use std::collections::BTreeMap;

/// A mesh of more triangles than this is not measured (the answer says so).
pub const MAX_TRIANGLES: usize = 4_000_000;

/// The volume a closed mesh encloses ([`volume`]).
static VOLUME: Instrument = Instrument::new(
    "mesh.volume",
    Unit::M3,
    "a closed mesh's positions and triangles",
    "the divergence theorem in f64 about one corner; the bound is the rounding of each triangle's determinant (9 u of the sum of its six products' sizes) and of the sum (n+1 u of the sum of the determinants' sizes), over 6, widened by 2(n+16) u for computing it",
);

/// The area of a mesh's triangles ([`area`]).
static AREA: Instrument = Instrument::new(
    "mesh.area",
    Unit::M2,
    "a mesh's positions and triangles",
    "each triangle half its cross product's length in f64; the bound is the rounding of each cross product (8 u of the length of its terms' sizes, halved) and of the sum (n+1 u of the area), doubled",
);

/// The size of a mesh along an axis ([`extent`]).
static EXTENT: Instrument = Instrument::new(
    "mesh.extent",
    Unit::M,
    "the positions a mesh's triangles use",
    "the greatest coordinate less the least, both exact in f64; the difference's rounding is found exactly (TwoSum): exact when there is none",
);

/// Whether the mesh can be read: whole triangles, at least one and at most [`MAX_TRIANGLES`],
/// every index a position, every corner a finite point. Nothing is collected.
fn readable(m: &MeshData) -> Result<usize, NotMeasured> {
    if !m.indices.len().is_multiple_of(3) {
        return Err(NotMeasured::new(format!("{} indices are not whole triangles", m.indices.len())));
    }
    let n = m.indices.len() / 3;
    if n == 0 {
        return Err(NotMeasured::new("the mesh has no triangles"));
    }
    if n > MAX_TRIANGLES {
        return Err(NotMeasured::new(format!("{n} triangles: more than the {MAX_TRIANGLES} measured")));
    }
    for &i in &m.indices {
        let Some(p) = m.positions.get(i as usize) else {
            return Err(NotMeasured::new(format!("an index {i} past the {} positions", m.positions.len())));
        };
        if p.iter().any(|x| !x.is_finite()) {
            return Err(NotMeasured::new("a corner is not a finite point"));
        }
    }
    Ok(n)
}

/// The triangles' corners in f64 (exact from f32), one at a time, of a [`readable`] mesh.
fn triangles(m: &MeshData) -> impl Iterator<Item = [[f64; 3]; 3]> + '_ {
    m.indices.as_chunks::<3>().0.iter().map(|t| t.map(|i| m.positions[i as usize].map(f64::from)))
}

/// Whether every edge is met as often one way as the other, matched by place (so a mesh split at
/// its seams for normals or texture is still closed): what makes the divergence sum the volume.
fn closed(m: &MeshData) -> Result<(), NotMeasured> {
    let key = |p: [f32; 3]| p.map(|x| if x == 0.0 { 0u32 } else { x.to_bits() });
    let mut id: BTreeMap<[u32; 3], u32> = BTreeMap::new();
    let mut edges: BTreeMap<(u32, u32), i64> = BTreeMap::new();
    for t in m.indices.as_chunks::<3>().0 {
        let mut v = [0u32; 3];
        for (k, &i) in t.iter().enumerate() {
            let next = id.len() as u32;
            v[k] = *id.entry(key(m.positions[i as usize])).or_insert(next);
        }
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if a == b {
                continue;
            }
            // Count a → b as +1 on the pair (min, max) one way, −1 the other.
            let e = edges.entry((a.min(b), a.max(b))).or_insert(0);
            *e += if a < b { 1 } else { -1 };
        }
    }
    let open = edges.values().filter(|&&c| c != 0).count();
    if open > 0 {
        return Err(NotMeasured::new(format!("the mesh is not closed: {open} edges are not met as often one way as the other")));
    }
    Ok(())
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The volume a closed mesh encloses, cubic metres: positive when its triangles are wound
/// counter-clockwise seen from outside, negative when inward. Not measured for an open mesh, and
/// not for a closed one whose volume is zero within its bound: its faces cancel (a two-sided
/// sheet, or a solid collapsed flat, as f32 collapses a small box far from the origin), and "0"
/// would read as a measured solid of no size.
pub fn volume(m: &MeshData) -> Measured {
    let n = readable(m)?;
    closed(m)?;
    let o = m.positions[m.indices[0] as usize].map(f64::from);
    let (mut v6, mut sum_t, mut sum_perm) = (0.0f64, 0.0f64, 0.0f64);
    for t in triangles(m) {
        let (a, b, c) = (sub(t[0], o), sub(t[1], o), sub(t[2], o));
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        let (x, y, z) = (a.map(f64::abs), b.map(f64::abs), c.map(f64::abs));
        let perm = x[0] * (y[1] * z[2] + y[2] * z[1]) + x[1] * (y[2] * z[0] + y[0] * z[2]) + x[2] * (y[0] * z[1] + y[1] * z[0]);
        v6 += det;
        sum_t += det.abs();
        sum_perm += perm;
    }
    let n = n as f64;
    let v = v6 / 6.0;
    // Each determinant: its inputs' three differences (u each, relative to each factor) and its
    // own five roundings: 8 u of the sum of its products' sizes, 9 with room. The sum: (n − 1) u
    // of the sum of the sizes of what is summed. Over 6, one rounding. Computing all this rounds
    // too: every term is positive, so the sums of sizes are under the truth by at most (n + 6) u
    // of themselves and the few operations after them by a u each; the bound is widened by
    // 2(n + 16) u of itself and four steps for that. (It was doubled before: a bound twice its
    // derivation, which no calibration case could tell from a bound half too small.)
    let e = up(((9.0 * U * sum_perm + (n + 1.0) * U * sum_t) / 6.0 + U * v.abs()) * (1.0 + 2.0 * (n + 16.0) * U), 4);
    if v.abs() <= e {
        return not_measured(format!("the closed mesh encloses no volume within its bound (±{e:e} m3): its faces cancel, as a two-sided sheet's do or a solid's collapsed flat"));
    }
    VOLUME.within(v, e, "a mesh")
}

/// The area of a mesh's triangles, square metres.
pub fn area(m: &MeshData) -> Measured {
    let n = readable(m)?;
    let (mut total, mut sum_p) = (0.0f64, 0.0f64);
    for t in triangles(m) {
        let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let p = [(u[1] * v[2]).abs() + (u[2] * v[1]).abs(), (u[2] * v[0]).abs() + (u[0] * v[2]).abs(), (u[0] * v[1]).abs() + (u[1] * v[0]).abs()];
        total += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        sum_p += (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    }
    let n = n as f64;
    // Each cross product's components: two input differences, a product, a difference: 4 u of
    // their terms' sizes; its length: 4 u more. Halved. The sum: (n − 1) u of the area. Doubled
    // for the rounding of computing the bound.
    let e = 2.0 * (8.0 * U * sum_p / 2.0 + (n + 1.0) * U * total);
    AREA.within(total, up(e, 4), "a mesh")
}

/// The mesh's size along x, y and z, metres: of the positions its triangles use.
pub fn extent(m: &MeshData) -> [Measured; 3] {
    if let Err(why) = readable(m) {
        return [Err(why.clone()), Err(why.clone()), Err(why)];
    }
    [0, 1, 2].map(|axis| {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &i in &m.indices {
            let x = f64::from(m.positions[i as usize][axis]);
            lo = lo.min(x);
            hi = hi.max(x);
        }
        let (d, err) = specula_core::numerus::two_sum(hi, -lo);
        EXTENT.within(d, err.abs(), "a mesh")
    })
}

/// The instruments of this module with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 3] = [Calibrated::new(&VOLUME, volume_cases), Calibrated::new(&AREA, area_cases), Calibrated::new(&EXTENT, extent_cases)];
    &LIST
}

// ── calibration inputs ───────────────────────────────────────────────────────────────────

/// A box `[0, size]` of `n × n` squares a face, each cut into two triangles wound outward, its
/// points rounded to f32; with `dent`, the middle point of the top face (`n` even) moved down by
/// that much (as rounded in f32). Returns the mesh and the dent's depth as built.
pub fn grid_box(n: u32, size: [f64; 3], dent: Option<f64>) -> (MeshData, f64) {
    grid_box_at(n, [0.0; 3], size, dent)
}

/// [`grid_box`] with its least corner at `at`: far from the origin its points round coarsely to
/// f32, and the box as built is the box between its rounded corners ([`sides`]).
pub fn grid_box_at(n: u32, at: [f64; 3], size: [f64; 3], dent: Option<f64>) -> (MeshData, f64) {
    let [sx, sy, sz] = size;
    // (origin, first axis, second axis): first × second points outward.
    let faces: [([f64; 3], [f64; 3], [f64; 3]); 6] = [
        ([sx, 0.0, 0.0], [0.0, sy, 0.0], [0.0, 0.0, sz]),
        ([0.0, 0.0, 0.0], [0.0, 0.0, sz], [0.0, sy, 0.0]),
        ([0.0, sy, 0.0], [0.0, 0.0, sz], [sx, 0.0, 0.0]),
        ([0.0, 0.0, 0.0], [sx, 0.0, 0.0], [0.0, 0.0, sz]),
        ([0.0, 0.0, sz], [sx, 0.0, 0.0], [0.0, sy, 0.0]),
        ([0.0, 0.0, 0.0], [0.0, sy, 0.0], [sx, 0.0, 0.0]),
    ];
    let mut m = MeshData::default();
    let mut depth = 0.0;
    for (f, (o, a, b)) in faces.iter().enumerate() {
        let base = m.positions.len() as u32;
        for i in 0..=n {
            for j in 0..=n {
                let (s, t) = (f64::from(i) / f64::from(n), f64::from(j) / f64::from(n));
                let mut p = [0usize, 1, 2].map(|k| (at[k] + o[k] + a[k] * s + b[k] * t) as f32);
                if let (Some(d), 2, true) = (dent, f, i == n / 2 && j == n / 2) {
                    p[1] = (at[1] + sy - d) as f32;
                    depth = f64::from((at[1] + sy) as f32) - f64::from(p[1]);
                }
                m.positions.push(p);
            }
        }
        let at = |i: u32, j: u32| base + i * (n + 1) + j;
        for i in 0..n {
            for j in 0..n {
                m.indices.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
    }
    (m, depth)
}

/// A box mesh's sides as built: its greatest coordinate less its least on each axis (each exact:
/// two f32 values of one size differ by an f64 exactly).
pub fn sides(m: &MeshData) -> [f64; 3] {
    [0, 1, 2].map(|k| {
        let lo = m.positions.iter().map(|p| f64::from(p[k])).fold(f64::INFINITY, f64::min);
        let hi = m.positions.iter().map(|p| f64::from(p[k])).fold(f64::NEG_INFINITY, f64::max);
        hi - lo
    })
}

/// The far box of the cases: 0.1 × 0.2 × 0.3 at (1000.1, −20.3, 7.7), where f32 rounds to 6e-5.
fn far_box() -> MeshData {
    grid_box_at(6, [1000.1, -20.3, 7.7], [0.1, 0.2, 0.3], None).0
}

/// A shape library solid as a mesh in f32, with what the cases need of it: the solid's centre,
/// its closed-form measures, the build's chord error, and the most a point moved on its way to
/// f32.
pub struct Solid {
    /// The mesh.
    pub mesh: MeshData,
    /// The points in f64, before rounding.
    pub exact: Vec<[[f64; 3]; 3]>,
    /// Closed-form volume.
    pub volume: f64,
    /// Closed-form surface area.
    pub area: f64,
    /// The build's chord error (0 for flat faces).
    pub sag: f64,
    /// The most a point moved on its way to f32.
    pub moved: f64,
}

/// Builds the shape library's solid `form` with `args` at `detail`, as triangles in f32.
pub fn library_solid(form: &str, args: &[(&str, f64)], detail: u32) -> Result<Solid, String> {
    use specula_formae::{Built, Kind, Spec};
    let spec = Spec::new(form, Some(Kind::Solid), args).map_err(|e| e.to_string())?;
    let closed = spec.closed().map_err(|e| e.to_string())?;
    let Built::Mesh(fm) = spec.build(detail).map_err(|e| e.to_string())? else { return Err(format!("{form} is not a solid")) };
    let mut mesh = MeshData::default();
    let mut moved = 0.0f64;
    for p in &fm.points {
        let q = p.map(|x| x as f32);
        let d = [0, 1, 2].map(|k| f64::from(q[k]) - p[k]);
        moved = moved.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
        mesh.positions.push(q);
    }
    let mut exact = Vec::new();
    for (_, t) in fm.triangles() {
        mesh.indices.extend(t);
        exact.push(t.map(|i| fm.points[i as usize]));
    }
    let (Some(volume), Some(area)) = (closed.size, closed.boundary) else { return Err(format!("{form} has no closed-form volume and area")) };
    Ok(Solid { mesh, exact, volume, area, sag: fm.chord_error, moved: up(moved, 1) })
}

fn len3(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// How far the volume of triangles can move when each corner moves at most `d`: the determinant
/// `a · (b × c)` about `o` is linear in each corner, so moving each by at most `d` moves it by at
/// most `d (|b×c| + |c×a| + |a×b|) + d² (|a| + |b| + |c|) + d³`; over 6, summed. (Exact arithmetic;
/// the cases add 1e-6 of it for computing it in floats.)
pub fn moved_volume(tris: &[[[f64; 3]; 3]], o: [f64; 3], d: f64) -> f64 {
    let mut s = 0.0;
    for t in tris {
        let (a, b, c) = (sub(t[0], o), sub(t[1], o), sub(t[2], o));
        s += d * (len3(cross(b, c)) + len3(cross(c, a)) + len3(cross(a, b))) + d * d * (len3(a) + len3(b) + len3(c)) + d * d * d;
    }
    s / 6.0 * (1.0 + 1e-6)
}

/// How far the area of triangles can move when each corner moves at most `d`: with `u, v` two
/// sides, each moves at most `2d`, so twice the area moves at most `2d (|u| + |v|) + 4d²`.
pub fn moved_area(tris: &[[[f64; 3]; 3]], d: f64) -> f64 {
    let mut s = 0.0;
    for t in tris {
        let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
        s += d * (len3(u) + len3(v)) + 2.0 * d * d;
    }
    s * (1.0 + 1e-6)
}

/// The spheres the cases build: (form, radius, detail).
const SPHERES: [(&str, f64, u32); 5] = [("sphere", 0.5, 12), ("sphere", 0.5, 32), ("sphere", 1.7, 96), ("icosphere", 0.5, 16), ("icosphere", 0.25, 64)];
/// Solids of flat faces with closed-form measures.
const FLAT: [&str; 4] = ["cube", "tetrahedron", "icosahedron", "truncated_icosahedron"];

fn failed(name: String, why: String) -> Case {
    Case { name, reading: not_measured(why), truth: 0.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: String::new() }
}

/// [`VOLUME`]'s cases. Boxes of f32-exact sides (no allowance); flat solids of the shape library
/// (the allowance is only what rounding the points to f32 moves the volume, [`moved_volume`]);
/// spheres, inscribed in the true sphere and holding the ball of the radius less the build's
/// chord error, so their volume is under the sphere's by at most the shell between the two, and
/// what f32 moves; and two seeded faults, each held as the difference between the faulted and
/// the plain mesh's readings against its true size: one axis stretched by 4% (the box as built
/// in f32 is the stretched box to the rounding of its side: that is the allowance) and a dent of
/// 2 mm at the middle of a face of 8 × 8 (the six triangles round the point make a pyramid of
/// base `3 h²` and height the depth: `h² d` taken out, exactly).
fn volume_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    out.push(Case { name: "box 1 × 1 × 1 of 8 × 8 a face".into(), reading: volume(&plain), truth: 1.0, truth_low: 0.0, allowance: 0.0, tight: 1.0e-12, why: "exact".into() });
    let (odd, _) = grid_box(4, [0.25, 3.0, 0.625], None);
    out.push(Case { name: "box 0.25 × 3 × 0.625 of 4 × 4 a face".into(), reading: volume(&odd), truth: 0.46875, truth_low: 0.0, allowance: 0.0, tight: 1.0e-12, why: "exact".into() });
    let far = far_box();
    let [a, b, c] = sides(&far);
    out.push(Case {
        name: "box 0.1 × 0.2 × 0.3 at (1000.1, −20.3, 7.7), as built in f32".into(),
        reading: volume(&far),
        truth: a * b * c,
        truth_low: 0.0,
        allowance: up(2.0 * U * a * b * c, 1),
        tight: 1.0e-12,
        why: "the box between its rounded corners; the truth's two products rounded".into(),
    });
    for form in FLAT {
        match library_solid(form, &[], specula_formae::DETAIL_MIN) {
            Ok(s) => out.push(Case {
                name: format!("{form} of the shape library"),
                reading: volume(&s.mesh),
                truth: s.volume,
                truth_low: 0.0,
                allowance: moved_volume(&s.exact, [0.0, 0.0, 0.0], s.moved) + 4.0 * U * s.volume,
                tight: 1.0e-9 * s.volume.max(1.0),
                why: "the closed form; the points rounded to f32".into(),
            }),
            Err(why) => out.push(failed(form.into(), why)),
        }
    }
    for (form, r, detail) in SPHERES {
        match library_solid(form, &[("radius", r)], detail) {
            Ok(s) => {
                let inner = r - s.sag;
                let shell = 4.0 / 3.0 * std::f64::consts::PI * (r * r * r - inner * inner * inner);
                out.push(Case {
                    name: format!("{form} r {r} detail {detail}"),
                    reading: volume(&s.mesh),
                    truth: s.volume,
                    truth_low: 0.0,
                    allowance: shell * (1.0 + 1e-9) + moved_volume(&s.exact, [0.0, r, 0.0], s.moved),
                    tight: 1.0e-9 * s.volume.max(1.0),
                    why: format!("inscribed, holding the ball of r less the chord error {:e}: under the sphere by at most the shell; the points rounded to f32", s.sag),
                });
            }
            Err(why) => out.push(failed(format!("{form} r {r}"), why)),
        }
    }
    let x32 = f64::from(1.04f32);
    let (long, _) = grid_box(8, [1.04, 1.0, 1.0], None);
    out.push(Case {
        name: "box stretched 4% along x, less the box".into(),
        reading: volume(&long).and_then(|a| a.sub(&volume(&plain)?)),
        truth: 0.04,
        truth_low: 0.0,
        allowance: up((x32 - 1.04).abs(), 1),
        tight: 1.0e-12,
        why: "the stretched box as built is 1.04 rounded to f32 long".into(),
    });
    let (dented, depth) = grid_box(8, [1.0, 1.0, 1.0], Some(0.002));
    out.push(Case {
        name: "dent of 2 mm in the top face, less the box".into(),
        reading: volume(&dented).and_then(|a| a.sub(&volume(&plain)?)),
        truth: -0.015625 * depth,
        truth_low: 0.0,
        allowance: 2.0 * U,
        tight: 1.0e-12,
        why: format!("a pyramid of base 3 h² (h = 1/8) and height the dent as built, {depth:e}: h² d"),
    });
    out.extend(jagged_cases(Measure::Volume));
    out.extend(thin_tetrahedra());
    out
}

/// Two thousand thin tetrahedra drawn by the generator: three corners in the cube from −1 to 1, the
/// fourth over a point of their triangle by up to an eighth of a metre (rounded to f32). Only the
/// face away from the first corner has a determinant, and its products round where they cancel:
/// the volume's error is the largest share of its bound of any mesh tried (0.13 at worst,
/// against 0.002 for the jagged spheres, whose many determinants' roundings partly cancel). Each
/// truth is computed in integers ([`exact_truth`]); a tetrahedron with a corner off the grid of
/// 2⁻³⁰ m, or too flat to be measured, is left out.
fn thin_tetrahedra() -> Vec<Case> {
    let mut r = Lcg(0x0074_6574_7261);
    let mut out = Vec::new();
    for k in 0..2000 {
        let mut p = [[0f32; 3]; 4];
        for corner in p.iter_mut().take(3) {
            *corner = [0, 1, 2].map(|_| (2.0 * r.unit() - 1.0) as f32);
        }
        let (al, be) = (r.unit(), r.unit());
        let t = 0.125 * (2.0 * r.unit() - 1.0);
        for c in 0..3 {
            let base = f64::from(p[0][c]) + al * (f64::from(p[1][c]) - f64::from(p[0][c])) + be * (f64::from(p[2][c]) - f64::from(p[0][c]));
            p[3][c] = (base + t * [0.3, -0.5, 0.8][c]) as f32;
        }
        let m = MeshData { positions: p.to_vec(), indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 1, 1, 3, 2], ..MeshData::default() };
        let (Some((truth, _)), Ok(reading)) = (exact_truth(&m), volume(&m)) else { continue };
        let size = truth.hi.abs();
        out.push(Case {
            name: format!("thin tetrahedron {k}"),
            reading: Ok(reading),
            truth: truth.hi,
            truth_low: truth.lo,
            allowance: size * two_to(-90),
            tight: 1.0e-9 * size.max(1.0),
            why: "the truth from integers and double-double, apart from the instrument".into(),
        });
    }
    out
}

/// [`AREA`]'s cases: the same boxes (exact), flat solids (what f32 moves, [`moved_area`]), and
/// spheres: a convex solid inside another has the less area, so an inscribed sphere's mesh is
/// under the sphere's area and over that of the ball it holds (`4π (r − s)²`); and the stretched
/// box, whose four long sides grow by 4% of 1 m² each.
fn area_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    out.push(Case { name: "box 1 × 1 × 1 of 8 × 8 a face".into(), reading: area(&plain), truth: 6.0, truth_low: 0.0, allowance: 0.0, tight: 1.0e-9, why: "exact".into() });
    let far = far_box();
    let [a, b, c] = sides(&far);
    let truth = 2.0 * (a * b + b * c + a * c);
    out.push(Case {
        name: "box 0.1 × 0.2 × 0.3 at (1000.1, −20.3, 7.7), as built in f32".into(),
        reading: area(&far),
        truth,
        truth_low: 0.0,
        allowance: up(4.0 * U * truth, 1),
        tight: 1.0e-12,
        why: "the box between its rounded corners; the truth's products and sums rounded".into(),
    });
    for form in FLAT {
        match library_solid(form, &[], specula_formae::DETAIL_MIN) {
            Ok(s) => out.push(Case {
                name: format!("{form} of the shape library"),
                reading: area(&s.mesh),
                truth: s.area,
                truth_low: 0.0,
                allowance: moved_area(&s.exact, s.moved) + 4.0 * U * s.area,
                tight: 1.0e-9 * s.area.max(1.0),
                why: "the closed form; the points rounded to f32".into(),
            }),
            Err(why) => out.push(failed(form.into(), why)),
        }
    }
    for (form, r, detail) in SPHERES {
        match library_solid(form, &[("radius", r)], detail) {
            Ok(s) => {
                let inner = r - s.sag;
                out.push(Case {
                    name: format!("{form} r {r} detail {detail}"),
                    reading: area(&s.mesh),
                    truth: s.area,
                    truth_low: 0.0,
                    allowance: 4.0 * std::f64::consts::PI * (r * r - inner * inner) * (1.0 + 1e-9) + moved_area(&s.exact, s.moved),
                    tight: 1.0e-9 * s.area.max(1.0),
                    why: format!("convex, between the ball of r less the chord error {:e} and the sphere; the points rounded to f32", s.sag),
                });
            }
            Err(why) => out.push(failed(format!("{form} r {r}"), why)),
        }
    }
    let x32 = f64::from(1.04f32);
    let (long, _) = grid_box(8, [1.04, 1.0, 1.0], None);
    out.push(Case {
        name: "box stretched 4% along x, less the box".into(),
        reading: area(&long).and_then(|a| a.sub(&area(&plain)?)),
        truth: 0.16,
        truth_low: 0.0,
        allowance: up(4.0 * (x32 - 1.04).abs(), 1),
        tight: 1.0e-9,
        why: "four sides 1.04 rounded to f32 long".into(),
    });
    out.extend(jagged_cases(Measure::Area));
    out
}

/// [`EXTENT`]'s cases: the boxes on each axis (exact); spheres, whose extent is under the
/// diameter by at most twice the chord error (and what f32 moves); and the stretched box, held
/// as the difference of the two extents on x against 0.04, and on y against 0.
fn extent_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    let (odd, _) = grid_box(4, [0.25, 3.0, 0.625], None);
    for (axis, (a, b)) in extent(&odd).into_iter().zip(extent(&plain)).enumerate() {
        let truth = [0.25, 3.0, 0.625][axis];
        out.push(Case { name: format!("box 0.25 × 3 × 0.625, axis {axis}"), reading: a, truth, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
        out.push(Case { name: format!("box 1 × 1 × 1, axis {axis}"), reading: b, truth: 1.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
    }
    let far = far_box();
    for (axis, (reading, truth)) in extent(&far).into_iter().zip(sides(&far)).enumerate() {
        out.push(Case { name: format!("box at (1000.1, −20.3, 7.7) as built, axis {axis}"), reading, truth, truth_low: 0.0, allowance: 0.0, tight: 1.0e-12, why: "its sides as built, exact".into() });
    }
    for (form, r, detail) in SPHERES {
        match library_solid(form, &[("radius", r)], detail) {
            Ok(s) => {
                for (axis, reading) in extent(&s.mesh).into_iter().enumerate() {
                    out.push(Case {
                        name: format!("{form} r {r} detail {detail}, axis {axis}"),
                        reading,
                        truth: 2.0 * r,
                        truth_low: 0.0,
                        allowance: up(2.0 * s.sag + 2.0 * s.moved, 2),
                        tight: 1.0e-12,
                        why: format!("between the diameters of the ball held (chord error {:e}) and of the sphere", s.sag),
                    });
                }
            }
            Err(why) => out.push(failed(format!("{form} r {r}"), why)),
        }
    }
    let x32 = f64::from(1.04f32);
    let (long, _) = grid_box(8, [1.04, 1.0, 1.0], None);
    let [lx, ly, _] = extent(&long);
    let [px, py, _] = extent(&plain);
    out.push(Case {
        name: "box stretched 4% along x, less the box: x".into(),
        reading: lx.and_then(|a| a.sub(&px?)),
        truth: 0.04,
        truth_low: 0.0,
        allowance: up((x32 - 1.04).abs(), 1),
        tight: 1.0e-12,
        why: "1.04 rounded to f32".into(),
    });
    out.push(Case { name: "box stretched 4% along x, less the box: y".into(), reading: ly.and_then(|a| a.sub(&py?)), truth: 0.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "unchanged".into() });
    out.extend(jagged_cases(Measure::Extent));
    out
}

// ── cases that exercise the bounds ───────────────────────────────────────────────────────

/// A small fixed generator (Knuth's MMIX LCG with an xor of its high bits): the meshes below are
/// the same on every machine and every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 ^ (self.0 >> 29)
    }
    /// A share in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * U
    }
}

/// 2^k, exactly.
fn two_to(k: i64) -> f64 {
    f64::from_bits(((k + 1023) as u64) << 52)
}

/// A closed mesh of `lat` rings of `lon` points (and two poles), each point at a radius drawn
/// between `rmin` and `rmax` by the generator, about `centre`, put on a grid of 2⁻²⁰ m and then
/// rounded to f32 (which keeps it on that grid): a jagged sphere whose every coordinate is a
/// whole number of 2⁻³⁰ m, so its volume is exact in integers.
fn jagged(lat: u32, lon: u32, centre: [f64; 3], r: &mut Lcg, rmin: f64, rmax: f64) -> MeshData {
    use specula_core::dmath::{round_f64, sin_cos_f64};
    let snap = |x: f64| (round_f64(x * two_to(20)) * two_to(-20)) as f32;
    let point = |dir: [f64; 3], radius: f64| [0, 1, 2].map(|k| snap(centre[k] + dir[k] * radius));
    let mut m = MeshData::default();
    let radius = |r: &mut Lcg| rmin + (rmax - rmin) * r.unit();
    m.positions.push(point([0.0, 1.0, 0.0], radius(r)));
    for i in 1..lat {
        let (st, ct) = sin_cos_f64(std::f64::consts::PI * f64::from(i) / f64::from(lat));
        for j in 0..lon {
            let (sp, cp) = sin_cos_f64(2.0 * std::f64::consts::PI * f64::from(j) / f64::from(lon));
            m.positions.push(point([st * cp, ct, st * sp], radius(r)));
        }
    }
    m.positions.push(point([0.0, -1.0, 0.0], radius(r)));
    let south = (m.positions.len() - 1) as u32;
    let at = |i: u32, j: u32| 1 + (i - 1) * lon + (j % lon);
    for j in 0..lon {
        m.indices.extend([0, at(1, j + 1), at(1, j)]);
    }
    for i in 1..lat - 1 {
        for j in 0..lon {
            m.indices.extend([at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
        }
    }
    for j in 0..lon {
        m.indices.extend([at(lat - 1, j), at(lat - 1, j + 1), south]);
    }
    m
}

/// The volume and area of a mesh on the grid of 2⁻³⁰ m, computed apart from the instruments:
/// the volume from integers (the six-fold volume exactly, then one division in double-double),
/// the area from each cross product's integers, its length's square and root in double-double.
/// `None` when a coordinate is off the grid or the integers would overflow.
fn exact_truth(m: &MeshData) -> Option<(Dd, Dd)> {
    let scale = two_to(30);
    let whole = |p: [f32; 3]| -> Option<[i128; 3]> {
        let mut out = [0i128; 3];
        for k in 0..3 {
            let y = f64::from(p[k]) * scale;
            let i = y as i128;
            if i as f64 != y {
                return None;
            }
            out[k] = i;
        }
        Some(out)
    };
    let o = whole(*m.positions.get(*m.indices.first()? as usize)?)?;
    let (mut six, mut area) = (0i128, Dd::new(0.0));
    for t in m.indices.as_chunks::<3>().0 {
        let mut c = [[0i128; 3]; 3];
        for k in 0..3 {
            let p = whole(*m.positions.get(t[k] as usize)?)?;
            c[k] = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        }
        let [a, b, d] = c;
        let det = a[0].checked_mul(b[1].checked_mul(d[2])?.checked_sub(b[2].checked_mul(d[1])?)?)?
            .checked_add(a[1].checked_mul(b[2].checked_mul(d[0])?.checked_sub(b[0].checked_mul(d[2])?)?)?)?
            .checked_add(a[2].checked_mul(b[0].checked_mul(d[1])?.checked_sub(b[1].checked_mul(d[0])?)?)?)?;
        six = six.checked_add(det)?;
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [d[0] - a[0], d[1] - a[1], d[2] - a[2]]);
        let cr = [
            u[1].checked_mul(v[2])?.checked_sub(u[2].checked_mul(v[1])?)?,
            u[2].checked_mul(v[0])?.checked_sub(u[0].checked_mul(v[2])?)?,
            u[0].checked_mul(v[1])?.checked_sub(u[1].checked_mul(v[0])?)?,
        ];
        let square = cr.iter().fold(Dd::new(0.0), |acc, &x| {
            let x = Dd::from_i128(x);
            acc + x * x
        });
        area = area + square.sqrt();
    }
    let volume = Dd::from_i128(six) / Dd::new(6.0) * Dd::new(two_to(-90));
    Some((volume, area * Dd::new(two_to(-61))))
}

/// Which measure [`jagged_cases`] makes cases for.
#[derive(Clone, Copy, PartialEq)]
enum Measure {
    Volume,
    Area,
    Extent,
}

/// Cases on jagged meshes at 0, 1e4 and 1e6 m (and a band of slivers, and a fine sphere of 32,000
/// triangles), whose arithmetic rounds and whose truths are computed apart from the instruments
/// ([`exact_truth`]; an extent's truth is its greatest and least coordinates, a pair of floats
/// that is the difference exactly); and for the extent, a mesh from under a micrometre to past a
/// kilometre... on every axis, where the difference itself rounds. These are the cases that
/// exercise the bounds: their allowance is only the double-double's own error.
fn jagged_cases(what: Measure) -> Vec<Case> {
    let mut r = Lcg(0x6a61_6767_6564);
    let shapes: [(u32, u32, [f64; 3], f64, f64); 6] = [
        (6, 8, [0.0; 3], 0.5, 1.5),
        (20, 40, [0.0; 3], 0.01, 2.0),
        (12, 24, [1.0e4, -3.0e3, 7.0], 0.5, 1.5),
        (12, 24, [1.0e6, 1.0e6, -1.0e6], 0.5, 40.0),
        (3, 2000, [0.0; 3], 1.0, 1.0),
        (40, 400, [0.3, 0.2, 0.1], 0.999, 1.001),
    ];
    let mut out = Vec::new();
    for (lat, lon, centre, rmin, rmax) in shapes {
        for copy in 0..2 {
            let m = jagged(lat, lon, centre, &mut r, rmin, rmax);
            let name = format!("jagged {lat} × {lon} at {centre:?}, radii {rmin} to {rmax}, copy {copy}");
            if what == Measure::Extent {
                for (axis, reading) in extent(&m).into_iter().enumerate() {
                    let (lo, hi) = m.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(f64::from(p[axis])), hi.max(f64::from(p[axis]))));
                    out.push(Case { name: format!("{name}, axis {axis}"), reading, truth: hi, truth_low: -lo, allowance: 0.0, tight: 1.0e-12, why: "the greatest coordinate less the least, as a pair".into() });
                }
                continue;
            }
            let Some((volume_truth, area_truth)) = exact_truth(&m) else {
                out.push(failed(name, "the truth could not be computed in integers".into()));
                continue;
            };
            let (reading, truth) = if what == Measure::Volume { (volume(&m), volume_truth) } else { (area(&m), area_truth) };
            let size = truth.hi.abs();
            out.push(Case {
                name,
                reading,
                truth: truth.hi,
                truth_low: truth.lo,
                allowance: size * two_to(-90),
                tight: 1.0e-9 * size.max(1.0),
                why: "the truth from integers and double-double, apart from the instrument".into(),
            });
        }
    }
    if what == Measure::Extent {
        // Each axis from about −3e-7 to 1048576.125: 66 bits apart, so the difference rounds.
        let (hi, lo) = (1_048_576.0f32 + 0.125, -3.0e-7f32); // 2^20 + 2^-3, exact in f32
        let m = MeshData {
            positions: vec![[hi, lo, 0.25], [lo, hi, 0.5], [0.25, 0.5, hi], [0.5, 0.25, lo]],
            indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 1, 1, 3, 2],
            ..MeshData::default()
        };
        for (axis, reading) in extent(&m).into_iter().enumerate() {
            out.push(Case {
                name: format!("a tetrahedron from −3e-7 to 1048576.125, axis {axis}"),
                reading,
                truth: f64::from(hi),
                truth_low: -f64::from(lo),
                allowance: 0.0,
                tight: 1.0e-9,
                why: "the greatest coordinate less the least, as a pair: 66 bits, so the difference rounds".into(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This crate's own list, run as the gate runs every crate's
    /// (`crates/specula/tests/calibratio.rs`): every case holds and every bound is stressed.
    #[test]
    fn every_instrument_here_holds_its_calibration() {
        let mut failures = Vec::new();
        let mut table = String::new();
        for entry in calibrated() {
            let run = entry.run();
            table += &run.summary();
            table.push('\n');
            failures.extend(run.failures);
        }
        if let Ok(path) = std::env::var("SPECULA_CALIBRATION_TABLE") {
            let _ = std::fs::write(format!("{path}.model"), &table);
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_closed_mesh_that_encloses_nothing_is_not_measured() {
        let sheet = MeshData {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2],
            ..MeshData::default()
        };
        assert!(volume(&sheet).unwrap_err().why().contains("encloses no volume"));
        assert!(area(&sheet).is_ok());
        // A metre box 3e7 m from the origin: f32 collapses it to a point.
        let (far, _) = grid_box_at(4, [3.0e7, 3.0e7, -3.0e7], [1.0, 1.0, 1.0], None);
        assert!(volume(&far).unwrap_err().why().contains("encloses no volume"));
    }

    #[test]
    fn an_open_or_broken_mesh_is_not_measured() {
        let (mut m, _) = grid_box(2, [1.0, 1.0, 1.0], None);
        assert!(volume(&m).is_ok());
        m.indices.truncate(m.indices.len() - 3);
        assert!(volume(&m).unwrap_err().why().contains("not closed"));
        assert!(area(&m).is_ok(), "an open mesh has an area");
        m.indices.push(9999);
        assert!(volume(&m).is_err() && area(&m).is_err() && extent(&m)[0].is_err());
        assert!(volume(&MeshData::default()).is_err());
        let (mut nan, _) = grid_box(2, [1.0, 1.0, 1.0], None);
        nan.positions[0][1] = f32::NAN;
        assert!(area(&nan).is_err());
    }

    #[test]
    fn an_inward_mesh_has_a_negative_volume_and_a_box_split_at_its_seams_is_closed() {
        let (m, _) = grid_box(2, [1.0, 2.0, 1.0], None);
        let mut inward = m.clone();
        for t in inward.indices.as_chunks_mut::<3>().0 {
            t.swap(1, 2);
        }
        assert!(volume(&inward).unwrap().holds(-2.0, 0.0));
        // grid_box repeats the points along the box's edges: closed by place.
        assert!(volume(&m).unwrap().holds(2.0, 0.0));
    }
}
