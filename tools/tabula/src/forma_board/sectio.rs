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
    let segs = cut(fig, y);
    let rs = runs(&segs);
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

/// How many heights a table has: one in the middle of each hundredth of the stature.
pub const LEVELS: usize = 100;

/// The heights of a table, as fractions of stature: the middle of each hundredth, so that no
/// cut lies on the floor or the crown.
pub fn fractions() -> impl Iterator<Item = f64> {
    (0..LEVELS).map(|i| (i as f64 + 0.5) / LEVELS as f64)
}

/// The table's columns, in order; each a fraction of stature. The columns before `axis_z` keep
/// the meaning they had when the table was first written; new ones are added at the end.
pub const COLUMNS: [&str; 14] = [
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
];

/// How many values a row has: every column after `h`.
pub const VALUES: usize = COLUMNS.len() - 1;

/// One row's values, `None` where the cut has no such run.
pub type Values = [Option<f64>; VALUES];

/// One row of the table: every column of [`COLUMNS`] after `h`, as a fraction of `stature`,
/// `None` where the cut has no such run. `axis_z`: where the figure's axis lies at this height
/// (metres, from the ankles' vertical), when it is known.
pub fn row(l: &Level, axis_z: Option<f64>, stature: f64) -> Values {
    let s = |v: f64| Some(v / stature);
    let w = l.whole.map(|[a, b]| (b - a) / stature);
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
    ]
}

/// The whole table of a figure of this stature: `(fraction, row)` for each of [`LEVELS`].
pub fn table(fig: &Figure, stature: f64, axis: Option<&BodyAxis>) -> Vec<(f64, Values)> {
    fractions().map(|h| (h, row(&level(fig, h * stature), axis.map(|a| a.z_at(h * stature)), stature))).collect()
}

fn cell(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.4}"))
}

/// The table as TSV: comment lines (`#`) saying what it is, a header, a row for each height.
pub fn tsv(rows: &[(f64, Values)], about: &[String]) -> String {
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
         # the trunk's front from the axis, with the figure's lean left out.\n",
    );
    s.push_str(&COLUMNS.join("\t"));
    s.push('\n');
    for (h, r) in rows {
        s.push_str(&format!("{h:.3}"));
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

    #[test]
    fn a_box_cuts_to_its_own_width_and_depth_at_every_height() {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.2, 0.0, -0.1], [0.3, 1.0, 0.15]);
        for h in fractions() {
            let l = level(&fig, h);
            assert_eq!(l.runs, 1, "h {h}");
            let t = l.trunk.expect("the box holds the midline");
            assert_eq!((t.x0, t.x1, t.z0, t.z1), (-0.2, 0.3, -0.1, 0.15), "h {h}");
            assert_eq!(l.whole, Some([-0.2, 0.3]));
        }
        // Above and below it, nothing.
        assert_eq!(level(&fig, 1.5).runs, 0);
        assert_eq!(level(&fig, -0.5).whole, None);
        let rows = table(&fig, 1.0, None);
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
        let row = row(&chest, None, 2.0);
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
        let text = tsv(&d, &["test".to_owned()]);
        assert!(text.starts_with("# test\n"));
        assert!(text.contains("\n0.500\t0.0500\t-\t-"));
    }
}
