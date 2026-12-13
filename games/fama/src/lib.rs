//! Fama (Latin "reputation, renown"): optional reputation gameplay module.
//!
//! - **Data** (`reputation.json`, `specula.reputation.v1`): factions, NPCs, integer bounds,
//!   contiguous non-overlapping standing tiers, and 1-hop rational integer `num/den` spillover.
//! - **Single source of truth:** solely writes `props.reputation` (`{format: 1, scores, tiers}`)
//!   on each actor entity. Other modules (`fabula`, `colloquium`) read it without writing it.
//! - **Ways in:** `fama_change` (and alias `fama_add`), `fama_set` events; hooks `change`, `set`,
//!   `state`, `status`.
//! - **Ways out:** `fama_changed`, `fama_tier_changed`, `fama_refused` events. Forged notices
//!   (`fama_changed` / `fama_tier_changed` whose `Event::from != "fama"`) are rejected with
//!   `fama_refused {code: "forged"}`.

#![deny(unsafe_code)]

pub mod data;
pub mod state;

pub use data::{
    Bounds, Data, Line, Spillover, Subject, Tier, FORMAT_STR, MAX_BOUND, MAX_DEN, MAX_FACTIONS, MAX_NPCS, MAX_SPILLOVER, MAX_TIERS, MIN_BOUND,
};
pub use state::{Outcome, StandingChange, State, TierChange, FORMAT};

use specula_sdk::{Cx, HookDef, Id, Module, ModuleInfo, Patch, SdkError, Value};
use std::collections::BTreeSet;

pub const MAX_EVENTS_PER_TICK: usize = 128;
pub const DATA: &str = include_str!("../reputation.json");

fn short(s: &str) -> String {
    s.chars().take(64).collect()
}

#[derive(Default)]
pub struct Fama;

#[cfg(not(feature = "linked"))]
specula_sdk::export_module!(Fama);

const CHANGE_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "target", "delta"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "target": {"type": "string", "maxLength": 64}, "delta": {"type": "integer", "minimum": -1000000, "maximum": 1000000}, "reason": {"type": "string", "maxLength": 128}}}"#;
const SET_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "target", "value"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "target": {"type": "string", "maxLength": 64}, "value": {"type": "integer", "minimum": -1000000, "maximum": 1000000}, "reason": {"type": "string", "maxLength": 128}}}"#;
const ACTOR_SCHEMA: &str = r#"{"type": "object", "required": ["actor"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;
const STATUS_SCHEMA: &str = r#"{"type": "object", "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;

