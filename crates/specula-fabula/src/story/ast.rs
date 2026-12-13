//! Typed condition (`if`) and effect (`on_enter` / `do`) ASTs for `specula.story.v1`.
//!
//! Enforces the caps and grammar from `docs/design/GAME_SYSTEMS.md` §2.2:
//! - Guards: single-key JSON AST objects, max 32 nodes, max depth 6.
//! - Effects: single-key JSON objects, max 16 per list, pure integer parameters.

use super::{StoryLookup, MAX_COND_DEPTH, MAX_COND_NODES, MAX_EFFECTS};
use crate::report::{has_hidden_chars, join_path, parse_i32, valid_id, Problem, MAX_ID_LEN};
use crate::rpg::{MAX_LEVEL, MAX_XP};
use specula_core::Json;
use std::fmt;

const MAX_ITEM_COUNT: u64 = 1_000_000;
const MIN_STORY_INT: i32 = -1_000_000;
const MAX_STORY_INT: i32 = 1_000_000;

/// Integer comparison operator used in `var`, `rep`, `level`, and `stat` story guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

    pub fn as_str(self) -> &'static str {
        match self {
            CmpOp::Eq => "eq",
            CmpOp::Ne => "ne",
            CmpOp::Lt => "lt",
            CmpOp::Lte => "lte",
            CmpOp::Gt => "gt",
            CmpOp::Gte => "gte",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Lte => "<=",
            CmpOp::Gt => ">",
            CmpOp::Gte => ">=",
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

/// Quest lifecycle state matched by `{"quest": ["quest_id", "none" | "active" | "done"]}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

impl Cond {
    /// Evaluates this condition deterministically against any [`StoryLookup`] state store.
    pub fn eval(&self, lookup: &dyn StoryLookup) -> bool {
        match self {
            Cond::Flag(name) => lookup.flag(name),
            Cond::Var { name, op, value } => lookup.var(name).is_some_and(|v| op.eval(v, *value)),
            Cond::BeatVisited(beat) => lookup.beat_visited(beat),
            Cond::Quest { quest, status } => lookup.quest_state(quest).unwrap_or("none") == status.as_str(),
            Cond::HasItem { item, count } => lookup.item_count(item) >= *count,
            Cond::Rep { target, op, value } => lookup.reputation(target).is_some_and(|v| op.eval(v, *value)),
            Cond::RepTier { target, tier } => lookup.reputation_tier(target) == Some(tier.as_str()),
            Cond::Level { op, value } => lookup.rpg_level().is_some_and(|v| op.eval(v, *value)),
            Cond::Stat { stat, op, value } => lookup.rpg_stat(stat).is_some_and(|v| op.eval(v, *value)),
            Cond::Perk(perk) => lookup.has_perk(perk),
            Cond::All(parts) => parts.iter().all(|c| c.eval(lookup)),
            Cond::Any(parts) => parts.iter().any(|c| c.eval(lookup)),
            Cond::Not(inner) => !inner.eval(lookup),
        }
    }

    /// Formats this guard in concise human-readable form for plain-English diagnostics.
    pub fn describe(&self) -> String {
        match self {
            Cond::Flag(f) => format!("flag.{f}"),
            Cond::Var { name, op, value } => format!("var.{name} {} {value}", op.symbol()),
            Cond::BeatVisited(b) => format!("beat_visited({b})"),
            Cond::Quest { quest, status } => format!("quest.{quest} == {}", status.as_str()),
            Cond::HasItem { item, count } => format!("item.{item} >= {count}"),
            Cond::Rep { target, op, value } => format!("reputation.{target} {} {value}", op.symbol()),
            Cond::RepTier { target, tier } => format!("reputation.{target}.tier == \"{tier}\""),
            Cond::Level { op, value } => format!("level {} {value}", op.symbol()),
            Cond::Stat { stat, op, value } => format!("stat.{stat} {} {value}", op.symbol()),
            Cond::Perk(p) => format!("perk.{p}"),
            Cond::All(parts) => parts.iter().map(Cond::describe).collect::<Vec<_>>().join(" and "),
            Cond::Any(parts) => parts.iter().map(Cond::describe).collect::<Vec<_>>().join(" or "),
            Cond::Not(inner) => format!("not ({})", inner.describe()),
        }
    }
}

impl fmt::Display for Cond {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe())
    }
}

