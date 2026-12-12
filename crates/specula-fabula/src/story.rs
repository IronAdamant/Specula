//! Storyline tree (`specula.story.v1`, `assets/story/*.json`): beats, speakers, `{key, text}`
//! captions with speaking `manner`, `on_enter` effects, guarded choices, declared endings, and
//! deterministic static graph validation.

use crate::report::{
    check_unknown_keys, has_hidden_chars, join_path, opt_i32, opt_id, parse_i32, parse_json_bounded, require_format, valid_id, valid_key, Line, Problem, MAX_FILE_BYTES, MAX_ID_LEN, MAX_TEXT_BYTES,
};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const FORMAT: &str = "specula.story.v1";
pub const MAX_SPEAKERS: usize = 64;
pub const MAX_BEATS: usize = 512;
pub const MAX_LINES_PER_BEAT: usize = 16;
pub const MAX_CHOICES_PER_BEAT: usize = 8;
pub const MAX_EFFECTS: usize = 16;
pub const MAX_COND_NODES: usize = 32;
pub const MAX_COND_DEPTH: usize = 6;
pub const MAX_FLAGS: usize = 128;
pub const MAX_VARS: usize = 64;
pub const MAX_QUEST_HOOKS: usize = 32;
/// State and transition budgets for the bounded Story+Reputation+RPG behavioral reachability solver.
pub const MAX_SOLVER_STATES: usize = 4_096;
pub const MAX_SOLVER_EDGES: usize = 32_768;

/// Allowed speaking manners on speakers and caption lines.
pub const MANNERS: &[&str] = &["neutral", "whisper", "shout", "urgent", "warm", "cold", "sad", "happy", "angry", "mysterious"];
/// Allowed declared ending categories.
pub const ENDING_KINDS: &[&str] = &["victory", "defeat", "neutral", "secret"];

/// Modular downstream extension trait for evaluating story guards (`if`) against simulation or
/// abstract solver state without coupling `specula-fabula` to `World` or `specula-sdk`.
pub trait StoryLookup {
    fn flag(&self, name: &str) -> bool;
    fn var(&self, name: &str) -> Option<i32>;
    fn beat_visited(&self, beat: &str) -> bool;
    fn quest_state(&self, quest: &str) -> Option<&str>;
    fn item_count(&self, item: &str) -> u64;
    fn reputation(&self, target: &str) -> Option<i32>;
    fn reputation_tier(&self, target: &str) -> Option<&str>;
    fn rpg_level(&self) -> Option<i32>;
    fn rpg_stat(&self, stat: &str) -> Option<i32>;
    fn has_perk(&self, perk: &str) -> bool;
}

/// One declared story speaker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub name: Line,
    pub voice: Option<String>,
    pub default_manner: String,
}

/// One spoken caption line on a beat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptionLine {
    pub line: Line,
    pub speaker: Option<String>,
    /// Explicit per-line manner override (`None` inherits the speaker's `default_manner`).
    pub manner: Option<String>,
}

/// One player choice leaving a beat.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub line: Line,
    pub guard: Option<Json>,
    pub effects: Vec<Json>,
    pub next: Option<String>,
}

/// One beat in a story tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub speaker: Option<String>,
    pub title: Option<Line>,
    pub lines: Vec<CaptionLine>,
    pub on_enter: Vec<Json>,
    pub choices: Vec<Choice>,
    pub next: Option<String>,
    pub ending: bool,
    pub ending_kind: Option<String>,
}

/// Bounded integer story variable definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarDef {
    pub default: i32,
    pub min: i32,
    pub max: i32,
}

/// Parsed `specula.story.v1` storyline tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Story {
    pub id: String,
    pub title: Line,
    pub about: Option<String>,
    pub start: String,
    pub speakers: BTreeMap<String, Speaker>,
    pub beats: BTreeMap<String, Beat>,
    pub quest_hooks: BTreeMap<String, String>,
    pub vars: BTreeMap<String, VarDef>,
    pub flags: Vec<String>,
}

