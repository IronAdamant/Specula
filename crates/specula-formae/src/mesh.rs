//! What a solid builds to: a closed polygon mesh, its measures as built, and its checks.
//!
//! **Conventions.** Points in metres, right-handed, +Y up. A face is a planar polygon whose
//! points are wound counter-clockwise seen from outside the solid. Every face belongs to a
//! named [`Surface`] that is flat (each face is its own plane: a box's side, a cylinder's lid) or
//! smooth (the faces stand for one curved surface: a sphere, a cone's side). A smooth surface's
//! faces may carry an exact outward normal at each corner, where the surface is analytic. A
//! well-made mesh ([`Mesh::validate`]) is watertight (every edge is used by exactly two faces,
//! once in each direction), encloses a positive volume, has no edge or face under the floor of
//! its size, has every face planar, has the Euler characteristic of its genus, and has every
//! normal it gives on its face's outer side.

use crate::maths::*;
use crate::outline::EDGE_FLOOR;
use crate::Measures;

#[cfg(test)]
thread_local! {
    /// How many faces [`Mesh::triangles`] gave to its plain ear clipper (the cap's cutter
    /// refused them), on this thread: the tests hold that a raised cap never needs it.
    pub(crate) static CLIPPED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A built solid.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// The points.
    pub points: Vec<P3>,
    /// The faces.
    pub faces: Vec<Face>,
    /// The surfaces the faces belong to.
    pub surfaces: Vec<Surface>,
    /// A bound on the distance between the build and the true solid at its detail (0 for a
    /// solid of flat faces). For surfaces of arcs and lines it is a bound; where a piece is a
    /// parametric curve it is that piece's estimated chord error plus the bound of the rest.
    pub chord_error: f64,
}

/// One face: a planar polygon.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Its points (indices into [`Mesh::points`]), counter-clockwise seen from outside.
    pub verts: Vec<u32>,
    /// The surface it belongs to (an index into [`Mesh::surfaces`]).
    pub surface: u32,
    /// The exact outward unit normal of its surface at each corner, where the surface is smooth
    /// and analytic there; `None` for a flat face (its plane's normal is the normal) and where
    /// the surface's normal is not known in closed form.
    pub normals: Option<Vec<P3>>,
}

/// A named surface of a solid.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    /// Its name (`side`, `top`, `sphere`...).
    pub name: String,
    /// Whether its faces stand for one curved surface (shaded smooth across their edges).
    pub smooth: bool,
    /// For a smooth surface, the greatest radius it turns at, metres (a sphere's radius; a
    /// torus's outer radius), which with the turn between its faces gives what its faceting
    /// shows ([`Round`]).
    pub radius: Option<f64>,
}

/// What the faceting of a smooth surface is, as the modeller's faceting check records it: the
/// greatest turn between the normals of two neighbouring faces of the surface, measured on the
/// build, and the surface's greatest radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    /// The surface (an index into [`Mesh::surfaces`]).
    pub surface: usize,
    /// The greatest turn between neighbouring faces, degrees.
    pub turn_deg: f64,
    /// The surface's greatest radius, metres.
    pub radius: f64,
}

impl Round {
    /// How far the middle of a facet can stand in from the true surface: `r (1 − cos(t / 2))`.
    pub fn sag(&self) -> f64 {
        self.radius * versin(rad(self.turn_deg) * 0.5)
    }
}

/// Why a mesh is not well made (from [`Mesh::validate`] and the build's own checks).
#[derive(Clone, Debug, PartialEq)]
pub enum SolidFault {
    /// No points or faces, or a face of fewer than three points.
    TooFew {
        /// The face.
        face: usize,
    },
    /// A coordinate is not finite.
    NotFinite {
        /// The point.
        point: usize,
    },
    /// A face names a point that is not there, or names one point twice.
    BadIndex {
        /// The face.
        face: usize,
    },
    /// A point no face uses.
    Unused {
        /// The point.
        point: usize,
    },
    /// An edge is no longer than [`EDGE_FLOOR`] (a billionth) of the solid's size.
    ShortEdge {
        /// The face.
        face: usize,
        /// The edge's first corner in the face.
        edge: usize,
        /// Its length.
        length: f64,
    },
    /// A face's area is no more than [`EDGE_FLOOR`] of the solid's size times its longest edge
    /// (it is thinner than the floor).
    ZeroArea {
        /// The face.
        face: usize,
        /// Its area.
        area: f64,
    },
    /// A face's points stray from its plane by more than rounding allows.
    NotPlanar {
        /// The face.
        face: usize,
        /// How far its farthest point is from its plane.
        off: f64,
        /// What rounding allows.
        tolerance: f64,
    },
    /// A directed edge is used twice, or is not used in the other direction: the mesh is not
    /// closed, or its faces are not wound one way.
    Open {
        /// The edge's first point.
        a: u32,
        /// Its second point.
        b: u32,
    },
    /// The Euler characteristic is not that of the solid's genus.
    Euler {
        /// V − E + F.
        euler: i64,
        /// 2 − 2 × genus.
        expected: i64,
    },
    /// The volume is not positive: the faces are wound inward.
    Inward {
        /// The signed volume.
        volume: f64,
    },
    /// Two faces cross each other.
    Crossing {
        /// The first face.
        a: usize,
        /// The second face.
        b: usize,
    },
    /// The section or outline a solid is made from crosses itself at this detail: the build's
    /// rings, as the plane figure's check names them.
    SectionCrossing {
        /// The first edge's ring and point.
        a: (usize, usize),
        /// The second edge's ring and point.
        b: (usize, usize),
    },
    /// The section or outline a solid is made from has two edges nearer each other than the
    /// floor (see [`crate::Fault::Gap`]).
    SectionGap {
        /// The first edge's ring and point.
        a: (usize, usize),
        /// The second edge's ring and point.
        b: (usize, usize),
        /// How far apart they come.
        gap: f64,
    },
    /// The section or outline a solid is made from has an edge under the floor.
    SectionShortEdge {
        /// The edge's first point in the section.
        point: usize,
        /// Its length.
        length: f64,
    },
    /// A normal given at a corner of a face lies on the face's inner side (a right angle or more
    /// from the face's own normal): shaded smooth, the face would show dark.
    NormalBehind {
        /// The face.
        face: usize,
        /// The corner (its place in the face).
        corner: usize,
        /// The cosine of the angle between the corner's normal and the face's.
        cos: f64,
    },
    /// A pyramid's apex does not see this edge of its base from inside (the edge does not turn
    /// counter-clockwise about the point under the apex), so its faces would fold through each
    /// other.
    ApexOutside {
        /// The edge's first point in the base.
        edge: usize,
    },
    /// A raised figure's inset outline (see [`crate::raise`]) collapses an edge or stops being
    /// simple at this inset.
    InsetTooDeep {
        /// The inset asked for, metres.
        inset: f64,
        /// The parameter of the raised form that sets the inset (`width`, `inset` or `run`).
        param: &'static str,
        /// The deepest inset found to hold at this detail and the parameter's value that gives it
        /// (the same form built with that value has been built and does not fail for its inset);
        /// `None` where no value a caller may give (none from the least length up) holds, or where
        /// no search was made (`searched` false).
        holds: Option<(f64, f64)>,
        /// Whether the search for the deepest that holds was made: a caller may limit it
        /// ([`crate::ops::Solid::with_search`]), and with no builds left it is not made.
        searched: bool,
    },
    /// A flat cap with holes could not be cut into triangles that tile it (a mistake: the
    /// outline was checked first).
    CapNotCut,
    /// A point of a handle's end faces lies outside the wall it sinks into, as that wall is
    /// built at this detail (its chords lie inside the true wall between their corners).
    EndOutOfWall {
        /// The point of the handle's build.
        point: usize,
    },
    /// A raise that goes past its first event (`crate::ultra`) was not made, and why.
    PastRefused {
        /// The inset asked for, metres.
        inset: f64,
        /// The parameter of the raised form that sets the inset (`width`, `inset` or `run`).
        param: &'static str,
        /// Why, as a code: `past_middle` (every part of the figure ends before the inset asked
        /// for), `figure_under_floor` (the figure's own samples are nearer than the caller's
        /// floor at this detail), `under_floor` (two points of the build would be), `work` (its
        /// plan would pass its budget), `cancelled`, `parallel_sides` (two parallel sides facing
        /// each other meet along their length before the inset asked, and a part goes on past
        /// them), `not_sound` (no plan passed its checks).
        why: &'static str,
        /// The numbers that go with it, by name.
        values: Vec<(&'static str, f64)>,
        /// An inset that holds at this detail and the parameter's value that gives it, where one
        /// was found: the same form built with that value was built, by either route.
        holds: Option<(f64, f64)>,
    },
}

/// How far, as a multiple of the machine epsilon times the solid's reach `R` (its greatest
/// coordinate), times `1 + n D² / A` for a face of `n` points, diameter `D` and area `A`, a face's
/// points may stray from its plane. Why: every point is a few operations (a product, a sum, a
/// lift) from exact, so each coordinate is within about `δ = 4 ε R` of a point of the true
/// plane; the plane is fitted through the face's mean with its Newell normal, a sum of `n`
/// cross products each off by about `δ D`, which tilts it by up to `n δ D / A` and so moves a
/// point as far as `D` from the mean by `n δ D² / A` (a sliver's normal, or a long ragged cap's,
/// is known less well than a square's); 32 is four times `2 δ`. (A face first failed the bound
/// `32 ε R (1 + L² / A)`, `L` its longest edge: the top of a prism of a spiral band, every
/// point at one height, off by 3.6e-15 against 2.5e-15.)
pub const PLANAR_EPS: f64 = 32.0;

impl Mesh {
    /// The least and greatest corners of the points.
    pub fn bounds(&self) -> Option<(P3, P3)> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &self.points {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        (!self.points.is_empty()).then_some((lo, hi))
    }

