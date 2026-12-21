//! Reference-Image / Blueprint Silhouette & Edge Comparator (`reference_sight`).
//!
//! Compares any rendered RGBA8 frame against a reference RGBA8 image (dark-studio render,
//! white-paper artist anatomy sheet, animal profile, car blueprint, or building elevation).
//! Automatically segments foreground from border background, normalizes both subjects into a
//! canonical `128×128` scale-and-translation-invariant grid, and computes:
//! - `silhouette_iou` (`0.0..1.0` exact foreground intersection-over-union),
//! - `hausdorff_p95_pct` & `mean_contour_err_pct` (bidirectional boundary error as % of height,
//!   plus exact `mm` when `subject_height_mm` is supplied),
//! - `edge_f1_score` (Sobel interior structural edge alignment within a 2-pixel tolerance),
//! - `aspect_ratio_rendered` / `aspect_ratio_reference` / `aspect_ratio_delta_pct`,
//! - `band_width_deltas_pct`: signed horizontal width error across 8 vertical bands (`top`..`bot`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_core::dmath;
use specula_core::Json;

use crate::passes::diagnostic_board::RealtimeFrame;

const GRID: usize = 128;

/// Structured silhouette, contour, and internal-edge comparison against a reference image.
#[derive(Clone, Debug, Default)]
pub struct ReferenceCompareReport {
    pub silhouette_iou: f32,
    pub mean_contour_err_pct: f32,
    pub hausdorff_p95_pct: f32,
    pub mean_contour_err_mm: Option<f32>,
    pub hausdorff_p95_mm: Option<f32>,
    pub edge_f1_score: f32,
    pub aspect_ratio_rendered: f32,
    pub aspect_ratio_reference: f32,
    pub aspect_ratio_delta_pct: f32,
    pub band_width_deltas_pct: BTreeMap<String, f32>,
}

impl ReferenceCompareReport {
    pub fn to_json(&self) -> Json {
        let bands = self
            .band_width_deltas_pct
            .iter()
            .map(|(k, &v)| (k.as_str(), Json::from(round2(v))))
            .collect::<Vec<_>>();
        let mut fields = vec![
            ("silhouette_iou", Json::from(round3(self.silhouette_iou))),
            ("mean_contour_err_pct", Json::from(round2(self.mean_contour_err_pct))),
            ("hausdorff_p95_pct", Json::from(round2(self.hausdorff_p95_pct))),
            ("edge_f1_score", Json::from(round3(self.edge_f1_score))),
            ("aspect_ratio_rendered", Json::from(round3(self.aspect_ratio_rendered))),
            ("aspect_ratio_reference", Json::from(round3(self.aspect_ratio_reference))),
            ("aspect_ratio_delta_pct", Json::from(round2(self.aspect_ratio_delta_pct))),
            ("band_width_deltas_pct", Json::obj(bands)),
        ];
        if let Some(v) = self.mean_contour_err_mm {
            fields.push(("mean_contour_err_mm", Json::from(round2(v))));
        }
        if let Some(v) = self.hausdorff_p95_mm {
            fields.push(("hausdorff_p95_mm", Json::from(round2(v))));
        }
        Json::obj(fields)
    }
}

struct NormSubject {
    mask: Vec<bool>,
    edges: Vec<bool>,
    aspect: f32,
    valid: bool,
}

