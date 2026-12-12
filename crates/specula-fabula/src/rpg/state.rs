//! Deterministic runtime RPG progression state (`props.rpg` single source of truth).
//!
//! Handles checked XP grants with multi-level-up and unspent point awards, attribute point
//! allocation, equipment slots, perk prerequisite/cost validation, effective attributes, and
//! topologically ordered derived-stat evaluation using pure integer arithmetic.

use super::{Rpg, MAX_XP};
use crate::report::clamp_i64;
use specula_core::hash::StableHasher;
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Structured runtime error returned by [`RpgState`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpgError {
    pub code: &'static str,
    pub message: String,
}

impl RpgError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> RpgError {
        RpgError { code, message: message.into() }
    }
}

impl fmt::Display for RpgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for RpgError {}

/// Outcome of calling [`RpgState::grant_xp`].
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

/// Outcome of unlocking a perk via [`RpgState::unlock_perk`] or [`RpgState::grant_perk_free`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerkOutcome {
    pub perk_id: String,
    pub cost_paid: i32,
    pub unlocks_ability: Option<String>,
}

/// Deterministic runtime RPG character state (`props.rpg`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RpgState {
    pub level: i32,
    pub xp: i64,
    pub unspent_points: i32,
    pub unspent_perk_points: i32,
    pub spent: BTreeMap<String, i32>,
    pub perks: BTreeSet<String>,
    /// Slot id -> equipped item id.
    pub equipped: BTreeMap<String, String>,
}

impl RpgState {
    /// Initializes a fresh actor at `rpg.start_level` with `xp = xp_curve[start_level - 1]`.
    pub fn from_def(rpg: &Rpg) -> RpgState {
        let level = rpg.start_level.clamp(1, rpg.max_level.max(1));
        let xp = rpg.xp_curve.get((level - 1) as usize).copied().unwrap_or(0);
        RpgState {
            level,
            xp,
            unspent_points: 0,
            unspent_perk_points: 0,
            spent: BTreeMap::new(),
            perks: BTreeSet::new(),
            equipped: BTreeMap::new(),
        }
    }

