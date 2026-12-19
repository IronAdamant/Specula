//! The envelope drawn (FORM_MEND 1, "The envelope", `envelope.png`): two graphs a person reads
//! at a glance, height upward and one scale on both axes, so that a body's outline is drawn
//! true. The front outline (half the trunk's width either side of the midline, each leg's inner
//! and outer edge, half the whole width) and the side outline (the trunk's front and back, each
//! leg's front and back). The references' range is a shaded band, each reference its own thin
//! line inside it, ours a strong line with its rows outside the band marked.
//!
//! Drawn on the CPU with the tool's own lettering; no dependency.

use super::involucrum::{self, Region, Row};
use super::littera;
use super::sectio::Span;

/// Pixels for the whole stature, on both axes.
pub const PX_PER_STATURE: f64 = 900.0;
/// Each pixel is drawn as `SS × SS` samples.
pub(super) const SS: usize = 2;
/// The widest a graph reaches each way from its zero, fraction of stature (the picture's
/// ceiling: anything past it is clipped at the edge).
const REACH: f64 = 0.6;
/// The most references one graph draws (each its own colour).
pub const MAX_REFS: usize = 6;

const WHITE: [u8; 3] = [255, 255, 255];
const INK: [u8; 3] = [25, 25, 25];
const INK_2: [u8; 3] = [102, 102, 102];
const GRID: [u8; 3] = [232, 232, 232];
const GRID_TENTH: [u8; 3] = [205, 205, 205];
const ZERO: [u8; 3] = [150, 150, 150];
const BAND: [u8; 3] = [140, 165, 195];
const BAND_ALPHA: f64 = 0.38;
const OURS: [u8; 3] = [25, 25, 25];
const ARMS_INK: [u8; 3] = [110, 110, 110];
const OUT: [u8; 3] = [220, 60, 61];
/// The references' colours, in order (a validated categorical order: blue, orange, aqua, yellow,
/// magenta, green).
const REF_INK: [[u8; 3]; MAX_REFS] = [[37, 125, 224], [244, 114, 48], [0, 184, 148], [242, 166, 0], [238, 127, 172], [0, 138, 23]];

/// One line of a graph: its value at a row, and whether it depends on where the arms hang.
struct Trace {
    f: fn(&Row) -> Option<f64>,
    arms: bool,
}

fn half(v: Option<f64>, sign: f64) -> Option<f64> {
    v.map(|w| sign * w * 0.5)
}
fn edge(mid: Option<f64>, w: Option<f64>, sign: f64) -> Option<f64> {
    Some(mid? + sign * w? * 0.5)
}

/// The front outline: +x is the figure's left, as a picture from the front shows it.
const FRONT: [Trace; 8] = [
    Trace { f: |r| half(r[1], -1.0), arms: false },
    Trace { f: |r| half(r[1], 1.0), arms: false },
    Trace { f: |r| edge(r[10], r[5], -1.0), arms: false },
    Trace { f: |r| edge(r[10], r[5], 1.0), arms: false },
    Trace { f: |r| edge(r[11], r[7], -1.0), arms: false },
    Trace { f: |r| edge(r[11], r[7], 1.0), arms: false },
    Trace { f: |r| half(r[0], -1.0), arms: true },
    Trace { f: |r| half(r[0], 1.0), arms: true },
];

/// The side outline: +z is forward, as a picture from the figure's right shows it.
const SIDE: [Trace; 6] = [
    Trace { f: |r| r[3], arms: false },
    Trace { f: |r| r[4], arms: false },
    Trace { f: |r| r[12], arms: false },
    Trace { f: |r| r[13], arms: false },
    Trace { f: |r| r[14], arms: false },
    Trace { f: |r| r[15], arms: false },
];

/// How full the trunk's and each leg's section is.
const FULL: [Trace; 3] = [Trace { f: |r| r[16], arms: false }, Trace { f: |r| r[18], arms: false }, Trace { f: |r| r[20], arms: false }];

/// Where the trunk's and each leg's section is widest, back (0) to front (1).
const WIDEST: [Trace; 3] = [Trace { f: |r| r[17], arms: false }, Trace { f: |r| r[19], arms: false }, Trace { f: |r| r[21], arms: false }];

