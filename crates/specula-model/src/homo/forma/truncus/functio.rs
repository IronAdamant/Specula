//! The trunk's function from the traced table (FORM_MEND T.1; T.2, "6v"; 2.2, the fit, steps 1,
//! 2, 3 and 5): the surface the trunk's stage lays the trunk on, read from
//! [`crate::homo::vestigium`]'s table (the men's for a man, the women's, one body's whole loop with
//! her bust, for a woman).
//!
//! - **The address (step 1).** A height of ours goes to the table's fraction `f` by the landmark
//!   map through our four landmarks (crotch and armpit by the looking tool's rules, the cage's
//!   seat row, the placed waist) and the table's (0, seat, waist, 1).
//! - **The size at three rows (6v and step 3).** At the seat's row and the navel's row the box has
//!   the survey's depth over breadth, `q = D_s / B_s`, and the size the survey's tape gives on the
//!   table's own loop: half-breadth `b = C_s / (F_tab(q) E(1, q))`, `F_tab(q)` the table loop's
//!   hull's tape over the ellipse's in a box of half-sizes 1 and `q`, `E(1, q)` that ellipse's
//!   perimeter; half-depth `q b`. At the chest's row the half-depth is the survey's (the bust's on
//!   a woman) and the half-breadth is bisected until the hull's tape of the table's loop in the box
//!   reads the survey's chest girth. Nothing is squared.
//! - **The box between (step 2).** `k_b` and `k_d`, ours over the table's (the table's half-sizes
//!   being shares of stature, times our stature), at the three rows; between them a monotone cubic
//!   in our height (Fritsch and Butland's slope at the navel's row, Fritsch and Carlson's limit on
//!   each piece), with no slope at the chest's row and level above it. From the crotch to the seat
//!   the half-breadth is the seat row's own, level, and `k_b`'s slope at the seat is the one that
//!   leaves the breadth no slope there (the limit holds where it forbids that slope, and what is
//!   left is in [`TrunkFit::seat_breadth_slope`]); `k_d` is level below the seat with no slope at it.
//! - **Front to back (step 2).** The back's line is `axis - 2 beta d`, the front's the back's plus
//!   `2 d`: the box's middle is `axis + d (1 - 2 beta)`, `beta` the table's, the axis the body's by
//!   the looking tool's rule (the stage's [`TrunkLandmarks::axis_z`]).
//! - **The shape (step 3, step 5).** The table's loop at `f`, hull and inside, in that box:
//!   [`loop_at`], read linearly between the table's angles. A woman's is her whole traced loop; the
//!   breasts built today are moved onto it wherever the stage's weight is 1, like any other vertex.
//!
//! What is the survey's and what is believed is the text's (T.2, 6v: the tape is believed, an
//! ESTIMATE of the lead's); [`TrunkFit`] carries the other choice (the calipers' box) beside it so
//! that it is printed. The style's breadth factors are not read: the function is laid on bodies of
//! the default style.

use std::cell::RefCell;
use std::f64::consts::TAU;

use specula_corpus::Sex;

use super::super::{hull_perimeter_2d, BodyStyleOverrides};
use super::{ellipse_perimeter, SurfaceLevel, TrunkLandmarks, TrunkSurface, TruncusError};
use crate::dmath;
use crate::homo::vestigium::{self, truncus_data, LandmarkMap, Landmarks, Table, ANGLES};
use crate::homo::Homo;

/// Points of the laid loop per angle step of the table (2.5 degrees). `rho` runs linearly between
/// two sampled angles (step 1) and the stage reads the outline as a polygon, so the polygon is the
/// table's reading at every quarter step (ESTIMATE: a chord over a quarter step lies at most about
/// 1.5e-5 of the box inside the reading, 0.003 mm on a half-breadth of 0.17 m).
pub(super) const SUB: usize = 4;
/// How many points the laid loop has.
pub(super) const LOOP_POINTS: usize = ANGLES * SUB;

/// The chest's bisection ends within this many metres of half-breadth.
const CHEST_TOL: f64 = 1e-10;