    /// Grants `amount` XP with overflow checking, multi-level-up, and unspent point awards.
    ///
    /// Rejects negative XP (`negative_xp`) and true `i64` overflow (`xp_overflow`); finite totals
    /// above the max-level threshold clamp cleanly to `xp_curve[max_level - 1]`.
    pub fn grant_xp(&mut self, rpg: &Rpg, amount: i64) -> Result<XpOutcome, RpgError> {
        if amount < 0 {
            return Err(RpgError::new("negative_xp", format!("XP grant ({amount}) cannot be negative")));
        }
        let added = self
            .xp
            .checked_add(amount)
            .ok_or_else(|| RpgError::new("xp_overflow", format!("adding {amount} XP to {} overflows 64-bit integer limits", self.xp)))?;
        let cap = rpg.max_xp_cap().min(MAX_XP);
        let old_xp = self.xp;
        let old_level = self.level;
        let new_xp = added.min(cap).max(old_xp);
        let new_level = rpg.level_for_xp(new_xp).max(old_level);
        let levels_gained = new_level.saturating_sub(old_level);
        let points_awarded = levels_gained.saturating_mul(rpg.points_per_level);
        let perk_points_awarded = levels_gained.saturating_mul(rpg.perk_points_per_level);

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

    /// Allocates `count` unspent attribute points into `attr` and returns the new effective value.
    pub fn spend_points(&mut self, rpg: &Rpg, attr: &str, count: i32) -> Result<i32, RpgError> {
        if count <= 0 {
            return Err(RpgError::new("bad_amount", format!("attribute point spend ({count}) must be positive")));
        }
        if !rpg.attributes.contains_key(attr) {
            return Err(RpgError::new("unknown_attribute", format!("unknown RPG attribute \"{attr}\"")));
        }
        if self.unspent_points < count {
            return Err(RpgError::new(
                "insufficient_points",
                format!("need {count} attribute point(s), only {} available", self.unspent_points),
            ));
        }
        let cur = self.spent.get(attr).copied().unwrap_or(0);
        let next = cur.checked_add(count).ok_or_else(|| RpgError::new("overflow", "spent attribute points overflowed"))?;
        self.unspent_points -= count;
        self.spent.insert(attr.to_owned(), next);
        Ok(self.effective_attr(rpg, attr).unwrap_or(0))
    }

    /// Equips `item_id` (declared in `rpg.equipment_bonuses`) into its slot after checking level
    /// and slot validity. Returns the previously equipped item in that slot, if any.
    pub fn equip(&mut self, rpg: &Rpg, item_id: &str) -> Result<Option<String>, RpgError> {
        let Some(eq) = rpg.equipment_bonuses.get(item_id) else {
            return Err(RpgError::new("unknown_equipment", format!("unknown equipment item \"{item_id}\"")));
        };
        if !rpg.equipment_slots.contains_key(&eq.slot) {
            return Err(RpgError::new("unknown_slot", format!("equipment slot \"{}\" is not declared", eq.slot)));
        }
        if self.level < eq.min_level {
            return Err(RpgError::new(
                "level_too_low",
                format!("item \"{item_id}\" requires level {}, character is level {}", eq.min_level, self.level),
            ));
        }
        Ok(self.equipped.insert(eq.slot.clone(), item_id.to_owned()))
    }

    /// Unequips whatever item currently occupies `slot`, returning its item id if present.
    pub fn unequip(&mut self, rpg: &Rpg, slot: &str) -> Result<Option<String>, RpgError> {
        if !rpg.equipment_slots.contains_key(slot) {
            return Err(RpgError::new("unknown_slot", format!("equipment slot \"{slot}\" is not declared")));
        }
        Ok(self.equipped.remove(slot))
    }

    /// Unlocks `perk_id` after verifying level, perk-point cost, prerequisites, and attribute
    /// requirements.
    pub fn unlock_perk(&mut self, rpg: &Rpg, perk_id: &str) -> Result<PerkOutcome, RpgError> {
        let Some(perk) = rpg.perks.get(perk_id) else {
            return Err(RpgError::new("unknown_perk", format!("unknown perk \"{perk_id}\"")));
        };
        if self.perks.contains(perk_id) {
            return Err(RpgError::new("already_unlocked", format!("perk \"{perk_id}\" is already unlocked")));
        }
        if self.level < perk.min_level {
            return Err(RpgError::new(
                "level_too_low",
                format!("perk \"{perk_id}\" requires level {}, character is level {}", perk.min_level, self.level),
            ));
        }
        if self.unspent_perk_points < perk.cost {
            return Err(RpgError::new(
                "insufficient_perk_points",
                format!("perk \"{perk_id}\" costs {} perk point(s), only {} available", perk.cost, self.unspent_perk_points),
            ));
        }
        for req in &perk.requires {
            if !self.perks.contains(req) {
                return Err(RpgError::new(
                    "missing_prerequisite",
                    format!("perk \"{perk_id}\" requires prerequisite perk \"{req}\""),
                ));
            }
        }
        for (attr, &req_val) in &perk.attr_req {
            let have = self.effective_attr(rpg, attr).unwrap_or(i32::MIN);
            if have < req_val {
                return Err(RpgError::new(
                    "attr_req_not_met",
                    format!("perk \"{perk_id}\" requires {attr} >= {req_val}, current value is {have}"),
                ));
            }
        }
        self.unspent_perk_points -= perk.cost;
        self.perks.insert(perk_id.to_owned());
        Ok(PerkOutcome {
            perk_id: perk_id.to_owned(),
            cost_paid: perk.cost,
            unlocks_ability: perk.unlocks_ability.clone(),
        })
    }

    /// Grants `perk_id` directly from a story effect (`perk_unlock`) without spending perk points.
    pub fn grant_perk_free(&mut self, rpg: &Rpg, perk_id: &str) -> Result<PerkOutcome, RpgError> {
        let Some(perk) = rpg.perks.get(perk_id) else {
            return Err(RpgError::new("unknown_perk", format!("unknown perk \"{perk_id}\"")));
        };
        self.perks.insert(perk_id.to_owned());
        Ok(PerkOutcome {
            perk_id: perk_id.to_owned(),
            cost_paid: 0,
            unlocks_ability: perk.unlocks_ability.clone(),
        })
    }

    /// Computes the effective value of base attribute `attr`:
    /// `clamp(base + spent + (level - start_level) * per_level + perk_bonuses + equip_bonuses, min, max)`.
    pub fn effective_attr(&self, rpg: &Rpg, attr: &str) -> Option<i32> {
        let def = rpg.attributes.get(attr)?;
        let levels_gained = i64::from((self.level - rpg.start_level).max(0));
        let spent = i64::from(self.spent.get(attr).copied().unwrap_or(0));
        let perk_bonus: i64 = self
            .perks
            .iter()
            .filter_map(|p| rpg.perks.get(p))
            .filter_map(|p| p.bonuses.get(attr))
            .map(|&v| i64::from(v))
            .sum();
        let equip_bonus: i64 = self
            .equipped
            .values()
            .filter_map(|item| rpg.equipment_bonuses.get(item))
            .filter_map(|e| e.bonuses.get(attr))
            .map(|&v| i64::from(v))
            .sum();
        let total = i64::from(def.base)
            .saturating_add(spent)
            .saturating_add(levels_gained.saturating_mul(i64::from(def.per_level)))
            .saturating_add(perk_bonus)
            .saturating_add(equip_bonus);
        Some(clamp_i64(total, i64::from(def.min), i64::from(def.max)) as i32)
    }

    /// Evaluates every derived stat in deterministic topological order, applying perk and
    /// equipment bonuses additively after expression evaluation and before `[min, max]` clamping.
    pub fn eval_all_derived(&self, rpg: &Rpg) -> Result<BTreeMap<String, i32>, RpgError> {
        let order = rpg.derived_topo_order().map_err(|cycle| {
            RpgError::new("derived_cycle", format!("cannot evaluate cyclic derived stats: {}", cycle.join(" -> ")))
        })?;
        let mut out: BTreeMap<String, i32> = BTreeMap::new();
        for id in order {
            let Some(def) = rpg.derived.get(id) else { continue };
            let raw = def
                .expr
                .eval(&|name| {
                    if name == "level" {
                        Some(i64::from(self.level))
                    } else if let Some(v) = self.effective_attr(rpg, name) {
                        Some(i64::from(v))
                    } else {
                        out.get(name).copied().map(i64::from)
                    }
                })
                .map_err(|code| RpgError::new(code, format!("failed evaluating derived stat \"{id}\": {code}")))?;
            let perk_bonus: i64 = self
                .perks
                .iter()
                .filter_map(|p| rpg.perks.get(p))
                .filter_map(|p| p.bonuses.get(id))
                .map(|&v| i64::from(v))
                .sum();
            let equip_bonus: i64 = self
                .equipped
                .values()
                .filter_map(|item| rpg.equipment_bonuses.get(item))
                .filter_map(|e| e.bonuses.get(id))
                .map(|&v| i64::from(v))
                .sum();
            let combined = raw.saturating_add(perk_bonus).saturating_add(equip_bonus);
            let lo = i64::from(def.min.unwrap_or(i32::MIN));
            let hi = i64::from(def.max.unwrap_or(i32::MAX));
            out.insert(id.to_owned(), clamp_i64(combined, lo, hi) as i32);
        }
        Ok(out)
    }

    /// Evaluates one derived stat by id.
    pub fn eval_derived(&self, rpg: &Rpg, stat: &str) -> Result<i32, RpgError> {
        if !rpg.derived.contains_key(stat) {
            return Err(RpgError::new("unknown_stat", format!("unknown derived stat \"{stat}\"")));
        }
        let all = self.eval_all_derived(rpg)?;
        all.get(stat).copied().ok_or_else(|| RpgError::new("unknown_stat", format!("unknown derived stat \"{stat}\"")))
    }

    /// Resolves either an effective base attribute or an evaluated derived stat.
    pub fn effective_stat(&self, rpg: &Rpg, stat: &str) -> Option<i32> {
        if rpg.attributes.contains_key(stat) {
            self.effective_attr(rpg, stat)
        } else if rpg.derived.contains_key(stat) {
            self.eval_derived(rpg, stat).ok()
        } else {
            None
        }
    }

    /// Serializes to the `props.rpg` world-state shape (`format: 1`, `level`, `xp`, points,
    /// `spent`, `perks`, `equipped`, `attrs`, `derived`).
    pub fn to_json(&self, rpg: &Rpg) -> Json {
        let spent = Json::obj(self.spent.iter().map(|(k, &v)| (k.as_str(), Json::from(v))));
        let perks = Json::arr(self.perks.iter().map(|p| Json::from(p.as_str())));
        let equipped = Json::obj(self.equipped.iter().map(|(k, v)| (k.as_str(), Json::from(v.as_str()))));
        let attrs = Json::obj(
            rpg.attributes
                .keys()
                .filter_map(|k| self.effective_attr(rpg, k).map(|v| (k.as_str(), Json::from(v)))),
        );
        let derived_map = self.eval_all_derived(rpg).unwrap_or_default();
        let derived = Json::obj(derived_map.iter().map(|(k, &v)| (k.as_str(), Json::from(v))));
        Json::obj([
            ("format", Json::from(1i32)),
            ("level", Json::from(self.level)),
            ("xp", Json::from(self.xp)),
            ("unspent_points", Json::from(self.unspent_points)),
            ("unspent_perk_points", Json::from(self.unspent_perk_points)),
            ("spent", spent),
            ("perks", perks),
            ("equipped", equipped),
            ("attrs", attrs),
            ("derived", derived),
        ])
    }

    /// Feeds the canonical character progression state into a deterministic [`StableHasher`].
    pub fn hash_state(&self, rpg: &Rpg, h: &mut StableHasher) {
        h.write_i64(i64::from(self.level));
        h.write_i64(self.xp);
        h.write_i64(i64::from(self.unspent_points));
        h.write_i64(i64::from(self.unspent_perk_points));
        h.write_u64(self.spent.len() as u64);
        for (k, &v) in &self.spent {
            h.write_str(k);
            h.write_i64(i64::from(v));
        }
        h.write_u64(self.perks.len() as u64);
        for p in &self.perks {
            h.write_str(p);
        }
        h.write_u64(self.equipped.len() as u64);
        for (k, v) in &self.equipped {
            h.write_str(k);
            h.write_str(v);
        }
        let derived = self.eval_all_derived(rpg).unwrap_or_default();
        h.write_u64(derived.len() as u64);
        for (k, &v) in &derived {
            h.write_str(k);
            h.write_i64(i64::from(v));
        }
    }
}
