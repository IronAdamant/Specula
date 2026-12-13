//! Plain-English diagnostic explanations for guard-unreachable endings, choices, and beats
//! found by the bounded behavioral reachability solver.

use super::solver::{BeatMetrics, ReachabilityReport};
use super::{Choice, CmpOp, Cond, Effect, QuestStatus, Story};
use crate::report::Problem;
use crate::reputation::Reputation;
use crate::rpg::Rpg;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) fn build_unreachable_diagnostics(
    story: &Story,
    file: &str,
    reputation: Option<&Reputation>,
    rpg: Option<&Rpg>,
    metrics: &BTreeMap<String, BeatMetrics>,
    external_channels: &BTreeSet<&'static str>,
    report: &mut ReachabilityReport,
) {
    let static_reach = story.statically_reachable();
    let stat_bounds: BTreeMap<String, (i32, i32)> = rpg.map(Rpg::stat_bounds_map).unwrap_or_default();

    // 1. Statically reachable choices on behaviorally reached beats that could never be taken.
    for (beat_id, beat) in &story.beats {
        if !report.reachable_beats.contains(beat_id) {
            continue;
        }
        let m = metrics.get(beat_id);
        for (idx, choice) in beat.choices.iter().enumerate() {
            if report.reachable_choices.contains(&(beat_id.clone(), choice.id.clone())) {
                continue;
            }
            report.unreachable_choices.push((beat_id.clone(), choice.id.clone()));
            let reason = match (&choice.guard, m) {
                (Some(guard), Some(bm)) => explain_guard(guard, bm, "here"),
                (Some(guard), None) => format!("requires {}", guard.describe()),
                (None, _) => "its guard could never be satisfied".to_owned(),
            };
            report.problems.push(
                Problem::warning(
                    file,
                    "guard_unreachable_choice",
                    &format!("beats.{beat_id}.choices[{idx}]"),
                    format!("choice \"{}\" on beat \"{beat_id}\" can never be taken: {reason}", choice.id),
                )
                .with_hint("Lower the guard threshold or add an earlier beat/choice that grants the required state."),
            );
        }
    }

    // 2. Statically reachable beats and endings never reached by any valid execution path.
    for (beat_id, beat) in &story.beats {
        if !static_reach.contains(beat_id.as_str()) || report.reachable_beats.contains(beat_id) {
            continue;
        }
        let frontiers = find_blocking_frontier_choices(story, beat_id, &report.reachable_beats, &report.reachable_choices);
        let ext_frontier = if !external_channels.is_empty() {
            frontiers
                .iter()
                .copied()
                .find(|&(fb_id, choice)| match (&choice.guard, metrics.get(fb_id)) {
                    (Some(guard), Some(bm)) => could_hold_with_external_channels(guard, bm, external_channels, reputation, rpg, &stat_bounds),
                    _ => false,
                })
        } else {
            None
        };
        let shown_frontier = ext_frontier.or_else(|| frontiers.first().copied());
        let detail = match shown_frontier {
            Some((fb_id, choice)) => {
                let why = match (&choice.guard, metrics.get(fb_id)) {
                    (Some(guard), Some(bm)) => explain_guard(guard, bm, "from start"),
                    (Some(guard), None) => format!("requires {}", guard.describe()),
                    (None, _) => "cannot be taken from any reachable state".to_owned(),
                };
                format!("choice \"{}\" on beat \"{fb_id}\" {why}", choice.id)
            }
            None => "no valid sequence of guards from start leads here".to_owned(),
        };

        let at = format!("beats.{beat_id}");
        if beat.ending {
            report.unreachable_endings.push(beat_id.clone());
            // When the story invokes external channels (dialogue, quests, emit, quest_hooks),
            // check EVERY frontier choice leading to this ending (`R2-M1`). If ANY frontier choice
            // is plausibly satisfiable within configured `reputation`/`rpg` limits (and dialogue
            // channel presence for `Flag`), downgrade to Warning. Provably impossible bounds (e.g.,
            // `Rep >= 500` over `max = 100`, `Level >= 50` over `max_level = 20`) or closed-world
            // violations (`var`/`visited`/driven `quest`) remain hard Errors.
            if ext_frontier.is_some() {
                let channels: Vec<&str> = external_channels.iter().copied().collect();
                report.problems.push(
                    Problem::warning(
                        file,
                        "guard_unreachable_ending",
                        &at,
                        format!(
                            "ending \"{beat_id}\" was not reached from story.json alone: {detail} (note: story uses external channels [{}] that may satisfy this guard externally)",
                            channels.join(", ")
                        ),
                    )
                    .with_hint("Verify in a live run that external modules grant the required reputation, RPG, or dialogue flag state, or adjust the guard threshold."),
                );
            } else {
                report.problems.push(
                    Problem::error(
                        file,
                        "guard_unreachable_ending",
                        &at,
                        format!("ending \"{beat_id}\" can never be reached: {detail}"),
                    )
                    .with_hint("Adjust the blocking guard threshold or provide enough story effects along reachable paths to satisfy it."),
                );
            }
        } else {
            report.unreachable_beats.push(beat_id.clone());
            report.problems.push(
                Problem::warning(
                    file,
                    "guard_unreachable_beat",
                    &at,
                    format!("beat \"{beat_id}\" can never be reached: {detail}"),
                )
                .with_hint("Adjust the blocking guard or add an alternate reachable path to this beat."),
            );
        }
    }
}

