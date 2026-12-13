//! Static structural validation, cross-system reference checks, Tarjan exitless-cycle detection,
//! and meaningless-choice detection for `specula.story.v1`.

use super::{Beat, Cond, Effect, Story};
use crate::report::{join_path, ExternalRefs, Problem, Severity};
use crate::reputation::Reputation;
use crate::rpg::Rpg;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Controls whether graph-level soundness findings (`unreachable_ending`, `exitless_cycle`) are
/// reported as warnings (single-file draft writes) or errors (full project verification).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValidationMode {
    #[default]
    Draft,
    Strict,
}

/// Optional cross-system context for validating story references against sibling project files.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckContext<'a> {
    pub mode: ValidationMode,
    pub reputation: Option<&'a Reputation>,
    pub rpg: Option<&'a Rpg>,
    pub external: Option<&'a ExternalRefs>,
}

struct Validator<'a> {
    story: &'a Story,
    file: &'a str,
    declared_flags: BTreeSet<&'a str>,
    ctx: CheckContext<'a>,
    problems: Vec<Problem>,
}

pub(crate) fn validate_story(story: &Story, file: &str, ctx: CheckContext<'_>) -> Vec<Problem> {
    let mut v = Validator {
        story,
        file,
        declared_flags: story.flags.iter().map(String::as_str).collect(),
        ctx,
        problems: Vec::new(),
    };
    v.run();
    v.problems
}

