//! Pure-Rust PNG contact-sheet compositor with a crisp built-in 5×7 bitmap pixel font
//! (zero third-party dependencies, `#![forbid(unsafe_code)]`).

use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use std::path::Path;

/// One labeled rendered tile placed into a contact sheet.
pub struct Tile {
    pub label: String,
    pub image: Image,
}

/// Composites `tiles` into a `cols`-column contact sheet with dark caption bars and saves PNG.
pub fn save_contact_sheet(
    out_path: &Path,
    title: &str,
    cols: usize,
    tiles: &[Tile],
) -> Result<(u32, u32), String> {
    if tiles.is_empty() || cols == 0 {
        return Err("empty contact sheet".into());
    }
    let tile_w = tiles.iter().map(|t| t.image.width).max().unwrap_or(1);
    let tile_h = tiles.iter().map(|t| t.image.height).max().unwrap_or(1);
    let rows = tiles.len().div_ceil(cols);

    let title_bar_h: u32 = 34;
    let label_bar_h: u32 = 26;
    let pad: u32 = 6;
    let cell_w = tile_w + pad;
    let cell_h = tile_h + label_bar_h + pad;
    let sheet_w = cols as u32 * cell_w + pad;
    let sheet_h = title_bar_h + rows as u32 * cell_h + pad;

    let mut rgba = vec![0u8; (sheet_w * sheet_h * 4) as usize];
    let mut canvas = Canvas { buf: &mut rgba, w: sheet_w, h: sheet_h };
    // Dark studio slate background.
    canvas.fill_rect(0, 0, sheet_w, sheet_h, [22, 24, 30, 255]);
    // Top title bar.
    canvas.fill_rect(0, 0, sheet_w, title_bar_h, [14, 16, 22, 255]);
    canvas.fill_rect(0, title_bar_h - 2, sheet_w, 2, [74, 118, 178, 255]);
    canvas.draw_text(12, 9, title, 2, [238, 242, 248, 255]);

    for (idx, tile) in tiles.iter().enumerate() {
        let r = (idx / cols) as u32;
        let c = (idx % cols) as u32;
        let ox = pad + c * cell_w;
        let oy = title_bar_h + pad + r * cell_h;

        // Cell frame & caption bar.
        canvas.fill_rect(ox, oy, tile_w, label_bar_h, [30, 34, 44, 255]);
        canvas.draw_text(ox + 8, oy + 6, &tile.label, 2, [228, 234, 244, 255]);

        // Blit tile image centered inside tile_w × tile_h.
        let img = &tile.image;
        let dx = ox + (tile_w.saturating_sub(img.width)) / 2;
        let dy = oy + label_bar_h + (tile_h.saturating_sub(img.height)) / 2;
        canvas.fill_rect(ox, oy + label_bar_h, tile_w, tile_h, [34, 38, 46, 255]);
        canvas.blit(dx, dy, img);
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let bytes = png::encode_rgba8(sheet_w, sheet_h, &rgba, Level::Fastest);
    std::fs::write(out_path, bytes).map_err(|e| format!("write {}: {e}", out_path.display()))?;
    Ok((sheet_w, sheet_h))
}

/// Scales an image with crisp nearest/box sampling to fit inside `(max_w, max_h)` preserving aspect.
pub fn fit_image(src: &Image, max_w: u32, max_h: u32) -> Image {
    if src.width <= max_w && src.height <= max_h {
        return src.clone();
    }
    let sx = max_w as f64 / src.width.max(1) as f64;
    let sy = max_h as f64 / src.height.max(1) as f64;
    let s = sx.min(sy);
    let dst_w = ((src.width as f64 * s).round() as u32).max(1);
    let dst_h = ((src.height as f64 * s).round() as u32).max(1);
    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
    for y in 0..dst_h {
        let sy0 = ((y as u64 * src.height as u64) / dst_h as u64).min(src.height as u64 - 1) as u32;
        for x in 0..dst_w {
            let sx0 = ((x as u64 * src.width as u64) / dst_w as u64).min(src.width as u64 - 1) as u32;
            let si = ((sy0 * src.width + sx0) * 4) as usize;
            let di = ((y * dst_w + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
    Image { width: dst_w, height: dst_h, rgba: out }
}

struct Canvas<'a> {
    buf: &'a mut [u8],
    w: u32,
    h: u32,
}

impl Canvas<'_> {
    fn fill_rect(&mut self, x0: u32, y0: u32, w: u32, h: u32, col: [u8; 4]) {
        let x1 = x0.saturating_add(w).min(self.w);
        let y1 = y0.saturating_add(h).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * self.w + x) * 4) as usize;
                self.buf[i..i + 4].copy_from_slice(&col);
            }
        }
    }

    fn blit(&mut self, ox: u32, oy: u32, src: &Image) {
        for y in 0..src.height {
            let ty = oy + y;
            if ty >= self.h {
                break;
            }
            let max_x = src.width.min(self.w.saturating_sub(ox));
            for x in 0..max_x {
                let si = ((y * src.width + x) * 4) as usize;
                let di = ((ty * self.w + (ox + x)) * 4) as usize;
                let a = src.rgba[si + 3] as u16;
                if a == 255 {
                    self.buf[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
                } else if a > 0 {
                    let inv = 255 - a;
                    for c in 0..3 {
                        self.buf[di + c] = ((src.rgba[si + c] as u16 * a + self.buf[di + c] as u16 * inv) / 255) as u8;
                    }
                    self.buf[di + 3] = 255;
                }
            }
        }
    }

    fn draw_text(&mut self, x0: u32, y0: u32, text: &str, scale: u32, col: [u8; 4]) {
        let mut cx = x0;
        let step = 6 * scale;
        for ch in text.chars() {
            if cx + 5 * scale >= self.w {
                break;
            }
            let rows = glyph_5x7(ch.to_ascii_uppercase());
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5u32 {
                    if (bits & (1 << (4 - rx))) != 0 {
                        self.fill_rect(cx + rx * scale, y0 + ry as u32 * scale, scale, scale, col);
                    }
                }
            }
            cx += step;
        }
    }
}

/// Minimal 5×7 uppercase ASCII bitmap font (5 columns × 7 rows, MSB = leftmost column).
fn glyph_5x7(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        _ => [0x00; 7],
    }
}
