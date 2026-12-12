//! Deterministic runtime story state machine (`props.story` single source of truth) and
//! built-in composite [`CombinedLookup`] implementation of [`StoryLookup`].

use super::{CaptionLine, Choice, Effect, Story, StoryLookup};
use crate::report::{clamp_i32, clamp_i64};
use crate::reputation::{Reputation, ReputationState};
use crate::rpg::{Rpg, RpgState};
use specula_core::hash::StableHasher;
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Structured runtime error returned by [`StoryState`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryError {
    pub code: &'static str,
    pub message: String,
}

impl StoryError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> StoryError {
        StoryError { code, message: message.into() }
    }
}

impl fmt::Display for StoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for StoryError {}

/// Result of entering a beat, choosing an option, or advancing a linear beat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOutcome {
    pub beat: String,
    pub entered_lines: Vec<CaptionLine>,
    /// All effects emitted during this transition (story-local effects are already applied to
    /// [`StoryState`]; cross-module and presentation effects are returned here for the host).
    pub effects: Vec<Effect>,
    pub ended: bool,
    pub ending_kind: Option<String>,
}

/// Deterministic runtime state for one active story (`props.story`).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct StoryState {
    pub story_id: String,
    pub current_beat: String,
    pub flags: BTreeSet<String>,
    pub vars: BTreeMap<String, i32>,
    pub visited: BTreeSet<String>,
    pub ended: bool,
    pub ending_beat: Option<String>,
    pub ending_kind: Option<String>,
}

impl StoryState {
    /// Starts `story` at its `start` beat, initializing declared variables to their defaults and
    /// applying `start`'s `on_enter` effects.
    pub fn start(story: &Story) -> Result<(StoryState, StepOutcome), StoryError> {
        StoryState::start_at(story, &story.start)
    }

    /// Starts `story` at a specific beat id (e.g. a `quest_hooks` entry point).
    pub fn start_at(story: &Story, beat_id: &str) -> Result<(StoryState, StepOutcome), StoryError> {
        let vars = story
            .vars
            .iter()
            .map(|(k, def)| (k.clone(), clamp_i32(def.default, def.min, def.max)))
            .collect();
        let mut state = StoryState {
            story_id: story.id.clone(),
            current_beat: String::new(),
            flags: BTreeSet::new(),
            vars,
            visited: BTreeSet::new(),
            ended: false,
            ending_beat: None,
            ending_kind: None,
        };
        let outcome = state.enter_beat(story, beat_id)?;
        Ok((state, outcome))
    }

    /// Enters `beat_id`, marks it visited, applies its story-local `on_enter` effects, and records
    /// ending state if `beat.ending` is true.
    pub fn enter_beat(&mut self, story: &Story, beat_id: &str) -> Result<StepOutcome, StoryError> {
        let Some(beat) = story.beats.get(beat_id) else {
            return Err(StoryError::new("unknown_beat", format!("beat \"{beat_id}\" does not exist in story \"{}\"", story.id)));
        };
        self.current_beat = beat_id.to_owned();
        self.visited.insert(beat_id.to_owned());
        for eff in &beat.on_enter {
            self.apply_story_effect(story, eff);
        }
        if beat.ending {
            self.ended = true;
            self.ending_beat = Some(beat_id.to_owned());
            self.ending_kind = beat.ending_kind.clone();
        } else {
            self.ended = false;
            self.ending_beat = None;
            self.ending_kind = None;
        }
        Ok(StepOutcome {
            beat: beat_id.to_owned(),
            entered_lines: beat.lines.clone(),
            effects: beat.on_enter.clone(),
            ended: self.ended,
            ending_kind: self.ending_kind.clone(),
        })
    }

