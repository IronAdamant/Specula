//! Test-fixture generators (ported from `make_fixtures.py`, `kat_make_source.py`, `kat_gdi.ps1`).
//!
//! ```text
//! cargo run -p specula-examen -- fixtures vorbis [--out DIR]
//! cargo run -p specula-examen -- fixtures kat-source <OUT.png>
//! cargo run -p specula-examen -- fixtures kat-gdi <DIR> [--check]
//! ```

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::process::Command;

use specula_core::checksum::crc32;
use specula_core::deflate::{zlib_compress, Level};
use specula_core::{jpeg, png};

use crate::cli::Args;
use crate::run::root;

const HELP: &str = "\
usage: examen fixtures <vorbis|kat-source|kat-gdi> [args]

  vorbis [--out DIR]       Generate the 6 Ogg Vorbis fixtures and ffmpeg reference WAVs
                           (requires ffmpeg with libvorbis on PATH).
  kat-source OUT.png       Write the deterministic 96x64 JPEG known-answer source PNG.
  kat-gdi DIR [--check]    Verify the committed GDI+ JPEG known-answer fixtures in DIR
                           (regenerating GDI+ reference files requires a Windows GDI+ host).
";

/// Deterministic SplitMix64 PRNG for repeatable synthetic audio signals.
struct Rng(u64);

