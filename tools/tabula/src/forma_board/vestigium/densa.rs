//! The trunk's dense table (FORM_MEND 2.2, the fit, step 0; T.1, the landmark map; T.4, point 1):
//! the loops themselves, 96 stations from the crotch (0) to the armpit (1) by 144 angles, with
//! each station's half-breadth, half-depth and `beta`, the share of the loop's depth behind the
//! body's axis. A man's table is the mean of the reference men, each read at the heights the
//! landmark map through crotch, seat and armpit gives; a woman's is one body's (the first
//! reference). The harmonics of the parent module stay the reading page's.
//!
//! **The landmark map** ([`LandmarkMap`]) is the monotone cubic through three or four pairs of
//! fractions of the way from crotch to armpit: at the inner knots Fritsch and Butland's weighted
//! harmonic mean of the two secants (1984), at the two ends the three-point rule set to 0 where
//! its sign is not the secant's, then Fritsch and Carlson's limiter (1980) in its square form
//! (each of `m_k / d_k` and `m_(k+1) / d_k` at most 3), which keeps every piece monotone. One
//! slope a knot, so the curve's slope has no jump. The model's reader writes the same map again
//! and shares no code with this one (`specula_model::homo::vestigium`); one table of checked values
//! tests both.

use super::super::delineatio::{Canvas, SS};
use super::super::pictura::{Row, Tile};
use super::super::sectio::{self, Figure};
use super::{ellipse_perimeter, hull, perimeter, rays_of, trunk_loop, Anchors, P2, SEAT_TIE, WAIST_TIE, WAIST_WINDOW};

/// How many stations the table has, evenly from the crotch (0) to the armpit (1) inclusive
/// (ESTIMATE, FORM_MEND T.4: about 5 mm apart on a man).
pub const STATIONS: usize = 96;

/// How many angles `rho` is sampled at: every 2.5 degrees (ESTIMATE, T.4).
pub const ANGLES: usize = 144;

/// The fraction of station `i`, `i / 95`.
pub fn station_f(i: usize) -> f64 {
    i as f64 / (STATIONS - 1) as f64
}

/// The angle of sample `j`, radians from the front, turning toward the body's left.
pub fn angle(j: usize) -> f64 {
    (j as f64 * 360.0 / ANGLES as f64).to_radians()
}

/// The step an end station is moved inward by, a share of stature, until its loop is clean. It is
/// moved by at most half a station's spacing on its own body ([`INWARD_CAP`], the lead's 2026-12-17:
/// so that no station is cut beyond the next one); a station still not clean there takes the values
/// of the nearest clean station and is flagged.
const INWARD_STEP: f64 = 1e-5;
const INWARD_CAP: f64 = 0.5;

/// What an end station's loop must be to be clean (ESTIMATES, the builder's; ruling 6w):
/// - at an end, at least [`END_SHARE`] of the half-breadth [`END_PROBE`] of stature further inward,
///   so that a sliver where the legs first meet, or the pinch where the arm parts, is not taken for
///   the trunk;
/// - at EVERY station (ruling 6w, W1), at most [`MAX_MANY`] of the 144 rays cross the loop more
///   than once (single-valued; the bar of 2 sits on observed mirror-symmetric values).
const END_SHARE: f64 = 0.8;
const END_PROBE: f64 = 0.005;
pub const MAX_MANY: usize = 2;

/// The slope at knot `i` of the monotone cubic through `(x, y)` (the module's doc): Fritsch and
/// Butland's at an inner knot, the three-point rule at an end (0 where its sign is not the
/// secant's, and at most 3 times the secant where the secants turn).
fn slope_at(x: &[f64], y: &[f64], i: usize) -> f64 {
    let n = x.len();
    let d = |j: usize| (y[j + 1] - y[j]) / (x[j + 1] - x[j]);
    let h = |j: usize| x[j + 1] - x[j];
    if n < 2 {
        return 0.0;
    }
    if n == 2 {
        return d(0);
    }
    let end = |h0: f64, h1: f64, d0: f64, d1: f64| {
        let m = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1);
        if m * d0 <= 0.0 {
            0.0
        } else if d0 * d1 < 0.0 && m.abs() > 3.0 * d0.abs() {
            3.0 * d0
        } else {
            m
        }
    };
    if i == 0 {
        return end(h(0), h(1), d(0), d(1));
    }
    if i == n - 1 {
        return end(h(n - 2), h(n - 3), d(n - 2), d(n - 3));
    }
    let (h0, h1, d0, d1) = (h(i - 1), h(i), d(i - 1), d(i));
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
    (w1 + w2) / (w1 / d0 + w2 / d1)
}

/// The cubic Hermite piece from `(x0, y0)` to `(x1, y1)` with slopes `m0`, `m1`, at `v`.
fn hermite(x0: f64, x1: f64, y0: f64, y1: f64, m0: f64, m1: f64, v: f64) -> f64 {
    let h = x1 - x0;
    let t = (v - x0) / h;
    let u = 1.0 - t;
    (1.0 + 2.0 * t) * u * u * y0 + t * u * u * h * m0 + t * t * (3.0 - 2.0 * t) * y1 + t * t * (t - 1.0) * h * m1
}

/// The monotone cubic through `(x, y)` (`x` rising) read at `v`, level past the ends: the table's
/// reading along its stations.
pub fn along(x: &[f64], y: &[f64], v: f64) -> f64 {
    let n = x.len();
    if n == 0 {
        return f64::NAN;
    }
    if n == 1 || v <= x[0] {
        return y[0];
    }
    if v >= x[n - 1] {
        return y[n - 1];
    }
    let i = x.windows(2).position(|w| v < w[1]).unwrap_or(n - 2);
    hermite(x[i], x[i + 1], y[i], y[i + 1], slope_at(x, y, i), slope_at(x, y, i + 1), v)
}

/// The landmark map (T.1): the monotone cubic through pairs of fractions, one body's (`x`) to
/// another's (`y`).
#[derive(Clone, Debug, PartialEq)]
pub struct LandmarkMap {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// The slope at each knot (the second body's fraction per the first's).
    pub m: Vec<f64>,
}

impl LandmarkMap {
    /// The map through `(x_k, y_k)`, two to four knots, both rising strictly and finite.
    pub fn new(x: &[f64], y: &[f64]) -> Result<LandmarkMap, String> {
        if x.len() != y.len() || !(2..=4).contains(&x.len()) {
            return Err(format!("the landmark map takes 2 to 4 pairs, not {} and {}", x.len(), y.len()));
        }
        if x.iter().chain(y).any(|v| !v.is_finite()) || x.windows(2).any(|w| w[1] <= w[0]) || y.windows(2).any(|w| w[1] <= w[0]) {
            return Err(format!("the landmark map's knots must rise on both bodies: {x:?} to {y:?}"));
        }
        let mut m: Vec<f64> = (0..x.len()).map(|i| slope_at(x, y, i)).collect();
        // Fritsch and Carlson's limiter, its square: alpha and beta at most 3 on every piece.
        for k in 0..x.len() - 1 {
            let d = (y[k + 1] - y[k]) / (x[k + 1] - x[k]);
            m[k] = m[k].clamp(0.0, 3.0 * d);
            m[k + 1] = m[k + 1].clamp(0.0, 3.0 * d);
        }
        Ok(LandmarkMap { x: x.to_vec(), y: y.to_vec(), m })
    }
    /// The second body's fraction at the first's `v`, held to the end knots' values past them.
    pub fn at(&self, v: f64) -> f64 {
        let n = self.x.len();
        if v <= self.x[0] {
            return self.y[0];
        }
        if v >= self.x[n - 1] {
            return self.y[n - 1];
        }
        let k = self.x.windows(2).position(|w| v < w[1]).unwrap_or(n - 2);
        hermite(self.x[k], self.x[k + 1], self.y[k], self.y[k + 1], self.m[k], self.m[k + 1], v)
    }
    /// The slope of piece `k` at `t` in [0, 1] along it.
    #[cfg(test)]
    pub fn slope_of_piece(&self, k: usize, t: f64) -> f64 {
        let h = self.x[k + 1] - self.x[k];
        (6.0 * t * t - 6.0 * t) * (self.y[k] - self.y[k + 1]) / h + (3.0 * t * t - 4.0 * t + 1.0) * self.m[k] + (3.0 * t * t - 2.0 * t) * self.m[k + 1]
    }
}

/// One station of one body, cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// The table's fraction it stands for, and the fraction of this body's own way it was cut at.
    pub f: f64,
    pub g: f64,
    /// Its height (metres) and how far it was stepped inward from `g`'s level for a clean loop
    /// (metres; 0 but at an end).
    pub y: f64,
    pub inward: f64,
    /// The box's half-breadth and half-depth, shares of stature.
    pub b: f64,
    pub d: f64,
    /// The share of the depth behind the axis, `(z_axis - z_back) / (z_front - z_back)`.
    pub beta: f64,
    /// The back's and the front's lines against the axis, shares of stature (the back negative
    /// when behind).
    pub back: f64,
    pub front: f64,
    /// `rho` at the 144 angles, the two halves averaged, and their greatest difference.
    pub rho: Vec<f64>,
    pub halves: f64,
    /// The convex hull's length round, a share of stature, and over the ellipse's of `b`, `d`.
    pub hull: f64,
    pub fullness: f64,
    /// Rays crossing the loop more than once.
    pub many: usize,
    /// An end station with no clean loop within half a station's spacing inward: its numbers are
    /// the nearest clean station's (its `y` too), flagged.
    pub flagged: bool,
}

