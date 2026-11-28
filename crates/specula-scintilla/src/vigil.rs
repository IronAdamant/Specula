//! Vigil: the flash watch's own measure (WCAG 2.3.1, three flashes or below), on any frames: the
//! engine's window and captures (`specula::flashwatch`, which feeds it pixels) and the measured
//! flash check of an effect (`crate::pictura`, which feeds it the effect's own particles drawn on
//! the CPU). One implementation, so the check at writing time and the watch on the final image
//! judge alike.
//!
//! **What it measures.** Each texel of a half-resolution state (a 2x2 block of pixels) keeps its
//! luminance and red value at their last extreme and the direction it was moving, and makes a
//! *transition* when it moves back from an extreme:
//!
//! - **general:** relative luminance by at least 0.1, with the darker side under 0.8;
//! - **red:** `(R - G - B) x 320` (negatives as 0; R, G, B linear) by more than 20, while
//!   saturated red (`R / (R + G + B) >= 0.8`).
//!
//! The image is then cut into cells 32 pixels across ([`CELL`]; partial at odd edges). Each
//! cell's mean luminance and red value (every pixel weighted exactly once) are watched the same
//! way, so a uniform strobe counts; and each cell counts a **pattern transition** in a frame where
//! at least a quarter of its pixels made one, so fine patterns that average out count too. A
//! flash is a pair of transitions; a cell *fails* with more than three flashes in the last
//! second. The frame fails when the failing cells together cover the threshold's area: a quarter
//! of a 10 degree field, which on the 1024 x 768 screen WCAG assumes is 341 x 256 pixels, so
//! about 2.8% of the viewport (scaled to it).

use specula_core::{dmath, Json};
use std::collections::VecDeque;

/// Seconds a count looks back.
pub const WINDOW_S: f64 = 1.0;
/// Transitions kept per cell and kind (more than enough to see over three flashes a second).
const KEEP: usize = 16;
/// The threshold's area as a share of the viewport: a quarter of 341 × 256 on 1024 × 768.
pub const AREA: f32 = 0.25 * (341.0 * 256.0) / (1024.0 * 768.0);
/// Pixels across one block of the window's readback, and one cell.
pub const BLOCK: u32 = 8;
pub const CELL: u32 = 32;
/// A cell makes a pattern transition when at least this share of its pixels made one.
pub const PATTERN_SHARE: f32 = 0.25;

/// What the watch does with a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    /// Report it (perf_frame, vfx_info, sight packets, an event).
    Warn,
    /// Reserved: dim what flashes (M6, for shipped games).
    Protect,
}

/// A frame's cells: mean relative luminance and red value, and the share of their pixels that
/// made a transition (general, red).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cells {
    pub width: u32,
    pub height: u32,
    pub lum: Vec<f32>,
    /// `(R − G − B)` while saturated red (× 320 is the WCAG red value), else 0.
    pub red: Vec<f32>,
    pub lum_events: Vec<f32>,
    pub red_events: Vec<f32>,
}

/// sRGB 8-bit to linear (a table; `dmath`, so the same bits everywhere).
pub fn linear(c: u8) -> f32 {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                dmath::pow((c + 0.055) / 1.055, 2.4)
            }
        })
    })[c as usize]
}

/// `(relative luminance, red value / 320)` of a linear colour (`shaders/flash.glsl`).
pub fn measure(r: f32, g: f32, b: f32) -> (f32, f32) {
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let sum = r + g + b;
    let red = if sum > 0.0 && r / sum >= 0.8 { (r - g - b).max(0.0) } else { 0.0 };
    (lum, red)
}

/// A half float's value.
pub fn half(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1f);
    let frac = f32::from(h & 0x3ff);
    sign * match exp {
        0 => frac * (1.0 / 1024.0) * (1.0 / 16384.0),
        31 => f32::INFINITY,
        e => (1.0 + frac / 1024.0) * f32::from_bits(((e - 15 + 127) as u32) << 23),
    }
}

