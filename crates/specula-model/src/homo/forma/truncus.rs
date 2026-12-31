//! The trunk addressed (Latin *truncus*, the trunk): FORM_MEND T.1, T.4 and 2.2, "The fit (the
//! trunk's builder), on T.4's terms", the parts that need no traced table: the relief lane's fourth
//! builder (the rings, the cut, the axis, the landmarks' heights) and its fifth (step 1a, the
//! trunk's surface laid as a warp of each level, and step 4, the weights).
//!
//! What is here: the trunk's rings by index on the subdivided figure (kept as a check: none may be
//! out of order in `theta`); a level cut of a figure, read through an index of its triangles by
//! height; the level frame at a height (the trunk's loop, its box with its middle on the midline,
//! the place, angle and radius of a point, the outline `R_p`, its hull `H_p`, how far the outline
//! lies inside the hull, and whether the loop is star-shaped about the box's middle); the body's
//! axis, the crotch and the armpit by the looking tool's rules; the landmarks' heights; which
//! vertices the stage moves (by connection between the crotch's level and the armpit's); and the
//! warp itself, which lays every taken vertex between its place and a surface function's at its
//! own height, by one weight that fades at both ends. The stage runs only when a build names a
//! function ([`super::build_with_trunk`]); every other build is untouched.
//!
//! Deterministic: f64, `dmath` for every function past `sqrt`, ordered maps only, every loop in
//! index order.

// The probe and its tests read the cut, the axis and the rings; the sixth builder's function
// (2.2, the fit, steps 0 to 3) reads the frame and the anchors next. No build reads them yet.
#![cfg_attr(not(test), allow(dead_code, reason = "the stage runs only through build_with_trunk, which no recipe names yet"))]

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use super::{smoothstep_f64, BodyQuadMesh, MorphedSkeleton, BONE_THIGH_L, BONE_THIGH_R, BONE_UPPERARM_L, BONE_UPPERARM_R, COLS, D3};
use super::hull_perimeter_2d;
use crate::dmath;
use crate::homo::Homo;

mod functio;
pub(super) use functio::traced_chest_breadth;
pub use functio::TracedTrunk;

/// The cage's trunk rows the rings are read between: row 0 (the crotch's seam, on the leg's first
/// ring) to row 7 (the chest's row and the armhole's floor, on the arm's first ring).
pub(super) const CAGE_ROWS: usize = 8;
/// A cage row's vertices round both halves, each midline column once: column 0 (the front's
/// midline), the left half's columns 1 to 9, column 10 (the back's), the right half's 9 to 1.
pub(super) const ROUND: usize = 2 * (COLS - 1);

/// The waist's floors, shares of the cage's stature scale `s_h` (ESTIMATES, the lead's,
/// 2026-12-17): at least this far above the navel's row, and at least this far below the
/// armpit (the armpit by the looking tool's rule, step 3 of the fifth builder's brief).
pub(super) const WAIST_OVER_NAVEL: f64 = 0.010;
pub(super) const WAIST_UNDER_ARMPIT: f64 = 0.030;

/// The body's axis is taken at these shares of stature (the looking tool's `AXIS_ANKLES` and
/// `AXIS_HEAD`, `tools/tabula/src/forma_board.rs`).
pub(super) const AXIS_ANKLES: f64 = 0.08;
pub(super) const AXIS_HEAD: f64 = 0.93;

/// The upper fade starts at the higher of the chest's row and this share of stature under the
/// armpit, and no higher than [`UPPER_FADE_LEAST_UNDER_ARMPIT`] under it (2.2, the fit, step 4,
/// 4r D5).
pub(super) const UPPER_FADE_UNDER_ARMPIT: f64 = 0.025;
pub(super) const UPPER_FADE_LEAST_UNDER_ARMPIT: f64 = 0.012;

/// The looking tool's anchor rules (`tools/tabula/src/forma_board/vestigium.rs`, `anchors`),
/// written again here: the scans' step and where they start and end, shares of stature.
pub(super) const SCAN: f64 = 0.001;
pub(super) const CROTCH_FROM: f64 = 0.30;
pub(super) const CROTCH_TO: f64 = 0.65;
pub(super) const ARMPIT_FROM: f64 = 0.86;
/// The bisections end within this share of stature.
pub(super) const BISECT: f64 = 1e-6;

/// The cuts that find `y_s`, the level from which every cut up to the seat is star-shaped, stand
/// this far apart from the crotch up (metres; 2.2, the fit, step 1a).
pub(super) const STAR_STEP: f64 = 0.0005;
/// The share of the crotch-to-seat span `y_s - y_crotch` must stay under on the four bodies
/// (ruling 6x(a)).
pub(super) const STAR_MAX_SHARE: f64 = 1.0 / 3.0;
/// The kink ceiling in a fade (degrees; ESTIMATE, ruling 6x(b), point 3): if a fade's worst kink
/// across its rows on the 24 lines exceeds this, the upper fade lengthens downward by bisection
/// until the worst kink is at most this or the chest's row binds.
pub(super) const KINK_LIMIT_DEG: f64 = 5.0;
/// The 24 vertical lines 15 degrees apart (`k * pi / 12`, `k in 0..24`) on which fade kinks and
/// creases are measured (ruling 6x(b), points 3 and 5).
pub(super) const KINK_LINES: usize = 24;

/// The two test surfaces' box against the present one (2.2, the fit, step 6, "seamless ends"):
/// breadth times 1.10, depth times 0.92, the middle 10 mm forward.
pub(super) const SHIFT_BREADTH: f64 = 1.10;
pub(super) const SHIFT_DEPTH: f64 = 0.92;
pub(super) const SHIFT_FORWARD: f64 = 0.010;

/// The index's buckets are about this tall (metres; ESTIMATE: a trunk triangle at subdivision 2
/// spans a few of them), and never more than [`MAX_BUCKETS`].
const BUCKET: f64 = 0.001;
const MAX_BUCKETS: usize = 8192;