/// A body cut at every station.
#[derive(Clone, Debug, PartialEq)]
pub struct Dense {
    pub stature: f64,
    pub anchors: Anchors,
    pub cuts: Vec<Cut>,
}

impl Dense {
    /// The stations flagged ([`Cut::flagged`]), by number.
    pub fn flagged(&self) -> Vec<usize> {
        self.cuts.iter().enumerate().filter(|c| c.1.flagged).map(|c| c.0).collect()
    }
}

/// The halves of a sampled `rho` averaged (`rho(t)` with `rho(-t)`), and their greatest difference.
pub fn halves(rho: &[f64]) -> (Vec<f64>, f64) {
    let n = rho.len();
    let mut most = 0.0f64;
    let out = (0..n)
        .map(|j| {
            let k = (n - j) % n;
            most = most.max((rho[j] - rho[k]).abs());
            (rho[j] + rho[k]) * 0.5
        })
        .collect();
    (out, most)
}

/// The trunk's loop at `y` cut cleanly (closed, every one of the 144 rays meeting it): its numbers
/// as a [`Cut`] with `f`, `g` and `inward` left 0.
fn cut_at(fig: &Figure, y: f64, s: f64, axis_z: f64) -> Option<Cut> {
    let l = trunk_loop(fig, y)?;
    if !l.closed || l.pts.len() < 3 {
        return None;
    }
    let e = l.extent();
    let (b, d) = ((e[1] - e[0]) * 0.5, (e[3] - e[2]) * 0.5);
    if b <= 0.0 || d <= 0.0 {
        return None;
    }
    let (xc, zc) = ((e[0] + e[1]) * 0.5, (e[2] + e[3]) * 0.5);
    let normal: Vec<P2> = l.pts.iter().map(|p| [(p[0] - xc) / b, (p[1] - zc) / d]).collect();
    let (raw, many, none) = rays_of(&normal, ANGLES);
    if none > 0 {
        return None;
    }
    let (rho, halves) = halves(&raw);
    let hull_len = perimeter(&hull(&l.pts));
    let (zb, zf) = (zc - d, zc + d);
    Some(Cut {
        f: 0.0,
        g: 0.0,
        y,
        inward: 0.0,
        b: b / s,
        d: d / s,
        beta: (axis_z - zb) / (zf - zb),
        back: (zb - axis_z) / s,
        front: (zf - axis_z) / s,
        rho,
        halves,
        hull: hull_len / s,
        fullness: hull_len / ellipse_perimeter(b, d),
        many,
        flagged: false,
    })
}

/// A body (stature `s`, axis, anchors) cut at the 96 stations, station `i` at the fraction
/// `at(f_i)` of its own way from crotch to armpit (ruling 6w, W1):
/// - Every station is tested for single-valuedness (`cut.many <= MAX_MANY`); end stations also
///   require `cut.b >= END_SHARE * b_in` and may step inward by at most [`INWARD_CAP`] of a
///   station's spacing.
/// - A run of unclean stations touching an end (`0..first_clean` or `(last_clean+1)..STATIONS`)
///   takes the numbers of the first clean station inward from that end, each flagged.
/// - Any unclean station that touches neither end (strictly between `first_clean` and `last_clean`)
///   is an error naming that station.
pub fn dense(fig: &Figure, s: f64, axis: &sectio::BodyAxis, anchors: Anchors, at: &dyn Fn(f64) -> f64) -> Result<Dense, String> {
    let (c, a) = (anchors.crotch, anchors.armpit);
    let cap = INWARD_CAP * (a - c) / (STATIONS - 1) as f64;
    let mut cuts: Vec<Option<Cut>> = Vec::with_capacity(STATIONS);
    let mut raw_many: Vec<Option<usize>> = Vec::with_capacity(STATIONS);
    for i in 0..STATIONS {
        let f = station_f(i);
        let g = at(f);
        let y0 = c + g * (a - c);
        let toward = if i == 0 { 1.0 } else if i == STATIONS - 1 { -1.0 } else { 0.0 };
        let most = if toward == 0.0 { 0 } else { (cap / (INWARD_STEP * s)).floor() as usize };
        let b_in = if toward == 0.0 { 0.0 } else { let y = y0 + toward * END_PROBE * s; cut_at(fig, y, s, axis.z_at(y)).map_or(0.0, |c| c.b) };
        let mut seen_many = None;
        let found = (0..=most).find_map(|k| {
            let y = y0 + toward * INWARD_STEP * s * k as f64;
            let cut = cut_at(fig, y, s, axis.z_at(y))?;
            if k == 0 {
                seen_many = Some(cut.many);
            }
            let wide_enough = toward == 0.0 || cut.b >= END_SHARE * b_in;
            (wide_enough && cut.many <= MAX_MANY).then(|| (cut, (y - y0).abs()))
        });
        raw_many.push(seen_many);
        match found {
            Some((mut cut, inward)) => {
                cut.f = f;
                cut.g = g;
                cut.inward = inward;
                cuts.push(Some(cut));
            }
            None => cuts.push(None),
        }
    }
    let first_clean = (0..STATIONS).find(|&i| cuts[i].is_some()).ok_or_else(|| "no clean station found between crotch and armpit".to_owned())?;
    let last_clean = (0..STATIONS).rfind(|&i| cuts[i].is_some()).ok_or_else(|| "no clean station found between crotch and armpit".to_owned())?;
    for i in (first_clean + 1)..last_clean {
        if cuts[i].is_none() {
            let f = station_f(i);
            let y0 = c + at(f) * (a - c);
            return Err(match raw_many[i] {
                Some(m) => format!("station {i} (f {f:.4}, height {:.4} of stature): not single-valued ({m} many-valued rays, limit {MAX_MANY})", y0 / s),
                None => format!("station {i} (f {f:.4}, height {:.4} of stature): no clean loop of the trunk", y0 / s),
            });
        }
    }
    // Any run of unclean stations touching an end takes the first clean station inward, flagged.
    let fill = |cuts: &mut [Option<Cut>], i: usize, clean_idx: usize| {
        let f = station_f(i);
        let g = at(f);
        let y0 = c + g * (a - c);
        let mut cut = cuts[clean_idx].clone().expect("clean station");
        cut.inward = (cut.y - y0).abs();
        cut.f = f;
        cut.g = g;
        cut.flagged = true;
        cuts[i] = Some(cut);
    };
    for i in 0..first_clean {
        fill(&mut cuts, i, first_clean);
    }
    for i in (last_clean + 1)..STATIONS {
        fill(&mut cuts, i, last_clean);
    }
    Ok(Dense { stature: s, anchors, cuts: cuts.into_iter().map(|c| c.expect("every station cut or taken")).collect() })
}

/// A table's station: what the generator reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub b: f64,
    pub d: f64,
    pub beta: f64,
    pub rho: Vec<f64>,
}

/// A table: its seat's and waist's fractions of the way from crotch to armpit and its 96 stations.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub seat_f: f64,
    pub waist_f: f64,
    /// The waist's levels reach the edge of the rule's window (no waist by the rule; the middle
    /// of the least levels is kept and said).
    pub waist_edge: bool,
    pub stations: Vec<Station>,
    /// The stations whose numbers were taken from the next one on some body the table is made
    /// from ([`Cut::flagged`]), by number.
    pub flagged: Vec<usize>,
}

/// One body's own table (a woman's: FORM_MEND 2.2, step 0), cut at its own plain fractions.
pub fn own_table(d: &Dense) -> Result<Table, String> {
    let seat_f = d.anchors.seat_share().ok_or("the table's body has no seat by the rule")?;
    if d.anchors.edge || d.anchors.placed.is_some() {
        return Err("the table's body has no waist by the rule".to_owned());
    }
    if d.cuts.iter().any(|c| c.g != c.f) {
        return Err("one body's table is cut at its own plain fractions".to_owned());
    }
    let stations = d.cuts.iter().map(|c| Station { b: c.b, d: c.d, beta: c.beta, rho: c.rho.clone() }).collect();
    Ok(Table { seat_f, waist_f: d.anchors.waist_share(), waist_edge: false, stations, flagged: d.flagged() })
}

