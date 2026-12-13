//! Fabula (Latin "story, narrative"): optional storyline tree, caption, and music-mood driver
//! gameplay module.
//!
//! - **Data** (`story.json`, `specula.story.v1`): speakers, caption lines with `manner`, `if`
//!   guards, `on_enter` & choice `do` effects, `quest_hooks`, and declared endings.
//! - **Single source of truth:** solely writes `props.story` (`format: 1`, `{story, beat,
//!   line_index, visited, flags, vars, choices, ended, ending, ending_kind}`). Evaluates guards
//!   read-only against `props.{story, reputation, rpg, quests, inventory, colloquium}` and sends
//!   cross-module requests only by events.
//! - **Shell integration (`shell.rs`):** publishes active captions in module state `caption`
//!   (`{key, text, speaker, speaker_name, speaker_name_key, manner, voice?, seq}`, `null` when
//!   idle) and active mood in module state `music_mood`.
//! - **Ways in:** `fabula_start`, `fabula_choose`, `fabula_advance`, genuine `quaestio_started`
//!   (from `quaestio` for `quest_hooks`); hooks `start`, `choose`, `advance`, `state`, `status`.
//! - **Ways out:** `fabula_beat`, `fabula_choice`, `fabula_line`, `fabula_ending`,
//!   `fabula_refused` + cross-module effect requests. Forged notices (`quaestio_started` not from
//!   `quaestio`, or `fabula_*` notices not from `fabula`) are refused with `code: "forged"`.

#![deny(unsafe_code)]

pub mod ast;
pub mod data;
pub mod state;

pub use ast::{CmpOp, Cond, Effect, Facts, QuestStatus, MAX_COND_DEPTH, MAX_COND_NODES, MAX_EFFECTS};
pub use data::{
    Beat, CaptionLine, Choice, Data, Line, Speaker, VarDef, ENDING_KINDS, FORMAT_STR, MANNERS, MAX_BEATS, MAX_CHOICES_PER_BEAT, MAX_FLAGS, MAX_LINES_PER_BEAT, MAX_QUEST_HOOKS, MAX_SPEAKERS,
    MAX_VARS,
};
pub use state::{StoryState, FORMAT};

use specula_sdk::{Cx, HookDef, Id, Module, ModuleInfo, Patch, SdkError, StopReason, Value};

pub const MAX_EVENTS_PER_TICK: usize = 128;
pub const DATA: &str = include_str!("../story.json");

fn short(s: &str) -> String {
    s.chars().take(64).collect()
}

#[derive(Default)]
pub struct Fabula;

#[cfg(not(feature = "linked"))]
specula_sdk::export_module!(Fabula);

const START_SCHEMA: &str = r#"{"type": "object", "required": ["actor"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "beat": {"type": "string", "maxLength": 64}}}"#;
const CHOOSE_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "choice"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "choice": {"oneOf": [{"type": "string", "maxLength": 64}, {"type": "integer", "minimum": 1, "maximum": 8}]}}}"#;
const ACTOR_SCHEMA: &str = r#"{"type": "object", "required": ["actor"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;
const STATUS_SCHEMA: &str = r#"{"type": "object", "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;

fn watched_event(name: &str) -> bool {
    matches!(
        name,
        "fabula_start"
            | "fabula_choose"
            | "fabula_advance"
            | "quaestio_started"
            | "quaestio_completed"
            | "fama_changed"
            | "fama_initialized"
            | "gradus_initialized"
            | "gradus_leveled"
            | "gradus_stat_changed"
            | "inventarium_changed"
            | "colloquium_node"
            | "colloquium_choice"
            | "colloquium_ended"
            | "fabula_beat"
            | "fabula_choice"
            | "fabula_line"
            | "fabula_ending"
    )
}

