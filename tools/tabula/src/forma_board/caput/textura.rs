//! The reference's skin as quads (FORM_MEND_CAPUT C.2 steps 1 and 3): triangles paired into the
//! quads they were written from, the edges and the faces on each, the open loops, the rings about
//! a loop counted by edges, a ring laid out as a cycle, and the shortest path over edges.

use std::collections::{BTreeMap, BTreeSet};

use super::super::Refused;

pub type V3 = [f64; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}
pub fn unit(a: V3) -> V3 {
    let l = norm(a);
    if l > 0.0 { scale(a, 1.0 / l) } else { [0.0; 3] }
}

/// The triangles whose three vertices all lie under `limit`, taken two by two in the file's
/// order: `(a, b, c)` then `(a, c, d)` make the quad `(a, b, c, d)`. A triangle with no such
/// partner is refused, by its place in the file.
pub fn pair(tris: &[[u32; 3]], limit: u32) -> Result<Vec<[u32; 4]>, Refused> {
    let skin: Vec<(usize, [u32; 3])> = tris.iter().copied().enumerate().filter(|(_, t)| t.iter().all(|&v| v < limit)).collect();
    let mut quads = Vec::with_capacity(skin.len() / 2);
    let mut k = 0;
    while k < skin.len() {
        let (i, t) = skin[k];
        let Some(&(j, u)) = skin.get(k + 1) else {
            return Err(Refused::new(
                "unpaired_triangle",
                format!("skin triangle {i} ({:?}) is the last and has no partner", t),
                &[("triangle", i as f64)],
            ));
        };
        if u[0] != t[0] || u[1] != t[2] || u[2] == t[0] || u[2] == t[1] || u[2] == t[2] {
            return Err(Refused::new(
                "unpaired_triangle",
                format!("skin triangle {i} ({t:?}) and the next, {j} ({u:?}), are not (a, b, c) and (a, c, d)"),
                &[("triangle", i as f64), ("next", j as f64)],
            ));
        }
        quads.push([t[0], t[1], t[2], u[2]]);
        k += 2;
    }
    Ok(quads)
}

/// A quad mesh's edges: each `(low, high)` with the quads on it, in the order of the quads.
pub type Edges = BTreeMap<(u32, u32), Vec<u32>>;

pub fn edges(quads: &[[u32; 4]]) -> Edges {
    let mut e: Edges = BTreeMap::new();
    for (qi, q) in quads.iter().enumerate() {
        for k in 0..4 {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            e.entry((a.min(b), a.max(b))).or_default().push(qi as u32);
        }
    }
    e
}

/// Refuses a mesh with an edge on three faces or more.
pub fn manifold(e: &Edges) -> Result<(), Refused> {
    match e.iter().find(|(_, f)| f.len() > 2) {
        Some((&(a, b), f)) => Err(Refused::new(
            "edge_on_three_faces",
            format!("the edge {a}-{b} lies on {} faces", f.len()),
            &[("a", f64::from(a)), ("b", f64::from(b)), ("faces", f.len() as f64)],
        )),
        None => Ok(()),
    }
}

/// The open loops (chains of edges on one face), each a cycle of vertices from its least vertex,
/// in the order of their least vertices. A vertex on more or fewer than two open edges is refused.
pub fn loops(e: &Edges) -> Result<Vec<Vec<u32>>, Refused> {
    let mut nb: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&(a, b), f) in e {
        if f.len() == 1 {
            nb.entry(a).or_default().push(b);
            nb.entry(b).or_default().push(a);
        }
    }
    if let Some((&v, n)) = nb.iter().find(|(_, n)| n.len() != 2) {
        return Err(Refused::new(
            "open_vertex_not_on_one_loop",
            format!("vertex {v} lies on {} open edges, where a vertex of an open loop lies on two", n.len()),
            &[("vertex", f64::from(v)), ("open_edges", n.len() as f64)],
        ));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for &start in nb.keys() {
        if seen.contains(&start) {
            continue;
        }
        let mut cyc = vec![start];
        seen.insert(start);
        let (mut prev, mut cur) = (start, nb[&start][0].min(nb[&start][1]));
        while cur != start {
            cyc.push(cur);
            seen.insert(cur);
            let n = &nb[&cur];
            let next = if n[0] == prev { n[1] } else { n[0] };
            prev = cur;
            cur = next;
        }
        out.push(cyc);
    }
    Ok(out)
}

