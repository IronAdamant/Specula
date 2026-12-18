//! Level cuts of a figure (FORM_MEND 1, "Numbers"): the triangles cut by a level plane, the
//! cut's runs across the figure, and what each height's runs say about the trunk and the legs.
//!
//! Exact: each number comes from where the plane meets the triangles' edges, never from
//! pixels. A figure stands in our convention (+Y up, facing +Z, the floor at `y = 0`, the
//! midline at `x = 0`, the vertical through the ankle at `z = 0`) before it is cut.

/// A figure as triangles, metres.
#[derive(Clone, Debug, Default)]
pub struct Figure {
    pub positions: Vec<[f64; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl Figure {
    /// The least and the greatest of each axis, or `None` for an empty figure.
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let first = *self.positions.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &self.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }
}

/// One piece of a cut, in the level plane: `(x, z)` at each end.
pub type Segment = [[f64; 2]; 2];

/// Where the level plane `y` meets the figure: one segment for each triangle it crosses.
///
/// A vertex at `y` or above counts as above, so a closed surface gives closed loops. Each edge's
/// crossing is computed with its two ends in one order (by position), so the two triangles that
/// share an edge, welded or not, give the same point to the last bit and a loop has no gaps.
pub fn cut(fig: &Figure, y: f64) -> Vec<Segment> {
    let mut out = Vec::new();
    for t in &fig.tris {
        let p = [fig.positions[t[0] as usize], fig.positions[t[1] as usize], fig.positions[t[2] as usize]];
        let above = [p[0][1] >= y, p[1][1] >= y, p[2][1] >= y];
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [[0.0f64; 2]; 2];
        let mut n = 0;
        for (a, b) in [(0usize, 1usize), (1, 2), (2, 0)] {
            if above[a] != above[b] && n < 2 {
                ends[n] = crossing(p[a], p[b], y);
                n += 1;
            }
        }
        if n == 2 {
            out.push(ends);
        }
    }
    out
}

/// Where the edge `a`–`b` meets the plane `y`, computed from the lower end in a fixed order.
fn crossing(a: [f64; 3], b: [f64; 3], y: f64) -> [f64; 2] {
    let (p, q) = if (a[1], a[0], a[2]) <= (b[1], b[0], b[2]) { (a, b) } else { (b, a) };
    let t = (y - p[1]) / (q[1] - p[1]);
    [p[0] + t * (q[0] - p[0]), p[2] + t * (q[2] - p[2])]
}

/// A run of a cut: an interval of `x` the cut covers without a break, and the depth (`z`) its
/// segments span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub x0: f64,
    pub x1: f64,
    pub z0: f64,
    pub z1: f64,
}

impl Run {
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn depth(&self) -> f64 {
        self.z1 - self.z0
    }
    pub fn mid(&self) -> [f64; 2] {
        [(self.x0 + self.x1) * 0.5, (self.z0 + self.z1) * 0.5]
    }
}

/// Two runs closer than this (metres) are one: a loop's segments meet exactly (see [`cut`]);
/// this only absorbs the last bit of two crossings of an unwelded seam.
const JOIN: f64 = 1e-7;

/// The cut's runs across `x`, left to right. A closed loop's segments chain, so each loop lies
/// in one run; loops whose `x` overlap (an eyeball inside the head) share it.
pub fn runs(segs: &[Segment]) -> Vec<Run> {
    let mut spans: Vec<Run> = segs
        .iter()
        .map(|s| Run {
            x0: s[0][0].min(s[1][0]),
            x1: s[0][0].max(s[1][0]),
            z0: s[0][1].min(s[1][1]),
            z1: s[0][1].max(s[1][1]),
        })
        .collect();
    spans.sort_by(|a, b| a.x0.total_cmp(&b.x0).then(a.x1.total_cmp(&b.x1)));
    let mut out: Vec<Run> = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(r) if s.x0 <= r.x1 + JOIN => {
                r.x1 = r.x1.max(s.x1);
                r.z0 = r.z0.min(s.z0);
                r.z1 = r.z1.max(s.z1);
            }
            _ => out.push(s),
        }
    }
    out
}

/// How near (metres) two ends of segments must be to be joined into one loop: well under any
/// feature of a body, well over the last bits of two crossings of one edge.
const LINK: f64 = 1e-6;

/// A loop of a cut: the points in order (a closed loop's last point is its first again).
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub pts: Vec<[f64; 2]>,
    /// Whether its ends met (a mesh with a hole gives an open chain, closed straight across).
    pub closed: bool,
}

impl Loop {
    /// The area inside it (a chain left open is closed straight across), m².
    pub fn area(&self) -> f64 {
        let n = self.pts.len();
        let twice: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        twice.abs() * 0.5
    }
    /// Its least and greatest `x` and `z`: `[x0, x1, z0, z1]`.
    pub fn extent(&self) -> [f64; 4] {
        self.pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])])
    }
}

