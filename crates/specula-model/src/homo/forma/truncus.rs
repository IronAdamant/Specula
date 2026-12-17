//! The trunk addressed (Latin *truncus*, the trunk): FORM_MEND T.1, T.4 and 2.2, "The fit (the
//! trunk's builder), on T.4's terms", the part that needs no traced table (the relief lane's
//! fourth builder).
//!
//! What is here: the trunk's rings by index on the subdivided figure (the cage's own rows and the
//! rings subdivision put between them, from the first above the crotch's seam to the last under
//! the arm's seam); a level cut of a figure with its box, convex hull, tape and fullness; the
//! body's axis by the looking tool's rule; the landmarks' heights on our body (four region ends, three regions, and the navel's and the chest's rows named); each trunk
//! vertex's address (region, fraction, angle); and a stage that lays every addressed vertex on a
//! surface function `(height, theta) -> (x, z)`, with the fit's two fades. The stage runs only
//! when a build names a function ([`super::build_with_trunk`]); every other build is untouched.
//!
//! Deterministic: f64, `dmath` for every function past `sqrt`, ordered maps only, every loop in
//! index order.

// The cut, the axis and the triangles are read by the probe and its tests now and by the fifth
// builder's function (2.2, the fit, step 6) next; no build reads them yet.
#![cfg_attr(not(test), allow(dead_code, reason = "the cut and the axis wait for the fit's function; the probe reads them"))]

use std::collections::BTreeMap;
use std::fmt;

use super::coxa::monotone_cubic;
use super::{hull_perimeter_2d, smoothstep_f64, BodyQuadMesh, MorphedSkeleton, COLS, D3};
use crate::dmath;
use crate::homo::Homo;

/// The cage's trunk rows the rings are read between: row 0 (the crotch's seam, on the leg's first
/// ring) to row 7 (the chest's row and the armhole's floor, on the arm's first ring).
pub(super) const CAGE_ROWS: usize = 8;
/// A cage row's vertices round both halves, each midline column once: column 0 (the front's
/// midline), the left half's columns 1 to 9, column 10 (the back's), the right half's 9 to 1.
pub(super) const ROUND: usize = 2 * (COLS - 1);
/// The arm's first ring round the armhole (`ReliefPlaces::arm_r0`).
pub(super) const ARM_ROOT: usize = 10;

/// The waist's floors, shares of the cage's stature scale `s_h` (ESTIMATES, the lead's,
/// 2026-12-17): at least this far above the navel's row, and at least this far below the
/// armpit's row.
pub(super) const WAIST_OVER_NAVEL: f64 = 0.010;
pub(super) const WAIST_UNDER_ARMPIT: f64 = 0.030;

/// The body's axis is taken at these shares of stature (the looking tool's `AXIS_ANKLES` and
/// `AXIS_HEAD`, `tools/tabula/src/forma_board.rs`).
pub(super) const AXIS_ANKLES: f64 = 0.08;
pub(super) const AXIS_HEAD: f64 = 0.93;

/// The upper fade starts at the lower of the chest's row and this share of stature under the
/// armpit, and ends at the armpit (the lead, 2026-12-17, correcting 2.2's "three quarters of the
/// way from the chest point", which was 10 mm on the mean man with no ring inside it).
pub(super) const UPPER_FADE_UNDER_ARMPIT: f64 = 0.025;

/// What the trunk's stage refuses, with the numbers that made it refuse (rule 5).
#[derive(Clone, Debug, PartialEq)]
pub enum TruncusError {
    /// No single path of `len` edges joins the cage vertices `from` and `to` on the subdivided
    /// figure (`paths` is how many shortest paths there are; 0: none that short).
    Ring { from: usize, to: usize, len: usize, paths: usize },
    /// A size the waist is read from is missing from the body.
    Dimension { name: &'static str },
    /// The cut at a height the axis is read at is empty.
    NoAxis { at: &'static str, y_m: f64 },
}

impl fmt::Display for TruncusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TruncusError::Ring { from, to, len, paths } => {
                write!(f, "trunk ring: {paths} shortest paths (not one) of {len} edges from vertex {from} to {to}")
            }
            TruncusError::Dimension { name } => write!(f, "trunk landmarks: the body has no '{name}'"),
            TruncusError::NoAxis { at, y_m } => write!(f, "body axis: the cut at the {at} ({y_m:.4} m) is empty"),
        }
    }
}

impl std::error::Error for TruncusError {}

// =================================================================================================
// The rings

/// The cage's own heights of the trunk's rows (`build_half_body`, through `trunk_y` of the posed
/// survey heights and with the cage's floors), metres, and its stature scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CageHeights {
    /// `y_crotch`: the survey's crotch height.
    pub(super) crotch: f64,
    /// `y_seat`: the buttock's height, floored at the crotch + 0.042 `s_h`.
    pub(super) seat: f64,
    /// `y_waist` in the cage, which is the navel's height (`waist_height_omphalion`): row 4.
    pub(super) navel: f64,
    /// `y_chest`: the chest's row, row 7.
    pub(super) chest: f64,
    /// `y_axilla`: the armpit's row, row 8.
    pub(super) armpit: f64,
    /// `s_h x trunk_scale`, the floors' unit.
    pub(super) s_h: f64,
}