/// Two crossings of one ray nearer than this (in the box's units) are one, and a crossing this
/// far past an edge's end still counts: a ray through a vertex meets the two edges that share it.
const SAME: f64 = 1e-12;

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
    /// No level from `from` to `to` (shares of stature) has a loop across the midline.
    NoCrotch { from: f64, to: f64 },
    /// The arms are nowhere apart from the trunk between the crotch and 0.86 of stature (`at`:
    /// where the scan found them, when it found them apart at its start already).
    NoArmpit { crotch_m: f64, at_m: Option<f64> },
    /// The landmarks are not in order (crotch, `y_s`, seat, navel, waist, armpit; chest under
    /// the armpit), heights in metres.
    Order { ends: [f64; 6], chest: f64 },
    /// No midline vertex of the trunk lies between the crotch's level and the armpit's.
    NoStart { crotch_m: f64, armpit_m: f64 },
    /// The traced function was asked for a sex whose table is not traced yet
    /// ([`crate::homo::vestigium::Table::UNTRACED`]): `table` names it.
    Untraced { table: &'static str },
    /// The landmark map from ours to the table cannot be made (our four landmarks, metres, and the
    /// table's seat and waist fractions).
    NoMap { ours: [f64; 4], table: [f64; 2] },
    /// No breadth of the chest's box makes the table's loop's hull as long round as the survey's
    /// chest girth (`least`: the tape at no breadth), metres.
    ChestTape { girth_m: f64, least_m: f64 },
    /// A style scale factor is non-finite or non-positive.
    InvalidScale { field: &'static str, value: f64 },
}

impl fmt::Display for TruncusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TruncusError::Ring { from, to, len, paths } => {
                write!(f, "trunk ring: {paths} shortest paths (not one) of {len} edges from vertex {from} to {to}")
            }
            TruncusError::Dimension { name } => write!(f, "trunk landmarks: the body has no '{name}'"),
            TruncusError::NoAxis { at, y_m } => write!(f, "body axis: the cut at the {at} ({y_m:.4} m) is empty"),
            TruncusError::NoCrotch { from, to } => write!(f, "no crotch: no level from {from} to {to} of stature has a loop across the midline"),
            TruncusError::NoArmpit { crotch_m, at_m: None } => write!(f, "no armpit: the arms are nowhere apart from the trunk above the crotch ({crotch_m:.4} m)"),
            TruncusError::NoArmpit { at_m: Some(at), .. } => write!(f, "no armpit: the arms are apart from the trunk already at {at:.4} m, where the scan starts"),
            TruncusError::Order { ends, chest } => write!(f, "trunk landmarks out of order: crotch, y_s, seat, navel, waist, armpit {ends:?} m; chest {chest:.4} m"),
            TruncusError::NoStart { crotch_m, armpit_m } => write!(f, "no midline vertex of the trunk between the crotch ({crotch_m:.4} m) and the armpit ({armpit_m:.4} m)"),
            TruncusError::Untraced { table } => write!(f, "the trunk's function: the {table}'s table is not traced (Table::UNTRACED)"),
            TruncusError::NoMap { ours, table } => write!(f, "the trunk's function: no landmark map from crotch, seat, waist, armpit {ours:?} m to the table's seat and waist {table:?}"),
            TruncusError::ChestTape { girth_m, least_m } => write!(f, "the trunk's function: the chest's girth {girth_m:.4} m is under the table loop's tape at no breadth ({least_m:.4} m)"),
            TruncusError::InvalidScale { field, value } => write!(f, "the trunk's function: {field} must be finite and positive (got {value})"),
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
/// (`build_half_body`). Variable row/arm sizes support both the standard `15 x 11` cage (8 rows,
/// 11 cols, 10-vert armhole) and the hero `17 x 14` cage (10 rows, 11->14 cols, 12-vert armhole).
#[derive(Clone, Debug)]
pub(super) struct TrunkCageHalf {
    /// Rows from crotch (`0`) up to chest (`rows.len() - 1`), front midline (`0`) to back midline.
    pub(super) rows: Vec<Vec<usize>>,
    /// The arm's first ring.
    pub(super) arm_root: Vec<usize>,
    pub(super) heights: CageHeights,
}

/// The trunk's cage rows round both halves (cage ids keep their ids at every level).
#[derive(Clone, Debug)]
pub(super) struct TrunkCage {
    /// Row `r`'s vertices in ring order (`2 * (half_cols - 1)`).
    pub(super) rows: Vec<Vec<usize>>,
    /// The left arm's first ring, and the right's (its mirror).
    pub(super) arm_root: Vec<usize>,
    pub(super) arm_root_r: Vec<usize>,
    pub(super) heights: CageHeights,
}

impl TrunkCage {
    /// Both halves from the left's ids and the mirror's map (`BodyQuadMesh::mirror_x`).
    pub(super) fn of(half: &TrunkCageHalf, mirror_of: &[usize]) -> TrunkCage {
        let rows = half
            .rows
            .iter()
            .map(|row| {
                let cols = row.len();
                let round = 2 * (cols - 1);
                (0..round).map(|k| if k < cols { row[k] } else { mirror_of[row[round - k]] }).collect()
            })
            .collect();
        let arm_root_r = half.arm_root.iter().map(|&i| mirror_of[i]).collect();
        TrunkCage { rows, arm_root: half.arm_root.clone(), arm_root_r, heights: half.heights }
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
    let n_rows = cage.rows.len();
    let mut out = Vec::new();
    for r in 0..n_rows.saturating_sub(1) {
        if r > 0 {
            out.push(Ring { ids: refine_loop(&nbrs, &cage.rows[r], n)?, row: r, step: 0 });
        }
        if n > 1 && cage.rows[r].len() == cage.rows[r + 1].len() {
            let round = cage.rows[r].len();
            let chains: Vec<Vec<usize>> = (0..round).map(|c| path(&nbrs, cage.rows[r][c], cage.rows[r + 1][c], n)).collect::<Result<_, _>>()?;
            for step in 1..n {
                let ids: Vec<usize> = chains.iter().map(|ch| ch[step]).collect();
                out.push(Ring { ids: refine_loop(&nbrs, &ids, n)?, row: r, step });
            }
        }
    }
    Ok(out)
}

/// The cage row `r` round both halves on the subdivided figure (row 0: the legs' seam; row 7:
/// the chest's row).
pub(super) fn row_loop(mesh: &BodyQuadMesh, cage: &TrunkCage, r: usize, level: u32) -> Result<Vec<usize>, TruncusError> {
    let (_, nbrs) = mesh.one_rings();
    refine_loop(&nbrs, &cage.rows[r], 1usize << level)
}

/// The left arm's first ring on the subdivided figure.
pub(super) fn arm_ring(mesh: &BodyQuadMesh, cage: &TrunkCage, level: u32) -> Result<Vec<usize>, TruncusError> {
    let (_, nbrs) = mesh.one_rings();
    refine_loop(&nbrs, &cage.arm_root, 1usize << level)
}

/// The right arm's first ring on the subdivided figure.
pub(super) fn arm_ring_r(mesh: &BodyQuadMesh, cage: &TrunkCage, level: u32) -> Result<Vec<usize>, TruncusError> {
    let (_, nbrs) = mesh.one_rings();
    refine_loop(&nbrs, &cage.arm_root_r, 1usize << level)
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
    /// Whether its `x` spans the midline.
    fn across_midline(&self) -> bool {
        let e = self.extent();
        e[0] < 0.0 && 0.0 < e[1]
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

/// The pieces the level plane `y` cuts from the triangles given, in their order (a vertex at `y`
/// or above counts as above, as the tool's cut).
fn pieces_of<'t>(pos: &[D3], tris: impl Iterator<Item = &'t [usize; 3]>, y: f64) -> Vec<Piece> {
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
    pieces
}

/// The pieces joined into loops by the edges they cross.
fn join(pieces: &[Piece]) -> Vec<Loop> {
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

/// The figure (`pos`, `tris`) cut by the level plane `y`, its pieces joined into loops by the
/// edges they cross (a vertex at `y` or above counts as above, as the tool's cut). Every triangle
/// is looked at; [`Sections`] looks only at those that span `y`.
pub(super) fn cut_loops(pos: &[D3], tris: &[[usize; 3]], y: f64) -> Vec<Loop> {
    join(&pieces_of(pos, tris.iter(), y))
}

/// Of a cut's loops whose `x` spans the midline, the largest by area (arms and legs apart from it
/// left out), as the looking tool's `trunk_loop`.
fn largest_across_midline(loops: Vec<Loop>) -> Option<Loop> {
    loops
        .into_iter()
        .filter(Loop::across_midline)
        .map(|l| (l.area(), l))
        .fold(None::<(f64, Loop)>, |best, (a, l)| if best.as_ref().is_none_or(|(b, _)| a > *b) { Some((a, l)) } else { best })
        .map(|(_, l)| l)
}

/// The trunk's loop at `y`, every triangle looked at.
pub(super) fn trunk_loop(pos: &[D3], tris: &[[usize; 3]], y: f64) -> Option<Loop> {
    largest_across_midline(cut_loops(pos, tris, y))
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
    if !b.is_finite() || !d.is_finite() {
        return 0.0;
    }
    let (mut a, mut g) = (b.max(d), b.min(d));
    if a <= 0.0 {
        return 0.0;
    }
    if g <= 0.0 {
        return 4.0 * a;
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
// The index of the triangles by height (2.2, the fit, step 1a, "what it costs")

/// A figure's triangles indexed by height, so that a cut looks only at the triangles that span
/// it. A triangle spans the level `y` when its lowest vertex lies under `y` and its highest at `y`
/// or over it: **a vertex exactly at `y` counts as above**, as in [`cut_loops`] and the looking
/// tool's cut, so a triangle whose top vertex lies on the plane is in the cut (its piece ends at
/// that vertex) and one whose bottom vertex lies on it is not. The triangles of a bucket keep
/// their order in the figure, so a cut through the index is [`cut_loops`]'s to the bit.
pub(super) struct Sections<'a> {
    pos: &'a [D3],
    tris: &'a [[usize; 3]],
    /// Each triangle's lowest and highest `y`.
    span: Vec<[f64; 2]>,
    lo: f64,
    step: f64,
    buckets: Vec<Vec<usize>>,
}

impl<'a> Sections<'a> {
    pub(super) fn new(pos: &'a [D3], tris: &'a [[usize; 3]]) -> Sections<'a> {
        let span: Vec<[f64; 2]> = tris
            .iter()
            .map(|t| {
                let (a, b, c) = (pos[t[0]][1], pos[t[1]][1], pos[t[2]][1]);
                [a.min(b).min(c), a.max(b).max(c)]
            })
            .collect();
        let (lo, hi) = span.iter().fold((f64::MAX, f64::MIN), |(lo, hi), s| (lo.min(s[0]), hi.max(s[1])));
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (0.0, 0.0) };
        let n = if hi > lo { (dmath::ceil_f64((hi - lo) / BUCKET) as usize).clamp(1, MAX_BUCKETS) } else { 1 };
        let step = if hi > lo { (hi - lo) / n as f64 } else { 1.0 };
        let mut sec = Sections { pos, tris, span, lo, step, buckets: vec![Vec::new(); n] };
        for i in 0..tris.len() {
            let (k0, k1) = (sec.bucket(sec.span[i][0]), sec.bucket(sec.span[i][1]));
            for b in &mut sec.buckets[k0..=k1] {
                b.push(i);
            }
        }
        sec
    }

    /// The bucket a height falls in (monotone in `y`, so a triangle is in every bucket from its
    /// lowest vertex's to its highest's).
    fn bucket(&self, y: f64) -> usize {
        let k = dmath::floor_f64((y - self.lo) / self.step);
        if k >= 0.0 { (k as usize).min(self.buckets.len() - 1) } else { 0 }
    }

    /// The triangles that span `y`, in the figure's order.
    pub(super) fn spanning(&self, y: f64) -> impl Iterator<Item = usize> + '_ {
        self.buckets[self.bucket(y)].iter().copied().filter(move |&i| self.span[i][0] < y && y <= self.span[i][1])
    }

    /// The cut's pieces at `y`.
    fn pieces(&self, y: f64) -> Vec<Piece> {
        pieces_of(self.pos, self.spanning(y).map(|i| &self.tris[i]), y)
    }

    /// The cut's loops at `y`.
    pub(super) fn loops(&self, y: f64) -> Vec<Loop> {
        join(&self.pieces(y))
    }

    /// The trunk's loop at `y` (the tool's: the largest across the midline).
    pub(super) fn trunk_loop(&self, y: f64) -> Option<Loop> {
        largest_across_midline(self.loops(y))
    }

    /// The cut's runs across `x` (the tool's `sectio::runs`): spans of `x` the cut covers without
    /// a break, left to right.
    fn runs(&self, y: f64) -> Vec<[f64; 2]> {
        let mut spans: Vec<[f64; 2]> = self.pieces(y).iter().map(|p| [p[0].1[0].min(p[1].1[0]), p[0].1[0].max(p[1].1[0])]).collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        let mut out: Vec<[f64; 2]> = Vec::new();
        for s in spans {
            match out.last_mut() {
                Some(r) if s[0] <= r[1] + JOIN => r[1] = r[1].max(s[1]),
                _ => out.push(s),
            }
        }
        out
    }
}

// =================================================================================================
// The level frame (2.2, the fit, step 1a)

/// `a x b`, the `y` part of the cross product of two vectors of the level plane.
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The angle of a place `q` (T.1's convention): from the front (`+z`, 0) toward the body's left
/// (`+x`), in `[0, 2 pi)`.
pub(super) fn angle(q: [f64; 2]) -> f64 {
    let t = dmath::atan2_f64(q[0], q[1]);
    if t < 0.0 { t + 2.0 * dmath::PI } else { t }
}

/// `s(theta)`: the length in metres of one unit of radius along the ray at `theta` in a box of
/// half-breadth `b` and half-depth `d`.
pub(super) fn unit_length(b: f64, d: f64, theta: f64) -> f64 {
    let (s, c) = dmath::sin_cos_f64(theta);
    ((b * s) * (b * s) + (d * c) * (d * c)).sqrt()
}

/// The outermost crossing of the ray from the origin at `theta` with the closed polygon `pts`
/// (its radius), or `None` when the ray meets it nowhere.
pub(super) fn outermost(pts: &[[f64; 2]], theta: f64) -> Option<f64> {
    let (s, c) = dmath::sin_cos_f64(theta);
    let u = [s, c];
    let n = pts.len();
    let mut best: Option<f64> = None;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let den = cross2(u, e);
        if den.abs() < 1e-300 {
            continue;
        }
        // origin + r u = a + t e.
        let r = cross2(a, e) / den;
        let t = cross2(a, u) / den;
        if r > 0.0 && (-SAME..=1.0 + SAME).contains(&t) && best.is_none_or(|b| r > b) {
            best = Some(r);
        }
    }
    best
}

/// The convex hull of points (Andrew's monotone chain), its corners in order round.
pub(super) fn convex_hull(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut s = pts.to_vec();
    s.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lo: Vec<[f64; 2]> = Vec::with_capacity(s.len());
    for &p in &s {
        while lo.len() >= 2 && turn(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 {
            lo.pop();
        }
        lo.push(p);
    }
    let mut hi: Vec<[f64; 2]> = Vec::with_capacity(s.len());
    for &p in s.iter().rev() {
        while hi.len() >= 2 && turn(hi[hi.len() - 2], hi[hi.len() - 1], p) <= 0.0 {
            hi.pop();
        }
        hi.push(p);
    }
    lo.pop();
    hi.pop();
    lo.extend(hi);
    lo
}

/// Whether the closed loop `q` is star-shaped about the origin: every ray from it crosses the
/// loop once. Exactly when the loop turns about the origin the same way along every edge (no
/// edge on a ray, none through the origin) and goes round it once: then its angle rises (or
/// falls) through one turn and no ray meets it twice or not at all. (The tests hold this against
/// the rays themselves, through every point of the loop and midway between neighbours.)
///
/// A point repeated in a row is one point: a cut at a vertex's own height meets that vertex once
/// on each of its edges that runs down from it, so the loop holds it twice or more in a row, and
/// the edge of no length between the copies neither turns nor meets a ray. The copies are the
/// same to within the crossing's rounding, not always to the bit (`p + 1 * (q - p)` need not be
/// `q`: on the mean man at subdivision 1 they lie 2e-17 apart in the box's units, and that edge's
/// turn has either sign), so an edge whose two ends lie within [`SAME`] of each other in both
/// coordinates is taken as such a copy (1e-13 m in a box of 0.1 m; the rays' own test in the
/// tests takes two crossings within 1e-9 as one).
pub(super) fn star_shaped(q: &[[f64; 2]]) -> bool {
    let n = q.len();
    if n < 3 {
        return false;
    }
    let mut sign = 0.0f64;
    let mut sum = 0.0;
    let mut edges = 0;
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        if (b[0] - a[0]).abs() <= SAME && (b[1] - a[1]).abs() <= SAME {
            continue;
        }
        edges += 1;
        let cr = cross2(a, b);
        if cr == 0.0 || !cr.is_finite() {
            return false;
        }
        let sg = if cr > 0.0 { 1.0 } else { -1.0 };
        if sign == 0.0 {
            sign = sg;
        } else if sg != sign {
            return false;
        }
        sum += dmath::atan2_f64(cr, a[0] * b[0] + a[1] * b[1]);
    }
    edges >= 3 && (sum.abs() - 2.0 * dmath::PI).abs() < 1e-6
}

/// The level frame at a height (2.2, the fit, step 1a): the trunk's loop, its box (half-breadth
/// `b`, half-depth `d`, its middle `(0, zc)`: the middle in `x` is the midline, exactly), the loop
/// and its convex hull in the box's units, and whether the loop is star-shaped about the middle.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Level {
    pub(super) y: f64,
    pub(super) b: f64,
    pub(super) d: f64,
    pub(super) zc: f64,
    /// The loop, `q = (x / b, (z - zc) / d)`, in order round.
    pub(super) q: Vec<[f64; 2]>,
    /// Its convex hull's corners, in the same units (a hull stays a hull when the box is scaled).
    pub(super) hull: Vec<[f64; 2]>,
    pub(super) closed: bool,
    pub(super) star: bool,
}

impl Level {
    /// The frame of a loop at `y`, or `None` for one of no breadth or depth.
    pub(super) fn of(l: &Loop, y: f64) -> Option<Level> {
        let [x0, x1, z0, z1] = l.extent();
        let (b, d) = (0.5 * (x1 - x0), 0.5 * (z1 - z0));
        if !(b > 0.0 && d > 0.0) {
            return None;
        }
        let zc = 0.5 * (z0 + z1);
        let q: Vec<[f64; 2]> = l.pts.iter().map(|p| [p[0] / b, (p[1] - zc) / d]).collect();
        let hull = convex_hull(&q);
        let star = l.closed && star_shaped(&q);
        Some(Level { y, b, d, zc, q, hull, closed: l.closed, star })
    }

    /// The frame of the figure's trunk at `y`.
    pub(super) fn at(sec: &Sections, y: f64) -> Option<Level> {
        Level::of(&sec.trunk_loop(y)?, y)
    }

    /// A point's place `q` in the box's units.
    pub(super) fn place(&self, x: f64, z: f64) -> [f64; 2] {
        [x / self.b, (z - self.zc) / self.d]
    }

    /// `R_p(theta)`: the outermost crossing of the ray at `theta` with the loop.
    pub(super) fn outline(&self, theta: f64) -> Option<f64> {
        outermost(&self.q, theta)
    }

    /// `H_p(theta)`: the same with the loop's hull.
    pub(super) fn hull_at(&self, theta: f64) -> Option<f64> {
        outermost(&self.hull, theta)
    }

    /// `delta_p(theta) = H_p - R_p`, never negative: how far the outline lies inside its hull.
    pub(super) fn inside(&self, theta: f64) -> Option<f64> {
        Some((self.hull_at(theta)? - self.outline(theta)?).max(0.0))
    }
}

/// A figure's level frames, each height's cut once.
pub(super) struct Frames<'a> {
    pub(super) sec: Sections<'a>,
    cache: BTreeMap<u64, Option<Level>>,
}

