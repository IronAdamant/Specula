//! PNG encode (RGBA8) and decode (common colour types → RGBA8).

use crate::checksum::{crc32, crc32_update};
use crate::deflate::{self, Level};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8, row-major, top row first. `len == width * height * 4`.
    pub rgba: Vec<u8>,
}

/// The 8-byte PNG file signature.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// IDAT payloads are split into chunks of at most this many bytes.
const IDAT_CHUNK: usize = 1 << 20;

/// Decoder refuses images with more pixels than this (1 GiB of RGBA8) instead of allocating.
pub const MAX_PIXELS: u64 = 1 << 28;

/// Encode RGBA8 pixels (top row first). Panics if `rgba.len() != width * height * 4`.
/// Uses adaptive per-row filtering (pick the filter with smallest sum of abs values) and zlib.
/// Large images are filtered and compressed on [`deflate::available_threads`] threads; the
/// bytes are the same for any thread count (see [`encode_rgba8_threads`]).
///
/// For agent captures, [`Level::Fastest`] is about 4x as fast as [`Level::Default`] at about the
/// same size (often smaller), because rendered frames are dithered and LZ77 finds little in them.
pub fn encode_rgba8(width: u32, height: u32, rgba: &[u8], level: Level) -> Vec<u8> {
    encode_rgba8_threads(width, height, rgba, level, deflate::available_threads())
}

/// [`encode_rgba8`] with at most `threads` threads (0 or 1 = the calling thread only). The
/// output is byte-identical for every thread count.
pub fn encode_rgba8_threads(width: u32, height: u32, rgba: &[u8], level: Level, threads: usize) -> Vec<u8> {
    encode_with_filter(width, height, rgba, level, None, threads)
}

/// Encoder core; `force_filter` pins every row to one filter type (tests use it to exercise
/// each unfilter path).
fn encode_with_filter(
    width: u32,
    height: u32,
    rgba: &[u8],
    level: Level,
    force_filter: Option<u8>,
    threads: usize,
) -> Vec<u8> {
    let stride = width as usize * 4;
    assert_eq!(
        rgba.len(),
        stride * height as usize,
        "encode_rgba8: rgba has {} bytes, expected {width}×{height}×4",
        rgba.len()
    );
    // Rows are filtered inside the compression workers, band by band.
    let rows = FilteredRows::new(rgba, stride, height as usize, force_filter);
    let z = deflate::zlib_compress_source(&rows, level, threads);

    let mut out = Vec::with_capacity(z.len() + 64);
    out.extend_from_slice(&SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // colour type: RGBA
    // compression 0, filter method 0, interlace 0
    write_chunk(&mut out, b"IHDR", &ihdr);
    for part in z.chunks(IDAT_CHUNK) {
        write_chunk(&mut out, b"IDAT", part);
    }
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_update(crc32(kind), data).to_be_bytes());
}

/// Paeth predictor (PNG spec §9.4).
#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    // With p = a + b - c: |p - a| = |b - c|, |p - b| = |a - c|, |p - c| = |a + b - 2c|.
    // Written as selects so the encoder's filter loops vectorise.
    let (a16, b16, c16) = (i16::from(a), i16::from(b), i16::from(c));
    let pa = (b16 - c16).abs();
    let pb = (a16 - c16).abs();
    let pc = (a16 + b16 - 2 * c16).abs();
    let bc = if pb <= pc { b } else { c };
    if pa <= pb && pa <= pc {
        a
    } else {
        bc
    }
}

/// Bytes per complete pixel for the filters (8-bit RGBA).
const BPP: usize = 4;

/// The filtered image stream (per line: a filter-type byte, then the filtered row), computed on
/// demand for the byte range each compression band needs. Each line depends only on the
/// unfiltered input, so bands can be filtered on any thread, in any order, with the same result.
///
/// A line wholly inside the range is filtered adaptively in one pass. For a line the range only
/// partly covers, the filter type (which depends on the whole row) is chosen once and cached in
/// `types`, and only the covered bytes are filtered, so a row wider than a band costs O(width)
/// in total rather than O(width) per band.
struct FilteredRows<'a> {
    rgba: &'a [u8],
    stride: usize,
    height: usize,
    force: Option<u8>,
    types: Vec<OnceLock<u8>>,
}

impl<'a> FilteredRows<'a> {
    fn new(rgba: &'a [u8], stride: usize, height: usize, force: Option<u8>) -> Self {
        FilteredRows { rgba, stride, height, force, types: (0..height).map(|_| OnceLock::new()).collect() }
    }

    /// Row `y` and the row above it (`None` for the first row, which predicts from zeros).
    fn rows(&self, y: usize) -> (&'a [u8], Option<&'a [u8]>) {
        let s = self.stride;
        let up = if y == 0 { None } else { Some(&self.rgba[(y - 1) * s..y * s]) };
        (&self.rgba[y * s..(y + 1) * s], up)
    }

    /// Filter type of row `y`, computed once by whichever band needs it first.
    fn row_type(&self, y: usize) -> u8 {
        *self.types[y].get_or_init(|| {
            self.force.unwrap_or_else(|| {
                let (row, up) = self.rows(y);
                choose_filter(row, up)
            })
        })
    }
}

impl deflate::Source for FilteredRows<'_> {
    fn total_len(&self) -> usize {
        (self.stride + 1) * self.height
    }

    fn bytes<'s>(&'s self, range: std::ops::Range<usize>, scratch: &'s mut Vec<u8>) -> &'s [u8] {
        let line = self.stride + 1;
        scratch.clear();
        scratch.resize(range.len(), 0);
        // Whole-line filtering state, allocated only if some line fits wholly in the range.
        let mut whole: Option<LineFilter> = None;
        let mut span = Vec::new();
        let mut pos = range.start;
        while pos < range.end {
            let y = pos / line;
            let (a, b) = (pos - y * line, (range.end - y * line).min(line));
            let out = &mut scratch[pos - range.start..pos - range.start + (b - a)];
            let (row, up) = self.rows(y);
            if a == 0 && b == line {
                whole.get_or_insert_with(|| LineFilter::new(self.stride)).filter(row, up, self.force, out);
            } else {
                // Line byte 0 is the filter type; line byte `i > 0` is row byte `i - 1`.
                let t = self.row_type(y);
                let (out, from) = if a == 0 {
                    out[0] = t;
                    (&mut out[1..], 0)
                } else {
                    (out, a - 1)
                };
                out.copy_from_slice(filter_span(t, row, up, from, b - 1, &mut span));
            }
            pos += b - a;
        }
        scratch
    }
}

