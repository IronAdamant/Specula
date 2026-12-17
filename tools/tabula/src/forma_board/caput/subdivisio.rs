//! Catmull and Clark's subdivision of an open quad mesh in `f64` (FORM_MEND_CAPUT C.2 step 4),
//! with each dense face's source quad and the places of its corners in it.
//!
//! The rules: a face's point is the mean of its corners; an edge on two faces takes the mean of
//! its two ends and the two faces' points, an open edge (on one face) its middle; a vertex inside
//! takes `(Q + 2R + (n - 3) S) / n` (`Q` the mean of its faces' points, `R` of its edges' middles,
//! `S` itself, `n` its edges), a vertex on an open edge three quarters of itself and an eighth of
//! each neighbour along the open edges. Old vertices keep their numbers; then a point per quad in
//! the quads' order; then a point per edge in the order of its two ends (low, high).

use std::collections::BTreeMap;

use super::textura::{add, edges, scale, V3};

/// A quad mesh with each face's place on the mesh it was made from: its source quad and its four
/// corners' `(u, v)` in that quad, in quarters (the source's corners `a, b, c, d` at `(0, 0)`,
/// `(4, 0)`, `(4, 4)`, `(0, 4)`: `u` along `a` to `b`, `v` along `a` to `d`).
#[derive(Clone, Debug, Default)]
pub struct Dense {
    pub pos: Vec<V3>,
    pub quads: Vec<[u32; 4]>,
    pub src: Vec<u32>,
    pub uv: Vec<[[u8; 2]; 4]>,
}

/// The source mesh as level 0: each quad its own source, its corners at the quarters' corners.
pub fn level0(pos: &[V3], quads: &[[u32; 4]]) -> Dense {
    Dense {
        pos: pos.to_vec(),
        quads: quads.to_vec(),
        src: (0..quads.len() as u32).collect(),
        uv: vec![[[0, 0], [4, 0], [4, 4], [0, 4]]; quads.len()],
    }
}