impl Module for Fama {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "fama",
            version: env!("CARGO_PKG_VERSION"),
            description: "Reputation standings, contiguous tiers, and exact 1-hop rational integer spillover in props.reputation.",
            order: 45,
            actions: "",
            hooks: vec![
                HookDef { name: "init", doc: "Initializes props.reputation with configured initial scores and tiers for actor if uninitialized.", args: ACTOR_SCHEMA },
                HookDef { name: "change", doc: "Applies an integer delta to target (and 1-hop rational spillover) for actor.", args: CHANGE_SCHEMA },
                HookDef { name: "set", doc: "Sets actor's standing with target directly (clamped to bounds, no spillover).", args: SET_SCHEMA },
                HookDef { name: "state", doc: "Reads actor's reputation scores and resolved tiers (changes nothing).", args: ACTOR_SCHEMA },
                HookDef { name: "status", doc: "Reads the reputation catalog (and actor standings if actor is given; changes nothing).", args: STATUS_SCHEMA },
            ],
        }
    }

    fn start(&self, _cx: &mut Cx) -> Result<(), SdkError> {
        Data::parse(DATA)?;
        Ok(())
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let needs_boot = cx.state("init_done")? != Value::Bool(true);
        let relevant = !cx.events().is_empty()
            && cx.events().iter().any(|e| {
                matches!(
                    e.name.as_str(),
                    "fama_init" | "fama_change" | "fama_add" | "fama_set" | "fama_changed" | "fama_tier_changed" | "fama_initialized"
                )
            });
        if !needs_boot && !relevant {
            return Ok(());
        }
        let data = Data::parse(DATA)?;
        if needs_boot {
            // Seed configured initial scores & resolved tiers for known player actors on first
            // tick so cross-module readers never observe uninitialized `0`/missing-tier drift.
            let mut actors = BTreeSet::new();
            for id in cx.query(Some("player"), None, 32)? {
                actors.insert(id.0);
            }
            if let Some(id) = cx.find("/ambulo/player")? {
                actors.insert(id.0);
            }
            for raw_id in actors {
                init_actor(cx, &data, Id(raw_id))?;
            }
            cx.set_state("init_done", true)?;
        }
        if !relevant {
            return Ok(());
        }
        let events: Vec<_> = cx
            .events()
            .iter()
            .filter(|e| {
                matches!(
                    e.name.as_str(),
                    "fama_init" | "fama_change" | "fama_add" | "fama_set" | "fama_changed" | "fama_tier_changed" | "fama_initialized"
                )
            })
            .take(MAX_EVENTS_PER_TICK)
            .cloned()
            .collect();
        for e in &events {
            if matches!(e.name.as_str(), "fama_changed" | "fama_tier_changed" | "fama_initialized") {
                if e.from != "fama" {
                    cx.emit("fama_refused", Value::map().with("event", e.name.as_str()).with("code", "forged").with("from", short(&e.from)))?;
                }
                continue;
            }
            let r = match e.name.as_str() {
                "fama_init" => handle_init(cx, &data, &e.data),
                "fama_change" | "fama_add" => handle_change(cx, &data, &e.data),
                "fama_set" => handle_set(cx, &data, &e.data),
                _ => Ok(()),
            };
            if let Err(err) = r {
                cx.emit("fama_refused", Value::map().with("event", e.name.as_str()).with("code", err.code.as_str()).with("message", short(&err.message)))?;
            }
        }
        Ok(())
    }

    fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
        let data = Data::parse(DATA)?;
        match name {
            "init" => {
                let actor = actor_id(cx, args.get("actor"))?;
                init_actor(cx, &data, actor)?;
                state_view(cx, &data, actor)
            }
            "change" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_change(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "set" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_set(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "state" => {
                let actor = actor_id(cx, args.get("actor"))?;
                state_view(cx, &data, actor)
            }
            "status" => status_view(cx, &data, args.get("actor").filter(|v| !v.is_null())),
            other => Err(SdkError::new("unknown_hook", format!("fama has no hook '{}' (it has: init, change, set, state, status)", short(other)))),
        }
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

fn target_arg(args: &Value) -> Result<&str, SdkError> {
    args.get("target")
        .and_then(Value::as_str)
        .filter(|s| specula_sdk::valid_name(s, 64))
        .ok_or_else(|| SdkError::new("invalid_field", "'target' must be a faction or NPC id"))
}

fn int_arg(args: &Value, key: &str) -> Result<i32, SdkError> {
    let raw = args
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| SdkError::new("invalid_field", format!("'{key}' must be an integer in {MIN_BOUND}..={MAX_BOUND}")))?;
    let val = i32::try_from(raw).map_err(|_| SdkError::new("invalid_field", format!("'{key}' is outside {MIN_BOUND}..={MAX_BOUND}")))?;
    if !(MIN_BOUND..=MAX_BOUND).contains(&val) {
        return Err(SdkError::new("invalid_field", format!("'{key}' must be in {MIN_BOUND}..={MAX_BOUND}")));
    }
    Ok(val)
}

fn reason_arg(args: &Value) -> Option<String> {
    args.get("reason").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| s.chars().take(128).collect())
}

fn handle_init(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    init_actor(cx, data, actor)
}

