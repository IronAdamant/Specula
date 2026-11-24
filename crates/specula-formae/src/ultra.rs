//! A raise past its first event (`ultra`: beyond): a bevel, a pillow or terraces on a figure
//! whose inset closes an edge, pinches in two or vanishes before the profile's deepest inset (a
//! heart's point, a crescent's horns, a star's points, a dart's wings).
//!
//! **What the inset is.** The inset of the figure by `s` is the wavefront of a straight skeleton
//! with round joins at inward corners: every edge moves in parallel to itself at unit speed, a
//! convex corner along its miter (as [`crate::raise`]'s inset), and an inward (reflex) corner that
//! turns by more than a step of the detail (`2π / detail`) is first cut into as many corners as
//! it takes to turn by at most that step each, joined by edges of no length that grow as the
//! inset deepens: the polygon round an arc of radius `s` about the corner, which is what the true
//! inset (the points at least `s` from the outline) has there. Without them a sharp notch (a
//! heart's) would race into the figure at `1 / sin(α / 2)` and cut it in two at once.
//!
//! **Its events**, met in the order of the inset at which they happen:
//! - *an edge closes* (its length reaches 0): it is removed and its neighbours meet at a new
//!   corner;
//! - *a corner meets an edge* (an inward corner reaches an edge across the figure): the edge is
//!   split there and the ring is cut in two (the figure pinches into two), or two rings are
//!   joined (a hole's wavefront meets the outer one);
//! - *a ring ends*: down to two corners (a ridge between them) or one (a point).
//!
//! Events within a hundred-thousandth of the solid's size of a level of the profile happen at it,
//! corners within five millionths of it at an event are one, and at a level a piece shorter than
//! that closes there; so a symmetric figure's simultaneous events make one node and no edge under
//! the floor. A caller that keeps its points farther apart says so
//! ([`crate::ops::Solid::with_floor`]), and each of these is at least that.
//!
//! **The mesh.** The skeleton is lifted by the profile: a point of the figure at inset `s` stands
//! at the profile's height for `s`. Each edge's face of the skeleton between two of the profile's
//! insets is a polygon (its edge at the lower inset, its corners' paths, the events on them, its
//! edge at the upper inset), cut into triangles that turn counter-clockwise in plan; walls stand
//! over each ring where the profile rises at one inset; the caps are the rings at the first and
//! last inset (each region one face, or cut by the cap's cutter where it has holes). A region that
//! ends before the last inset has no cap: its top is its ridges.
//!
//! **Why it is sound.** Every face but the walls and caps is a triangle that turns
//! counter-clockwise in plan past rounding, and the mesh is closed (every edge used once each
//! way, [`Mesh::validate`]): the triangles of a band between two insets then tile the region
//! between its two wavefronts once (`cap`'s argument), so the top is a graph over the figure and
//! does not cross itself, as the plain raise's is. What does not pass is not built: the plain
//! raise's refusal stands ([`crate::raise`], `inset_too_deep`).
//!
//! **Its count** is its plan's: the skeleton and the mesh are worked out once at a detail and
//! kept, so [`Make::count`](crate::solid::Make) is exact. A raise whose plain count is over the
//! ceiling is refused by it before any of this. The work is bounded: at most [`MAX_CANDIDATES`]
//! pairs of an inward corner and a line it could meet, and a number of events linear in the
//! corners.
//!
//! Deterministic: only IEEE operations, square roots and the crate's own trigonometry; every
//! choice is ordered by inset, then by index.

use crate::cap;
use crate::geom::Seg;
use crate::maths::*;
use crate::mesh::{Face, Mesh, Surface};
use crate::outline::EDGE_FLOOR;
use crate::raise::{step_name, Sampled, Step, Terrace};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

/// The most pairs of an inward corner and a line it could meet that a plan keeps: past it the
/// raise is not made (the plain raise's refusal stands).
pub(crate) const MAX_CANDIDATES: usize = 1 << 20;

#[cfg(test)]
thread_local! {
    /// Why each raise past its events on this thread was not made (the tests read it).
    pub(crate) static WHY: std::cell::RefCell<Vec<Why>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Two corners of a ring at a level nearer than this share a point, and two corners at an event
/// nearer than this are one: a ten-thousandth of the solid's size (its plan's diagonal and its
/// height), past what a modeller keeps apart (2⁻¹⁸ of its reach) and under anything seen.
pub(crate) const WELD: f64 = 1e-4;

/// The most points a face of the skeleton between two insets may have before it is cut.
const MAX_LOOP: usize = 4096;

/// Why a raise past its events was not made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Why {
    /// Over the bound of work.
    Work,
    /// A corner between two lines that turn straight back (no miter), in a ring not ending.
    Miter,
    /// A face's edges do not close into loops.
    Chain,
    /// A face could not be cut into triangles that turn counter-clockwise.
    Ear,
    /// A cap could not be cut.
    Cap,
    /// The mesh is not well made.
    Mesh,
    /// Every region ends before the profile's last inset (or, cut both ways, before its first):
    /// the solid would not stand where it was asked to, top or bottom.
    Ends,
}

/// A line of the outline: `n · p = c + t` at inset `t` (`n` the inward unit normal, `u` the
/// direction), and the sample it is the edge of (or the corner it is a round join at).
struct Line {
    n: Pt,
    c: f64,
    u: Pt,
    sample: usize,
}

/// A corner of the wavefront: between the line `l` before it and `r` after it, at `p0` at inset
/// `t0`, moving by `m` an inset.
#[derive(Clone)]
struct Vert {
    l: usize,
    r: usize,
    p0: Pt,
    t0: f64,
    m: Pt,
    birth: usize,
    death: Option<usize>,
    prev: usize,
    next: usize,
}

/// A node of the skeleton: where an event happened, and its inset.
#[derive(Clone, Copy)]
struct Node {
    p: Pt,
    t: f64,
}

/// A ring that ended: the edge on `line` from the tail's last node to the head's, at `t`.
struct End {
    t: f64,
    line: usize,
    head: usize,
    tail: usize,
}