/// The seat on a table by the tool's rule ([`super::RULES`], the seat), applied to the table's own
/// back line, `2 d beta` behind the axis (shares of stature; metres at stature `s`): among the
/// stations strictly between the crotch (0) and `waist_f`, the middle of those whose back stands
/// within 1 mm of the furthest behind. `None` when those reach the first or the last station
/// scanned (no seat by the rule: flagged, not guessed).
pub fn seat_on(stations: &[Station], waist_f: f64, s: f64) -> Option<f64> {
    let backs: Vec<(f64, f64)> = stations.iter().enumerate().map(|(i, st)| (station_f(i), 2.0 * st.d * st.beta)).filter(|(f, _)| *f > 0.0 && *f < waist_f).collect();
    let most = backs.iter().map(|b| b.1).fold(f64::MIN, f64::max);
    let tied: Vec<f64> = backs.iter().filter(|b| (most - b.1) * s <= SEAT_TIE).map(|b| b.0).collect();
    let (Some(a), Some(z)) = (tied.first(), tied.last()) else { return None };
    let edge = backs.first().is_some_and(|w| w.0 >= *a) || backs.last().is_some_and(|w| w.0 <= *z);
    (!edge).then_some((a + z) * 0.5)
}

/// The box's middle and half-sizes of the polygon `rho` draws (its samples at their angles).
fn polygon(rho: &[f64]) -> Vec<P2> {
    rho.iter().enumerate().map(|(j, r)| [r * angle(j).sin(), r * angle(j).cos()]).collect()
}

/// `rho` normalised by its own box again: the polygon of its samples put in the frame of its box
/// and sampled at the same angles (halves averaged, so a sum of mirrored loops stays mirrored).
pub fn renormalised(rho: &[f64]) -> Vec<f64> {
    let pts = polygon(rho);
    let e = pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
    let (b, d) = ((e[1] - e[0]) * 0.5, (e[3] - e[2]) * 0.5);
    let (xc, zc) = ((e[0] + e[1]) * 0.5, (e[2] + e[3]) * 0.5);
    let normal: Vec<P2> = pts.iter().map(|p| [(p[0] - xc) / b, (p[1] - zc) / d]).collect();
    halves(&rays_of(&normal, ANGLES).0).0
}

/// The mean of several loops' `rho`, angle by angle, normalised by its own box again (step 0).
pub fn mean_loop(rhos: &[&[f64]]) -> Vec<f64> {
    let n = rhos.len().max(1) as f64;
    let mean: Vec<f64> = (0..ANGLES).map(|j| rhos.iter().map(|r| r[j]).sum::<f64>() / n).collect();
    renormalised(&mean)
}

/// The waist on a table by the tool's rule, applied to its half-breadths `b` (shares of stature
/// `s`): in the middle half of the way, the middle of the stations whose breadth is within 1 mm of
/// the least. Returns the fraction and whether the least stations reach the window's edge.
pub fn waist_on(b: &[f64], s: f64) -> (f64, bool) {
    let inside: Vec<(f64, f64)> = b.iter().enumerate().map(|(i, v)| (station_f(i), *v)).filter(|(f, _)| (WAIST_WINDOW[0]..=WAIST_WINDOW[1]).contains(f)).collect();
    let least = inside.iter().map(|w| w.1).fold(f64::MAX, f64::min);
    let tied: Vec<f64> = inside.iter().filter(|w| 2.0 * (w.1 - least) * s <= WAIST_TIE).map(|w| w.0).collect();
    let (Some(a), Some(z)) = (tied.first(), tied.last()) else { return (f64::NAN, true) };
    let edge = inside.first().is_some_and(|w| w.0 >= *a) || inside.last().is_some_and(|w| w.0 <= *z);
    ((a + z) * 0.5, edge)
}

/// The alignment through crotch, seat and armpit only (not the waist), from a common seat to a
/// man's own: since the lead's ruling of 2026-12-17 (FORM_MEND 2.2, step 0, mark 6m) a computed
/// comparison only, printed beside the men's spread at plain fractions; the table is not made by it.
pub fn alignment(table_seat: f64, a: &Anchors) -> Result<LandmarkMap, String> {
    let s = a.seat_share().ok_or("a reference man with no seat by the rule cannot be aligned")?;
    LandmarkMap::new(&[0.0, table_seat, 1.0], &[0.0, s, 1.0])
}

/// The spread of the men about their mean for one number: at each station the greatest
/// `|x_k - mean|` over the men; then its mean over the stations, its greatest and where (`f`).
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    pub name: &'static str,
    pub mean: f64,
    pub most: f64,
    pub at: f64,
}

/// The numbers the spread is printed for: `b`, `d`, `beta`, the back's and the front's lines.
pub const SPREAD_OF: [&str; 5] = ["b", "d", "beta", "back", "front"];

fn number(c: &Cut, name: &str) -> f64 {
    match name {
        "b" => c.b,
        "d" => c.d,
        "beta" => c.beta,
        "back" => c.back,
        _ => c.front,
    }
}

/// The men's spread about their mean, for each of [`SPREAD_OF`].
pub fn spread(men: &[Dense]) -> Vec<Spread> {
    SPREAD_OF
        .iter()
        .map(|&name| {
            let per: Vec<f64> = (0..STATIONS)
                .map(|i| {
                    let v: Vec<f64> = men.iter().map(|m| number(&m.cuts[i], name)).collect();
                    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
                    v.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max)
                })
                .collect();
            let (i, most) = per.iter().enumerate().fold((0, f64::MIN), |b, (i, v)| if *v > b.1 { (i, *v) } else { b });
            Spread { name, mean: per.iter().sum::<f64>() / STATIONS as f64, most, at: station_f(i) }
        })
        .collect()
}

/// A body the men's table is made from: its figure, stature, axis and anchors.
pub struct Body<'a> {
    pub fig: &'a Figure,
    pub stature: f64,
    pub axis: &'a sectio::BodyAxis,
    pub anchors: Anchors,
}

/// The men's table and how it was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Men {
    pub table: Table,
    /// Each man cut at plain fractions of his own way (the table's), and, for the comparison
    /// only, through the alignment from the men's mean seat to his own ([`alignment`]).
    pub plain: Vec<Dense>,
    pub mapped: Vec<Dense>,
    pub maps: Vec<LandmarkMap>,
    /// Each man's own seat (a fraction of his way) and their mean, beside the table's seat, which
    /// is found on the mean table itself.
    pub seats: Vec<f64>,
    pub seat_mean: f64,
    /// The spread about the mean, aligned (the comparison) and plain (the table's).
    pub spread_mapped: Vec<Spread>,
    pub spread_plain: Vec<Spread>,
}

/// The men's table (FORM_MEND 2.2, step 0, as the lead ruled on 2026-12-17, mark 6m): each man
/// cut at the table's 96 stations by plain fractions of his own way from crotch to armpit; `rho`
/// the mean angle by angle, normalised by its box again; `b`, `d` and `beta` plain means; then the
/// table's waist found on its own `b` ([`waist_on`]) and its seat on its own back line
/// ([`seat_on`]), by the tool's rules. The alignment through the seat is kept as a comparison.
pub fn men(bodies: &[Body]) -> Result<Men, String> {
    if bodies.is_empty() {
        return Err("the men's table needs at least one reference".to_owned());
    }
    let seats = bodies.iter().map(|b| b.anchors.seat_share().ok_or("a reference man has no seat by the rule")).collect::<Result<Vec<f64>, _>>()?;
    let seat_mean = seats.iter().sum::<f64>() / seats.len() as f64;
    let maps = bodies.iter().map(|b| alignment(seat_mean, &b.anchors)).collect::<Result<Vec<_>, _>>()?;
    let mapped = bodies.iter().zip(&maps).map(|(b, m)| dense(b.fig, b.stature, b.axis, b.anchors, &|f| m.at(f))).collect::<Result<Vec<_>, _>>()?;
    let plain = bodies.iter().map(|b| dense(b.fig, b.stature, b.axis, b.anchors, &|f| f)).collect::<Result<Vec<_>, _>>()?;
    let n = plain.len() as f64;
    let stations: Vec<Station> = (0..STATIONS)
        .map(|i| {
            let rhos: Vec<&[f64]> = plain.iter().map(|m| m.cuts[i].rho.as_slice()).collect();
            let mean = |name: &str| plain.iter().map(|m| number(&m.cuts[i], name)).sum::<f64>() / n;
            Station { b: mean("b"), d: mean("d"), beta: mean("beta"), rho: mean_loop(&rhos) }
        })
        .collect();
    let stature = bodies.iter().map(|b| b.stature).sum::<f64>() / n;
    let (waist_f, waist_edge) = waist_on(&stations.iter().map(|s| s.b).collect::<Vec<_>>(), stature);
    let seat_f = seat_on(&stations, waist_f, stature).ok_or("the men's mean table has no seat by the rule: its back's furthest stations reach the crotch's or the waist's end")?;
    let mut flagged: Vec<usize> = plain.iter().flat_map(Dense::flagged).collect();
    flagged.sort_unstable();
    flagged.dedup();
    Ok(Men { table: Table { seat_f, waist_f, waist_edge, stations, flagged }, spread_mapped: spread(&mapped), spread_plain: spread(&plain), plain, mapped, maps, seats, seat_mean })
}