fn init_actor(cx: &mut Cx, data: &Data, actor: Id) -> Result<(), SdkError> {
    let Some(e) = cx.entity(actor)? else { return Ok(()) };
    if !e.prop("reputation").is_null() {
        return Ok(());
    }
    let st = State::from_data(data);
    let val = st.to_value(data);
    cx.set(actor, Patch::new().props(Value::map().with("reputation", val)))?;
    cx.emit("fama_initialized", Value::map().with("actor", actor.0))
}

fn handle_change(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let target = target_arg(args)?;
    let delta = int_arg(args, "delta")?;
    let reason = reason_arg(args);
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("reputation"), data)?;
    let outcome = st.apply_delta(data, target, delta)?;
    cx.set(actor, Patch::new().props(Value::map().with("reputation", st.to_value(data))))?;
    emit_outcome(cx, actor, &outcome, reason.as_deref())
}

fn handle_set(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let target = target_arg(args)?;
    let value = int_arg(args, "value")?;
    let reason = reason_arg(args);
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("reputation"), data)?;
    let outcome = st.set_score(data, target, value)?;
    cx.set(actor, Patch::new().props(Value::map().with("reputation", st.to_value(data))))?;
    emit_outcome(cx, actor, &outcome, reason.as_deref())
}

fn emit_outcome(cx: &mut Cx, actor: Id, outcome: &Outcome, reason: Option<&str>) -> Result<(), SdkError> {
    for ch in &outcome.changes {
        let mut payload = Value::map()
            .with("actor", actor.0)
            .with("target", ch.target.as_str())
            .with("old_score", ch.old_score)
            .with("new_score", ch.new_score)
            .with("delta", i64::from(ch.new_score) - i64::from(ch.old_score))
            .with("tier", ch.new_tier.as_deref())
            .with("from_spillover", ch.from_spillover);
        if let Some(r) = reason {
            payload.insert("reason", r);
        }
        cx.emit("fama_changed", payload)?;
    }
    for tc in &outcome.tier_changes {
        cx.emit(
            "fama_tier_changed",
            Value::map()
                .with("actor", actor.0)
                .with("target", tc.target.as_str())
                .with("old_tier", tc.old_tier.as_str())
                .with("new_tier", tc.new_tier.as_str())
                .with("old_score", tc.old_score)
                .with("new_score", tc.new_score)
                .with("from_spillover", tc.from_spillover),
        )?;
    }
    Ok(())
}

fn state_view(cx: &mut Cx, data: &Data, actor: Id) -> Result<Value, SdkError> {
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let st = State::from_value(e.prop("reputation"), data)?;
    let mut scores = Value::map();
    let mut tiers = Value::map();
    for (id, &score) in &st.scores {
        scores.insert(id, score);
        if let Some(tier) = data.tier_for(id, score) {
            tiers.insert(id, Value::map().with("id", tier.id.as_str()).with("label", tier.label.to_value()));
        }
    }
    Ok(Value::map().with("format", FORMAT).with("scores", scores).with("tiers", tiers))
}

fn status_view(cx: &mut Cx, data: &Data, actor: Option<&Value>) -> Result<Value, SdkError> {
    let factions: Vec<Value> = data.factions.keys().map(|k| Value::from(k.as_str())).collect();
    let npcs: Vec<Value> = data.npcs.keys().map(|k| Value::from(k.as_str())).collect();
    let tiers: Vec<Value> = data
        .tiers
        .iter()
        .map(|t| Value::map().with("id", t.id.as_str()).with("min", t.min).with("max", t.max).with("label", t.label.to_value()))
        .collect();
    let mut out = Value::map()
        .with("format", FORMAT_STR)
        .with("default_bounds", Value::map().with("min", data.default_bounds.min).with("max", data.default_bounds.max))
        .with("factions", factions)
        .with("npcs", npcs)
        .with("tiers", tiers);
    if let Some(a) = actor {
        let id = actor_id(cx, Some(a))?;
        out.insert("actor", state_view(cx, data, id)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
