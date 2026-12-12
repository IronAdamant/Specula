//! Typed guard condition (`if`) and effect (`on_enter` / `do`) ASTs for `specula.story.v1`,
//! plus live world-prop evaluation (`Facts`) reading `props.{story, reputation, rpg, quests,
//! inventory, colloquium}`.

use crate::data::{bad, has_hidden_chars};
use crate::state::StoryState;
use specula_sdk::{Entity, SdkError, Value};

pub const MAX_COND_NODES: usize = 32;
pub const MAX_COND_DEPTH: usize = 6;
pub const MAX_EFFECTS: usize = 16;
const MAX_ITEM_COUNT: u64 = 1_000_000;
const MIN_STORY_INT: i32 = -1_000_000;
const MAX_STORY_INT: i32 = 1_000_000;
const MAX_LEVEL: i32 = 999;
const MAX_XP: i64 = 1_000_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

impl CmpOp {
    pub fn parse_str(s: &str) -> Option<CmpOp> {
        match s {
            "eq" => Some(CmpOp::Eq),
            "ne" => Some(CmpOp::Ne),
            "lt" => Some(CmpOp::Lt),
            "lte" => Some(CmpOp::Lte),
            "gt" => Some(CmpOp::Gt),
            "gte" => Some(CmpOp::Gte),
            _ => None,
        }
    }

    pub fn eval(self, lhs: i32, rhs: i32) -> bool {
        match self {
            CmpOp::Eq => lhs == rhs,
            CmpOp::Ne => lhs != rhs,
            CmpOp::Lt => lhs < rhs,
            CmpOp::Lte => lhs <= rhs,
            CmpOp::Gt => lhs > rhs,
            CmpOp::Gte => lhs >= rhs,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestStatus {
    None,
    Active,
    Done,
}

impl QuestStatus {
    pub fn parse_str(s: &str) -> Option<QuestStatus> {
        match s {
            "none" => Some(QuestStatus::None),
            "active" => Some(QuestStatus::Active),
            "done" => Some(QuestStatus::Done),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            QuestStatus::None => "none",
            QuestStatus::Active => "active",
            QuestStatus::Done => "done",
        }
    }
}

/// Guard condition AST on a story choice (`if`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Flag(String),
    Var { name: String, op: CmpOp, value: i32 },
    BeatVisited(String),
    Quest { quest: String, status: QuestStatus },
    HasItem { item: String, count: u64 },
    Rep { target: String, op: CmpOp, value: i32 },
    RepTier { target: String, tier: String },
    Level { op: CmpOp, value: i32 },
    Stat { stat: String, op: CmpOp, value: i32 },
    Perk(String),
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
}

/// One typed effect executed on beat entry (`on_enter`) or choice selection (`do`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    FlagSet(String),
    FlagClear(String),
    VarSet { name: String, value: i32 },
    VarAdd { name: String, delta: i32 },
    QuestStart(String),
    QuestSignal(String),
    Dialogue(String),
    Give { item: String, count: u64 },
    Take { item: String, count: u64 },
    Learn(String),
    RepAdd { target: String, delta: i32 },
    RepSet { target: String, value: i32 },
    XpAdd(i64),
    PerkUnlock(String),
    Emit(String),
    Timeline(String),
    MusicMood(String),
}

/// Read-only view of an actor's cross-module world props + live [`StoryState`].
pub struct Facts<'a> {
    pub actor: &'a Entity,
    pub story: &'a StoryState,
}

