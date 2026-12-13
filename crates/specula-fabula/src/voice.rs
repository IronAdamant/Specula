//! Voice-pack manifests (`specula.voice_pack.v1`, `assets/voices/<pack>/pack.json`) and honest
//! project speech status (`SpeechMode`, `SpeechReport`).
//!
//! Enforces the owner's speech honesty rule (docs/design/GAME_SYSTEMS.md): speech status is
//! computed solely from real project files and configured voice profiles; agents can never fake
//! or override speech coverage.

use crate::report::{check_unknown_keys, has_hidden_chars, join_path, parse_json_bounded, require_format, valid_id, valid_key, Problem, MAX_ID_LEN};
use crate::story::Story;
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};

pub const PACK_FORMAT: &str = "specula.voice_pack.v1";
pub const MAX_VOICE_PACKS: usize = 16;
pub const MAX_PACK_BYTES: usize = 512 * 1024;
pub const MAX_PACK_LINES: usize = 4_096;
pub const MAX_UNVOICED_LISTED: usize = 64;
pub const MAX_REPORT_PROBLEMS: usize = 100;
pub const MAX_LINE_DURATION_S: f64 = 120.0;

/// Honest speech backing reported by `voice_status` from real project files only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechMode {
    /// Lines show captions only; no voice-pack audio and no babble profiles are configured.
    CaptionsOnly,
    /// Lines use zero-dependency non-language babble synthesis alongside captions.
    Babble,
    /// Every referenced spoken line has a real `.ogg`/`.wav` file in an installed voice pack.
    VoicePack,
    /// Some lines have voice-pack files while others fall back to babble or captions only.
    Mixed,
}

impl SpeechMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SpeechMode::CaptionsOnly => "captions_only",
            SpeechMode::Babble => "babble",
            SpeechMode::VoicePack => "voice_pack",
            SpeechMode::Mixed => "mixed",
        }
    }
}

/// Parsed `assets/voices/<pack>/pack.json` manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoicePack {
    pub id: String,
    pub locale: String,
    pub licence: String,
    pub source: Option<String>,
    /// Line key -> relative `.ogg` or `.wav` path within the pack folder.
    pub lines: BTreeMap<String, String>,
}