    /// The solid's size: the diagonal of its bounds.
    pub fn size(&self) -> f64 {
        self.bounds().map(|(lo, hi)| dist3(lo, hi)).unwrap_or(0.0)
    }

    /// The greatest size of a coordinate.
    pub fn reach(&self) -> f64 {
        self.points.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()))
    }

    fn p(&self, i: u32) -> P3 {
        self.points[i as usize]
    }

    /// A face's area vector (Newell's): its area times its unit normal, for a planar face.
    pub fn area_vector(&self, f: &Face) -> P3 {
        let p0 = self.p(f.verts[0]);
        let mut s = [0.0; 3];
        for i in 1..f.verts.len().saturating_sub(1) {
            let c = cross3(sub3(self.p(f.verts[i]), p0), sub3(self.p(f.verts[i + 1]), p0));
            s = add3(s, c);
        }
        scale3(s, 0.5)
    }

    /// The permanent of [`Mesh::area_vector`]: the sum of its fan's cross products' permanents,
    /// halved (what bounds its rounding).
    fn area_perm(&self, f: &Face) -> P3 {
        let p0 = self.p(f.verts[0]);
        let mut s = [0.0; 3];
        for i in 1..f.verts.len().saturating_sub(1) {
            s = add3(s, cross_perm(sub3(self.p(f.verts[i]), p0), sub3(self.p(f.verts[i + 1]), p0)));
        }
        scale3(s, 0.5)
    }

    /// The measures of what was built: the volume and its centroid by the divergence theorem
    /// (each face a fan of triangles, each with a tetrahedron to a point near the middle: exact
    /// for planar faces), the surface area (the summed faces' areas) and the bounds.
    pub fn measures(&self) -> Measures {
        let Some((lo, hi)) = self.bounds() else { return Measures::default() };
        let c = scale3(add3(lo, hi), 0.5);
        let (mut v6, mut m, mut area) = (0.0, [0.0; 3], 0.0);
        for f in &self.faces {
            let a = sub3(self.p(f.verts[0]), c);
            for i in 1..f.verts.len() - 1 {
                let b = sub3(self.p(f.verts[i]), c);
                let d = sub3(self.p(f.verts[i + 1]), c);
                let t = dot3(a, cross3(b, d));
                v6 += t;
                m = add3(m, scale3(add3(add3(a, b), d), t));
            }
            area += len3(self.area_vector(f));
        }
        let vol = v6 / 6.0;
        let centroid = add3(c, scale3(m, 1.0 / (4.0 * v6)));
        Measures { size: Some(vol), boundary: Some(area), centroid: Some(centroid), bounds: Some((lo, hi)), series: None }
    }

    /// The directed edges, sorted: `(from, to, face, corner)`.
    fn edges(&self) -> Vec<(u32, u32, u32, u32)> {
        let mut e = Vec::new();
        for (fi, f) in self.faces.iter().enumerate() {
            let n = f.verts.len();
            for i in 0..n {
                e.push((f.verts[i], f.verts[(i + 1) % n], fi as u32, i as u32));
            }
        }
        e.sort_unstable();
        e
    }

    /// V − E + F (E counted from the directed edges, each edge twice).
    pub fn euler(&self) -> i64 {
        let e: usize = self.faces.iter().map(|f| f.verts.len()).sum();
        self.points.len() as i64 - (e / 2) as i64 + self.faces.len() as i64
    }

    /// Checks that the mesh is well made for a solid of `genus` (0 for a ball, 1 for a torus):
    /// at least one face, every face of three points or more naming points that are there,
    /// none twice; every coordinate finite and every point used; no edge and no face under the
    /// floor ([`EDGE_FLOOR`] of the size); every face planar ([`PLANAR_EPS`]); every directed
    /// edge used once and its reverse once (closed, and wound one way); the Euler
    /// characteristic `2 − 2 genus`; a positive volume (wound outward); and every normal given at
    /// a face's corner on the face's outer side (less than a right angle from its own normal),
    /// one a corner. Near linear in the mesh's size. It does not look for faces that cross:
    /// [`Mesh::self_crossing`] does.
    pub fn validate(&self, genus: u32) -> Result<(), SolidFault> {
        if self.faces.is_empty() || self.points.is_empty() {
            return Err(SolidFault::TooFew { face: 0 });
        }
        if let Some(i) = self.points.iter().position(|p| !p.iter().all(|x| x.is_finite())) {
            return Err(SolidFault::NotFinite { point: i });
        }
        let mut used = vec![false; self.points.len()];
        for (fi, f) in self.faces.iter().enumerate() {
            if f.verts.len() < 3 {
                return Err(SolidFault::TooFew { face: fi });
            }
            for (i, &v) in f.verts.iter().enumerate() {
                // (A corner repeated: looked for among those before it in a small face, by a sort
                // in a large one, a cap's, whose looks would be the square of its corners.)
                if v as usize >= self.points.len() || (f.verts.len() <= 32 && f.verts[..i].contains(&v)) {
                    return Err(SolidFault::BadIndex { face: fi });
                }
                used[v as usize] = true;
            }
            if f.verts.len() > 32 {
                let mut sorted = f.verts.clone();
                sorted.sort_unstable();
                if sorted.windows(2).any(|w| w[0] == w[1]) {
                    return Err(SolidFault::BadIndex { face: fi });
                }
            }
            if f.surface as usize >= self.surfaces.len() {
                return Err(SolidFault::BadIndex { face: fi });
            }
        }
        if let Some(i) = used.iter().position(|u| !u) {
            return Err(SolidFault::Unused { point: i });
        }
        let size = self.size();
        let unit = PLANAR_EPS * f64::EPSILON * self.reach();
        for (fi, f) in self.faces.iter().enumerate() {
            let n = f.verts.len();
            let mut longest = 0.0f64;
            for i in 0..n {
                let l = dist3(self.p(f.verts[i]), self.p(f.verts[(i + 1) % n]));
                if l <= size * EDGE_FLOOR {
                    return Err(SolidFault::ShortEdge { face: fi, edge: i, length: l });
                }
                longest = longest.max(l);
            }
            let av = self.area_vector(f);
            let area = len3(av);
            if area <= size * EDGE_FLOOR * longest {
                return Err(SolidFault::ZeroArea { face: fi, area });
            }
            if n > 3 {
                let nrm = scale3(av, 1.0 / area);
                let mut mean = [0.0; 3];
                for &v in &f.verts {
                    mean = add3(mean, self.p(v));
                }
                let mean = scale3(mean, 1.0 / n as f64);
                let off = f.verts.iter().map(|&v| dot3(nrm, sub3(self.p(v), mean)).abs()).fold(0.0, f64::max);
                // (D: the face's diameter about its mean, at most twice the farthest point.)
                let dd = 2.0 * f.verts.iter().map(|&v| dist3(self.p(v), mean)).fold(0.0, f64::max);
                let tol = unit * (1.0 + n as f64 * dd * dd / area);
                if off > tol {
                    return Err(SolidFault::NotPlanar { face: fi, off, tolerance: tol });
                }
            }
        }
        let edges = self.edges();
        for w in edges.windows(2) {
            if (w[0].0, w[0].1) == (w[1].0, w[1].1) {
                return Err(SolidFault::Open { a: w[0].0, b: w[0].1 });
            }
        }
        for e in &edges {
            if edges.binary_search_by(|x| (x.0, x.1).cmp(&(e.1, e.0))).is_err() {
                return Err(SolidFault::Open { a: e.0, b: e.1 });
            }
        }
        let euler = self.euler();
        let expected = 2 - 2 * i64::from(genus);
        if euler != expected {
            return Err(SolidFault::Euler { euler, expected });
        }
        let volume = self.measures().size.unwrap_or(0.0);
        if volume.is_nan() || volume <= 0.0 {
            return Err(SolidFault::Inward { volume });
        }
        for (fi, f) in self.faces.iter().enumerate() {
            if let Some(ns) = &f.normals {
                let n = norm3(self.area_vector(f));
                for (corner, v) in ns.iter().enumerate() {
                    let cos = dot3(*v, n);
                    if cos.is_nan() || cos <= 0.0 || ns.len() != f.verts.len() {
                        return Err(SolidFault::NormalBehind { face: fi, corner, cos });
                    }
                }
            }
        }
        Ok(())
    }

    /// The faceting of each smooth surface that has a radius: the greatest turn between the
    /// normals of two of its faces that share an edge.
    pub fn rounds(&self) -> Vec<Round> {
        let mut worst = vec![0.0f64; self.surfaces.len()];
        let normal = |f: &Face| norm3(self.area_vector(f));
        let edges = self.edges();
        for e in &edges {
            if e.0 > e.1 {
                continue;
            }
            if let Ok(i) = edges.binary_search_by(|x| (x.0, x.1).cmp(&(e.1, e.0))) {
                let (fa, fb) = (&self.faces[e.2 as usize], &self.faces[edges[i].2 as usize]);
                if fa.surface == fb.surface && self.surfaces[fa.surface as usize].smooth {
                    let c = dot3(normal(fa), normal(fb)).clamp(-1.0, 1.0);
                    let s = &mut worst[fa.surface as usize];
                    *s = s.max(acos(c));
                }
            }
        }
        self.surfaces
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match (s.smooth, s.radius) {
                (true, Some(r)) => Some(Round { surface: i, turn_deg: worst[i] * 180.0 / PI, radius: r }),
                _ => None,
            })
            .collect()
    }

    /// The faces as triangles `(face, [a, b, c])`: a convex face as a fan, any other by
    /// cutting ears in its own plane (the cap's cutter, checked to tile the face; a plain ear
    /// clipper where it refuses).
    pub fn triangles(&self) -> Vec<(u32, [u32; 3])> {
        let mut out = Vec::new();
        for (fi, f) in self.faces.iter().enumerate() {
            let fi = fi as u32;
            let n = f.verts.len();
            let nrm = self.area_vector(f);
            let ax = (0..3).max_by(|&a, &b| nrm[a].abs().total_cmp(&nrm[b].abs())).unwrap_or(2);
            let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
            let sign = if nrm[ax] >= 0.0 { 1.0 } else { -1.0 };
            let q: Vec<Pt> = f.verts.iter().map(|&i| {
                let p = self.p(i);
                [p[u], p[v]]
            }).collect();
            let turn = |a: Pt, b: Pt, c: Pt| sign * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]));
            if (0..n).all(|i| turn(q[i], q[(i + 1) % n], q[(i + 2) % n]) > 0.0) {
                for i in 1..n - 1 {
                    out.push((fi, [f.verts[0], f.verts[i], f.verts[i + 1]]));
                }
                continue;
            }
            // A face that is not convex (a raised figure's cap: up to the build's ceiling of
            // points) is cut by the cap's cutter, whose ears are found from a grid of reflex
            // corners and whose result is checked to tile the face; the plain ear clipper below,
            // which looks at every corner for every ear (n³ at worst: one cap of a slab at detail
            // 101 took 80 s, and every refusal's search met it again in `validate`; review 3,
            // finding 1), is kept only for a face the cutter refuses.
            let ccw: Vec<Pt> = if sign > 0.0 { q.clone() } else { q.iter().map(|p| [p[1], p[0]]).collect() };
            if let Ok(tris) = crate::cap::cut(&ccw, &[(0..n as u32).collect()]) {
                out.extend(tris.into_iter().map(|t| (fi, t.map(|i| f.verts[i as usize]))));
                continue;
            }
            #[cfg(test)]
            CLIPPED.with(|c| c.set(c.get() + 1));
            let mut idx: Vec<usize> = (0..n).collect();
            let mut guard = 0;
            while idx.len() > 3 && guard < n * n {
                guard += 1;
                let m = idx.len();
                let mut cut = None;
                for k in 0..m {
                    let (a, b, c) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
                    if turn(q[a], q[b], q[c]) <= 0.0 {
                        continue;
                    }
                    let inside = idx.iter().any(|&j| j != a && j != b && j != c && turn(q[a], q[b], q[j]) >= 0.0 && turn(q[b], q[c], q[j]) >= 0.0 && turn(q[c], q[a], q[j]) >= 0.0);
                    if !inside {
                        cut = Some(k);
                        break;
                    }
                }
                let k = cut.unwrap_or(0);
                let m = idx.len();
                out.push((fi, [f.verts[idx[(k + m - 1) % m]], f.verts[idx[k]], f.verts[idx[(k + 1) % m]]]));
                idx.remove(k);
            }
            if idx.len() == 3 {
                out.push((fi, [f.verts[idx[0]], f.verts[idx[1]], f.verts[idx[2]]]));
            }
        }
        out
    }

    /// The first two faces found that cross each other (an edge of one passes through the
    /// inside of the other), if any. Two triangles are not compared where a corner of one is a
    /// point of the other's face (the faces meet there by construction), nor two of one face;
    /// faces that touch without crossing, and coplanar overlaps, are not reported. The triangles
    /// are put in a tree of boxes and the pairs whose boxes meet are compared, each once.
    pub fn self_crossing(&self) -> Option<(usize, usize)> {
        self.self_crossing_where(|_, _| true)
    }

    /// As [`Mesh::self_crossing`], comparing only the pairs of faces `compare` takes (a swept
    /// tube's build leaves out pairs its own check has proved apart).
    pub fn self_crossing_where(&self, compare: impl Fn(usize, usize) -> bool) -> Option<(usize, usize)> {
        let tris = self.triangles();
        if tris.is_empty() {
            return None;
        }
        let mut faces_of: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        for (fi, f) in self.faces.iter().enumerate() {
            for &v in &f.verts {
                faces_of[v as usize].push(fi as u32);
            }
        }
        let bb: Vec<(P3, P3)> = tris
            .iter()
            .map(|(_, t)| {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for &i in t {
                    let p = self.p(i);
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                (lo, hi)
            })
            .collect();
        // A tree of boxes over the triangles, split at the median of their middles along the
        // axis where the middles spread farthest, down to leaves of at most 8; pairs are found by
        // descending two branches at once wherever their boxes meet, so each pair of triangles is
        // compared at most once, and the work is near n log n however unlike in size the
        // triangles are. (Split along the node's longest side instead, a helix 10 km across with
        // coils 0.15 m apart and faces a kilometre long was never split by height: every leaf
        // held faces of every coil, and its search compared a billion pairs, 56 s.)
        struct Node {
            lo: P3,
            hi: P3,
            kids: Option<(usize, usize)>,
            tris: std::ops::Range<usize>,
        }
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack = vec![(0usize, tris.len(), usize::MAX, false)];
        while let Some((s, e, parent, right)) = stack.pop() {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            let mut clo = [f64::INFINITY; 3];
            let mut chi = [f64::NEG_INFINITY; 3];
            for &t in &order[s..e] {
                for k in 0..3 {
                    lo[k] = lo[k].min(bb[t].0[k]);
                    hi[k] = hi[k].max(bb[t].1[k]);
                    let c = bb[t].0[k] + bb[t].1[k];
                    clo[k] = clo[k].min(c);
                    chi[k] = chi[k].max(c);
                }
            }
            let id = nodes.len();
            nodes.push(Node { lo, hi, kids: None, tris: s..e });
            if parent != usize::MAX {
                let kids = nodes[parent].kids.get_or_insert((usize::MAX, usize::MAX));
                if right {
                    kids.1 = id;
                } else {
                    kids.0 = id;
                }
            }
            if e - s > 8 {
                let ax = (0..3).max_by(|&x, &y| (chi[x] - clo[x]).total_cmp(&(chi[y] - clo[y]))).unwrap_or(0);
                let mid = (s + e) / 2;
                let centre = |t: usize| bb[t].0[ax] + bb[t].1[ax];
                order[s..e].select_nth_unstable_by(mid - s, |&x, &y| centre(x).total_cmp(&centre(y)));
                stack.push((mid, e, id, true));
                stack.push((s, mid, id, false));
            }
        }
        let meet = |a: &Node, b: &Node| (0..3).all(|k| a.lo[k] <= b.hi[k] && b.lo[k] <= a.hi[k]);
        let test = |i: usize, j: usize| -> Option<(usize, usize)> {
            let ((fa, ta), (fb, tb)) = (tris[i], tris[j]);
            if fa == fb || ta.iter().any(|v| tb.contains(v)) || !compare(fa as usize, fb as usize) {
                return None;
            }
            // (A triangle with a corner on the other's face: the faces meet there.)
            let on = |t: &[u32; 3], f: u32| t.iter().any(|&v| faces_of[v as usize].binary_search(&f).is_ok());
            if on(&ta, fb) || on(&tb, fa) {
                return None;
            }
            let (la, ha) = bb[i];
            let (lb, hb) = bb[j];
            if (0..3).any(|q| ha[q] < lb[q] || hb[q] < la[q]) {
                return None;
            }
            if triangles_cross(ta.map(|v| self.p(v)), tb.map(|v| self.p(v))) {
                let (fa, fb) = (fa as usize, fb as usize);
                return Some((fa.min(fb), fa.max(fb)));
            }
            None
        };
        let mut pairs = vec![(0usize, 0usize)];
        while let Some((a, b)) = pairs.pop() {
            let (na, nb) = (&nodes[a], &nodes[b]);
            if a != b && !meet(na, nb) {
                continue;
            }
            match (na.kids, nb.kids) {
                (None, None) => {
                    for (x, &i) in order[na.tris.clone()].iter().enumerate() {
                        let from = if a == b { x + 1 } else { 0 };
                        for &j in &order[nb.tris.clone()][from..] {
                            if let Some(found) = test(i, j) {
                                return Some(found);
                            }
                        }
                    }
                }
                _ if a == b => {
                    let (l, r) = na.kids.expect("a branch");
                    pairs.extend([(l, l), (r, r), (l, r)]);
                }
                (Some((l, r)), _) if nb.kids.is_none() || na.tris.len() >= nb.tris.len() => pairs.extend([(l, b), (r, b)]),
                (_, Some((l, r))) => pairs.extend([(a, l), (a, r)]),
                (Some((l, r)), None) => pairs.extend([(l, b), (r, b)]),
            }
        }
        None
    }

    /// The distance from `p` to the mesh's surface.
    pub fn distance(&self, p: P3) -> f64 {
        self.triangles().iter().map(|(_, t)| point_triangle(p, t.map(|v| self.p(v)))).fold(f64::INFINITY, f64::min)
    }

    /// Whether `p` is inside the solid: by the winding number (the solid angle the surface
    /// subtends at `p`, over 4π), which is 1 inside and 0 outside.
    pub fn contains(&self, p: P3) -> bool {
        let mut w = 0.0;
        for (_, t) in self.triangles() {
            let [a, b, c] = t.map(|v| sub3(self.p(v), p));
            let (la, lb, lc) = (len3(a), len3(b), len3(c));
            let num = dot3(a, cross3(b, c));
            let den = la * lb * lc + dot3(a, b) * lc + dot3(a, c) * lb + dot3(b, c) * la;
            w += 2.0 * atan2(num, den);
        }
        w / (4.0 * PI) > 0.5
    }

    /// The bodies of the mesh: its faces joined by the points they share (by index), each body's
    /// faces in order, the bodies in the order of their first faces.
    pub fn bodies(&self) -> Vec<Vec<usize>> {
        fn root(p: &mut [usize], mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        let mut parent: Vec<usize> = (0..self.points.len()).collect();
        for f in &self.faces {
            for w in f.verts.windows(2) {
                let (a, b) = (root(&mut parent, w[0] as usize), root(&mut parent, w[1] as usize));
                parent[a] = b;
            }
        }
        let mut of_root: Vec<usize> = vec![usize::MAX; self.points.len()];
        let mut out: Vec<Vec<usize>> = Vec::new();
        for (fi, f) in self.faces.iter().enumerate() {
            let Some(&v) = f.verts.first() else { continue };
            let r = root(&mut parent, v as usize);
            if of_root[r] == usize::MAX {
                of_root[r] = out.len();
                out.push(Vec::new());
            }
            out[of_root[r]].push(fi);
        }
        out
    }

    /// Rule 4 of [`Mesh::face_turned_in`]: the first face of the first body turned inside out
    /// where it sits, if any; counts the bodies, those it could not judge and the first that
    /// overlaps another into `out`.
    fn body_turned(&self, cut: &[(u32, [u32; 3])], out: &mut Folds) -> Option<usize> {
        let bodies = self.bodies();
        out.bodies = bodies.len();
        let mut body_of = vec![0usize; self.faces.len()];
        for (b, fs) in bodies.iter().enumerate() {
            fs.iter().for_each(|&f| body_of[f] = b);
        }
        let mut tris_of: Vec<Vec<Sharp>> = (0..bodies.len()).map(|_| Vec::new()).collect();
        for (f, t) in cut {
            tris_of[body_of[*f as usize]].push(Sharp::of(t.map(|v| self.p(v))));
        }
        for (b, mine) in tris_of.iter().enumerate() {
            let first = bodies[b][0];
            let Some(o) = mine.first().map(|t| t.p[0]) else {
                out.bodies_unjudged += 1;
                out.first_unjudged_body.get_or_insert(first);
                continue;
            };
            // Its signed volume (six times): each triangle's share `(p_k − o) · n`, its normal
            // `n` taken across its widest corner `k` (from its own edges, the shorter two: a
            // sliver's two long edges would make the permanent their product, not its area's
            // size), and a true bound on its rounding: each triple product of differences within
            // ROUND of its permanent, and the sum's additions an ε each of the permanents' sum.
            let (mut v6, mut perm) = (0.0, 0.0);
            for t in mine {
                let a = sub3(t.p[t.k], o);
                v6 += dot3(a, t.n);
                perm += dot_abs(a, t.np);
            }
            let err = (ROUND + mine.len() as f64 * f64::EPSILON) * perm;
            if v6.is_nan() || v6.abs() <= err {
                out.bodies_unjudged += 1;
                out.first_unjudged_body.get_or_insert(first);
                continue;
            }
            let own = if v6 > 0.0 { 1 } else { -1 };
            // The winding number of the other bodies at a point of this one: at the centroid of
            // one of its largest triangles that lies off their surfaces (a body that touches
            // another has some on it), read where it is within a quarter of a whole number. A
            // point is on a triangle (in it, or on its edge) where the triple product is within
            // its rounding of 0 and the denominator not past its own (the solid angle there is
            // ±2π by the sign of a zero, so the point is not read).
            let around = if bodies.len() == 1 {
                Some(0)
            } else {
                let mut by_area: Vec<&Sharp> = mine.iter().collect();
                by_area.sort_by(|x, y| y.a2.total_cmp(&x.a2));
                by_area.iter().take(BODY_POINTS).find_map(|t| {
                    let g = scale3(add3(add3(t.p[0], t.p[1]), t.p[2]), 1.0 / 3.0);
                    let mut w = 0.0;
                    for (f, t) in cut {
                        if body_of[*f as usize] != b {
                            let [a, b, c] = t.map(|v| sub3(self.p(v), g));
                            let (la, lb, lc) = (len3(a), len3(b), len3(c));
                            let num = dot3(a, cross3(b, c));
                            let den = la * lb * lc + dot3(a, b) * lc + dot3(a, c) * lb + dot3(b, c) * la;
                            if num.abs() <= ROUND * dot_abs(a, cross_perm(b, c)) && den <= 4.0 * ROUND * la * lb * lc {
                                return None;
                            }
                            w += 2.0 * atan2(num, den);
                        }
                    }
                    let w = w / (4.0 * PI);
                    let k = floor(w + 0.5);
                    ((w - k).abs() < 0.25).then_some(k as i64)
                })
            };
            let Some(w) = around else {
                out.bodies_unjudged += 1;
                out.first_unjudged_body.get_or_insert(first);
                continue;
            };
            // Inside it the winding number is the other bodies' and its own: below 0, it is
            // turned inside out (outside everything, or in a cavity wound the wrong way); over
            // 1, it overlaps another body (a ball in a ball, both outward), which is not a fold.
            if w + own < 0 {
                return Some(first);
            }
            if w + own > 1 {
                out.overlapping.get_or_insert(first);
            }
        }
        None
    }

    /// Whether a face is turned in (the fold check).
    ///
    /// A face is **turned in** when any of these holds (the first found is named):
    ///
    /// 1. **An edge run the same way by two faces** (in a closed mesh wound one way, every edge
    ///    is run once each way): of the faces on such edges, the one with the most of them (the
    ///    lowest index at a tie). This finds one face of a closed box reversed, which the winding
    ///    number below cannot: a reversed face leaves that field jumping by one across it, as at
    ///    every face, and only spreads the error over the inside.
    /// 2. **A triangle the face is cut into ([`Mesh::triangles`]) turned against the face**: the
    ///    product of the triangle's normal and the face's area vector negative past a true
    ///    bound on its rounding ([`ROUND`] and the fan's sums times the products' permanents). A
    ///    triangle whose normal is within its rounding of nothing (a fan's triangle across a
    ///    point on an edge) is passed: it has no side.
    /// 3. **A normal given at a corner at or behind the face's plane** (its cosine with the face's
    ///    unit normal at most 0, as [`Mesh::validate`] holds).
    /// 4. **A body turned inside out where it sits** (a body: faces joined by the points they
    ///    share, [`Mesh::bodies`]): its signed volume, decided past a true bound on its rounding,
    ///    gives its own sign (+1 wound outward, −1 inward), and the winding number of the other
    ///    bodies at a point of it (the centroid of one of its [`BODY_POINTS`] largest triangles
    ///    that lies off their surfaces) says what it sits in; inside it the two add up to the
    ///    winding number, and below 0 the body is turned (its first face is named). So a cavity
    ///    (a body wound inward inside another) is sound, and a body inside out is found whatever
    ///    it sits in and however many faces the mesh has. A body whose volume is within its
    ///    rounding of 0, or none of whose points is read, is counted in
    ///    [`Folds::bodies_unjudged`]. A body inside another wound the same way (the sum over 1:
    ///    two balls one in the other, both outward) **overlaps** it: named in
    ///    [`Folds::overlapping`], not a fold and not in the verdict (a build of one thing has no
    ///    two bodies that overlap, and its own checks say so; the fold check says only where).
    ///
    /// And beside them **the faces that cross** ([`Mesh::self_crossing`]), in [`Folds::crossing`].
    /// Rules 1 to 4 and the crossing are the verdict ([`Folds::holds`]): each reads every face,
    /// and each sign it decides is decided past a true bound on its rounding.
    ///
    /// **A diagnostic, never a verdict: the face's front is not outside** ([`Folds::front_inside`]):
    /// the winding number at a point just off the face's front is not 0 (outside a solid it is 0;
    /// inside one 1; inside a body wound inside out −1). It is counted as the signed crossings of
    /// a ray from the point to past the mesh (+1 through a triangle from its back to its front,
    /// −1 the other way). Being sampled on a large mesh, it can pass a face it did not ask; it
    /// sees a lobe turned inside out within one body (a section crossing itself at a point),
    /// which rule 4 reads as one body.
    ///
    /// **The diagnostic is measured alike at any size and any proportion** (a cylinder 1e8 times longer
    /// than wide; a wire 1e-4 thick wound 1e4 wide; a stair 1e8 times taller than deep). Every
    /// test in it is a sign: of a point's offset from a triangle's nearest corner against the
    /// triangle's normal (taken across its widest corner), of the ray against an edge, or, seen
    /// along a triangle's normal, of each end of the ray against an edge's line or of a corner
    /// against the ray's line (so that a ray near a triangle's plane and beside it is decided to
    /// miss it), each
    /// a product of differences of nearby points, and each is decided only past a bound on its
    /// rounding ([`ROUND`] times the permanent of its products: a sliver's normal rounds with
    /// its two edges' lengths, not with its area), so that a sliver's or a far triangle's test is
    /// as sure as a fat near one's. (The winding number as a sum of solid angles, by the
    /// triple product, read a cylinder 1e-4 wide and 1e4 tall as 0.52 a hair outside its side;
    /// mapping the mesh into its box, or into one face's frame, made some other part a sliver.)
    /// The point is the face's largest triangle's centroid moved along its unit normal by the
    /// **step** `h = min(r / 1000, d / 2)`, `r` being that triangle's inradius and `d` the
    /// distance along the normal to the nearest other triangle the normal may meet (none: no
    /// limit), so the point stays over the face and short of any other surface, on a thin wall
    /// or in a narrow gap alike. The ray goes in the first of six fixed directions ([`RAYS`])
    /// whose every meeting with a triangle is decided.
    ///
    /// **The least face it judges:** a face is judged when its largest triangle has an area, the
    /// point is decided to be in front of that triangle (rounding of the point, about `ε` times
    /// the size of its coordinates, did not put it on or behind it: so the step is more than
    /// that) and one of the six rays is decided at every triangle. A face not judged is counted
    /// in [`Folds::unjudged`] and the first is named, never passed in silence. The diagnostic
    /// asks the whole surface for each face, so a mesh of more than [`TURNED_IN_FACES`] faces is
    /// asked at that many spread evenly through it ([`Folds::asked`]); rules 1 to 4 read every
    /// face. For tests and checks, not for every build: the diagnostic costs about
    /// `asked × triangles × 2`, rule 4 about `bodies × BODY_POINTS × triangles` where there is
    /// more than one body.
    pub fn face_turned_in(&self) -> Folds {
        let mut out = Folds::default();
        // Rule 1: an edge run the same way twice.
        let edges = self.edges();
        let mut same = vec![0u32; self.faces.len()];
        for w in edges.windows(2) {
            if (w[0].0, w[0].1) == (w[1].0, w[1].1) {
                same[w[0].2 as usize] += 1;
                same[w[1].2 as usize] += 1;
            }
        }
        if let Some((fi, _)) = same.iter().enumerate().filter(|(_, n)| **n > 0).max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0))) {
            out.turned_in = Some(fi);
            return out;
        }
        let cut = self.triangles();
        // Rule 2: a triangle turned against its face, decided past a true bound on the rounding
        // of the two normals. (A triangle with no area past rounding, as a fan across a point on
        // an edge makes, has no side to turn: its cross product is all rounding, and passes.)
        for (fi, t) in &cut {
            let [a, b, c] = t.map(|v| self.p(v));
            let face = &self.faces[*fi as usize];
            let (e1, e2) = (sub3(b, a), sub3(c, a));
            let (n, np) = (cross3(e1, e2), cross_perm(e1, e2));
            let (f, fp) = (self.area_vector(face), self.area_perm(face));
            // The bound, with u = ε / 2 (see ROUND): each component of n is within 4u of np's
            // (a cross product of differences). The face's area vector f is half a sum of its
            // fan's k − 2 cross products (k its corners), each within 4u of its permanent, and
            // the k − 3 additions add at most (k − 3) u of the sum of those permanents: so f is
            // within (k + 1) u of fp, componentwise. Then n · f is within
            //   Σ |n_i| (k + 1) u fp_i + Σ |f_i| 4u np_i + 3u Σ |n_i f_i|   (its three products
            //   and two additions), and |n_i| ≤ np_i:
            // under (k + 4) u np · fp + 4u |f| · np, to terms in u². (ROUND + k ε) = (32 + 2k) u
            // times both is a true bound with room. A triangle whose normal is all rounding (a
            // fan's triangle across a point on an edge, np the size of its edges' product and n
            // within 4u of it) is never decided turned.
            let err = (ROUND + face.verts.len() as f64 * f64::EPSILON) * (dot3(np, fp) + dot_abs(f, np));
            if dot3(n, f) < -err {
                out.turned_in = Some(*fi as usize);
                return out;
            }
        }
        // Rule 3: a corner's normal behind its face.
        for (fi, f) in self.faces.iter().enumerate() {
            if let Some(ns) = &f.normals {
                let n = norm3(self.area_vector(f));
                if ns.iter().any(|q| {
                    let c = dot3(*q, n);
                    c.is_nan() || c <= 0.0
                }) {
                    out.turned_in = Some(fi);
                    return out;
                }
            }
        }
        // The faces that cross (a tree of boxes).
        out.crossing = self.self_crossing();
        // Rule 4: every body the right way out where it sits.
        if let Some(fi) = self.body_turned(&cut, &mut out) {
            out.turned_in = Some(fi);
            return out;
        }
        // The diagnostic (never a verdict): the front of a face is outside, at faces sampled.
        let tris: Vec<Sharp> = cut.iter().map(|(_, t)| Sharp::of(t.map(|v| self.p(v)))).collect();
        let mut own: Vec<Vec<usize>> = vec![Vec::new(); self.faces.len()];
        for (i, (fi, _)) in cut.iter().enumerate() {
            own[*fi as usize].push(i);
        }
        // Conservative AABB tree over `tris`: each ray segment tests only triangles whose padded
        // box it meets (margin `1e-7 * scale + 1e-12` >> `ROUND`), giving the exact same verdict
        // and diagnostic as a full scan at O(log n) per ray.
        struct RayNode {
            lo: P3,
            hi: P3,
            kids: Option<(usize, usize)>,
            tris: std::ops::Range<usize>,
        }
        let bb: Vec<(P3, P3)> = tris
            .iter()
            .map(|t| {
                let mut lo = t.p[0];
                let mut hi = t.p[0];
                for p in &t.p[1..] {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                (lo, hi)
            })
            .collect();
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes: Vec<RayNode> = Vec::new();
        if !tris.is_empty() {
            let mut build_stack = vec![(0usize, tris.len(), usize::MAX, false)];
            while let Some((s, e, parent, right)) = build_stack.pop() {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                let mut clo = [f64::INFINITY; 3];
                let mut chi = [f64::NEG_INFINITY; 3];
                for &t in &order[s..e] {
                    for k in 0..3 {
                        lo[k] = lo[k].min(bb[t].0[k]);
                        hi[k] = hi[k].max(bb[t].1[k]);
                        let c = bb[t].0[k] + bb[t].1[k];
                        clo[k] = clo[k].min(c);
                        chi[k] = chi[k].max(c);
                    }
                }
                let id = nodes.len();
                nodes.push(RayNode { lo, hi, kids: None, tris: s..e });
                if parent != usize::MAX {
                    let kids = nodes[parent].kids.get_or_insert((usize::MAX, usize::MAX));
                    if right {
                        kids.1 = id;
                    } else {
                        kids.0 = id;
                    }
                }
                if e - s > 8 {
                    let ax = (0..3).max_by(|&x, &y| (chi[x] - clo[x]).total_cmp(&(chi[y] - clo[y]))).unwrap_or(0);
                    let mid = (s + e) / 2;
                    let centre = |t: usize| bb[t].0[ax] + bb[t].1[ax];
                    order[s..e].select_nth_unstable_by(mid - s, |&x, &y| centre(x).total_cmp(&centre(y)));
                    build_stack.push((mid, e, id, true));
                    build_stack.push((s, mid, id, false));
                }
            }
        }
        let seg_hits_box = |o: P3, f: P3, d: P3, lo: P3, hi: P3| -> bool {
            let (mut t0, mut t1) = (0.0f64, 1.0f64);
            for k in 0..3 {
                let mag = lo[k].abs().max(hi[k].abs()).max(o[k].abs()).max(f[k].abs());
                let pad = 1e-7 * mag + 1e-12;
                let (b0, b1) = (lo[k] - pad, hi[k] + pad);
                if d[k].abs() <= 1e-30 * pad.max(1.0) {
                    if o[k] < b0 || o[k] > b1 {
                        return false;
                    }
                } else {
                    let inv = 1.0 / d[k];
                    let mut a = (b0 - o[k]) * inv;
                    let mut b = (b1 - o[k]) * inv;
                    if !a.is_finite() || !b.is_finite() {
                        continue;
                    }
                    if a > b {
                        std::mem::swap(&mut a, &mut b);
                    }
                    t0 = t0.max(a);
                    t1 = t1.min(b);
                    if t0 > t1 {
                        return false;
                    }
                }
            }
            true
        };
        let mut ray_stack: Vec<usize> = Vec::with_capacity(64);
        let span = self.size();
        let step = self.faces.len().div_ceil(TURNED_IN_FACES).max(1);
        for fi in (0..self.faces.len()).step_by(step) {
            out.asked += 1;
            // The face's largest triangle.
            let Some(&k) = own[fi].iter().filter(|&&k| tris[k].a2 > 0.0).max_by(|&&a, &&b| tris[a].a2.total_cmp(&tris[b].a2)) else {
                out.unjudged += 1;
                out.first_unjudged.get_or_insert(fi);
                continue;
            };
            let t = &tris[k];
            let n = scale3(t.n, 1.0 / t.a2);
            let g = scale3(add3(add3(t.p[0], t.p[1]), t.p[2]), 1.0 / 3.0);
            let r = t.a2 / (dist3(t.p[0], t.p[1]) + dist3(t.p[1], t.p[2]) + dist3(t.p[2], t.p[0]));
            // The nearest other surface ahead (a triangle the ray may meet, as near as it may be).
            let reach = 2.0 * span + 1.0;
            let ahead = add3(g, scale3(n, reach));
            let ahead_d = sub3(ahead, g);
            let mut d = f64::INFINITY;
            if !nodes.is_empty() {
                ray_stack.clear();
                ray_stack.push(0);
                while let Some(nid) = ray_stack.pop() {
                    let node = &nodes[nid];
                    if !seg_hits_box(g, ahead, ahead_d, node.lo, node.hi) {
                        continue;
                    }
                    if let Some((a, b)) = node.kids {
                        ray_stack.push(a);
                        ray_stack.push(b);
                    } else {
                        for &j in &order[node.tris.clone()] {
                            if cut[j].0 as usize != fi && seg_hits_box(g, ahead, ahead_d, bb[j].0, bb[j].1) {
                                if let Some(x) = tris[j].meets_at(g, ahead, n) {
                                    d = d.min(x);
                                }
                            }
                        }
                    }
                }
            }
            let h = (1e-3 * r).min(0.5 * d);
            let q = add3(g, scale3(n, h));
            // (Rounding may not have put the point behind its own face.)
            if h.is_nan() || h <= 0.0 || t.side(q) != 1 {
                out.unjudged += 1;
                out.first_unjudged.get_or_insert(fi);
                continue;
            }
            let far = 2.0 * (span + h) + 1.0;
            let w = RAYS.iter().find_map(|dir| {
                let f = add3(q, scale3(norm3(*dir), far));
                let fd = sub3(f, q);
                let mut sum = 0i32;
                if !nodes.is_empty() {
                    ray_stack.clear();
                    ray_stack.push(0);
                    while let Some(nid) = ray_stack.pop() {
                        let node = &nodes[nid];
                        if !seg_hits_box(q, f, fd, node.lo, node.hi) {
                            continue;
                        }
                        if let Some((a, b)) = node.kids {
                            ray_stack.push(a);
                            ray_stack.push(b);
                        } else {
                            for &j in &order[node.tris.clone()] {
                                if seg_hits_box(q, f, fd, bb[j].0, bb[j].1) {
                                    sum += tris[j].crossing(q, f)?;
                                }
                            }
                        }
                    }
                }
                Some(sum)
            });
            match w {
                None => {
                    out.unjudged += 1;
                    out.first_unjudged.get_or_insert(fi);
                }
                Some(0) => {}
                Some(_) => {
                    out.front_inside = Some(fi);
                    return out;
                }
            }
        }
        out
    }
}