/// The table's loop at `f` in its own box's units (`x / b`, `(z - zc) / d`), round from the front
/// toward the body's left: [`LOOP_POINTS`] points, `rho` read at the table's angles by
/// [`vestigium::rho`] and linearly between them, the body's other half by its symmetry.
pub(super) fn loop_at(table: &Table, f: f64) -> Vec<[f64; 2]> {
    let half = ANGLES / 2;
    let s: Vec<f64> = (0..=half).map(|j| vestigium::rho(table, f, TAU * j as f64 / ANGLES as f64)).collect();
    (0..LOOP_POINTS)
        .map(|k| {
            let theta = TAU * k as f64 / LOOP_POINTS as f64;
            let kk = if k > LOOP_POINTS / 2 { LOOP_POINTS - k } else { k };
            let (j, w) = (kk / SUB, (kk % SUB) as f64 / SUB as f64);
            let r = if kk % SUB == 0 { s[j] } else { s[j] + w * (s[j + 1] - s[j]) };
            let (sn, cs) = dmath::sin_cos_f64(theta);
            [r * sn, r * cs]
        })
        .collect()
}

/// The hull's tape (metres) of a loop in box units laid in the box of half-breadth `b` and
/// half-depth `d`.
pub(super) fn tape(pts: &[[f64; 2]], b: f64, d: f64) -> f64 {
    let laid: Vec<[f64; 2]> = pts.iter().map(|p| [b * p[0], d * p[1]]).collect();
    hull_perimeter_2d(&laid)
}

/// The survey's sizes the function reads, metres (full breadths, depths and girths).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sizes {
    /// At the seat's row: the buttock's girth, the hip breadth, the buttock depth.
    pub(super) seat: [f64; 3],
    /// At the navel's row: the waist's girth, breadth and depth.
    pub(super) navel: [f64; 3],
    /// At the chest's row: the chest's girth, its depth (over the bust on a woman), and the
    /// caliper's chest breadth (printed only: the text does not read it).
    pub(super) chest: [f64; 3],
}

/// One of the three rows the box is sized at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FitRow {
    /// Our height (metres) and the table's `f` there.
    pub(super) y: f64,
    pub(super) f: f64,
    /// The table's half-breadth and half-depth there on our stature, metres.
    pub(super) table_b: f64,
    pub(super) table_d: f64,
    /// Ours, metres: by 6v at the seat's and the navel's rows, by the chest's rule at the chest's.
    pub(super) b: f64,
    pub(super) d: f64,
    /// Ours over the table's.
    pub(super) k_b: f64,
    pub(super) k_d: f64,
    /// The survey's girth, and the laid loop's hull's tape in our box (the same to the rounding,
    /// or to the bisection's end at the chest).
    pub(super) girth: f64,
    pub(super) tape: f64,
    /// 6v's proportion `q` and the fullnesses `F_tab(q)` and `F_s` (the survey's girth over the
    /// ellipse of the calipers' box); at the chest, `q` is ours (`d / b`) and `F_tab` the table
    /// loop's in our box, `F_s` not defined (NaN).
    pub(super) q: f64,
    pub(super) f_tab: f64,
    pub(super) f_s: f64,
    /// The calipers' half-breadth and half-depth (the chest's breadth is the compressed one).
    pub(super) caliper_b: f64,
    pub(super) caliper_d: f64,
}

impl FitRow {
    /// The other choice (T.2, 6v, "the function prints the other choice"): the tape the calipers'
    /// box would give the table's loop, `C_s F_tab / F_s`.
    pub(super) fn calipers_tape(&self) -> f64 {
        self.girth * self.f_tab / self.f_s
    }
}

/// The function fitted to one body's landmarks: the map, the three rows, the box's cubics.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TrunkFit {
    pub(super) marks: TrunkLandmarks,
    pub(super) map: LandmarkMap,
    /// Seat, navel, chest.
    pub(super) rows: [FitRow; 3],
    /// The slopes of `k_b` and `k_d` (per metre of our height) at the three rows, after the limit.
    pub(super) slopes_b: [f64; 3],
    pub(super) slopes_d: [f64; 3],
    /// `k_b`'s slope at the seat that leaves the breadth no slope there, before the limit.
    pub(super) seat_slope_wanted: f64,
    /// The half-breadth's slope just above the seat as laid (0 unless the limit held), metres per
    /// metre.
    pub(super) seat_breadth_slope: f64,
}