impl Facts<'_> {
    fn flag(&self, name: &str) -> bool {
        if self.story.flags.contains(name) {
            return true;
        }
        self.actor
            .prop("colloquium")
            .get("flags")
            .and_then(|fl| fl.get(name))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn var(&self, name: &str) -> Option<i32> {
        self.story.vars.get(name).copied()
    }

    fn quest_state(&self, quest: &str) -> &str {
        self.actor
            .prop("quests")
            .get(quest)
            .and_then(|q| q.get("state"))
            .and_then(Value::as_str)
            .unwrap_or("none")
    }

    fn item_count(&self, item: &str) -> u64 {
        self.actor
            .prop("inventory")
            .get("slots")
            .and_then(Value::as_list)
            .unwrap_or_default()
            .iter()
            .filter(|s| s.get("item").and_then(Value::as_str) == Some(item))
            .filter_map(|s| s.get("count").and_then(Value::as_u64))
            .sum()
    }

    fn reputation(&self, target: &str) -> i32 {
        let rep = self.actor.prop("reputation");
        rep.get("scores")
            .or_else(|| rep.get("standings"))
            .and_then(|t| t.get(target))
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(0)
    }

    fn reputation_tier(&self, target: &str) -> Option<&str> {
        self.actor.prop("reputation").get("tiers")?.get(target)?.as_str()
    }

    fn rpg_level(&self) -> Option<i32> {
        self.actor.prop("rpg").get("level").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok())
    }

    fn rpg_stat(&self, stat: &str) -> Option<i32> {
        let rpg = self.actor.prop("rpg");
        let raw = rpg
            .get("attrs")
            .and_then(|m| m.get(stat))
            .or_else(|| rpg.get("derived").and_then(|m| m.get(stat)))
            .or_else(|| rpg.get("base_attrs").and_then(|m| m.get(stat)))?;
        raw.as_i64().and_then(|n| i32::try_from(n).ok())
    }

    fn has_perk(&self, perk: &str) -> bool {
        self.actor
            .prop("rpg")
            .get("perks")
            .and_then(Value::as_list)
            .is_some_and(|list| list.iter().any(|v| v.as_str() == Some(perk)))
    }

    pub fn holds(&self, c: &Cond) -> bool {
        match c {
            Cond::Flag(name) => self.flag(name),
            Cond::Var { name, op, value } => self.var(name).is_some_and(|v| op.eval(v, *value)),
            Cond::BeatVisited(beat) => self.story.visited.contains(beat),
            Cond::Quest { quest, status } => self.quest_state(quest) == status.as_str(),
            Cond::HasItem { item, count } => self.item_count(item) >= *count,
            Cond::Rep { target, op, value } => op.eval(self.reputation(target), *value),
            Cond::RepTier { target, tier } => self.reputation_tier(target) == Some(tier.as_str()),
            Cond::Level { op, value } => self.rpg_level().is_some_and(|v| op.eval(v, *value)),
            Cond::Stat { stat, op, value } => self.rpg_stat(stat).is_some_and(|v| op.eval(v, *value)),
            Cond::Perk(perk) => self.has_perk(perk),
            Cond::All(parts) => parts.iter().all(|p| self.holds(p)),
            Cond::Any(parts) => parts.iter().any(|p| self.holds(p)),
            Cond::Not(inner) => !self.holds(inner),
        }
    }
}

