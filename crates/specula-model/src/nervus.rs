//! The nerve's measures of a mesh, and the registry of every instrument the nerve has with its
//! calibration cases (docs/design/NERVUS.md, "The number record" and "The calibration set").
//!
//! A mesh's [`volume`], [`area`] and [`extent`] are read from its positions and triangles alone,
//! as [`Reading`]s whose bounds are the rounding of the arithmetic, derived for each mesh from its
//! own terms (never a constant). They say what the mesh is: how far the mesh is from the form it
//! stands for (a faceted sphere from the sphere) is the input's, and a calibration case states it
//! as its allowance, derived for that case.
//!
//! **The registry** ([`REGISTRY`]) lists every instrument in the workspace with the function that
//! makes its cases. `tests/calibratio.rs` runs every case of every entry and fails when a claimed
//! bound does not hold, when a bound is looser than its case allows, when an entry has no case,
//! and when an instrument is declared anywhere in the workspace (`Instrument::new`) and not
//! listed here. It lives here because this is the highest crate that holds an instrument today:
//! an instrument declared in a crate above this one (the studio, the engine) moves the registry
//! to that crate.

use crate::mesh::MeshData;
use specula_core::numerus::{not_measured, up, Calibrated, Case, Instrument, Measured, NotMeasured, Unit, U};
use specula_corpus::nervus as corpus;
use std::collections::BTreeMap;

/// A mesh of more triangles than this is not measured (the answer says so).
pub const MAX_TRIANGLES: usize = 4_000_000;

/// The volume a closed mesh encloses ([`volume`]).
pub static VOLUME: Instrument = Instrument::new(
    "mesh.volume",
    Unit::M3,
    "a closed mesh's positions and triangles",
    "the divergence theorem in f64 about one corner; the bound is the rounding of each triangle's determinant (9 u of the sum of its six products' sizes) and of the sum (n+1 u of the sum of the determinants' sizes), over 6, doubled",
);

/// The area of a mesh's triangles ([`area`]).
pub static AREA: Instrument = Instrument::new(
    "mesh.area",
    Unit::M2,
    "a mesh's positions and triangles",
    "each triangle half its cross product's length in f64; the bound is the rounding of each cross product (8 u of the length of its terms' sizes, halved) and of the sum (n+1 u of the area), doubled",
);

/// The size of a mesh along an axis ([`extent`]).
pub static EXTENT: Instrument = Instrument::new(
    "mesh.extent",
    Unit::M,
    "the positions a mesh's triangles use",
    "the greatest coordinate less the least, both exact in f64; the difference's rounding is found exactly (TwoSum): exact when there is none",
);