/// Adaptive filtering of whole lines: every filter type is tried and the cheapest kept.
struct LineFilter {
    zero_row: Vec<u8>,
    candidates: [Vec<u8>; 5],
}

impl LineFilter {
    fn new(stride: usize) -> Self {
        LineFilter { zero_row: vec![0; stride], candidates: std::array::from_fn(|_| vec![0; stride]) }
    }

    /// Write `row`'s line (filter type byte, then the filtered bytes) to `out`. Adaptive selection
    /// uses the "minimum sum of absolute differences" heuristic (bytes read as signed); ties go to
    /// the lowest filter type, exactly as in [`choose_filter`].
    fn filter(&mut self, row: &[u8], up: Option<&[u8]>, force: Option<u8>, out: &mut [u8]) {
        let up = up.unwrap_or(&self.zero_row);
        let types: &[u8] = match force {
            Some(t) => &[t][..],
            None => &[0, 1, 2, 3, 4][..],
        };
        let mut best = (u64::MAX, 0u8);
        for &t in types {
            let buf = &mut self.candidates[t as usize];
            apply_filter(t, row, up, buf);
            let cost = filter_cost(buf);
            if cost < best.0 {
                best = (cost, t);
            }
        }
        out[0] = best.1;
        out[1..].copy_from_slice(&self.candidates[best.1 as usize]);
    }
}

/// The adaptive filter type for `row`, computed in cache-sized chunks so a very wide row needs no
/// row-sized buffers. Same choice as [`LineFilter::filter`].
fn choose_filter(row: &[u8], up: Option<&[u8]>) -> u8 {
    const CHUNK: usize = 16 * 1024;
    let mut costs = [0u64; 5];
    let mut span = Vec::new();
    let mut a = 0;
    while a < row.len() {
        let b = (a + CHUNK).min(row.len());
        for (t, cost) in costs.iter_mut().enumerate() {
            *cost += filter_cost(filter_span(t as u8, row, up, a, b, &mut span));
        }
        a = b;
    }
    let mut best = (u64::MAX, 0u8);
    for (t, &cost) in costs.iter().enumerate() {
        if cost < best.0 {
            best = (cost, t as u8);
        }
    }
    best.1
}

/// Filter type `t` applied to `row[a..b]` only (with `up` the row above, `None` for zeros),
/// computed in `buf`. Starts up to one pixel early so every byte has its left neighbour.
fn filter_span<'b>(t: u8, row: &[u8], up: Option<&[u8]>, a: usize, b: usize, buf: &'b mut Vec<u8>) -> &'b [u8] {
    let s = a.saturating_sub(BPP);
    let zeros;
    let up = match up {
        Some(u) => &u[s..b],
        None => {
            zeros = vec![0u8; b - s];
            &zeros[..]
        }
    };
    buf.clear();
    buf.resize(b - s, 0);
    // The first `a - s` outputs lack left neighbours unless `s == 0` (the true row start);
    // they are dropped.
    apply_filter(t, &row[s..b], up, buf);
    &buf[a - s..]
}

/// Sum of the filtered bytes read as signed magnitudes (the adaptive filter's cost).
fn filter_cost(buf: &[u8]) -> u64 {
    // u32 lanes vectorise; 64 Ki bytes of at most 128 each cannot overflow them.
    buf.chunks(1 << 16).map(|c| u64::from(c.iter().map(|&b| u32::from((b as i8).unsigned_abs())).sum::<u32>())).sum()
}

/// Apply filter `t` to `row` (with `up` the unfiltered row above, zeros for the first row).
/// The first pixel has no left neighbour; the rest run as bounds-check-free loops over equal-
/// length slices so they vectorise.
fn apply_filter(t: u8, row: &[u8], up: &[u8], out: &mut [u8]) {
    let n = row.len();
    let k = BPP.min(n);
    let (out_head, out) = out.split_at_mut(k);
    let (cur, left) = (&row[k..], &row[..n - k]);
    let (up_head, up_rest, up_left) = (&up[..k], &up[k..n], &up[..n - k]);
    let m = out.len();
    let (cur, left, up_rest, up_left) = (&cur[..m], &left[..m], &up_rest[..m], &up_left[..m]);
    match t {
        0 => {
            out_head.copy_from_slice(&row[..k]);
            out.copy_from_slice(cur);
        }
        1 => {
            out_head.copy_from_slice(&row[..k]);
            for i in 0..m {
                out[i] = cur[i].wrapping_sub(left[i]);
            }
        }
        2 => {
            for i in 0..k {
                out_head[i] = row[i].wrapping_sub(up_head[i]);
            }
            for i in 0..m {
                out[i] = cur[i].wrapping_sub(up_rest[i]);
            }
        }
        3 => {
            for i in 0..k {
                out_head[i] = row[i].wrapping_sub(up_head[i] / 2);
            }
            for i in 0..m {
                out[i] = cur[i].wrapping_sub(((u16::from(left[i]) + u16::from(up_rest[i])) / 2) as u8);
            }
        }
        _ => {
            // Paeth with no left neighbours predicts the byte above.
            for i in 0..k {
                out_head[i] = row[i].wrapping_sub(up_head[i]);
            }
            for i in 0..m {
                out[i] = cur[i].wrapping_sub(paeth(left[i], up_rest[i], up_left[i]));
            }
        }
    }
}

/// Decode 8-bit PNGs of colour types 0 (grey), 2 (RGB), 3 (palette, incl. tRNS), 4 (grey+alpha)
/// and 6 (RGBA) to RGBA8, stored plain or interlaced (Adam7): an interlaced file decodes to the
/// same pixels as the same picture stored plain. Validates chunk CRCs, and that the inflated data
/// is exactly as long as the header says. 16-bit and sub-byte (1, 2, 4-bit) depths → error.
pub fn decode(bytes: &[u8]) -> Result<Image, PngError> {
    decode_with_max_pixels(bytes, MAX_PIXELS)
}