/// The directions [`Mesh::face_turned_in`] casts its rays in, in turn, until one meets every
/// triangle in a way the orientation tests decide (none along an axis or a diagonal, where
/// built forms put their edges).
const RAYS: [P3; 6] = [
    [0.267, 0.534, 0.802],
    [-0.613, 0.351, 0.707],
    [0.389, -0.784, 0.484],
    [-0.155, -0.452, -0.878],
    [0.913, 0.129, -0.387],
    [-0.701, -0.612, 0.366],
];

/// The bound on a sign's rounding, as a share of its permanent (the same sum with every product
/// taken in absolute value). Every sign the fold check reads is a sum of products of
/// differences of the mesh's points: a triple product `a · (b × c)`, or a product of two cross
/// products `(a × b) · (c × d)`. With `u = ε / 2` (each operation's rounding, relative to its
/// result):
///
/// - a difference of two points is within `u` of itself;
/// - a cross product's component `a_y b_z − a_z b_y`, of two such differences, is within
///   `4u` of its permanent `|a_y b_z| + |a_z b_y|` ([`cross_perm`]): `u` from each difference
///   and `u` from each product, on each of its two products, and `u` from the subtraction;
/// - a triple product `Σ a_i (b × c)_i` is then within `(u + 4u + u) Σ |a_i| perm_i` from its
///   terms and `2u` of it from its two additions: `8u = 4ε` times `Σ |a_i| perm_i`
///   ([`dot_abs`]);
/// - a product of two cross products, within `(4u + 4u + u + 2u) = 11u` (5.5 ε) times the
///   product of their permanents.
///
/// So 16 ε (32 u) is a true bound on either, with room for the terms in `u²` and for the
/// rounding of the permanents themselves (each within `4u` of its own). It is not one when
/// taken from the lengths of a sliver's normal (16 ε times its length and the others'): that
/// normal is mostly rounding, which goes with its two edges' lengths, not with its area.
const ROUND: f64 = 16.0 * f64::EPSILON;

