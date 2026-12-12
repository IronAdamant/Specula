//! Deterministic runtime RPG progression state (`props.rpg` single source of truth).
//!
//! Pure checked integer arithmetic for XP curves, multi-level-up point awards, attribute spending,
//! equipment slot bonuses, perk unlocks, effective attributes, and topologically evaluated derived
//! stats.

use crate::data::{Data, MAX_ATTRIBUTES, MAX_PERKS, MAX_SLOTS};
use specula_sdk::{SdkError, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: i64 = 1;

/// Outcome of calling [`State::grant_xp`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XpOutcome {
    pub old_xp: i64,
    pub new_xp: i64,
    pub old_level: i32,
    pub new_level: i32,
    pub levels_gained: i32,
    pub points_awarded: i32,
    pub perk_points_awarded: i32,
}

/// Outcome of unlocking a perk via [`State::unlock_perk`] or [`State::grant_perk_free`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerkOutcome {
    pub perk_id: String,
    pub cost_paid: i32,
    pub newly_unlocked: bool,
    pub unlocks_ability: Option<String>,
}

/// An actor's RPG character state, persisted in `props.rpg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub level: i32,
    pub xp: i64,
    pub unspent_points: i32,
    pub unspent_perk_points: i32,
    pub spent: BTreeMap<String, i32>,
    pub perks: BTreeSet<String>,
    pub equipped: BTreeMap<String, String>,
}

impl State {
    pub fn from_data(data: &Data) -> State {
        let level = data.start_level.clamp(1, data.max_level.max(1));
        let xp = data.xp_curve.get((level - 1) as usize).copied().unwrap_or(0);
        State {
            level,
            xp,
            unspent_points: 0,
            unspent_perk_points: 0,
            spent: BTreeMap::new(),
            perks: BTreeSet::new(),
            equipped: BTreeMap::new(),
        }
    }