impl Module for Fabula {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "fabula",
            version: env!("CARGO_PKG_VERSION"),
            description: "Storyline beat tree, captions, music moods, and cross-module RPG orchestration in props.story.",
            order: 60,
            actions: "",
            hooks: vec![
                HookDef { name: "start", doc: "Starts (or restarts) the story for actor at start or an optional beat id.", args: START_SCHEMA },
                HookDef { name: "choose", doc: "Selects a guarded choice (by id or 1-based offered index) on actor's current beat.", args: CHOOSE_SCHEMA },
                HookDef { name: "advance", doc: "Shows the next caption line on actor's current beat, or advances a linear beat to next.", args: ACTOR_SCHEMA },
                HookDef { name: "state", doc: "Reads actor's live story beat, caption line, available choices, flags, vars, and ending (changes nothing).", args: ACTOR_SCHEMA },
                HookDef { name: "status", doc: "Reads story metadata, current shell caption/music_mood, and optional actor state (changes nothing).", args: STATUS_SCHEMA },
            ],
        }
    }

    fn start(&self, _cx: &mut Cx) -> Result<(), SdkError> {
        Data::parse(DATA)?;
        Ok(())
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        if cx.events().is_empty() || !cx.events().iter().any(|e| watched_event(&e.name)) {
            return Ok(());
        }
        let events: Vec<_> = cx.events().iter().filter(|e| watched_event(&e.name)).take(MAX_EVENTS_PER_TICK).cloned().collect();
        let data = Data::parse(DATA)?;
        for e in &events {
            if matches!(
                e.name.as_str(),
                "quaestio_started"
                    | "quaestio_completed"
                    | "fama_changed"
                    | "fama_initialized"
                    | "gradus_initialized"
                    | "gradus_leveled"
                    | "gradus_stat_changed"
                    | "inventarium_changed"
                    | "colloquium_node"
                    | "colloquium_choice"
                    | "colloquium_ended"
                    | "fabula_beat"
                    | "fabula_choice"
                    | "fabula_line"
                    | "fabula_ending"
            ) {
                let owner = e.name.split_once('_').map(|(m, _)| m).unwrap_or("");
                if e.from != owner {
                    cx.emit("fabula_refused", Value::map().with("event", e.name.as_str()).with("code", "forged").with("from", short(&e.from)))?;
                    continue;
                }
                match e.name.as_str() {
                    "quaestio_started" => match handle_quest_started(cx, &data, &e.data) {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = refresh_choices_for_event(cx, &data, e.data.get("actor"));
                        }
                        Err(err) => {
                            cx.emit("fabula_refused", Value::map().with("event", "quaestio_started").with("code", err.code.as_str()).with("message", short(&err.message)))?;
                        }
                    },
                    "quaestio_completed"
                    | "fama_changed"
                    | "fama_initialized"
                    | "gradus_initialized"
                    | "gradus_leveled"
                    | "gradus_stat_changed"
                    | "colloquium_node"
                    | "colloquium_choice"
                    | "colloquium_ended" => {
                        let _ = refresh_choices_for_event(cx, &data, e.data.get("actor"));
                    }
                    "inventarium_changed" => {
                        let _ = refresh_choices_for_event(cx, &data, e.data.get("owner"));
                    }
                    _ => {}
                }
                continue;
            }
            let r = match e.name.as_str() {
                "fabula_start" => handle_start(cx, &data, &e.data),
                "fabula_choose" => handle_choose(cx, &data, &e.data),
                "fabula_advance" => handle_advance(cx, &data, &e.data),
                _ => Ok(()),
            };
            if let Err(err) = r {
                cx.emit("fabula_refused", Value::map().with("event", e.name.as_str()).with("code", err.code.as_str()).with("message", short(&err.message)))?;
            }
        }
        Ok(())
    }

    fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
        let data = Data::parse(DATA)?;
        match name {
            "start" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_start(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "choose" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_choose(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "advance" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_advance(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "state" => {
                let actor = actor_id(cx, args.get("actor"))?;
                state_view(cx, &data, actor)
            }
            "status" => status_view(cx, &data, args.get("actor").filter(|v| !v.is_null())),
            other => Err(SdkError::new("unknown_hook", format!("fabula has no hook '{}' (it has: start, choose, advance, state, status)", short(other)))),
        }
    }

    fn stop(&self, cx: &mut Cx, reason: StopReason) -> Result<(), SdkError> {
        if reason == StopReason::Unload {
            cx.set_state("caption", Value::Null)?;
            cx.set_state("music_mood", Value::Null)?;
        }
        Ok(())
    }
}

fn actor_id(cx: &mut Cx, v: Option<&Value>) -> Result<Id, SdkError> {
    match v {
        Some(Value::Str(p)) if p.len() <= 256 => cx.find(p)?.ok_or_else(|| SdkError::new("not_found", format!("no entity at '{}'", short(p)))),
        Some(Value::Int(i)) if *i >= 0 => {
            let id = Id(*i as u64);
            cx.entity(id)?.map(|_| id).ok_or_else(|| SdkError::new("not_found", format!("no entity {i}")))
        }
        _ => Err(SdkError::new("invalid_field", "'actor' must be an entity path or id")),
    }
}

fn handle_start(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let beat_id = match args.get("beat").filter(|v| !v.is_null()) {
        None => data.start.as_str(),
        Some(v) => v.as_str().filter(|s| specula_sdk::valid_name(s, 64)).ok_or_else(|| SdkError::new("invalid_field", "'beat' must be a valid beat id"))?,
    };
    if !data.beats.contains_key(beat_id) {
        return Err(SdkError::new("unknown_beat", format!("story '{}' has no beat '{}'", data.id, short(beat_id))));
    }
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    if e.prop("reputation").is_null() {
        cx.emit("fama_init", Value::map().with("actor", actor.0))?;
    }
    if e.prop("rpg").is_null() {
        cx.emit("gradus_init", Value::map().with("actor", actor.0))?;
    }
    // Jumping to a specific beat preserves existing story flags/vars if a run is active; starting
    // without an explicit beat (or after ending) begins a fresh run.
    let mut st = match StoryState::from_value(e.prop("story"), data)? {
        Some(existing) if args.get("beat").is_some_and(|v| !v.is_null()) && !existing.ended => existing,
        _ => StoryState::fresh(data),
    };
    enter_beat(cx, data, actor, &mut st, beat_id)
}

/// Returns `Ok(true)` if the quest hook entered a new beat, or `Ok(false)` if no transition occurred.
fn handle_quest_started(cx: &mut Cx, data: &Data, ev: &Value) -> Result<bool, SdkError> {
    let Some(quest) = ev.get("quest").and_then(Value::as_str) else { return Ok(false) };
    let Some(target_beat) = data.quest_hooks.get(quest) else { return Ok(false) };
    let actor = actor_id(cx, ev.get("actor"))?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    if e.prop("reputation").is_null() {
        cx.emit("fama_init", Value::map().with("actor", actor.0))?;
    }
    if e.prop("rpg").is_null() {
        cx.emit("gradus_init", Value::map().with("actor", actor.0))?;
    }
    let mut st = StoryState::from_value(e.prop("story"), data)?.unwrap_or_else(|| StoryState::fresh(data));
    if st.ended || st.beat == *target_beat {
        return Ok(false);
    }
    enter_beat(cx, data, actor, &mut st, target_beat)?;
    Ok(true)
}

/// Re-evaluates `props.story.choices` for an active non-ended story actor after cross-module
/// state updates (`fama`, `gradus`, `quaestio`, `inventarium`), ensuring choices unlocked by
/// `on_enter` or external side effects appear immediately in `props.story.choices`.
fn refresh_choices_for_event(cx: &mut Cx, data: &Data, actor_val: Option<&Value>) -> Result<(), SdkError> {
    let Ok(actor) = actor_id(cx, actor_val) else { return Ok(()) };
    let Some(e) = cx.entity(actor)? else { return Ok(()) };
    let Some(mut st) = StoryState::from_value(e.prop("story"), data)? else { return Ok(()) };
    if st.ended {
        return Ok(());
    }
    let Some(beat) = data.beats.get(&st.beat) else { return Ok(()) };
    let facts = Facts { actor: &e, story: &st };
    let updated: Vec<String> = if beat.ending {
        Vec::new()
    } else {
        beat.choices.iter().filter(|c| c.guard.as_ref().is_none_or(|g| facts.holds(g))).map(|c| c.id.clone()).collect()
    };
    if updated != st.choices {
        st.choices = updated;
        cx.set(actor, Patch::new().props(Value::map().with("story", st.to_value())))?;
    }
    Ok(())
}

fn handle_choose(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = StoryState::from_value(e.prop("story"), data)?.ok_or_else(|| SdkError::new("not_started", "actor has no active story"))?;
    if st.ended {
        return Err(SdkError::new("story_ended", format!("story '{}' has already ended", data.id)));
    }
    let beat = data.beats.get(&st.beat).ok_or_else(|| SdkError::new("unknown_beat", format!("current beat '{}' is missing", short(&st.beat))))?;
    let facts = Facts { actor: &e, story: &st };

    let choice = match args.get("choice") {
        Some(Value::Str(cid)) => {
            let Some(c) = beat.choices.iter().find(|c| c.id == *cid) else {
                return Err(SdkError::new("unknown_choice", format!("beat '{}' has no choice '{}'", st.beat, short(cid))));
            };
            if c.guard.as_ref().is_some_and(|g| !facts.holds(g)) {
                return Err(SdkError::new("guard_failed", format!("choice '{}' on beat '{}' failed its condition", c.id, st.beat)));
            }
            c.clone()
        }
        Some(Value::Int(n)) if *n >= 1 => {
            let offered: Vec<&Choice> = beat.choices.iter().filter(|c| c.guard.as_ref().is_none_or(|g| facts.holds(g))).collect();
            let idx = (*n as usize).saturating_sub(1);
            offered
                .get(idx)
                .copied()
                .cloned()
                .ok_or_else(|| SdkError::new("no_such_choice", format!("{} choice(s) available; asked for {n}", offered.len())))?
        }
        _ => return Err(SdkError::new("invalid_field", "'choice' must be a choice id or 1-based index")),
    };

    // Validate flag-cap headroom before emitting any events so refusals change nothing.
    let mut trial = st.clone();
    for eff in &choice.effects {
        trial.apply_story_effect(data, eff)?;
    }
    if let Some(next_id) = &choice.next {
        if let Some(next_beat) = data.beats.get(next_id) {
            for eff in &next_beat.on_enter {
                trial.apply_story_effect(data, eff)?;
            }
        }
    }

    cx.emit(
        "fabula_choice",
        Value::map()
            .with("actor", actor.0)
            .with("story", data.id.as_str())
            .with("beat", st.beat.as_str())
            .with("choice", choice.id.as_str())
            .with("line", choice.line.key.as_str()),
    )?;
    run_effects(cx, data, actor, &mut st, &choice.effects)?;
    match &choice.next {
        Some(next_id) => enter_beat(cx, data, actor, &mut st, next_id),
        None => {
            st.ended = true;
            st.choices.clear();
            st.ending = None;
            st.ending_kind = None;
            cx.set(actor, Patch::new().props(Value::map().with("story", st.to_value())))?;
            cx.set_state("caption", Value::Null)?;
            cx.emit("fabula_ending", Value::map().with("actor", actor.0).with("story", data.id.as_str()).with("beat", st.beat.as_str()).with("ending_kind", Value::Null))
        }
    }
}

fn handle_advance(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = StoryState::from_value(e.prop("story"), data)?.ok_or_else(|| SdkError::new("not_started", "actor has no active story"))?;
    if st.ended {
        return Err(SdkError::new("story_ended", format!("story '{}' has already ended", data.id)));
    }
    let beat = data.beats.get(&st.beat).ok_or_else(|| SdkError::new("unknown_beat", format!("current beat '{}' is missing", short(&st.beat))))?;
    if st.line_index + 1 < beat.lines.len() {
        st.line_index += 1;
        cx.set(actor, Patch::new().props(Value::map().with("story", st.to_value())))?;
        return publish_line(cx, data, actor, &st.beat, beat, st.line_index);
    }
    if !beat.choices.is_empty() {
        return Err(SdkError::new("choice_required", format!("beat '{}' waits for one of {} choice(s)", st.beat, beat.choices.len())));
    }
    let Some(next_id) = &beat.next else {
        return Err(SdkError::new("no_next_beat", format!("beat '{}' has no next beat", st.beat)));
    };
    enter_beat(cx, data, actor, &mut st, next_id)
}

fn enter_beat(cx: &mut Cx, data: &Data, actor: Id, st: &mut StoryState, beat_id: &str) -> Result<(), SdkError> {
    let beat = data.beats.get(beat_id).ok_or_else(|| SdkError::new("unknown_beat", format!("missing beat '{}'", short(beat_id))))?;
    let mut trial = st.clone();
    for eff in &beat.on_enter {
        trial.apply_story_effect(data, eff)?;
    }
    st.beat = beat_id.to_owned();
    st.line_index = 0;
    st.visited.insert(beat_id.to_owned());
    run_effects(cx, data, actor, st, &beat.on_enter)?;

    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let facts = Facts { actor: &e, story: st };
    st.choices = if beat.ending {
        Vec::new()
    } else {
        beat.choices.iter().filter(|c| c.guard.as_ref().is_none_or(|g| facts.holds(g))).map(|c| c.id.clone()).collect()
    };
    if beat.ending {
        st.ended = true;
        st.ending = Some(beat_id.to_owned());
        st.ending_kind = beat.ending_kind.clone();
    } else {
        st.ended = false;
        st.ending = None;
        st.ending_kind = None;
    }

    cx.set(actor, Patch::new().props(Value::map().with("story", st.to_value())))?;

    let choice_vals: Vec<Value> = st.choices.iter().map(|c| Value::from(c.as_str())).collect();
    let mut beat_ev = Value::map()
        .with("actor", actor.0)
        .with("story", data.id.as_str())
        .with("beat", beat_id)
        .with("ending", beat.ending)
        .with("ending_kind", beat.ending_kind.as_deref())
        .with("choices", choice_vals);
    if let Some(title) = &beat.title {
        beat_ev.insert("title", title.to_value());
    }
    cx.emit("fabula_beat", beat_ev)?;

    if !beat.lines.is_empty() {
        publish_line(cx, data, actor, beat_id, beat, 0)?;
    } else {
        cx.set_state("caption", Value::Null)?;
    }
    if beat.ending {
        cx.emit("fabula_ending", Value::map().with("actor", actor.0).with("story", data.id.as_str()).with("beat", beat_id).with("ending_kind", beat.ending_kind.as_deref()))?;
    }
    Ok(())
}

/// Emits `fabula_line` and publishes the active caption map to `cx.set_state("caption", ...)`
/// matching `shell.rs`'s Caption Bar and VoiceDirector schema.
fn publish_line(cx: &mut Cx, data: &Data, actor: Id, beat_id: &str, beat: &Beat, idx: usize) -> Result<(), SdkError> {
    let Some(cap) = beat.lines.get(idx) else { return Ok(()) };
    let speaker_id = data.effective_speaker(beat, cap).unwrap_or("");
    let speaker = data.speakers.get(speaker_id);
    let manner = data.effective_manner(beat, cap);
    let seq = cx.state("caption_seq")?.as_i64().unwrap_or(0).saturating_add(1);
    cx.set_state("caption_seq", seq)?;

    let mut caption = Value::map()
        .with("key", cap.line.key.as_str())
        .with("text", cap.line.text.as_str())
        .with("manner", manner)
        .with("seq", seq);
    if !speaker_id.is_empty() {
        caption.insert("speaker", speaker_id);
    }
    if let Some(sp) = speaker {
        caption.insert("speaker_name", sp.name.text.as_str());
        caption.insert("speaker_name_key", sp.name.key.as_str());
        if let Some(voice) = &sp.voice {
            caption.insert("voice", voice.as_str());
        }
    }
    cx.set_state("caption", caption)?;

    let mut ev = Value::map()
        .with("actor", actor.0)
        .with("story", data.id.as_str())
        .with("beat", beat_id)
        .with("index", idx)
        .with("key", cap.line.key.as_str())
        .with("text", cap.line.text.as_str())
        .with("speaker", speaker_id)
        .with("manner", manner);
    if let Some(sp) = speaker {
        ev.insert("speaker_name", sp.name.text.as_str());
    }
    cx.emit("fabula_line", ev)
}

fn run_effects(cx: &mut Cx, data: &Data, actor: Id, st: &mut StoryState, effects: &[Effect]) -> Result<(), SdkError> {
    let a = actor.0;
    for eff in effects {
        match eff {
            Effect::FlagSet(_) | Effect::FlagClear(_) | Effect::VarSet { .. } | Effect::VarAdd { .. } => {
                st.apply_story_effect(data, eff)?;
            }
            Effect::QuestStart(q) => cx.emit("quaestio_start", Value::map().with("actor", a).with("quest", q.as_str()))?,
            Effect::QuestSignal(s) => cx.emit("quaestio_signal", Value::map().with("actor", a).with("signal", s.as_str()))?,
            Effect::Dialogue(g) => cx.emit("colloquium_start", Value::map().with("actor", a).with("graph", g.as_str()))?,
            Effect::Give { item, count } => cx.emit("inventarium_give", Value::map().with("owner", a).with("item", item.as_str()).with("count", *count))?,
            Effect::Take { item, count } => cx.emit("inventarium_take", Value::map().with("owner", a).with("item", item.as_str()).with("count", *count))?,
            Effect::Learn(ab) => cx.emit("facultas_learn", Value::map().with("caster", a).with("ability", ab.as_str()))?,
            Effect::RepAdd { target, delta } => cx.emit("fama_change", Value::map().with("actor", a).with("target", target.as_str()).with("delta", *delta))?,
            Effect::RepSet { target, value } => cx.emit("fama_set", Value::map().with("actor", a).with("target", target.as_str()).with("value", *value))?,
            Effect::XpAdd(amount) => cx.emit("gradus_xp", Value::map().with("actor", a).with("amount", *amount))?,
            Effect::PerkUnlock(perk) => cx.emit("gradus_perk", Value::map().with("actor", a).with("perk", perk.as_str()).with("free", true))?,
            Effect::Emit(ev) => cx.emit(ev, Value::map().with("actor", a))?,
            Effect::Timeline(path) => cx.emit("fabula_timeline", Value::map().with("actor", a).with("timeline", path.as_str()))?,
            Effect::MusicMood(mood) => cx.set_state("music_mood", mood.as_str())?,
        }
    }
    Ok(())
}

fn state_view(cx: &mut Cx, data: &Data, actor: Id) -> Result<Value, SdkError> {
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let Some(st) = StoryState::from_value(e.prop("story"), data)? else {
        return Ok(Value::map().with("active", false).with("story", data.id.as_str()));
    };
    let facts = Facts { actor: &e, story: &st };
    let mut out = st.to_value().with("active", true);
    if let Some(beat) = data.beats.get(&st.beat) {
        let choices: Vec<Value> = if st.ended {
            Vec::new()
        } else {
            beat.choices
                .iter()
                .filter(|c| c.guard.as_ref().is_none_or(|g| facts.holds(g)))
                .map(|c| Value::map().with("id", c.id.as_str()).with("line", c.line.to_value()))
                .collect()
        };
        out.insert("available_choices", choices);
        if let Some(cap) = beat.lines.get(st.line_index) {
            out.insert("line", cap.line.to_value().with("manner", data.effective_manner(beat, cap)));
        }
    }
    out.insert("caption", cx.state("caption")?);
    out.insert("music_mood", cx.state("music_mood")?);
    Ok(out)
}

fn status_view(cx: &mut Cx, data: &Data, actor: Option<&Value>) -> Result<Value, SdkError> {
    let endings: Vec<Value> = data
        .beats
        .iter()
        .filter(|(_, b)| b.ending)
        .map(|(id, b)| Value::map().with("beat", id.as_str()).with("ending_kind", b.ending_kind.as_deref()))
        .collect();
    let mut hooks = Value::map();
    for (q, b) in &data.quest_hooks {
        hooks.insert(q, b.as_str());
    }
    let mut out = Value::map()
        .with("format", FORMAT_STR)
        .with("id", data.id.as_str())
        .with("title", data.title.to_value())
        .with("start", data.start.as_str())
        .with("beats", data.beats.len())
        .with("endings", endings)
        .with("quest_hooks", hooks)
        .with("caption", cx.state("caption")?)
        .with("music_mood", cx.state("music_mood")?);
    if let Some(a) = actor {
        let id = actor_id(cx, Some(a))?;
        out.insert("actor", state_view(cx, data, id)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
