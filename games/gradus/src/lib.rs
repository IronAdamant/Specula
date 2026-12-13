//! Gradus (Latin "step, rank, degree"): optional genre-agnostic RPG progression module.
//!
//! - **Data** (`rpg.json`, `specula.rpg.v1`): checked monotonic integer XP curve, attributes,
//!   safe integer/fixed-point derived-stat AST, perks with ability unlocks, and equipment slots.
//! - **Single source of truth:** solely writes `props.rpg` (`format: 1`, `{level, xp,
//!   unspent_points, unspent_perk_points, base_attrs, spent, attrs, derived, equipped, perks}`).
//! - **Cross-module integration:** verifies equipped items in `props.inventory` when `inventarium`
//!   is present; emits `facultas_learn` when a perk declares `unlocks_ability`; trusts
//!   `inventarium_changed` only when `Event::from == "inventarium"` (`forged` refusal otherwise).
//! - **Ways in:** `gradus_xp`, `gradus_spend` (`gradus_spend_attr`), `gradus_equip`,
//!   `gradus_unequip`, `gradus_perk` (`gradus_unlock_perk`), `inventarium_changed`; hooks `xp`,
//!   `spend`, `equip`, `unequip`, `perk`, `state`, `status`.
//! - **Ways out:** `gradus_leveled`, `gradus_stat_changed`, `facultas_learn`, `gradus_refused`.

#![deny(unsafe_code)]

pub mod data;
pub mod expr;
pub mod state;

pub use data::{
    AttributeDef, Data, DerivedDef, EquipBonus, Line, PerkDef, ALLOWED_SCALES, FORMAT_STR, MAX_ATTRIBUTES, MAX_DERIVED, MAX_EQUIP_ITEMS, MAX_LEVEL, MAX_PERKS, MAX_PERK_REQS, MAX_SLOTS, MAX_XP,
};
pub use expr::{Expr, Interval, MAX_EXPR_DEPTH, MAX_EXPR_NODES};
pub use state::{PerkOutcome, State, XpOutcome, FORMAT};

use specula_sdk::{Cx, Entity, HookDef, Id, Module, ModuleInfo, Patch, SdkError, Value};
use std::collections::BTreeSet;

pub const MAX_EVENTS_PER_TICK: usize = 128;
pub const DATA: &str = include_str!("../rpg.json");

fn short(s: &str) -> String {
    s.chars().take(64).collect()
}

#[derive(Default)]
pub struct Gradus;

#[cfg(not(feature = "linked"))]
specula_sdk::export_module!(Gradus);

const XP_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "amount"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "amount": {"type": "integer", "minimum": 0, "maximum": 1000000000000}}}"#;
const SPEND_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "attr", "points"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "attr": {"type": "string", "maxLength": 64}, "points": {"type": "integer", "minimum": 1, "maximum": 1000}}}"#;
const EQUIP_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "item"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "slot": {"type": "string", "maxLength": 64}, "item": {"oneOf": [{"type": "string", "maxLength": 64}, {"type": "null"}]}}}"#;
const UNEQUIP_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "slot"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "slot": {"type": "string", "maxLength": 64}}}"#;
const PERK_SCHEMA: &str = r#"{"type": "object", "required": ["actor", "perk"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}, "perk": {"type": "string", "maxLength": 64}, "free": {"type": "boolean"}}}"#;
const ACTOR_SCHEMA: &str = r#"{"type": "object", "required": ["actor"], "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;
const STATUS_SCHEMA: &str = r#"{"type": "object", "properties": {"actor": {"oneOf": [{"type": "string", "maxLength": 256}, {"type": "integer", "minimum": 0}]}}}"#;

fn watched_event(name: &str) -> bool {
    matches!(
        name,
        "gradus_init"
            | "gradus_initialized"
            | "gradus_xp"
            | "gradus_spend"
            | "gradus_spend_attr"
            | "gradus_equip"
            | "gradus_unequip"
            | "gradus_perk"
            | "gradus_unlock_perk"
            | "inventarium_changed"
            | "gradus_leveled"
            | "gradus_stat_changed"
    )
}

