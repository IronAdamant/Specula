//! Specula Fabula (*fabula*: story, narrative): optional game systems as data — storyline trees,
//! honest caption and voice-pack reporting, reputation, and genre-agnostic RPG progression
//! (docs/design/GAME_SYSTEMS.md).
//!
//! Pure data and pure deterministic validation: zero third-party dependencies (`specula-core`
//! only), `#![forbid(unsafe_code)]`, integer arithmetic, and `BTreeMap`/`BTreeSet` everywhere.
#![forbid(unsafe_code)]

pub mod report;
pub mod reputation;
pub mod rpg;
pub mod story;
pub mod voice;

pub use report::{
    validate_project, ExternalRefs, Line, Problem, ProjectInput, ProjectReport, ProjectVoiceInput, Severity, MAX_FILE_BYTES, MAX_REPORT_PROBLEMS, MAX_STORY_FILES,
};
pub use reputation::{Reputation, ReputationError, ReputationOutcome, ReputationState, StandingChange, TierChange};
pub use rpg::{PerkOutcome, Rpg, RpgError, RpgState, XpOutcome};
pub use story::{
    solve_reachability, solve_reachability_with_budget, CheckContext, CmpOp, CombinedLookup, Cond, Effect, QuestStatus, ReachabilityReport, StepOutcome, Story, StoryError, StoryLookup, StoryState,
    ValidationMode, MAX_SOLVER_EDGES, MAX_SOLVER_STATES,
};
pub use voice::{
    collect_story_speech_lines, evaluate_project_speech, evaluate_speech, locale_chain, locale_matches, SpeechMode, SpeechReport, VoicePack, MAX_VOICE_PACKS,
};

/// Validates a project's optional story, reputation, and RPG files together (including cross-file
/// reference checks, static graph analysis, and the bounded 4,096-state behavioral solver) and
/// returns a plain-English [`ProjectReport`].
pub fn check_project(stories: &[(&str, &str)], reputation: Option<(&str, &str)>, rpg: Option<(&str, &str)>) -> ProjectReport {
    validate_project(&ProjectInput {
        stories,
        reputation,
        rpg,
        voice_packs: &[],
        external_refs: ExternalRefs::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_project_aggregates_valid_and_invalid_files() {
        let story = r#"{
          "format": "specula.story.v1",
          "id": "main",
          "title": { "key": "story.title", "text": "Title" },
          "start": "s1",
          "speakers": { "n": { "name": { "key": "sp.n", "text": "Narrator" } } },
          "beats": {
            "s1": { "speaker": "n", "lines": [{ "key": "story.s1", "text": "Done." }], "ending": true }
          }
        }"#;
        let rep = r#"{
          "format": "specula.reputation.v1",
          "default_bounds": { "min": -10, "max": 10 },
          "tiers": [{ "id": "all", "label": { "key": "rep.all", "text": "All" }, "min": -10, "max": 10 }],
          "factions": { "watch": { "name": { "key": "f.watch", "text": "Watch" }, "initial": 0 } }
        }"#;
        let rpg = r#"{
          "format": "specula.rpg.v1",
          "max_level": 2,
          "xp_curve": [0, 100],
          "attributes": { "grit": { "name": { "key": "s.grit", "text": "Grit" }, "base": 1, "min": 1, "max": 10 } }
        }"#;

        let ok = check_project(&[("assets/story/main.json", story)], Some(("assets/reputation.json", rep)), Some(("assets/rpg.json", rpg)));
        assert!(ok.ok, "{:?}", ok.problems);
        assert_eq!((ok.stories_checked, ok.endings_total, ok.endings_reachable), (1, 1, 1));
        assert_eq!(ok.solver_states_explored, 1);
        assert!(!ok.solver_truncated);

        let bad = check_project(&[("assets/story/main.json", "{}")], None, None);
        assert!(!bad.ok);
        assert!(bad.error_count() > 0);
    }
}
