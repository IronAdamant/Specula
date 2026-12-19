//! The ball's page (the brief's item 5): ours beside each reference of its sex and beside their
//! mean, for the shoulder and then the hip: the outline from the front (the meridians `lon` 0
//! and 180), the outline from the side (`lon` 90 and 270), the level parallel (`lat` 0), the
//! miss `(r_ours - r_mean) / S` as a map, the references' spread as a map, and the counts of far
//! and grazing samples by `lat`. Drawn with the board's own drawing code; every row says what
//! its colours are.

use specula_corpus::Sex;

use super::super::delineatio::{Canvas, SS};
use super::super::littera;
use super::super::pictura::{Row, Tile};
use super::radii::{at, lat_deg, LATS, LONS};
use super::{counts, Joint, Mean, Rule, Traced, JOINTS};

/// An outline tile's side, pixels, and its scale: pixels for one stature.
const OT: usize = 280;
const PX: f64 = 1050.0;
/// A map's cell, pixels, and its margins.
const CELL: usize = 3;
const ML: usize = 30;
const MT: usize = 4;
const MB: usize = 14;
/// Where the miss's and the spread's colours are full, a share of stature.
const FULL: f64 = 0.01;

const GUIDE: [u8; 3] = [210, 210, 210];
const LABEL: [u8; 3] = [90, 90, 90];
const REF_GREY: [u8; 3] = [165, 165, 165];
const MEAN_INK: [u8; 3] = [15, 15, 15];
const OURS_INK: [u8; 3] = [210, 30, 30];
const ONE_REF: [u8; 3] = [37, 105, 224];
const NONE: [u8; 3] = [185, 185, 185];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Front,
    Side,
    Level,
}

impl View {
    fn header(self) -> &'static str {
        match self {
            View::Front => "THE OUTLINE FROM THE FRONT (MERIDIANS LON 0 AND 180 IN THE PLANE THROUGH THE CENTRE): OUTWARD TO THE RIGHT, THE MIDLINE TO THE LEFT, UP UP",
            View::Side => "THE OUTLINE FROM THE SIDE (MERIDIANS LON 90 AND 270): FORWARD TO THE RIGHT, BACK TO THE LEFT, UP UP",
            View::Level => "THE LEVEL PARALLEL (LAT 0), SEEN FROM ABOVE: OUTWARD TO THE RIGHT, FORWARD UP",
        }
    }
    /// The samples in drawing order, each with its direction in the picture's plane.
    fn path(self) -> Vec<(usize, [f64; 2])> {
        let rad = |d: f64| d.to_radians();
        let mer = |j: usize, sign: f64, up: bool| -> Vec<(usize, [f64; 2])> {
            let idx: Vec<usize> = if up { (0..LATS).collect() } else { (0..LATS).rev().collect() };
            idx.into_iter().map(|i| (at(i, j), [sign * rad(lat_deg(i)).cos(), rad(lat_deg(i)).sin()])).collect()
        };
        match self {
            View::Front | View::Side => {
                let (a, b) = if self == View::Front { (0, LONS / 2) } else { (LONS / 4, 3 * LONS / 4) };
                let mut v = mer(a, 1.0, true);
                v.extend(mer(b, -1.0, false).into_iter().skip(1));
                v.push(v[0]);
                v
            }
            View::Level => (0..=LONS).map(|j| {
                let lon = rad(2.5 * (j % LONS) as f64);
                (at(LATS / 2, j % LONS), [lon.cos(), lon.sin()])
            }).collect(),
        }
    }
    fn marks(self) -> [(&'static str, f64, f64); 4] {
        match self {
            View::Front => [("OUT", 1.0, 0.0), ("MIDLINE", -1.0, 0.0), ("UP", 0.0, 1.0), ("", 0.0, -1.0)],
            View::Side => [("FRONT", 1.0, 0.0), ("BACK", -1.0, 0.0), ("UP", 0.0, 1.0), ("", 0.0, -1.0)],
            View::Level => [("OUT", 1.0, 0.0), ("MIDLINE", -1.0, 0.0), ("FRONT", 0.0, 1.0), ("BACK", 0.0, -1.0)],
        }
    }
}

/// The pieces of an outline, in shares of stature about the centre: broken where a sample is
/// far, or where two neighbours' `r` differ by more than half the smaller (a jump).
fn pieces(view: View, r: &dyn Fn(usize) -> Option<f64>) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut prev: Option<f64> = None;
    for (s, d) in view.path() {
        match r(s) {
            Some(v) => {
                let jump = prev.is_some_and(|p| (v - p).abs() > 0.5 * v.min(p));
                if prev.is_none() || jump {
                    out.push(Vec::new());
                }
                if let Some(last) = out.last_mut() {
                    last.push([d[0] * v, d[1] * v]);
                }
                prev = Some(v);
            }
            None => prev = None,
        }
    }
    out
}