/// Walks backwards in the static beat graph from `target` through unreached beats to collect ALL
/// deterministic frontier choices `(reached_beat_id, blocked_choice)` gating access to `target`.
fn find_blocking_frontier_choices<'a>(
    story: &'a Story,
    target: &'a str,
    reachable_beats: &BTreeSet<String>,
    reachable_choices: &BTreeSet<(String, String)>,
) -> Vec<(&'a str, &'a Choice)> {
    let mut rev_linear: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    let mut rev_choices: BTreeMap<&'a str, Vec<(&'a str, &'a Choice)>> = BTreeMap::new();
    for (id, beat) in &story.beats {
        if let Some(next) = &beat.next {
            rev_linear.entry(next.as_str()).or_default().push(id.as_str());
        }
        for eff in &beat.on_enter {
            if let Effect::QuestStart(q) = eff {
                if let Some(hook_beat) = story.quest_hooks.get(q) {
                    rev_linear.entry(hook_beat.as_str()).or_default().push(id.as_str());
                }
            }
        }
        for choice in &beat.choices {
            if let Some(next) = &choice.next {
                rev_choices.entry(next.as_str()).or_default().push((id.as_str(), choice));
            }
            for eff in &choice.effects {
                if let Effect::QuestStart(q) = eff {
                    if let Some(hook_beat) = story.quest_hooks.get(q) {
                        rev_choices.entry(hook_beat.as_str()).or_default().push((id.as_str(), choice));
                    }
                }
            }
        }
    }

    let mut seen: BTreeSet<&'a str> = BTreeSet::new();
    let mut seen_frontiers: BTreeSet<(&'a str, &'a str)> = BTreeSet::new();
    let mut out: Vec<(&'a str, &'a Choice)> = Vec::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    seen.insert(target);
    queue.push_back(target);

    while let Some(node) = queue.pop_front() {
        if let Some(incoming) = rev_choices.get(node) {
            for &(from_id, choice) in incoming {
                if reachable_beats.contains(from_id) && !reachable_choices.contains(&(from_id.to_owned(), choice.id.clone())) {
                    if seen_frontiers.insert((from_id, choice.id.as_str())) {
                        out.push((from_id, choice));
                    }
                } else if !reachable_beats.contains(from_id) && seen.insert(from_id) {
                    queue.push_back(from_id);
                }
            }
        }
        if let Some(preds) = rev_linear.get(node) {
            for &from_id in preds {
                if !reachable_beats.contains(from_id) && seen.insert(from_id) {
                    queue.push_back(from_id);
                }
            }
        }
    }
    out
}