/// The cubic Hermite piece over `[x0, x1]` at `v`.
fn hermite(x0: f64, x1: f64, y0: f64, y1: f64, m0: f64, m1: f64, v: f64) -> f64 {
    let h = x1 - x0;
    let t = (v - x0) / h;
    let u = 1.0 - t;
    (1.0 + 2.0 * t) * u * u * y0 + t * u * u * h * m0 + t * t * (3.0 - 2.0 * t) * y1 + t * t * (t - 1.0) * h * m1
}

/// A slope `m` held to a piece of secant `s` (Fritsch and Carlson's limit, for a piece of either
/// sign): 0 on a level piece or against the secant's sign, at most 3 times the secant.
pub(super) fn limited(m: f64, s: f64) -> f64 {
    if s == 0.0 || m * s <= 0.0 {
        0.0
    } else if m.abs() > 3.0 * s.abs() {
        3.0 * s
    } else {
        m
    }
}

/// The slopes at three knots `(y, k)` of a monotone cubic whose first slope is asked to be `m0`
/// and whose last is 0: Fritsch and Butland's at the middle knot, then each piece's limit.
pub(super) fn three_knot_slopes(y: [f64; 3], k: [f64; 3], m0: f64) -> [f64; 3] {
    let (h0, h1) = (y[1] - y[0], y[2] - y[1]);
    let (s0, s1) = ((k[1] - k[0]) / h0, (k[2] - k[1]) / h1);
    let mid = if s0 * s1 <= 0.0 {
        0.0
    } else {
        let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
        (w1 + w2) / (w1 / s0 + w2 / s1)
    };
    let (a, b0) = (limited(m0, s0), limited(mid, s0));
    let (b1, c) = (limited(mid, s1), limited(0.0, s1));
    // The middle slope is one slope: the lesser in size of the two pieces' limits (both have the
    // sign of the secants where it is not 0).
    let b = if b0.abs() <= b1.abs() { b0 } else { b1 };
    [a, b, c]
}

impl TrunkFit {
    /// `k` at `y` from the three rows' values `k` and slopes `m`: level past the outer rows.
    fn k_at(&self, k: [f64; 3], m: [f64; 3], y: f64) -> f64 {
        let r = &self.rows;
        if y <= r[0].y {
            return k[0];
        }
        if y >= r[2].y {
            return k[2];
        }
        let i = usize::from(y >= r[1].y);
        hermite(r[i].y, r[i + 1].y, k[i], k[i + 1], m[i], m[i + 1], y)
    }

    /// The box at our height `y`: half-breadth, half-depth and middle front to back (metres), and
    /// the table's `f` there.
    pub(super) fn box_at(&self, table: &Table, y: f64) -> (f64, f64, f64, f64) {
        let f = self.map.table_f(y);
        let (tb, td) = vestigium::half_sizes(table, f);
        let s = self.marks.stature;
        let r = &self.rows;
        let b = if y < r[0].y { r[0].b } else { self.k_at([r[0].k_b, r[1].k_b, r[2].k_b], self.slopes_b, y) * tb * s };
        let d = self.k_at([r[0].k_d, r[1].k_d, r[2].k_d], self.slopes_d, y) * td * s;
        let zc = self.marks.axis_z(y) + d * (1.0 - 2.0 * vestigium::beta(table, f));
        (b, d, zc, f)
    }
}

/// The trunk's function from a traced table, for one body (module doc).
pub struct TracedTrunk {
    table: &'static Table,
    name: &'static str,
    sizes: Sizes,
    /// Muscular build intensity (`0.0` keeps `TracedTrunk::of` 100% bit-identical to raw traced
    /// loops; `> 0.0` smoothly rounds the boxy anterior `|x|≈80 mm` ribcage corners inside the
    /// base `truncus` surface so `muscle.rs` needs zero central sternum barrel filler dome).
    muscle: f64,
    /// The fit for the landmarks last asked with (the stage asks with one body's throughout).
    fitted: RefCell<Option<(TrunkLandmarks, Option<TrunkFit>)>>,
}

impl TracedTrunk {
    /// The function for `man`: the men's table for a man, the women's for a woman. Refused, by the
    /// table's name, while that table is [`Table::UNTRACED`]; refused by name for a body with no
    /// size the function reads.
    pub fn of(man: &Homo) -> Result<TracedTrunk, TruncusError> {
        Self::of_styled(man, &BodyStyleOverrides::default())
    }

