#![forbid(unsafe_code)]
//! Swappable music set manifests (`specula.music_set.v1`, `assets/music_sets/*.json`) and
//! offline BS.1770 loudness / true-peak auditing (docs/design/GAME_SYSTEMS.md §6).

mod audit;

pub use audit::{audit_music_set, AuditSeverity, CueAudit, MusicAuditFinding, MusicAuditReport, MAX_AUDIT_JUMP_LU, MAX_AUDIT_S, SILENCE_LUFS};

use crate::dsp;
use crate::error::{AudioError, ErrorCode, Result};
use crate::mixer::{self, Bus, DuckRule, MAX_DUCKS};
use crate::stream::StreamParams;
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};

pub const MUSIC_SET_FORMAT: &str = "specula.music_set.v1";
pub const MAX_MUSIC_SET_BYTES: usize = 256 * 1024;
pub const MAX_MOODS: usize = 32;
pub const MAX_CROSSFADE_S: f32 = 10.0;
pub const DEFAULT_CROSSFADE_S: f32 = 1.5;
pub const MIN_TARGET_LUFS: f64 = -36.0;
pub const MAX_TARGET_LUFS: f64 = -10.0;
pub const DEFAULT_TARGET_LUFS: f64 = -24.0;
pub const MIN_LUFS_TOLERANCE: f64 = 0.5;
pub const MAX_LUFS_TOLERANCE: f64 = 6.0;
pub const DEFAULT_LUFS_TOLERANCE: f64 = 2.0;
pub const MIN_PEAK_CEILING_DBTP: f64 = -6.0;
pub const MAX_PEAK_CEILING_DBTP: f64 = 0.0;
pub const DEFAULT_PEAK_CEILING_DBTP: f64 = -1.0;

const ROOT_KEYS: &[&str] = &[
    "format",
    "id",
    "name",
    "about",
    "licence",
    "default_mood",
    "crossfade_s",
    "default_crossfade_s",
    "target_lufs",
    "lufs_tolerance_lu",
    "peak_ceiling_dbtp",
    "ducks",
    "moods",
];
const MOOD_KEYS: &[&str] = &["source", "looping", "crossfade_s", "gain_db", "loop_start_frame", "loop_end_frame", "next_mood"];
const DUCK_KEYS: &[&str] = &["source", "target", "depth_db", "threshold_db", "attack_s", "release_s"];

/// One mood cue inside a [`MusicSet`].
#[derive(Clone, Debug, PartialEq)]
pub struct MusicCue {
    pub mood: String,
    /// Relative path under `assets/` ending in `.json` (pattern piece) or `.ogg` (Vorbis stream).
    pub source: String,
    pub looping: bool,
    /// Optional per-mood crossfade override in seconds (`0..=10`).
    pub crossfade_s: Option<f32>,
    /// Per-mood trim gain in dB (`-24..=12`, default `0`).
    pub gain_db: f32,
    pub loop_start_frame: Option<u64>,
    pub loop_end_frame: Option<u64>,
    /// Mood to transition to when a non-looping sting completes.
    pub next_mood: Option<String>,
}

impl MusicCue {
    /// Builds [`StreamParams`] on [`Bus::Music`] ready for [`crate::Audio::play_stream`] or
    /// [`crate::Audio::crossfade`].
    pub fn stream_params(&self, default_crossfade_s: f32) -> StreamParams {
        StreamParams {
            bus: Bus::Music,
            gain: dsp::db_to_gain(self.gain_db as f64) as f32,
            pan: 0.0,
            fade_in_s: self.crossfade_s.unwrap_or(default_crossfade_s),
            looping: self.looping,
            loop_start: self.loop_start_frame.unwrap_or(0),
            loop_end: self.loop_end_frame,
            start_at: 0,
        }
    }
}

/// Parsed, validated `specula.music_set.v1` manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicSet {
    pub id: String,
    pub name: Option<String>,
    pub about: Option<String>,
    pub licence: Option<String>,
    pub default_mood: String,
    pub default_crossfade_s: f32,
    pub target_lufs: f64,
    pub lufs_tolerance_lu: f64,
    pub peak_ceiling_dbtp: f64,
    pub ducks: Vec<DuckRule>,
    pub moods: BTreeMap<String, MusicCue>,
}

impl MusicSet {
    /// Parses a `specula.music_set.v1` JSON document with strict unknown/duplicate key, range,
    /// path-safety, and mood cross-reference validation.
    pub fn parse(text: &str) -> Result<MusicSet> {
        if text.len() > MAX_MUSIC_SET_BYTES {
            return Err(AudioError::at(ErrorCode::Limit, "", format!("music set exceeds {MAX_MUSIC_SET_BYTES} bytes")).with_numbers(text.len() as f64, MAX_MUSIC_SET_BYTES as f64));
        }
        let doc = Json::parse(text).map_err(|e| AudioError::new(ErrorCode::Json, e.message).with_offset(e.offset))?;
        MusicSet::from_json(&doc)
    }