impl Module for Gradus {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "gradus",
            version: env!("CARGO_PKG_VERSION"),
            description: "Optional RPG progression: checked integer XP curves, attribute spending, safe derived-stat AST, perks, and equipment bonuses in props.rpg.",
            order: 50,
            actions: "",
            hooks: vec![
                HookDef { name: "init", doc: "Initializes props.rpg with configured start_level, attributes, and derived stats for actor if uninitialized.", args: ACTOR_SCHEMA },
                HookDef { name: "xp", doc: "Grants checked integer XP to actor (supports multi-level-up).", args: XP_SCHEMA },
                HookDef { name: "spend", doc: "Allocates unspent attribute points into attr for actor.", args: SPEND_SCHEMA },
                HookDef { name: "equip", doc: "Equips item into its slot (verifying props.inventory when inventarium is present), or unequips if item is null.", args: EQUIP_SCHEMA },
                HookDef { name: "unequip", doc: "Unequips whatever item currently occupies slot on actor.", args: UNEQUIP_SCHEMA },
                HookDef { name: "perk", doc: "Unlocks perk for actor (verifying level, cost, prerequisites, and attr_req) and emits facultas_learn if applicable.", args: PERK_SCHEMA },
                HookDef { name: "state", doc: "Reads actor's RPG progression, effective attributes, and derived stats (changes nothing).", args: ACTOR_SCHEMA },
                HookDef { name: "status", doc: "Reads the RPG catalog (and actor state if actor is given; changes nothing).", args: STATUS_SCHEMA },
            ],
        }
    }

    fn start(&self, _cx: &mut Cx) -> Result<(), SdkError> {
        Data::parse(DATA)?;
        Ok(())
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let needs_boot = cx.state("init_done")? != Value::Bool(true);
        let relevant = !cx.events().is_empty() && cx.events().iter().any(|e| watched_event(&e.name));
        if !needs_boot && !relevant {
            return Ok(());
        }
        let data = Data::parse(DATA)?;
        if needs_boot {
            // Seed configured start_level, base attributes, and derived stats for known player
            // actors on first tick so cross-module readers never observe uninitialized `Null` drift (`R2-H3`).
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
        let events: Vec<_> = cx.events().iter().filter(|e| watched_event(&e.name)).take(MAX_EVENTS_PER_TICK).cloned().collect();
        for e in &events {
            // Notices are trusted only from the module their name begins with.
            if matches!(e.name.as_str(), "inventarium_changed" | "gradus_initialized" | "gradus_leveled" | "gradus_stat_changed") {
                let owner = e.name.split_once('_').map(|(m, _)| m).unwrap_or("");
                if e.from != owner {
                    cx.emit("gradus_refused", Value::map().with("event", e.name.as_str()).with("code", "forged").with("from", short(&e.from)))?;
                    continue;
                }
                if e.name == "inventarium_changed" {
                    let _ = handle_inventory_drop(cx, &data, &e.data);
                }
                continue;
            }
            if matches!(e.name.as_str(), "gradus_perk" | "gradus_unlock_perk")
                && e.data.get("free").and_then(Value::as_bool) == Some(true)
                && e.from != "fabula"
            {
                cx.emit(
                    "gradus_refused",
                    Value::map()
                        .with("event", e.name.as_str())
                        .with("code", "forged")
                        .with("from", short(&e.from))
                        .with("message", "free perk grants are only trusted from fabula"),
                )?;
                continue;
            }
            let r = match e.name.as_str() {
                "gradus_init" => handle_init(cx, &data, &e.data),
                "gradus_xp" => handle_xp(cx, &data, &e.data),
                "gradus_spend" | "gradus_spend_attr" => handle_spend(cx, &data, &e.data),
                "gradus_equip" => handle_equip(cx, &data, &e.data),
                "gradus_unequip" => handle_unequip(cx, &data, &e.data),
                "gradus_perk" | "gradus_unlock_perk" => handle_perk(cx, &data, &e.data, e.from == "fabula"),
                _ => Ok(()),
            };
            if let Err(err) = r {
                cx.emit("gradus_refused", Value::map().with("event", e.name.as_str()).with("code", err.code.as_str()).with("message", short(&err.message)))?;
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
            "xp" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_xp(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "spend" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_spend(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "equip" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_equip(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "unequip" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_unequip(cx, &data, args)?;
                state_view(cx, &data, actor)
            }
            "perk" => {
                let actor = actor_id(cx, args.get("actor"))?;
                handle_perk(cx, &data, args, true)?;
                state_view(cx, &data, actor)
            }
            "state" => {
                let actor = actor_id(cx, args.get("actor"))?;
                state_view(cx, &data, actor)
            }
            "status" => status_view(cx, &data, args.get("actor").filter(|v| !v.is_null())),
            other => Err(SdkError::new("unknown_hook", format!("gradus has no hook '{}' (it has: init, xp, spend, equip, unequip, perk, state, status)", short(other)))),
        }
    }
}

fn handle_init(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    init_actor(cx, data, actor)
}

fn init_actor(cx: &mut Cx, data: &Data, actor: Id) -> Result<(), SdkError> {
    let Some(e) = cx.entity(actor)? else { return Ok(()) };
    if !e.prop("rpg").is_null() {
        return Ok(());
    }
    let st = State::from_data(data);
    let val = st.to_value(data);
    cx.set(actor, Patch::new().props(Value::map().with("rpg", val)))?;
    cx.emit("gradus_initialized", Value::map().with("actor", actor.0))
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

fn id_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, SdkError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| specula_sdk::valid_name(s, 64))
        .ok_or_else(|| SdkError::new("invalid_field", format!("'{key}' must match [a-z][a-z0-9_]{{0,63}}")))
}

fn carried(e: &Entity, item: &str) -> u64 {
    e.prop("inventory")
        .get("slots")
        .and_then(Value::as_list)
        .unwrap_or_default()
        .iter()
        .filter(|s| s.get("item").and_then(Value::as_str) == Some(item))
        .filter_map(|s| s.get("count").and_then(Value::as_u64))
        .sum()
}

fn write_and_emit(cx: &mut Cx, data: &Data, actor: Id, st: &State, cause: &str, extra: Value) -> Result<(), SdkError> {
    let val = st.to_value(data);
    cx.set(actor, Patch::new().props(Value::map().with("rpg", val.clone())))?;
    let mut payload = Value::map()
        .with("actor", actor.0)
        .with("cause", cause)
        .with("level", st.level)
        .with("xp", st.xp)
        .with("attrs", val.get("attrs").cloned().unwrap_or_else(Value::map))
        .with("derived", val.get("derived").cloned().unwrap_or_else(Value::map));
    if let Some(m) = extra.as_map() {
        for (k, v) in m {
            payload.insert(k, v.clone());
        }
    }
    cx.emit("gradus_stat_changed", payload)
}

fn handle_xp(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let amount = args.get("amount").and_then(Value::as_i64).ok_or_else(|| SdkError::new("invalid_field", "'amount' must be an integer"))?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("rpg"), data)?;
    let out = st.grant_xp(data, amount)?;
    write_and_emit(cx, data, actor, &st, "xp", Value::map().with("xp_gained", out.new_xp - out.old_xp))?;
    if out.levels_gained > 0 {
        cx.emit(
            "gradus_leveled",
            Value::map()
                .with("actor", actor.0)
                .with("old_level", out.old_level)
                .with("new_level", out.new_level)
                .with("levels_gained", out.levels_gained)
                .with("xp", out.new_xp)
                .with("unspent_points", st.unspent_points)
                .with("unspent_perk_points", st.unspent_perk_points),
        )?;
    }
    Ok(())
}

fn handle_spend(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let attr = id_arg(args, "attr")?;
    let points = args
        .get("points")
        .or_else(|| args.get("count"))
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| SdkError::new("invalid_field", "'points' must be a positive integer"))?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("rpg"), data)?;
    st.spend_points(data, attr, points)?;
    write_and_emit(cx, data, actor, &st, "spend", Value::map().with("attr", attr).with("points", points))
}

