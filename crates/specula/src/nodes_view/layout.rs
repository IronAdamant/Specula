//! Where the nodes view's labels go: a pure, deterministic layout (pixels and box sizes in, boxes
//! out), so that no label covers a dot and no two labels cover each other.
//!
//! **The order:** groups are laid out in the order given (the drawing's: the answer's order of
//! nodes, a group at its first member). **The candidates:** for each group, a box of its label's
//! size is tried at [`RINGS`] rings round its dot, at a distance of the dot's disc radius plus
//! [`GAP`], then [`STEP`] farther each ring; within a ring in this order: right, left, above,
//! below, upper right, lower right, upper left, lower left ([`PER_RING`] in all). The first box
//! wholly inside the picture that covers no dot's disc (every dot's, of every group, its own
//! included) and no label already placed is taken. Where none is free, the group's index alone
//! is tried at the same candidates (`index_only`); where that finds none either, the group is not
//! labelled (`no_room`). Past `max` labels placed, no more are tried (`max_labels`).
//!
//! **The bound:** at most `groups × 2 × CANDIDATES` boxes tried. The dots' discs and the placed
//! boxes are kept in a [`Grid`] of [`CELL`] px buckets, so a box tried is tested only against
//! the discs and boxes in the buckets it touches, each once (not every disc and every box: that
//! was 256 × 96 × 320, about 7.9 million rectangle tests at [`super::MAX_NODES`] groups and
//! [`super::MAX_LABELS`] labels). Counted at the worst case the tests build (256 dots packed on
//! a 3.5 px grid, the longest labels, 64 placed): [`WORST_TESTS`] rectangle tests at most (the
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
/// Candidates in all, for one text.
pub const CANDIDATES: usize = RINGS * PER_RING;
/// A label within this many pixels past its dot's disc touches its dot; farther, it gets a
/// leader line.
pub const TOUCH: f32 = GAP + 1.0;
/// cos 45°, for the diagonal candidates.
const DIAG: f32 = 0.707_106_77;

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
/// The rectangle tests of the worst layout counted (held by a test, and the module's bound).
#[cfg(test)]
pub const WORST_TESTS: usize = 400_000;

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

/// What [`place`] gives: one [`Spot`] per want, in order; the boxes tried; the rectangle tests
/// made (each a box against a disc or a placed box).
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub spots: Vec<Spot>,
    pub tried: usize,
    pub tests: usize,
}

/// The layout, with every disc of `obstacles` (every dot's) kept clear.
pub fn place(wants: &[Want], obstacles: &[Disc], picture: [f32; 2], max: usize) -> Laid {
    let mut discs = Grid::new([0.0, 0.0], picture);
    for d in obstacles {
        discs.insert([d.at[0] - d.r, d.at[1] - d.r, d.r * 2.0, d.r * 2.0]);
    }
    let mut placed = Grid::new([0.0, 0.0], picture);
    let mut count = 0usize;
    let mut spots = Vec::with_capacity(wants.len());
    let (mut tried, mut tests) = (0usize, 0usize);
    for w in wants {
        if count >= max {
            spots.push(Spot::None("max_labels"));
            continue;
        }
        let mut free = |size: [f32; 2]| -> Option<[f32; 4]> {
            if !(size[0] > 0.0 && size[1] > 0.0) {
                return None;
            }
            (0..CANDIDATES).map(|k| candidate(w.disc, size, k)).find(|b| {
                tried += 1;
                let inside = b[0] >= 0.0 && b[1] >= 0.0 && b[0] + b[2] <= picture[0] && b[1] + b[3] <= picture[1];
                inside
                    && !discs.any(*b, |k| {
                        tests += 1;
                        covers(*b, obstacles[k])
                    })
                    && !placed.any(*b, |k| {
                        tests += 1;
                        boxes_overlap(placed.rect(k), *b)
                    })
            })
        };
        let spot = match free(w.size) {
            Some(b) => Spot::Label(b),
            None => match free(w.index_size) {
                Some(b) => Spot::Index(b),
                None => Spot::None("no_room"),
            },
        };
        if let Some(b) = spot.rect() {
            placed.insert(b);
            count += 1;
        }
        spots.push(spot);
    }
    Laid { spots, tried, tests }
}
