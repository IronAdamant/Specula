//! The turning map (FORM_MEND 1, "The turning map"): a crease, a ledge and a ridge as numbers.
//!
//! A view is drawn as the pictures are (orthographic, the nearest surface, the normal the clay is
//! shaded with) into a buffer of places and normals whose pixel is half the scale `L`, a length
//! in fractions of the figure's own stature. At each pixel and in each of the picture's two
//! directions the turning is the angle between the normals of the two pixels half an `L` to either
//! side: degrees turned in `L`. It is *along* when the pair lies one above the other (a level
//! crease or ledge) and *across* when side by side (a vertical ridge or groove); a *ridge* where
//! the normals fan out, `(n2 - n1) . (p2 - p1) > 0`, a *groove* where they close. A pair more than
//! [`OVERHANG`] `L` apart in space is the edge of something in front of something else: not a
//! turning, and counted apart.

use super::involucrum::{self, Cell};
use super::littera;
use super::pictura::{self, Camera, Clay, Tile};
use super::sectio::Span;

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The views the map is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Front,
    /// From the figure's left (+x).
    Side,
    Back,
}

impl View {
    pub const ALL: [View; 3] = [View::Front, View::Side, View::Back];

    pub fn name(self) -> &'static str {
        match self {
            View::Front => "front",
            View::Side => "side",
            View::Back => "back",
        }
    }

    /// From the figure toward the camera.
    pub fn toward(self) -> V {
        match self {
            View::Front => [0.0, 0.0, 1.0],
            View::Side => [1.0, 0.0, 0.0],
            View::Back => [0.0, 0.0, -1.0],
        }
    }

    /// Whether `u` runs from the midline outward (front, back) or from the back edge to the
    /// front edge (the side).
    fn u_from_midline(self) -> bool {
        self != View::Side
    }
}

/// The four kinds of turning, in the order the files give them. Kind `k` is *along* when `k` is
/// even and a *ridge* when `k >= 2`.
pub const KINDS: [&str; 4] = ["groove_along", "groove_across", "ridge_along", "ridge_across"];

fn is_along(k: usize) -> bool {
    k.is_multiple_of(2)
}
fn is_ridge(k: usize) -> bool {
    k >= 2
}

/// `L` unless told, fractions of stature: 0.004 (7 mm on a 1.75 m man).
pub const SCALE_WHOLE: f64 = 0.004;
/// `L` unless told when the range cut spans less than [`CLOSE_SPAN`] (the head): 0.002.
pub const SCALE_CLOSE: f64 = 0.002;
pub const CLOSE_SPAN: f64 = 0.25;
/// The limits of `--turn-scale`: from a thousandth of stature (1.75 mm) to a fiftieth (35 mm).
pub const SCALE_MIN: f64 = 0.001;
pub const SCALE_MAX: f64 = 0.02;

/// The scale `L` when none is told (the text's).
pub fn default_scale(span: Span) -> f64 {
    if span.to - span.from < CLOSE_SPAN { SCALE_CLOSE } else { SCALE_WHOLE }
}

/// A pair of pixels farther apart in space than this many `L` is an overhang.
pub const OVERHANG: f64 = 2.5;

/// The share of a row's pixels at or under a row's value: its 99th percentile.
pub const PERCENTILE: f64 = 0.99;

/// The most pixels one view's buffer may have: past it the scale is refused for that figure.
pub const MAX_PIXELS: usize = 4_000_000;

/// What a pair of pixels says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// The angle between the two normals, degrees, and whether they fan out.
    Turned { deg: f64, ridge: bool },
    /// The two lie more than [`OVERHANG`] `L` apart in space.
    Overhang,
}

/// A pixel whose shading normal faces more than this many degrees from the eye is left to another
/// view (the lead's ruling 1 of 2026-12-17): seen that obliquely, a pair one `L` apart on the
/// picture spans far more of the surface, and the rim of every round form would read as a crease.
pub const FACING_DEG: f64 = 60.0;

/// Whether a surface whose unit normal is `n` faces the eye of `view` within [`FACING_DEG`].
pub fn faces(n: V, view: View) -> bool {
    dot(n, view.toward()) >= FACING_DEG.to_radians().cos() - 1e-12
}

/// The turning between two points of a surface, each `(place, unit normal)`, `l` metres apart on
/// the picture: the angle between their normals over their distance in space, scaled to `l`
/// (degrees turned in a length `l` of the surface; the lead's ruling 1 of 2026-12-17). A pair
/// seen obliquely lies farther apart in space than on the picture, and is not read as turning
/// faster for it.
pub fn turning(a: (V, V), b: (V, V), l: f64) -> Turn {
    let d = sub(b.0, a.0);
    let dist = dot(d, d).sqrt();
    if dist > OVERHANG * l {
        return Turn::Overhang;
    }
    let (n1, n2) = (a.1, b.1);
    let c = cross(n1, n2);
    let angle = dot(c, c).sqrt().atan2(dot(n1, n2)).to_degrees();
    // On the picture the pair is `l` apart, so in space it is never nearer (but for rounding).
    let deg = angle * l / dist.max(l);
    Turn::Turned { deg, ridge: dot(sub(n2, n1), d) > 0.0 }
}

/// One pixel of a map: where it is and what its two pairs say (`None` where a pixel of the pair
/// shows nothing: the figure's outline).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Px {
    /// The place on the figure, metres, in its own frame.
    pub at: V,
    /// Height, a fraction of stature (the middle of the pixel's row).
    pub h: f64,
    /// Across the row's outline in this view: 0 at the midline (front, back) or the back edge
    /// (side), 1 at the outer or the front edge.
    pub u: f64,
    pub along: Option<Turn>,
    pub across: Option<Turn>,
    /// Whether its surface faces the eye within [`FACING_DEG`]: a pixel that does not is drawn
    /// and makes the outline, but its turning is left to another view.
    pub seen: bool,
}

impl Px {
    /// The turning of kind `k` here, degrees: the pair's angle where it is of that kind, 0 where
    /// it is of the other kind of its direction, `None` where the pair is an overhang or not whole,
    /// or the pixel is not [`Px::seen`].
    pub fn value(&self, k: usize) -> Option<f64> {
        if !self.seen {
            return None;
        }
        match if is_along(k) { self.along } else { self.across } {
            Some(Turn::Turned { deg, ridge }) => Some(if ridge == is_ridge(k) { deg } else { 0.0 }),
            _ => None,
        }
    }
}

/// One view of one figure, measured.
#[derive(Clone, Debug)]
pub struct Map {
    pub view: View,
    /// Columns and rows (the range's rows only).
    pub w: usize,
    pub rows: usize,
    /// The lowest row's lower edge and a pixel's height, fractions of stature (`step` is `L / 2`).
    pub from: f64,
    pub step: f64,
    /// `L`, fraction of stature, and the stature, metres.
    pub l: f64,
    pub stature: f64,
    /// Row by row from the lowest, column by column from the picture's left.
    pub px: Vec<Option<Px>>,
    /// Whether the figure's front is at the picture's left (the side view's `u` runs from it).
    pub front_left: bool,
}

impl Map {
    /// The height of row `j`, fraction of stature.
    pub fn h(&self, j: usize) -> f64 {
        self.from + (j as f64 + 0.5) * self.step
    }
    pub fn get(&self, j: usize, c: usize) -> Option<&Px> {
        self.px[j * self.w + c].as_ref()
    }
    /// A pixel's side, metres.
    pub fn pixel_m(&self) -> f64 {
        self.step * self.stature
    }
}

/// How many rows a range has at the scale `l`: whole pixels of `l / 2` inside it.
pub fn rows_of(span: Span, l: f64) -> usize {
    (((span.to - span.from) / (l * 0.5)) + 1e-6).floor().max(1.0) as usize
}

/// The map of one figure in one view: `clay` drawn from `view`, its rows the range `span` at the
/// scale `l` (fractions of `stature`, metres).
pub fn map(clay: &Clay, view: View, stature: f64, span: Span, l: f64) -> Result<Map, String> {
    let step = l * 0.5;
    let pm = step * stature;
    let rows = rows_of(span, l);
    // The rows of the range, and one more below and above, so that its first and last rows have
    // both pixels of their along pairs.
    let tall = rows + 2;
    let (y0, y1) = ((span.from - 2.0 * step) * stature, (span.to + 2.0 * step) * stature);
    let cam_of = |w: usize, cx: V| {
        let centre = [cx[0], span.from * stature + (tall as f64 * 0.5 - 1.0) * pm, cx[2]];
        Camera::looking(view.toward(), centre, 1.0 / pm, w, tall)
    };
    let probe = cam_of(1, [0.0; 3]);
    let across: Vec<f64> = clay.positions().iter().filter(|p| (y0..=y1).contains(&p[1])).map(|&p| dot(p, probe.right)).collect();
    let (lo, hi) = across.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
    // Front and back are centred on the midline (x = 0); the side on the figure's own extent.
    let (centre_x, half) = if !lo.is_finite() {
        ([0.0; 3], 0.0)
    } else if view.u_from_midline() {
        ([0.0; 3], lo.abs().max(hi.abs()))
    } else {
        let mid = 0.5 * (lo + hi);
        ([probe.right[0] * mid, 0.0, probe.right[2] * mid], 0.5 * (hi - lo))
    };
    let w = 2 * ((half / pm).ceil() as usize + 2);
    if w * tall > MAX_PIXELS {
        return Err(format!(
            "the turning map's {} view at --turn-scale {l} would be {w} by {tall} pixels, past the ceiling of {MAX_PIXELS}: give a larger --turn-scale or a shorter --from/--to",
            view.name()
        ));
    }
    let cam = cam_of(w, centre_x);
    let s = pictura::surface(clay, &cam);
    let at = |j: isize, c: isize| -> Option<(V, V)> {
        if c < 0 || c >= w as isize {
            return None;
        }
        // Row j of the range (from the lowest) is the picture's row tall - 2 - j.
        s.at[(tall as isize - 2 - j) as usize * w + c as usize]
    };
    let l_m = l * stature;
    let front_left = cam.right[2] < 0.0;
    let mut px = vec![None; rows * w];
    for j in 0..rows {
        let ji = j as isize;
        for c in 0..w {
            let ci = c as isize;
            let Some((place, normal)) = at(ji, ci) else { continue };
            let pair = |a: Option<(V, V)>, b: Option<(V, V)>| Some(turning(a?, b?, l_m));
            px[j * w + c] = Some(Px {
                at: place,
                h: span.from + (j as f64 + 0.5) * step,
                u: 0.0,
                along: pair(at(ji - 1, ci), at(ji + 1, ci)),
                across: pair(at(ji, ci - 1), at(ji, ci + 1)),
                seen: faces(normal, view),
            });
        }
    }
    let mut m = Map { view, w, rows, from: span.from, step, l, stature, px, front_left };
    set_u(&mut m);
    Ok(m)
}

/// Each pixel's `u`, across the outline its row has on this map: from the midline (front, back)
/// or from the back edge (side), 1 at the outer or the front edge.
pub fn set_u(m: &mut Map) {
    let (w, mid) = (m.w, m.w as f64 * 0.5);
    for j in 0..m.rows {
        let filled: Vec<usize> = (0..w).filter(|&c| m.px[j * w + c].is_some()).collect();
        let (Some(&left), Some(&right)) = (filled.first(), filled.last()) else { continue };
        let (le, re) = (left as f64 + 0.5, right as f64 + 0.5);
        for &c in &filled {
            let sx = c as f64 + 0.5;
            let ratio = |a: f64, b: f64| if b > 0.0 { (a / b).clamp(0.0, 1.0) } else { 0.0 };
            let u = if m.view.u_from_midline() {
                if sx < mid { ratio(mid - sx, mid - le) } else { ratio(sx - mid, re - mid) }
            } else if m.front_left {
                ratio(re - sx, re - le)
            } else {
                ratio(sx - le, re - le)
            };
            if let Some(p) = m.px[j * w + c].as_mut() {
                p.u = u;
            }
        }
    }
}