/// The table read at fraction `f` (a monotone cubic over the stations, level past the ends).
pub fn read(t: &Table, f: f64) -> Station {
    let x: Vec<f64> = (0..t.stations.len()).map(station_f).collect();
    let col = |of: &dyn Fn(&Station) -> f64| -> f64 { along(&x, &t.stations.iter().map(of).collect::<Vec<_>>(), f) };
    Station {
        b: col(&|s| s.b),
        d: col(&|s| s.d),
        beta: col(&|s| s.beta),
        rho: (0..ANGLES).map(|j| col(&|s| s.rho[j])).collect(),
    }
}

/// Five decimals, or `-`.
fn num(v: f64) -> String {
    if v.is_finite() { format!("{v:.5}") } else { "-".to_owned() }
}

fn hashed(head: &[String]) -> String {
    head.iter().map(|l| format!("# {l}\n")).collect()
}

fn rho_cols() -> String {
    (0..ANGLES).map(|j| format!("\tdeg{:.1}", j as f64 * 360.0 / ANGLES as f64)).collect()
}

/// `trace-dense-<name>.tsv`: one body's 96 cuts.
pub fn dense_tsv(d: &Dense, head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str("# f: the table's fraction of crotch (0) to armpit (1); g: this body's own fraction it was cut at; h: height, share of stature; inward_mm: how far an end cut was stepped inward for a clean loop; b, d: the box's half-sizes; back, front: the loop's back and front against the body's axis; hull: the convex hull's length round (all four shares of stature); beta: the share of the depth behind the axis; fullness: hull over the ellipse of b, d; halves: the greatest |rho(t) - rho(-t)|; many: rays crossing more than once; flagged: 1 where an end station found no clean loop within half a station's spacing inward and took the next station's numbers; then rho at 144 angles from the front turning toward the left, halves averaged\n");
    out.push_str("i\tf\tg\th\tinward_mm\tb\td\tbeta\tback\tfront\thull\tfullness\thalves\tmany\tflagged");
    out.push_str(&rho_cols());
    out.push('\n');
    for (i, c) in d.cuts.iter().enumerate() {
        out.push_str(&format!("{i}\t{}\t{}\t{}\t{:.3}", num(c.f), num(c.g), num(c.y / d.stature), c.inward * 1000.0));
        for v in [c.b, c.d, c.beta, c.back, c.front, c.hull, c.fullness, c.halves] {
            out.push('\t');
            out.push_str(&num(v));
        }
        out.push_str(&format!("\t{}\t{}", c.many, u8::from(c.flagged)));
        for r in &c.rho {
            out.push('\t');
            out.push_str(&num(*r));
        }
        out.push('\n');
    }
    out
}

/// `trace-dense-table.tsv`: the table the generator reads.
pub fn table_tsv(t: &Table, head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str(&format!("# seat_f {}, waist_f {}{}\n", num(t.seat_f), num(t.waist_f), if t.waist_edge { " (NO WAIST BY THE RULE on the table: its least breadth reaches the window's edge)" } else { "" }));
    out.push_str(&format!("# {}\n", flagged_said(t)));
    out.push_str("i\tf\tb\td\tbeta");
    out.push_str(&rho_cols());
    out.push('\n');
    for (i, s) in t.stations.iter().enumerate() {
        out.push_str(&format!("{i}\t{}\t{}\t{}\t{}", num(station_f(i)), num(s.b), num(s.d), num(s.beta)));
        for r in &s.rho {
            out.push('\t');
            out.push_str(&num(*r));
        }
        out.push('\n');
    }
    out
}

/// One station's miss of ours against the table: the mean over the angles of `|rho - rho_t|`,
/// and `b`, `d`, `beta` less the table's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Miss {
    pub rho: f64,
    pub b: f64,
    pub d: f64,
    pub beta: f64,
}

/// Ours (cut at its own plain fractions) against the table: at our station `i` the table is
/// read at `to_table(g_i)`.
pub fn misses(ours: &Dense, t: &Table, to_table: &dyn Fn(f64) -> f64) -> Vec<(f64, Miss)> {
    ours.cuts
        .iter()
        .map(|c| {
            let f = to_table(c.g);
            let r = read(t, f);
            let rho = c.rho.iter().zip(&r.rho).map(|(a, b)| (a - b).abs()).sum::<f64>() / ANGLES as f64;
            (f, Miss { rho, b: c.b - r.b, d: c.d - r.d, beta: c.beta - r.beta })
        })
        .collect()
}

fn mean_abs(v: &[(f64, Miss)], of: fn(&Miss) -> f64) -> f64 {
    v.iter().map(|m| of(&m.1).abs()).sum::<f64>() / v.len().max(1) as f64
}

/// Where the front stands furthest forward between `from` and `to` (fractions of this body's own
/// way) and how tall the bulge is: the run of stations round the furthest whose front is within
/// half the bulge's depth (its greatest less its least front in the window) of the greatest
/// (ESTIMATE of the rule). Heights as shares of stature: (furthest, run from, run to, depth).
pub fn bulge(d: &Dense, from: f64, to: f64) -> Option<(f64, f64, f64, f64)> {
    let w: Vec<&Cut> = d.cuts.iter().filter(|c| c.g >= from && c.g <= to).collect();
    let (k, top) = w.iter().enumerate().fold((0, f64::MIN), |b, (k, c)| if c.front > b.1 { (k, c.front) } else { b });
    let least = w.iter().map(|c| c.front).fold(f64::MAX, f64::min);
    if w.is_empty() {
        return None;
    }
    let half = top - (top - least) * 0.5;
    let (mut lo, mut hi) = (k, k);
    while lo > 0 && w[lo - 1].front >= half {
        lo -= 1;
    }
    while hi + 1 < w.len() && w[hi + 1].front >= half {
        hi += 1;
    }
    let s = d.stature;
    Some((w[k].y / s, w[lo].y / s, w[hi].y / s, top - least))
}

/// The spread's heading, on the page and above the emitted block.
pub const SPREAD_HEAD: &str = "the men's spread about their mean (at each station the greatest |x - mean| over the men; b, d, back, front shares of stature): aligned through crotch, seat and armpit (a comparison only) | at plain fractions (the table's)";

/// The flagged stations of a table, in words: their count and numbers.
pub fn flagged_said(t: &Table) -> String {
    if t.flagged.is_empty() {
        "flagged stations: 0 (every end station found a clean loop within half a station's spacing inward)".to_owned()
    } else {
        format!(
            "flagged stations: {} ({}): no clean loop within half a station's spacing inward on some body; the next station's numbers taken",
            t.flagged.len(),
            t.flagged.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
        )
    }
}

/// The men's table's seat, found on the mean, beside each man's own seat and their mean.
pub fn seats_said(m: &Men) -> String {
    format!(
        "the table's seat {:.4}, found on the mean table's own back line (2 d beta) by the seat's rule; the men's own seats {} (their mean {:.4})",
        m.table.seat_f,
        m.seats.iter().map(|s| format!("{s:.4}")).collect::<Vec<_>>().join(", "),
        m.seat_mean
    )
}

/// The four landmarks of a body as fractions of its way: crotch 0, seat, waist, armpit 1.
fn four(a: &Anchors) -> (Option<f64>, f64) {
    (a.seat_share(), a.waist_share())
}

/// The page's section: the landmarks, the table, the men's spread (when a mean), ours through the
/// map beside plain fractions, and (`bulge_of`: the table's own body, for a woman) the bust.
pub struct PageAsk<'a> {
    pub ours_label: &'a str,
    pub ours: &'a Dense,
    pub table: &'a Table,
    pub how: &'a str,
    pub refs: &'a [(&'a str, &'a Dense)],
    pub men: Option<&'a Men>,
    pub bulge_of: Option<(&'a str, &'a Dense)>,
}

/// The map from our fractions to the table's through our four landmarks (three when ours has no
/// seat by the rule), and whether the seat was left out.
pub fn ours_map(ours: &Anchors, t: &Table) -> Result<(LandmarkMap, bool), String> {
    let (seat, waist) = four(ours);
    match seat {
        Some(s) => Ok((LandmarkMap::new(&[0.0, s, waist, 1.0], &[0.0, t.seat_f, t.waist_f, 1.0])?, false)),
        None => Ok((LandmarkMap::new(&[0.0, waist, 1.0], &[0.0, t.waist_f, 1.0])?, true)),
    }
}