impl<'a> Frames<'a> {
    pub(super) fn new(sec: Sections<'a>) -> Frames<'a> {
        Frames { sec, cache: BTreeMap::new() }
    }
    pub(super) fn at(&mut self, y: f64) -> Option<&Level> {
        let sec = &self.sec;
        self.cache.entry(y.to_bits()).or_insert_with(|| Level::at(sec, y)).as_ref()
    }
    /// How many heights were cut.
    pub(super) fn cuts(&self) -> usize {
        self.cache.len()
    }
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

/// A figure's floor (its lowest point) and its stature (lowest to highest), metres.
pub(super) fn floor_and_stature(pos: &[D3]) -> (f64, f64) {
    let (lo, hi) = pos.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    (lo, hi - lo)
}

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
        .min_by(|a, b| {
            let ga = gap(a);
            let gb = gap(b);
            ga.0.total_cmp(&gb.0).then_with(|| ga.1.total_cmp(&gb.1))
        })
        .ok_or(TruncusError::NoAxis { at: "head", y_m: yh })?;
    Ok(Axis { ankles, head: [yh, 0.5 * (head[2] + head[3])], stature, floor: lo[1] })
}

// =================================================================================================
// The crotch and the armpit by the looking tool's rules (2.2, the fit, step 4; review 5, D8)

/// Bisects between `no` (where `holds` is false) and `yes` (where it is true) to `tol`; the
/// tool's `bisect`.
fn bisect(mut no: f64, mut yes: f64, tol: f64, holds: &dyn Fn(f64) -> bool) -> f64 {
    for _ in 0..64 {
        if (yes - no).abs() <= tol {
            break;
        }
        let mid = (no + yes) * 0.5;
        if mid == no || mid == yes || !mid.is_finite() {
            break;
        }
        if holds(mid) {
            yes = mid;
        } else {
            no = mid;
        }
    }
    yes
}

/// The crotch and the armpit of the figure whose floor and stature are given, heights from the
/// floor's level in metres, by the looking tool's rules
/// (`tools/tabula/src/forma_board/vestigium.rs`, `anchors`; the rules are written twice and held
/// to the same numbers by a test):
/// - the crotch: the lowest level, scanning up from 0.30 of stature by 0.001, whose largest loop
///   holds the midline, bisected to 1e-6 of stature;
/// - the armpit: the highest level, scanning down from 0.86 of stature, whose cut has a run wholly
///   to each side of the run that holds the midline (both arms apart from the trunk), bisected to
///   1e-6 of stature. It is not the cage's row 8, nor the arm ring's lowest vertex.
pub(super) fn anchors(sec: &Sections, floor: f64, s: f64) -> Result<(f64, f64), TruncusError> {
    let step = SCAN * s;
    let tol = BISECT * s;
    // Heights are the tool's, from the floor; a cut is at `floor + h`.
    let spans = |h: f64| sec.loops(floor + h).iter().any(Loop::across_midline);
    let steps = dmath::floor_f64((CROTCH_TO - CROTCH_FROM) / SCAN + 0.5) as usize;
    let first = (0..=steps).map(|i| (CROTCH_FROM + SCAN * i as f64) * s).find(|&h| spans(h)).ok_or(TruncusError::NoCrotch { from: CROTCH_FROM, to: CROTCH_TO })?;
    let crotch = if first <= CROTCH_FROM * s { first } else { bisect(first - step, first, tol, &spans) };
    let apart = |h: f64| {
        let rs = sec.runs(floor + h);
        let Some(t) = rs.iter().find(|r| r[0] <= 0.0 && 0.0 <= r[1]) else { return false };
        rs.iter().any(|r| r[1] < t[0]) && rs.iter().any(|r| r[0] > t[1])
    };
    let down = dmath::floor_f64((ARMPIT_FROM * s - crotch) / step) as usize;
    // Pick the upper end of the longest contiguous `apart` run between `crotch` and `ARMPIT_FROM`
    // (tie-breaking by highest `h`). On typical bodies there is one `apart` band (bit-identical to
    // the first hit scanning down); on short heavy bodies whose deltoid caps rise slightly above
    // the collar hollow beside the neck, this skips the narrow neck-and-shoulder-cap island above
    // the shoulder girdle and lands on the true armpit below it.
    let mut best: Option<(usize, usize)> = None;
    let mut cur_start: Option<usize> = None;
    let mut cur_len = 0usize;
    for i in 0..=down {
        let h = ARMPIT_FROM * s - step * i as f64;
        if apart(h) {
            if cur_start.is_none() {
                cur_start = Some(i);
                cur_len = 0;
            }
            cur_len += 1;
        } else if let Some(st) = cur_start.take() {
            if best.is_none_or(|(_, bl)| cur_len > bl) {
                best = Some((st, cur_len));
            }
            cur_len = 0;
        }
    }
    if let Some(st) = cur_start {
        if best.is_none_or(|(_, bl)| cur_len > bl) {
            best = Some((st, cur_len));
        }
    }
    let hit_i = best.map(|(st, _)| st).ok_or(TruncusError::NoArmpit { crotch_m: floor + crotch, at_m: None })?;
    let hit = ARMPIT_FROM * s - step * hit_i as f64;
    if hit >= ARMPIT_FROM * s {
        return Err(TruncusError::NoArmpit { crotch_m: floor + crotch, at_m: Some(floor + hit) });
    }
    let armpit = bisect(hit + step, hit, tol, &apart);
    Ok((floor + crotch, floor + armpit))
}

/// `y_s` (2.2, the fit, step 1a; review 5, D3; ruling 6x(a)): of the cuts [`STAR_STEP`] apart
/// from the crotch up to the seat and the cuts at every taken vertex's own height strictly under
/// the seat (through the same `frames` cache the warp reads, so every height is bit-for-bit the
/// warp's), the highest whose trunk's loop is not star-shaped about its box's middle (or has
/// none), so that every cut above it up to the seat is; the crotch when every one is. Heights at
/// or above `seat` are ignored here and never move `y_s`.
pub(super) fn star_from(frames: &mut Frames, crotch: f64, seat: f64, extra_heights: impl IntoIterator<Item = f64>) -> f64 {
    let mut out = crotch;
    let mut k = 0usize;
    loop {
        let y = crotch + STAR_STEP * k as f64;
        if y >= seat {
            break;
        }
        if !frames.at(y).is_some_and(|l| l.star) {
            out = out.max(y);
        }
        k += 1;
    }
    for y in extra_heights {
        if y >= crotch && y < seat && !frames.at(y).is_some_and(|l| l.star) {
            out = out.max(y);
        }
    }
    out
}

// =================================================================================================
// The landmarks

/// The trunk's landmarks on our body, heights from the floor in metres (T.1; 2.2, the fit, steps
/// 1 and 4; ruling 6x(a)-(b)): the crotch and the armpit found on the figure by the looking tool's
/// rules, the seat (the cage's row), the waist (read from the survey, between its floors), the
/// navel's and the chest's rows, `y_s` (where the lower fade begins) and `upper_fade` (where the
/// upper fade begins: at or above `chest`, lengthened downward by bisection when the fade's kink
/// asks for it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrunkLandmarks {
    /// By the tool's rule: the lowest level whose largest loop holds the midline.
    pub crotch: f64,
    /// The cage's `y_seat` (the buttock's height, floored at the crotch + 0.042 `s_h`).
    pub seat: f64,
    /// The waist (the narrowest level): midway between the survey's tenth rib and iliac crest
    /// heights, through the same `posed_y` and `trunk_y` as the rows, held between its floors.
    pub waist: f64,
    /// By the tool's rule: the highest level at which both arms are apart from the trunk.
    pub armpit: f64,
    /// The cage's `y_waist` (`waist_height_omphalion`, row 4): the navel.
    pub navel: f64,
    /// The cage's `y_chest` (row 7).
    pub chest: f64,
    /// `y_s`: the lowest level above which every cut (0.5 mm grid and taken vertices' own heights)
    /// up to the seat is star-shaped.
    pub star_from: f64,
    /// Where the upper fade starts: defaults to [`upper_fade_from`], and may move downward toward
    /// `chest` (never below `chest`) when the upper fade's kink exceeds [`KINK_LIMIT_DEG`].
    pub upper_fade: f64,
    /// The waist before its floors (the rib's and the crest's mean), and which floor holds it, if
    /// one does.
    pub waist_unfloored: f64,
    pub waist_floor: Option<&'static str>,
    /// The body's stature, metres (the upper fade's unit).
    pub stature: f64,
    /// For comparison only: the cage's crotch row (`y_crotch`), its armpit row (`y_axilla`, row
    /// 8) and the lowest vertex of the arm's first ring as subdivided.
    pub crotch_cage: f64,
    pub armpit_cage: f64,
    pub arm_ring_low: f64,
    /// The body's axis by the looking tool's rule, `(y, z)` at the ankles and at the head, metres:
    /// the line the table's `beta` divides the depth about (2.2, the fit, step 2). Read by the
    /// traced function only.
    pub axis_ankles: [f64; 2],
    pub axis_head: [f64; 2],
}

