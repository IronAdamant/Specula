//! Schema parser and validator for `rpg.json` (`specula.rpg.v1`).
//!
//! Keeps exact schema, cap, cycle-freedom, and checked-interval overflow parity with
//! `specula-fabula`'s RPG schema using only `specula-sdk`.

use crate::expr::{parse_expr, Expr, Interval, MAX_EXPR_NODES};
use specula_sdk::{SdkError, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const FORMAT_STR: &str = "specula.rpg.v1";
pub const MAX_LEVEL: i32 = 999;
pub const MAX_XP: i64 = 1_000_000_000_000;
pub const MAX_ATTRIBUTES: usize = 32;
pub const MAX_DERIVED: usize = 64;
pub const MAX_PERKS: usize = 128;
pub const MAX_PERK_REQS: usize = 8;
pub const MAX_SLOTS: usize = 16;
pub const MAX_EQUIP_ITEMS: usize = 256;
pub const ALLOWED_SCALES: [i32; 4] = [1, 10, 100, 1000];
pub const MAX_KEY_LEN: usize = 96;
pub const MAX_TEXT_BYTES: usize = 1024;

pub(crate) fn bad(at: &str, what: &str) -> SdkError {
    SdkError::new("bad_data", format!("rpg.json: {at} {what}"))
}

fn valid_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_KEY_LEN
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'_' | b'.' | b'-'))
}

fn has_hidden_chars(s: &str) -> bool {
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

fn parse_i32(v: Option<&Value>, at: &str, min: i32, max: i32) -> Result<i32, SdkError> {
    let raw = v.and_then(Value::as_i64).ok_or_else(|| bad(at, &format!("must be an integer in {min}..={max}")))?;
    let val = i32::try_from(raw).map_err(|_| bad(at, &format!("must be in {min}..={max}")))?;
    if !(min..=max).contains(&val) {
        return Err(bad(at, &format!("must be in {min}..={max}")));
    }
    Ok(val)
}

fn opt_i32(v: Option<&Value>, at: &str, min: i32, max: i32, default: i32) -> Result<i32, SdkError> {
    match v {
        None | Some(Value::Null) => Ok(default),
        Some(x) => parse_i32(Some(x), at, min, max),
    }
}

fn opt_id(v: Option<&Value>, at: &str) -> Result<Option<String>, SdkError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_str().filter(|s| specula_sdk::valid_name(s, 64)).map(|s| Some(s.to_owned())).ok_or_else(|| bad(at, "must match [a-z][a-z0-9_]{0,63}")),
    }
}

