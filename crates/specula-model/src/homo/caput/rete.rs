//! The head's grid (`rete`, a net) and its large forms (FORM_MEND 3.1 and 3.2).
//!
//! - **The grid is data.** Rows by height and columns round the head, a half built and mirrored,
//!   quads only: [`COLS`] columns a half on the head, [`ROWS`] rows from the collar to the crown.
//!   The neck's three rows keep the collar's [`HEAD_COLLAR_COLS`] columns; the head's extra
//!   columns end in the band above the throat by three-into-one reductions ([`REDUCE`]), two
//!   under the jaw and one on the nape.
//! - **A vertex's place is a function of its row and column.** Each row has a height (a function
//!   of the column) and each column an `x` on the face or an azimuth round the cranium; the point
//!   is the base surface there plus features ([`Form::at`]), all placed and sized by the named
//!   points of `facies`. No vertex is written by hand.
//! - **Base:** each height's section is an egg ([`Form::section`]): a front quarter whose
//!   squareness flattens the face into a front plane with a corner at the side, its widest point
//!   behind the face, and a rounder back quarter; the midline's profile runs through the named
//!   points of the midline.
//! - **Features** ([`Form::features`]): the nose's wedge, the brow's ridge, the socket's hollow,
//!   the cheekbone, the lips' barrel; then a fit ([`Fit`]), a smooth field that carries what is
//!   left between the form and each named point to zero at the point and to nothing 26 mm away.
//! - **The neck** keeps its measured girths; its rings sit over the spine (the neck's bone), a
//!   little forward of it and more so as it rises, so that it leans forward and the jaw and the
//!   back of the skull overhang it.
//! - **The eye, the mouth, the nostril and the ear** keep their mechanisms (rings, the closed
//!   pocket, the tags), seated on the grid's patches; the ear's plane lies back along the head.
//!
//! Every shaping amount here is an ESTIMATE of ours, set by looking at clay pictures of the head
//! (`tests/homo_head.rs`, `render_multi_angle_head_captures`) and scaled by the person's own head
//! height (`s`, 1.0 at a 230 mm head) or by named points; sizes and places are measured (the
//! landmarks and `specula-corpus`). Reference facial surface comparisons (`tabula caput`) use
//! ICT FaceKit (`generic_neutral_mesh`, USC Institute for Creative Technologies, Vision and
//! Graphics Lab; Li et al. 2020), MIT License (full notice in
//! `tools/tabula/src/forma_board/caput.rs`).

use super::*;

/// Columns a half on the head (`0` front midline .. `COLS - 1` back midline): the face's columns
/// `0..SIDE_C0`, the side's [`SIDE_N`] columns, the ring column [`RING_C`] where the face turns to
/// the side, then the cranium's by azimuth.
pub(super) const COLS: usize = 19;
/// The side's columns (FORM_MEND 3.4, the lead's ruling of 2026-12-17): between the face's last
/// column (9, through the zygion) and the ring column the side was one quad 35 to 55 mm wide on rows
/// 4 to 8 mm apart, and each row brought its own feature's depth across it to the ear as a level
/// band. Two columns stand there, placed by arc length, on one smooth surface of the side of their
/// own ([`SideSurface`]) that carries no feature. Two and not one: the neck's reductions take the
/// head's columns three into one, so a half has an even number of the head's intervals over the
/// neck's ten (`16` or `18`, never `17`).
const SIDE_C0: usize = 10;
const SIDE_N: usize = 2;
/// The ring column: the side at 99.5 % of the section's half-breadth, the ear's ring's front.
const RING_C: usize = SIDE_C0 + SIDE_N;
/// Rows from the collar (`0`) to the crown ring (`ROWS - 1`).
pub(super) const ROWS: usize = 31;
/// Rows that keep the collar's columns: the collar and mid-neck (`0` and `1`); row `2` (the
/// throat) holds [`THROAT_COLS`] columns after the first two staggered reductions, and rows `3..`
/// hold [`COLS`] columns after the second two.
const NECK_ROWS: usize = 3;
const NECK_COLS: usize = HEAD_COLLAR_COLS;
const THROAT_COLS: usize = 13;
/// The neck's column azimuths (degrees, `0` front, `180` back): the torso's own, so the collar
/// welds column to column (`forma.rs`).
const NECK_AZ: [f64; NECK_COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];
/// Staggered 3-to-1 column reductions from the collar (`10` intervals) to the head (`18`
/// intervals): one reduction on the nape (`row 1 -> row 2`, `10 -> 12` intervals, leaving at most
/// 4 poles bordering `face.neck` across both halves) and three on the submental jaw underside
/// (`row 2 -> row 3`, `12 -> 18` intervals) so no pole necklace ever stacks on the collar seam.
const REDUCE_LO: [usize; NECK_COLS - 1] = [1, 1, 1, 1, 1, 1, 1, 3, 1, 1];
const REDUCE_HI: [usize; THROAT_COLS - 1] = [1, 1, 3, 1, 3, 1, 3, 1, 1, 1, 1, 1];
/// Combined interval mapping from collar (`NECK_COLS - 1`) to head (`COLS - 1`): identical total
/// correspondence (`[1, 1, 3, 1, 3, 1, 3, 3, 1, 1]`), keeping the `0°..29°` anterior larynx
/// 100% pole-free regular quads while holding exact max valence `5 <= 5` (+0 tris).
const REDUCE: [usize; NECK_COLS - 1] = [1, 1, 3, 1, 3, 1, 3, 3, 1, 1];
/// Columns placed by `x` across the face: the face's own `0..SIDE_C0` and the ring column, the
/// eleven of [`Form::front_xs`] (its index `FRONT_COLS - 1` is the ring's).
const FRONT_COLS: usize = 11;
/// Azimuths of columns `RING_C + 1..COLS` round the cranium (degrees from the front).
const BACK_AZ: [f64; COLS - RING_C - 1] = [100.0, 116.0, 131.0, 146.0, 162.0, 180.0];

// Named rows (front heights in [`Form::row_front_y`]).
const R_THROAT: usize = 2;
const R_SUB: usize = 3;
const R_MENTON: usize = 4;
const R_POG: usize = 5;
const R_SUBLAB: usize = 7;
const R_LOWER: usize = 8;
/// The rows through the middles of the lower and the upper lip's red (between their borders and
/// the stomion): each lip a roll with a row along its fullest line.
const R_LOWER_V: usize = 9;
const R_STOM: usize = 10;
const R_UPPER_V: usize = 11;
const R_UPPER: usize = 12;
/// The row halfway from the upper lip's border to the nose's base (the philtrum).
const R_PHIL: usize = 13;
const R_SUBNAS: usize = 14;
/// Two rows under the nose's tip: the columella's front and the nostrils (a third of the way up
/// to the tip), the lobule's underside and the wings' middle (two thirds).
const R_NOS_LO: usize = 15;
const R_NOS_HI: usize = 16;
const R_TIP: usize = 17;
/// The row through the cheek's apex and the column there; the row level with the zygion.
const R_CHEEK: usize = 18;
const R_CHEEK_C: usize = 7;
const R_ZYG: usize = 19;
const R_EYE_LO: usize = 20;
const R_EYE: usize = 21;
const R_EYE_UP: usize = 22;
const R_SELLION: usize = 23;
const R_ORBIT: usize = 24;
const R_BROW: usize = 25;
/// The forehead's first row.
const R_FORE: usize = R_BROW + 1;
/// The forehead's rows, shares of the way from the glabella up to the vertex. The first step is
/// near the rows' spacing under the glabella (about a tenth) and each step is a little longer than
/// the one before: rows that went from 8 mm apart under the glabella to 16 mm over it drew a level
/// ridge across the forehead under subdivision (ESTIMATE of ours, by the turning map).
const FORE_ROWS: [f64; ROWS - R_FORE] = [0.105, 0.24, 0.41, 0.62, 0.86];
/// The front plane at the glabella (its share of the half-breadth and the squareness of its turn
/// to the side: the brow's outer end lies on it within 3 mm), and over the dome: the plane narrows to
/// `DOME_A` and its turn rounds to a circle's (2.0) by `DOME_AT` of the way up to the vertex, so
/// that the forehead curves across evenly to the crown. A plane of 0.35 with a turn of 1.6 held up
/// to the crown put the forehead's whole turn on one column each side, a stripe from the brow to the
/// crown. ESTIMATES of ours, by the turning map.
/// How far the temple's recess fades above the brow's outer end and below the zygion (m at a
/// 230 mm head; ESTIMATE of ours, by the turning map).
const TEMPLE_FADE: f64 = 0.025;
/// The brow bar's reach above and below its height (m at a 230 mm head; ESTIMATE of ours).
const BROW_BAR_W: f64 = 0.013;
const GLAB_A: f64 = 0.35;
const GLAB_PF: f64 = 1.6;
const DOME_A: f64 = 0.10;
const DOME_AT: f64 = 0.25;
/// The eye's concentric `orbicularis oculi` patch: orbital rim boundary at columns
/// `EYE_C0..=EYE_C1`, rows `EYE_R0..=EYE_R1` (a 16-vertex ring placing its four standard 5-poles
/// on the low-strain bony orbital rim `>= 12 mm` from the eyelids and canthi, with concentric
/// tarsal/lash/lid loops inside and zero irregular poles on the lash margins).
const EYE_C0: usize = 3;
const EYE_C1: usize = 7;
const EYE_R0: usize = R_ZYG;
const EYE_R1: usize = R_SELLION;
/// The mouth & sweeping nasolabial concentric patch: outer boundary at columns `0..=MOUTH_C_OUT`,
/// rows `MOUTH_R0..=MOUTH_R1` (a 16-edge half-ring placing its two quiet standard 5-poles on the
/// lateral cheek/jaw flank well outside the mouth corners, while concentric `orbicularis oris`
/// rings wrap continuously around the mouth corner with exact quad valence 4 and zero star poles).
const MOUTH_C_OUT: usize = 5;
const MOUTH_R0: usize = R_SUBLAB;
const MOUTH_R1: usize = R_PHIL;
/// The ear's patch: columns `EAR_C0..=EAR_C1`, rows `EAR_R0..=EAR_R1` (a clean 20-vertex ring
/// matching `cage_zone` and `features()`, with pole-free sculpted helix/concha/lobule relief).
const EAR_C0: usize = RING_C;
const EAR_C1: usize = RING_C + 2;
const EAR_R0: usize = R_PHIL;
const EAR_R1: usize = R_EYE;
/// The mouth's corner column on the form's reference grid.
const CORNER_C: usize = 4;

/// The lips' middle rows, a share of the way from the seam to each lip's border; each lip row's
/// height above or below the seam at columns `0..=CORNER_C`, a share of its height on the midline
/// (the upper border's second column the bow's peak); and each lip's roll, its height in front of
/// the midline's profile (m at a 230 mm head) and its reach (of the lip's height). ESTIMATES of
/// ours, set by looking at the clay pictures beside the reference heads.
const LIP_V_AT: f64 = 0.5;
/// The section's planes at the menton and the pogonion (see `Form::new`; ESTIMATES of ours).
const CHIN_A: f64 = 0.05;
const CHIN_C: f64 = 0.80;
const CHIN_PF: f64 = 3.0;
/// The masseter's swell: its height (a share of the way from the stomion up to the ear's lobe),
/// its place in depth (a share from the gonion forward to the zygion), how far it stands out and
/// its reach in depth and in height (m at a 230 mm head). ESTIMATES of ours.
const MASS_Y: f64 = 0.45;
const MASS_Z: f64 = 0.35;
const MASS_X: f64 = 0.0030;
const MASS_RZ: f64 = 0.024;
const MASS_RY: f64 = 0.030;
const LIP_UP_TAPER: [f64; CORNER_C + 1] = [1.00, 1.12, 0.94, 0.74, 0.56];
const LIP_UPV_TAPER: [f64; CORNER_C + 1] = [1.00, 1.04, 0.88, 0.68, 0.46];
const LIP_LO_TAPER: [f64; CORNER_C + 1] = [1.00, 1.02, 0.90, 0.72, 0.54];
const LIP_UP_ROLL: f64 = 0.0025;
const LIP_LO_ROLL: f64 = 0.0022;
const LIP_ROLL_W: f64 = 0.48;

/// The nose's shares (FORM_MEND 3.2; every one an ESTIMATE of ours, set by looking at the clay
/// pictures beside the reference heads): the two rows under the tip, a share of the tip's rise
/// above the subnasale.
const NOS_LO_AT: f64 = 0.35;
const NOS_HI_AT: f64 = 0.70;
/// The columns at the nose's rows, shares of the wing's half-breadth (column 3 is the wing's
/// landmark itself).
const NOSE_COL1: f64 = 0.22;
const NOSE_COL2: f64 = 0.62;
/// The face beside the nose falls back by this share of the tip's protrusion.
const RECESS: f64 = 0.30;
/// The soft maximum's width where the nose meets the face (m at a 230 mm head).
const NOSE_SOFT: f64 = 0.0015;
/// The lobule: its depth (share of the protrusion), half-width (of the wing's half-breadth) and
/// reach below and above the tip (of the tip's rise).
const LOB_RZ: f64 = 0.42;
const LOB_RX: f64 = 0.62;
const LOB_RY_DOWN: f64 = 0.80;
const LOB_RY_UP: f64 = 0.60;
/// The columella: its length (of the rise), half-width (of the wing's half-breadth) and how far
/// forward it reaches (of the protrusion).
const COL_LEN: f64 = 0.50;
const COL_W: f64 = 0.20;
const COL_REACH: f64 = 0.85;
/// The wing, seen from above an ellipse at each height whose outer end is the wing's widest point
/// (`nose.ala`): its centre across and its half-width at its fullest (of the wing's half-breadth
/// `A`), its fullest height and its reach below and above (of the rise `H`), and in depth its
/// centre behind the landmark and its half-depth at the subnasale and at the tip's height (of the
/// protrusion `P`), so that it leans forward as it rises into the lobule.
const WING_XC: f64 = 0.40;
const WING_RX: f64 = 0.63;
const WING_Y: f64 = 0.15;
const WING_RY_DOWN: f64 = 0.30;
const WING_RY_UP: f64 = 0.75;
const WING_ZC: f64 = 0.14;
const WING_ZC_RISE: f64 = 0.20;
const WING_RZ: f64 = 0.55;
const WING_RZ_RISE: f64 = 0.55;
/// The groove where the wing meets the cheek (the alar crease): the face's column there at the
/// nose's rows (of `A`), the ring it follows round the wing ([`Form::wing_ring`], 1 on the
/// outline), its width on that ring and its depth (of `P`).
const CREASE_X: f64 = 1.20;
const CREASE_AT: f64 = 1.15;
const CREASE_W: f64 = 0.25;
const CREASE_D: f64 = 0.20;

/// The number of quads of the open `+X` half (no neck cap), counted from the grid's data.
pub(super) const fn open_half_quads() -> usize {
    open_half_quads_ear(false)
}

/// The number of quads of the open `+X` half (no neck cap) with optional 6-ring Hero ear pinna
/// (`+80` pure quads per half over the 2-ring standard ear when `hero_ear == true`, zero new poles).
pub(super) const fn open_half_quads_ear(hero_ear: bool) -> usize {
    let mut red_lo = 0;
    let mut i = 0;
    while i < NECK_COLS - 1 {
        red_lo += if REDUCE_LO[i] == 3 { 4 } else { 1 };
        i += 1;
    }
    let mut red_hi = 0;
    let mut j = 0;
    while j < THROAT_COLS - 1 {
        red_hi += if REDUCE_HI[j] == 3 { 4 } else { 1 };
        j += 1;
    }
    let neck = NECK_COLS - 1;
    let eye_w = EYE_C1 - EYE_C0;
    let eye_h = EYE_R1 - EYE_R0;
    let mouth_w = MOUTH_C_OUT;
    let mouth_h = MOUTH_R1 - MOUTH_R0;
    let ear_w = EAR_C1 - EAR_C0;
    let ear_h = EAR_R1 - EAR_R0;
    let patches = eye_w * eye_h + mouth_w * mouth_h + ear_w * ear_h + 1;
    let head = (ROWS - 1 - NECK_ROWS) * (COLS - 1) - patches;
    let crown = COLS - 3;
    let eye_ring = 2 * (eye_w + eye_h);
    let eye = eye_ring * 7 + (eye_ring / 2 - 1);
    let ear_ring = 2 * (ear_w + ear_h);
    let ear_rings = if hero_ear { 6 } else { 2 };
    let ear = ear_ring * ear_rings + (ear_ring / 2 - 1);
    let nostril = 5;
    let mouth_edges = 2 * mouth_w + mouth_h;
    let mouth = mouth_edges * 6 + (mouth_edges - 2);
    neck + red_lo + red_hi + head + crown + eye + ear + nostril + mouth
}

/// Quads of the neck's bottom cap on a closed head's `+X` half (6 convex symmetric quads).
pub(super) const NECK_CAP_QUADS: usize = 6;

/// The grid vertices that carry a feature's own form and that the cage's fairing holds still, by
/// zone; `None` is plain skin (the forehead, the temple, the cheek, the jaw's side and its
/// underside, the throat, the scalp, behind the ear and the nape). `r` is the grid's row
/// and `c` its column on the `+X` half (on the neck's rows, `r < 3`, the neck's own column). Each
/// zone is told by rows and columns (FORM_MEND 3.4, "plain skin carries no form narrower than six
/// rings"):
///
/// - `"neck"`: the collar (welded to the torso column to column) and the middle of the neck (its
///   measured girth): rows 0 and 1.
/// - `"eye"`: the opening's ring (columns 3 to 7 on rows 20 and 22, the canthi on row 21) and the
///   upper lid's shell on the ball (row 23, columns 4 to 6).
/// - `"nose"`: its base, the nostrils' rows and its tip with the wing and its crease (rows 14 to 17,
///   columns 0 to 4), its bridge and sides from the tip up to the sellion (rows 18 to 23, columns 0
///   to 2) and its root under the glabella (row 24, columns 0 and 1).
/// - `"lips"`: the sublabial row up to the philtrum (rows 7 to 13, columns 0 to 4) and the mouth's
///   corner fan, the column outside the corner on the lips' rows (rows 8 to 12, column 5).
/// - `"chin"`: the chin's breadth from the menton up to the sublabial row (rows 4 to 6, columns 0
///   to 3; its middle, its side and its lower border are pinned landmarks).
/// - `"ear"`: the ear's ring (rows 13 to 21, columns 12 to 14).
/// - `"jaw"`: the jaw's lower border from the chin's side back to its angle (row 4, columns 4 to
///   12, the gonion pinned at 12) and the submental row under it (row 3, columns 0 to 12): a turn
///   from the jaw's side to its underside over these two rows, laid so on purpose (the submental
///   row tucked 55 % of the way to the throat). Faired as skin, the submental row asked 1.5 to 2.8
///   mm (past the bound) and the jaw's angle lost a tenth of its height in two passes.
/// - `"pin"`: every other grid vertex a landmark is pinned to (the glabella, the brow's inner end
///   and peak, the orbit's rim).
/// - `"landmark"`: the grid vertices laid on a named point's column at its row that are not pinned
///   (the brow's outer end, the cheek's apex, the zygion): the landmarks the head is measured at
///   (two passes took the anime head's brow's outer end to 1.998 mm from its point, the limit 2).
pub fn cage_zone(r: usize, c: usize) -> Option<&'static str> {
    if r < R_THROAT {
        return Some("neck");
    }
    if r < NECK_ROWS {
        return None;
    }
    let eye_ring = ((r == R_EYE_LO || r == R_EYE_UP) && (EYE_C0..=EYE_C1).contains(&c)) || (r == R_EYE && (EYE_C0..=EYE_C1).contains(&c));
    let lid = r == R_SELLION && (EYE_C0 + 1..EYE_C1).contains(&c);
    if eye_ring || lid {
        return Some("eye");
    }
    if (R_PHIL..=R_EYE).contains(&r) && (EAR_C0..=EAR_C1).contains(&c) {
        return Some("ear");
    }
    // Column 4 on the nose's rows is the wing's crease (`CREASE_X`).
    let nose = ((R_SUBNAS..=R_TIP).contains(&r) && c <= 4) || ((R_CHEEK..=R_SELLION).contains(&r) && c <= 2) || (r == R_ORBIT && c <= 1);
    if nose {
        return Some("nose");
    }
    if ((R_SUBLAB..=R_PHIL).contains(&r) && c <= CORNER_C) || ((R_LOWER..=R_UPPER).contains(&r) && c == CORNER_C + 1) {
        return Some("lips");
    }
    if (R_MENTON..R_SUBLAB).contains(&r) && c < CORNER_C {
        return Some("chin");
    }
    if (r == R_SUB && c <= RING_C) || (r == R_MENTON && (CORNER_C..=RING_C).contains(&c)) {
        return Some("jaw");
    }
    if [(R_BROW, 0), (R_BROW, 1), (R_BROW, 5), (R_ORBIT, 5)].contains(&(r, c)) {
        return Some("pin");
    }
    if [(R_BROW, 8), (R_CHEEK, R_CHEEK_C), (R_ZYG, 9)].contains(&(r, c)) {
        return Some("landmark");
    }
    None
}

/// The cage's fairing (FORM_MEND 3.4, the lead's ruling of 2026-12-17): each vertex of plain skin
/// moves along its normal this share of the way to the cubic through its four neighbours. On even
/// spacing that is the filter `(-1, 4, 10, 4, -1) / 16`: it takes out a zigzag from one ring to the
/// next whole, a quarter of a form four rings wide, a sixteenth of one six rings wide.
const FAIR_SHARE: f64 = 0.375;
/// Passes of the fairing, each along the columns and then along the rows (ESTIMATE of ours, by the
/// cage probe's counts: `tests/cage_probe.rs`).
pub(super) const FAIR_PASSES: usize = 2;
/// No vertex moves more than this in all (m at a 230 mm head; ESTIMATE of ours): one that asks
/// for more is not a zigzag but a step with a cause of its own, and is held where the form put it
/// and listed ([`cage_fair_steps`](super::cage_fair_steps)).
const FAIR_BOUND: f64 = 0.0015;

fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Whether the grid has a vertex at `(r, c)` (none inside the eye's or the ear's ring).
fn grid_has(r: usize, c: usize) -> bool {
    if r < R_THROAT {
        return c < NECK_COLS;
    }
    if r == R_THROAT {
        return c < THROAT_COLS;
    }
    let eye = r == R_EYE && c > EYE_C0 && c < EYE_C1;
    let ear = r > EAR_R0 && r < EAR_R1 && c > EAR_C0 && c < EAR_C1;
    c < COLS && !eye && !ear
}

/// Whether the fairing's lines run through `(r, c)`: a grid vertex that is not a feature's own
/// (the eye's, the nose's, the lips', the chin's, the jaw's border, the ear's ring). A feature's vertices carry form
/// narrower than six rings that changes from one of the feature's rows to the next (the wing at
/// column 3 stands 99.4, 103.9, 97.1 and 101.2 mm forward on rows 14 to 17, the crease beside it
/// 98.6, 97.1, 99.7 and 101.4 mm): a cubic that reaches into them carries that change onto the
/// skin beside them (with them as neighbours one pass took column 5's curvature on those rows
/// from 66, -6, -8 /m to 59, -78, 77 /m, a zigzag it did not have). So a line ends at a feature as
/// at an opening; the pins, the landmarks' vertices and the neck's held rows take part as
/// neighbours.
fn on_line(r: usize, c: usize) -> bool {
    grid_has(r, c) && !matches!(cage_zone(r, c), Some("eye" | "nose" | "lips" | "chin" | "jaw" | "ear"))
}

/// The point of a head column on a neck row, given the grid as it stands, the row and the column.
type NeckLine<'a> = &'a dyn Fn(&[Vec<D3>], usize, usize) -> D3;

/// The grid's lines for the fairing: the neck's columns under the head's ([`REDUCE`]) and the
/// places a head column's line passes on the neck's rows where it has no vertex there.
struct FairLines<'a> {
    head_of_neck: [usize; NECK_COLS],
    head_of_throat: [usize; THROAT_COLS],
    /// The point of the head's column `c` on the neck's row `r` (the grid as it stands).
    neck_line: NeckLine<'a>,
}

impl FairLines<'_> {
    /// The point `k` steps from `(r, c)` along its column (`vertical`) or along its row; `None`
    /// where the line ends (past the crown ring or the collar, into the eye's or the ear's
    /// opening, or at a feature's own vertex: [`on_line`]). Across a midline a row's points are the mirror's; a head column's line runs on
    /// down the neck's rows through the neck's own vertex where the column ends in one and
    /// otherwise through the point of the neck's ring at its share of the reduction
    /// (`neck_line`); a neck column's line runs on up the head's column it ends in.
    fn at(&self, g: &[Vec<D3>], r: usize, c: usize, k: isize, vertical: bool) -> Option<D3> {
        if vertical {
            let rr = r as isize + k;
            if rr < 0 || rr >= ROWS as isize {
                return None;
            }
            let rr = rr as usize;
            let hc = if r < R_THROAT {
                self.head_of_neck[c]
            } else if r == R_THROAT {
                self.head_of_throat[c]
            } else {
                c
            };
            if rr < NECK_ROWS {
                return Some((self.neck_line)(g, rr, hc));
            }
            return on_line(rr, hc).then(|| g[rr][hc]);
        }
        let n = g[r].len() as isize;
        let cc = c as isize + k;
        let (cc, mirror) = if cc < 0 {
            (-cc, true)
        } else if cc >= n {
            (2 * (n - 1) - cc, true)
        } else {
            (cc, false)
        };
        let cc = cc as usize;
        if !on_line(r, cc) {
            return None;
        }
        let p = g[r][cc];
        Some(if mirror { [-p[0], p[1], p[2]] } else { p })
    }

    /// The surface's unit normal at `(r, c)` from its neighbours along its column and its row (one
    /// side where the line ends); `None` where either line has no neighbour.
    fn normal(&self, g: &[Vec<D3>], r: usize, c: usize) -> Option<D3> {
        let p = g[r][c];
        let tangent = |vertical: bool| -> Option<D3> {
            match (self.at(g, r, c, -1, vertical), self.at(g, r, c, 1, vertical)) {
                (Some(a), Some(b)) => Some(sub(b, a)),
                (None, Some(b)) => Some(sub(b, p)),
                (Some(a), None) => Some(sub(p, a)),
                (None, None) => None,
            }
        };
        let n = cross(tangent(true)?, tangent(false)?);
        let l = norm(n);
        (l > 1e-12).then(|| scale(n, 1.0 / l))
    }
}