/// The triangles' corners in f64 (exact from f32), or why they cannot be read.
fn corners(m: &MeshData) -> Result<Vec<[[f64; 3]; 3]>, NotMeasured> {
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
    let mut out = Vec::with_capacity(n);
    for t in m.indices.as_chunks::<3>().0 {
        let mut tri = [[0.0; 3]; 3];
        for (k, &i) in t.iter().enumerate() {
            let Some(p) = m.positions.get(i as usize) else {
                return Err(NotMeasured::new(format!("an index {i} past the {} positions", m.positions.len())));
            };
            if p.iter().any(|x| !x.is_finite()) {
                return Err(NotMeasured::new("a corner is not a finite point"));
            }
            tri[k] = p.map(f64::from);
        }
        out.push(tri);
    }
    Ok(out)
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
/// counter-clockwise seen from outside, negative when inward. Not measured for an open mesh.
pub fn volume(m: &MeshData) -> Measured {
    let tris = corners(m)?;
    closed(m)?;
    let o = tris[0][0];
    let (mut v6, mut sum_t, mut sum_perm) = (0.0f64, 0.0f64, 0.0f64);
    for t in &tris {
        let (a, b, c) = (sub(t[0], o), sub(t[1], o), sub(t[2], o));
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        let (x, y, z) = (a.map(f64::abs), b.map(f64::abs), c.map(f64::abs));
        let perm = x[0] * (y[1] * z[2] + y[2] * z[1]) + x[1] * (y[2] * z[0] + y[0] * z[2]) + x[2] * (y[0] * z[1] + y[1] * z[0]);
        v6 += det;
        sum_t += det.abs();
        sum_perm += perm;
    }
    let n = tris.len() as f64;
    let v = v6 / 6.0;
    // Each determinant: its inputs' three differences (u each, relative to each factor) and its
    // own five roundings: 8 u of the sum of its products' sizes, 9 with room. The sum: (n − 1) u
    // of the sum of the sizes of what is summed. Over 6, one rounding. Doubled for the rounding
    // of computing all this, which is at most (n + 10) u of it.
    let e = 2.0 * ((9.0 * U * sum_perm + (n + 1.0) * U * sum_t) / 6.0 + U * v.abs());
    VOLUME.within(v, up(e, 4), "a mesh")
}

/// The area of a mesh's triangles, square metres.
pub fn area(m: &MeshData) -> Measured {
    let tris = corners(m)?;
    let (mut total, mut sum_p) = (0.0f64, 0.0f64);
    for t in &tris {
        let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let p = [(u[1] * v[2]).abs() + (u[2] * v[1]).abs(), (u[2] * v[0]).abs() + (u[0] * v[2]).abs(), (u[0] * v[1]).abs() + (u[1] * v[0]).abs()];
        total += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        sum_p += (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    }
    let n = tris.len() as f64;
    // Each cross product's components: two input differences, a product, a difference: 4 u of
    // their terms' sizes; its length: 4 u more. Halved. The sum: (n − 1) u of the area. Doubled
    // for the rounding of computing the bound.
    let e = 2.0 * (8.0 * U * sum_p / 2.0 + (n + 1.0) * U * total);
    AREA.within(total, up(e, 4), "a mesh")
}

/// The mesh's size along x, y and z, metres: of the positions its triangles use.
pub fn extent(m: &MeshData) -> [Measured; 3] {
    let tris = match corners(m) {
        Ok(t) => t,
        Err(why) => return [Err(why.clone()), Err(why.clone()), Err(why)],
    };
    [0, 1, 2].map(|axis| {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in tris.iter().flatten() {
            lo = lo.min(p[axis]);
            hi = hi.max(p[axis]);
        }
        let (d, err) = specula_core::numerus::two_sum(hi, -lo);
        EXTENT.within(d, err.abs(), "a mesh")
    })
}

/// Every instrument the nerve has, with its calibration cases.
pub static REGISTRY: [Calibrated; 6] = [
    Calibrated { instrument: &VOLUME, cases: volume_cases },
    Calibrated { instrument: &AREA, cases: area_cases },
    Calibrated { instrument: &EXTENT, cases: extent_cases },
    Calibrated { instrument: &corpus::DIMENSION, cases: corpus::dimension_cases },
    Calibrated { instrument: &corpus::ROW, cases: corpus::row_cases },
    Calibrated { instrument: &corpus::LENGTH, cases: corpus::length_cases },
];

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
    Case { name, reading: not_measured(why), truth: 0.0, allowance: 0.0, tight: 0.0, why: String::new() }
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
pub fn volume_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    out.push(Case { name: "box 1 × 1 × 1 of 8 × 8 a face".into(), reading: volume(&plain), truth: 1.0, allowance: 0.0, tight: 1.0e-12, why: "exact".into() });
    let (odd, _) = grid_box(4, [0.25, 3.0, 0.625], None);
    out.push(Case { name: "box 0.25 × 3 × 0.625 of 4 × 4 a face".into(), reading: volume(&odd), truth: 0.46875, allowance: 0.0, tight: 1.0e-12, why: "exact".into() });
    let far = far_box();
    let [a, b, c] = sides(&far);
    out.push(Case {
        name: "box 0.1 × 0.2 × 0.3 at (1000.1, −20.3, 7.7), as built in f32".into(),
        reading: volume(&far),
        truth: a * b * c,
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
        allowance: up((x32 - 1.04).abs(), 1),
        tight: 1.0e-12,
        why: "the stretched box as built is 1.04 rounded to f32 long".into(),
    });
    let (dented, depth) = grid_box(8, [1.0, 1.0, 1.0], Some(0.002));
    out.push(Case {
        name: "dent of 2 mm in the top face, less the box".into(),
        reading: volume(&dented).and_then(|a| a.sub(&volume(&plain)?)),
        truth: -0.015625 * depth,
        allowance: 2.0 * U,
        tight: 1.0e-12,
        why: format!("a pyramid of base 3 h² (h = 1/8) and height the dent as built, {depth:e}: h² d"),
    });
    out
}

/// [`AREA`]'s cases: the same boxes (exact), flat solids (what f32 moves, [`moved_area`]), and
/// spheres: a convex solid inside another has the less area, so an inscribed sphere's mesh is
/// under the sphere's area and over that of the ball it holds (`4π (r − s)²`); and the stretched
/// box, whose four long sides grow by 4% of 1 m² each.
pub fn area_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    out.push(Case { name: "box 1 × 1 × 1 of 8 × 8 a face".into(), reading: area(&plain), truth: 6.0, allowance: 0.0, tight: 1.0e-9, why: "exact".into() });
    let far = far_box();
    let [a, b, c] = sides(&far);
    let truth = 2.0 * (a * b + b * c + a * c);
    out.push(Case {
        name: "box 0.1 × 0.2 × 0.3 at (1000.1, −20.3, 7.7), as built in f32".into(),
        reading: area(&far),
        truth,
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
        allowance: up(4.0 * (x32 - 1.04).abs(), 1),
        tight: 1.0e-9,
        why: "four sides 1.04 rounded to f32 long".into(),
    });
    out
}

