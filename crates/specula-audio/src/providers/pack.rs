#![forbid(unsafe_code)]
//! `specula.voice_pack.v1` manifest parser, BCP 47 locale fallback chain, and bounded `.ogg`/`.wav`
//! voice clip decoder for [`crate::providers::VoicePackProvider`].

use crate::error::{AudioError, ErrorCode, Result};
use crate::music_set::{check_object, get_key, has_hidden_chars, is_safe_rel_path, is_valid_id};
use crate::sound::{Sound, MAX_RATE, MIN_RATE};
use crate::{vorbis, wav};
use specula_core::{dmath, Json};
use std::collections::BTreeMap;

pub const VOICE_PACK_FORMAT: &str = "specula.voice_pack.v1";
pub const MAX_VOICE_PACK_BYTES: usize = 512 * 1024;
pub const MAX_VOICE_PACK_LINES: usize = 4_096;
/// Maximum duration decoded for one voice-pack line (seconds, at up to 48 kHz equivalent).
pub const MAX_VOICE_LINE_S: f64 = 120.0;
const VOICE_REF_RATE: u32 = 48_000;
const MAX_VOICE_SAMPLES: usize = (MAX_VOICE_LINE_S as usize) * (VOICE_REF_RATE as usize) * 2;

const PACK_ROOT_KEYS: &[&str] = &["format", "id", "locale", "licence", "source", "gain_db", "lines"];
const PACK_LINE_KEYS: &[&str] = &["file", "gain_db", "trim_start_s", "trim_end_s"];

/// One mapped audio file inside a `specula.voice_pack.v1` manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct VoicePackLine {
    pub file: String,
    pub gain_db: f32,
    pub trim_start_s: Option<f64>,
    pub trim_end_s: Option<f64>,
}

/// Parsed `assets/voices/<pack>/pack.json` manifest (`specula.voice_pack.v1`).
#[derive(Clone, Debug, PartialEq)]
pub struct VoicePackManifest {
    pub id: String,
    pub locale: String,
    pub licence: String,
    pub source: Option<String>,
    pub gain_db: f32,
    pub lines: BTreeMap<String, VoicePackLine>,
}