/// The permanent of the cross product `a × b`: each component's two products in absolute value.
/// It is no less than the component, and [`ROUND`] times it bounds the component's rounding.
fn cross_perm(a: P3, b: P3) -> P3 {
    [(a[1] * b[2]).abs() + (a[2] * b[1]).abs(), (a[2] * b[0]).abs() + (a[0] * b[2]).abs(), (a[0] * b[1]).abs() + (a[1] * b[0]).abs()]
}

/// `Σ |a_i| b_i`, for `b` of absolute values (a permanent).
fn dot_abs(a: P3, b: P3) -> f64 {
    a[0].abs() * b[0] + a[1].abs() * b[1] + a[2].abs() * b[2]
}

/// The sign of `v` past its rounding bound `err`: 1, −1, or 0 within it.
fn sign_past(v: f64, err: f64) -> i32 {
    if v > err {
        1
    } else if v < -err {
        -1
    } else {
        0
    }
}

/// A triangle as [`Mesh::face_turned_in`] reads it: its corners and its normal (twice its area
/// along its unit normal) taken across its widest corner, whose two edges are the least
/// parallel. Every test on it is a product of an offset from its nearest corner with that
/// normal or with an edge (each a difference of nearby points, so as good as exact), decided
/// only past a bound on its rounding: of a sliver's two long edges, nearly parallel, the
/// cross product is mostly rounding, and so was its share of a winding number taken by the
/// plain triple product (a cylinder 1e-4 wide and 1e4 tall read 0.52 a hair outside its side).
pub(crate) struct Sharp {
    p: [P3; 3],
    /// The corner its normal is taken across.
    k: usize,
    n: P3,
    /// The permanent of its normal's cross product ([`cross_perm`]): what bounds the normal's
    /// rounding, which on a sliver is far more than its area.
    np: P3,
    /// Twice its area.
    a2: f64,
}