/// The map split into the body's pixels and the arms' (the lead's ruling 5): `body[j]` is row
/// `j`'s spans of `x` (metres) that are the body (the trunk's run of the cut at that height, or
/// with none the two legs': what the board's sections call them, [`super::sectio::Level`]); a
/// pixel whose place lies in none of them, by more than `tol` metres, is an arm's or a hand's. A
/// row with no span is the body's. Each part's `u` is taken across its own outline.
pub fn split(m: &Map, body: &[Vec<[f64; 2]>], tol: f64) -> (Map, Map) {
    let (mut b, mut a) = (m.clone(), m.clone());
    for (i, p) in m.px.iter().enumerate() {
        let Some(p) = p else { continue };
        let spans = body.get(i / m.w).map_or(&[][..], Vec::as_slice);
        let in_body = spans.is_empty() || spans.iter().any(|s| p.at[0] >= s[0] - tol && p.at[0] <= s[1] + tol);
        if in_body {
            a.px[i] = None;
        } else {
            b.px[i] = None;
        }
    }
    set_u(&mut b);
    set_u(&mut a);
    (b, a)
}

/// The nearest-rank `q` quantile of `v` (sorted in place), `None` when it is empty.
pub fn percentile(v: &mut [f64], q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let rank = (q * v.len() as f64).ceil() as usize;
    Some(v[rank.clamp(1, v.len()) - 1])
}

/// Each row's value of each kind: the [`PERCENTILE`] of that turning over the row's pixels that
/// have a whole pair in its direction (0 where the pair is of the other kind); `None` where none.
pub fn row_values(m: &Map) -> Vec<[Option<f64>; 4]> {
    (0..m.rows)
        .map(|j| {
            std::array::from_fn(|k| {
                let mut v: Vec<f64> = (0..m.w).filter_map(|c| m.get(j, c).and_then(|p| p.value(k))).collect();
                percentile(&mut v, PERCENTILE)
            })
        })
        .collect()
}

/// How many pairs of each row's [`Px::seen`] pixels are overhangs (along and across together).
pub fn overhangs(m: &Map) -> Vec<usize> {
    (0..m.rows)
        .map(|j| {
            (0..m.w)
                .filter_map(|c| m.get(j, c))
                .filter(|p| p.seen)
                .map(|p| usize::from(p.along == Some(Turn::Overhang)) + usize::from(p.across == Some(Turn::Overhang)))
                .sum()
        })
        .collect()
}

/// How many of the map's pixels face the eye by more than [`FACING_DEG`] and are left out.
pub fn left_out(m: &Map) -> usize {
    m.px.iter().flatten().filter(|p| !p.seen).count()
}

/// How near a reference's place must be to ours to count as the same place: in height (fraction
/// of stature) and in `u`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slack {
    pub h: f64,
    pub u: f64,
}

impl Slack {
    /// The text's: 0.005 of stature in height, 0.10 in `u`.
    pub const DEFAULT: Slack = Slack { h: 0.005, u: 0.10 };
    pub const H_MIN: f64 = 0.0005;
    pub const H_MAX: f64 = 0.05;
    pub const U_MIN: f64 = 0.01;
    pub const U_MAX: f64 = 0.5;
}

/// The references' pixels of one kind, filed by place so that the greatest near a place is found
/// without a walk of them all.
pub struct Near {
    slack: Slack,
    nh: usize,
    nu: usize,
    cells: Vec<Vec<[f64; 3]>>,
}

impl Near {
    /// Every pixel of kind `k` with a value in `maps` (one view of each reference).
    pub fn new(maps: &[&Map], k: usize, slack: Slack) -> Near {
        let nh = (1.0 / slack.h).ceil() as usize + 1;
        let nu = (1.0 / slack.u).ceil() as usize + 1;
        let mut cells = vec![Vec::new(); nh * nu];
        for m in maps {
            for p in m.px.iter().flatten() {
                if let Some(v) = p.value(k) {
                    let (ih, iu) = Near::cell(slack, nh, nu, p.h, p.u);
                    cells[ih * nu + iu].push([p.h, p.u, v]);
                }
            }
        }
        Near { slack, nh, nu, cells }
    }

    fn cell(slack: Slack, nh: usize, nu: usize, h: f64, u: f64) -> (usize, usize) {
        (((h / slack.h).floor().max(0.0) as usize).min(nh - 1), ((u / slack.u).floor().max(0.0) as usize).min(nu - 1))
    }

    /// The greatest value within the slack of `(h, u)`, `None` where no reference has one.
    pub fn greatest(&self, h: f64, u: f64) -> Option<f64> {
        let (ih, iu) = Near::cell(self.slack, self.nh, self.nu, h, u);
        let mut best: Option<f64> = None;
        for a in ih.saturating_sub(1)..=(ih + 1).min(self.nh - 1) {
            for b in iu.saturating_sub(1)..=(iu + 1).min(self.nu - 1) {
                for &[ph, pu, v] in &self.cells[a * self.nu + b] {
                    if (ph - h).abs() <= self.slack.h + involucrum::ROUNDING && (pu - u).abs() <= self.slack.u + involucrum::ROUNDING {
                        best = Some(best.map_or(v, |x| x.max(v)));
                    }
                }
            }
        }
        best
    }
}

/// One of our pixels, one kind, against the references.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cmp {
    /// Ours at the pixel, degrees.
    pub ours: f64,
    /// Ours' greatest within the slack of the pixel (what the lack is read from).
    pub near: f64,
    /// The greatest any reference shows within the slack of the same place (`None` with no
    /// reference, or none near).
    pub greatest: Option<f64>,
    /// The least of each reference's greatest within the slack: every reference turns at least
    /// this much somewhere near the place (`None` as for `greatest`).
    pub least: Option<f64>,
}

/// At each of our pixels and for each kind, ours against the references ([`Cmp`]).
pub type Excess = Vec<[Option<Cmp>; 4]>;

/// Ours against the references, pixel by pixel ([`Excess`]).
pub fn excess(ours: &Map, refs: &[&Map], slack: Slack) -> Excess {
    let each: Vec<[Near; 4]> = refs.iter().map(|r| std::array::from_fn(|k| Near::new(&[*r], k, slack))).collect();
    let own: [Near; 4] = std::array::from_fn(|k| Near::new(&[ours], k, slack));
    ours.px
        .iter()
        .map(|p| {
            std::array::from_fn(|k| {
                let p = p.as_ref()?;
                let v = p.value(k)?;
                let g: Vec<f64> = each.iter().filter_map(|n| n[k].greatest(p.h, p.u)).collect();
                let greatest = g.iter().copied().reduce(f64::max);
                let least = g.iter().copied().reduce(f64::min);
                Some(Cmp { ours: v, near: own[k].greatest(p.h, p.u).unwrap_or(v).max(v), greatest, least })
            })
        })
        .collect()
}

/// How far ours lies past the references at a pixel: ours less their greatest (less nothing where
/// no reference has a value there).
pub fn over(c: Cmp) -> f64 {
    c.ours - c.greatest.unwrap_or(0.0)
}

/// How far ours falls short of the references at a pixel (the lead's ruling 7): the least of
/// their greatest within the slack, less ours' greatest within the same slack; 0 with no
/// reference. Ours' greatest near, and not ours at the pixel: a crease ours has a pixel or two
/// from where the references have theirs is not lacking, and nor is the flat beside it.
pub fn under(c: Cmp) -> f64 {
    c.least.map_or(0.0, |l| l - c.near)
}

/// What a list of places is of: ours past the references, or short of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Excess,
    Lack,
}

impl Which {
    fn past(self, c: Cmp) -> f64 {
        match self {
            Which::Excess => over(c),
            Which::Lack => under(c),
        }
    }
}

/// The envelope of the references' rows round ours, row by row and kind by kind: the least and
/// the greatest of every reference's rows within `slack_rows` rows of ours.
pub fn envelope(ours: &[[Option<f64>; 4]], refs: &[Vec<[Option<f64>; 4]>], slack_rows: usize) -> Vec<[Cell; 4]> {
    ours.iter()
        .enumerate()
        .map(|(i, o)| {
            std::array::from_fn(|k| {
                let lo = i.saturating_sub(slack_rows);
                let near = |r: &Vec<[Option<f64>; 4]>| -> Vec<Option<f64>> { (lo..=i + slack_rows).map(|j| r.get(j).and_then(|row| row[k])).collect() };
                let (_, least, greatest) = involucrum::band(refs.iter().flat_map(near));
                let n = refs.iter().filter(|r| near(r).iter().any(Option::is_some)).count();
                let out = match (o[k], least, greatest) {
                    (Some(v), Some(lo), Some(hi)) => Some(involucrum::outside(v, lo, hi)),
                    _ => None,
                };
                Cell { n, least, greatest, ours: o[k], outside: out }
            })
        })
        .collect()
}

/// The rows the slack in height spans, each way.
pub fn slack_rows(slack: Slack, step: f64) -> usize {
    (slack.h / step + 1e-9).floor() as usize
}

/// A place over the limit: neighbouring pixels of one kind, joined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub view: View,
    pub kind: usize,
    /// At its worst pixel: height, `u`, ours in degrees, the references' greatest there, how far
    /// ours is past them, and the place on ours (metres). Of a lack: ours' greatest within the
    /// slack, the least of the references' greatest, and how far ours is short of it.
    pub h: f64,
    pub u: f64,
    pub ours: f64,
    pub refs: Option<f64>,
    pub over: f64,
    /// Past the references, or short of them.
    pub which: Which,
    pub at: V,
    /// Its longer extent on the picture, metres, and its pixels.
    pub length: f64,
    pub pixels: usize,
    /// Its size, what it is ranked by: the sum over its pixels of the degrees past the
    /// references' band, times the pixel's area on the picture, in degree square centimetres.
    pub size: f64,
    /// Its middle, the pixels weighted by their degrees past: height and `u` (how two sides'
    /// places are matched).
    pub mid_h: f64,
    pub mid_u: f64,
    /// Which side of the figure it lies on (front and back views).
    pub side: Side,
    /// Folded with the same place on the other side ([`fold`]): that place's worst pixel and
    /// size. The place's own fields are then of the larger, its size and pixels of both.
    pub twin: Option<Twin>,
}

/// Which side of the figure a place lies on, by the `x` of its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Every pixel at `x > 0`.
    Left,
    /// Every pixel at `x < 0`.
    Right,
    /// Across the midline.
    Middle,
    /// Folded: one place on each side ([`fold`]).
    Both,
    /// In the side view, where the figure's sides are not told apart.
    Profile,
}

/// The other side's place folded into one ([`fold`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twin {
    pub h: f64,
    pub at: V,
    pub size: f64,
}

impl Place {
    /// The sizes on the figure's left and right, for a folded place.
    pub fn sides(&self) -> Option<[f64; 2]> {
        let t = self.twin?;
        let own = self.size - t.size;
        Some(if self.at[0] > 0.0 { [own, t.size] } else { [t.size, own] })
    }