/// Each vertex's neighbours over the edges, ascending.
pub fn neighbours(n: usize, e: &Edges) -> Vec<Vec<u32>> {
    let mut nb = vec![Vec::new(); n];
    for &(a, b) in e.keys() {
        nb[a as usize].push(b);
        nb[b as usize].push(a);
    }
    for l in &mut nb {
        l.sort_unstable();
    }
    nb
}

/// Each vertex's ring about the loop: its count of edges from the loop (the loop is ring 0),
/// breadth first, out to `most` (further vertices `None`).
pub fn rings(nb: &[Vec<u32>], lp: &[u32], most: u32) -> Vec<Option<u32>> {
    let mut r = vec![None; nb.len()];
    let mut front: Vec<u32> = lp.to_vec();
    for &v in lp {
        r[v as usize] = Some(0);
    }
    let mut k = 0;
    while !front.is_empty() && k < most {
        k += 1;
        let mut next = Vec::new();
        for &v in &front {
            for &w in &nb[v as usize] {
                if r[w as usize].is_none() {
                    r[w as usize] = Some(k);
                    next.push(w);
                }
            }
        }
        front = next;
    }
    r
}

/// The vertices of ring `k`, ascending.
pub fn ring_members(r: &[Option<u32>], k: u32) -> Vec<u32> {
    (0..r.len() as u32).filter(|&v| r[v as usize] == Some(k)).collect()
}

/// A ring laid out as a cycle along its own edges, from its least vertex toward its lesser
/// neighbour on the ring; `None` where a vertex of it has not exactly two neighbours on it (the
/// ring is no edge loop).
pub fn cycle(nb: &[Vec<u32>], members: &[u32]) -> Option<Vec<u32>> {
    let set: BTreeSet<u32> = members.iter().copied().collect();
    let on = |v: u32| -> Vec<u32> { nb[v as usize].iter().copied().filter(|w| set.contains(w)).collect() };
    if members.iter().any(|&v| on(v).len() != 2) {
        return None;
    }
    let start = *members.first()?;
    let mut cyc = vec![start];
    let (mut prev, mut cur) = (start, on(start)[0]);
    while cur != start {
        if cyc.len() > members.len() {
            return None;
        }
        cyc.push(cur);
        let n = on(cur);
        let next = if n[0] == prev { n[1] } else { n[0] };
        prev = cur;
        cur = next;
    }
    (cyc.len() == members.len()).then_some(cyc)
}

/// A cycle split at the two vertices `a` and `b`: the two arcs, each from `a` to `b` inclusive.
pub fn arcs(cyc: &[u32], a: u32, b: u32) -> Option<(Vec<u32>, Vec<u32>)> {
    let n = cyc.len();
    let ia = cyc.iter().position(|&v| v == a)?;
    let ib = cyc.iter().position(|&v| v == b)?;
    let walk = |step: usize| -> Vec<u32> {
        let mut out = vec![cyc[ia]];
        let mut i = ia;
        while i != ib {
            i = (i + step) % n;
            out.push(cyc[i]);
        }
        out
    };
    Some((walk(1), walk(n - 1)))
}