impl TrunkLandmarks {
    /// Where the body's axis lies front to back at the height `y`.
    pub fn axis_z(&self, y: f64) -> f64 {
        let (a, h) = (self.axis_ankles, self.axis_head);
        a[1] + (y - a[0]) * (h[1] - a[1]) / (h[0] - a[0])
    }
    /// The four region ends from the lowest.
    pub fn ends(&self) -> [f64; 4] {
        [self.crotch, self.seat, self.waist, self.armpit]
    }
    /// Whether the crotch, `y_s`, the seat, the navel, the waist and the armpit rise in that
    /// order (`y_s` may be the crotch itself), the chest's row lies between the navel and the
    /// armpit, and `upper_fade` lies in `[chest, armpit)`.
    pub fn in_order(&self) -> bool {
        self.crotch <= self.star_from
            && self.star_from < self.seat
            && self.seat < self.navel
            && self.navel < self.waist
            && self.waist < self.armpit
            && self.navel < self.chest
            && self.chest <= self.upper_fade
            && self.upper_fade < self.armpit
    }
    /// Each region's length, metres.
    pub fn region_lengths(&self) -> [f64; 3] {
        let e = self.ends();
        [e[1] - e[0], e[2] - e[1], e[3] - e[2]]
    }
}

/// The landmarks and taken vertices of `man`'s figure (`pos`, cut through `frames`): the crotch
/// and the armpit by the tool's rules, the taken vertices by connection between those two levels,
/// `y_s` over the 0.5 mm cuts and every taken vertex's own height under the seat (ruling 6x(a)),
/// the rows from the cage's heights, the waist from the survey, and the default `upper_fade`;
/// `arm_ring` (the arm's first ring as subdivided) for comparison only.
#[allow(clippy::too_many_arguments, reason = "landmarks needs the body, skeleton, cage, frame cache, mesh topology and arm rings")]
pub(super) fn landmarks(
    man: &Homo,
    sk: &MorphedSkeleton,
    h: &CageHeights,
    frames: &mut Frames,
    pos: &[D3],
    rings: &[Ring],
    nbrs: &[Vec<usize>],
    arm_ring: &[usize],
    arm_barrier: &[usize],
) -> Result<(TrunkLandmarks, Vec<usize>), TruncusError> {
    let body = man.body();
    let (floor, s) = floor_and_stature(pos);
    let (crotch, armpit) = anchors(&frames.sec, floor, s)?;
    let axis = body_axis(pos, frames.sec.tris)?;
    let start = start_of(pos, rings, crotch, armpit)?;
    let taken_ids = taken(pos, nbrs, crotch, armpit, start, arm_barrier);
    // `posed_y` and `trunk_y` as `build_half_body` takes every row's height.
    let at = |name: &'static str| -> Result<f64, TruncusError> {
        let mm = body.dimension(name).ok_or(TruncusError::Dimension { name })?;
        Ok(sk.trunk_y(mm / 1000.0 - man.drop))
    };
    let waist_unfloored = 0.5 * (at("tenth_rib_height")? + at("iliocristale_height")?);
    let (lo, hi) = (h.navel + WAIST_OVER_NAVEL * h.s_h, armpit - WAIST_UNDER_ARMPIT * h.s_h);
    let (waist, waist_floor) = if waist_unfloored < lo {
        (lo, Some("navel"))
    } else if waist_unfloored > hi {
        (hi, Some("armpit"))
    } else {
        (waist_unfloored, None)
    };
    let stature = body.stature();
    let y_s = star_from(frames, crotch, h.seat, taken_ids.iter().map(|&v| pos[v][1]));
    let marks = TrunkLandmarks {
        crotch,
        seat: h.seat,
        waist,
        armpit,
        navel: h.navel,
        chest: h.chest,
        star_from: y_s,
        upper_fade: upper_fade_default(h.chest, armpit, stature),
        waist_unfloored,
        waist_floor,
        stature,
        crotch_cage: h.crotch,
        armpit_cage: h.armpit,
        arm_ring_low: arm_ring.iter().map(|&i| pos[i][1]).fold(f64::MAX, f64::min),
        axis_ankles: axis.ankles,
        axis_head: axis.head,
    };
    if !marks.in_order() {
        return Err(TruncusError::Order { ends: [marks.crotch, marks.star_from, marks.seat, marks.navel, marks.waist, marks.armpit], chest: marks.chest });
    }
    Ok((marks, taken_ids))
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
/// the crotch or above the armpit (the fourth builder's piecewise address; the sixth builder's
/// landmark map replaces it).
pub(super) fn region_of(y: f64, marks: &TrunkLandmarks) -> Option<(Region, f64)> {
    let h = marks.ends();
    if y < h[0] || y > h[3] {
        return None;
    }
    let i = (0..3).find(|&i| y < h[i + 1]).unwrap_or(2);
    Some((Region::ALL[i], (y - h[i]) / (h[i + 1] - h[i])))
}