/// Localisable label `{key, text}`.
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
pub struct AttributeDef {
    pub name: Line,
    pub base: i32,
    pub min: i32,
    pub max: i32,
    pub per_level: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedDef {
    pub name: Line,
    pub expr: Expr,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub scale: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerkDef {
    pub name: Line,
    pub description: Line,
    pub min_level: i32,
    pub cost: i32,
    pub requires: Vec<String>,
    pub attr_req: BTreeMap<String, i32>,
    pub bonuses: BTreeMap<String, i32>,
    pub unlocks_ability: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipBonus {
    pub slot: String,
    pub min_level: i32,
    pub bonuses: BTreeMap<String, i32>,
}

/// Parsed and validated `specula.rpg.v1` data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub max_level: i32,
    pub start_level: i32,
    pub xp_curve: Vec<i64>,
    pub points_per_level: i32,
    pub perk_points_per_level: i32,
    pub attributes: BTreeMap<String, AttributeDef>,
    pub derived: BTreeMap<String, DerivedDef>,
    pub derived_order: Vec<String>,
    pub perks: BTreeMap<String, PerkDef>,
    pub equipment_slots: BTreeMap<String, Line>,
    pub equipment_bonuses: BTreeMap<String, EquipBonus>,
}

impl Data {
    pub fn parse(text: &str) -> Result<Data, SdkError> {
        let v = Value::parse_json(text)?;
        let root = v.as_map().ok_or_else(|| bad("", "must be a JSON object"))?;
        check_keys(
            root,
            "",
            &["format", "max_level", "start_level", "xp_curve", "points_per_level", "perk_points_per_level", "attributes", "derived", "perks", "equipment_slots", "equipment_bonuses"],
        )?;
        if root.get("format").and_then(Value::as_str) != Some(FORMAT_STR) {
            return Err(bad("format", &format!("must be \"{FORMAT_STR}\"")));
        }
        let max_level = parse_i32(root.get("max_level"), "max_level", 1, MAX_LEVEL)?;
        let start_level = opt_i32(root.get("start_level"), "start_level", 1, max_level, 1)?;
        let xp_curve = parse_xp_curve(root.get("xp_curve"), max_level as usize)?;
        let points_per_level = opt_i32(root.get("points_per_level"), "points_per_level", 0, 100, 0)?;
        let perk_points_per_level = opt_i32(root.get("perk_points_per_level"), "perk_points_per_level", 0, 10, 0)?;
        let attributes = parse_attributes(root.get("attributes"))?;
        let derived = parse_derived(root.get("derived"), &attributes)?;
        let perks = parse_perks(root.get("perks"), max_level)?;
        let equipment_slots = parse_slots(root.get("equipment_slots"))?;
        let equipment_bonuses = parse_equip_bonuses(root.get("equipment_bonuses"), max_level)?;

        let mut data = Data {
            max_level,
            start_level,
            xp_curve,
            points_per_level,
            perk_points_per_level,
            attributes,
            derived,
            derived_order: Vec::new(),
            perks,
            equipment_slots,
            equipment_bonuses,
        };
        data.validate()?;
        Ok(data)
    }

    fn validate(&mut self) -> Result<(), SdkError> {
        let mut derived_deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, def) in &self.derived {
            let mut refs = BTreeSet::new();
            def.expr.vars(&mut refs);
            let mut deps = Vec::new();
            for var in refs {
                if var == "level" || self.attributes.contains_key(&var) {
                    continue;
                }
                if let Some((k, _)) = self.derived.get_key_value(var.as_str()) {
                    deps.push(k.as_str());
                } else {
                    return Err(bad(&format!("derived.{id}.expr"), &format!("references unknown stat '{var}'")));
                }
            }
            derived_deps.insert(id.as_str(), deps);
        }
        let order: Vec<String> = topo_sort(&derived_deps)
            .map_err(|cyc| bad(&format!("derived.{}", cyc[0]), &format!("circular dependency cycle ({})", cyc.join(", "))))?
            .into_iter()
            .map(str::to_owned)
            .collect();

        // Validate perk references, attribute caps, bonus targets, and acyclicity.
        let mut perk_deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, perk) in &self.perks {
            let at = format!("perks.{id}");
            let mut deps = Vec::new();
            for req in &perk.requires {
                if let Some((k, _)) = self.perks.get_key_value(req.as_str()) {
                    deps.push(k.as_str());
                } else {
                    return Err(bad(&format!("{at}.requires"), &format!("names unknown perk '{req}'")));
                }
            }
            for (attr, &req_val) in &perk.attr_req {
                match self.attributes.get(attr) {
                    None => return Err(bad(&format!("{at}.attr_req.{attr}"), &format!("names unknown attribute '{attr}'"))),
                    Some(def) if req_val > def.max => return Err(bad(&format!("{at}.attr_req.{attr}"), &format!("requires {req_val}, but '{attr}' caps at {}", def.max))),
                    Some(_) => {}
                }
            }
            for stat in perk.bonuses.keys() {
                if !self.attributes.contains_key(stat) && !self.derived.contains_key(stat) {
                    return Err(bad(&format!("{at}.bonuses.{stat}"), &format!("names unknown stat '{stat}'")));
                }
            }
            perk_deps.insert(id.as_str(), deps);
        }
        if let Err(cyc) = topo_sort(&perk_deps) {
            return Err(bad(&format!("perks.{}", cyc[0]), &format!("circular prerequisite cycle ({})", cyc.join(", "))));
        }

        // Validate equipment slots and bonus targets.
        for (item, eq) in &self.equipment_bonuses {
            let at = format!("equipment_bonuses.{item}");
            if !self.equipment_slots.contains_key(&eq.slot) {
                return Err(bad(&format!("{at}.slot"), &format!("names unknown slot '{}'", eq.slot)));
            }
            for stat in eq.bonuses.keys() {
                if !self.attributes.contains_key(stat) && !self.derived.contains_key(stat) {
                    return Err(bad(&format!("{at}.bonuses.{stat}"), &format!("names unknown stat '{stat}'")));
                }
            }
        }

        // Checked interval overflow verification over attribute and level bounds.
        {
            let mut bounds: BTreeMap<&str, Interval> = BTreeMap::new();
            bounds.insert("level", Interval::new(1, i64::from(self.max_level)));
            for (id, attr) in &self.attributes {
                bounds.insert(id.as_str(), Interval::new(i64::from(attr.min), i64::from(attr.max)));
            }
            for id in &order {
                let Some(def) = self.derived.get(id) else { continue };
                let iv = def
                    .expr
                    .eval_interval(&|k| bounds.get(k).copied())
                    .map_err(|code| bad(&format!("derived.{id}.expr"), &format!("failed safety check ({code})")))?;
                let bonus_iv = self.bonus_interval(id, self.max_level);
                let summed = iv.checked_add(bonus_iv).map_err(|_| bad(&format!("derived.{id}.expr"), "can overflow 64-bit integer limits"))?;
                bounds.insert(id.as_str(), summed.clamp_opt(def.min, def.max));
            }
        }
        self.derived_order = order;
        Ok(())
    }