type Polyline = Vec<[f64; 2]>;
type StyledLines = (Vec<Polyline>, [u8; 3], f64);

/// One outline tile: the lines (pieces, colour, width in pixels) about the centre.
fn outline_tile(view: View, lines: &[StyledLines], limit: f64, caption: String) -> Tile {
    let s = SS as f64;
    let mut cv = Canvas::new(OT * SS, OT * SS);
    let mid = OT as f64 * 0.5;
    let at = |p: [f64; 2]| [(mid + p[0] * PX) * s, (mid - p[1] * PX) * s];
    let ring: Vec<[f64; 2]> = (0..=96).map(|k| {
        let a = std::f64::consts::TAU * k as f64 / 96.0;
        at([limit * a.cos(), limit * a.sin()])
    }).collect();
    cv.line(&ring, 1.0 * s, GUIDE, Some(5.0 * s));
    cv.line(&[at([-limit, 0.0]), at([limit, 0.0])], 1.0 * s, GUIDE, None);
    cv.line(&[at([0.0, -limit]), at([0.0, limit])], 1.0 * s, GUIDE, None);
    for (ps, c, w) in lines {
        for p in ps {
            let px: Vec<[f64; 2]> = p.iter().map(|&q| at(q)).collect();
            cv.line(&px, w * s, *c, None);
        }
    }
    let (mut rgba, w, h) = cv.down();
    for (word, dx, dy) in view.marks() {
        if word.is_empty() {
            continue;
        }
        let len = word.len() * 6;
        let x = if dx > 0.0 { w - len - 2 } else if dx < 0.0 { 2 } else { w / 2 - len / 2 };
        let y = if dy > 0.0 { 2 } else if dy < 0.0 { h - 10 } else { h / 2 + 3 };
        littera::draw(&mut rgba, w, h, x, y, word, 1, LABEL);
    }
    Tile { rgba, w, h, caption }
}

/// A map of `lat` (up) by `lon` (across), a value a sample.
fn map_tile(value: &dyn Fn(usize) -> Option<f64>, colour: &dyn Fn(f64) -> [u8; 3], caption: String) -> Tile {
    let (w, h) = (ML + LONS * CELL + 4, MT + LATS * CELL + MB);
    let mut rgba = vec![255u8; w * h * 4];
    let mut put = |x: usize, y: usize, c: [u8; 3]| {
        let o = (y * w + x) * 4;
        rgba[o..o + 3].copy_from_slice(&c);
    };
    for i in 0..LATS {
        for j in 0..LONS {
            let c = value(at(i, j)).map_or(NONE, colour);
            let (x0, y0) = (ML + j * CELL, MT + (LATS - 1 - i) * CELL);
            for dy in 0..CELL {
                for dx in 0..CELL {
                    put(x0 + dx, y0 + dy, c);
                }
            }
        }
    }
    // Ticks: lon every 90 under the map, lat every 45 at its left.
    for k in 0..=4 {
        let x = ML + k * LONS / 4 * CELL;
        for dy in 0..3 {
            put(x.min(w - 1), MT + LATS * CELL + dy, LABEL);
        }
    }
    for k in 0..=4 {
        let y = MT + (LATS - 1 - k * (LATS - 1) / 4) * CELL + CELL / 2;
        for dx in 0..3 {
            put(ML - 4 + dx, y, LABEL);
        }
    }
    for (k, word) in ["0", "90", "180", "270", "360"].iter().enumerate() {
        let x = (ML + k * LONS / 4 * CELL).saturating_sub(word.len() * 3);
        littera::draw(&mut rgba, w, h, x, MT + LATS * CELL + 4, word, 1, LABEL);
    }
    for (k, word) in ["-90", "-45", "0", "45", "90"].iter().enumerate() {
        let y = MT + (LATS - 1 - k * (LATS - 1) / 4) * CELL;
        littera::draw(&mut rgba, w, h, ML - 5 - word.len() * 6, y.saturating_sub(2), word, 1, LABEL);
    }
    Tile { rgba, w, h, caption }
}

/// The miss's colour: red where ours lies outside the mean, blue inside, white at none.
fn miss_colour(v: f64) -> [u8; 3] {
    let t = (v / FULL).clamp(-1.0, 1.0);
    let k = |a: f64| (255.0 * (1.0 - a.abs())).round() as u8;
    if t >= 0.0 { [255, k(t), k(t)] } else { [k(t), k(t), 255] }
}