// =================================================================================================
// Which vertices (2.2, the fit, step 1a, "by connection"; review 5, D5)

/// Each vertex's neighbours over the triangles' edges, in rising order.
pub(super) fn neighbours(n: usize, tris: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            out[a].push(b);
            out[b].push(a);
        }
    }
    for v in &mut out {
        v.sort_unstable();
        v.dedup();
    }
    out
}

/// The vertices the stage moves, in rising order: from `start` (a vertex of the trunk on the
/// midline), spread over the triangles' edges whose two ends both lie strictly between the
/// crotch's level and the armpit's, stopping at `arm_barrier` (both arms' root rings are taken
/// where between the levels, but the walk never crosses them out onto the arm tubes on short or
/// narrow-shouldered bodies whose armpit lies above the elbow or forearm).
pub(super) fn taken(pos: &[D3], nbrs: &[Vec<usize>], crotch: f64, armpit: f64, start: usize, arm_barrier: &[usize]) -> Vec<usize> {
    let inside = |v: usize| crotch < pos[v][1] && pos[v][1] < armpit;
    if !inside(start) {
        return Vec::new();
    }
    let mut is_arm = vec![false; pos.len()];
    for &v in arm_barrier {
        if v < is_arm.len() {
            is_arm[v] = true;
        }
    }
    let mut seen = vec![false; pos.len()];
    seen[start] = true;
    let mut queue = VecDeque::from([start]);
    while let Some(u) = queue.pop_front() {
        for &v in &nbrs[u] {
            if !seen[v] && inside(v) {
                seen[v] = true;
                if !is_arm[v] {
                    queue.push_back(v);
                }
            }
        }
    }
    (0..pos.len()).filter(|&v| seen[v]).collect()
}

/// The start of [`taken`]: the front's midline vertex of the ring nearest the middle height
/// between the crotch and the armpit.
pub(super) fn start_of(pos: &[D3], rings: &[Ring], crotch: f64, armpit: f64) -> Result<usize, TruncusError> {
    let mid = 0.5 * (crotch + armpit);
    rings
        .iter()
        .map(|r| r.ids[0])
        .filter(|&v| crotch < pos[v][1] && pos[v][1] < armpit)
        .min_by(|&a, &b| (pos[a][1] - mid).abs().total_cmp(&(pos[b][1] - mid).abs()).then(a.cmp(&b)))
        .ok_or(TruncusError::NoStart { crotch_m: crotch, armpit_m: armpit })
}

/// What the taken vertices are, counted for the printout (each in the first kind it is of).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrunkCounts {
    /// All taken; of them, off the trunk's closed rings.
    pub taken: usize,
    pub off_rings: usize,
    /// On the legs' seam row (row 0) and on the chest's row (row 7).
    pub seam_row: usize,
    pub chest_row: usize,
    /// On either arm's first ring, or whose greatest skin weight is an upper arm's.
    pub arm_root: usize,
    /// Whose greatest skin weight is a thigh's (the legs' tops above the crotch's level).
    pub legs: usize,
    /// Off the rings and none of the above.
    pub other: usize,
}

/// The kinds of the taken vertices (the skin weights are read for this count only).
pub(super) fn counts(mesh: &BodyQuadMesh, taken: &[usize], rings: &[Ring], seam: &[usize], chest: &[usize], arms: &[usize]) -> TrunkCounts {
    let mut kind = vec![0u8; mesh.verts.len()];
    for &v in arms {
        kind[v] = 4;
    }
    for &v in chest {
        kind[v] = 3;
    }
    for &v in seam {
        kind[v] = 2;
    }
    for r in rings {
        for &v in &r.ids {
            kind[v] = 1;
        }
    }
    let mut c = TrunkCounts { taken: taken.len(), ..TrunkCounts::default() };
    for &v in taken {
        let top = mesh.verts[v].weights.iter().enumerate().fold((0usize, f64::MIN), |best, (i, &w)| if w > best.1 { (i, w) } else { best }).0;
        let bone = u8::try_from(top).unwrap_or(0);
        match kind[v] {
            1 => {}
            2 => c.seam_row += 1,
            3 => c.chest_row += 1,
            4 => c.arm_root += 1,
            _ if bone == BONE_UPPERARM_L || bone == BONE_UPPERARM_R => c.arm_root += 1,
            _ if bone == BONE_THIGH_L || bone == BONE_THIGH_R => c.legs += 1,
            _ => c.other += 1,
        }
        if kind[v] != 1 {
            c.off_rings += 1;
        }
    }
    c
}

// =================================================================================================
// The function's side, the weights and the warp (2.2, the fit, steps 1a and 4)

/// A surface function's level at a height: its box (half-breadth `b`, half-depth `d`, middle
/// `(0, zc)`) and its whole loop in that box's units, in order round. The stage takes the loop's
/// hull `H_f` and how far the loop lies inside it, `delta_f`, from it.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceLevel {
    pub b: f64,
    pub d: f64,
    pub zc: f64,
    pub pts: Vec<[f64; 2]>,
}

/// A surface for the trunk (the sixth builder implements it for the traced table): its level at
/// the height `y` on the body whose landmarks are `marks`, or `None` where it has none (the stage
/// then leaves that vertex where it is).
pub trait TrunkSurface {
    fn level(&self, y: f64, marks: &TrunkLandmarks) -> Option<SurfaceLevel>;
}

/// Which surface the trunk's stage lays the trunk on.
#[derive(Clone, Copy)]
pub enum TrunkFunction<'a> {
    /// The present loop in the present box: laying on it moves nothing, to the bit, at any
    /// weight. The stage's round trip.
    Present,
    /// An ellipse in a box that is not the present one: breadth times 1.10, depth times 0.92, the
    /// middle 10 mm forward (the first test surface of 2.2, the fit, step 6).
    ShiftedEllipse,
    /// The same box, with the ellipse as its hull and the present inside kept (`delta_f =
    /// delta_p`): the second test surface.
    ShiftedEllipseInsideKept,
    /// A surface given.
    Surface(&'a dyn TrunkSurface),
}

/// Default start of the upper fade (2.2, the fit, step 4; ruling 6x(b), point 2): the higher of
/// the chest's row and [`UPPER_FADE_UNDER_ARMPIT`] of stature under the armpit, no higher than
/// [`UPPER_FADE_LEAST_UNDER_ARMPIT`] under it, and never below `chest` (so the chest's row stays
/// at weight 1).
pub(super) fn upper_fade_default(chest: f64, armpit: f64, stature: f64) -> f64 {
    chest
        .max(armpit - UPPER_FADE_UNDER_ARMPIT * stature)
        .min(armpit - UPPER_FADE_LEAST_UNDER_ARMPIT * stature)
        .max(chest)
}

/// Where the upper fade starts before any kink-driven lengthening (2.2, the fit, step 4).
pub(super) fn upper_fade_from(marks: &TrunkLandmarks) -> f64 {
    upper_fade_default(marks.chest, marks.armpit, marks.stature)
}

/// The weight `w` a vertex at `y` is laid with (2.2, the fit, step 4; one weight for the hull and
/// the inside, `u = w`; ruling 6x(b), point 2): 0 up to `y_s`, a smooth step to 1 at the seat, 1
/// through the seat, navel and chest up to `marks.upper_fade`, a smooth step to 0 at the armpit,
/// 0 above.
pub(super) fn weight(y: f64, marks: &TrunkLandmarks) -> f64 {
    if y <= marks.star_from || y >= marks.armpit {
        return 0.0;
    }
    if y < marks.seat {
        return smoothstep_f64(marks.star_from, marks.seat, y);
    }
    let top = marks.upper_fade;
    if y <= top {
        1.0
    } else {
        1.0 - smoothstep_f64(top, marks.armpit, y)
    }
}

/// The kink (degrees) the weight function `w` leaves at height `y` for a full-weight move `m_full`
/// (metres) on a mesh whose rows are spaced `h` (metres) apart (ruling 6x(b), point 1):
/// `M |w(y + H) - 2 w(y) + w(y - H)| / H`, converted to degrees.
pub(super) fn kink_deg(m_full: f64, y: f64, h: f64, w: impl Fn(f64) -> f64) -> f64 {
    if !(h > 0.0 && m_full > 0.0) {
        return 0.0;
    }
    let d2 = (w(y + h) - 2.0 * w(y) + w(y - h)).abs();
    (m_full * d2 / h) * (180.0 / dmath::PI)
}