    fn bonus_interval(&self, stat: &str, level: i32) -> Interval {
        let (mut lo, mut hi) = (0i64, 0i64);
        for perk in self.perks.values() {
            if perk.min_level <= level {
                if let Some(&b) = perk.bonuses.get(stat) {
                    if b < 0 {
                        lo = lo.saturating_add(i64::from(b));
                    } else {
                        hi = hi.saturating_add(i64::from(b));
                    }
                }
            }
        }
        let mut slot_lo: BTreeMap<&str, i64> = BTreeMap::new();
        let mut slot_hi: BTreeMap<&str, i64> = BTreeMap::new();
        for eq in self.equipment_bonuses.values() {
            if eq.min_level > level {
                continue;
            }
            let b = i64::from(eq.bonuses.get(stat).copied().unwrap_or(0));
            let lo_e = slot_lo.entry(eq.slot.as_str()).or_insert(0);
            *lo_e = (*lo_e).min(b);
            let hi_e = slot_hi.entry(eq.slot.as_str()).or_insert(0);
            *hi_e = (*hi_e).max(b);
        }
        lo = lo.saturating_add(slot_lo.values().copied().fold(0i64, i64::saturating_add));
        hi = hi.saturating_add(slot_hi.values().copied().fold(0i64, i64::saturating_add));
        Interval { lo, hi }
    }

    pub fn max_xp_cap(&self) -> i64 {
        self.xp_curve.last().copied().unwrap_or(0).min(MAX_XP)
    }

    pub fn level_for_xp(&self, xp: i64) -> i32 {
        let clamped = xp.max(0);
        let mut level = 1i32;
        for (idx, &threshold) in self.xp_curve.iter().enumerate() {
            if clamped >= threshold {
                level = (idx + 1) as i32;
            } else {
                break;
            }
        }
        level.clamp(1, self.max_level.max(1))
    }
}

fn topo_sort<'a>(deps: &BTreeMap<&'a str, Vec<&'a str>>) -> Result<Vec<&'a str>, Vec<&'a str>> {
    let mut indegree: BTreeMap<&'a str, usize> = BTreeMap::new();
    let mut rev: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    for (&node, edges) in deps {
        indegree.insert(node, edges.len());
        for &dep in edges {
            rev.entry(dep).or_default().push(node);
        }
    }
    let mut queue: VecDeque<&'a str> = indegree.iter().filter(|(_, &deg)| deg == 0).map(|(&n, _)| n).collect();
    let mut order = Vec::with_capacity(deps.len());
    while let Some(node) = queue.pop_front() {
        order.push(node);
        for &dependent in rev.get(node).into_iter().flatten() {
            if let Some(deg) = indegree.get_mut(dependent) {
                *deg = deg.saturating_sub(1);
                if *deg == 0 {
                    queue.push_back(dependent);
                }
            }
        }
    }
    if order.len() == deps.len() {
        Ok(order)
    } else {
        Err(indegree.into_iter().filter(|(_, deg)| *deg > 0).map(|(n, _)| n).collect())
    }
}