impl<'a> Validator<'a> {
    fn run(&mut self) {
        if !self.story.beats.contains_key(&self.story.start) {
            self.problems.push(Problem::error(
                self.file,
                "missing_start",
                "start",
                format!("start beat \"{}\" does not exist in \"beats\"", self.story.start),
            ));
        }
        for (quest, target) in &self.story.quest_hooks {
            let at = format!("quest_hooks.{quest}");
            if !self.story.beats.contains_key(target) {
                self.problems.push(Problem::error(
                    self.file,
                    "unknown_beat",
                    &at,
                    format!("quest hook \"{quest}\" points to missing beat \"{target}\""),
                ));
            }
            if let Some(known_quests) = self.ctx.external.and_then(|e| e.quests.as_ref()) {
                if !known_quests.contains(quest) {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_quest",
                        &at,
                        format!("quest hook references unknown quest \"{quest}\""),
                    ));
                }
            }
        }

        for (sp_id, sp) in &self.story.speakers {
            if let Some(voice) = &sp.voice {
                if !crate::voice::is_builtin_voice_preset(voice) {
                    self.problems.push(
                        Problem::warning(
                            self.file,
                            "unknown_voice_preset",
                            &format!("speakers.{sp_id}.voice"),
                            format!(
                                "speaker \"{sp_id}\" names unknown babble voice preset \"{voice}\"; runtime babble will stay silent unless a custom VoiceProvider handles it (built-in presets: {}; timbres: {})",
                                crate::voice::BUILTIN_VOICE_PRESETS.join(", "),
                                crate::voice::BUILTIN_VOICE_TIMBRES.join(", "),
                            ),
                        )
                        .with_hint("Use a built-in babble preset or timbre shorthand, or omit \"voice\" for captions-only."),
                    );
                }
            }
        }

        for (beat_id, beat) in &self.story.beats {
            self.validate_beat(beat_id, beat);
        }

        let reachable = self.story.statically_reachable();
        for (beat_id, beat) in &self.story.beats {
            if !reachable.contains(beat_id.as_str()) {
                let at = format!("beats.{beat_id}");
                if beat.ending {
                    let msg = format!("ending \"{beat_id}\" can never be reached: no path from the start beat or any quest hook leads there");
                    let p = if self.ctx.mode == ValidationMode::Strict {
                        Problem::error(self.file, "unreachable_ending", &at, msg)
                    } else {
                        Problem::warning(self.file, "unreachable_ending", &at, msg)
                    }
                    .with_hint(format!("Connect a beat's \"next\" or a choice to \"{beat_id}\", or remove the unused ending."));
                    self.problems.push(p);
                } else {
                    self.problems.push(
                        Problem::warning(
                            self.file,
                            "unreachable_beat",
                            &at,
                            format!("beat \"{beat_id}\" is unreachable from the start beat or any quest hook"),
                        )
                        .with_hint("Wire a transition to this beat from a reachable beat or quest hook, or remove it."),
                    );
                }
            }
        }

        for cycle in find_exitless_cycles(self.story, &reachable) {
            let first = cycle[0];
            let at = format!("beats.{first}");
            let chain = if cycle.len() == 1 {
                format!("\"{first}\" -> \"{first}\"")
            } else {
                let mut parts: Vec<String> = cycle.iter().map(|b| format!("\"{b}\"")).collect();
                parts.push(format!("\"{first}\""));
                parts.join(" -> ")
            };
            let severity = if self.ctx.mode == ValidationMode::Strict { Severity::Error } else { Severity::Warning };
            let hint = if severity == Severity::Error {
                "Players entering this loop can never finish the story; add an exit choice or transition."
            } else {
                "Add a choice or transition out of this loop leading to an ending or exit beat."
            };
            self.problems.push(Problem {
                file: self.file.to_owned(),
                severity,
                code: "exitless_cycle".to_owned(),
                at,
                message: format!("beats {chain} form an exitless loop with no path to any ending or exit"),
                hint: Some(hint.to_owned()),
                offset: None,
            });
        }
    }

    fn validate_beat(&mut self, beat_id: &str, beat: &Beat) {
        let at = format!("beats.{beat_id}");
        if let Some(sp) = &beat.speaker {
            if !self.story.speakers.contains_key(sp) {
                self.problems.push(Problem::error(
                    self.file,
                    "unknown_speaker",
                    &join_path(&at, "speaker"),
                    format!("beat \"{beat_id}\" names unknown speaker \"{sp}\""),
                ));
            }
        }
        for (i, cap) in beat.lines.iter().enumerate() {
            match &cap.speaker {
                Some(sp) if !self.story.speakers.contains_key(sp) => {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_speaker",
                        &format!("{at}.lines[{i}].speaker"),
                        format!("caption line \"{}\" names unknown speaker \"{sp}\"", cap.line.key),
                    ));
                }
                None if beat.speaker.is_none() => {
                    self.problems.push(Problem::error(
                        self.file,
                        "missing_speaker",
                        &format!("{at}.lines[{i}]"),
                        format!("caption line \"{}\" has no speaker and beat \"{beat_id}\" has no default speaker", cap.line.key),
                    ));
                }
                _ => {}
            }
        }
        if beat.ending {
            if !beat.choices.is_empty() {
                self.problems.push(Problem::error(
                    self.file,
                    "ending_has_choices",
                    &join_path(&at, "choices"),
                    format!("ending beat \"{beat_id}\" cannot have choices"),
                ));
            }
            if beat.next.is_some() {
                self.problems.push(Problem::error(
                    self.file,
                    "ending_has_next",
                    &join_path(&at, "next"),
                    format!("ending beat \"{beat_id}\" cannot have a \"next\" beat"),
                ));
            }
        } else {
            if beat.ending_kind.is_some() {
                self.problems.push(Problem::error(
                    self.file,
                    "ending_kind_without_ending",
                    &join_path(&at, "ending_kind"),
                    format!("beat \"{beat_id}\" sets \"ending_kind\" without \"ending\": true"),
                ));
            }
            if !beat.choices.is_empty() && beat.next.is_some() {
                self.problems.push(Problem::error(
                    self.file,
                    "both_choices_and_next",
                    &at,
                    format!("beat \"{beat_id}\" cannot define both \"choices\" and \"next\""),
                ));
            }
            if beat.choices.is_empty() && beat.next.is_none() {
                self.problems.push(Problem::warning(
                    self.file,
                    "dead_end_beat",
                    &at,
                    format!("beat \"{beat_id}\" is not marked as an ending, has no choices, and has no \"next\" beat"),
                ));
            }
        }
        if let Some(next) = &beat.next {
            if !self.story.beats.contains_key(next) {
                self.problems.push(Problem::error(
                    self.file,
                    "unknown_beat",
                    &join_path(&at, "next"),
                    format!("beat \"{beat_id}\" leads to missing beat \"{next}\""),
                ));
            }
        }

        for (i, eff) in beat.on_enter.iter().enumerate() {
            self.validate_effect(&format!("{at}.on_enter[{i}]"), eff);
        }

        let mut seen = BTreeSet::new();
        for (i, choice) in beat.choices.iter().enumerate() {
            let choice_at = format!("{at}.choices[{i}]");
            if !seen.insert(choice.id.as_str()) {
                self.problems.push(Problem::error(
                    self.file,
                    "duplicate_choice",
                    &join_path(&choice_at, "id"),
                    format!("choice id \"{}\" is used twice on beat \"{beat_id}\"", choice.id),
                ));
            }
            if let Some(next) = &choice.next {
                if !self.story.beats.contains_key(next) {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_beat",
                        &join_path(&choice_at, "next"),
                        format!("choice \"{}\" on beat \"{beat_id}\" leads to missing beat \"{next}\"", choice.id),
                    ));
                }
            }
            if let Some(guard) = &choice.guard {
                self.validate_cond(&join_path(&choice_at, "if"), guard);
            }
            for (j, eff) in choice.effects.iter().enumerate() {
                self.validate_effect(&format!("{choice_at}.do[{j}]"), eff);
            }
        }

        check_meaningless_choices(self.file, beat_id, beat, &mut self.problems);
    }

    fn validate_cond(&mut self, at: &str, cond: &Cond) {
        match cond {
            Cond::Flag(name) => {
                if !self.declared_flags.is_empty() && !self.declared_flags.contains(name.as_str()) {
                    self.problems.push(Problem::warning(
                        self.file,
                        "undeclared_flag",
                        at,
                        format!("guard checks flag \"{name}\", which is not listed in \"flags\""),
                    ));
                }
            }
            Cond::Var { name, .. } => {
                if !self.story.vars.contains_key(name) {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_var",
                        at,
                        format!("guard references undeclared story variable \"{name}\""),
                    ));
                }
            }
            Cond::BeatVisited(beat) => {
                if !self.story.beats.contains_key(beat) {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_beat",
                        at,
                        format!("guard checks \"beat_visited\" for missing beat \"{beat}\""),
                    ));
                }
            }
            Cond::Quest { quest, .. } => {
                if let Some(known) = self.ctx.external.and_then(|e| e.quests.as_ref()) {
                    if !known.contains(quest) {
                        self.problems.push(Problem::error(self.file, "unknown_quest", at, format!("guard references unknown quest \"{quest}\"")));
                    }
                }
            }
            Cond::HasItem { item, .. } => {
                if let Some(known) = self.ctx.external.and_then(|e| e.items.as_ref()) {
                    if !known.contains(item) {
                        self.problems.push(Problem::error(self.file, "unknown_item", at, format!("guard references unknown item \"{item}\"")));
                    }
                }
            }
            Cond::Rep { target, .. } => {
                if let Some(rep) = self.ctx.reputation {
                    if rep.subject(target).is_none() {
                        self.problems.push(Problem::error(
                            self.file,
                            "unknown_faction",
                            at,
                            format!("guard references unknown reputation faction/NPC \"{target}\""),
                        ));
                    }
                }
            }
            Cond::RepTier { target, tier } => {
                if let Some(rep) = self.ctx.reputation {
                    if rep.subject(target).is_none() {
                        self.problems.push(Problem::error(
                            self.file,
                            "unknown_faction",
                            at,
                            format!("guard references unknown reputation faction/NPC \"{target}\""),
                        ));
                    } else if !rep.has_tier(target, tier) {
                        self.problems.push(Problem::error(
                            self.file,
                            "unknown_tier",
                            at,
                            format!("guard references unknown reputation tier \"{tier}\" for \"{target}\""),
                        ));
                    }
                }
            }
            Cond::Level { .. } => {}
            Cond::Stat { stat, .. } => {
                if let Some(rpg) = self.ctx.rpg {
                    if !rpg.attributes.contains_key(stat) && !rpg.derived.contains_key(stat) {
                        self.problems.push(Problem::error(
                            self.file,
                            "unknown_stat",
                            at,
                            format!("guard references unknown RPG attribute or derived stat \"{stat}\""),
                        ));
                    }
                }
            }
            Cond::Perk(perk) => {
                if let Some(rpg) = self.ctx.rpg {
                    if !rpg.perks.contains_key(perk) {
                        self.problems.push(Problem::error(self.file, "unknown_perk", at, format!("guard references unknown RPG perk \"{perk}\"")));
                    }
                }
            }
            Cond::All(parts) | Cond::Any(parts) => {
                for part in parts {
                    self.validate_cond(at, part);
                }
            }
            Cond::Not(inner) => self.validate_cond(at, inner),
        }
    }

    fn validate_effect(&mut self, at: &str, effect: &Effect) {
        match effect {
            Effect::FlagSet(name) | Effect::FlagClear(name) => {
                if !self.declared_flags.is_empty() && !self.declared_flags.contains(name.as_str()) {
                    self.problems.push(Problem::warning(
                        self.file,
                        "undeclared_flag",
                        at,
                        format!("effect touches flag \"{name}\", which is not listed in \"flags\""),
                    ));
                }
            }
            Effect::VarSet { name, .. } | Effect::VarAdd { name, .. } => {
                if !self.story.vars.contains_key(name) {
                    self.problems.push(Problem::error(
                        self.file,
                        "unknown_var",
                        at,
                        format!("effect modifies undeclared story variable \"{name}\""),
                    ));
                }
            }
            Effect::QuestStart(quest) => {
                if let Some(known) = self.ctx.external.and_then(|e| e.quests.as_ref()) {
                    if !known.contains(quest) {
                        self.problems.push(Problem::error(self.file, "unknown_quest", at, format!("effect starts unknown quest \"{quest}\"")));
                    }
                }
            }
            Effect::Dialogue(graph) => {
                if let Some(known) = self.ctx.external.and_then(|e| e.dialogues.as_ref()) {
                    if !known.contains(graph) {
                        self.problems.push(Problem::error(self.file, "unknown_dialogue", at, format!("effect opens unknown dialogue graph \"{graph}\"")));
                    }
                }
            }
            Effect::Give { item, .. } | Effect::Take { item, .. } => {
                if let Some(known) = self.ctx.external.and_then(|e| e.items.as_ref()) {
                    if !known.contains(item) {
                        self.problems.push(Problem::error(self.file, "unknown_item", at, format!("effect references unknown item \"{item}\"")));
                    }
                }
            }
            Effect::Learn(ability) => {
                if let Some(known) = self.ctx.external.and_then(|e| e.abilities.as_ref()) {
                    if !known.contains(ability) {
                        self.problems.push(Problem::error(self.file, "unknown_ability", at, format!("effect teaches unknown ability \"{ability}\"")));
                    }
                }
            }
            Effect::RepAdd { target, .. } | Effect::RepSet { target, .. } => {
                if let Some(rep) = self.ctx.reputation {
                    if rep.subject(target).is_none() {
                        self.problems.push(Problem::error(
                            self.file,
                            "unknown_faction",
                            at,
                            format!("effect modifies unknown reputation faction/NPC \"{target}\""),
                        ));
                    }
                }
            }
            Effect::PerkUnlock(perk) => {
                if let Some(rpg) = self.ctx.rpg {
                    if !rpg.perks.contains_key(perk) {
                        self.problems.push(Problem::error(self.file, "unknown_perk", at, format!("effect unlocks unknown RPG perk \"{perk}\"")));
                    }
                }
            }
            Effect::Timeline(path) => {
                if let Some(known) = self.ctx.external.and_then(|e| e.timelines.as_ref()) {
                    if !known.contains(path) {
                        self.problems.push(Problem::error(self.file, "unknown_timeline", at, format!("effect triggers unknown timeline \"{path}\"")));
                    }
                }
            }
            Effect::QuestSignal(_) | Effect::XpAdd(_) | Effect::Emit(_) | Effect::MusicMood(_) => {}
        }
    }
}