impl VoicePack {
    /// Parses a `specula.voice_pack.v1` manifest with strict path, range, and licence validation.
    pub fn parse(file: &str, text: &str) -> Result<VoicePack, Vec<Problem>> {
        let doc = parse_json_bounded(file, text, MAX_PACK_BYTES).map_err(|p| vec![*p])?;
        let Some(root) = doc.as_object() else {
            return Err(vec![Problem::error(file, "not_an_object", "", "voice pack manifest must be a JSON object")]);
        };
        let mut problems = check_unknown_keys(file, "", root, &["format", "id", "locale", "licence", "source", "gain_db", "lines"]);
        if let Some(p) = require_format(file, &doc, PACK_FORMAT) {
            problems.push(p);
        }
        let id = match doc.get("id").and_then(Json::as_str).filter(|s| valid_id(s, MAX_ID_LEN)) {
            Some(s) => s.to_owned(),
            None => {
                problems.push(Problem::error(file, "bad_id", "id", "pack \"id\" must match [a-z][a-z0-9_]{0,63}"));
                String::new()
            }
        };
        let locale = match doc.get("locale").and_then(Json::as_str).filter(|s| valid_locale(s)) {
            Some(s) => s.to_owned(),
            None => {
                problems.push(Problem::error(file, "bad_locale", "locale", "\"locale\" must be a BCP 47 tag like \"en\" or \"pt-BR\""));
                String::new()
            }
        };
        let licence = match doc.get("licence").and_then(Json::as_str).filter(|s| !s.trim().is_empty() && s.len() <= 256 && !has_hidden_chars(s)) {
            Some(s) => s.to_owned(),
            None => {
                problems.push(Problem::error(file, "missing_licence", "licence", "a voice pack must declare a non-empty \"licence\" (1..=256 bytes)"));
                String::new()
            }
        };
        let source = match doc.get("source") {
            None | Some(Json::Null) => None,
            Some(j) => match j.as_str().filter(|s| !s.is_empty() && s.len() <= 64 && !has_hidden_chars(s)) {
                Some(s) => Some(s.to_owned()),
                None => {
                    problems.push(Problem::error(file, "bad_source", "source", "\"source\" must be 1..=64 plain bytes"));
                    None
                }
            },
        };
        if let Some(g) = doc.get("gain_db").filter(|j| !j.is_null()) {
            if !g.as_f64().is_some_and(|db| (-24.0..=12.0).contains(&db)) {
                problems.push(Problem::error(file, "out_of_range", "gain_db", "\"gain_db\" must be a number in -24..=12 dB"));
            }
        }
        let mut lines = BTreeMap::new();
        match doc.get("lines").and_then(Json::as_object) {
            None => problems.push(Problem::error(file, "bad_lines", "lines", "\"lines\" must be an object mapping line keys to audio files")),
            Some(pairs) if pairs.len() > MAX_PACK_LINES => {
                problems.push(Problem::error(file, "too_many_lines", "lines", format!("a voice pack may map at most {MAX_PACK_LINES} lines")));
            }
            Some(pairs) => {
                for (key, entry) in pairs {
                    let at = join_path("lines", key);
                    if !valid_key(key) {
                        problems.push(Problem::error(file, "bad_key", &at, "line key must match [a-z][a-z0-9_.-]{0,95}"));
                        continue;
                    }
                    if lines.contains_key(key) {
                        problems.push(Problem::error(file, "duplicate_key", &at, format!("line key \"{key}\" is mapped twice in this voice pack")));
                        continue;
                    }
                    let rel = match entry {
                        Json::Str(s) => Some(s.as_str()),
                        Json::Obj(o) => {
                            problems.extend(check_unknown_keys(file, &at, o, &["file", "gain_db", "trim_start_s", "trim_end_s"]));
                            validate_line_options(file, &at, entry, &mut problems);
                            entry.get("file").and_then(Json::as_str)
                        }
                        _ => None,
                    };
                    match rel.filter(|p| safe_audio_rel(p)) {
                        Some(p) => {
                            lines.insert(key.clone(), p.to_owned());
                        }
                        None => problems.push(Problem::error(
                            file,
                            "bad_audio_path",
                            &at,
                            "audio path must be a relative .ogg or .wav inside the pack folder (no '..', drive letters or leading '/')",
                        )),
                    }
                }
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(VoicePack { id, locale, licence, source, lines })
    }

    /// Validates pack folder/id consistency, safe paths, and (when `present_files` is given)
    /// whether every mapped audio file actually exists in the pack folder. Errors are always kept
    /// ahead of warnings before enforcing [`MAX_REPORT_PROBLEMS`].
    pub fn validate(&self, file: &str, present_files: Option<&BTreeSet<String>>) -> Vec<Problem> {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        if let Some(dir) = file.strip_prefix("assets/voices/").and_then(|r| r.strip_suffix("/pack.json")) {
            if !dir.contains('/') && self.id != dir {
                errors.push(Problem::error(
                    file,
                    "pack_id_mismatch",
                    "id",
                    format!("voice pack id \"{}\" must match its folder name \"{dir}\"", self.id),
                ));
            }
        }
        for (key, rel) in &self.lines {
            if !safe_audio_rel(rel) {
                if errors.len() < MAX_REPORT_PROBLEMS {
                    errors.push(Problem::error(
                        file,
                        "bad_audio_path",
                        &join_path("lines", key),
                        format!("audio path \"{rel}\" is not a safe relative .ogg or .wav path"),
                    ));
                }
            } else if let Some(present) = present_files {
                if !present.contains(rel) && warnings.len() < MAX_REPORT_PROBLEMS {
                    warnings.push(Problem::warning(
                        file,
                        "missing_voice_file",
                        &join_path("lines", key),
                        format!("voice pack \"{}\" maps line \"{key}\" to \"{rel}\", which does not exist in the project", self.id),
                    ));
                }
            }
        }
        let rem = MAX_REPORT_PROBLEMS.saturating_sub(errors.len());
        errors.extend(warnings.into_iter().take(rem));
        errors
    }
}

/// Honest speech coverage report returned by `voice_status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechReport {
    pub locale: String,
    pub mode: SpeechMode,
    pub total_lines: usize,
    pub voiced_count: usize,
    pub babble_count: usize,
    pub unvoiced_count: usize,
    pub unvoiced_lines: Vec<String>,
    pub packs_found: Vec<String>,
    pub summary: String,
    pub problems: Vec<Problem>,
}

impl SpeechReport {
    /// Returns the number of lines backed by captions only (neither voice-pack audio nor babble).
    pub fn captions_only_count(&self) -> usize {
        self.unvoiced_count.saturating_sub(self.babble_count)
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("locale", Json::from(self.locale.as_str())),
            ("mode", Json::from(self.mode.as_str())),
            ("total_lines", Json::from(self.total_lines)),
            ("voiced_count", Json::from(self.voiced_count)),
            ("babble_count", Json::from(self.babble_count)),
            ("unvoiced_count", Json::from(self.unvoiced_count)),
            ("unvoiced_lines", Json::arr(self.unvoiced_lines.iter().map(|s| Json::from(s.as_str())))),
            ("packs_found", Json::arr(self.packs_found.iter().map(|s| Json::from(s.as_str())))),
            ("summary", Json::from(self.summary.as_str())),
            ("problems", Json::arr(self.problems.iter().map(Problem::to_json))),
        ])
    }
}