fn parse_xp_curve(v: Option<&Value>, max_level: usize) -> Result<Vec<i64>, SdkError> {
    let list = v.and_then(Value::as_list).ok_or_else(|| bad("xp_curve", "must be a list of strictly increasing integers"))?;
    if list.len() != max_level {
        return Err(bad("xp_curve", &format!("has {} entries, expected {max_level}", list.len())));
    }
    let mut curve = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let at = format!("xp_curve[{i}]");
        let xp = item.as_i64().filter(|n| (0..=MAX_XP).contains(n)).ok_or_else(|| bad(&at, &format!("must be an integer in 0..={MAX_XP}")))?;
        if i == 0 && xp != 0 {
            return Err(bad(&at, "level 1 threshold must be 0"));
        }
        if curve.last().is_some_and(|&prev| xp <= prev) {
            return Err(bad(&at, "must be strictly greater than the previous threshold"));
        }
        curve.push(xp);
    }
    Ok(curve)
}

fn parse_attributes(v: Option<&Value>) -> Result<BTreeMap<String, AttributeDef>, SdkError> {
    let map = v
        .and_then(Value::as_map)
        .filter(|m| !m.is_empty() && m.len() <= MAX_ATTRIBUTES)
        .ok_or_else(|| bad("attributes", &format!("must define 1..={MAX_ATTRIBUTES} attributes")))?;
    let mut out = BTreeMap::new();
    for (id, entry) in map {
        let at = format!("attributes.{id}");
        if !specula_sdk::valid_name(id, 64) || matches!(id.as_str(), "level" | "xp") {
            return Err(bad(&at, "must match [a-z][a-z0-9_]{0,63} and cannot be 'level' or 'xp'"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, &["name", "base", "min", "max", "per_level"])?;
        let name = Line::parse(m.get("name"), &format!("{at}.name"))?;
        let min = parse_i32(m.get("min"), &format!("{at}.min"), -1_000_000, 1_000_000)?;
        let max = parse_i32(m.get("max"), &format!("{at}.max"), -1_000_000, 1_000_000)?;
        if min > max {
            return Err(bad(&at, "min exceeds max"));
        }
        let base = parse_i32(m.get("base"), &format!("{at}.base"), min, max)?;
        let per_level = opt_i32(m.get("per_level"), &format!("{at}.per_level"), -10_000, 10_000, 0)?;
        out.insert(id.clone(), AttributeDef { name, base, min, max, per_level });
    }
    Ok(out)
}

fn parse_derived(v: Option<&Value>, attrs: &BTreeMap<String, AttributeDef>) -> Result<BTreeMap<String, DerivedDef>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_DERIVED).ok_or_else(|| bad("derived", &format!("must be an object of at most {MAX_DERIVED} stats")))?;
    for (id, entry) in map {
        let at = format!("derived.{id}");
        if !specula_sdk::valid_name(id, 64) || matches!(id.as_str(), "level" | "xp") || attrs.contains_key(id) {
            return Err(bad(&at, "id is invalid or collides with an attribute/built-in"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, &["name", "expr", "min", "max", "scale"])?;
        let name = Line::parse(m.get("name"), &format!("{at}.name"))?;
        let scale = match m.get("scale") {
            None | Some(Value::Null) => 1,
            Some(s) => s
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| ALLOWED_SCALES.contains(n))
                .ok_or_else(|| bad(&format!("{at}.scale"), "must be 1, 10, 100 or 1000"))?,
        };
        let min = match m.get("min") {
            None | Some(Value::Null) => None,
            Some(x) => Some(parse_i32(Some(x), &format!("{at}.min"), -1_000_000, 1_000_000)?),
        };
        let max = match m.get("max") {
            None | Some(Value::Null) => None,
            Some(x) => Some(parse_i32(Some(x), &format!("{at}.max"), -1_000_000, 1_000_000)?),
        };
        if min.zip(max).is_some_and(|(lo, hi)| lo > hi) {
            return Err(bad(&at, "min exceeds max"));
        }
        let expr_v = m.get("expr").ok_or_else(|| bad(&format!("{at}.expr"), "is required"))?;
        let mut budget = MAX_EXPR_NODES;
        let expr = parse_expr(expr_v, &format!("{at}.expr"), 0, &mut budget)?;
        out.insert(id.clone(), DerivedDef { name, expr, min, max, scale });
    }
    Ok(out)
}

fn parse_int_map(v: Option<&Value>, at: &str, max_entries: usize, range: (i32, i32)) -> Result<BTreeMap<String, i32>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= max_entries).ok_or_else(|| bad(at, &format!("must be an object of at most {max_entries} integer entries")))?;
    for (k, val) in map {
        let kat = format!("{at}.{k}");
        if !specula_sdk::valid_name(k, 64) {
            return Err(bad(&kat, "stat id must match [a-z][a-z0-9_]{0,63}"));
        }
        let n = parse_i32(Some(val), &kat, range.0, range.1)?;
        out.insert(k.clone(), n);
    }
    Ok(out)
}