pub(crate) fn parse_cond(v: &Value, at: &str, depth: usize, budget: &mut usize) -> Result<Cond, SdkError> {
    if depth > MAX_COND_DEPTH {
        return Err(bad(at, &format!("nests deeper than {MAX_COND_DEPTH}")));
    }
    if *budget == 0 {
        return Err(bad(at, &format!("exceeds {MAX_COND_NODES} AST nodes")));
    }
    *budget -= 1;
    let m = v.as_map().filter(|m| m.len() == 1).ok_or_else(|| bad(at, "must be a single-key condition object"))?;
    let (key, arg) = m.iter().next().expect("one key");
    let kat = format!("{at}.{key}");
    match key.as_str() {
        "flag" => req_id(arg, &kat).map(Cond::Flag),
        "beat_visited" => req_id(arg, &kat).map(Cond::BeatVisited),
        "perk" => req_id(arg, &kat).map(Cond::Perk),
        "var" => {
            let (name, op, value) = parse_named_cmp(arg, &kat)?;
            Ok(Cond::Var { name, op, value })
        }
        "rep" => {
            let (target, op, value) = parse_named_cmp(arg, &kat)?;
            Ok(Cond::Rep { target, op, value })
        }
        "stat" => {
            let (stat, op, value) = parse_named_cmp(arg, &kat)?;
            Ok(Cond::Stat { stat, op, value })
        }
        "rep_tier" => match arg.as_list() {
            Some([t, tier]) => Ok(Cond::RepTier { target: req_id(t, &format!("{kat}[0]"))?, tier: req_id(tier, &format!("{kat}[1]"))? }),
            _ => Err(bad(&kat, "expects [target, tier_id]")),
        },
        "quest" => match arg.as_list() {
            Some([q, st]) => {
                let status = st.as_str().and_then(QuestStatus::parse_str).ok_or_else(|| bad(&format!("{kat}[1]"), "must be none, active or done"))?;
                Ok(Cond::Quest { quest: req_id(q, &format!("{kat}[0]"))?, status })
            }
            _ => Err(bad(&kat, "expects [quest_id, none|active|done]")),
        },
        "has_item" => {
            let (item, count) = parse_item_pair(arg, &kat)?;
            Ok(Cond::HasItem { item, count })
        }
        "level" => match arg.as_list() {
            Some([op_v, val_v]) => {
                let op = parse_cmp_op(op_v, &format!("{kat}[0]"))?;
                let value = parse_i32_val(val_v, &format!("{kat}[1]"), 0, MAX_LEVEL)?;
                Ok(Cond::Level { op, value })
            }
            _ => Err(bad(&kat, "expects [op, level]")),
        },
        "all" | "any" => {
            let list = arg.as_list().filter(|l| !l.is_empty()).ok_or_else(|| bad(&kat, "must be a non-empty list"))?;
            let parts = list.iter().enumerate().map(|(i, c)| parse_cond(c, &format!("{kat}[{i}]"), depth + 1, budget)).collect::<Result<Vec<_>, _>>()?;
            Ok(if key == "all" { Cond::All(parts) } else { Cond::Any(parts) })
        }
        "not" => Ok(Cond::Not(Box::new(parse_cond(arg, &kat, depth + 1, budget)?))),
        other => Err(bad(&kat, &format!("is not a known guard condition ('{other}')"))),
    }
}

pub(crate) fn parse_effects(v: Option<&Value>, at: &str) -> Result<Vec<Effect>, SdkError> {
    let Some(val) = v.filter(|x| !x.is_null()) else { return Ok(Vec::new()) };
    let list = val.as_list().filter(|l| l.len() <= MAX_EFFECTS).ok_or_else(|| bad(at, &format!("must be a list of at most {MAX_EFFECTS} effects")))?;
    list.iter().enumerate().map(|(i, item)| parse_effect(item, &format!("{at}[{i}]"))).collect()
}

fn parse_effect(v: &Value, at: &str) -> Result<Effect, SdkError> {
    let m = v.as_map().filter(|m| m.len() == 1).ok_or_else(|| bad(at, "must be a single-key effect object"))?;
    let (key, arg) = m.iter().next().expect("one key");
    let kat = format!("{at}.{key}");
    match key.as_str() {
        "flag_set" => req_id(arg, &kat).map(Effect::FlagSet),
        "flag_clear" => req_id(arg, &kat).map(Effect::FlagClear),
        "var_set" => {
            let (name, value) = parse_id_i32_pair(arg, &kat)?;
            Ok(Effect::VarSet { name, value })
        }
        "var_add" => {
            let (name, delta) = parse_id_i32_pair(arg, &kat)?;
            Ok(Effect::VarAdd { name, delta })
        }
        "quest_start" => req_id(arg, &kat).map(Effect::QuestStart),
        "quest_signal" => req_id(arg, &kat).map(Effect::QuestSignal),
        "dialogue" => req_id(arg, &kat).map(Effect::Dialogue),
        "give" => {
            let (item, count) = parse_item_pair(arg, &kat)?;
            Ok(Effect::Give { item, count })
        }
        "take" => {
            let (item, count) = parse_item_pair(arg, &kat)?;
            Ok(Effect::Take { item, count })
        }
        "learn" => req_id(arg, &kat).map(Effect::Learn),
        "rep_add" => {
            let (target, delta) = parse_id_i32_pair(arg, &kat)?;
            Ok(Effect::RepAdd { target, delta })
        }
        "rep_set" => {
            let (target, value) = parse_id_i32_pair(arg, &kat)?;
            Ok(Effect::RepSet { target, value })
        }
        "xp_add" => arg
            .as_i64()
            .filter(|n| (1..=MAX_XP).contains(n))
            .map(Effect::XpAdd)
            .ok_or_else(|| bad(&kat, &format!("must be an integer in 1..={MAX_XP}"))),
        "perk_unlock" => req_id(arg, &kat).map(Effect::PerkUnlock),
        "emit" => req_id(arg, &kat).map(Effect::Emit),
        "timeline" => arg
            .as_str()
            .filter(|s| safe_timeline_ref(s))
            .map(|s| Effect::Timeline(s.to_owned()))
            .ok_or_else(|| bad(&kat, "must be a safe relative timeline path")),
        "music_mood" => arg
            .as_str()
            .filter(|s| specula_sdk::valid_name(s, 32))
            .map(|s| Effect::MusicMood(s.to_owned()))
            .ok_or_else(|| bad(&kat, "must match [a-z][a-z0-9_]{0,31}")),
        other => Err(bad(&kat, &format!("is not a known story effect ('{other}')"))),
    }
}