/// Explains why `cond` could not be satisfied given the best/worst values observed in `m`.
fn explain_guard(cond: &Cond, m: &BeatMetrics, where_label: &str) -> String {
    match cond {
        Cond::Rep { target, op, value } => explain_numeric(&format!("reputation.{target}"), *op, *value, m.rep.get(target).copied(), where_label),
        Cond::Var { name, op, value } => explain_numeric(&format!("var.{name}"), *op, *value, m.vars.get(name).copied(), where_label),
        Cond::Level { op, value } => explain_numeric("level", *op, *value, m.level, where_label),
        Cond::Stat { stat, op, value } => explain_numeric(&format!("stat.{stat}"), *op, *value, m.stats.get(stat).copied(), where_label),
        Cond::RepTier { target, tier } => match m.rep_tiers.get(target) {
            Some(tiers) if !tiers.is_empty() => {
                let got: Vec<&str> = tiers.iter().map(String::as_str).collect();
                format!("requires reputation.{target}.tier == \"{tier}\", reachable tier(s) {where_label}: [{}]", got.join(", "))
            }
            _ => format!("requires reputation.{target}.tier == \"{tier}\", which is never reached {where_label}"),
        },
        Cond::Flag(name) => {
            if !m.flags_true.contains(name) {
                format!("requires flag \"{name}\", which is never set on any path {where_label}")
            } else {
                format!("requires flag \"{name}\" alongside conflicting requirements")
            }
        }
        Cond::BeatVisited(beat) => {
            if !m.visited_true.contains(beat) {
                format!("requires visiting beat \"{beat}\" first, which never happens {where_label}")
            } else {
                format!("requires beat \"{beat}\" to be visited alongside conflicting requirements")
            }
        }
        Cond::Perk(perk) => {
            if !m.perks_achievable.contains(perk) {
                format!("requires perk \"{perk}\", which cannot be unlocked on any path {where_label}")
            } else {
                format!("requires perk \"{perk}\" alongside conflicting requirements")
            }
        }
        Cond::Quest { quest, status } => {
            let need = status.as_str();
            let got = match (m.quests_none.contains(quest), m.quests_active.contains(quest)) {
                (true, false) => "none",
                (false, true) => "active",
                (true, true) => "none or active",
                (false, false) => "unknown",
            };
            format!("requires quest.{quest} == \"{need}\", reachable state {where_label} is \"{got}\"")
        }
        Cond::Not(inner) => match inner.as_ref() {
            Cond::Flag(name) if !m.flags_false.contains(name) => {
                format!("requires flag \"{name}\" to be unset, but it is always set {where_label}")
            }
            other => format!("requires not ({}), which is never satisfied {where_label}", other.describe()),
        },
        Cond::All(parts) => {
            let failing: Vec<String> = parts
                .iter()
                .filter(|p| !atom_can_hold(p, m))
                .map(|p| explain_guard(p, m, where_label))
                .collect();
            if failing.is_empty() {
                format!("requires ({}), which cannot all hold at the same time {where_label}", cond.describe())
            } else {
                failing.join("; ")
            }
        }
        Cond::Any(parts) => {
            let details: Vec<String> = parts.iter().map(|p| explain_guard(p, m, where_label)).collect();
            format!("none of its alternatives can hold ({})", details.join("; "))
        }
        Cond::HasItem { item, count } => format!("requires item \"{item}\" >= {count}"),
    }
}

fn explain_numeric(label: &str, op: CmpOp, value: i32, range: Option<(i32, i32)>, where_label: &str) -> String {
    let req = format!("requires {label} {} {value}", op.symbol());
    let Some((lo, hi)) = range else {
        return format!("{req}, no value is reachable {where_label}");
    };
    match op {
        CmpOp::Gt | CmpOp::Gte => format!("{req}, best reachable {where_label} is {hi}"),
        CmpOp::Lt | CmpOp::Lte => format!("{req}, lowest reachable {where_label} is {lo}"),
        CmpOp::Eq => {
            if lo == hi {
                format!("{req}, reachable value {where_label} is always {lo}")
            } else {
                format!("{req}, reachable range {where_label} is {lo}..={hi}")
            }
        }
        CmpOp::Ne => format!("{req}, reachable value {where_label} is always {lo}"),
    }
}

fn atom_can_hold(cond: &Cond, m: &BeatMetrics) -> bool {
    match cond {
        Cond::Flag(f) => m.flags_true.contains(f),
        Cond::BeatVisited(b) => m.visited_true.contains(b),
        Cond::Perk(p) => m.perks_achievable.contains(p),
        Cond::Var { name, op, value } => m.vars.get(name).is_some_and(|&(lo, hi)| range_can_satisfy(lo, hi, *op, *value)),
        Cond::Rep { target, op, value } => m.rep.get(target).is_some_and(|&(lo, hi)| range_can_satisfy(lo, hi, *op, *value)),
        Cond::Level { op, value } => m.level.is_some_and(|(lo, hi)| range_can_satisfy(lo, hi, *op, *value)),
        Cond::Stat { stat, op, value } => m.stats.get(stat).is_some_and(|&(lo, hi)| range_can_satisfy(lo, hi, *op, *value)),
        Cond::RepTier { target, tier } => m.rep_tiers.get(target).is_some_and(|ts| ts.contains(tier)),
        Cond::Quest { quest, status } => match status {
            QuestStatus::Active => m.quests_active.contains(quest),
            QuestStatus::None => m.quests_none.contains(quest),
            QuestStatus::Done => true,
        },
        Cond::Not(inner) => match inner.as_ref() {
            Cond::Flag(f) => m.flags_false.contains(f),
            _ => true,
        },
        Cond::All(parts) => parts.iter().all(|p| atom_can_hold(p, m)),
        Cond::Any(parts) => parts.iter().any(|p| atom_can_hold(p, m)),
        Cond::HasItem { .. } => true,
    }
}

