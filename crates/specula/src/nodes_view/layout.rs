//! Where the nodes view's labels go: a pure, deterministic layout (pixels and box sizes in, boxes
//! out), so that no label covers a dot and no two labels cover each other.
//!
//! **The order:** groups are laid out in the order given ([`place_in`]: the nodes view gives
//! numbers-only (hollow) groups before placed ones, within each a group of one node before a group
//! of coincident nodes, then the answer's order of nodes, a group at its first member: so a face's
//! features take the near places before a ring or a stacked centre). **The candidates:** for each group, a box of its label's
//! size is tried at [`RINGS`] rings round its dot, at a distance of the dot's disc radius plus
//! [`GAP`], then [`STEP`] farther each ring; within a ring in this order: right, left, above,
//! below, upper right, lower right, upper left, lower left ([`PER_RING`] in all). The first box
//! taken is one wholly inside the picture that covers no dot's disc (every dot's, of every group,
//! its own included), comes within [`BOX_GAP`] of no label already placed and lies across no
//! leader already placed, and whose own leader (where it needs one: [`leader_of`]) passes over no
//! other dot's disc ([`leader_over_disc`]), under no placed box and across no placed leader.
//! Where none is free, the group's index alone is tried at the first [`INDEX_RINGS`] rings only
//! (`index_only`, near its dot); where that finds none either, the group is not labelled
//! (`no_room`, and the picture marks its dot). Past `max` labels placed, no more are tried
//! (`max_labels`).
//!
//! **The bound:** at most `groups × (RINGS + INDEX_RINGS) × PER_RING` boxes tried. The dots'
//! discs, the placed boxes and the placed leaders (by their bounding boxes; a leader is under
//! 64 px, so at most 3 × 3 buckets) are kept in [`Grid`]s of [`CELL`] px buckets, so a box or a
//! leader tried is tested only against what is in the buckets it touches, each once (not every
//! disc, box and leader: the all-pairs count the tests hold it against). Counted at the worst
//! case the tests build (256 dots packed on a 3.5 px grid, the longest labels, 64 placed):
//! [`WORST_TESTS`] tests at most, each a box or a leader against a disc, a box or a leader (the
//! counts tried and tested are returned).
//!
//! Every number is f32 arithmetic of adds, multiplies and compares (no square roots, no platform
//! functions): the same inputs give the same boxes.

/// Pixels between a dot's disc and a label at the nearest ring.
pub const GAP: f32 = 2.0;
/// Pixels between two rings.
pub const STEP: f32 = 10.0;
/// Rings tried round a dot.
pub const RINGS: usize = 6;
/// Candidates in one ring.
pub const PER_RING: usize = 8;
/// Candidates in all, for one label (the index alone: [`INDEX_RINGS`] rings).
#[cfg(test)]
pub const CANDIDATES: usize = RINGS * PER_RING;
/// A label within this many pixels past its dot's disc touches its dot; farther, it gets a
/// leader line.
pub const TOUCH: f32 = GAP + 1.0;
/// cos 45°, for the diagonal candidates.
pub const DIAG: f32 = 0.707_106_77;
/// Pixels kept between any two label boxes (a candidate is tested against the placed boxes with
/// itself grown by this much on every side).
pub const BOX_GAP: f32 = 3.0;
/// Rings the index alone is tried at: within [`GAP`] + [`STEP`] (12 px) of the disc.
pub const INDEX_RINGS: usize = 2;

/// A line segment in pixels: `(from, to)`.
pub type Seg = ([f32; 2], [f32; 2]);

/// A label's leader where its box does not touch its dot: from the box's nearest point to the
/// dot's centre (painted under the dot, so it is seen from the box to the disc's edge).
pub fn leader_of(b: [f32; 4], d: Disc) -> Option<Seg> {
    (!touches(b, d)).then(|| (nearest_on_box(d.at, b), d.at))
}

