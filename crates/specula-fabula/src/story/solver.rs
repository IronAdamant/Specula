//! Bounded deterministic behavioral reachability solver (`MAX_SOLVER_STATES = 4,096`,
//! `MAX_SOLVER_EDGES = 32,768`) over Story + Reputation + RPG arithmetic.
//!
//! Performs FIFO `VecDeque` BFS with a `BTreeSet` visited set over projected abstract states
//! `(beat, flags, vars, visited, rep, rpg_xp/level/perks, story_quests)`:
//! - Applies real `on_enter` / `do` effects, 1-hop rational reputation spillover, RPG XP level-ups,
//!   and interval-checked attribute/derived stats.
//! - Uses 3-valued Kleene logic (`True | False | Unknown`) so external guards (`has_item`, quests
//!   not driven by the story, or absent `reputation.json`/`rpg.json`) never trigger false positives
//!   while compound guards (`all`) still catch provably impossible internal branches.
//! - Stops cleanly when either budget is hit, sets `truncated = true`, and refuses to flag
//!   unvisited nodes as unreachable.

use super::solver_explain::build_unreachable_diagnostics;
use super::{CmpOp, Cond, Effect, QuestStatus, Story, MAX_SOLVER_EDGES, MAX_SOLVER_STATES};
use crate::report::{clamp_i32, clamp_i64, Problem};
use crate::reputation::Reputation;
use crate::rpg::{Interval, Rpg, MAX_XP};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Result of running the bounded Story+Reputation+RPG behavioral reachability solver.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReachabilityReport {
    pub states_explored: usize,
    pub edges_explored: usize,
    pub truncated: bool,
    pub reachable_beats: BTreeSet<String>,
    pub reachable_endings: BTreeSet<String>,
    pub reachable_choices: BTreeSet<(String, String)>,
    pub unreachable_beats: Vec<String>,
    pub unreachable_endings: Vec<String>,
    pub unreachable_choices: Vec<(String, String)>,
    pub external_guards_assumed: BTreeSet<String>,
    pub problems: Vec<Problem>,
}

/// Runs the bounded behavioral reachability solver with the default specification budgets
/// (`MAX_SOLVER_STATES = 4,096`, `MAX_SOLVER_EDGES = 32,768`).
pub fn solve_reachability(
    story: &Story,
    file: &str,
    reputation: Option<&Reputation>,
    rpg: Option<&Rpg>,
) -> ReachabilityReport {
    solve_reachability_with_budget(story, file, reputation, rpg, MAX_SOLVER_STATES, MAX_SOLVER_EDGES)
}