/// The shape panels' ranges and pixels for one unit: how full, 0.4 to 1.4; where widest, 0 to 1.
const FULL_RANGE: (f64, f64) = (0.4, 1.4);
const WIDEST_RANGE: (f64, f64) = (0.0, 1.0);
const SHAPE_PX: f64 = 260.0;
/// How far a shape line may move from one hundredth to the next and still be one line.
const SHAPE_JUMP: f64 = 0.25;

/// A picture being drawn at `SS` samples a pixel.
pub(super) struct Canvas {
    w: usize,
    h: usize,
    rgb: Vec<[f64; 3]>,
}

fn f3(c: [u8; 3]) -> [f64; 3] {
    c.map(|v| f64::from(v) / 255.0)
}

impl Canvas {
    pub(super) fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, rgb: vec![f3(WHITE); w * h] }
    }
    fn blend(&mut self, x: i64, y: i64, c: [u8; 3], a: f64) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let p = &mut self.rgb[y as usize * self.w + x as usize];
        let c = f3(c);
        for k in 0..3 {
            p[k] = p[k] * (1.0 - a) + c[k] * a;
        }
    }
    fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, c: [u8; 3], a: f64) {
        for y in y0.round() as i64..y1.round() as i64 {
            for x in x0.round() as i64..x1.round() as i64 {
                self.blend(x, y, c, a);
            }
        }
    }
    /// A round dab of radius `r` at `(x, y)`, opaque (so dabs that overlap make no darker spot).
    pub(super) fn dab(&mut self, x: f64, y: f64, r: f64, c: [u8; 3]) {
        let (x0, x1, y0, y1) = ((x - r).floor() as i64, (x + r).ceil() as i64, (y - r).floor() as i64, (y + r).ceil() as i64);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (dx, dy) = (px as f64 + 0.5 - x, py as f64 + 0.5 - y);
                if dx * dx + dy * dy <= r * r && px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h {
                    self.rgb[py as usize * self.w + px as usize] = f3(c);
                }
            }
        }
    }
    /// A polyline `width` samples wide; dashed (`dash` samples on, as many off) when asked.
    pub(super) fn line(&mut self, pts: &[[f64; 2]], width: f64, c: [u8; 3], dash: Option<f64>) {
        let mut run = 0.0;
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let steps = (len * 2.0).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let t = s as f64 / steps as f64;
                let on = dash.is_none_or(|d| ((run + t * len) / d).floor() as i64 % 2 == 0);
                if on {
                    self.dab(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), width * 0.5, c);
                }
            }
            run += len;
        }
        if pts.len() == 1 {
            self.dab(pts[0][0], pts[0][1], width * 0.5, c);
        }
    }
    /// The picture at one sample a pixel.
    pub(super) fn down(&self) -> (Vec<u8>, usize, usize) {
        let (w, h) = (self.w / SS, self.h / SS);
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0.0; 3];
                for sy in 0..SS {
                    for sx in 0..SS {
                        let p = self.rgb[(y * SS + sy) * self.w + x * SS + sx];
                        for k in 0..3 {
                            acc[k] += p[k];
                        }
                    }
                }
                let o = (y * w + x) * 4;
                for k in 0..3 {
                    out[o + k] = (acc[k] / (SS * SS) as f64).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
                }
                out[o + 3] = 255;
            }
        }
        (out, w, h)
    }
}

/// What a graph is drawn from.
pub struct Plot<'a> {
    pub title: String,
    pub ours_label: String,
    pub ours: &'a [Row],
    pub refs: &'a [(String, Vec<Row>)],
    pub regions: &'a [Region],
    /// What the side graph's zero is: each figure's own axis, or the ankles' vertical.
    pub side_zero: &'static str,
    /// Each figure's forward lean, said under the side graph.
    pub leans: String,
    /// The heights the rows are at (the graph's height axis runs over it).
    pub span: Span,
}

/// The most the two outline graphs together may be wide, pixels: a range drawn at one scale both
/// ways whose outlines would be wider than this is drawn smaller, still at one scale.
const OUTLINES_MAX_W: f64 = 1800.0;