    pub fn from_json(doc: &Json) -> Result<MusicSet> {
        let pairs = check_object(doc, "", ROOT_KEYS)?;
        if has_key(pairs, "crossfade_s") && has_key(pairs, "default_crossfade_s") {
            return Err(AudioError::at(ErrorCode::Duplicate, "default_crossfade_s", "specify either `crossfade_s` or `default_crossfade_s`, not both"));
        }
        match get_key(pairs, "format") {
            None => return Err(AudioError::at(ErrorCode::MissingField, "format", "missing required field `format`")),
            Some(v) => match v.as_str() {
                Some(MUSIC_SET_FORMAT) => {}
                Some(other) => return Err(AudioError::at(ErrorCode::UnknownName, "format", format!("expected `{MUSIC_SET_FORMAT}`, got `{other}`"))),
                None => return Err(AudioError::at(ErrorCode::WrongType, "format", "expected string `specula.music_set.v1`")),
            },
        }
        let id = match get_key(pairs, "id") {
            None => return Err(AudioError::at(ErrorCode::MissingField, "id", "missing required field `id`")),
            Some(v) => {
                let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "id", "expected a string"))?;
                if !is_valid_id(s, 64) {
                    return Err(AudioError::at(ErrorCode::OutOfRange, "id", "music set `id` must match [a-z][a-z0-9_]{0,63}"));
                }
                s.to_owned()
            }
        };
        let name = opt_plain_str(pairs, "name", 1, 128)?;
        let about = opt_plain_str(pairs, "about", 0, 256)?;
        let licence = opt_plain_str(pairs, "licence", 1, 256)?;
        let xfade_key = if has_key(pairs, "default_crossfade_s") { "default_crossfade_s" } else { "crossfade_s" };
        let default_crossfade_s = opt_number(pairs, "", xfade_key, 0.0, MAX_CROSSFADE_S as f64, DEFAULT_CROSSFADE_S as f64)? as f32;
        let target_lufs = opt_number(pairs, "", "target_lufs", MIN_TARGET_LUFS, MAX_TARGET_LUFS, DEFAULT_TARGET_LUFS)?;
        let lufs_tolerance_lu = opt_number(pairs, "", "lufs_tolerance_lu", MIN_LUFS_TOLERANCE, MAX_LUFS_TOLERANCE, DEFAULT_LUFS_TOLERANCE)?;
        let peak_ceiling_dbtp = opt_number(pairs, "", "peak_ceiling_dbtp", MIN_PEAK_CEILING_DBTP, MAX_PEAK_CEILING_DBTP, DEFAULT_PEAK_CEILING_DBTP)?;
        let ducks = parse_ducks(get_key(pairs, "ducks"))?;
        let moods = parse_moods(get_key(pairs, "moods"))?;

        for (mood_name, cue) in &moods {
            if let Some(next) = &cue.next_mood {
                if !moods.contains_key(next) {
                    return Err(AudioError::at(
                        ErrorCode::UnknownName,
                        format!("moods.{mood_name}.next_mood"),
                        format!("`next_mood` target `{next}` is not defined in `moods`"),
                    ));
                }
            }
        }
        let default_mood = match get_key(pairs, "default_mood") {
            None | Some(Json::Null) => {
                if moods.contains_key("explore") {
                    "explore".to_owned()
                } else {
                    moods.keys().next().cloned().unwrap_or_default()
                }
            }
            Some(v) => {
                let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "default_mood", "expected a mood name string"))?;
                if !moods.contains_key(s) {
                    return Err(AudioError::at(ErrorCode::UnknownName, "default_mood", format!("`default_mood` `{s}` is not defined in `moods`")));
                }
                s.to_owned()
            }
        };

        Ok(MusicSet { id, name, about, licence, default_mood, default_crossfade_s, target_lufs, lufs_tolerance_lu, peak_ceiling_dbtp, ducks, moods })
    }

    pub fn cue(&self, mood: &str) -> Option<&MusicCue> {
        self.moods.get(mood)
    }

    pub fn effective_crossfade_s(&self, mood: &str) -> f32 {
        self.moods.get(mood).and_then(|c| c.crossfade_s).unwrap_or(self.default_crossfade_s)
    }

    /// Formats the set's duck rules for [`crate::Audio::apply_settings`] (clears unused slots).
    pub fn duck_slots(&self) -> Vec<(usize, Option<DuckRule>)> {
        (0..MAX_DUCKS).map(|i| (i, self.ducks.get(i).copied())).collect()
    }
}