/// An event in the queue: the inset first, then the kind (edges close before corners meet),
/// then the corners, then the order it was found in.
struct Ev {
    t: f64,
    kind: u8,
    a: usize,
    b: usize,
    seq: u64,
}

impl Ev {
    fn key(&self) -> (f64, u8, usize, usize, u64) {
        (self.t, self.kind, self.a, self.b, self.seq)
    }
}
impl PartialEq for Ev {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Ev {}
impl PartialOrd for Ev {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Ev {
    // A min-heap: the least inset is the greatest.
    fn cmp(&self, o: &Self) -> Ordering {
        let (a, b) = (self.key(), o.key());
        b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)).then(b.3.cmp(&a.3)).then(b.4.cmp(&a.4))
    }
}

const EDGE: u8 = 0;
const SPLIT: u8 = 1;

fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The miter of a corner from the line of direction `u0` to that of `u1`: `m · n₀ = m · n₁ = 1`
/// (written the two ways [`crate::raise::miters`] writes it, so that nothing cancels); `None`
/// where they turn straight back.
fn miter(u0: Pt, u1: Pt) -> Option<Pt> {
    let d = dot(u0, u1);
    let v = if d >= 0.0 {
        let k = 1.0 + d;
        [(-u0[1] - u1[1]) / k, (u0[0] + u1[0]) / k]
    } else {
        let cr = cross(u0, u1);
        [(u1[0] - u0[0]) / cr, (u1[1] - u0[1]) / cr]
    };
    (v[0].is_finite() && v[1].is_finite()).then_some(v)
}

/// The wavefront and everything it met.
struct Wave {
    lines: Vec<Line>,
    verts: Vec<Vert>,
    nodes: Vec<Node>,
    ends: Vec<End>,
    heap: BinaryHeap<Ev>,
    /// Each inward corner's candidates: `(inset, line)` in order, and the next to try.
    cands: Vec<Vec<(f64, usize)>>,
    cand_at: Vec<usize>,
    cand_total: usize,
    /// The corners ever made with each line after them (for a meeting's edge).
    by_line: Vec<Vec<usize>>,
    seq: u64,
    /// The tolerance along a line and in front of it: a corner this near a piece's end meets
    /// the piece, and one no farther in front of a line than this never meets it.
    tau: f64,
    /// Two corners nearer than this at an event are one: the edge between them closes there.
    near: f64,
    limit: f64,
    lo: Pt,
    hi: Pt,
    /// The greatest speed of any corner (for the error), and the greatest turn of a round join.
    stretch: f64,
}

impl Wave {
    fn pos(&self, v: usize, t: f64) -> Pt {
        let x = &self.verts[v];
        [x.p0[0] + (t - x.t0) * x.m[0], x.p0[1] + (t - x.t0) * x.m[1]]
    }
    fn alive(&self, v: usize) -> bool {
        self.verts[v].death.is_none()
    }
    fn node(&mut self, p: Pt, t: f64) -> usize {
        self.nodes.push(Node { p, t });
        self.nodes.len() - 1
    }
    fn push(&mut self, t: f64, kind: u8, a: usize, b: usize) {
        self.seq += 1;
        self.heap.push(Ev { t, kind, a, b, seq: self.seq });
    }

    /// A new corner between lines `l` and `r`, born at `node`; linked by the caller.
    fn vert(&mut self, l: usize, r: usize, node: usize) -> Result<usize, Why> {
        let m = miter(self.lines[l].u, self.lines[r].u).ok_or(Why::Miter)?;
        self.stretch = self.stretch.max(len(m));
        let Node { p, t } = self.nodes[node];
        self.verts.push(Vert { l, r, p0: p, t0: t, m, birth: node, death: None, prev: usize::MAX, next: usize::MAX });
        let v = self.verts.len() - 1;
        self.by_line[r].push(v);
        self.cands.push(Vec::new());
        self.cand_at.push(0);
        Ok(v)
    }

    /// The edge event of the piece after `a`, if it closes before the limit.
    fn edge_event(&mut self, a: usize, now: f64) {
        let b = self.verts[a].next;
        if b == a || !self.alive(a) || !self.alive(b) {
            return;
        }
        let u = self.lines[self.verts[a].r].u;
        let rate = dot(sub(self.verts[b].m, self.verts[a].m), u);
        if rate >= 0.0 {
            return;
        }
        let l = dot(sub(self.pos(b, now), self.pos(a, now)), u);
        let t = now + l.max(0.0) / -rate;
        if t <= self.limit {
            self.push(t, EDGE, a, b);
        }
    }

    /// The lines an inward corner `v` could meet before the limit, in order, and the first pushed.
    fn split_cands(&mut self, v: usize, now: f64) -> Result<(), Why> {
        let x = self.verts[v].clone();
        if cross(self.lines[x.l].u, self.lines[x.r].u) >= 0.0 {
            return Ok(());
        }
        let p = self.pos(v, now);
        let mut c = Vec::new();
        for (e, ln) in self.lines.iter().enumerate() {
            if e == x.l || e == x.r {
                continue;
            }
            let k = dot(ln.n, x.m);
            if k >= 1.0 {
                continue;
            }
            // Strictly in front of the line's wavefront now: a corner on a line (a round join's
            // corners all stand on each other's lines at the outline; a corner born of an event
            // stands on the lines that met there) goes behind it, never into it.
            let d = dot(ln.n, p) - ln.c - now;
            if d <= self.tau {
                continue;
            }
            let t = now + d / (1.0 - k);
            if t > self.limit {
                continue;
            }
            let q = [x.p0[0] + (t - x.t0) * x.m[0], x.p0[1] + (t - x.t0) * x.m[1]];
            if q[0] < self.lo[0] || q[1] < self.lo[1] || q[0] > self.hi[0] || q[1] > self.hi[1] {
                continue;
            }
            c.push((t, e));
        }
        self.cand_total += c.len();
        if self.cand_total > MAX_CANDIDATES {
            return Err(Why::Work);
        }
        c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if let Some(&(t, e)) = c.first() {
            self.push(t, SPLIT, v, e);
        }
        self.cands[v] = c;
        self.cand_at[v] = 0;
        Ok(())
    }