/// Exact weight-induced kink (degrees) at height `y` with row spacing `h` when the full-weight
/// move `m(y)` varies along line `k`:
/// `|(w(y + h) - w(y)) * m(y + h) - (w(y) - w(y - h)) * m(y - h)| / h` (radians to degrees).
/// Reduces identically to [`kink_deg`] when `m` is constant across `[y - h, y + h]`, and is zero
/// wherever `w` is constant across `[y - h, y + h]`.
fn kink_deg_profile(profile: &[(f64, f64)], y: f64, h: f64, w: impl Fn(f64) -> f64) -> f64 {
    if h <= 0.0 || !h.is_finite() || profile.is_empty() {
        return 0.0;
    }
    let wy = w(y);
    let dw_hi = w(y + h) - wy;
    let dw_lo = wy - w(y - h);
    if dw_hi == 0.0 && dw_lo == 0.0 {
        return 0.0;
    }
    let m_hi = move_at(profile, y + h);
    let m_lo = move_at(profile, y - h);
    let d2 = (dw_hi * m_hi - dw_lo * m_lo).abs();
    (d2 / h) * (180.0 / dmath::PI)
}

/// A named warning raised by the trunk's stage when a fade limit binds while its worst kink still
/// exceeds [`KINK_LIMIT_DEG`] (ruling 6x(b), point 4). Not a refusal: the figure builds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrunkWarning {
    /// Which fade: `"lower"` or `"upper"`.
    pub fade: &'static str,
    /// Where the worst kink sits: `"y_s"`, `"the seat's row"`, `"the chest's row"`,
    /// `"the upper fade's start"`, or `"the armpit"`.
    pub place: &'static str,
    /// Which side of the body: `"front"`, `"left side"`, `"back"`, or `"right side"`.
    pub side: &'static str,
    /// Height of the worst kink, metres.
    pub y_m: f64,
    /// Angle on the 24-line grid (`0, 15, .., 345`), degrees from the front toward the left.
    pub angle_deg: f64,
    /// Measured kink at that row and line, degrees.
    pub kink_deg: f64,
}

impl fmt::Display for TrunkWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the trunk's {} end: a kink of {:.1} degrees at {}, at the {} (y {:.1} mm, {:.0} deg)",
            self.fade,
            self.kink_deg,
            self.place,
            self.side,
            self.y_m * 1e3,
            self.angle_deg
        )
    }
}

/// Which of the 24 lines (`0..24`, centered at `k * 15 deg`) an angle `theta` in `[0, 2*pi)` falls on.
fn line_of_angle(theta: f64) -> usize {
    let step = dmath::PI / 12.0;
    let k = dmath::floor_f64((theta + 0.5 * step) / step);
    if k >= 0.0 { (k as usize) % KINK_LINES } else { 0 }
}

/// Angular distance between `theta` and line `k`'s angle `k * pi / 12`, radians in `[0, pi]`.
fn angle_dist(theta: f64, k: usize) -> f64 {
    let th_k = k as f64 * (dmath::PI / 12.0);
    let d = (theta - th_k).abs();
    d.min(2.0 * dmath::PI - d)
}

/// Side name for an angle in degrees from the front (`0`) toward the left (`90`), back (`180`), right (`270`).
fn side_name(angle_deg: f64) -> &'static str {
    if angle_deg <= 45.0 || angle_deg >= 315.0 {
        "front"
    } else if angle_deg < 135.0 {
        "left side"
    } else if angle_deg <= 225.0 {
        "back"
    } else {
        "right side"
    }
}