fn parse_moods(val: Option<&Json>) -> Result<BTreeMap<String, MusicCue>> {
    let pairs = val.and_then(Json::as_object).ok_or_else(|| AudioError::at(ErrorCode::MissingField, "moods", "`moods` must be an object of 1..=32 moods"))?;
    if pairs.is_empty() || pairs.len() > MAX_MOODS {
        return Err(AudioError::at(ErrorCode::Limit, "moods", format!("music set must define 1..={MAX_MOODS} moods")).with_numbers(pairs.len() as f64, MAX_MOODS as f64));
    }
    let mut moods = BTreeMap::new();
    for (mood, entry) in pairs {
        let at = format!("moods.{mood}");
        if !is_valid_id(mood, 32) {
            return Err(AudioError::at(ErrorCode::OutOfRange, &at, "mood name must match [a-z][a-z0-9_]{0,31}"));
        }
        if moods.contains_key(mood) {
            return Err(AudioError::at(ErrorCode::Duplicate, &at, format!("mood `{mood}` is defined twice")));
        }
        let fields = check_object(entry, &at, MOOD_KEYS)?;
        let src = match get_key(fields, "source") {
            None => return Err(AudioError::at(ErrorCode::MissingField, format!("{at}.source"), "missing required field `source`")),
            Some(v) => v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, format!("{at}.source"), "expected a relative track path"))?,
        };
        if !is_safe_rel_path(src, &[".json", ".ogg"]) {
            return Err(AudioError::at(ErrorCode::OutOfRange, format!("{at}.source"), "mood `source` must be a safe relative .json or .ogg path (no '..', drive letters, or hidden segments)"));
        }
        let looping = match get_key(fields, "looping") {
            None | Some(Json::Null) => true,
            Some(v) => v.as_bool().ok_or_else(|| AudioError::at(ErrorCode::WrongType, format!("{at}.looping"), "expected a boolean"))?,
        };
        let crossfade_s = match get_key(fields, "crossfade_s") {
            None | Some(Json::Null) => None,
            Some(v) => Some(check_num_val(v, &format!("{at}.crossfade_s"), 0.0, MAX_CROSSFADE_S as f64)? as f32),
        };
        let gain_db = opt_number(fields, &at, "gain_db", -24.0, 12.0, 0.0)? as f32;
        let loop_start_frame = opt_u64(fields, &at, "loop_start_frame")?;
        let loop_end_frame = opt_u64(fields, &at, "loop_end_frame")?;
        if let (Some(s), Some(e)) = (loop_start_frame, loop_end_frame) {
            if s >= e {
                return Err(AudioError::at(ErrorCode::OutOfRange, format!("{at}.loop_start_frame"), "`loop_start_frame` must be less than `loop_end_frame`").with_numbers(s as f64, e as f64));
            }
        } else if let Some(0) = loop_end_frame {
            return Err(AudioError::at(ErrorCode::OutOfRange, format!("{at}.loop_end_frame"), "`loop_end_frame` must be > 0").with_numbers(0.0, 1.0));
        }
        let next_mood = match get_key(fields, "next_mood") {
            None | Some(Json::Null) => None,
            Some(v) => {
                let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, format!("{at}.next_mood"), "expected a mood name string"))?;
                if !is_valid_id(s, 32) {
                    return Err(AudioError::at(ErrorCode::OutOfRange, format!("{at}.next_mood"), "`next_mood` must be a valid mood name"));
                }
                Some(s.to_owned())
            }
        };
        moods.insert(mood.clone(), MusicCue { mood: mood.clone(), source: src.to_owned(), looping, crossfade_s, gain_db, loop_start_frame, loop_end_frame, next_mood });
    }
    Ok(moods)
}

fn parse_ducks(val: Option<&Json>) -> Result<Vec<DuckRule>> {
    let Some(j) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = j.as_array().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "ducks", "`ducks` must be an array of at most 4 rules"))?;
    if arr.len() > MAX_DUCKS {
        return Err(AudioError::at(ErrorCode::Limit, "ducks", format!("at most {MAX_DUCKS} duck rules are allowed")).with_numbers(arr.len() as f64, MAX_DUCKS as f64));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let at = format!("ducks[{i}]");
        let fields = check_object(item, &at, DUCK_KEYS)?;
        let source = parse_bus(fields, &at, "source")?;
        let target = parse_bus(fields, &at, "target")?;
        let depth_db = match get_key(fields, "depth_db") {
            None => return Err(AudioError::at(ErrorCode::MissingField, format!("{at}.depth_db"), "missing required field `depth_db`")),
            Some(v) => check_num_val(v, &format!("{at}.depth_db"), 0.0, 60.0)? as f32,
        };
        let threshold_db = opt_number(fields, &at, "threshold_db", -90.0, 0.0, -40.0)? as f32;
        let attack_s = opt_number(fields, &at, "attack_s", 0.001, 5.0, 0.05)? as f32;
        let release_s = opt_number(fields, &at, "release_s", 0.001, 10.0, 0.4)? as f32;
        let rule = DuckRule { source, target, depth_db, threshold_db, attack_s, release_s };
        mixer::validate_duck(i, Some(&rule)).map_err(|mut e| {
            e.path = at;
            e
        })?;
        out.push(rule);
    }
    Ok(out)
}