    /// Returns every choice on the current beat whose `if` guard evaluates to `true` under `lookup`.
    pub fn available_choices<'a>(&self, story: &'a Story, lookup: &dyn StoryLookup) -> Result<Vec<&'a Choice>, StoryError> {
        if self.ended {
            return Ok(Vec::new());
        }
        let Some(beat) = story.beats.get(&self.current_beat) else {
            return Err(StoryError::new("unknown_beat", format!("current beat \"{}\" does not exist", self.current_beat)));
        };
        Ok(beat
            .choices
            .iter()
            .filter(|c| c.guard.as_ref().is_none_or(|g| g.eval(lookup)))
            .collect())
    }

    /// Evaluates `choice_id`'s guard against `lookup`, applies its `do` effects, and transitions to
    /// `choice.next` (applying the target beat's `on_enter` effects) or ends the branch when
    /// `choice.next` is `None`.
    pub fn choose(&mut self, story: &Story, choice_id: &str, lookup: &dyn StoryLookup) -> Result<StepOutcome, StoryError> {
        let choice = self.validate_choice(story, choice_id, lookup)?;
        self.apply_choice(story, choice)
    }

    /// Evaluates `choice_id`'s guard using this [`StoryState`] combined with optional live
    /// [`ReputationState`] and [`RpgState`], then applies effects and transitions cleanly without
    /// requiring a separate snapshot.
    pub fn choose_with_context(
        &mut self,
        story: &Story,
        choice_id: &str,
        reputation: Option<(&Reputation, &ReputationState)>,
        rpg: Option<(&Rpg, &RpgState)>,
    ) -> Result<StepOutcome, StoryError> {
        let choice = {
            let mut lookup = CombinedLookup::new(self);
            if let Some((def, st)) = reputation {
                lookup = lookup.with_reputation(def, st);
            }
            if let Some((def, st)) = rpg {
                lookup = lookup.with_rpg(def, st);
            }
            self.validate_choice(story, choice_id, &lookup)?
        };
        self.apply_choice(story, choice)
    }

    fn validate_choice<'a>(&self, story: &'a Story, choice_id: &str, lookup: &dyn StoryLookup) -> Result<&'a Choice, StoryError> {
        if self.ended {
            return Err(StoryError::new("story_ended", format!("story \"{}\" has already ended", story.id)));
        }
        let Some(beat) = story.beats.get(&self.current_beat) else {
            return Err(StoryError::new("unknown_beat", format!("current beat \"{}\" does not exist", self.current_beat)));
        };
        let Some(choice) = beat.choices.iter().find(|c| c.id == choice_id) else {
            return Err(StoryError::new("unknown_choice", format!("choice \"{choice_id}\" does not exist on beat \"{}\"", self.current_beat)));
        };
        if let Some(guard) = &choice.guard {
            if !guard.eval(lookup) {
                return Err(StoryError::new(
                    "guard_failed",
                    format!("choice \"{choice_id}\" on beat \"{}\" failed guard ({})", self.current_beat, guard.describe()),
                ));
            }
        }
        Ok(choice)
    }

    fn apply_choice(&mut self, story: &Story, choice: &Choice) -> Result<StepOutcome, StoryError> {
        let mut emitted = choice.effects.clone();
        for eff in &choice.effects {
            self.apply_story_effect(story, eff);
        }
        if let Some(next_id) = &choice.next {
            let mut next_outcome = self.enter_beat(story, next_id)?;
            emitted.append(&mut next_outcome.effects);
            next_outcome.effects = emitted;
            Ok(next_outcome)
        } else {
            self.ended = true;
            self.ending_beat = None;
            self.ending_kind = None;
            Ok(StepOutcome {
                beat: self.current_beat.clone(),
                entered_lines: Vec::new(),
                effects: emitted,
                ended: true,
                ending_kind: None,
            })
        }
    }

    /// Advances a linear (choice-free) beat to its declared `next` beat.
    pub fn advance(&mut self, story: &Story) -> Result<StepOutcome, StoryError> {
        if self.ended {
            return Err(StoryError::new("story_ended", format!("story \"{}\" has already ended", story.id)));
        }
        let Some(beat) = story.beats.get(&self.current_beat) else {
            return Err(StoryError::new("unknown_beat", format!("current beat \"{}\" does not exist", self.current_beat)));
        };
        if !beat.choices.is_empty() {
            return Err(StoryError::new(
                "choice_required",
                format!("beat \"{}\" requires selecting one of {} choice(s)", self.current_beat, beat.choices.len()),
            ));
        }
        let Some(next_id) = &beat.next else {
            return Err(StoryError::new("no_next_beat", format!("beat \"{}\" has no \"next\" beat to advance to", self.current_beat)));
        };
        self.enter_beat(story, next_id)
    }

    /// Applies one story-local effect (`flag_set`, `flag_clear`, `var_set`, `var_add`); ignores
    /// cross-module and presentation effects.
    pub fn apply_story_effect(&mut self, story: &Story, effect: &Effect) {
        match effect {
            Effect::FlagSet(f) => {
                self.flags.insert(f.clone());
            }
            Effect::FlagClear(f) => {
                self.flags.remove(f);
            }
            Effect::VarSet { name, value } => {
                let clamped = story.vars.get(name).map_or(*value, |def| clamp_i32(*value, def.min, def.max));
                self.vars.insert(name.clone(), clamped);
            }
            Effect::VarAdd { name, delta } => {
                let def = story.vars.get(name);
                let cur = self.vars.get(name).copied().unwrap_or_else(|| def.map_or(0, |d| d.default));
                let raw = i64::from(cur).saturating_add(i64::from(*delta));
                let clamped = match def {
                    Some(d) => clamp_i64(raw, i64::from(d.min), i64::from(d.max)) as i32,
                    None => raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                };
                self.vars.insert(name.clone(), clamped);
            }
            _ => {}
        }
    }

    /// Serializes to the `props.story` world-state shape (`format: 1`, `story`, `beat`, `flags`,
    /// `vars`, `visited`, `ended`, `ending_beat`, `ending_kind`).
    pub fn to_json(&self) -> Json {
        let flags = Json::arr(self.flags.iter().map(|s| Json::from(s.as_str())));
        let vars = Json::obj(self.vars.iter().map(|(k, &v)| (k.as_str(), Json::from(v))));
        let visited = Json::arr(self.visited.iter().map(|s| Json::from(s.as_str())));
        Json::obj([
            ("format", Json::from(1i32)),
            ("story", Json::from(self.story_id.as_str())),
            ("beat", Json::from(self.current_beat.as_str())),
            ("flags", flags),
            ("vars", vars),
            ("visited", visited),
            ("ended", Json::Bool(self.ended)),
            ("ending_beat", self.ending_beat.as_deref().map_or(Json::Null, Json::from)),
            ("ending_kind", self.ending_kind.as_deref().map_or(Json::Null, Json::from)),
        ])
    }

    /// Feeds the canonical story state into a deterministic [`StableHasher`].
    pub fn hash_state(&self, h: &mut StableHasher) {
        h.write_str(&self.story_id);
        h.write_str(&self.current_beat);
        h.write_u64(self.flags.len() as u64);
        for f in &self.flags {
            h.write_str(f);
        }
        h.write_u64(self.vars.len() as u64);
        for (k, &v) in &self.vars {
            h.write_str(k);
            h.write_i64(i64::from(v));
        }
        h.write_u64(self.visited.len() as u64);
        for b in &self.visited {
            h.write_str(b);
        }
        h.write_bool(self.ended);
        h.write_str(self.ending_beat.as_deref().unwrap_or(""));
        h.write_str(self.ending_kind.as_deref().unwrap_or(""));
    }
}