impl Cells {
    fn reset(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let n = (width * height) as usize;
        for v in [&mut self.lum, &mut self.red, &mut self.lum_events, &mut self.red_events] {
            v.clear();
            v.resize(n, 0.0);
        }
    }

    /// Cells from the window's blocks (`shaders/flash_cells.frag`: per 8x8 block, its mean
    /// luminance and red value and its transition shares, each over its own pixels), each block
    /// weighted by its pixels: every pixel of the image counts exactly once in its cell.
    pub fn from_blocks(&mut self, halfs: &[u16], blocks: (u32, u32), extent: (u32, u32)) {
        let per = CELL / BLOCK;
        let (cw, ch) = (blocks.0.div_ceil(per), blocks.1.div_ceil(per));
        self.reset(cw, ch);
        let mut weight = vec![0.0f32; (cw * ch) as usize];
        for by in 0..blocks.1 {
            let rows = (extent.1 - (by * BLOCK).min(extent.1)).min(BLOCK);
            for bx in 0..blocks.0 {
                let cols = (extent.0 - (bx * BLOCK).min(extent.0)).min(BLOCK);
                let n = (rows * cols) as f32;
                let i = ((by * blocks.0 + bx) * 4) as usize;
                let Some(px) = halfs.get(i..i + 4) else { continue };
                let c = ((by / per) * cw + bx / per) as usize;
                self.lum[c] += half(px[0]) * n;
                self.red[c] += half(px[1]) * n;
                self.lum_events[c] += half(px[2]) * n;
                self.red_events[c] += half(px[3]) * n;
                weight[c] += n;
            }
        }
        self.normalise(&weight);
    }