    /// [`Self::of`] with style breadth overrides (`style.torso_width`: `[shoulders/chest, waist, hips]`).
    /// Bit-identical to [`Self::of`] whenever `style.torso_width == [1.0, 1.0, 1.0]`.
    pub fn of_styled(man: &Homo, style: &BodyStyleOverrides) -> Result<TracedTrunk, TruncusError> {
        match man.body().sex() {
            Sex::Male => TracedTrunk::with_table_styled(man, &truncus_data::MEN, "men", style),
            Sex::Female => TracedTrunk::with_table_styled(man, &truncus_data::WOMEN, "women", style),
        }
    }

    /// The same with the table given (its name for the refusal). A table any of whose stations has
    /// no size (as [`Table::UNTRACED`] has none) is refused as untraced.
    pub(super) fn with_table(man: &Homo, table: &'static Table, name: &'static str) -> Result<TracedTrunk, TruncusError> {
        Self::with_table_styled(man, table, name, &BodyStyleOverrides::default())
    }

    fn with_table_styled(
        man: &Homo,
        table: &'static Table,
        name: &'static str,
        style: &BodyStyleOverrides,
    ) -> Result<TracedTrunk, TruncusError> {
        if table.stations.iter().any(|s| !(s.b > 0.0 && s.d > 0.0)) {
            return Err(TruncusError::Untraced { table: name });
        }
        let body = man.body();
        let m = |name: &'static str| body.dimension(name).map(|v| v / 1000.0).ok_or(TruncusError::Dimension { name });
        let scale_row = |girth: f64, breadth: f64, depth: f64, tw: f64| -> [f64; 3] {
            if (tw - 1.0).abs() < 1e-12 {
                [girth, breadth, depth]
            } else {
                let p0 = ellipse_perimeter(0.5 * breadth, 0.5 * depth).max(1e-9);
                let p1 = ellipse_perimeter(0.5 * breadth * tw, 0.5 * depth);
                [girth * (p1 / p0), breadth * tw, depth]
            }
        };
        let [tw_chest, tw_waist, tw_hip] = style.torso_width;
        for tw in [tw_chest, tw_waist, tw_hip] {
            if !tw.is_finite() || tw <= 0.0 {
                return Err(TruncusError::InvalidScale { field: "torso_width", value: tw });
            }
        }
        let seat = scale_row(m("buttock_circumference")?, m("hip_breadth")?, m("buttock_depth")?, tw_hip);
        let navel = scale_row(m("waist_circumference")?, m("waist_breadth")?, m("waist_depth")?, tw_waist);
        let chest = {
            let (cg, cd, cb) = (m("chest_circumference")?, m("chest_depth")?, m("chest_breadth")?);
            if (tw_chest - 1.0).abs() < 1e-12 {
                [cg, cd, cb]
            } else {
                let p0 = ellipse_perimeter(0.5 * cb, 0.5 * cd).max(1e-9);
                let p1 = ellipse_perimeter(0.5 * cb * tw_chest, 0.5 * cd);
                [cg * (p1 / p0), cd, cb * tw_chest]
            }
        };
        let sizes = Sizes { seat, navel, chest };
        Ok(TracedTrunk { table, name, sizes, muscle: style.muscle.clamp(0.0, 1.0), fitted: RefCell::new(None) })
    }