/// The cut's segments joined end to end into loops. Two ends within [`LINK`] are one point;
/// where more than two ends meet at a point (a surface touching itself), the nearest, then the
/// first, is taken.
pub fn loops(segs: &[Segment]) -> Vec<Loop> {
    use std::collections::BTreeMap;
    struct PointGroup {
        pos: [f64; 2],
        entries: Vec<(usize, usize)>,
        head: usize,
    }
    impl PointGroup {
        fn first_unused(&mut self, used: &[bool]) -> Option<(usize, usize)> {
            while self.head < self.entries.len() && used[self.entries[self.head].0] {
                self.head += 1;
            }
            self.entries.get(self.head).copied()
        }
    }
    let cell_key = |p: [f64; 2]| ((p[0] / LINK).floor() as i64, (p[1] / LINK).floor() as i64);
    let exact_key = |p: [f64; 2]| {
        let bits = |v: f64| if v == 0.0 { 0.0f64.to_bits() } else { v.to_bits() };
        (bits(p[0]), bits(p[1]))
    };
    let mut exact: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    let mut groups: Vec<PointGroup> = Vec::new();
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    let mut seg_group: Vec<[usize; 2]> = vec![[usize::MAX; 2]; segs.len()];
    for (i, s) in segs.iter().enumerate() {
        for (e, &p) in s.iter().enumerate() {
            if !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            let g = *exact.entry(exact_key(p)).or_insert_with(|| {
                let id = groups.len();
                groups.push(PointGroup { pos: p, entries: Vec::new(), head: 0 });
                grid.entry(cell_key(p)).or_default().push(id);
                id
            });
            groups[g].entries.push((i, e));
            seg_group[i][e] = g;
        }
    }
    let mut used = vec![false; segs.len()];
    // An unused segment with an end at `p`, and that end.
    let mut next = |cur_g: usize, p: [f64; 2], used: &[bool]| -> Option<(usize, usize)> {
        if cur_g == usize::MAX {
            return None;
        }
        // Exact coordinate match (distance 0): strictly nearest, and `entries` is already in
        // ascending `(i, e)` order.
        if let Some(hit) = groups[cur_g].first_unused(used) {
            return Some(hit);
        }
        let (kx, kz) = cell_key(p);
        let mut best: Option<(f64, usize, usize)> = None;
        for dx in -1..=1 {
            let Some(nx) = kx.checked_add(dx) else {
                continue;
            };
            for dz in -1..=1 {
                let Some(nz) = kz.checked_add(dz) else {
                    continue;
                };
                let Some(cell) = grid.get_mut(&(nx, nz)) else {
                    continue;
                };
                let mut idx = 0;
                while idx < cell.len() {
                    let g = cell[idx];
                    let Some((i, e)) = groups[g].first_unused(used) else {
                        cell.swap_remove(idx);
                        continue;
                    };
                    let q = groups[g].pos;
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if d <= LINK && best.is_none_or(|(bd, bi, be)| (d, i, e) < (bd, bi, be)) {
                        best = Some((d, i, e));
                    }
                    idx += 1;
                }
            }
        }
        best.map(|(_, i, e)| (i, e))
    };
    let mut out = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut pts = vec![segs[start][0], segs[start][1]];
        let mut tail = seg_group[start][1];
        while let Some((i, e)) = next(tail, pts[pts.len() - 1], &used) {
            used[i] = true;
            pts.push(segs[i][1 - e]);
            tail = seg_group[i][1 - e];
        }
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        let mut closed = (a[0] - b[0]).hypot(a[1] - b[1]) <= LINK;
        if !closed {
            // Open: go on from the start the other way, then the chain is one piece.
            let mut back = Vec::new();
            let mut head = seg_group[start][0];
            while let Some((i, e)) = next(head, *back.last().unwrap_or(&pts[0]), &used) {
                used[i] = true;
                back.push(segs[i][1 - e]);
                head = seg_group[i][1 - e];
            }
            back.reverse();
            back.extend(pts);
            pts = back;
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            closed = (a[0] - b[0]).hypot(a[1] - b[1]) <= LINK;
        }
        out.push(Loop { pts, closed });
    }
    out
}

/// How full a section is and where it is widest: of the largest loop of a run (the trunk's own
/// loop, not an arm's that lies in the same span of x).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The area inside the loop over the area of the ellipse of the loop's own width and depth:
    /// 1 an ellipse, 4/pi (1.273) a rectangle, 2/pi (0.637) a diamond.
    pub full: f64,
    /// Where, front to back, the loop is widest (its extent in `x` at that `z`): a fraction of
    /// its depth from its back (0) to its front (1). Where it is equally widest over a stretch
    /// (a box: all of it), the middle of that stretch, from the first to the last `z` where it
    /// is widest (to 1e-9 of the width).
    pub widest_at: f64,
    /// The loop's own width and depth, metres, and whether its ends met.
    pub width: f64,
    pub depth: f64,
    pub closed: bool,
}

/// The [`Shape`] of a loop, `None` for a loop of no width or depth.
pub fn shape(l: &Loop) -> Option<Shape> {
    let [x0, x1, z0, z1] = l.extent();
    let (width, depth) = (x1 - x0, z1 - z0);
    if width <= 0.0 || depth <= 0.0 || l.pts.len() < 3 {
        return None;
    }
    let full = l.area() / (std::f64::consts::FRAC_PI_4 * width * depth);
    // The loop's extent in x at each corner's z: between two corners' z every edge's x is linear
    // in z and (for a loop that does not cross itself) the edges keep their order, so the extent
    // is linear there too and greatest at a corner.
    let mut zs: Vec<f64> = l.pts.iter().map(|p| p[1]).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup();
    let (mut lo, mut hi) = (vec![f64::MAX; zs.len()], vec![f64::MIN; zs.len()]);
    let n = l.pts.len();
    for k in 0..n {
        let (a, b) = (l.pts[k], l.pts[(k + 1) % n]);
        let (za, zb) = (a[1].min(b[1]), a[1].max(b[1]));
        let from = zs.partition_point(|&z| z < za);
        for (j, &z) in zs.iter().enumerate().skip(from) {
            if z > zb {
                break;
            }
            let xs = if a[1] == b[1] {
                [a[0], b[0]]
            } else {
                let t = (z - a[1]) / (b[1] - a[1]);
                let x = a[0] + t * (b[0] - a[0]);
                [x, x]
            };
            for x in xs {
                lo[j] = lo[j].min(x);
                hi[j] = hi[j].max(x);
            }
        }
    }
    let w: Vec<f64> = lo.iter().zip(&hi).map(|(l, h)| h - l).collect();
    let most = w.iter().copied().fold(0.0, f64::max);
    let near = |v: f64| v >= most - 1e-9 * most;
    let first = w.iter().position(|&v| near(v))?;
    let last = w.iter().rposition(|&v| near(v))?;
    let widest_at = ((zs[first] + zs[last]) * 0.5 - z0) / depth;
    Some(Shape { full, widest_at, width, depth, closed: l.closed })
}