impl Sharp {
    pub(crate) fn of(p: [P3; 3]) -> Self {
        // The longest edge runs from corner i to i + 1; the widest corner is across from it.
        let i = (0..3).max_by(|&a, &b| dist3(p[a], p[(a + 1) % 3]).total_cmp(&dist3(p[b], p[(b + 1) % 3]))).unwrap_or(0);
        let k = (i + 2) % 3;
        let (e1, e2) = (sub3(p[(k + 1) % 3], p[k]), sub3(p[(k + 2) % 3], p[k]));
        let n = cross3(e1, e2);
        let a2 = len3(n);
        Sharp { p, k, n, np: cross_perm(e1, e2), a2: if a2.is_finite() { a2 } else { 0.0 } }
    }

    /// The corner its normal is taken across (its two edges from there make the normal).
    #[cfg(test)]
    pub(crate) fn widest(&self) -> usize {
        self.k
    }

    /// Which corner is nearest `x`.
    pub(crate) fn nearest_index(&self, x: P3) -> usize {
        let d = self.p.map(|c| dist3(c, x));
        if d[0] <= d[1] && d[0] <= d[2] {
            0
        } else if d[1] <= d[2] {
            1
        } else {
            2
        }
    }

    /// The corner nearest `x`.
    fn nearest(&self, x: P3) -> P3 {
        self.p[self.nearest_index(x)]
    }