    fn side_said(&self) -> String {
        match self.side {
            Side::Both => self.sides().map_or_else(String::new, |[l, r]| format!(" both sides (left {l:.2}, right {r:.2})")),
            Side::Left => " the figure's left only".to_owned(),
            Side::Right => " the figure's right only".to_owned(),
            Side::Middle => " across the midline".to_owned(),
            Side::Profile => String::new(),
        }
    }
}

/// Front and back views' places folded two sides into one line (the lead's ruling 4): each place
/// on one side, largest first, takes the largest place not yet taken on the other side of the same
/// view and kind whose middle lies within the slack of its own (in height and in `u`). A place
/// with none stays, said to be on one side only (on a figure built as a mirror, itself a fault).
pub fn fold(mut v: Vec<Place>, slack: Slack) -> Vec<Place> {
    rank(&mut v);
    let mut taken = vec![false; v.len()];
    let mut out = Vec::with_capacity(v.len());
    for i in 0..v.len() {
        if taken[i] {
            continue;
        }
        taken[i] = true;
        let mut p = v[i];
        let other = match p.side {
            Side::Left => Some(Side::Right),
            Side::Right => Some(Side::Left),
            _ => None,
        };
        if let Some(other) = other {
            let near = |q: &Place| q.view == p.view && q.kind == p.kind && q.side == other && (q.mid_h - p.mid_h).abs() <= slack.h + involucrum::ROUNDING && (q.mid_u - p.mid_u).abs() <= slack.u + involucrum::ROUNDING;
            if let Some(j) = (i + 1..v.len()).find(|&j| !taken[j] && near(&v[j])) {
                taken[j] = true;
                let q = v[j];
                p.twin = Some(Twin { h: q.h, at: q.at, size: q.size });
                p.side = Side::Both;
                p.size += q.size;
                p.pixels += q.pixels;
                p.length = p.length.max(q.length);
            }
        }
        out.push(p);
    }
    rank(&mut out);
    out
}

/// A place of fewer pixels than this is a speck: counted, not listed (the lead's ruling 2).
pub const SPECK: usize = 4;

/// A pixel's area on the picture of `m`, square centimetres.
pub fn pixel_cm2(m: &Map) -> f64 {
    (m.pixel_m() * 100.0).powi(2)
}

/// Every place of `m` past the references by more than `within` degrees: the pixels of one kind
/// whose [`over`] is past it, joined where they touch (sides or corners), each at its worst pixel;
/// the largest first ([`Place::size`]), specks included.
pub fn places(m: &Map, ex: &Excess, within: f64) -> Vec<Place> {
    places_of(m, ex, within, Which::Excess)
}

/// Every place where ours falls short of the references by more than `within` degrees ([`under`]),
/// as [`places`] gives those past them.
pub fn lacks(m: &Map, ex: &Excess, within: f64) -> Vec<Place> {
    places_of(m, ex, within, Which::Lack)
}

fn places_of(m: &Map, ex: &Excess, within: f64, which: Which) -> Vec<Place> {
    let over = |c: Cmp| which.past(c);
    let mut out = Vec::new();
    for k in 0..4 {
        let hot = |i: usize| ex[i][k].is_some_and(|e| over(e) > within);
        let mut seen = vec![false; m.px.len()];
        for start in 0..m.px.len() {
            if seen[start] || !hot(start) {
                continue;
            }
            seen[start] = true;
            let mut stack = vec![start];
            let (mut worst, mut n, mut sum) = (start, 0usize, 0.0);
            let (mut c0, mut c1, mut r0, mut r1) = (usize::MAX, 0, usize::MAX, 0);
            let (mut x0, mut x1, mut sh, mut su) = (f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0);
            while let Some(i) = stack.pop() {
                n += 1;
                let past = ex[i][k].map_or(0.0, over);
                sum += past;
                let q = m.px[i].expect("a hot pixel has a surface");
                (x0, x1) = (x0.min(q.at[0]), x1.max(q.at[0]));
                (sh, su) = (sh + past * q.h, su + past * q.u);
                let (j, c) = (i / m.w, i % m.w);
                (c0, c1, r0, r1) = (c0.min(c), c1.max(c), r0.min(j), r1.max(j));
                let (a, b) = (ex[i][k].map_or(f64::NEG_INFINITY, over), ex[worst][k].map_or(f64::NEG_INFINITY, over));
                if a > b || (a == b && i < worst) {
                    worst = i;
                }
                for dj in -1isize..=1 {
                    for dc in -1isize..=1 {
                        let (jj, cc) = (j as isize + dj, c as isize + dc);
                        if jj < 0 || cc < 0 || jj >= m.rows as isize || cc >= m.w as isize {
                            continue;
                        }
                        let q = jj as usize * m.w + cc as usize;
                        if !seen[q] && hot(q) {
                            seen[q] = true;
                            stack.push(q);
                        }
                    }
                }
            }
            let (p, e) = (m.px[worst].expect("a hot pixel has a surface"), ex[worst][k].expect("a hot pixel has a value"));
            out.push(Place {
                view: m.view,
                kind: k,
                h: p.h,
                u: p.u,
                ours: if which == Which::Lack { e.near } else { e.ours },
                refs: if which == Which::Lack { e.least } else { e.greatest },
                over: over(e),
                which,
                at: p.at,
                length: ((c1 - c0 + 1).max(r1 - r0 + 1)) as f64 * m.pixel_m(),
                pixels: n,
                size: sum * pixel_cm2(m),
                mid_h: if sum > 0.0 { sh / sum } else { p.h },
                mid_u: if sum > 0.0 { su / sum } else { p.u },
                side: if m.view == View::Side {
                    Side::Profile
                } else if x0 > 0.0 {
                    Side::Left
                } else if x1 < 0.0 {
                    Side::Right
                } else {
                    Side::Middle
                },
                twin: None,
            });
        }
    }
    rank(&mut out);
    out
}

/// The places of [`SPECK`] pixels or more, and the specks' count and size.
pub fn without_specks(v: Vec<Place>) -> (Vec<Place>, Specks) {
    let (keep, specks): (Vec<Place>, Vec<Place>) = v.into_iter().partition(|p| p.pixels >= SPECK);
    (keep, Specks { count: specks.len(), size: add(specks.iter().map(|p| p.size)) })
}

/// Places under [`SPECK`] pixels: how many, and their sizes summed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Specks {
    pub count: usize,
    pub size: f64,
}

/// Largest first; then by view, height and `u`, so that the order does not depend on the walk.
pub fn rank(v: &mut [Place]) {
    let vi = |v: View| View::ALL.iter().position(|&x| x == v).unwrap_or(0);
    v.sort_by(|a, b| b.size.total_cmp(&a.size).then(vi(a.view).cmp(&vi(b.view))).then(a.h.total_cmp(&b.h)).then(a.u.total_cmp(&b.u)).then(a.kind.cmp(&b.kind)));
}

/// How many places the summary lists.
pub const WORST: usize = 20;

/// A band of heights the summary counts in: a region of the body, or a tenth of the range.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub name: String,
    pub from: f64,
    pub to: f64,
}

/// The range's tenths, named by their heights.
pub fn tenths(span: Span) -> Vec<Band> {
    (0..10)
        .map(|i| {
            let (a, b) = (span.from + (span.to - span.from) * i as f64 / 10.0, span.from + (span.to - span.from) * (i + 1) as f64 / 10.0);
            Band { name: format!("{a:.3}-{b:.3}"), from: a, to: b }
        })
        .collect()
}

/// The regions of the cuts' envelope as bands.
pub fn of_regions(r: &[involucrum::Region]) -> Vec<Band> {
    r.iter().map(|r| Band { name: r.name.to_owned(), from: r.from, to: r.to }).collect()
}

fn band_of(bands: &[Band], h: f64) -> usize {
    bands.iter().rposition(|b| h >= b.from).unwrap_or(0)
}

/// What one band says in one view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    /// Rows with a value of ours.
    pub rows: usize,
    /// Rows past the references' greatest (or, with none, over the limit) by more than the limit,
    /// in any kind; and by kind.
    pub above: usize,
    pub above_by: [usize; 4],
    /// Rows under the references' least by more than the limit, in any kind; and by kind.
    pub below: usize,
    pub below_by: [usize; 4],
    /// Overhangs of ours, and the references' least and greatest.
    pub overhangs: usize,
    pub refs_overhangs: Option<(usize, usize)>,
}

/// One view's rows counted in each band. With references, a row is outside by more than `within`
/// where ours lies past the band by more; with none, where ours is over `within`.
pub fn tally(env: &[[Cell; 4]], h: impl Fn(usize) -> f64, bands: &[Band], within: f64, ours_over: &[usize], refs_over: &[Vec<usize>]) -> Vec<Tally> {
    let mut out = vec![Tally::default(); bands.len()];
    for (j, row) in env.iter().enumerate() {
        let t = &mut out[band_of(bands, h(j))];
        if row.iter().all(|c| c.ours.is_none()) {
            continue;
        }
        t.rows += 1;
        let (mut up, mut down) = (false, false);
        for (k, c) in row.iter().enumerate() {
            let past = match (c.outside, c.ours, c.n) {
                (Some(d), _, _) => d,
                // No reference: ours against the limit alone.
                (None, Some(v), 0) => v,
                _ => 0.0,
            };
            if past > within {
                t.above_by[k] += 1;
                up = true;
            } else if past < -within {
                t.below_by[k] += 1;
                down = true;
            }
        }
        t.above += usize::from(up);
        t.below += usize::from(down);
    }
    for (j, &n) in ours_over.iter().enumerate() {
        out[band_of(bands, h(j))].overhangs += n;
    }
    if !refs_over.is_empty() {
        for (bi, t) in out.iter_mut().enumerate() {
            let counts = refs_over.iter().map(|r| r.iter().enumerate().filter(|(j, _)| band_of(bands, h(*j)) == bi).map(|(_, &n)| n).sum::<usize>());
            t.refs_overhangs = counts.fold(None, |acc: Option<(usize, usize)>, n| Some(acc.map_or((n, n), |(a, b)| (a.min(n), b.max(n)))));
        }
    }
    out
}

/// One view of the measured figure and of each reference, and what follows from them.
pub struct Measured {
    pub view: View,
    pub ours: Map,
    pub refs: Vec<Map>,
    pub env: Vec<[Cell; 4]>,
    pub excess: Excess,
    /// The places of [`SPECK`] pixels or more, largest first, and the specks.
    pub places: Vec<Place>,
    pub specks: Specks,
    /// The places where ours falls short of the references ([`lacks`]), and their specks.
    pub lacks: Vec<Place>,
    pub lack_specks: Specks,
    pub ours_over: Vec<usize>,
    pub refs_over: Vec<Vec<usize>>,
    pub slack: Slack,
    pub within: f64,
    /// The arms and hands, measured apart ([`split`]), where they are left out of the rest.
    pub arms: Option<Box<Measured>>,
}

/// A sum from +0 (std's `sum` of no `f64` is -0, which would print as "-0.00").
fn add(v: impl Iterator<Item = f64>) -> f64 {
    v.fold(0.0, |a, b| a + b)
}

impl Measured {
    /// The sum of the sizes of its places past the references (specks not counted), deg cm2.
    pub fn total(&self) -> f64 {
        add(self.places.iter().map(|p| p.size))
    }
    /// The same of its places short of them.
    pub fn lack_total(&self) -> f64 {
        add(self.lacks.iter().map(|p| p.size))
    }
}