fn req_id(v: &Value, at: &str) -> Result<String, SdkError> {
    v.as_str().filter(|s| specula_sdk::valid_name(s, 64)).map(str::to_owned).ok_or_else(|| bad(at, "must match [a-z][a-z0-9_]{0,63}"))
}

fn parse_cmp_op(v: &Value, at: &str) -> Result<CmpOp, SdkError> {
    v.as_str().and_then(CmpOp::parse_str).ok_or_else(|| bad(at, "must be eq, ne, lt, lte, gt or gte"))
}

fn parse_i32_val(v: &Value, at: &str, min: i32, max: i32) -> Result<i32, SdkError> {
    let raw = v.as_i64().ok_or_else(|| bad(at, &format!("must be an integer in {min}..={max}")))?;
    let val = i32::try_from(raw).map_err(|_| bad(at, &format!("must be in {min}..={max}")))?;
    if !(min..=max).contains(&val) {
        return Err(bad(at, &format!("must be in {min}..={max}")));
    }
    Ok(val)
}

fn parse_named_cmp(v: &Value, at: &str) -> Result<(String, CmpOp, i32), SdkError> {
    match v.as_list() {
        Some([n, op, val]) => Ok((req_id(n, &format!("{at}[0]"))?, parse_cmp_op(op, &format!("{at}[1]"))?, parse_i32_val(val, &format!("{at}[2]"), MIN_STORY_INT, MAX_STORY_INT)?)),
        _ => Err(bad(at, "expects [name, op, integer]")),
    }
}

fn parse_id_i32_pair(v: &Value, at: &str) -> Result<(String, i32), SdkError> {
    match v.as_list() {
        Some([n, val]) => Ok((req_id(n, &format!("{at}[0]"))?, parse_i32_val(val, &format!("{at}[1]"), MIN_STORY_INT, MAX_STORY_INT)?)),
        _ => Err(bad(at, "expects [name, integer]")),
    }
}

fn parse_item_pair(v: &Value, at: &str) -> Result<(String, u64), SdkError> {
    match v.as_list() {
        Some([it, cnt]) => {
            let item = req_id(it, &format!("{at}[0]"))?;
            let count = cnt.as_u64().filter(|c| (1..=MAX_ITEM_COUNT).contains(c)).ok_or_else(|| bad(&format!("{at}[1]"), &format!("must be in 1..={MAX_ITEM_COUNT}")))?;
            Ok((item, count))
        }
        _ => Err(bad(at, "expects [item_id, count]")),
    }
}

fn safe_timeline_ref(s: &str) -> bool {
    if s.is_empty() || s.len() > 256 || s.starts_with('/') || s.ends_with('/') || s.contains('\\') || s.contains(':') || has_hidden_chars(s) {
        return false;
    }
    s.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.'))
}