    /// The table's name ("men" or "women").
    pub fn table_name(&self) -> &'static str {
        self.name
    }

    pub(super) fn table(&self) -> &'static Table {
        self.table
    }

    pub(super) fn sizes(&self) -> Sizes {
        self.sizes
    }

    /// The function fitted to a body's landmarks (steps 1 and 2; 6v): the map, the three rows and
    /// the box's cubics.
    pub(super) fn fit(&self, marks: &TrunkLandmarks) -> Result<TrunkFit, TruncusError> {
        let t = self.table;
        let ours = Landmarks { crotch: marks.crotch, seat: marks.seat, waist: marks.waist, armpit: marks.armpit };
        let map = LandmarkMap::of(ours, t).ok_or(TruncusError::NoMap { ours: [ours.crotch, ours.seat, ours.waist, ours.armpit], table: [t.seat_f, t.waist_f] })?;
        let s = marks.stature;
        let row = |y: f64| {
            let f = map.table_f(y);
            let (tb, td) = vestigium::half_sizes(t, f);
            (f, tb * s, td * s, loop_at(t, f))
        };
        // 6v at the seat's and the navel's rows.
        let sized = |y: f64, [girth, breadth, depth]: [f64; 3]| {
            let (f, table_b, table_d, pts) = row(y);
            let q = depth / breadth;
            let e = ellipse_perimeter(1.0, q);
            let f_tab = tape(&pts, 1.0, q) / e;
            let b = girth / (f_tab * e);
            let d = q * b;
            let f_s = girth / ellipse_perimeter(0.5 * breadth, 0.5 * depth);
            FitRow { y, f, table_b, table_d, b, d, k_b: b / table_b, k_d: d / table_d, girth, tape: tape(&pts, b, d), q, f_tab, f_s, caliper_b: 0.5 * breadth, caliper_d: 0.5 * depth }
        };
        let seat = sized(marks.seat, self.sizes.seat);
        let navel = sized(marks.navel, self.sizes.navel);
        // The chest's row: the survey's depth; the breadth bisected on the hull's tape, which rises
        // with it, until the tape reads the survey's girth.
        let chest = {
            let [girth, depth, caliper] = self.sizes.chest;
            let (f, table_b, table_d, pts) = row(marks.chest);
            let d = 0.5 * depth;
            let least = tape(&pts, 0.0, d);
            if girth.partial_cmp(&least) != Some(std::cmp::Ordering::Greater) {
                return Err(TruncusError::ChestTape { girth_m: girth, least_m: least });
            }
            // The loop reaches at least half its box's breadth (it is normalised by that box), so a
            // hull laid at a half-breadth of half the girth is at least the girth round.
            let (mut lo, mut hi) = (0.0, 0.5 * girth);
            if tape(&pts, hi, d) < girth {
                return Err(TruncusError::ChestTape { girth_m: girth, least_m: least });
            }
            while hi - lo > CHEST_TOL {
                let mid = 0.5 * (lo + hi);
                if mid <= lo || mid >= hi {
                    break;
                }
                if tape(&pts, mid, d) < girth {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            // FORM_MEND 2.2: never under the caliper's chest breadth.
            let b = hi.max(0.5 * caliper);
            let f_tab = tape(&pts, b, d) / ellipse_perimeter(b, d);
            FitRow { y: marks.chest, f, table_b, table_d, b, d, k_b: b / table_b, k_d: d / table_d, girth, tape: tape(&pts, b, d), q: d / b, f_tab, f_s: f64::NAN, caliper_b: 0.5 * caliper, caliper_d: d }
        };
        let rows = [seat, navel, chest];
        let ys = [rows[0].y, rows[1].y, rows[2].y];
        // k_b's slope at the seat that leaves the breadth b = k_b tb(f(y)) S level there.
        let (tb_slope, _) = vestigium::half_sizes_slope(t, rows[0].f);
        let df_dy = map.slopes()[1] / (marks.armpit - marks.crotch);
        let tb0 = rows[0].table_b / s;
        let seat_slope_wanted = -rows[0].k_b * tb_slope * df_dy / tb0;
        let slopes_b = three_knot_slopes(ys, [rows[0].k_b, rows[1].k_b, rows[2].k_b], seat_slope_wanted);
        let slopes_d = three_knot_slopes(ys, [rows[0].k_d, rows[1].k_d, rows[2].k_d], 0.0);
        let seat_breadth_slope = (slopes_b[0] * tb0 + rows[0].k_b * tb_slope * df_dy) * s;
        Ok(TrunkFit { marks: *marks, map, rows, slopes_b, slopes_d, seat_slope_wanted, seat_breadth_slope })
    }

}

impl TrunkSurface for TracedTrunk {
    /// The box and the table's loop at `y` (`None` where the function cannot be fitted to the
    /// body's landmarks: the stage then leaves the vertex where it is and counts it unread).
    fn level(&self, y: f64, marks: &TrunkLandmarks) -> Option<SurfaceLevel> {
        let at = {
            let mut cache = self.fitted.borrow_mut();
            if cache.as_ref().is_none_or(|(m, _)| m != marks) {
                *cache = Some((*marks, self.fit(marks).ok()));
            }
            cache.as_ref().and_then(|(_, f)| f.as_ref().map(|fit| fit.box_at(self.table, y)))
        };
        let (b, d, zc, f) = at?;
        let mut pts = loop_at(self.table, f);
        if self.muscle > 1e-4 && self.name == "men" {
            // Smooth boxy `TracedTrunk` anterior ribcage corners (`theta ∈ [15°, 60°]`, `f ∈ [0.55, 0.98]`)
            // directly in the base surface instead of stacking a `+22.3 mm` sternum barrel dome in
            // `muscle.rs`, leaving `muscle == 0.0` bit-identical for all ANSUR II reference checks.
            let f_w = super::super::smoothstep_f64(0.54, 0.68, f) * (1.0 - super::super::smoothstep_f64(0.94, 1.00, f));
            if f_w > 1e-4 {
                let half = ANGLES / 2;
                let mut r: Vec<f64> = (0..=half)
                    .map(|j| vestigium::rho(self.table, f, TAU * j as f64 / ANGLES as f64))
                    .collect();
                let mut smoothed = r.clone();
                for _ in 0..3 {
                    let prev = smoothed.clone();
                    for j in 1..half {
                        let deg = 360.0 * j as f64 / ANGLES as f64;
                        let corner_w = super::super::smoothstep_f64(10.0, 22.0, deg)
                            * (1.0 - super::super::smoothstep_f64(48.0, 65.0, deg));
                        if corner_w > 1e-4 {
                            let avg = 0.25 * prev[j - 1] + 0.50 * prev[j] + 0.25 * prev[j + 1];
                            smoothed[j] = prev[j] + (avg - prev[j]) * (0.65 * corner_w * f_w * self.muscle);
                        }
                    }
                }
                r = smoothed;
                pts = (0..LOOP_POINTS)
                    .map(|k| {
                        let theta = TAU * k as f64 / LOOP_POINTS as f64;
                        let kk = if k > LOOP_POINTS / 2 { LOOP_POINTS - k } else { k };
                        let (j, w) = (kk / SUB, (kk % SUB) as f64 / SUB as f64);
                        let rv = if kk % SUB == 0 { r[j] } else { r[j] + w * (r[j + 1] - r[j]) };
                        let (sn, cs) = dmath::sin_cos_f64(theta);
                        [rv * sn, rv * cs]
                    })
                    .collect();
            }
        }
        Some(SurfaceLevel { b, d, zc, pts })
    }
}

/// Solves the chest's full breadth (metres) on the traced trunk table (`MEN` / `WOMEN`) at the
/// body's ANSUR II chest landmark fraction so [`super::super::chest_rule`] agrees with the
/// default [`TracedTrunk`] body geometry.
pub(in super::super) fn traced_chest_breadth(body: &specula_corpus::Body) -> Option<f64> {
    let table = match body.sex() {
        Sex::Male => &truncus_data::MEN,
        Sex::Female => &truncus_data::WOMEN,
    };
    let mm = |name: &'static str| body.dimension(name).map(|v| v / 1000.0);
    let (girth, depth) = (mm("chest_circumference")?, mm("chest_depth")?);
    let (crotch, seat, navel, chest, armpit) = (
        mm("crotch_height")?,
        mm("buttock_height")?,
        mm("waist_height_omphalion")?,
        mm("chest_height")?,
        mm("axilla_height")?,
    );
    let tenth = mm("tenth_rib_height").unwrap_or(navel + 0.04);
    let ilio = mm("iliocristale_height").unwrap_or(navel);
    let s = body.stature();
    let waist = (0.5 * (tenth + ilio))
        .max(navel + super::WAIST_OVER_NAVEL * s)
        .min(armpit - super::WAIST_UNDER_ARMPIT * s);
    let ours = Landmarks { crotch, seat, waist, armpit };
    let f = LandmarkMap::of(ours, table)
        .map(|map| map.table_f(chest))
        .unwrap_or_else(|| ((chest - crotch) / (armpit - crotch).max(1e-6)).clamp(0.0, 1.0));
    let pts = loop_at(table, f);
    let d = 0.5 * depth;
    let least = tape(&pts, 0.0, d);
    if girth <= least {
        return None;
    }
    let (mut lo, mut hi) = (0.0, 0.5 * girth);
    if tape(&pts, hi, d) < girth {
        return None;
    }
    while hi - lo > CHEST_TOL {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if tape(&pts, mid, d) < girth {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(2.0 * hi)
}