/// The spread's colour: white at none, a deep violet at [`FULL`] and past it.
fn spread_colour(v: f64) -> [u8; 3] {
    let t = (v / FULL).clamp(0.0, 1.0);
    [(255.0 - 165.0 * t).round() as u8, (255.0 - 215.0 * t).round() as u8, (255.0 - 95.0 * t).round() as u8]
}

/// The counts of far and grazing samples by `lat`: ours and the references' mean.
fn counts_tile(ours: &[(f64, f64)], refs: &[(f64, f64)], caption: String) -> Tile {
    let s = SS as f64;
    let (w, h) = (300usize, MT + LATS * CELL + MB);
    let mut cv = Canvas::new(w * SS, h * SS);
    let x = |c: f64| (ML as f64 + c / LONS as f64 * (w - ML - 6) as f64) * s;
    let y = |i: usize| (MT as f64 + (LATS - 1 - i) as f64 * CELL as f64 + CELL as f64 * 0.5) * s;
    for k in 0..=4 {
        let c = LONS as f64 * k as f64 / 4.0;
        cv.line(&[[x(c), y(LATS - 1)], [x(c), y(0)]], 1.0 * s, GUIDE, None);
    }
    for (series, ink) in [(refs, MEAN_INK), (ours, OURS_INK)] {
        let far: Vec<[f64; 2]> = series.iter().enumerate().map(|(i, c)| [x(c.0), y(i)]).collect();
        let graze: Vec<[f64; 2]> = series.iter().enumerate().map(|(i, c)| [x(c.1), y(i)]).collect();
        cv.line(&far, 1.6 * s, ink, None);
        cv.line(&graze, 1.6 * s, ink, Some(4.0 * s));
    }
    let (mut rgba, w2, h2) = cv.down();
    for (k, word) in ["0", "36", "72", "108", "144"].iter().enumerate() {
        let px = (ML as f64 + k as f64 / 4.0 * (w - ML - 6) as f64) as usize;
        littera::draw(&mut rgba, w2, h2, px.saturating_sub(word.len() * 3), MT + LATS * CELL + 4, word, 1, LABEL);
    }
    for (k, word) in ["-90", "-45", "0", "45", "90"].iter().enumerate() {
        let py = MT + (LATS - 1 - k * (LATS - 1) / 4) * CELL;
        littera::draw(&mut rgba, w2, h2, ML - 5 - word.len() * 6, py.saturating_sub(2), word, 1, LABEL);
    }
    Tile { rgba, w: w2, h: h2, caption }
}

fn short(name: &str) -> String {
    name.trim_start_matches("mpfb-").to_uppercase()
}