/// The dense section of `trace.txt`, and the rows of `trace-dense-miss.tsv`.
pub fn page(ask: &PageAsk) -> Result<(String, String), String> {
    let t = ask.table;
    let mut out = String::new();
    out.push_str(&format!(
        "\nDENSE TABLE (FORM_MEND 2.2 the fit, step 0; T.1 the landmark map): {STATIONS} stations from the crotch (0) to the armpit (1), {ANGLES} angles; {}\n",
        ask.how
    ));
    out.push_str(&format!("  the table: seat {:.4}, waist {:.4} of crotch to armpit{}\n", t.seat_f, t.waist_f, if t.waist_edge { " (NO WAIST BY THE RULE on the table: kept, flagged)" } else { "" }));
    out.push_str(&format!("  {}\n", flagged_said(t)));
    if let Some(m) = ask.men {
        out.push_str(&format!("  {}\n", seats_said(m)));
    }
    out.push_str("  landmarks (shares of stature; in brackets, of crotch to armpit); inward: how far the end cuts were stepped in for a clean loop\n");
    let line = |label: &str, d: &Dense| -> String {
        let a = &d.anchors;
        let s = d.stature;
        let seat = a.seat.map_or_else(|| "NONE BY THE RULE".to_owned(), |y| format!("{:.4} ({:.4})", y / s, a.share(y)));
        let waist = format!("{:.4} ({:.4}){}", a.waist / s, a.waist_share(), if a.placed.is_some() { " PLACED" } else if a.edge { " AT THE WINDOW'S EDGE" } else { "" });
        format!(
            "    {label}: crotch {:.4}, seat {seat}, waist {waist}, armpit {:.4}; inward {:.3} mm at the crotch, {:.3} mm at the armpit\n",
            a.crotch / s,
            a.armpit / s,
            d.cuts[0].inward * 1000.0,
            d.cuts[STATIONS - 1].inward * 1000.0
        )
    };
    for (label, d) in ask.refs {
        out.push_str(&line(label, d));
    }
    out.push_str(&line(ask.ours_label, ask.ours));
    if let Some(m) = ask.men {
        out.push_str(&format!("  {SPREAD_HEAD}\n"));
        for (a, p) in m.spread_mapped.iter().zip(&m.spread_plain) {
            out.push_str(&format!("    {:<5} mean {:.4}, greatest {:.4} at f {:.3} | mean {:.4}, greatest {:.4} at f {:.3}\n", a.name, a.mean, a.most, a.at, p.mean, p.most, p.at));
        }
        for (label, map) in ask.refs.iter().map(|r| r.0).zip(&m.maps) {
            out.push_str(&format!("    {label} (the comparison): the men's mean seat {:.4} is his {:.4}; slopes {}\n", map.x[1], map.y[1], map.m.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(", ")));
        }
    }
    let (map, no_seat) = ours_map(&ask.ours.anchors, t)?;
    let (os, ow) = four(&ask.ours.anchors);
    out.push_str(&format!(
        "  ours through the map (knots ours -> table: {}){}; its slope (the table's fraction per ours) at the knots: {}\n",
        map.x.iter().zip(&map.y).map(|(x, y)| format!("{x:.4}->{y:.4}")).collect::<Vec<_>>().join(", "),
        if no_seat { " (OURS HAS NO SEAT BY THE RULE: the map goes through crotch, waist and armpit)" } else { "" },
        map.m.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(", ")
    ));
    if let Some(s) = os {
        out.push_str(&format!(
            "  the stretches, ours over the table's (each a share of its own trunk): crotch to seat {:.3}, seat to waist {:.3}, waist to armpit {:.3}\n",
            s / t.seat_f,
            (ow - s) / (t.waist_f - t.seat_f),
            (1.0 - ow) / (1.0 - t.waist_f)
        ));
    }
    let mapped = misses(ask.ours, t, &|g| map.at(g));
    let plain = misses(ask.ours, t, &|g| g);
    out.push_str("  ours' miss against the table, the mean over the stations (rho: mean |rho_ours - rho_table| over the angles; b, d: shares of stature): through the map | at plain fractions\n");
    for (name, of) in [("rho", (|m: &Miss| m.rho) as fn(&Miss) -> f64), ("b", |m| m.b), ("d", |m| m.d), ("beta", |m| m.beta)] {
        out.push_str(&format!("    {name:<5} {:.4} | {:.4}\n", mean_abs(&mapped, of), mean_abs(&plain, of)));
    }
    out.push_str("  by station (every eighth; all 96 in trace-dense-miss.tsv): ours' f, the table's f through the map; rho, b, d, beta through the map | plain\n");
    for i in (0..STATIONS).step_by(8).chain([STATIONS - 1]) {
        let (f, a) = mapped[i];
        let p = plain[i].1;
        out.push_str(&format!(
            "    {:.3} -> {:.3}: {:.4} {:+.4} {:+.4} {:+.4} | {:.4} {:+.4} {:+.4} {:+.4}\n",
            station_f(i),
            f,
            a.rho,
            a.b,
            a.d,
            a.beta,
            p.rho,
            p.b,
            p.d,
            p.beta
        ));
    }
    if let Some((label, body)) = ask.bulge_of {
        out.push_str("  the bust: where the front stands furthest forward between the waist and the armpit, and the run where it is within half the bulge's depth of its greatest (ESTIMATE of the rule); heights, shares of stature\n");
        for (l, d) in [(label, body), (ask.ours_label, ask.ours)] {
            match bulge(d, d.anchors.waist_share(), 1.0) {
                Some((at, lo, hi, depth)) => out.push_str(&format!(
                    "    {l}: furthest at {at:.4}; the run {lo:.4} to {hi:.4}, {:.1} mm tall; the bulge {:.1} mm deep\n",
                    (hi - lo) * d.stature * 1000.0,
                    depth * d.stature * 1000.0
                )),
                None => out.push_str(&format!("    {l}: no station between the waist and the armpit\n")),
            }
        }
    }
    let mut tsv = String::from("i\tf_ours\tf_table\trho_mapped\tb_mapped\td_mapped\tbeta_mapped\trho_plain\tb_plain\td_plain\tbeta_plain\n");
    for i in 0..STATIONS {
        let (f, a) = mapped[i];
        let p = plain[i].1;
        tsv.push_str(&format!("{i}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", num(station_f(i)), num(f), num(a.rho), num(a.b), num(a.d), num(a.beta), num(p.rho), num(p.b), num(p.d), num(p.beta)));
    }
    Ok((out, tsv))
}

/// A tile's size in pixels, and how many pixels the box's unit is.
const TILE: usize = 240;
const UNIT: f64 = 78.0;
const GUIDE: [u8; 3] = [215, 215, 215];
const REF_GREY: [u8; 3] = [150, 150, 150];
const MEAN_INK: [u8; 3] = [15, 15, 15];
const OURS_INK: [u8; 3] = [210, 30, 30];

fn tile(table: &[f64], refs: &[&[f64]], ours: Option<&[f64]>, caption: String) -> Tile {
    let s = SS as f64;
    let mut cv = Canvas::new(TILE * SS, TILE * SS);
    let mid = TILE as f64 * 0.5;
    let at = |p: P2| [(mid + p[0] * UNIT) * s, (mid - p[1] * UNIT) * s];
    let ring = |rho: &[f64]| -> Vec<[f64; 2]> {
        (0..=ANGLES)
            .map(|j| {
                let t = angle(j % ANGLES);
                at([rho[j % ANGLES] * t.sin(), rho[j % ANGLES] * t.cos()])
            })
            .collect()
    };
    cv.line(&ring(&[1.0; ANGLES]), 1.0 * s, GUIDE, None);
    cv.line(&[at([-1.0, -1.0]), at([1.0, -1.0]), at([1.0, 1.0]), at([-1.0, 1.0]), at([-1.0, -1.0])], 1.0 * s, GUIDE, Some(6.0 * s));
    cv.line(&[at([0.0, 1.0]), at([0.0, 1.25])], 1.0 * s, GUIDE, None);
    for r in refs {
        cv.line(&ring(r), 1.0 * s, REF_GREY, None);
    }
    cv.line(&ring(table), 1.6 * s, MEAN_INK, None);
    if let Some(o) = ours {
        cv.line(&ring(o), 1.6 * s, OURS_INK, None);
    }
    let (rgba, w, h) = cv.down();
    Tile { rgba, w, h, caption }
}

/// `trace-dense.png`'s rows: every eighth station and the last, the table in black, the bodies it
/// was made from (or, for a woman, every reference at its plain fractions) in grey, ours in red at
/// our station whose mapped fraction is nearest the table's.
pub fn sheet(ask: &PageAsk, ref_cuts: &[&Dense], ref_labels: &[String]) -> Result<Vec<Row>, String> {
    let (map, _) = ours_map(&ask.ours.anchors, ask.table)?;
    let ours_f: Vec<f64> = ask.ours.cuts.iter().map(|c| map.at(c.g)).collect();
    let picks: Vec<usize> = (0..STATIONS).step_by(8).chain([STATIONS - 1]).collect();
    let tiles = picks
        .iter()
        .map(|&i| {
            let f = station_f(i);
            let st = &ask.table.stations[i];
            let refs: Vec<&[f64]> = ref_cuts.iter().map(|d| d.cuts[i].rho.as_slice()).collect();
            let j = ours_f.iter().enumerate().fold((0, f64::MAX), |b, (j, v)| if (v - f).abs() < b.1 { (j, (v - f).abs()) } else { b }).0;
            let o = &ask.ours.cuts[j];
            tile(&st.rho, &refs, Some(&o.rho), format!("F {f:.3}: BETA {:.3} OURS {:.3} (OURS AT {:.3})", st.beta, o.beta, o.g))
        })
        .collect();
    Ok(vec![Row {
        header: format!(
            "THE DENSE TABLE ({}): NORMALISED LOOPS, FRONT UP, THE BODY'S LEFT TO THE RIGHT; GREY {}, BLACK THE TABLE, RED {} THROUGH THE LANDMARK MAP",
            ask.how.to_uppercase(),
            ref_labels.join(", ").to_uppercase(),
            ask.ours_label.to_uppercase()
        ),
        tiles,
    }])
}