/// Returns the BCP 47 parent-subtag fallback chain for `locale` (most specific first), e.g.
/// `"zh-Hans-CN"` -> `["zh-Hans-CN", "zh-Hans", "zh"]`.
pub fn locale_chain(locale: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = locale;
    loop {
        if !cur.is_empty() {
            out.push(cur.to_owned());
        }
        match cur.rsplit_once('-') {
            Some((parent, _)) => cur = parent,
            None => break,
        }
    }
    out
}

/// Returns `Some(depth)` if `pack_locale` matches `want` or one of its BCP 47 parent tags
/// (`0` = exact match, `1` = parent, etc.).
pub fn locale_specificity(pack_locale: &str, want: &str) -> Option<usize> {
    let mut cur = want;
    let mut depth = 0usize;
    loop {
        if pack_locale.eq_ignore_ascii_case(cur) {
            return Some(depth);
        }
        match cur.rsplit_once('-') {
            Some((parent, _)) => {
                cur = parent;
                depth += 1;
            }
            None => return None,
        }
    }
}

/// Returns `true` if `pack_locale` matches `want` or any BCP 47 parent tag of `want`.
pub fn locale_matches(pack_locale: &str, want: &str) -> bool {
    locale_specificity(pack_locale, want).is_some()
}

/// Built-in babble voice preset names supported by `specula-audio`.
pub const BUILTIN_VOICE_PRESETS: &[&str] = &[
    "warm_alto",
    "gruff_baritone",
    "bright_tenor",
    "nasal_trickster",
    "airy_soprano",
    "robotic_drone",
    "creature_growl",
];

/// Built-in babble timbre shorthands supported by `specula-audio`.
pub const BUILTIN_VOICE_TIMBRES: &[&str] = &["warm", "bright", "nasal", "gruff", "airy", "robotic", "creature"];

/// Returns `true` if `name` is a built-in babble voice preset or timbre shorthand.
pub fn is_builtin_voice_preset(name: &str) -> bool {
    BUILTIN_VOICE_PRESETS.contains(&name) || BUILTIN_VOICE_TIMBRES.contains(&name)
}

