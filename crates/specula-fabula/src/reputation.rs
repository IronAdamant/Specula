//! Reputation system (`specula.reputation.v1`, `assets/reputation.json`): factions and NPCs,
//! integer bounds, contiguous non-overlapping standing tiers, and deterministic 1-hop rational
//! integer `num/den` spillover.

use crate::report::{check_unknown_keys, clamp_i32, clamp_i64, join_path, parse_i32, parse_json_bounded, require_format, valid_id, Line, Problem, MAX_FILE_BYTES, MAX_ID_LEN};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};

mod state;
pub use state::{ReputationError, ReputationOutcome, ReputationState, StandingChange, TierChange};

pub const FORMAT: &str = "specula.reputation.v1";
pub const MAX_FACTIONS: usize = 64;
pub const MAX_NPCS: usize = 256;
pub const MAX_TIERS: usize = 16;
pub const MAX_SPILLOVER: usize = 16;
pub const MIN_BOUND: i32 = -1_000_000;
pub const MAX_BOUND: i32 = 1_000_000;
pub const MAX_DEN: i32 = 10_000;

/// Inclusive integer standing bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub min: i32,
    pub max: i32,
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds { min: -1000, max: 1000 }
    }
}

/// One named standing tier in a contiguous scale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tier {
    pub id: String,
    pub label: Line,
    pub min: i32,
    pub max: i32,
}

/// One 1-hop rational integer spillover link (`delta * num / den`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spillover {
    pub target: String,
    pub num: i32,
    pub den: i32,
}

/// A faction or NPC standing definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub id: String,
    pub name: Line,
    pub faction: Option<String>,
    pub initial: i32,
    pub bounds: Bounds,
    pub tiers: Option<Vec<Tier>>,
    pub spillover: Vec<Spillover>,
}

/// Parsed `specula.reputation.v1` definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reputation {
    pub default_bounds: Bounds,
    pub tiers: Vec<Tier>,
    pub factions: BTreeMap<String, Subject>,
    pub npcs: BTreeMap<String, Subject>,
}