impl Story {
    /// Parses a `specula.story.v1` JSON document with strict schema and cap checks.
    pub fn parse(file: &str, text: &str) -> Result<Story, Vec<Problem>> {
        let doc = parse_json_bounded(file, text, MAX_FILE_BYTES).map_err(|p| vec![*p])?;
        let Some(root) = doc.as_object() else {
            return Err(vec![Problem::error(file, "not_an_object", "", "story file must be a JSON object")]);
        };
        let mut problems = check_unknown_keys(file, "", root, &["format", "id", "title", "about", "start", "quest_hooks", "flags", "vars", "speakers", "beats"]);
        if let Some(p) = require_format(file, &doc, FORMAT) {
            problems.push(p);
        }
        let id = opt_id(doc.get("id"), file, "id", "story \"id\"", &mut problems).unwrap_or_else(|| {
            if doc.get("id").is_none_or(Json::is_null) {
                problems.push(Problem::error(file, "bad_id", "id", "story \"id\" is required"));
            }
            String::new()
        });
        let title = Line::parse(doc.get("title"), file, "title").unwrap_or_else(|p| {
            problems.push(*p);
            Line { key: String::new(), text: String::new() }
        });
        let about = match doc.get("about").filter(|j| !j.is_null()) {
            None => None,
            Some(v) => match v.as_str().filter(|s| s.len() <= 256 && !has_hidden_chars(s)) {
                Some(s) => Some(s.to_owned()),
                None => {
                    problems.push(Problem::error(file, "bad_about", "about", "\"about\" must be a plain string of at most 256 bytes"));
                    None
                }
            },
        };
        let start = opt_id(doc.get("start"), file, "start", "opening beat \"start\"", &mut problems).unwrap_or_else(|| {
            if doc.get("start").is_none_or(Json::is_null) {
                problems.push(Problem::error(file, "bad_start", "start", "\"start\" must name the opening beat id"));
            }
            String::new()
        });
        let speakers = parse_speakers(file, doc.get("speakers"), &mut problems);
        let quest_hooks = parse_quest_hooks(file, doc.get("quest_hooks"), &mut problems);
        let flags = parse_flags(file, doc.get("flags"), &mut problems);
        let vars = parse_vars(file, doc.get("vars"), &mut problems);
        let beats = parse_beats(file, doc.get("beats"), &mut problems);
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Story { id, title, about, start, speakers, beats, quest_hooks, vars, flags })
    }

    /// Runs deterministic structural and static reachability checks on a parsed story.
    pub fn validate(&self, file: &str) -> Vec<Problem> {
        let mut problems = Vec::new();
        if !self.beats.contains_key(&self.start) {
            problems.push(Problem::error(file, "missing_start", "start", format!("start beat \"{}\" does not exist in \"beats\"", self.start)));
        }
        for (quest, target) in &self.quest_hooks {
            if !self.beats.contains_key(target) {
                problems.push(Problem::error(file, "unknown_beat", &format!("quest_hooks.{quest}"), format!("quest hook \"{quest}\" points to missing beat \"{target}\"")));
            }
        }
        for (beat_id, beat) in &self.beats {
            self.validate_beat(file, beat_id, beat, &mut problems);
        }
        let reachable = self.statically_reachable();
        for (beat_id, beat) in &self.beats {
            if !reachable.contains(beat_id.as_str()) {
                let (code, msg) = if beat.ending {
                    ("unreachable_ending", format!("ending \"{beat_id}\" can never be reached: no path from the start beat or any quest hook leads there"))
                } else {
                    ("unreachable_beat", format!("beat \"{beat_id}\" is unreachable from the start beat or any quest hook"))
                };
                problems.push(Problem::warning(file, code, &format!("beats.{beat_id}"), msg));
            }
        }
        problems
    }

    fn validate_beat(&self, file: &str, beat_id: &str, beat: &Beat, problems: &mut Vec<Problem>) {
        let at = format!("beats.{beat_id}");
        if let Some(sp) = &beat.speaker {
            if !self.speakers.contains_key(sp) {
                problems.push(Problem::error(file, "unknown_speaker", &join_path(&at, "speaker"), format!("beat \"{beat_id}\" names unknown speaker \"{sp}\"")));
            }
        }
        for (i, cap) in beat.lines.iter().enumerate() {
            match &cap.speaker {
                Some(sp) if !self.speakers.contains_key(sp) => {
                    problems.push(Problem::error(file, "unknown_speaker", &format!("{at}.lines[{i}].speaker"), format!("caption line \"{}\" names unknown speaker \"{sp}\"", cap.line.key)));
                }
                None if beat.speaker.is_none() => {
                    problems.push(Problem::error(file, "missing_speaker", &format!("{at}.lines[{i}]"), format!("caption line \"{}\" has no speaker and beat \"{beat_id}\" has no default speaker", cap.line.key)));
                }
                _ => {}
            }
        }
        if beat.ending {
            if !beat.choices.is_empty() {
                problems.push(Problem::error(file, "ending_has_choices", &join_path(&at, "choices"), format!("ending beat \"{beat_id}\" cannot have choices")));
            }
            if beat.next.is_some() {
                problems.push(Problem::error(file, "ending_has_next", &join_path(&at, "next"), format!("ending beat \"{beat_id}\" cannot have a \"next\" beat")));
            }
        } else {
            if beat.ending_kind.is_some() {
                problems.push(Problem::error(
                    file,
                    "ending_kind_without_ending",
                    &join_path(&at, "ending_kind"),
                    format!("beat \"{beat_id}\" sets \"ending_kind\" without \"ending\": true"),
                ));
            }
            if !beat.choices.is_empty() && beat.next.is_some() {
                problems.push(Problem::error(file, "both_choices_and_next", &at, format!("beat \"{beat_id}\" cannot define both \"choices\" and \"next\"")));
            }
            if beat.choices.is_empty() && beat.next.is_none() {
                problems.push(Problem::warning(
                    file,
                    "dead_end_beat",
                    &at,
                    format!("beat \"{beat_id}\" is not marked as an ending, has no choices, and has no \"next\" beat"),
                ));
            }
        }
        if let Some(next) = &beat.next {
            if !self.beats.contains_key(next) {
                problems.push(Problem::error(file, "unknown_beat", &join_path(&at, "next"), format!("beat \"{beat_id}\" leads to missing beat \"{next}\"")));
            }
        }
        let mut seen = BTreeSet::new();
        for (i, choice) in beat.choices.iter().enumerate() {
            if !seen.insert(choice.id.as_str()) {
                problems.push(Problem::error(file, "duplicate_choice", &format!("{at}.choices[{i}].id"), format!("choice id \"{}\" is used twice on beat \"{beat_id}\"", choice.id)));
            }
            if let Some(next) = &choice.next {
                if !self.beats.contains_key(next) {
                    problems.push(Problem::error(file, "unknown_beat", &format!("{at}.choices[{i}].next"), format!("choice \"{}\" on beat \"{beat_id}\" leads to missing beat \"{next}\"", choice.id)));
                }
            }
        }
    }

    /// Returns beat ids reachable in the static transition graph from `start` and `quest_hooks`.
    pub fn statically_reachable(&self) -> BTreeSet<&str> {
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        for root in std::iter::once(self.start.as_str()).chain(self.quest_hooks.values().map(String::as_str)) {
            if let Some((k, _)) = self.beats.get_key_value(root) {
                if visited.insert(k.as_str()) {
                    queue.push_back(k.as_str());
                }
            }
        }
        while let Some(id) = queue.pop_front() {
            let Some(beat) = self.beats.get(id) else { continue };
            let nexts = beat.next.as_deref().into_iter().chain(beat.choices.iter().filter_map(|c| c.next.as_deref()));
            for target in nexts {
                if let Some((k, _)) = self.beats.get_key_value(target) {
                    if visited.insert(k.as_str()) {
                        queue.push_back(k.as_str());
                    }
                }
            }
        }
        visited
    }

    /// Lists `(line_key, speaker_id)` for every spoken caption line in deterministic beat order.
    pub fn line_keys(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for beat in self.beats.values() {
            for cap in &beat.lines {
                let speaker = cap.speaker.as_deref().or(beat.speaker.as_deref()).unwrap_or("").to_owned();
                out.push((cap.line.key.clone(), speaker));
            }
        }
        out
    }

    /// Resolves the effective speaking manner for a caption line (`cap.manner` ->
    /// `speaker.default_manner` -> `"neutral"`).
    pub fn effective_manner<'a>(&'a self, beat: &'a Beat, cap: &'a CaptionLine) -> &'a str {
        if let Some(m) = cap.manner.as_deref() {
            return m;
        }
        let speaker_id = cap.speaker.as_deref().or(beat.speaker.as_deref());
        speaker_id.and_then(|id| self.speakers.get(id)).map_or("neutral", |sp| sp.default_manner.as_str())
    }

    /// Counts `(total_endings, statically_reachable_endings)`.
    pub fn ending_counts(&self) -> (usize, usize) {
        let reach = self.statically_reachable();
        let total = self.beats.values().filter(|b| b.ending).count();
        let ok = self.beats.iter().filter(|(id, b)| b.ending && reach.contains(id.as_str())).count();
        (total, ok)
    }
}