/// Compares `rendered` against `reference` (optionally scaling contour errors into millimetres
/// using `subject_height_mm`, e.g. `Some(235.0)` for a human head or `Some(1800.0)` for full body).
pub fn compare_against_reference(
    rendered: RealtimeFrame<'_>,
    reference: RealtimeFrame<'_>,
    subject_height_mm: Option<f32>,
) -> ReferenceCompareReport {
    let mut rep = ReferenceCompareReport::default();
    let a = extract_normalized(rendered);
    let b = extract_normalized(reference);
    if !a.valid || !b.valid {
        return rep;
    }

    rep.aspect_ratio_rendered = a.aspect;
    rep.aspect_ratio_reference = b.aspect;
    if b.aspect > 1e-4 {
        rep.aspect_ratio_delta_pct = ((a.aspect - b.aspect) / b.aspect) * 100.0;
    }

    // 1. Silhouette IoU on canonical 128×128 grid.
    let mut inter = 0u32;
    let mut union = 0u32;
    for i in 0..(GRID * GRID) {
        if a.mask[i] && b.mask[i] { inter += 1; }
        if a.mask[i] || b.mask[i] { union += 1; }
    }
    rep.silhouette_iou = if union > 0 { inter as f32 / union as f32 } else { 0.0 };

    // 2. Bidirectional boundary chamfer & 95th-percentile Hausdorff distance.
    let bnd_a = extract_boundary_pts(&a.mask);
    let bnd_b = extract_boundary_pts(&b.mask);
    if !bnd_a.is_empty() && !bnd_b.is_empty() {
        let mut dists = Vec::with_capacity(bnd_a.len() + bnd_b.len());
        let push_dir = |src: &[(f32, f32)], dst: &[(f32, f32)], out: &mut Vec<f32>| {
            for &(sx, sy) in src {
                let mut best = f32::INFINITY;
                for &(dx, dy) in dst {
                    let d2 = (sx - dx) * (sx - dx) + (sy - dy) * (sy - dy);
                    if d2 < best { best = d2; }
                }
                if best.is_finite() {
                    out.push(best.sqrt() / GRID as f32 * 100.0);
                }
            }
        };
        push_dir(&bnd_a, &bnd_b, &mut dists);
        push_dir(&bnd_b, &bnd_a, &mut dists);
        dists.sort_by(|x, y| x.total_cmp(y));
        let sum: f64 = dists.iter().map(|&v| v as f64).sum();
        rep.mean_contour_err_pct = (sum / dists.len().max(1) as f64) as f32;
        rep.hausdorff_p95_pct = percentile(&dists, 0.95);
        if let Some(hm) = subject_height_mm {
            rep.mean_contour_err_mm = Some(rep.mean_contour_err_pct * 0.01 * hm);
            rep.hausdorff_p95_mm = Some(rep.hausdorff_p95_pct * 0.01 * hm);
        }
    }

    // 3. Sobel structural internal-edge F1 score (within 2-pixel neighborhood tolerance).
    let (mut ea_tot, mut ea_hit) = (0u32, 0u32);
    let (mut eb_tot, mut eb_hit) = (0u32, 0u32);
    for y in 0..GRID {
        for x in 0..GRID {
            let i = y * GRID + x;
            if a.edges[i] {
                ea_tot += 1;
                if has_neighbor(&b.edges, x, y, 2) { ea_hit += 1; }
            }
            if b.edges[i] {
                eb_tot += 1;
                if has_neighbor(&a.edges, x, y, 2) { eb_hit += 1; }
            }
        }
    }
    let prec = if ea_tot > 0 { ea_hit as f32 / ea_tot as f32 } else { 0.0 };
    let rec = if eb_tot > 0 { eb_hit as f32 / eb_tot as f32 } else { 0.0 };
    rep.edge_f1_score = if prec + rec > 1e-6 { 2.0 * prec * rec / (prec + rec) } else { 0.0 };

    // 4. 8 vertical-band horizontal width deltas (rendered width minus reference width, % of grid).
    let band_h = GRID / 8;
    for bi in 0..8usize {
        let y0 = bi * band_h;
        let y1 = ((bi + 1) * band_h).min(GRID);
        let wa = band_mean_width(&a.mask, y0, y1);
        let wb = band_mean_width(&b.mask, y0, y1);
        rep.band_width_deltas_pct
            .insert(format!("band_{bi}"), ((wa - wb) / GRID as f32) * 100.0);
    }

    rep
}