/// The page's rows for one sex: our body, the references of its sex, their means at the
/// shoulder and the hip, and the rules the centres were placed by.
pub fn page(sex: Sex, ours: &Traced, refs: &[&Traced], means: &[Mean], rules: &[Rule; 2]) -> Vec<Row> {
    let who = if sex == Sex::Male { "MAN" } else { "WOMAN" };
    let names: Vec<String> = refs.iter().map(|r| short(&r.name)).collect();
    let mut rows = Vec::new();
    for (k, &j) in JOINTS.iter().enumerate() {
        let m = &means[k];
        let rule = &rules[k];
        let limit = j.limit();
        let joint = j.name().to_uppercase();
        let centre = match j {
            Joint::Shoulder => format!("C_X {:.3} OUT, AT C_Y {:.3}, C_Z {:+.3} BEFORE THE AXIS", rule.cx, rule.cy, rule.cz),
            Joint::Hip => format!("C_X {:.3} OUT, C_Y {:.3} ABOVE THE CROTCH, C_Z {:+.3} BEFORE THE AXIS", rule.cx, rule.cy, rule.cz),
        };
        let key = format!(
            "{who}, {joint} (BOTH SIDES' MEAN; THE CENTRE COMMON TO THE {}: {centre}, SHARES OF STATURE). RED: OURS ({}). BLACK: THE MEAN OF THE {} REFERENCES (A SAMPLE WHERE FEWER THAN HALF HAVE A NUMBER HAS NONE). GREY: EACH REFERENCE. BLUE: THE ONE REFERENCE NAMED OVER ITS TILE. ONE SCALE ({PX:.0} PX A STATURE); DASHED CIRCLE: THE FAR LIMIT {limit} OF STATURE; A LINE BREAKS WHERE A SAMPLE IS FAR OR R JUMPS",
            if sex == Sex::Male { "MEN" } else { "WOMEN" },
            ours.name.to_uppercase(),
            m.of
        );
        for view in [View::Front, View::Side, View::Level] {
            let ours_p = pieces(view, &|s| ours.read(j).both[s].r);
            let mut tiles = Vec::new();
            let mut all: Vec<StyledLines> = refs.iter().map(|r| (pieces(view, &|s| r.read(j).both[s].r), REF_GREY, 1.0)).collect();
            all.push((pieces(view, &|s| m.r[s]), MEAN_INK, 1.8));
            all.push((ours_p.clone(), OURS_INK, 1.8));
            tiles.push(outline_tile(view, &all, limit, format!("OURS (RED) AND THE MEAN (BLACK) OF {} (GREY)", names.join(", "))));
            for (r, name) in refs.iter().zip(&names) {
                let lines = [(pieces(view, &|s| r.read(j).both[s].r), ONE_REF, 1.6), (ours_p.clone(), OURS_INK, 1.6)];
                tiles.push(outline_tile(view, &lines, limit, format!("OURS (RED), {name} (BLUE)")));
            }
            rows.push(Row { header: format!("{}. {key}", view.header()), tiles });
        }
        // The maps and the counts.
        let jr = ours.read(j);
        let miss = |s: usize| Some(jr.both[s].r? - m.r[s]?);
        let ours_counts: Vec<(f64, f64)> = counts(&jr.both, limit).iter().map(|c| (c.far as f64, c.grazing as f64)).collect();
        let ref_counts: Vec<Vec<(f64, f64)>> = refs.iter().map(|r| counts(&r.read(j).both, limit).iter().map(|c| (c.far as f64, c.grazing as f64)).collect()).collect();
        let n = ref_counts.len().max(1) as f64;
        let mean_counts: Vec<(f64, f64)> = (0..LATS).map(|i| (ref_counts.iter().map(|v| v[i].0).sum::<f64>() / n, ref_counts.iter().map(|v| v[i].1).sum::<f64>() / n)).collect();
        let tot = |v: &[(f64, f64)]| (v.iter().map(|c| c.0).sum::<f64>(), v.iter().map(|c| c.1).sum::<f64>());
        let (of, og) = tot(&ours_counts);
        let (rf, rg) = tot(&mean_counts);
        let tiles = vec![
            map_tile(&miss, &miss_colour, format!("THE MISS (OURS - MEAN) / S: RED OURS OUTSIDE THE MEAN, BLUE INSIDE, FULL AT {FULL} (GREY: NO MEAN, OR OURS FAR). LON ACROSS: 0 OUT, 90 FRONT, 180 MIDLINE, 270 BACK; LAT UP")),
            map_tile(&|s| m.spread[s], &spread_colour, format!("THE REFERENCES' SPREAD (THE GREATEST |R_I - MEAN| / S), WHITE 0 TO VIOLET AT {FULL} (GREY: NO MEAN). AXES AS THE MISS")),
            counts_tile(&ours_counts, &mean_counts, format!("BY LAT (UP), SAMPLES OF {LONS}: FAR SOLID, GRAZING DASHED; RED OURS ({of:.0} FAR, {og:.0} GRAZING), BLACK THE REFERENCES' MEAN ({rf:.0}, {rg:.0})")),
        ];
        rows.push(Row { header: format!("{who}, {joint}: THE MISS, THE REFERENCES' SPREAD AND THE COUNTS OF FAR AND GRAZING SAMPLES"), tiles });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_breaks_where_a_sample_is_far_or_r_jumps() {
        // A circle of 0.05 on the front meridians, far at one sample and jumping at another.
        let far = at(10, 0);
        let jump = at(20, 0);
        let r = |s: usize| if s == far { None } else if s == jump { Some(0.2) } else { Some(0.05) };
        let p = pieces(View::Front, &r);
        // Unbroken it is one piece; the far sample and the jump (in and out) break it in four.
        assert_eq!(p.len(), 4, "{:?}", p.iter().map(Vec::len).collect::<Vec<_>>());
        assert_eq!(pieces(View::Front, &|_| Some(0.05)).len(), 1);
        // From the front, lon 0 is outward (+): the sample at lat 0 lies at (+r, 0).
        let one = pieces(View::Front, &|_| Some(0.05));
        assert!(one[0].iter().any(|q| (q[0] - 0.05).abs() < 1e-12 && q[1].abs() < 1e-12));
        assert!(one[0].iter().any(|q| (q[0] + 0.05).abs() < 1e-12 && q[1].abs() < 1e-12));
    }

    #[test]
    fn the_misss_colour_is_red_outside_and_blue_inside() {
        assert_eq!(miss_colour(0.0), [255, 255, 255]);
        assert_eq!(miss_colour(FULL), [255, 0, 0]);
        assert_eq!(miss_colour(-2.0 * FULL), [0, 0, 255]);
        assert_eq!(spread_colour(0.0), [255, 255, 255]);
    }
}