impl VoicePackManifest {
    pub fn parse(text: &str) -> Result<VoicePackManifest> {
        if text.len() > MAX_VOICE_PACK_BYTES {
            return Err(AudioError::at(ErrorCode::Limit, "", format!("voice pack manifest exceeds {MAX_VOICE_PACK_BYTES} bytes")).with_numbers(text.len() as f64, MAX_VOICE_PACK_BYTES as f64));
        }
        let doc = Json::parse(text).map_err(|e| AudioError::new(ErrorCode::Json, e.message).with_offset(e.offset))?;
        let pairs = check_object(&doc, "", PACK_ROOT_KEYS)?;
        match get_key(pairs, "format") {
            None => return Err(AudioError::at(ErrorCode::MissingField, "format", "missing required field `format`")),
            Some(v) => match v.as_str() {
                Some(VOICE_PACK_FORMAT) => {}
                Some(other) => return Err(AudioError::at(ErrorCode::UnknownName, "format", format!("expected `{VOICE_PACK_FORMAT}`, got `{other}`"))),
                None => return Err(AudioError::at(ErrorCode::WrongType, "format", "expected string `specula.voice_pack.v1`")),
            },
        }
        let id = req_str(pairs, "id")?;
        if !is_valid_id(id, 64) {
            return Err(AudioError::at(ErrorCode::OutOfRange, "id", "voice pack `id` must match [a-z][a-z0-9_]{0,63}"));
        }
        let locale = req_str(pairs, "locale")?;
        if !valid_bcp47(locale) {
            return Err(AudioError::at(ErrorCode::OutOfRange, "locale", "`locale` must be a valid BCP 47 tag like `en` or `zh-Hans-CN`"));
        }
        let licence = req_str(pairs, "licence")?;
        if licence.trim().is_empty() || licence.len() > 256 || has_hidden_chars(licence) {
            return Err(AudioError::at(ErrorCode::OutOfRange, "licence", "`licence` must be 1..=256 plain UTF-8 bytes"));
        }
        let source = match get_key(pairs, "source") {
            None | Some(Json::Null) => None,
            Some(v) => {
                let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "source", "expected a string"))?;
                if s.is_empty() || s.len() > 64 || has_hidden_chars(s) {
                    return Err(AudioError::at(ErrorCode::OutOfRange, "source", "`source` must be 1..=64 plain UTF-8 bytes"));
                }
                Some(s.to_owned())
            }
        };
        let gain_db = opt_f64_range(pairs, "gain_db", "gain_db", -24.0, 12.0, 0.0)? as f32;
        let line_pairs = get_key(pairs, "lines")
            .ok_or_else(|| AudioError::at(ErrorCode::MissingField, "lines", "missing required field `lines`"))?
            .as_object()
            .ok_or_else(|| AudioError::at(ErrorCode::WrongType, "lines", "`lines` must be an object"))?;
        if line_pairs.len() > MAX_VOICE_PACK_LINES {
            return Err(AudioError::at(ErrorCode::Limit, "lines", format!("a voice pack may map at most {MAX_VOICE_PACK_LINES} lines")).with_numbers(line_pairs.len() as f64, MAX_VOICE_PACK_LINES as f64));
        }
        let mut lines = BTreeMap::new();
        for (key, entry) in line_pairs {
            let at = format!("lines.{key}");
            if !valid_line_key(key) {
                return Err(AudioError::at(ErrorCode::OutOfRange, &at, "line key must match [a-z][a-z0-9_.-]{0,95}"));
            }
            if lines.contains_key(key) {
                return Err(AudioError::at(ErrorCode::Duplicate, &at, format!("line key `{key}` appears twice")));
            }
            let line = match entry {
                Json::Str(path) => {
                    if !is_safe_rel_path(path, &[".ogg", ".wav"]) {
                        return Err(AudioError::at(ErrorCode::OutOfRange, &at, "line audio path must be a safe relative .ogg or .wav path"));
                    }
                    VoicePackLine { file: path.clone(), gain_db: 0.0, trim_start_s: None, trim_end_s: None }
                }
                Json::Obj(_) => {
                    let fields = check_object(entry, &at, PACK_LINE_KEYS)?;
                    let file = get_key(fields, "file")
                        .ok_or_else(|| AudioError::at(ErrorCode::MissingField, format!("{at}.file"), "missing required field `file`"))?
                        .as_str()
                        .ok_or_else(|| AudioError::at(ErrorCode::WrongType, format!("{at}.file"), "expected a string"))?;
                    if !is_safe_rel_path(file, &[".ogg", ".wav"]) {
                        return Err(AudioError::at(ErrorCode::OutOfRange, format!("{at}.file"), "line audio path must be a safe relative .ogg or .wav path"));
                    }
                    let line_gain = opt_f64_range(fields, &format!("{at}.gain_db"), "gain_db", -24.0, 12.0, 0.0)? as f32;
                    let trim_start_s = opt_some_f64(fields, &format!("{at}.trim_start_s"), "trim_start_s", 0.0, MAX_VOICE_LINE_S)?;
                    let trim_end_s = opt_some_f64(fields, &format!("{at}.trim_end_s"), "trim_end_s", 0.0, MAX_VOICE_LINE_S)?;
                    if let Some(e) = trim_end_s {
                        let s = trim_start_s.unwrap_or(0.0);
                        if e <= s {
                            return Err(AudioError::at(ErrorCode::OutOfRange, &at, "`trim_end_s` must be strictly greater than `trim_start_s` (or 0.0)").with_numbers(e, s));
                        }
                    }
                    VoicePackLine { file: file.to_owned(), gain_db: line_gain, trim_start_s, trim_end_s }
                }
                _ => return Err(AudioError::at(ErrorCode::WrongType, &at, "expected an audio path string or line object")),
            };
            lines.insert(key.clone(), line);
        }
        Ok(VoicePackManifest { id: id.to_owned(), locale: locale.to_owned(), licence: licence.to_owned(), source, gain_db, lines })
    }
}

/// BCP 47 parent fallback chain, most specific first (`"zh-Hans-CN"` -> `["zh-Hans-CN", "zh-Hans", "zh"]`).
pub fn locale_fallback_chain(locale: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut cur = locale.trim();
    while !cur.is_empty() {
        out.push(cur);
        match cur.rsplit_once('-') {
            Some((parent, _)) => cur = parent,
            None => break,
        }
    }
    out
}

