//! Records one window as an animated PNG (APNG) via `specula_platform::probe`.
//!
//! Ported from `scripts/window_recorder.py`. Captures only the targeted window's client area
//! (`specula_platform::probe::shot` uses `PrintWindow` with `PW_RENDERFULLCONTENT`), so the
//! desktop, other windows, and notifications can never appear in the recording. Zero `unsafe`
//! code here; on non-Windows platforms returns a clean unsupported error.
//!
//! ```text
//! cargo run -p specula-examen -- record (--pid PID | --hwnd HWND) --out CLIP.png
//!                                        [--fps 10] [--max-frames 600] [--seconds 5]
//! ```

use std::path::PathBuf;
use std::time::{Duration, Instant};

use specula_core::checksum::crc32;
use specula_core::deflate::{zlib_compress, Level};
use specula_core::Json;
use specula_platform::probe;

use crate::cli::Args;

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(kind);
    crc_buf.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
    out
}

/// Converts a BGRA top-down bitmap into PNG filter-0 RGB scanlines.
pub fn bgra_to_rgb_rows(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let uw = w as usize;
    let uh = h as usize;
    let stride = uw * 3;
    let mut rows = Vec::with_capacity(uh * (1 + stride));
    for y in 0..uh {
        rows.push(0u8);
        let row = &bgra[y * uw * 4..(y + 1) * uw * 4];
        for px in row.as_chunks::<4>().0 {
            rows.push(px[2]);
            rows.push(px[1]);
            rows.push(px[0]);
        }
    }
    rows
}

/// Encodes captured `(elapsed_seconds, zlib_rgb_rows)` frames into an APNG byte stream.
pub fn encode_apng(w: u32, h: u32, period_s: f64, frames: &[(f64, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(PNG_SIG);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    let mut actl = Vec::with_capacity(8);
    actl.extend_from_slice(&(frames.len() as u32).to_be_bytes());
    actl.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&chunk(b"acTL", &actl));
    let mut seq = 0u32;
    for (i, (t, data)) in frames.iter().enumerate() {
        let shown = if i + 1 < frames.len() { frames[i + 1].0 - *t } else { period_s };
        let delay_ms = (shown * 1000.0).round().clamp(10.0, 65535.0) as u16;
        let mut fctl = Vec::with_capacity(26);
        fctl.extend_from_slice(&seq.to_be_bytes());
        fctl.extend_from_slice(&w.to_be_bytes());
        fctl.extend_from_slice(&h.to_be_bytes());
        fctl.extend_from_slice(&0u32.to_be_bytes());
        fctl.extend_from_slice(&0u32.to_be_bytes());
        fctl.extend_from_slice(&delay_ms.to_be_bytes());
        fctl.extend_from_slice(&1000u16.to_be_bytes());
        fctl.push(0);
        fctl.push(0);
        out.extend_from_slice(&chunk(b"fcTL", &fctl));
        seq += 1;
        if i == 0 {
            out.extend_from_slice(&chunk(b"IDAT", data));
        } else {
            let mut fdat = Vec::with_capacity(4 + data.len());
            fdat.extend_from_slice(&seq.to_be_bytes());
            fdat.extend_from_slice(data);
            out.extend_from_slice(&chunk(b"fdAT", &fdat));
            seq += 1;
        }
    }
    out.extend_from_slice(&chunk(b"IEND", &[]));
    out
}

pub fn record(window: probe::Outside, fps: u64, max_frames: usize, seconds: f64, out_path: &std::path::Path) -> Result<Json, String> {
    if !cfg!(windows) {
        return Err("the window recorder is Windows only for now".to_owned());
    }
    let period_s = 1.0 / fps.clamp(1, 30) as f64;
    let period = Duration::from_secs_f64(period_s);
    let max_dur = Duration::from_secs_f64(seconds.max(0.1));
    let mut frames: Vec<(f64, Vec<u8>)> = Vec::new();
    let mut size: Option<(u32, u32)> = None;
    let mut skipped = 0usize;
    let t0 = Instant::now();
    while frames.len() < max_frames && t0.elapsed() < max_dur {
        let began = Instant::now();
        match probe::shot(window) {
            Ok(shot) if shot.width > 0 && shot.height > 0 => {
                let s = (shot.width, shot.height);
                if size.is_none() {
                    size = Some(s);
                }
                if size == Some(s) {
                    let rows = bgra_to_rgb_rows(shot.width, shot.height, &shot.bgra);
                    frames.push((began.duration_since(t0).as_secs_f64(), zlib_compress(&rows, Level::Fast)));
                } else {
                    skipped += 1;
                }
            }
            _ => skipped += 1,
        }
        let elapsed = began.elapsed();
        if elapsed < period {
            std::thread::sleep(period - elapsed);
        }
    }
    let (Some((w, h)), false) = (size, frames.is_empty()) else {
        return Ok(Json::obj([
            ("frames", Json::Num(0.0)),
            ("seconds", Json::Num(0.0)),
            ("bytes", Json::Num(0.0)),
            ("size", Json::Null),
            ("skipped", Json::Num(skipped as f64)),
        ]));
    };
    let apng = encode_apng(w, h, period_s, &frames);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }
    std::fs::write(out_path, &apng).map_err(|e| format!("{}: {e}", out_path.display()))?;
    let total_s = frames.last().map_or(0.0, |(t, _)| *t + period_s);
    Ok(Json::obj([
        ("frames", Json::Num(frames.len() as f64)),
        ("seconds", Json::Num((total_s * 100.0).round() / 100.0)),
        ("bytes", Json::Num(apng.len() as f64)),
        ("size", Json::arr([Json::Num(w as f64), Json::Num(h as f64)])),
        ("skipped", Json::Num(skipped as f64)),
    ]))
}