#[cfg(test)]
mod tests {
    use super::super::tests::{body, breadth};
    use super::super::{anchors, trace};
    use super::*;

    fn axis() -> sectio::BodyAxis {
        sectio::BodyAxis { ankles: [0.08, 0.0], head: [0.93, 0.0], lean_deg: 0.0 }
    }

    /// No station is cut above the next one.
    fn in_order(d: &Dense) -> bool {
        d.cuts.windows(2).all(|w| w[0].y <= w[1].y)
    }

    fn of_station(s: &Station, name: &str) -> f64 {
        match name {
            "b" => s.b,
            "d" => s.d,
            _ => s.beta,
        }
    }

    /// A trunk of half-breadth `breadth(y)` (least at 0.62), its back `0.10 + back(y)` behind the
    /// axis and its front `0.10 + front(y)` before it.
    fn seated(back: &dyn Fn(f64) -> f64, front: &dyn Fn(f64) -> f64) -> Figure {
        body(&|y, t| [breadth(y) * t.sin(), if t.cos() >= 0.0 { (0.10 + front(y)) * t.cos() } else { (0.10 + back(y)) * t.cos() }])
    }

    /// A cap of height `h` at `y0`, `w` wide each side.
    fn cap(y: f64, y0: f64, h: f64, w: f64) -> f64 {
        (h * (1.0 - ((y - y0) / w) * ((y - y0) / w))).max(0.0)
    }

    #[test]
    fn the_seat_is_where_the_back_stands_furthest_behind_the_axis_and_a_cylinder_has_none() {
        // The back furthest at 0.52; the front deeper still at 0.58 (the greatest depth is not the seat).
        let fig = seated(&|y| cap(y, 0.52, 0.02, 0.04), &|y| cap(y, 0.58, 0.05, 0.04));
        let a = anchors(&fig, 1.0, &axis()).unwrap();
        assert!((a.seat.unwrap() - 0.52).abs() < 0.001, "the seat within 1 mm: {a:?}");
        assert!((a.seat_back - 0.12).abs() < 1e-3, "{a:?}");
        // A level run: the back 0.02 out from 0.50 to 0.56, its middle 0.53.
        let run = seated(&|y| if (0.50..=0.56).contains(&y) { 0.02 } else { (0.02 - (0.50 - y).max(y - 0.56)).max(0.0) }, &|_| 0.0);
        let a = anchors(&run, 1.0, &axis()).unwrap();
        assert!((a.seat.unwrap() - 0.53).abs() < 0.001, "the middle of the run: {a:?}");
        // A cylinder: every level as far back; flagged, not guessed.
        let a = anchors(&seated(&|_| 0.0, &|_| 0.0), 1.0, &axis()).unwrap();
        assert!(a.seat.is_none() && a.seat_share().is_none(), "{a:?}");
    }

    #[test]
    fn a_dense_cut_holds_its_box_beta_and_its_end_stations() {
        // The loop's middle 0.02 before the axis, depth 0.10 each way: beta = 0.08 / 0.20.
        let fig = body(&|y, t| [breadth(y) * t.sin(), 0.02 + 0.10 * t.cos()]);
        let a = anchors(&fig, 1.0, &axis()).unwrap();
        let d = dense(&fig, 1.0, &axis(), a, &|f| f).unwrap();
        assert_eq!(d.cuts.len(), STATIONS);
        for (i, c) in d.cuts.iter().enumerate() {
            assert!((c.f - station_f(i)).abs() < 1e-15 && c.g == c.f);
            assert!((c.beta - 0.4).abs() < 1e-4, "{i}: beta {}", c.beta);
            assert!((c.back + 0.08).abs() < 1e-4 && (c.front - 0.12).abs() < 1e-4 && (c.d - 0.10).abs() < 1e-4, "{i}: {c:?}");
            assert!((c.b - breadth(c.y)).abs() < 1e-3, "{i}");
            assert!(c.rho.iter().all(|r| (r - 1.0).abs() < 2e-3) && c.rho.len() == ANGLES && c.many == 0, "{i}: an ellipse");
            assert!(c.inward < 0.001, "{i}: {}", c.inward);
            if (1..STATIONS - 1).contains(&i) {
                assert!((c.y - (a.crotch + c.f * (a.armpit - a.crotch))).abs() < 1e-12 && c.inward == 0.0);
            }
        }
        assert!(d.flagged().is_empty() && in_order(&d));
        // A trunk narrowed where the legs meet: 0.75 of its breadth at 0.46, full from the next ring
        // at 0.465 (the cut is linear between the rings). The crotch's station is stepped up until
        // its loop is 0.8 of the breadth 0.005 further in: about 1 mm, inside the cap of half a
        // station's spacing (0.29 / 95 / 2, about 1.5 mm here).
        let narrowed = body(&|y, t| [breadth(y) * (0.75 + 0.25 * ((y - 0.46) / 0.005).clamp(0.0, 1.0)) * t.sin(), 0.10 * t.cos()]);
        let a = anchors(&narrowed, 1.0, &axis()).unwrap();
        let d = dense(&narrowed, 1.0, &axis(), a, &|f| f).unwrap();
        let cap = 0.5 * (a.armpit - a.crotch) / (STATIONS - 1) as f64;
        let first = &d.cuts[0];
        assert!(first.inward > 0.0005 && first.inward < cap && !first.flagged && (first.inward - (first.y - a.crotch)).abs() < 1e-12, "{} {} cap {cap}", first.y, first.inward);
        assert!(first.b >= 0.8 * breadth(a.crotch + 0.005) - 1e-4 && first.many == 0, "{first:?}");
        assert!(d.flagged().is_empty() && in_order(&d));
        // A sliver where the legs meet: no breadth at 0.46, full from 0.465. A clean loop is 4 mm
        // up, past the cap: the crotch's station takes station 1's numbers and is flagged, and is
        // never cut above station 1.
        let sliver = body(&|y, t| [breadth(y) * ((y - 0.46) / 0.005).clamp(0.0, 1.0) * t.sin(), 0.10 * ((y - 0.46) / 0.005).clamp(0.0, 1.0) * t.cos()]);
        let a = anchors(&sliver, 1.0, &axis()).unwrap();
        let d = dense(&sliver, 1.0, &axis(), a, &|f| f).unwrap();
        let (first, second) = (&d.cuts[0], &d.cuts[1]);
        assert!(first.flagged && d.flagged() == vec![0], "{:?}", d.flagged());
        assert_eq!((first.y, first.b, first.d, first.beta, &first.rho), (second.y, second.b, second.d, second.beta, &second.rho), "station 1's numbers");
        assert!((first.f, first.g) == (0.0, 0.0) && (first.inward - (second.y - a.crotch)).abs() < 1e-12);
        assert!(in_order(&d));
        let t = own_table(&Dense { anchors: Anchors { seat: Some(0.52), ..a }, ..d.clone() }).unwrap();
        assert_eq!(t.flagged, vec![0]);
        assert!(flagged_said(&t).starts_with("flagged stations: 1 (0)"), "{}", flagged_said(&t));
        // The box's corner at 45 degrees: sample 18 of 144.
        let sq = vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let (r, _, _) = rays_of(&sq, ANGLES);
        assert!((r[18] - std::f64::consts::SQRT_2).abs() < 1e-9 && (r[17] - std::f64::consts::SQRT_2).abs() > 1e-3);
    }

    /// Ruling 6w seeds (W1):
    /// 1. A run of unclean (many-valued) stations touching an end (`0..=2`) copies the first clean
    ///    station inward (`3`) into all of them, each flagged.
    /// 2. An inner many-valued station (clean on both sides) is refused with an error naming it.
    #[test]
    fn ruling_6w_end_run_copies_first_clean_and_inner_unclean_is_refused() {
        assert_eq!(MAX_MANY, 2);
        // Helper: loop with a symmetric back fold that makes > 2 rays cross it more than once.
        let folded = |y: f64, t: f64, fold: bool| -> [f64; 2] {
            let mut x = breadth(y) * t.sin();
            let mut z = 0.10 * t.cos();
            if fold {
                // Fold a wide hook in the back half so >= 10 rays cross the loop 3 times.
                let a = (t - std::f64::consts::PI).abs();
                if a < 0.55 {
                    let s = (1.0 - a / 0.55).clamp(0.0, 1.0);
                    x += if t < std::f64::consts::PI { 0.08 * s } else { -0.08 * s };
                    z += 0.06 * s;
                }
            }
            [x, z]
        };
        // Case 1: stations 0..=2 (crotch = 0.46, armpit = 0.75, step ~ 0.00305) are many-valued;
        // clean from y >= 0.468 (~station 3) upward.
        let end_run = body(&|y, t| folded(y, t, y < 0.468));
        let a = anchors(&end_run, 1.0, &axis()).unwrap();
        let d = dense(&end_run, 1.0, &axis(), a, &|f| f).unwrap();
        let flagged = d.flagged();
        assert!(flagged.len() >= 2 && flagged[0] == 0, "expected a multi-station flagged run from station 0, got {flagged:?}");
        let first_clean = flagged.len();
        assert!(!d.cuts[first_clean].flagged && d.cuts[first_clean].many <= MAX_MANY);
        for &i in &flagged {
            assert_eq!(d.cuts[i].rho, d.cuts[first_clean].rho, "station {i} must copy first clean station {first_clean}");
            assert_eq!(d.cuts[i].b, d.cuts[first_clean].b);
            assert!(d.cuts[i].flagged);
        }

        // Case 2: inner band around y = 0.58 (~station 40) is many-valued while ends are clean.
        let inner_bad = body(&|y, t| folded(y, t, (y - 0.58).abs() < 0.005));
        let a2 = anchors(&inner_bad, 1.0, &axis()).unwrap();
        let err = dense(&inner_bad, 1.0, &axis(), a2, &|f| f).unwrap_err();
        assert!(err.contains("not single-valued") && err.contains("station "), "expected inner unclean station refusal, got: {err}");
    }