    /// The next candidate of `v` after the one just tried.
    fn next_cand(&mut self, v: usize) {
        self.cand_at[v] += 1;
        if let Some(&(t, e)) = self.cands[v].get(self.cand_at[v]) {
            self.push(t, SPLIT, v, e);
        }
    }

    fn kill(&mut self, v: usize, node: usize) {
        self.verts[v].death = Some(node);
    }

    /// The node at which `v` stands at `t`: its birth's if it was born then, else a new one.
    fn node_of(&mut self, v: usize, t: f64) -> usize {
        let b = self.verts[v].birth;
        if self.nodes[b].t == t {
            b
        } else {
            let p = self.pos(v, t);
            self.node(p, t)
        }
    }

    /// Ends the ring of two corners `x` and `y` at `t` (a ridge, or a point where they are within
    /// `τ`).
    fn end_two(&mut self, x: usize, t: f64) {
        let y = self.verts[x].next;
        let nx = self.node_of(x, t);
        let ny = if dist(self.pos(y, t), self.nodes[nx].p) < self.near { nx } else { self.node_of(y, t) };
        self.kill(x, nx);
        self.kill(y, ny);
        let (rx, ry) = (self.verts[x].r, self.verts[y].r);
        self.ends.push(End { t, line: rx, head: ny, tail: nx });
        self.ends.push(End { t, line: ry, head: nx, tail: ny });
    }

    /// After `v` was made at `node` (inset `t`): its ring ends if it is down to two corners or
    /// one, and an edge beside it shorter than `τ` closes at the same node; then its edges' events
    /// and its candidates.
    fn settle(&mut self, mut v: usize, node: usize, t: f64) -> Result<(), Why> {
        loop {
            let next = self.verts[v].next;
            if next == v {
                self.kill(v, node);
                return Ok(());
            }
            if self.verts[next].next == v {
                self.end_two(v, t);
                return Ok(());
            }
            let here = self.nodes[node].p;
            if dist(self.pos(next, t), here) < self.near {
                let after = self.verts[next].next;
                let prev = self.verts[v].prev;
                let (l, r) = (self.verts[v].l, self.verts[next].r);
                self.kill(v, node);
                self.kill(next, node);
                if l == r {
                    return self.join(prev, after, t);
                }
                let w = self.vert(l, r, node)?;
                self.link(prev, w, after);
                v = w;
                continue;
            }
            let prev = self.verts[v].prev;
            if dist(self.pos(prev, t), here) < self.near {
                let before = self.verts[prev].prev;
                let after = self.verts[v].next;
                let (l, r) = (self.verts[prev].l, self.verts[v].r);
                self.kill(prev, node);
                self.kill(v, node);
                if l == r {
                    return self.join(before, after, t);
                }
                let w = self.vert(l, r, node)?;
                self.link(before, w, after);
                v = w;
                continue;
            }
            break;
        }
        let prev = self.verts[v].prev;
        self.edge_event(prev, t);
        self.edge_event(v, t);
        self.split_cands(v, t)
    }

    fn link(&mut self, prev: usize, v: usize, next: usize) {
        self.verts[v].prev = prev;
        self.verts[v].next = next;
        self.verts[prev].next = v;
        self.verts[next].prev = v;
    }