/// The shape of the largest loop (by area) that lies in the run `r`, `None` where none does.
pub fn shape_in(loops: &[Loop], r: &Run) -> Option<Shape> {
    loops
        .iter()
        .filter(|l| {
            let e = l.extent();
            e[0] >= r.x0 - LINK && e[1] <= r.x1 + LINK
        })
        .map(|l| (l.area(), l))
        .fold(None::<(f64, &Loop)>, |best, (a, l)| if best.is_none_or(|(b, _)| a > b) { Some((a, l)) } else { best })
        .and_then(|(_, l)| shape(l))
}

/// What one height's cut says (metres; the figure in our convention).
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// Height from the floor, metres.
    pub y: f64,
    /// How many runs the cut has.
    pub runs: usize,
    /// The whole cut's least and greatest `x`.
    pub whole: Option<[f64; 2]>,
    /// The run that holds the midline (`x = 0`): the trunk, the neck and head, or two thighs
    /// that touch. Arms held away are runs of their own and are left out.
    pub trunk: Option<Run>,
    /// With no run on the midline: the run nearest it on the figure's right (`x < 0`) and on its
    /// left (`x > 0`): the legs, and the feet.
    pub leg_r: Option<Run>,
    pub leg_l: Option<Run>,
}

impl Level {
    /// The gap between the two legs, when both are there.
    pub fn gap(&self) -> Option<f64> {
        Some(self.leg_l?.x0 - self.leg_r?.x1)
    }
}

/// The cut at height `y`, read as [`Level`].
pub fn level(fig: &Figure, y: f64) -> Level {
    level_of(&cut(fig, y), y)
}

/// The cut at height `y`, read as [`Level`], and the [`Shape`] of the trunk's run and of each
/// leg's (its largest loop's).
pub fn measure(fig: &Figure, y: f64) -> (Level, [Option<Shape>; 3]) {
    let segs = cut(fig, y);
    let l = level_of(&segs, y);
    let ls = loops(&segs);
    let shapes = [l.trunk, l.leg_r, l.leg_l].map(|r| r.and_then(|r| shape_in(&ls, &r)));
    (l, shapes)
}

fn level_of(segs: &[Segment], y: f64) -> Level {
    let rs = runs(segs);
    let whole = (!rs.is_empty()).then(|| [rs[0].x0, rs.iter().map(|r| r.x1).fold(f64::MIN, f64::max)]);
    let trunk = rs.iter().copied().find(|r| r.x0 <= 0.0 && 0.0 <= r.x1);
    let (leg_r, leg_l) = if trunk.is_some() {
        (None, None)
    } else {
        (rs.iter().copied().rfind(|r| r.x1 < 0.0), rs.iter().copied().find(|r| r.x0 > 0.0))
    };
    Level { y, runs: rs.len(), whole, trunk, leg_r, leg_l }
}

/// The figure's own axis, in our convention: the line from the ankles' middle to the head's
/// middle that the lean check measures, extended above and below them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyAxis {
    /// Two points of it, `(y, z)`, metres: the middle of the cut at the ankles (0.08 of stature)
    /// and the middle of the head's run (0.93 of stature).
    pub ankles: [f64; 2],
    pub head: [f64; 2],
    /// How far it leans from the vertical, degrees, all told (forward and sideways).
    pub lean_deg: f64,
}

impl BodyAxis {
    /// Where the axis lies front to back (`z`, metres) at the height `y`.
    pub fn z_at(&self, y: f64) -> f64 {
        self.ankles[1] + (y - self.ankles[0]) * (self.head[1] - self.ankles[1]) / (self.head[0] - self.ankles[0])
    }
    /// How far it leans forward (+z), degrees.
    pub fn forward_deg(&self) -> f64 {
        (self.head[1] - self.ankles[1]).atan2(self.head[0] - self.ankles[0]).to_degrees()
    }
}

/// How many heights a table has: one in the middle of each hundredth of the range it cuts.
pub const LEVELS: usize = 100;

/// The range of heights a table cuts, fractions of stature (`--from`, `--to`): the whole figure
/// unless told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

impl Span {
    pub const WHOLE: Span = Span { from: 0.0, to: 1.0 };
    /// The least a range may span: a hundredth of stature, so that its hundred levels lie at least
    /// a ten-thousandth of stature apart.
    pub const LEAST: f64 = 0.01;

    pub fn is_whole(&self) -> bool {
        *self == Span::WHOLE
    }
    /// The heights of a table, as fractions of stature: the middle of each hundredth of the range,
    /// so that no cut lies on its ends (the floor or the crown, for the whole).
    pub fn fractions(self) -> impl Iterator<Item = f64> {
        (0..LEVELS).map(move |i| self.from + (i as f64 + 0.5) / LEVELS as f64 * (self.to - self.from))
    }
    /// A height as the tables write it: three places for the whole figure, five for a range (its
    /// levels lie closer).
    pub fn h(&self, h: f64) -> String {
        if self.is_whole() { format!("{h:.3}") } else { format!("{h:.5}") }
    }
}

/// The table's columns, in order; each a fraction of stature. The columns before `axis_z` keep
/// the meaning they had when the table was first written; new ones are added at the end.
pub const COLUMNS: [&str; 20] = [
    "h",
    "whole_w",
    "trunk_w",
    "trunk_d",
    "trunk_front",
    "trunk_back",
    "leg_r_w",
    "leg_r_d",
    "leg_l_w",
    "leg_l_d",
    "leg_gap",
    "leg_r_mid_x",
    "leg_l_mid_x",
    "axis_z",
    "trunk_full",
    "trunk_widest_at",
    "leg_r_full",
    "leg_r_widest_at",
    "leg_l_full",
    "leg_l_widest_at",
];