/// The floor (the lead's ruling 6): each reference's totals past and short of the others (the
/// sizes of its places, specks not counted), summed over the views, read against the other
/// references as ours is read against them all. Empty with fewer than two.
pub fn floors(views: &[Measured]) -> Vec<[f64; 2]> {
    let n = views.first().map_or(0, |m| m.refs.len());
    if n < 2 {
        return Vec::new();
    }
    (0..n)
        .map(|i| {
            let each: Vec<[f64; 2]> = views
                .iter()
                .map(|m| {
                    let others: Vec<&Map> = m.refs.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, r)| r).collect();
                    let ex = excess(&m.refs[i], &others, m.slack);
                    let (past, _) = without_specks(places(&m.refs[i], &ex, m.within));
                    let (short, _) = without_specks(lacks(&m.refs[i], &ex, m.within));
                    [add(past.iter().map(|p| p.size)), add(short.iter().map(|p| p.size))]
                })
                .collect();
            [add(each.iter().map(|e| e[0])), add(each.iter().map(|e| e[1]))]
        })
        .collect()
}

/// Measures one view: ours and the references, their rows, the envelope, the excess and the
/// places over `within`.
pub fn measure(ours: Map, refs: Vec<Map>, slack: Slack, within: f64) -> Measured {
    let rr: Vec<&Map> = refs.iter().collect();
    let ex = excess(&ours, &rr, slack);
    let rows: Vec<Vec<[Option<f64>; 4]>> = refs.iter().map(row_values).collect();
    let env = envelope(&row_values(&ours), &rows, slack_rows(slack, ours.step));
    let (places, specks) = without_specks(places(&ours, &ex, within));
    let (lacks, lack_specks) = without_specks(lacks(&ours, &ex, within));
    Measured {
        view: ours.view,
        ours_over: overhangs(&ours),
        refs_over: refs.iter().map(overhangs).collect(),
        ours,
        refs,
        env,
        excess: ex,
        places,
        specks,
        lacks,
        lack_specks,
        slack,
        within,
        arms: None,
    }
}

fn cell(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"))
}

/// `turn-envelope.tsv`: a line for each row, view and kind.
pub fn tsv(views: &[Measured], about: &[String], span: Span) -> String {
    let mut s = String::new();
    for line in about {
        s.push_str("# ");
        s.push_str(line);
        s.push('\n');
    }
    s.push_str("h\tview\tkind\tleast\tgreatest\tours\toutside\n");
    for m in views {
        for (j, row) in m.env.iter().enumerate() {
            for (k, c) in row.iter().enumerate() {
                s.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", span.h(m.ours.h(j)), m.view.name(), KINDS[k], cell(c.least), cell(c.greatest), cell(c.ours), cell(c.outside)));
            }
        }
    }
    s
}

/// The place's line in the summary.
pub fn place_line(i: usize, p: &Place, bands: &[Band]) -> String {
    let worst = match p.which {
        Which::Excess => format!("ours {:5.1} deg, references' greatest {} deg, past by {:.1}", p.ours, p.refs.map_or_else(|| "-".to_owned(), |g| format!("{g:.1}")), p.over),
        Which::Lack => format!(
            "ours (its greatest within the slack) {:5.1} deg, references' least {} deg, short by {:.1}",
            p.ours,
            p.refs.map_or_else(|| "-".to_owned(), |g| format!("{g:.1}")),
            p.over
        ),
    };
    format!(
        "{:>2}. {:<5} h {:.4} u {:.2} {:<13} size {:7.2}{}; worst pixel{}: {worst}; at x {:+.0} y {:.0} z {:+.0} mm; length {:.0} mm ({} px) [{}]",
        i + 1,
        p.view.name(),
        p.h,
        p.u,
        KINDS[p.kind],
        p.size,
        p.side_said(),
        if p.twin.is_some() { " of the larger side" } else { "" },
        p.at[0] * 1000.0,
        p.at[1] * 1000.0,
        p.at[2] * 1000.0,
        p.length * 1000.0,
        p.pixels,
        bands[band_of(bands, p.h)].name
    )
}

/// Of one list, every view's places (past the references, or short of them), the two sides of the
/// front and back folded into one line ([`fold`]), largest first; at most `most`.
fn listed(views: &[&Measured], which: Which, most: usize) -> Vec<Place> {
    let all: Vec<Place> = views
        .iter()
        .flat_map(|m| match which {
            Which::Excess => m.places.iter(),
            Which::Lack => m.lacks.iter(),
        })
        .copied()
        .collect();
    let mut all = fold(all, views.first().map_or(Slack::DEFAULT, |m| m.slack));
    all.truncate(most);
    all
}

/// The twenty largest places past the references of every view, the two sides of the front and
/// back folded into one line ([`fold`]), largest first.
pub fn worst(views: &[Measured]) -> Vec<Place> {
    listed(&views.iter().collect::<Vec<_>>(), Which::Excess, WORST)
}

/// The twenty largest places where ours falls short of the references, as [`worst`].
pub fn most_lacking(views: &[Measured]) -> Vec<Place> {
    listed(&views.iter().collect::<Vec<_>>(), Which::Lack, WORST)
}

fn tally_lines(s: &mut String, views: &[Measured], bands: &[Band], within: f64, refs: bool) {
    s.push_str(&format!(
        "  {:<11} {:<5} {:>5}  {:>6} (ga gx ra rx)  {:>6} (ga gx ra rx)  overhangs{}\n",
        "band",
        "view",
        "rows",
        if refs { "above" } else { "over" },
        "below",
        if refs { " ours (references' least..greatest)" } else { " ours" }
    ));
    for (bi, b) in bands.iter().enumerate() {
        for m in views {
            let t = tally(&m.env, |j| m.ours.h(j), bands, within, &m.ours_over, &m.refs_over)[bi];
            let by = |v: [usize; 4]| v.iter().map(|n| format!("{n}")).collect::<Vec<_>>().join(" ");
            s.push_str(&format!(
                "  {:<11} {:<5} {:>5}  {:>6} ({})  {:>6} ({})  {}{}\n",
                b.name,
                m.view.name(),
                t.rows,
                t.above,
                by(t.above_by),
                t.below,
                by(t.below_by),
                t.overhangs,
                t.refs_overhangs.map_or_else(String::new, |(a, z)| format!(" ({a}..{z})"))
            ));
        }
    }
}

/// The summary's first lines (the lead's ruling 6): our totals past the references and short of
/// them, and with two references or more the floor, each reference's totals against the others.
pub fn total_lines(views: &[Measured], ref_labels: &[String]) -> Vec<String> {
    let refs = views.first().is_some_and(|m| !m.refs.is_empty());
    let total = add(views.iter().map(Measured::total));
    let lack = add(views.iter().map(Measured::lack_total));
    let n: usize = views.iter().map(|m| m.places.len()).sum();
    let nl: usize = views.iter().map(|m| m.lacks.len()).sum();
    let arms = views.iter().any(|m| m.arms.is_some());
    let mut v = vec![if refs {
        format!(
            "TURNING TOTAL, OURS: {total:.2} deg cm2 past the references' greatest in {n} places, {lack:.2} deg cm2 short of their least in {nl} places (the sums of the places' sizes, places of {SPECK} pixels or more, every view{})",
            if arms { "; arms and hands apart" } else { "" }
        )
    } else {
        format!(
            "TURNING TOTAL, OURS: {total:.2} deg cm2 over the limit, NO REFERENCE, in {n} places (the sum of the places' sizes, places of {SPECK} pixels or more, every view{})",
            if arms { "; arms and hands apart" } else { "" }
        )
    }];
    let floors = floors(views);
    if !floors.is_empty() {
        let each: Vec<String> = floors.iter().zip(ref_labels).map(|(f, l)| format!("{l} past {:.2}, short {:.2}", f[0], f[1])).collect();
        v.push(format!("FLOOR (each reference's totals against the other {}, as ours is against all {}): {}", floors.len() - 1, floors.len(), each.join("; ")));
    }
    v
}

fn list_lines(s: &mut String, places: &[Place], bands: &[Band]) {
    if places.is_empty() {
        s.push_str("  none\n");
    }
    for (i, p) in places.iter().enumerate() {
        s.push_str(&format!("  {}\n", place_line(i, p, bands)));
    }
}

/// `turn-summary.txt`: the totals and the floor on its first lines, the rows outside, the heading,
/// the rows by band and view, the twenty largest places past the references and the twenty
/// largest short of them, and the arms apart.
pub fn summary(views: &[Measured], about: &[String], regions: Option<&[Band]>, span: Span, within: f64, ref_labels: &[String]) -> String {
    let refs = views.first().is_some_and(|m| !m.refs.is_empty());
    let tenth = tenths(span);
    let totals: Vec<Tally> = views.iter().map(|m| tally(&m.env, |j| m.ours.h(j), &[Band { name: String::new(), from: f64::NEG_INFINITY, to: f64::INFINITY }], within, &m.ours_over, &m.refs_over)[0]).collect();
    let (rows, above, below) = totals.iter().fold((0, 0, 0), |a, t| (a.0 + t.rows, a.1 + t.above, a.2 + t.below));
    let n_places: usize = views.iter().map(|m| m.places.len()).sum();
    let mut s = String::new();
    for line in total_lines(views, ref_labels) {
        s.push_str(&line);
        s.push('\n');
    }
    s.push_str(&if refs {
        format!("TURNING ROWS OUTSIDE BY MORE THAN {within} DEG (--turn-within): {above} above the references' greatest, {below} below their least, of {rows} rows (every view); {n_places} places past the references' greatest by more than {within} deg\n")
    } else {
        format!("TURNING ROWS OVER {within} DEG (--turn-within), NO REFERENCE: {above} of {rows} rows (every view); {n_places} places over {within} deg\n")
    });
    for line in about {
        s.push_str(line);
        s.push('\n');
    }
    s.push_str(&format!("\nBY VIEW: rows, rows outside (above / below); overhangs; pixels of ours facing more than {FACING_DEG} deg from the eye, left to another view\n"));
    for (m, t) in views.iter().zip(&totals) {
        s.push_str(&format!(
            "  {:<5} {} rows, {} above, {} below; overhangs ours {}; left out {} of {} pixels\n",
            m.view.name(),
            t.rows,
            t.above,
            t.below,
            t.overhangs,
            left_out(&m.ours),
            m.ours.px.iter().flatten().count()
        ));
    }
    if let Some(r) = regions {
        s.push_str("\nBY REGION AND VIEW (rows outside by more than the limit: any kind, then by kind; ga groove_along, gx groove_across, ra ridge_along, rx ridge_across)\n");
        tally_lines(&mut s, views, r, within, refs);
    }
    s.push_str("\nBY TENTH OF THE RANGE AND VIEW (the same counts, by height alone: comparable between any two figures)\n");
    tally_lines(&mut s, views, &tenth, within, refs);
    let bands = regions.map_or(tenth, <[Band]>::to_vec);
    let specks = |f: fn(&Measured) -> Specks| views.iter().map(f).fold(Specks::default(), |a, b| Specks { count: a.count + b.count, size: a.size + b.size });
    let (sp, sl) = (specks(|m| m.specks), specks(|m| m.lack_specks));
    s.push_str(&format!(
        "\nTHE {WORST} LARGEST PLACES ({}; ranked by size: the sum over the place's pixels of the degrees past {}, times the pixel's area on the picture, in deg cm2; the front's and the back's two sides folded into one line; places under {SPECK} pixels are specks, not listed: {} specks of size {:.2} in all): view, height (fraction of stature), u, kind, size, the side, at its worst pixel ours, the references' greatest within the slack and how far past, where it is on ours (mm), the place's longer extent on the picture (mm), its pixels, its band\n",
        if refs { "neighbouring pixels of one kind past the references' greatest by more than the limit, joined" } else { "neighbouring pixels of one kind over the limit, joined" },
        if refs { "the references' greatest" } else { "nothing" },
        sp.count,
        sp.size
    ));
    list_lines(&mut s, &worst(views), &bands);
    if refs {
        s.push_str(&format!(
            "\nTHE {WORST} LARGEST LACKS (where ours turns less than every reference near the place: neighbouring pixels of one kind where the least of the references' greatest within the slack exceeds ours' greatest within the same slack by more than the limit, joined; ranked by size as above, by the degrees short; {} specks of size {:.2} in all): view, height, u, kind, size, the side, at its worst pixel ours' greatest within the slack, the references' least and how far short, where it is on ours (mm), its extent, its pixels, its band\n",
            sl.count, sl.size
        ));
        list_lines(&mut s, &most_lacking(views), &bands);
    }
    let arms: Vec<&Measured> = views.iter().filter_map(|m| m.arms.as_deref()).collect();
    if !arms.is_empty() {
        let pixels: Vec<String> = arms.iter().map(|a| format!("{} {}", a.view.name(), a.ours.px.iter().flatten().count())).collect();
        let total = add(arms.iter().map(|a| a.total()));
        let lack = add(arms.iter().map(|a| a.lack_total()));
        let n: usize = arms.iter().map(|a| a.places.len()).sum();
        let nl: usize = arms.iter().map(|a| a.lacks.len()).sum();
        s.push_str(&format!(
            "\nTHE ARMS AND HANDS, LEFT OUT OF ALL THE ABOVE AND MEASURED APART (--turn-arms takes them in; their pose, not only their form, differs from the references'): pixels of ours by view: {}; past the references {total:.2} deg cm2 in {n} places, short of them {lack:.2} deg cm2 in {nl} places. The {ARM_LIST} largest past:\n",
            pixels.join(", ")
        ));
        list_lines(&mut s, &listed(&arms, Which::Excess, ARM_LIST), &bands);
        if refs {
            s.push_str(&format!("The arms' {ARM_LIST} largest short:\n"));
            list_lines(&mut s, &listed(&arms, Which::Lack, ARM_LIST), &bands);
        }
    }
    s
}