/// Collects deduplicated `(line_key, has_babble_profile)` entries in deterministic sorted order
/// across all project stories plus optional external dialogue lines and speaker babble profiles.
pub fn collect_story_speech_lines(
    stories: &[&Story],
    extra_dialogue_lines: &[(String, bool)],
    babble_speakers: Option<&BTreeSet<String>>,
) -> Vec<(String, bool)> {
    let mut merged: BTreeMap<String, bool> = BTreeMap::new();
    for story in stories {
        for (line_key, speaker_id) in story.line_keys() {
            let speaker_has_voice = story.speakers.get(&speaker_id).is_some_and(|sp| sp.voice.as_deref().is_some_and(is_builtin_voice_preset));
            let ext_has_babble = babble_speakers.is_some_and(|set| set.contains(&speaker_id));
            let has_babble = speaker_has_voice || ext_has_babble;
            merged.entry(line_key).and_modify(|b| *b |= has_babble).or_insert(has_babble);
        }
    }
    for (line_key, has_babble) in extra_dialogue_lines {
        merged.entry(line_key.clone()).and_modify(|b| *b |= *has_babble).or_insert(*has_babble);
    }
    merged.into_iter().collect()
}

/// Evaluates honest project speech coverage directly from parsed [`Story`] trees, optional
/// external dialogue lines, speaker babble profiles, and verified voice packs.
pub fn evaluate_project_speech(
    locale: &str,
    stories: &[&Story],
    extra_dialogue_lines: &[(String, bool)],
    babble_speakers: Option<&BTreeSet<String>>,
    packs: &[(&VoicePack, &BTreeSet<String>)],
) -> SpeechReport {
    let lines = collect_story_speech_lines(stories, extra_dialogue_lines, babble_speakers);
    evaluate_speech(locale, &lines, packs)
}

/// Computes honest speech coverage for `locale` from real `(line_key, has_babble_profile)` pairs
/// and verified `(pack, present_relative_audio_files)` entries.
pub fn evaluate_speech(locale: &str, lines: &[(String, bool)], packs: &[(&VoicePack, &BTreeSet<String>)]) -> SpeechReport {
    let mut ranked: Vec<(usize, &VoicePack, &BTreeSet<String>)> = packs
        .iter()
        .copied()
        .filter_map(|(p, files)| locale_specificity(&p.locale, locale).map(|rank| (rank, p, files)))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));

    let packs_found: Vec<String> = ranked.iter().map(|(_, p, _)| p.id.clone()).collect();
    let mut voiced_count = 0usize;
    let mut babble_count = 0usize;
    let mut unvoiced_lines = Vec::new();
    let mut unvoiced_count = 0usize;
    let mut problems = Vec::new();

    for (key, has_babble) in lines {
        let mut found_audio = false;
        for &(_, pack, present_files) in &ranked {
            if let Some(rel) = pack.lines.get(key) {
                if present_files.contains(rel) {
                    found_audio = true;
                    break;
                }
                if problems.len() < MAX_REPORT_PROBLEMS {
                    problems.push(Problem::warning(
                        &format!("assets/voices/{}/pack.json", pack.id),
                        "missing_voice_file",
                        &join_path("lines", key),
                        format!("voice pack \"{}\" maps line \"{key}\" to \"{rel}\", which does not exist in the project", pack.id),
                    ));
                }
            }
        }
        if found_audio {
            voiced_count += 1;
        } else {
            unvoiced_count += 1;
            if unvoiced_lines.len() < MAX_UNVOICED_LISTED {
                unvoiced_lines.push(key.clone());
            }
            if *has_babble {
                babble_count += 1;
            }
        }
    }

    let total_lines = lines.len();
    let mode = if total_lines == 0 {
        SpeechMode::CaptionsOnly
    } else if voiced_count == total_lines {
        SpeechMode::VoicePack
    } else if voiced_count > 0 {
        SpeechMode::Mixed
    } else if babble_count > 0 {
        SpeechMode::Babble
    } else {
        SpeechMode::CaptionsOnly
    };

    let captions_only = unvoiced_count.saturating_sub(babble_count);
    let summary = match mode {
        SpeechMode::CaptionsOnly => {
            format!("Captions only ({total_lines} line(s) for locale \"{locale}\"): no voice pack or babble profile is active, so players read captions with no spoken audio.")
        }
        SpeechMode::Babble => {
            format!("Babble synthesis ({babble_count}/{total_lines} line(s) for locale \"{locale}\"): non-language vocalisation plays alongside captions; no human voice pack is installed.")
        }
        SpeechMode::VoicePack => {
            format!("Voice pack covers all {total_lines} line(s) for locale \"{locale}\" ({}); a person should still listen to judge speech quality.", packs_found.join(", "))
        }
        SpeechMode::Mixed => {
            format!("Mixed speech for locale \"{locale}\": {voiced_count}/{total_lines} line(s) have voice-pack audio, {babble_count} fall back to babble, and {captions_only} are captions only.")
        }
    };

    SpeechReport { locale: locale.to_owned(), mode, total_lines, voiced_count, babble_count, unvoiced_count, unvoiced_lines, packs_found, summary, problems }
}