fn handle_equip(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let slot = match args.get("slot") {
        None | Some(Value::Null) => None,
        Some(_) => Some(id_arg(args, "slot")?),
    };
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("rpg"), data)?;

    // Passing item: null (or "") unequips the named slot cleanly.
    if args.get("item").is_none_or(|v| v.is_null() || v.as_str() == Some("")) {
        let Some(slot) = slot else {
            return Err(SdkError::new("invalid_field", "'slot' is required when unequipping"));
        };
        let removed = st.unequip(data, slot)?;
        return write_and_emit(cx, data, actor, &st, "unequip", Value::map().with("slot", slot).with("item", removed));
    }

    let item = id_arg(args, "item")?;
    // When inventarium is loaded or the actor has props.inventory, require carrying the item.
    let inv_present = cx.find("/inventarium")?.is_some() || !e.prop("inventory").is_null();
    if inv_present && carried(&e, item) == 0 {
        return Err(SdkError::new("missing_item", format!("actor does not carry '{item}' in props.inventory")));
    }
    let (used_slot, _) = st.equip(data, slot, item)?;
    write_and_emit(cx, data, actor, &st, "equip", Value::map().with("slot", used_slot.as_str()).with("item", item))
}

fn handle_unequip(cx: &mut Cx, data: &Data, args: &Value) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let slot = id_arg(args, "slot")?;
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("rpg"), data)?;
    let removed = st.unequip(data, slot)?;
    write_and_emit(cx, data, actor, &st, "unequip", Value::map().with("slot", slot).with("item", removed))
}

