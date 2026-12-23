//! Spatial ASCII grid renderer for Sight v4 multi-stream inspection (`48×24` default ~1.3 KB,
//! opt-in `64×32` hi-res) and `sight_clarify` (`16×16` diff map).
//!
//! Uses **max-severity pooling** so a 2-pixel bright defect, seam leak, or strain spike is never
//! averaged away by downsampling, mapping each `(col, row)` deterministically to `[x0, y0, x1, y1)`.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::Json;

/// Default multi-stream spatial grid (`48×24`, ~1.3 KB text payload).
pub const DEFAULT_GRID: (u32, u32) = (48, 24);
/// Opt-in hi-res multi-stream spatial grid (`64×32`).
pub const HIRES_GRID: (u32, u32) = (64, 32);
/// Compact `sight_clarify` before/after diff grid (`16×16`).
pub const CLARIFY_GRID: (u32, u32) = (16, 16);
/// Maximum number of highest-severity hotspot cells emitted in [`AsciiGrid::to_json`].
pub const MAX_HOTSPOTS: usize = 8;

const RAMP: &[u8; 10] = b" .:-=+*#%@";
const ID_SYMS: &[u8; 61] = b"123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// One high-severity cell in an [`AsciiGrid`], with ruler labels and exact source pixel bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct AsciiHotspot {
    pub col: u32,
    pub row: u32,
    pub col_label: String,
    pub row_label: String,
    pub rect: [u32; 4],
    pub value: f32,
}

impl AsciiHotspot {
    pub fn to_json(&self) -> Json {
        let val = (f64::from(self.value) * 1000.0).round() / 1000.0;
        Json::obj([
            ("col", Json::from(self.col_label.as_str())),
            ("row", Json::from(self.row_label.as_str())),
            ("rect", Json::arr(self.rect.map(Json::from))),
            ("value", Json::from(val)),
        ])
    }
}

/// Downsampled spatial ASCII view of an image or scalar buffer with exact pixel-cell mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct AsciiGrid {
    pub cols: u32,
    pub rows: u32,
    pub img_w: u32,
    pub img_h: u32,
    pub lines: Vec<String>,
    pub legend: String,
    pub cell_px: (f32, f32),
    pub hotspots: Vec<AsciiHotspot>,
}

impl AsciiGrid {
    /// Exact source pixel rectangle `[x0, y0, x1, y1)` covered by `(col, row)`.
    pub fn cell_rect(&self, col: u32, row: u32) -> [u32; 4] {
        cell_rect_of(self.img_w, self.img_h, self.cols, self.rows, col, row)
    }

    /// Two-line monospace column ruler (`c00..c{cols-1}`) aligned with `r{row:02} |<line>`.
    pub fn col_ruler(&self) -> String {
        let mut tens = String::from("     ");
        let mut ones = String::from("     ");
        for c in 0..self.cols {
            tens.push((b'0' + ((c / 10) % 10) as u8) as char);
            ones.push((b'0' + (c % 10) as u8) as char);
        }
        format!("{tens}\n{ones}")
    }

    /// Serializes this grid for compact MCP output (~1.3 KB at `48×24`) with column ruler,
    /// `r00..r{rows-1}` row labels, `cell_px`, and top-K hotspots.
    pub fn to_json(&self) -> Json {
        let col_range = format!("c00..c{:02}", self.cols.saturating_sub(1));
        let row_range = format!("r00..r{:02}", self.rows.saturating_sub(1));
        let labeled: Vec<Json> = self.lines.iter().enumerate().map(|(r, l)| Json::from(format!("r{r:02} |{l}"))).collect();
        let r2 = |v: f32| Json::from((f64::from(v) * 100.0).round() / 100.0);
        Json::obj([
            ("cols", Json::from(self.cols)),
            ("rows", Json::from(self.rows)),
            ("img_w", Json::from(self.img_w)),
            ("img_h", Json::from(self.img_h)),
            ("cell_px", Json::arr([r2(self.cell_px.0), r2(self.cell_px.1)])),
            ("col_range", Json::from(col_range.as_str())),
            ("row_range", Json::from(row_range.as_str())),
            ("col_ruler", Json::from(self.col_ruler().as_str())),
            ("lines", Json::Arr(labeled)),
            ("legend", Json::from(self.legend.as_str())),
            ("hotspots", Json::arr(self.hotspots.iter().map(AsciiHotspot::to_json))),
        ])
    }
}