/// The trunk's cage ids of the left (+X) half and its rows' heights, as the cage builds them
/// (`build_half_body`).
#[derive(Clone, Debug)]
pub(super) struct TrunkCageHalf {
    /// Rows 0 to 7, columns 0 (front midline) to 10 (back midline).
    pub(super) rows: [[usize; COLS]; CAGE_ROWS],
    /// The arm's first ring.
    pub(super) arm_root: [usize; ARM_ROOT],
    pub(super) heights: CageHeights,
}

/// The trunk's cage rows round both halves (cage ids keep their ids at every level).
#[derive(Clone, Debug)]
pub(super) struct TrunkCage {
    /// Row `r`'s vertices in ring order ([`ROUND`]).
    pub(super) rows: [[usize; ROUND]; CAGE_ROWS],
    /// The left arm's first ring.
    pub(super) arm_root: [usize; ARM_ROOT],
    pub(super) heights: CageHeights,
}

impl TrunkCage {
    /// Both halves from the left's ids and the mirror's map (`BodyQuadMesh::mirror_x`).
    pub(super) fn of(half: &TrunkCageHalf, mirror_of: &[usize]) -> TrunkCage {
        let rows = std::array::from_fn(|r| std::array::from_fn(|k| if k < COLS { half.rows[r][k] } else { mirror_of[half.rows[r][ROUND - k]] }));
        TrunkCage { rows, arm_root: half.arm_root, heights: half.heights }
    }
}

/// One ring of the trunk on the subdivided figure: its vertices in order round, from the front's
/// midline toward the body's left (+X), the back's midline, then the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ring {
    pub(super) ids: Vec<usize>,
    /// The cage row at or below it, and which of the `2^level` steps to the next row it is (0: on
    /// the cage's row itself).
    pub(super) row: usize,
    pub(super) step: usize,
}

/// The one path of `len` edges from `a` to `b` (both ends included), or why there is none.
fn path(nbrs: &[Vec<usize>], a: usize, b: usize, len: usize) -> Result<Vec<usize>, TruncusError> {
    // Breadth first from `a`, `len` deep, counting the shortest paths to each vertex reached.
    let mut seen: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    seen.insert(a, (0, 1));
    let mut front = vec![a];
    for depth in 1..=len {
        let mut next: Vec<usize> = Vec::new();
        for &u in &front {
            let cu = seen[&u].1;
            for &v in &nbrs[u] {
                match seen.get_mut(&v) {
                    Some((dv, cv)) if *dv == depth => *cv += cu,
                    Some(_) => {}
                    None => {
                        seen.insert(v, (depth, cu));
                        next.push(v);
                    }
                }
            }
        }
        next.sort_unstable();
        front = next;
    }
    let refused = |paths: usize| TruncusError::Ring { from: a, to: b, len, paths };
    match seen.get(&b) {
        Some(&(d, 1)) if d == len => {}
        Some(&(d, c)) if d == len => return Err(refused(c)),
        _ => return Err(refused(0)),
    }
    let mut out = vec![b];
    let mut cur = b;
    for depth in (0..len).rev() {
        let prev = nbrs[cur].iter().copied().find(|v| seen.get(v).is_some_and(|&(d, _)| d == depth)).ok_or_else(|| refused(0))?;
        out.push(prev);
        cur = prev;
    }
    out.reverse();
    Ok(out)
}

/// A closed loop of cage ids on the subdivided figure: each cage edge's path of `2^level` edges.
fn refine_loop(nbrs: &[Vec<usize>], ids: &[usize], n: usize) -> Result<Vec<usize>, TruncusError> {
    let mut out = Vec::with_capacity(ids.len() * n);
    for i in 0..ids.len() {
        let p = path(nbrs, ids[i], ids[(i + 1) % ids.len()], n)?;
        out.extend_from_slice(&p[..n]);
    }
    Ok(out)
}

/// The trunk's rings on the figure subdivided `level` times: from the first ring above the
/// crotch's seam (row 0) to the last under the arm's seam (row 7), both seams left out. A ring
/// is the trunk's by the cage's own rows, never by skin weights. There are `7 x 2^level - 1`,
/// each of `20 x 2^level` vertices.
pub(super) fn rings(mesh: &BodyQuadMesh, cage: &TrunkCage, level: u32) -> Result<Vec<Ring>, TruncusError> {
    let (_, nbrs) = mesh.one_rings();
    let n = 1usize << level;
    let mut out = Vec::new();
    for r in 0..CAGE_ROWS - 1 {
        if r > 0 {
            out.push(Ring { ids: refine_loop(&nbrs, &cage.rows[r], n)?, row: r, step: 0 });
        }
        if n > 1 {
            let chains: Vec<Vec<usize>> = (0..ROUND).map(|c| path(&nbrs, cage.rows[r][c], cage.rows[r + 1][c], n)).collect::<Result<_, _>>()?;
            for step in 1..n {
                let ids: Vec<usize> = chains.iter().map(|ch| ch[step]).collect();
                out.push(Ring { ids: refine_loop(&nbrs, &ids, n)?, row: r, step });
            }
        }
    }
    Ok(out)
}