/// How many values a row has: every column after `h`.
pub const VALUES: usize = COLUMNS.len() - 1;

/// One row's values, `None` where the cut has no such run.
pub type Values = [Option<f64>; VALUES];

/// One row of the table: every column of [`COLUMNS`] after `h`, as a fraction of `stature`,
/// `None` where the cut has no such run. `axis_z`: where the figure's axis lies at this height
/// (metres, from the ankles' vertical), when it is known.
pub fn row(l: &Level, shapes: &[Option<Shape>; 3], axis_z: Option<f64>, stature: f64) -> Values {
    let s = |v: f64| Some(v / stature);
    let w = l.whole.map(|[a, b]| (b - a) / stature);
    let [t, r, lf] = shapes.map(|s| s.map(|s| (s.full, s.widest_at)));
    [
        w,
        l.trunk.and_then(|r| s(r.width())),
        l.trunk.and_then(|r| s(r.depth())),
        l.trunk.and_then(|r| s(r.z1)),
        l.trunk.and_then(|r| s(r.z0)),
        l.leg_r.and_then(|r| s(r.width())),
        l.leg_r.and_then(|r| s(r.depth())),
        l.leg_l.and_then(|r| s(r.width())),
        l.leg_l.and_then(|r| s(r.depth())),
        l.gap().and_then(s),
        l.leg_r.and_then(|r| s(r.mid()[0])),
        l.leg_l.and_then(|r| s(r.mid()[0])),
        axis_z.and_then(s),
        t.map(|v| v.0),
        t.map(|v| v.1),
        r.map(|v| v.0),
        r.map(|v| v.1),
        lf.map(|v| v.0),
        lf.map(|v| v.1),
    ]
}

/// The whole table of a figure of this stature: `(fraction, row)` for each of [`LEVELS`].
pub fn table(fig: &Figure, stature: f64, span: Span, axis: Option<&BodyAxis>) -> Vec<(f64, Values)> {
    span.fractions()
        .map(|h| {
            let (l, shapes) = measure(fig, h * stature);
            (h, row(&l, &shapes, axis.map(|a| a.z_at(h * stature)), stature))
        })
        .collect()
}

/// Of the largest loops a table's shapes are taken from (the trunk's and each leg's, at each
/// level), how many were open chains (a hole in the mesh, closed straight across), and how many
/// there were.
pub fn open_loops(fig: &Figure, stature: f64, span: Span) -> (usize, usize) {
    let mut n = (0, 0);
    for h in span.fractions() {
        let segs = cut(fig, h * stature);
        let l = level_of(&segs, h * stature);
        let ls = loops(&segs);
        for r in [l.trunk, l.leg_r, l.leg_l].into_iter().flatten() {
            if let Some(s) = shape_in(&ls, &r) {
                n.1 += 1;
                n.0 += usize::from(!s.closed);
            }
        }
    }
    n
}

fn cell(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.4}"))
}

/// The table as TSV: comment lines (`#`) saying what it is, a header, a row for each height.
pub fn tsv(rows: &[(f64, Values)], about: &[String], span: Span) -> String {
    let mut s = String::new();
    for line in about {
        s.push_str("# ");
        s.push_str(line);
        s.push('\n');
    }
    s.push_str(
        "# Every number is a fraction of stature, cut exactly from the triangles at the height h (also\n\
         # a fraction of stature). x: the figure's left is +x, its midline 0; z: forward is +z, the\n\
         # vertical through the ankles 0. trunk: the run of the cut that holds the midline (arms held\n\
         # away are left out); leg_r / leg_l: with no run on the midline, the runs nearest it on the\n\
         # figure's right (-x) and left (+x). _w width, _d depth (front to back), trunk_front and\n\
         # trunk_back: where the trunk run's front and back lie from the ankles' vertical. '-': no such run.\n\
         # A run is a span of x, not a loop: an arm or an object that overlaps the trunk or a leg in x is\n\
         # counted into that run (its width and its depth); arms are left out only where held apart.\n\
         # axis_z: where the figure's own axis (the line from the ankles' middle at 0.08 of stature to\n\
         # the head's at 0.93, extended) lies from the ankles' vertical at h: trunk_front - axis_z is\n\
         # the trunk's front from the axis, with the figure's lean left out.\n\
         # *_full and *_widest_at (NOT fractions of stature) are of the largest loop in the trunk's run\n\
         # and in each leg's (an arm's or a hand's own loop in the same span of x is left out): full, the\n\
         # area inside the loop over the area of the ellipse of the loop's width and depth (1 an\n\
         # ellipse, 4/pi = 1.273 a rectangle, 2/pi = 0.637 a diamond); widest_at, where front to back\n\
         # the loop is widest, as a fraction of its depth from its back (0) to its front (1), the\n\
         # middle of the stretch where it is equally widest over one (a box: 0.5).\n",
    );
    s.push_str(&COLUMNS.join("\t"));
    s.push('\n');
    for (h, r) in rows {
        s.push_str(&span.h(*h));
        for v in r {
            s.push('\t');
            s.push_str(&cell(*v));
        }
        s.push('\n');
    }
    s
}