pub fn main(mut args: Args) -> i32 {
    let parsed = (|| -> Result<_, String> {
        let pid = args.value("--pid")?.map(|s| s.parse::<u32>().map_err(|_| format!("invalid --pid: {s}"))).transpose()?;
        let hwnd = args.value("--hwnd")?.map(|s| {
            let clean = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"));
            match clean {
                Some(hex) => isize::from_str_radix(hex, 16).map_err(|_| format!("invalid --hwnd: {s}")),
                None => s.parse::<isize>().map_err(|_| format!("invalid --hwnd: {s}")),
            }
        }).transpose()?;
        let out = args.value("--out")?.ok_or_else(|| "--out CLIP.png is required".to_owned())?;
        let fps = args.number("--fps", 10)?;
        let max_frames = args.number("--max-frames", 600)? as usize;
        let seconds: f64 = args
            .value("--seconds")?
            .map(|s| s.parse().map_err(|_| format!("invalid --seconds: {s}")))
            .transpose()?
            .unwrap_or(5.0);
        args.done()?;
        Ok((pid, hwnd, PathBuf::from(out), fps, max_frames, seconds))
    })();
    let (pid, hwnd, out, fps, max_frames, seconds) = match parsed {
        Ok(p) => p,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    let window = match (pid, hwnd) {
        (Some(p), None) => probe::window_of(p),
        (None, Some(h)) => probe::from_raw(h),
        _ => {
            println!("pass exactly one of --pid PID or --hwnd HWND");
            return 2;
        }
    };
    let Some(window) = window else {
        println!("no matching window found");
        return 1;
    };
    match record(window, fps, max_frames, seconds, &out) {
        Ok(info) => {
            println!("{info}");
            0
        }
        Err(e) => {
            println!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_apng_chunks_and_crcs() {
        let bgra = vec![
            10u8, 20, 30, 255, 40, 50, 60, 255,
            70, 80, 90, 255, 100, 110, 120, 255,
        ];
        let rows = bgra_to_rgb_rows(2, 2, &bgra);
        assert_eq!(rows.len(), 2 * (1 + 6));
        assert_eq!(&rows[0..7], &[0, 30, 20, 10, 60, 50, 40]);
        let z = zlib_compress(&rows, Level::Fast);
        let apng = encode_apng(2, 2, 0.1, &[(0.0, z.clone()), (0.12, z)]);
        assert_eq!(&apng[..8], PNG_SIG);
        let mut pos = 8;
        let mut seen = Vec::new();
        while pos < apng.len() {
            let len = u32::from_be_bytes(apng[pos..pos + 4].try_into().unwrap()) as usize;
            let kind = &apng[pos + 4..pos + 8];
            let data = &apng[pos + 8..pos + 8 + len];
            let want_crc = u32::from_be_bytes(apng[pos + 8 + len..pos + 12 + len].try_into().unwrap());
            let mut buf = Vec::with_capacity(4 + len);
            buf.extend_from_slice(kind);
            buf.extend_from_slice(data);
            assert_eq!(crc32(&buf), want_crc, "bad CRC for {}", String::from_utf8_lossy(kind));
            seen.push(String::from_utf8_lossy(kind).into_owned());
            pos += 12 + len;
        }
        assert_eq!(seen, ["IHDR", "acTL", "fcTL", "IDAT", "fcTL", "fdAT", "IEND"]);
    }
}