/// The left arm's first ring on the subdivided figure.
pub(super) fn arm_ring(mesh: &BodyQuadMesh, cage: &TrunkCage, level: u32) -> Result<Vec<usize>, TruncusError> {
    let (_, nbrs) = mesh.one_rings();
    refine_loop(&nbrs, &cage.arm_root, 1usize << level)
}

// =================================================================================================
// A level cut

/// The triangles of the quad mesh, each quad split as `BodyQuadMesh::to_shape_and_skin` splits it
/// (along its shorter diagonal; a tie by the ends' places), so a cut here is the built body's.
pub(super) fn triangles(mesh: &BodyQuadMesh) -> Vec<[usize; 3]> {
    let mut tris = Vec::with_capacity(mesh.quads.len() * 2);
    for &[a, b, c, d] in &mesh.quads {
        let (pa, pb, pc, pd) = (mesh.verts[a].pos, mesh.verts[b].pos, mesh.verts[c].pos, mesh.verts[d].pos);
        let d2 = |p: D3, q: D3| (p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1]) + (p[2] - q[2]) * (p[2] - q[2]);
        let (dac, dbd) = (d2(pa, pc), d2(pb, pd));
        let split_ac = if (dac - dbd).abs() > 1e-14 {
            dac < dbd
        } else {
            let ka = (pa[0].abs() + pc[0].abs(), pa[1] + pc[1], pa[2] + pc[2]);
            let kb = (pb[0].abs() + pd[0].abs(), pb[1] + pd[1], pb[2] + pd[2]);
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.total_cmp(&kb.2)).is_le()
        };
        if split_ac {
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        } else {
            tris.push([a, b, d]);
            tris.push([b, c, d]);
        }
    }
    tris
}

/// A loop of a level cut, `(x, z)` in metres, in order round (a closed loop's first point is not
/// repeated at its end).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Loop {
    pub(super) pts: Vec<[f64; 2]>,
    pub(super) closed: bool,
}

impl Loop {
    /// `[x0, x1, z0, z1]`.
    pub(super) fn extent(&self) -> [f64; 4] {
        self.pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])])
    }
    /// The area inside it (an open chain closed straight across).
    pub(super) fn area(&self) -> f64 {
        let n = self.pts.len();
        let twice: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        twice.abs() * 0.5
    }
}

/// Where the edge `a`-`b` meets the plane `y`, from its lower end in a fixed order (the looking
/// tool's `sectio::crossing`), so two triangles sharing the edge give the same point.
fn crossing(a: D3, b: D3, y: f64) -> [f64; 2] {
    let (p, q) = if (a[1], a[0], a[2]) <= (b[1], b[0], b[2]) { (a, b) } else { (b, a) };
    let t = (y - p[1]) / (q[1] - p[1]);
    [p[0] + t * (q[0] - p[0]), p[2] + t * (q[2] - p[2])]
}

/// One piece of a cut: each end's point and the mesh edge it lies on.
type Piece = [((usize, usize), [f64; 2]); 2];

/// The figure (`pos`, `tris`) cut by the level plane `y`, its pieces joined into loops by the
/// edges they cross (a vertex at `y` or above counts as above, as the tool's cut).
pub(super) fn cut_loops(pos: &[D3], tris: &[[usize; 3]], y: f64) -> Vec<Loop> {
    let mut pieces: Vec<Piece> = Vec::new();
    for t in tris {
        let above = t.map(|i| pos[i][1] >= y);
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [((0, 0), [0.0; 2]); 2];
        let mut n = 0;
        for (i, j) in [(0usize, 1usize), (1, 2), (2, 0)] {
            if above[i] != above[j] && n < 2 {
                let (a, b) = (t[i], t[j]);
                ends[n] = ((a.min(b), a.max(b)), crossing(pos[a], pos[b], y));
                n += 1;
            }
        }
        if n == 2 {
            pieces.push(ends);
        }
    }
    let mut at: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for (i, p) in pieces.iter().enumerate() {
        for (e, end) in p.iter().enumerate() {
            at.entry(end.0).or_default().push((i, e));
        }
    }
    let mut used = vec![false; pieces.len()];
    let next = |key: (usize, usize), used: &[bool]| at.get(&key).and_then(|v| v.iter().copied().find(|&(i, _)| !used[i]));
    let mut out = Vec::new();
    for start in 0..pieces.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let first_key = pieces[start][0].0;
        let mut pts = vec![pieces[start][0].1, pieces[start][1].1];
        let mut key = pieces[start][1].0;
        while let Some((i, e)) = next(key, &used) {
            used[i] = true;
            let other = pieces[i][1 - e];
            key = other.0;
            if key == first_key {
                break;
            }
            pts.push(other.1);
        }
        let mut closed = key == first_key;
        if !closed {
            // Open: go on from the start the other way.
            let mut back = Vec::new();
            let mut key = first_key;
            while let Some((i, e)) = next(key, &used) {
                used[i] = true;
                let other = pieces[i][1 - e];
                key = other.0;
                back.push(other.1);
            }
            back.reverse();
            back.extend(pts);
            pts = back;
            closed = false;
        }
        out.push(Loop { pts, closed });
    }
    out
}