/// Place label for a kink inside a fade.
fn place_name(fade: &'static str, y: f64, marks: &TrunkLandmarks) -> &'static str {
    if fade == "lower" {
        if (y - marks.star_from).abs() <= (marks.seat - y).abs() { "y_s" } else { "the seat's row" }
    } else if (y - marks.upper_fade).abs() <= (marks.armpit - y).abs() {
        if (marks.upper_fade - marks.chest).abs() < 1e-4 { "the chest's row" } else { "the upper fade's start" }
    } else {
        "the armpit"
    }
}

/// Sorted row heights of the trunk mesh, from the legs' seam row through the rings and chest row
/// up to the cage's armpit row (subdivided `2^level` times above the chest).
fn row_heights(pos: &[D3], seam: &[usize], rings: &[Ring], chest: &[usize], armpit_cage: f64, level: u32) -> Vec<f64> {
    let mean_y = |ids: &[usize]| ids.iter().map(|&i| pos[i][1]).sum::<f64>() / ids.len().max(1) as f64;
    let mut ys = Vec::with_capacity(rings.len() + 2 + (1usize << level));
    if !seam.is_empty() {
        ys.push(mean_y(seam));
    }
    for r in rings {
        ys.push(mean_y(&r.ids));
    }
    let y_chest = if !chest.is_empty() {
        let c = mean_y(chest);
        ys.push(c);
        c
    } else {
        ys.last().copied().unwrap_or(0.0)
    };
    let n = 1usize << level;
    if armpit_cage > y_chest {
        let step = (armpit_cage - y_chest) / n as f64;
        for j in 1..=n {
            ys.push(y_chest + step * j as f64);
        }
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    ys
}

/// Local vertical row spacing `H` at height `y` from the sorted row heights `row_ys`.
fn row_spacing(row_ys: &[f64], y: f64) -> f64 {
    if row_ys.len() < 2 {
        return 0.01;
    }
    let idx = row_ys.partition_point(|&yr| yr < y);
    if idx == 0 {
        row_ys[1] - row_ys[0]
    } else if idx >= row_ys.len() {
        row_ys[row_ys.len() - 1] - row_ys[row_ys.len() - 2]
    } else {
        row_ys[idx] - row_ys[idx - 1]
    }
}

/// Per-line `(y, full_move_m)` profiles across the 24 lines, built directly from the full-weight
/// warp (zero new cuts). Clusters vertices within 1.5 mm in height on the same line (keeping the
/// vertex closest in angle to `k * 15 deg`).
fn line_profiles(pos: &[D3], full_laid: &[Laid]) -> [Vec<(f64, f64)>; KINK_LINES] {
    let mut raw: [Vec<(f64, f64, f64)>; KINK_LINES] = std::array::from_fn(|_| Vec::new());
    for l in full_laid {
        if !(l.w > 0.0 && l.theta.is_finite()) {
            continue;
        }
        let k = line_of_angle(l.theta);
        let p = pos[l.vid];
        let mv = ((l.to[0] - p[0]) * (l.to[0] - p[0]) + (l.to[2] - p[2]) * (l.to[2] - p[2])).sqrt();
        raw[k].push((l.y, angle_dist(l.theta, k), mv));
    }
    let mut out: [Vec<(f64, f64)>; KINK_LINES] = std::array::from_fn(|_| Vec::new());
    for k in 0..KINK_LINES {
        raw[k].sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut i = 0;
        while i < raw[k].len() {
            let y0 = raw[k][i].0;
            let mut best = raw[k][i];
            let mut j = i + 1;
            while j < raw[k].len() && raw[k][j].0 - y0 <= 0.0015 {
                if raw[k][j].1 < best.1 {
                    best = raw[k][j];
                }
                j += 1;
            }
            out[k].push((best.0, best.2));
            i = j;
        }
    }
    out
}

/// Interpolates the full move `M` at height `y` along one line's sorted `(y, m)` profile.
fn move_at(profile: &[(f64, f64)], y: f64) -> f64 {
    if profile.is_empty() {
        return 0.0;
    }
    let idx = profile.partition_point(|&(py, _)| py < y);
    if idx == 0 {
        profile[0].1
    } else if idx >= profile.len() {
        profile[profile.len() - 1].1
    } else {
        let (y0, m0) = profile[idx - 1];
        let (y1, m1) = profile[idx];
        let dy = y1 - y0;
        if dy <= 1e-12 {
            0.5 * (m0 + m1)
        } else {
            let t = (y - y0) / dy;
            m0 + t * (m1 - m0)
        }
    }
}

/// Local vertical row spacing `H` at height `y` on line `k`: at least the ring-mean spacing
/// `row_spacing(row_ys, y)`, and at least the vertical span of any trunk triangle crossing `y` on
/// line `k` (via `sec.spanning(y)`, zero new cuts). This captures stretched groin/hip facets
/// whose height exceeds the ring mean while remaining equal to the ring spacing on regular rows.
fn line_row_spacing(
    sec: &Sections<'_>,
    taken_mask: &[bool],
    theta_of: &[f64],
    row_ys: &[f64],
    y: f64,
    k: usize,
) -> f64 {
    let mut h = row_spacing(row_ys, y);
    for ti in sec.spanning(y) {
        let t = sec.tris[ti];
        if !(taken_mask[t[0]] || taken_mask[t[1]] || taken_mask[t[2]]) {
            continue;
        }
        let on_line = t.iter().any(|&v| {
            let th = theta_of[v];
            th.is_finite() && line_of_angle(th) == k
        });
        if on_line {
            h = h.max(sec.span[ti][1] - sec.span[ti][0]);
        }
    }
    h
}

/// Worst kink found in a fade: `(kink_deg, y_m, line_k)`.
#[derive(Clone, Copy, Debug)]
struct WorstKink {
    kink_deg: f64,
    y_m: f64,
    line: usize,
}

/// Precomputed row grid, spanning-triangle index, and per-line full-move profiles for fade kink
/// evaluation (zero new cuts).
struct FadeContext<'a> {
    sec: &'a Sections<'a>,
    row_ys: Vec<f64>,
    row_h: Vec<[f64; KINK_LINES]>,
    taken_mask: Vec<bool>,
    theta_of: Vec<f64>,
    profiles: [Vec<(f64, f64)>; KINK_LINES],
}

impl<'a> FadeContext<'a> {
    fn build(sec: &'a Sections<'a>, pos: &[D3], full_laid: &[Laid], row_ys: Vec<f64>) -> Self {
        let mut taken_mask = vec![false; pos.len()];
        let mut theta_of = vec![f64::NAN; pos.len()];
        for l in full_laid {
            taken_mask[l.vid] = true;
            theta_of[l.vid] = l.theta;
        }
        let mut row_h = Vec::with_capacity(row_ys.len());
        for &yr in &row_ys {
            let mut hs = [0.0f64; KINK_LINES];
            for (k, slot) in hs.iter_mut().enumerate() {
                *slot = line_row_spacing(sec, &taken_mask, &theta_of, &row_ys, yr, k);
            }
            row_h.push(hs);
        }
        let profiles = line_profiles(pos, full_laid);
        FadeContext { sec, row_ys, row_h, taken_mask, theta_of, profiles }
    }

    fn spacing_at(&self, y: f64, k: usize) -> f64 {
        line_row_spacing(self.sec, &self.taken_mask, &self.theta_of, &self.row_ys, y, k)
    }

    /// Worst kink across all rows in `[lo - H, hi + H]` (plus `lo` and `hi`) on the 24 lines for
    /// the weight function `w`.
    fn worst_fade_kink(&self, lo: f64, hi: f64, w: impl Fn(f64) -> f64) -> WorstKink {
        let mut best = WorstKink { kink_deg: 0.0, y_m: lo, line: 0 };
        for (k, prof) in self.profiles.iter().enumerate() {
            for &e in &[lo, hi] {
                let h = self.spacing_at(e, k);
                let kd = kink_deg_profile(prof, e, h, &w);
                if kd > best.kink_deg {
                    best = WorstKink { kink_deg: kd, y_m: e, line: k };
                }
            }
            for (ri, &yr) in self.row_ys.iter().enumerate() {
                let h = self.row_h[ri][k];
                if yr > lo - h && yr < hi + h {
                    let kd = kink_deg_profile(prof, yr, h, &w);
                    if kd > best.kink_deg {
                        best = WorstKink { kink_deg: kd, y_m: yr, line: k };
                    }
                }
            }
        }
        best
    }

    /// The stage's measured kink at end `e` on line `k`: the greatest of the kink at `e` and at the
    /// figure rows within one local row spacing `H` of `e`.
    fn kink_at_end(&self, e: f64, k: usize, marks: &TrunkLandmarks) -> f64 {
        let w = |y: f64| weight(y, marks);
        let h_e = self.spacing_at(e, k);
        let mut best = kink_deg_profile(&self.profiles[k], e, h_e, w);
        for (ri, &yr) in self.row_ys.iter().enumerate() {
            let h = self.row_h[ri][k];
            if (yr - e).abs() <= h.max(h_e) {
                best = best.max(kink_deg_profile(&self.profiles[k], yr, h, w));
            }
        }
        best
    }
}

/// Ruling 6x(b) points 2–4: measures fade kinks from the full-weight moves (no new cuts),
/// lengthens the upper fade downward by bisection inside `[chest, upper_fade_default]` when its
/// worst kink exceeds [`KINK_LIMIT_DEG`], records named [`TrunkWarning`]s where a limit binds,
/// and returns the per-line measured kinks at `[y_s, seat, chest, upper_fade, armpit]`.
fn fit_fades(
    sec: &Sections<'_>,
    pos: &[D3],
    full_laid: &[Laid],
    row_ys: Vec<f64>,
    marks: &mut TrunkLandmarks,
) -> (Vec<TrunkWarning>, [[f64; KINK_LINES]; 5]) {
    let ctx = FadeContext::build(sec, pos, full_laid, row_ys);
    let mut warnings = Vec::new();

    // Lower fade: `[y_s, seat]`. Cannot cross `seat` (point 2) or `y_s` (6x(a)), so no room.
    let lower_w = |y: f64| {
        if y <= marks.star_from {
            0.0
        } else if y >= marks.seat {
            1.0
        } else {
            smoothstep_f64(marks.star_from, marks.seat, y)
        }
    };
    let lower = ctx.worst_fade_kink(marks.star_from, marks.seat, lower_w);
    if lower.kink_deg > KINK_LIMIT_DEG {
        let angle_deg = lower.line as f64 * 15.0;
        warnings.push(TrunkWarning {
            fade: "lower",
            place: place_name("lower", lower.y_m, marks),
            side: side_name(angle_deg),
            y_m: lower.y_m,
            angle_deg,
            kink_deg: lower.kink_deg,
        });
    }

    // Upper fade: `[upper_fade, armpit]`. May lengthen downward toward `chest` (never below it).
    let upper_for = |top: f64| -> WorstKink {
        let armpit = marks.armpit;
        ctx.worst_fade_kink(top, armpit, move |y| {
            if y <= top {
                1.0
            } else if y >= armpit {
                0.0
            } else {
                1.0 - smoothstep_f64(top, armpit, y)
            }
        })
    };
    let top0 = marks.upper_fade;
    let mut upper = upper_for(top0);
    if upper.kink_deg > KINK_LIMIT_DEG {
        if marks.chest < top0 {
            let at_chest = upper_for(marks.chest);
            if at_chest.kink_deg > KINK_LIMIT_DEG {
                marks.upper_fade = marks.chest;
                upper = at_chest;
            } else {
                let tol = BISECT * marks.stature;
                let (mut ok, mut over) = (marks.chest, top0);
                for _ in 0..64 {
                    if over - ok <= tol {
                        break;
                    }
                    let mid = 0.5 * (ok + over);
                    if mid <= ok || mid >= over || !mid.is_finite() {
                        break;
                    }
                    if upper_for(mid).kink_deg <= KINK_LIMIT_DEG {
                        ok = mid;
                    } else {
                        over = mid;
                    }
                }
                marks.upper_fade = ok;
                upper = upper_for(ok);
            }
        }
        if upper.kink_deg > KINK_LIMIT_DEG {
            let angle_deg = upper.line as f64 * 15.0;
            warnings.push(TrunkWarning {
                fade: "upper",
                place: place_name("upper", upper.y_m, marks),
                side: side_name(angle_deg),
                y_m: upper.y_m,
                angle_deg,
                kink_deg: upper.kink_deg,
            });
        }
    }

    let ends = [marks.star_from, marks.seat, marks.chest, marks.upper_fade, marks.armpit];
    let mut end_kinks = [[0.0f64; KINK_LINES]; 5];
    for (ei, &e) in ends.iter().enumerate() {
        for (k, slot) in end_kinks[ei].iter_mut().enumerate() {
            *slot = ctx.kink_at_end(e, k, marks);
        }
    }
    (warnings, end_kinks)
}

/// The weights the stage lays with: the fades', or 1 everywhere (the round trip's test).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Weighting {
    Fades,
    One,
}

/// One taken vertex as the warp read and laid it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Laid {
    pub(super) vid: usize,
    pub(super) y: f64,
    /// Its weight (0: skipped, not moved).
    pub(super) w: f64,
    /// Its place in the present frame: angle and radius; `R_p`, `H_p` at that angle; whether the
    /// cut is star-shaped. `NaN` where no frame or no outline was read.
    pub(super) theta: f64,
    pub(super) r: f64,
    pub(super) r_p: f64,
    pub(super) h_p: f64,
    pub(super) star: bool,
    /// The target outline at its angle, in the target box's units, and the target box `(b, d, zc)`.
    pub(super) t: f64,
    pub(super) target_box: [f64; 3],
    /// Where it goes (its height unchanged).
    pub(super) to: D3,
}

/// The function's box and `(H_f, delta_f)` at a height and an angle.
struct FunctionAt {
    bx: [f64; 3],
    h_f: f64,
    delta_f: f64,
}

/// A [`SurfaceLevel`] with its hull, as the warp reads it.
struct SurfaceFrame {
    level: SurfaceLevel,
    hull: Vec<[f64; 2]>,
}

/// The warp (2.2, the fit, step 1a): every taken vertex with a weight above 0 goes from `q` to
/// `q + q (T - R_p) / R_p`, placed in the target box, its height unchanged; `T - R_p` is formed as
/// written, `w (H_f - H_p)` plus the inside's difference, so that where the function is the present
/// the move is nothing to the bit. Every target is computed from the positions before any is moved.
pub(super) fn warp(frames: &mut Frames, pos: &[D3], on_midline: &[bool], taken: &[usize], marks: &TrunkLandmarks, f: TrunkFunction<'_>, weighting: Weighting) -> Vec<Laid> {
    let mut surfaces: BTreeMap<u64, Option<SurfaceFrame>> = BTreeMap::new();
    warp_cached(frames, &mut surfaces, pos, on_midline, taken, marks, f, weighting)
}

