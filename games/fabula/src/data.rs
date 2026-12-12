//! Schema parser and structural validator for `story.json` (`specula.story.v1`).
//!
//! Keeps exact schema, cap, hidden-character, and structural-reference parity with
//! `specula-fabula`'s story schema using only `specula-sdk`.

use crate::ast::{parse_cond, parse_effects, Cond, Effect, MAX_COND_NODES};
use specula_sdk::{SdkError, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT_STR: &str = "specula.story.v1";
pub const MAX_SPEAKERS: usize = 64;
pub const MAX_BEATS: usize = 512;
pub const MAX_LINES_PER_BEAT: usize = 16;
pub const MAX_CHOICES_PER_BEAT: usize = 8;
pub const MAX_FLAGS: usize = 128;
pub const MAX_VARS: usize = 64;
pub const MAX_QUEST_HOOKS: usize = 32;
pub const MAX_KEY_LEN: usize = 96;
pub const MAX_TEXT_BYTES: usize = 1024;

pub const MANNERS: &[&str] = &["neutral", "whisper", "shout", "urgent", "warm", "cold", "sad", "happy", "angry", "mysterious"];
pub const ENDING_KINDS: &[&str] = &["victory", "defeat", "neutral", "secret"];

pub(crate) fn bad(at: &str, what: &str) -> SdkError {
    SdkError::new("bad_data", format!("story.json: {at} {what}"))
}

pub(crate) fn valid_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_KEY_LEN
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'_' | b'.' | b'-'))
}

pub(crate) fn has_hidden_chars(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        matches!(u, 0x202A..=0x202E | 0x2066..=0x2069 | 0x2061..=0x2064 | 0xFEFF | 0x2028 | 0x2029 | 0xE0000..=0xE007F)
            || (u < 0x20 && !matches!(c, '\n' | '\r' | '\t'))
            || u == 0x7F
    })
}

fn check_keys(m: &BTreeMap<String, Value>, at: &str, allowed: &[&str]) -> Result<(), SdkError> {
    if let Some(k) = m.keys().find(|k| !allowed.contains(&k.as_str())) {
        let place = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
        return Err(bad(&place, &format!("is not a known key (expected: {})", allowed.join(", "))));
    }
    Ok(())
}

fn opt_id(v: Option<&Value>, at: &str) -> Result<Option<String>, SdkError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_str().filter(|s| specula_sdk::valid_name(s, 64)).map(|s| Some(s.to_owned())).ok_or_else(|| bad(at, "must match [a-z][a-z0-9_]{0,63}")),
    }
}

fn parse_i32(v: Option<&Value>, at: &str, min: i32, max: i32) -> Result<i32, SdkError> {
    let raw = v.and_then(Value::as_i64).ok_or_else(|| bad(at, &format!("must be an integer in {min}..={max}")))?;
    let val = i32::try_from(raw).map_err(|_| bad(at, &format!("must be in {min}..={max}")))?;
    if !(min..=max).contains(&val) {
        return Err(bad(at, &format!("must be in {min}..={max}")));
    }
    Ok(val)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub text: String,
}