/// The squared distance from a point to a segment.
pub fn dist2_to_seg(p: [f32; 2], s: Seg) -> f32 {
    let (a, b) = s;
    let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
    let (wx, wy) = (p[0] - a[0], p[1] - a[1]);
    let l = ux * ux + uy * uy;
    let t = if l > 0.0 { ((wx * ux + wy * uy) / l).clamp(0.0, 1.0) } else { 0.0 };
    let (ex, ey) = (wx - t * ux, wy - t * uy);
    ex * ex + ey * ey
}

/// Whether a leader ending at its dot `own` passes over the disc `o`. A disc whose centre is
/// within the larger of the two radii of the dot's centre is at the dot's own place (its group,
/// or a dot over it): not counted.
pub fn leader_over_disc(s: Seg, own: Disc, o: Disc) -> bool {
    let (dx, dy) = (o.at[0] - own.at[0], o.at[1] - own.at[1]);
    let m = own.r.max(o.r);
    dx * dx + dy * dy >= m * m && dist2_to_seg(o.at, s) < o.r * o.r
}

/// Whether a segment passes through a box's interior (a part of it of some length inside, not
/// along an edge or through a corner alone).
pub fn seg_in_box(s: Seg, b: [f32; 4]) -> bool {
    let (a, e) = s;
    let d = [e[0] - a[0], e[1] - a[1]];
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d[0], a[0] - b[0]), (d[0], b[0] + b[2] - a[0]), (-d[1], a[1] - b[1]), (d[1], b[1] + b[3] - a[1])] {
        if p == 0.0 {
            if q <= 0.0 {
                return false;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    t0 < t1
}

fn orient(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether two segments cross (each one's ends strictly on both sides of the other).
pub fn segs_cross(s: Seg, t: Seg) -> bool {
    let apart = |u: f32, v: f32| (u > 0.0 && v < 0.0) || (u < 0.0 && v > 0.0);
    apart(orient(t.0, t.1, s.0), orient(t.0, t.1, s.1)) && apart(orient(s.0, s.1, t.0), orient(s.0, s.1, t.1))
}

/// A segment's bounding box `[x, y, w, h]`.
pub fn seg_box(s: Seg) -> [f32; 4] {
    let (a, b) = s;
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, a[0].max(b[0]) - x, a[1].max(b[1]) - y]
}

/// A box grown by [`BOX_GAP`] on every side.
pub fn grown(b: [f32; 4]) -> [f32; 4] {
    [b[0] - BOX_GAP, b[1] - BOX_GAP, b[2] + BOX_GAP * 2.0, b[3] + BOX_GAP * 2.0]
}

/// The gap between two boxes: the larger of the two axes' gaps (0 where they overlap).
pub fn box_gap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let gx = (b[0] - (a[0] + a[2])).max(a[0] - (b[0] + b[2]));
    let gy = (b[1] - (a[1] + a[3])).max(a[1] - (b[1] + b[3]));
    gx.max(gy).max(0.0)
}

/// A dot's disc, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub at: [f32; 2],
    pub r: f32,
}

/// One group to label: its disc (the dot it points at) and the sizes of its label's box and of
/// its index-only box (`[0, 0]`: no index-only text to try).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub disc: Disc,
    pub size: [f32; 2],
    pub index_size: [f32; 2],
}

/// Where a group's label went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// The label, `[x, y, w, h]`.
    Label([f32; 4]),
    /// Its index alone (no room for the label).
    Index([f32; 4]),
    /// Not labelled: `no_room` or `max_labels`.
    None(&'static str),
}

impl Spot {
    pub fn rect(&self) -> Option<[f32; 4]> {
        match *self {
            Spot::Label(r) | Spot::Index(r) => Some(r),
            Spot::None(_) => None,
        }
    }
}

/// Whether two boxes `[x, y, w, h]` share any area (touching edges do not).
pub fn boxes_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The squared distance from a point to a box (0 inside).
pub fn dist2_to_box(p: [f32; 2], b: [f32; 4]) -> f32 {
    let dx = (b[0] - p[0]).max(0.0).max(p[0] - (b[0] + b[2]));
    let dy = (b[1] - p[1]).max(0.0).max(p[1] - (b[1] + b[3]));
    dx * dx + dy * dy
}

