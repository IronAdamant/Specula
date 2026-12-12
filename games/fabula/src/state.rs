//! Deterministic runtime story progress (`props.story` single source of truth).

use crate::ast::Effect;
use crate::data::{Data, MAX_BEATS, MAX_CHOICES_PER_BEAT, MAX_FLAGS, MAX_VARS};
use specula_sdk::{SdkError, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: i64 = 1;

/// An actor's story progress persisted in `props.story`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryState {
    pub story: String,
    pub beat: String,
    pub line_index: usize,
    pub visited: BTreeSet<String>,
    pub flags: BTreeSet<String>,
    pub vars: BTreeMap<String, i32>,
    pub choices: Vec<String>,
    pub ended: bool,
    pub ending: Option<String>,
    pub ending_kind: Option<String>,
}

impl StoryState {
    pub fn fresh(data: &Data) -> StoryState {
        let vars = data.vars.iter().map(|(k, d)| (k.clone(), d.default.clamp(d.min, d.max))).collect();
        StoryState {
            story: data.id.clone(),
            beat: String::new(),
            line_index: 0,
            visited: BTreeSet::new(),
            flags: BTreeSet::new(),
            vars,
            choices: Vec::new(),
            ended: false,
            ending: None,
            ending_kind: None,
        }
    }

    pub fn from_value(v: &Value, data: &Data) -> Result<Option<StoryState>, SdkError> {
        if v.is_null() {
            return Ok(None);
        }
        let bad = |w: &str| SdkError::new("bad_story", format!("props.story: {w}"));
        if v.get("format").and_then(Value::as_i64) != Some(FORMAT) {
            return Err(bad(&format!("format must be {FORMAT}")));
        }
        let story = v.get("story").and_then(Value::as_str).unwrap_or(&data.id).to_owned();
        let beat = v.get("beat").and_then(Value::as_str).unwrap_or_default().to_owned();
        let line_index = v.get("line_index").and_then(Value::as_u64).unwrap_or(0) as usize;

        let mut visited = BTreeSet::new();
        if let Some(list) = v.get("visited").and_then(Value::as_list) {
            if list.len() > MAX_BEATS {
                return Err(bad("too many visited beats"));
            }
            for item in list {
                if let Some(s) = item.as_str() {
                    visited.insert(s.to_owned());
                }
            }
        }
        let mut flags = BTreeSet::new();
        if let Some(list) = v.get("flags").and_then(Value::as_list) {
            if list.len() > MAX_FLAGS {
                return Err(bad("too many flags"));
            }
            for item in list {
                if let Some(s) = item.as_str() {
                    flags.insert(s.to_owned());
                }
            }
        }
        let mut vars: BTreeMap<String, i32> = data.vars.iter().map(|(k, d)| (k.clone(), d.default.clamp(d.min, d.max))).collect();
        if let Some(m) = v.get("vars").and_then(Value::as_map) {
            if m.len() > MAX_VARS {
                return Err(bad("too many vars"));
            }
            for (k, val) in m {
                let n = val.as_i64().and_then(|x| i32::try_from(x).ok()).ok_or_else(|| bad(&format!("var '{k}' must be an integer")))?;
                let clamped = data.vars.get(k).map_or(n, |d| n.clamp(d.min, d.max));
                vars.insert(k.clone(), clamped);
            }
        }
        let mut choices = Vec::new();
        if let Some(list) = v.get("choices").and_then(Value::as_list) {
            if list.len() > MAX_CHOICES_PER_BEAT {
                return Err(bad("too many choices"));
            }
            for item in list {
                if let Some(s) = item.as_str() {
                    choices.push(s.to_owned());
                }
            }
        }
        let ended = v.get("ended").and_then(Value::as_bool).unwrap_or(false);
        let ending = v.get("ending").or_else(|| v.get("ending_beat")).and_then(Value::as_str).map(str::to_owned);
        let ending_kind = v.get("ending_kind").and_then(Value::as_str).map(str::to_owned);

        Ok(Some(StoryState {
            story,
            beat,
            line_index,
            visited,
            flags,
            vars,
            choices,
            ended,
            ending,
            ending_kind,
        }))
    }

    /// Serializes to `props.story` (`format: 1`, `story`, `beat`, `line_index`, `visited`,
    /// `flags`, `vars`, `choices`, `ended`, `ending`, `ending_kind`).
    pub fn to_value(&self) -> Value {
        let visited: Vec<Value> = self.visited.iter().map(|s| Value::from(s.as_str())).collect();
        let flags: Vec<Value> = self.flags.iter().map(|s| Value::from(s.as_str())).collect();
        let mut vars = Value::map();
        for (k, &v) in &self.vars {
            vars.insert(k, v);
        }
        let choices: Vec<Value> = self.choices.iter().map(|s| Value::from(s.as_str())).collect();
        Value::map()
            .with("format", FORMAT)
            .with("story", self.story.as_str())
            .with("beat", self.beat.as_str())
            .with("line_index", self.line_index)
            .with("visited", visited)
            .with("flags", flags)
            .with("vars", vars)
            .with("choices", choices)
            .with("ended", self.ended)
            .with("ending", self.ending.as_deref())
            .with("ending_kind", self.ending_kind.as_deref())
    }

    pub fn apply_story_effect(&mut self, data: &Data, eff: &Effect) -> Result<(), SdkError> {
        match eff {
            Effect::FlagSet(f) => {
                if self.flags.len() >= MAX_FLAGS && !self.flags.contains(f) {
                    return Err(SdkError::new("limit", format!("an actor holds at most {MAX_FLAGS} story flags")));
                }
                self.flags.insert(f.clone());
            }
            Effect::FlagClear(f) => {
                self.flags.remove(f);
            }
            Effect::VarSet { name, value } => {
                let clamped = data.vars.get(name).map_or(*value, |d| (*value).clamp(d.min, d.max));
                self.vars.insert(name.clone(), clamped);
            }
            Effect::VarAdd { name, delta } => {
                let def = data.vars.get(name);
                let cur = self.vars.get(name).copied().unwrap_or_else(|| def.map_or(0, |d| d.default));
                let raw = i64::from(cur).saturating_add(i64::from(*delta));
                let clamped = match def {
                    Some(d) => raw.clamp(i64::from(d.min), i64::from(d.max)) as i32,
                    None => raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                };
                self.vars.insert(name.clone(), clamped);
            }
            _ => {}
        }
        Ok(())
    }
}