impl Line {
    fn parse(v: Option<&Value>, at: &str) -> Result<Line, SdkError> {
        let m = v.and_then(Value::as_map).ok_or_else(|| bad(at, "must be {key, text}"))?;
        check_keys(m, at, &["key", "text"])?;
        let key = m.get("key").and_then(Value::as_str).filter(|k| valid_key(k)).ok_or_else(|| bad(&format!("{at}.key"), "must match [a-z][a-z0-9_.-]{0,95}"))?;
        let text = m
            .get("text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty() && t.len() <= MAX_TEXT_BYTES && !has_hidden_chars(t))
            .ok_or_else(|| bad(&format!("{at}.text"), &format!("must be 1..={MAX_TEXT_BYTES} plain UTF-8 bytes")))?;
        Ok(Line { key: key.to_owned(), text: text.to_owned() })
    }

    pub fn to_value(&self) -> Value {
        Value::map().with("key", self.key.as_str()).with("text", self.text.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub name: Line,
    pub voice: Option<String>,
    pub default_manner: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptionLine {
    pub line: Line,
    pub speaker: Option<String>,
    pub manner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub line: Line,
    pub guard: Option<Cond>,
    pub effects: Vec<Effect>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beat {
    pub speaker: Option<String>,
    pub title: Option<Line>,
    pub lines: Vec<CaptionLine>,
    pub on_enter: Vec<Effect>,
    pub choices: Vec<Choice>,
    pub next: Option<String>,
    pub ending: bool,
    pub ending_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarDef {
    pub default: i32,
    pub min: i32,
    pub max: i32,
}

/// Parsed and validated `specula.story.v1` data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub id: String,
    pub title: Line,
    pub about: Option<String>,
    pub start: String,
    pub quest_hooks: BTreeMap<String, String>,
    pub flags: Vec<String>,
    pub vars: BTreeMap<String, VarDef>,
    pub speakers: BTreeMap<String, Speaker>,
    pub beats: BTreeMap<String, Beat>,
}

impl Data {
    pub fn parse(text: &str) -> Result<Data, SdkError> {
        let v = Value::parse_json(text)?;
        let root = v.as_map().ok_or_else(|| bad("", "must be a JSON object"))?;
        check_keys(root, "", &["format", "id", "title", "about", "start", "quest_hooks", "flags", "vars", "speakers", "beats"])?;
        if root.get("format").and_then(Value::as_str) != Some(FORMAT_STR) {
            return Err(bad("format", &format!("must be \"{FORMAT_STR}\"")));
        }
        let id = opt_id(root.get("id"), "id")?.ok_or_else(|| bad("id", "is required"))?;
        let title = Line::parse(root.get("title"), "title")?;
        let about = match root.get("about") {
            None | Some(Value::Null) => None,
            Some(a) => Some(a.as_str().filter(|s| s.len() <= 256 && !has_hidden_chars(s)).ok_or_else(|| bad("about", "must be <= 256 plain bytes"))?.to_owned()),
        };
        let start = opt_id(root.get("start"), "start")?.ok_or_else(|| bad("start", "is required"))?;
        let quest_hooks = parse_quest_hooks(root.get("quest_hooks"))?;
        let flags = parse_flags(root.get("flags"))?;
        let vars = parse_vars(root.get("vars"))?;
        let speakers = parse_speakers(root.get("speakers"))?;
        let beats = parse_beats(root.get("beats"))?;
        let data = Data { id, title, about, start, quest_hooks, flags, vars, speakers, beats };
        data.validate()?;
        Ok(data)
    }

    fn validate(&self) -> Result<(), SdkError> {
        if !self.beats.contains_key(&self.start) {
            return Err(bad("start", &format!("names missing beat '{}'", self.start)));
        }
        for (quest, target) in &self.quest_hooks {
            if !self.beats.contains_key(target) {
                return Err(bad(&format!("quest_hooks.{quest}"), &format!("names missing beat '{target}'")));
            }
        }
        for (bid, beat) in &self.beats {
            let at = format!("beats.{bid}");
            if let Some(sp) = &beat.speaker {
                if !self.speakers.contains_key(sp) {
                    return Err(bad(&format!("{at}.speaker"), &format!("names unknown speaker '{sp}'")));
                }
            }
            for (i, cap) in beat.lines.iter().enumerate() {
                match &cap.speaker {
                    Some(sp) if !self.speakers.contains_key(sp) => return Err(bad(&format!("{at}.lines[{i}].speaker"), &format!("names unknown speaker '{sp}'"))),
                    None if beat.speaker.is_none() => return Err(bad(&format!("{at}.lines[{i}]"), "has no speaker and beat has no default speaker")),
                    _ => {}
                }
            }
            if beat.ending {
                if !beat.choices.is_empty() {
                    return Err(bad(&format!("{at}.choices"), "ending beat cannot have choices"));
                }
                if beat.next.is_some() {
                    return Err(bad(&format!("{at}.next"), "ending beat cannot have next"));
                }
            } else {
                if beat.ending_kind.is_some() {
                    return Err(bad(&format!("{at}.ending_kind"), "ending_kind requires ending: true"));
                }
                if !beat.choices.is_empty() && beat.next.is_some() {
                    return Err(bad(&at, "cannot have both choices and next"));
                }
            }
            if let Some(next) = &beat.next {
                if !self.beats.contains_key(next) {
                    return Err(bad(&format!("{at}.next"), &format!("names missing beat '{next}'")));
                }
            }
            for (i, eff) in beat.on_enter.iter().enumerate() {
                self.validate_effect(&format!("{at}.on_enter[{i}]"), eff)?;
            }
            let mut seen = BTreeSet::new();
            for (i, ch) in beat.choices.iter().enumerate() {
                let cat = format!("{at}.choices[{i}]");
                if !seen.insert(ch.id.as_str()) {
                    return Err(bad(&format!("{cat}.id"), &format!("choice id '{}' is used twice", ch.id)));
                }
                if let Some(next) = &ch.next {
                    if !self.beats.contains_key(next) {
                        return Err(bad(&format!("{cat}.next"), &format!("names missing beat '{next}'")));
                    }
                }
                if let Some(guard) = &ch.guard {
                    self.validate_cond(&format!("{cat}.if"), guard)?;
                }
                for (j, eff) in ch.effects.iter().enumerate() {
                    self.validate_effect(&format!("{cat}.do[{j}]"), eff)?;
                }
            }
        }
        Ok(())
    }

    fn validate_cond(&self, at: &str, c: &Cond) -> Result<(), SdkError> {
        match c {
            Cond::Var { name, .. } if !self.vars.contains_key(name) => Err(bad(at, &format!("names undeclared var '{name}'"))),
            Cond::BeatVisited(b) if !self.beats.contains_key(b) => Err(bad(at, &format!("names missing beat '{b}'"))),
            Cond::All(ps) | Cond::Any(ps) => {
                for p in ps {
                    self.validate_cond(at, p)?;
                }
                Ok(())
            }
            Cond::Not(inner) => self.validate_cond(at, inner),
            _ => Ok(()),
        }
    }

    fn validate_effect(&self, at: &str, eff: &Effect) -> Result<(), SdkError> {
        match eff {
            Effect::VarSet { name, .. } | Effect::VarAdd { name, .. } if !self.vars.contains_key(name) => Err(bad(at, &format!("modifies undeclared var '{name}'"))),
            _ => Ok(()),
        }
    }

    pub fn effective_speaker<'a>(&'a self, beat: &'a Beat, cap: &'a CaptionLine) -> Option<&'a str> {
        cap.speaker.as_deref().or(beat.speaker.as_deref())
    }

    pub fn effective_manner<'a>(&'a self, beat: &'a Beat, cap: &'a CaptionLine) -> &'a str {
        if let Some(m) = cap.manner.as_deref() {
            return m;
        }
        self.effective_speaker(beat, cap).and_then(|id| self.speakers.get(id)).map_or("neutral", |sp| sp.default_manner.as_str())
    }
}

fn parse_opt_manner(v: Option<&Value>, at: &str) -> Result<Option<String>, SdkError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_str().filter(|m| MANNERS.contains(m)).map(|m| Some(m.to_owned())).ok_or_else(|| bad(at, &format!("must be one of: {}", MANNERS.join(", ")))),
    }
}