impl Rng {
    fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn write_wav_s16(path: &Path, rate: u32, chans: &[Vec<f64>]) -> Result<(), String> {
    let n_ch = chans.len() as u16;
    let frames = chans[0].len();
    let data_len = (frames * n_ch as usize * 2) as u32;
    let byte_rate = rate * n_ch as u32 * 2;
    let block_align = n_ch * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&n_ch.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        for ch in chans {
            let s = (ch[i] * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
            out.extend_from_slice(&s.to_le_bytes());
        }
    }
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
}

fn sweep(rate: u32, secs: f64, f0: f64, f1: f64, amp: f64) -> Vec<f64> {
    let n = (rate as f64 * secs) as usize;
    let k = (f1 / f0).ln();
    (0..n).map(|i| amp * (2.0 * PI * f0 * secs / k * ((k * i as f64 / n as f64).exp() - 1.0)).sin()).collect()
}

fn run_ffmpeg(args: &[String]) -> Result<(), String> {
    let out = Command::new("ffmpeg")
        .args(args)
        .output()
        .map_err(|e| format!("failed to run ffmpeg (is ffmpeg on PATH?): {e}"))?;
    if !out.status.success() {
        return Err(format!("ffmpeg failed ({}): {}", out.status, String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn make_vorbis_fixture(dir: &Path, name: &str, rate: u32, chans: &[Vec<f64>], codec_args: &[&str]) -> Result<(), String> {
    let src = dir.join(format!("{name}.src.wav"));
    let ogg = dir.join(format!("{name}.ogg"));
    let wav = dir.join(format!("{name}.ref.wav"));
    write_wav_s16(&src, rate, chans)?;
    let mut enc = vec!["-y".to_owned(), "-loglevel".to_owned(), "error".to_owned(), "-i".to_owned(), src.to_string_lossy().into_owned()];
    enc.extend(codec_args.iter().map(|s| (*s).to_owned()));
    enc.push(ogg.to_string_lossy().into_owned());
    let enc_res = run_ffmpeg(&enc);
    let _ = std::fs::remove_file(&src);
    enc_res?;
    let dec = vec![
        "-y".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-i".to_owned(),
        ogg.to_string_lossy().into_owned(),
        "-c:a".to_owned(),
        "pcm_s16le".to_owned(),
        wav.to_string_lossy().into_owned(),
    ];
    run_ffmpeg(&dec)?;
    println!("wrote {}", ogg.display());
    Ok(())
}

fn cmd_vorbis(mut args: Args) -> Result<(), String> {
    let out = args
        .value("--out")?
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("crates/specula-audio/tests/data/vorbis"));
    args.done()?;
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut rnd = Rng(7);
    make_vorbis_fixture(&out, "sweep_mono_22k", 22050, &[sweep(22050, 1.0, 50.0, 10000.0, 0.5)], &["-c:a", "libvorbis", "-q:a", "2"])?;
    let n = (48000.0 * 0.6) as usize;
    let (mut left, mut right) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let t = i as f64 / 48000.0;
        let gap = t > 0.25 && t < 0.32;
        let click = (i % 9000) < 30;
        let mut l = if gap { 0.0 } else { 0.3 * (2.0 * PI * 440.0 * t).sin() + 0.1 * (rnd.next_f64() * 2.0 - 1.0) };
        let mut r = if gap {
            0.0
        } else {
            0.2 * ((2.0 * PI * 330.0 * t).sin() + (2.0 * PI * 415.3 * t).sin() + (2.0 * PI * 495.0 * t).sin())
        };
        if click {
            l += 0.6;
            r -= 0.6;
        }
        left.push(l);
        right.push(r);
    }
    make_vorbis_fixture(&out, "stereo_48k", 48000, &[left, right], &["-c:a", "libvorbis", "-q:a", "5"])?;
    let n = (44100.0 * 0.5) as usize;
    let noise: Vec<f64> = (0..n)
        .map(|i| (rnd.next_f64() * 2.0 - 1.0) * if (i / 4410) % 2 == 0 { 0.5 } else { 0.05 })
        .collect();
    make_vorbis_fixture(&out, "noise_44k_q0", 44100, &[noise], &["-c:a", "libvorbis", "-q:a", "0"])?;
    let n = (48000.0 * 0.2) as usize;
    let surround: Vec<Vec<f64>> = (0..6)
        .map(|c| (0..n).map(|i| 0.2 * (2.0 * PI * (200 + 150 * c) as f64 * i as f64 / 48000.0).sin()).collect())
        .collect();
    make_vorbis_fixture(&out, "surround_6ch", 48000, &surround, &["-c:a", "libvorbis", "-q:a", "3"])?;
    let n = (44100.0 * 0.4) as usize;
    let tone: Vec<f64> = (0..n).map(|i| 0.3 * (2.0 * PI * 250.0 * i as f64 / 44100.0).sin()).collect();
    make_vorbis_fixture(&out, "stereo_44k_ffenc", 44100, &[sweep(44100, 0.4, 100.0, 8000.0, 0.4), tone], &["-c:a", "vorbis", "-strict", "-2", "-ac", "2"])?;
    let n = (32000.0 * 0.4) as usize;
    let l1: Vec<f64> = (0..n).map(|i| 0.9 * (2.0 * PI * 1000.0 * i as f64 / 32000.0).sin()).collect();
    let r1: Vec<f64> = (0..n).map(|i| 0.9 * (2.0 * PI * 1500.0 * i as f64 / 32000.0 + 1.0).sin()).collect();
    make_vorbis_fixture(&out, "loud_32k_q10", 32000, &[l1, r1], &["-c:a", "libvorbis", "-q:a", "10"])?;
    Ok(())
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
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

/// Exact 96x64 synthetic PNG matching `kat_make_source.py` pixel-for-pixel.
pub fn kat_source_png() -> Vec<u8> {
    const W: u32 = 96;
    const H: u32 = 64;
    let mut rows = Vec::with_capacity(H as usize * (1 + W as usize * 3));
    for y in 0..H {
        rows.push(0u8);
        for x in 0..W {
            let mut r = (255 * x / (W - 1)) as u8;
            let mut g = (255 * y / (H - 1)) as u8;
            let mut b = 128u8;
            if ((x / 12) + (y / 12)) % 2 == 0 && y < 32 {
                b = 220;
            }
            let dx = x as i32 - 64;
            let dy = y as i32 - 40;
            if dx * dx + dy * dy < 14 * 14 {
                r = 240;
                g = 200;
                b = 40;
            }
            if y >= 52 && (x / 4) % 3 == 0 {
                r = 200;
                g = 30;
                b = 60;
            } else if y >= 52 && (x / 4) % 3 == 1 {
                r = 30;
                g = 160;
                b = 230;
            }
            rows.push(r);
            rows.push(g);
            rows.push(b);
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&W.to_be_bytes());
    ihdr.extend_from_slice(&H.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&png_chunk(b"IDAT", &zlib_compress(&rows, Level::Best)));
    out.extend_from_slice(&png_chunk(b"IEND", &[]));
    out
}

fn cmd_kat_source(args: Args) -> Result<(), String> {
    let rest = args.rest();
    if rest.len() != 1 {
        return Err("usage: examen fixtures kat-source OUT.png".to_owned());
    }
    let out = Path::new(&rest[0]);
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }
    let bytes = kat_source_png();
    std::fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {} ({} bytes)", out.display(), bytes.len());
    Ok(())
}

/// Checks the committed GDI+ JPEG known-answer fixtures (pure Rust, no `.ps1` script).
/// Regenerating the GDI+ reference files requires an external Windows GDI+ host (outside the
/// zero-unsafe `examen` boundary).
fn cmd_kat_gdi(mut args: Args) -> Result<(), String> {
    let check_only = args.flag("--check");
    let rest = args.rest();
    let dir = match rest.as_slice() {
        [] => root().join("crates/specula-core/tests/data"),
        [p] => PathBuf::from(p),
        _ => return Err("usage: examen fixtures kat-gdi [DIR] [--check]".to_owned()),
    };
    let required = ["kat_source.png", "kat_gdi.jpg", "kat_gdi_decoded.png", "kat_specula.jpg", "kat_specula_gdi_decoded.png"];
    for name in required {
        let p = dir.join(name);
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if name.ends_with(".png") {
            let img = png::decode(&bytes).map_err(|e| format!("{name}: {e}"))?;
            println!("ok {name}: {}x{} ({} bytes)", img.width, img.height, bytes.len());
        } else {
            let img = jpeg::decode(&bytes).map_err(|e| format!("{name}: {e}"))?;
            println!("ok {name}: {}x{} ({} bytes)", img.width, img.height, bytes.len());
        }
    }
    if !check_only {
        return Err(
            "external GDI+ regeneration is outside the zero-unsafe examen boundary; all 5 fixtures in DIR verified intact (pass --check to exit 0)"
                .to_owned(),
        );
    }
    Ok(())
}

pub fn main(args: Args) -> i32 {
    let mut rest = args.rest();
    if rest.is_empty() || matches!(rest[0].as_str(), "help" | "--help" | "-h") {
        print!("{HELP}");
        return 0;
    }
    let sub = rest.remove(0);
    let sub_args = Args::new(rest);
    let res = match sub.as_str() {
        "vorbis" => cmd_vorbis(sub_args),
        "kat-source" => cmd_kat_source(sub_args),
        "kat-gdi" => cmd_kat_gdi(sub_args),
        other => Err(format!("unknown fixtures subcommand {other:?}\n\n{HELP}")),
    };
    match res {
        Ok(()) => 0,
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
    fn kat_source_matches_committed_fixture_pixels() {
        let generated = png::decode(&kat_source_png()).expect("decode generated kat_source");
        let committed_path = root().join("crates/specula-core/tests/data/kat_source.png");
        let committed = png::decode(&std::fs::read(&committed_path).expect("read kat_source.png")).expect("decode committed kat_source");
        assert_eq!(generated.width, committed.width);
        assert_eq!(generated.height, committed.height);
        assert_eq!(generated.rgba, committed.rgba, "kat_source_png must match committed fixture pixel-for-pixel");
    }

    #[test]
    fn kat_gdi_check_passes_on_committed_fixtures() {
        let dir = root().join("crates/specula-core/tests/data");
        cmd_kat_gdi(Args::new(vec![dir.to_string_lossy().into_owned(), "--check".to_owned()])).unwrap();
    }
}