/// The trunk's loop at `y`: of the cut's loops whose `x` spans the midline, the largest by area
/// (arms and legs apart from it left out), as the looking tool's `trunk_loop`.
pub(super) fn trunk_loop(pos: &[D3], tris: &[[usize; 3]], y: f64) -> Option<Loop> {
    cut_loops(pos, tris, y)
        .into_iter()
        .filter(|l| {
            let e = l.extent();
            e[0] < 0.0 && 0.0 < e[1]
        })
        .map(|l| (l.area(), l))
        .fold(None::<(f64, Loop)>, |best, (a, l)| if best.as_ref().is_none_or(|(b, _)| a > *b) { Some((a, l)) } else { best })
        .map(|(_, l)| l)
}

/// A loop's box, hull and tape (T.1). Lengths in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Section {
    /// Half-breadth, half-depth, and the box's middle.
    pub(super) b: f64,
    pub(super) d: f64,
    pub(super) xc: f64,
    pub(super) zc: f64,
    /// The loop's length round, and its convex hull's (the tape's).
    pub(super) girth: f64,
    pub(super) tape: f64,
    /// The tape over the perimeter of the ellipse of half-axes `b` and `d`.
    pub(super) fullness: f64,
}

/// The length round a closed polygon.
pub(super) fn perimeter(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt()
        })
        .sum()
}

/// The perimeter of the ellipse of half-axes `b` and `d`, by the arithmetic-geometric mean
/// (Gauss and Ivory's series: `P = 2 pi (a^2 - sum 2^(n-1) c_n^2) / AGM(a, b)`), exact to the
/// last places; `0` for an ellipse of no size.
pub(super) fn ellipse_perimeter(b: f64, d: f64) -> f64 {
    let (mut a, mut g) = (b.max(d), b.min(d));
    if a <= 0.0 {
        return 0.0;
    }
    let a0 = a;
    let mut weight = 0.5;
    let mut sum = weight * (a * a - g * g);
    for _ in 0..64 {
        let c = 0.5 * (a - g);
        if c <= 1e-17 * a0 {
            break;
        }
        let next = 0.5 * (a + g);
        g = (a * g).sqrt();
        a = next;
        weight *= 2.0;
        sum += weight * c * c;
    }
    2.0 * dmath::PI * (a0 * a0 - sum) / a
}

/// The [`Section`] of a loop, or `None` for one of no breadth or depth.
pub(super) fn section(pts: &[[f64; 2]]) -> Option<Section> {
    if pts.len() < 3 {
        return None;
    }
    let l = Loop { pts: pts.to_vec(), closed: true };
    let [x0, x1, z0, z1] = l.extent();
    let (b, d) = (0.5 * (x1 - x0), 0.5 * (z1 - z0));
    if b <= 0.0 || d <= 0.0 {
        return None;
    }
    let tape = hull_perimeter_2d(pts);
    Some(Section { b, d, xc: 0.5 * (x0 + x1), zc: 0.5 * (z0 + z1), girth: perimeter(pts), tape, fullness: tape / ellipse_perimeter(b, d) })
}

/// The trunk's loop at `y` and its section.
pub(super) fn trunk_section(pos: &[D3], tris: &[[usize; 3]], y: f64) -> Option<(Loop, Section)> {
    let l = trunk_loop(pos, tris, y)?;
    let s = section(&l.pts)?;
    Some((l, s))
}

// =================================================================================================
// The body's axis

/// The body's axis by the looking tool's rule (`BodyAxis`): the line from the middle, front to
/// back, of the whole cut at 0.08 of stature (the ankles) to the middle of the head's run at 0.93,
/// stature being the figure's height from its lowest point to its highest. Points are `(y, z)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Axis {
    pub(super) ankles: [f64; 2],
    pub(super) head: [f64; 2],
    pub(super) stature: f64,
    pub(super) floor: f64,
}

impl Axis {
    /// Where the axis lies front to back at the height `y`.
    pub(super) fn z_at(&self, y: f64) -> f64 {
        self.ankles[1] + (y - self.ankles[0]) * (self.head[1] - self.ankles[1]) / (self.head[0] - self.ankles[0])
    }
}