    /// Which side of the triangle's plane `x` is on: 1 its front, −1 its back, 0 within the
    /// rounding of the test.
    pub(crate) fn side(&self, x: P3) -> i32 {
        let o = sub3(x, self.nearest(x));
        sign_past(dot3(self.n, o), ROUND * dot_abs(o, self.np))
    }

    /// The signs of the segment `q`-`f` against the triangle's three edges (all one sign: the
    /// segment's line passes through the triangle; two opposite: it passes beside it).
    fn edges(&self, q: P3, f: P3) -> [i32; 3] {
        let dir = sub3(f, q);
        [0, 1, 2].map(|i| {
            let (a, b) = (self.p[i], self.p[(i + 1) % 3]);
            let e = sub3(b, a);
            let o = sub3(if dist3(a, q) <= dist3(b, q) { a } else { b }, q);
            sign_past(dot3(dir, cross3(o, e)), ROUND * dot_abs(dir, cross_perm(o, e)))
        })
    }

    /// How the segment from `q` to `f` passes the triangle: `Some(1)` through it from its back to
    /// its front, `Some(-1)` the other way, `Some(0)` not through it, `None` when the tests
    /// cannot tell (it passes within rounding of an edge, a corner or the plane).
    fn crossing(&self, q: P3, f: P3) -> Option<i32> {
        if self.a2 <= 0.0 {
            return Some(0);
        }
        let (sq, sf) = (self.side(q), self.side(f));
        // (Both ends on one side; or both in its plane, where the segment cannot pass from one
        // side to the other.)
        if sq == sf {
            return Some(0);
        }
        let s = self.edges(q, f);
        if s.contains(&1) && s.contains(&-1) {
            return Some(0);
        }
        let through = sq != 0 && sf == -sq && s[0] != 0 && s.iter().all(|x| *x == s[0]);
        if through {
            Some(sf)
        } else if self.beside(q, f) {
            Some(0)
        } else {
            None
        }
    }