/// How many places of the arms and hands the summary lists.
pub const ARM_LIST: usize = 10;

/// Degrees at which a picture's colour is full.
pub const FULL_DEG: f64 = 30.0;
const GREY: [f64; 3] = [92.0, 94.0, 100.0];
const RIDGE: [f64; 3] = [236.0, 52.0, 40.0];
const GROOVE: [f64; 3] = [52.0, 108.0, 250.0];
const OVER_COL: [u8; 3] = [120, 104, 40];
const BACKGROUND: [u8; 3] = [30, 32, 38];
/// A pixel the map leaves out: facing more than [`FACING_DEG`] from the eye, or of an arm.
const LEFT_OUT: [u8; 3] = [54, 56, 64];
const MARK: [u8; 3] = [250, 250, 250];
/// A tile is drawn about this tall (whole pixels of the map, enlarged).
const TILE_H: usize = 640;
const TILE_W_MAX: usize = 1000;

fn mix(t: f64, to: [f64; 3]) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (GREY[i] + (to[i] - GREY[i]) * t).round() as u8)
}

/// How much a map's pixels are enlarged on its tile.
fn enlarge(m: &Map) -> usize {
    (TILE_H / m.rows.max(1)).clamp(1, (TILE_W_MAX / m.w.max(1)).max(1))
}

