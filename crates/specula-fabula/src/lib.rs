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

pub use report::{Line, Problem, ProjectReport, Severity, MAX_FILE_BYTES};
pub use reputation::Reputation;
pub use rpg::Rpg;
pub use story::{Story, StoryLookup};
pub use voice::{evaluate_speech, SpeechMode, SpeechReport, VoicePack};

/// Validates a project's optional story, reputation, and RPG files together and returns a
/// plain-English [`ProjectReport`].
pub fn check_project(stories: &[(&str, &str)], reputation: Option<(&str, &str)>, rpg: Option<(&str, &str)>) -> ProjectReport {
    let mut problems = Vec::new();
    let mut endings_total = 0usize;
    let mut endings_reachable = 0usize;

    for &(file, text) in stories {
        match Story::parse(file, text) {
            Err(ps) => problems.extend(ps),
            Ok(story) => {
                let (total, reach) = story.ending_counts();
                endings_total += total;
                endings_reachable += reach;
                problems.extend(story.validate(file));
            }
        }
    }
    if let Some((file, text)) = reputation {
        match Reputation::parse(file, text) {
            Err(ps) => problems.extend(ps),
            Ok(rep) => problems.extend(rep.validate(file)),
        }
    }
    if let Some((file, text)) = rpg {
        match Rpg::parse(file, text) {
            Err(ps) => problems.extend(ps),
            Ok(doc) => problems.extend(doc.validate(file)),
        }
    }

    ProjectReport::from_problems(stories.len(), endings_total, endings_reachable, problems)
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

        let bad = check_project(&[("assets/story/main.json", "{}")], None, None);
        assert!(!bad.ok);
        assert!(bad.error_count() > 0);
    }
}