/// Ours minus the reference, row for row; `None` where either has no such run.
pub fn difference(ours: &[(f64, Values)], refr: &[(f64, Values)]) -> Vec<(f64, Values)> {
    ours.iter()
        .zip(refr)
        .map(|((h, a), (_, b))| {
            let mut d = [None; VALUES];
            for k in 0..VALUES {
                d[k] = match (a[k], b[k]) {
                    (Some(x), Some(y)) => Some(x - y),
                    _ => None,
                };
            }
            (*h, d)
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn near(v: Option<f64>, want: f64) -> bool {
        v.is_some_and(|v| (v - want).abs() < 1e-12)
    }

    /// A closed box `[x0, x1] × [y0, y1] × [z0, z1]`, outward winding.
    pub(crate) fn boxed(fig: &mut Figure, lo: [f64; 3], hi: [f64; 3]) {
        let b = fig.positions.len() as u32;
        for k in 0..8 {
            fig.positions.push([
                if k & 1 == 0 { lo[0] } else { hi[0] },
                if k & 2 == 0 { lo[1] } else { hi[1] },
                if k & 4 == 0 { lo[2] } else { hi[2] },
            ]);
        }
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        for q in quads {
            fig.tris.push([b + q[0], b + q[1], b + q[2]]);
            fig.tris.push([b + q[0], b + q[2], b + q[3]]);
        }
    }

    /// A closed prism of `n` sides round the vertical through `(cx, cz)`, radius `r`.
    pub(crate) fn prism(fig: &mut Figure, n: usize, r: f64, cx: f64, cz: f64, y0: f64, y1: f64) {
        let b = fig.positions.len() as u32;
        for y in [y0, y1] {
            for k in 0..n {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                fig.positions.push([cx + r * a.cos(), y, cz + r * a.sin()]);
            }
        }
        fig.positions.push([cx, y0, cz]);
        fig.positions.push([cx, y1, cz]);
        let (c0, c1) = (b + 2 * n as u32, b + 2 * n as u32 + 1);
        for k in 0..n as u32 {
            let k1 = (k + 1) % n as u32;
            let (a0, a1, t0, t1) = (b + k, b + k1, b + n as u32 + k, b + n as u32 + k1);
            fig.tris.push([a0, t0, t1]);
            fig.tris.push([a0, t1, a1]);
            fig.tris.push([c0, a0, a1]);
            fig.tris.push([c1, t1, t0]);
        }
    }

    /// A closed upright column over the polygon `pts` (`(x, z)`, in order), from `y0` to `y1`.
    pub(crate) fn column(fig: &mut Figure, pts: &[[f64; 2]], y0: f64, y1: f64) {
        let b = fig.positions.len() as u32;
        let n = pts.len() as u32;
        for y in [y0, y1] {
            for p in pts {
                fig.positions.push([p[0], y, p[1]]);
            }
        }
        let c = pts.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]).map(|v| v / pts.len() as f64);
        fig.positions.push([c[0], y0, c[1]]);
        fig.positions.push([c[0], y1, c[1]]);
        let (c0, c1) = (b + 2 * n, b + 2 * n + 1);
        for k in 0..n {
            let k1 = (k + 1) % n;
            let (a0, a1, t0, t1) = (b + k, b + k1, b + n + k, b + n + k1);
            fig.tris.extend([[a0, t0, t1], [a0, t1, a1], [c0, a0, a1], [c1, t1, t0]]);
        }
    }

    /// A kite: its back at `z0`, widest (`w`) at a third of its depth `d`, its front at `z0 + d`.
    pub(crate) fn kite(cx: f64, z0: f64, w: f64, d: f64) -> Vec<[f64; 2]> {
        vec![[cx, z0], [cx + w / 2.0, z0 + d / 3.0], [cx, z0 + d], [cx - w / 2.0, z0 + d / 3.0]]
    }

    #[test]
    fn how_full_a_section_is_and_where_it_is_widest_are_known_in_closed_form() {
        let shapes = |fig: &Figure, y: f64| measure(fig, y).1;
        // An elliptic cylinder of 64 sides, half-axes 0.15 (x) and 0.10 (z), centred off the
        // midline's zero in z: its section's area over its ellipse's is n sin(2 pi / n) / (2 pi)
        // (0.99839), which is 1 as the sides grow; widest at its middle.
        let n = 64;
        let ell: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                [0.15 * a.cos(), 0.03 + 0.10 * a.sin()]
            })
            .collect();
        let mut fig = Figure::default();
        column(&mut fig, &ell, 0.0, 1.0);
        let s = shapes(&fig, 0.5)[0].expect("the trunk's run");
        let want = n as f64 * (std::f64::consts::TAU / n as f64).sin() / std::f64::consts::TAU;
        assert!((s.full - want).abs() < 1e-12 && (s.full - 1.0).abs() < 0.002, "{s:?} {want}");
        assert!((s.widest_at - 0.5).abs() < 1e-9 && s.closed, "{s:?}");
        assert!((s.width - 0.30).abs() < 1e-12 && (s.depth - 0.20).abs() < 1e-12, "{s:?}");
        // A box: 4/pi, and widest over all its depth, so the middle of that: 0.5.
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        let s = shapes(&fig, 0.37)[0].unwrap();
        assert!((s.full - 4.0 / std::f64::consts::PI).abs() < 1e-12, "{s:?}");
        assert!((s.widest_at - 0.5).abs() < 1e-12, "{s:?}");
        // A kite widest at a third of its depth from its back: 2/pi, and 1/3.
        let mut fig = Figure::default();
        column(&mut fig, &kite(0.02, -0.12, 0.3, 0.24), 0.0, 1.0);
        let s = shapes(&fig, 0.5)[0].unwrap();
        assert!((s.full - 2.0 / std::f64::consts::PI).abs() < 1e-12, "{s:?}");
        assert!((s.widest_at - 1.0 / 3.0).abs() < 1e-12, "{s:?}");
        // The same kite turned front to back: widest at two thirds.
        let back: Vec<[f64; 2]> = kite(0.02, -0.12, 0.3, 0.24).iter().map(|p| [p[0], -p[1]]).collect();
        let mut fig = Figure::default();
        column(&mut fig, &back, 0.0, 1.0);
        let s = shapes(&fig, 0.5)[0].unwrap();
        assert!((s.widest_at - 2.0 / 3.0).abs() < 1e-12, "{s:?}");
        // An arm lying behind the box in the same span of x is in the trunk's run (its depth
        // grows) but not in its shape: the box's own loop is the largest.
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        boxed(&mut fig, [0.2, 0.0, -0.3], [0.35, 1.0, -0.2]);
        let (l, s) = measure(&fig, 0.5);
        assert_eq!((l.runs, l.trunk.unwrap().z0), (1, -0.3));
        let s = s[0].unwrap();
        assert!((s.full - 4.0 / std::f64::consts::PI).abs() < 1e-12 && (s.depth - 0.25).abs() < 1e-12, "{s:?}");
        // The table's columns carry them, not as fractions of stature.
        let k = |name: &str| COLUMNS.iter().position(|c| *c == name).unwrap() - 1;
        let t = table(&fig, 2.0, Span::WHOLE, None);
        assert!((t[25].1[k("trunk_full")].unwrap() - 4.0 / std::f64::consts::PI).abs() < 1e-12);
        assert!((t[25].1[k("trunk_widest_at")].unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(t[25].1[k("leg_r_full")], None);
        assert_eq!(t[75].1[k("trunk_full")], None, "above the figure, nothing");
    }

    #[test]
    fn a_range_is_cut_at_the_middle_of_each_hundredth_of_it() {
        // The heights the whole figure was cut at before ranges: the middle of each hundredth.
        let whole: Vec<f64> = (0..LEVELS).map(|i| (i as f64 + 0.5) / LEVELS as f64).collect();
        assert_eq!(whole.len(), LEVELS);
        assert_eq!((whole[0], whole[99]), (0.005, 0.995));
        // The whole range by its ends is the whole figure's, to the last bit.
        assert_eq!(Span { from: 0.0, to: 1.0 }.fractions().collect::<Vec<_>>(), whole);
        let head = Span { from: 0.84, to: 1.0 };
        let hs: Vec<f64> = head.fractions().collect();
        assert_eq!(hs.len(), LEVELS);
        assert!((hs[0] - 0.8408).abs() < 1e-12 && (hs[99] - 0.9992).abs() < 1e-12, "{hs:?}");
        assert!(hs.windows(2).all(|w| (w[1] - w[0] - 0.0016).abs() < 1e-12));
        assert_eq!((head.h(hs[0]), Span::WHOLE.h(whole[0])), ("0.84080".to_owned(), "0.005".to_owned()));
        // A table of a range: its rows at those heights, the box's numbers at each.
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        // (The box's top at 0.92 of this stature: inside the range.)
        let s = 1.0 / 0.92;
        let t = table(&fig, s, head, None);
        assert_eq!(t.iter().map(|r| r.0).collect::<Vec<_>>(), hs);
        let inside = t.iter().filter(|r| r.0 * s < 1.0).count();
        assert_eq!(inside, 50, "0.8408 to 0.9192 in steps of 0.0016");
        assert!(t.iter().take(inside).all(|r| near(r.1[0], 0.5 / s)));
        assert!(t.iter().skip(inside).all(|r| r.1[0].is_none()));
        assert!(tsv(&t, &[], head).contains("\n0.84080\t0.4600\t"));
    }

    #[test]
    fn segments_in_any_order_and_either_way_round_join_into_one_closed_loop() {
        let sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut segs: Vec<Segment> = (0..4).map(|i| [sq[i], sq[(i + 1) % 4]]).collect();
        segs.swap(0, 2);
        segs[1] = [segs[1][1], segs[1][0]];
        let ls = loops(&segs);
        assert_eq!(ls.len(), 1);
        assert!(ls[0].closed && (ls[0].area() - 1.0).abs() < 1e-15, "{ls:?}");
        // A gap: one open chain, closed straight across for its area, and said to be open.
        segs.remove(3);
        let ls = loops(&segs);
        assert_eq!(ls.len(), 1);
        assert!(!ls[0].closed && (ls[0].area() - 1.0).abs() < 1e-15, "{ls:?}");
    }

    #[test]
    fn a_box_cuts_to_its_own_width_and_depth_at_every_height() {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        for h in Span::WHOLE.fractions() {
            let l = level(&fig, h);
            assert_eq!(l.runs, 1, "h {h}");
            let t = l.trunk.expect("the box holds the midline");
            assert_eq!((t.x0, t.x1, t.z0, t.z1), (-0.2, 0.3, -0.1, 0.15), "h {h}");
            assert_eq!(l.whole, Some([-0.2, 0.3]));
        }
        // Above and below it, nothing.
        assert_eq!(level(&fig, 1.5).runs, 0);
        assert_eq!(level(&fig, -0.5).whole, None);
        let rows = table(&fig, 1.0, Span::WHOLE, None);
        assert_eq!(rows.len(), LEVELS);
        assert!(near(rows[37].1[0], 0.5));
        assert!(near(rows[37].1[2], 0.25));
        assert_eq!(rows[37].1[3], Some(0.15));
        assert_eq!(rows[37].1[4], Some(-0.1));
    }

    #[test]
    fn a_cylinder_cuts_to_its_diameter_both_ways() {
        // 64 sides: a vertex at every quarter turn, so width and depth are the diameter exactly.
        let mut fig = Figure::default();
        prism(&mut fig, 64, 0.125, 0.0, 0.0, 0.0, 2.0);
        for h in [0.013, 0.5, 1.0, 1.75, 1.999] {
            let l = level(&fig, h);
            assert_eq!(l.runs, 1);
            let t = l.trunk.unwrap();
            assert!((t.width() - 0.25).abs() < 1e-12, "width {} at {h}", t.width());
            assert!((t.depth() - 0.25).abs() < 1e-12, "depth {} at {h}", t.depth());
        }
        // Each side is two triangles, and the plane crosses both: 128 segments.
        assert_eq!(cut(&fig, 1.0).len(), 128);
    }

    #[test]
    fn a_tapering_block_cuts_to_its_width_at_that_height() {
        // A square frustum: half-width 0.3 at the floor, 0.1 at 1 m, its sides slanting.
        let mut fig = Figure::default();
        for y in [0.0, 1.0] {
            let h = if y == 0.0 { 0.3 } else { 0.1 };
            for (x, z) in [(-h, -h), (h, -h), (h, h), (-h, h)] {
                fig.positions.push([x, y, z]);
            }
        }
        for [a, b, c, d] in [[0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7], [0, 3, 2, 1], [4, 5, 6, 7]] {
            fig.tris.push([a, b, c]);
            fig.tris.push([a, c, d]);
        }
        for y in [0.1, 0.25, 0.5, 0.9] {
            let t = level(&fig, y).trunk.unwrap();
            let want = 2.0 * (0.3 - 0.2 * y);
            assert!((t.width() - want).abs() < 1e-12 && (t.depth() - want).abs() < 1e-12, "{y}: {t:?}");
        }
    }

    #[test]
    fn an_edge_crosses_at_one_point_whichever_end_it_is_given_from() {
        // Two triangles that share an edge give it in opposite orders: the crossing is the
        // same to the last bit, so their segments meet.
        let mut differ = 0;
        for i in 0..200 {
            let f = i as f64;
            let a = [0.1 + f * 0.0137, 0.013 * f, -0.3 + f * 0.0071];
            let b = [-0.7 + f * 0.0029, 1.0 + 0.011 * f, 0.4 - f * 0.0053];
            let y = 0.31 + f * 0.0041;
            assert_eq!(crossing(a, b, y), crossing(b, a, y));
            // (What the order saves: the two orders' arithmetic differs in the last bits.)
            let t1 = (y - a[1]) / (b[1] - a[1]);
            let t2 = (y - b[1]) / (a[1] - b[1]);
            if a[0] + t1 * (b[0] - a[0]) != b[0] + t2 * (a[0] - b[0]) {
                differ += 1;
            }
        }
        assert!(differ > 0, "the case needs edges whose two orders differ");
    }

    /// Two legs, a trunk over them and two arms held away from it.
    fn two_legs() -> Figure {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.20, 0.0, -0.08], [-0.04, 0.80, 0.07]); // right leg
        boxed(&mut fig, [0.05, 0.0, -0.06], [0.18, 0.80, 0.09]); // left leg
        boxed(&mut fig, [-0.22, 0.80, -0.12], [0.22, 1.50, 0.14]); // trunk
        boxed(&mut fig, [-0.40, 0.90, -0.05], [-0.30, 1.40, 0.05]); // right arm
        boxed(&mut fig, [0.31, 0.90, -0.05], [0.41, 1.40, 0.05]); // left arm
        fig
    }

    #[test]
    fn the_legs_and_the_trunk_are_told_apart_and_arms_are_left_out() {
        let fig = two_legs();
        let legs = level(&fig, 0.4);
        assert_eq!(legs.runs, 2);
        assert_eq!(legs.trunk, None);
        let (r, l) = (legs.leg_r.unwrap(), legs.leg_l.unwrap());
        assert_eq!((r.x0, r.x1, r.z0, r.z1), (-0.20, -0.04, -0.08, 0.07));
        assert_eq!((l.x0, l.x1, l.z0, l.z1), (0.05, 0.18, -0.06, 0.09));
        assert!(near(legs.gap(), 0.09));
        // At the arms' height the trunk is the run on the midline; the arms are runs of their own.
        let chest = level(&fig, 1.2);
        assert_eq!(chest.runs, 3);
        let t = chest.trunk.unwrap();
        assert_eq!((t.x0, t.x1), (-0.22, 0.22));
        assert_eq!(chest.whole, Some([-0.40, 0.41]));
        assert_eq!((chest.leg_l, chest.leg_r), (None, None));
        let row = row(&chest, &[None; 3], None, 2.0);
        assert!(near(row[0], 0.405));
        assert_eq!(row[1], Some(0.22));
        assert_eq!(row[3], Some(0.07));
        assert_eq!(row[4], Some(-0.06));
        assert_eq!(row[9], None, "no gap where there are no legs");
        // At the legs' height the hands would be outer runs: the legs are the runs nearest the midline.
        let mut with_hands = fig.clone();
        boxed(&mut with_hands, [0.30, 0.30, -0.03], [0.36, 0.60, 0.03]);
        boxed(&mut with_hands, [-0.37, 0.30, -0.04], [-0.31, 0.60, 0.02]);
        let l2 = level(&with_hands, 0.4);
        assert_eq!(l2.runs, 4);
        let (r2, l2l) = (l2.leg_r.unwrap(), l2.leg_l.unwrap());
        assert_eq!((r2.x0, r2.x1, r2.z0, r2.z1), (-0.20, -0.04, -0.08, 0.07), "the right leg, not the right hand");
        assert_eq!((l2l.x0, l2l.x1, l2l.z0, l2l.z1), (0.05, 0.18, -0.06, 0.09), "the left leg, not the left hand");
        assert_eq!(l2.whole, Some([-0.37, 0.36]));
    }

    #[test]
    fn legs_three_centimetres_apart_are_two_legs() {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.16, 0.0, -0.05], [-0.015, 0.80, 0.05]);
        boxed(&mut fig, [0.015, 0.0, -0.05], [0.16, 0.80, 0.05]);
        let l = level(&fig, 0.4);
        assert_eq!((l.runs, l.trunk), (2, None));
        assert!(near(l.gap(), 0.03), "{l:?}");
        assert_eq!(l.leg_r.unwrap().x1, -0.015);
    }

    #[test]
    fn the_difference_is_ours_minus_the_reference_and_blank_where_either_is() {
        let mut a = vec![(0.5, [None; VALUES])];
        let mut b = vec![(0.5, [None; VALUES])];
        (a[0].1[0], a[0].1[2]) = (Some(0.3), Some(0.1));
        (b[0].1[0], b[0].1[1]) = (Some(0.25), Some(0.2));
        let d = difference(&a, &b);
        assert!((d[0].1[0].unwrap() - 0.05).abs() < 1e-15);
        assert_eq!(d[0].1[1], None);
        assert_eq!(d[0].1[2], None);
        let text = tsv(&d, &["test".to_owned()], Span::WHOLE);
        assert!(text.starts_with("# test\n"));
        assert!(text.contains("\n0.500\t0.0500\t-\t-"));
    }

    fn loops_naive(segs: &[Segment]) -> Vec<Loop> {
        let mut used = vec![false; segs.len()];
        let next = |p: [f64; 2], used: &[bool]| -> Option<(usize, usize)> {
            let mut best: Option<(f64, usize, usize)> = None;
            for (i, s) in segs.iter().enumerate() {
                if used[i] {
                    continue;
                }
                for (e, &q) in s.iter().enumerate() {
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if d <= LINK && best.is_none_or(|(bd, bi, be)| (d, i, e) < (bd, bi, be)) {
                        best = Some((d, i, e));
                    }
                }
            }
            best.map(|(_, i, e)| (i, e))
        };
        let mut out = Vec::new();
        for start in 0..segs.len() {
            if used[start] {
                continue;
            }
            used[start] = true;
            let mut pts = vec![segs[start][0], segs[start][1]];
            while let Some((i, e)) = next(pts[pts.len() - 1], &used) {
                used[i] = true;
                pts.push(segs[i][1 - e]);
            }
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let mut closed = (a[0] - b[0]).hypot(a[1] - b[1]) <= LINK;
            if !closed {
                let mut back = Vec::new();
                while let Some((i, e)) = next(*back.last().unwrap_or(&pts[0]), &used) {
                    used[i] = true;
                    back.push(segs[i][1 - e]);
                }
                back.reverse();
                back.extend(pts);
                pts = back;
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                closed = (a[0] - b[0]).hypot(a[1] - b[1]) <= LINK;
            }
            out.push(Loop { pts, closed });
        }
        out
    }

    #[test]
    fn loops_matches_naive_on_repeated_near_and_touching_segments() {
        let eps = LINK * 0.4;
        let segs: Vec<Segment> = vec![
            // Repeated triangle edges, including -0.0 vs +0.0.
            [[-0.0, 0.0], [1.0, 0.0]],
            [[1.0, 0.0], [0.5, 1.0]],
            [[0.5, 1.0], [0.0, -0.0]],
            [[0.0, 0.0], [1.0, 0.0]],
            [[1.0, 0.0], [0.5, 1.0]],
            [[0.5, 1.0], [0.0, 0.0]],
            // Near-miss chain with equal-distance tie-breaking and a degenerate zero-length segment.
            [[2.0, 0.0], [3.0, 0.0]],
            [[3.0 + eps, 0.0], [4.0, 0.5]],
            [[3.0 - eps, 0.0], [4.0, -0.5]],
            [[3.0 + eps * 0.5, 0.0], [3.0 + eps * 0.5, 0.0]],
            // Open chain that must extend backwards from its starting segment.
            [[10.0, 0.0], [11.0, 0.0]],
            [[9.0, 0.0], [10.0 + eps * 0.25, 0.0]],
            [[8.0, 0.0], [9.0, 0.0]],
            // Outside LINK: must not join.
            [[11.0 + LINK * 1.5, 0.0], [12.0, 0.0]],
        ];
        let got = loops(&segs);
        let want = loops_naive(&segs);
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g.closed, w.closed);
            assert_eq!(g.pts.len(), w.pts.len());
            for (gp, wp) in g.pts.iter().zip(&w.pts) {
                assert_eq!((gp[0].to_bits(), gp[1].to_bits()), (wp[0].to_bits(), wp[1].to_bits()));
            }
        }
    }

    #[test]
    fn loops_on_twenty_thousand_repeated_triangles_meets_speed_budget() {
        // 20,000 repeated triangles crossing y = 0.5 (2,500 coincident boxes, 8 cut triangles each).
        let mut fig = Figure::default();
        for _ in 0..2_500 {
            boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        }
        let segs = cut(&fig, 0.5);
        assert_eq!(segs.len(), 20_000);
        let t0 = std::time::Instant::now();
        let ls = loops(&segs);
        let took_repeated = t0.elapsed();
        assert!(!ls.is_empty());
        assert!(ls.iter().all(|l| l.closed));
        assert_eq!(ls.iter().map(|l| l.pts.len() - 1).sum::<usize>(), segs.len());
        assert!(
            took_repeated < specula_core::speed_budget(std::time::Duration::from_secs(1)),
            "loops on 20,000 repeated cut triangles took {took_repeated:?}"
        );

        // Also 20,000 distinct cut segments around a 10,000-sided prism.
        let mut fine = Figure::default();
        prism(&mut fine, 10_000, 0.2, 0.0, 0.0, 0.0, 1.0);
        let fine_segs = cut(&fine, 0.5);
        assert_eq!(fine_segs.len(), 20_000);
        let t1 = std::time::Instant::now();
        let fine_ls = loops(&fine_segs);
        let took_distinct = t1.elapsed();
        assert_eq!(fine_ls.len(), 1);
        assert!(fine_ls[0].closed);
        assert!(
            took_distinct < specula_core::speed_budget(std::time::Duration::from_secs(1)),
            "loops on 20,000 distinct cut segments took {took_distinct:?}"
        );
    }
}