    fn normalise(&mut self, weight: &[f32]) {
        for (i, w) in weight.iter().enumerate() {
            let k = 1.0 / w.max(1.0);
            self.lum[i] *= k;
            self.red[i] *= k;
            self.lum_events[i] *= k;
            self.red_events[i] *= k;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The per-texel state (the CPU mirror of `shaders/flash.glsl`, for captures)

/// A texel's state: luminance and red value at their last extremes and their directions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Texel {
    lum: f32,
    lum_dir: i8,
    red: f32,
    red_dir: i8,
    started: bool,
    /// The values it was last moved on to: the same again moves nothing (moving an extreme on to
    /// the value it already took is idempotent), so it is skipped.
    last: (f32, f32),
}

fn counts_lum(a: f32, b: f32) -> bool {
    (a - b).abs() >= 0.1 && a.min(b) < 0.8
}

fn counts_red(a: f32, b: f32) -> bool {
    (a - b).abs() > 20.0 / 320.0
}

/// Moves extreme `ext` (direction `dir`) on to `v`; whether that was a transition.
fn step(ext: &mut f32, dir: &mut i8, v: f32, counts: fn(f32, f32) -> bool) -> bool {
    let before = *dir;
    match *dir {
        0 => {
            if counts(*ext, v) {
                *dir = if v > *ext { 1 } else { -1 };
                *ext = v;
            }
        }
        1 => {
            if v > *ext {
                *ext = v;
            } else if counts(*ext, v) {
                (*dir, *ext) = (-1, v);
            }
        }
        _ => {
            if v < *ext {
                *ext = v;
            } else if counts(*ext, v) {
                (*dir, *ext) = (1, v);
            }
        }
    }
    *dir != before
}

/// One view's per-texel state, at half resolution.
#[derive(Clone, Debug, Default)]
pub struct History {
    size: (u32, u32),
    texels: Vec<Texel>,
}

impl History {
    /// Moves every texel on from `rgba` (sRGB RGBA8, `width × height`, top row first; each
    /// texel reads the top-left pixel of its 2x2 block) and fills `cells` (32-pixel cells,
    /// every texel weighted by the pixels it stands for).
    pub fn update(&mut self, rgba: &[u8], width: u32, height: u32, cells: &mut Cells) {
        let all = [0, 0, width.div_ceil(2), height.div_ceil(2)];
        self.update_texels(2, (width, height), all, (0.0, 0.0), cells, |x, y| {
            let i = (((2 * y) * width + 2 * x) * 4) as usize;
            match rgba.get(i..i + 3) {
                Some(p) => measure(linear(p[0]), linear(p[1]), linear(p[2])),
                None => (0.0, 0.0),
            }
        });
    }

    /// The same, for texels `texel` pixels across (2: the watch's own) over an image of `extent`
    /// pixels, each texel's `(relative luminance, red value / 320)` given by `value(x, y)`.
    /// Only the texels in `region` (`[x0, y0, x1, y1)`, in texels) are read and moved on; every
    /// other one must be `outside` now and at the previous update (moving a texel on to the value
    /// it already has changes nothing, so leaving it is exact). Cells are [`CELL`] pixels across:
    /// `texel` divides it. A new size (or texel) starts every texel afresh, read whole.
    ///
    /// **Why skipping is exact.** A texel whose value equals the one it was last moved on to is
    /// not stepped (and a texel outside `region` is one whose value is still `outside`, which it
    /// was last moved on to). Stepping is idempotent: after `step(v)` the state is one where
    /// `step(v)` again changes nothing. With direction 0, either `v` counted (the extreme became
    /// `v`, and `counts(v, v)` is false) or it did not (nothing changed, so it still does not).
    /// Moving up, either `v` raised the extreme to `v` (now `v > v` and `counts(v, v)` are false),
    /// or it turned the direction with the extreme at `v` (the same), or it did neither (nothing
    /// changed). Moving down is the mirror. So skipping that step leaves every state as stepping
    /// would; the texel's value still counts in its cell's mean. `skipping_is_exact` holds it
    /// against stepping every texel over thousands of frames.
    pub fn update_texels(&mut self, texel: u32, extent: (u32, u32), region: [u32; 4], outside: (f32, f32), cells: &mut Cells, value: impl Fn(u32, u32) -> (f32, f32)) {
        self.update_texels_with(texel, extent, region, outside, cells, value, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn update_texels_with(&mut self, texel: u32, extent: (u32, u32), region: [u32; 4], outside: (f32, f32), cells: &mut Cells, value: impl Fn(u32, u32) -> (f32, f32), skip: bool) {
        let (width, height) = extent;
        let (hw, hh) = (width.div_ceil(texel), height.div_ceil(texel));
        let key = (width * 64 + texel, height);
        let mut region = region;
        if self.size != key {
            self.size = key;
            self.texels.clear();
            self.texels.resize((hw * hh) as usize, Texel::default());
            region = [0, 0, hw, hh];
        }
        let [x0, y0, x1, y1] = [region[0].min(hw), region[1].min(hh), region[2].min(hw), region[3].min(hh)];
        let per = CELL / texel;
        let (cw, ch) = (hw.div_ceil(per), hh.div_ceil(per));
        cells.reset(cw, ch);
        // Each cell's pixels, and the share of them outside the region (its `outside` value).
        let mut weight = vec![0.0f32; (cw * ch) as usize];
        let mut outer = vec![0.0f32; (cw * ch) as usize];
        for cy in 0..ch {
            let ry = [cy * per, ((cy + 1) * per).min(hh)];
            let rows_px = (height.min(ry[1] * texel) - ry[0] * texel) as f32;
            let inner_rows = (y1.min(ry[1]).saturating_sub(y0.max(ry[0]))) as f32;
            let inner_rows_px = if inner_rows > 0.0 { (height.min(y1.min(ry[1]) * texel) - y0.max(ry[0]) * texel) as f32 } else { 0.0 };
            for cx in 0..cw {
                let rx = [cx * per, ((cx + 1) * per).min(hw)];
                let cols_px = (width.min(rx[1] * texel) - rx[0] * texel) as f32;
                let inner_cols = x1.min(rx[1]).saturating_sub(x0.max(rx[0]));
                let inner_cols_px = if inner_cols > 0 { (width.min(x1.min(rx[1]) * texel) - x0.max(rx[0]) * texel) as f32 } else { 0.0 };
                let c = (cy * cw + cx) as usize;
                weight[c] = rows_px * cols_px;
                outer[c] = rows_px * cols_px - inner_rows_px * inner_cols_px;
            }
        }
        if outside != (0.0, 0.0) {
            for (c, o) in outer.iter().enumerate() {
                cells.lum[c] += outside.0 * o;
                cells.red[c] += outside.1 * o;
            }
        }
        for y in y0..y1 {
            let rows = (height - texel * y).min(texel);
            let row = (y / per) * cw;
            for x in x0..x1 {
                let n = ((width - texel * x).min(texel) * rows) as f32;
                let c = (row + x / per) as usize;
                let (lum, red) = value(x, y);
                let t = &mut self.texels[(y * hw + x) as usize];
                let (mut el, mut er) = (false, false);
                if !t.started {
                    *t = Texel { lum, red, started: true, last: (lum, red), ..Texel::default() };
                } else if !skip || t.last != (lum, red) {
                    el = step(&mut t.lum, &mut t.lum_dir, lum, counts_lum);
                    er = step(&mut t.red, &mut t.red_dir, red, counts_red);
                    t.last = (lum, red);
                }
                cells.lum[c] += lum * n;
                cells.red[c] += red * n;
                cells.lum_events[c] += if el { n } else { 0.0 };
                cells.red_events[c] += if er { n } else { 0.0 };
            }
        }
        cells.normalise(&weight);
    }
}

// ---------------------------------------------------------------------------------------------
// Counting

/// Transitions of one signal in one cell.
#[derive(Clone, Copy, Debug, Default)]
struct Track {
    started: bool,
    dir: i8,
    ext: f32,
    lo: f32,
    hi: f32,
    times: Ring,
}

/// The last [`KEEP`] transition times.
#[derive(Clone, Copy, Debug, Default)]
struct Ring {
    times: [f64; KEEP],
    next: usize,
    len: usize,
}

impl Ring {
    fn push(&mut self, t: f64) {
        self.times[self.next] = t;
        self.next = (self.next + 1) % KEEP;
        self.len = (self.len + 1).min(KEEP);
    }

    /// Flashes in `(now − WINDOW_S, now]`: its transitions over two, **rounded up**, so that a
    /// cell fails (more than three) at seven transitions, as BT.1702 has it ("more than three
    /// flashes (six changes)"; WCAG: a flash is a pair of opposing changes, and no more than three
    /// in any second): seven transitions are three flashes and a half, over three. (Rounded down,
    /// as it was until 2026-11-28, a cell failed only at eight.) Times are pushed in order (a
    /// watch starts afresh when time goes back), so counting from the newest stops at the first
    /// one outside the window: the same count as testing them all.
    fn flashes(&self, now: f64) -> u32 {
        let mut n = 0u32;
        for k in 0..self.len {
            if self.times[(self.next + KEEP - 1 - k) % KEEP] > now - WINDOW_S {
                n += 1;
            } else {
                break;
            }
        }
        n.div_ceil(2)
    }
}

impl Track {
    /// Feeds a cell's mean; `counts(a, b)` says whether going from `a` to `b` is a transition.
    fn feed(&mut self, v: f32, t: f64, counts: impl Fn(f32, f32) -> bool) {
        if !self.started {
            (self.started, self.ext, self.lo, self.hi) = (true, v, v, v);
            return;
        }
        match self.dir {
            0 => {
                self.lo = self.lo.min(v);
                self.hi = self.hi.max(v);
                if v > self.lo && counts(self.lo, v) {
                    (self.dir, self.ext) = (1, v);
                    self.times.push(t);
                } else if v < self.hi && counts(self.hi, v) {
                    (self.dir, self.ext) = (-1, v);
                    self.times.push(t);
                }
            }
            1 => {
                if v > self.ext {
                    self.ext = v;
                } else if counts(self.ext, v) {
                    (self.dir, self.ext) = (-1, v);
                    self.times.push(t);
                }
            }
            _ => {
                if v < self.ext {
                    self.ext = v;
                } else if counts(self.ext, v) {
                    (self.dir, self.ext) = (1, v);
                    self.times.push(t);
                }
            }
        }
    }
}

/// One cell's watch: its mean luminance and red value, and its pattern transitions.
#[derive(Clone, Copy, Debug, Default)]
struct CellWatch {
    lum: Track,
    red: Track,
    lum_pattern: Ring,
    red_pattern: Ring,
}

/// One frame's verdict.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// Time of the last frame fed (seconds: wall time for the window, simulation time for captures).
    pub time_s: f64,
    /// Frames fed in the last second.
    pub samples: u32,
    /// Most flashes any cell made in the last second (general, red), from its mean or its pattern.
    pub flashes: u32,
    pub red_flashes: u32,
    /// The most from patterns alone (texels flashing while the cell's mean stays).
    pub pattern_flashes: u32,
    /// Share of the viewport whose cells made more than three (general, red).
    pub area: f32,
    pub red_area: f32,
    /// Share of the viewport whose cells made more than three of either kind: what WCAG weighs
    /// ("all the flashes happening at the same time together"), general and red together.
    pub any_area: f32,
    /// A failure: the share of cells that made more than three of either kind reaches [`AREA`].
    pub over: bool,
    /// No new frame for a while (the window minimised or hidden): `over` is cleared.
    pub stale: bool,
    /// The failing cells' bounding box, in the grid (`[x, y, w, h]` of `grid`).
    pub region: Option<[u32; 4]>,
    pub grid: [u32; 2],
}

impl Report {
    pub fn to_json(&self) -> Json {
        let r3 = |v: f32| Json::from(dmath::round(v * 1000.0) / 1000.0);
        let mut j = Json::obj([
            ("over", Json::from(self.over)),
            ("flashes", Json::from(self.flashes)),
            ("pattern_flashes", Json::from(self.pattern_flashes)),
            ("area", r3(self.area)),
            ("red_flashes", Json::from(self.red_flashes)),
            ("red_area", r3(self.red_area)),
            ("any_area", r3(self.any_area)),
            ("threshold_area", r3(AREA)),
            ("samples_last_second", Json::from(self.samples)),
            ("grid", Json::arr(self.grid.map(Json::from))),
            ("time_s", Json::from(dmath::round_f64(self.time_s * 1000.0) / 1000.0)),
        ]);
        if self.stale {
            j.set("stale", Json::from(true));
        }
        if let Some(r) = self.region {
            j.set("region", Json::arr(r.map(Json::from)));
        }
        j
    }
}

/// A recorded failure.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub seq: u64,
    pub source: &'static str,
    pub report: Report,
}

fn general(a: f32, b: f32) -> bool {
    counts_lum(a, b)
}

fn red(a: f32, b: f32) -> bool {
    counts_red(a, b)
}

/// The watch over one stream of frames (the window's, or one view's captures).
#[derive(Clone, Debug)]
pub struct Watch {
    pub source: &'static str,
    cells: Vec<CellWatch>,
    grid: [u32; 2],
    times: VecDeque<f64>,
    pub report: Report,
}

impl Watch {
    pub fn new(source: &'static str) -> Watch {
        Watch { source, cells: Vec::new(), grid: [0, 0], times: VecDeque::new(), report: Report::default() }
    }

    /// Forgets the history (a resized view, time going back).
    pub fn reset(&mut self) {
        self.cells.clear();
        self.times.clear();
        self.report = Report::default();
    }

    /// Feeds a frame's cells at time `t`; returns whether a failure started.
    pub fn feed(&mut self, cells: &Cells, t: f64) -> bool {
        let grid = [cells.width, cells.height];
        if grid != self.grid || self.times.back().is_some_and(|&last| t < last) {
            self.reset();
            self.grid = grid;
        }
        if self.times.back() == Some(&t) {
            return false; // the same moment again (a repeated capture): nothing new
        }
        let n = (grid[0] * grid[1]) as usize;
        self.cells.resize(n, CellWatch::default());
        for (i, c) in self.cells.iter_mut().enumerate() {
            c.lum.feed(cells.lum[i], t, general);
            c.red.feed(cells.red[i], t, red);
            if cells.lum_events[i] >= PATTERN_SHARE {
                c.lum_pattern.push(t);
            }
            if cells.red_events[i] >= PATTERN_SHARE {
                c.red_pattern.push(t);
            }
        }
        self.times.push_back(t);
        while self.times.front().is_some_and(|&f| f <= t - WINDOW_S) {
            self.times.pop_front();
        }
        let was = self.report.over;
        let per = 1.0 / n.max(1) as f32;
        let mut rep = Report { time_s: t, samples: self.times.len() as u32, grid, ..Report::default() };
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (i, c) in self.cells.iter().enumerate() {
            let (pl, pr) = (c.lum_pattern.flashes(t), c.red_pattern.flashes(t));
            let fl = c.lum.times.flashes(t).max(pl);
            let fr = c.red.times.flashes(t).max(pr);
            rep.flashes = rep.flashes.max(fl);
            rep.red_flashes = rep.red_flashes.max(fr);
            rep.pattern_flashes = rep.pattern_flashes.max(pl.max(pr));
            if fl > 3 {
                rep.area += per;
            }
            if fr > 3 {
                rep.red_area += per;
            }
            if fl > 3 || fr > 3 {
                rep.any_area += per;
                let (x, y) = (i as u32 % grid[0], i as u32 / grid[0]);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        if x0 != u32::MAX {
            rep.region = Some([x0, y0, x1 - x0 + 1, y1 - y0 + 1]);
        }
        rep.over = rep.any_area >= AREA;
        self.report = rep;
        rep.over && !was
    }
}

impl Watch {
    /// Forgets the counts but keeps the report (marked stale by the caller).
    pub fn reset_counts(&mut self) {
        self.cells.clear();
        self.times.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skipping a texel whose value did not change (and the texels outside the drawn region) is
    /// exact: the same cells and the same verdicts as stepping every texel, every frame.
    #[test]
    fn skipping_is_exact() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        // 80 x 45 texels of 8 px; values from a few levels, so many repeat and many cross.
        let (texel, extent) = (8u32, (640u32, 360u32));
        let (gw, gh) = (extent.0 / texel, extent.1 / texel);
        let levels = [0.0f32, 0.05, 0.12, 0.3, 0.5, 0.79, 0.85, 1.0];
        let outside = (0.0f32, 0.0f32);
        let mut grid = vec![outside; (gw * gh) as usize];
        let (mut skipped, mut full) = (History::default(), History::default());
        let (mut cs, mut cf) = (Cells::default(), Cells::default());
        let (mut ws, mut wf) = (Watch::new("skip"), Watch::new("full"));
        let mut before: Option<[u32; 4]> = None;
        let mut failures = 0;
        for frame in 0..4000u32 {
            // A random box drawn this frame; everything else back to the outside value.
            grid.iter_mut().for_each(|v| *v = outside);
            let drawn = if next() % 5 == 0 {
                None
            } else {
                let (x0, y0) = ((next() % u64::from(gw)) as u32, (next() % u64::from(gh)) as u32);
                let (x1, y1) = ((x0 + 1 + (next() % 30) as u32).min(gw), (y0 + 1 + (next() % 20) as u32).min(gh));
                let base = levels[(next() % 8) as usize];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let r = next();
                        // Mostly the box's level (so texels repeat), sometimes another, sometimes red.
                        let l = if r % 4 == 0 { levels[((r >> 8) % 8) as usize] } else { base };
                        let red = if r % 7 == 0 { l * 0.5 } else { 0.0 };
                        grid[(y * gw + x) as usize] = (l, red);
                    }
                }
                Some([x0, y0, x1, y1])
            };
            let region = match (drawn, before) {
                (Some(a), Some(b)) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => [0, 0, 0, 0],
            };
            before = drawn;
            let g = &grid;
            skipped.update_texels(texel, extent, region, outside, &mut cs, |x, y| g[(y * gw + x) as usize]);
            full.update_texels_with(texel, extent, [0, 0, gw, gh], outside, &mut cf, |x, y| g[(y * gw + x) as usize], false);
            assert_eq!(cs, cf, "frame {frame}: the cells differ");
            let t = f64::from(frame) / 60.0;
            ws.feed(&cs, t);
            wf.feed(&cf, t);
            assert_eq!(ws.report.flashes, wf.report.flashes, "frame {frame}");
            assert_eq!(ws.report.red_flashes, wf.report.red_flashes, "frame {frame}");
            assert_eq!((ws.report.area, ws.report.red_area, ws.report.over), (wf.report.area, wf.report.red_area, wf.report.over), "frame {frame}");
            failures += u32::from(wf.report.over);
        }
        assert!(failures > 0, "the frames must flash somewhere, or the test proves nothing");
    }

    /// Cells of a 20 x 10 grid: `lum` where `on` says, black elsewhere; `red` the same.
    fn grid(on: impl Fn(usize) -> (f32, f32)) -> Cells {
        let n = 200;
        let mut c = Cells { width: 20, height: 10, lum: vec![0.0; n], red: vec![0.0; n], lum_events: vec![0.0; n], red_events: vec![0.0; n] };
        for i in 0..n {
            (c.lum[i], c.red[i]) = on(i);
        }
        c
    }

    /// The thresholds against BT.1702 and WCAG (docs/design/VFX.md, "The thresholds against the
    /// standards"): a cell fails at seven transitions in a second ("more than three flashes (six
    /// changes)"), not only at eight; six pass. Rounded down, seven read as three flashes and
    /// passed.
    #[test]
    fn seven_transitions_in_a_second_fail_and_six_pass() {
        for (changes, fails) in [(6u32, false), (7, true)] {
            let mut w = Watch::new("count");
            // Every cell steps between 0 and 1 `changes` times, a step every 0.1 s, inside 0.9 s.
            for k in 0..=changes {
                let v = if k % 2 == 1 { 1.0 } else { 0.0 };
                w.feed(&grid(|_| (v, 0.0)), 0.1 * f64::from(k));
            }
            assert_eq!(w.report.over, fails, "{changes} changes: {:?}", w.report);
            assert_eq!(w.report.flashes, changes.div_ceil(2));
        }
    }

    /// WCAG weighs "all the flashes happening at the same time together": a general flash over
    /// 2% of the view beside a red flash over another 2% fail together (each alone is under the
    /// 2.8%); before 2026-11-28 each kind was weighed alone, and this passed.
    #[test]
    fn general_and_red_flashes_are_weighed_together() {
        let mut w = Watch::new("union");
        // 4 of 200 cells (2%) flash white; 4 others flash a saturated red.
        for k in 0..=8u32 {
            let on = k % 2 == 1;
            let cells = grid(|i| match (i, on) {
                (0..=3, true) => (1.0, 0.0),
                (100..=103, true) => (0.05, 1.0),
                _ => (0.0, 0.0),
            });
            w.feed(&cells, 0.1 * f64::from(k));
        }
        let r = w.report;
        assert!(r.area < AREA && r.red_area < AREA, "each kind alone is under the limit: {r:?}");
        assert!((r.any_area - 0.04).abs() < 1e-6 && r.over, "together they fail: {r:?}");
    }
}