    /// An edge closes: the piece from `a` to `b` at `t`.
    fn close(&mut self, a: usize, b: usize, t: f64) -> Result<(), Why> {
        if !self.alive(a) || !self.alive(b) || self.verts[a].next != b {
            return Ok(());
        }
        if self.verts[b].next == a {
            self.end_two(a, t);
            return Ok(());
        }
        let (pa, pb) = (self.pos(a, t), self.pos(b, t));
        let n = self.node([0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1])], t);
        let (prev, next) = (self.verts[a].prev, self.verts[b].next);
        let (l, r) = (self.verts[a].l, self.verts[b].r);
        self.kill(a, n);
        self.kill(b, n);
        if l == r {
            return self.join(prev, next, t);
        }
        let v = self.vert(l, r, n)?;
        self.link(prev, v, next);
        self.settle(v, n, t)
    }

    /// Two pieces of one line meet (the line was split, and what stood between them has closed):
    /// they are one piece from `prev` to `next`, with no corner between them.
    fn join(&mut self, prev: usize, next: usize, t: f64) -> Result<(), Why> {
        self.verts[prev].next = next;
        self.verts[next].prev = prev;
        if next == prev {
            // A ring of one corner and one piece: no region is left.
            let n = self.node_of(prev, t);
            self.kill(prev, n);
            return Ok(());
        }
        if self.verts[next].next == prev {
            self.end_two(prev, t);
            return Ok(());
        }
        self.edge_event(prev, t);
        Ok(())
    }

    /// An inward corner `v` may meet line `e` at `t`: if a piece of `e` is there, the piece is
    /// split and the ring cut (or two rings joined).
    fn meet(&mut self, v: usize, e: usize, t: f64) -> Result<(), Why> {
        if !self.alive(v) {
            return Ok(());
        }
        let p = self.pos(v, t);
        let u = self.lines[e].u;
        let xp = dot(p, u);
        let mut found = None;
        for i in 0..self.by_line[e].len() {
            let a = self.by_line[e][i];
            if !self.alive(a) {
                continue;
            }
            let b = self.verts[a].next;
            if a == v || b == v {
                continue;
            }
            let (xa, xb) = (dot(self.pos(a, t), u), dot(self.pos(b, t), u));
            if xa - self.tau <= xp && xp <= xb + self.tau {
                found = Some((a, b));
                break;
            }
        }
        let Some((a, b)) = found else {
            self.next_cand(v);
            return Ok(());
        };
        let n = self.node(p, t);
        let (prev, next) = (self.verts[v].prev, self.verts[v].next);
        let (l, r) = (self.verts[v].l, self.verts[v].r);
        self.kill(v, n);
        let v1 = self.vert(l, e, n)?;
        let v2 = self.vert(e, r, n)?;
        // prev → v1 → b, and a → v2 → next (read before writing: a may be next, b may be prev).
        self.verts[v1].prev = prev;
        self.verts[v1].next = b;
        self.verts[v2].prev = a;
        self.verts[v2].next = next;
        self.verts[prev].next = v1;
        self.verts[b].prev = v1;
        self.verts[a].next = v2;
        self.verts[next].prev = v2;
        self.settle(v1, n, t)?;
        if self.alive(v2) {
            self.settle(v2, n, t)?;
        }
        Ok(())
    }

    /// Where corner `v` stands at inset `s` (its birth node's place if it was born then).
    fn at(&self, v: usize, s: f64) -> Pt {
        let b = self.verts[v].birth;
        if self.nodes[b].t == s {
            self.nodes[b].p
        } else {
            self.pos(v, s)
        }
    }

    /// The corners of each ring at inset `s` welded to the one before them: a run of a round
    /// join's corners (born together at one corner of the outline) each within `weld` of the
    /// run's first is that first corner's point (at a shallow inset they stand microns apart,
    /// nearer than a modeller keeps two points). A run that reaches round to the ring's first
    /// corner joins its run.
    fn welds(&self, rings: &[Vec<usize>], s: f64, weld: f64) -> BTreeMap<usize, usize> {
        let mut map = BTreeMap::new();
        for ring in rings {
            // Runs of corners, each run born at one corner of the outline and each corner within
            // `weld` of the run's first.
            let sibling = |a: usize, b: usize| self.verts[a].birth == self.verts[b].birth && self.nodes[self.verts[a].birth].t == 0.0 && dist(self.at(a, s), self.at(b, s)) < weld;
            let mut runs: Vec<Vec<usize>> = vec![vec![ring[0]]];
            for &v in &ring[1..] {
                let run = runs.last_mut().expect("one run");
                if sibling(run[0], v) {
                    run.push(v);
                } else {
                    runs.push(vec![v]);
                }
            }
            if runs.len() > 1 {
                let last = runs.last().expect("runs")[0];
                if runs[0].iter().chain(runs.last().expect("runs")).all(|&v| sibling(last, v)) {
                    let mut tail = runs.pop().expect("runs");
                    tail.extend_from_slice(&runs[0]);
                    runs[0] = tail;
                }
            }
            // Each run is its middle corner's point: for a whole round join, the point straight in
            // from the outline's corner, which keeps the faces beside it turning one way.
            for run in runs.iter().filter(|r| r.len() > 1) {
                let mid = run[run.len() / 2];
                for &v in run {
                    if v != mid {
                        map.insert(v, mid);
                    }
                }
            }
        }
        map
    }

    /// At a level `s`: every piece shorter than `near` closes there (an edge about to close just
    /// after a level would leave two of the level's points nearer than a modeller keeps), but a
    /// round join's own corners, which are welded instead.
    fn close_short(&mut self, s: f64) -> Result<(), Why> {
        loop {
            let mut found = None;
            for v in 0..self.verts.len() {
                if !self.alive(v) {
                    continue;
                }
                let b = self.verts[v].next;
                let siblings = self.verts[v].birth == self.verts[b].birth && self.nodes[self.verts[v].birth].t == 0.0;
                if b != v && !siblings && dist(self.at(v, s), self.at(b, s)) < self.near {
                    found = Some((v, b));
                    break;
                }
            }
            let Some((a, b)) = found else { return Ok(()) };
            self.close(a, b, s)?;
        }
    }

    /// The rings of live corners, each from its least index, in order of it.
    fn rings(&self) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.verts.len()];
        let mut out = Vec::new();
        for s in 0..self.verts.len() {
            if seen[s] || !self.alive(s) {
                continue;
            }
            let mut ring = Vec::new();
            let mut v = s;
            loop {
                seen[v] = true;
                ring.push(v);
                v = self.verts[v].next;
                if v == s || seen[v] {
                    break;
                }
            }
            out.push(ring);
        }
        out
    }
}

/// A point of the mesh by what it is: a corner at a level of the profile, a node at a level, or
/// a node inside a band.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Corner(usize, usize),
    LevelNode(usize, usize),
    BandNode(usize, usize),
}

fn left(a: Pt, b: Pt, c: Pt) -> bool {
    let t = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    t > 16.0 * f64::EPSILON * (dist(a, b) * dist(a, c)).max(dist(a, b) * dist(b, c))
}

fn area2(p: &[Pt]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross(p[i], p[(i + 1) % n])).sum()
}

/// Whether `x` lies in the closed triangle `a b c` (counter-clockwise).
fn in_tri(x: Pt, a: Pt, b: Pt, c: Pt) -> bool {
    let s = |p: Pt, q: Pt| (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]);
    s(a, b) >= 0.0 && s(b, c) >= 0.0 && s(c, a) >= 0.0
}