/// One typed effect executed on beat entry (`on_enter`) or choice selection (`do`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
    // Story-local state
    FlagSet(String),
    FlagClear(String),
    VarSet { name: String, value: i32 },
    VarAdd { name: String, delta: i32 },
    // Cross-module requests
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
    // Presentation cues (non-simulation)
    Timeline(String),
    MusicMood(String),
}

impl Effect {
    /// Returns `true` for observable simulation/state/event effects, and `false` for pure
    /// presentation cues (`timeline`, `music_mood`).
    pub fn is_state_effect(&self) -> bool {
        !matches!(self, Effect::Timeline(_) | Effect::MusicMood(_))
    }
}

const VALID_GUARDS: &str = "flag, var, beat_visited, quest, has_item, rep, rep_tier, level, stat, perk, all, any, not";
const VALID_EFFECTS: &str = "flag_set, flag_clear, var_set, var_add, quest_start, quest_signal, dialogue, give, take, learn, rep_add, rep_set, xp_add, perk_unlock, emit, timeline, music_mood";

pub(crate) fn parse_cond(file: &str, at: &str, v: &Json, depth: usize, budget: &mut usize) -> Result<Cond, Box<Problem>> {
    if depth > MAX_COND_DEPTH {
        return Err(Box::new(Problem::error(file, "cond_too_deep", at, format!("guard condition nests deeper than {MAX_COND_DEPTH} levels"))));
    }
    if *budget == 0 {
        return Err(Box::new(Problem::error(file, "cond_too_large", at, format!("guard condition exceeds {MAX_COND_NODES} AST nodes"))));
    }
    *budget -= 1;

    let Some(pairs) = v.as_object().filter(|o| o.len() == 1) else {
        return Err(Box::new(Problem::error(
            file,
            "bad_guard",
            at,
            "guard \"if\" must be a single-key condition object (flag, var, beat_visited, quest, has_item, rep, rep_tier, level, stat, perk, all, any, not)",
        )));
    };
    let (key, arg) = &pairs[0];
    let key_at = join_path(at, key);
    match key.as_str() {
        "flag" => parse_req_id(arg, file, &key_at, "flag name").map(Cond::Flag),
        "beat_visited" => parse_req_id(arg, file, &key_at, "beat id").map(Cond::BeatVisited),
        "perk" => parse_req_id(arg, file, &key_at, "perk id").map(Cond::Perk),
        "var" => {
            let (name, op, value) = parse_named_cmp(arg, file, &key_at, "variable name")?;
            Ok(Cond::Var { name, op, value })
        }
        "rep" => {
            let (target, op, value) = parse_named_cmp(arg, file, &key_at, "reputation target")?;
            Ok(Cond::Rep { target, op, value })
        }
        "stat" => {
            let (stat, op, value) = parse_named_cmp(arg, file, &key_at, "stat name")?;
            Ok(Cond::Stat { stat, op, value })
        }
        "rep_tier" => {
            let Some([t, tier]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_guard", &key_at, "\"rep_tier\" expects [target, tier_id]")));
            };
            let target = parse_req_id(t, file, &format!("{key_at}[0]"), "reputation target")?;
            let tier = parse_req_id(tier, file, &format!("{key_at}[1]"), "tier id")?;
            Ok(Cond::RepTier { target, tier })
        }
        "quest" => {
            let Some([q, st]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_guard", &key_at, "\"quest\" expects [quest_id, \"none\" | \"active\" | \"done\"]")));
            };
            let quest = parse_req_id(q, file, &format!("{key_at}[0]"), "quest id")?;
            let status = st
                .as_str()
                .and_then(QuestStatus::parse_str)
                .ok_or_else(|| Box::new(Problem::error(file, "bad_quest_status", &format!("{key_at}[1]"), "quest status must be \"none\", \"active\" or \"done\"")))?;
            Ok(Cond::Quest { quest, status })
        }
        "has_item" => {
            let (item, count) = parse_item_pair(arg, file, &key_at)?;
            Ok(Cond::HasItem { item, count })
        }
        "level" => {
            let Some([op_v, val_v]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_guard", &key_at, "\"level\" expects [op, level]")));
            };
            let op = parse_cmp_op(op_v, file, &format!("{key_at}[0]"))?;
            let value = parse_i32(Some(val_v), file, &format!("{key_at}[1]"), 0, MAX_LEVEL)?;
            Ok(Cond::Level { op, value })
        }
        "all" | "any" => {
            let Some(items) = arg.as_array().filter(|l| !l.is_empty()) else {
                return Err(Box::new(Problem::error(file, "bad_guard", &key_at, format!("\"{key}\" expects a non-empty list of conditions"))));
            };
            let mut parts = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                parts.push(parse_cond(file, &format!("{key_at}[{i}]"), item, depth + 1, budget)?);
            }
            Ok(if key == "all" { Cond::All(parts) } else { Cond::Any(parts) })
        }
        "not" => Ok(Cond::Not(Box::new(parse_cond(file, &key_at, arg, depth + 1, budget)?))),
        other => Err(Box::new(Problem::error(file, "unknown_guard", &key_at, format!("unknown guard condition \"{other}\" (valid guards: {VALID_GUARDS})")))),
    }
}