fn cell_rect_of(img_w: u32, img_h: u32, cols: u32, rows: u32, col: u32, row: u32) -> [u32; 4] {
    if cols == 0 || rows == 0 || img_w == 0 || img_h == 0 {
        return [0; 4];
    }
    let (c, r) = (col.min(cols - 1), row.min(rows - 1));
    let x0 = ((u64::from(c) * u64::from(img_w)) / u64::from(cols)) as u32;
    let x1 = ((u64::from(c + 1) * u64::from(img_w)) / u64::from(cols)) as u32;
    let y0 = ((u64::from(r) * u64::from(img_h)) / u64::from(rows)) as u32;
    let y1 = ((u64::from(r + 1) * u64::from(img_h)) / u64::from(rows)) as u32;
    [x0, y0, x1.max(x0), y1.max(y0)]
}

#[inline]
fn ramp_char(t: f32) -> char {
    if !t.is_finite() || t <= 0.0 { RAMP[0] as char }
    else if t >= 1.0 { RAMP[9] as char }
    else { RAMP[((t * 9.0).round() as usize).clamp(1, 9)] as char }
}

fn hotspot(col: u32, row: u32, rect: [u32; 4], value: f32) -> AsciiHotspot {
    AsciiHotspot { col, row, col_label: format!("c{col:02}"), row_label: format!("r{row:02}"), rect, value }
}

fn top_hotspots(mut all: Vec<AsciiHotspot>) -> Vec<AsciiHotspot> {
    all.sort_by(|a, b| b.value.total_cmp(&a.value).then((a.row, a.col).cmp(&(b.row, b.col))));
    all.truncate(MAX_HOTSPOTS);
    all
}

/// Renders a row-major `img_w × img_h` scalar buffer using **max-severity pooling** per cell so
/// a 1-2 px defect spike is preserved at full severity instead of averaged away.
#[allow(clippy::too_many_arguments)]
pub fn render_scalar_max_pool(
    values: &[f32], img_w: u32, img_h: u32, cols: u32, rows: u32, min_v: f32, max_v: f32, ramp_label: &str,
) -> AsciiGrid {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let span = max_v - min_v;
    let expected = (u64::from(img_w) * u64::from(img_h)) as usize;
    let (mut lines, mut hits) = (Vec::with_capacity(rows as usize), Vec::new());
    for r in 0..rows {
        let mut line = String::with_capacity(cols as usize);
        for c in 0..cols {
            let rect = cell_rect_of(img_w, img_h, cols, rows, c, r);
            let (mut max_cell, mut saw) = (min_v, false);
            if expected > 0 && values.len() >= expected {
                for y in rect[1]..rect[3].max(rect[1].saturating_add(1)).min(img_h) {
                    let off = (y * img_w) as usize;
                    for x in rect[0]..rect[2].max(rect[0].saturating_add(1)).min(img_w) {
                        let v = values[off + x as usize];
                        if v.is_finite() && v > max_cell { max_cell = v; saw = true; }
                    }
                }
            }
            let t = if !saw { 0.0 } else if span > 0.0 && span.is_finite() { ((max_cell - min_v) / span).clamp(0.0, 1.0) } else { 1.0 };
            line.push(ramp_char(t));
            if saw { hits.push(hotspot(c, r, rect, max_cell)); }
        }
        lines.push(line);
    }
    AsciiGrid {
        cols, rows, img_w, img_h, lines,
        legend: format!("{ramp_label}: ' '={min_v:.3} .. '@'={max_v:.3} (ramp=\" .:-=+*#%@\", max-pool)"),
        cell_px: (img_w as f32 / cols as f32, img_h as f32 / rows as f32),
        hotspots: top_hotspots(hits),
    }
}

/// Renders the per-cell maximum RGBA8 channel delta (`0..=255`) between same-sized buffers `a` and `b`.
pub fn render_rgba_diff_max_pool(a: &[u8], b: &[u8], img_w: u32, img_h: u32, cols: u32, rows: u32) -> AsciiGrid {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let expected = (u64::from(img_w) * u64::from(img_h) * 4) as usize;
    let (mut lines, mut hits) = (Vec::with_capacity(rows as usize), Vec::new());
    for r in 0..rows {
        let mut line = String::with_capacity(cols as usize);
        for c in 0..cols {
            let rect = cell_rect_of(img_w, img_h, cols, rows, c, r);
            let mut max_d = 0u8;
            if expected > 0 && a.len() >= expected && b.len() >= expected {
                for y in rect[1]..rect[3].max(rect[1].saturating_add(1)).min(img_h) {
                    let off = (y * img_w) as usize;
                    for x in rect[0]..rect[2].max(rect[0].saturating_add(1)).min(img_w) {
                        let o = (off + x as usize) * 4;
                        let d = a[o].abs_diff(b[o]).max(a[o + 1].abs_diff(b[o + 1])).max(a[o + 2].abs_diff(b[o + 2])).max(a[o + 3].abs_diff(b[o + 3]));
                        max_d = max_d.max(d);
                    }
                }
            }
            line.push(ramp_char(f32::from(max_d) / 255.0));
            if max_d > 0 { hits.push(hotspot(c, r, rect, f32::from(max_d))); }
        }
        lines.push(line);
    }
    AsciiGrid {
        cols, rows, img_w, img_h, lines,
        legend: "rgba_diff (0..255 max channel delta): ' '=0 .. '@'=255 (ramp=\" .:-=+*#%@\", max-pool)".to_owned(),
        cell_px: (img_w as f32 / cols as f32, img_h as f32 / rows as f32),
        hotspots: top_hotspots(hits),
    }
}