fn extract_normalized(frame: RealtimeFrame<'_>) -> NormSubject {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let empty = NormSubject { mask: Vec::new(), edges: Vec::new(), aspect: 0.0, valid: false };
    if w < 4 || h < 4 || frame.rgba.len() < w * h * 4 {
        return empty;
    }
    let rgb = |x: usize, y: usize| -> [f32; 3] {
        let o = (y * w + x) * 4;
        [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32]
    };
    // Dual-tone & gradient-safe foreground segmentation via 4-edge border flood-fill:
    // uses the top corners (`(0,0)`, `(w-1,0)`) and uniform left/right studio margin rows as
    // background references — NEVER sampling `(w/2, 0)` or `(w/2, h-1)` which can hit the
    // centered subject's head or chest in tight portraits (especially neutral-grey clay!).
    let mut is_bg = vec![false; w * h];
    let mut queue: Vec<(usize, usize)> = Vec::with_capacity(2 * (w + h));
    let row_l: Vec<[f32; 3]> = (0..h).map(|y| rgb(0, y)).collect();
    let row_r: Vec<[f32; 3]> = (0..h).map(|y| rgb(w - 1, y)).collect();
    let tl_c = rgb(0, 0);
    let tr_c = rgb(w - 1, 0);
    let l1 = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    // A row's left/right border is studio background when both margins agree (wall, floor, or
    // white paper) OR when a margin matches the top-sky corner (handles asymmetric silhouettes).
    let row_l_bg: Vec<bool> = (0..h)
        .map(|y| l1(row_l[y], row_r[y]) < 24.0 || l1(row_l[y], tl_c).min(l1(row_l[y], tr_c)) < 28.0)
        .collect();
    let row_r_bg: Vec<bool> = (0..h)
        .map(|y| l1(row_l[y], row_r[y]) < 24.0 || l1(row_r[y], tl_c).min(l1(row_r[y], tr_c)) < 28.0)
        .collect();
    let bot_bg_ref: Option<[f32; 3]> = (0..h).rev().find_map(|y| {
        if l1(row_l[y], row_r[y]) < 24.0 {
            Some([
                0.5 * (row_l[y][0] + row_r[y][0]),
                0.5 * (row_l[y][1] + row_r[y][1]),
                0.5 * (row_l[y][2] + row_r[y][2]),
            ])
        } else {
            None
        }
    });
    for x in 0..w {
        let tc = rgb(x, 0);
        if l1(tc, tl_c).min(l1(tc, tr_c)) < 28.0 {
            is_bg[x] = true;
            queue.push((x, 0));
        }
        if let Some(bc) = bot_bg_ref {
            let p = rgb(x, h - 1);
            if l1(p, bc) < 28.0 {
                let i = (h - 1) * w + x;
                is_bg[i] = true;
                queue.push((x, h - 1));
            }
        }
    }
    for y in 1..(h - 1) {
        if row_l_bg[y] {
            let i = y * w;
            if !is_bg[i] { is_bg[i] = true; queue.push((0, y)); }
        }
        if row_r_bg[y] {
            let i = y * w + (w - 1);
            if !is_bg[i] { is_bg[i] = true; queue.push((w - 1, y)); }
        }
    }
    let mut head = 0usize;
    while head < queue.len() {
        let (cx, cy) = queue[head];
        head += 1;
        let cc = rgb(cx, cy);
        let nbrs = [
            (cx.wrapping_sub(1), cy),
            (cx + 1, cy),
            (cx, cy.wrapping_sub(1)),
            (cx, cy + 1),
        ];
        for (nx, ny) in nbrs {
            if nx >= w || ny >= h { continue; }
            let ni = ny * w + nx;
            if is_bg[ni] { continue; }
            let nc = rgb(nx, ny);
            let mut near_border = l1(nc, tl_c).min(l1(nc, tr_c));
            if row_l_bg[ny] { near_border = near_border.min(l1(nc, row_l[ny])); }
            if row_r_bg[ny] { near_border = near_border.min(l1(nc, row_r[ny])); }
            if let Some(bc) = bot_bg_ref { near_border = near_border.min(l1(nc, bc)); }
            if near_border < 28.0 && l1(nc, cc) < 24.0 {
                is_bg[ni] = true;
                queue.push((nx, ny));
            }
        }
    }

    let mut raw_fg = vec![false; w * h];
    let mut raw_luma = vec![0.0f32; w * h];
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0usize, h, 0usize);
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let c = rgb(x, y);
            raw_luma[row + x] = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            if !is_bg[row + x] {
                raw_fg[row + x] = true;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return empty;
    }
    let bw = (x1 - x0 + 1) as f32;
    let bh = (y1 - y0 + 1) as f32;
    let aspect = bw / bh;
    // Uniform-scale normalization into 128×128 (centered horizontally, matching full height).
    let scale = (GRID as f32 - 8.0) / bh.max(bw).max(1.0);
    let cx_src = 0.5 * (x0 + x1) as f32;
    let cy_src = 0.5 * (y0 + y1) as f32;
    let half_g = 0.5 * GRID as f32;

    let mut mask = vec![false; GRID * GRID];
    let mut luma_g = vec![0.0f32; GRID * GRID];
    for gy in 0..GRID {
        let sy = dmath::round(cy_src + (gy as f32 + 0.5 - half_g) / scale) as isize;
        for gx in 0..GRID {
            let sx = dmath::round(cx_src + (gx as f32 + 0.5 - half_g) / scale) as isize;
            if sx >= 0 && sx < w as isize && sy >= 0 && sy < h as isize {
                let si = sy as usize * w + sx as usize;
                mask[gy * GRID + gx] = raw_fg[si];
                luma_g[gy * GRID + gx] = raw_luma[si];
            }
        }
    }

    // Sobel interior structural edge map on normalized foreground.
    let mut edges = vec![false; GRID * GRID];
    for y in 1..(GRID - 1) {
        for x in 1..(GRID - 1) {
            let i = y * GRID + x;
            if !mask[i] { continue; }
            let l = |xx: usize, yy: usize| luma_g[yy * GRID + xx];
            let gx = -l(x - 1, y - 1) + l(x + 1, y - 1) - 2.0 * l(x - 1, y) + 2.0 * l(x + 1, y)
                - l(x - 1, y + 1) + l(x + 1, y + 1);
            let gy = -l(x - 1, y - 1) - 2.0 * l(x, y - 1) - l(x + 1, y - 1)
                + l(x - 1, y + 1) + 2.0 * l(x, y + 1) + l(x + 1, y + 1);
            if (gx * gx + gy * gy).sqrt() > 68.0 {
                edges[i] = true;
            }
        }
    }

    NormSubject { mask, edges, aspect, valid: true }
}