fn validate_line_options(file: &str, at: &str, entry: &Json, problems: &mut Vec<Problem>) {
    if let Some(g) = entry.get("gain_db").filter(|j| !j.is_null()) {
        if !g.as_f64().is_some_and(|db| (-24.0..=12.0).contains(&db)) {
            problems.push(Problem::error(file, "out_of_range", &join_path(at, "gain_db"), "\"gain_db\" must be a number in -24..=12 dB"));
        }
    }
    let trim_start = match entry.get("trim_start_s").filter(|j| !j.is_null()) {
        None => None,
        Some(j) => match j.as_f64().filter(|s| (0.0..=MAX_LINE_DURATION_S).contains(s)) {
            Some(s) => Some(s),
            None => {
                problems.push(Problem::error(file, "out_of_range", &join_path(at, "trim_start_s"), format!("\"trim_start_s\" must be a number in 0..={MAX_LINE_DURATION_S}")));
                None
            }
        },
    };
    let trim_end = match entry.get("trim_end_s").filter(|j| !j.is_null()) {
        None => None,
        Some(j) => match j.as_f64().filter(|s| *s > 0.0 && *s <= MAX_LINE_DURATION_S) {
            Some(s) => Some(s),
            None => {
                problems.push(Problem::error(file, "out_of_range", &join_path(at, "trim_end_s"), format!("\"trim_end_s\" must be a positive number in (0, {MAX_LINE_DURATION_S}]")));
                None
            }
        },
    };
    if let (Some(start), Some(end)) = (trim_start, trim_end) {
        if start >= end {
            problems.push(Problem::error(file, "bad_trim_range", at, format!("\"trim_start_s\" ({start}) must be strictly less than \"trim_end_s\" ({end})")));
        }
    }
}

