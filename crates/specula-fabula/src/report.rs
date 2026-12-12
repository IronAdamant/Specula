//! Plain-English diagnostics, structured problems, shared parsing helpers, and cross-system
//! project verification (`validate_project`) for `specula-fabula`.

pub use crate::story::StoryLookup;

use crate::reputation::Reputation;
use crate::rpg::Rpg;
use crate::story::{solve_reachability, Story};
use crate::voice::{VoicePack, MAX_VOICE_PACKS};
use specula_core::Json;
use std::collections::BTreeSet;
use std::fmt;

/// Default maximum byte size for story, reputation, and RPG data files (`256 KiB`, matching
/// `specula-sdk`'s `Value::parse_json` cap).
pub const MAX_FILE_BYTES: usize = 256 * 1024;
/// Maximum byte length of player-facing fallback text in a `{key, text}` line.
pub const MAX_TEXT_BYTES: usize = 1024;
/// Maximum byte length of an identifier (`[a-z][a-z0-9_]{0,63}`).
pub const MAX_ID_LEN: usize = 64;
/// Maximum byte length of a string-table key (`[a-z][a-z0-9_.-]{0,95}`).
pub const MAX_KEY_LEN: usize = 96;
/// Maximum number of story files in one project (`docs/design/GAME_SYSTEMS.md` §2.2).
pub const MAX_STORY_FILES: usize = 32;
/// Maximum number of problems returned in a single [`ProjectReport`] (`docs/design/GAME_SYSTEMS.md` §9.2).
pub const MAX_REPORT_PROBLEMS: usize = 100;

/// How severe a validation or analysis finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// One structured diagnostic, readable both by agents (via `code`/`at`) and non-technical
/// developers (via plain-English `message` and optional `hint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub severity: Severity,
    pub code: String,
    pub at: String,
    pub message: String,
    pub hint: Option<String>,
    pub offset: Option<usize>,
}

impl Problem {
    pub fn error(file: &str, code: &str, at: &str, message: impl Into<String>) -> Problem {
        Problem {
            file: file.to_owned(),
            severity: Severity::Error,
            code: code.to_owned(),
            at: at.to_owned(),
            message: message.into(),
            hint: None,
            offset: None,
        }
    }

    pub fn warning(file: &str, code: &str, at: &str, message: impl Into<String>) -> Problem {
        Problem {
            file: file.to_owned(),
            severity: Severity::Warning,
            code: code.to_owned(),
            at: at.to_owned(),
            message: message.into(),
            hint: None,
            offset: None,
        }
    }

    pub fn info(file: &str, code: &str, at: &str, message: impl Into<String>) -> Problem {
        Problem {
            file: file.to_owned(),
            severity: Severity::Info,
            code: code.to_owned(),
            at: at.to_owned(),
            message: message.into(),
            hint: None,
            offset: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Problem {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_offset(mut self, offset: usize) -> Problem {
        self.offset = Some(offset);
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("file", Json::from(self.file.as_str())),
            ("severity", Json::from(self.severity.as_str())),
            ("code", Json::from(self.code.as_str())),
        ];
        if !self.at.is_empty() {
            fields.push(("at", Json::from(self.at.as_str())));
        }
        fields.push(("message", Json::from(self.message.as_str())));
        if let Some(hint) = &self.hint {
            fields.push(("hint", Json::from(hint.as_str())));
        }
        if let Some(offset) = self.offset {
            fields.push(("offset", Json::from(offset)));
        }
        Json::obj(fields)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.at.is_empty() {
            write!(f, "{}: {} ({})", self.file, self.message, self.code)
        } else {
            write!(f, "{} [{}]: {} ({})", self.file, self.at, self.message, self.code)
        }
    }
}

impl std::error::Error for Problem {}

/// Optional sets of known IDs from sibling game modules/assets for cross-system validation.
/// When a field is `None`, references of that kind are skipped; when `Some(set)`, every
/// reference must appear in `set`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalRefs {
    pub quests: Option<BTreeSet<String>>,
    pub dialogues: Option<BTreeSet<String>>,
    pub timelines: Option<BTreeSet<String>>,
    pub items: Option<BTreeSet<String>>,
    pub abilities: Option<BTreeSet<String>>,
}

/// One voice-pack manifest and optional set of verified relative audio files on disk.
#[derive(Clone, Debug)]
pub struct ProjectVoiceInput<'a> {
    pub file: &'a str,
    pub text: &'a str,
    pub present_files: Option<&'a BTreeSet<String>>,
}