/// Renders a draw/part ID buffer into single-character symbols (`1..9, A..Z, a..z`).
///
/// With reversed-Z `depth` (`1.0` = near, `0.0` = infinity), picks the nearest-depth non-zero ID
/// per cell; without `depth`, picks the mode non-zero ID (ties broken toward smaller ID).
pub fn render_id_grid(ids: &[u32], depth: Option<&[f32]>, img_w: u32, img_h: u32, cols: u32, rows: u32) -> AsciiGrid {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let expected = (u64::from(img_w) * u64::from(img_h)) as usize;
    let use_depth = depth.filter(|d| d.len() >= expected);
    let mut winners = vec![0u32; (cols * rows) as usize];
    let mut unique = BTreeSet::new();
    let mut best_cell: BTreeMap<u32, (u32, u32, u32, [u32; 4])> = BTreeMap::new();
    for r in 0..rows {
        for c in 0..cols {
            let rect = cell_rect_of(img_w, img_h, cols, rows, c, r);
            if expected == 0 || ids.len() < expected { continue; }
            let ys = rect[1]..rect[3].max(rect[1].saturating_add(1)).min(img_h);
            let xs = rect[0]..rect[2].max(rect[0].saturating_add(1)).min(img_w);
            let (win_id, win_hits) = if let Some(db) = use_depth {
                let (mut best_d, mut best_id, mut hits) = (f32::NEG_INFINITY, 0u32, 0u32);
                for y in ys {
                    let off = (y * img_w) as usize;
                    for x in xs.clone() {
                        let idx = off + x as usize;
                        let id = ids[idx];
                        if id == 0 { continue; }
                        hits += 1;
                        let d = if db[idx].is_finite() { db[idx] } else { f32::NEG_INFINITY };
                        if best_id == 0 || d > best_d || (d == best_d && id < best_id) { best_d = d; best_id = id; }
                    }
                }
                (best_id, hits)
            } else {
                let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
                for y in ys {
                    let off = (y * img_w) as usize;
                    for x in xs.clone() {
                        let id = ids[off + x as usize];
                        if id != 0 { *counts.entry(id).or_insert(0) += 1; }
                    }
                }
                counts.into_iter().max_by(|(ia, ca), (ib, cb)| ca.cmp(cb).then(ib.cmp(ia))).unwrap_or((0, 0))
            };
            if win_id != 0 {
                winners[(r * cols + c) as usize] = win_id;
                unique.insert(win_id);
                best_cell.entry(win_id).and_modify(|e| if win_hits > e.0 { *e = (win_hits, c, r, rect); }).or_insert((win_hits, c, r, rect));
            }
        }
    }
    let mut sym_of = BTreeMap::new();
    let mut legend_parts = vec!["' '=0".to_owned()];
    for (i, &id) in unique.iter().enumerate() {
        let ch = ID_SYMS.get(i).map_or('?', |&b| b as char);
        sym_of.insert(id, ch);
        if i < ID_SYMS.len() { legend_parts.push(format!("{ch}=#{id}")); }
    }
    if unique.len() > ID_SYMS.len() { legend_parts.push(format!("?=(+{} more)", unique.len() - ID_SYMS.len())); }
    let lines: Vec<String> = (0..rows)
        .map(|r| {
            (0..cols)
                .map(|c| {
                    let id = winners[(r * cols + c) as usize];
                    if id == 0 { ' ' } else { sym_of[&id] }
                })
                .collect::<String>()
        })
        .collect();
    let mut ranked: Vec<_> = best_cell.into_iter().map(|(id, (h, c, r, rect))| (h, id, hotspot(c, r, rect, id as f32))).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    AsciiGrid {
        cols, rows, img_w, img_h, lines,
        legend: format!("id_map: {}", legend_parts.join(", ")),
        cell_px: (img_w as f32 / cols as f32, img_h as f32 / rows as f32),
        hotspots: ranked.into_iter().take(MAX_HOTSPOTS).map(|(_, _, h)| h).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_dimensions_labels_and_cell_rect_coverage() {
        for &(cols, rows) in &[DEFAULT_GRID, HIRES_GRID, CLARIFY_GRID] {
            let (w, h) = (512, 512);
            let g = render_scalar_max_pool(&vec![0.0; (w * h) as usize], w, h, cols, rows, 0.0, 1.0, "strain");
            assert_eq!((g.cols, g.rows, g.lines.len()), (cols, rows, rows as usize));
            assert!(g.lines.iter().all(|l| l.len() == cols as usize));
            for r in 0..rows {
                let (mut prev_x1, row_y) = (0u32, g.cell_rect(0, r));
                for c in 0..cols {
                    let rect = g.cell_rect(c, r);
                    assert_eq!((rect[0], rect[1], rect[3]), (prev_x1, row_y[1], row_y[3]));
                    assert!(rect[2] > rect[0] && rect[3] > rect[1]);
                    prev_x1 = rect[2];
                }
                assert_eq!(prev_x1, w);
            }
            assert_eq!((g.cell_rect(0, 0)[1], g.cell_rect(cols - 1, rows - 1)[3]), (0, h));
            let j = g.to_json();
            let exp_cols = format!("c00..c{:02}", cols - 1);
            let exp_rows = format!("r00..r{:02}", rows - 1);
            assert_eq!(j.get("col_range").and_then(Json::as_str), Some(exp_cols.as_str()));
            assert_eq!(j.get("row_range").and_then(Json::as_str), Some(exp_rows.as_str()));
            let jl = j.get("lines").and_then(Json::as_array).unwrap();
            assert!(jl[0].as_str().unwrap().starts_with("r00 |"));
            assert!(jl[rows as usize - 1].as_str().unwrap().starts_with(&format!("r{:02} |", rows - 1)));
        }
    }

    #[test]
    fn two_pixel_spike_survives_max_pooling_as_at_symbol() {
        let (w, h) = (512u32, 512u32);
        let mut buf = vec![0.0f32; (w * h) as usize];
        buf[(200 * w + 300) as usize] = 1.0;
        buf[(200 * w + 301) as usize] = 1.0;
        let g = render_scalar_max_pool(&buf, w, h, DEFAULT_GRID.0, DEFAULT_GRID.1, 0.0, 1.0, "seam_leak");
        let (tc, tr) = (((300u64 * u64::from(DEFAULT_GRID.0)) / u64::from(w)) as u32, ((200u64 * u64::from(DEFAULT_GRID.1)) / u64::from(h)) as u32);
        let rect = g.cell_rect(tc, tr);
        assert!(rect[0] <= 300 && 300 < rect[2] && rect[1] <= 200 && 200 < rect[3]);
        assert_eq!(g.lines[tr as usize].as_bytes()[tc as usize], b'@');
        let (exp_c, exp_r) = (format!("c{tc:02}"), format!("r{tr:02}"));
        assert_eq!((g.hotspots.len(), g.hotspots[0].col_label.as_str(), g.hotspots[0].row_label.as_str()), (1, exp_c.as_str(), exp_r.as_str()));
    }

    #[test]
    fn rgba_diff_and_id_grid_pooling() {
        let (w, h) = (64u32, 64u32);
        let a = vec![20u8; (w * h * 4) as usize];
        let mut b = a.clone();
        b[0] = 255;
        let diff = render_rgba_diff_max_pool(&a, &b, w, h, CLARIFY_GRID.0, CLARIFY_GRID.1);
        assert_eq!((diff.lines[0].as_bytes()[0], diff.hotspots[0].value), (b'%', 235.0));
        let (mut ids, mut depth) = (vec![0u32; (w * h) as usize], vec![0.0f32; (w * h) as usize]);
        for y in 0..4 { for x in 0..4 { ids[(y * w + x) as usize] = 42; depth[(y * w + x) as usize] = 0.2; } }
        ids[0] = 7;
        depth[0] = 0.9;
        let wd = render_id_grid(&ids, Some(&depth), w, h, CLARIFY_GRID.0, CLARIFY_GRID.1);
        assert!(wd.lines[0].as_bytes()[0] == b'1' && wd.legend.contains("1=#7"));
        let bm = render_id_grid(&ids, None, w, h, CLARIFY_GRID.0, CLARIFY_GRID.1);
        assert!(bm.lines[0].as_bytes()[0] == b'1' && bm.legend.contains("1=#42"));
    }
}