/// Two runs closer than this (metres) are one (the tool's `JOIN`).
const JOIN: f64 = 1e-7;

/// The body's axis of the figure (`pos`, `tris`).
pub(super) fn body_axis(pos: &[D3], tris: &[[usize; 3]]) -> Result<Axis, TruncusError> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let stature = hi[1] - lo[1];
    let pieces = |y: f64| -> Vec<[[f64; 2]; 2]> {
        let mut out = Vec::new();
        for t in tris {
            let above = t.map(|i| pos[i][1] >= y);
            if above[0] == above[1] && above[1] == above[2] {
                continue;
            }
            let mut ends = [[0.0; 2]; 2];
            let mut n = 0;
            for (i, j) in [(0usize, 1usize), (1, 2), (2, 0)] {
                if above[i] != above[j] && n < 2 {
                    ends[n] = crossing(pos[t[i]], pos[t[j]], y);
                    n += 1;
                }
            }
            if n == 2 {
                out.push(ends);
            }
        }
        out
    };
    // The ankles: the middle of the whole cut's extent front to back.
    let ya = lo[1] + AXIS_ANKLES * stature;
    let segs = pieces(ya);
    if segs.is_empty() {
        return Err(TruncusError::NoAxis { at: "ankles", y_m: ya });
    }
    let (z0, z1) = segs.iter().flatten().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let ankles = [ya, 0.5 * (z0 + z1)];
    // The head: the run (an unbroken interval of x) nearest the middle of the figure's bounds.
    let yh = lo[1] + AXIS_HEAD * stature;
    let mut spans: Vec<[f64; 4]> = pieces(yh).iter().map(|s| [s[0][0].min(s[1][0]), s[0][0].max(s[1][0]), s[0][1].min(s[1][1]), s[0][1].max(s[1][1])]).collect();
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut runs: Vec<[f64; 4]> = Vec::new();
    for s in spans {
        match runs.last_mut() {
            Some(r) if s[0] <= r[1] + JOIN => {
                r[1] = r[1].max(s[1]);
                r[2] = r[2].min(s[2]);
                r[3] = r[3].max(s[3]);
            }
            _ => runs.push(s),
        }
    }
    let centre = 0.5 * (lo[0] + hi[0]);
    let gap = |r: &[f64; 4]| ((r[0] - centre).max(centre - r[1]).max(0.0), (0.5 * (r[0] + r[1]) - centre).abs());
    let head = runs
        .iter()
        .min_by(|a, b| gap(a).partial_cmp(&gap(b)).unwrap_or(std::cmp::Ordering::Equal))
        .ok_or(TruncusError::NoAxis { at: "head", y_m: yh })?;
    Ok(Axis { ankles, head: [yh, 0.5 * (head[2] + head[3])], stature, floor: lo[1] })
}

// =================================================================================================
// The landmarks

/// The trunk's landmarks on our body, heights from the floor in metres (T.1, as the lead corrected
/// it on 2026-12-17): four region ends (crotch, seat, waist, armpit; three regions) and two named
/// heights the survey's sizes are taken at (navel, chest point). Every height but the waist's is
/// the cage's own row (`build_half_body`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrunkLandmarks {
    /// The cage's `y_crotch`.
    pub crotch: f64,
    /// The cage's `y_seat` (the buttock's height, floored at the crotch + 0.042 `s_h`).
    pub seat: f64,
    /// The waist (the narrowest level): midway between the survey's tenth rib and iliac crest
    /// heights, through the same `posed_y` and `trunk_y` as the rows, held between its floors.
    pub waist: f64,
    /// The cage's `y_axilla` (row 8).
    pub armpit: f64,
    /// The cage's `y_waist` (`waist_height_omphalion`, row 4): the navel.
    pub navel: f64,
    /// The cage's `y_chest` (row 7).
    pub chest: f64,
    /// The waist before its floors (the rib's and the crest's mean), and which floor holds it, if
    /// one does.
    pub waist_unfloored: f64,
    pub waist_floor: Option<&'static str>,
    /// The body's stature, metres (the upper fade's unit).
    pub stature: f64,
    /// For comparison with the looking tool's anchors: the lowest vertex of the figure's midline
    /// (the crotch's saddle as subdivided) and the lowest vertex of the arm's first ring as
    /// subdivided.
    pub crotch_on_mesh: f64,
    pub armpit_on_mesh: f64,
}

impl TrunkLandmarks {
    /// The four region ends from the lowest.
    pub fn ends(&self) -> [f64; 4] {
        [self.crotch, self.seat, self.waist, self.armpit]
    }
    /// Whether every region end stands above the one below it, and the navel lies between the
    /// seat and the waist and the chest point between the navel and the armpit.
    pub fn in_order(&self) -> bool {
        let e = self.ends();
        e[0] < e[1] && e[1] < e[2] && e[2] < e[3] && self.seat < self.navel && self.navel < self.waist && self.navel < self.chest && self.chest < self.armpit
    }
    /// Each region's length, metres.
    pub fn region_lengths(&self) -> [f64; 3] {
        let e = self.ends();
        [e[1] - e[0], e[2] - e[1], e[3] - e[2]]
    }
}