type ChoiceSignature<'a> = (Option<&'a str>, Vec<&'a Effect>);

/// Flags pairs/groups of choices on the same beat that share the exact same `next` beat and
/// identical observable state effects.
fn check_meaningless_choices(file: &str, beat_id: &str, beat: &Beat, problems: &mut Vec<Problem>) {
    if beat.choices.len() < 2 {
        return;
    }
    let mut groups: BTreeMap<ChoiceSignature<'_>, Vec<(usize, &str)>> = BTreeMap::new();
    for (idx, choice) in beat.choices.iter().enumerate() {
        let state_effects: Vec<&Effect> = choice.effects.iter().filter(|e| e.is_state_effect()).collect();
        groups.entry((choice.next.as_deref(), state_effects)).or_default().push((idx, choice.id.as_str()));
    }
    let mut dup_groups: Vec<(usize, Option<&str>, Vec<&str>)> = groups
        .into_iter()
        .filter(|(_, members)| members.len() >= 2)
        .map(|((next, _), members)| {
            let first_idx = members[0].0;
            let ids = members.into_iter().map(|(_, id)| id).collect();
            (first_idx, next, ids)
        })
        .collect();
    dup_groups.sort_by_key(|(idx, _, _)| *idx);

    let at = format!("beats.{beat_id}.choices");
    for (_, next, ids) in dup_groups {
        let names = format_choice_list(&ids);
        let msg = match next {
            Some(target) => format!("choices {names} on beat \"{beat_id}\" all go to \"{target}\" with no different state effect"),
            None => format!("choices {names} on beat \"{beat_id}\" all end the beat with no different state effect"),
        };
        problems.push(
            Problem::warning(file, "meaningless_choice", &at, msg)
                .with_hint("Give each choice a distinct \"next\" beat or distinct \"do\" state effects, or collapse duplicates."),
        );
    }
}