fn extract_boundary_pts(mask: &[bool]) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    for y in 1..(GRID - 1) {
        for x in 1..(GRID - 1) {
            let i = y * GRID + x;
            if !mask[i] { continue; }
            if !mask[i - 1] || !mask[i + 1] || !mask[i - GRID] || !mask[i + GRID] {
                pts.push((x as f32, y as f32));
            }
        }
    }
    pts
}

fn has_neighbor(grid: &[bool], x: usize, y: usize, rad: usize) -> bool {
    let x0 = x.saturating_sub(rad);
    let x1 = (x + rad).min(GRID - 1);
    let y0 = y.saturating_sub(rad);
    let y1 = (y + rad).min(GRID - 1);
    for yy in y0..=y1 {
        let row = yy * GRID;
        for xx in x0..=x1 {
            if grid[row + xx] { return true; }
        }
    }
    false
}

fn band_mean_width(mask: &[bool], y0: usize, y1: usize) -> f32 {
    let mut sum = 0.0f32;
    let mut rows = 0u32;
    for y in y0..y1 {
        let row = y * GRID;
        let (mut l, mut r) = (GRID, 0usize);
        for x in 0..GRID {
            if mask[row + x] {
                l = l.min(x);
                r = r.max(x);
            }
        }
        if r >= l {
            sum += (r - l + 1) as f32;
            rows += 1;
        }
    }
    if rows > 0 { sum / rows as f32 } else { 0.0 }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { return 0.0; }
    let idx = dmath::round(((sorted.len() - 1) as f32) * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 }
}

#[inline]
fn round3(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 1000.0) / 1000.0) as f64 }
}