fn parse_speakers(v: Option<&Value>) -> Result<BTreeMap<String, Speaker>, SdkError> {
    let map = v
        .and_then(Value::as_map)
        .filter(|m| !m.is_empty() && m.len() <= MAX_SPEAKERS)
        .ok_or_else(|| bad("speakers", &format!("must define 1..={MAX_SPEAKERS} speakers")))?;
    let mut out = BTreeMap::new();
    for (id, entry) in map {
        let at = format!("speakers.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, &["name", "voice", "default_manner"])?;
        let name = Line::parse(m.get("name"), &format!("{at}.name"))?;
        let voice = opt_id(m.get("voice"), &format!("{at}.voice"))?;
        let default_manner = parse_opt_manner(m.get("default_manner"), &format!("{at}.default_manner"))?.unwrap_or_else(|| "neutral".to_owned());
        out.insert(id.clone(), Speaker { name, voice, default_manner });
    }
    Ok(out)
}

fn parse_quest_hooks(v: Option<&Value>) -> Result<BTreeMap<String, String>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_QUEST_HOOKS).ok_or_else(|| bad("quest_hooks", &format!("at most {MAX_QUEST_HOOKS} quest hooks")))?;
    for (quest, target) in map {
        let at = format!("quest_hooks.{quest}");
        if !specula_sdk::valid_name(quest, 64) {
            return Err(bad(&at, "quest id must match [a-z][a-z0-9_]{0,63}"));
        }
        let beat = opt_id(Some(target), &at)?.ok_or_else(|| bad(&at, "target beat id is required"))?;
        out.insert(quest.clone(), beat);
    }
    Ok(out)
}