fn tile_of(m: &Map, caption: String, colour: impl Fn(usize) -> [u8; 3], marks: &[(usize, Place)]) -> Tile {
    let f = enlarge(m);
    let (w, h) = (m.w * f, m.rows * f);
    let mut rgba = vec![0u8; w * h * 4];
    for j in 0..m.rows {
        for c in 0..m.w {
            let rgb = colour(j * m.w + c);
            for dy in 0..f {
                // Row 0 of the map is the lowest: the picture's last.
                let y = (m.rows - 1 - j) * f + dy;
                for dx in 0..f {
                    let o = (y * w + c * f + dx) * 4;
                    rgba[o..o + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                }
            }
        }
    }
    let points = marks.iter().flat_map(|(rank, p)| std::iter::once((*rank, p.h, p.at)).chain(p.twin.map(|t| (*rank, t.h, t.at))));
    for (rank, ph, pat) in points {
        // A square round the worst pixel (of each side, folded), and the place's number beside it.
        let j = ((ph - m.from) / m.step).floor().max(0.0) as usize;
        let Some(c) = (0..m.w).find(|&c| m.get(j.min(m.rows - 1), c).is_some_and(|q| q.at == pat)) else { continue };
        let (cx, cy) = (c * f + f / 2, (m.rows - 1 - j.min(m.rows - 1)) * f + f / 2);
        let r = 4 + f;
        for d in 0..=2 * r {
            for (x, y) in [(cx + d, cy), (cx + d, cy + 2 * r), (cx, cy + d), (cx + 2 * r, cy + d)] {
                let (x, y) = (x.wrapping_sub(r), y.wrapping_sub(r));
                if x < w && y < h {
                    rgba[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&MARK);
                }
            }
        }
        littera::draw(&mut rgba, w, h, (cx + r + 2).min(w.saturating_sub(1)), cy.saturating_sub(r), &format!("{rank}"), 1, MARK);
    }
    Tile { rgba, w, h, caption }
}

fn pixel_colour(p: Option<&Px>) -> [u8; 3] {
    let Some(p) = p else { return BACKGROUND };
    if !p.seen {
        return LEFT_OUT;
    }
    let turned = [p.along, p.across].into_iter().flatten().filter_map(|t| match t {
        Turn::Turned { deg, ridge } => Some((deg, ridge)),
        Turn::Overhang => None,
    });
    match turned.max_by(|a, b| a.0.total_cmp(&b.0)) {
        Some((deg, ridge)) => mix(deg / FULL_DEG, if ridge { RIDGE } else { GROOVE }),
        None if p.along == Some(Turn::Overhang) || p.across == Some(Turn::Overhang) => OVER_COL,
        None => mix(0.0, GREY),
    }
}

/// The tiles of one view: ours, each reference, and (with references) the excess and the lack,
/// grooves blue and ridges red, deeper with the degrees; overhangs dull yellow; dark grey what is
/// left out (facing away, or an arm). The largest places in this view are marked by their
/// numbers: past the references on the excess tile, short of them on the lack tile.
pub fn tiles(m: &Measured, ours_label: &str, ref_labels: &[String], worst: &[Place], lacking: &[Place]) -> Vec<Tile> {
    let on_view = |list: &[Place]| -> Vec<(usize, Place)> { list.iter().enumerate().filter(|(_, p)| p.view == m.view).map(|(i, p)| (i + 1, *p)).collect() };
    let (marks, lack_marks) = (on_view(worst), on_view(lacking));
    let refs = !m.refs.is_empty();
    let say = |label: &str| format!("{label}: {} view, turning in L = {} of stature", m.view.name(), m.ours.l);
    // The figure's own tiles show the arms too, where they are measured apart.
    let arms = m.arms.as_deref();
    let whole = |body: &Map, arm: Option<&Map>, i: usize| pixel_colour(body.px[i].as_ref().or_else(|| arm.and_then(|a| a.px[i].as_ref())));
    let mut v = vec![tile_of(&m.ours, say(ours_label), |i| whole(&m.ours, arms.map(|a| &a.ours), i), if refs { &[][..] } else { &marks[..] })];
    for (ri, (r, label)) in m.refs.iter().zip(ref_labels).enumerate() {
        v.push(tile_of(r, say(label), |i| whole(r, arms.and_then(|a| a.refs.get(ri)), i), &[]));
    }
    if refs {
        let colour = |i: usize, which: Which| -> [u8; 3] {
            match &m.ours.px[i] {
                None if arms.is_some_and(|a| a.ours.px[i].is_some()) => return LEFT_OUT,
                None => return BACKGROUND,
                Some(p) if !p.seen => return LEFT_OUT,
                _ => {}
            }
            let best = (0..4).filter_map(|k| m.excess[i][k].map(|e| (which.past(e), k))).max_by(|a, b| a.0.total_cmp(&b.0));
            match best {
                Some((d, k)) if d > 0.0 => mix(d / FULL_DEG, if is_ridge(k) { RIDGE } else { GROOVE }),
                _ => mix(0.0, GREY),
            }
        };
        v.push(tile_of(&m.ours, format!("{}: ours past the references' greatest within the slack (numbers: the largest places)", m.view.name()), |i| colour(i, Which::Excess), &marks));
        v.push(tile_of(
            &m.ours,
            format!("{}: ours short of the references' least within the slack: the kind the references have here and ours lacks (numbers: the largest lacks)", m.view.name()),
            |i| colour(i, Which::Lack),
            &lack_marks,
        ));
    }
    v
}

#[cfg(test)]
pub mod tests {
    use super::super::sectio::Figure;
    use super::*;

    /// A sphere of radius `r` at `c`, `n` segments round and `n / 2` from pole to pole.
    pub fn sphere(fig: &mut Figure, c: V, r: f64, n: usize) {
        let base = fig.positions.len() as u32;
        let m = n / 2;
        for i in 0..=m {
            let th = std::f64::consts::PI * i as f64 / m as f64;
            for j in 0..n {
                let ph = std::f64::consts::TAU * j as f64 / n as f64;
                fig.positions.push([c[0] + r * th.sin() * ph.cos(), c[1] + r * th.cos(), c[2] + r * th.sin() * ph.sin()]);
            }
        }
        let id = |i: usize, j: usize| base + (i * n + j % n) as u32;
        for i in 0..m {
            for j in 0..n {
                fig.tris.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                fig.tris.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
    }

    /// An open sheet: the profile `pts` swept from `s0` to `s1`, `place(point, s)` its place. Each
    /// quad is four triangles round its middle, so that a vertex on a crease takes the same share
    /// of each side (two triangles to a quad would lean its area-weighted normal to one side, and
    /// the other way at the sheet's other end).
    fn sheet(fig: &mut Figure, pts: &[[f64; 2]], s0: f64, s1: f64, place: impl Fn([f64; 2], f64) -> V) {
        let base = fig.positions.len() as u32;
        for &s in &[s0, s1] {
            for &p in pts {
                fig.positions.push(place(p, s));
            }
        }
        let n = pts.len() as u32;
        for i in 0..n - 1 {
            let mid = [(pts[i as usize][0] + pts[i as usize + 1][0]) * 0.5, (pts[i as usize][1] + pts[i as usize + 1][1]) * 0.5];
            let c = fig.positions.len() as u32;
            fig.positions.push(place(mid, (s0 + s1) * 0.5));
            let (a, b, d, e) = (base + i, base + i + 1, base + n + i + 1, base + n + i);
            fig.tris.extend([[a, b, c], [b, d, c], [d, e, c], [e, a, c]]);
        }
    }

    /// The profile `pts` (`(x, z)`) drawn upward from `y0` to `y1`.
    fn strip(fig: &mut Figure, pts: &[[f64; 2]], y0: f64, y1: f64) {
        sheet(fig, pts, y0, y1, |p, y| [p[0], y, p[1]]);
    }

    /// Points from `a` to `b`: one a tenth of `first` from `a`, then steps of `step` (so that a
    /// corner's averaged normal reaches only a hair into the face).
    fn line(a: [f64; 2], b: [f64; 2], first: f64, step: f64) -> Vec<[f64; 2]> {
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let at = |t: f64| [a[0] + (b[0] - a[0]) * t / len, a[1] + (b[1] - a[1]) * t / len];
        let mut v = vec![a, at(first * 0.1)];
        let mut t = first;
        while t < len - first * 0.1 {
            v.push(at(t));
            t += step;
        }
        v.push(at(len - first * 0.1));
        v.push(b);
        v
    }

    fn joined(parts: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = Vec::new();
        for p in parts {
            for &q in p {
                if v.last().is_none_or(|l| (l[0] - q[0]).abs() + (l[1] - q[1]).abs() > 1e-12) {
                    v.push(q);
                }
            }
        }
        v
    }

    fn mapped(fig: &Figure, view: View, stature: f64, l: f64) -> Map {
        map(&pictura::clay(fig), view, stature, Span::WHOLE, l).unwrap()
    }

    #[test]
    fn a_sphere_turns_l_over_r_away_from_its_outline_as_a_ridge() {
        // Stature 2 m and L 0.004 of it: 8 mm. A sphere of 0.2 m turns 0.04 rad, 2.29 deg.
        let (r, stature, l) = (0.2, 2.0, 0.004);
        let mut fig = Figure::default();
        sphere(&mut fig, [0.0, 1.0, 0.0], r, 192);
        let want = (l * stature / r).to_degrees();
        for view in View::ALL {
            let m = mapped(&fig, view, stature, l);
            let mut n = 0;
            // Per length of surface, every pixel the map reads turns L / r, out to 60 deg from
            // facing the eye (the rim's pairs, farther apart in space, are divided by it).
            for p in m.px.iter().flatten().filter(|p| p.seen) {
                for t in [p.along, p.across] {
                    let Some(Turn::Turned { deg, ridge }) = t else { panic!("{p:?}") };
                    assert!(ridge, "a sphere fans out: {p:?}");
                    assert!((deg - want).abs() < 0.1 * want, "{deg} against {want} at {p:?}");
                }
                n += 1;
            }
            assert!(n > 1000, "{n} pixels");
            // No pair of a pixel the map reads is an overhang: the rim is left out, not counted
            // as one thing in front of another.
            assert!(overhangs(&m).iter().all(|&n| n == 0), "{:?}", overhangs(&m).iter().sum::<usize>());
        }
    }

    #[test]
    fn a_pixel_facing_more_than_60_degrees_from_the_eye_is_left_out_and_counted() {
        // On a sphere's picture the surface faces more than 60 deg from the eye beyond sin 60 of
        // the radius: a quarter of the disc (1 - sin^2 60).
        let (r, stature, l) = (0.2, 2.0, 0.004);
        let mut fig = Figure::default();
        sphere(&mut fig, [0.0, 1.0, 0.0], r, 192);
        for view in View::ALL {
            let m = mapped(&fig, view, stature, l);
            let all = m.px.iter().flatten().count();
            let out = left_out(&m);
            assert!((out as f64 / all as f64 - 0.25).abs() < 0.02, "{out} of {all}");
            for p in m.px.iter().flatten() {
                let off = [p.at[0], p.at[1] - 1.0, p.at[2]];
                let across_picture = (dot(off, off) - dot(off, view.toward()).powi(2)).sqrt() / r;
                // Away from the boundary by a pixel's worth of a polygon's lean.
                if across_picture < 0.85 {
                    assert!(p.seen, "{across_picture}: {p:?}");
                } else if across_picture > 0.885 {
                    assert!(!p.seen && (0..4).all(|k| p.value(k).is_none()), "{across_picture}: {p:?}");
                }
            }
        }
    }

    /// A box's corner seen on its edge (turned 45 deg about up): two faces of width `w` that meet at
    /// a rounded edge of radius `rho`, the edge at `x = dx` in the picture, from `y0` to `y1`.
    fn rounded_corner(rho: f64, w: f64, dx: f64, step: f64) -> Figure {
        let arc: Vec<[f64; 2]> = (0..=8)
            .map(|i| {
                let a = std::f64::consts::FRAC_PI_2 * (1.0 - i as f64 / 8.0);
                [-rho + rho * a.cos(), -rho + rho * a.sin()]
            })
            .collect();
        let pts = joined(&[line([-w, 0.0], [-rho, 0.0], step, step), arc, line([0.0, -rho], [0.0, -w], step, step)]);
        // Turned so that the corner's bisector faces +z.
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let turned: Vec<[f64; 2]> = pts.iter().map(|&[x, z]| [s * x - s * z + dx, s * x + s * z]).collect();
        let mut fig = Figure::default();
        strip(&mut fig, &turned, 0.2, 0.8);
        fig
    }

    #[test]
    fn a_box_with_one_rounded_edge_reads_a_ridge_of_90_degrees_across_there_and_nothing_elsewhere() {
        // Stature 1, L 4 mm, a pixel 2 mm; the rounded edge of 0.4 mm lies on a pixel's boundary.
        let fig = rounded_corner(0.0004, 0.05, 0.0, 0.001);
        let m = mapped(&fig, View::Front, 1.0, 0.004);
        let mid = m.w / 2;
        let mut rows = 0;
        for j in 0..m.rows {
            let h = m.h(j);
            if !(0.21..0.79).contains(&h) {
                continue;
            }
            rows += 1;
            for c in 0..m.w {
                let Some(p) = m.get(j, c) else { continue };
                if let Some(Turn::Turned { deg, ridge }) = p.across {
                    if c + 1 == mid || c == mid {
                        // The two pixels beside the edge: their pairs, a face's normal each, lie
                        // L/4 and 3L/4 from the edge on the picture, so (faces at 45 deg) L/2
                        // apart in depth and L sqrt(1.25) in space: 90 deg over that, in L.
                        assert!((deg - 90.0 / 1.25f64.sqrt()).abs() < 1e-6 && ridge, "{deg} {ridge} at column {c} of {}", m.w);
                    } else {
                        assert!(deg < 1e-6, "{deg} at column {c}, the edge at {mid}");
                    }
                }
                assert!(matches!(p.along, Some(Turn::Turned { deg, .. }) if deg < 1e-6), "{p:?}");
            }
            assert!(m.get(j, mid).and_then(|p| p.across).is_some() && m.get(j, mid - 1).and_then(|p| p.across).is_some());
        }
        assert!(rows > 250, "{rows}");
    }

    /// The profile of a plate with a V-notch of faces at `deg` from the plate, its bottom at `dx`.
    fn notch_profile(deg: f64, half: f64, dx: f64, w: f64, step: f64) -> Vec<[f64; 2]> {
        let depth = half * deg.to_radians().tan();
        joined(&[
            line([dx - w, 0.0], [dx - half, 0.0], step, step),
            line([dx - half, 0.0], [dx, -depth], step, step),
            line([dx, -depth], [dx + half, 0.0], step, step),
            line([dx + half, 0.0], [dx + w, 0.0], step, step),
        ])
    }

    /// What a notch's lip turns in L, its faces at `deg` from the plate, the lip at a pixel's
    /// middle: `deg` between a point of the plate and one of the face, L apart on the picture and
    /// `L sqrt(1 + (tan deg / 2)^2)` in space.
    fn notch_lip(deg: f64) -> f64 {
        deg / (1.0 + (deg.to_radians().tan() * 0.5).powi(2)).sqrt()
    }

    /// A plate with a vertical V-notch of faces at `deg` from the plate, its bottom at `x = dx`.
    fn notched(deg: f64, half: f64, dx: f64, w: f64, step: f64) -> Figure {
        let mut fig = Figure::default();
        strip(&mut fig, &notch_profile(deg, half, dx, w, step), 0.2, 0.8);
        fig
    }

    #[test]
    fn measure_reads_the_references_rows_within_the_slack_in_height() {
        // A level groove of 60 deg at the middle of row 250 (h 0.501) on ours, two rows higher
        // (h 0.505) on the reference: within the slack of 0.005 (two rows of 0.002), so not outside.
        let level = |ys: f64| {
            let mut fig = Figure::default();
            sheet(&mut fig, &notch_profile(30.0, 0.08, ys, 0.3, 0.001), -0.15, 0.15, |p, x| [x, p[0], p[1]]);
            fig
        };
        let (ours, reference) = (mapped(&level(0.501), View::Front, 1.0, 0.004), mapped(&level(0.505), View::Front, 1.0, 0.004));
        assert!((ours.h(250) - 0.501).abs() < 1e-12);
        let m = measure(ours, vec![reference], Slack::DEFAULT, 8.0);
        let c = m.env[250][0];
        assert!((c.ours.unwrap() - 60.0).abs() < 1e-6, "{c:?}");
        assert!((c.greatest.unwrap() - 60.0).abs() < 1e-6 && c.outside == Some(0.0), "{c:?}");
        // With a slack under a row the reference's groove is not near: ours is outside by 60.
        let (ours, reference) = (mapped(&level(0.501), View::Front, 1.0, 0.004), mapped(&level(0.505), View::Front, 1.0, 0.004));
        let tight = measure(ours, vec![reference], Slack { h: Slack::H_MIN, u: 0.1 }, 8.0);
        assert!((tight.env[250][0].outside.unwrap() - 60.0).abs() < 1e-6, "{:?}", tight.env[250][0]);
    }

    #[test]
    fn a_v_notch_reads_a_groove_and_its_lips_ridges() {
        // L 4 mm, a pixel 2 mm; the notch's bottom at the middle of a pixel, its lips 80 mm away.
        let fig = notched(30.0, 0.08, 0.001, 0.15, 0.001);
        let m = mapped(&fig, View::Front, 1.0, 0.004);
        let rows = row_values(&m);
        let mut seen = 0;
        for (j, row) in rows.iter().enumerate() {
            if !(0.21..0.79).contains(&m.h(j)) {
                continue;
            }
            seen += 1;
            let mut groove = Vec::new();
            let mut ridge = Vec::new();
            for p in (0..m.w).filter_map(|c| m.get(j, c)) {
                if let Some(Turn::Turned { deg, ridge: r }) = p.across {
                    if deg > 1e-6 {
                        if r { ridge.push((p.at[0], deg)) } else { groove.push((p.at[0], deg)) }
                    }
                }
            }
            // The bottom's pair lies level, one L apart in space: twice 30 deg in L.
            let most = groove.iter().fold(0.0f64, |a, g| a.max(g.1));
            assert!((most - 60.0).abs() < 1e-6, "the bottom turns twice 30 deg: {groove:?}");
            assert!(groove.iter().all(|g| (g.0 - 0.001).abs() < 0.0035), "{groove:?}");
            let lips = ridge.iter().fold(0.0f64, |a, g| a.max(g.1));
            assert!((lips - notch_lip(30.0)).abs() < 1e-6, "{ridge:?}");
            assert!(ridge.iter().all(|g| (g.0.abs() - 0.08).abs() < 0.0045), "{ridge:?}");
            // The row's 99th percentile of grooves across is the second greatest of 150 and more
            // pixels: one of the two beside the bottom (30 deg over a pair L / cos 30 apart in
            // space), not the bottom's 60.
            assert!(m.w >= 150);
            assert!((row[1].unwrap() - 30.0 * 30f64.to_radians().cos()).abs() < 1e-6, "{row:?}");
        }
        assert!(seen > 250);
        // The places: one groove down the notch, one ridge down each lip, the groove worst.
        let ex = excess(&m, &[], Slack::DEFAULT);
        let p = places(&m, &ex, 8.0);
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!((KINDS[p[0].kind], p[0].ours, p[0].refs), ("groove_across", p[0].over, None));
        assert!((p[0].over - 60.0).abs() < 1e-6 && (p[0].at[0] - 0.001).abs() < 1e-9, "{:?}", p[0]);
        assert!(p[1..].iter().all(|q| KINDS[q.kind] == "ridge_across" && (q.over - notch_lip(30.0)).abs() < 1e-6), "{p:?}");
        // Down the whole strip: 0.6 m, to a pixel or two.
        assert!((p[0].length - 0.6).abs() < 0.0045, "{}", p[0].length);
    }

    #[test]
    fn a_step_seen_from_the_front_is_an_overhang_and_not_a_turning() {
        // A wall that steps back 40 mm (10 L) at half the height, the ledge between edge on.
        let (d, ys) = (0.04, 0.5);
        let profile = joined(&[line([0.2, d], [ys, d], 0.001, 0.001), line([ys, d], [ys, 0.0], 0.001, 0.001), line([ys, 0.0], [0.8, 0.0], 0.001, 0.001)]);
        // The profile is (y, z): drawn across x from -0.15 to 0.15.
        let mut fig = Figure::default();
        sheet(&mut fig, &profile, -0.15, 0.15, |p, x| [x, p[0], p[1]]);
        let m = mapped(&fig, View::Front, 1.0, 0.004);
        let over = overhangs(&m);
        for (j, &n_over) in over.iter().enumerate() {
            let h = m.h(j);
            if !(0.21..0.79).contains(&h) {
                continue;
            }
            let straddles = (h - ys).abs() < m.step;
            for p in (0..m.w).filter_map(|c| m.get(j, c)) {
                if straddles {
                    assert_eq!(p.along, Some(Turn::Overhang), "row {j} at {h}");
                } else {
                    assert!(matches!(p.along, Some(Turn::Turned { deg, .. }) if deg < 1e-6), "row {j} at {h}: {p:?}");
                }
                assert!(!matches!(p.across, Some(Turn::Turned { deg, .. }) if deg > 1e-6), "{p:?}");
            }
            assert_eq!(n_over > 0, straddles, "row {j}");
        }
        assert_eq!(over.iter().filter(|&&n| n > 0).count(), 2, "the two rows whose pairs straddle the step");
    }

    /// An ellipsoid with a bump on its front left: not the same from the front and the back, nor
    /// from left and right.
    fn lumpy(n: usize) -> Figure {
        let mut fig = Figure::default();
        sphere(&mut fig, [0.0, 0.5, 0.0], 1.0, n);
        for p in &mut fig.positions {
            *p = [p[0] * 0.15, 0.5 + (p[1] - 0.5) * 0.4, p[2] * 0.1];
        }
        sphere(&mut fig, [0.06, 0.55, 0.07], 0.04, n / 2);
        fig
    }

    /// One figure at two densities reads the same within a degree, pixel by pixel where its
    /// surface faces the eye within 60 deg, and row by row (each row's 99th percentile of each
    /// kind). Before the turning was taken per length of surface and the rim left out, the rows
    /// differed by up to 5 deg at the rim.
    #[test]
    fn one_figure_at_two_densities_reads_the_same_within_a_degree_pixel_by_pixel_and_row_by_row() {
        let ellipsoid = |n: usize| {
            let mut fig = Figure::default();
            sphere(&mut fig, [0.0, 0.0, 0.0], 1.0, n);
            for p in &mut fig.positions {
                *p = [p[0] * 0.15, 0.5 + p[1] * 0.4, p[2] * 0.1];
            }
            fig
        };
        for view in View::ALL {
            let (coarse, fine) = (mapped(&ellipsoid(96), view, 1.0, 0.004), mapped(&ellipsoid(288), view, 1.0, 0.004));
            assert_eq!((coarse.w, coarse.rows), (fine.w, fine.rows));
            let (mut compared, mut worst) = (0, 0.0f64);
            for (p, q) in coarse.px.iter().zip(&fine.px) {
                let (Some(p), Some(q)) = (p, q) else { continue };
                let n = [p.at[0] / 0.0225, (p.at[1] - 0.5) / 0.16, p.at[2] / 0.01];
                if dot(n, view.toward()) < 0.5 * dot(n, n).sqrt() {
                    continue;
                }
                for k in 0..4 {
                    if let (Some(x), Some(y)) = (p.value(k), q.value(k)) {
                        worst = worst.max((x - y).abs());
                        compared += 1;
                    }
                }
            }
            assert!(worst < 1.0 && compared > 20_000, "{}: {worst} over {compared}", view.name());
            let (rc, rf) = (row_values(&coarse), row_values(&fine));
            let (mut rows, mut worst_row) = (0, 0.0f64);
            for (x, y) in rc.iter().zip(&rf) {
                for k in 0..4 {
                    if let (Some(x), Some(y)) = (x[k], y[k]) {
                        worst_row = worst_row.max((x - y).abs());
                        rows += 1;
                    }
                }
            }
            assert!(worst_row < 1.0 && rows > 600, "{}: rows differ by {worst_row} over {rows}", view.name());
        }
    }

    #[test]
    fn a_figure_turned_to_face_the_other_way_reads_front_as_back() {
        let fig = lumpy(96);
        let turned = Figure { positions: fig.positions.iter().map(|&[x, y, z]| [-x, y, -z]).collect(), tris: fig.tris.clone() };
        for (a, b) in [(View::Front, View::Back), (View::Back, View::Front)] {
            let (m, t) = (mapped(&fig, a, 1.0, 0.004), mapped(&turned, b, 1.0, 0.004));
            assert_eq!((m.w, m.rows), (t.w, t.rows));
            let (rm, rt) = (row_values(&m), row_values(&t));
            let mut differ = 0;
            for (x, y) in rm.iter().zip(&rt) {
                for k in 0..4 {
                    match (x[k], y[k]) {
                        (Some(x), Some(y)) => assert!((x - y).abs() < 1e-6, "{x} {y}"),
                        (x, y) => assert_eq!(x.is_some(), y.is_some()),
                    }
                }
            }
            // And it is not the same as the figure's own other side: the bump is on one side only.
            let other = row_values(&mapped(&fig, b, 1.0, 0.004));
            for (x, y) in rm.iter().zip(&other) {
                differ += (0..4).filter(|&k| matches!((x[k], y[k]), (Some(x), Some(y)) if (x - y).abs() > 0.5)).count();
            }
            assert!(differ > 5, "front and back of a lumpy figure differ: {differ}");
        }
    }

    #[test]
    fn the_scale_is_a_fraction_of_stature_and_finer_for_a_short_range() {
        assert_eq!(default_scale(Span::WHOLE), 0.004);
        assert_eq!(default_scale(Span { from: 0.84, to: 1.0 }), 0.002);
        assert_eq!(default_scale(Span { from: 0.5, to: 0.75 }), 0.004, "a quarter is not less than a quarter");
        assert_eq!(rows_of(Span::WHOLE, 0.004), 500);
        assert_eq!(rows_of(Span { from: 0.84, to: 1.0 }, 0.002), 160);
        // The same sphere on a figure twice as tall turns twice as far in L.
        let mut fig = Figure::default();
        sphere(&mut fig, [0.0, 1.0, 0.0], 0.2, 96);
        let middle = |stature: f64| {
            let m = mapped(&fig, View::Front, stature, 0.004);
            let j = (0..m.rows).min_by(|&a, &b| (m.h(a) * stature - 1.0).abs().total_cmp(&(m.h(b) * stature - 1.0).abs())).unwrap();
            m.get(j, m.w / 2).and_then(|p| p.value(3)).unwrap()
        };
        let (one, two) = (middle(2.0), middle(4.0));
        assert!((two / one - 2.0).abs() < 0.05, "{one} {two}");
    }

    #[test]
    fn the_percentile_is_the_nearest_rank() {
        let mut v: Vec<f64> = (1..=200).map(f64::from).collect();
        v[199] = 1000.0;
        assert_eq!(percentile(&mut v, 0.99), Some(198.0));
        assert_eq!(percentile(&mut [5.0], 0.99), Some(5.0));
        assert_eq!(percentile(&mut [], 0.99), None);
        let mut few = [3.0, 1.0, 2.0];
        assert_eq!(percentile(&mut few, 0.5), Some(2.0));
    }

    #[test]
    fn the_envelope_takes_the_references_rows_within_the_slack_in_height() {
        let row = |v: f64| [Some(v), Some(0.0), None, Some(v)];
        let ours: Vec<[Option<f64>; 4]> = (0..10).map(|i| row(if i == 5 { 20.0 } else { 1.0 })).collect();
        // The reference has its crease two rows higher, and is smoother elsewhere.
        let r: Vec<[Option<f64>; 4]> = (0..10).map(|i| row(if i == 7 { 20.0 } else { 0.5 })).collect();
        let env = envelope(&ours, std::slice::from_ref(&r), 2);
        assert_eq!(env[5][0].outside, Some(0.0), "{:?}", env[5][0]);
        assert_eq!((env[5][0].least, env[5][0].greatest, env[5][0].n), (Some(0.5), Some(20.0), 1));
        assert_eq!(env[2][0].outside, Some(0.5), "{:?}", env[2][0]);
        assert_eq!(env[5][2].outside, None);
        let tight = envelope(&ours, &[r], 1);
        assert_eq!(tight[5][0].outside, Some(19.5));
        assert_eq!(slack_rows(Slack::DEFAULT, 0.002), 2);
        assert_eq!(slack_rows(Slack::DEFAULT, 0.001), 5);
    }

    /// A map of the front view drawn by hand: row by row from the lowest, each pixel a groove
    /// across of the degrees given (`None`: nothing there), at `x` from the midline by its column.
    pub fn grid(rows: &[Vec<Option<f64>>]) -> Map {
        let w = rows[0].len();
        let (step, stature) = (0.002, 1.0);
        let mut px = Vec::new();
        for (j, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                let x = (c as f64 + 0.5 - w as f64 * 0.5) * step;
                let u = (x.abs() / (w as f64 * 0.5 * step)).clamp(0.0, 1.0);
                px.push(v.map(|deg| Px {
                    at: [x, 0.5 + j as f64 * step, 0.0],
                    h: 0.5 + (j as f64 + 0.5) * step,
                    u,
                    along: Some(Turn::Turned { deg: 0.0, ridge: true }),
                    across: Some(Turn::Turned { deg, ridge: false }),
                    seen: true,
                }));
            }
        }
        Map { view: View::Front, w, rows: rows.len(), from: 0.5, step, l: 2.0 * step, stature, px, front_left: false }
    }

    #[test]
    fn a_place_is_ranked_by_its_size_and_one_under_four_pixels_is_a_speck() {
        // A long weak band (36 pixels 5 deg past), a short strong spike (2 pixels at 80 deg,
        // a speck), and a small strong place (4 pixels at 30 deg) that is listed.
        let mut rows = vec![vec![Some(0.0); 40]; 9];
        for c in 2..38 {
            rows[1][c] = Some(5.0);
        }
        rows[4][30] = Some(80.0);
        rows[4][31] = Some(80.0);
        for (j, c) in [(7, 5), (7, 6), (8, 5), (8, 6)] {
            rows[j][c] = Some(30.0);
        }
        let m = grid(&rows);
        let all = places(&m, &excess(&m, &[], Slack::DEFAULT), 3.0);
        assert_eq!(all.len(), 3, "{all:?}");
        // A pixel 2 mm square: 0.04 cm2.
        let cm2 = 0.04;
        assert!((pixel_cm2(&m) - cm2).abs() < 1e-12);
        // Sizes 7.2 (the band), 6.4 (the spike) and 4.8: ranked by the worst pixel the order would
        // be the spike, the small place and the band.
        assert_eq!((all[0].pixels, all[1].pixels, all[2].pixels), (36, 2, 4), "the largest first: {all:?}");
        assert!((all[0].size - 36.0 * 5.0 * cm2).abs() < 1e-9 && (all[2].size - 4.0 * 30.0 * cm2).abs() < 1e-9, "{all:?}");
        let (listed, specks) = without_specks(all);
        assert_eq!(listed.iter().map(|p| p.pixels).collect::<Vec<_>>(), [36, 4]);
        assert_eq!(specks.count, 1);
        assert!((specks.size - 2.0 * 80.0 * cm2).abs() < 1e-9, "{specks:?}");
    }

    #[test]
    fn the_front_folds_a_place_and_its_mirror_into_one_line_and_says_when_one_side_has_it_alone() {
        // Columns 0 to 19 lie at x < 0 (the figure's right), 20 to 39 at x > 0 (its left).
        let mut rows = vec![vec![Some(0.0); 40]; 10];
        for c in 5..11 {
            rows[2][c] = Some(10.0);
            rows[2][39 - c] = Some(10.0);
        }
        for c in 25..31 {
            rows[6][c] = Some(6.0);
        }
        for c in 18..22 {
            rows[8][c] = Some(20.0);
        }
        let m = grid(&rows);
        let found = places(&m, &excess(&m, &[], Slack::DEFAULT), 3.0);
        assert_eq!(found.len(), 4, "{found:?}");
        let folded = fold(found, Slack::DEFAULT);
        let said: Vec<(Side, usize)> = folded.iter().map(|p| (p.side, p.pixels)).collect();
        assert_eq!(said, [(Side::Both, 12), (Side::Middle, 4), (Side::Left, 6)], "{folded:?}");
        let cm2 = pixel_cm2(&m);
        assert!((folded[0].size - 12.0 * 10.0 * cm2).abs() < 1e-9);
        let [l, r] = folded[0].sides().unwrap();
        assert!((l - 6.0 * 10.0 * cm2).abs() < 1e-9 && (r - l).abs() < 1e-9, "{l} {r}");
        assert!(place_line(0, &folded[0], &tenths(Span::WHOLE)).contains("both sides (left 2.40, right 2.40)"));
        assert!(place_line(2, &folded[2], &tenths(Span::WHOLE)).contains("the figure's left only"));
        // The same place moved past the slack in height on one side is two places, one side each.
        let mut apart = vec![vec![Some(0.0); 40]; 10];
        for c in 5..11 {
            apart[1][c] = Some(10.0);
            apart[9][39 - c] = Some(10.0);
        }
        let m = grid(&apart);
        let two = fold(places(&m, &excess(&m, &[], Slack::DEFAULT), 3.0), Slack { h: 0.005, u: 0.1 });
        assert_eq!(two.iter().map(|p| p.side).collect::<Vec<_>>(), [Side::Right, Side::Left], "{two:?}");
    }

    #[test]
    fn the_total_is_the_sum_of_the_places_and_the_floor_reads_each_reference_against_the_others() {
        let notch = |deg: f64| mapped(&notched(deg, 0.08, 0.001, 0.15, 0.001), View::Front, 1.0, 0.004);
        let refs = vec![notch(30.0), notch(15.0), notch(5.0)];
        let views = vec![measure(notch(40.0), refs.clone(), Slack::DEFAULT, 3.0)];
        let total = views[0].total();
        assert!(total > 0.0 && (total - views[0].places.iter().map(|p| p.size).sum::<f64>()).abs() < 1e-9);
        let labels = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let lines = total_lines(&views, &labels);
        assert!(lines[0].starts_with(&format!("TURNING TOTAL, OURS: {total:.2} deg cm2 past the references' greatest in {} places, 0.00 deg cm2 short", views[0].places.len())), "{lines:?}");
        // The deepest reference is past the other two; the others are within the deepest.
        let floors = floors(&views);
        let alone = measure(notch(30.0), vec![notch(15.0), notch(5.0)], Slack::DEFAULT, 3.0);
        assert!(alone.total() > 0.0 && alone.lack_total() == 0.0);
        assert_eq!(floors.iter().map(|f| f[0]).collect::<Vec<_>>(), [alone.total(), 0.0, 0.0]);
        // Short: the shallowest is short of the other two, the deepest of neither.
        let shallow = measure(notch(5.0), vec![notch(30.0), notch(15.0)], Slack::DEFAULT, 3.0).lack_total();
        let middle = measure(notch(15.0), vec![notch(30.0), notch(5.0)], Slack::DEFAULT, 3.0).lack_total();
        assert!(shallow > 0.0);
        assert_eq!(floors.iter().map(|f| f[1]).collect::<Vec<_>>(), [0.0, middle, shallow]);
        assert_eq!(
            lines[1],
            format!("FLOOR (each reference's totals against the other 2, as ours is against all 3): a past {:.2}, short 0.00; b past 0.00, short {middle:.2}; c past 0.00, short {shallow:.2}", alone.total())
        );
        // One reference: no floor.
        assert_eq!(total_lines(&[measure(notch(40.0), vec![notch(30.0)], Slack::DEFAULT, 3.0)], &labels[..1]).len(), 1);
    }

    #[test]
    fn a_lack_is_where_every_reference_turns_more_near_the_place_than_ours_does() {
        let notch = |deg: f64, dx: f64| mapped(&notched(deg, 0.08, dx, 0.15, 0.001), View::Front, 1.0, 0.004);
        // Ours a notch of 15 deg (its bottom 30 in L), the references' of 30 and 40 (60 and 80):
        // short of the least of them, 60, by 30.
        let m = measure(notch(15.0, 0.001), vec![notch(30.0, 0.001), notch(40.0, 0.001)], Slack::DEFAULT, 3.0);
        let first = m.lacks[0];
        assert_eq!((KINDS[first.kind], first.which), ("groove_across", Which::Lack), "{first:?}");
        assert!((first.over - 30.0).abs() < 1e-6 && (first.refs.unwrap() - 60.0).abs() < 1e-6 && (first.ours - 30.0).abs() < 1e-6, "{first:?}");
        assert!(m.lack_total() > 0.0 && m.places.is_empty(), "{:?}", m.places);
        // The total: the degrees short over every pixel, of every kind, short by more than the
        // limit (the bottom's groove and the two lips' ridges; no specks here).
        assert_eq!(m.lack_specks.count, 0);
        let px = pixel_cm2(&m.ours);
        let want: f64 = m.excess.iter().flat_map(|e| e.iter().flatten().copied()).map(under).filter(|&d| d > 3.0).sum::<f64>() * px;
        assert!(m.lacks.iter().any(|p| KINDS[p.kind] == "ridge_across"), "the lips: {:?}", m.lacks);
        assert!((m.lack_total() - want).abs() < 1e-9 * want.max(1.0), "{} {want}", m.lack_total());
        // The deepest is short of nothing.
        let deep = measure(notch(40.0, 0.001), vec![notch(30.0, 0.001), notch(15.0, 0.001)], Slack::DEFAULT, 3.0);
        assert!(deep.lacks.is_empty(), "{:?}", deep.lacks);
        // Ours with the same crease two pixels aside, within the slack: not short (ours' greatest
        // near the place is read, not ours at the pixel beside the crease).
        let aside = measure(notch(30.0, 0.005), vec![notch(30.0, 0.001), notch(30.0, 0.001)], Slack::DEFAULT, 3.0);
        assert!(aside.lacks.is_empty(), "{:?}", aside.lacks);
        // With no reference there is nothing to be short of.
        assert!(measure(notch(15.0, 0.001), Vec::new(), Slack::DEFAULT, 3.0).lacks.is_empty());
    }

    #[test]
    fn a_map_is_split_into_the_bodys_pixels_and_the_arms_each_with_its_own_outline() {
        // 40 columns of 2 mm from x -0.04; the body spans x -0.01 to 0.01 (columns 15 to 24), the
        // row above has no span (all the body's), the one below only the right half.
        let m = grid(&vec![vec![Some(0.0); 40]; 3]);
        let spans = vec![vec![[0.0, 0.03]], vec![[-0.01, 0.01]], vec![]];
        let (body, arms) = split(&m, &spans, 0.0);
        let count = |m: &Map, j: usize| (0..m.w).filter(|&c| m.get(j, c).is_some()).count();
        assert_eq!((count(&body, 0), count(&arms, 0)), (15, 25));
        assert_eq!((count(&body, 1), count(&arms, 1)), (10, 30));
        assert_eq!((count(&body, 2), count(&arms, 2)), (40, 0), "a row with no span is the body's");
        // u across the body's own outline: 1 at its outer edge (column 24), not the arms'.
        assert!((body.get(1, 24).unwrap().u - 1.0).abs() < 1e-12 && (body.get(1, 15).unwrap().u - 1.0).abs() < 1e-12);
        assert!(m.get(1, 24).unwrap().u < 0.3, "{}", m.get(1, 24).unwrap().u);
        assert!((arms.get(1, 39).unwrap().u - 1.0).abs() < 1e-12);
        // A tolerance of a pixel takes in the column beside a span.
        let (wide, _) = split(&m, &spans, 0.002);
        assert_eq!(count(&wide, 1), 12);
    }

    #[test]
    fn a_reference_with_the_same_crease_within_the_slack_takes_it_away() {
        let ours = mapped(&notched(30.0, 0.08, 0.001, 0.15, 0.001), View::Front, 1.0, 0.004);
        let same = mapped(&notched(30.0, 0.08, 0.001, 0.15, 0.001), View::Front, 1.0, 0.004);
        let shallow = mapped(&notched(15.0, 0.08, 0.001, 0.15, 0.001), View::Front, 1.0, 0.004);
        assert!(places(&ours, &excess(&ours, &[&same], Slack::DEFAULT), 8.0).is_empty());
        // The shallow notch's bottom turns 30 deg and its lips about 15: ours is past it by 30 at
        // the bottom and by about 14 at each lip.
        let p = places(&ours, &excess(&ours, &[&shallow], Slack::DEFAULT), 8.0);
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(KINDS[p[0].kind] == "groove_across" && (p[0].over - 30.0).abs() < 1e-6 && (p[0].refs.unwrap() - 30.0).abs() < 1e-6, "{:?}", p[0]);
        assert!(p[1..].iter().all(|q| KINDS[q.kind] == "ridge_across" && (q.over - (notch_lip(30.0) - notch_lip(15.0))).abs() < 1e-6), "{p:?}");
        // A crease of the reference's 0.03 of u away is the same place; a slack in u of 0.01 is not.
        let moved = mapped(&notched(30.0, 0.08, 0.001 + 0.0045, 0.15, 0.001), View::Front, 1.0, 0.004);
        assert!(places(&ours, &excess(&ours, &[&moved], Slack::DEFAULT), 8.0).is_empty());
        assert!(!places(&ours, &excess(&ours, &[&moved], Slack { h: 0.005, u: 0.01 }), 8.0).is_empty());
    }
}