#[allow(clippy::too_many_arguments, reason = "internal warp helper sharing the surface frame cache across full-move and weighted passes")]
fn warp_cached(
    frames: &mut Frames,
    surfaces: &mut BTreeMap<u64, Option<SurfaceFrame>>,
    pos: &[D3],
    on_midline: &[bool],
    taken: &[usize],
    marks: &TrunkLandmarks,
    f: TrunkFunction<'_>,
    weighting: Weighting,
) -> Vec<Laid> {
    let mut out = Vec::with_capacity(taken.len());
    for &vid in taken {
        let p = pos[vid];
        let y = p[1];
        let w = match weighting {
            Weighting::Fades => weight(y, marks),
            Weighting::One => 1.0,
        };
        let mut laid = Laid { vid, y, w, theta: f64::NAN, r: f64::NAN, r_p: f64::NAN, h_p: f64::NAN, star: false, t: f64::NAN, target_box: [f64::NAN; 3], to: p };
        let Some(lv) = frames.at(y) else {
            laid.w = 0.0;
            out.push(laid);
            continue;
        };
        let q = lv.place(p[0], p[2]);
        let theta = angle(q);
        laid.theta = theta;
        laid.r = (q[0] * q[0] + q[1] * q[1]).sqrt();
        laid.star = lv.star;
        let (Some(r_p), Some(h_p)) = (lv.outline(theta), lv.hull_at(theta)) else {
            laid.w = 0.0;
            out.push(laid);
            continue;
        };
        laid.r_p = r_p;
        laid.h_p = h_p;
        let delta_p = (h_p - r_p).max(0.0);
        let (b, d, zc) = (lv.b, lv.d, lv.zc);
        if w == 0.0 {
            // A vertex whose weight is 0 is skipped: "no move" is exact to the bit.
            out.push(laid);
            continue;
        }
        let fa = match f {
            TrunkFunction::Present => FunctionAt { bx: [b, d, zc], h_f: h_p, delta_f: delta_p },
            TrunkFunction::ShiftedEllipse => FunctionAt { bx: [SHIFT_BREADTH * b, SHIFT_DEPTH * d, zc + SHIFT_FORWARD], h_f: 1.0, delta_f: 0.0 },
            TrunkFunction::ShiftedEllipseInsideKept => FunctionAt { bx: [SHIFT_BREADTH * b, SHIFT_DEPTH * d, zc + SHIFT_FORWARD], h_f: 1.0, delta_f: delta_p },
            TrunkFunction::Surface(s) => {
                let frame = surfaces.entry(y.to_bits()).or_insert_with(|| {
                    s.level(y, marks).filter(|l| l.b > 0.0 && l.d > 0.0 && l.pts.len() >= 3).map(|level| {
                        let hull = convex_hull(&level.pts);
                        SurfaceFrame { level, hull }
                    })
                });
                let at = frame.as_ref().and_then(|fr| {
                    let rho = outermost(&fr.level.pts, theta)?;
                    let h_f = outermost(&fr.hull, theta)?;
                    Some(FunctionAt { bx: [fr.level.b, fr.level.d, fr.level.zc], h_f, delta_f: (h_f - rho).max(0.0) })
                });
                let Some(at) = at else {
                    laid.w = 0.0;
                    out.push(laid);
                    continue;
                };
                at
            }
        };
        let u = w;
        // The target box, `(1 - w)(b_p, d_p, z_p) + w (B, D, Z)`, as the present one and its
        // change, so that a box that does not change is the present one to the bit.
        let (db, dd, dz) = (w * (fa.bx[0] - b), w * (fa.bx[1] - d), w * (fa.bx[2] - zc));
        let (bt, dt, zt) = (b + db, d + dd, zc + dz);
        let (s_p, s_f, s_t) = (unit_length(b, d, theta), unit_length(fa.bx[0], fa.bx[1], theta), unit_length(bt, dt, theta));
        // T - R_p = w (H_f - H_p) + delta_p - ((1 - u) delta_p s_p + u delta_f s_F) / s_T, with the
        // inside's part gathered over s_T: what lies inside the hull is carried in millimetres.
        let t_less_r = w * (fa.h_f - h_p) + ((1.0 - u) * delta_p * (s_t - s_p) + u * (delta_p * s_t - fa.delta_f * s_f)) / s_t;
        let k = t_less_r / r_p;
        let qn = [q[0] + q[0] * k, q[1] + q[1] * k];
        // x' = b_T q'_x, written as x plus its change (b_p q_x is x); likewise z'.
        let mut dx = db * qn[0] + p[0] * k;
        if on_midline[vid] {
            dx = 0.0;
        }
        let dzz = dz + dd * qn[1] + (p[2] - zc) * k;
        laid.t = r_p + t_less_r;
        laid.target_box = [bt, dt, zt];
        laid.to = [p[0] + dx, y, p[2] + dzz];
        out.push(laid);
    }
    out
}

/// What the trunk's stage did.
#[derive(Clone, Debug, PartialEq)]
pub struct TrunkStats {
    /// The trunk's rings (a check), and how many are not in rising order of `theta` in the level
    /// frames of their vertices' own heights (must be 0).
    pub rings: usize,
    pub out_of_order: usize,
    /// The taken vertices by kind.
    pub counts: TrunkCounts,
    /// How many were moved (weight above 0); how many with a weight above 0 have a cut that is not
    /// star-shaped (must be 0); how many had no frame or no outline and were left.
    pub moved: usize,
    pub not_star: usize,
    pub unread: usize,
    /// How many heights were cut.
    pub cuts: usize,
    pub landmarks: TrunkLandmarks,
    /// The largest move of a vertex, metres.
    pub moved_max_m: f64,
    /// Named warnings where a fade limit bound with a kink above [`KINK_LIMIT_DEG`] (ruling 6x(b)).
    pub warnings: Vec<TrunkWarning>,
}

/// Everything the stage read, for its tests and the probe.
pub(super) struct Staged {
    pub(super) stats: TrunkStats,
    pub(super) laid: Vec<Laid>,
    pub(super) rings: Vec<Ring>,
    pub(super) tris: Vec<[usize; 3]>,
    /// Measured per-line kinks (degrees) at `[y_s, seat, chest, upper_fade, armpit]` (ruling 6x(b)).
    pub(super) end_kinks: [[f64; KINK_LINES]; 5],
}

/// Whether a ring's vertices rise in `theta`, each in the level frame of its own height.
fn ring_in_order(frames: &mut Frames, pos: &[D3], ring: &Ring) -> bool {
    let mut last = f64::NEG_INFINITY;
    for &v in &ring.ids {
        let Some(lv) = frames.at(pos[v][1]) else { return false };
        let t = angle(lv.place(pos[v][0], pos[v][2]));
        if t <= last {
            return false;
        }
        last = t;
    }
    true
}

/// The whole stage on a built figure, with the weights given: the cut's index, the rings, the
/// landmarks, the taken vertices, fade kink adjustment (when fading), then [`warp`]. Writes
/// positions only (no skin weight, no address changes).
pub(super) fn stage_with(mesh: &mut BodyQuadMesh, cage: &TrunkCage, man: &Homo, sk: &MorphedSkeleton, level: u32, f: TrunkFunction<'_>, weighting: Weighting) -> Result<Staged, TruncusError> {
    let pos: Vec<D3> = mesh.verts.iter().map(|v| v.pos).collect();
    let on_midline: Vec<bool> = mesh.verts.iter().map(|v| v.on_midline).collect();
    let tris = triangles(mesh);
    let rings = rings(mesh, cage, level)?;
    let arm = arm_ring(mesh, cage, level)?;
    let arm_r = arm_ring_r(mesh, cage, level)?;
    let seam = row_loop(mesh, cage, 0, level)?;
    let chest = row_loop(mesh, cage, cage.rows.len() - 1, level)?;
    let nbrs = neighbours(pos.len(), &tris);
    let mut frames = Frames::new(Sections::new(&pos, &tris));
    let arms: Vec<usize> = arm.iter().chain(&arm_r).copied().collect();
    let (mut marks, taken) = landmarks(man, sk, &cage.heights, &mut frames, &pos, &rings, &nbrs, &arm, &arms)?;
    let counts = counts(mesh, &taken, &rings, &seam, &chest, &arms);
    let out_of_order = rings.iter().filter(|r| !ring_in_order(&mut frames, &pos, r)).count();
    let mut surfaces: BTreeMap<u64, Option<SurfaceFrame>> = BTreeMap::new();
    let (laid, warnings, end_kinks) = match weighting {
        Weighting::One => (warp_cached(&mut frames, &mut surfaces, &pos, &on_midline, &taken, &marks, f, Weighting::One), Vec::new(), [[0.0; KINK_LINES]; 5]),
        Weighting::Fades => {
            let full_laid = warp_cached(&mut frames, &mut surfaces, &pos, &on_midline, &taken, &marks, f, Weighting::One);
            let rows = row_heights(&pos, &seam, &rings, &chest, cage.heights.armpit, level);
            let (warnings, end_kinks) = fit_fades(&frames.sec, &pos, &full_laid, rows, &mut marks);
            let laid = warp_cached(&mut frames, &mut surfaces, &pos, &on_midline, &taken, &marks, f, Weighting::Fades);
            (laid, warnings, end_kinks)
        }
    };
    let mut moved_max_m: f64 = 0.0;
    let (mut moved, mut not_star, mut unread) = (0, 0, 0);
    for l in &laid {
        if l.w > 0.0 {
            moved += 1;
            if !l.star {
                not_star += 1;
            }
        }
        if l.r_p.is_nan() {
            unread += 1;
        }
        let p = &mut mesh.verts[l.vid].pos;
        let (dx, dz) = (l.to[0] - p[0], l.to[2] - p[2]);
        moved_max_m = moved_max_m.max((dx * dx + dz * dz).sqrt());
        *p = l.to;
    }
    let stats = TrunkStats { rings: rings.len(), out_of_order, counts, moved, not_star, unread, cuts: frames.cuts(), landmarks: marks, moved_max_m, warnings };
    Ok(Staged { stats, laid, rings, tris, end_kinks })
}

/// The stage with the fades' weights (what [`super::build_with_trunk`] runs).
pub(super) fn stage(mesh: &mut BodyQuadMesh, cage: &TrunkCage, man: &Homo, sk: &MorphedSkeleton, level: u32, f: TrunkFunction<'_>) -> Result<TrunkStats, TruncusError> {
    stage_with(mesh, cage, man, sk, level, f, Weighting::Fades).map(|s| s.stats)
}

#[cfg(test)]
mod tests;