    /// Whether the segment from `q` to `f` is decided to pass beside the triangle, as seen along
    /// the triangle's normal: both its ends outside one edge (each end's side of the plane
    /// through that edge square to the triangle), or the three corners on one side of the
    /// segment's line, each past rounding. Seen so, a triangle and a segment that meet overlap,
    /// and two convex figures in a plane that do not overlap are parted by a line along an edge
    /// of one of them, so then the segment meets no point of the triangle. This
    /// decides a segment that runs near or in the triangle's plane, where the tests against the
    /// segment's own line are all rounding: the ray along a stair side's normal, from a centroid
    /// that rounding puts a hair off a tread's plane, beside that tread.
    fn beside(&self, q: P3, f: P3) -> bool {
        (0..3).any(|i| {
            let (a, b) = (self.p[i], self.p[(i + 1) % 3]);
            let e = sub3(b, a);
            let out = |x: P3| {
                let o = sub3(x, if dist3(a, x) <= dist3(b, x) { a } else { b });
                sign_past(dot3(self.n, cross3(e, o)), ROUND * dot3(self.np, cross_perm(e, o))) == -1
            };
            out(q) && out(f)
        }) || {
            // (Or all three corners on one side of the segment's line, as seen along the normal.)
            let dir = sub3(f, q);
            let s = self.p.map(|c| {
                let o = sub3(c, q);
                sign_past(dot3(self.n, cross3(dir, o)), ROUND * dot3(self.np, cross_perm(dir, o)))
            });
            s[0] != 0 && s.iter().all(|x| *x == s[0])
        }
    }