/// Full set of optional game-system files and external catalogs checked by [`validate_project`].
#[derive(Clone, Debug, Default)]
pub struct ProjectInput<'a> {
    pub stories: &'a [(&'a str, &'a str)],
    pub reputation: Option<(&'a str, &'a str)>,
    pub rpg: Option<(&'a str, &'a str)>,
    pub voice_packs: &'a [ProjectVoiceInput<'a>],
    pub external_refs: ExternalRefs,
}

/// Combined verification report across a project's story, reputation, RPG, and voice-pack files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectReport {
    pub ok: bool,
    pub summary: String,
    pub stories_checked: usize,
    pub endings_total: usize,
    pub endings_reachable: usize,
    pub solver_states_explored: usize,
    pub solver_truncated: bool,
    pub problems: Vec<Problem>,
}

impl ProjectReport {
    pub fn from_problems(stories_checked: usize, endings_total: usize, endings_reachable: usize, problems: Vec<Problem>) -> ProjectReport {
        ProjectReport::from_analysis(stories_checked, endings_total, endings_reachable, 0, false, problems)
    }

    pub fn from_analysis(
        stories_checked: usize,
        endings_total: usize,
        endings_reachable: usize,
        solver_states_explored: usize,
        solver_truncated: bool,
        mut problems: Vec<Problem>,
    ) -> ProjectReport {
        let errors = problems.iter().filter(|p| p.is_error()).count();
        let warnings = problems.iter().filter(|p| p.severity == Severity::Warning).count();
        let ok = errors == 0;

        // Keep errors ahead of warnings/info before applying the response ceiling so no error is
        // ever hidden behind a flood of warnings.
        problems.sort_by_key(|p| p.severity);
        problems.truncate(MAX_REPORT_PROBLEMS);

        let solver_note = if solver_truncated {
            format!("; behavioral solver stopped at {solver_states_explored} state(s) (budget reached)")
        } else if solver_states_explored > 0 {
            format!("; behavioral solver explored {solver_states_explored} state(s)")
        } else {
            String::new()
        };

        let summary = if ok && warnings == 0 {
            format!("All checks passed ({stories_checked} story file(s), {endings_reachable}/{endings_total} ending(s) reachable{solver_note}).")
        } else if ok {
            format!("Passed with {warnings} warning(s) ({stories_checked} story file(s), {endings_reachable}/{endings_total} ending(s) reachable{solver_note}).")
        } else {
            format!("Found {errors} error(s) and {warnings} warning(s) across {stories_checked} story file(s) ({endings_reachable}/{endings_total} ending(s) reachable{solver_note}).")
        };

        ProjectReport {
            ok,
            summary,
            stories_checked,
            endings_total,
            endings_reachable,
            solver_states_explored,
            solver_truncated,
            problems,
        }
    }

    pub fn error_count(&self) -> usize {
        self.problems.iter().filter(|p| p.is_error()).count()
    }

    pub fn warning_count(&self) -> usize {
        self.problems.iter().filter(|p| p.severity == Severity::Warning).count()
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("ok", Json::Bool(self.ok)),
            ("summary", Json::from(self.summary.as_str())),
            ("stories_checked", Json::from(self.stories_checked)),
            ("endings_total", Json::from(self.endings_total)),
            ("endings_reachable", Json::from(self.endings_reachable)),
            ("solver_states_explored", Json::from(self.solver_states_explored)),
            ("solver_truncated", Json::Bool(self.solver_truncated)),
            ("problems", Json::arr(self.problems.iter().map(Problem::to_json))),
        ])
    }
}