pub(crate) fn parse_effects(file: &str, v: Option<&Json>, at: &str, problems: &mut Vec<Problem>) -> Vec<Effect> {
    let Some(val) = v.filter(|j| !j.is_null()) else { return Vec::new() };
    let Some(items) = val.as_array().filter(|a| a.len() <= MAX_EFFECTS) else {
        problems.push(Problem::error(file, "bad_effects", at, format!("effects must be an array of at most {MAX_EFFECTS} entries")));
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let item_at = format!("{at}[{i}]");
        match parse_effect(file, &item_at, item) {
            Ok(eff) => out.push(eff),
            Err(p) => problems.push(*p),
        }
    }
    out
}

fn parse_effect(file: &str, at: &str, v: &Json) -> Result<Effect, Box<Problem>> {
    let Some(pairs) = v.as_object().filter(|o| o.len() == 1) else {
        return Err(Box::new(Problem::error(file, "bad_effect", at, format!("each effect must be a single-key JSON object (valid effects: {VALID_EFFECTS})"))));
    };
    let (key, arg) = &pairs[0];
    let key_at = join_path(at, key);
    match key.as_str() {
        "flag_set" => parse_req_id(arg, file, &key_at, "flag name").map(Effect::FlagSet),
        "flag_clear" => parse_req_id(arg, file, &key_at, "flag name").map(Effect::FlagClear),
        "var_set" => {
            let (name, value) = parse_id_i32_pair(arg, file, &key_at, "variable name")?;
            Ok(Effect::VarSet { name, value })
        }
        "var_add" => {
            let (name, delta) = parse_id_i32_pair(arg, file, &key_at, "variable name")?;
            Ok(Effect::VarAdd { name, delta })
        }
        "quest_start" => parse_req_id(arg, file, &key_at, "quest id").map(Effect::QuestStart),
        "quest_signal" => parse_req_id(arg, file, &key_at, "quest signal").map(Effect::QuestSignal),
        "dialogue" => parse_req_id(arg, file, &key_at, "dialogue graph id").map(Effect::Dialogue),
        "give" => {
            let (item, count) = parse_item_pair(arg, file, &key_at)?;
            Ok(Effect::Give { item, count })
        }
        "take" => {
            let (item, count) = parse_item_pair(arg, file, &key_at)?;
            Ok(Effect::Take { item, count })
        }
        "learn" => parse_req_id(arg, file, &key_at, "ability id").map(Effect::Learn),
        "rep_add" => {
            let (target, delta) = parse_id_i32_pair(arg, file, &key_at, "reputation target")?;
            Ok(Effect::RepAdd { target, delta })
        }
        "rep_set" => {
            let (target, value) = parse_id_i32_pair(arg, file, &key_at, "reputation target")?;
            Ok(Effect::RepSet { target, value })
        }
        "xp_add" => {
            let amount = arg
                .as_i64()
                .filter(|n| (1..=MAX_XP).contains(n))
                .ok_or_else(|| Box::new(Problem::error(file, "bad_xp", &key_at, format!("\"xp_add\" must be a positive integer in 1..={MAX_XP}"))))?;
            Ok(Effect::XpAdd(amount))
        }
        "perk_unlock" => parse_req_id(arg, file, &key_at, "perk id").map(Effect::PerkUnlock),
        "emit" => parse_req_id(arg, file, &key_at, "event name").map(Effect::Emit),
        "timeline" => {
            let path = arg
                .as_str()
                .filter(|s| safe_timeline_ref(s))
                .ok_or_else(|| Box::new(Problem::error(file, "bad_timeline", &key_at, "\"timeline\" must be a safe relative path or identifier (no '..', '\\', ':' or leading '/')")))?;
            Ok(Effect::Timeline(path.to_owned()))
        }
        "music_mood" => {
            let mood = arg
                .as_str()
                .filter(|s| valid_id(s, 32))
                .ok_or_else(|| Box::new(Problem::error(file, "bad_mood", &key_at, "\"music_mood\" must match [a-z][a-z0-9_]{0,31}")))?;
            Ok(Effect::MusicMood(mood.to_owned()))
        }
        other => Err(Box::new(Problem::error(file, "unknown_effect", &key_at, format!("unknown story effect \"{other}\" (valid effects: {VALID_EFFECTS})")))),
    }
}