/// The cubic through four points (two before the vertex, two after) at their arc lengths `ts`
/// from it (negative before), at the vertex: Lagrange's form.
fn cubic_at_zero(pts: [D3; 4], ts: [f64; 4]) -> D3 {
    let mut q = [0.0; 3];
    for (i, (ti, pi)) in ts.iter().zip(pts.iter()).enumerate() {
        let mut w = 1.0;
        for (j, tj) in ts.iter().enumerate() {
            if j != i {
                w *= -tj / (ti - tj);
            }
        }
        q = add(q, scale(*pi, w));
    }
    q
}

/// The cage's fairing (FORM_MEND 3.4, the lead's ruling of 2026-12-17: "plain skin carries no form
/// narrower than six rings"), the last step of laying the grid. In each of `passes`, every vertex of
/// plain skin ([`cage_zone`]) moves along its normal [`FAIR_SHARE`] of the way to the cubic through
/// its four neighbours by arc length, first along its column and then along its row; every move
/// of a sweep is computed from the places before it, and a held vertex takes part as a neighbour
/// and does not move, except a feature's own vertex ([`on_line`]). A vertex whose line has no
/// second neighbour on a side (by the crown ring, the collar, the eye's and the ear's openings, a
/// feature) takes no move along that line. The half is faired
/// with its mirror as the neighbours across each midline, so the whole head is faired mirrored. A
/// vertex that would move more than `bound` in all is put back where the form put it and held, the
/// fairing is done again, and the vertex is returned with its row, its column and the move it asked
/// for (m), in the order found.
fn fair_grid(gpos: &mut [Vec<D3>], passes: usize, bound: f64, lines: &FairLines) -> Vec<(usize, usize, f64)> {
    let orig: Vec<Vec<D3>> = gpos.to_vec();
    let mut steps: Vec<(usize, usize, f64)> = Vec::new();
    loop {
        let mut g = orig.clone();
        let free = |r: usize, c: usize| grid_has(r, c) && cage_zone(r, c).is_none() && !steps.iter().any(|s| (s.0, s.1) == (r, c));
        let sweep = |g: &mut [Vec<D3>], vertical: bool| {
            let old = g.to_vec();
            for (r, row) in g.iter_mut().enumerate() {
                for (c, slot) in row.iter_mut().enumerate() {
                    if !free(r, c) {
                        continue;
                    }
                    let at = |k: isize| lines.at(&old, r, c, k, vertical);
                    let (Some(a2), Some(a1), Some(b1), Some(b2)) = (at(-2), at(-1), at(1), at(2)) else {
                        continue;
                    };
                    let Some(n) = lines.normal(&old, r, c) else {
                        continue;
                    };
                    let p = old[r][c];
                    let ta1 = -norm(sub(p, a1));
                    let tb1 = norm(sub(b1, p));
                    let ts = [ta1 - norm(sub(a1, a2)), ta1, tb1, tb1 + norm(sub(b2, b1))];
                    let q = cubic_at_zero([a2, a1, b1, b2], ts);
                    let mut np = add(p, scale(n, FAIR_SHARE * dot(sub(q, p), n)));
                    if c == 0 || c + 1 == old[r].len() {
                        np[0] = 0.0;
                    }
                    *slot = np;
                }
            }
        };
        for _ in 0..passes {
            sweep(&mut g, true);
            sweep(&mut g, false);
        }
        let mut found: Vec<(usize, usize, f64)> = Vec::new();
        for (r, row) in g.iter().enumerate() {
            for (c, p) in row.iter().enumerate() {
                let moved = norm(sub(*p, orig[r][c]));
                if free(r, c) && moved > bound {
                    found.push((r, c, moved));
                }
            }
        }
        if !found.is_empty() {
            steps.extend(found);
        } else {
            for (dst, src) in gpos.iter_mut().zip(g) {
                *dst = src;
            }
            return steps;
        }
    }
}

// =================================================================================================
// Small numeric helpers

#[inline]
fn pw(v: f64, p: f64) -> f64 {
    if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * p) }
}