/// Runs the bounded behavioral reachability solver with explicit state and edge budgets.
pub fn solve_reachability_with_budget(
    story: &Story,
    file: &str,
    reputation: Option<&Reputation>,
    rpg: Option<&Rpg>,
    max_states: usize,
    max_edges: usize,
) -> ReachabilityReport {
    let mut solver = Solver::new(story, file, reputation, rpg, max_states, max_edges);
    solver.run()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriBool {
    True,
    False,
    Unknown,
}

impl TriBool {
    fn not(self) -> TriBool {
        match self {
            TriBool::True => TriBool::False,
            TriBool::False => TriBool::True,
            TriBool::Unknown => TriBool::Unknown,
        }
    }

    fn is_satisfiable(self) -> bool {
        self != TriBool::False
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct AbsState {
    beat: usize,
    flags: Vec<bool>,
    vars: Vec<i32>,
    visited: Vec<bool>,
    rep: Vec<i32>,
    rpg_xp: i64,
    rpg_level: i32,
    rpg_perks: Vec<bool>,
    quests_active: Vec<bool>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct BeatMetrics {
    pub(super) flags_true: BTreeSet<String>,
    pub(super) flags_false: BTreeSet<String>,
    pub(super) visited_true: BTreeSet<String>,
    pub(super) vars: BTreeMap<String, (i32, i32)>,
    pub(super) rep: BTreeMap<String, (i32, i32)>,
    pub(super) rep_tiers: BTreeMap<String, BTreeSet<String>>,
    pub(super) level: Option<(i32, i32)>,
    pub(super) stats: BTreeMap<String, (i32, i32)>,
    pub(super) perks_achievable: BTreeSet<String>,
    pub(super) quests_active: BTreeSet<String>,
    pub(super) quests_none: BTreeSet<String>,
}

impl BeatMetrics {
    fn update_range(map: &mut BTreeMap<String, (i32, i32)>, key: &str, lo: i32, hi: i32) {
        map.entry(key.to_owned())
            .and_modify(|(mn, mx)| {
                *mn = (*mn).min(lo);
                *mx = (*mx).max(hi);
            })
            .or_insert((lo, hi));
    }
}

struct Scope {
    beats: Vec<String>,
    beat_idx: BTreeMap<String, usize>,
    flags: Vec<String>,
    flag_idx: BTreeMap<String, usize>,
    vars: Vec<String>,
    var_idx: BTreeMap<String, usize>,
    visited: Vec<String>,
    visited_idx: BTreeMap<String, usize>,
    rep: Vec<String>,
    rep_idx: BTreeMap<String, usize>,
    track_rpg: bool,
    rpg_topo: Vec<String>,
    perks: Vec<String>,
    perk_idx: BTreeMap<String, usize>,
    watched_stats: Vec<String>,
    quests: Vec<String>,
    quest_idx: BTreeMap<String, usize>,
    driven_quests: BTreeSet<String>,
    external_hook_targets: Vec<usize>,
    external_channels: BTreeSet<&'static str>,
}

#[derive(Default)]
struct ScopeCollector {
    flags: BTreeSet<String>,
    vars: BTreeSet<String>,
    visited: BTreeSet<String>,
    rep: BTreeSet<String>,
    stats: BTreeSet<String>,
    perks: BTreeSet<String>,
    guard_quests: BTreeSet<String>,
    driven_quests: BTreeSet<String>,
    external_channels: BTreeSet<&'static str>,
    uses_rpg: bool,
}

impl ScopeCollector {
    fn collect_effects(&mut self, effects: &[Effect]) {
        for eff in effects {
            match eff {
                Effect::QuestStart(q) => {
                    self.driven_quests.insert(q.clone());
                    self.external_channels.insert("quest_start");
                }
                Effect::QuestSignal(_) => {
                    self.external_channels.insert("quest_signal");
                }
                Effect::Dialogue(_) => {
                    self.external_channels.insert("dialogue");
                }
                Effect::Emit(_) => {
                    self.external_channels.insert("emit");
                }
                Effect::PerkUnlock(p) => {
                    self.perks.insert(p.clone());
                }
                _ => {}
            }
        }
    }

    fn collect_cond(&mut self, cond: &Cond) {
        match cond {
            Cond::Flag(f) => {
                self.flags.insert(f.clone());
            }
            Cond::Var { name, .. } => {
                self.vars.insert(name.clone());
            }
            Cond::BeatVisited(b) => {
                self.visited.insert(b.clone());
            }
            Cond::Quest { quest, status } if *status != QuestStatus::Done => {
                self.guard_quests.insert(quest.clone());
            }
            Cond::Rep { target, .. } | Cond::RepTier { target, .. } => {
                self.rep.insert(target.clone());
            }
            Cond::Level { .. } => {
                self.uses_rpg = true;
            }
            Cond::Stat { stat, .. } => {
                self.uses_rpg = true;
                self.stats.insert(stat.clone());
            }
            Cond::Perk(p) => {
                self.uses_rpg = true;
                self.perks.insert(p.clone());
            }
            Cond::All(parts) | Cond::Any(parts) => {
                for part in parts {
                    self.collect_cond(part);
                }
            }
            Cond::Not(inner) => self.collect_cond(inner),
            Cond::HasItem { .. } | Cond::Quest { .. } => {}
        }
    }
}

impl Scope {
    fn build(story: &Story, reputation: Option<&Reputation>, rpg: Option<&Rpg>) -> Scope {
        let beats: Vec<String> = story.beats.keys().cloned().collect();
        let beat_idx = index_map(&beats);

        // Only quests started by an `Effect::QuestStart` inside this story belong in
        // `driven_quests`; externally started `quest_hooks` stay `Unknown` in guards instead of
        // assuming `False`.
        let mut col = ScopeCollector::default();
        if !story.quest_hooks.is_empty() {
            col.external_channels.insert("quest_hooks");
        }
        for beat in story.beats.values() {
            col.collect_effects(&beat.on_enter);
            for choice in &beat.choices {
                if let Some(guard) = &choice.guard {
                    col.collect_cond(guard);
                }
                col.collect_effects(&choice.effects);
            }
        }

        let flags: Vec<String> = col.flags.into_iter().collect();
        let vars: Vec<String> = col.vars.into_iter().filter(|v| story.vars.contains_key(v)).collect();
        let visited: Vec<String> = col.visited.into_iter().filter(|b| story.beats.contains_key(b)).collect();
        let rep: Vec<String> = match reputation {
            Some(r) => col.rep.into_iter().filter(|t| r.subject(t).is_some()).collect(),
            None => Vec::new(),
        };
        let track_rpg = rpg.is_some() && col.uses_rpg;
        let rpg_topo = if track_rpg {
            rpg.and_then(|r| r.derived_topo_order().ok())
                .map(|order| order.into_iter().map(str::to_owned).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let perks: Vec<String> = match rpg {
            Some(r) if track_rpg => col.perks.into_iter().filter(|p| r.perks.contains_key(p)).collect(),
            _ => Vec::new(),
        };
        let watched_stats: Vec<String> = match rpg {
            Some(r) if track_rpg => col
                .stats
                .into_iter()
                .filter(|s| r.attributes.contains_key(s) || r.derived.contains_key(s))
                .collect(),
            _ => Vec::new(),
        };
        let quests: Vec<String> = col.guard_quests.into_iter().filter(|q| col.driven_quests.contains(q)).collect();
        let external_hook_targets: Vec<usize> = story
            .quest_hooks
            .iter()
            .filter(|(q, _)| !col.driven_quests.contains(*q))
            .filter_map(|(_, target)| beat_idx.get(target).copied())
            .collect::<BTreeSet<usize>>()
            .into_iter()
            .collect();

        Scope {
            beat_idx,
            flag_idx: index_map(&flags),
            var_idx: index_map(&vars),
            visited_idx: index_map(&visited),
            rep_idx: index_map(&rep),
            perk_idx: index_map(&perks),
            quest_idx: index_map(&quests),
            beats,
            flags,
            vars,
            visited,
            rep,
            track_rpg,
            rpg_topo,
            perks,
            watched_stats,
            quests,
            driven_quests: col.driven_quests,
            external_hook_targets,
            external_channels: col.external_channels,
        }
    }
}

fn index_map(items: &[String]) -> BTreeMap<String, usize> {
    items.iter().enumerate().map(|(i, s)| (s.clone(), i)).collect()
}

struct Solver<'a> {
    story: &'a Story,
    file: &'a str,
    reputation: Option<&'a Reputation>,
    rpg: Option<&'a Rpg>,
    scope: Scope,
    max_states: usize,
    max_edges: usize,
    visited: BTreeSet<AbsState>,
    queue: VecDeque<AbsState>,
    edges_explored: usize,
    truncated: bool,
    reachable_beats: BTreeSet<String>,
    reachable_endings: BTreeSet<String>,
    reachable_choices: BTreeSet<(String, String)>,
    external_guards_assumed: BTreeSet<String>,
    metrics: BTreeMap<String, BeatMetrics>,
}

impl<'a> Solver<'a> {
    fn new(
        story: &'a Story,
        file: &'a str,
        reputation: Option<&'a Reputation>,
        rpg: Option<&'a Rpg>,
        max_states: usize,
        max_edges: usize,
    ) -> Solver<'a> {
        let scope = Scope::build(story, reputation, rpg);
        Solver {
            story,
            file,
            reputation,
            rpg,
            scope,
            max_states,
            max_edges,
            visited: BTreeSet::new(),
            queue: VecDeque::new(),
            edges_explored: 0,
            truncated: false,
            reachable_beats: BTreeSet::new(),
            reachable_endings: BTreeSet::new(),
            reachable_choices: BTreeSet::new(),
            external_guards_assumed: BTreeSet::new(),
            metrics: BTreeMap::new(),
        }
    }

    fn base_state(&self, beat: usize) -> AbsState {
        let vars = self
            .scope
            .vars
            .iter()
            .map(|name| self.story.vars.get(name).map_or(0, |d| clamp_i32(d.default, d.min, d.max)))
            .collect();
        let rep = self
            .scope
            .rep
            .iter()
            .map(|name| self.reputation.and_then(|r| r.subject(name)).map_or(0, |s| s.initial))
            .collect();
        let (rpg_level, rpg_xp) = match self.rpg {
            Some(r) if self.scope.track_rpg => {
                let lvl = r.start_level.clamp(1, r.max_level.max(1));
                let xp = r.xp_curve.get((lvl - 1) as usize).copied().unwrap_or(0);
                (lvl, xp)
            }
            _ => (0, 0),
        };
        AbsState {
            beat,
            flags: vec![false; self.scope.flags.len()],
            vars,
            visited: vec![false; self.scope.visited.len()],
            rep,
            rpg_xp,
            rpg_level,
            rpg_perks: vec![false; self.scope.perks.len()],
            quests_active: vec![false; self.scope.quests.len()],
        }
    }

    fn enqueue(&mut self, state: AbsState) -> bool {
        if self.visited.contains(&state) {
            return true;
        }
        if self.visited.len() >= self.max_states {
            self.truncated = true;
            return false;
        }
        self.visited.insert(state.clone());
        self.queue.push_back(state);
        true
    }

    fn seed_entry(&mut self, beat_id: &str, active_quest: Option<&str>) {
        let Some(&idx) = self.scope.beat_idx.get(beat_id) else { return };
        let mut st = self.base_state(idx);
        if let Some(q) = active_quest {
            if let Some(&q_idx) = self.scope.quest_idx.get(q) {
                st.quests_active[q_idx] = true;
            }
        }
        let _ = self.enter_and_follow_hooks(st, idx, false);
    }

    fn run(&mut self) -> ReachabilityReport {
        let story = self.story;
        self.seed_entry(&story.start, None);
        if !self.truncated {
            for (quest, target) in &story.quest_hooks {
                let active = self.scope.driven_quests.contains(quest).then_some(quest.as_str());
                self.seed_entry(target, active);
                if self.truncated {
                    break;
                }
            }
        }

        while !self.truncated {
            let Some(state) = self.queue.pop_front() else { break };
            let beat_id = self.scope.beats[state.beat].clone();
            let Some(beat) = story.beats.get(&beat_id) else { continue };

            self.reachable_beats.insert(beat_id.clone());
            if beat.ending {
                self.reachable_endings.insert(beat_id.clone());
            }

            let stat_intervals = self.compute_stat_intervals(&state);
            self.record_metrics(&beat_id, &state, &stat_intervals);

            if beat.ending {
                continue;
            }

            // Externally started `quest_hooks` can fire from any reachable non-ending state,
            // preserving flags, vars, visited beats, reputation, and RPG progress earned so far.
            let ext_hook_count = self.scope.external_hook_targets.len();
            for hi in 0..ext_hook_count {
                let hook_idx = self.scope.external_hook_targets[hi];
                if hook_idx != state.beat && !self.transition_to(&state, hook_idx) {
                    break;
                }
            }
            if self.truncated {
                break;
            }

            if !beat.choices.is_empty() {
                for choice in &beat.choices {
                    let ok = match &choice.guard {
                        None => true,
                        Some(guard) => self.eval_cond(guard, &state, &stat_intervals).is_satisfiable(),
                    };
                    if !ok {
                        continue;
                    }
                    self.reachable_choices.insert((beat_id.clone(), choice.id.clone()));
                    let mut post = state.clone();
                    let triggered_hooks = self.apply_effects(&mut post, &choice.effects);

                    if let Some(next_id) = &choice.next {
                        if let Some(&next_idx) = self.scope.beat_idx.get(next_id) {
                            if !self.transition_to(&post, next_idx) {
                                break;
                            }
                        }
                    }
                    for hook_idx in triggered_hooks {
                        let same_as_next = choice.next.as_deref().and_then(|n| self.scope.beat_idx.get(n)).copied() == Some(hook_idx);
                        if !same_as_next && !self.transition_to(&post, hook_idx) {
                            break;
                        }
                    }
                    if self.truncated {
                        break;
                    }
                }
            } else if let Some(next_id) = &beat.next {
                if let Some(&next_idx) = self.scope.beat_idx.get(next_id) {
                    let _ = self.transition_to(&state, next_idx);
                }
            }
        }

        let mut report = ReachabilityReport {
            states_explored: self.visited.len(),
            edges_explored: self.edges_explored,
            truncated: self.truncated,
            reachable_beats: self.reachable_beats.clone(),
            reachable_endings: self.reachable_endings.clone(),
            reachable_choices: self.reachable_choices.clone(),
            unreachable_beats: Vec::new(),
            unreachable_endings: Vec::new(),
            unreachable_choices: Vec::new(),
            external_guards_assumed: self.external_guards_assumed.clone(),
            problems: Vec::new(),
        };

        if !self.truncated {
            build_unreachable_diagnostics(
                self.story,
                self.file,
                self.reputation,
                self.rpg,
                &self.metrics,
                &self.scope.external_channels,
                &mut report,
            );
        }
        report
    }

    fn transition_to(&mut self, base: &AbsState, target_idx: usize) -> bool {
        self.enter_and_follow_hooks(base.clone(), target_idx, true)
    }

    /// Enters `target_idx` from `base`, enqueues the resulting state, and follows arbitrarily
    /// chained `on_enter` `QuestStart` hooks via a bounded worklist without discarding hooks.
    fn enter_and_follow_hooks(&mut self, base: AbsState, target_idx: usize, count_initial_edge: bool) -> bool {
        let mut pending: VecDeque<(AbsState, usize, bool)> = VecDeque::new();
        pending.push_back((base, target_idx, count_initial_edge));
        while let Some((mut next, idx, count_edge)) = pending.pop_front() {
            if count_edge {
                if self.edges_explored >= self.max_edges {
                    self.truncated = true;
                    return false;
                }
                self.edges_explored += 1;
            }
            let hooks = self.enter_beat(&mut next, idx);
            if self.visited.contains(&next) {
                continue;
            }
            if !self.enqueue(next.clone()) {
                return false;
            }
            for hook_idx in hooks {
                if hook_idx != idx {
                    pending.push_back((next.clone(), hook_idx, true));
                }
            }
        }
        true
    }

    fn enter_beat(&self, state: &mut AbsState, beat_idx: usize) -> Vec<usize> {
        state.beat = beat_idx;
        let beat_id = &self.scope.beats[beat_idx];
        if let Some(&v_idx) = self.scope.visited_idx.get(beat_id) {
            state.visited[v_idx] = true;
        }
        if let Some(beat) = self.story.beats.get(beat_id) {
            self.apply_effects(state, &beat.on_enter)
        } else {
            Vec::new()
        }
    }

    fn apply_effects(&self, state: &mut AbsState, effects: &[Effect]) -> Vec<usize> {
        let mut triggered_hooks = Vec::new();
        for eff in effects {
            match eff {
                Effect::FlagSet(f) => {
                    if let Some(&idx) = self.scope.flag_idx.get(f) {
                        state.flags[idx] = true;
                    }
                }
                Effect::FlagClear(f) => {
                    if let Some(&idx) = self.scope.flag_idx.get(f) {
                        state.flags[idx] = false;
                    }
                }
                Effect::VarSet { name, value } => {
                    if let Some(&idx) = self.scope.var_idx.get(name) {
                        let clamped = self.story.vars.get(name).map_or(*value, |d| clamp_i32(*value, d.min, d.max));
                        state.vars[idx] = clamped;
                    }
                }
                Effect::VarAdd { name, delta } => {
                    if let Some(&idx) = self.scope.var_idx.get(name) {
                        let raw = i64::from(state.vars[idx]).saturating_add(i64::from(*delta));
                        let clamped = match self.story.vars.get(name) {
                            Some(d) => clamp_i64(raw, i64::from(d.min), i64::from(d.max)) as i32,
                            None => raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                        };
                        state.vars[idx] = clamped;
                    }
                }
                Effect::RepAdd { target, delta } => {
                    if let Some(rep) = self.reputation {
                        if let Some(subject) = rep.subject(target) {
                            if let Some(&idx) = self.scope.rep_idx.get(target) {
                                state.rep[idx] = clamp_i64(
                                    i64::from(state.rep[idx]).saturating_add(i64::from(*delta)),
                                    i64::from(subject.bounds.min),
                                    i64::from(subject.bounds.max),
                                ) as i32;
                            }
                            for sp in &subject.spillover {
                                if sp.den == 0 {
                                    continue;
                                }
                                let spill = (i64::from(*delta) * i64::from(sp.num)) / i64::from(sp.den);
                                if spill == 0 {
                                    continue;
                                }
                                if let Some(&s_idx) = self.scope.rep_idx.get(&sp.target) {
                                    if let Some(other) = rep.subject(&sp.target) {
                                        state.rep[s_idx] = clamp_i64(
                                            i64::from(state.rep[s_idx]).saturating_add(spill),
                                            i64::from(other.bounds.min),
                                            i64::from(other.bounds.max),
                                        ) as i32;
                                    }
                                }
                            }
                        }
                    }
                }
                Effect::RepSet { target, value } => {
                    if let Some(rep) = self.reputation {
                        if let Some(subject) = rep.subject(target) {
                            if let Some(&idx) = self.scope.rep_idx.get(target) {
                                state.rep[idx] = clamp_i32(*value, subject.bounds.min, subject.bounds.max);
                            }
                        }
                    }
                }
                Effect::XpAdd(amount) => {
                    if self.scope.track_rpg {
                        if let Some(rpg) = self.rpg {
                            let cap = rpg.max_xp_cap().min(MAX_XP);
                            state.rpg_xp = state.rpg_xp.saturating_add(*amount).min(cap).max(state.rpg_xp);
                            state.rpg_level = rpg.level_for_xp(state.rpg_xp).max(state.rpg_level);
                        }
                    }
                }
                Effect::PerkUnlock(p) => {
                    if self.scope.track_rpg {
                        if let Some(&idx) = self.scope.perk_idx.get(p) {
                            state.rpg_perks[idx] = true;
                        }
                    }
                }
                Effect::QuestStart(q) => {
                    if let Some(&idx) = self.scope.quest_idx.get(q) {
                        state.quests_active[idx] = true;
                    }
                    if let Some(hook_beat) = self.story.quest_hooks.get(q) {
                        if let Some(&h_idx) = self.scope.beat_idx.get(hook_beat) {
                            triggered_hooks.push(h_idx);
                        }
                    }
                }
                _ => {}
            }
        }
        triggered_hooks
    }

    fn compute_stat_intervals(&self, state: &AbsState) -> BTreeMap<String, Interval> {
        let mut out = BTreeMap::new();
        let Some(rpg) = self.rpg.filter(|_| self.scope.track_rpg) else {
            return out;
        };
        let levels_gained = i64::from((state.rpg_level - rpg.start_level).max(0));
        let spendable = levels_gained.saturating_mul(i64::from(rpg.points_per_level));
        let earned_perk_pts = levels_gained.saturating_mul(i64::from(rpg.perk_points_per_level));

        let owned_perks: BTreeSet<&str> = self
            .scope
            .perks
            .iter()
            .enumerate()
            .filter_map(|(i, p)| state.rpg_perks[i].then_some(p.as_str()))
            .collect();

        for (attr_id, def) in &rpg.attributes {
            let (fixed_perk, buy_lo, buy_hi) = perk_bonus_bounds(rpg, attr_id, &owned_perks, state.rpg_level, earned_perk_pts);
            let equip = rpg.equip_bonus_interval(attr_id, state.rpg_level);
            let base_fixed = i64::from(def.base)
                .saturating_add(levels_gained.saturating_mul(i64::from(def.per_level)))
                .saturating_add(fixed_perk);
            let lo = clamp_i64(
                base_fixed.saturating_add(buy_lo).saturating_add(equip.lo),
                i64::from(def.min),
                i64::from(def.max),
            );
            let hi = clamp_i64(
                base_fixed.saturating_add(spendable).saturating_add(buy_hi).saturating_add(equip.hi),
                i64::from(def.min),
                i64::from(def.max),
            );
            out.insert(attr_id.clone(), Interval::new(lo, hi));
        }

        for id in &self.scope.rpg_topo {
            let Some(def) = rpg.derived.get(id) else { continue };
            let raw = def.expr.eval_interval(&|name| {
                if name == "level" {
                    Some(Interval::point(i64::from(state.rpg_level)))
                } else {
                    out.get(name).copied()
                }
            });
            if let Ok(iv) = raw {
                let (fixed_perk, buy_lo, buy_hi) = perk_bonus_bounds(rpg, id, &owned_perks, state.rpg_level, earned_perk_pts);
                let equip = rpg.equip_bonus_interval(id, state.rpg_level);
                let lo = iv.lo.saturating_add(fixed_perk).saturating_add(buy_lo).saturating_add(equip.lo);
                let hi = iv.hi.saturating_add(fixed_perk).saturating_add(buy_hi).saturating_add(equip.hi);
                out.insert(id.clone(), Interval::new(lo, hi).clamp_opt(def.min, def.max));
            }
        }
        out
    }

    fn can_buy_perk(&self, perk_id: &str, state: &AbsState, stat_intervals: &BTreeMap<String, Interval>) -> bool {
        let Some(rpg) = self.rpg else { return false };
        let levels_gained = i64::from((state.rpg_level - rpg.start_level).max(0));
        let earned_pts = levels_gained.saturating_mul(i64::from(rpg.perk_points_per_level));

        let mut stack = vec![perk_id];
        let mut needed: BTreeSet<&str> = BTreeSet::new();
        while let Some(id) = stack.pop() {
            if self.scope.perk_idx.get(id).is_some_and(|&i| state.rpg_perks[i]) {
                continue;
            }
            if !needed.insert(id) {
                continue;
            }
            let Some(def) = rpg.perks.get(id) else { return false };
            if def.min_level > state.rpg_level {
                return false;
            }
            for (attr, &req_val) in &def.attr_req {
                let max_have = stat_intervals.get(attr).map_or(i64::MIN, |iv| iv.hi);
                if max_have < i64::from(req_val) {
                    return false;
                }
            }
            for req in &def.requires {
                stack.push(req.as_str());
            }
        }
        let total_cost: i64 = needed
            .iter()
            .filter_map(|id| rpg.perks.get(*id))
            .map(|p| i64::from(p.cost))
            .sum();
        total_cost <= earned_pts
    }

    fn eval_cond(&mut self, cond: &Cond, state: &AbsState, stat_intervals: &BTreeMap<String, Interval>) -> TriBool {
        match cond {
            Cond::Flag(name) => match self.scope.flag_idx.get(name) {
                Some(&i) => bool_to_tri(state.flags[i]),
                None => TriBool::False,
            },
            Cond::Var { name, op, value } => match self.scope.var_idx.get(name) {
                Some(&i) => bool_to_tri(op.eval(state.vars[i], *value)),
                None => TriBool::False,
            },
            Cond::BeatVisited(beat) => match self.scope.visited_idx.get(beat) {
                Some(&i) => bool_to_tri(state.visited[i]),
                None => TriBool::False,
            },
            Cond::Quest { quest, status } => {
                if *status == QuestStatus::Done {
                    self.external_guards_assumed.insert(format!("quest:{quest}=done"));
                    return TriBool::Unknown;
                }
                match self.scope.quest_idx.get(quest) {
                    Some(&i) => {
                        if state.quests_active[i] {
                            // Once started by the story, `quaestio` can externally complete the
                            // quest (`active` -> `done`), so `active` is Unknown (never false-
                            // locking `not(active)`), while `none` is provably False.
                            match status {
                                QuestStatus::None => TriBool::False,
                                QuestStatus::Active => {
                                    self.external_guards_assumed.insert(format!("quest:{quest}=active"));
                                    TriBool::Unknown
                                }
                                QuestStatus::Done => TriBool::Unknown,
                            }
                        } else {
                            bool_to_tri(*status == QuestStatus::None)
                        }
                    }
                    None => {
                        self.external_guards_assumed.insert(format!("quest:{quest}={}", status.as_str()));
                        TriBool::Unknown
                    }
                }
            }
            Cond::HasItem { item, count } => {
                self.external_guards_assumed.insert(format!("has_item:{item}>={count}"));
                TriBool::Unknown
            }
            Cond::Rep { target, op, value } => {
                if self.reputation.is_none() {
                    self.external_guards_assumed.insert(format!("reputation:{target}"));
                    return TriBool::Unknown;
                }
                match self.scope.rep_idx.get(target) {
                    Some(&i) => bool_to_tri(op.eval(state.rep[i], *value)),
                    None => TriBool::False,
                }
            }
            Cond::RepTier { target, tier } => {
                let Some(rep) = self.reputation else {
                    self.external_guards_assumed.insert(format!("reputation_tier:{target}"));
                    return TriBool::Unknown;
                };
                match self.scope.rep_idx.get(target) {
                    Some(&i) => bool_to_tri(rep.tier_for(target, state.rep[i]).is_some_and(|t| t.id == *tier)),
                    None => TriBool::False,
                }
            }
            Cond::Level { op, value } => {
                if !self.scope.track_rpg {
                    self.external_guards_assumed.insert("rpg:level".to_owned());
                    return TriBool::Unknown;
                }
                bool_to_tri(op.eval(state.rpg_level, *value))
            }
            Cond::Stat { stat, op, value } => {
                if !self.scope.track_rpg {
                    self.external_guards_assumed.insert(format!("rpg:stat:{stat}"));
                    return TriBool::Unknown;
                }
                match stat_intervals.get(stat) {
                    Some(&iv) => eval_interval_cmp(iv, *op, i64::from(*value)),
                    None => TriBool::False,
                }
            }
            Cond::Perk(perk) => {
                if !self.scope.track_rpg {
                    self.external_guards_assumed.insert(format!("rpg:perk:{perk}"));
                    return TriBool::Unknown;
                }
                if self.scope.perk_idx.get(perk).is_some_and(|&i| state.rpg_perks[i]) {
                    TriBool::True
                } else if self.can_buy_perk(perk, state, stat_intervals) {
                    TriBool::Unknown
                } else {
                    TriBool::False
                }
            }
            Cond::All(parts) => {
                let mut saw_unknown = false;
                for part in parts {
                    match self.eval_cond(part, state, stat_intervals) {
                        TriBool::False => return TriBool::False,
                        TriBool::Unknown => saw_unknown = true,
                        TriBool::True => {}
                    }
                }
                if saw_unknown { TriBool::Unknown } else { TriBool::True }
            }
            Cond::Any(parts) => {
                let mut saw_unknown = false;
                for part in parts {
                    match self.eval_cond(part, state, stat_intervals) {
                        TriBool::True => return TriBool::True,
                        TriBool::Unknown => saw_unknown = true,
                        TriBool::False => {}
                    }
                }
                if saw_unknown { TriBool::Unknown } else { TriBool::False }
            }
            Cond::Not(inner) => self.eval_cond(inner, state, stat_intervals).not(),
        }
    }

    fn record_metrics(&mut self, beat_id: &str, state: &AbsState, stat_intervals: &BTreeMap<String, Interval>) {
        let achievable_perks: Vec<String> = if self.scope.track_rpg {
            self.scope
                .perks
                .iter()
                .enumerate()
                .filter(|&(i, p)| state.rpg_perks[i] || self.can_buy_perk(p, state, stat_intervals))
                .map(|(_, p)| p.clone())
                .collect()
        } else {
            Vec::new()
        };

        let m = self.metrics.entry(beat_id.to_owned()).or_default();
        for (i, flag) in self.scope.flags.iter().enumerate() {
            if state.flags[i] {
                m.flags_true.insert(flag.clone());
            } else {
                m.flags_false.insert(flag.clone());
            }
        }
        for (i, beat) in self.scope.visited.iter().enumerate() {
            if state.visited[i] {
                m.visited_true.insert(beat.clone());
            }
        }
        for (i, var) in self.scope.vars.iter().enumerate() {
            BeatMetrics::update_range(&mut m.vars, var, state.vars[i], state.vars[i]);
        }
        for (i, target) in self.scope.rep.iter().enumerate() {
            let score = state.rep[i];
            BeatMetrics::update_range(&mut m.rep, target, score, score);
            if let Some(tier) = self.reputation.and_then(|r| r.tier_for(target, score)) {
                m.rep_tiers.entry(target.clone()).or_default().insert(tier.id.clone());
            }
        }
        for (i, quest) in self.scope.quests.iter().enumerate() {
            if state.quests_active[i] {
                m.quests_active.insert(quest.clone());
            } else {
                m.quests_none.insert(quest.clone());
            }
        }
        if self.scope.track_rpg {
            m.level = Some(match m.level {
                Some((lo, hi)) => (lo.min(state.rpg_level), hi.max(state.rpg_level)),
                None => (state.rpg_level, state.rpg_level),
            });
            for stat in &self.scope.watched_stats {
                if let Some(&iv) = stat_intervals.get(stat) {
                    let lo = iv.lo.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                    let hi = iv.hi.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                    BeatMetrics::update_range(&mut m.stats, stat, lo, hi);
                }
            }
            for p in achievable_perks {
                m.perks_achievable.insert(p);
            }
        }
    }
}

fn perk_bonus_bounds(rpg: &Rpg, stat_id: &str, owned: &BTreeSet<&str>, level: i32, earned_pts: i64) -> (i64, i64, i64) {
    let mut fixed = 0i64;
    let mut buy_lo = 0i64;
    let mut buy_hi = 0i64;
    for (p_id, perk) in &rpg.perks {
        let Some(&b) = perk.bonuses.get(stat_id) else { continue };
        if owned.contains(p_id.as_str()) {
            fixed = fixed.saturating_add(i64::from(b));
        } else if perk.min_level <= level && i64::from(perk.cost) <= earned_pts {
            if b < 0 {
                buy_lo = buy_lo.saturating_add(i64::from(b));
            } else {
                buy_hi = buy_hi.saturating_add(i64::from(b));
            }
        }
    }
    (fixed, buy_lo, buy_hi)
}

fn bool_to_tri(v: bool) -> TriBool {
    if v { TriBool::True } else { TriBool::False }
}

fn eval_interval_cmp(iv: Interval, op: CmpOp, rhs: i64) -> TriBool {
    match op {
        CmpOp::Eq => {
            if iv.lo == rhs && iv.hi == rhs {
                TriBool::True
            } else if rhs < iv.lo || rhs > iv.hi {
                TriBool::False
            } else {
                TriBool::Unknown
            }
        }
        CmpOp::Ne => {
            if iv.lo == rhs && iv.hi == rhs {
                TriBool::False
            } else if rhs < iv.lo || rhs > iv.hi {
                TriBool::True
            } else {
                TriBool::Unknown
            }
        }
        CmpOp::Lt => {
            if iv.hi < rhs {
                TriBool::True
            } else if iv.lo >= rhs {
                TriBool::False
            } else {
                TriBool::Unknown
            }
        }
        CmpOp::Lte => {
            if iv.hi <= rhs {
                TriBool::True
            } else if iv.lo > rhs {
                TriBool::False
            } else {
                TriBool::Unknown
            }
        }
        CmpOp::Gt => {
            if iv.lo > rhs {
                TriBool::True
            } else if iv.hi <= rhs {
                TriBool::False
            } else {
                TriBool::Unknown
            }
        }
        CmpOp::Gte => {
            if iv.lo >= rhs {
                TriBool::True
            } else if iv.hi < rhs {
                TriBool::False
            } else {
                TriBool::Unknown
            }
        }
    }
}