fn parse_req_id(v: &Json, file: &str, at: &str, what: &str) -> Result<String, Box<Problem>> {
    v.as_str()
        .filter(|s| valid_id(s, MAX_ID_LEN))
        .map(str::to_owned)
        .ok_or_else(|| Box::new(Problem::error(file, "bad_id", at, format!("{what} must match [a-z][a-z0-9_]{{0,63}}"))))
}

fn parse_cmp_op(v: &Json, file: &str, at: &str) -> Result<CmpOp, Box<Problem>> {
    v.as_str()
        .and_then(CmpOp::parse_str)
        .ok_or_else(|| Box::new(Problem::error(file, "bad_op", at, "comparison operator must be one of: eq, ne, lt, lte, gt, gte")))
}

fn parse_named_cmp(v: &Json, file: &str, at: &str, what: &str) -> Result<(String, CmpOp, i32), Box<Problem>> {
    let Some([name_v, op_v, val_v]) = v.as_array() else {
        return Err(Box::new(Problem::error(file, "bad_guard", at, format!("expected [{what}, op, integer]"))));
    };
    let name = parse_req_id(name_v, file, &format!("{at}[0]"), what)?;
    let op = parse_cmp_op(op_v, file, &format!("{at}[1]"))?;
    let val = parse_i32(Some(val_v), file, &format!("{at}[2]"), MIN_STORY_INT, MAX_STORY_INT)?;
    Ok((name, op, val))
}

fn parse_id_i32_pair(v: &Json, file: &str, at: &str, what: &str) -> Result<(String, i32), Box<Problem>> {
    let Some([name_v, val_v]) = v.as_array() else {
        return Err(Box::new(Problem::error(file, "bad_effect", at, format!("expected [{what}, integer]"))));
    };
    let name = parse_req_id(name_v, file, &format!("{at}[0]"), what)?;
    let val = parse_i32(Some(val_v), file, &format!("{at}[1]"), MIN_STORY_INT, MAX_STORY_INT)?;
    Ok((name, val))
}

fn parse_item_pair(v: &Json, file: &str, at: &str) -> Result<(String, u64), Box<Problem>> {
    let Some([item_v, count_v]) = v.as_array() else {
        return Err(Box::new(Problem::error(file, "bad_item_pair", at, "expected [item_id, count]")));
    };
    let item = parse_req_id(item_v, file, &format!("{at}[0]"), "item id")?;
    let count = count_v
        .as_u64()
        .filter(|c| (1..=MAX_ITEM_COUNT).contains(c))
        .ok_or_else(|| Box::new(Problem::error(file, "out_of_range", &format!("{at}[1]"), format!("item count must be an integer in 1..={MAX_ITEM_COUNT}"))))?;
    Ok((item, count))
}

fn safe_timeline_ref(s: &str) -> bool {
    if s.is_empty() || s.len() > 256 || s.starts_with('/') || s.ends_with('/') || s.contains('\\') || s.contains(':') || has_hidden_chars(s) {
        return false;
    }
    s.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.'))
}