    /// Where the ray from `o` along the unit `dir` (to `f`, past the mesh) may meet the
    /// triangle, as a distance along it: wherever it does, or might within rounding, meet it.
    fn meets_at(&self, o: P3, f: P3, dir: P3) -> Option<f64> {
        if self.a2 <= 0.0 {
            return None;
        }
        let (so, sf) = (self.side(o), self.side(f));
        // (A ray in the triangle's plane runs along it and never meets it: a stair's side, cut
        // into triangles, has centroids on the planes of its treads. One that rounding puts a
        // hair off that plane, beside the tread, passes it too.)
        if so == sf {
            return None;
        }
        let s = self.edges(o, f);
        if (s.contains(&1) && s.contains(&-1)) || self.beside(o, f) {
            return None;
        }
        let along = dot3(self.n, dir);
        let x = if along != 0.0 { dot3(self.n, sub3(self.nearest(o), o)) / along } else { 0.0 };
        Some(x.max(0.0))
    }
}

/// What [`Mesh::face_turned_in`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Folds {
    /// The first face found turned in by rules 1 to 4 (the check stops there).
    pub turned_in: Option<usize>,
    /// The first two faces found to cross ([`Mesh::self_crossing`]).
    pub crossing: Option<(usize, usize)>,
    /// How many bodies rule 4 read.
    pub bodies: usize,
    /// How many of those it could not judge (a volume within its rounding of 0, or no point of
    /// it off the other bodies' surfaces).
    pub bodies_unjudged: usize,
    /// The first face of the first such body.
    pub first_unjudged_body: Option<usize>,
    /// The first face of the first body found inside another wound the same way: the two
    /// overlap (a ball in a ball, both outward). Not a fold, and not in [`Folds::holds`].
    pub overlapping: Option<usize>,
    /// The diagnostic's finding: the first face asked whose front is not outside (never a
    /// verdict: not in [`Folds::holds`]).
    pub front_inside: Option<usize>,
    /// How many faces the diagnostic asked the winding number about, up to [`TURNED_IN_FACES`].
    pub asked: usize,
    /// How many of those the diagnostic could not judge (a largest triangle with no area, a point that
    /// rounding left on or behind its own face, or no ray whose every meeting the tests decide).
    pub unjudged: usize,
    /// The first face not judged.
    pub first_unjudged: Option<usize>,
}

impl Folds {
    /// The verdict: no face turned in, no two faces crossing, and every body judged (the
    /// diagnostic's findings and an overlap are not in it).
    pub fn holds(&self) -> bool {
        self.turned_in.is_none() && self.crossing.is_none() && self.bodies_unjudged == 0
    }

    /// The diagnostic found nothing: every face it asked judged and none with its front inside
    /// (what the tests of whole tables hold beside the verdict).
    pub fn diagnostic_clean(&self) -> bool {
        self.front_inside.is_none() && self.unjudged == 0
    }
}

/// How many of a body's largest triangles [`Mesh::face_turned_in`]'s rule 4 tries for a point
/// off the other bodies' surfaces.
pub const BODY_POINTS: usize = 8;

/// The most faces [`Mesh::face_turned_in`]'s diagnostic asks the winding number about.
pub const TURNED_IN_FACES: usize = 2_000;

/// `(b − a) · ((c − a) × (d − a))`: positive when `d` is on the side of the plane `a b c` its
/// normal (counter-clockwise) points to.
fn orient3(a: P3, b: P3, c: P3, d: P3) -> f64 {
    dot3(sub3(b, a), cross3(sub3(c, a), sub3(d, a)))
}

/// The sign of [`orient3`]: 1 or −1 where it is past its rounding (about `16 ε |b − a| |c − a|
/// |d − a|`: each of its products rounds by a few ε of their size), 0 where it is within it (the
/// four points as good as coplanar: on a very flat solid, triangles that do not cross would
/// otherwise be read as crossing by rounding).
fn orient_sign(a: P3, b: P3, c: P3, d: P3) -> i32 {
    let o = orient3(a, b, c, d);
    let err = 16.0 * f64::EPSILON * len3(sub3(b, a)) * len3(sub3(c, a)) * len3(sub3(d, a));
    if o > err {
        1
    } else if o < -err {
        -1
    } else {
        0
    }
}

/// Whether the segment `p`-`q` passes through the inside of the triangle `t` (strictly, past
/// rounding: a segment that touches the triangle, or one as good as in its plane, does not).
fn segment_crosses(p: P3, q: P3, t: [P3; 3]) -> bool {
    let (o1, o2) = (orient_sign(t[0], t[1], t[2], p), orient_sign(t[0], t[1], t[2], q));
    if o1 * o2 != -1 {
        return false;
    }
    let s = [orient_sign(p, q, t[0], t[1]), orient_sign(p, q, t[1], t[2]), orient_sign(p, q, t[2], t[0])];
    s.iter().all(|x| *x == 1) || s.iter().all(|x| *x == -1)
}

/// Whether two triangles cross: an edge of either passes through the other.
fn triangles_cross(a: [P3; 3], b: [P3; 3]) -> bool {
    (0..3).any(|i| segment_crosses(a[i], a[(i + 1) % 3], b)) || (0..3).any(|i| segment_crosses(b[i], b[(i + 1) % 3], a))
}

/// The distance from `p` to the triangle `t`.
fn point_triangle(p: P3, t: [P3; 3]) -> f64 {
    let n = cross3(sub3(t[1], t[0]), sub3(t[2], t[0]));
    let nn = dot3(n, n);
    if nn > 0.0 {
        // Inside the triangle's prism: the distance to its plane.
        let inside = (0..3).all(|i| dot3(cross3(sub3(t[(i + 1) % 3], t[i]), sub3(p, t[i])), n) >= 0.0);
        if inside {
            return dot3(sub3(p, t[0]), n).abs() / nn.sqrt();
        }
    }
    (0..3).map(|i| seg_dist(p, t[i], t[(i + 1) % 3])).fold(f64::INFINITY, f64::min)
}

fn seg_dist(p: P3, a: P3, b: P3) -> f64 {
    let d = sub3(b, a);
    let l2 = dot3(d, d);
    let u = if l2 > 0.0 { (dot3(sub3(p, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist3(p, add3(a, scale3(d, u)))
}