/// [`EXTENT`]'s cases: the boxes on each axis (exact); spheres, whose extent is under the
/// diameter by at most twice the chord error (and what f32 moves); and the stretched box, held
/// as the difference of the two extents on x against 0.04, and on y against 0.
pub fn extent_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let (plain, _) = grid_box(8, [1.0, 1.0, 1.0], None);
    let (odd, _) = grid_box(4, [0.25, 3.0, 0.625], None);
    for (axis, (a, b)) in extent(&odd).into_iter().zip(extent(&plain)).enumerate() {
        let truth = [0.25, 3.0, 0.625][axis];
        out.push(Case { name: format!("box 0.25 × 3 × 0.625, axis {axis}"), reading: a, truth, allowance: 0.0, tight: 0.0, why: "exact".into() });
        out.push(Case { name: format!("box 1 × 1 × 1, axis {axis}"), reading: b, truth: 1.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
    }
    let far = far_box();
    for (axis, (reading, truth)) in extent(&far).into_iter().zip(sides(&far)).enumerate() {
        out.push(Case { name: format!("box at (1000.1, −20.3, 7.7) as built, axis {axis}"), reading, truth, allowance: 0.0, tight: 1.0e-12, why: "its sides as built, exact".into() });
    }
    for (form, r, detail) in SPHERES {
        match library_solid(form, &[("radius", r)], detail) {
            Ok(s) => {
                for (axis, reading) in extent(&s.mesh).into_iter().enumerate() {
                    out.push(Case {
                        name: format!("{form} r {r} detail {detail}, axis {axis}"),
                        reading,
                        truth: 2.0 * r,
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
        allowance: up((x32 - 1.04).abs(), 1),
        tight: 1.0e-12,
        why: "1.04 rounded to f32".into(),
    });
    out.push(Case { name: "box stretched 4% along x, less the box: y".into(), reading: ly.and_then(|a| a.sub(&py?)), truth: 0.0, allowance: 0.0, tight: 0.0, why: "unchanged".into() });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