/// Validates all optional game-system files together (Story + Reputation + RPG + VoicePacks +
/// optional external quest/dialogue/timeline/item/ability catalogs), runs strict cross-system
/// checks, and executes the bounded 4,096-state behavioral reachability solver per story.
pub fn validate_project(input: &ProjectInput<'_>) -> ProjectReport {
    let mut problems = Vec::new();

    let rep = if let Some((file, text)) = input.reputation {
        match Reputation::parse(file, text) {
            Err(ps) => {
                problems.extend(ps);
                None
            }
            Ok(doc) => {
                problems.extend(doc.validate(file));
                Some(doc)
            }
        }
    } else {
        None
    };

    let rpg = if let Some((file, text)) = input.rpg {
        match Rpg::parse(file, text) {
            Err(ps) => {
                problems.extend(ps);
                None
            }
            Ok(doc) => {
                problems.extend(doc.validate(file));
                validate_rpg_external_refs(file, &doc, &input.external_refs, &mut problems);
                Some(doc)
            }
        }
    } else {
        None
    };

    if input.voice_packs.len() > MAX_VOICE_PACKS {
        problems.push(Problem::error(
            "assets/voices",
            "too_many_voice_packs",
            "",
            format!("project has {} voice packs; at most {MAX_VOICE_PACKS} are allowed", input.voice_packs.len()),
        ));
    }
    let mut seen_pack_ids = BTreeSet::new();
    for vp in input.voice_packs.iter().take(MAX_VOICE_PACKS) {
        match VoicePack::parse(vp.file, vp.text) {
            Err(ps) => problems.extend(ps),
            Ok(pack) => {
                if !seen_pack_ids.insert(pack.id.clone()) {
                    problems.push(Problem::error(
                        vp.file,
                        "duplicate_voice_pack",
                        "id",
                        format!("voice pack id \"{}\" is declared by more than one pack", pack.id),
                    ));
                }
                problems.extend(pack.validate(vp.file, vp.present_files));
            }
        }
    }

    if input.stories.len() > MAX_STORY_FILES {
        problems.push(Problem::error(
            "assets/story",
            "too_many_stories",
            "",
            format!("project has {} story files; at most {MAX_STORY_FILES} are allowed", input.stories.len()),
        ));
    }

    let mut endings_total = 0usize;
    let mut endings_reachable = 0usize;
    let mut solver_states_explored = 0usize;
    let mut solver_truncated = false;
    let mut seen_story_ids = BTreeSet::new();

    for &(file, text) in input.stories.iter().take(MAX_STORY_FILES) {
        match Story::parse(file, text) {
            Err(ps) => problems.extend(ps),
            Ok(story) => {
                if !seen_story_ids.insert(story.id.clone()) {
                    problems.push(Problem::error(
                        file,
                        "duplicate_story_id",
                        "id",
                        format!("story id \"{}\" is used by more than one story file", story.id),
                    ));
                }
                problems.extend(story.validate_strict(file, rep.as_ref(), rpg.as_ref(), Some(&input.external_refs)));
                let reach = solve_reachability(&story, file, rep.as_ref(), rpg.as_ref());
                solver_states_explored = solver_states_explored.saturating_add(reach.states_explored);
                solver_truncated |= reach.truncated;
                let (total, static_reach_endings) = story.ending_counts();
                endings_total += total;
                if reach.truncated {
                    endings_reachable += static_reach_endings;
                } else {
                    endings_reachable += reach.reachable_endings.len();
                }
                problems.extend(reach.problems);
            }
        }
    }

    ProjectReport::from_analysis(
        input.stories.len().min(MAX_STORY_FILES),
        endings_total,
        endings_reachable,
        solver_states_explored,
        solver_truncated,
        problems,
    )
}

fn validate_rpg_external_refs(file: &str, rpg: &Rpg, ext: &ExternalRefs, problems: &mut Vec<Problem>) {
    if let Some(known_abilities) = &ext.abilities {
        for (perk_id, perk) in &rpg.perks {
            if let Some(ab) = &perk.unlocks_ability {
                if !known_abilities.contains(ab) {
                    problems.push(Problem::error(
                        file,
                        "unknown_ability",
                        &format!("perks.{perk_id}.unlocks_ability"),
                        format!("perk \"{perk_id}\" unlocks unknown ability \"{ab}\""),
                    ));
                }
            }
        }
    }
    if let Some(known_items) = &ext.items {
        for item_id in rpg.equipment_bonuses.keys() {
            if !known_items.contains(item_id) {
                problems.push(Problem::error(
                    file,
                    "unknown_item",
                    &format!("equipment_bonuses.{item_id}"),
                    format!("equipment bonus references unknown item \"{item_id}\""),
                ));
            }
        }
    }
}