/// The nearest point of a box to a point.
pub fn nearest_on_box(p: [f32; 2], b: [f32; 4]) -> [f32; 2] {
    [p[0].clamp(b[0], b[0] + b[2]), p[1].clamp(b[1], b[1] + b[3])]
}

/// Whether a box covers any of a disc (its interior).
pub fn covers(b: [f32; 4], d: Disc) -> bool {
    dist2_to_box(d.at, b) < d.r * d.r
}

/// Whether a label box touches its dot (within [`TOUCH`] of its disc): no leader is needed.
pub fn touches(b: [f32; 4], d: Disc) -> bool {
    let reach = d.r + TOUCH;
    dist2_to_box(d.at, b) <= reach * reach
}

/// The `k`th candidate's box for a label of `size` round `d` (`k < CANDIDATES`).
pub fn candidate(d: Disc, size: [f32; 2], k: usize) -> [f32; 4] {
    let [w, h] = size;
    let [x, y] = d.at;
    let r = d.r + GAP + STEP * (k / PER_RING) as f32;
    let q = r * DIAG;
    let [left, top] = match k % PER_RING {
        0 => [x + r, y - h * 0.5],
        1 => [x - r - w, y - h * 0.5],
        2 => [x - w * 0.5, y - r - h],
        3 => [x - w * 0.5, y + r],
        4 => [x + q, y - q - h],
        5 => [x + q, y + q],
        6 => [x - q - w, y - q - h],
        _ => [x - q - w, y + q],
    };
    [left, top, w, h]
}

/// The side of one bucket of a [`Grid`], pixels.
pub const CELL: f32 = 32.0;
/// Most buckets along one side of a [`Grid`] (a 2048 px picture's 64); past it, the last bucket
/// takes the rest.
pub const MOST_CELLS: usize = 64;
/// The tests of the worst layout counted (held by a test, and the module's bound): "packed,
/// middle" counted 407,087 once leaders were kept clear (all pairs on it: 2,835,352); before,
/// the bound was 400,000.
#[cfg(test)]
pub const WORST_TESTS: usize = 600_000;

/// Rectangles bucketed in a uniform grid of [`CELL`] px over an extent: a query meets only the
/// rectangles in the buckets it touches, each once. Every mapping from a coordinate to a bucket
/// is monotone (clamped at the edges), so two rectangles that share any point share a bucket.
pub struct Grid {
    origin: [f32; 2],
    cols: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
    rects: Vec<[f32; 4]>,
}

impl Grid {
    /// A grid from `origin` over `extent` pixels.
    pub fn new(origin: [f32; 2], extent: [f32; 2]) -> Grid {
        let n = |e: f32| ((e / CELL) as usize).saturating_add(1).clamp(1, MOST_CELLS);
        let (cols, rows) = (n(extent[0]), n(extent[1]));
        Grid { origin, cols, rows, cells: vec![Vec::new(); cols * rows], rects: Vec::new() }
    }

    fn at(v: f32, o: f32, n: usize) -> usize {
        (((v - o) / CELL) as i64).clamp(0, n as i64 - 1) as usize
    }

    /// The buckets `r` touches: first column, first row, last column, last row.
    fn span(&self, r: [f32; 4]) -> [usize; 4] {
        let [ox, oy] = self.origin;
        [Self::at(r[0], ox, self.cols), Self::at(r[1], oy, self.rows), Self::at(r[0] + r[2], ox, self.cols), Self::at(r[1] + r[3], oy, self.rows)]
    }