/// [`decode`] with an explicit pixel-count ceiling (clamped to [`MAX_PIXELS`]).
/// Images whose `width * height` exceeds `max_pixels` are rejected from IHDR before inflating or
/// allocating pixel buffers.
pub fn decode_with_max_pixels(bytes: &[u8], max_pixels: u64) -> Result<Image, PngError> {
    let pixel_limit = max_pixels.min(MAX_PIXELS);
    if bytes.len() < 8 || bytes[..8] != SIGNATURE {
        return Err(PngError::new("missing PNG signature"));
    }
    let mut pos = 8;
    let mut header: Option<Header> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns: Option<Vec<u8>> = None;
    let mut idat = Vec::new();
    let mut seen_iend = false;
    while !seen_iend {
        if bytes.len() < pos + 12 {
            return Err(PngError::new(format!("truncated chunk header at byte {pos}")));
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        if len > i32::MAX as usize {
            return Err(PngError::new(format!("chunk length {len} at byte {pos} exceeds 2^31-1")));
        }
        let kind: [u8; 4] = bytes[pos + 4..pos + 8].try_into().unwrap();
        let name = String::from_utf8_lossy(&kind).into_owned();
        let Some(data) = bytes.get(pos + 8..pos + 8 + len) else {
            return Err(PngError::new(format!("chunk {name} at byte {pos} is truncated")));
        };
        let Some(crc_bytes) = bytes.get(pos + 8 + len..pos + 12 + len) else {
            return Err(PngError::new(format!("chunk {name} at byte {pos} is missing its CRC")));
        };
        let stored = u32::from_be_bytes(crc_bytes.try_into().unwrap());
        let actual = crc32_update(crc32(&kind), data);
        if stored != actual {
            return Err(PngError::new(format!(
                "CRC mismatch in chunk {name} at byte {pos}: stored {stored:#010x}, computed {actual:#010x}"
            )));
        }
        if header.is_none() && &kind != b"IHDR" {
            return Err(PngError::new(format!("first chunk is {name}, expected IHDR")));
        }
        match &kind {
            b"IHDR" => {
                if header.is_some() {
                    return Err(PngError::new("duplicate IHDR chunk"));
                }
                header = Some(Header::parse(data, pixel_limit)?);
            }
            b"PLTE" => {
                if !len.is_multiple_of(3) || len == 0 || len > 256 * 3 {
                    return Err(PngError::new(format!("PLTE length {len} is invalid")));
                }
                palette = data.chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => trns = Some(data.to_vec()),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => seen_iend = true,
            _ => {
                if kind[0] & 0x20 == 0 {
                    return Err(PngError::new(format!("unsupported critical chunk {name}")));
                }
                // Ancillary chunks (text, gamma, …) are ignored.
            }
        }
        pos += 12 + len;
    }
    let h = header.expect("IHDR checked above");
    if idat.is_empty() {
        return Err(PngError::new("no IDAT chunks"));
    }

    // No size below can overflow: `Header::parse` holds width × height ≤ MAX_PIXELS (2^28), so a
    // row is at most 2^30 bytes, and the inflated length (the pixels' bytes, at most 2^30, plus
    // one filter byte per line: `height` lines plain, at most 15·height/8 + 7 over Adam7's seven
    // passes) stays under 2^31, within `usize` on 32- and 64-bit targets alike.
    let channels = h.channels();
    let (width, height) = (h.width as usize, h.height as usize);
    let stride = width * channels;
    let passes = h.interlaced.then(|| adam7_passes(width, height, channels));
    let (expected, kind) = match &passes {
        Some(p) => (p.iter().map(|p| p.bytes).sum(), " interlaced (Adam7)"),
        None => ((stride + 1) * height, ""),
    };
    // The inflater stops at `expected` bytes, so a longer stream allocates no more than that.
    let mut raw = deflate::zlib_decompress_limited(&idat, expected, true).map_err(|e| {
        if e.message == format!("decompressed data exceeds the {expected}-byte limit") {
            PngError::new(format!(
                "image data is longer than the {expected} bytes expected for {width}×{height}{kind}"
            ))
        } else {
            PngError::new(format!("image data: {}", e.message))
        }
    })?;
    drop(idat);
    if raw.len() != expected {
        return Err(PngError::new(format!(
            "image data is {} bytes, shorter than the {expected} expected for {width}×{height}{kind}",
            raw.len()
        )));
    }
    let n = width * height;
    let rgba = match passes {
        None => {
            unfilter_in_place(&mut raw, 0, stride, height, channels, None)?;
            // Drop each line's filter byte, moving the rows down in place.
            for y in 0..height {
                let line = y * (stride + 1);
                raw.copy_within(line + 1..line + 1 + stride, y * stride);
            }
            raw.truncate(stride * height);
            let pixels = raw;
            match h.color_type {
                0 => {
                    let key = trns_key::<1>(&trns)?.map(|k| k[0]);
                    let mut rgba = Vec::with_capacity(n * 4);
                    for &g in &pixels {
                        let a = if key == Some(g as u16) { 0 } else { 255 };
                        rgba.extend_from_slice(&[g, g, g, a]);
                    }
                    rgba
                }
                2 => {
                    let key = trns_key::<3>(&trns)?;
                    let mut rgba = Vec::with_capacity(n * 4);
                    for px in pixels.as_chunks::<3>().0 {
                        let rgb = [px[0] as u16, px[1] as u16, px[2] as u16];
                        let a = if key == Some(rgb) { 0 } else { 255 };
                        rgba.extend_from_slice(&[px[0], px[1], px[2], a]);
                    }
                    rgba
                }
                3 => {
                    apply_palette_trns(&mut palette, &trns)?;
                    let mut rgba = Vec::with_capacity(n * 4);
                    for &i in &pixels {
                        let entry = palette.get(i as usize).ok_or_else(|| {
                            PngError::new(format!("palette index {i} out of range ({} entries)", palette.len()))
                        })?;
                        rgba.extend_from_slice(entry);
                    }
                    rgba
                }
                4 => {
                    let mut rgba = Vec::with_capacity(n * 4);
                    for px in pixels.as_chunks::<2>().0 {
                        rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                    }
                    rgba
                }
                _ => pixels,
            }
        }
        Some(passes) => {
            // Unfilter every pass in place first, then scatter directly into RGBA8 so we never
            // hold an intermediate full-frame `pixels` buffer alongside `raw` and `rgba`.
            for (pass_idx, p) in passes.iter().enumerate() {
                if p.bytes == 0 {
                    continue;
                }
                let line = p.width * channels + 1;
                unfilter_in_place(&mut raw, p.offset, line - 1, p.height, channels, Some(pass_idx + 1))?;
            }
            let grey_key = if h.color_type == 0 { trns_key::<1>(&trns)?.map(|k| k[0]) } else { None };
            let rgb_key = if h.color_type == 2 { trns_key::<3>(&trns)? } else { None };
            if h.color_type == 3 {
                apply_palette_trns(&mut palette, &trns)?;
            }
            let mut rgba = vec![0u8; n * 4];
            for p in &passes {
                if p.bytes == 0 {
                    continue;
                }
                let line = p.width * channels + 1;
                for j in 0..p.height {
                    let src = p.offset + j * line + 1;
                    let y = p.y0 + j * p.dy;
                    for i in 0..p.width {
                        let x = p.x0 + i * p.dx;
                        let s = src + i * channels;
                        let d = (y * width + x) * 4;
                        let px = match h.color_type {
                            0 => {
                                let g = raw[s];
                                let a = if grey_key == Some(g as u16) { 0 } else { 255 };
                                [g, g, g, a]
                            }
                            2 => {
                                let (r, g, b) = (raw[s], raw[s + 1], raw[s + 2]);
                                let a = if rgb_key == Some([r as u16, g as u16, b as u16]) { 0 } else { 255 };
                                [r, g, b, a]
                            }
                            3 => {
                                let idx = raw[s];
                                *palette.get(idx as usize).ok_or_else(|| {
                                    PngError::new(format!(
                                        "palette index {idx} out of range ({} entries)",
                                        palette.len()
                                    ))
                                })?
                            }
                            4 => [raw[s], raw[s], raw[s], raw[s + 1]],
                            _ => [raw[s], raw[s + 1], raw[s + 2], raw[s + 3]],
                        };
                        rgba[d..d + 4].copy_from_slice(&px);
                    }
                }
            }
            drop(raw);
            rgba
        }
    };
    Ok(Image { width: h.width, height: h.height, rgba })
}

fn apply_palette_trns(palette: &mut [[u8; 4]], trns: &Option<Vec<u8>>) -> Result<(), PngError> {
    if palette.is_empty() {
        return Err(PngError::new("palette image without PLTE chunk"));
    }
    if let Some(t) = trns {
        if t.len() > palette.len() {
            return Err(PngError::new("tRNS has more entries than PLTE"));
        }
        for (entry, &a) in palette.iter_mut().zip(t) {
            entry[3] = a;
        }
    }
    Ok(())
}

/// Parsed IHDR (only the supported subset gets past [`Header::parse`]).
struct Header {
    width: u32,
    height: u32,
    color_type: u8,
    /// Interlace method 1 (Adam7); method 0 is `false`, any other is refused.
    interlaced: bool,
}

/// Adam7's seven passes (PNG specification, "Adam7 interlacing"), in their order in the file:
/// pass `n` is the reduced image of the pixels at `(x0 + i·dx, y0 + j·dy)`, given as
/// `(x0, y0, dx, dy)`.
const ADAM7: [(usize, usize, usize, usize); 7] =
    [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

/// One Adam7 pass of a picture: its place in the grid, its size in pixels, and where its lines
/// start in the inflated data and how many bytes they take.
#[derive(Clone, Copy, Debug)]
struct Pass {
    x0: usize,
    y0: usize,
    dx: usize,
    dy: usize,
    width: usize,
    height: usize,
    offset: usize,
    bytes: usize,
}

/// The seven passes of a `width`×`height` picture of `channels`-byte pixels. A pass's width is
/// `ceil((width - x0) / dx)` (zero when `width <= x0`), its height likewise; a pass with no width
/// or no height has no bytes at all, not even filter bytes. The passes follow one another in the
/// inflated data, each line a filter byte and then the pass's row.
fn adam7_passes(width: usize, height: usize, channels: usize) -> [Pass; 7] {
    let mut offset = 0;
    ADAM7.map(|(x0, y0, dx, dy)| {
        let pw = if width > x0 { (width - x0).div_ceil(dx) } else { 0 };
        let ph = if height > y0 { (height - y0).div_ceil(dy) } else { 0 };
        let bytes = if pw == 0 || ph == 0 { 0 } else { (pw * channels + 1) * ph };
        let pass = Pass { x0, y0, dx, dy, width: pw, height: ph, offset, bytes };
        offset += bytes;
        pass
    })
}

impl Header {
    fn parse(d: &[u8], max_pixels: u64) -> Result<Header, PngError> {
        if d.len() != 13 {
            return Err(PngError::new(format!("IHDR length is {}, expected 13", d.len())));
        }
        let width = u32::from_be_bytes(d[0..4].try_into().unwrap());
        let height = u32::from_be_bytes(d[4..8].try_into().unwrap());
        let (depth, color_type, compression, filter, interlace) = (d[8], d[9], d[10], d[11], d[12]);
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(PngError::new(format!("invalid image size {width}×{height}")));
        }
        if u64::from(width) * u64::from(height) > max_pixels {
            return Err(PngError::new(format!("image {width}×{height} exceeds the {max_pixels}-pixel limit")));
        }
        if !matches!(color_type, 0 | 2 | 3 | 4 | 6) {
            return Err(PngError::new(format!("invalid colour type {color_type}")));
        }
        if depth != 8 {
            return Err(PngError::new(format!(
                "unsupported bit depth {depth} (colour type {color_type}); only 8-bit images are supported"
            )));
        }
        if compression != 0 || filter != 0 {
            return Err(PngError::new(format!("unknown compression ({compression}) or filter ({filter}) method")));
        }
        let interlaced = match interlace {
            0 => false,
            1 => true,
            m => return Err(PngError::new(format!("invalid interlace method {m}"))),
        };
        Ok(Header { width, height, color_type, interlaced })
    }

    fn channels(&self) -> usize {
        match self.color_type {
            0 | 3 => 1,
            4 => 2,
            2 => 3,
            _ => 4,
        }
    }
}

/// Colour-key transparency for grey (`N` = 1) or RGB (`N` = 3) images: 16-bit big-endian samples.
fn trns_key<const N: usize>(trns: &Option<Vec<u8>>) -> Result<Option<[u16; N]>, PngError> {
    let Some(t) = trns else { return Ok(None) };
    let len = 2 * N;
    if t.len() != len {
        return Err(PngError::new(format!("tRNS length {} is invalid, expected {len}", t.len())));
    }
    Ok(Some(std::array::from_fn(|i| u16::from_be_bytes([t[2 * i], t[2 * i + 1]]))))
}

/// Undo the row filters of the `height` lines that start at `data[at..]`, in place. Each line is
/// a filter-type byte and then `stride` filtered bytes; afterwards those bytes are the row's
/// pixels. The line above the first is zeros: an Adam7 pass is filtered as an image of its own,
/// so its first row never predicts from the pass before. `pass` (1 to 7) is named in an error.
fn unfilter_in_place(
    data: &mut [u8],
    at: usize,
    stride: usize,
    height: usize,
    bpp: usize,
    pass: Option<usize>,
) -> Result<(), PngError> {
    for y in 0..height {
        let start = at + y * (stride + 1);
        let (before, rest) = data.split_at_mut(start + 1);
        let filter = before[start];
        let cur = &mut rest[..stride];
        // The row above, already unfiltered: the `stride` bytes just before this filter byte.
        let up: &[u8] = if y == 0 { &[] } else { &before[start - stride..start] };
        let up_at = |i: usize| if up.is_empty() { 0 } else { up[i] };
        // Each byte adds its prediction to its own filtered value; the bytes it predicts from
        // (to its left, and above) are already unfiltered.
        match filter {
            0 => {}
            1 => {
                for i in bpp..stride {
                    cur[i] = cur[i].wrapping_add(cur[i - bpp]);
                }
            }
            2 => {
                // Above the first row are zeros, which add nothing.
                for (c, &u) in cur.iter_mut().zip(up) {
                    *c = c.wrapping_add(u);
                }
            }
            3 => {
                for i in 0..stride {
                    let left = if i >= bpp { u16::from(cur[i - bpp]) } else { 0 };
                    cur[i] = cur[i].wrapping_add(((left + u16::from(up_at(i))) / 2) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let (a, c) = if i >= bpp { (cur[i - bpp], up_at(i - bpp)) } else { (0, 0) };
                    cur[i] = cur[i].wrapping_add(paeth(a, up_at(i), c));
                }
            }
            f => {
                let place = pass.map(|p| format!(" of pass {p}")).unwrap_or_default();
                return Err(PngError::new(format!("invalid filter type {f} on row {y}{place}")));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngError {
    pub message: String,
}

impl PngError {
    fn new(message: impl Into<String>) -> Self {
        PngError { message: message.into() }
    }
}

impl std::fmt::Display for PngError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PNG error: {}", self.message)
    }
}

impl std::error::Error for PngError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1280×720 test frame: flat background, a few shapes and a horizontal gradient band.
    fn synthetic_frame(w: u32, h: u32) -> Vec<u8> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32, y as f32);
                let mut c = [30u8, 34, 42, 255]; // background
                if y >= h * 3 / 4 {
                    // gradient floor
                    let t = x * 255 / (w - 1);
                    c = [t as u8, (255 - t) as u8, 128, 255];
                }
                if (200..520).contains(&x) && (150..400).contains(&y) {
                    c = [220, 60, 50, 255]; // red rectangle
                }
                let (dx, dy) = (fx - 900.0, fy - 300.0);
                if dx * dx + dy * dy < 140.0 * 140.0 {
                    c = [60, 160, 230, 255]; // blue disc
                }
                if y > 420 && y < 520 && x > 600 && x - 600 < (y - 420) * 2 {
                    c = [240, 200, 40, 200]; // translucent triangle
                }
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&c);
            }
        }
        px
    }

    fn png_from_parts(ihdr: [u8; 13], extra: &[(&[u8; 4], &[u8])], zlib: &[u8]) -> Vec<u8> {
        let mut out = SIGNATURE.to_vec();
        write_chunk(&mut out, b"IHDR", &ihdr);
        for (kind, data) in extra {
            write_chunk(&mut out, kind, data);
        }
        write_chunk(&mut out, b"IDAT", zlib);
        write_chunk(&mut out, b"IEND", &[]);
        out
    }

    fn ihdr(w: u32, h: u32, depth: u8, color: u8, interlace: u8) -> [u8; 13] {
        let mut d = [0u8; 13];
        d[0..4].copy_from_slice(&w.to_be_bytes());
        d[4..8].copy_from_slice(&h.to_be_bytes());
        d[8] = depth;
        d[9] = color;
        d[12] = interlace;
        d
    }

    #[test]
    fn round_trip_with_every_filter() {
        let (w, h) = (37u32, 23u32);
        let mut seed = 0x1234_5678u32;
        let px: Vec<u8> = (0..w * h * 4)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                if i % 7 == 0 { seed as u8 } else { (i / 4 % w * 3 + i / (4 * w) * 5) as u8 }
            })
            .collect();
        for force in [None, Some(0), Some(1), Some(2), Some(3), Some(4)] {
            let png = encode_with_filter(w, h, &px, Level::Default, force, 1);
            let img = decode(&png).unwrap();
            assert_eq!((img.width, img.height), (w, h));
            assert_eq!(img.rgba, px, "filter {force:?}");
        }
        // A 1×1 image is valid too.
        let one = decode(&encode_rgba8(1, 1, &[1, 2, 3, 4], Level::Fast)).unwrap();
        assert_eq!(one.rgba, [1, 2, 3, 4]);
    }

    /// Noisy RGBA test pixels with flat patches, so every filter type and both literals and runs
    /// occur.
    fn noisy_pixels(w: u32, h: u32, seed: u32) -> Vec<u8> {
        let mut state = seed | 1;
        (0..w as usize * h as usize * 4)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let (x, y) = (i / 4 % w as usize, i / 4 / w as usize);
                if (x / 16 + y / 8) % 3 == 0 { 40 } else { ((x + 2 * y) as u32 + (state & 3)) as u8 }
            })
            .collect()
    }

    #[test]
    fn output_is_identical_for_every_thread_count() {
        // Sizes chosen so compression bands start mid-row (rows of 3109 and 2253 bytes), one
        // image has a single row longer than a band (filtered twice, by both bands), and one is
        // a 1-pixel-wide column.
        let line = |w: u32| w as usize * 4 + 1;
        assert!(line(40_000) > deflate::BAND_SIZE);
        let sizes = [(777u32, 301u32), (563, 467), (40_000, 1), (40_000, 2), (1, 70_001), (2, 1), (1, 1)];
        let levels = [Level::Fastest, Level::Fast, Level::Default, Level::Best];
        for (w, h) in sizes {
            let px = noisy_pixels(w, h, w ^ h);
            for level in levels {
                let one = encode_rgba8_threads(w, h, &px, level, 1);
                let img = decode(&one).unwrap_or_else(|e| panic!("{w}x{h} {level:?}: {e}"));
                assert_eq!((img.width, img.height), (w, h));
                assert!(img.rgba == px, "{w}x{h} {level:?}: pixels differ");
                for threads in [2, 3, 7, deflate::available_threads()] {
                    let many = encode_rgba8_threads(w, h, &px, level, threads);
                    assert!(one == many, "{w}x{h} {level:?}: {threads} threads differ from 1");
                }
            }
        }
        // Forced filters through the band path, too.
        let (w, h) = (777, 301);
        let px = noisy_pixels(w, h, 7);
        for force in [Some(0), Some(1), Some(2), Some(3), Some(4)] {
            let png = encode_with_filter(w, h, &px, Level::Fastest, force, 4);
            assert_eq!(png, encode_with_filter(w, h, &px, Level::Fastest, force, 1), "filter {force:?}");
            assert!(decode(&png).unwrap().rgba == px, "filter {force:?}");
        }
    }

    #[test]
    fn rows_wider_than_a_band_are_filtered_in_pieces() {
        // Each 1.2 MB row spans ~10 bands: bands filter only their slice, using a filter type
        // chosen once per row from the whole row.
        let (w, h) = (300_000u32, 3u32);
        assert!(w as usize * 4 > 8 * deflate::BAND_SIZE);
        let px = noisy_pixels(w, h, 11);
        for level in [Level::Fastest, Level::Default] {
            let one = encode_rgba8_threads(w, h, &px, level, 1);
            assert!(decode(&one).unwrap().rgba == px, "{level:?}");
            assert!(one == encode_rgba8_threads(w, h, &px, level, 4), "{level:?}: thread count changed the bytes");
        }
        // The chunked type choice matches whole-row adaptive filtering, rows longer than a
        // chunk included.
        for (w, seed) in [(3u32, 1u32), (100, 2), (5000, 3), (20_000, 4)] {
            let px = noisy_pixels(w, 3, seed);
            let stride = w as usize * 4;
            let mut line = vec![0u8; stride + 1];
            let mut whole = LineFilter::new(stride);
            for y in 0..3 {
                let row = &px[y * stride..(y + 1) * stride];
                let up = (y > 0).then(|| &px[(y - 1) * stride..y * stride]);
                whole.filter(row, up, None, &mut line);
                assert_eq!(choose_filter(row, up), line[0], "width {w}, row {y}");
            }
        }
    }

    #[test]
    fn huge_image_round_trips() {
        let (w, h) = (3840, 2160);
        let px = synthetic_frame(w, h);
        let png = encode_rgba8(w, h, &px, Level::Fastest);
        assert!(png.len() < px.len() / 10, "{} bytes", png.len());
        assert!(decode(&png).unwrap().rgba == px);
        assert_eq!(png, encode_rgba8_threads(w, h, &px, Level::Fastest, 1));
    }

    #[test]
    fn fastest_is_close_to_default_on_frames() {
        let (w, h) = (1280, 720);
        let px = synthetic_frame(w, h);
        let fastest = encode_rgba8(w, h, &px, Level::Fastest).len();
        let default = encode_rgba8(w, h, &px, Level::Default).len();
        println!("1280x720 frame: Fastest {fastest} bytes, Default {default} bytes");
        // Flat shapes favour LZ77 a little; dithered renders favour Fastest (see png_bench).
        assert!(fastest < default * 2 && fastest < px.len() / 20, "fastest {fastest}, default {default}");
    }

    #[test]
    fn synthetic_frame_compresses_well_and_fast() {
        let (w, h) = (1280, 720);
        let px = synthetic_frame(w, h);
        let start = std::time::Instant::now();
        let png = encode_rgba8(w, h, &px, Level::Default);
        let elapsed = start.elapsed();
        let ratio = png.len() as f64 / px.len() as f64;
        println!("1280x720 frame: {} bytes ({:.3}% of raw) in {elapsed:?}", png.len(), ratio * 100.0);
        assert!(ratio < 0.10, "PNG is {:.1}% of raw", ratio * 100.0);
        assert_eq!(decode(&png).unwrap().rgba, px);
    }

    #[test]
    fn decodes_hand_built_grey_and_grey_alpha() {
        // Grey 3×2, filter None. python: zlib.compress(bytes([0,0,128,255, 0,10,20,30]))
        let z = [120, 156, 99, 96, 104, 248, 207, 192, 37, 34, 7, 0, 8, 103, 1, 188];
        let img = decode(&png_from_parts(ihdr(3, 2, 8, 0, 0), &[], &z)).unwrap();
        let grey: Vec<u8> = img.rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(grey, [0, 128, 255, 10, 20, 30]);
        assert!(img.rgba.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255));
        // Same data with tRNS grey key 128 → that pixel transparent.
        let img = decode(&png_from_parts(ihdr(3, 2, 8, 0, 0), &[(b"tRNS", &[0, 128])], &z)).unwrap();
        let alpha: Vec<u8> = img.rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, [255, 0, 255, 255, 255, 255]);

        // Grey+alpha 2×1. python: zlib.compress(bytes([0, 50,100, 200,0]))
        let z = [120, 156, 99, 48, 74, 57, 193, 0, 0, 3, 137, 1, 95];
        let img = decode(&png_from_parts(ihdr(2, 1, 8, 4, 0), &[], &z)).unwrap();
        assert_eq!(img.rgba, [50, 50, 50, 100, 200, 200, 200, 0]);
    }

    #[test]
    fn decodes_hand_built_rgb_with_sub_and_paeth() {
        // RGB 2×2. Row 0 Sub-filtered, row 1 Paeth-filtered, pixels
        // [(10,20,30),(15,25,35)] / [(12,22,32),(200,100,50)].
        // python: zlib.compress(bytes([1, 10,20,30, 5,5,5,  4, 2,2,2, 185,75,15]))
        let z = [120, 156, 99, 228, 18, 145, 99, 101, 101, 101, 97, 98, 98, 218, 233, 205, 15, 0, 6, 105, 1, 106];
        let img = decode(&png_from_parts(ihdr(2, 2, 8, 2, 0), &[], &z)).unwrap();
        assert_eq!(img.rgba, [10, 20, 30, 255, 15, 25, 35, 255, 12, 22, 32, 255, 200, 100, 50, 255]);
    }

    #[test]
    fn decodes_hand_built_palette_with_trns() {
        // Palette 4×1, indices 0,1,2,1. python: zlib.compress(bytes([0, 0,1,2,1]))
        let z = [120, 156, 99, 96, 96, 100, 98, 4, 0, 0, 13, 0, 5];
        let plte: &[u8] = &[255, 0, 0, 0, 255, 0, 0, 0, 255];
        let trns: &[u8] = &[128];
        let img = decode(&png_from_parts(ihdr(4, 1, 8, 3, 0), &[(b"PLTE", plte), (b"tRNS", trns)], &z)).unwrap();
        assert_eq!(img.rgba, [255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 255, 255, 0, 255, 0, 255]);
        // Index beyond the palette.
        let short: &[u8] = &[1, 2, 3];
        let err = decode(&png_from_parts(ihdr(4, 1, 8, 3, 0), &[(b"PLTE", short)], &z)).unwrap_err();
        assert!(err.message.contains("palette index"), "{err}");
    }

    #[test]
    fn rejects_bad_files_with_clear_errors() {
        let png = encode_rgba8(4, 4, &[7u8; 64], Level::Default);
        // CRC corruption in IDAT payload.
        let mut bad = png.clone();
        let idat = png.windows(4).position(|w| w == b"IDAT").unwrap();
        bad[idat + 6] ^= 0x40;
        assert!(decode(&bad).unwrap_err().message.contains("CRC mismatch in chunk IDAT"));
        // Signature, truncation.
        assert!(decode(b"GIF89a").is_err());
        for cut in [8, 20, 33, png.len() - 1] {
            assert!(decode(&png[..cut]).is_err(), "cut {cut}");
        }
        let z = deflate::zlib_compress(&[0, 0, 0], Level::Default);
        let e = decode(&png_from_parts(ihdr(1, 1, 16, 0, 0), &[], &z)).unwrap_err();
        assert!(e.message.contains("bit depth 16"), "{e}");
        let e = decode(&png_from_parts(ihdr(1, 1, 8, 5, 0), &[], &z)).unwrap_err();
        assert!(e.message.contains("colour type"), "{e}");
        // Wrong amount of image data, invalid filter byte.
        let e = decode(&png_from_parts(ihdr(1, 2, 8, 0, 0), &[], &z)).unwrap_err();
        assert!(e.message.contains("expected"), "{e}");
        let z = deflate::zlib_compress(&[9, 0], Level::Default);
        let e = decode(&png_from_parts(ihdr(1, 1, 8, 0, 0), &[], &z)).unwrap_err();
        assert!(e.message.contains("filter type 9"), "{e}");
        // Unknown critical chunk.
        let z = deflate::zlib_compress(&[0, 0], Level::Default);
        let e = decode(&png_from_parts(ihdr(1, 1, 8, 0, 0), &[(b"ABCD", &[])], &z)).unwrap_err();
        assert!(e.message.contains("critical chunk ABCD"), "{e}");
        // Ancillary chunks are skipped.
        assert!(decode(&png_from_parts(ihdr(1, 1, 8, 0, 0), &[(b"tEXt", b"k\0v")], &z)).is_ok());
    }

    // --- Interlaced (Adam7) files, made here by a writer of the test's own ---------------------

    /// Adam7's passes as `(x0, y0, dx, dy)`, written out again from the PNG specification for the
    /// test's writer, apart from the reader's table.
    const PASSES: [(usize, usize, usize, usize); 7] =
        [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

    /// A plain file is one "pass" of every pixel.
    const PLAIN: [(usize, usize, usize, usize); 1] = [(0, 0, 1, 1)];

    /// Paeth's predictor as the specification defines it (p = a + b - c; the nearest of a, b, c
    /// to p, ties in that order).
    fn paeth_by_definition(a: u8, b: u8, c: u8) -> u8 {
        let p = i16::from(a) + i16::from(b) - i16::from(c);
        let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
        if pa <= pb && pa <= pc {
            a
        } else if pb <= pc {
            b
        } else {
            c
        }
    }

    /// The filtered line of `row` (filter type `t`, then the bytes) with `up` the row above
    /// (zeros for a pass's first row). A type above 4 is written with no prediction (a file the
    /// reader must refuse).
    fn filtered_line(t: u8, row: &[u8], up: &[u8], bpp: usize) -> Vec<u8> {
        let mut line = vec![t];
        for i in 0..row.len() {
            let a = if i >= bpp { row[i - bpp] } else { 0 };
            let (b, c) = (up[i], if i >= bpp { up[i - bpp] } else { 0 });
            let predicted = match t {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth_by_definition(a, b, c),
                _ => 0,
            };
            line.push(row[i].wrapping_sub(predicted));
        }
        line
    }

    /// The uncompressed image data of a `w`×`h` picture of `bpp`-byte pixels, split into
    /// `passes`: each pass the pixels at `(x0 + i·dx, y0 + j·dy)`, found by stepping (not by the
    /// reader's formula), its rows filtered within the pass alone; a pass with no pixels writes
    /// nothing. `filter(pass, row)` picks each row's filter type.
    fn image_data(
        w: usize,
        h: usize,
        bpp: usize,
        px: &[u8],
        passes: &[(usize, usize, usize, usize)],
        filter: &dyn Fn(usize, usize) -> u8,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, &(x0, y0, dx, dy)) in passes.iter().enumerate() {
            let xs: Vec<usize> = (x0..w).step_by(dx).collect();
            let ys: Vec<usize> = (y0..h).step_by(dy).collect();
            if xs.is_empty() || ys.is_empty() {
                continue;
            }
            let mut up = vec![0u8; xs.len() * bpp];
            for (j, &y) in ys.iter().enumerate() {
                let row: Vec<u8> = xs.iter().flat_map(|&x| px[(y * w + x) * bpp..][..bpp].iter().copied()).collect();
                out.extend(filtered_line(filter(n, j), &row, &up, bpp));
                up = row;
            }
        }
        out
    }

    /// A colour type the reader takes, with the chunks it needs and how its samples are drawn.
    struct Kind {
        label: &'static str,
        color: u8,
        bpp: usize,
        extra: Vec<(&'static [u8; 4], Vec<u8>)>,
        /// Palette images draw indices below this; others any byte.
        index_below: Option<u8>,
    }

    fn kinds() -> Vec<Kind> {
        let plte: Vec<u8> = (0..13u8).flat_map(|i| [i * 19, 255 - i * 7, i * 3 + 40]).collect();
        let trns = vec![0, 255, 128, 0, 17, 254, 3];
        let kind = |label, color, bpp, extra, index_below| Kind { label, color, bpp, extra, index_below };
        vec![
            kind("grey", 0, 1, vec![], None),
            kind("rgb", 2, 3, vec![], None),
            kind("palette", 3, 1, vec![(b"PLTE", plte.clone())], Some(13)),
            kind("palette+tRNS", 3, 1, vec![(b"PLTE", plte), (b"tRNS", trns)], Some(13)),
            kind("grey+alpha", 4, 2, vec![], None),
            kind("rgba", 6, 4, vec![], None),
        ]
    }

    /// Random samples for a `w`×`h` picture of `kind`.
    fn samples(kind: &Kind, w: usize, h: usize, seed: u32) -> Vec<u8> {
        let mut s = seed | 1;
        (0..w * h * kind.bpp)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                match kind.index_below {
                    Some(n) => (s >> 8) as u8 % n,
                    None => (s >> 8) as u8,
                }
            })
            .collect()
    }

    /// A whole file: header (interlace method `interlace`), `kind`'s chunks, and `data`
    /// compressed by the crate's own compressor, in chunks with the crate's own checksums.
    fn file(kind: &Kind, w: usize, h: usize, interlace: u8, data: &[u8]) -> Vec<u8> {
        let extra: Vec<(&[u8; 4], &[u8])> = kind.extra.iter().map(|(k, d)| (*k, d.as_slice())).collect();
        let z = deflate::zlib_compress(data, Level::Default);
        png_from_parts(ihdr(w as u32, h as u32, 8, kind.color, interlace), &extra, &z)
    }

    /// The interlaced and the plain file of one picture, rows filtered by `filter`.
    fn both_files(kind: &Kind, w: usize, h: usize, seed: u32, filter: &dyn Fn(usize, usize) -> u8) -> (Vec<u8>, Vec<u8>) {
        let px = samples(kind, w, h, seed);
        let adam7 = file(kind, w, h, 1, &image_data(w, h, kind.bpp, &px, &PASSES, filter));
        let plain = file(kind, w, h, 0, &image_data(w, h, kind.bpp, &px, &PLAIN, filter));
        (adam7, plain)
    }

    #[test]
    fn adam7_decodes_as_the_plain_file_for_every_colour_type_and_size() {
        let sizes: Vec<(usize, usize)> = (1..=9).flat_map(|w| (1..=9).map(move |h| (w, h))).chain([(67, 41)]).collect();
        // Every filter type turns up, in every pass, at each row of a pass in turn.
        let filter = |n: usize, j: usize| ((n * 3 + j) % 5) as u8;
        for kind in kinds() {
            for &(w, h) in &sizes {
                let (adam7, plain) = both_files(&kind, w, h, (w * 131 + h * 7) as u32, &filter);
                let plain = decode(&plain).unwrap_or_else(|e| panic!("{} {w}x{h} plain: {e}", kind.label));
                let got = decode(&adam7).unwrap_or_else(|e| panic!("{} {w}x{h} interlaced: {e}", kind.label));
                assert!(got == plain, "{} {w}x{h}: the interlaced file decodes differently from the plain", kind.label);
            }
        }
    }

    #[test]
    fn adam7_unfilters_each_row_filter_within_its_pass() {
        // Every row of every pass written with one filter: with Up, Average and Paeth a pass's
        // first row decodes right only if it predicts from zeros, not from the pass before.
        for t in 0..=4u8 {
            for kind in kinds() {
                for (w, h) in [(9, 9), (67, 41), (16, 3)] {
                    let (adam7, plain) = both_files(&kind, w, h, 99 + u32::from(t), &|_, _| t);
                    let got = decode(&adam7).unwrap_or_else(|e| panic!("filter {t} {} {w}x{h}: {e}", kind.label));
                    assert!(got == decode(&plain).unwrap(), "filter {t} {} {w}x{h}: pixels differ", kind.label);
                }
            }
        }
    }

    #[test]
    fn adam7_refuses_wrong_lengths_bad_filters_and_unknown_methods() {
        let rgba = &kinds()[5];
        let (w, h) = (9, 9);
        let px = samples(rgba, w, h, 5);
        let data = image_data(w, h, 4, &px, &PASSES, &|_, _| 0);
        let n = data.len();
        // One byte short.
        let e = decode(&file(rgba, w, h, 1, &data[..n - 1])).unwrap_err();
        let want = format!("image data is {} bytes, shorter than the {n} expected for 9×9 interlaced (Adam7)", n - 1);
        assert_eq!(e.message, want);
        // One byte long.
        let mut long = data.clone();
        long.push(0);
        let e = decode(&file(rgba, w, h, 1, &long)).unwrap_err();
        assert_eq!(e.message, format!("image data is longer than the {n} bytes expected for 9×9 interlaced (Adam7)"));
        // A filter byte of 5 on the third pass's first row.
        let bad = image_data(w, h, 4, &px, &PASSES, &|pass, row| if pass == 2 && row == 0 { 5 } else { 0 });
        let e = decode(&file(rgba, w, h, 1, &bad)).unwrap_err();
        assert_eq!(e.message, "invalid filter type 5 on row 0 of pass 3");
        // Interlace method 2 does not exist.
        let e = decode(&file(rgba, w, h, 2, &data)).unwrap_err();
        assert_eq!(e.message, "invalid interlace method 2");
    }

    #[test]
    fn decode_with_max_pixels_rejects_oversized_images_before_inflating() {
        let png = encode_rgba8(8, 8, &[42u8; 8 * 8 * 4], Level::Fast);
        assert_eq!(decode_with_max_pixels(&png, 64).unwrap().rgba.len(), 64 * 4);
        let err = decode_with_max_pixels(&png, 63).unwrap_err();
        assert!(err.message.contains("exceeds the 63-pixel limit"), "{err}");

        // Huge IHDR dimensions rejected before decompressing invalid IDAT payload.
        let bomb_ihdr = png_from_parts(ihdr(16_384, 16_384, 8, 6, 1), &[], b"not-even-zlib");
        let err = decode_with_max_pixels(&bomb_ihdr, 1 << 20).unwrap_err();
        assert!(err.message.contains("exceeds the 1048576-pixel limit"), "{err}");

        // Caller cannot bypass MAX_PIXELS ceiling.
        let over_cap = png_from_parts(ihdr(16_385, 16_384, 8, 6, 0), &[], b"not-zlib");
        let err = decode_with_max_pixels(&over_cap, u64::MAX).unwrap_err();
        assert!(err.message.contains(&format!("exceeds the {MAX_PIXELS}-pixel limit")), "{err}");
    }

    #[test]
    fn a_real_interlaced_file_named_by_the_environment_decodes() {
        // The file is data the environment names (AGENTS.md rule 7: without it, say so and pass).
        let report = match std::env::var_os("SPECULA_TEST_INTERLACED_PNG") {
            None => "skipped: SPECULA_TEST_INTERLACED_PNG is not set (it names an interlaced PNG file)".to_string(),
            Some(path) => {
                let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("reading {path:?}: {e}"));
                // The header's interlace byte: signature 8, chunk length and type 8, then 12 in.
                assert_eq!(bytes.get(28), Some(&1), "the file named is not interlaced");
                let img = decode(&bytes).unwrap_or_else(|e| panic!("{e}"));
                let clear = img.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 0).count();
                format!("interlaced file: {}x{}, {clear} fully transparent pixels", img.width, img.height)
            }
        };
        println!("{report}");
    }
}