fn parse_flags(v: Option<&Value>) -> Result<Vec<String>, SdkError> {
    let mut out = Vec::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let list = val.as_list().filter(|l| l.len() <= MAX_FLAGS).ok_or_else(|| bad("flags", &format!("at most {MAX_FLAGS} flags")))?;
    let mut seen = BTreeSet::new();
    for (i, item) in list.iter().enumerate() {
        let f = item.as_str().filter(|s| specula_sdk::valid_name(s, 64)).ok_or_else(|| bad(&format!("flags[{i}]"), "must match [a-z][a-z0-9_]{0,63}"))?;
        if !seen.insert(f) {
            return Err(bad(&format!("flags[{i}]"), &format!("flag '{f}' is listed twice")));
        }
        out.push(f.to_owned());
    }
    Ok(out)
}

fn parse_vars(v: Option<&Value>) -> Result<BTreeMap<String, VarDef>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_VARS).ok_or_else(|| bad("vars", &format!("at most {MAX_VARS} vars")))?;
    for (name, spec) in map {
        let at = format!("vars.{name}");
        if !specula_sdk::valid_name(name, 64) {
            return Err(bad(&at, "var name must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = spec.as_map().ok_or_else(|| bad(&at, "must be {default, min?, max?}"))?;
        check_keys(m, &at, &["default", "min", "max"])?;
        let min = match m.get("min") {
            None | Some(Value::Null) => -1_000_000,
            Some(x) => parse_i32(Some(x), &format!("{at}.min"), -1_000_000, 1_000_000)?,
        };
        let max = match m.get("max") {
            None | Some(Value::Null) => 1_000_000,
            Some(x) => parse_i32(Some(x), &format!("{at}.max"), -1_000_000, 1_000_000)?,
        };
        if min > max {
            return Err(bad(&at, "min exceeds max"));
        }
        let default = parse_i32(m.get("default"), &format!("{at}.default"), min, max)?;
        out.insert(name.clone(), VarDef { default, min, max });
    }
    Ok(out)
}

fn parse_beats(v: Option<&Value>) -> Result<BTreeMap<String, Beat>, SdkError> {
    let map = v
        .and_then(Value::as_map)
        .filter(|m| !m.is_empty() && m.len() <= MAX_BEATS)
        .ok_or_else(|| bad("beats", &format!("must define 1..={MAX_BEATS} beats")))?;
    let mut out = BTreeMap::new();
    for (id, entry) in map {
        let at = format!("beats.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "beat id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, &["speaker", "title", "lines", "on_enter", "choices", "next", "ending", "ending_kind"])?;
        let speaker = opt_id(m.get("speaker"), &format!("{at}.speaker"))?;
        let title = match m.get("title") {
            None | Some(Value::Null) => None,
            Some(t) => Some(Line::parse(Some(t), &format!("{at}.title"))?),
        };
        let lines = parse_caption_lines(m.get("lines"), &format!("{at}.lines"))?;
        let on_enter = parse_effects(m.get("on_enter"), &format!("{at}.on_enter"))?;
        let choices = parse_choices(m.get("choices"), &format!("{at}.choices"))?;
        let next = opt_id(m.get("next"), &format!("{at}.next"))?;
        let ending = match m.get("ending") {
            None | Some(Value::Null) => false,
            Some(b) => b.as_bool().ok_or_else(|| bad(&format!("{at}.ending"), "must be true or false"))?,
        };
        let ending_kind = match m.get("ending_kind") {
            None | Some(Value::Null) => None,
            Some(k) => Some(k.as_str().filter(|s| ENDING_KINDS.contains(s)).ok_or_else(|| bad(&format!("{at}.ending_kind"), &format!("must be one of: {}", ENDING_KINDS.join(", "))))?.to_owned()),
        };
        out.insert(id.clone(), Beat { speaker, title, lines, on_enter, choices, next, ending, ending_kind });
    }
    Ok(out)
}

fn parse_caption_lines(v: Option<&Value>, at: &str) -> Result<Vec<CaptionLine>, SdkError> {
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(Vec::new()) };
    let list = val.as_list().filter(|l| l.len() <= MAX_LINES_PER_BEAT).ok_or_else(|| bad(at, &format!("at most {MAX_LINES_PER_BEAT} caption lines")))?;
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let iat = format!("{at}[{i}]");
        let m = item.as_map().ok_or_else(|| bad(&iat, "must be {key, text, speaker?, manner?}"))?;
        check_keys(m, &iat, &["key", "text", "speaker", "manner"])?;
        let key = m.get("key").and_then(Value::as_str).filter(|k| valid_key(k)).ok_or_else(|| bad(&format!("{iat}.key"), "must match [a-z][a-z0-9_.-]{0,95}"))?;
        let text = m
            .get("text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty() && t.len() <= MAX_TEXT_BYTES && !has_hidden_chars(t))
            .ok_or_else(|| bad(&format!("{iat}.text"), &format!("must be 1..={MAX_TEXT_BYTES} plain UTF-8 bytes")))?;
        let speaker = opt_id(m.get("speaker"), &format!("{iat}.speaker"))?;
        let manner = parse_opt_manner(m.get("manner"), &format!("{iat}.manner"))?;
        out.push(CaptionLine { line: Line { key: key.to_owned(), text: text.to_owned() }, speaker, manner });
    }
    Ok(out)
}

fn parse_choices(v: Option<&Value>, at: &str) -> Result<Vec<Choice>, SdkError> {
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(Vec::new()) };
    let list = val.as_list().filter(|l| l.len() <= MAX_CHOICES_PER_BEAT).ok_or_else(|| bad(at, &format!("at most {MAX_CHOICES_PER_BEAT} choices")))?;
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let iat = format!("{at}[{i}]");
        let m = item.as_map().ok_or_else(|| bad(&iat, "must be a JSON object"))?;
        check_keys(m, &iat, &["id", "line", "if", "do", "next"])?;
        let id = opt_id(m.get("id"), &format!("{iat}.id"))?.ok_or_else(|| bad(&format!("{iat}.id"), "is required"))?;
        let line = Line::parse(m.get("line"), &format!("{iat}.line"))?;
        let guard = match m.get("if") {
            None | Some(Value::Null) => None,
            Some(g) => {
                let mut budget = MAX_COND_NODES;
                Some(parse_cond(g, &format!("{iat}.if"), 0, &mut budget)?)
            }
        };
        let effects = parse_effects(m.get("do"), &format!("{iat}.do"))?;
        let next = opt_id(m.get("next"), &format!("{iat}.next"))?;
        out.push(Choice { id, line, guard, effects, next });
    }
    Ok(out)
}