    /// The checked values of the landmark map, the same table in the model's reader's tests:
    /// knots (x, y), then (v, the map at v). Worked by hand from the module's rule (`awk` in the
    /// builder's scratch, not this code).
    pub type Checked = (&'static [f64], &'static [f64], &'static [(f64, f64)], &'static [f64]);
    pub const CHECKED: [Checked; 4] = [
        (&[0.0, 0.09, 0.527, 1.0], &[0.0, 0.18, 0.6, 1.0], &[(0.045, 0.0986716), (0.3, 0.4102546), (0.8, 0.8375384)], &[2.1774215, 1.4066164, 0.9004534, 0.7856665]),
        (&[0.0, 0.2, 1.0], &[0.0, 0.2, 1.0], &[(0.1, 0.1), (0.5, 0.5), (0.9, 0.9)], &[1.0, 1.0, 1.0]),
        (&[0.0, 0.12, 0.5, 1.0], &[0.0, 0.18, 0.62, 1.0], &[(0.06, 0.0936803), (0.31, 0.4194914), (0.75, 0.8345304)], &[1.5821053, 1.336754, 0.9264091, 0.5339234]),
        (&[0.0, 0.05, 1.0], &[0.0, 0.25, 1.0], &[(0.02, 0.1171437), (0.3, 0.6152263), (0.7, 0.9359185)], &[5.2105263, 1.744186, 0.0]),
    ];