fn parse_opt_manner(v: Option<&Json>, file: &str, at: &str, problems: &mut Vec<Problem>) -> Option<String> {
    let val = v.filter(|j| !j.is_null())?;
    match val.as_str().filter(|m| MANNERS.contains(m)) {
        Some(m) => Some(m.to_owned()),
        None => {
            problems.push(Problem::error(file, "bad_manner", at, format!("manner must be one of: {}", MANNERS.join(", "))));
            None
        }
    }
}

fn parse_manner(v: Option<&Json>, file: &str, at: &str, default: &str, problems: &mut Vec<Problem>) -> String {
    parse_opt_manner(v, file, at, problems).unwrap_or_else(|| default.to_owned())
}

fn parse_speakers(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, Speaker> {
    let mut out = BTreeMap::new();
    let Some(pairs) = v.and_then(Json::as_object).filter(|p| !p.is_empty() && p.len() <= MAX_SPEAKERS) else {
        problems.push(Problem::error(file, "bad_speakers", "speakers", format!("a story must define 1..={MAX_SPEAKERS} speakers")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("speakers.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "speaker id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("speaker \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "speaker entry must be an object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["name", "voice", "default_manner"]));
        let Ok(name) = Line::parse(entry.get("name"), file, &join_path(&at, "name")).map_err(|p| problems.push(*p)) else { continue };
        let voice = opt_id(entry.get("voice"), file, &join_path(&at, "voice"), "voice profile name", problems);
        let default_manner = parse_manner(entry.get("default_manner"), file, &join_path(&at, "default_manner"), "neutral", problems);
        out.insert(id.clone(), Speaker { name, voice, default_manner });
    }
    out
}

fn parse_quest_hooks(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_QUEST_HOOKS) else {
        problems.push(Problem::error(file, "bad_quest_hooks", "quest_hooks", format!("\"quest_hooks\" must map up to {MAX_QUEST_HOOKS} quest ids to beat ids")));
        return out;
    };
    for (quest, target) in pairs {
        let at = format!("quest_hooks.{quest}");
        if !valid_id(quest, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "quest id must match [a-z][a-z0-9_]{0,63}"));
        } else if out.contains_key(quest) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("quest hook \"{quest}\" is defined twice")));
        } else if let Some(beat_id) = opt_id(Some(target), file, &at, "quest hook target", problems) {
            out.insert(quest.clone(), beat_id);
        }
    }
    out
}