fn format_choice_list(ids: &[&str]) -> String {
    match ids {
        [] => String::new(),
        [a] => format!("\"{a}\""),
        [a, b] => format!("\"{a}\" and \"{b}\""),
        many => {
            let head = many[..many.len() - 1].iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
            format!("{head}, and \"{}\"", many[many.len() - 1])
        }
    }
}

/// Finds all strongly connected components within `reachable` that contain at least one cycle and
/// have NO static path to any ending, pause beat, or exit choice (`next: null`).
pub(crate) fn find_exitless_cycles<'a>(story: &'a Story, reachable: &BTreeSet<&'a str>) -> Vec<Vec<&'a str>> {
    let mut rev: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    let mut can_exit: BTreeSet<&'a str> = BTreeSet::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();

    for &id in reachable {
        let Some(beat) = story.beats.get(id) else { continue };
        let direct_exit = beat.ending
            || (beat.choices.is_empty() && beat.next.is_none())
            || beat.choices.iter().any(|c| c.next.is_none());
        if direct_exit && can_exit.insert(id) {
            queue.push_back(id);
        }
        let targets = beat.next.as_deref().into_iter().chain(beat.choices.iter().filter_map(|c| c.next.as_deref()));
        for target in targets {
            if let Some((k, _)) = story.beats.get_key_value(target) {
                if reachable.contains(k.as_str()) {
                    rev.entry(k.as_str()).or_default().push(id);
                }
            }
        }
    }

    while let Some(node) = queue.pop_front() {
        for &prev in rev.get(node).into_iter().flatten() {
            if can_exit.insert(prev) {
                queue.push_back(prev);
            }
        }
    }

    let mut trapped_adj: BTreeMap<&'a str, BTreeSet<&'a str>> = BTreeMap::new();
    for &id in reachable {
        if can_exit.contains(id) {
            continue;
        }
        let Some(beat) = story.beats.get(id) else { continue };
        let mut outs = BTreeSet::new();
        let targets = beat.next.as_deref().into_iter().chain(beat.choices.iter().filter_map(|c| c.next.as_deref()));
        for target in targets {
            if let Some((k, _)) = story.beats.get_key_value(target) {
                if reachable.contains(k.as_str()) && !can_exit.contains(k.as_str()) {
                    outs.insert(k.as_str());
                }
            }
        }
        trapped_adj.insert(id, outs);
    }

    let mut tarjan = Tarjan {
        adj: &trapped_adj,
        index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        on_stack: BTreeSet::new(),
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for &node in trapped_adj.keys() {
        if !tarjan.indices.contains_key(node) {
            tarjan.strongconnect(node);
        }
    }

    let mut cycles: Vec<Vec<&'a str>> = tarjan
        .sccs
        .into_iter()
        .filter(|scc| scc.len() > 1 || (scc.len() == 1 && trapped_adj.get(scc[0]).is_some_and(|outs| outs.contains(scc[0]))))
        .collect();
    cycles.sort_by_key(|scc| scc[0]);
    cycles
}

struct Tarjan<'g, 'a> {
    adj: &'g BTreeMap<&'a str, BTreeSet<&'a str>>,
    index: usize,
    indices: BTreeMap<&'a str, usize>,
    lowlink: BTreeMap<&'a str, usize>,
    on_stack: BTreeSet<&'a str>,
    stack: Vec<&'a str>,
    sccs: Vec<Vec<&'a str>>,
}

impl<'a> Tarjan<'_, 'a> {
    fn strongconnect(&mut self, v: &'a str) {
        let v_idx = self.index;
        self.index += 1;
        self.indices.insert(v, v_idx);
        self.lowlink.insert(v, v_idx);
        self.stack.push(v);
        self.on_stack.insert(v);

        if let Some(neighbors) = self.adj.get(v) {
            for &w in neighbors {
                if !self.indices.contains_key(w) {
                    self.strongconnect(w);
                    let w_low = self.lowlink[w];
                    if let Some(v_low) = self.lowlink.get_mut(v) {
                        *v_low = (*v_low).min(w_low);
                    }
                } else if self.on_stack.contains(w) {
                    let w_idx = self.indices[w];
                    if let Some(v_low) = self.lowlink.get_mut(v) {
                        *v_low = (*v_low).min(w_idx);
                    }
                }
            }
        }

        if self.lowlink[v] == v_idx {
            let mut scc = Vec::new();
            while let Some(w) = self.stack.pop() {
                self.on_stack.remove(w);
                scc.push(w);
                if w == v {
                    break;
                }
            }
            scc.sort_unstable();
            self.sccs.push(scc);
        }
    }
}