/// Built-in [`StoryLookup`] adapter combining live [`StoryState`], optional [`ReputationState`],
/// optional [`RpgState`], and optional quest/inventory maps.
pub struct CombinedLookup<'a> {
    pub story: &'a StoryState,
    pub reputation: Option<(&'a Reputation, &'a ReputationState)>,
    pub rpg: Option<(&'a Rpg, &'a RpgState)>,
    pub quests: BTreeMap<String, String>,
    pub items: BTreeMap<String, u64>,
}

impl<'a> CombinedLookup<'a> {
    pub fn new(story: &'a StoryState) -> CombinedLookup<'a> {
        CombinedLookup {
            story,
            reputation: None,
            rpg: None,
            quests: BTreeMap::new(),
            items: BTreeMap::new(),
        }
    }

    pub fn with_reputation(mut self, def: &'a Reputation, state: &'a ReputationState) -> CombinedLookup<'a> {
        self.reputation = Some((def, state));
        self
    }

    pub fn with_rpg(mut self, def: &'a Rpg, state: &'a RpgState) -> CombinedLookup<'a> {
        self.rpg = Some((def, state));
        self
    }
}

impl StoryLookup for CombinedLookup<'_> {
    fn flag(&self, name: &str) -> bool {
        self.story.flags.contains(name)
    }

    fn var(&self, name: &str) -> Option<i32> {
        self.story.vars.get(name).copied()
    }

    fn beat_visited(&self, beat: &str) -> bool {
        self.story.visited.contains(beat)
    }

    fn quest_state(&self, quest: &str) -> Option<&str> {
        self.quests.get(quest).map(String::as_str)
    }

    fn item_count(&self, item: &str) -> u64 {
        self.items.get(item).copied().unwrap_or(0)
    }

    fn reputation(&self, target: &str) -> Option<i32> {
        let (def, state) = self.reputation?;
        state.score(def, target)
    }

    fn reputation_tier(&self, target: &str) -> Option<&str> {
        let (def, state) = self.reputation?;
        state.tier_id(def, target)
    }

    fn rpg_level(&self) -> Option<i32> {
        let (_, state) = self.rpg?;
        Some(state.level)
    }

    fn rpg_stat(&self, stat: &str) -> Option<i32> {
        let (def, state) = self.rpg?;
        state.effective_stat(def, stat)
    }

    fn has_perk(&self, perk: &str) -> bool {
        self.rpg.is_some_and(|(_, state)| state.perks.contains(perk))
    }
}
