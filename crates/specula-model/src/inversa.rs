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
//!   body 1.8 m tall is asked 0.18 mm either side). By how much it is turned is that angle
//!   (90 to 180 degrees). A triangle with no area (its normal undefined), or whose gradient is
//!   zero or not finite there, is **not judged**: counted and the first named, never passed in
//!   silence.
//! - **By its winding** ([`by_winding`]: a mesh with no field). The mesh's corners are first
//!   joined where their positions are the same (as every reader of a mesh joins them). Two
//!   triangles that share an edge agree when they go along it opposite ways. Across every edge
//!   shared by exactly two triangles, agreement splits each connected piece into the faces that
//!   go one way and the faces that go the other. In a **closed** piece (every edge shared by
//!   two) the faces whose way makes the piece's signed volume negative are turned (the volume
//!   with every face as the piece's first face goes, and its sign, decide which); in an open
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
//! costs six evaluations a triangle. With no field, the edge rule here is `face_turned_in`'s
//! rule 1 (an edge gone along the same way twice), made to say which faces are the turned ones
//! rather than that one is.

use crate::dmath;
use crate::math3::V3;

/// The most turned faces an answer lists (the worst first); [`Turned::count`] has them all.
pub const LISTED_MOST: usize = 64;

/// The step of the field's central differences, as a share of the diagonal of the mesh's box.
pub const STEP_SHARE: f64 = 1e-4;

/// How a face was judged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Truth {
    /// Against a field's gradient at each face's centroid, taken `step` metres either side.
    Field { step: f64 },
    /// By the agreement of the faces' windings across their shared edges.
    Winding,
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
    indices.chunks_exact(3).enumerate().map(|(i, t)| (i as u32, [t[0], t[1], t[2]]))
}

/// The diagonal of the box round the positions the triangles use (0 for none).
fn diagonal(positions: &[V3], indices: &[u32]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &v in indices {
        if let Some(p) = positions.get(v as usize) {
            for k in 0..3 {
                lo[k] = lo[k].min(f64::from(p[k]));
                hi[k] = hi[k].max(f64::from(p[k]));
            }
        }
    }
    if lo[0] > hi[0] {
        return 0.0;
    }
    len(sub(hi, lo))
}

/// **Every triangle turned against a field** (`field` negative inside): see the module's
/// documentation for the definition. `indices` are triangles, three a triangle, as
/// [`crate::mesh::MeshData`] keeps them (a [`crate::shape::Shape`]'s `tris.as_flattened()`).
/// Costs six evaluations of the field a triangle.
pub fn against_field(positions: &[V3], indices: &[u32], field: impl Fn(V3) -> f32) -> Turned {
    let step = STEP_SHARE * diagonal(positions, indices);
    let mut out = Turned::new(Truth::Field { step });
    let mut all = Vec::new();
    for (i, t) in triangles(indices) {
        let Some((_, n, c)) = face(positions, t) else {
            out.not_judged(i);
            continue;
        };
        let an = len(n);
        if !(an > 0.0 && an.is_finite() && step > 0.0) {
            out.not_judged(i);
            continue;
        }
        let at = |k: usize, s: f64| -> f64 {
            let mut q = c;
            q[k] += s;
            f64::from(field(q.map(|x| x as f32)))
        };
        let g = [0, 1, 2].map(|k| at(k, step) - at(k, -step));
        let ag = len(g);
        if !(ag > 0.0 && ag.is_finite()) {
            out.not_judged(i);
            continue;
        }
        out.judged += 1;
        let cos = dot(n, g) / (an * ag);
        if cos < 0.0 {
            all.push(TurnedFace { triangle: i, centroid: c, area: 0.5 * an, degrees: dmath::acos_f64(cos.max(-1.0)).to_degrees() });
        }
    }
    out.finish(all)
}

/// **Every triangle wound against its piece of the mesh**: see the module's documentation for
/// the definition. Costs a sort of the mesh's edges and a walk of its pieces.
pub fn by_winding(positions: &[V3], indices: &[u32]) -> Turned {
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
        let faces: Vec<(u32, D3, f64)> = piece
            .iter()
            .filter_map(|&f| {
                let (p, n, c) = face(positions, tris[f as usize].1)?;
                let w = way[f as usize] as usize;
                let v = dot(p[0], cross(p[1], p[2]));
                volume += if w == 0 { v } else { -v };
                area[w] += 0.5 * len(n);
                Some((f, c, 0.5 * len(n)))
            })
            .collect();
        let turned_way = if closed {
            if volume > 0.0 {
                1
            } else if volume < 0.0 {
                0
            } else {
                2
            }
        } else if area[0] > area[1] {
            1
        } else if area[1] > area[0] {
            0
        } else {
            2
        };
        if turned_way == 2 {
            for &f in &piece {
                out.not_judged(f);
            }
            continue;
        }
        out.judged += piece.len();
        for (f, c, a) in faces {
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
