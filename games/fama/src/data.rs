//! Schema parser and validator for `reputation.json` (`specula.reputation.v1`).
//!
//! Keeps exact schema parity with `specula-fabula`'s reputation schema using only `specula-sdk`:
//! strict unknown-key rejection, integer bounds in `-1_000_000..=1_000_000`, contiguous
//! non-overlapping standing tiers, unique faction/NPC ids, and bounded rational `num/den`
//! spillover links (`|num| <= den`, `1 <= den <= 10_000`, never self-targeting).

use specula_sdk::{SdkError, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT_STR: &str = "specula.reputation.v1";
pub const MAX_FACTIONS: usize = 64;
pub const MAX_NPCS: usize = 256;
pub const MAX_TIERS: usize = 16;
pub const MAX_SPILLOVER: usize = 16;
pub const MIN_BOUND: i32 = -1_000_000;
pub const MAX_BOUND: i32 = 1_000_000;
pub const MAX_DEN: i32 = 10_000;
pub const MAX_KEY_LEN: usize = 96;
pub const MAX_TEXT_BYTES: usize = 1024;

pub(crate) fn bad(at: &str, what: &str) -> SdkError {
    SdkError::new("bad_data", format!("reputation.json: {at} {what}"))
}

pub(crate) fn short(s: &str) -> String {
    s.chars().take(64).collect()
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

fn parse_i32(v: Option<&Value>, at: &str, min: i32, max: i32) -> Result<i32, SdkError> {
    let raw = v.and_then(Value::as_i64).ok_or_else(|| bad(at, &format!("must be an integer in {min}..={max}")))?;
    let val = i32::try_from(raw).map_err(|_| bad(at, &format!("must be in {min}..={max}")))?;
    if !(min..=max).contains(&val) {
        return Err(bad(at, &format!("must be in {min}..={max}")));
    }
    Ok(val)
}

/// Localisable player-facing label `{key, text}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub text: String,
}

impl Line {
    fn parse(v: Option<&Value>, at: &str) -> Result<Line, SdkError> {
        let m = v.and_then(Value::as_map).ok_or_else(|| bad(at, "must be {key, text}"))?;
        check_keys(m, at, &["key", "text"])?;
        let key = m
            .get("key")
            .and_then(Value::as_str)
            .filter(|k| valid_key(k))
            .ok_or_else(|| bad(&format!("{at}.key"), "must match [a-z][a-z0-9_.-]{0,95}"))?;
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

/// One faction or NPC definition.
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

/// Parsed and validated `specula.reputation.v1` data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub default_bounds: Bounds,
    pub tiers: Vec<Tier>,
    pub factions: BTreeMap<String, Subject>,
    pub npcs: BTreeMap<String, Subject>,
}

impl Data {
    pub fn parse(text: &str) -> Result<Data, SdkError> {
        let v = Value::parse_json(text)?;
        let root = v.as_map().ok_or_else(|| bad("", "must be a JSON object"))?;
        check_keys(root, "", &["format", "default_bounds", "tiers", "factions", "npcs"])?;
        if root.get("format").and_then(Value::as_str) != Some(FORMAT_STR) {
            return Err(bad("format", &format!("must be \"{FORMAT_STR}\"")));
        }
        let default_bounds = match root.get("default_bounds") {
            None | Some(Value::Null) => Bounds::default(),
            Some(b) => parse_bounds(b, "default_bounds")?,
        };
        let tiers = parse_tiers(root.get("tiers"), "tiers", default_bounds)?;
        let factions = parse_subjects(root.get("factions"), false, default_bounds)?;
        let npcs = parse_subjects(root.get("npcs"), true, default_bounds)?;
        if factions.is_empty() && npcs.is_empty() {
            return Err(bad("", "must define at least one faction or NPC"));
        }
        for npc_id in npcs.keys() {
            if factions.contains_key(npc_id) {
                return Err(bad(&format!("npcs.{npc_id}"), "collides with a faction of the same id"));
            }
        }
        let data = Data { default_bounds, tiers, factions, npcs };
        data.validate_refs()?;
        Ok(data)
    }

    fn validate_refs(&self) -> Result<(), SdkError> {
        for (id, s) in &self.factions {
            self.validate_subject(&format!("factions.{id}"), s)?;
        }
        for (id, s) in &self.npcs {
            let at = format!("npcs.{id}");
            if let Some(fac) = &s.faction {
                if !self.factions.contains_key(fac) {
                    return Err(bad(&format!("{at}.faction"), &format!("names unknown faction '{fac}'")));
                }
            }
            self.validate_subject(&at, s)?;
        }
        Ok(())
    }

    fn validate_subject(&self, at: &str, s: &Subject) -> Result<(), SdkError> {
        if s.tiers.is_none() && s.bounds != self.default_bounds {
            return Err(bad(at, "overrides bounds and must also declare matching tiers"));
        }
        let mut seen = BTreeSet::new();
        for (i, sp) in s.spillover.iter().enumerate() {
            let sp_at = format!("{at}.spillover[{i}].target");
            if sp.target == s.id {
                return Err(bad(&sp_at, "cannot spill over onto itself"));
            }
            if !seen.insert(sp.target.as_str()) {
                return Err(bad(&sp_at, &format!("lists spillover target '{}' twice", sp.target)));
            }
            if self.subject(&sp.target).is_none() {
                return Err(bad(&sp_at, &format!("names unknown subject '{}'", sp.target)));
            }
        }
        Ok(())
    }

    pub fn subject(&self, id: &str) -> Option<&Subject> {
        self.factions.get(id).or_else(|| self.npcs.get(id))
    }

    pub fn tiers_for(&self, id: &str) -> Option<&[Tier]> {
        let s = self.subject(id)?;
        Some(s.tiers.as_deref().unwrap_or(&self.tiers))
    }

    pub fn tier_for(&self, id: &str, score: i32) -> Option<&Tier> {
        self.tiers_for(id)?.iter().find(|t| (t.min..=t.max).contains(&score))
    }

    pub fn initial_scores(&self) -> BTreeMap<String, i32> {
        let mut out = BTreeMap::new();
        for (id, s) in &self.factions {
            out.insert(id.clone(), s.initial);
        }
        for (id, s) in &self.npcs {
            out.insert(id.clone(), s.initial);
        }
        out
    }

    pub fn subject_or_err(&self, id: &str) -> Result<&Subject, SdkError> {
        self.subject(id).ok_or_else(|| {
            let known: Vec<&str> = self.factions.keys().chain(self.npcs.keys()).map(String::as_str).take(24).collect();
            SdkError::new("unknown_subject", format!("no reputation target '{}' (targets: {})", short(id), known.join(", ")))
        })
    }
}

fn parse_bounds(v: &Value, at: &str) -> Result<Bounds, SdkError> {
    let m = v.as_map().ok_or_else(|| bad(at, "must be {min, max}"))?;
    check_keys(m, at, &["min", "max"])?;
    let min = parse_i32(m.get("min"), &format!("{at}.min"), MIN_BOUND, MAX_BOUND)?;
    let max = parse_i32(m.get("max"), &format!("{at}.max"), MIN_BOUND, MAX_BOUND)?;
    if min >= max {
        return Err(bad(at, "min must be strictly less than max"));
    }
    Ok(Bounds { min, max })
}

fn parse_tiers(v: Option<&Value>, at: &str, bounds: Bounds) -> Result<Vec<Tier>, SdkError> {
    let list = v.and_then(Value::as_list).filter(|l| !l.is_empty() && l.len() <= MAX_TIERS).ok_or_else(|| bad(at, &format!("must be a list of 1..={MAX_TIERS} tiers")))?;
    let mut tiers = Vec::with_capacity(list.len());
    let mut seen = BTreeSet::new();
    for (i, item) in list.iter().enumerate() {
        let iat = format!("{at}[{i}]");
        let m = item.as_map().ok_or_else(|| bad(&iat, "must be {id, label, min, max}"))?;
        check_keys(m, &iat, &["id", "label", "min", "max"])?;
        let id = m.get("id").and_then(Value::as_str).filter(|s| specula_sdk::valid_name(s, 64)).ok_or_else(|| bad(&format!("{iat}.id"), "must match [a-z][a-z0-9_]{0,63}"))?;
        if !seen.insert(id) {
            return Err(bad(&format!("{iat}.id"), &format!("tier id '{id}' is used twice")));
        }
        let label = Line::parse(m.get("label"), &format!("{iat}.label"))?;
        let min = parse_i32(m.get("min"), &format!("{iat}.min"), bounds.min, bounds.max)?;
        let max = parse_i32(m.get("max"), &format!("{iat}.max"), bounds.min, bounds.max)?;
        if min > max {
            return Err(bad(&iat, "min exceeds max"));
        }
        tiers.push(Tier { id: id.to_owned(), label, min, max });
    }
    if tiers[0].min != bounds.min {
        return Err(bad(at, &format!("first tier starts at {}, expected {}", tiers[0].min, bounds.min)));
    }
    for pair in tiers.windows(2) {
        let expected = i64::from(pair[0].max) + 1;
        let actual = i64::from(pair[1].min);
        if actual != expected {
            return Err(bad(at, &format!("tiers '{}' and '{}' are not contiguous", pair[0].id, pair[1].id)));
        }
    }
    if let Some(last) = tiers.last() {
        if last.max != bounds.max {
            return Err(bad(at, &format!("last tier ends at {}, expected {}", last.max, bounds.max)));
        }
    }
    Ok(tiers)
}

fn parse_subjects(v: Option<&Value>, is_npc: bool, default_bounds: Bounds) -> Result<BTreeMap<String, Subject>, SdkError> {
    let (section, cap) = if is_npc { ("npcs", MAX_NPCS) } else { ("factions", MAX_FACTIONS) };
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(out) };
    let map = val.as_map().ok_or_else(|| bad(section, "must be a JSON object"))?;
    if map.len() > cap {
        return Err(bad(section, &format!("has more than {cap} entries")));
    }
    let allowed: &[&str] = if is_npc {
        &["name", "faction", "initial", "bounds", "tiers", "spillover"]
    } else {
        &["name", "initial", "bounds", "tiers", "spillover"]
    };
    for (id, entry) in map {
        let at = format!("{section}.{id}");
        if !specula_sdk::valid_name(id, 64) {
            return Err(bad(&at, "id must match [a-z][a-z0-9_]{0,63}"));
        }
        let m = entry.as_map().ok_or_else(|| bad(&at, "must be a JSON object"))?;
        check_keys(m, &at, allowed)?;
        let name = Line::parse(m.get("name"), &format!("{at}.name"))?;
        let faction = if is_npc {
            match m.get("faction") {
                None | Some(Value::Null) => None,
                Some(f) => Some(f.as_str().filter(|s| specula_sdk::valid_name(s, 64)).ok_or_else(|| bad(&format!("{at}.faction"), "must match [a-z][a-z0-9_]{0,63}"))?.to_owned()),
            }
        } else {
            None
        };
        let bounds = match m.get("bounds") {
            None | Some(Value::Null) => default_bounds,
            Some(b) => parse_bounds(b, &format!("{at}.bounds"))?,
        };
        let initial = match m.get("initial") {
            None | Some(Value::Null) => 0i32.clamp(bounds.min, bounds.max),
            Some(x) => parse_i32(Some(x), &format!("{at}.initial"), bounds.min, bounds.max)?,
        };
        let tiers = match m.get("tiers") {
            None | Some(Value::Null) => None,
            Some(t) => Some(parse_tiers(Some(t), &format!("{at}.tiers"), bounds)?),
        };
        let spillover = parse_spillover(m.get("spillover"), &format!("{at}.spillover"))?;
        out.insert(id.clone(), Subject { id: id.clone(), name, faction, initial, bounds, tiers, spillover });
    }
    Ok(out)
}

fn parse_spillover(v: Option<&Value>, at: &str) -> Result<Vec<Spillover>, SdkError> {
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(Vec::new()) };
    let list = val.as_list().filter(|l| l.len() <= MAX_SPILLOVER).ok_or_else(|| bad(at, &format!("must be a list of at most {MAX_SPILLOVER} spillover links")))?;
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let iat = format!("{at}[{i}]");
        let m = item.as_map().ok_or_else(|| bad(&iat, "must be {target, num, den}"))?;
        check_keys(m, &iat, &["target", "num", "den"])?;
        let target = m.get("target").and_then(Value::as_str).filter(|s| specula_sdk::valid_name(s, 64)).ok_or_else(|| bad(&format!("{iat}.target"), "must be a valid subject id"))?;
        let num = parse_i32(m.get("num"), &format!("{iat}.num"), -MAX_DEN, MAX_DEN)?;
        let den = parse_i32(m.get("den"), &format!("{iat}.den"), 1, MAX_DEN)?;
        if num == 0 {
            return Err(bad(&format!("{iat}.num"), "cannot be 0"));
        }
        if num.unsigned_abs() > den.unsigned_abs() {
            return Err(bad(&iat, &format!("ratio {num}/{den} exceeds magnitude 1")));
        }
        out.push(Spillover { target: target.to_owned(), num, den });
    }
    Ok(out)
}