/// The shortest path over edges, by length, from `from` to `to` (both included), or `None` when
/// they are not joined. Ties are broken toward the lower vertex number, so the answer is one.
pub fn shortest(pos: &[V3], nb: &[Vec<u32>], from: u32, to: u32) -> Option<Vec<u32>> {
    let n = pos.len();
    let mut d = vec![f64::INFINITY; n];
    let mut prev = vec![u32::MAX; n];
    let mut done = vec![false; n];
    // An ordered set as the queue: (distance's bits, vertex); distances are non-negative, so their
    // bit patterns order as the numbers do.
    let mut q: BTreeSet<(u64, u32)> = BTreeSet::new();
    d[from as usize] = 0.0;
    q.insert((0f64.to_bits(), from));
    while let Some((_, v)) = q.pop_first() {
        if done[v as usize] {
            continue;
        }
        done[v as usize] = true;
        if v == to {
            break;
        }
        for &w in &nb[v as usize] {
            let nd = d[v as usize] + dist(pos[v as usize], pos[w as usize]);
            let better = nd < d[w as usize] || (nd == d[w as usize] && v < prev[w as usize]);
            if !done[w as usize] && better {
                d[w as usize] = nd;
                prev[w as usize] = v;
                q.insert((nd.to_bits(), w));
            }
        }
    }
    if !done[to as usize] {
        return None;
    }
    let mut path = vec![to];
    let mut v = to;
    while v != from {
        v = prev[v as usize];
        path.push(v);
    }
    path.reverse();
    Some(path)
}