    #[test]
    fn the_landmark_map_passes_its_knots_is_monotone_smooth_and_gives_the_checked_values() {
        for (x, y, at, m) in CHECKED {
            let map = LandmarkMap::new(x, y).unwrap();
            for (k, (xk, yk)) in x.iter().zip(y).enumerate() {
                assert!((map.at(*xk) - yk).abs() < 1e-15, "{k}");
                assert!((map.m[k] - m[k]).abs() < 1e-6, "slope {k}: {} against {}", map.m[k], m[k]);
            }
            for (v, want) in at {
                assert!((map.at(*v) - want).abs() < 1e-6, "{v}: {} against {want}", map.at(*v));
            }
        }
        // Equal landmarks: the identity.
        let id = LandmarkMap::new(&[0.0, 0.17, 0.6, 1.0], &[0.0, 0.17, 0.6, 1.0]).unwrap();
        for q in 0..=100 {
            let v = q as f64 / 100.0;
            assert!((id.at(v) - v).abs() < 1e-14, "{v}");
        }
        // Over a sweep of landmark sets: in [0, 1], never turning back, one slope at each inner knot.
        let mut sets = 0;
        for sa in 0..=27 {
            for sb in 0..=15 {
                for wa in 0..=6 {
                    for wb in 0..=6 {
                        let (s0, s1) = (0.03 + 0.01 * sa as f64, 0.10 + 0.01 * sb as f64);
                        let (w0, w1) = (0.40 + 0.05 * wa as f64, 0.40 + 0.05 * wb as f64);
                        for map in [LandmarkMap::new(&[0.0, s0, w0, 1.0], &[0.0, s1, w1, 1.0]).unwrap(), LandmarkMap::new(&[0.0, s1, w1, 1.0], &[0.0, s0, w0, 1.0]).unwrap(), LandmarkMap::new(&[0.0, s0, 1.0], &[0.0, s1, 1.0]).unwrap()] {
                            let mut last = -1.0;
                            for q in 0..=400 {
                                let v = map.at(q as f64 / 400.0);
                                assert!((0.0..=1.0).contains(&v) && v >= last, "{s0} {s1} {w0} {w1} at {q}: {v} after {last}");
                                last = v;
                            }
                            for k in 1..map.x.len() - 1 {
                                assert!((map.slope_of_piece(k - 1, 1.0) - map.slope_of_piece(k, 0.0)).abs() < 1e-9, "knot {k}");
                            }
                            sets += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(sets, 3 * 28 * 16 * 49);
        assert!(LandmarkMap::new(&[0.0, 0.5, 0.4, 1.0], &[0.0, 0.2, 0.6, 1.0]).is_err());
    }

    #[test]
    fn the_tool_s_landmark_map_and_the_model_s_give_the_same_numbers() {
        use specula_model::homo::vestigium as reader;
        let sets: [(&[f64], &[f64]); 6] = [
            (CHECKED[0].0, CHECKED[0].1),
            (CHECKED[2].0, CHECKED[2].1),
            (CHECKED[3].0, CHECKED[3].1),
            (&[0.0, 0.0840, 0.5818, 1.0], &[0.0, 0.1775, 0.6, 1.0]),
            (&[0.0, 0.1135, 0.6327, 1.0], &[0.0, 0.1859, 0.6372, 1.0]),
            (&[0.0, 0.30, 0.45, 1.0], &[0.0, 0.10, 0.70, 1.0]),
        ];
        for (x, y) in sets {
            let (ours, theirs) = (LandmarkMap::new(x, y).unwrap(), reader::LandmarkMap::through(x, y).unwrap());
            assert_eq!(ours.m.as_slice(), theirs.slopes(), "{x:?}");
            for q in 0..50 {
                let v = -0.02 + 1.04 * q as f64 / 49.0;
                assert!((ours.at(v) - theirs.at(v)).abs() < 1e-15, "{x:?} at {v}: {} against {}", ours.at(v), theirs.at(v));
            }
        }
    }

    #[test]
    fn the_mean_loop_is_normalised_by_its_own_box_again() {
        // Two eggs, one broad behind and one broad in front: their mean is not boxed by itself.
        let egg = |front: f64, back: f64| -> Vec<f64> {
            let pts: Vec<P2> = (0..1440).map(|i| { let t = std::f64::consts::TAU * i as f64 / 1440.0; [0.12 * t.sin(), if t.cos() >= 0.0 { front } else { back } * t.cos() + 0.03 * t.sin() * t.sin()] }).collect();
            let c = |p: &P2| p[1];
            let (lo, hi) = (pts.iter().map(c).fold(f64::MAX, f64::min), pts.iter().map(c).fold(f64::MIN, f64::max));
            let (zc, d) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
            halves(&rays_of(&pts.iter().map(|p| [p[0] / 0.12, (p[1] - zc) / d]).collect::<Vec<_>>(), ANGLES).0).0
        };
        let (a, b) = (egg(0.15, 0.05), egg(0.05, 0.15));
        let m = mean_loop(&[&a, &b]);
        let pts = polygon(&m);
        let e = pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
        for (k, want) in e.iter().zip([-1.0, 1.0, -1.0, 1.0]) {
            assert!((k - want).abs() < 2e-3, "its own box: {e:?}");
        }
        // The plain mean was not: the test bites.
        let plain: Vec<f64> = a.iter().zip(&b).map(|(x, y)| (x + y) * 0.5).collect();
        let pb = polygon(&plain).iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
        let off = pb.iter().zip([-1.0, 1.0, -1.0, 1.0]).map(|(k, w)| (k - w).abs()).fold(0.0, f64::max);
        assert!(off > 0.003, "the plain mean is off its box by more than the test's 2e-3: {pb:?}");
        assert!(m.iter().enumerate().all(|(j, r)| (r - m[(ANGLES - j) % ANGLES]).abs() < 1e-12));
    }

    #[test]
    fn the_men_are_cut_at_plain_fractions_and_the_table_s_seat_is_found_on_the_mean() {
        let men_of = |figs: &[Figure]| {
            let ax = axis();
            let bodies: Vec<Body> = figs.iter().map(|f| Body { fig: f, stature: 1.0, axis: &ax, anchors: anchors(f, 1.0, &ax).unwrap() }).collect();
            men(&bodies).unwrap()
        };
        // Three men whose seats differ, one seat three times the others' height.
        let (ys, hs) = ([0.50, 0.52, 0.55], [0.03, 0.01, 0.01]);
        let figs = [0, 1, 2].map(|k| seated(&move |y| cap(y, ys[k], hs[k], 0.03), &|_| 0.0));
        let m = men_of(&figs);
        // The table is the men at plain fractions: each cut at his own f, b, d and beta plain means.
        for d in &m.plain {
            assert!(d.cuts.iter().all(|c| c.g == c.f), "plain fractions");
        }
        for i in 0..STATIONS {
            for (name, of) in [("b", (|c: &Cut| c.b) as fn(&Cut) -> f64), ("d", |c| c.d), ("beta", |c| c.beta)] {
                let mean = m.plain.iter().map(|d| of(&d.cuts[i])).sum::<f64>() / 3.0;
                assert!((of_station(&m.table.stations[i], name) - mean).abs() < 1e-12, "{name} at {i}: the mean at plain fractions");
            }
        }
        // The men's own seats and their mean, as the rule finds them.
        let a = m.plain[0].anchors;
        for (k, s) in m.seats.iter().enumerate() {
            assert!((s - a.share(ys[k])).abs() < 0.004, "{k}: {s}");
        }
        assert!((m.seat_mean - m.seats.iter().sum::<f64>() / 3.0).abs() < 1e-15);
        // The table's seat is the rule's on the mean's own back line (2 d beta), worked here on a
        // fine grid of the three men's continuous lines: near the tall seat, not at the seats' mean.
        let mean_back = |y: f64| {
            let (mut d, mut beta) = (0.0, 0.0);
            for k in 0..3 {
                let back = 0.10 + cap(y, ys[k], hs[k], 0.03);
                d += (0.10 + back) / 2.0 / 3.0;
                beta += back / (0.10 + back) / 3.0;
            }
            2.0 * d * beta
        };
        let grid: Vec<(f64, f64)> = (1..2000).map(|q| a.crotch + (a.waist - a.crotch) * q as f64 / 2000.0).map(|y| (y, mean_back(y))).collect();
        let most = grid.iter().map(|g| g.1).fold(f64::MIN, f64::max);
        let tied: Vec<f64> = grid.iter().filter(|g| most - g.1 <= 0.001).map(|g| g.0).collect();
        let want = a.share((tied[0] + tied[tied.len() - 1]) * 0.5);
        let station = 1.0 / (STATIONS - 1) as f64;
        assert!((m.table.seat_f - want).abs() < 1.5 * station, "the table's seat {} against the rule's {want}", m.table.seat_f);
        assert!((m.table.seat_f - m.seat_mean).abs() > 2.0 * station, "not the men's mean seat: {} {}", m.table.seat_f, m.seat_mean);
        assert!(seats_said(&m).contains(&format!("the table's seat {:.4}", m.table.seat_f)) && seats_said(&m).contains(&format!("(their mean {:.4})", m.seat_mean)));
        // The comparison: aligned through crotch, seat and armpit, three like seats' backs line up.
        let figs = [0.50, 0.52, 0.55].map(|y0| seated(&move |y| cap(y, y0, 0.02, 0.03), &|_| 0.0));
        let m = men_of(&figs);
        let back = |s: &[Spread]| s.iter().find(|x| x.name == "back").unwrap().mean;
        assert!(back(&m.spread_mapped) < 0.5 * back(&m.spread_plain), "{:?} {:?}", m.spread_mapped, m.spread_plain);
        // Their waists differ and their seats do not: the comparison's map is the identity (it does
        // not go through the waist).
        let w = [
            body(&|y, t| [(0.15 + 0.4 * (y - 0.58) * (y - 0.58)) * t.sin(), if t.cos() >= 0.0 { 0.10 } else { 0.10 + cap(y, 0.52, 0.02, 0.03) } * t.cos()]),
            body(&|y, t| [(0.15 + 0.4 * (y - 0.62) * (y - 0.62)) * t.sin(), if t.cos() >= 0.0 { 0.10 } else { 0.10 + cap(y, 0.52, 0.02, 0.03) } * t.cos()]),
            body(&|y, t| [(0.15 + 0.4 * (y - 0.66) * (y - 0.66)) * t.sin(), if t.cos() >= 0.0 { 0.10 } else { 0.10 + cap(y, 0.52, 0.02, 0.03) } * t.cos()]),
        ];
        let m = men_of(&w);
        let waists: Vec<f64> = m.mapped.iter().map(|d| d.anchors.waist_share()).collect();
        assert!(waists[2] - waists[0] > 0.2, "{waists:?}");
        for d in &m.mapped {
            assert!(d.cuts.iter().all(|c| (c.g - c.f).abs() < 1e-12), "the waist does not pin the men");
        }
        // The table's waist is found on its own breadth, in the middle of the three.
        assert!((m.table.waist_f - waists[1]).abs() < 0.03 && !m.table.waist_edge, "{} {waists:?}", m.table.waist_f);
    }

    #[test]
    fn the_table_s_waist_is_the_middle_of_its_least_run_and_the_reading_holds_the_stations() {
        let mut b: Vec<f64> = (0..STATIONS).map(|i| 0.1 + 0.05 * (station_f(i) - 0.5).abs()).collect();
        // Flat over 0.40 to 0.52 (within 1 mm of breadth on a 1.75 m body).
        for (i, v) in b.iter_mut().enumerate() {
            if (0.40..=0.52).contains(&station_f(i)) {
                *v = 0.1;
            }
        }
        let (w, edge) = waist_on(&b, 1.75);
        assert!(!edge && (w - 0.46).abs() < 0.006, "{w}");
        let (_, edge) = waist_on(&(0..STATIONS).map(|i| 0.2 - 0.05 * station_f(i)).collect::<Vec<_>>(), 1.75);
        assert!(edge, "narrowing all the way up: no waist by the rule");
        let t = Table { seat_f: 0.18, waist_f: 0.6, waist_edge: false, stations: b.iter().enumerate().map(|(i, v)| Station { b: *v, d: 0.07, beta: 0.4 + 0.001 * i as f64, rho: (0..ANGLES).map(|j| 1.0 + 0.001 * j as f64).collect() }).collect(), flagged: Vec::new() };
        for i in [0, 17, 95] {
            let r = read(&t, station_f(i));
            assert_eq!((r.b, r.beta, r.rho[7]), (t.stations[i].b, t.stations[i].beta, t.stations[i].rho[7]));
        }
        assert_eq!(read(&t, -0.5).beta, t.stations[0].beta);
        assert_eq!(read(&t, 1.5).beta, t.stations[95].beta);
        // The seat on a table: its back (2 d beta) furthest at station 21, and 19 and 20 within 1 mm
        // of it (18 and 22 are 4 mm short): the middle of the three, 20.
        let mut st = t.stations.clone();
        for (i, s) in st.iter_mut().enumerate() {
            s.beta = 0.5;
            s.d = match i {
                19 => 0.0997,
                20 => 0.0995,
                21 => 0.0999,
                _ => 0.10 - 0.002 * (i as f64 - 20.0).abs(),
            };
        }
        assert_eq!(seat_on(&st, 0.6, 1.0), Some(station_f(20)));
        // A back furthest at the crotch's end of the scan: no seat by the rule.
        for (i, s) in st.iter_mut().enumerate() {
            s.d = 0.10 - 0.002 * i as f64 / 95.0;
        }
        assert_eq!(seat_on(&st, 0.6, 1.0), None);
    }

    #[test]
    fn the_second_armpit_is_found_by_the_loops_where_an_arm_before_the_trunk_shares_its_x() {
        use super::super::tests::{body_arms, tube};
        // Arms 0.15 before the trunk, slanting out as they go down: their loops are apart from the
        // trunk's up to their tops at 0.75, their spans of x only below about 0.71.
        let mut fig = body_arms(&[], &|y, t| [breadth(y) * t.sin(), 0.10 * t.cos()]);
        for side in [-1.0, 1.0] {
            tube(&mut fig, 0.40, 0.75, 36, 24, &|y, t| [side * (0.17 + 0.5 * (0.75 - y)) + 0.04 * t.sin(), 0.15 + 0.04 * t.cos()]);
        }
        let a = anchors(&fig, 1.0, &axis()).unwrap();
        let second = a.armpit_loops.unwrap();
        assert!((second - 0.75).abs() < 0.002, "by the loops: {a:?}");
        assert!(a.armpit < 0.73 && second - a.armpit > 0.02, "by spans of x lower: {a:?}");
        // Arms held apart in x (the trace's own test body): the two agree.
        let b = anchors(&body(&|y, t| [breadth(y) * t.sin(), 0.10 * t.cos()]), 1.0, &axis()).unwrap();
        assert!((b.armpit_loops.unwrap() - b.armpit).abs() < 0.002, "{b:?}");
        let said = super::super::armpit_loops_said(&a, 1.0);
        assert!(said.contains("second armpit by the loops") && said.contains("mm from the armpit by spans of x"), "{said}");
    }

    #[test]
    fn the_trace_still_runs_with_the_seat_in_its_anchors() {
        let fig = seated(&|y| cap(y, 0.52, 0.02, 0.04), &|_| 0.0);
        let t = trace(&fig, 1.0, &axis(), None).unwrap();
        let line = super::super::anchors_line("m", &t);
        assert!(line.contains("seat 0.52") && line.contains("of crotch to armpit"), "{line}");
    }
}