/// The landmarks of `man`'s figure from the cage's heights, the waist read from the survey; the
/// mesh's crotch and armpit (`arm_ring` the arm's first ring as subdivided) for comparison only.
pub(super) fn landmarks(man: &Homo, sk: &MorphedSkeleton, h: &CageHeights, mesh: &BodyQuadMesh, arm_ring: &[usize]) -> Result<TrunkLandmarks, TruncusError> {
    let body = man.body();
    // `posed_y` and `trunk_y` as `build_half_body` takes every row's height.
    let at = |name: &'static str| -> Result<f64, TruncusError> {
        let mm = body.dimension(name).ok_or(TruncusError::Dimension { name })?;
        Ok(sk.trunk_y(mm / 1000.0 - man.drop))
    };
    let waist_unfloored = 0.5 * (at("tenth_rib_height")? + at("iliocristale_height")?);
    let (lo, hi) = (h.navel + WAIST_OVER_NAVEL * h.s_h, h.armpit - WAIST_UNDER_ARMPIT * h.s_h);
    let (waist, waist_floor) = if waist_unfloored < lo {
        (lo, Some("navel"))
    } else if waist_unfloored > hi {
        (hi, Some("armpit"))
    } else {
        (waist_unfloored, None)
    };
    let marks = TrunkLandmarks {
        crotch: h.crotch,
        seat: h.seat,
        waist,
        armpit: h.armpit,
        navel: h.navel,
        chest: h.chest,
        waist_unfloored,
        waist_floor,
        stature: body.stature(),
        crotch_on_mesh: mesh.verts.iter().filter(|v| v.on_midline).map(|v| v.pos[1]).fold(f64::MAX, f64::min),
        armpit_on_mesh: arm_ring.iter().map(|&i| mesh.verts[i].pos[1]).fold(f64::MAX, f64::min),
    };
    // The cage's floors and the waist's keep the order for every body the corpus gives.
    debug_assert!(marks.in_order(), "trunk landmarks out of order: {marks:?}");
    Ok(marks)
}

// =================================================================================================
// The address

/// The trunk's three regions between its landmarks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Region {
    CrotchSeat,
    SeatWaist,
    WaistArmpit,
}

impl Region {
    pub const ALL: [Region; 3] = [Region::CrotchSeat, Region::SeatWaist, Region::WaistArmpit];
    pub fn name(self) -> &'static str {
        match self {
            Region::CrotchSeat => "crotch-seat",
            Region::SeatWaist => "seat-waist",
            Region::WaistArmpit => "waist-armpit",
        }
    }
}

/// The region a height falls in and its fraction from the region's lower end, or `None` below
/// the crotch or above the armpit.
pub(super) fn region_of(y: f64, marks: &TrunkLandmarks) -> Option<(Region, f64)> {
    let h = marks.ends();
    if y < h[0] || y > h[3] {
        return None;
    }
    let i = (0..3).find(|&i| y < h[i + 1]).unwrap_or(2);
    Some((Region::ALL[i], (y - h[i]) / (h[i + 1] - h[i])))
}

/// A ring's present box: half-breadth, half-depth and middle, from its own vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RingBox {
    pub(super) b: f64,
    pub(super) d: f64,
    pub(super) xc: f64,
    pub(super) zc: f64,
}

pub(super) fn ring_box(mesh: &BodyQuadMesh, ring: &Ring) -> RingBox {
    let e = ring.ids.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, &i| {
        let p = mesh.verts[i].pos;
        [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[2]), e[3].max(p[2])]
    });
    RingBox { b: 0.5 * (e[1] - e[0]), d: 0.5 * (e[3] - e[2]), xc: 0.5 * (e[0] + e[1]), zc: 0.5 * (e[2] + e[3]) }
}

/// A vertex's angle about the middle of its ring's present box, in units of the box's
/// half-breadth and half-depth (T.1's normalisation): from the front (0) toward the body's left,
/// in `[0, 2 pi)`.
pub(super) fn theta(p: D3, bx: &RingBox) -> f64 {
    let t = dmath::atan2_f64(p[0] / bx.b, (p[2] - bx.zc) / bx.d);
    if t < 0.0 { t + 2.0 * dmath::PI } else { t }
}

/// One trunk vertex's address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Address {
    pub(super) vid: usize,
    pub(super) ring: usize,
    /// Its own height, its region and the fraction inside it (`None` outside the three).
    pub(super) y: f64,
    pub(super) region: Option<(Region, f64)>,
    pub(super) theta: f64,
}