fn parse_bus(fields: &[(String, Json)], parent: &str, key: &str) -> Result<Bus> {
    let p = format!("{parent}.{key}");
    let s = get_key(fields, key)
        .ok_or_else(|| AudioError::at(ErrorCode::MissingField, &p, format!("missing required field `{key}`")))?
        .as_str()
        .ok_or_else(|| AudioError::at(ErrorCode::WrongType, &p, "expected a bus name"))?;
    Bus::from_name(s).ok_or_else(|| AudioError::at(ErrorCode::UnknownName, p, format!("unknown bus `{s}` (master, sfx, ui, ambience, music, voice)")))
}

pub(crate) fn check_object<'a>(j: &'a Json, path: &str, allowed: &[&str]) -> Result<&'a [(String, Json)]> {
    let pairs = j.as_object().ok_or_else(|| AudioError::at(ErrorCode::WrongType, path, "expected a JSON object"))?;
    let mut seen = BTreeSet::new();
    for (k, _) in pairs {
        let kp = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
        if !allowed.contains(&k.as_str()) {
            return Err(AudioError::at(ErrorCode::UnknownField, kp, format!("unknown field `{k}` (allowed: {})", allowed.join(", "))));
        }
        if !seen.insert(k.as_str()) {
            return Err(AudioError::at(ErrorCode::Duplicate, kp, format!("duplicate field `{k}`")));
        }
    }
    Ok(pairs)
}

pub(crate) fn get_key<'a>(pairs: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn has_key(pairs: &[(String, Json)], key: &str) -> bool {
    pairs.iter().any(|(k, _)| k == key)
}

fn check_num_val(j: &Json, path: &str, lo: f64, hi: f64) -> Result<f64> {
    let v = j.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, path, "expected a number"))?;
    if !v.is_finite() || !(lo..=hi).contains(&v) {
        return Err(AudioError::at(ErrorCode::OutOfRange, path, format!("must be {lo}..={hi}")).with_numbers(v, if v < lo { lo } else { hi }));
    }
    Ok(v)
}

fn opt_number(pairs: &[(String, Json)], parent: &str, key: &str, lo: f64, hi: f64, default: f64) -> Result<f64> {
    let path = if parent.is_empty() { key.to_owned() } else { format!("{parent}.{key}") };
    match get_key(pairs, key) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => check_num_val(v, &path, lo, hi),
    }
}

fn opt_u64(pairs: &[(String, Json)], parent: &str, key: &str) -> Result<Option<u64>> {
    let path = if parent.is_empty() { key.to_owned() } else { format!("{parent}.{key}") };
    match get_key(pairs, key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or_else(|| AudioError::at(ErrorCode::WrongType, path, "expected a non-negative whole number")),
    }
}

fn opt_plain_str(pairs: &[(String, Json)], key: &str, min_len: usize, max_len: usize) -> Result<Option<String>> {
    match get_key(pairs, key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => {
            let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, key, "expected a string"))?;
            if (min_len > 0 && s.trim().is_empty()) || s.len() < min_len || s.len() > max_len || has_hidden_chars(s) {
                return Err(AudioError::at(ErrorCode::OutOfRange, key, format!("`{key}` must be {min_len}..={max_len} plain UTF-8 bytes")));
            }
            Ok(Some(s.to_owned()))
        }
    }
}

pub(crate) fn is_valid_id(s: &str, max_len: usize) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= max_len && b[0].is_ascii_lowercase() && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

pub(crate) fn has_hidden_chars(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\u{0000}'..='\u{0008}'
                | '\u{000B}'..='\u{001F}'
                | '\u{007F}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
                | '\u{E0000}'..='\u{E007F}'
        )
    })
}

/// Validates a segment-safe relative path ending in one of `allowed_exts` (case-insensitive).
pub(crate) fn is_safe_rel_path(path: &str, allowed_exts: &[&str]) -> bool {
    if path.is_empty() || path.len() > 256 || path.starts_with('/') || path.ends_with('/') || path.contains('\\') || path.contains(':') || has_hidden_chars(path) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    if !allowed_exts.iter().any(|ext| lower.ends_with(ext)) {
        return false;
    }
    path.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.'))
}