/// A counter-clockwise simple polygon (points by index) cut into triangles that each turn
/// counter-clockwise past rounding: each time the ear whose least height over its longest side
/// is greatest.
fn ears(pts: &[Pt], mut ring: Vec<u32>) -> Result<Vec<[u32; 3]>, Why> {
    if ring.len() > MAX_LOOP {
        return Err(Why::Work);
    }
    let mut out = Vec::with_capacity(ring.len().saturating_sub(2));
    while ring.len() > 3 {
        let m = ring.len();
        let mut best: Option<(f64, usize)> = None;
        for i in 0..m {
            let (a, b, c) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            let (pa, pb, pc) = (pts[a as usize], pts[b as usize], pts[c as usize]);
            if !left(pa, pb, pc) {
                continue;
            }
            if ring.iter().any(|&x| x != a && x != b && x != c && pts[x as usize] != pa && pts[x as usize] != pb && pts[x as usize] != pc && in_tri(pts[x as usize], pa, pb, pc)) {
                continue;
            }
            let longest = dist(pa, pb).max(dist(pb, pc)).max(dist(pc, pa));
            let q = cross(sub(pb, pa), sub(pc, pa)) / (longest * longest);
            if best.is_none_or(|(bq, _)| q > bq) {
                best = Some((q, i));
            }
        }
        let Some((_, i)) = best else { return Err(Why::Ear) };
        out.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    let [a, b, c] = [ring[0], ring[1], ring[2]];
    if !left(pts[a as usize], pts[b as usize], pts[c as usize]) {
        return Err(Why::Ear);
    }
    out.push([a, b, c]);
    Ok(out)
}

/// The directed edges of one face chained into loops; where a point has more than one way on,
/// the one that keeps the face on its left (the least turn counter-clockwise from the way on to
/// the way back).
///
/// An edge given both ways in one face is taken out first: it bounds nothing (a face of no area
/// between them, as a round join's piece merged away before it grew leaves).
fn loops(pts: &[Pt], mut edges: Vec<(u32, u32)>) -> Result<Vec<Vec<u32>>, Why> {
    edges.sort_unstable();
    edges.dedup();
    let both: Vec<bool> = edges.iter().map(|&(a, b)| edges.binary_search(&(b, a)).is_ok()).collect();
    let mut k = 0;
    edges.retain(|_| {
        k += 1;
        !both[k - 1]
    });
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for s in 0..edges.len() {
        if used[s] {
            continue;
        }
        used[s] = true;
        let start = edges[s].0;
        let mut ring = vec![start];
        let (mut from, mut at) = edges[s];
        let mut steps = 0usize;
        while at != start {
            steps += 1;
            if steps > edges.len() {
                return Err(Why::Chain);
            }
            ring.push(at);
            let lo = edges.partition_point(|e| e.0 < at);
            let mut pick: Option<(f64, usize)> = None;
            let back = sub(pts[from as usize], pts[at as usize]);
            for (k, e) in edges.iter().enumerate().skip(lo) {
                if e.0 != at {
                    break;
                }
                if used[k] {
                    continue;
                }
                let on = sub(pts[e.1 as usize], pts[at as usize]);
                let mut ang = atan2(cross(on, back), dot(on, back));
                if ang <= 0.0 {
                    ang += TAU;
                }
                if pick.is_none_or(|(a, _)| ang < a) {
                    pick = Some((ang, k));
                }
            }
            let Some((_, k)) = pick else { return Err(Why::Chain) };
            used[k] = true;
            from = at;
            at = edges[k].1;
        }
        out.push(ring);
    }
    Ok(out)
}

impl Terrace {
    /// The raise past its events at `detail` from the sampled figure: a well-made mesh, or why
    /// not (the module's documentation).
    pub(crate) fn raise_past(&self, sm: &Sampled, detail: u32) -> Result<Mesh, Why> {
        // Its tolerances, then four and sixteen times them (where two events fall so near that
        // which comes first is rounding's to say, a coarser merge makes them one), then a tenth
        // and a hundredth of them (where a merge moved a node across a face beside it), never
        // under a caller's floor. Each try is checked whole; the first that passes is the build
        // (the same one every time).
        let mut why = Why::Work;
        for scale in [1.0, 4.0, 16.0, 0.1, 0.01] {
            match self.raise_past_at(sm, detail, scale) {
                Ok(m) => return Ok(m),
                // (Work and an inset past the middle are the same at any tolerance.)
                Err(w @ (Why::Work | Why::Ends)) => return Err(w),
                Err(w) => why = w,
            }
        }
        Err(why)
    }

    fn raise_past_at(&self, sm: &Sampled, detail: u32, scale: f64) -> Result<Mesh, Why> {
        let mut prof = self.profile(detail);
        let mut levels: Vec<f64> = prof.iter().map(|p| p.0[0]).collect();
        levels.sort_by(f64::total_cmp);
        // Insets that differ by rounding alone are one level (a bevel cut both ways reaches the
        // same inset by two quarter circles, a few ulps apart): the profile takes the level's.
        let twin = 1e-9 * levels.last().copied().unwrap_or(0.0).max(f64::MIN_POSITIVE);
        levels.dedup_by(|b, a| *b - *a <= twin);
        for p in prof.iter_mut() {
            let k = levels.partition_point(|&x| x < p.0[0] - twin);
            p.0[0] = levels[k.min(levels.len() - 1)];
        }
        let s_max = *levels.last().unwrap_or(&0.0);
        let y_top = prof.iter().map(|p| p.0[1]).fold(0.0f64, f64::max);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &sm.q {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let diag = (dist(lo, hi) * dist(lo, hi) + y_top * y_top).sqrt();
        let tau = 100.0 * EDGE_FLOOR * diag;
        // (A caller's floor raises each: a modeller keeps no two points within 20 µm.)
        // (A coarser try scales a caller's floor too; a finer one never goes under it.)
        let tol = |rel: f64| if scale >= 1.0 { rel.max(self.floor) * scale } else { (rel * scale).max(self.floor) };
        let weld = tol(WELD * diag);
        // Events this near a level of the profile happen at it: a node a hair past a level stood
        // microns from that level's corners, under a modeller's floor.
        let snap = tol(0.1 * WELD * diag);
        let near = tol(0.05 * WELD * diag);
        let mut w = Wave {
            lines: Vec::new(),
            verts: Vec::new(),
            nodes: Vec::new(),
            ends: Vec::new(),
            heap: BinaryHeap::new(),
            cands: Vec::new(),
            cand_at: Vec::new(),
            cand_total: 0,
            by_line: Vec::new(),
            seq: 0,
            tau,
            near,
            limit: s_max + snap,
            lo: [lo[0] - tau, lo[1] - tau],
            hi: [hi[0] + tau, hi[1] + tau],
            stretch: 1.0,
        };
        // The lines: each ring's edges, then the round joins' lines at its inward corners.
        let step = TAU / detail as f64;
        let mut join_turn = 0.0f64;
        let mut firsts = Vec::new();
        for r in &sm.ranges {
            let n = r.len();
            let at = |i: usize| sm.q[r.start + (i % n)];
            let first_line = w.lines.len();
            for i in 0..n {
                let d = sub(at(i + 1), at(i));
                let l = len(d);
                let u = [d[0] / l, d[1] / l];
                let nn = [-u[1], u[0]];
                w.lines.push(Line { n: nn, c: dot(nn, at(i)), u, sample: r.start + i });
            }
            firsts.push(first_line);
        }
        let mut corners: Vec<Vec<usize>> = Vec::new();
        for (ri, r) in sm.ranges.iter().enumerate() {
            let n = r.len();
            let mut ring = Vec::new();
            for i in 0..n {
                let (l0, l1) = (firsts[ri] + (i + n - 1) % n, firsts[ri] + i);
                let (u0, u1) = (w.lines[l0].u, w.lines[l1].u);
                let phi = atan2(cross(u0, u1), dot(u0, u1));
                let q = sm.q[r.start + i];
                let node = w.node(q, 0.0);
                let mut chain = vec![l0];
                if phi < 0.0 && -phi > step {
                    let k = ceil(-phi / step) as usize;
                    join_turn = join_turn.max(-phi / k as f64);
                    for j in 1..k {
                        let u = rotate(u0, phi * j as f64 / k as f64);
                        let nn = [-u[1], u[0]];
                        w.lines.push(Line { n: nn, c: dot(nn, q), u, sample: r.start + i });
                        chain.push(w.lines.len() - 1);
                    }
                }
                chain.push(l1);
                for pair in chain.windows(2) {
                    w.by_line.resize_with(w.lines.len(), Vec::new);
                    let v = w.vert(pair[0], pair[1], node)?;
                    ring.push(v);
                }
            }
            corners.push(ring);
        }
        w.by_line.resize_with(w.lines.len(), Vec::new);
        for ring in &corners {
            let n = ring.len();
            for i in 0..n {
                let (v, nx) = (ring[i], ring[(i + 1) % n]);
                w.verts[v].next = nx;
                w.verts[nx].prev = v;
            }
        }
        let first_verts = w.verts.len();
        for v in 0..first_verts {
            w.edge_event(v, 0.0);
            w.split_cands(v, 0.0)?;
        }
        // The events, level by level, and each level's rings. (Each event pops once; what is pushed
        // is bounded by the corners made, two edges each, and the candidates, bounded above.)
        let most_verts = 8 * (first_verts + w.lines.len()) + 64;
        let mut now = 0.0f64;
        let mut snaps: Vec<Vec<Vec<usize>>> = Vec::new();
        for &s in &levels {
            if s > 0.0 {
                while let Some(ev) = w.heap.peek() {
                    if ev.t > s + snap {
                        break;
                    }
                    let ev = w.heap.pop().expect("peeked");
                    let mut t = if ev.t >= s - snap { s } else { ev.t };
                    t = t.max(now);
                    now = t;
                    if w.verts.len() > most_verts {
                        return Err(Why::Work);
                    }
                    match ev.kind {
                        EDGE => w.close(ev.a, ev.b, t)?,
                        _ => w.meet(ev.a, ev.b, t)?,
                    }
                }
            }
            if s > 0.0 {
                w.close_short(s)?;
            }
            let rings = w.rings();
            if !sound(&w, &rings, s) {
                return Err(Why::Mesh);
            }
            snaps.push(rings);
        }
        let welds: Vec<BTreeMap<usize, usize>> = snaps.iter().zip(&levels).map(|(rings, &s)| w.welds(rings, s, weld)).collect();
        self.mesh_of(&w, sm, &prof, &levels, &snaps, &welds, detail, join_turn)
    }

    /// The mesh of the skeleton lifted by the profile.
    #[allow(clippy::too_many_arguments, reason = "the plan's parts, each used once")]
    fn mesh_of(&self, w: &Wave, sm: &Sampled, prof: &[(Pt, bool)], levels: &[f64], snaps: &[Vec<Vec<usize>>], welds: &[BTreeMap<usize, usize>], detail: u32, join_turn: f64) -> Result<Mesh, Why> {
        let snap_of = |k: usize| levels.partition_point(|&x| x < prof[k].0[0]);
        let mut pts = Pts { keys: BTreeMap::new(), points: Vec::new(), flat: Vec::new(), welds: (0..prof.len()).map(|k| welds[snap_of(k)].clone()).collect() };
        let death_t = |v: usize| w.verts[v].death.map_or(f64::INFINITY, |n| w.nodes[n].t);
        let mut surfaces = vec![Surface { name: "bottom".into(), smooth: false, radius: None }, Surface { name: "top".into(), smooth: false, radius: None }];
        let mut faces: Vec<Face> = Vec::new();
        let last = prof.len() - 1;
        let mut prof_err = 0.0f64;
        let mut bands_round = false;
        for j in 0..last {
            let (a, b) = (prof[j].0, prof[j + 1].0);
            let round = prof[j + 1].1;
            let name = step_name(a, b, round);
            let flat_id = surfaces.len() as u32;
            surfaces.push(Surface { name: format!("{name}_{j}"), smooth: round, radius: None });
            let mut curved_ids: Vec<(usize, usize, u32)> = Vec::new();
            let mut surface_of = |surfaces: &mut Vec<Surface>, line: usize| -> u32 {
                let (ri, si) = sm.piece[w.lines[line].sample];
                let seg = &self.rings[ri][si];
                if round && matches!(seg, Seg::Line { .. }) {
                    surfaces[flat_id as usize].smooth = true;
                }
                match seg {
                    _ if a[1] == b[1] => flat_id,
                    Seg::Line { .. } => flat_id,
                    _ => {
                        if let Some(&(_, _, id)) = curved_ids.iter().find(|x| (x.0, x.1) == (ri, si)) {
                            id
                        } else {
                            let id = surfaces.len() as u32;
                            let radius = if let Seg::Arc { r, .. } = seg { Some(*r) } else { None };
                            surfaces.push(Surface { name: format!("{name}_{j}_{ri}_{si}"), smooth: true, radius });
                            curved_ids.push((ri, si, id));
                            id
                        }
                    }
                }
            };
            if a[0] == b[0] {
                // A wall: a quad over each piece of each ring at this inset.
                for ring in &snaps[snap_of(j)] {
                    let n = ring.len();
                    for i in 0..n {
                        let (v, nx) = (ring[i], ring[(i + 1) % n]);
                        let (p0, p1) = (pts.corner(w, prof, v, j), pts.corner(w, prof, nx, j));
                        if p0 == p1 {
                            continue;
                        }
                        let (q0, q1) = (pts.corner(w, prof, v, j + 1), pts.corner(w, prof, nx, j + 1));
                        let surface = surface_of(&mut surfaces, w.verts[v].r);
                        faces.push(Face { verts: vec![p0, p1, q1, q0], surface, normals: None });
                    }
                }
                continue;
            }
            if round {
                bands_round = true;
                if let Some(Step::Quarter { rs, ry, .. }) = self.step_of(j, detail) {
                    let k = crate::detail::segments(0.25, detail) as f64;
                    prof_err = prof_err.max(rs.max(ry) * versin(0.25 * PI / k));
                }
            }
            // A band between two insets: the lower level `kl` and the upper `kh` (in inset).
            let rising = a[0] < b[0];
            let (kl, kh) = if rising { (j, j + 1) } else { (j + 1, j) };
            let band = Band { j, kl, kh, tl: prof[kl].0[0], th: prof[kh].0[0], yl: prof[kl].0[1], yh: prof[kh].0[1] };
            let mut edges: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
            // Each corner's path through the band.
            for v in 0..w.verts.len() {
                let x = &w.verts[v];
                let (t0, t1) = (w.nodes[x.birth].t, death_t(v));
                // A corner born and gone at one inset (a cascade of events at once) still runs
                // from one node to another: an edge at that inset, in each band it bounds.
                let instant = t0 == t1 && x.death != Some(x.birth) && band.tl <= t0 && t0 <= band.th;
                if t0.max(band.tl) >= t1.min(band.th) && !instant {
                    continue;
                }
                let lower = if t0 >= band.tl { pts.at_node(w, &band, x.birth) } else { pts.corner(w, prof, v, kl) };
                let upper = match x.death {
                    Some(d) if t1 <= band.th => pts.at_node(w, &band, d),
                    _ => pts.corner(w, prof, v, kh),
                };
                if lower != upper {
                    edges.entry(x.l).or_default().push((lower, upper));
                    edges.entry(x.r).or_default().push((upper, lower));
                }
            }
            // The pieces at the lower inset and at the upper.
            for (k, up) in [(kl, false), (kh, true)] {
                for ring in &snaps[snap_of(k)] {
                    let n = ring.len();
                    for i in 0..n {
                        let (v, nx) = (ring[i], ring[(i + 1) % n]);
                        let (p0, p1) = (pts.corner(w, prof, v, k), pts.corner(w, prof, nx, k));
                        if p0 != p1 {
                            edges.entry(w.verts[v].r).or_default().push(if up { (p1, p0) } else { (p0, p1) });
                        }
                    }
                }
            }
            // The rings that ended in the band.
            for e in &w.ends {
                if e.t > band.tl && e.t <= band.th {
                    let (h, t) = (pts.at_node(w, &band, e.head), pts.at_node(w, &band, e.tail));
                    if h != t {
                        edges.entry(e.line).or_default().push((h, t));
                    }
                }
            }
            for (line, es) in edges {
                let surface = surface_of(&mut surfaces, line);
                for ring in loops(&pts.flat, es)? {
                    if ring.len() < 3 {
                        return Err(Why::Chain);
                    }
                    let poly: Vec<Pt> = ring.iter().map(|&i| pts.flat[i as usize]).collect();
                    if area2(&poly) <= 0.0 {
                        return Err(Why::Ear);
                    }
                    for t in ears(&pts.flat, ring)? {
                        let verts = if rising { vec![t[0], t[1], t[2]] } else { vec![t[2], t[1], t[0]] };
                        faces.push(Face { verts, surface, normals: None });
                    }
                }
            }
        }
        // The caps: the rings at the first level, facing down, and at the last, facing up.
        for (k, surface, up) in [(0usize, 0u32, false), (last, 1u32, true)] {
            let mut rings: Vec<Vec<u32>> = Vec::new();
            for ring in &snaps[snap_of(k)] {
                let mut ids: Vec<u32> = ring.iter().map(|&v| pts.corner(w, prof, v, k)).collect();
                ids.dedup();
                while ids.len() > 1 && ids.first() == ids.last() {
                    ids.pop();
                }
                if ids.len() >= 3 {
                    rings.push(ids);
                } else if ids.len() > 1 {
                    return Err(Why::Cap);
                }
            }
            for region in regions(&pts.flat, rings)? {
                if region.len() == 1 {
                    let mut v = region[0].clone();
                    if !up {
                        v.reverse();
                    }
                    faces.push(Face { verts: v, surface, normals: None });
                } else {
                    // The cutter's points are the region's own, numbered from 0.
                    let (mut local_pts, mut back, mut local) = (Vec::new(), Vec::new(), Vec::new());
                    for r in &region {
                        let mut lr = Vec::new();
                        for &i in r {
                            lr.push(local_pts.len() as u32);
                            local_pts.push(pts.flat[i as usize]);
                            back.push(i);
                        }
                        local.push(lr);
                    }
                    let tris = cap::cut(&local_pts, &local).map_err(|_| Why::Cap)?;
                    for t in tris {
                        let t = t.map(|i| back[i as usize]);
                        let verts = if up { vec![t[0], t[1], t[2]] } else { vec![t[2], t[1], t[0]] };
                        faces.push(Face { verts, surface, normals: None });
                    }
                }
            }
        }
        // The error: the figure's, an inset sample of a curved piece, the round joins' polygons,
        // and the profile's sag stretched along the fastest corner.
        let mut sec = 0.0f64;
        if let Some(m) = crate::raise::miters(&sm.q, &sm.ranges) {
            for (i, v) in m.iter().enumerate() {
                if sm.curved[i] {
                    sec = sec.max(len(*v) - 1.0);
                }
            }
        }
        let s_max = *levels.last().unwrap_or(&0.0);
        let join = if join_turn > 0.0 { 1.0 / cos(0.5 * join_turn) - 1.0 } else { 0.0 };
        let fig_err = if self.polygon { 0.0 } else { sm.err };
        let chord_error = fig_err + s_max * (sec + join) + if bands_round { prof_err * w.stretch } else { 0.0 };
        let mesh = Mesh { points: pts.points, faces, surfaces, chord_error };
        // It stands where it was asked to: on the first level's height and up to the top's.
        let (y0, y_top) = (prof[0].0[1], prof.iter().map(|p| p.0[1]).fold(f64::NEG_INFINITY, f64::max));
        if !mesh.bounds().is_some_and(|(lo, hi)| lo[1] == y0 && hi[1] == y_top) {
            return Err(Why::Ends);
        }
        mesh.validate((self.rings.len() - 1) as u32).map_err(|_| Why::Mesh)?;
        Ok(mesh)
    }
}

/// A band of the profile between two insets: its index, its lower and upper levels in inset,
/// their insets and their heights.
struct Band {
    j: usize,
    kl: usize,
    kh: usize,
    tl: f64,
    th: f64,
    yl: f64,
    yh: f64,
}

/// The mesh's points, each made once for what it is.
struct Pts {
    keys: BTreeMap<Key, u32>,
    points: Vec<P3>,
    flat: Vec<Pt>,
    /// At each of the profile's levels, the corners welded to another (`Wave::welds`).
    welds: Vec<BTreeMap<usize, usize>>,
}

impl Pts {
    fn get(&mut self, key: Key, p: Pt, y: f64) -> u32 {
        let (points, flat) = (&mut self.points, &mut self.flat);
        *self.keys.entry(key).or_insert_with(|| {
            points.push([p[0], y, -p[1]]);
            flat.push(p);
            (points.len() - 1) as u32
        })
    }
    /// A corner's point at the profile's level `k` (its birth node's, if it was born there).
    fn corner(&mut self, w: &Wave, prof: &[(Pt, bool)], v: usize, k: usize) -> u32 {
        let (s, y) = (prof[k].0[0], prof[k].0[1]);
        let v = self.welds[k].get(&v).copied().unwrap_or(v);
        let x = &w.verts[v];
        if w.nodes[x.birth].t == s {
            self.get(Key::LevelNode(k, x.birth), w.nodes[x.birth].p, y)
        } else {
            self.get(Key::Corner(k, v), w.pos(v, s), y)
        }
    }
    /// A node's point in a band: at a level where its inset is the level's, else between.
    fn at_node(&mut self, w: &Wave, b: &Band, nd: usize) -> u32 {
        let Node { p, t } = w.nodes[nd];
        if t == b.tl {
            self.get(Key::LevelNode(b.kl, nd), p, b.yl)
        } else if t == b.th {
            self.get(Key::LevelNode(b.kh, nd), p, b.yh)
        } else {
            self.get(Key::BandNode(b.j, nd), p, b.yl + (t - b.tl) / (b.th - b.tl) * (b.yh - b.yl))
        }
    }
}

/// Rings (outer ones counter-clockwise, holes clockwise) grouped into regions: each outer ring
/// with the holes inside it (the least outer ring that holds a hole's first point).
fn regions(pts: &[Pt], rings: Vec<Vec<u32>>) -> Result<Vec<Vec<Vec<u32>>>, Why> {
    let poly = |r: &[u32]| r.iter().map(|&i| pts[i as usize]).collect::<Vec<Pt>>();
    let mut outer: Vec<(f64, Vec<Vec<u32>>)> = Vec::new();
    let mut holes = Vec::new();
    for r in rings {
        let a = area2(&poly(&r));
        if a > 0.0 {
            outer.push((a, vec![r]));
        } else if a < 0.0 {
            holes.push(r);
        } else {
            return Err(Why::Cap);
        }
    }
    for h in holes {
        let p = pts[h[0] as usize];
        let mut best: Option<(f64, usize)> = None;
        for (i, (a, rs)) in outer.iter().enumerate() {
            if inside(&poly(&rs[0]), p) && best.is_none_or(|(ba, _)| *a < ba) {
                best = Some((*a, i));
            }
        }
        let Some((_, i)) = best else { return Err(Why::Cap) };
        outer[i].1.push(h);
    }
    Ok(outer.into_iter().map(|o| o.1).collect())
}

/// Whether the wavefront's rings at inset `s` are a well-made region: each outer ring with its
/// holes a well-made outline ([`crate::Outline::validate`]: simple, wound right, nested, no two
/// parts within the floor), and the outer rings clear of each other. This is what makes the
/// triangles of a band between two levels tile the region between them once.
fn sound(w: &Wave, rings: &[Vec<usize>], s: f64) -> bool {
    let mut pts: Vec<Pt> = Vec::new();
    let mut ids: Vec<Vec<u32>> = Vec::new();
    for r in rings {
        let mut ring: Vec<u32> = Vec::new();
        for &v in r {
            let p = w.pos(v, s);
            if ring.last().is_some_and(|&l| pts[l as usize] == p) {
                continue;
            }
            pts.push(p);
            ring.push((pts.len() - 1) as u32);
        }
        while ring.len() > 1 && pts[ring[0] as usize] == pts[*ring.last().expect("not empty") as usize] {
            ring.pop();
        }
        if ring.len() < 3 {
            return false;
        }
        ids.push(ring);
    }
    let Ok(regions) = regions(&pts, ids) else { return false };
    let as_pts = |r: &[u32]| r.iter().map(|&i| pts[i as usize]).collect::<Vec<Pt>>();
    for region in &regions {
        if (crate::Outline { rings: region.iter().map(|r| as_pts(r)).collect(), chord_error: 0.0 }).validate().is_err() {
            return false;
        }
    }
    if regions.len() > 1 {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &pts {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let m = dist(lo, hi);
        let mut all = vec![vec![[lo[0] - m, lo[1] - m], [hi[0] + m, lo[1] - m], [hi[0] + m, hi[1] + m], [lo[0] - m, hi[1] + m]]];
        for region in &regions {
            let mut r = as_pts(&region[0]);
            r.reverse();
            all.push(r);
        }
        if (crate::Outline { rings: all, chord_error: 0.0 }).validate().is_err() {
            return false;
        }
    }
    true
}

/// Whether `p` is inside the polygon (crossings of a ray along +x).
fn inside(poly: &[Pt], p: Pt) -> bool {
    let n = poly.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > p[0] {
                odd = !odd;
            }
        }
    }
    odd
}