    /// Adds a rectangle `[x, y, w, h]`; its number is the count added before it.
    pub fn insert(&mut self, r: [f32; 4]) {
        let k = self.rects.len() as u32;
        let [x0, y0, x1, y1] = self.span(r);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.cells[y * self.cols + x].push(k);
            }
        }
        self.rects.push(r);
    }

    /// The `k`th rectangle added.
    pub fn rect(&self, k: usize) -> [f32; 4] {
        self.rects[k]
    }

    /// Calls `hit` with each rectangle in the buckets `r` touches, once each (at the first
    /// bucket it shares with `r`), until `hit` says yes; whether it did.
    pub fn any(&self, r: [f32; 4], mut hit: impl FnMut(usize) -> bool) -> bool {
        let [x0, y0, x1, y1] = self.span(r);
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &k in &self.cells[y * self.cols + x] {
                    let s = self.span(self.rects[k as usize]);
                    if x == s[0].max(x0) && y == s[1].max(y0) && hit(k as usize) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// What [`place`] gives: one [`Spot`] per want, in order; the boxes tried; the tests made (each
/// a box or a leader against a disc, a placed box or a placed leader).
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub spots: Vec<Spot>,
    pub tried: usize,
    pub tests: usize,
}

/// The layout in the order given, with every disc of `obstacles` (every dot's) kept clear.
#[cfg(test)]
pub fn place(wants: &[Want], obstacles: &[Disc], picture: [f32; 2], max: usize) -> Laid {
    place_in(wants, &(0..wants.len()).collect::<Vec<_>>(), obstacles, picture, max)
}

/// [`place`], laying the wants out in `order` (a permutation of their indices; one left out stays
/// `max_labels`); the spots are given back in the wants' own order.
pub fn place_in(wants: &[Want], order: &[usize], obstacles: &[Disc], picture: [f32; 2], max: usize) -> Laid {
    let mut discs = Grid::new([0.0, 0.0], picture);
    for d in obstacles {
        discs.insert([d.at[0] - d.r, d.at[1] - d.r, d.r * 2.0, d.r * 2.0]);
    }
    let mut placed = Grid::new([0.0, 0.0], picture);
    let mut leaders = Grid::new([0.0, 0.0], picture);
    let mut segs: Vec<Seg> = Vec::new();
    let mut count = 0usize;
    let mut spots = vec![Spot::None("max_labels"); wants.len()];
    let (mut tried, mut tests) = (0usize, 0usize);
    for &i in order {
        let Some(w) = wants.get(i) else { continue };
        if count >= max {
            continue;
        }
        let mut free = |size: [f32; 2], rings: usize| -> Option<([f32; 4], Option<Seg>)> {
            if !(size[0] > 0.0 && size[1] > 0.0) {
                return None;
            }
            (0..rings * PER_RING).map(|k| candidate(w.disc, size, k)).find_map(|b| {
                tried += 1;
                let inside = b[0] >= 0.0 && b[1] >= 0.0 && b[0] + b[2] <= picture[0] && b[1] + b[3] <= picture[1];
                let g = grown(b);
                let clear = inside
                    && !discs.any(b, |k| {
                        tests += 1;
                        covers(b, obstacles[k])
                    })
                    && !placed.any(g, |k| {
                        tests += 1;
                        boxes_overlap(placed.rect(k), g)
                    })
                    && !leaders.any(b, |k| {
                        tests += 1;
                        seg_in_box(segs[k], b)
                    });
                if !clear {
                    return None;
                }
                let lead = leader_of(b, w.disc);
                if let Some(s) = lead {
                    let sb = seg_box(s);
                    let blocked = discs.any(sb, |k| {
                        tests += 1;
                        leader_over_disc(s, w.disc, obstacles[k])
                    }) || placed.any(sb, |k| {
                        tests += 1;
                        seg_in_box(s, placed.rect(k))
                    }) || leaders.any(sb, |k| {
                        tests += 1;
                        segs_cross(s, segs[k])
                    });
                    if blocked {
                        return None;
                    }
                }
                Some((b, lead))
            })
        };
        let (spot, lead) = match free(w.size, RINGS) {
            Some((b, l)) => (Spot::Label(b), l),
            None => match free(w.index_size, INDEX_RINGS) {
                Some((b, l)) => (Spot::Index(b), l),
                None => (Spot::None("no_room"), None),
            },
        };
        if let Some(b) = spot.rect() {
            placed.insert(b);
            count += 1;
        }
        if let Some(s) = lead {
            leaders.insert(seg_box(s));
            segs.push(s);
        }
        spots[i] = spot;
    }
    Laid { spots, tried, tests }
}