fn parse_flags(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(items) = val.as_array().filter(|a| a.len() <= MAX_FLAGS) else {
        problems.push(Problem::error(file, "bad_flags", "flags", format!("\"flags\" must be an array of at most {MAX_FLAGS} flag names")));
        return out;
    };
    let mut seen = BTreeSet::new();
    for (i, item) in items.iter().enumerate() {
        let at = format!("flags[{i}]");
        match item.as_str().filter(|s| valid_id(s, MAX_ID_LEN)) {
            Some(flag) if seen.insert(flag) => out.push(flag.to_owned()),
            Some(flag) => problems.push(Problem::error(file, "duplicate_flag", &at, format!("flag \"{flag}\" is listed twice"))),
            None => problems.push(Problem::error(file, "bad_id", &at, "flag name must match [a-z][a-z0-9_]{0,63}")),
        }
    }
    out
}

fn parse_vars(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, VarDef> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_VARS) else {
        problems.push(Problem::error(file, "bad_vars", "vars", format!("\"vars\" must be an object of at most {MAX_VARS} variables")));
        return out;
    };
    for (name, spec) in pairs {
        let at = format!("vars.{name}");
        if !valid_id(name, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "variable name must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(name) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("variable \"{name}\" is defined twice")));
            continue;
        }
        let Some(obj) = spec.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "variable definition must be {default, min?, max?}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["default", "min", "max"]));
        let min = opt_i32(spec.get("min"), file, &join_path(&at, "min"), (-1_000_000, 1_000_000), -1_000_000, problems);
        let max = opt_i32(spec.get("max"), file, &join_path(&at, "max"), (-1_000_000, 1_000_000), 1_000_000, problems);
        if min > max {
            problems.push(Problem::error(file, "bad_range", &at, format!("variable \"{name}\" min ({min}) exceeds max ({max})")));
        } else if let Ok(default) = parse_i32(spec.get("default"), file, &join_path(&at, "default"), min, max).map_err(|p| problems.push(*p)) {
            out.insert(name.clone(), VarDef { default, min, max });
        }
    }
    out
}