    pub fn from_value(v: &Value, data: &Data) -> Result<State, SdkError> {
        if v.is_null() {
            return Ok(State::from_data(data));
        }
        let bad = |w: &str| SdkError::new("bad_rpg", format!("props.rpg: {w}"));
        if v.get("format").and_then(Value::as_i64) != Some(FORMAT) {
            return Err(bad(&format!("format must be {FORMAT}")));
        }
        let base = State::from_data(data);
        let level = v
            .get("level")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|&l| (1..=data.max_level).contains(&l))
            .unwrap_or(base.level);
        let xp = v.get("xp").and_then(Value::as_i64).filter(|&x| x >= 0).unwrap_or(base.xp).min(data.max_xp_cap());
        let unspent_points = v.get("unspent_points").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()).filter(|&n| n >= 0).unwrap_or(0);
        let unspent_perk_points = v.get("unspent_perk_points").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()).filter(|&n| n >= 0).unwrap_or(0);

        let mut spent = BTreeMap::new();
        if let Some(m) = v.get("spent").and_then(Value::as_map) {
            if m.len() > MAX_ATTRIBUTES {
                return Err(bad("too many spent entries"));
            }
            for (k, val) in m {
                let n = val.as_i64().and_then(|x| i32::try_from(x).ok()).filter(|&x| x >= 0).ok_or_else(|| bad(&format!("spent.{k} must be a non-negative integer")))?;
                if n > 0 {
                    spent.insert(k.clone(), n);
                }
            }
        }
        let mut perks = BTreeSet::new();
        if let Some(list) = v.get("perks").and_then(Value::as_list) {
            if list.len() > MAX_PERKS {
                return Err(bad("too many perks"));
            }
            for item in list {
                if let Some(p) = item.as_str() {
                    perks.insert(p.to_owned());
                }
            }
        }
        let mut equipped = BTreeMap::new();
        if let Some(m) = v.get("equipped").and_then(Value::as_map) {
            if m.len() > MAX_SLOTS {
                return Err(bad("too many equipped slots"));
            }
            for (slot, item) in m {
                if let Some(s) = item.as_str() {
                    equipped.insert(slot.clone(), s.to_owned());
                }
            }
        }
        Ok(State { level, xp, unspent_points, unspent_perk_points, spent, perks, equipped })
    }

    /// Serializes to `props.rpg` (`format: 1`, `level`, `xp`, `unspent_points`,
    /// `unspent_perk_points`, `base_attrs`, `spent`, `attrs`, `derived`, `equipped`, `perks`).
    pub fn to_value(&self, data: &Data) -> Value {
        let mut base_attrs = Value::map();
        let mut attrs = Value::map();
        for k in data.attributes.keys() {
            if let Some(v) = self.base_attr(data, k) {
                base_attrs.insert(k, v);
            }
            if let Some(v) = self.effective_attr(data, k) {
                attrs.insert(k, v);
            }
        }
        let mut spent = Value::map();
        for (k, &v) in &self.spent {
            spent.insert(k, v);
        }
        let mut derived = Value::map();
        for (k, v) in self.eval_all_derived(data).unwrap_or_default() {
            derived.insert(&k, v);
        }
        let mut equipped = Value::map();
        for (slot, item) in &self.equipped {
            equipped.insert(slot, item.as_str());
        }
        let perks: Vec<Value> = self.perks.iter().map(|p| Value::from(p.as_str())).collect();
        Value::map()
            .with("format", FORMAT)
            .with("level", self.level)
            .with("xp", self.xp)
            .with("unspent_points", self.unspent_points)
            .with("unspent_perk_points", self.unspent_perk_points)
            .with("base_attrs", base_attrs)
            .with("spent", spent)
            .with("attrs", attrs)
            .with("derived", derived)
            .with("equipped", equipped)
            .with("perks", perks)
    }

    /// Checked integer XP grant supporting multi-level-up and clamping at max level.
    pub fn grant_xp(&mut self, data: &Data, amount: i64) -> Result<XpOutcome, SdkError> {
        if amount < 0 {
            return Err(SdkError::new("negative_xp", format!("XP amount ({amount}) cannot be negative")));
        }
        let added = self
            .xp
            .checked_add(amount)
            .ok_or_else(|| SdkError::new("xp_overflow", format!("adding {amount} XP to {} overflows i64", self.xp)))?;
        let cap = data.max_xp_cap();
        let old_xp = self.xp;
        let old_level = self.level;
        let new_xp = added.min(cap).max(old_xp);
        let new_level = data.level_for_xp(new_xp).max(old_level);
        let levels_gained = new_level.saturating_sub(old_level);
        let points_awarded = levels_gained.saturating_mul(data.points_per_level);
        let perk_points_awarded = levels_gained.saturating_mul(data.perk_points_per_level);

        self.xp = new_xp;
        self.level = new_level;
        self.unspent_points = self.unspent_points.saturating_add(points_awarded);
        self.unspent_perk_points = self.unspent_perk_points.saturating_add(perk_points_awarded);

        Ok(XpOutcome {
            old_xp,
            new_xp,
            old_level,
            new_level,
            levels_gained,
            points_awarded,
            perk_points_awarded,
        })
    }

    pub fn spend_points(&mut self, data: &Data, attr: &str, count: i32) -> Result<i32, SdkError> {
        if count <= 0 {
            return Err(SdkError::new("bad_amount", format!("points ({count}) must be positive")));
        }
        if !data.attributes.contains_key(attr) {
            return Err(SdkError::new("unknown_attribute", format!("unknown RPG attribute '{attr}'")));
        }
        if self.unspent_points < count {
            return Err(SdkError::new("insufficient_points", format!("need {count} point(s), only {} available", self.unspent_points)));
        }
        let cur = self.spent.get(attr).copied().unwrap_or(0);
        let next = cur.checked_add(count).ok_or_else(|| SdkError::new("overflow", "spent attribute points overflowed"))?;
        self.unspent_points -= count;
        self.spent.insert(attr.to_owned(), next);
        Ok(self.effective_attr(data, attr).unwrap_or(0))
    }

    pub fn equip(&mut self, data: &Data, slot: Option<&str>, item: &str) -> Result<(String, Option<String>), SdkError> {
        let Some(eq) = data.equipment_bonuses.get(item) else {
            return Err(SdkError::new("unknown_equipment", format!("unknown equipment item '{item}'")));
        };
        if let Some(expected) = slot {
            if expected != eq.slot {
                return Err(SdkError::new("wrong_slot", format!("item '{item}' belongs in slot '{}', not '{expected}'", eq.slot)));
            }
        }
        if !data.equipment_slots.contains_key(&eq.slot) {
            return Err(SdkError::new("unknown_slot", format!("equipment slot '{}' is not declared", eq.slot)));
        }
        if self.level < eq.min_level {
            return Err(SdkError::new("level_too_low", format!("item '{item}' requires level {}, character is level {}", eq.min_level, self.level)));
        }
        let prev = self.equipped.insert(eq.slot.clone(), item.to_owned());
        Ok((eq.slot.clone(), prev))
    }

    pub fn unequip(&mut self, data: &Data, slot: &str) -> Result<Option<String>, SdkError> {
        if !data.equipment_slots.contains_key(slot) {
            return Err(SdkError::new("unknown_slot", format!("equipment slot '{slot}' is not declared")));
        }
        Ok(self.equipped.remove(slot))
    }

    pub fn unlock_perk(&mut self, data: &Data, perk_id: &str) -> Result<PerkOutcome, SdkError> {
        let Some(perk) = data.perks.get(perk_id) else {
            return Err(SdkError::new("unknown_perk", format!("unknown perk '{perk_id}'")));
        };
        if self.perks.contains(perk_id) {
            return Err(SdkError::new("already_unlocked", format!("perk '{perk_id}' is already unlocked")));
        }
        if self.level < perk.min_level {
            return Err(SdkError::new("level_too_low", format!("perk '{perk_id}' requires level {}, character is level {}", perk.min_level, self.level)));
        }
        if self.unspent_perk_points < perk.cost {
            return Err(SdkError::new("insufficient_perk_points", format!("perk '{perk_id}' costs {} perk point(s), only {} available", perk.cost, self.unspent_perk_points)));
        }
        for req in &perk.requires {
            if !self.perks.contains(req) {
                return Err(SdkError::new("missing_prerequisite", format!("perk '{perk_id}' requires perk '{req}'")));
            }
        }
        for (attr, &req_val) in &perk.attr_req {
            let have = self.effective_attr(data, attr).unwrap_or(i32::MIN);
            if have < req_val {
                return Err(SdkError::new("attr_req_not_met", format!("perk '{perk_id}' requires {attr} >= {req_val}, current is {have}")));
            }
        }
        self.unspent_perk_points -= perk.cost;
        self.perks.insert(perk_id.to_owned());
        Ok(PerkOutcome {
            perk_id: perk_id.to_owned(),
            cost_paid: perk.cost,
            newly_unlocked: true,
            unlocks_ability: perk.unlocks_ability.clone(),
        })
    }

    pub fn grant_perk_free(&mut self, data: &Data, perk_id: &str) -> Result<PerkOutcome, SdkError> {
        let Some(perk) = data.perks.get(perk_id) else {
            return Err(SdkError::new("unknown_perk", format!("unknown perk '{perk_id}'")));
        };
        let newly_unlocked = self.perks.insert(perk_id.to_owned());
        Ok(PerkOutcome {
            perk_id: perk_id.to_owned(),
            cost_paid: 0,
            newly_unlocked,
            unlocks_ability: perk.unlocks_ability.clone(),
        })
    }

    /// Base attribute before perk and equipment bonuses (`base + spent + (level - start_level) * per_level`).
    pub fn base_attr(&self, data: &Data, attr: &str) -> Option<i32> {
        let def = data.attributes.get(attr)?;
        let levels_gained = i64::from((self.level - data.start_level).max(0));
        let spent = i64::from(self.spent.get(attr).copied().unwrap_or(0));
        let total = i64::from(def.base)
            .saturating_add(spent)
            .saturating_add(levels_gained.saturating_mul(i64::from(def.per_level)));
        Some(total.clamp(i64::from(def.min), i64::from(def.max)) as i32)
    }

    /// Effective attribute including perk and equipment bonuses, clamped to `[min, max]`.
    pub fn effective_attr(&self, data: &Data, attr: &str) -> Option<i32> {
        let def = data.attributes.get(attr)?;
        let levels_gained = i64::from((self.level - data.start_level).max(0));
        let spent = i64::from(self.spent.get(attr).copied().unwrap_or(0));
        let perk_bonus: i64 = self
            .perks
            .iter()
            .filter_map(|p| data.perks.get(p))
            .filter_map(|p| p.bonuses.get(attr))
            .map(|&v| i64::from(v))
            .sum();
        let equip_bonus: i64 = self
            .equipped
            .values()
            .filter_map(|item| data.equipment_bonuses.get(item))
            .filter_map(|e| e.bonuses.get(attr))
            .map(|&v| i64::from(v))
            .sum();
        let total = i64::from(def.base)
            .saturating_add(spent)
            .saturating_add(levels_gained.saturating_mul(i64::from(def.per_level)))
            .saturating_add(perk_bonus)
            .saturating_add(equip_bonus);
        Some(total.clamp(i64::from(def.min), i64::from(def.max)) as i32)
    }

    /// Evaluates every derived stat in topological order with additive perk and equipment bonuses.
    pub fn eval_all_derived(&self, data: &Data) -> Result<BTreeMap<String, i32>, SdkError> {
        let mut out: BTreeMap<String, i32> = BTreeMap::new();
        for id in &data.derived_order {
            let Some(def) = data.derived.get(id) else { continue };
            let raw = def
                .expr
                .eval(&|name| {
                    if name == "level" {
                        Some(i64::from(self.level))
                    } else if let Some(v) = self.effective_attr(data, name) {
                        Some(i64::from(v))
                    } else {
                        out.get(name).copied().map(i64::from)
                    }
                })
                .map_err(|code| SdkError::new(code, format!("failed evaluating derived stat '{id}': {code}")))?;
            let perk_bonus: i64 = self
                .perks
                .iter()
                .filter_map(|p| data.perks.get(p))
                .filter_map(|p| p.bonuses.get(id))
                .map(|&v| i64::from(v))
                .sum();
            let equip_bonus: i64 = self
                .equipped
                .values()
                .filter_map(|item| data.equipment_bonuses.get(item))
                .filter_map(|e| e.bonuses.get(id))
                .map(|&v| i64::from(v))
                .sum();
            let combined = raw.saturating_add(perk_bonus).saturating_add(equip_bonus);
            let lo = i64::from(def.min.unwrap_or(i32::MIN));
            let hi = i64::from(def.max.unwrap_or(i32::MAX));
            out.insert(id.clone(), combined.clamp(lo.min(hi), lo.max(hi)) as i32);
        }
        Ok(out)
    }
}