/// One graph's place on the picture (final pixels), its range of values and its scale.
struct Frame {
    x0: f64,
    lo: f64,
    hi: f64,
    /// Pixels for one unit of its values.
    scale: f64,
    /// The value its darker line marks (0 for the outlines; 1, an ellipse, for how full; 0.5,
    /// the middle, for where widest).
    zero: f64,
    /// A faint line every `grid`, a darker one and a label every `label`.
    grid: f64,
    label: f64,
    /// How far a line may move from one hundredth to the next and still be one line.
    jump: f64,
    traces: &'static [Trace],
    heads: [&'static str; 3],
}

impl Frame {
    fn width(&self) -> f64 {
        (self.hi - self.lo) * self.scale
    }
    fn px(&self, v: f64) -> f64 {
        self.x0 + (v.clamp(self.lo, self.hi) - self.lo) * self.scale
    }
    fn end(&self) -> f64 {
        self.x0 + self.width()
    }
}

const TEXT: usize = 2;
const CH: usize = 6 * TEXT;
const MARGIN: f64 = 20.0;
const AXIS: f64 = 52.0;
const GAP: f64 = 40.0;
const REGION_COL: f64 = 130.0;

/// The range a graph's traces span over every model, widened a little and to twentieths.
fn range(traces: &[Trace], models: &[&[Row]], symmetric: bool) -> (f64, f64) {
    let vals = models.iter().flat_map(|m| m.iter()).flat_map(|r| traces.iter().filter_map(move |t| (t.f)(r)));
    let (mut lo, mut hi) = vals.fold((0.0f64, 0.0f64), |(l, h), v| (l.min(v), h.max(v)));
    if symmetric {
        hi = hi.max(-lo);
        lo = -hi;
    }
    let lo = ((lo - 0.02) / 0.05).floor() * 0.05;
    let hi = ((hi + 0.02) / 0.05).ceil() * 0.05;
    (lo.max(-REACH), hi.min(REACH))
}

/// The envelope's picture: RGBA, width, height, and how many of ours' rows lie outside on each
/// graph (front, side, how full, where widest).
pub fn draw(p: &Plot) -> (Vec<u8>, usize, usize, [usize; 4]) {
    let models: Vec<&[Row]> = std::iter::once(p.ours).chain(p.refs.iter().map(|(_, r)| r.as_slice())).collect();
    // For a range, the whole width (the arms) does not size the front graph: it is drawn where it
    // falls inside it.
    let (flo, fhi) = range(if p.span.is_whole() { &FRONT[..] } else { &FRONT[..6] }, &models, true);
    let (slo, shi) = range(&SIDE, &models, false);
    let (h0, h1) = (p.span.from, p.span.to);
    // One scale both ways on the outlines: the heights shown fill the graph's height.
    let k = if p.span.is_whole() { PX_PER_STATURE } else { (PX_PER_STATURE / (h1 - h0)).min(OUTLINES_MAX_W / ((fhi - flo) + (shi - slo))) };
    let pxh = k * (h1 - h0);
    let lh = littera::line_height(TEXT) as f64;
    let front = Frame {
        x0: MARGIN + AXIS,
        lo: flo,
        hi: fhi,
        scale: k,
        zero: 0.0,
        grid: if p.span.is_whole() { 0.05 } else { 0.01 },
        label: if p.span.is_whole() { 0.1 } else { 0.05 },
        jump: JUMP,
        traces: &FRONT,
        heads: ["FRONT, AS SEEN FROM THE FRONT", "HALF THE TRUNK EITHER SIDE; LEGS'", "INNER AND OUTER EDGES; WHOLE WIDTH"],
    };
    let side = Frame {
        x0: front.end() + GAP + AXIS,
        lo: slo,
        hi: shi,
        scale: k,
        zero: 0.0,
        grid: if p.span.is_whole() { 0.05 } else { 0.01 },
        label: if p.span.is_whole() { 0.1 } else { 0.05 },
        jump: JUMP,
        traces: &SIDE,
        heads: ["SIDE, AS SEEN FROM ITS RIGHT", "TRUNK'S FRONT AND BACK;", "EACH LEG'S FRONT AND BACK"],
    };
    let full = Frame {
        x0: side.end() + REGION_COL + AXIS,
        lo: FULL_RANGE.0,
        hi: FULL_RANGE.1,
        scale: SHAPE_PX,
        zero: 1.0,
        grid: 0.1,
        label: 0.2,
        jump: SHAPE_JUMP,
        traces: &FULL,
        heads: ["HOW FULL", "AREA / ITS ELLIPSE'S", "1 ELLIPSE, 1.27 BOX"],
    };
    let widest = Frame {
        x0: full.end() + GAP + AXIS,
        lo: WIDEST_RANGE.0,
        hi: WIDEST_RANGE.1,
        scale: SHAPE_PX,
        zero: 0.5,
        grid: 0.1,
        label: 0.2,
        jump: SHAPE_JUMP,
        traces: &WIDEST,
        heads: ["WHERE WIDEST", "0 BACK, 1 FRONT", "TRUNK AND EACH LEG"],
    };
    let frames = [&front, &side, &full, &widest];
    let width = (widest.end() + MARGIN + 10.0).ceil() as usize;
    let cols = ((width as f64 - 2.0 * MARGIN) as usize) / CH;
    let title = littera::wrap(&p.title, cols);
    let heads_y = MARGIN + title.len() as f64 * lh + 10.0;
    let top = heads_y + 3.0 * lh + 14.0;
    let bottom = top + pxh;
    let legend = legend(p, k);
    let legend_lines: usize = legend.iter().map(|(_, t)| littera::wrap(t, cols.saturating_sub(5)).len()).sum();
    let height = (bottom + 30.0 + lh + 16.0 + legend_lines as f64 * lh + MARGIN).ceil() as usize;

    let s = SS as f64;
    let mut cv = Canvas::new(width * SS, height * SS);
    let y_at = |h: f64| top + (h1 - h) / (h1 - h0) * pxh;
    let y_of = |h: f64| y_at(h) * s;
    // The heights' grid: every twentieth of the range shown faint, every tenth darker.
    let tick = |i: usize| h0 + i as f64 * (h1 - h0) / 20.0;
    for g in frames {
        let (gx0, gx1) = (g.x0 * s, g.end() * s);
        for i in 0..=20 {
            let y = y_of(tick(i));
            cv.rect(gx0, y - 1.0, gx1, y + 1.0, if i % 2 == 0 { GRID_TENTH } else { GRID }, 1.0);
        }
        // Across: a faint line every `grid`, darker every `label`, the zero line darker still.
        let per = (g.label / g.grid).round() as i64;
        let mut v = (g.lo / g.grid).round() as i64;
        while v as f64 * g.grid <= g.hi + 1e-9 {
            let at = v as f64 * g.grid;
            let x = g.px(at) * s;
            let zero = (at - g.zero).abs() < 1e-9;
            let c = if zero { ZERO } else if v % per == 0 { GRID_TENTH } else { GRID };
            cv.rect(x - if zero { 2.0 } else { 1.0 }, y_of(h1), x + if zero { 2.0 } else { 1.0 }, y_of(h0), c, 1.0);
            v += 1;
        }
    }
    // The regions' limits, dotted across every graph (and into the side graph's labels).
    for r in p.regions.iter().skip(1) {
        let y = y_of(r.from);
        for g in frames {
            let mut x = g.x0 * s;
            let end = if std::ptr::eq(g, &side) { g.end() + REGION_COL * 0.3 } else { g.end() };
            while x < end * s {
                cv.rect(x, y - 1.0, x + 6.0, y + 1.0, INK_2, 0.55);
                x += 14.0;
            }
        }
    }
    let hs: Vec<f64> = p.span.fractions().collect();
    let mut outside = [0usize; 4];
    for (gi, g) in frames.into_iter().enumerate() {
        let traces = g.traces;
        // The references' band, each trace's on its own.
        for t in traces {
            let band: Vec<Option<(f64, f64)>> = (0..hs.len())
                .map(|i| match involucrum::band(p.refs.iter().map(|(_, r)| r.get(i).and_then(|row| (t.f)(row)))) {
                    (_, Some(lo), Some(hi)) => Some((lo, hi)),
                    _ => None,
                })
                .collect();
            for i in 0..hs.len().saturating_sub(1) {
                let (Some(a), Some(b)) = (band[i], band[i + 1]) else { continue };
                if (b.0 - a.0).abs() > g.jump || (b.1 - a.1).abs() > g.jump {
                    continue;
                }
                // A stretch past the graph's edge is not drawn (it would lie along the edge).
                if [a.0, a.1, b.0, b.1].iter().any(|&v| v < g.lo || v > g.hi) {
                    continue;
                }
                let (ya, yb) = (y_of(hs[i + 1]), y_of(hs[i]));
                for py in ya.ceil() as i64..yb.ceil() as i64 {
                    let u = (yb - (py as f64 + 0.5)) / (yb - ya);
                    let (lo, hi) = (a.0 + u * (b.0 - a.0), a.1 + u * (b.1 - a.1));
                    let (x0, x1) = (g.px(lo) * s, g.px(hi) * s);
                    for px in x0.floor() as i64..=(x1.ceil() as i64).max(x0.floor() as i64 + 1) {
                        cv.blend(px, py, BAND, if t.arms { BAND_ALPHA * 0.5 } else { BAND_ALPHA });
                    }
                }
            }
            // Each reference's own line, thin.
            for (ri, (_, rows)) in p.refs.iter().enumerate() {
                for run in runs(rows, t, &hs, g) {
                    let pts: Vec<[f64; 2]> = run.iter().map(|&(_, h, v)| [g.px(v) * s, y_of(h)]).collect();
                    cv.line(&pts, 1.6 * s, REF_INK[ri % MAX_REFS], t.arms.then_some(5.0 * s));
                }
            }
        }
        // Ours, strong; where a row lies outside the band, its stretch of the line is red. The
        // whole width (the arms) is drawn dashed and not marked: it says where the arms hang.
        for t in traces {
            let outside_at: Vec<bool> = (0..hs.len())
                .map(|i| {
                    let Some(v) = p.ours.get(i).and_then(|row| (t.f)(row)) else { return false };
                    match involucrum::band(p.refs.iter().map(|(_, r)| r.get(i).and_then(|row| (t.f)(row)))) {
                        (_, Some(lo), Some(hi)) => involucrum::outside(v, lo, hi) != 0.0,
                        _ => false,
                    }
                })
                .collect();
            for run in runs(p.ours, t, &hs, g) {
                let pts: Vec<[f64; 2]> = run.iter().map(|&(_, h, v)| [g.px(v) * s, y_of(h)]).collect();
                if t.arms {
                    cv.line(&pts, 2.2 * s, ARMS_INK, Some(7.0 * s));
                    continue;
                }
                cv.line(&pts, 3.4 * s, OURS, None);
                for (k, &(i, _, _)) in run.iter().enumerate() {
                    if !outside_at[i] {
                        continue;
                    }
                    outside[gi] += 1;
                    let mid = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                    let before = if k > 0 { mid(pts[k - 1], pts[k]) } else { pts[k] };
                    let after = if k + 1 < pts.len() { mid(pts[k], pts[k + 1]) } else { pts[k] };
                    cv.line(&[before, pts[k], after], 4.6 * s, OUT, None);
                }
            }
        }
    }
    // Legend swatches (drawn before the picture is brought down; their words after).
    let mut ly = bottom + 30.0 + lh + 16.0;
    let mut swatch_rows = Vec::new();
    for (sw, text) in &legend {
        let y = ly + 6.0;
        let (x0, x1) = (MARGIN * s, (MARGIN + 44.0) * s);
        match *sw {
            Swatch::Ours => cv.line(&[[x0, y * s], [x1, y * s]], 3.4 * s, OURS, None),
            Swatch::Ref(i) => cv.line(&[[x0, y * s], [x1, y * s]], 1.6 * s, REF_INK[i % MAX_REFS], None),
            Swatch::Band => cv.rect(x0, (y - 6.0) * s, x1, (y + 6.0) * s, BAND, BAND_ALPHA * 1.6),
            Swatch::Out => cv.line(&[[x0, y * s], [x1, y * s]], 4.6 * s, OUT, None),
            Swatch::Arms => cv.line(&[[x0, y * s], [x1, y * s]], 2.2 * s, ARMS_INK, Some(7.0 * s)),
            Swatch::None => {}
        }
        swatch_rows.push(ly);
        ly += littera::wrap(text, cols.saturating_sub(5)).len() as f64 * lh;
    }
    let (mut img, w, h) = cv.down();
    let mut text = |x: f64, y: f64, t: &str, c: [u8; 3]| littera::draw(&mut img, w, h, x.max(0.0) as usize, y.max(0.0) as usize, t, TEXT, c);
    let mut y = MARGIN;
    for line in &title {
        text(MARGIN, y, line, INK);
        y += lh;
    }
    for g in frames {
        for (i, l) in g.heads.iter().enumerate() {
            text(g.x0, heads_y + i as f64 * lh, l, if i == 0 { INK } else { INK_2 });
        }
        // Heights: a labelled tick every tenth of the range shown.
        for i in (0..=20).step_by(2) {
            let v = tick(i);
            let l = if p.span.is_whole() { format!("{v:.1}") } else { format!("{v:.3}") };
            text(g.x0 - 8.0 - (l.len() * CH) as f64, y_at(v) - 7.0, &l, INK_2);
        }
        let mut v = (g.lo / g.label).ceil() as i64;
        while v as f64 * g.label <= g.hi + 1e-9 {
            let l = if g.label < 0.1 { format!("{:.2}", v as f64 * g.label) } else { format!("{:.1}", v as f64 * g.label) };
            let l = if v == 0 { "0".to_owned() } else { l };
            text(g.px(v as f64 * g.label) - (l.len() * CH) as f64 * 0.5, bottom + 12.0, &l, INK_2);
            v += 1;
        }
    }
    text(front.x0, bottom + 34.0, "X: + IS THE FIGURE'S LEFT", INK_2);
    text(side.x0, bottom + 34.0, &format!("Z: + FORWARD; {}", p.side_zero), INK_2);
    text(full.x0, bottom + 34.0, "TRUNK, LEGS", INK_2);
    text(widest.x0, bottom + 34.0, "TRUNK, LEGS", INK_2);
    for r in p.regions {
        if r.to > r.from {
            text(side.end() + 10.0, y_at((r.from + r.to) * 0.5) - 7.0, &r.name.to_uppercase(), INK_2);
        }
    }
    for ((_, t), &ly) in legend.iter().zip(&swatch_rows) {
        for (i, line) in littera::wrap(t, cols.saturating_sub(5)).iter().enumerate() {
            text(MARGIN + 56.0, ly + i as f64 * lh, line, INK);
        }
    }
    (img, w, h, outside)
}

/// How far (fraction of stature) a line may move across from one hundredth to the next and still
/// be one outline: past it the run has changed (an arm joining the trunk at the armpit, the hands
/// ending), and the line is broken rather than drawn level across.
const JUMP: f64 = 0.04;

/// The rows where a trace has a value, in unbroken runs: `(row, h, value)`, broken also where it
/// jumps more than the frame's `jump`, and where it lies past the frame's edge (not drawn).
fn runs(rows: &[Row], t: &Trace, hs: &[f64], g: &Frame) -> Vec<Vec<(usize, f64, f64)>> {
    let mut out: Vec<Vec<(usize, f64, f64)>> = Vec::new();
    let mut cur: Vec<(usize, f64, f64)> = Vec::new();
    for (i, (row, &h)) in rows.iter().zip(hs).enumerate() {
        match (t.f)(row).filter(|v| (g.lo..=g.hi).contains(v)) {
            Some(v) => {
                if cur.last().is_some_and(|&(_, _, u)| (v - u).abs() > g.jump) {
                    out.push(std::mem::take(&mut cur));
                }
                cur.push((i, h, v));
            }
            None => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[derive(Clone, Copy)]
enum Swatch {
    Ours,
    Ref(usize),
    Band,
    Out,
    Arms,
    None,
}

fn legend(p: &Plot, k: f64) -> Vec<(Swatch, String)> {
    let mut v = vec![(Swatch::Ours, format!("OURS: {}", p.ours_label))];
    for (i, (name, _)) in p.refs.iter().enumerate() {
        v.push((Swatch::Ref(i), format!("REFERENCE {}: {name}", i + 1)));
    }
    v.push((
        Swatch::Band,
        if p.refs.len() == 1 {
            "ONE REFERENCE: THE BAND IS THAT ONE LINE, SO EVERY DIFFERENCE FROM IT IS OUTSIDE".to_owned()
        } else {
            format!("THE REFERENCES' RANGE: THE LEAST TO THE GREATEST OF THE {} AT EACH HUNDREDTH OF STATURE", p.refs.len())
        },
    ));
    v.push((Swatch::Out, "OURS WHERE IT LIES OUTSIDE THE RANGE (NOT MARKED ON THE WHOLE WIDTH, WHICH SAYS WHERE THE ARMS HANG)".to_owned()));
    v.push((Swatch::Arms, "HALF THE WHOLE WIDTH: IT TAKES IN THE ARMS AND HANDS, WHEREVER THEY HANG".to_owned()));
    v.push((
        Swatch::None,
        "HOW FULL AND WHERE WIDEST (NOT FRACTIONS OF STATURE): OF THE LARGEST LOOP IN THE TRUNK'S RUN AND IN EACH LEG'S. HOW FULL: ITS AREA OVER THE ELLIPSE OF ITS WIDTH AND DEPTH (1 AN ELLIPSE, 1.27 A BOX, 0.64 A DIAMOND). WHERE WIDEST: 0 ITS BACK, 1 ITS FRONT. THE TWO LEGS' LINES LIE ON EACH OTHER WHERE THE LEGS ARE ALIKE.".to_owned(),
    ));
    v.push((
        Swatch::None,
        format!(
            "ONE SCALE BOTH WAYS: {}; EVERY NUMBER IS A FRACTION OF THAT FIGURE'S OWN STATURE. DOTTED: THE REGIONS' LIMITS, FROM OUR BODY'S JOINTS{}.",
            if p.span.is_whole() { format!("THE WHOLE STATURE IS {PX_PER_STATURE:.0} PX") } else { format!("HEIGHTS {:.3} TO {:.3} OF STATURE, A TENTH OF STATURE IS {:.0} PX", p.span.from, p.span.to, k * 0.1) },
            if p.span.is_whole() { "" } else { " AND FACE" }
        ),
    ));
    v.push((
        Swatch::None,
        format!(
            "SIDE: {}. THE AXIS IS EACH FIGURE'S OWN LINE FROM ITS ANKLES' MIDDLE TO ITS HEAD'S, SO ITS LEAN IS LEFT OUT; WITH --FROM-ANKLES, THE VERTICAL THROUGH THE ANKLES. EACH FIGURE'S LEAN FORWARD: {}",
            p.side_zero, p.leans
        ),
    ));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_breaks_where_its_run_is_missing() {
        let hs: Vec<f64> = Span::WHOLE.fractions().collect();
        let mut rows = vec![[None; involucrum::N]; super::super::sectio::LEVELS];
        for (i, r) in rows.iter_mut().enumerate() {
            if !(40..50).contains(&i) {
                r[3] = Some(0.1);
            }
        }
        let r = runs(&rows, &SIDE[0], &hs, &side_frame());
        assert_eq!(r.iter().map(Vec::len).collect::<Vec<_>>(), [40, 50]);
        assert_eq!((r[1][0].0, r[1][0].1), (50, hs[50]));
        // A move across of more than JUMP between two hundredths is a change of run: broken.
        rows[70][3] = Some(0.1 + JUMP * 1.5);
        let r = runs(&rows, &SIDE[0], &hs, &side_frame());
        assert_eq!(r.iter().map(Vec::len).collect::<Vec<_>>(), [40, 20, 1, 29]);
        rows[70][3] = Some(0.1 + JUMP * 0.5);
        assert_eq!(runs(&rows, &SIDE[0], &hs, &side_frame()).len(), 2);
        // A point past the graph's edge is not drawn: the line breaks there.
        let narrow = Frame { hi: 0.11, ..side_frame() };
        assert_eq!(runs(&rows, &SIDE[0], &hs, &narrow).iter().map(Vec::len).collect::<Vec<_>>(), [40, 20, 29]);
    }

    fn side_frame() -> Frame {
        Frame { x0: 0.0, lo: -0.6, hi: 0.6, scale: 900.0, zero: 0.0, grid: 0.05, label: 0.1, jump: JUMP, traces: &SIDE, heads: ["", "", ""] }
    }

    #[test]
    fn the_shape_panels_read_the_shape_columns() {
        let mut r = [None; involucrum::N];
        for (k, v) in r.iter_mut().enumerate() {
            *v = Some(k as f64);
        }
        let got: Vec<Option<f64>> = FULL.iter().chain(&WIDEST).map(|t| (t.f)(&r)).collect();
        let want: Vec<Option<f64>> = ["trunk_full", "leg_r_full", "leg_l_full", "trunk_widest_at", "leg_r_widest_at", "leg_l_widest_at"]
            .iter()
            .map(|n| involucrum::COLUMNS.iter().position(|c| c == n).map(|k| k as f64))
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn the_front_outline_is_drawn_from_the_columns() {
        let mut r = [None; involucrum::N];
        r[1] = Some(0.25);
        r[5] = Some(0.125);
        r[10] = Some(-0.0625);
        assert_eq!(((FRONT[0].f)(&r), (FRONT[1].f)(&r)), (Some(-0.125), Some(0.125)));
        assert_eq!(((FRONT[2].f)(&r), (FRONT[3].f)(&r)), (Some(-0.125), Some(0.0)));
        assert_eq!((FRONT[4].f)(&r), None);
    }
}