pub(super) fn decode_voice_bytes(line_id: &str, path: &str, bytes: &[u8], trim_start_s: Option<f64>, trim_end_s: Option<f64>) -> Result<Sound> {
    let lower = path.to_ascii_lowercase();
    let (rate, channels, mut samples) = if lower.ends_with(".wav") {
        let header = wav::decode_frames(bytes, 0)?;
        if !(MIN_RATE..=MAX_RATE).contains(&header.rate) {
            return Err(AudioError::at(ErrorCode::BadSound, path, "WAV sample rate out of range").with_numbers(header.rate as f64, MAX_RATE as f64));
        }
        let max_frames = voice_max_frames(header.rate, header.channels.max(1) as usize);
        let decoded = wav::decode_frames(bytes, max_frames + 1)?;
        if decoded.frames() > max_frames {
            return Err(AudioError::at(ErrorCode::Limit, path, format!("voice line exceeds {MAX_VOICE_LINE_S:.0} s / sample cap")).with_numbers(decoded.frames() as f64, max_frames as f64));
        }
        (decoded.rate, decoded.channels, decoded.samples)
    } else if lower.ends_with(".ogg") {
        let mut dec = vorbis::Decoder::new(bytes.to_vec())?;
        let info = dec.info().clone();
        let ch = dec.channels();
        let out_ch = ch.min(2);
        let max_frames = voice_max_frames(info.rate, out_ch);
        if let Some(total) = info.total_frames {
            if total as usize > max_frames {
                return Err(AudioError::at(ErrorCode::Limit, path, format!("voice line exceeds {MAX_VOICE_LINE_S:.0} s / sample cap")).with_numbers(total as f64, max_frames as f64));
            }
        }
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 4096 * ch];
        let mut folded = Vec::new();
        loop {
            let n = dec.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if out.len() / out_ch + n > max_frames {
                return Err(AudioError::at(ErrorCode::Limit, path, format!("voice line exceeds {MAX_VOICE_LINE_S:.0} s / sample cap")).with_numbers((out.len() / out_ch + n) as f64, max_frames as f64));
            }
            if ch > 2 {
                vorbis::downmix_stereo(&buf[..n * ch], ch, &mut folded);
                out.extend_from_slice(&folded);
            } else {
                out.extend_from_slice(&buf[..n * ch]);
            }
        }
        (info.rate, out_ch as u16, out)
    } else {
        return Err(AudioError::at(ErrorCode::Unsupported, path, "voice pack file must be .ogg or .wav"));
    };

    let ch = channels.max(1) as usize;
    let total_frames = samples.len() / ch;
    let start_frame = match trim_start_s {
        None => 0,
        Some(s) if !s.is_finite() || s < 0.0 => {
            return Err(AudioError::at(ErrorCode::OutOfRange, path, "trim_start_s must be finite and >= 0"));
        }
        Some(s) => (dmath::round_f64(s * rate as f64) as usize).min(total_frames),
    };
    let end_frame = match trim_end_s {
        None => total_frames,
        Some(e) if !e.is_finite() || e <= 0.0 => {
            return Err(AudioError::at(ErrorCode::OutOfRange, path, "trim_end_s must be finite and > 0"));
        }
        Some(e) => (dmath::round_f64(e * rate as f64) as usize).min(total_frames),
    };
    if start_frame >= end_frame {
        return Err(AudioError::at(ErrorCode::BadSound, path, "trimmed voice clip has zero frames"));
    }
    if start_frame > 0 || end_frame < total_frames {
        samples = samples[start_frame * ch..end_frame * ch].to_vec();
    }
    Sound::from_interleaved_any(format!("voice:{line_id}"), rate, channels, samples)
}

fn voice_max_frames(rate: u32, channels: usize) -> usize {
    let by_duration = MAX_VOICE_LINE_S * rate as f64;
    let by_samples = (MAX_VOICE_SAMPLES / channels.max(1)) as f64;
    (dmath::floor_f64(by_duration.min(by_samples)) as usize).max(1)
}

fn req_str<'a>(pairs: &'a [(String, Json)], key: &str) -> Result<&'a str> {
    get_key(pairs, key)
        .ok_or_else(|| AudioError::at(ErrorCode::MissingField, key, format!("missing required field `{key}`")))?
        .as_str()
        .ok_or_else(|| AudioError::at(ErrorCode::WrongType, key, "expected a string"))
}

fn opt_f64_range(pairs: &[(String, Json)], path: &str, key: &str, lo: f64, hi: f64, default: f64) -> Result<f64> {
    match get_key(pairs, key) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => {
            let x = v.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, path, "expected a number"))?;
            if !x.is_finite() || !(lo..=hi).contains(&x) {
                return Err(AudioError::at(ErrorCode::OutOfRange, path, format!("must be {lo}..={hi}")).with_numbers(x, if x < lo { lo } else { hi }));
            }
            Ok(x)
        }
    }
}

fn opt_some_f64(pairs: &[(String, Json)], path: &str, key: &str, lo: f64, hi: f64) -> Result<Option<f64>> {
    match get_key(pairs, key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => {
            let x = v.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, path, "expected a number"))?;
            if !x.is_finite() || !(lo..=hi).contains(&x) {
                return Err(AudioError::at(ErrorCode::OutOfRange, path, format!("must be {lo}..={hi}")).with_numbers(x, if x < lo { lo } else { hi }));
            }
            Ok(Some(x))
        }
    }
}

fn valid_bcp47(s: &str) -> bool {
    !s.is_empty() && s.len() <= 35 && s.split('-').all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn valid_line_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= 96 && b[0].is_ascii_lowercase() && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'_' | b'.' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_sample_rate_voice_frame_caps_follow_sample_ceiling() {
        assert_eq!(voice_max_frames(96_000, 1), 120 * 96_000);
        assert_eq!(voice_max_frames(96_000, 2), MAX_VOICE_SAMPLES / 2);
        assert_eq!(voice_max_frames(48_000, 2), 120 * 48_000);
        assert_eq!(voice_max_frames(22_050, 1), 120 * 22_050);
    }
}