fn range_can_satisfy(lo: i32, hi: i32, op: CmpOp, value: i32) -> bool {
    match op {
        CmpOp::Eq => lo <= value && value <= hi,
        CmpOp::Ne => !(lo == value && hi == value),
        CmpOp::Lt => lo < value,
        CmpOp::Lte => lo <= value,
        CmpOp::Gt => hi > value,
        CmpOp::Gte => hi >= value,
    }
}

fn negate_cmp(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
        CmpOp::Lt => CmpOp::Gte,
        CmpOp::Lte => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Lte,
        CmpOp::Gte => CmpOp::Lt,
    }
}

/// Returns `true` if `cond` could plausibly be satisfied when external modules (`colloquium`,
/// `quaestio`, `fama`, `gradus`) mutate external-mutable dimensions within configured
/// `reputation`/`rpg` bounds (`R2-M1`), while keeping strictly story-internal dimensions (`var`,
/// `beat_visited`, story-driven `quest`) and provably out-of-bounds thresholds closed-world.
fn could_hold_with_external_channels(
    cond: &Cond,
    m: &BeatMetrics,
    external_channels: &BTreeSet<&'static str>,
    reputation: Option<&Reputation>,
    rpg: Option<&Rpg>,
    stat_bounds: &BTreeMap<String, (i32, i32)>,
) -> bool {
    let check_rep = |target: &str, op: CmpOp, value: i32| -> bool {
        match reputation {
            Some(rep) => rep.subject(target).is_some_and(|s| range_can_satisfy(s.bounds.min, s.bounds.max, op, value)),
            None => true,
        }
    };
    let check_level = |op: CmpOp, value: i32| -> bool {
        match rpg {
            Some(r) => range_can_satisfy(1, r.max_level.max(1), op, value),
            None => true,
        }
    };
    let check_stat = |stat: &str, op: CmpOp, value: i32| -> bool {
        if rpg.is_some() {
            stat_bounds.get(stat).is_some_and(|&(lo, hi)| range_can_satisfy(lo, hi, op, value))
        } else {
            true
        }
    };
    match cond {
        // External dialogue (`colloquium`) can set `colloquium.flags`; without a `dialogue`
        // channel, flags stay closed-world inside `story.json`.
        Cond::Flag(_) => atom_can_hold(cond, m) || external_channels.contains("dialogue"),
        Cond::Rep { target, op, value } => check_rep(target, *op, *value),
        Cond::RepTier { target, tier } => match reputation {
            Some(rep) => rep.tiers_for(target).is_some_and(|ts| ts.iter().any(|t| t.id == *tier)),
            None => true,
        },
        Cond::Level { op, value } => check_level(*op, *value),
        Cond::Stat { stat, op, value } => check_stat(stat, *op, *value),
        Cond::Perk(perk) => match rpg {
            Some(r) => r.perks.get(perk).is_some_and(|p| {
                p.min_level <= r.max_level && p.attr_req.iter().all(|(a, &req)| r.attributes.get(a).is_some_and(|def| req <= def.max))
            }),
            None => true,
        },
        Cond::HasItem { .. } => true,
        Cond::Var { .. } | Cond::BeatVisited(_) | Cond::Quest { .. } => atom_can_hold(cond, m),
        Cond::Not(inner) => match inner.as_ref() {
            Cond::Rep { target, op, value } => check_rep(target, negate_cmp(*op), *value),
            Cond::RepTier { target, tier } => match reputation {
                Some(rep) => rep.tiers_for(target).is_some_and(|ts| ts.iter().any(|t| t.id != *tier)),
                None => true,
            },
            Cond::Level { op, value } => check_level(negate_cmp(*op), *value),
            Cond::Stat { stat, op, value } => check_stat(stat, negate_cmp(*op), *value),
            Cond::Perk(_) | Cond::HasItem { .. } => true,
            _ => atom_can_hold(cond, m),
        },
        Cond::All(parts) => parts.iter().all(|p| could_hold_with_external_channels(p, m, external_channels, reputation, rpg, stat_bounds)),
        Cond::Any(parts) => parts.iter().any(|p| could_hold_with_external_channels(p, m, external_channels, reputation, rpg, stat_bounds)),
    }
}