/// Every ring vertex's address, ring by ring, each ring in its order round.
pub(super) fn addresses(mesh: &BodyQuadMesh, rings: &[Ring], marks: &TrunkLandmarks) -> Vec<Address> {
    let mut out = Vec::new();
    for (ri, ring) in rings.iter().enumerate() {
        let bx = ring_box(mesh, ring);
        for &vid in &ring.ids {
            let p = mesh.verts[vid].pos;
            out.push(Address { vid, ring: ri, y: p[1], region: region_of(p[1], marks), theta: theta(p, &bx) });
        }
    }
    out
}

/// Whether a ring's vertices rise in `theta` from the first round to the last.
pub(super) fn in_order(mesh: &BodyQuadMesh, ring: &Ring) -> bool {
    let bx = ring_box(mesh, ring);
    let t: Vec<f64> = ring.ids.iter().map(|&i| theta(mesh.verts[i].pos, &bx)).collect();
    t.windows(2).all(|w| w[1] > w[0])
}

// =================================================================================================
// The stage

/// A surface for the trunk: at the height `y` and the angle `theta` (from the front toward the
/// body's left, T.1), where the skin is, `[x, z]` in metres.
pub trait TrunkSurface {
    fn at(&self, y: f64, theta: f64) -> [f64; 2];
}

/// Which surface the trunk's stage lays the trunk on.
#[derive(Clone, Copy)]
pub enum TrunkFunction<'a> {
    /// The present surface, made from the present rings themselves (each ring's box and each
    /// vertex's own normalised radius, run between rings by a monotone cubic in height): laying
    /// on it moves nothing. The stage's round trip.
    Present,
    /// An ellipse in the present box (each ring's half-breadth, half-depth and middle, run between
    /// rings by a monotone cubic in their mean heights): a check that the stage moves things.
    PresentBoxEllipse,
    /// A surface given.
    Surface(&'a dyn TrunkSurface),
}

/// Where the upper fade starts: the lower of the chest's row and
/// [`UPPER_FADE_UNDER_ARMPIT`] of stature under the armpit.
pub(super) fn upper_fade_from(marks: &TrunkLandmarks) -> f64 {
    marks.chest.min(marks.armpit - UPPER_FADE_UNDER_ARMPIT * marks.stature)
}

/// The weight a vertex at `y` is laid on the function with (2.2, the fit, step 4, with the
/// lead's correction above): a smooth step from 0 at the crotch to 1 at the seat; 1 up to
/// [`upper_fade_from`]; a smooth step down to 0 at the armpit.
pub(super) fn fade(y: f64, marks: &TrunkLandmarks) -> f64 {
    if y <= marks.crotch || y >= marks.armpit {
        return 0.0;
    }
    if y < marks.seat {
        return smoothstep_f64(marks.crotch, marks.seat, y);
    }
    let top = upper_fade_from(marks);
    if y <= top {
        1.0
    } else {
        1.0 - smoothstep_f64(top, marks.armpit, y)
    }
}

/// One ring as the made surfaces read it: its box, its vertices normalised by it, their heights.
struct RingSample {
    bx: RingBox,
    mean_y: f64,
    q: Vec<[f64; 2]>,
    h: Vec<f64>,
}

impl RingSample {
    fn of(mesh: &BodyQuadMesh, ring: &Ring) -> RingSample {
        let bx = ring_box(mesh, ring);
        let q = ring.ids.iter().map(|&i| mesh.verts[i].pos).map(|p| [p[0] / bx.b, (p[2] - bx.zc) / bx.d]).collect();
        let h: Vec<f64> = ring.ids.iter().map(|&i| mesh.verts[i].pos[1]).collect();
        let mean_y = h.iter().sum::<f64>() / h.len() as f64;
        RingSample { bx, mean_y, q, h }
    }

    /// The outermost crossing of the ray at `theta` with the normalised ring: its radius and the
    /// ring's height there (linear along the edge crossed).
    fn ray(&self, theta: f64) -> Option<(f64, f64)> {
        let (s, c) = dmath::sin_cos_f64(theta);
        let u = [s, c];
        let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
        let n = self.q.len();
        let mut best: Option<(f64, f64)> = None;
        for i in 0..n {
            let j = (i + 1) % n;
            let (qi, qj) = (self.q[i], self.q[j]);
            let e = [qj[0] - qi[0], qj[1] - qi[1]];
            let den = cross(u, e);
            if den.abs() < 1e-300 {
                continue;
            }
            let r = cross(qi, e) / den;
            let t = cross(qi, u) / den;
            if r > 0.0 && (-1e-12..=1.0 + 1e-12).contains(&t) {
                let t = t.clamp(0.0, 1.0);
                let y = self.h[i] + t * (self.h[j] - self.h[i]);
                if best.is_none_or(|(br, _)| r > br) {
                    best = Some((r, y));
                }
            }
        }
        best
    }
}

/// [`TrunkFunction::Present`].
struct PresentSurface {
    rings: Vec<RingSample>,
}