/// A localisable player-facing line: string-table `key` plus English fallback `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub text: String,
}

impl Line {
    pub fn parse(v: Option<&Json>, file: &str, at: &str) -> Result<Line, Box<Problem>> {
        let Some(obj) = v.and_then(Json::as_object) else {
            return Err(Box::new(Problem::error(file, "bad_line", at, "expected a line object with \"key\" and \"text\"")));
        };
        let extra = check_unknown_keys(file, at, obj, &["key", "text"]);
        if let Some(first) = extra.into_iter().next() {
            return Err(Box::new(first));
        }
        let v = v.expect("object verified above");
        let key_at = join_path(at, "key");
        let key = v
            .get("key")
            .and_then(Json::as_str)
            .filter(|k| valid_key(k))
            .ok_or_else(|| Box::new(Problem::error(file, "bad_key", &key_at, "line key must be 1..=96 of lowercase letters, digits, '_', '-', '.' starting with a letter")))?;
        let text_at = join_path(at, "text");
        let text = v
            .get("text")
            .and_then(Json::as_str)
            .filter(|t| !t.is_empty() && t.len() <= MAX_TEXT_BYTES)
            .ok_or_else(|| Box::new(Problem::error(file, "bad_text", &text_at, format!("line text must be 1..={MAX_TEXT_BYTES} UTF-8 bytes"))))?;
        if has_hidden_chars(text) {
            return Err(Box::new(Problem::error(file, "hidden_chars", &text_at, "line text contains hidden control or bidirectional override characters")));
        }
        Ok(Line { key: key.to_owned(), text: text.to_owned() })
    }

    pub fn to_json(&self) -> Json {
        Json::obj([("key", Json::from(self.key.as_str())), ("text", Json::from(self.text.as_str()))])
    }
}

/// Validates an identifier (`[a-z][a-z0-9_]{0,max-1}`).
pub fn valid_id(s: &str, max: usize) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= max && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// Validates a string-table key (`[a-z][a-z0-9_.-]{0,95}`).
pub fn valid_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= MAX_KEY_LEN && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'_' | b'.' | b'-'))
}

/// Rejects invisible directional overrides, Unicode tag characters, BOM, line/paragraph
/// separators, and unexpected ASCII control characters.
pub fn has_hidden_chars(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        matches!(
            u,
            0x202A..=0x202E | 0x2066..=0x2069 | 0x2061..=0x2064 | 0xFEFF | 0x2028 | 0x2029 | 0xE0000..=0xE007F
        ) || (u < 0x20 && !matches!(c, '\n' | '\r' | '\t'))
            || u == 0x7F
    })
}

pub(crate) fn join_path(base: &str, key: &str) -> String {
    if base.is_empty() { key.to_owned() } else { format!("{base}.{key}") }
}

/// Panick-free inclusive clamp when `a` and `b` come from `pub` fields that might be inverted.
pub(crate) fn clamp_i32(v: i32, a: i32, b: i32) -> i32 {
    v.clamp(a.min(b), a.max(b))
}

/// Panick-free inclusive `i64` clamp when `a` and `b` come from `pub` fields that might be inverted.
pub(crate) fn clamp_i64(v: i64, a: i64, b: i64) -> i64 {
    v.clamp(a.min(b), a.max(b))
}

pub(crate) fn parse_json_bounded(file: &str, text: &str, max_bytes: usize) -> Result<Json, Box<Problem>> {
    if text.len() > max_bytes {
        return Err(Box::new(Problem::error(file, "too_large", "", format!("file is {} bytes; at most {max_bytes} bytes allowed", text.len()))));
    }
    Json::parse(text).map_err(|e| Box::new(Problem::error(file, "json", "", e.message).with_offset(e.offset)))
}