fn parse_effects(file: &str, v: Option<&Json>, at: &str, problems: &mut Vec<Problem>) -> Vec<Json> {
    let Some(val) = v.filter(|j| !j.is_null()) else { return Vec::new() };
    let Some(items) = val.as_array().filter(|a| a.len() <= MAX_EFFECTS) else {
        problems.push(Problem::error(file, "bad_effects", at, format!("effects must be an array of at most {MAX_EFFECTS} entries")));
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            if item.as_object().is_some_and(|o| o.len() == 1) {
                Some(item.clone())
            } else {
                problems.push(Problem::error(file, "bad_effect", &format!("{at}[{i}]"), "each effect must be a single-key JSON object"));
                None
            }
        })
        .collect()
}

fn parse_beats(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, Beat> {
    let mut out = BTreeMap::new();
    let Some(pairs) = v.and_then(Json::as_object).filter(|p| !p.is_empty() && p.len() <= MAX_BEATS) else {
        problems.push(Problem::error(file, "bad_beats", "beats", format!("a story must define 1..={MAX_BEATS} beats")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("beats.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "beat id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("beat \"{id}\" is defined twice")));
            continue;
        }
        if let Some(beat) = parse_beat(file, &at, entry, problems) {
            out.insert(id.clone(), beat);
        }
    }
    out
}

fn parse_beat(file: &str, at: &str, entry: &Json, problems: &mut Vec<Problem>) -> Option<Beat> {
    let Some(obj) = entry.as_object() else {
        problems.push(Problem::error(file, "not_an_object", at, "beat entry must be a JSON object"));
        return None;
    };
    problems.extend(check_unknown_keys(file, at, obj, &["speaker", "title", "lines", "on_enter", "choices", "next", "ending", "ending_kind"]));
    let speaker = opt_id(entry.get("speaker"), file, &join_path(at, "speaker"), "beat speaker", problems);
    let title = entry.get("title").filter(|j| !j.is_null()).and_then(|j| Line::parse(Some(j), file, &join_path(at, "title")).map_err(|p| problems.push(*p)).ok());
    let lines = parse_caption_lines(file, entry.get("lines"), &join_path(at, "lines"), problems);
    let on_enter = parse_effects(file, entry.get("on_enter"), &join_path(at, "on_enter"), problems);
    let choices = parse_choices(file, entry.get("choices"), &join_path(at, "choices"), problems);
    let next = opt_id(entry.get("next"), file, &join_path(at, "next"), "beat \"next\"", problems);
    let ending = match entry.get("ending").filter(|j| !j.is_null()) {
        None => false,
        Some(j) => j.as_bool().unwrap_or_else(|| {
            problems.push(Problem::error(file, "bad_bool", &join_path(at, "ending"), "\"ending\" must be true or false"));
            false
        }),
    };
    let ending_kind = match entry.get("ending_kind").filter(|j| !j.is_null()) {
        None => None,
        Some(j) => match j.as_str().filter(|k| ENDING_KINDS.contains(k)) {
            Some(k) => Some(k.to_owned()),
            None => {
                problems.push(Problem::error(file, "bad_ending_kind", &join_path(at, "ending_kind"), format!("\"ending_kind\" must be one of: {}", ENDING_KINDS.join(", "))));
                None
            }
        },
    };
    Some(Beat { speaker, title, lines, on_enter, choices, next, ending, ending_kind })
}

fn parse_caption_lines(file: &str, v: Option<&Json>, at: &str, problems: &mut Vec<Problem>) -> Vec<CaptionLine> {
    let Some(val) = v.filter(|j| !j.is_null()) else { return Vec::new() };
    let Some(items) = val.as_array().filter(|a| a.len() <= MAX_LINES_PER_BEAT) else {
        problems.push(Problem::error(file, "bad_lines", at, format!("\"lines\" must be an array of at most {MAX_LINES_PER_BEAT} caption lines")));
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let item_at = format!("{at}[{i}]");
        let Some(obj) = item.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &item_at, "caption line must be {key, text, speaker?, manner?}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &item_at, obj, &["key", "text", "speaker", "manner"]));
        let Some(key) = item.get("key").and_then(Json::as_str).filter(|k| valid_key(k)) else {
            problems.push(Problem::error(file, "bad_key", &join_path(&item_at, "key"), "caption key must match [a-z][a-z0-9_.-]{0,95}"));
            continue;
        };
        let text_at = join_path(&item_at, "text");
        let Some(text) = item.get("text").and_then(Json::as_str).filter(|t| !t.is_empty() && t.len() <= MAX_TEXT_BYTES) else {
            problems.push(Problem::error(file, "bad_text", &text_at, format!("caption text must be 1..={MAX_TEXT_BYTES} UTF-8 bytes")));
            continue;
        };
        if has_hidden_chars(text) {
            problems.push(Problem::error(file, "hidden_chars", &text_at, "caption text contains hidden control or bidirectional override characters"));
            continue;
        }
        let speaker = opt_id(item.get("speaker"), file, &join_path(&item_at, "speaker"), "caption speaker", problems);
        let manner = parse_opt_manner(item.get("manner"), file, &join_path(&item_at, "manner"), problems);
        out.push(CaptionLine { line: Line { key: key.to_owned(), text: text.to_owned() }, speaker, manner });
    }
    out
}

fn parse_choices(file: &str, v: Option<&Json>, at: &str, problems: &mut Vec<Problem>) -> Vec<Choice> {
    let Some(val) = v.filter(|j| !j.is_null()) else { return Vec::new() };
    let Some(items) = val.as_array().filter(|a| a.len() <= MAX_CHOICES_PER_BEAT) else {
        problems.push(Problem::error(file, "bad_choices", at, format!("\"choices\" must be an array of at most {MAX_CHOICES_PER_BEAT} choices")));
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let item_at = format!("{at}[{i}]");
        let Some(obj) = item.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &item_at, "choice must be a JSON object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &item_at, obj, &["id", "line", "if", "do", "next"]));
        let Some(id) = opt_id(item.get("id"), file, &join_path(&item_at, "id"), "choice \"id\"", problems) else {
            if item.get("id").is_none_or(Json::is_null) {
                problems.push(Problem::error(file, "bad_id", &join_path(&item_at, "id"), "choice \"id\" is required"));
            }
            continue;
        };
        let Ok(line) = Line::parse(item.get("line"), file, &join_path(&item_at, "line")).map_err(|p| problems.push(*p)) else { continue };
        let guard = match item.get("if").filter(|j| !j.is_null()) {
            None => None,
            Some(j) if j.as_object().is_some_and(|o| o.len() == 1) => Some(j.clone()),
            Some(_) => {
                problems.push(Problem::error(file, "bad_guard", &join_path(&item_at, "if"), "guard \"if\" must be a single-key condition object"));
                None
            }
        };
        let effects = parse_effects(file, item.get("do"), &join_path(&item_at, "do"), problems);
        let next = opt_id(item.get("next"), file, &join_path(&item_at, "next"), "choice \"next\"", problems);
        out.push(Choice { id, line, guard, effects, next });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "format": "specula.story.v1",
      "id": "main",
      "title": { "key": "story.main.title", "text": "The Watch" },
      "start": "intro",
      "speakers": {
        "warden": { "name": { "key": "speaker.warden", "text": "Warden" }, "voice": "gruff", "default_manner": "urgent" }
      },
      "beats": {
        "intro": {
          "speaker": "warden",
          "lines": [{ "key": "story.main.intro.01", "text": "Light the fires.", "manner": "urgent" }],
          "choices": [
            { "id": "accept", "line": { "key": "story.main.accept", "text": "On it." }, "next": "done" }
          ]
        },
        "done": {
          "speaker": "warden",
          "lines": [{ "key": "story.main.done.01", "text": "The valley holds." }],
          "ending": true,
          "ending_kind": "victory"
        }
      }
    }"#;

    #[test]
    fn parses_and_validates_valid_story() {
        let story = Story::parse("assets/story/main.json", SAMPLE).unwrap();
        assert!(story.validate("assets/story/main.json").is_empty());
        assert_eq!(story.ending_counts(), (1, 1));
        assert_eq!(story.line_keys().len(), 2);
        // Line on `done` omits `manner` -> inherits `warden`'s default_manner ("urgent").
        let done = &story.beats["done"];
        assert_eq!(done.lines[0].manner, None);
        assert_eq!(story.effective_manner(done, &done.lines[0]), "urgent");
    }

    #[test]
    fn catches_dead_end_ending_kind_hidden_chars_and_duplicate_keys() {
        let dead_end = SAMPLE.replace(r#""ending": true,"#, r#""ending": null,"#);
        let story = Story::parse("s.json", &dead_end).unwrap();
        let ps = story.validate("s.json");
        assert!(ps.iter().any(|p| p.code == "ending_kind_without_ending"), "{ps:?}");
        assert!(ps.iter().any(|p| p.code == "dead_end_beat"), "{ps:?}");

        let hidden = SAMPLE.replace("Light the fires.", "Light\u{202E}fires.");
        assert!(Story::parse("s.json", &hidden).unwrap_err().iter().any(|p| p.code == "hidden_chars"));

        let dup_hook = SAMPLE.replace(r#""start": "intro","#, r#""start": "intro", "quest_hooks": {"q": "intro", "q": "done"},"#);
        assert!(Story::parse("s.json", &dup_hook).unwrap_err().iter().any(|p| p.code == "duplicate_key" && p.at == "quest_hooks.q"));

        let dup_var = SAMPLE.replace(r#""start": "intro","#, r#""start": "intro", "vars": {"v": {"default": 0}, "v": {"default": 1}},"#);
        assert!(Story::parse("s.json", &dup_var).unwrap_err().iter().any(|p| p.code == "duplicate_key" && p.at == "vars.v"));
    }

    #[test]
    fn catches_bad_format_and_unreachable_ending() {
        let bad_fmt = SAMPLE.replace("specula.story.v1", "specula.story.v0");
        assert!(Story::parse("s.json", &bad_fmt).unwrap_err().iter().any(|p| p.code == "bad_format"));

        let with_orphan = SAMPLE.replace(
            r#""ending_kind": "victory"
        }
      }"#,
            r#""ending_kind": "victory"
        },
        "secret": {
          "speaker": "warden",
          "lines": [{ "key": "story.main.secret", "text": "Hidden." }],
          "ending": true
        }
      }"#,
        );
        let story = Story::parse("s.json", &with_orphan).unwrap();
        let problems = story.validate("s.json");
        assert!(problems.iter().any(|p| p.code == "unreachable_ending" && p.at == "beats.secret"), "{problems:?}");
        assert_eq!(story.ending_counts(), (2, 1));
    }

    #[test]
    fn story_lookup_trait_is_object_safe() {
        struct MockLookup;
        impl StoryLookup for MockLookup {
            fn flag(&self, name: &str) -> bool { name == "warned_warden" }
            fn var(&self, name: &str) -> Option<i32> { (name == "trust").then_some(3) }
            fn beat_visited(&self, beat: &str) -> bool { beat == "intro" }
            fn quest_state(&self, quest: &str) -> Option<&str> { (quest == "watch_fires").then_some("active") }
            fn item_count(&self, item: &str) -> u64 { u64::from(item == "lantern") }
            fn reputation(&self, target: &str) -> Option<i32> { (target == "watch").then_some(25) }
            fn reputation_tier(&self, target: &str) -> Option<&str> { (target == "watch").then_some("neutral") }
            fn rpg_level(&self) -> Option<i32> { Some(2) }
            fn rpg_stat(&self, stat: &str) -> Option<i32> { (stat == "grit").then_some(7) }
            fn has_perk(&self, perk: &str) -> bool { perk == "iron_nerve" }
        }
        let lookup: &dyn StoryLookup = &MockLookup;
        assert!(lookup.flag("warned_warden") && lookup.var("trust") == Some(3) && lookup.beat_visited("intro"));
        assert_eq!((lookup.quest_state("watch_fires"), lookup.item_count("lantern")), (Some("active"), 1));
        assert_eq!((lookup.reputation("watch"), lookup.reputation_tier("watch")), (Some(25), Some("neutral")));
        assert_eq!((lookup.rpg_level(), lookup.rpg_stat("grit"), lookup.has_perk("iron_nerve")), (Some(2), Some(7), true));
    }
}