/// A chain's length over its own edges.
pub fn length(pos: &[V3], chain: &[u32]) -> f64 {
    chain.windows(2).map(|w| dist(pos[w[0] as usize], pos[w[1] as usize])).sum()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A grid of `nx × ny` quads in the plane z = 0, one metre apart, vertices row by row.
    pub(crate) fn grid(nx: usize, ny: usize) -> (Vec<V3>, Vec<[u32; 4]>) {
        let mut pos = Vec::new();
        for j in 0..=ny {
            for i in 0..=nx {
                pos.push([i as f64, j as f64, 0.0]);
            }
        }
        let at = |i: usize, j: usize| (j * (nx + 1) + i) as u32;
        let mut quads = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                quads.push([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        (pos, quads)
    }

    /// An annulus of `n` quads round and `m` rows out, about the origin in the plane z = 0, the
    /// inner radius `r0` and each row one metre out: vertex `(k, j)` is `j * n + k`, at the angle
    /// `k / n` of a turn.
    pub(crate) fn annulus(n: usize, m: usize, r0: f64) -> (Vec<V3>, Vec<[u32; 4]>) {
        let mut pos = Vec::new();
        for j in 0..=m {
            for k in 0..n {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                let r = r0 + j as f64;
                pos.push([r * a.cos(), r * a.sin(), 0.0]);
            }
        }
        let at = |k: usize, j: usize| (j * n + k % n) as u32;
        let mut quads = Vec::new();
        for j in 0..m {
            for k in 0..n {
                quads.push([at(k, j), at(k + 1, j), at(k + 1, j + 1), at(k, j + 1)]);
            }
        }
        (pos, quads)
    }

    /// The quads written as the file writes them: `(a, b, c)` then `(a, c, d)`.
    pub(crate) fn as_tris(quads: &[[u32; 4]]) -> Vec<[u32; 3]> {
        quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect()
    }

    #[test]
    fn triangles_pair_into_their_quads_and_a_lone_triangle_is_refused() {
        let quads = vec![[0, 1, 2, 3], [1, 4, 5, 2]];
        let mut tris = as_tris(&quads);
        assert_eq!(pair(&tris, 6).unwrap(), quads);
        // A triangle past the limit is not skin and is left out.
        tris.insert(2, [6, 7, 8]);
        assert_eq!(pair(&tris, 6).unwrap(), quads);
        // A lone triangle at the end.
        tris.push([0, 4, 5]);
        let e = pair(&tris, 6).expect_err("refused");
        assert_eq!(e.code, "unpaired_triangle");
        // Two triangles that are not (a, b, c), (a, c, d).
        let bad = vec![[0, 1, 2], [1, 2, 3]];
        assert_eq!(pair(&bad, 6).expect_err("refused").code, "unpaired_triangle");
    }

    /// A 6 × 6 grid with two holes: the quads (1, 1) and (4, 3), (4, 4) taken out.
    pub(crate) fn holed() -> (Vec<V3>, Vec<[u32; 4]>) {
        let (pos, quads) = grid(6, 6);
        let keep: Vec<[u32; 4]> = quads.iter().enumerate().filter(|(k, _)| ![7, 22, 28].contains(k)).map(|(_, q)| *q).collect();
        (pos, keep)
    }

    #[test]
    fn a_grid_with_two_holes_has_three_loops_and_rings_by_edges() {
        let (pos, quads) = holed();
        let e = edges(&quads);
        manifold(&e).unwrap();
        let l = loops(&e).unwrap();
        // The outer border (24 vertices), the hole of one quad (4) and the hole of two (6).
        let mut sizes: Vec<usize> = l.iter().map(Vec::len).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [4, 6, 24]);
        let one = l.iter().find(|c| c.len() == 4).unwrap();
        assert_eq!(one[0], 8, "{one:?}");
        let nb = neighbours(pos.len(), &e);
        let r = rings(&nb, one, 10);
        // On a square grid the rings counted by edges are diamonds: ring 1 about the one-quad hole
        // is the 8 vertices beside it, the four corners of the block round it are ring 2, and the
        // ring is no edge loop.
        let r1 = ring_members(&r, 1);
        assert_eq!(r1, [1, 2, 7, 10, 14, 17, 22, 23]);
        assert_eq!([0, 3, 21, 24].map(|v| r[v]), [Some(2); 4]);
        assert!(cycle(&nb, &r1).is_none());
        // About a hole whose quads run round it (an annulus), every ring is an edge loop.
        let (pos, quads) = annulus(12, 4, 1.0);
        let e = edges(&quads);
        let l = loops(&e).unwrap();
        assert_eq!(l.iter().map(Vec::len).collect::<Vec<_>>(), [12, 12]);
        let nb = neighbours(pos.len(), &e);
        let r = rings(&nb, &l[0], 10);
        for k in 0..=4 {
            let c = cycle(&nb, &ring_members(&r, k)).expect("an edge loop");
            assert_eq!(c.len(), 12);
            for w in c.windows(2) {
                assert!(nb[w[0] as usize].contains(&w[1]));
            }
        }
        let c = cycle(&nb, &ring_members(&r, 2)).unwrap();
        // Split at its least and greatest x: two arcs of 7 each (the ends shared).
        let (a1, a2) = arcs(&c, 2 * 12 + 6, 2 * 12).unwrap();
        assert_eq!((a1.len(), a2.len()), (7, 7));
        assert_eq!((a1[0], *a1.last().unwrap()), (30, 24));
        // An edge on three faces is refused.
        let mut three = quads.clone();
        three.push([12, 13, 70, 71]);
        assert_eq!(manifold(&edges(&three)).expect_err("refused").code, "edge_on_three_faces");
    }

    #[test]
    fn the_shortest_path_over_edges_is_by_length_and_one() {
        let (mut pos, quads) = grid(4, 4);
        let nb = neighbours(pos.len(), &edges(&quads));
        // From corner to corner over a grid: 8 edges, and the tie broken toward low numbers.
        let p = shortest(&pos, &nb, 0, 24).unwrap();
        assert_eq!(p.len(), 9);
        assert!((length(&pos, &p) - 8.0).abs() < 1e-12);
        assert_eq!(p, shortest(&pos, &nb, 0, 24).unwrap());
        // Make the bottom row's edges long: the path goes round it.
        for v in pos.iter_mut().take(4).skip(1) {
            v[2] = 10.0;
        }
        let p = shortest(&pos, &nb, 0, 4).unwrap();
        assert!(!p.iter().any(|v| (1..=3).contains(v)), "{p:?}");
    }
}