impl Reputation {
    /// Parses `assets/reputation.json` with strict schema, tier, and spillover caps.
    pub fn parse(file: &str, text: &str) -> Result<Reputation, Vec<Problem>> {
        let doc = parse_json_bounded(file, text, MAX_FILE_BYTES).map_err(|p| vec![*p])?;
        let Some(root) = doc.as_object() else {
            return Err(vec![Problem::error(file, "not_an_object", "", "reputation file must be a JSON object")]);
        };
        let mut problems = check_unknown_keys(file, "", root, &["format", "default_bounds", "tiers", "factions", "npcs"]);
        if let Some(p) = require_format(file, &doc, FORMAT) {
            problems.push(p);
        }
        let default_bounds = match doc.get("default_bounds") {
            None | Some(Json::Null) => Bounds::default(),
            Some(v) => parse_bounds(file, "default_bounds", v, &mut problems).unwrap_or_default(),
        };
        let tiers = parse_tiers(file, "tiers", doc.get("tiers"), default_bounds, &mut problems);
        let factions = parse_subjects(file, doc.get("factions"), false, default_bounds, &mut problems);
        let npcs = parse_subjects(file, doc.get("npcs"), true, default_bounds, &mut problems);
        if factions.is_empty() && npcs.is_empty() {
            problems.push(Problem::error(file, "no_subjects", "", "reputation file must define at least one faction or NPC"));
        }
        for npc_id in npcs.keys() {
            if factions.contains_key(npc_id) {
                problems.push(Problem::error(
                    file,
                    "subject_collision",
                    &format!("npcs.{npc_id}"),
                    format!("NPC id \"{npc_id}\" collides with a faction of the same id"),
                ));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Reputation { default_bounds, tiers, factions, npcs })
    }

    /// Validates cross-references (spillover targets, NPC faction links, and custom tier coverage).
    pub fn validate(&self, file: &str) -> Vec<Problem> {
        let mut problems = Vec::new();
        validate_tier_coverage(file, "tiers", &self.tiers, self.default_bounds, &mut problems);
        for (id, subject) in &self.factions {
            let at = format!("factions.{id}");
            self.validate_subject(file, &at, subject, &mut problems);
        }
        for (id, subject) in &self.npcs {
            let at = format!("npcs.{id}");
            if let Some(fac) = &subject.faction {
                if !self.factions.contains_key(fac) {
                    problems.push(Problem::error(
                        file,
                        "unknown_faction",
                        &join_path(&at, "faction"),
                        format!("NPC \"{id}\" references unknown faction \"{fac}\""),
                    ));
                }
            }
            self.validate_subject(file, &at, subject, &mut problems);
        }
        problems
    }

    fn validate_subject(&self, file: &str, at: &str, subject: &Subject, problems: &mut Vec<Problem>) {
        if subject.bounds.min >= subject.bounds.max {
            problems.push(Problem::error(
                file,
                "bad_range",
                &join_path(at, "bounds"),
                format!("subject \"{}\" bounds min ({}) must be less than max ({})", subject.id, subject.bounds.min, subject.bounds.max),
            ));
        }
        if !(subject.bounds.min..=subject.bounds.max).contains(&subject.initial) {
            problems.push(Problem::error(
                file,
                "out_of_range",
                &join_path(at, "initial"),
                format!("subject \"{}\" initial standing ({}) must be in {}..={}", subject.id, subject.initial, subject.bounds.min, subject.bounds.max),
            ));
        }
        if let Some(custom) = &subject.tiers {
            validate_tier_coverage(file, &join_path(at, "tiers"), custom, subject.bounds, problems);
        } else if subject.bounds != self.default_bounds {
            problems.push(Problem::error(
                file,
                "custom_bounds_need_tiers",
                at,
                format!("subject \"{}\" overrides bounds and must also declare matching \"tiers\"", subject.id),
            ));
        }
        let mut seen_targets = BTreeSet::new();
        for (i, sp) in subject.spillover.iter().enumerate() {
            let sp_at = format!("{at}.spillover[{i}].target");
            if sp.den <= 0 || sp.den > MAX_DEN {
                problems.push(Problem::error(file, "out_of_range", &format!("{at}.spillover[{i}].den"), format!("spillover denominator ({}) must be in 1..={MAX_DEN}", sp.den)));
            } else if sp.num == 0 {
                problems.push(Problem::error(file, "zero_spillover", &format!("{at}.spillover[{i}].num"), "spillover \"num\" cannot be 0"));
            } else if sp.num.unsigned_abs() > sp.den.unsigned_abs() {
                problems.push(Problem::error(
                    file,
                    "spillover_exceeds_one",
                    &format!("{at}.spillover[{i}]"),
                    format!("spillover ratio {}/{} cannot exceed magnitude 1 (|num| must be <= den)", sp.num, sp.den),
                ));
            }
            if sp.target == subject.id {
                problems.push(Problem::error(file, "self_spillover", &sp_at, format!("subject \"{}\" cannot spill over onto itself", subject.id)));
            } else if !seen_targets.insert(sp.target.as_str()) {
                problems.push(Problem::error(file, "duplicate_spillover", &sp_at, format!("subject \"{}\" lists spillover target \"{}\" more than once", subject.id, sp.target)));
            } else if self.subject(&sp.target).is_none() {
                problems.push(Problem::error(file, "unknown_subject", &sp_at, format!("spillover target \"{}\" is not a known faction or NPC", sp.target)));
            }
        }
    }

    /// Looks up a faction or NPC by id.
    pub fn subject(&self, id: &str) -> Option<&Subject> {
        self.factions.get(id).or_else(|| self.npcs.get(id))
    }

    /// Returns all declared faction and NPC ids in deterministic sorted order.
    pub fn subject_ids(&self) -> BTreeSet<&str> {
        self.factions.keys().chain(self.npcs.keys()).map(String::as_str).collect()
    }

    /// Returns the tier scale governing `subject_id` (custom tiers if declared, else `self.tiers`).
    pub fn tiers_for(&self, subject_id: &str) -> Option<&[Tier]> {
        let subject = self.subject(subject_id)?;
        Some(subject.tiers.as_deref().unwrap_or(&self.tiers))
    }

    /// Returns `true` if `tier_id` is a valid tier on `subject_id`'s scale.
    pub fn has_tier(&self, subject_id: &str, tier_id: &str) -> bool {
        self.tiers_for(subject_id).is_some_and(|scale| scale.iter().any(|t| t.id == tier_id))
    }

    /// Resolves the standing tier for `(subject_id, score)`.
    pub fn tier_for(&self, subject_id: &str, score: i32) -> Option<&Tier> {
        let scale = self.tiers_for(subject_id)?;
        scale.iter().find(|t| (t.min..=t.max).contains(&score))
    }

    /// Builds the initial standings map for all declared factions and NPCs.
    pub fn initial_standings(&self) -> BTreeMap<String, i32> {
        let mut out = BTreeMap::new();
        for (id, s) in &self.factions {
            out.insert(id.clone(), s.initial);
        }
        for (id, s) in &self.npcs {
            out.insert(id.clone(), s.initial);
        }
        out
    }

    /// Applies a direct standing delta and its 1-hop rational integer spillover (never cascading).
    /// Returns `(subject_id, old_value, new_value)` for every subject whose value changed.
    pub fn apply_delta(&self, standings: &mut BTreeMap<String, i32>, target: &str, delta: i32) -> Vec<(String, i32, i32)> {
        let Some(subject) = self.subject(target) else { return Vec::new() };
        let mut changed = Vec::new();
        let old = standings.get(target).copied().unwrap_or(subject.initial);
        let next = clamp_i64(
            i64::from(old).saturating_add(i64::from(delta)),
            i64::from(subject.bounds.min),
            i64::from(subject.bounds.max),
        ) as i32;
        standings.insert(target.to_owned(), next);
        if next != old {
            changed.push((target.to_owned(), old, next));
        }
        // Strictly 1-hop spillover: direct targets move, their own spillover links never fire.
        for sp in &subject.spillover {
            let Some(other) = self.subject(&sp.target) else { continue };
            if sp.den == 0 {
                continue;
            }
            let spill = (i64::from(delta) * i64::from(sp.num)) / i64::from(sp.den);
            if spill == 0 {
                continue;
            }
            let prev = standings.get(&sp.target).copied().unwrap_or(other.initial);
            let updated = clamp_i64(
                i64::from(prev).saturating_add(spill),
                i64::from(other.bounds.min),
                i64::from(other.bounds.max),
            ) as i32;
            standings.insert(sp.target.clone(), updated);
            if updated != prev {
                changed.push((sp.target.clone(), prev, updated));
            }
        }
        changed
    }
}

fn parse_bounds(file: &str, at: &str, v: &Json, problems: &mut Vec<Problem>) -> Option<Bounds> {
    let Some(obj) = v.as_object() else {
        problems.push(Problem::error(file, "not_an_object", at, "bounds must be an object {min, max}"));
        return None;
    };
    problems.extend(check_unknown_keys(file, at, obj, &["min", "max"]));
    let min = parse_i32(v.get("min"), file, &join_path(at, "min"), MIN_BOUND, MAX_BOUND).map_err(|p| problems.push(*p)).ok()?;
    let max = parse_i32(v.get("max"), file, &join_path(at, "max"), MIN_BOUND, MAX_BOUND).map_err(|p| problems.push(*p)).ok()?;
    if min >= max {
        problems.push(Problem::error(file, "bad_range", at, format!("bounds \"min\" ({min}) must be strictly less than \"max\" ({max})")));
        return None;
    }
    Some(Bounds { min, max })
}

fn parse_tiers(file: &str, at: &str, v: Option<&Json>, bounds: Bounds, problems: &mut Vec<Problem>) -> Vec<Tier> {
    let Some(items) = v.and_then(Json::as_array) else {
        problems.push(Problem::error(file, "bad_tiers", at, format!("\"{at}\" must be a list of 1..={MAX_TIERS} standing tiers")));
        return Vec::new();
    };
    if items.is_empty() || items.len() > MAX_TIERS {
        problems.push(Problem::error(file, "bad_tiers", at, format!("expected 1..={MAX_TIERS} standing tiers")));
        return Vec::new();
    }
    let mut tiers = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for (i, item) in items.iter().enumerate() {
        let item_at = format!("{at}[{i}]");
        let Some(obj) = item.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &item_at, "tier must be an object {id, label, min, max}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &item_at, obj, &["id", "label", "min", "max"]));
        let id = match item.get("id").and_then(Json::as_str).filter(|s| valid_id(s, MAX_ID_LEN)) {
            Some(s) if seen.insert(s) => s.to_owned(),
            Some(s) => {
                problems.push(Problem::error(file, "duplicate_tier", &join_path(&item_at, "id"), format!("tier id \"{s}\" is listed twice")));
                continue;
            }
            None => {
                problems.push(Problem::error(file, "bad_id", &join_path(&item_at, "id"), "tier id must match [a-z][a-z0-9_]{0,63}"));
                continue;
            }
        };
        let label = match Line::parse(item.get("label"), file, &join_path(&item_at, "label")) {
            Ok(l) => l,
            Err(p) => {
                problems.push(*p);
                continue;
            }
        };
        let Ok(min) = parse_i32(item.get("min"), file, &join_path(&item_at, "min"), bounds.min, bounds.max).map_err(|p| problems.push(*p)) else { continue };
        let Ok(max) = parse_i32(item.get("max"), file, &join_path(&item_at, "max"), bounds.min, bounds.max).map_err(|p| problems.push(*p)) else { continue };
        if min > max {
            problems.push(Problem::error(file, "bad_range", &item_at, format!("tier \"{id}\" min ({min}) exceeds max ({max})")));
            continue;
        }
        tiers.push(Tier { id, label, min, max });
    }
    if tiers.len() == items.len() {
        validate_tier_coverage(file, at, &tiers, bounds, problems);
    }
    tiers
}

fn validate_tier_coverage(file: &str, at: &str, tiers: &[Tier], bounds: Bounds, problems: &mut Vec<Problem>) {
    if tiers.is_empty() {
        problems.push(Problem::error(file, "bad_tiers", at, format!("\"{at}\" must declare at least one tier covering {}..={}", bounds.min, bounds.max)));
        return;
    }
    if tiers[0].min != bounds.min {
        problems.push(Problem::error(
            file,
            "tier_gap",
            at,
            format!("first tier \"{}\" starts at {}, but standing bounds start at {}", tiers[0].id, tiers[0].min, bounds.min),
        ));
    }
    for pair in tiers.windows(2) {
        let expected_next = i64::from(pair[0].max) + 1;
        let actual_next = i64::from(pair[1].min);
        if actual_next < expected_next {
            problems.push(Problem::error(
                file,
                "tier_overlap",
                at,
                format!("tiers \"{}\" (max {}) and \"{}\" (min {}) overlap or are out of order", pair[0].id, pair[0].max, pair[1].id, pair[1].min),
            ));
        } else if actual_next > expected_next {
            problems.push(Problem::error(
                file,
                "tier_gap",
                at,
                format!("gap between tier \"{}\" (max {}) and tier \"{}\" (min {})", pair[0].id, pair[0].max, pair[1].id, pair[1].min),
            ));
        }
    }
    if let Some(last) = tiers.last() {
        if last.max != bounds.max {
            problems.push(Problem::error(
                file,
                "tier_gap",
                at,
                format!("last tier \"{}\" ends at {}, but standing bounds end at {}", last.id, last.max, bounds.max),
            ));
        }
    }
}

fn parse_subjects(
    file: &str,
    v: Option<&Json>,
    is_npc: bool,
    default_bounds: Bounds,
    problems: &mut Vec<Problem>,
) -> BTreeMap<String, Subject> {
    let (section, max_items) = if is_npc { ("npcs", MAX_NPCS) } else { ("factions", MAX_FACTIONS) };
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object() else {
        problems.push(Problem::error(file, "not_an_object", section, format!("\"{section}\" must be a JSON object")));
        return out;
    };
    if pairs.len() > max_items {
        problems.push(Problem::error(file, "too_many_subjects", section, format!("at most {max_items} entries allowed in \"{section}\"")));
        return out;
    }
    let allowed: &[&str] = if is_npc {
        &["name", "faction", "initial", "bounds", "tiers", "spillover"]
    } else {
        &["name", "initial", "bounds", "tiers", "spillover"]
    };
    for (id, entry) in pairs {
        let at = format!("{section}.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "subject id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("subject \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "subject entry must be a JSON object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, allowed));
        let name = match Line::parse(entry.get("name"), file, &join_path(&at, "name")) {
            Ok(l) => l,
            Err(p) => {
                problems.push(*p);
                continue;
            }
        };
        let faction = if is_npc {
            match entry.get("faction") {
                None | Some(Json::Null) => None,
                Some(j) => match j.as_str().filter(|s| valid_id(s, MAX_ID_LEN)) {
                    Some(s) => Some(s.to_owned()),
                    None => {
                        problems.push(Problem::error(file, "bad_id", &join_path(&at, "faction"), "faction id must match [a-z][a-z0-9_]{0,63}"));
                        None
                    }
                },
            }
        } else {
            None
        };
        let bounds = match entry.get("bounds") {
            None | Some(Json::Null) => default_bounds,
            Some(b) => parse_bounds(file, &join_path(&at, "bounds"), b, problems).unwrap_or(default_bounds),
        };
        let initial = match entry.get("initial").filter(|j| !j.is_null()) {
            None => clamp_i32(0, bounds.min, bounds.max),
            Some(j) => parse_i32(Some(j), file, &join_path(&at, "initial"), bounds.min, bounds.max).unwrap_or_else(|p| {
                problems.push(*p);
                bounds.min
            }),
        };
        let tiers = entry.get("tiers").filter(|j| !j.is_null()).map(|t| parse_tiers(file, &join_path(&at, "tiers"), Some(t), bounds, problems));
        let spillover = parse_spillover(file, &join_path(&at, "spillover"), entry.get("spillover"), problems);
        out.insert(id.clone(), Subject { id: id.clone(), name, faction, initial, bounds, tiers, spillover });
    }
    out
}

fn parse_spillover(file: &str, at: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> Vec<Spillover> {
    let Some(val) = v.filter(|j| !j.is_null()) else { return Vec::new() };
    let Some(items) = val.as_array() else {
        problems.push(Problem::error(file, "bad_spillover", at, "\"spillover\" must be a JSON array"));
        return Vec::new();
    };
    if items.len() > MAX_SPILLOVER {
        problems.push(Problem::error(file, "too_many_spillover", at, format!("at most {MAX_SPILLOVER} spillover links per subject")));
        return Vec::new();
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let item_at = format!("{at}[{i}]");
        let Some(obj) = item.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &item_at, "spillover entry must be {target, num, den}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &item_at, obj, &["target", "num", "den"]));
        let target = match item.get("target").and_then(Json::as_str).filter(|s| valid_id(s, MAX_ID_LEN)) {
            Some(s) => s.to_owned(),
            None => {
                problems.push(Problem::error(file, "bad_id", &join_path(&item_at, "target"), "spillover target must be a valid subject id"));
                continue;
            }
        };
        let Ok(num) = parse_i32(item.get("num"), file, &join_path(&item_at, "num"), -MAX_DEN, MAX_DEN).map_err(|p| problems.push(*p)) else { continue };
        let Ok(den) = parse_i32(item.get("den"), file, &join_path(&item_at, "den"), 1, MAX_DEN).map_err(|p| problems.push(*p)) else { continue };
        if num == 0 {
            problems.push(Problem::error(file, "zero_spillover", &join_path(&item_at, "num"), "spillover \"num\" cannot be 0"));
            continue;
        }
        if num.unsigned_abs() > den.unsigned_abs() {
            problems.push(Problem::error(
                file,
                "spillover_exceeds_one",
                &item_at,
                format!("spillover ratio {num}/{den} cannot exceed magnitude 1 (|num| must be <= den)"),
            ));
            continue;
        }
        out.push(Spillover { target, num, den });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "format": "specula.reputation.v1",
      "default_bounds": { "min": -100, "max": 100 },
      "tiers": [
        { "id": "hostile", "label": { "key": "rep.hostile", "text": "Hostile" }, "min": -100, "max": -1 },
        { "id": "neutral", "label": { "key": "rep.neutral", "text": "Neutral" }, "min": 0, "max": 49 },
        { "id": "trusted", "label": { "key": "rep.trusted", "text": "Trusted" }, "min": 50, "max": 100 }
      ],
      "factions": {
        "watch": {
          "name": { "key": "faction.watch", "text": "The Watch" },
          "initial": 0,
          "spillover": [{ "target": "guild", "num": -1, "den": 2 }]
        },
        "guild": {
          "name": { "key": "faction.guild", "text": "The Guild" },
          "initial": 0,
          "spillover": [{ "target": "nomads", "num": 1, "den": 2 }]
        },
        "nomads": {
          "name": { "key": "faction.nomads", "text": "Nomads" },
          "initial": 0
        }
      }
    }"#;

    #[test]
    fn validates_tiers_and_applies_one_hop_spillover() {
        let rep = Reputation::parse("assets/reputation.json", SAMPLE).unwrap();
        assert!(rep.validate("assets/reputation.json").is_empty());
        assert_eq!(rep.tier_for("watch", -1).map(|t| t.id.as_str()), Some("hostile"));
        assert_eq!(rep.tier_for("watch", 0).map(|t| t.id.as_str()), Some("neutral"));
        assert_eq!(rep.tier_for("watch", 50).map(|t| t.id.as_str()), Some("trusted"));

        let mut standings = BTreeMap::new();
        let changed = rep.apply_delta(&mut standings, "watch", 40);
        assert_eq!(standings.get("watch"), Some(&40));
        assert_eq!(standings.get("guild"), Some(&-20));
        // Strictly 1-hop: guild -> nomads must NOT fire when moving watch.
        assert_eq!(standings.get("nomads"), None);
        assert_eq!(changed.len(), 2);
    }

    #[test]
    fn rejects_tier_gap_and_zero_denominator() {
        let gap = SAMPLE.replace(r#""min": 0, "max": 49"#, r#""min": 1, "max": 49"#);
        assert!(Reputation::parse("r.json", &gap).unwrap_err().iter().any(|p| p.code == "tier_gap"));

        let zero_den = SAMPLE.replace(r#""den": 2"#, r#""den": 0"#);
        assert!(Reputation::parse("r.json", &zero_den).unwrap_err().iter().any(|p| p.code == "out_of_range"));

        let dup_sp = SAMPLE.replace(
            r#"[{ "target": "guild", "num": -1, "den": 2 }]"#,
            r#"[{ "target": "guild", "num": -1, "den": 2 }, { "target": "guild", "num": -1, "den": 2 }]"#,
        );
        let rep = Reputation::parse("r.json", &dup_sp).unwrap();
        assert!(rep.validate("r.json").iter().any(|p| p.code == "duplicate_spillover"));

        let null_init = SAMPLE.replace(r#""initial": 0"#, r#""initial": null"#);
        assert!(Reputation::parse("r.json", &null_init).is_ok());
    }
}