fn mid2(a: [u8; 2], b: [u8; 2]) -> [u8; 2] {
    [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
}

/// One step. `smooth: false` takes every new point as the plain mean (the bilinear rule: a quad's
/// point the mean of its corners, an edge's the middle, old vertices where they are), which a test
/// uses to check the numbering.
pub fn step(m: &Dense, smooth: bool) -> Dense {
    let nv = m.pos.len();
    let nq = m.quads.len();
    let e = edges(&m.quads);
    let face: Vec<V3> = m.quads.iter().map(|q| scale(q.iter().fold([0.0; 3], |s, &v| add(s, m.pos[v as usize])), 0.25)).collect();
    let mut index: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut pos = m.pos.clone();
    pos.extend_from_slice(&face);
    for (k, (&(a, b), fs)) in e.iter().enumerate() {
        index.insert((a, b), (nv + nq + k) as u32);
        let middle = scale(add(m.pos[a as usize], m.pos[b as usize]), 0.5);
        pos.push(if smooth && fs.len() == 2 {
            scale(add(add(m.pos[a as usize], m.pos[b as usize]), add(face[fs[0] as usize], face[fs[1] as usize])), 0.25)
        } else {
            middle
        });
    }
    if smooth {
        // Each old vertex's faces, edges and open neighbours.
        let mut faces_of = vec![Vec::new(); nv];
        for (qi, q) in m.quads.iter().enumerate() {
            for &v in q {
                faces_of[v as usize].push(qi);
            }
        }
        let mut edge_mid: Vec<(V3, usize)> = vec![([0.0; 3], 0); nv];
        let mut open: Vec<Vec<u32>> = vec![Vec::new(); nv];
        for (&(a, b), fs) in &e {
            let middle = scale(add(m.pos[a as usize], m.pos[b as usize]), 0.5);
            for v in [a, b] {
                let s = &mut edge_mid[v as usize];
                s.0 = add(s.0, middle);
                s.1 += 1;
            }
            if fs.len() == 1 {
                open[a as usize].push(b);
                open[b as usize].push(a);
            }
        }
        for v in 0..nv {
            let s = m.pos[v];
            if !open[v].is_empty() {
                let o = &open[v];
                let nbs = o.iter().fold([0.0; 3], |acc, &w| add(acc, m.pos[w as usize]));
                // Three quarters of itself and an eighth of each of its two open neighbours.
                pos[v] = if o.len() == 2 { add(scale(s, 0.75), scale(nbs, 0.125)) } else { s };
                continue;
            }
            let n = edge_mid[v].1 as f64;
            if n < 3.0 || faces_of[v].is_empty() {
                continue;
            }
            let q = scale(faces_of[v].iter().fold([0.0; 3], |acc, &f| add(acc, face[f])), 1.0 / faces_of[v].len() as f64);
            let r = scale(edge_mid[v].0, 1.0 / n);
            pos[v] = scale(add(add(q, scale(r, 2.0)), scale(s, n - 3.0)), 1.0 / n);
        }
    }
    let mut quads = Vec::with_capacity(nq * 4);
    let mut src = Vec::with_capacity(nq * 4);
    let mut uv = Vec::with_capacity(nq * 4);
    for (qi, q) in m.quads.iter().enumerate() {
        let f = (nv + qi) as u32;
        let ed = |a: u32, b: u32| index[&(a.min(b), a.max(b))];
        let c = m.uv[qi];
        let fc = mid2(mid2(c[0], c[2]), mid2(c[1], c[3]));
        let ec: [[u8; 2]; 4] = [mid2(c[0], c[1]), mid2(c[1], c[2]), mid2(c[2], c[3]), mid2(c[3], c[0])];
        let e4 = [ed(q[0], q[1]), ed(q[1], q[2]), ed(q[2], q[3]), ed(q[3], q[0])];
        for k in 0..4 {
            let prev = (k + 3) % 4;
            quads.push([q[k], e4[k], f, e4[prev]]);
            src.push(m.src[qi]);
            uv.push([c[k], ec[k], fc, ec[prev]]);
        }
    }
    Dense { pos, quads, src, uv }
}

impl Dense {
    /// The quads as triangles `(a, b, c)`, `(a, c, d)`.
    pub fn tris(&self) -> Vec<[u32; 3]> {
        self.quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect()
    }

    /// The part whose source quads' corners have a mean `x` of 0 or more (C.2 step 4: the half
    /// `x >= 0`, taken after the whole has been subdivided), with every vertex numbered as in the
    /// whole.
    pub fn half(&self, source_x: &[f64]) -> Dense {
        let keep: Vec<usize> = (0..self.quads.len()).filter(|&k| source_x[self.src[k] as usize] >= 0.0).collect();
        Dense {
            pos: self.pos.clone(),
            quads: keep.iter().map(|&k| self.quads[k]).collect(),
            src: keep.iter().map(|&k| self.src[k]).collect(),
            uv: keep.iter().map(|&k| self.uv[k]).collect(),
        }
    }
}

/// The whole subdivided twice, then the half `x >= 0` (r2, change 1): the order is the rule.
pub fn dense_half(pos: &[V3], quads: &[[u32; 4]]) -> (Dense, Dense) {
    let whole = step(&step(&level0(pos, quads), true), true);
    let sx: Vec<f64> = quads.iter().map(|q| q.iter().map(|&v| pos[v as usize][0]).sum::<f64>() * 0.25).collect();
    let half = whole.half(&sx);
    (whole, half)
}

#[cfg(test)]
mod tests {
    use super::super::textura::tests::grid;
    use super::super::textura::{dist, loops};
    use super::*;

    #[test]
    fn a_flat_open_grid_stays_flat_and_its_edge_on_its_line() {
        let (pos, quads) = grid(4, 3);
        let d = step(&step(&level0(&pos, &quads), true), true);
        assert_eq!(d.quads.len(), 12 * 16);
        assert!(d.pos.iter().all(|p| p[2] == 0.0));
        // The open border stays on its line (the rule rounds only the grid's four corners, which
        // a loop of the reference does not have): every border vertex more than one quad from a
        // corner lies on y = 0, y = 3, x = 0 or x = 4 exactly, and away from the border every
        // vertex is on the quarter grid.
        let l = loops(&edges(&d.quads)).unwrap();
        assert_eq!(l.len(), 1);
        let corners = [[0.0, 0.0], [4.0, 0.0], [0.0, 3.0], [4.0, 3.0]];
        let far = |p: V3| corners.iter().all(|c| (p[0] - c[0]).abs().max((p[1] - c[1]).abs()) > 1.0);
        let mut held = 0;
        for &v in &l[0] {
            let p = d.pos[v as usize];
            if far(p) {
                held += 1;
                let on = [p[1].abs(), (p[1] - 3.0).abs(), p[0].abs(), (p[0] - 4.0).abs()].iter().any(|&x| x < 1e-15);
                assert!(on, "border vertex {v} at {p:?} left its line");
            }
        }
        assert!(held >= 20, "{held}");
        for p in d.pos.iter().filter(|p| p[0] > 1.0 && p[0] < 3.0 && p[1] > 1.0 && p[1] < 2.0) {
            assert!((p[0] * 4.0 - (p[0] * 4.0).round()).abs() < 1e-12 && (p[1] * 4.0 - (p[1] * 4.0).round()).abs() < 1e-12, "{p:?}");
        }
        // Each dense face knows its source and its corners' places in quarters.
        let k = 5 * 16 + 7;
        assert_eq!(d.src[k], 5);
        let q = d.quads[k];
        let s = quads[5];
        let a = pos[s[0] as usize];
        for c in 0..4 {
            let [u, v] = d.uv[k][c];
            let p = d.pos[q[c] as usize];
            assert!((p[0] - (a[0] + f64::from(u) / 4.0)).abs() < 1e-12 && (p[1] - (a[1] + f64::from(v) / 4.0)).abs() < 1e-12);
        }
    }

    /// The cube of side 2 about the origin, its faces wound outward.
    fn cube() -> (Vec<V3>, Vec<[u32; 4]>) {
        let pos: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 }]).collect();
        let quads = vec![[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        (pos, quads)
    }

    /// The limit point of vertex `v` of an all-quad mesh with no open edge:
    /// `(n^2 S + 4 sum(e) + sum(f)) / (n (n + 5))`, `e` its neighbours by edges and `f` the
    /// corners across its quads.
    fn limit(m: &Dense, v: u32) -> V3 {
        let (mut es, mut fs, mut n) = ([0.0; 3], [0.0; 3], 0.0);
        for q in &m.quads {
            if let Some(k) = q.iter().position(|&w| w == v) {
                es = add(es, m.pos[q[(k + 1) % 4] as usize]);
                fs = add(fs, m.pos[q[(k + 2) % 4] as usize]);
                n += 1.0;
            }
        }
        scale(add(add(scale(m.pos[v as usize], n * n), scale(es, 4.0)), fs), 1.0 / (n * (n + 5.0)))
    }

    #[test]
    fn a_closed_cube_moves_to_the_known_points_and_keeps_its_limit() {
        let (pos, quads) = cube();
        let l0 = level0(&pos, &quads);
        let l1 = step(&l0, true);
        let l2 = step(&l1, true);
        assert_eq!((l1.pos.len(), l2.pos.len()), (26, 98));
        // After one step the corner (1, 1, 1) is at 5/9 on each axis (valence 3: (Q + 2R) / 3 with
        // Q = 1/3, R = 2/3).
        for k in 0..3 {
            assert!((l1.pos[7][k] - 5.0 / 9.0).abs() < 1e-15);
        }
        // The corner's limit (one half on each axis) is the same read at every level, and so is a
        // face point's from the level it is made at.
        for v in [0u32, 7] {
            let (a, b, c) = (limit(&l0, v), limit(&l1, v), limit(&l2, v));
            assert!(dist(a, [if v == 0 { -0.5 } else { 0.5 }; 3]) < 1e-15, "{a:?}");
            assert!(dist(a, b) < 1e-14 && dist(a, c) < 1e-14, "{a:?} {b:?} {c:?}");
        }
        let fp = 8; // the first face's point, made at level 1
        assert!(dist(limit(&l1, fp), limit(&l2, fp)) < 1e-14);
    }

    #[test]
    fn the_numbering_is_old_then_faces_then_edges_and_the_bilinear_rule_is_the_plain_mean() {
        let (pos, quads) = grid(2, 1);
        let d = step(&level0(&pos, &quads), false);
        // 6 old, 2 faces, 7 edges.
        assert_eq!(d.pos.len(), 15);
        assert_eq!(&d.pos[..6], &pos[..]);
        assert_eq!(d.pos[6], [0.5, 0.5, 0.0]);
        assert_eq!(d.pos[7], [1.5, 0.5, 0.0]);
        // The edges in (low, high) order: (0,1) (0,3) (1,2) (1,4) (2,5) (3,4) (4,5).
        assert_eq!(d.pos[8], [0.5, 0.0, 0.0]);
        assert_eq!(d.pos[9], [0.0, 0.5, 0.0]);
        assert_eq!(d.pos[14], [1.5, 1.0, 0.0]);
    }
}