fn handle_perk(cx: &mut Cx, data: &Data, args: &Value, allow_free: bool) -> Result<(), SdkError> {
    let actor = actor_id(cx, args.get("actor"))?;
    let perk = id_arg(args, "perk")?;
    let free = args.get("free").and_then(Value::as_bool).unwrap_or(false);
    if free && !allow_free {
        return Err(SdkError::new("forged", "free perk grants are only trusted from fabula"));
    }
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let mut st = State::from_value(e.prop("rpg"), data)?;
    let out = if free { st.grant_perk_free(data, perk)? } else { st.unlock_perk(data, perk)? };
    write_and_emit(cx, data, actor, &st, "perk", Value::map().with("perk", out.perk_id.as_str()))?;
    if out.newly_unlocked {
        if let Some(ab) = &out.unlocks_ability {
            cx.emit("facultas_learn", Value::map().with("caster", actor.0).with("ability", ab.as_str()))?;
        }
    }
    Ok(())
}

/// If a genuine `inventarium_changed` drops an equipped item to 0, automatically unequip it so
/// `props.rpg` never grants bonuses from an item the actor no longer carries.
fn handle_inventory_drop(cx: &mut Cx, data: &Data, ev: &Value) -> Result<(), SdkError> {
    let Some(owner) = ev.get("owner").and_then(Value::as_u64) else { return Ok(()) };
    let Some(item) = ev.get("item").and_then(Value::as_str) else { return Ok(()) };
    let count = ev.get("count").and_then(Value::as_u64).unwrap_or(0);
    if count > 0 {
        return Ok(());
    }
    let id = Id(owner);
    let Some(e) = cx.entity(id)? else { return Ok(()) };
    if e.prop("rpg").is_null() {
        return Ok(());
    }
    let mut st = State::from_value(e.prop("rpg"), data)?;
    let dropped_slots: Vec<String> = st.equipped.iter().filter(|(_, it)| it.as_str() == item).map(|(s, _)| s.clone()).collect();
    if dropped_slots.is_empty() {
        return Ok(());
    }
    for slot in &dropped_slots {
        st.equipped.remove(slot);
    }
    write_and_emit(cx, data, id, &st, "inventory_drop", Value::map().with("item", item))
}

fn state_view(cx: &mut Cx, data: &Data, actor: Id) -> Result<Value, SdkError> {
    let e = cx.entity(actor)?.ok_or_else(|| SdkError::new("not_found", "no actor"))?;
    let st = State::from_value(e.prop("rpg"), data)?;
    Ok(st.to_value(data))
}

fn status_view(cx: &mut Cx, data: &Data, actor: Option<&Value>) -> Result<Value, SdkError> {
    let xp_curve: Vec<Value> = data.xp_curve.iter().map(|&x| Value::from(x)).collect();
    let attrs: Vec<Value> = data.attributes.keys().map(|k| Value::from(k.as_str())).collect();
    let derived: Vec<Value> = data.derived.keys().map(|k| Value::from(k.as_str())).collect();
    let perks: Vec<Value> = data.perks.keys().map(|k| Value::from(k.as_str())).collect();
    let slots: Vec<Value> = data.equipment_slots.keys().map(|k| Value::from(k.as_str())).collect();
    let mut out = Value::map()
        .with("format", FORMAT_STR)
        .with("max_level", data.max_level)
        .with("start_level", data.start_level)
        .with("xp_curve", xp_curve)
        .with("attributes", attrs)
        .with("derived", derived)
        .with("perks", perks)
        .with("equipment_slots", slots);
    if let Some(a) = actor {
        let id = actor_id(cx, Some(a))?;
        out.insert("actor", state_view(cx, data, id)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