#[inline]
fn smooth(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn gauss(t: f64) -> f64 {
    dmath::exp_f64(-t * t)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The parameter `u` in `0..1` at which the path `at(u)` has gone the share `t` of its length,
/// measured over `steps` chords.
fn arc_share(at: &impl Fn(f64) -> D3, t: f64, steps: usize) -> f64 {
    let mut lens = Vec::with_capacity(steps + 1);
    lens.push(0.0);
    let mut prev = at(0.0);
    for i in 1..=steps {
        let p = at(i as f64 / steps as f64);
        lens.push(lens[i - 1] + norm(sub(p, prev)));
        prev = p;
    }
    let goal = t.clamp(0.0, 1.0) * lens[steps];
    for i in 1..=steps {
        if lens[i] >= goal {
            let span = (lens[i] - lens[i - 1]).max(1e-12);
            return ((i - 1) as f64 + ((goal - lens[i - 1]) / span).clamp(0.0, 1.0)) / steps as f64;
        }
    }
    1.0
}

/// A soft maximum of `a` and `b`, rounded over a width `k` (`max` when they are far apart).
#[inline]
fn smax(a: f64, b: f64, k: f64) -> f64 {
    0.5 * (a + b + ((a - b) * (a - b) + k * k).sqrt())
}

/// A monotone piecewise-cubic curve through knots (Fritsch-Carlson tangents: no overshoot
/// between knots), held level outside them. A curve made by [`Curve::level`] also arrives at its
/// end knots level, so that it runs on past them with no corner: a section's curve that met its
/// last knot sloping and was held level above it drew a level crease round the whole head there.
struct Curve {
    k: Vec<(f64, f64)>,
    level_ends: bool,
}

impl Curve {
    /// A curve whose ends are level (zero slope at its first and last knots).
    fn level(k: Vec<(f64, f64)>) -> Curve {
        let mut c = Curve::new(k);
        c.level_ends = true;
        c
    }

    fn new(mut k: Vec<(f64, f64)>) -> Curve {
        k.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = Vec::with_capacity(k.len());
        for p in k {
            match out.last() {
                Some(l) if p.0 - l.0 < 1e-6 => {}
                _ => out.push(p),
            }
        }
        Curve { k: out, level_ends: false }
    }

    fn at(&self, x: f64) -> f64 {
        let k = &self.k;
        let n = k.len();
        if n == 1 || x <= k[0].0 {
            return k[0].1;
        }
        if x >= k[n - 1].0 {
            return k[n - 1].1;
        }
        let d = |i: usize| (k[i + 1].1 - k[i].1) / (k[i + 1].0 - k[i].0);
        let level = self.level_ends;
        let m = |i: usize| -> f64 {
            if level && (i == 0 || i == n - 1) {
                0.0
            } else if i == 0 {
                d(0)
            } else if i == n - 1 {
                d(n - 2)
            } else {
                let (a, b) = (d(i - 1), d(i));
                if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
            }
        };
        let mut i = 0;
        while i + 2 < n && x > k[i + 1].0 {
            i += 1;
        }
        let h = k[i + 1].0 - k[i].0;
        let t = (x - k[i].0) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * k[i].1 + (t3 - 2.0 * t2 + t) * h * m(i) + (-2.0 * t3 + 3.0 * t2) * k[i + 1].1 + (t3 - t2) * h * m(i + 1)
    }
}

/// One height's section: the widest half-breadth `w` at depth `zs`, the front at `zf`, the back
/// at `zb`. The front quarter is the face's planes: a front plane across `a` of the half-breadth
/// that falls back by `c` of the depth at its edge, then a turn to the side of squareness `pf`;
/// the back quarter is a superellipse of squareness `pb`.
#[derive(Clone, Copy)]
struct Section {
    w: f64,
    zs: f64,
    zf: f64,
    zb: f64,
    a: f64,
    c: f64,
    pf: f64,
    pb: f64,
}

impl Section {
    /// The front quarter's depth at half-breadth `x`: `zs + (zf - zs) g(x / w)` with
    /// `g(u) = (1 - c u^2) (1 - v^pf)^(1 / pf)`, `v = max(0, (u - a) / (1 - a))`; smooth across the
    /// plane's edge (`v = 0`) and upright at the side (`u = 1`), where the back quarter meets it.
    /// Where `pf` is under 2 the turn's curvature grows as `v^(pf - 2)` at the plane's edge, so the
    /// whole turn falls on one column: the dome rounds it off above the glabella
    /// ([`Form::section`], [`DOME_AT`]).
    fn front_z(&self, x: f64) -> f64 {
        let u = (x / self.w.max(1e-4)).clamp(0.0, 1.0);
        let v = ((u - self.a) / (1.0 - self.a)).max(0.0);
        let g = (1.0 - self.c * u * u) * pw(1.0 - pw(v, self.pf), 1.0 / self.pf);
        self.zs + (self.zf - self.zs) * g
    }
}

/// A named point within this of the midplane (m) is taken to lie on it: the fit gives it no
/// mirror image (a point and its image a hair apart would make the fit's matrix singular).
/// The points off the midline lie 17 mm or more from it.
const MIDLINE_EPS: f64 = 1e-4;

/// The fit: a compactly supported radial field (Wendland's C2 function) through the residuals
/// between the form and the named points, exact at each point and nothing past `radius`.
#[derive(Clone)]
pub(super) struct Fit {
    centres: Vec<D3>,
    coef: Vec<D3>,
    radius: f64,
}

impl Fit {
    fn kernel(r: f64) -> f64 {
        if r >= 1.0 {
            0.0
        } else {
            let a = 1.0 - r;
            a * a * a * a * (4.0 * r + 1.0)
        }
    }

    fn solve(centres: Vec<D3>, residuals: &[D3], radius: f64) -> Fit {
        let n = centres.len();
        let mut a = vec![vec![0.0f64; n + 3]; n];
        for i in 0..n {
            for j in 0..n {
                a[i][j] = Fit::kernel(norm(sub(centres[i], centres[j])) / radius);
            }
            for k in 0..3 {
                a[i][n + k] = residuals[i][k];
            }
        }
        // Gauss-Jordan elimination with partial pivoting (the matrix is positive definite).
        for col in 0..n {
            let mut piv = col;
            for r in col + 1..n {
                if a[r][col].abs() > a[piv][col].abs() {
                    piv = r;
                }
            }
            a.swap(col, piv);
            let d = a[col][col];
            if d.abs() < 1e-12 {
                continue;
            }
            for v in a[col].iter_mut() {
                *v /= d;
            }
            let row = a[col].clone();
            for (r, line) in a.iter_mut().enumerate() {
                if r != col {
                    let f = line[col];
                    if f != 0.0 {
                        for (v, &rv) in line.iter_mut().zip(&row) {
                            *v -= f * rv;
                        }
                    }
                }
            }
        }
        let coef = a.iter().map(|line| [line[n], line[n + 1], line[n + 2]]).collect();
        Fit { centres, coef, radius }
    }

    fn at(&self, p: D3) -> D3 {
        let mut out = [0.0; 3];
        for (c, k) in self.centres.iter().zip(&self.coef) {
            let w = Fit::kernel(norm(sub(p, *c)) / self.radius);
            if w > 0.0 {
                for i in 0..3 {
                    out[i] += w * k[i];
                }
            }
        }
        out
    }
}

/// The side of the face's own surface (FORM_MEND 3.4), on which the side's columns lie: the
/// half-breadth `x` as one polynomial of height and depth, cubic in height and quadratic in depth
/// (twelve numbers), fitted by weighted least squares through the zygion, the gonion and the ear's
/// front edge (the tragion), each held at [`SIDE_PIN_W`] times a grid vertex's weight, and through
/// the face's last column and the ring column of every row from the jaw's angle up past the temple
/// (the temple has no named point: its rows lay it). A polynomial this low cannot carry one row's
/// depth (a socket's, a cheekbone's, a brow's, a mouth's): what the fit takes of a row's feature it
/// spreads over the whole side, and no row's own section curve enters it.
struct SideSurface {
    c: [f64; 12],
    y0: f64,
    ys: f64,
    z0: f64,
    zs: f64,
}

/// A named point's weight in the side's fit, against a grid vertex's 1 (ESTIMATE of ours).
const SIDE_PIN_W: f64 = 8.0;
/// Above the temple's recess (the brow's outer end's height and [`TEMPLE_FADE`]) the side's columns
/// hand over to the form, placed by arc between their neighbours on the dome, which carries no
/// feature there, over this height (m at a 230 mm head; ESTIMATE of ours): the dome narrows to the
/// crown faster than a cubic in height follows.
const SIDE_TOP_FADE: f64 = 0.015;

impl SideSurface {
    fn basis(&self, y: f64, z: f64) -> [f64; 12] {
        let (u, v) = ((y - self.y0) / self.ys, (z - self.z0) / self.zs);
        let us = [1.0, u, u * u, u * u * u];
        let vs = [1.0, v, v * v];
        let mut b = [0.0; 12];
        for (i, &ui) in us.iter().enumerate() {
            for (j, &vj) in vs.iter().enumerate() {
                b[3 * i + j] = ui * vj;
            }
        }
        b
    }

    fn x(&self, y: f64, z: f64) -> f64 {
        self.basis(y, z).iter().zip(&self.c).map(|(b, c)| b * c).sum()
    }

    /// Fits the surface to `(y, z, x, weight)` samples over heights `y0 +- ys`, depths from `z0` in
    /// units of `zs`.
    fn fit(samples: &[(f64, f64, f64, f64)], y0: f64, ys: f64, z0: f64, zs: f64) -> SideSurface {
        let mut s = SideSurface { c: [0.0; 12], y0, ys: ys.max(1e-3), z0, zs: zs.max(1e-3) };
        // The normal equations, solved by Gauss-Jordan elimination with partial pivoting.
        let mut a = [[0.0f64; 13]; 12];
        for &(y, z, x, w) in samples {
            let b = s.basis(y, z);
            for i in 0..12 {
                for j in 0..12 {
                    a[i][j] += w * b[i] * b[j];
                }
                a[i][12] += w * b[i] * x;
            }
        }
        for col in 0..12 {
            let mut piv = col;
            for r in col + 1..12 {
                if a[r][col].abs() > a[piv][col].abs() {
                    piv = r;
                }
            }
            a.swap(col, piv);
            let d = a[col][col];
            if d.abs() < 1e-15 {
                continue;
            }
            for v in a[col].iter_mut() {
                *v /= d;
            }
            let row = a[col];
            for (r, line) in a.iter_mut().enumerate() {
                if r != col {
                    let f = line[col];
                    if f != 0.0 {
                        for (v, &rv) in line.iter_mut().zip(&row) {
                            *v -= f * rv;
                        }
                    }
                }
            }
        }
        for (k, line) in a.iter().enumerate() {
            s.c[k] = line[12];
        }
        s
    }
}

/// The head's form: the named points it is placed by and the curves of its sections.
struct Form {
    /// Head height scale (1.0 at a 230 mm head).
    s: f64,
    head_rx: f64,
    vert_y: f64,
    glab: D3,
    sellion: D3,
    tip: D3,
    subnas: D3,
    m_up: D3,
    stom: D3,
    m_lo: D3,
    sublab: D3,
    pog: D3,
    menton: D3,
    corner: D3,
    chin_side: D3,
    ala: D3,
    gonion: D3,
    zygion: D3,
    tragion: D3,
    cheek: D3,
    brow_in: D3,
    brow_pk: D3,
    brow_out: D3,
    brow_orb: D3,
    eye_in: D3,
    eye_out: D3,
    eye_up: D3,
    eye_lo: D3,
    pupil: D3,
    eyec: D3,
    ear_top: D3,
    ear_bot_y: f64,
    // Sections below the brow (above it the dome scales the brow's section).
    w: Curve,
    zs: Curve,
    zf: Curve,
    /// The midline's own profile (lips, the fold under them); `zf` is the face's smooth plane.
    zf_mid: Curve,
    zb: Curve,
    a: Curve,
    c: Curve,
    pf: Curve,
    // The nose's profile on the midline and its half-width.
    dorsum: Curve,
    dorsum_w: Curve,
    pb: f64,
    z_crown: f64,
    // Feature amounts, derived from the base at the named points (see `Form::new`).
    brow_h: f64,
    brow_k_in: f64,
    cheek_h: f64,
    socket_d: f64,
    barrel_k: f64,
    temple_d: f64,
    fit: Option<Fit>,
}

impl Form {
    fn new(lm: &HeadLandmarks, nape: (f64, f64)) -> Form {
        let pt = |n: &str| lm.req_pt(n);
        let glab = pt("head.face.glabella");
        let menton = pt("head.face.menton");
        let head_h = (lm.vertex[1] - menton[1]).max(0.14 * lm.face_scale);
        let s = head_h / 0.230;
        let head_rx = lm.head_half[0];
        let head_rz = lm.head_half[1];
        let z_occ = glab[2] - 2.0 * head_rz;
        let zc = 0.5 * (glab[2] + z_occ);
        let gonion = pt("head.jaw.gonion_l");
        let tragion = pt("head.face.tragion_l");
        let zygion = pt("head.face.zygion_l");
        let ear_bot = pt("head.ear_l.bottom");
        let cheek = pt("head.cheek_l.apex");
        let sellion = pt("head.face.sellion");
        let subnas = pt("head.face.subnasale");
        let pupil = pt("head.eye_l.pupil");
        let seat_back = eye_seat_back(lm.face_scale);
        let eyec = [pupil[0], pupil[1], pupil[2] - lm.eye_radius - seat_back];
        let tip = pt("head.nose.tip");
        let ala = pt("head.nose.ala_l");
        let eye_in = pt("head.eye_l.inner");
        // ESTIMATE: the widest point of the cranium lies a tenth of its half-length behind its
        // middle (the parietal); the cheekbones' and the jaw's widest at their own points.
        let zs_cran = zc - 0.10 * head_rz;
        let w_cheek = tragion[0].max(zygion[0]);
        // The side runs from the jaw's angle (its widest at that height: the gonion lies on the
        // section's side) up the cheekbone and the temple, nearly flat (FORM_MEND 3.2).
        // ESTIMATE: the ramus rises nearly upright from the angle (6 mm wider at the lobe), so that
        // from the front the jaw's angle is a corner under the ear and the cheekbone's arch stands
        // out over the hollow below it.
        let w = Curve::level(vec![
            (menton[1] - 0.010 * s, gonion[0] * 0.92),
            (gonion[1], gonion[0]),
            (ear_bot[1], gonion[0] + 0.006 * s),
            (tragion[1], w_cheek + 0.0012 * s),
            (glab[1], lerp(w_cheek, head_rx, 0.85)),
        ]);
        let zs = Curve::level(vec![
            (menton[1], gonion[2] - 0.004 * s),
            (gonion[1], gonion[2]),
            (ear_bot[1], lerp(gonion[2], tragion[2], 0.7) - 0.004 * s),
            (tragion[1], tragion[2] - 0.008 * s),
            (glab[1], zs_cran),
        ]);
        // The face's smooth plane on the midline, through few points far apart so that it bends
        // only slowly (ESTIMATE: at the eyes 45 % of the way from the cheek's apex to the sellion;
        // at the sellion the brow's plane, 0.8 mm behind it, so the root of the nose is a shallow
        // saddle; the nose is a feature on it). The lips and the fold under them are the midline's own
        // profile (`zf_mid`), a feature that fades out toward the mouth's corners.
        let z_eye_base = cheek[2] + 0.45 * (sellion[2] - cheek[2]);
        let pog = pt("head.chin.pogonion");
        let stom = pt("head.mouth.stomion");
        let zf = Curve::level(vec![(menton[1], menton[2]), (pog[1], pog[2]), (stom[1], stom[2]), (subnas[1], subnas[2]), (pupil[1], z_eye_base), (sellion[1], sellion[2] - 0.0008 * s), (glab[1], glab[2])]);
        let zf_mid = Curve::new(vec![
            (menton[1], menton[2]),
            (pog[1], pog[2]),
            (pt("head.mouth.sublabiale")[1], pt("head.mouth.sublabiale")[2]),
            (pt("head.mouth.lower_mid")[1], pt("head.mouth.lower_mid")[2]),
            (stom[1], stom[2]),
            (pt("head.mouth.upper_mid")[1], pt("head.mouth.upper_mid")[2]),
            (subnas[1], subnas[2]),
        ]);
        // ESTIMATE: the skull's rearmost point is level with the brow and the top of the ear; below
        // the ear's lobe the occiput carries a full rounded nuchal bulge down toward the inferior
        // nuchal line before turning smoothly into the nape.
        let (nape_y, neck_back_z) = nape;
        let zb = Curve::level(vec![
            (nape_y, neck_back_z),
            (lerp(nape_y, ear_bot[1], 0.5), lerp(neck_back_z, z_occ, 0.66)),
            (ear_bot[1], lerp(neck_back_z, z_occ, 0.90)),
            (tragion[1], lerp(neck_back_z, z_occ, 0.98)),
            (lerp(tragion[1], glab[1], 0.6), z_occ),
        ]);
        // ESTIMATE: the face's planes. The front plane is narrow at the chin, wide at the eyes
        // and the brow; it turns to the side sharply at the cheekbones (squareness 2.2) and
        // roundly at the forehead and the chin (1.6). Each set so that the side points (the
        // brow's outer end, the zygion, the cheek, the chin's side) lie within a few mm of it.
        // At the chin and the menton the section is a U (the mandible's arch seen from below): no
        // flat front plane, falling back as the square of the way out (`CHIN_C`) and turning to the
        // jaw's angle squarely (`CHIN_PF`), so that the chin is one broad mound through the chin's
        // sides and the pogonion with no ridge down its middle.
        let a = Curve::level(vec![(menton[1], CHIN_A), (pog[1], CHIN_A), (stom[1], 0.26), (subnas[1], 0.25), (pupil[1], 0.30), (glab[1], GLAB_A)]);
        let c = Curve::level(vec![(menton[1], CHIN_C), (pog[1], CHIN_C), (stom[1], 0.08), (subnas[1], 0.10), (pupil[1], 0.08), (glab[1], 0.05)]);
        let pf = Curve::level(vec![(menton[1], CHIN_PF), (pog[1], CHIN_PF), (stom[1], 2.00), (subnas[1], 2.50), (pupil[1], 2.20), (glab[1], GLAB_PF)]);
        // The bridge's midline profile from the tip to the glabella (ESTIMATE: it leaves the tip's
        // dome 6 % of the protrusion behind its front, with a supratip break 4 % of it under the
        // straight line three tenths of the way up to the sellion) and its half-width (ESTIMATE:
        // 0.85 of the wing's half-breadth at the tip, the nose's side walls sloping to the face, then
        // the root's half-width at the sellion).
        let pp = (tip[2] - subnas[2]).max(0.004);
        let dorsum = Curve::new(vec![
            (tip[1], tip[2] - 0.06 * pp),
            (lerp(tip[1], sellion[1], 0.30), lerp(tip[2], sellion[2], 0.30) - 0.04 * pp),
            (sellion[1], sellion[2]),
            (glab[1], glab[2]),
        ]);
        let dorsum_w = Curve::new(vec![
            (tip[1], ala[0] * 0.85),
            (sellion[1], (lm.nose_root * 0.50).min(eye_in[0] * 0.50)),
            (glab[1], eye_in[0] * 0.75),
        ]);
        let mut f = Form {
            s,
            head_rx,
            vert_y: lm.vertex[1],
            glab,
            sellion,
            tip,
            subnas,
            m_up: pt("head.mouth.upper_mid"),
            stom: pt("head.mouth.stomion"),
            m_lo: pt("head.mouth.lower_mid"),
            sublab: pt("head.mouth.sublabiale"),
            pog: pt("head.chin.pogonion"),
            menton,
            corner: pt("head.mouth.corner_l"),
            chin_side: pt("head.chin.side_l"),
            ala,
            gonion,
            zygion,
            tragion,
            cheek,
            brow_in: pt("head.brow_l.inner"),
            brow_pk: pt("head.brow_l.peak"),
            brow_out: pt("head.brow_l.outer"),
            brow_orb: pt("head.brow_l.orbit"),
            eye_in,
            eye_out: pt("head.eye_l.outer"),
            eye_up: pt("head.eye_l.upper"),
            eye_lo: pt("head.eye_l.lower"),
            pupil,
            eyec,
            ear_top: pt("head.ear_l.top"),
            ear_bot_y: ear_bot[1],
            w,
            zs,
            zf,
            zf_mid,
            zb,
            a,
            c,
            pf,
            dorsum,
            dorsum_w,
            pb: lm.head_square.clamp(2.0, 2.4),
            z_crown: zs_cran,
            brow_h: 0.0,
            brow_k_in: 0.0,
            cheek_h: 0.0,
            socket_d: 0.0,
            barrel_k: 0.0,
            temple_d: 0.0,
            fit: None,
        };
        // Feature amounts from the base at the named points (each a share of what the base
        // misses there; the fit takes the rest).
        let base_z = |f: &Form, p: D3| f.base_x(p[0], p[1])[2];
        // ESTIMATE: the brow's bar takes half of what the base misses over the pupil, the cheek
        // all of it at its apex (a broad swell the grid can carry); the fit carries the rest.
        f.brow_h = 0.50 * (f.brow_pk[2] - base_z(&f, f.brow_pk)).max(0.0);
        // The share of the bar the brow's inner end needs to stand at its point: the bar rose from
        // the midline to two thirds of its height there whatever the point asked, the fit pulled
        // the inner end back 2 mm within 9 mm of the glabella, and the midline stood up as a ridge
        // between two grooves fanning up the forehead.
        let bar_in = f.brow_h * gauss((f.brow_in[1] - f.brow_bar_y()) / (BROW_BAR_W * f.s));
        f.brow_k_in = if bar_in > 1e-6 { ((f.brow_in[2] - base_z(&f, f.brow_in)) / bar_in).clamp(0.0, 1.0) } else { 0.0 };
        f.cheek_h = 1.0 * (f.cheek[2] - base_z(&f, f.cheek)).max(0.0);
        f.barrel_k = (base_z(&f, f.corner) - f.corner[2]).max(0.0);
        // The socket: the face over the eye's middle comes back to the lid's front (the pupil's
        // landmark plus ESTIMATE 3 mm).
        f.socket_d = 0.70 * (base_z(&f, f.pupil) - (f.pupil[2] + 0.003 * f.s)).max(0.0);
        // The temple: what the form with its other features stands in front of the brow's outer
        // end and the zygion, on the mean of the two (the fit carried each alone as a dent 40 mm
        // across, and the face between them stood out as a ledge at the eyes' height).
        let form_z = |f: &Form, p: D3| {
            let b = f.base_x(p[0], p[1]);
            b[2] + f.features(b)[2]
        };
        f.temple_d = (0.5 * (form_z(&f, f.brow_out) - f.brow_out[2] + form_z(&f, f.zygion) - f.zygion[2])).max(0.0);
        f
    }

    /// The section at height `y`. Above the brow the cranium is an egg (FORM_MEND 3.2): its
    /// breadth grows to the head's measured half-breadth a tenth of the way to the vertex (a
    /// little above the ears), then rounds in to the crown with no corner (ESTIMATE:
    /// `(1 - t^2.2)^(1/2.2)` over the rest); the forehead rises and leans back,
    /// `(1 - u^2.6)^(1/2.6)`, and the back rounds, `(1 - u^2)^(1/2)`.
    fn section(&self, y: f64) -> Section {
        let y0 = self.glab[1];
        if y <= y0 {
            return Section {
                w: self.w.at(y),
                zs: self.zs.at(y),
                zf: self.zf.at(y),
                zb: self.zb.at(y),
                a: self.a.at(y),
                c: self.c.at(y),
                pf: self.pf.at(y),
                pb: self.pb,
            };
        }
        let span = (self.vert_y - y0).max(1e-3);
        let u = ((y - y0) / span).clamp(0.0, 0.999);
        let b = self.section(y0);
        let zs = lerp(b.zs, self.z_crown, u);
        let w_full = self.head_rx.max(b.w);
        const U_WIDE: f64 = 0.10;
        let p_w = lerp(2.2, 2.02, smooth(0.18, 0.48, u));
        let w = if u <= U_WIDE {
            lerp(b.w, w_full, smooth(0.0, U_WIDE, u))
        } else {
            let t = (u - U_WIDE) / (1.0 - U_WIDE);
            w_full * pw(1.0 - pw(t, p_w), 1.0 / p_w)
        };
        let p_zf = lerp(2.6, 2.02, smooth(0.18, 0.48, u));
        Section {
            w,
            zs,
            zf: zs + (b.zf - zs) * pw(1.0 - pw(u, p_zf), 1.0 / p_zf),
            zb: zs - (zs - b.zb) * pw(1.0 - pw(u, 2.00), 1.0 / 2.00),
            a: lerp(b.a, DOME_A, smooth(0.0, DOME_AT, u)),
            c: b.c,
            pf: lerp(b.pf, 2.0, smooth(0.0, DOME_AT, u)),
            pb: b.pb,
        }
    }

    /// The base surface on the back quarter at azimuth `theta` (degrees from the front, 90 at the
    /// section's widest point, 180 at the back) and height `y`.
    fn base(&self, theta: f64, y: f64) -> D3 {
        let s = self.section(y);
        let (sn, cs) = dmath::sin_cos_deg(theta.clamp(90.0, 180.0));
        let d = (s.zs - s.zb).max(1e-4);
        let w = s.w.max(1e-4);
        let p = s.pb;
        let rho = 1.0 / pw(pw(sn.abs() / w, p) + pw(cs.abs() / d, p), 1.0 / p).max(1e-9);
        [rho * sn, y, s.zs + rho * cs]
    }

    /// The half-breadth of the base surface at height `y` and depth `z` on the head's side (the
    /// section's widest point and the back quarter behind it), where the ear is seated.
    fn side_x(&self, y: f64, z: f64) -> f64 {
        let s = self.section(y);
        let d = (s.zs - s.zb).max(1e-4);
        let q = ((s.zs - z) / d).clamp(0.0, 1.0);
        s.w * pw(1.0 - pw(q, s.pb), 1.0 / s.pb)
    }

    /// The base surface on the front quarter at half-breadth `x` and height `y`.
    fn base_x(&self, x: f64, y: f64) -> D3 {
        [x, y, self.section(y).front_z(x)]
    }

    /// The features at base point `p` (a displacement).
    fn features(&self, p: D3) -> D3 {
        let s = self.s;
        let (x, y) = (p[0], p[1]);
        let front = smooth(0.0, 0.25 * self.head_rx, p[2] - self.zs.at(y.min(self.glab[1])));
        let mut d = [0.0; 3];
        // Beside the nose, from its base up to its tip, the face falls back round the upper jaw so
        // that the wing stands out of the cheek with a groove behind it (the barrel below carries
        // it under the nose's base). ESTIMATE of ours, by looking (the library has no depth
        // for the alar crease): a third of the tip's protrusion, 7 mm on the typical man, from a third of the wing's half-breadth out to 1.15 of
        // it, easing back by 2.8 of it so that the cheekbone's swell keeps its own place.
        {
            let a = self.ala[0].max(0.008 * s);
            let h = (self.tip[1] - self.subnas[1]).max(0.004 * s);
            let across = smooth(0.30 * a, 1.10 * a, x) * (1.0 - smooth(1.30 * a, 2.50 * a, x));
            // Fading up from a third of the tip's rise to the cheek's apex, so that the cheek above
            // the wing comes forward over a long slope and draws no ledge.
            let up = smooth(self.m_up[1], self.subnas[1] + 0.003 * s, y) * (1.0 - smooth(self.subnas[1] + 0.3 * h, self.cheek[1], y));
            d[2] -= RECESS * self.nose_p() * across * up * front;
            // The groove round the wing (the alar crease): a ring just outside the wing's outline
            // (`Form::wing_ring`, 1 on the outline), behind it and over its top, never across the
            // nose's front nor under the sill, where the wing's base runs into the lip.
            let ring = self.wing_ring(x, y);
            let keep = smooth(0.45 * a, 0.75 * a, x) * smooth(self.subnas[1] - 0.4 * h, self.subnas[1] - 0.1 * h, y);
            d[2] -= CREASE_D * self.nose_p() * gauss((ring - CREASE_AT) / CREASE_W) * keep * front;
        }
        // Brow ridge: a soft, level bar over each eye, from beside the root of the nose (which
        // stays a shallow saddle) to past the pupil, fading toward the brow's outer end
        // (ESTIMATE widths). From the midline it rises to the share its inner end needs
        // (`brow_k_in`) at the inner end, and on to its full height three quarters of the way to
        // the peak.
        {
            let (xi, xf) = (self.brow_in[0].max(0.002 * s), (0.75 * self.brow_pk[0]).max(1.5 * self.brow_in[0]));
            // One smooth curve from midline (0) through `brow_in` (`brow_k_in`) to `xf` (1) without
            // a zero-slope inflection shelf at `xi` (two joined smoothsteps dipped row 26 col 2).
            let t = smooth(0.0, xf, x);
            let t_in = smooth(0.0, xf, xi);
            let rise = if self.brow_k_in <= 1e-4 {
                t * t
            } else if self.brow_k_in >= 1.0 - 1e-4 || t_in <= 1e-4 || t_in >= 1.0 - 1e-4 {
                t
            } else {
                let p = (dmath::ln_f64(self.brow_k_in) / dmath::ln_f64(t_in)).clamp(0.5, 2.5);
                pw(t, p)
            };
            let across = rise * (1.0 - smooth(self.brow_pk[0], self.brow_out[0] + 0.010 * s, x));
            let up = gauss((y - self.brow_bar_y()) / (BROW_BAR_W * s));
            d[2] += self.brow_h * across * up * front;
        }
        // The midline's own profile (the lips, the fold under them) over the face's smooth plane,
        // keeping its volume across half the mouth and tucking into the corners.
        if y < self.subnas[1] {
            let mc = self.corner[0].max(0.008 * s);
            let fade = 1.0 - smooth(0.50 * mc, 1.10 * mc, x);
            d[2] += (self.zf_mid.at(y) - self.zf.at(y)) * fade * front;
            // Anatomical 3-lobe upper lip (central tubercle + Cupid's bow peaks tapering cleanly
            // into the corners) and paired lower-lip cushions with a soft cylindrical corner tuck
            // into the modiolus so the lips wrap around the dental arch instead of sitting flat.
            let lens = 1.0 - smooth(0.32 * mc, 0.96 * mc, x);
            let (h_up, h_lo) = ((self.m_up[1] - self.stom[1]).max(0.003 * s), (self.stom[1] - self.m_lo[1]).max(0.003 * s));
            let (y_up, y_lo) = (lerp(self.stom[1], self.m_up[1], LIP_V_AT), lerp(self.stom[1], self.m_lo[1], LIP_V_AT));
            let up_tubercle = 0.74 + 0.26 * gauss(x / (0.26 * mc)) + 0.14 * gauss((x - 0.40 * mc) / (0.24 * mc));
            let lo_pillow = 0.80 + 0.24 * gauss((x - 0.24 * mc) / (0.36 * mc));
            let corner_tuck = gauss((x - 0.98 * mc) / (0.22 * mc)) * gauss((y - self.corner[1]) / (0.0065 * s));
            d[2] += LIP_UP_ROLL * s * up_tubercle * gauss((y - y_up) / (LIP_ROLL_W * h_up)) * lens * front;
            d[2] += LIP_LO_ROLL * s * lo_pillow * gauss((y - y_lo) / (LIP_ROLL_W * h_lo)) * lens * front;
            d[2] -= 0.0014 * s * corner_tuck * front;
        }
        // The masseter: a swell outward on the side of the face over the jaw's branch, fullest
        // between the mouth's and the ear's lobe's heights and a third of the way from the jaw's
        // angle forward to the zygion, so that the section there is widest in front of the angle
        // (as the reference heads' are) and the face does not fall back from the mouth like a
        // wedge (ESTIMATE of ours, by looking and by the head envelope's `widest_at`).
        {
            let ym = lerp(self.stom[1], self.ear_bot_y, MASS_Y);
            let zm = lerp(self.gonion[2], self.zygion[2], MASS_Z);
            let w = self.w.at(y);
            let side = smooth(0.70 * w, 0.90 * w, x);
            d[0] += MASS_X * s * side * gauss((p[2] - zm) / (MASS_RZ * s)) * gauss((y - ym) / (MASS_RY * s));
        }
        // The temple (the temporal fossa over the zygomatic arch): the face beside the orbit comes
        // back evenly from the zygion's height to the brow's outer end, from the eye's outer
        // corner outward, fading over TEMPLE_FADE (of the head) above and below; above the brow's
        // outer end, a gentle lateral temporal-fossa plane recess between the lateral orbital crest
        // and parietal boss keeps `temporal_fossa_recess_mm` cleanly concave (2.5-4.0 mm) with zero
        // impact on `brow_out`, `zygion`, or `tragion` landmarks.
        if self.temple_d > 0.0 {
            let across = smooth(self.eye_out[0] - 0.006 * s, self.brow_out[0], x);
            let (lo, hi) = (self.zygion[1].min(self.brow_out[1]), self.zygion[1].max(self.brow_out[1]));
            let band = smooth(lo - TEMPLE_FADE * s, lo, y) * (1.0 - smooth(hi, hi + TEMPLE_FADE * s, y));
            d[2] -= self.temple_d * across * band * front;
        }
        {
            let z_mid = 0.5 * (self.eye_out[2] + self.tragion[2]);
            let y_hi_fossa = self.glab[1] + 0.018 * s;
            let z_env = gauss((p[2] - z_mid) / (0.018 * s));
            let y_env = gauss((y - y_hi_fossa) / (0.022 * s)) * smooth(self.brow_out[1] + 0.002 * s, self.brow_out[1] + 0.014 * s, y);
            let x_env = smooth(self.brow_out[0] * 0.85, self.brow_out[0] + 0.014 * s, x);
            d[0] -= 0.0032 * s * z_env * y_env * x_env;
        }
        // Cheekbone: a broad swell at the cheek's apex, drawn out toward the zygion, paired with a
        // subtle submalar / buccal hollow beneath the zygomatic arch (Sheet 02: 1.5 cm cheek
        // contour depth) so the cheekbone & gonial jawline read as sculpted facial planes rather
        // than inflated baby cheeks (fading strictly to 0 at every pinned landmark).
        {
            let t = ((x - self.cheek[0]) / (self.zygion[0] - self.cheek[0]).max(0.01 * s)).clamp(-1.5, 1.2);
            let cy = lerp(self.cheek[1], self.zygion[1], t.max(0.0));
            let across = gauss(t / 0.9);
            let up = gauss((y - cy) / (0.016 * s));
            d[2] += self.cheek_h * across * up * front;

            // Broad submalar buccal hollow below the cheekbone and well lateral to the mouth
            // corner (`FORM_MEND 3.4`: spans >= 6 columns smoothly so no sharp 1-column crease
            // forms on `R_PHIL` at column 5 while preserving athletic cheek-plane definition).
            let y_hollow = lerp(self.stom[1], self.cheek[1], 0.44);
            let x_hollow = lerp(self.corner[0] * 1.60, self.gonion[0] * 0.90, 0.50);
            let h_x = gauss((x - x_hollow) / (0.022 * s)) * smooth(self.corner[0] * 1.25, self.corner[0] * 1.95, x);
            let h_y = gauss((y - y_hollow) / (0.018 * s)) * (1.0 - smooth(self.cheek[1] - 0.008 * s, self.cheek[1], y));
            let hollow_d = 0.0022 * s * h_x * h_y * front;
            d[2] -= hollow_d;
            d[0] -= 0.45 * hollow_d;
        }
        // Socket: a hollow round the eye, to the lid's front at the eye's middle. Widen the
        // medial falloff (`1.38 * half_w` toward the nose) so the medial orbital wall flows
        // organically into the nasal bridge instead of forming a steep vertical cliff at `eye_in`.
        {
            let half_w = 0.5 * (self.eye_out[0] - self.eye_in[0]).max(0.01 * s);
            let ex = 0.5 * (self.eye_in[0] + self.eye_out[0]);
            let sx_sock = if x < ex { 1.38 * half_w } else { 1.0 * half_w };
            let (ax, ay) = ((x - ex) / sx_sock, (y - self.pupil[1]) / (0.0135 * s));
            let t2 = ax * ax + ay * ay;
            let mid_clear = smooth(0.003 * s, 0.010 * s, x.abs());
            d[2] -= self.socket_d * dmath::exp_f64(-t2) * mid_clear * front;
        }
        // Lips' barrel: from above the mouth curves back from the midline to the corners (the
        // teeth behind it), from the chin up to the upper lip, handing over to the recess beside the
        // nose across the upper lip (a sharp hand-over at the nose's base drew a ledge across the
        // cheek); past the corners it eases out within half the mouth's half-breadth (ESTIMATE),
        // where the face's own planes turn back.
        {
            let q = x / self.corner[0].max(0.008 * s);
            let v = smooth(self.pog[1], self.sublab[1], y) * (1.0 - smooth(self.m_up[1], self.subnas[1] + 0.003 * s, y));
            let fall = gauss((q - 1.0).max(0.0) / 0.45);
            d[2] -= self.barrel_k * q * q * fall * v * front;
        }
        // The nose (FORM_MEND 3.2), last, over the face as it stands: the bridge's ridge, the tip's
        // lobule, the columella and two wings, each a smooth top joined to the face and to each
        // other by a soft maximum. Keep `NOSE_SOFT` crisp around the alar wings (`y <= tip[1]`)
        // while widening the fillet smoothly along the upper bridge (`0.0015 -> 0.0040`) so the
        // nasal sidewall flows into the medial orbit/cheek without a sharp vertical crease.
        if y > self.subnas[1] - 0.004 * s && y < self.glab[1] && x < 1.6 * self.ala[0] {
            let face_z = p[2] + d[2];
            let top = self.nose_top(x, y, face_z);
            if top.is_finite() {
                let bridge_t = smooth(self.tip[1], self.glab[1] - 0.006 * s, y);
                let side_t = smooth(0.004 * s, 0.011 * s, x.abs());
                let nose_soft = lerp(NOSE_SOFT, 0.0065, bridge_t * side_t);
                d[2] += (smax(face_z, top, nose_soft * s) - face_z) * front;
            }
        }
        d
    }

    /// The height of the brow's bar (ESTIMATE: 55 % of the way from the orbit's rim up to the
    /// brow's peak).
    fn brow_bar_y(&self) -> f64 {
        lerp(self.brow_orb[1], self.brow_pk[1], 0.55)
    }

    /// Where `(x, y)` lies against the wing's outline seen from the front: 1 on it, less inside,
    /// more outside (the outline's ellipse in its own radii, of power 2 in height).
    fn wing_ring(&self, x: f64, y: f64) -> f64 {
        let s = self.s;
        let (a, h) = (self.ala[0].max(0.006 * s), (self.tip[1] - self.subnas[1]).max(0.004 * s));
        let yw = self.subnas[1] + WING_Y * h;
        let qy = (y - yw) / (if y < yw { WING_RY_DOWN } else { WING_RY_UP } * h);
        let qx = ((x - WING_XC * a) / (WING_RX * a)).max(0.0);
        (qx * qx + qy * qy).sqrt()
    }

    /// The tip's protrusion in front of the subnasale (`nose.tip` less `face.subnasale` in depth).
    fn nose_p(&self) -> f64 {
        (self.tip[2] - self.subnas[2]).max(0.004 * self.s)
    }

    /// The nose's top surface's depth at `(x, y)`, the face there being at `face_z`: the highest of
    /// the bridge (a ridge on the face), the lobule round the tip, the columella under it and the
    /// wing (each `-inf` off its own outline). Sizes from the named points: the protrusion `P`, the
    /// wing's half-breadth `A` (`nose.ala`), the tip's rise `H` above the subnasale; every share is
    /// an ESTIMATE of ours set by looking at the clay pictures beside the reference heads.
    fn nose_top(&self, x: f64, y: f64, face_z: f64) -> f64 {
        let s = self.s;
        let (pp, a, h) = (self.nose_p(), self.ala[0].max(0.006 * s), (self.tip[1] - self.subnas[1]).max(0.004 * s));
        let mut top = f64::NEG_INFINITY;
        // The bridge: the midline's profile over the face, a rounded ridge `(1 - u^2)^1.2` across
        // its half-width, from the glabella down to the tip, where it is the nose's side walls, and
        // fading out under the tip over 45 % of its rise (ESTIMATE) into the nose's underside.
        if y > self.tip[1] - 0.45 * h {
            let under = smooth(self.tip[1] - 0.45 * h, self.tip[1], y);
            let rise = (self.dorsum.at(y) - self.zf.at(y)) * under;
            let u = x / self.dorsum_w.at(y).max(0.003 * s);
            if rise > 0.0 && u < 1.0 {
                // `pw(1 - u^2, 1.85)` tapers the nasal sidewall slope softly into `face_z` at `u -> 1`
                // instead of meeting the cheek/medial orbit with a sharp vertical curvature step.
                top = top.max(face_z + rise * pw(1.0 - u * u, 1.48));
            }
        }
        // The lobule: a rounded dome whose front is the tip, `LOB_RX` of the wing's half-breadth
        // across, reaching `LOB_RY_DOWN` of the tip's rise below it and `LOB_RY_UP` above it.
        {
            let rz = LOB_RZ * pp;
            let qx = x / (LOB_RX * a);
            let qy = (y - self.tip[1]) / (if y < self.tip[1] { LOB_RY_DOWN } else { LOB_RY_UP } * h);
            let q = 1.0 - qx * qx - qy * qy;
            if q > 0.0 {
                top = top.max(self.tip[2] - rz + rz * q.sqrt());
            }
        }
        // The columella: a narrow ridge from the subnasale forward and up under the lobule, nearly
        // level where it leaves the lip.
        {
            let t = (y - self.subnas[1]) / (COL_LEN * h);
            let u = x / (COL_W * a);
            if (0.0..=1.0).contains(&t) && u < 1.0 {
                let mid = self.subnas[2] + COL_REACH * pp * (1.0 - pw(1.0 - t, 2.5));
                top = top.max(mid - 0.10 * pp * u * u);
            }
        }
        // The wing: at each height, seen from above, half an ellipse whose outer end is the wing's
        // widest point (the landmark `nose.ala` at the subnasale's height), round in front where it
        // runs into the lobule; it is fullest just above the subnasale and narrows to nothing below
        // the nostril's sill and at the groove over its top (a superellipse of power 3 in height),
        // and its front leans forward as it rises.
        {
            let yw = self.subnas[1] + WING_Y * h;
            let qy = ((y - yw) / (if y < yw { WING_RY_DOWN } else { WING_RY_UP } * h)).abs();
            if qy < 1.0 {
                let g = pw(1.0 - qy * qy * qy, 1.0 / 3.0);
                let t = ((y - self.subnas[1]) / h).clamp(0.0, 1.0);
                let (xc, rx) = (WING_XC * a, WING_RX * a * g);
                let zc = self.ala[2] - (WING_ZC - WING_ZC_RISE * t) * pp;
                let rz = (WING_RZ + WING_RZ_RISE * t) * pp * g;
                let u = ((x - xc) / rx).max(0.0);
                if u < 1.0 {
                    top = top.max(zc + rz * (1.0 - u * u).sqrt());
                }
            }
        }
        top
    }

    /// The head's surface (base, features and fit) at azimuth `theta` and height `y`.
    fn at(&self, theta: f64, y: f64) -> D3 {
        let b = self.base(theta, y);
        let p = add(b, self.features(b));
        match &self.fit {
            Some(f) => add(p, f.at(b)),
            None => p,
        }
    }

    /// The surface at half-breadth `x` on the face and height `y`.
    fn at_x(&self, x: f64, y: f64) -> D3 {
        let b = self.base_x(x, y);
        let p = add(b, self.features(b));
        match &self.fit {
            Some(f) => add(p, f.at(b)),
            None => p,
        }
    }

    /// Fits the form through the named points of the face: each point's residual from the form
    /// at its own `(x, y)` is carried by [`Fit`].
    ///
    /// The fit is even across the midline (FORM_MEND 3.4, "the seam down the chin"): a point off
    /// the midline acts with its mirror image, so that what the fit adds to height and depth is
    /// even in `x` and what it adds to `x` is odd, nothing on the midplane. A point given on one
    /// side only left a field whose slope across `x = 0` was not zero, and the half mirrored met
    /// its image there at a roof (17.9 mm from the chin's side point, 25.4 mm from the mouth's
    /// corner). The points on the midline act once, as before.
    fn fit_to(&mut self, points: &[D3]) {
        let mut centres = Vec::with_capacity(points.len() * 2);
        let mut res = Vec::with_capacity(points.len() * 2);
        for &l in points {
            let b = self.base_x(l[0], l[1]);
            let p = add(b, self.features(b));
            let r = [0.0, 0.0, l[2] - p[2]];
            if b[0].abs() <= MIDLINE_EPS {
                centres.push([0.0, b[1], b[2]]);
                res.push(r);
            } else {
                centres.push(b);
                res.push(r);
                centres.push([-b[0], b[1], b[2]]);
                res.push([-r[0], r[1], r[2]]);
            }
        }
        // ESTIMATE: 40 mm of reach (scaled), wide enough that what it carries is a broad swell and
        // never a ripple between rows.
        self.fit = Some(Fit::solve(centres, &res, 0.040 * self.s));
    }

    /// Rows 14 and 15 divide the cheek between the nose's tip and the lower lid evenly (a third
    /// and two thirds of the way: rows spaced unevenly ripple under subdivision); the cheek's
    /// apex and the zygion lie between rows, on the form's fitted surface.
    fn row_cheek_y(&self) -> f64 {
        lerp(self.tip[1], self.eye_lo[1], 0.34)
    }

    fn row_zygion_y(&self) -> f64 {
        lerp(self.tip[1], self.eye_lo[1], 0.67)
    }

    /// Each face column's half-breadth as one smooth function of height, through the anchored
    /// rows (the chin, the mouth, the nose's base and tip, the cheek, the eye and the brow), so
    /// that a column runs smoothly up the face and never zigzags from row to row.
    fn column_curves(&self, yf: &[f64; ROWS]) -> Vec<Curve> {
        let keys = [R_POG, R_STOM, R_SUBNAS, R_NOS_LO, R_NOS_HI, R_TIP, R_CHEEK, R_EYE, R_BROW];
        (0..FRONT_COLS).map(|c| Curve::new(keys.iter().map(|&r| (yf[r], self.front_xs(r, yf[r])[c])).collect())).collect()
    }

    /// The front (face) height of each row.
    fn row_front_y(&self, neck_bot_y: f64, neck_mid_y: f64, throat_y: f64) -> [f64; ROWS] {
        let g = self.glab[1];
        let v = self.vert_y;
        [
            neck_bot_y,
            neck_mid_y,
            throat_y,
            lerp(self.menton[1], throat_y, 0.40),
            self.menton[1],
            self.pog[1],
            lerp(self.pog[1], self.sublab[1], 0.5),
            self.sublab[1],
            self.m_lo[1],
            lerp(self.m_lo[1], self.stom[1], LIP_V_AT),
            self.stom[1],
            lerp(self.stom[1], self.m_up[1], LIP_V_AT),
            self.m_up[1],
            lerp(self.m_up[1], self.subnas[1], 0.5),
            self.subnas[1],
            lerp(self.subnas[1], self.tip[1], NOS_LO_AT),
            lerp(self.subnas[1], self.tip[1], NOS_HI_AT),
            self.tip[1],
            self.row_cheek_y(),
            self.row_zygion_y(),
            self.eye_lo[1],
            self.pupil[1],
            self.eye_up[1],
            self.sellion[1].max(lerp(self.eye_up[1], self.brow_orb[1], 0.35)),
            self.brow_orb[1],
            g,
            lerp(g, v, FORE_ROWS[0]),
            lerp(g, v, FORE_ROWS[1]),
            lerp(g, v, FORE_ROWS[2]),
            lerp(g, v, FORE_ROWS[3]),
            lerp(g, v, FORE_ROWS[4]),
        ]
    }

    /// The half-breadths of the face's columns on row `r` (anchored on the named points and
    /// carried smoothly from row to row).
    fn front_xs(&self, r: usize, y: f64) -> [f64; FRONT_COLS] {
        // The eye's columns are the face's own; the other rows keep them wherever they can, and
        // move only the columns their named points need (so that a column runs straight up the
        // face). Columns 8 to 10 are placed by the side (see `build_half_cage`).
        let (ei, px, eo, zy) = (self.eye_in[0], self.pupil[0], self.eye_out[0], self.zygion[0]);
        let eye = [0.0, 0.42 * ei, 0.72 * ei, ei, 0.5 * (ei + px), px, 0.5 * (px + eo), eo, lerp(eo, zy, 0.45), lerp(eo, zy, 0.82), zy];
        // Keeps the columns from `from` on at least `gap` apart and no nearer the midline than the
        // eye's.
        let settle = |xs: &mut [f64; FRONT_COLS], from: usize, gap: f64| {
            for k in from..FRONT_COLS {
                xs[k] = eye[k].max(xs[k - 1] + gap);
            }
        };
        let gap = 0.004 * self.s;
        let cs = self.chin_side[0];
        let chin = {
            let mut xs = [0.0, cs / 3.0, 2.0 * cs / 3.0, cs, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            settle(&mut xs, 4, gap);
            xs
        };
        let mc = self.corner[0];
        let mouth = {
            let mut xs = [0.0, 0.25 * mc, 0.5 * mc, 0.75 * mc, mc, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            settle(&mut xs, 5, gap);
            xs
        };
        let a = self.ala[0];
        // Under the nose and up to its tip: the columella's edge (column 1), the nostril's outer
        // edge and the wing's middle (2), the wing's widest point (3, `nose.ala`), the cheek beside
        // the wing (4, the eye's column): so each column runs nearly straight from the chin up past
        // the eye (a column that bulged out at the nose's rows drew a band across the cheek).
        let nose = {
            let mut xs = [0.0, NOSE_COL1 * a, NOSE_COL2 * a, a, CREASE_X * a, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            settle(&mut xs, 5, gap);
            xs
        };
        let brow = [0.0, self.brow_in[0], 0.5 * (self.brow_in[0] + ei), ei, 0.5 * (ei + px), self.brow_pk[0], 0.5 * (px + eo), eo, self.brow_out[0], lerp(self.brow_out[0], self.head_rx, 0.62), self.head_rx];
        let fore = {
            let w = self.section(y).w;
            let mut xs = [0.0; FRONT_COLS];
            for (k, slot) in xs.iter_mut().enumerate() {
                *slot = w * 0.93 * (k as f64 / (FRONT_COLS - 1) as f64);
            }
            xs
        };
        let mix = |p: &[f64; FRONT_COLS], q: &[f64; FRONT_COLS], t: f64| {
            let mut o = [0.0; FRONT_COLS];
            for k in 0..FRONT_COLS {
                o[k] = lerp(p[k], q[k], t);
            }
            o
        };
        match r {
            0..=R_SUBLAB => chin,
            R_LOWER..=R_UPPER => mouth,
            R_PHIL => mix(&mouth, &nose, 0.5),
            R_SUBNAS..=R_TIP => nose,
            R_CHEEK => {
                let mut xs = eye;
                xs[R_CHEEK_C] = self.cheek[0];
                xs
            }
            R_ZYG..=R_SELLION => eye,
            R_ORBIT => mix(&eye, &brow, 0.6),
            R_BROW => brow,
            R_FORE => mix(&brow, &fore, 0.85),
            _ => fore,
        }
    }
}

// =================================================================================================
// The cage

/// Builds the `+X` half-head pure-quad control cage: the grid of FORM_MEND 3.1 with its large
/// forms (3.2), the eye's socket rings, the openable lips and closed oral pocket, the nostril,
/// the ear lying back along the head, the crown cap and (when asked) the neck's bottom cap.
pub(super) fn build_half_cage(lm: &HeadLandmarks, skin_c: Rgba, lip_c: Rgba, cap_neck_bottom: bool, cc_neck: bool, hero_ear: bool) -> HalfHeadCage {
    build_half_cage_with(lm, skin_c, lip_c, cap_neck_bottom, cc_neck, FAIR_PASSES, hero_ear)
}

/// [`build_half_cage`] with `fair_passes` passes of the fairing ([`fair_grid`]; `0`: none).
fn build_half_cage_with(lm: &HeadLandmarks, skin_c: Rgba, lip_c: Rgba, cap_neck_bottom: bool, cc_neck: bool, fair_passes: usize, hero_ear: bool) -> HalfHeadCage {
    let pt = |n: &str| lm.req_pt(n);
    let menton = pt("head.face.menton");
    let head_h = (lm.vertex[1] - menton[1]).max(0.14 * lm.face_scale);
    let s = head_h / 0.230;
    let fs = lm.face_scale;
    let neck_z = lm.neck_head[2];
    let [nb_rx, nb_rz] = lm.neck_base_half;
    let nr = lm.neck_mid_radius;
    let neck_bot_y = lm.neck_bottom_y;
    let neck_mid_y = lm.neck_mid_y();

    // --- The neck: collar (MEASURED `neck_circumference_base`, welded to the torso), middle
    // (MEASURED `neck_circumference`) and the throat's ring under the jaw. The spine (the neck's
    // bone) runs up at `neck_z`; ESTIMATE: the neck's section sits a little forward of it and more
    // so as it rises (3 % of its radius at the middle, 6 % at the throat), so its back leans
    // forward and the back of the skull overhangs its nape. Its middle keeps the measured girth
    // on an ellipse a little deeper than wide (94 % across, 106 % deep: the girth of a circle to
    // within 0.2 %), so the jaw's angles stand out beside it; the throat's ring under the jaw is
    // narrower still (80 % across) and shallower in front (84 %) than behind (98 %), where the
    // nape runs up into the occiput.
    let z1 = neck_z + 0.03 * nr;
    let z2 = neck_z + 0.06 * nr;
    let r2_x = nr * 0.84;
    let r2_zf = nr * 0.93;
    let r2_zb = nr * 1.01;
    let r2_z = 0.5 * (r2_zf + r2_zb);
    let target_r1x = nr * 0.94;
    let target_r1z = nr * 1.06;
    let (r1_x, r1_z) = if cc_neck {
        // Under Catmull-Clark a 20-gon shrinks radially by 1/1.0135 and the middle row averages
        // (1/8) row 0 + (6/8) row 1 + (1/8) row 2: solve row 1 so the smooth neck keeps its girth.
        const CC_20GON: f64 = 1.0135;
        (
            ((target_r1x * CC_20GON - 0.125 * nb_rx - 0.125 * r2_x) / 0.75).clamp(0.84 * nr, 1.22 * nr),
            ((target_r1z * CC_20GON - 0.125 * nb_rz - 0.125 * r2_z) / 0.75).clamp(0.82 * nr, 1.20 * nr),
        )
    } else {
        (target_r1x, target_r1z)
    };
    let ear_bot = pt("head.ear_l.bottom");
    let gonion = pt("head.jaw.gonion_l");
    // ESTIMATE: the throat's point (the hyoid/cervicomental corner where the submental floor turns
    // cleanly into the anterior neck) sits 7.0 % of head height below menton (~15..16 mm,
    // anatomical hyoid plane) for an ideal 107..116 deg cervicomental angle with 0.0 mm submental
    // sag across Male and Female, while bounded-gradient anterior+lateral jaw weights keep
    // `+35 deg` pure-LBS jaw opening 100% flip-free; posteriorly the nape settles down toward the
    // anatomical inferior nuchal line (~17 mm below gonion) so the occiput sits naturally low over
    // the upper neck while keeping anterior throat `(z2 + r2_zf, throat_y)` 100% invariant.
    let throat_y = menton[1] - 0.070 * head_h;
    let nape_y = (gonion[1] - 0.017 * s).max(neck_mid_y + 0.014 * s);
    let throat_pt = |az: f64| -> D3 {
        let (x, z) = superellipse_pt(r2_x, 1.0, 2.0, az);
        let z = z * if z >= 0.0 { r2_zf } else { r2_zb };
        let y = lerp(throat_y, nape_y, smooth(40.0, 150.0, az));
        [if az <= 0.0 || az >= 180.0 { 0.0 } else { x }, y, z2 + z]
    };
    let neck_back_z = z2 - r2_zb;

    let mut form = Form::new(lm, (nape_y + 0.004 * s, neck_back_z - 0.004 * s));
    // The fit runs through every named point of the face the grid's surface carries.
    let fit_pts: Vec<D3> = [
        "head.face.glabella",
        "head.face.sellion",
        "head.brow_l.inner",
        "head.brow_l.peak",
        "head.brow_l.orbit",
        "head.brow_l.outer",
        "head.cheek_l.apex",
        "head.face.zygion_l",
        "head.nose.ala_l",
        "head.mouth.corner_l",
        "head.chin.side_l",
        "head.chin.pogonion",
        "head.face.menton",
        "head.mouth.sublabiale",
        "head.jaw.gonion_l",
        "head.nose.tip",
        "head.face.subnasale",
        "head.mouth.upper_mid",
        "head.mouth.stomion",
        "head.mouth.lower_mid",
    ]
    .iter()
    .map(|n| pt(n))
    .collect();
    form.fit_to(&fit_pts);

    let yf = form.row_front_y(neck_bot_y, neck_mid_y, throat_y);
    let ear_top = form.ear_top;

    // Row heights by column: level across the face, fanned up to the jaw's angle below the
    // mouth, along the ear at its columns, evenly up the back of the head.
    // On the side (from the jaw's angle through the ear's lobe and top) and up the back (from the
    // nape) the rows run through their named heights and the forehead's rows from its second on by
    // one smooth curve of the row's number, so that their spacing changes a little from row to
    // row: rows 4 mm apart under the ear's lobe and over its top beside its own rows 8 mm apart,
    // and under rows 15 mm apart on the forehead, drew level bands round the head at the ear's
    // lobe and top.
    let upper = |knots: &[(usize, f64)]| Curve::new(knots.iter().map(|&(r, y)| (r as f64, y)).chain((R_FORE + 1..ROWS).map(|r| (r as f64, yf[r]))).collect());
    let back_rows = upper(&[(R_SUB, nape_y + 0.010 * s)]);
    let side_rows = upper(&[(R_MENTON, gonion[1] - 0.004 * s), (EAR_R0, ear_bot[1]), (EAR_R1, ear_top[1])]);
    let y_back = |r: usize| -> f64 { if r > R_FORE { yf[r] } else { back_rows.at(r as f64) } };
    let y_side = |r: usize| -> f64 { if r > R_FORE { yf[r] } else { side_rows.at(r as f64) } };
    let row_y_face = |r: usize, c: usize| -> f64 {
        if c <= CORNER_C && (R_LOWER..=R_UPPER).contains(&r) && r != R_STOM {
            // The lips' rows close in on the corner (the red is tallest in the middle and ends at
            // the corner), the upper border rising to the bow's peaks over the philtrum's ridges:
            // each a share of the row's height above or below the seam (ESTIMATE of ours, by
            // looking; the heights in the middle are the landmarks').
            let t = c as f64 / CORNER_C as f64;
            let y_seam = lerp(form.stom[1], form.corner[1], t * t);
            let k = match r {
                R_UPPER => LIP_UP_TAPER[c],
                R_UPPER_V => LIP_UPV_TAPER[c],
                _ => LIP_LO_TAPER[c],
            };
            return y_seam + (yf[r] - form.stom[1]) * k;
        }
        if c < EAR_C0 {
            if (R_MENTON..EAR_R0).contains(&r) {
                // Rows below the nose fan up toward the jaw's angle (the gonion on the jaw's row).
                let y_jaw = lerp(gonion[1], ear_bot[1] - 0.004 * s, (r - R_MENTON) as f64 / (EAR_R0 - R_MENTON) as f64);
                // The chin's breadth stays level across midline while rising smoothly to gonion.
                return lerp(yf[r], y_jaw.max(yf[r]), smooth(2.2, 9.7, c as f64));
            }
            if r == R_EYE {
                let e_in = form.eye_in[1];
                let e_out = form.eye_out[1];
                return match c {
                    0..EYE_C0 => lerp(yf[r], e_in, c as f64 / EYE_C0 as f64),
                    EYE_C0..=EYE_C1 => lerp(e_in, e_out, (c - EYE_C0) as f64 / (EYE_C1 - EYE_C0) as f64),
                    // Columns 8 and 9 a third and two thirds of the way from the eye's outer corner
                    // to the ring column's place on the face (the side's columns take the side's
                    // rows below).
                    _ => lerp(e_out, yf[r], ((c - EYE_C1) as f64 / (FRONT_COLS - 1 - EYE_C1) as f64).min(1.0)),
                };
            }
            if r == R_SELLION && c > 0 {
                return lerp(form.eye_up[1], form.brow_orb[1], 0.35);
            }
            return yf[r];
        }
        let side = y_side(r);
        if c <= EAR_C1 {
            side
        } else {
            lerp(side, y_back(r), smooth(EAR_C1 as f64, (EAR_C1 + 3) as f64, c as f64))
        }
    };
    // A face row keeps its height (set by the features) near the midline and eases to the side's
    // evenly spaced rows across columns 6 to 10: rows spaced unevenly over a curved surface ripple
    // under subdivision, so only the face's middle has them.
    let row_y = |r: usize, c: usize| -> f64 {
        let face = row_y_face(r, c);
        if c >= EAR_C0 || r < R_MENTON {
            return face;
        }
        lerp(face, y_side(r), smooth(6.0, 10.0, c as f64))
    };

    // --- Grid positions.
    let col_x = form.column_curves(&yf);
    let ncols = |r: usize| {
        if r < R_THROAT {
            NECK_COLS
        } else if r == R_THROAT {
            THROAT_COLS
        } else {
            COLS
        }
    };
    let mut gpos: Vec<Vec<D3>> = (0..ROWS).map(|r| vec![[0.0; 3]; ncols(r)]).collect();
    let mut gcol: Vec<Vec<Rgba>> = (0..ROWS).map(|r| vec![skin_c; ncols(r)]).collect();
    let mut gwgt: Vec<Vec<[f64; 3]>> = (0..ROWS).map(|r| vec![[0.0, 1.0, 0.0]; ncols(r)]).collect();

    for r in R_MENTON..ROWS {
        for c in 0..COLS {
            if (SIDE_C0..RING_C).contains(&c) {
                // The side's columns, placed below once the ear's ring is seated.
                continue;
            }
            let y = row_y(r, c);
            let mut p = if c <= RING_C {
                // The turn from the face to the side is shared by three columns placed by the
                // section's half-breadth `w` at their own height: the ring column at its side
                // (99.5 %), column 9 at 94 % (through the zygion on the cheekbone's side), column 8
                // halfway from column 7. No column reaches past the side.
                let fc = if c == RING_C { FRONT_COLS - 1 } else { c };
                let w = form.section(y).w;
                let x_at = |k: usize| if r <= R_BROW { col_x[k].at(yf[r]) } else { form.front_xs(r, y)[k] };
                let x = match fc {
                    10 => 0.995 * w,
                    9 => 0.94 * w,
                    8 => 0.5 * (x_at(7) + 0.94 * w),
                    _ => x_at(fc),
                };
                let cap = w * (0.995 - 0.025 * (FRONT_COLS - 1 - fc) as f64);
                form.at_x(x.min(cap), y)
            } else {
                form.at(BACK_AZ[c - RING_C - 1], y)
            };
            if c == 0 || c == COLS - 1 {
                p[0] = 0.0;
            }
            // Upper orbital roof (`R_SELLION`, `c = 4..=6`): drape smoothly over the eyeball sphere
            // (matching HEAD's C-inf `smax` globe drape) so zero horizontal orbital-roof trench or
            // medial-wall vertical AO cliff forms while `ORBIT_DEPTH_L` stays comfortably in `[9, 24] mm`.
            if r == R_SELLION && (EYE_C0 + 1..EYE_C1).contains(&c) {
                let rl = lm.eye_radius + 0.0046 * fs;
                let (dx, dy) = (p[0] - form.eyec[0], p[1] - form.eyec[1]);
                let under = rl * rl - dx * dx - dy * dy;
                if under > 0.0 {
                    let z_lid = form.eyec[2] + under.sqrt();
                    p[2] = smax(p[2], z_lid, 0.0034 * fs);
                }
            }
            gpos[r][c] = p;
        }
    }
    // --- The ear's attachment (ring 0): the tilted oval through the ear's four named points on
    // the skull's plane at the tragion, round the patch's boundary.
    let tragion = form.tragion;
    let ear_front = pt("head.ear_l.front");
    let ear_back = pt("head.ear_l.back");
    let ear_c = [tragion[0], ear_front[1], 0.5 * (ear_front[2] + ear_back[2])];
    let ear_up_v = sub(ear_top, ear_c);
    let ear_fwd_v = sub(ear_front, ear_c);
    let ear_seat = tragion[0] - form.side_x(tragion[1], tragion[2]);
    let ear_oval = |ang_deg: f64| -> D3 {
        let (sn, cs) = dmath::sin_cos_deg(ang_deg);
        let p = add(ear_c, add(scale(ear_fwd_v, cs), scale(ear_up_v, sn)));
        // Seated on the skull's side (offset so that the tragion is on it).
        [form.side_x(p[1], p[2]) + ear_seat, p[1], p[2]]
    };
    let mut ear_ring0: Vec<(usize, usize)> = Vec::new();
    for c in EAR_C0..=EAR_C1 {
        ear_ring0.push((EAR_R0, c));
    }
    for r in EAR_R0 + 1..EAR_R1 {
        ear_ring0.push((r, EAR_C1));
    }
    for c in (EAR_C0..=EAR_C1).rev() {
        ear_ring0.push((EAR_R1, c));
    }
    for r in (EAR_R0 + 1..EAR_R1).rev() {
        ear_ring0.push((r, EAR_C0));
    }
    let n_ear = ear_ring0.len();
    let ear_step = 360.0 / n_ear as f64;
    let ear_bottom_at = (EAR_C1 - EAR_C0) / 2;
    for (k, &(r, c)) in ear_ring0.iter().enumerate() {
        // Angles run from the bottom (270) backward round the ear: back 180, top 90, front 0.
        let ang = 270.0 - (k as f64 - ear_bottom_at as f64) * ear_step;
        gpos[r][c] = ear_oval(ang);
    }
    let ear_mid_r = (EAR_R0 + EAR_R1) / 2;
    gpos[ear_mid_r + 1][EAR_C0] = tragion;

    // --- The side's columns (FORM_MEND 3.4): on every row from the jaw's angle up, between the
    // face's last column and the ring column, at equal shares of the arc between them, on the
    // side's own surface ([`SideSurface`]); above the temple they hand over to the form, placed by
    // arc on the dome.
    {
        let y_top = form.brow_out[1] + TEMPLE_FADE * s;
        let y_end = y_top + SIDE_TOP_FADE * s;
        let mut samples: Vec<(f64, f64, f64, f64)> = Vec::new();
        for row in gpos.iter().take(ROWS).skip(R_MENTON) {
            for p in [row[SIDE_C0 - 1], row[RING_C]] {
                if p[1] <= y_end {
                    samples.push((p[1], p[2], p[0], 1.0));
                }
            }
        }
        for p in [form.zygion, form.gonion, tragion, pt("head.ear_l.front")] {
            samples.push((p[1], p[2], p[0], SIDE_PIN_W));
        }
        let y_lo = gpos[R_MENTON][SIDE_C0 - 1][1].min(form.gonion[1]);
        let side = SideSurface::fit(&samples, 0.5 * (y_lo + y_end), 0.5 * (y_end - y_lo), tragion[2], 0.05 * s);
        // The arc from `a` to `b`: on the side's surface (its ends eased onto `a` and `b` for the
        // measuring only), or on the form between their half-breadths.
        const STEPS: usize = 48;
        let on_side = |a: D3, b: D3, t: f64| -> D3 {
            let (ea, eb) = (a[0] - side.x(a[1], a[2]), b[0] - side.x(b[1], b[2]));
            let at = |u: f64| -> D3 {
                let (y, z) = (lerp(a[1], b[1], u), lerp(a[2], b[2], u));
                [side.x(y, z) + lerp(ea, eb, u), y, z]
            };
            let u = arc_share(&at, t, STEPS);
            let (y, z) = (lerp(a[1], b[1], u), lerp(a[2], b[2], u));
            [side.x(y, z), y, z]
        };
        let on_form = |a: D3, b: D3, t: f64| -> D3 {
            let at = |u: f64| form.at_x(lerp(a[0], b[0], u), lerp(a[1], b[1], u));
            at(arc_share(&at, t, STEPS))
        };
        for row in gpos.iter_mut().take(ROWS).skip(R_MENTON) {
            let (a, b) = (row[SIDE_C0 - 1], row[RING_C]);
            let top = smooth(y_top, y_end, a[1]);
            for k in 0..SIDE_N {
                let t = (k + 1) as f64 / (SIDE_N + 1) as f64;
                let p = if top <= 0.0 {
                    on_side(a, b, t)
                } else if top >= 1.0 {
                    on_form(a, b, t)
                } else {
                    lerp3(on_side(a, b, t), on_form(a, b, t), top)
                };
                row[SIDE_C0 + k] = p;
            }
        }
    }

    // The submental row: smooth organic curve between `R_MENTON` and `R_THROAT` (`38..42%` tuck,
    // `39..48%` drop) preserving the full anterior Z-clearance before `R_THROAT` so `+35 deg`
    // pure-LBS jaw opening stays 100% flip-free (`jaw35_submental_flips == 0`) while keeping
    // `submental_sag_mm <= 2.5 mm` and `cervicomental_angle_deg ∈ [106°, 122°]`.
    let az_about_neck = |p: D3| dmath::atan2_f64(p[0], p[2] - z2).to_degrees().clamp(0.0, 180.0);
    for c in 0..COLS {
        let j = gpos[R_MENTON][c];
        let t = throat_pt(az_about_neck(j));
        let mut p = if c <= RING_C {
            let tuck = lerp(0.38, 0.42, smooth(0.0, RING_C as f64, c as f64));
            let mut q = lerp3(j, t, tuck);
            let drop_share = lerp(0.39, 0.48, smooth(0.0, RING_C as f64, c as f64));
            q[1] = j[1] - drop_share * (j[1] - t[1]).max(0.0);
            q
        } else {
            lerp3(j, t, 0.5)
        };
        if c == 0 || c == COLS - 1 {
            p[0] = 0.0;
        }
        gpos[R_SUB][c] = p;
    }
    // The neck's rows: collar and mid-neck on the torso's 11 azimuths; row 2 (`R_THROAT`) carries
    // `THROAT_COLS = 15` columns after the first two staggered reductions (`REDUCE_LO`), and row 3
    // (`R_SUB`) carries `COLS = 19` columns after the second two (`REDUCE_HI`).
    let mut head_of_neck = [0usize; NECK_COLS];
    {
        let mut h = 0;
        for (j, &n) in REDUCE.iter().enumerate() {
            head_of_neck[j] = h;
            h += n;
        }
        head_of_neck[NECK_COLS - 1] = h;
    }
    let mut throat_of_neck = [0usize; NECK_COLS];
    {
        let mut t = 0;
        for (j, &n) in REDUCE_LO.iter().enumerate() {
            throat_of_neck[j] = t;
            t += n;
        }
        throat_of_neck[NECK_COLS - 1] = t;
    }
    let mut head_of_throat = [0usize; THROAT_COLS];
    {
        let mut h = 0;
        for (j, &n) in REDUCE_HI.iter().enumerate() {
            head_of_throat[j] = h;
            h += n;
        }
        head_of_throat[THROAT_COLS - 1] = h;
    }
    let mut throat_az = [0.0f64; THROAT_COLS];
    {
        let mut t = 0;
        for (j, &n) in REDUCE_LO.iter().enumerate() {
            for k in 0..n {
                throat_az[t + k] = lerp(NECK_AZ[j], NECK_AZ[j + 1], k as f64 / n as f64);
            }
            t += n;
        }
        throat_az[THROAT_COLS - 1] = 180.0;
    }
    // --- Weights [neck, head, jaw]: the jaw carries the face below the mouth to its angle,
    // tapering smoothly across the entire buccal cheek wall (`face.cheek_buccal`), nasolabial
    // fold (`face.nasolabial`), oral commissure (`face.mouth_commissure`), and submental throat
    // transition (`row 1 -> R_THROAT -> R_SUB -> R_MENTON`: `0.26 -> 0.58 -> 0.84 -> 0.98`) so
    // opening the jaw elastically recruits the cheek wall and submental floor without folding.
    const JAW_MENTON: [f64; COLS] = [0.98, 0.97, 0.95, 0.91, 0.85, 0.78, 0.70, 0.61, 0.52, 0.43, 0.34, 0.25, 0.16, 0.08, 0.02, 0.0, 0.0, 0.0, 0.0];
    const JAW_POG: [f64; COLS] = [0.98, 0.97, 0.95, 0.90, 0.83, 0.75, 0.67, 0.58, 0.48, 0.39, 0.29, 0.20, 0.11, 0.04, 0.0, 0.0, 0.0, 0.0, 0.0];
    const JAW_SUBLAB: [f64; COLS] = [0.99, 0.98, 0.95, 0.89, 0.81, 0.73, 0.64, 0.54, 0.44, 0.34, 0.24, 0.14, 0.06, 0.01, 0.0, 0.0, 0.0, 0.0, 0.0];
    const JAW_LOWER: [f64; COLS] = [0.99, 0.98, 0.94, 0.86, 0.76, 0.68, 0.59, 0.49, 0.39, 0.28, 0.17, 0.07, 0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    const JAW_LOWER_V_LIP: [f64; CORNER_C] = [1.0, 0.97, 0.89, 0.74];
    const JAW_UPPER_V_LIP: [f64; CORNER_C] = [0.0, 0.03, 0.10, 0.24];
    const JAW_UPPER_LIP: [f64; CORNER_C] = [0.0, 0.01, 0.05, 0.14];
    const JAW_CORNER: f64 = 0.48;
    for j in 0..NECK_COLS {
        let az = NECK_AZ[j];
        let (bx, bz) = superellipse_pt(nb_rx, nb_rz, 2.0, az);
        let (mx, mz) = superellipse_pt(r1_x, r1_z, 2.0, az);
        let edge = j == 0 || j == NECK_COLS - 1;
        gpos[0][j] = [if edge { 0.0 } else { bx }, neck_bot_y, neck_z + bz];
        gpos[1][j] = [if edge { 0.0 } else { mx }, neck_mid_y, z1 + mz];
        gwgt[0][j] = [1.0, 0.0, 0.0];
        let jw1 = 0.46 * (1.0 - smooth(24.0, 134.0, az));
        let nw1 = 0.78 * (1.0 - jw1);
        gwgt[1][j] = [nw1, (1.0 - nw1 - jw1).max(0.0), jw1];
    }
    for t in 0..THROAT_COLS {
        let az = throat_az[t];
        let edge = t == 0 || t == THROAT_COLS - 1;
        let az2 = 0.5 * (az + az_about_neck(gpos[R_SUB][head_of_throat[t]]));
        gpos[R_THROAT][t] = throat_pt(if edge { az } else { az2 });
        // Smooth monotonic anterior-larynx jaw weight ramp (`row 0 -> row 1 -> R_THROAT -> R_SUB
        // -> R_MENTON`: `0.0 -> 0.46 -> 0.68 -> 0.80 -> 0.98`) on the pole-free `0°..29°` anterior
        // larynx (`REDUCE_HI`), keeping `+35 deg` pure-LBS submental flips at 0 and
        // `cervicomental_angle_deg` cleanly inside `[106, 122]`.
        let jw = 0.68 * (1.0 - smooth(22.0, 145.0, az));
        let nw = 0.28 * (1.0 - jw);
        gwgt[R_THROAT][t] = [nw, (1.0 - nw - jw).max(0.0), jw];
    }
    for (r, row) in gwgt.iter_mut().enumerate().skip(R_SUB) {
        for (c, w) in row.iter_mut().enumerate().take(COLS) {
            let jw = if c < CORNER_C {
                match r {
                    R_SUB => 0.82 * JAW_MENTON[c],
                    R_MENTON => JAW_MENTON[c],
                    R_POG => JAW_POG[c],
                    R_SUBLAB | 6 => JAW_SUBLAB[c],
                    R_LOWER => JAW_LOWER[c],
                    R_LOWER_V => JAW_LOWER_V_LIP[c],
                    R_STOM => JAW_CORNER,
                    R_UPPER_V => JAW_UPPER_V_LIP[c],
                    R_UPPER => JAW_UPPER_LIP[c],
                    _ => 0.0,
                }
            } else {
                let alar_damp = if c == CORNER_C { 0.55 } else { 1.0 };
                match r {
                    R_SUB => 0.82 * JAW_MENTON[c],
                    R_MENTON => JAW_MENTON[c],
                    R_POG => JAW_POG[c],
                    6 => 0.5 * (JAW_POG[c] + JAW_SUBLAB[c]),
                    R_SUBLAB => JAW_SUBLAB[c],
                    R_LOWER => JAW_LOWER[c],
                    R_LOWER_V => 0.82 * JAW_LOWER[c],
                    R_STOM => (JAW_CORNER / JAW_LOWER[CORNER_C]) * JAW_LOWER[c],
                    R_UPPER_V => 0.50 * JAW_LOWER[c],
                    R_UPPER => 0.40 * JAW_LOWER[c],
                    R_PHIL => 0.34 * alar_damp * JAW_LOWER[c],
                    R_SUBNAS => 0.28 * alar_damp * JAW_LOWER[c],
                    R_NOS_LO => 0.23 * alar_damp * JAW_LOWER[c],
                    R_NOS_HI => 0.18 * alar_damp * JAW_LOWER[c],
                    R_TIP => 0.13 * alar_damp * JAW_LOWER[c],
                    R_CHEEK => 0.08 * alar_damp * JAW_LOWER[c],
                    R_ZYG => 0.04 * alar_damp * JAW_LOWER[c],
                    _ => 0.0,
                }
            };
            let sub_neck = if r == R_SUB { 0.02 * (1.0 - smooth(5.0, 13.0, c as f64)) } else { 0.0 };
            let nw = (sub_neck + if r <= R_POG && c > EAR_C0 { 0.12 } else { 0.0 }).min((1.0 - jw).max(0.0));
            *w = [nw, (1.0 - nw - jw).max(0.0), jw];
        }
    }

    // --- Colours: the lips' red fades cleanly to the corner while concentric loops keep full width.
    for c in 0..=CORNER_C {
        let t = c as f64 / CORNER_C as f64;
        let tip_fade = 1.0 - t * t;
        gcol[R_LOWER][c] = lerp_c(skin_c, lip_c, (0.62 * tip_fade) as f32);
        gcol[R_LOWER_V][c] = lerp_c(skin_c, lip_c, (0.95 * (1.0 - 0.82 * t * t)) as f32);
        gcol[R_STOM][c] = lerp_c(skin_c, lip_c, (1.0 - 0.82 * t * t) as f32);
        gcol[R_UPPER_V][c] = lerp_c(skin_c, lip_c, (0.90 * (1.0 - 0.82 * t * t)) as f32);
        gcol[R_UPPER][c] = lerp_c(skin_c, lip_c, (0.46 * tip_fade) as f32);
    }
    gcol[R_SUBNAS][0] = lerp_c(skin_c, DEFAULT_SOCKET, 0.10);
    gcol[R_SUBNAS][1] = lerp_c(skin_c, DEFAULT_SOCKET, 0.09);

    // --- The eye's orbital rim boundary on the main grid: the lids' own concentric loops live
    // inside `EYE_R0..=EYE_R1` x `EYE_C0..=EYE_C1` so all four orbital 5-poles sit on the quiet
    // bony rim >= 12 mm away from the lash margins and canthi. Keep `gpos[20..=22][3]` and
    // `gpos[20..=22][7]` smoothly on the medial/lateral orbital margin outside the canthi so the
    // concentric `orbicularis oculi` loops wrap cleanly around both canthi.
    let eye_in = form.eye_in;
    let eye_out = form.eye_out;
    // Lower the resting upper-eyelid margin by 1.56 mm (within the 2.0 mm ANSUR landmark
    // envelope) along an expanded globe shell (+1.40 mm) with an anatomical upper lid arch
    // (`exp = 0.66`) so the neutral upper lid cleanly drapes over the superior iris limbus and
    // both upper shoulders (`superior_sclera_show_px == 0`) while holding >= +0.85 mm orbital
    // clearance across all gaze, squint, and full blink poses with 0 eye self-intersections.
    let eye_up = {
        let y_drop = form.eye_up[1] - 0.00152 * fs;
        let (dx, dy) = (form.eye_up[0] - form.eyec[0], y_drop - form.eyec[1]);
        let r_u0 = norm(sub(form.eye_up, form.eyec)) + if hero_ear { 0.00046 } else { 0.00154 } * fs;
        let z_drop = form.eyec[2] + (r_u0 * r_u0 - dx * dx - dy * dy).max(0.0).sqrt();
        [form.eye_up[0], y_drop, z_drop.max(form.eye_up[2] + if hero_ear { 0.00036 } else { 0.00124 } * fs)]
    };
    // Seat the resting lower-eyelid lash margin `0.60 mm` closer to the globe on hero tier
    // (strictly within 2.0 mm landmark tolerance -> `~2.35 mm` physical lower tarsal shelf
    // thickness centered in `[1.6, 2.8]` with positive `LID_LO_GAP >= 0.01 mm` and 0-px wink seal).
    let eye_lo = if hero_ear {
        [form.eye_lo[0], form.eye_lo[1], form.eye_lo[2] - 0.00060 * fs]
    } else {
        let (dx, dy) = (form.eye_lo[0] - form.eyec[0], form.eye_lo[1] - form.eyec[1]);
        let r_l0 = norm(sub(form.eye_lo, form.eyec)) + 0.00145 * fs;
        let z_fwd = form.eyec[2] + (r_l0 * r_l0 - dx * dx - dy * dy).max(0.0).sqrt();
        [form.eye_lo[0], form.eye_lo[1], z_fwd.max(form.eye_lo[2] + 0.00125 * fs)]
    };
    let pupil = form.pupil;
    let eyec = form.eyec;
    let f_p = ((pupil[0] - eye_in[0]) / (eye_out[0] - eye_in[0]).max(1e-4)).clamp(0.2, 0.8);
    let r_up = norm(sub(eye_up, eyec));
    let r_lo = norm(sub(eye_lo, eyec));
    let lid_pt = |f: f64, upper: bool| -> D3 {
        let x = lerp(eye_in[0], eye_out[0], f);
        let yc = lerp(eye_in[1], eye_out[1], f);
        let yc_p = lerp(eye_in[1], eye_out[1], f_p);
        let span = if f < f_p { f_p } else { 1.0 - f_p };
        let q = (f - f_p) / span;
        let exp = if upper { 0.66 } else { 0.70 };
        let shape = pw((1.0 - q * q).max(0.0), exp);
        let (mid, rad) = if upper { (eye_up[1], r_up) } else { (eye_lo[1], r_lo) };
        let y = yc + (mid - yc_p) * shape;
        let (dx, dy) = (x - eyec[0], y - eyec[1]);
        let z_corner = lerp(eye_in[2], eye_out[2], f);
        let z = (eyec[2] + (rad * rad - dx * dx - dy * dy).max(0.0).sqrt()).max(z_corner);
        [x, y, z]
    };
    // Ease the medial/lateral orbital boundary gently across `R_EYE_LO..=R_EYE_UP` so all 3
    // concentric lid rings (`eye_sulcus -> eye_tarsal -> eye_lash`) hold >= 0.55 mm subdivided
    // edge length cleanly around both canthi (zero short-edge blink/shout strain spike!).
    for &(r, w_med, w_lat) in &[(R_EYE_LO, 0.30, 0.24), (R_EYE, 1.0, 0.80), (R_EYE_UP, 0.30, 0.30)] {
        if w_med > 0.0 {
            let y_in = gpos[r][EYE_C0][1];
            let x_med_target = lerp(gpos[r][EYE_C0 - 1][0], eye_in[0], 0.62);
            let x_med = lerp(gpos[r][EYE_C0][0], x_med_target, w_med);
            gpos[r][EYE_C0] = form.at_x(x_med, y_in);
        }
        if w_lat > 0.0 {
            let y_out = gpos[r][EYE_C1][1];
            let x_lat_target = lerp(eye_out[0], gpos[r][EYE_C1 + 1][0], 0.36);
            let x_lat = lerp(gpos[r][EYE_C1][0], x_lat_target, w_lat);
            gpos[r][EYE_C1] = form.at_x(x_lat, y_out);
        }
    }

    // --- The fairing (FORM_MEND 3.4): plain skin carries no form narrower than six rings. The
    // last step of laying the grid: the weights above do not read the places, and everything
    // below (the reductions' new vertices, the seam, the rings, the caps) is made from them.
    // Where a head column has no vertex on a neck row (inside a reduction) its line passes the
    // neck's ring at the column's share of the reduction, by azimuth, on the ring's own curve.
    let neck_line = |g: &[Vec<D3>], r: usize, c: usize| -> D3 {
        if r == R_THROAT {
            if let Some(t) = head_of_throat.iter().position(|&h| h == c) {
                return g[r][t];
            }
            let t = head_of_throat.iter().rposition(|&h| h < c).unwrap_or(0);
            let az = lerp(throat_az[t], throat_az[t + 1], (c - head_of_throat[t]) as f64 / REDUCE_HI[t] as f64);
            return throat_pt(0.5 * (az + az_about_neck(g[R_SUB][c])));
        }
        if let Some(j) = head_of_neck.iter().position(|&h| h == c) {
            return g[r][j];
        }
        let j = head_of_neck.iter().rposition(|&h| h < c).unwrap_or(0);
        let az = lerp(NECK_AZ[j], NECK_AZ[j + 1], (c - head_of_neck[j]) as f64 / REDUCE[j] as f64);
        match r {
            0 => {
                let (bx, bz) = superellipse_pt(nb_rx, nb_rz, 2.0, az);
                [bx, neck_bot_y, neck_z + bz]
            }
            _ => {
                let (mx, mz) = superellipse_pt(r1_x, r1_z, 2.0, az);
                [mx, neck_mid_y, z1 + mz]
            }
        }
    };
    let fair_steps = fair_grid(&mut gpos, fair_passes, FAIR_BOUND * s, &FairLines { head_of_neck, head_of_throat, neck_line: &neck_line });

    // --- Emit the grid's vertices with seam-clean UVs (u = 0.5 front midline .. 1.0 back). The
    // texture keeps the places the face's, the ring's and the cranium's columns had before the
    // side's columns came (sixteen equal steps); the side's columns divide the step from column 9
    // to the ring evenly.
    let row_v = |r: usize| 0.96 - 0.88 * (r as f64 / (ROWS - 1) as f64);
    let head_u = |c: usize| {
        let k = if c < SIDE_C0 {
            c as f64
        } else if c < RING_C {
            (SIDE_C0 - 1) as f64 + (c + 1 - SIDE_C0) as f64 / (SIDE_N + 1) as f64
        } else {
            (c - SIDE_N) as f64
        };
        0.50 + 0.50 * k / (COLS - 1 - SIDE_N) as f64
    };
    let grid_uv = |r: usize, c: usize| -> [f64; 2] {
        let hc = if r < R_THROAT {
            head_of_neck[c]
        } else if r == R_THROAT {
            head_of_throat[c]
        } else {
            c
        };
        [head_u(hc), row_v(r)]
    };
    let lerp2 = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let in_eye_patch = |r: usize, c: usize| r > EYE_R0 && r < EYE_R1 && c > EYE_C0 && c < EYE_C1;
    let in_mouth_patch = |r: usize, c: usize| r > MOUTH_R0 && r < MOUTH_R1 && c < MOUTH_C_OUT;
    let in_ear_patch = |r: usize, c: usize| r > EAR_R0 && r < EAR_R1 && c > EAR_C0 && c < EAR_C1;
    let mut mesh = QuadMesh::default();
    let mut gid: Vec<Vec<usize>> = (0..ROWS).map(|r| vec![usize::MAX; ncols(r)]).collect();
    for r in 0..ROWS {
        for c in 0..ncols(r) {
            if in_eye_patch(r, c) || in_mouth_patch(r, c) || in_ear_patch(r, c) {
                continue;
            }
            gid[r][c] = mesh.push_vert(QVert::with_uv(gpos[r][c], gcol[r][c], gwgt[r][c], grid_uv(r, c)));
        }
    }

    // --- Grid quads: the neck's collar strip, the two staggered reduction bands, and the head's
    // main grid (excluding the concentric eye, mouth/nasolabial, ear, and nostril patches).
    let l_neck = mesh.intern_loop("face.neck");
    let l_cranium = mesh.intern_loop("face.cranium");
    let l_nose = mesh.intern_loop("face.nose");
    let l_brow = mesh.intern_loop("face.brow_ridge");
    let l_cheek = mesh.intern_loop("face.cheek_buccal");
    let l_jaw = mesh.intern_loop("face.jaw_border");
    let l_eye_up = mesh.intern_loop("face.eyelid_upper");
    let l_eye_lo = mesh.intern_loop("face.eyelid_lower");
    let l_eye_sock = mesh.intern_loop("face.eye_socket");
    let l_lip_up = mesh.intern_loop("face.mouth_upper_lip");
    let l_lip_lo = mesh.intern_loop("face.mouth_lower_lip");
    let l_commissure = mesh.intern_loop("face.mouth_commissure");
    let l_oral = mesh.intern_loop("face.oral_cavity");
    let l_nasolabial = mesh.intern_loop("face.nasolabial");
    let l_ear = mesh.intern_loop("face.ear");
    for c in 0..NECK_COLS - 1 {
        mesh.push_quad([gid[0][c], gid[0][c + 1], gid[1][c + 1], gid[1][c]], l_neck);
    }
    let emit_reduce_band = |mesh: &mut QuadMesh, lo: &[usize], up: &[usize], spec: &[usize], split_jaw_cran: usize| {
        let mut h = 0;
        for (j, &n) in spec.iter().enumerate() {
            let lp = if j < split_jaw_cran { l_jaw } else { l_cranium };
            if n == 1 {
                mesh.push_quad([lo[j], lo[j + 1], up[h + 1], up[h]], lp);
            } else {
                let (b0, b1) = (lo[j], lo[j + 1]);
                let t = [up[h], up[h + 1], up[h + 2], up[h + 3]];
                let mut mk = |tv: usize, bt: f64| -> usize {
                    let vb0 = mesh.verts[b0].clone();
                    let vb1 = mesh.verts[b1].clone();
                    let vt = mesh.verts[tv].clone();
                    let mut v = QVert::avg(&[&vt, &vb0, &vb1]);
                    let mut bp = lerp3(vb0.pos, vb1.pos, bt);
                    // On posterior/lateral nape (`bp[2] < gonion[2]`, `hero_ear` only), lift the
                    // 4->1 reduction chord radially onto the curved neck cylinder around `(0, y, neck_z)`
                    // so `REDUCE_LO`/`REDUCE_HI` never sags `-2.8 mm` inward into a horizontal nape dent
                    // (zero change on anterior throat `bp[2] >= gonion[2]` -> `jaw35` & `cervicomental` untouched).
                    if hero_ear && (j >= split_jaw_cran || bp[2] < form.gonion[2]) {
                        let r0 = (vb0.pos[0] * vb0.pos[0] + (vb0.pos[2] - neck_z) * (vb0.pos[2] - neck_z)).sqrt();
                        let r1 = (vb1.pos[0] * vb1.pos[0] + (vb1.pos[2] - neck_z) * (vb1.pos[2] - neck_z)).sqrt();
                        let rb = (bp[0] * bp[0] + (bp[2] - neck_z) * (bp[2] - neck_z)).sqrt();
                        let r_tgt = lerp(r0, r1, bt);
                        if rb > 1e-6 && r_tgt > rb {
                            let sc = r_tgt / rb;
                            bp[0] *= sc;
                            bp[2] = neck_z + (bp[2] - neck_z) * sc;
                        }
                    }
                    v.pos = lerp3(vt.pos, bp, 0.5);
                    v.weights = lerp3(vt.weights, lerp3(vb0.weights, vb1.weights, bt), 0.5);
                    v.uv = lerp2(vt.uv, lerp2(vb0.uv, vb1.uv, bt), 0.5);
                    v.on_midline = false;
                    mesh.push_vert(v)
                };
                let n1 = mk(t[1], 0.30);
                let n2 = mk(t[2], 0.70);
                mesh.push_quad([b0, n1, t[1], t[0]], lp);
                mesh.push_quad([n1, n2, t[2], t[1]], lp);
                mesh.push_quad([n2, b1, t[3], t[2]], lp);
                mesh.push_quad([b0, b1, n2, n1], lp);
            }
            h += n;
        }
    };
    let _ = throat_of_neck;
    let r1_ids = gid[1].clone();
    let r2_ids = gid[R_THROAT].clone();
    let r3_ids = gid[R_SUB].clone();
    emit_reduce_band(&mut mesh, &r1_ids, &r2_ids, &REDUCE_LO, 6);
    emit_reduce_band(&mut mesh, &r2_ids, &r3_ids, &REDUCE_HI, 7);

    let in_eye = |c: usize, r: usize| (EYE_C0..EYE_C1).contains(&c) && (EYE_R0..EYE_R1).contains(&r);
    let in_mouth = |c: usize, r: usize| c < MOUTH_C_OUT && (MOUTH_R0..MOUTH_R1).contains(&r);
    let in_ear = |c: usize, r: usize| (EAR_C0..EAR_C1).contains(&c) && (EAR_R0..EAR_R1).contains(&r);
    let in_nostril = |c: usize, r: usize| c == 1 && r == R_SUBNAS;
    for r in R_SUB..ROWS - 1 {
        for c in 0..COLS - 1 {
            if in_eye(c, r) || in_mouth(c, r) || in_ear(c, r) || in_nostril(c, r) {
                continue;
            }
            let lp = mesh.intern_loop(head_grid_loop(r, c));
            mesh.push_quad([gid[r][c], gid[r][c + 1], gid[r + 1][c + 1], gid[r + 1][c]], lp);
        }
    }

    // --- Feature 0: the nostril, an opening in the nose's underside between the columella
    // (column 1) and the wing's rim (column 2), from the sill (the subnasale's row) forward to the
    // lobule (the row above): one deep recessed nostril chamber (5 pure quads).
    {
        let outer = [gid[R_SUBNAS][1], gid[R_SUBNAS][2], gid[R_NOS_LO][2], gid[R_NOS_LO][1]];
        let op = outer.map(|id| mesh.verts[id].pos);
        let ouv = outer.map(|id| mesh.verts[id].uv);
        let bilerp_p = |u: f64, v: f64| lerp3(lerp3(op[0], op[1], u), lerp3(op[3], op[2], u), v);
        let bilerp_uv = |u: f64, v: f64| lerp2(lerp2(ouv[0], ouv[1], u), lerp2(ouv[3], ouv[2], u), v);
        let rise = (form.tip[1] - form.subnas[1]).abs().max(0.005 * s);
        let deep_uv_params: [(f64, f64); 4] = [(0.18, 0.22), (0.82, 0.22), (0.80, 0.78), (0.20, 0.78)];
        let mut n_deep = [0usize; 4];
        let deep_col = lerp_c(skin_c, DEFAULT_SOCKET, 0.72);
        for k in 0..4 {
            let (u, v) = deep_uv_params[k];
            let mut pd = bilerp_p(u, v);
            pd[1] += 0.42 * rise;
            n_deep[k] = mesh.push_vert(QVert::with_uv(pd, deep_col, [0.0, 1.0, 0.0], bilerp_uv(u, v)));
        }
        for k in 0..4 {
            let kn = (k + 1) % 4;
            mesh.push_quad([outer[k], outer[kn], n_deep[kn], n_deep[k]], l_nose);
        }
        mesh.push_quad(n_deep, l_nose);
    }

    // --- Crown cap (a strip of midline vertices over the crown ring) and the neck's bottom cap.
    let top = ROWS - 1;
    let vert_y = lm.vertex[1];
    let y_ring = gpos[top][0][1];
    let mut crown_mid = [0usize; COLS];
    for (i, slot) in crown_mid.iter_mut().enumerate().take(COLS - 2).skip(2) {
        let t = (i - 1) as f64 / (COLS - 3) as f64;
        let z = gpos[top][0][2] * (1.0 - t) + gpos[top][COLS - 1][2] * t;
        // Smooth true elliptical cranial vault arch (eliminates the flat mesa silhouette in
        // profile while compensating Catmull-Clark subdiv-2 vertex shrinkage by +0.6 mm so
        // `truncus` stature & armpit/crotch anchors hold within < 0.3 mm at both L1 and L2).
        let arch = dmath::sin_cos_deg((t * 180.0).clamp(0.0, 180.0)).0.max(0.0);
        let y = y_ring + (vert_y - y_ring) * (0.06 + 0.94 * arch) + 0.0006 * s * arch;
        *slot = mesh.push_vert(QVert::with_uv([0.0, y, z], skin_c, [0.0, 1.0, 0.0], [0.50 + 0.50 * t, 0.02]));
    }
    mesh.push_quad([gid[top][0], gid[top][1], gid[top][2], crown_mid[2]], l_cranium);
    for i in 2..(COLS - 3) {
        mesh.push_quad([gid[top][i], gid[top][i + 1], crown_mid[i + 1], crown_mid[i]], l_cranium);
    }
    mesh.push_quad([gid[top][COLS - 3], gid[top][COLS - 2], gid[top][COLS - 1], crown_mid[COLS - 3]], l_cranium);
    if cap_neck_bottom {
        let z_mid = 0.5 * (gpos[0][0][2] + gpos[0][NECK_COLS - 1][2]);
        let m_c = mesh.push_vert(QVert::with_uv([0.0, neck_bot_y, z_mid], skin_c, [1.0, 0.0, 0.0], [0.75, 0.99]));
        let c_mid = mesh.push_vert(QVert::with_uv([0.52 * nb_rx, neck_bot_y, z_mid], skin_c, [1.0, 0.0, 0.0], [0.75, 0.99]));
        mesh.push_quad([gid[0][2], gid[0][1], gid[0][0], m_c], l_neck);
        mesh.push_quad([gid[0][3], gid[0][2], m_c, c_mid], l_neck);
        mesh.push_quad([gid[0][5], gid[0][4], gid[0][3], c_mid], l_neck);
        mesh.push_quad([gid[0][7], gid[0][6], gid[0][5], c_mid], l_neck);
        mesh.push_quad([gid[0][8], gid[0][7], c_mid, m_c], l_neck);
        mesh.push_quad([gid[0][10], gid[0][9], gid[0][8], m_c], l_neck);
    }

    // --- Feature 1: Concentric `orbicularis oculi` eyelid loops + recessed socket + pole-free
    // back cap on the 16-vertex orbital boundary (`EYE_R0..=EYE_R1` x `EYE_C0..=EYE_C1`).
    // All four standard 5-poles sit on the quiet bony orbital rim (`(19,3), (19,7), (23,3), (23,7)`),
    // leaving 0 irregular poles anywhere on the upper/lower tarsal plates or lash margins!
    // On `hero_ear`, widen the lateral/medial orbital boundary columns (`EYE_C0`, `EYE_C1` on rows
    // `EYE_R0+1..=EYE_R1-1`) off `eye_in`/`eye_out` (zero Z-dent at the lower-outer cheek corner
    // `(EYE_R0, EYE_C1)`!) so `eye_orbit -> eye_sulcus -> eye_tarsal -> eye_lash` glides smoothly
    // along the temple & nasal sidewall instead of diving straight back along `-Z` at `Δx = 0`.
    if hero_ear {
        for &(r, wx, wz) in &[
            (EYE_R0, 0.20f64, 0.18f64),
            (EYE_R0 + 1, 0.65, 0.65),
            (R_EYE, 1.0, 0.92),
            (EYE_R1 - 1, 0.65, 0.55),
            (EYE_R1, 0.20, 0.18),
        ] {
            let v_out = gid[r][EYE_C1];
            let p_col8 = mesh.verts[gid[r][EYE_C1 + 1]].pos;
            let p_o = mesh.verts[v_out].pos;
            let dx_lat = (0.0033 * fs).min(0.41 * (p_col8[0] - p_o[0]).max(0.0));
            mesh.verts[v_out].pos[0] += dx_lat * wx;
            mesh.verts[v_out].pos[2] -= 0.0022 * fs * wz;

            let v_in = gid[r][EYE_C0];
            let v_col2 = gid[r][EYE_C0 - 1];
            let p_col2 = mesh.verts[v_col2].pos;
            let p_i = mesh.verts[v_in].pos;
            let dx_med = (0.0010 * fs).min(0.26 * (p_i[0] - p_col2[0]).max(0.0));
            mesh.verts[v_in].pos[0] -= dx_med * wx;
            mesh.verts[v_in].pos[2] -= 0.0011 * fs * wz;
            mesh.verts[v_col2].pos[2] -= 0.0005 * fs * wz;
        }
    }
    let mut eye_orbit: Vec<usize> = Vec::with_capacity(16);
    eye_orbit.extend_from_slice(&gid[EYE_R0][EYE_C0..=EYE_C1]);
    for row in &gid[(EYE_R0 + 1)..EYE_R1] {
        eye_orbit.push(row[EYE_C1]);
    }
    for c in (EYE_C0..=EYE_C1).rev() {
        eye_orbit.push(gid[EYE_R1][c]);
    }
    for r in ((EYE_R0 + 1)..EYE_R1).rev() {
        eye_orbit.push(gid[r][EYE_C0]);
    }
    let n_eye = eye_orbit.len(); // 16: k=2 lower mid, k=6 outer canthus, k=10 upper mid, k=14 inner canthus
    let canthus_out = 6usize;
    let canthus_in = 14usize;
    let eye_uv_c = lerp2(grid_uv(R_EYE, EYE_C0), grid_uv(R_EYE, EYE_C1), 0.5);
    let mut eye_sulcus = vec![0usize; n_eye];
    let mut eye_tarsal = vec![0usize; n_eye];
    let mut eye_lash = vec![0usize; n_eye];
    let mut eye_lid = vec![0usize; n_eye];
    let mut eye_margin_post = vec![0usize; n_eye];
    let mut eye_sac = vec![0usize; n_eye];
    let mut eye_inner = vec![0usize; n_eye];
    // Compact spherical conjunctival socket clearing the eyeball by >= +0.85 mm across rest, gaze,
    // squint, and full 40-deg blink while `eye_margin_post` hugs the globe closely across all 32
    // arc stations (`LID_UP_ARC`/`LID_LO_ARC` p95 <= 0.85 mm) with a 2.0-2.2 mm 3-band beveled
    // tarsal margin (`eye_lash -> eye_lid -> eye_margin_post`) and curved `eye_sulcus` fold.
    let r_back = lm.eye_radius + if hero_ear { 0.0120 } else { 0.0102 } * fs;
    let on_ball = |r: f64, theta: f64, cs: f64, sn: f64| -> D3 {
        let (st, ct) = dmath::sin_cos_f64(theta);
        [eyec[0] + r * st * cs, eyec[1] + r * st * sn, eyec[2] + r * ct]
    };
    // Exact lash-margin parameter `f in [0, 1]` from `eye_in` to `eye_out` for every ring index `k`:
    // lower half k=14 (in) -> 15 -> 0 -> 1 -> 2 (lo) -> 3 -> 4 -> 5 -> 6 (out)
    // upper half k=6 (out) -> 7 -> 8 -> 9 -> 10 (up) -> 11 -> 12 -> 13 -> 14 (in)
    let lo_fs = if hero_ear {
        [0.0, 0.105, 0.215, 0.345, f_p, lerp(f_p, 1.0, 0.32), lerp(f_p, 1.0, 0.59), lerp(f_p, 1.0, 0.80), 1.0]
    } else {
        [0.0, 0.09, 0.20, 0.34, f_p, lerp(f_p, 1.0, 0.34), lerp(f_p, 1.0, 0.64), lerp(f_p, 1.0, 0.85), 1.0]
    };
    let lash_pos = |k: usize| -> D3 {
        if k == canthus_in {
            eye_in
        } else if k == canthus_out {
            eye_out
        } else if k == 2 {
            eye_lo
        } else if k == 10 {
            eye_up
        } else if k > canthus_out && k < canthus_in {
            // Upper lid: k = 7..13 (from outer toward inner)
            let idx = canthus_in - k; // 7..1
            lid_pt(lo_fs[idx], true)
        } else {
            // Lower lid: k = 15, 0, 1, 3, 4, 5
            let idx = (k + n_eye - canthus_in) % n_eye; // 1..7
            lid_pt(lo_fs[idx], false)
        }
    };
    for k in 0..n_eye {
        let p_orb = mesh.verts[eye_orbit[k]].pos;
        let uv_orb = mesh.verts[eye_orbit[k]].uv;
        let w_orb = mesh.verts[eye_orbit[k]].weights;
        let p_lash = lash_pos(k);
        let is_upper_k = k > canthus_out && k < canthus_in;
        let d_canth = ((k as isize - canthus_out as isize).abs().min((k as isize - canthus_in as isize).abs()))
            .min(n_eye as isize - (k as isize - canthus_in as isize).abs()) as f64;
        let canth_fade = if hero_ear {
            if is_upper_k { smooth(0.0, 2.2, d_canth) } else { smooth(0.5, 2.5, d_canth) }
        } else {
            smooth(0.5, 2.5, d_canth)
        };

        let v0 = sub(p_lash, eyec);
        let r0 = norm(v0).max(lm.eye_radius + 0.0015 * fs);
        let xy0 = (v0[0] * v0[0] + v0[1] * v0[1]).sqrt().max(1e-6);
        let (cs, sn) = (v0[0] / xy0, v0[1] / xy0);
        let theta0 = dmath::atan2_f64(xy0, v0[2]);
        let lat_out = cs.max(0.0);
        let lat2 = lat_out * lat_out;

        // 1. `eye_sulcus` + `eye_tarsal`: smooth C2-continuous drape from `eye_orbit -> eye_sulcus
        //    -> eye_tarsal -> eye_lash` over the globe shell (monotone central spacing `0 -> 0.27
        //    -> 0.58 -> 1.0` keeps `face.eyelid_upper` tall for `BROW_TO_LID_RATIO <= 2.80` without
        //    changing topological hop depth for `build_blink_seam_targets`, eliminates the tight
        //    supporting loop under `R_SELLION` for `domain4`, and keeps `eye_tarsal[6] -> eye_lash[6]`
        //    generous at `canthus_out` (`t_tars = 0.40`) so `blink` strain stays `<= 42%`!).
        let lat_canth = smooth(0.82, 0.99, lat_out);
        let t_sulc = if k == canthus_out {
            if hero_ear { 0.18 } else { 0.26 }
        } else if k == canthus_in {
            if hero_ear { 0.24 } else { 0.26 }
        } else if is_upper_k {
            if hero_ear { lerp(0.25, 0.20, lat_canth) } else { lerp(0.36, 0.26, lat_canth) }
        } else {
            0.19
        };
        let t_tars = if k == canthus_out {
            if hero_ear { 0.35 } else { 0.52 }
        } else if k == canthus_in {
            if hero_ear { 0.52 } else { 0.54 }
        } else if is_upper_k {
            if hero_ear { lerp(0.58, 0.44, lat_canth) } else { lerp(0.68, 0.52, lat_canth) }
        } else {
            lerp(0.44, 0.41, lat_canth)
        };
        let mut p_sulc = lerp3(p_orb, p_lash, t_sulc);
        let mut p_tars = lerp3(p_orb, p_lash, t_tars);

        // Smooth monotone pretarsal & sulcus globe drape (strictly clear of globe across 40° AU45
        // blink while matching `R_SELLION` `+4.7 mm` at `eye_sulcus` so `upper_orbit` stays clean
        // and meeting `eye_lash` flush on both upper lateral `k = 7, 8` and lower mid `k = 1..3`).
        let r_shell_s = lm.eye_radius + if is_upper_k {
            if hero_ear { lerp(0.0047, 0.0034, lat2) } else { lerp(0.0046, 0.0031, lat2) }
        } else if hero_ear {
            0.0026
        } else {
            0.0024
        } * fs;
        let r_shell_t = lm.eye_radius + if is_upper_k {
            if hero_ear { lerp(0.0041, 0.0030, lat2) } else { lerp(0.0046, 0.0031, lat2) }
        } else {
            0.0024
        } * fs;
        let vs = sub(p_sulc, eyec);
        let ds_xy = (vs[0] * vs[0] + vs[1] * vs[1]).sqrt();
        if ds_xy < r_shell_s * 0.98 && canth_fade > 0.0 {
            let rad_s = 1.0 - smooth(0.68 * r_shell_s, 0.98 * r_shell_s, ds_xy);
            let z_s = eyec[2] + (r_shell_s * r_shell_s - ds_xy * ds_xy).max(0.0).sqrt();
            let push_s = (z_s - p_sulc[2]).max(0.0);
            p_sulc[2] += push_s * (if is_upper_k { if hero_ear { 0.92 } else { 0.72 } } else if hero_ear { 0.50 } else { 0.35 }) * canth_fade * rad_s;
        }
        let vt = sub(p_tars, eyec);
        let d_xy = (vt[0] * vt[0] + vt[1] * vt[1]).sqrt();
        if d_xy < r_shell_t * 0.99 && canth_fade > 0.0 {
            let rad_env = 1.0 - smooth(0.68 * r_shell_t, 0.98 * r_shell_t, d_xy);
            let z_shell = eyec[2] + (r_shell_t * r_shell_t - d_xy * d_xy).max(0.0).sqrt();
            let push = (z_shell - p_tars[2]).max(0.0);
            p_tars[2] += push * (if is_upper_k { 0.86 } else { 0.45 }) * canth_fade * rad_env;
        }
        // Keep the lower pretarsal band smoothly behind `p_lash` (`>= 0.55 mm` so `eye_tarsal ->
        // eye_lash` holds generous rest edge length >= 0.65 mm across all blink/shout phases).
        if !is_upper_k && canth_fade > 0.0 {
            let z_cap = p_lash[2] - 0.00055 * fs;
            if p_tars[2] > z_cap {
                p_tars[2] = lerp(p_tars[2], z_cap, 0.72 * canth_fade);
            }
        }

        let uv_sulc = lerp2(uv_orb, eye_uv_c, 0.16);
        let uv_tars = lerp2(uv_orb, eye_uv_c, 0.30);
        let uv_lash = lerp2(uv_orb, eye_uv_c, 0.44);
        let w_sulc = [0.0, 1.0 - 0.35 * w_orb[2], 0.35 * w_orb[2]];
        let w_lid = [0.0, 1.0 - 0.12 * w_orb[2], 0.12 * w_orb[2]];
        eye_sulcus[k] = mesh.push_vert(QVert::with_uv(p_sulc, skin_c, w_sulc, uv_sulc));
        eye_tarsal[k] = mesh.push_vert(QVert::with_uv(p_tars, skin_c, w_lid, uv_tars));
        eye_lash[k] = mesh.push_vert(QVert::with_uv(p_lash, skin_c, [0.0, 1.0, 0.0], uv_lash));

        // 2. 3-band beveled tarsal margin (`eye_lash -> eye_lid -> eye_margin_post`, ~2.0-2.3 mm
        //    physical shelf thickness):
        //    - Hero tier (`hero_ear == true`, using spherical-drape FACS blink with `0.000 mm`
        //      eye penetration): hugs the globe closely (`r_post_off = 0.04..0.46 mm`, `r_sac =
        //      1.6 mm`) so Catmull-Clark settles `eye_margin_post` at `<= 0.75 mm` (`LID_UP_ARC`
        //      & `LID_LO_ARC` p95 <= 0.85 mm, max <= 1.35 mm) with `C3 LID_*_GAP >= 0.0 mm`.
        //    - Standard tier (`hero_ear == false`, pure-LBS 29/41-bone rig): maintains safe
        //      pure-LBS clearance (`>= 0.85 mm` across rest, gaze, squint, and +40° AU45 blink).
        let med_in = (-cs).max(0.0);
        let med2 = med_in * med_in;
        let mid_lat = 4.0 * lat2 * (1.0 - lat2);
        let mid_med = 4.0 * med2 * (1.0 - med2);
        let r_post_off = if hero_ear {
            if k == canthus_out {
                0.00032 * fs
            } else if k == canthus_in {
                0.00034 * fs
            } else if is_upper_k {
                lerp(0.00058, 0.00018, lat2) * fs
            } else {
                (lerp(0.00051, 0.00028, lat2) + 0.00011 * mid_lat + 0.000045 * mid_med + 0.000085 * med2) * fs
            }
        } else if k == canthus_in || k == canthus_out {
            0.00225 * fs
        } else if is_upper_k {
            lerp(0.00315, 0.00260, lat2) * fs
        } else {
            lerp(0.00220, 0.00205, lat2) * fs
        };
        // Keep `eye_margin_post` strictly outside `lm.eye_radius` at every station (including both
        // canthi `k = 6, 7, 13, 14`) while maintaining >= 0.50 mm radial margin behind `eye_lash`.
        let r_post = if hero_ear {
            let floor = lm.eye_radius + if k == canthus_out {
                0.00030
            } else if k == canthus_in {
                0.00032
            } else if is_upper_k {
                lerp(0.00056, 0.00016, lat2)
            } else {
                lerp(0.00049, 0.00026, lat2) + 0.00009 * mid_lat + 0.000025 * mid_med + 0.000065 * med2
            } * fs;
            (lm.eye_radius + r_post_off).min(r0 - 0.00050 * fs).max(floor)
        } else {
            (lm.eye_radius + r_post_off).min(r0 - 0.00045 * fs)
        };
        // Tuck `eye_lid` and `eye_margin_post` smoothly behind `eye_lash` (`Δtheta = +0.068/+0.044`
        // central for airtight `WINK = 0 px` across all 4 archetypes); the `Z`-only outer-canthus
        // harmonic fairing pass in `caelatura/face.rs` smooths the `k = 6` V-trough below `35°`
        // (zero `75°` normal split or `flipped = 1` in `d3_eye_zebra`) while keeping `eye_macro`
        // PASS, `blink` strain <= 43%, `LID_*_ARC p95 <= 0.85`, & `LID_*_GAP >= +0.01 mm`.
        let theta_post = if k == canthus_out {
            (theta0 + 0.141).min(1.56)
        } else if k == canthus_in {
            (theta0 + 0.100).min(1.50)
        } else if hero_ear {
            let shoulder = if is_upper_k {
                0.032 * med2 + 0.078 * lat2
            } else {
                0.045 * med2 + 0.088 * lat2
            };
            (theta0 + if is_upper_k { 0.068 } else { 0.044 } + shoulder).min(1.58)
        } else {
            (theta0 + if is_upper_k { lerp(0.125, 0.105, lat2) } else { lerp(0.145, 0.118, lat2) }).min(1.30)
        };
        let mut p_post = on_ball(r_post, theta_post, cs, sn);

        // Outward-convex quarter-round tarsal bevel tucked cleanly behind `eye_lash` (`Nz < 0`):
        // balanced `t_r = 0.43` upper / `0.34..0.52` lower keeps BOTH `eye_lash -> eye_lid` and
        // `eye_lid -> eye_margin_post` generous (`blink` strain <= 43% & `min_area >= 0.50`).
        let med4 = med2 * med2;
        let (t_r, t_th) = if hero_ear && k == canthus_out {
            (0.38, 0.41)
        } else if hero_ear && k == canthus_in {
            (0.58, 0.36)
        } else if hero_ear && is_upper_k {
            (lerp(0.466, 0.42, lat2) + 0.045 * med2, lerp(0.56, 0.54, lat2) - 0.02 * med2)
        } else if hero_ear {
            (lerp(0.34, 0.52, med4), lerp(0.56, 0.42, med4))
        } else {
            (0.50, 0.50)
        };
        let mut p_lid = on_ball(lerp(r0, r_post, t_r), lerp(theta0, theta_post, t_th), cs, sn);
        // Clear the medial lacrimal caruncle cleanly at `canthus_in` (`C3 LID_UP_GAP/LID_LO_GAP >= 0`)
        // without opening a medial `WINK` pinhole on `k = 13, 15`.
        if k == canthus_in {
            let cx_off = if hero_ear { 0.00062 } else { 0.00105 } * fs;
            let cz_off = if hero_ear { 0.00036 } else { 0.00050 } * fs;
            p_post[0] += cx_off;
            p_post[2] += cz_off;
            p_lid[0] += 0.55 * cx_off;
            p_lid[2] += 0.55 * cz_off;
        }

        // Restrict mucosa pinkness strictly to the medial caruncle (`canthus_in`) and wet inner
        // tarsal margin; keep `canthus_out` and lateral eyelid pure `skin_c`.
        let med_wet = 1.0 - smooth(0.05, 0.55, lat_out);
        let c_mid = if k == canthus_in {
            lerp_c(skin_c, lip_c, 0.30)
        } else if k == canthus_out {
            skin_c
        } else {
            lerp_c(skin_c, lip_c, (0.04 * med_wet) as f32)
        };
        let c_post = if k == canthus_in {
            lerp_c(skin_c, lip_c, 0.52)
        } else if k == canthus_out {
            skin_c
        } else {
            lerp_c(skin_c, lip_c, (0.10 * med_wet) as f32)
        };
        eye_lid[k] = mesh.push_vert(QVert::with_uv(p_lid, c_mid, [0.0, 1.0, 0.0], lerp2(uv_orb, eye_uv_c, 0.54)));
        eye_margin_post[k] = mesh.push_vert(QVert::with_uv(p_post, c_post, [0.0, 1.0, 0.0], lerp2(uv_orb, eye_uv_c, 0.64)));

        // Conjunctival fornix: compact `+1.88 mm -> +1.30 mm` upper (`LID_UP_ARC p95 <= 0.85 mm`
        // while keeping `C3 LID_UP_GAP >= +0.003 mm`), `+2.05 mm` at `canthus_out`, and `+8.8 mm`
        // on standard tier.
        let sup_fornix = smooth(0.16, 0.56, sn);
        let lat_sac = lat_out * (1.0 - 0.78 * sup_fornix);
        let lat_sac2 = lat_sac * lat_sac;
        let r_sac = if hero_ear {
            if is_upper_k {
                let sac_off = lerp(0.00186, 0.00130, lat2) + 0.00062 * med2;
                (lm.eye_radius + sac_off * fs).max(r_post + lerp(0.00126, 0.00088, lat2) * fs)
            } else if k == canthus_out {
                (lm.eye_radius + 0.00205 * fs).max(r_post + 0.00125 * fs)
            } else {
                let sac_off = lerp(0.00174, 0.00185, lat2) + 0.00078 * med2;
                (lm.eye_radius + sac_off * fs).max(r_post + 0.00134 * fs)
            }
        } else {
            (lm.eye_radius + lerp(0.0088, 0.0024, lat_sac2) * fs).max(r_post + 0.0005 * fs)
        };
        let theta_sac = if hero_ear {
            let add_th = lerp(0.58, 0.44, sup_fornix) + 0.13 * med2 + 0.04 * lat2;
            (theta_post + add_th).clamp(lerp(1.24, 1.14, sup_fornix) + 0.08 * med2, 2.02)
        } else {
            (theta_post + lerp(0.66, 0.48, sup_fornix)).clamp(lerp(1.24, 1.10, sup_fornix), 1.60)
        };
        let p_sac = on_ball(r_sac, theta_sac, cs, sn);
        eye_sac[k] = mesh.push_vert(QVert::with_uv(p_sac, lerp_c(skin_c, DEFAULT_SOCKET, 0.54), [0.0, 1.0, 0.0], lerp2(uv_orb, eye_uv_c, 0.76)));
        let p_in = on_ball(r_back, if hero_ear { 2.34 } else { 2.35 }, cs, sn);
        eye_inner[k] = mesh.push_vert(QVert::with_uv(p_in, DEFAULT_SOCKET, [0.0, 1.0, 0.0], lerp2(uv_orb, eye_uv_c, 0.88)));
    }
    // Smooth canthus-localized Z easing on `eye_sulcus` & `eye_tarsal` (`hero_ear == true`):
    // keeps `eye_tarsal[6]` laterally wide (`dx >= 2 mm`) and flush in `Z` with `eye_out` so
    // `n = (-dz, +dx)` points smoothly forward-outward (`+Z/+X`), while easing `k = 5, 7, 13, 15`
    // back smoothly in `Z` toward the canthi with ZERO inward `(X, Y)` lid squash!
    if hero_ear {
        let r_clear_lo = lm.eye_radius + 0.0020 * fs;
        for _ in 0..8 {
            let s_prev: Vec<D3> = eye_sulcus.iter().map(|&v| mesh.verts[v].pos).collect();
            let t_prev: Vec<D3> = eye_tarsal.iter().map(|&v| mesh.verts[v].pos).collect();
            for k in 0..n_eye {
                let kp = (k + n_eye - 1) % n_eye;
                let kn = (k + 1) % n_eye;
                let d_canth = ((k as isize - canthus_out as isize).abs().min((k as isize - canthus_in as isize).abs()))
                    .min(n_eye as isize - (k as isize - canthus_in as isize).abs());
                if d_canth > 2 {
                    continue;
                }
                let mut ps = s_prev[k];
                let mut pt_k = t_prev[k];
                if d_canth == 0 {
                    // Only align `Y` gently at `canthus_out`; NEVER pull `Z` forward ahead of
                    // `eye_out` into a protruding temple ridge (`[270, 186]`).
                    ps[1] = lerp(ps[1], 0.5 * (s_prev[kp][1] + s_prev[kn][1]), 0.35);
                    pt_k[1] = lerp(pt_k[1], 0.5 * (t_prev[kp][1] + t_prev[kn][1]), 0.35);
                    if k == canthus_in {
                        ps[2] = lerp(ps[2], 0.5 * (s_prev[kp][2] + s_prev[kn][2]), 0.25);
                        pt_k[2] = lerp(pt_k[2], 0.5 * (t_prev[kp][2] + t_prev[kn][2]), 0.25);
                    }
                } else {
                    let wz = if d_canth == 1 { 0.52 } else { 0.20 };
                    ps[2] = lerp(ps[2], 0.5 * (s_prev[kp][2] + s_prev[kn][2]), wz);
                    pt_k[2] = lerp(pt_k[2], 0.5 * (t_prev[kp][2] + t_prev[kn][2]), wz);
                }
                for p in [&mut ps, &mut pt_k] {
                    let v = sub(*p, eyec);
                    let r = norm(v);
                    if r < r_clear_lo && r > 1e-6 {
                        *p = add(eyec, scale(v, r_clear_lo / r));
                    }
                }
                mesh.verts[eye_sulcus[k]].pos = ps;
                mesh.verts[eye_tarsal[k]].pos = pt_k;
            }
        }
    }

    for k in 0..n_eye {
        let kn = (k + 1) % n_eye;
        let upper_k = k >= canthus_out && k < canthus_in;
        // Tag ONLY the 4 true superior supraorbital arch quads (`k = 8..12`, along `EYE_R1`) as
        // `face.brow_ridge`; medial orbital wall (`k = 12, 13`) joins `face.nose` and lateral/lower
        // orbital rim joins `face.cheek_buccal` so `face.eyelid_upper` and `face.eyelid_lower` keep
        // identical 4-band topological hop depth (`lash_up == lash_lo` in `build_blink_seam_targets`
        // -> `WINK == 0 px`) AND `Topo-Flow adj_ratio <= 2.20` with `0` critical poles!
        let lp_rim = if (8..12).contains(&k) {
            l_brow
        } else if k == 12 || k == 13 {
            l_nose
        } else {
            l_cheek
        };
        let lp_lid = if upper_k { l_eye_up } else { l_eye_lo };
        mesh.push_quad([eye_orbit[k], eye_orbit[kn], eye_sulcus[kn], eye_sulcus[k]], lp_rim);
        mesh.push_quad([eye_sulcus[k], eye_sulcus[kn], eye_tarsal[kn], eye_tarsal[k]], lp_lid);
        mesh.push_quad([eye_tarsal[k], eye_tarsal[kn], eye_lash[kn], eye_lash[k]], lp_lid);
        mesh.push_quad([eye_lash[k], eye_lash[kn], eye_lid[kn], eye_lid[k]], lp_lid);
        mesh.push_quad([eye_lid[k], eye_lid[kn], eye_margin_post[kn], eye_margin_post[k]], lp_lid);
        mesh.push_quad([eye_margin_post[k], eye_margin_post[kn], eye_sac[kn], eye_sac[k]], l_eye_sock);
        mesh.push_quad([eye_sac[k], eye_sac[kn], eye_inner[kn], eye_inner[k]], l_eye_sock);
    }
    // Pole-free 7-quad rear socket cap running horizontally from inner canthus (`14`) to outer (`6`).
    {
        let r = |j: usize| eye_inner[(canthus_in + j) % n_eye];
        let half = n_eye / 2;
        mesh.push_quad([r(n_eye - 1), r(0), r(1), r(n_eye - 2)], l_eye_sock);
        for i in 1..(half - 2) {
            mesh.push_quad([r(n_eye - 1 - i), r(i), r(i + 1), r(n_eye - 2 - i)], l_eye_sock);
        }
        mesh.push_quad([r(half + 1), r(half - 2), r(half - 1), r(half)], l_eye_sock);
    }

    // --- Feature 2: Concentric `orbicularis oris` + continuous sweeping `nasolabial -> malar ->
    // chin` mask loops + openable rolled lips + pole-free oral back cap!
    // Boundary `m_ring0[0..=16]` traces `(R_SUBLAB, 0..=5) -> (8..=12, 5) -> (R_PHIL, 5..=0)`:
    // - Its ONLY two 5-poles sit on the quiet lateral cheek/jaw flank `(7, 5)` and `(13, 5)`
    //   (`> 18 mm` away from every mouth/lip landmark).
    // - `m_open[8] = head.mouth.corner_l` has EXACT QUAD VALENCE 4 (eliminating the valence-9
    //   star pole!).
    // - `m_ring0 -> m_ring1` forms a true continuous diagonal `nasolabial -> malar -> chin` loop.
    let stom = form.stom;
    let corner = form.corner;
    let gap = 0.00018 * fs;
    let seam_pad = 0.0004 * fs;
    let mut m_ring0: Vec<usize> = Vec::with_capacity(17);
    m_ring0.extend_from_slice(&gid[MOUTH_R0][..=MOUTH_C_OUT]);
    for row in &gid[(MOUTH_R0 + 1)..MOUTH_R1] {
        m_ring0.push(row[MOUTH_C_OUT]);
    }
    for c in (0..=MOUTH_C_OUT).rev() {
        m_ring0.push(gid[MOUTH_R1][c]);
    }
    let n_m = m_ring0.len(); // 17 vertices, 16 edges
    let m_corner = n_m / 2; // 8: exact mouth corner
    let mouth_uv_c = grid_uv(R_STOM, 0);

    // Build exact `(x, y)` coordinates of `m_open`, `m_ring2` (vermilion roll), `m_ring1`
    // (outer vermilion border / Cupid's bow), and `m_orb` (concentric orbicularis-oris ring
    // between `m_ring0` and `m_ring1`), smooth tangentially to eliminate rectangular corners,
    // and evaluate on `form.at_x(x, y)`.
    let mut open_xy = vec![[0.0f64; 2]; n_m];
    let mut orb_xy = vec![[0.0f64; 2]; n_m];
    let mut r1_xy = vec![[0.0f64; 2]; n_m];
    let mut r2_xy = vec![[0.0f64; 2]; n_m];
    let y_lo_border = form.m_lo[1];
    let y_up_border = form.m_up[1];
    for k in 0..n_m {
        let lower = k < m_corner;
        let at_c = k == m_corner;
        let side_i = if lower { k } else { n_m - 1 - k };
        let t = side_i as f64 / m_corner as f64;
        let x_o = if side_i == 0 { 0.0 } else { t * corner[0] };
        // Preserve rest labial seam line smoothly (zero upward midline lift so Viseme::O vertical
        // aperture holds >= 8.6 mm while Cupid's bow & upper-lip tubercle stay sculpted in r1/z).
        let y_s = lerp(stom[1], corner[1], t * t);
        let y_o = if at_c {
            corner[1]
        } else if lower {
            y_s - gap * (1.0 - 0.15 * t)
        } else {
            y_s + gap * (1.0 - 0.15 * t)
        };
        open_xy[k] = [x_o, y_o];

        let p0 = mesh.verts[m_ring0[k]].pos;
        // Blend radially from lip seal to outer cheek boundary; pin exact midline heights at
        // `m_lo` (`k = 0`) and `m_up` (`k = 16`), with anatomical Cupid's bow peak near `t ~ 0.25`.
        let bow = if !lower && !at_c {
            0.16 * gauss((t - 0.25) / 0.16)
        } else {
            0.0
        };
        let f1 = if k == 0 {
            ((y_lo_border - y_o) / (p0[1] - y_o).min(-1e-5)).clamp(0.30, 0.72)
        } else if k == n_m - 1 {
            ((y_up_border - y_o) / (p0[1] - y_o).max(1e-5)).clamp(0.30, 0.72)
        } else if lower {
            lerp(0.54, 0.65, t * t)
        } else {
            lerp(0.46, 0.62, t * t) + bow * 0.22
        };
        let f_orb = lerp(f1, 1.0, 0.50);
        orb_xy[k] = [lerp(x_o, p0[0], f_orb), lerp(y_o, p0[1], f_orb)];
        r1_xy[k] = [lerp(x_o, p0[0], f1), lerp(y_o, p0[1], f1)];
        // Keep commissure `m_open -> m_ring2` strictly outward (`> corner[0]`) and isotropic with `m_orb`.
        let f2 = lerp(0.50, 0.56, t * t) * f1;
        r2_xy[k] = [lerp(x_o, p0[0], f2), lerp(y_o, p0[1], f2)];
    }
    // Two gentle tangential smoothing passes on `orb_xy`, `r1_xy`, & `r2_xy` (`1..n_m-1`) turn the
    // outer rectangle corners into true sweeping concentric ovals (`orbicularis oris` + nasolabial).
    for _ in 0..2 {
        let prev_o = orb_xy.clone();
        let prev1 = r1_xy.clone();
        let prev2 = r2_xy.clone();
        for k in 1..(n_m - 1) {
            orb_xy[k][0] = 0.25 * prev_o[k - 1][0] + 0.50 * prev_o[k][0] + 0.25 * prev_o[k + 1][0];
            orb_xy[k][1] = 0.25 * prev_o[k - 1][1] + 0.50 * prev_o[k][1] + 0.25 * prev_o[k + 1][1];
            // Lighter tangential smoothing near the Cupid's bow (`k = 13..=15`) keeps its M-arch crisp.
            let s1 = if k >= n_m - 4 { 0.16 } else { 0.25 };
            r1_xy[k][0] = s1 * prev1[k - 1][0] + (1.0 - 2.0 * s1) * prev1[k][0] + s1 * prev1[k + 1][0];
            r1_xy[k][1] = s1 * prev1[k - 1][1] + (1.0 - 2.0 * s1) * prev1[k][1] + s1 * prev1[k + 1][1];
            r2_xy[k][0] = 0.16 * prev2[k - 1][0] + 0.68 * prev2[k][0] + 0.16 * prev2[k + 1][0];
            r2_xy[k][1] = 0.16 * prev2[k - 1][1] + 0.68 * prev2[k][1] + 0.16 * prev2[k + 1][1];
        }
    }
    orb_xy[0][0] = 0.0;
    orb_xy[n_m - 1][0] = 0.0;
    r1_xy[0] = [0.0, y_lo_border];
    r1_xy[n_m - 1] = [0.0, y_up_border];
    r2_xy[0][0] = 0.0;
    r2_xy[n_m - 1][0] = 0.0;
    // Open the vertical fan of `m_ring2[7, 9]` slightly around `m_corner` (`±0.85 mm`) so the
    // subdivided commissure corner triangles have balanced `(dY, dZ)` alignment and never amplify
    // `u=0.75 -> u=1.00` shout extrapolation past `52%`.
    r2_xy[m_corner - 1][1] -= 0.00085 * fs;
    r2_xy[m_corner + 1][1] += 0.00085 * fs;

    let mut m_orb = vec![0usize; n_m];
    let mut m_ring1 = vec![0usize; n_m];
    let mut m_ring2 = vec![0usize; n_m];
    let mut m_open = vec![0usize; n_m];
    let mut m_roll = vec![0usize; n_m];
    let mut m_cav = vec![0usize; n_m];
    let mut min_cav_z = f64::INFINITY;
    for k in 0..n_m {
        let lower = k < m_corner;
        let at_c = k == m_corner;
        let mid = k == 0 || k == n_m - 1;
        let side_i = if lower { k } else { n_m - 1 - k };
        let t = side_i as f64 / m_corner as f64;
        let uv0 = mesh.verts[m_ring0[k]].uv;
        let w0 = mesh.verts[m_ring0[k]].weights;

        let jw_raw = if at_c {
            JAW_CORNER
        } else if lower {
            1.0 - (1.0 - JAW_CORNER) * pw(t, 1.45)
        } else {
            JAW_CORNER * pw(t, 1.55)
        };
        // Ease `m_open[7, 9]` gently toward `JAW_CORNER` while preserving full `1.45/1.55` opening
        // across all anterior teeth & gingiva (`k = 0..=6` and `10..=16`).
        let jw_open = if side_i == m_corner - 1 {
            lerp(jw_raw, JAW_CORNER, 0.35)
        } else {
            jw_raw
        };
        let w_open = [0.0, 1.0 - jw_open, jw_open];
        let w_r2 = lerp3(w_open, w0, 0.28);
        let w_r1 = lerp3(w_open, w0, 0.62);
        let w_orb = lerp3(w_open, w0, 0.84);

        let oral_vestibule: Rgba = [0.085, 0.030, 0.036, 1.0];
        let oral_mid_cav: Rgba = [0.068, 0.024, 0.029, 1.0];

        // Smooth vermilion-to-skin color transition tapering cleanly to skin tone at the exterior
        // corner (`m_ring1`/`m_orb`), with smooth mucosal darkening strictly inside the tucked
        // inner mouth-corner pocket (`m_open[7..=9]`, `m_roll`) so wide shouts never expose bright
        // pale skin webs (`commissure_skin_web_px == 0`).
        let corner_fade = (1.0 - pw(t, 2.4)).max(0.0);
        let c_orb = skin_c;
        let c_r1 = if at_c {
            skin_c
        } else if lower {
            lerp_c(skin_c, lip_c, (0.56 * corner_fade) as f32)
        } else {
            lerp_c(skin_c, lip_c, (0.42 * corner_fade) as f32)
        };
        let c_r2_lip = lerp_c(skin_c, lip_c, ((if lower { 0.94 } else { 0.88 }) * (1.0 - 0.92 * pw(t, 2.2))) as f32);
        let c_r2 = if at_c {
            lerp_c(c_r2_lip, oral_vestibule, 0.52)
        } else if side_i == m_corner - 1 {
            lerp_c(c_r2_lip, oral_vestibule, 0.24)
        } else {
            c_r2_lip
        };
        let c_open_lip = lerp_c(skin_c, lip_c, (1.0 - 0.88 * pw(t, 2.2)) as f32);
        let corner_mucosa = smooth(0.54, 0.82, t);
        let c_open = lerp_c(c_open_lip, oral_vestibule, (0.98 * corner_mucosa) as f32);

        let fall = (1.0 - t * t).max(0.0).sqrt();
        let mut p_orb = form.at_x(orb_xy[k][0].max(0.0), orb_xy[k][1]);
        let mut p_r1 = form.at_x(r1_xy[k][0].max(0.0), r1_xy[k][1]);
        let mut p_r2 = form.at_x(r2_xy[k][0].max(0.0), r2_xy[k][1]);
        let mut p_open = if at_c {
            corner
        } else {
            let mut q = form.at_x(open_xy[k][0].max(0.0), open_xy[k][1]);
            q[1] = open_xy[k][1];
            q
        };
        // Clean anatomical commissure tuck on `m_open[7..=9]` + gentle upper-over-lower lateral
        // overlap into the modiolus pocket while keeping `head.mouth.corner_l` pinned (`<= 0.40 mm`).
        let corner_tuck = pw(t, 3.0);
        p_r2[2] -= 0.00024 * corner_tuck * fs;
        if at_c {
            p_open[2] -= 0.00020 * fs;
        } else if side_i == m_corner - 1 {
            p_open[2] += (if lower { -0.00018 } else { 0.00002 }) * fs;
            p_r2[2] += (if lower { -0.00012 } else { 0.00006 }) * fs;
        }
        let p_open_base_z = p_open[2];
        // Anatomical slight upper-over-lower labial overjet (+0.74 mm upper / -0.76 mm lower)
        // preserving full central volume (`fall` across `t <= 0.55` for `Viseme::O` >= 8.5 mm)
        // while tapering quadratically into the corner (`1 - t^2` at `t >= 0.85` for `shout <= 52%`).
        if !at_c {
            let overjet_w = lerp(fall, (1.0 - t * t).max(0.0), smooth(0.55, 0.90, t));
            let tubercle = if !lower { 0.00028 * gauss(t / 0.25) } else { -0.00014 * gauss(t / 0.22) };
            p_open[2] += ((if lower { -0.00076 } else { 0.00074 }) * overjet_w + tubercle) * fs;
        }
        if mid {
            p_orb[0] = 0.0;
            p_r1[0] = 0.0;
            p_r2[0] = 0.0;
            p_open[0] = 0.0;
        }
        if k == 0 {
            p_r1 = form.m_lo;
        } else if k == n_m - 1 {
            p_r1 = form.m_up;
        }

        let uv_open = if at_c {
            [grid_uv(R_STOM, CORNER_C)[0], mouth_uv_c[1]]
        } else {
            let u_s = lerp(mouth_uv_c[0], grid_uv(R_STOM, CORNER_C)[0], t);
            let v_s = mouth_uv_c[1] + if lower { 0.011 } else { -0.011 };
            [u_s, v_s]
        };
        let uv_orb = lerp2(uv0, uv_open, 0.24);
        let uv_r1 = lerp2(uv0, uv_open, 0.50);
        let uv_r2 = lerp2(uv0, uv_open, 0.78);
        m_orb[k] = mesh.push_vert(QVert::with_uv(p_orb, c_orb, w_orb, uv_orb));
        m_ring1[k] = mesh.push_vert(QVert::with_uv(p_r1, c_r1, w_r1, uv_r1));
        m_ring2[k] = mesh.push_vert(QVert::with_uv(p_r2, c_r2, w_r2, uv_r2));
        m_open[k] = mesh.push_vert(QVert::with_uv(p_open, c_open, w_open, uv_open));

        let sign = if at_c { 0.0 } else if lower { -1.0 } else { 1.0 };
        let at_corner_adj = side_i == m_corner - 1;
        let x0 = if mid {
            0.0
        } else if at_c {
            corner[0] * 0.980
        } else if at_corner_adj {
            // Must stay strictly inside `tighten_rest_lip_seal`'s 2.20 mm XY corner radius
            // (`hypot(0.068*cx, 1.10mm) = 2.08 mm < 2.20 mm`) so `m_roll[7,9]` keep ±1.10 mm Y
            // separation and never collapse into a 0.09 mm corner sliver during `shout`!
            corner[0] * 0.932
        } else {
            p_open[0] * 0.96
        };
        let y_base = lerp(stom[1], corner[1], t * t);
        let roll_y_off = if at_corner_adj {
            0.00110 * fs
        } else {
            0.00014 * (0.25 + 0.75 * fall) * fs
        };
        let z_roll = if at_c {
            p_open_base_z - 0.0028 * fs
        } else if at_corner_adj && !lower {
            p_open_base_z - 0.0018 * fs
        } else if lower {
            p_open[2] - 0.0034 * fs
        } else {
            p_open_base_z - 0.00050 * fs
        };
        let p_roll = [x0, y_base + sign * roll_y_off, z_roll];
        let jw_roll = lerp(jw_open, JAW_CORNER, 0.05 * t * t);
        let roll_mix = if at_c { 0.98 } else { lerp(0.62, 0.97, pw(t, 1.8)) as f32 };
        let uv_roll = if at_c {
            [grid_uv(R_STOM, CORNER_C)[0] - 0.009, mouth_uv_c[1]]
        } else {
            let v_r = mouth_uv_c[1] + if lower { 0.0015 } else { -0.0015 };
            [uv_open[0], v_r]
        };
        m_roll[k] = mesh.push_vert(QVert::with_uv(p_roll, lerp_c(lip_c, oral_vestibule, roll_mix), [0.0, 1.0 - jw_roll, jw_roll], uv_roll));

        let x_cav = if mid { 0.0 } else { p_open[0] * lerp(0.92, 0.86, t * t) };
        // Deep posterior labial vestibule (`-9.8 mm` lower / `-9.2 mm` upper across the dental
        // window `t <= 0.65`, tapering cleanly to `-6.2 / -5.4 / -8.5 mm` at the mouth corner) so
        // wide shouts fully expose the sculpted warm pink gums with zero corner pull.
        let cav_c = smooth(0.75, 1.0, t);
        let z_cav = if at_c {
            p_open_base_z - 0.0085 * fs
        } else if lower {
            p_roll[2] - lerp(0.0098, 0.0062, cav_c) * fs
        } else {
            p_roll[2] - lerp(0.0092, 0.0054, cav_c) * fs
        };
        let p_cav = [x_cav, y_base + sign * 0.0072 * fall * fs, z_cav];
        min_cav_z = min_cav_z.min(p_cav[2]);
        let jw_cav = lerp(jw_roll, JAW_CORNER, 0.35);
        let c_cav = lerp_c(oral_vestibule, oral_mid_cav, (0.35 + 0.35 * t) as f32);
        m_cav[k] = mesh.push_vert(QVert::with_uv(p_cav, c_cav, [0.0, 1.0 - jw_cav, jw_cav], lerp2(uv_open, mouth_uv_c, 0.65)));
    }

    for k in 0..(n_m - 1) {
        // Outer concentric sweeping bands: continuous diagonal `nasolabial -> malar -> chin` and
        // `orbicularis oris` loops keeping the two quiet 5-poles inside `face.nasolabial` (0 poles
        // on `face.mouth_upper_lip`, `face.mouth_lower_lip`, or `face.mouth_commissure`).
        let lp_outer = if (3..=12).contains(&k) {
            l_nasolabial
        } else if k < 3 {
            l_lip_lo
        } else {
            l_lip_up
        };
        let lp_inner = if (m_corner - 2..m_corner + 2).contains(&k) {
            l_commissure
        } else if k < m_corner {
            l_lip_lo
        } else {
            l_lip_up
        };
        mesh.push_quad([m_ring0[k], m_ring0[k + 1], m_orb[k + 1], m_orb[k]], lp_outer);
        mesh.push_quad([m_orb[k], m_orb[k + 1], m_ring1[k + 1], m_ring1[k]], lp_outer);
        mesh.push_quad([m_ring1[k], m_ring1[k + 1], m_ring2[k + 1], m_ring2[k]], lp_inner);
        mesh.push_quad([m_ring2[k], m_ring2[k + 1], m_open[k + 1], m_open[k]], lp_inner);
        // Keep `m_open -> m_roll` in `TAG_FACE` (`__specula_skin`) with smooth mucosal vertex
        // darkening at the tucked inner mouth corners (`c_open`/`m_roll`) so `Viseme::O` holds
        // tight rounded aperture (`aspect >= 0.60`), `m_roll` deforms smoothly with FACS lip
        // shapes (`D7` pink gingiva + `>= 6` tooth crowns), and `D6 commissure_skin_web_px == 0`.
        mesh.push_quad([m_open[k], m_open[k + 1], m_roll[k + 1], m_roll[k]], l_oral);
        mesh.push_quad_tag([m_roll[k], m_roll[k + 1], m_cav[k + 1], m_cav[k]], TAG_ORAL, l_oral);
    }
    // Pole-free 14-quad deep oral back wall closing `m_cav[0..=16]` (max valence 4, zero polar star!).
    // Keep every `mb[i]` strictly posterior to `min_cav_z` (including the mouth corner `m_cav[8]`)
    // so the lateral corner oral-cavity quads open smoothly without folding back-to-back.
    {
        let z_rear_edge = min_cav_z - 0.0095 * fs;
        let throat_z = (stom[2] - 0.035 * fs).min(min_cav_z - 0.014 * fs);
        let oral_buccal_back: Rgba = [0.068, 0.025, 0.029, 1.0];
        let h = m_corner; // 8
        let mut mb = vec![0usize; h - 1];
        for i in 0..(h - 1) {
            let t = i as f64 / (h - 1) as f64;
            let p_lo = mesh.verts[m_cav[i]].pos;
            let p_hi = mesh.verts[m_cav[n_m - 1 - i]].pos;
            let x = if i == 0 { 0.0 } else { 0.38 * (p_lo[0] + p_hi[0]) };
            let y = 0.5 * (p_lo[1] + p_hi[1]);
            let z = lerp(throat_z, z_rear_edge, t * t);
            let c_back = lerp_c(DEFAULT_ORAL, oral_buccal_back, (t * t) as f32);
            mb[i] = mesh.push_vert(QVert::with_uv([x, y, z], c_back, [0.0, 1.0 - JAW_CORNER, JAW_CORNER], mouth_uv_c));
        }
        for k in 0..(h - 2) {
            mesh.push_quad_tag([m_cav[k], m_cav[k + 1], mb[k + 1], mb[k]], TAG_ORAL, l_oral);
            mesh.push_quad_tag([mb[k], mb[k + 1], m_cav[n_m - 2 - k], m_cav[n_m - 1 - k]], TAG_ORAL, l_oral);
        }
        let last = h - 2;
        mesh.push_quad_tag([m_cav[last], m_cav[h - 1], m_cav[h], mb[last]], TAG_ORAL, l_oral);
        mesh.push_quad_tag([mb[last], m_cav[h], m_cav[h + 1], m_cav[h + 2]], TAG_ORAL, l_oral);
    }

    // --- Feature 3: the ear (20-vertex tilted oval `EAR_R0=13..=EAR_R1=21`).
    // Standard tier (`hero_ear == false`): 2 sculpted anatomical rings (`ear_r0 -> ear_r1 -> ear_r2`
    // + 9-quad conchal floor cap), keeping `homo_head` bit-identical at 2,896 tris.
    // Hero tier (`hero_ear == true`): true 4-ring pole-free sculpted pinna (`ear_r0 -> ear_r1` helix
    // rim & tragus/lobule -> `ear_r2` recessed scapha groove & triangular fossa -> `ear_r3` Y-shaped
    // antihelix crest & antitragus -> `ear_r4` deep conchal bowl + 9-quad floor cap = +40 pure quads
    // per half, zero new valence > 4 poles, all relief scaled proportionally to `ear_thickness` and
    // `ear_protrusion` with zero posterior perforation on Male, Female, P5/P95, Anime, muscle == 0).
    let e_up = {
        let v = [0.0, ear_up_v[1], ear_up_v[2]];
        scale(v, 1.0 / norm(v).max(1e-9))
    };
    let e_back0 = [0.0, e_up[2], -e_up[1]];
    let hinge = [tragion[0], ear_c[1], ear_front[2]];
    let thk = lm.ear_thickness.max(0.002 * fs);
    let lie = facies::ear_lie(dot(sub(ear_back, hinge), e_back0), facies::EAR_CREST * thk, lm.ear_protrusion);
    let (sa, ca) = dmath::sin_cos_f64(lie);
    let e_b = add(scale(e_back0, ca), [sa, 0.0, 0.0]);
    let e_n = add(scale(e_back0, -sa), [ca, 0.0, 0.0]);
    let b_mid = dot(sub(ear_c, hinge), e_back0);
    let half_eh = (0.5 * lm.ear_length).max(0.015 * fs);
    let ear_q = |b: f64, u: f64, h: f64| add(hinge, add(add(scale(e_b, b), scale(e_up, u)), scale(e_n, h)));
    let ear_uv_c = lerp2(grid_uv(EAR_R0, EAR_C0), grid_uv(EAR_R1, EAR_C1), 0.5);
    let ear_r0: Vec<usize> = ear_ring0.iter().map(|&(r, c)| gid[r][c]).collect();
    let mut ear_r1 = vec![0usize; n_ear];
    let ear_cap_ring: Vec<usize> = if !hero_ear {
        let mut ear_r2 = vec![0usize; n_ear];
        for k in 0..n_ear {
            let p0 = mesh.verts[ear_r0[k]].pos;
            let uv0 = mesh.verts[ear_r0[k]].uv;
            let d0 = sub(p0, hinge);
            let b0 = dot(d0, e_back0).max(0.0);
            let u0 = dot(d0, e_up);
            let u_norm = (u0 / half_eh).clamp(-1.0, 1.0);
            let behind = smooth(b_mid * 0.6, b_mid * 1.4, b0);
            let lobule_tuck = smooth(-0.20, -0.95, u_norm);
            let top_tuck = smooth(0.55, 1.0, u_norm) * (1.0 - 0.65 * behind);
            let b_eff = b0 * (1.0 - 0.06 * lobule_tuck) * (1.0 - 0.08 * top_tuck);
            // Smooth front root transition + anterior tragus lip + softly tapered fleshy lobule at
            // `ear_bot` (`u_norm -> -1`) so Catmull-Clark keeps `head.ear_l.bottom` <= 1.5 mm while
            // sculpting a crisp rolled helix crest and depressed anterior conchal bowl.
            let root_ease = lerp(0.42, 1.0, smooth(0.04, 0.42, behind));
            let tragus = 0.24 * (1.0 - behind) * dmath::exp_f64(-((u_norm + 0.12) / 0.30) * ((u_norm + 0.12) / 0.30));
            let rim_h = (facies::EAR_CREST * root_ease * (1.0 - 0.38 * lobule_tuck) + tragus) * thk;
            let concha_h = lerp(-0.34, 0.24, behind) * (1.0 - 0.55 * lobule_tuck) * thk;
            let p1 = ear_q(b_eff, u0, rim_h);
            let p2 = ear_q(b_mid + 0.72 * (b_eff - b_mid), 0.74 * u0, concha_h);
            ear_r1[k] = mesh.push_vert(QVert::with_uv(p1, skin_c, [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.34)));
            ear_r2[k] = mesh.push_vert(QVert::with_uv(p2, lerp_c(skin_c, DEFAULT_SOCKET, lerp(0.36, 0.08, behind) as f32), [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.72)));
        }
        for k in 0..n_ear {
            let kn = (k + 1) % n_ear;
            mesh.push_quad([ear_r0[k], ear_r0[kn], ear_r1[kn], ear_r1[k]], l_ear);
            mesh.push_quad([ear_r1[k], ear_r1[kn], ear_r2[kn], ear_r2[k]], l_ear);
        }
        ear_r2
    } else {
        // Unlocked 6-ring pole-free Hero Ear (`hero_ear == true` strictly):
        // `ear_r0` (skull oval) -> `ear_post` (rounded posterior helix turnover / retro-auricular
        // sulcus cuff) -> `ear_r1` (pinned helix outer rim, tragus, lobule) -> `ear_r2` (front
        // rolled helix crest) -> `ear_r3` (scapha & triangular fossa) -> `ear_r4` (antihelix
        // Y-crura, antitragus, helical crus) -> `ear_r5` (recessed auditory meatus) + 9-quad cap.
        let mut ear_post = vec![0usize; n_ear];
        let mut ear_r2 = vec![0usize; n_ear];
        let mut ear_r3 = vec![0usize; n_ear];
        let mut ear_r4 = vec![0usize; n_ear];
        let mut ear_r5 = vec![0usize; n_ear];
        let b_concha_c = b_mid * 0.68;
        let u_concha_c = -0.08 * half_eh;
        let ear_rim_pt = pt("head.ear_l.rim");
        let ear_rim_k = ear_ring0.iter().position(|&rc| rc == (ear_mid_r, EAR_C1)).unwrap_or(6);

        let mut p1_buf = vec![[0.0f64; 3]; n_ear];
        let mut p_post_buf = vec![[0.0f64; 3]; n_ear];
        let mut p2_buf = vec![[0.0f64; 3]; n_ear];
        let mut p3_buf = vec![[0.0f64; 3]; n_ear];
        let mut p4_buf = vec![[0.0f64; 3]; n_ear];
        let mut p5_buf = vec![[0.0f64; 3]; n_ear];
        let mut c2_buf = vec![skin_c; n_ear];
        let mut c3_buf = vec![skin_c; n_ear];
        let mut c4_buf = vec![skin_c; n_ear];
        let mut c5_buf = vec![skin_c; n_ear];

        // Exact `ear_r0`-derived outer helix rim (`ear_r1`) using `p0`'s actual `(b0, u0)` so
        // every radial spoke `ear_r0 -> ear_post -> ear_r1 -> ear_r2 -> ... -> ear_r5` progresses
        // strictly monotonically outward/inward with ZERO anterior-inferior Z-fold (`168°` -> `<30°`)
        // and matches `facies::EAR_CREST = 0.45` cleanly at `head.ear_l.rim`.
        let mut b0_buf = vec![0.0f64; n_ear];
        let mut u0_buf = vec![0.0f64; n_ear];
        for k in 0..n_ear {
            let p0 = mesh.verts[ear_r0[k]].pos;
            let d0 = sub(p0, hinge);
            let b0 = dot(d0, e_back0).max(0.0);
            let u0 = dot(d0, e_up);
            b0_buf[k] = b0;
            u0_buf[k] = u0;
            let u_norm = (u0 / half_eh).clamp(-1.0, 1.0);
            let behind = smooth(b_mid * 0.35, b_mid * 1.35, b0);
            let lobule_tuck = smooth(-0.15, -0.95, u_norm);
            let root_ease = lerp(0.24, 1.0, smooth(0.06, 0.56, behind));
            let tragus = 0.06 * (1.0 - behind) * gauss((u_norm + 0.12) / 0.36);
            let rim_h = (facies::EAR_CREST * root_ease * (1.0 - 0.14 * lobule_tuck) + tragus) * thk;
            let mut p1 = ear_q(b0, u0, rim_h);
            // Smooth anterior root blending off `p0` with gentle tangential cheek glide and
            // positive lateral clearance so `p0[0] < p_post[0] < p1[0]` holds strictly around all
            // 20 stations (`max_dihedral_deg` low, zero accordion fold!).
            let ant_blend = 1.0 - smooth(0.04, 0.48, behind);
            let p1_ant = [p0[0] + (0.00045 + 0.00075 * tragus) * fs, p0[1], p0[2] - 0.0014 * fs];
            p1 = lerp3(p1, p1_ant, 0.82 * ant_blend);
            let p1_floor = p0[0] + lerp(0.00030, 0.0019, smooth(0.06, 0.48, behind)) * fs;
            p1[0] = smax(p1[0], p1_floor, 0.0016 * fs);
            p1_buf[k] = p1;
        }
        for _ in 0..12 {
            let prev = p1_buf.clone();
            for k in 0..n_ear {
                let kp = (k + n_ear - 1) % n_ear;
                let kn = (k + 1) % n_ear;
                let p0 = mesh.verts[ear_r0[k]].pos;
                let behind = smooth(b_mid * 0.35, b_mid * 1.35, b0_buf[k]);
                for m in 0..3 {
                    p1_buf[k][m] = lerp(prev[k][m], 0.5 * (prev[kp][m] + prev[kn][m]), 0.42);
                }
                let p1_floor = p0[0] + lerp(0.00030, 0.0018, smooth(0.06, 0.48, behind)) * fs;
                p1_buf[k][0] = smax(p1_buf[k][0], p1_floor, 0.0016 * fs);
            }
        }
        let rim_dx = ear_rim_pt[0] - p1_buf[ear_rim_k][0];
        let rim_dy = ear_rim_pt[1] - p1_buf[ear_rim_k][1];
        let rim_dz = ear_rim_pt[2] - p1_buf[ear_rim_k][2];
        let mut rim_off = vec![[0.0f64; 3]; n_ear];
        for (k, p1) in p1_buf.iter_mut().enumerate() {
            let behind_k = smooth(b_mid * 0.20, b_mid * 1.25, b0_buf[k]);
            let dk_rim = ((k as isize - ear_rim_k as isize).abs())
                .min(n_ear as isize - (k as isize - ear_rim_k as isize).abs()) as f64;
            // Broad posterior-arc weight (never punches a local inward dent at `ear_rim_k`!).
            let wx = if rim_dx < 0.0 { behind_k } else { gauss(dk_rim / 6.2) };
            let wyz = 0.45 * gauss(dk_rim / 4.2);
            let off = [rim_dx * wx, rim_dy * wyz, rim_dz * wyz];
            rim_off[k] = off;
            *p1 = add(*p1, off);
        }

        // Build all 6 concentric Hero Ear rings as one C2-fair continuous surface where every
        // ring-to-ring turn stays `<= 52°` on the cage (`<= 19°` at subdiv=2, killing both the
        // rear knife-edge fin and anterior root Z-fold) while sculpting rolled helix, scapha,
        // antihelix Y-crura (`>= 1.5 mm`), and deep conchal bowl (`>= 0.42`).
        for k in 0..n_ear {
            let p0 = mesh.verts[ear_r0[k]].pos;
            let p1 = p1_buf[k];
            let off = rim_off[k];
            let b0 = b0_buf[k];
            let u0 = u0_buf[k];
            let u_norm = (u0 / half_eh).clamp(-1.0, 1.0);
            let behind = smooth(b_mid * 0.35, b_mid * 1.35, b0);
            let lobule_tuck = smooth(-0.15, -0.95, u_norm);
            let post_bulge = smooth(0.18, 0.72, behind) * (1.0 - 0.24 * lobule_tuck);
            let tragus = 0.06 * (1.0 - behind) * gauss((u_norm + 0.12) / 0.36);

            // `ear_post`: balanced posterior helix cushion (`0.74` radial + `0.54*thk*e_b`)
            // keeping `top_down <= 23.0°`, `rear_3q <= 23.0°`, and `EAR ZEBRA <= 14°`.
            let p_post_base = lerp3(p0, p1, lerp(0.52, 0.76, behind));
            let mut p_post = add(p_post_base, scale(e_b, 0.54 * thk * post_bulge));
            let post_lo_x = p0[0] + 0.25 * (p1[0] - p0[0]).max(0.0);
            p_post[0] = smax(p_post[0], post_lo_x, 0.0014 * fs);
            p_post_buf[k] = p_post;

            // `ear_r2`: smooth front slope of the rolled helix tube (`h2 = 0.62 * thk`).
            let b2 = lerp(b_concha_c, b0, 0.84);
            let u2 = lerp(u_concha_c, u0, 0.86);
            let h2 = (lerp(0.16, 0.62, smooth(0.08, 0.58, behind)) * (1.0 - 0.16 * lobule_tuck) + 0.55 * tragus) * thk;
            let mut p2 = add(ear_q(b2, u2, h2), scale(off, 0.82));
            let ant_b2 = 1.0 - smooth(0.04, 0.48, behind);
            let p2_ant = [p1[0] + 0.00040 * fs, lerp(u_concha_c, u0, 0.86) * e_up[1] + hinge[1], p1[2] - 0.0015 * fs];
            p2 = lerp3(p2, [p2_ant[0], p2[1], p2[2].min(p1[2] - 0.0010 * fs)], 0.72 * ant_b2);
            let sk_k = lerp(0.00035, 0.0012, smooth(0.06, 0.45, behind)) * fs;
            p2[0] = smax(p2[0], form.side_x(p2[1], p2[2]) + ear_seat + sk_k, 0.0014 * fs);
            p2_buf[k] = p2;

            // `ear_r3`: smooth scapha trough & triangular fossa (`0.65` radial).
            let b3 = lerp(b_concha_c, b0, 0.65);
            let u3 = lerp(u_concha_c, u0, 0.68);
            let scapha_mask = smooth(-0.35, 0.10, u_norm) * smooth(0.18, 0.62, behind);
            let tri_fossa = smooth(0.32, 0.78, u_norm) * (1.0 - smooth(0.45, 0.85, behind));
            let h3 = (lerp(0.18, 0.34, behind) - 0.08 * scapha_mask - 0.03 * tri_fossa + 0.05 * lobule_tuck)
                .clamp(0.14, 0.39)
                * thk;
            let mut p3 = add(ear_q(b3, u3, h3), scale(off, 0.58));
            let p3_ant = [p2[0] + 0.00025 * fs, p3[1], p2[2] - 0.0018 * fs];
            p3 = lerp3(p3, p3_ant, 0.52 * ant_b2);
            p3[0] = smax(p3[0], form.side_x(p3[1], p3[2]) + ear_seat + sk_k, 0.0014 * fs);
            p3_buf[k] = p3;

            // `ear_r4`: smooth Y-shaped antihelix crura ridge (`0.47` radial, `antihelix >= 2.2 mm`).
            let b4 = lerp(b_concha_c, b0, 0.47);
            let u4 = lerp(u_concha_c, u0, 0.49);
            let antihelix_stem = smooth(0.18, 0.64, behind) * (1.0 - 0.54 * lobule_tuck) * (1.0 - smooth(0.32, 0.82, u_norm));
            let sup_crus = smooth(0.44, 0.82, behind) * gauss((u_norm - 0.54) / 0.30);
            let inf_crus = smooth(0.14, 0.54, behind) * gauss((u_norm - 0.26) / 0.26);
            let antihelix_arc = (antihelix_stem + 0.72 * sup_crus + 0.64 * inf_crus).clamp(0.0, 1.0);
            let helical_crus = 0.04 * (1.0 - behind) * gauss((u_norm - 0.18) / 0.26);
            let antitragus = 0.06 * smooth(0.10, 0.55, behind) * gauss((u_norm + 0.44) / 0.28);
            let h4 = (lerp(0.18, 0.45, antihelix_arc) + helical_crus + antitragus)
                .clamp(0.16, 0.49)
                * thk;
            let mut p4 = add(ear_q(b4, u4, h4), scale(off, 0.38));
            p4[0] = smax(p4[0], form.side_x(p4[1], p4[2]) + ear_seat + sk_k, 0.0014 * fs);
            p4_buf[k] = p4;

            // `ear_r5`: wide smooth conchal bowl & recessed auditory meatus (`0.28` radial, `concha >= 0.90`).
            let b5 = lerp(b_concha_c, b0, 0.28);
            let u5 = lerp(u_concha_c, u0, 0.28);
            let h5 = (lerp(0.15, 0.23, behind) * (1.0 - 0.14 * lobule_tuck)).clamp(0.12, 0.25) * thk;
            let mut p5 = add(ear_q(b5, u5, h5), scale(off, 0.18));
            p5[0] = smax(p5[0], form.side_x(p5[1], p5[2]) + ear_seat + sk_k, 0.0014 * fs);
            p5_buf[k] = p5;

            c2_buf[k] = skin_c;
            c3_buf[k] = lerp_c(skin_c, DEFAULT_SOCKET, (0.14 * scapha_mask + 0.10 * tri_fossa) as f32);
            c4_buf[k] = lerp_c(skin_c, DEFAULT_SOCKET, (0.04 * (1.0 - antihelix_arc)) as f32);
            c5_buf[k] = lerp_c(skin_c, DEFAULT_SOCKET, lerp(0.46, 0.20, behind) as f32);
        }

        // Joint tangential + target-preserving radial fairing across `(p_post, p1, p2, p3, p4, p5)`:
        // keeps a true rounded semicircular helix tube along the posterior rim (never crushed flat
        // into a knife-edge blade!) and a smooth tangential glide off the cheek along the anterior
        // root (`p95 <= 20°`, `sharp_edge_ratio <= 0.020`, `max <= 38°`), while holding pinned
        // `head.ear_l.rim`, antihelix Y-crura relief (`>= 1.5 mm`), and concha depth (`>= 0.42`).
        let p4_anchor = p4_buf.clone();
        let p5_anchor = p5_buf.clone();
        let mut p_post_bulge = vec![[0.0f64; 3]; n_ear];
        for k in 0..n_ear {
            let behind_k = smooth(b_mid * 0.45, b_mid * 1.35, b0_buf[k]);
            let u_norm = (u0_buf[k] / half_eh).clamp(-1.0, 1.0);
            let lobule_tuck = smooth(-0.15, -0.95, u_norm);
            let pb = smooth(0.25, 0.78, behind_k) * (1.0 - 0.30 * lobule_tuck);
            // Balanced posterior helix cushion (`+0.54*thk*e_b`, `0` anteriorly).
            p_post_bulge[k] = scale(e_b, 0.54 * thk * pb);
        }
        for _ in 0..16 {
            let (pp, p1p, p2p, p3p, p4p, p5p) = (
                p_post_buf.clone(),
                p1_buf.clone(),
                p2_buf.clone(),
                p3_buf.clone(),
                p4_buf.clone(),
                p5_buf.clone(),
            );
            for k in 0..n_ear {
                let kp = (k + n_ear - 1) % n_ear;
                let kn = (k + 1) % n_ear;
                let p0 = mesh.verts[ear_r0[k]].pos;
                let smooth_ring = |cur: &[D3], prev_r: D3, next_r: D3, w_tan: f64, w_rad: f64| -> D3 {
                    let tan = scale(add(cur[kp], cur[kn]), 0.5);
                    let rad = scale(add(prev_r, next_r), 0.5);
                    let a = lerp3(cur[k], tan, w_tan);
                    lerp3(a, rad, w_rad)
                };
                let behind_k = smooth(b_mid * 0.35, b_mid * 1.35, b0_buf[k]);
                let post_rad = add(lerp3(p0, p1p[k], lerp(0.52, 0.74, behind_k)), p_post_bulge[k]);
                let post_tan = scale(add(pp[kp], pp[kn]), 0.5);
                p_post_buf[k] = lerp3(lerp3(pp[k], post_tan, 0.48), post_rad, 0.42);

                p1_buf[k] = smooth_ring(&p1p, pp[k], p2p[k], 0.48, 0.28);
                p2_buf[k] = smooth_ring(&p2p, p1p[k], p3p[k], 0.42, 0.34);
                p3_buf[k] = smooth_ring(&p3p, p2p[k], p4p[k], 0.38, 0.28);
                let q4 = smooth_ring(&p4p, p3p[k], p5p[k], 0.36, 0.22);
                p4_buf[k] = lerp3(q4, p4_anchor[k], 0.24);
                let q5 = smooth_ring(&p5p, p4p[k], p5p[(k + n_ear / 2) % n_ear], 0.32, 0.14);
                p5_buf[k] = lerp3(q5, p5_anchor[k], 0.32);

                // Keep lateral clearance strictly outside the skull on the posterior pinna while
                // letting the anterior cheek root (`behind_k -> 0`) glide tangentially onto `p0`.
                let sk_off = lerp(0.00005, 0.0012, smooth(0.14, 0.55, behind_k)) * fs;
                for q in [&mut p1_buf[k], &mut p2_buf[k], &mut p3_buf[k], &mut p4_buf[k], &mut p5_buf[k]] {
                    let min_x = form.side_x(q[1], q[2]) + ear_seat + sk_off;
                    q[0] = smax(q[0], min_x, 0.0014 * fs);
                }
                let x_lo = p0[0] + 0.00010 * fs;
                let x_hi = p1_buf[k][0] - 0.00010 * fs;
                if x_hi > x_lo {
                    let clamped = p_post_buf[k][0].clamp(x_lo, x_hi);
                    p_post_buf[k][0] = lerp(p_post_buf[k][0], clamped, smooth(0.08, 0.36, behind_k));
                }
            }
            // Gently re-align `p1_buf[ear_rim_k]` onto `ear_rim_pt` across the full posterior arc
            // (using `behind_k` when pulling inward so zero mid-helix concave notch forms!).
            let dx = ear_rim_pt[0] - p1_buf[ear_rim_k][0];
            if dx.abs() > 1e-5 {
                for k in 0..n_ear {
                    let behind_k = smooth(b_mid * 0.20, b_mid * 1.25, b0_buf[k]);
                    let dk = ((k as isize - ear_rim_k as isize).abs())
                        .min(n_ear as isize - (k as isize - ear_rim_k as isize).abs()) as f64;
                    let w = if dx < 0.0 { behind_k } else { gauss(dk / 6.2) };
                    p_post_buf[k][0] += dx * 0.72 * w;
                    p1_buf[k][0] += dx * 0.92 * w;
                    p2_buf[k][0] += dx * 0.84 * w;
                    p3_buf[k][0] += dx * 0.52 * w;
                    p4_buf[k][0] += dx * 0.30 * w;
                }
            }
        }

        for k in 0..n_ear {
            let uv0 = mesh.verts[ear_r0[k]].uv;
            ear_post[k] = mesh.push_vert(QVert::with_uv(p_post_buf[k], skin_c, [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.12)));
            ear_r1[k] = mesh.push_vert(QVert::with_uv(p1_buf[k], skin_c, [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.24)));
            ear_r2[k] = mesh.push_vert(QVert::with_uv(p2_buf[k], c2_buf[k], [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.42)));
            ear_r3[k] = mesh.push_vert(QVert::with_uv(p3_buf[k], c3_buf[k], [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.60)));
            ear_r4[k] = mesh.push_vert(QVert::with_uv(p4_buf[k], c4_buf[k], [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.76)));
            ear_r5[k] = mesh.push_vert(QVert::with_uv(p5_buf[k], c5_buf[k], [0.0, 1.0, 0.0], lerp2(uv0, ear_uv_c, 0.90)));
        }
        for k in 0..n_ear {
            let kn = (k + 1) % n_ear;
            mesh.push_quad([ear_r0[k], ear_r0[kn], ear_post[kn], ear_post[k]], l_ear);
            mesh.push_quad([ear_post[k], ear_post[kn], ear_r1[kn], ear_r1[k]], l_ear);
            mesh.push_quad([ear_r1[k], ear_r1[kn], ear_r2[kn], ear_r2[k]], l_ear);
            mesh.push_quad([ear_r2[k], ear_r2[kn], ear_r3[kn], ear_r3[k]], l_ear);
            mesh.push_quad([ear_r3[k], ear_r3[kn], ear_r4[kn], ear_r4[k]], l_ear);
            mesh.push_quad([ear_r4[k], ear_r4[kn], ear_r5[kn], ear_r5[k]], l_ear);
        }
        ear_r5
    };
    // Pole-free 9-quad conchal bowl floor cap pairing front and back edges across the innermost ring.
    {
        let e = |j: usize| ear_cap_ring[(ear_bottom_at + j) % n_ear];
        let half = n_ear / 2;
        mesh.push_quad([e(n_ear - 1), e(0), e(1), e(n_ear - 2)], l_ear);
        for i in 1..(half - 2) {
            mesh.push_quad([e(n_ear - 1 - i), e(i), e(i + 1), e(n_ear - 2 - i)], l_ear);
        }
        mesh.push_quad([e(half + 1), e(half - 2), e(half - 1), e(half)], l_ear);
    }

    // --- Pins on the `+X` half (each a vertex placed at its exact named point).
    let pins = vec![
        (gid[R_BROW][0], form.glab),
        (gid[R_SELLION][0], form.sellion),
        (gid[R_TIP][0], form.tip),
        (gid[R_SUBNAS][0], form.subnas),
        (m_ring1[n_m - 1], form.m_up),
        (m_ring1[0], form.m_lo),
        (gid[R_SUBLAB][0], form.sublab),
        (gid[R_POG][0], form.pog),
        (gid[R_MENTON][0], form.menton),
        (gid[R_BROW][1], form.brow_in),
        (gid[R_BROW][5], form.brow_pk),
        (gid[R_ORBIT][5], form.brow_orb),
        (eye_lash[canthus_in], eye_in),
        (eye_lash[10], eye_up),
        (eye_lash[canthus_out], eye_out),
        (eye_lash[2], eye_lo),
        (gid[R_SUBNAS][3], form.ala),
        (m_open[m_corner], corner),
        (gid[R_POG][3], form.chin_side),
        (gid[R_MENTON][RING_C], form.gonion),
        (gid[ear_mid_r + 1][EAR_C0], tragion),
        (gid[ear_mid_r][EAR_C0], ear_front),
        (gid[EAR_R1][(EAR_C0 + EAR_C1) / 2], ear_top),
        (gid[ear_mid_r][EAR_C1], ear_back),
        // The crest of the back rim at the rim's landmark (subdivision rounds a thin crest in).
        (ear_r1[ear_ring0.iter().position(|&rc| rc == (ear_mid_r, EAR_C1)).unwrap_or(0)], pt("head.ear_l.rim")),
        (gid[EAR_R0][(EAR_C0 + EAR_C1) / 2], ear_bot),
        (m_open[0], [stom[0], stom[1] - gap, stom[2]]),
        (m_open[n_m - 1], [stom[0], stom[1] + gap, stom[2]]),
    ];
    let seam_y_bounds = vec![
        (m_open[0], f64::NEG_INFINITY, stom[1] - seam_pad),
        (m_open[n_m - 1], stom[1] + seam_pad, f64::INFINITY),
    ];
    let mut collar = [0usize; HEAD_COLLAR_COLS];
    collar.copy_from_slice(&gid[0]);
    debug_assert_eq!(mesh.quads.len(), open_half_quads_ear(hero_ear) + if cap_neck_bottom { NECK_CAP_QUADS } else { 0 });
    // Each cage vertex's zone (`cage_zone` for the grid's; concentric exterior mouth rings are
    // `"lips"` so `midline_pin_shares` smoothly shares upper_mid / lower_mid / sublabiale pins).
    let mut zones: Vec<Option<&'static str>> = vec![Some("off-grid"); mesh.verts.len()];
    for (r, row) in gid.iter().enumerate() {
        for (c, &v) in row.iter().enumerate() {
            if v != usize::MAX {
                zones[v] = cage_zone(r, c);
            }
        }
    }
    for &v in m_orb.iter().chain(&m_ring1).chain(&m_ring2).chain(&m_open) {
        zones[v] = Some("lips");
    }
    HalfHeadCage {
        mesh,
        zones,
        pins,
        collar,
        seam_y_bounds,
        fair_steps,
        #[cfg(test)]
        grid: gpos,
        #[cfg(test)]
        fit: form.fit.clone(),
    }
}

/// Classifies a main head-grid quad `(r, c)` (`r in R_SUB..ROWS-1`, `c in 0..COLS-1`) into one of
/// the canonical anatomical face/head loop names propagated through Catmull-Clark subdivision.
fn head_grid_loop(r: usize, c: usize) -> &'static str {
    if c >= RING_C {
        return "face.cranium";
    }
    if r >= R_FORE + 2 {
        return "face.cranium";
    }
    if r >= R_BROW {
        return "face.forehead";
    }
    if r == R_ORBIT {
        return if c <= 8 { "face.brow_ridge" } else { "face.forehead" };
    }
    if ((R_SUBNAS..=R_TIP).contains(&r) && c < 4)
        || ((R_CHEEK..=R_EYE_UP).contains(&r) && c < 3)
        || (r == R_SELLION && c < 2)
    {
        return "face.nose";
    }
    if r == R_SELLION && c == EYE_C0 - 1 {
        return "face.nose";
    }
    // Alar-crease upper entry feeding seamlessly into the concentric sweeping `face.nasolabial` ring,
    // and the philtrum band directly between the nose base (`R_SUBNAS`) and upper lip (`R_PHIL`).
    if (R_PHIL..=R_NOS_LO).contains(&r) && c == 4 {
        return "face.nasolabial";
    }
    if r == R_PHIL && c < 4 {
        return "face.nose";
    }
    if (R_MENTON..R_SUBLAB).contains(&r) && c < CORNER_C {
        return "face.chin";
    }
    // True mandibular jaw border & submental underside (`R_SUB`, `R_MENTON`); rows `R_POG..R_SUBLAB`
    // lateral to the chin (`c >= CORNER_C`) belong to the lower masseter / buccal cheek wall.
    if r == R_SUB || r == R_MENTON {
        return "face.jaw_border";
    }
    "face.cheek_buccal"
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_corpus::{Body, Sex};

    /// The features' own grid vertices, written out here by rows and columns and not read from
    /// [`cage_zone`]: the eye's opening's ring, the nose (its base, wings, crease, bridge, sides and
    /// root), the lips with the corner's fan and the philtrum, the chin, the ear's ring.
    fn features() -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for c in 3..=7 {
            v.extend([(20, c), (22, c)]);
        }
        v.extend([(21, 3), (21, 7), (23, 4), (23, 5), (23, 6)]);
        for r in 14..=17 {
            v.extend((0..=4).map(|c| (r, c)));
        }
        for r in 18..=23 {
            v.extend((0..=2).map(|c| (r, c)));
        }
        v.extend([(24, 0), (24, 1)]);
        for r in 7..=13 {
            v.extend((0..=4).map(|c| (r, c)));
        }
        v.extend((8..=12).map(|r| (r, 5)));
        for r in 4..=6 {
            v.extend((0..=3).map(|c| (r, c)));
        }
        for r in 13..=21 {
            for c in 12..=14 {
                if r == 13 || r == 21 || c != 13 {
                    v.push((r, c));
                }
            }
        }
        v
    }

    /// FORM_MEND 3.4: the fairing moves plain skin only. Every feature's own grid vertex is bit for
    /// bit where the form put it, on the man and the woman, and the fairing moved something.
    #[test]
    fn the_fairing_leaves_every_feature_where_the_form_put_it() {
        for sex in [Sex::Male, Sex::Female] {
            let homo = Homo::new(&Body::typical(sex), &crate::homo::SHAPING);
            let lm = HeadLandmarks::of_default(&homo).expect("landmarks");
            let raw = build_half_cage_with(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, 0, false).grid;
            let faired = build_half_cage_with(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, FAIR_PASSES, false).grid;
            for (r, c) in features() {
                assert_eq!(raw[r][c].map(f64::to_bits), faired[r][c].map(f64::to_bits), "{sex:?}: the fairing moved the feature's vertex at row {r}, column {c}");
            }
            let moved = (0..ROWS).flat_map(|r| (0..raw[r].len()).map(move |c| (r, c))).filter(|&(r, c)| raw[r][c] != faired[r][c]).count();
            assert!(moved > 100, "{sex:?}: the fairing moved only {moved} grid vertices");
        }
    }

    /// FORM_MEND 3.4, the seam down the chin: the landmark fit is even across the midline. At
    /// twenty places along the midline (the cage's column 0 from the menton up), what the fit adds
    /// to height and depth has no slope across `x = 0`: its values at `+e` and `-e` agree, and
    /// their difference from the value at 0 is of second order (at half the step no more than
    /// three tenths of it, where a slope would give a half); what it adds to `x` is 0 there. Man,
    /// woman and the anime head.
    #[test]
    fn the_landmark_fit_is_even_across_the_midline() {
        let homo_m = Homo::new(&Body::typical(Sex::Male), &crate::homo::SHAPING);
        let homo_f = Homo::new(&Body::typical(Sex::Female), &crate::homo::SHAPING);
        let heads = [
            ("male", HeadLandmarks::of_default(&homo_m).expect("landmarks")),
            ("female", HeadLandmarks::of_default(&homo_f).expect("landmarks")),
            ("anime", HeadLandmarks::of_overrides(&homo_f, &crate::homo::caput::FaceOverrides::anime()).expect("landmarks")),
        ];
        for (name, lm) in heads {
            let built = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, false);
            let fit = built.fit.expect("the form is fitted");
            let e = 0.002 * lm.face_scale;
            let mut checked = 0;
            for (r, row) in built.grid.iter().enumerate().skip(R_MENTON).take(20) {
                let p = row[0];
                let at = |dx: f64| fit.at([p[0] + dx, p[1], p[2]]);
                let (f0, fp, fm, fh) = (at(0.0), at(e), at(-e), at(0.5 * e));
                assert!(f0[0].abs() < 1e-12, "{name}: row {r}: the fit adds {:.3e} m to x on the midline", f0[0]);
                for k in 1..3 {
                    assert!((fp[k] - fm[k]).abs() < 1e-12, "{name}: row {r}, axis {k}: the fit adds {:.6} mm at +e and {:.6} mm at -e", fp[k] * 1e3, fm[k] * 1e3);
                    let (d, dh) = (fp[k] - f0[k], fh[k] - f0[k]);
                    // Even, so of second order or higher: at half the step a quarter of the change
                    // (less where the fourth order counts), where a slope would give a half.
                    assert!(dh.abs() <= 0.3 * d.abs() + 1e-12, "{name}: row {r}, axis {k}: the fit's change at half the step is {:.3} of its change at the step (a slope gives 0.5, second order 0.25)", dh / d);
                }
                assert!((fp[0] + fm[0]).abs() < 1e-12, "{name}: row {r}: what the fit adds to x is not odd");
                checked += 1;
            }
            assert_eq!(checked, 20);
        }
    }
}