fn parse_perks(v: Option<&Value>, max_level: i32) -> Result<BTreeMap<String, PerkDef>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_PERKS).ok_or_else(|| bad("perks", &format!("must be an object of at most {MAX_PERKS} perks")))?;
    for (id, entry) in map {
        let at = format!("perks.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "perk id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, &["name", "description", "min_level", "cost", "requires", "attr_req", "bonuses", "unlocks_ability"])?;
        let name = Line::parse(m.get("name"), &format!("{at}.name"))?;
        let description = Line::parse(m.get("description"), &format!("{at}.description"))?;
        let min_level = opt_i32(m.get("min_level"), &format!("{at}.min_level"), 1, max_level, 1)?;
        let cost = opt_i32(m.get("cost"), &format!("{at}.cost"), 0, 100, 1)?;
        let mut requires = Vec::new();
        if let Some(reqs) = m.get("requires").filter(|x| !x.is_null()) {
            let list = reqs.as_list().filter(|l| l.len() <= MAX_PERK_REQS).ok_or_else(|| bad(&format!("{at}.requires"), &format!("must be a list of at most {MAX_PERK_REQS} perk ids")))?;
            let mut seen = BTreeSet::new();
            for (i, r) in list.iter().enumerate() {
                let s = opt_id(Some(r), &format!("{at}.requires[{i}]"))?.ok_or_else(|| bad(&format!("{at}.requires[{i}]"), "must be a perk id"))?;
                if !seen.insert(s.clone()) {
                    return Err(bad(&format!("{at}.requires[{i}]"), &format!("lists prerequisite '{s}' twice")));
                }
                requires.push(s);
            }
        }
        let attr_req = parse_int_map(m.get("attr_req"), &format!("{at}.attr_req"), MAX_ATTRIBUTES, (-1_000_000, 1_000_000))?;
        let bonuses = parse_int_map(m.get("bonuses"), &format!("{at}.bonuses"), MAX_ATTRIBUTES + MAX_DERIVED, (-100_000, 100_000))?;
        let unlocks_ability = opt_id(m.get("unlocks_ability"), &format!("{at}.unlocks_ability"))?;
        out.insert(id.clone(), PerkDef { name, description, min_level, cost, requires, attr_req, bonuses, unlocks_ability });
    }
    Ok(out)
}

fn parse_slots(v: Option<&Value>) -> Result<BTreeMap<String, Line>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_SLOTS).ok_or_else(|| bad("equipment_slots", &format!("must be an object of at most {MAX_SLOTS} slots")))?;
    for (id, entry) in map {
        let at = format!("equipment_slots.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "slot id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be {name}"))?;
        check_keys(m, &at, &["name"])?;
        out.insert(id.clone(), Line::parse(m.get("name"), &format!("{at}.name"))?);
    }
    Ok(out)
}

fn parse_equip_bonuses(v: Option<&Value>, max_level: i32) -> Result<BTreeMap<String, EquipBonus>, SdkError> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().filter(|m| m.len() <= MAX_EQUIP_ITEMS).ok_or_else(|| bad("equipment_bonuses", &format!("must be an object of at most {MAX_EQUIP_ITEMS} items")))?;
    for (id, entry) in map {
        let at = format!("equipment_bonuses.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "equipment item id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be {slot, min_level?, bonuses}"))?;
        check_keys(m, &at, &["slot", "min_level", "bonuses"])?;
        let slot = opt_id(m.get("slot"), &format!("{at}.slot"))?.ok_or_else(|| bad(&format!("{at}.slot"), "is required"))?;
        let min_level = opt_i32(m.get("min_level"), &format!("{at}.min_level"), 1, max_level, 1)?;
        let bonuses = parse_int_map(m.get("bonuses"), &format!("{at}.bonuses"), MAX_ATTRIBUTES + MAX_DERIVED, (-100_000, 100_000))?;
        out.insert(id.clone(), EquipBonus { slot, min_level, bonuses });
    }
    Ok(out)
}