impl TrunkSurface for PresentSurface {
    fn at(&self, y: f64, theta: f64) -> [f64; 2] {
        // Each ring's radius, height, box at this angle; knots kept only where heights rise.
        let (mut hs, mut rs, mut bs, mut ds, mut zs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for ring in &self.rings {
            let Some((r, h)) = ring.ray(theta) else { continue };
            if hs.last().is_some_and(|&last: &f64| h <= last) {
                continue;
            }
            hs.push(h);
            rs.push(r);
            bs.push(ring.bx.b);
            ds.push(ring.bx.d);
            zs.push(ring.bx.zc);
        }
        let rho = monotone_cubic(&hs, &rs, y);
        let (b, d, zc) = (monotone_cubic(&hs, &bs, y), monotone_cubic(&hs, &ds, y), monotone_cubic(&hs, &zs, y));
        let (s, c) = dmath::sin_cos_f64(theta);
        [b * rho * s, zc + d * rho * c]
    }
}

/// [`TrunkFunction::PresentBoxEllipse`].
struct BoxEllipse {
    ys: Vec<f64>,
    bs: Vec<f64>,
    ds: Vec<f64>,
    zs: Vec<f64>,
}

impl TrunkSurface for BoxEllipse {
    fn at(&self, y: f64, theta: f64) -> [f64; 2] {
        let (b, d, zc) = (monotone_cubic(&self.ys, &self.bs, y), monotone_cubic(&self.ys, &self.ds, y), monotone_cubic(&self.ys, &self.zs, y));
        let (s, c) = dmath::sin_cos_f64(theta);
        [b * s, zc + d * c]
    }
}

/// What the trunk's stage did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrunkStats {
    /// Rings, and vertices on them (each laid once).
    pub rings: usize,
    pub vertices: usize,
    /// Rings whose vertices are not in rising order of `theta` (must be 0).
    pub out_of_order: usize,
    pub landmarks: TrunkLandmarks,
    /// The largest move of a vertex, metres.
    pub moved_max_m: f64,
}

/// The stage (2.2, the fit, steps 1 and 4): every vertex of the trunk's rings laid between its
/// place and the function's at its own height and angle, by [`fade`]. Writes positions only; a
/// midline vertex keeps `x = 0`.
pub(super) fn lay(mesh: &mut BodyQuadMesh, rings: &[Ring], marks: &TrunkLandmarks, f: TrunkFunction<'_>) -> TrunkStats {
    let addrs = addresses(mesh, rings, marks);
    let out_of_order = rings.iter().filter(|r| !in_order(mesh, r)).count();
    let samples: Vec<RingSample> = match f {
        TrunkFunction::Surface(_) => Vec::new(),
        _ => rings.iter().map(|r| RingSample::of(mesh, r)).collect(),
    };
    let present;
    let ellipse;
    let surface: &dyn TrunkSurface = match f {
        TrunkFunction::Present => {
            present = PresentSurface { rings: samples };
            &present
        }
        TrunkFunction::PresentBoxEllipse => {
            ellipse = BoxEllipse {
                ys: samples.iter().map(|s| s.mean_y).collect(),
                bs: samples.iter().map(|s| s.bx.b).collect(),
                ds: samples.iter().map(|s| s.bx.d).collect(),
                zs: samples.iter().map(|s| s.bx.zc).collect(),
            };
            &ellipse
        }
        TrunkFunction::Surface(s) => s,
    };
    // Every target is computed from the positions before any is moved.
    let targets: Vec<(usize, D3)> = addrs
        .iter()
        .map(|a| {
            let p = mesh.verts[a.vid].pos;
            let w = fade(a.y, marks);
            if w <= 0.0 {
                return (a.vid, p);
            }
            let [x, z] = surface.at(a.y, a.theta);
            (a.vid, [p[0] + w * (x - p[0]), p[1], p[2] + w * (z - p[2])])
        })
        .collect();
    let mut moved_max_m: f64 = 0.0;
    for (vid, q) in targets {
        let v = &mut mesh.verts[vid];
        let mut q = q;
        if v.on_midline {
            q[0] = 0.0;
        }
        let dx = [q[0] - v.pos[0], q[2] - v.pos[2]];
        moved_max_m = moved_max_m.max((dx[0] * dx[0] + dx[1] * dx[1]).sqrt());
        v.pos = q;
    }
    TrunkStats { rings: rings.len(), vertices: addrs.len(), out_of_order, landmarks: *marks, moved_max_m }
}

/// The whole stage on a built figure: rings, landmarks, then [`lay`].
pub(super) fn stage(mesh: &mut BodyQuadMesh, cage: &TrunkCage, man: &Homo, sk: &MorphedSkeleton, level: u32, f: TrunkFunction<'_>) -> Result<TrunkStats, TruncusError> {
    let rings = rings(mesh, cage, level)?;
    let arm = arm_ring(mesh, cage, level)?;
    let marks = landmarks(man, sk, &cage.heights, mesh, &arm)?;
    Ok(lay(mesh, &rings, &marks, f))
}

#[cfg(test)]
mod tests;