fn valid_locale(s: &str) -> bool {
    !s.is_empty() && s.len() <= 35 && s.split('-').all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn safe_audio_rel(p: &str) -> bool {
    if p.is_empty() || p.len() > 256 || p.starts_with('/') || p.ends_with('/') || p.contains('\\') || p.contains(':') {
        return false;
    }
    let lower = p.to_ascii_lowercase();
    if !(lower.ends_with(".ogg") || lower.ends_with(".wav")) {
        return false;
    }
    p.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: &str = r#"{
      "format": "specula.voice_pack.v1",
      "id": "en_studio",
      "locale": "en",
      "licence": "CC-BY-4.0 Example Studio",
      "lines": {
        "story.intro.01": "warden/intro_01.ogg",
        "story.intro.02": { "file": "warden/intro_02.wav", "gain_db": -1.0 }
      }
    }"#;

    #[test]
    fn parses_voice_pack_and_rejects_traversal_or_missing_licence() {
        let pack = VoicePack::parse("assets/voices/en_studio/pack.json", PACK).unwrap();
        assert_eq!(pack.lines.len(), 2);

        let no_lic = PACK.replace(r#""licence": "CC-BY-4.0 Example Studio","#, "");
        assert!(VoicePack::parse("p.json", &no_lic).unwrap_err().iter().any(|p| p.code == "missing_licence"));

        let trav = PACK.replace("warden/intro_01.ogg", "../secret.ogg");
        assert!(VoicePack::parse("p.json", &trav).unwrap_err().iter().any(|p| p.code == "bad_audio_path"));

        let bad_gain = PACK.replace(r#""gain_db": -1.0"#, r#""gain_db": "banana""#);
        assert!(VoicePack::parse("p.json", &bad_gain).unwrap_err().iter().any(|p| p.code == "out_of_range" && p.at.ends_with(".gain_db")));

        let bad_trim = PACK.replace(r#""gain_db": -1.0"#, r#""trim_start_s": 5.0, "trim_end_s": 2.0"#);
        assert!(VoicePack::parse("p.json", &bad_trim).unwrap_err().iter().any(|p| p.code == "bad_trim_range"));

        let dup_line = PACK.replace(r#""story.intro.02":"#, r#""story.intro.01":"#);
        assert!(VoicePack::parse("p.json", &dup_line).unwrap_err().iter().any(|p| p.code == "duplicate_key"));
    }

    #[test]
    fn locale_parent_subtag_and_problem_cap() {
        let zh_pack = VoicePack::parse("p.json", &PACK.replace(r#""locale": "en""#, r#""locale": "zh-Hans""#)).unwrap();
        let all_files = BTreeSet::from(["warden/intro_01.ogg".to_owned(), "warden/intro_02.wav".to_owned()]);
        let lines = vec![("story.intro.01".to_owned(), false), ("story.intro.02".to_owned(), false)];
        let rep = evaluate_speech("zh-Hans-CN", &lines, &[(&zh_pack, &all_files)]);
        assert_eq!(rep.mode, SpeechMode::VoicePack);
        assert_eq!(evaluate_speech("zh-Hant-TW", &lines, &[(&zh_pack, &all_files)]).mode, SpeechMode::CaptionsOnly);
        assert_eq!(locale_chain("zh-Hans-CN"), vec!["zh-Hans-CN", "zh-Hans", "zh"]);

        let mut many_lines = BTreeMap::new();
        let mut story_lines = Vec::new();
        for i in 0..150 {
            let k = format!("story.k{i:03}");
            many_lines.insert(k.clone(), format!("l{i:03}.ogg"));
            story_lines.push((k, false));
        }
        let big_pack = VoicePack { id: "en_big".into(), locale: "en".into(), licence: "CC0".into(), source: None, lines: many_lines };
        let empty = BTreeSet::new();
        let capped = evaluate_speech("en", &story_lines, &[(&big_pack, &empty)]);
        assert_eq!(capped.problems.len(), MAX_REPORT_PROBLEMS);
        assert_eq!(capped.unvoiced_lines.len(), MAX_UNVOICED_LISTED);
        assert_eq!(capped.unvoiced_count, 150);
    }

    #[test]
    fn speech_modes_reflect_real_files_only() {
        let pack = VoicePack::parse("assets/voices/en_studio/pack.json", PACK).unwrap();
        let all_files = BTreeSet::from(["warden/intro_01.ogg".to_owned(), "warden/intro_02.wav".to_owned()]);
        let one_file = BTreeSet::from(["warden/intro_01.ogg".to_owned()]);

        let cap_lines = vec![("story.intro.01".to_owned(), false), ("story.intro.02".to_owned(), false)];
        let r_cap = evaluate_speech("en", &cap_lines, &[]);
        assert_eq!(r_cap.mode, SpeechMode::CaptionsOnly);
        assert_eq!(r_cap.unvoiced_count, 2);
        assert_eq!(r_cap.captions_only_count(), 2);

        let babble_lines = vec![("story.intro.01".to_owned(), true), ("story.intro.02".to_owned(), true)];
        let r_bab = evaluate_speech("en", &babble_lines, &[]);
        assert_eq!(r_bab.mode, SpeechMode::Babble);

        let r_full = evaluate_speech("en", &cap_lines, &[(&pack, &all_files)]);
        assert_eq!(r_full.mode, SpeechMode::VoicePack);
        assert_eq!(r_full.unvoiced_count, 0);

        let r_mix = evaluate_speech("en", &cap_lines, &[(&pack, &one_file)]);
        assert_eq!(r_mix.mode, SpeechMode::Mixed);
        assert_eq!(r_mix.voiced_count, 1);
        assert_eq!(r_mix.unvoiced_lines, vec!["story.intro.02"]);
        assert!(r_mix.problems.iter().any(|p| p.code == "missing_voice_file"));
    }
}