pub(crate) fn check_unknown_keys(file: &str, at: &str, obj: &[(String, Json)], known: &[&str]) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (k, _) in obj {
        if !known.contains(&k.as_str()) {
            out.push(Problem::error(
                file,
                "unknown_key",
                &join_path(at, k),
                format!("unknown key \"{k}\"; expected one of: {}", known.join(", ")),
            ));
        } else if !seen.insert(k.as_str()) {
            out.push(Problem::error(file, "duplicate_key", &join_path(at, k), format!("key \"{k}\" appears more than once")));
        }
    }
    out
}

pub(crate) fn require_format(file: &str, doc: &Json, expected: &str) -> Option<Problem> {
    match doc.get("format").and_then(Json::as_str) {
        Some(got) if got == expected => None,
        Some(got) => Some(Problem::error(file, "bad_format", "format", format!("expected format \"{expected}\", found \"{got}\""))),
        None => Some(Problem::error(file, "missing_format", "format", format!("missing required \"format\": \"{expected}\""))),
    }
}

pub(crate) fn parse_i32(v: Option<&Json>, file: &str, at: &str, min: i32, max: i32) -> Result<i32, Box<Problem>> {
    let raw = v.and_then(Json::as_i64).ok_or_else(|| Box::new(Problem::error(file, "bad_number", at, format!("expected an integer in {min}..={max}"))))?;
    let val = i32::try_from(raw).map_err(|_| Box::new(Problem::error(file, "out_of_range", at, format!("integer {raw} is outside {min}..={max}"))))?;
    if !(min..=max).contains(&val) {
        return Err(Box::new(Problem::error(file, "out_of_range", at, format!("integer {val} must be in {min}..={max}"))));
    }
    Ok(val)
}

pub(crate) fn opt_id(v: Option<&Json>, file: &str, at: &str, what: &str, problems: &mut Vec<Problem>) -> Option<String> {
    let val = v.filter(|j| !j.is_null())?;
    match val.as_str().filter(|s| valid_id(s, MAX_ID_LEN)) {
        Some(s) => Some(s.to_owned()),
        None => {
            problems.push(Problem::error(file, "bad_id", at, format!("{what} must match [a-z][a-z0-9_]{{0,63}}")));
            None
        }
    }
}

pub(crate) fn opt_i32(v: Option<&Json>, file: &str, at: &str, range: (i32, i32), default: i32, problems: &mut Vec<Problem>) -> i32 {
    match v.filter(|j| !j.is_null()) {
        None => default,
        Some(j) => parse_i32(Some(j), file, at, range.0, range.1).unwrap_or_else(|p| {
            problems.push(*p);
            default
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_keys_and_hidden_chars() {
        assert!(valid_id("main_story_1", MAX_ID_LEN));
        assert!(!valid_id("Main", MAX_ID_LEN));
        assert!(!valid_id("1story", MAX_ID_LEN));
        assert!(valid_key("story.main.arrival-01"));
        assert!(!valid_key(".leading"));
        assert!(!valid_key("Upper.Key"));
        assert!(!has_hidden_chars("Hello, traveler!\nNext line."));
        assert!(has_hidden_chars("sneaky\u{202E}override"));
        assert!(has_hidden_chars("bom\u{FEFF}here"));
    }

    #[test]
    fn line_parse_and_report_summary() {
        let ok = Json::parse(r#"{"key": "story.a.1", "text": "Hello."}"#).unwrap();
        let line = Line::parse(Some(&ok), "story.json", "title").unwrap();
        assert_eq!(line.key, "story.a.1");
        assert_eq!(line.to_json().get("text").and_then(Json::as_str), Some("Hello."));

        let bad = Json::parse(r#"{"key": "story.a.1", "text": "hi", "extra": 1}"#).unwrap();
        assert_eq!(Line::parse(Some(&bad), "story.json", "title").unwrap_err().code, "unknown_key");

        let report = ProjectReport::from_problems(1, 2, 2, Vec::new());
        assert!(report.ok);
        assert_eq!(report.error_count(), 0);
        assert!(report.summary.contains("All checks passed"));
        assert_eq!(report.to_json().get("ok").and_then(Json::as_bool), Some(true));
    }
}
