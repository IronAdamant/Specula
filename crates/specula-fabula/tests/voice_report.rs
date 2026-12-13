use specula_fabula::report::StoryLookup;
use specula_fabula::{
    evaluate_project_speech, evaluate_speech, locale_chain, validate_project, Cond, ExternalRefs, ProjectInput, ProjectVoiceInput, Severity, SpeechMode, Story, VoicePack, MAX_REPORT_PROBLEMS,
};
use std::collections::BTreeSet;

const VOICE_STORY: &str = r#"{
  "format": "specula.story.v1",
  "id": "voices_demo",
  "title": { "key": "s.title", "text": "Voices Demo" },
  "start": "s1",
  "speakers": {
    "warden": { "name": { "key": "sp.w", "text": "Warden" }, "voice": "gruff" },
    "narrator": { "name": { "key": "sp.n", "text": "Narrator" } }
  },
  "beats": {
    "s1": {
      "speaker": "warden",
      "lines": [
        { "key": "story.v.01", "text": "Stand ready." },
        { "key": "story.v.02", "text": "The mist rises.", "speaker": "narrator" }
      ],
      "ending": true
    }
  }
}"#;

#[test]
fn bcp47_fallback_and_specificity_priority() {
    assert_eq!(locale_chain("zh-Hans-CN"), vec!["zh-Hans-CN", "zh-Hans", "zh"]);
    assert_eq!(locale_chain("en"), vec!["en"]);

    let en_generic = VoicePack::parse(
        "assets/voices/en_base/pack.json",
        r#"{
          "format": "specula.voice_pack.v1",
          "id": "en_base",
          "locale": "en",
          "licence": "CC0",
          "lines": { "story.v.01": "missing_generic.ogg", "story.v.02": "base_02.ogg" }
        }"#,
    )
    .unwrap();
    let en_gb = VoicePack::parse(
        "assets/voices/en_gb/pack.json",
        r#"{
          "format": "specula.voice_pack.v1",
          "id": "en_gb",
          "locale": "en-GB",
          "licence": "CC-BY-4.0",
          "lines": { "story.v.01": "gb_01.ogg" }
        }"#,
    )
    .unwrap();

    let generic_files = BTreeSet::from(["base_02.ogg".to_owned()]);
    let gb_files = BTreeSet::from(["gb_01.ogg".to_owned()]);
    let lines = vec![("story.v.01".to_owned(), false), ("story.v.02".to_owned(), false)];

    // Even when en_base is passed BEFORE en_gb, en-GB must take precedence for locale "en-GB"
    // so story.v.01 resolves cleanly from en_gb without emitting a false missing-file warning!
    let report = evaluate_speech("en-GB", &lines, &[(&en_generic, &generic_files), (&en_gb, &gb_files)]);
    assert_eq!(report.mode, SpeechMode::VoicePack);
    assert_eq!(report.voiced_count, 2);
    assert_eq!(report.packs_found, vec!["en_gb", "en_base"]);
    assert!(report.problems.is_empty(), "{:?}", report.problems);

    // trim_end_s == 0.0 is rejected (zero-duration clip).
    let zero_trim = r#"{
      "format": "specula.voice_pack.v1",
      "id": "bad_trim",
      "locale": "en",
      "licence": "CC0",
      "lines": { "story.v.01": { "file": "a.ogg", "trim_end_s": 0.0 } }
    }"#;
    assert!(VoicePack::parse("p.json", zero_trim).unwrap_err().iter().any(|p| p.code == "out_of_range"));
}

#[test]
fn evaluate_project_speech_is_strictly_honest_across_all_four_modes() {
    let story = Story::parse("assets/story/voices.json", VOICE_STORY).unwrap();
    let extra_dialogue = vec![("dlg.merchant.01".to_owned(), false)];

    // 1. No packs, narrator + merchant have no babble, warden has voice="gruff" -> Babble (1/3 babble, 2/3 captions).
    let r_babble = evaluate_project_speech("en", &[&story], &extra_dialogue, None, &[]);
    assert_eq!(r_babble.mode, SpeechMode::Babble);
    assert_eq!((r_babble.total_lines, r_babble.voiced_count, r_babble.babble_count, r_babble.unvoiced_count, r_babble.captions_only_count()), (3, 0, 1, 3, 2));

    // 2. Story with no speaker voices and no packs -> CaptionsOnly.
    let quiet_story = Story::parse("q.json", &VOICE_STORY.replace(r#", "voice": "gruff""#, "")).unwrap();
    let r_cap = evaluate_project_speech("en", &[&quiet_story], &extra_dialogue, None, &[]);
    assert_eq!(r_cap.mode, SpeechMode::CaptionsOnly);
    assert_eq!(r_cap.captions_only_count(), 3);

    // 3. Voice pack with 1 real file + 2 missing files -> Mixed with honest missing_voice_file warnings!
    let pack = VoicePack::parse(
        "assets/voices/en_studio/pack.json",
        r#"{
          "format": "specula.voice_pack.v1",
          "id": "en_studio",
          "locale": "en",
          "licence": "CC0",
          "lines": {
            "story.v.01": "v01.ogg",
            "story.v.02": "v02.ogg",
            "dlg.merchant.01": "m01.wav"
          }
        }"#,
    )
    .unwrap();
    let only_v01 = BTreeSet::from(["v01.ogg".to_owned()]);
    let r_mixed = evaluate_project_speech("en", &[&story], &extra_dialogue, None, &[(&pack, &only_v01)]);
    assert_eq!(r_mixed.mode, SpeechMode::Mixed);
    assert_eq!((r_mixed.voiced_count, r_mixed.unvoiced_count), (1, 2));
    assert_eq!(r_mixed.problems.len(), 2);
    assert!(r_mixed.problems.iter().all(|p| p.code == "missing_voice_file"));

    // 4. All 3 real files present -> VoicePack.
    let all_three = BTreeSet::from(["v01.ogg".to_owned(), "v02.ogg".to_owned(), "m01.wav".to_owned()]);
    let r_full = evaluate_project_speech("en", &[&story], &extra_dialogue, None, &[(&pack, &all_three)]);
    assert_eq!(r_full.mode, SpeechMode::VoicePack);
    assert_eq!(r_full.unvoiced_count, 0);
    assert!(r_full.problems.is_empty());
}

#[test]
fn validate_project_checks_all_cross_system_references_and_caps_problems() {
    let bad_refs_story = r#"{
      "format": "specula.story.v1",
      "id": "cross",
      "title": { "key": "s.c", "text": "Cross" },
      "start": "a",
      "quest_hooks": { "missing_hook_quest": "a" },
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "a": {
          "speaker": "n",
          "on_enter": [
            { "dialogue": "missing_dlg" },
            { "timeline": "timelines/missing.json" },
            { "learn": "missing_spell" }
          ],
          "choices": [
            {
              "id": "go",
              "line": { "key": "s.go", "text": "Go." },
              "if": {
                "all": [
                  { "rep_tier": ["watch", "missing_tier"] },
                  { "rep": ["missing_faction", "gte", 1] },
                  { "stat": ["missing_stat", "gte", 1] },
                  { "perk": "missing_perk" },
                  { "has_item": ["missing_item", 1] }
                ]
              },
              "do": [{ "quest_start": "missing_quest" }, { "give": ["missing_item", 1] }],
              "next": "b"
            }
          ]
        },
        "b": { "speaker": "n", "ending": true }
      }
    }"#;
    let rep = r#"{
      "format": "specula.reputation.v1",
      "default_bounds": { "min": -10, "max": 10 },
      "tiers": [{ "id": "neutral", "label": { "key": "t.n", "text": "Neutral" }, "min": -10, "max": 10 }],
      "factions": { "watch": { "name": { "key": "f.w", "text": "Watch" }, "initial": 0 } }
    }"#;
    let rpg = r#"{
      "format": "specula.rpg.v1",
      "max_level": 2,
      "xp_curve": [0, 100],
      "attributes": { "grit": { "name": { "key": "a.g", "text": "Grit" }, "base": 1, "min": 1, "max": 10 } },
      "perks": {
        "spark": {
          "name": { "key": "p.s", "text": "Spark" },
          "description": { "key": "p.s.d", "text": "Teaches missing." },
          "unlocks_ability": "unknown_ab"
        }
      }
    }"#;
    let pack = r#"{
      "format": "specula.voice_pack.v1",
      "id": "wrong_id",
      "locale": "en",
      "licence": "CC0",
      "lines": { "story.a": "a.ogg" }
    }"#;
    let empty_files = BTreeSet::new();

    let report = validate_project(&ProjectInput {
        stories: &[("assets/story/cross.json", bad_refs_story)],
        reputation: Some(("assets/reputation.json", rep)),
        rpg: Some(("assets/rpg.json", rpg)),
        voice_packs: &[ProjectVoiceInput {
            file: "assets/voices/en_studio/pack.json",
            text: pack,
            present_files: Some(&empty_files),
        }],
        external_refs: ExternalRefs {
            quests: Some(BTreeSet::from(["real_quest".to_owned()])),
            dialogues: Some(BTreeSet::from(["real_dlg".to_owned()])),
            timelines: Some(BTreeSet::from(["timelines/real.json".to_owned()])),
            items: Some(BTreeSet::from(["real_item".to_owned()])),
            abilities: Some(BTreeSet::from(["real_ab".to_owned()])),
        },
    });

    assert!(!report.ok);
    let codes: BTreeSet<&str> = report.problems.iter().map(|p| p.code.as_str()).collect();
    for expected in [
        "unknown_quest",
        "unknown_dialogue",
        "unknown_timeline",
        "unknown_ability",
        "unknown_tier",
        "unknown_faction",
        "unknown_stat",
        "unknown_perk",
        "unknown_item",
        "pack_id_mismatch",
        "missing_voice_file",
    ] {
        assert!(codes.contains(expected), "missing expected code {expected} in {codes:?}");
    }

    // Problem list cap prioritizes Errors ahead of Warnings so no error is dropped past 100.
    let mut flood = Vec::new();
    for i in 0..150 {
        flood.push(specula_fabula::Problem::warning("s.json", "warn", &format!("w{i}"), "warning"));
    }
    flood.push(specula_fabula::Problem::error("s.json", "critical", "root", "real error"));
    let capped = specula_fabula::ProjectReport::from_problems(1, 1, 1, flood);
    assert!(!capped.ok);
    assert_eq!(capped.problems.len(), MAX_REPORT_PROBLEMS);
    assert_eq!(capped.problems[0].severity, Severity::Error);
    assert_eq!(capped.problems[0].code, "critical");
}

#[test]
fn custom_story_lookup_evaluates_compound_conditions() {
    struct CustomHost;
    impl StoryLookup for CustomHost {
        fn flag(&self, name: &str) -> bool { name == "dawn" }
        fn var(&self, name: &str) -> Option<i32> { (name == "hope").then_some(7) }
        fn beat_visited(&self, beat: &str) -> bool { beat == "opening" }
        fn quest_state(&self, quest: &str) -> Option<&str> { (quest == "beacon").then_some("done") }
        fn item_count(&self, item: &str) -> u64 { if item == "flint" { 3 } else { 0 } }
        fn reputation(&self, target: &str) -> Option<i32> { (target == "watch").then_some(45) }
        fn reputation_tier(&self, target: &str) -> Option<&str> { (target == "watch").then_some("trusted") }
        fn rpg_level(&self) -> Option<i32> { Some(4) }
        fn rpg_stat(&self, stat: &str) -> Option<i32> { (stat == "grit").then_some(12) }
        fn has_perk(&self, perk: &str) -> bool { perk == "iron_nerve" }
    }

    let cond = Cond::All(vec![
        Cond::Flag("dawn".into()),
        Cond::BeatVisited("opening".into()),
        Cond::HasItem { item: "flint".into(), count: 2 },
        Cond::RepTier { target: "watch".into(), tier: "trusted".into() },
        Cond::Perk("iron_nerve".into()),
        Cond::Not(Box::new(Cond::Flag("night".into()))),
    ]);
    assert!(cond.eval(&CustomHost));
}

#[test]
fn voice_pack_validate_prioritizes_bad_audio_path_over_100_missing_warnings() {
    let mut lines = std::collections::BTreeMap::new();
    for i in 0..110 {
        lines.insert(format!("story.a_{i:03}"), format!("clip_{i:03}.ogg"));
    }
    // Lexicographically last entry has a traversal error — must NEVER be masked by 110 warnings.
    lines.insert("story.zzz_evil".to_owned(), "../escape.ogg".to_owned());
    let pack = VoicePack {
        id: "en_studio".to_owned(),
        locale: "en".to_owned(),
        licence: "CC0".to_owned(),
        source: None,
        lines,
    };
    let empty = BTreeSet::new();
    let probs = pack.validate("assets/voices/en_studio/pack.json", Some(&empty));
    assert_eq!(probs.len(), MAX_REPORT_PROBLEMS);
    assert_eq!(probs[0].severity, Severity::Error);
    assert_eq!(probs[0].code, "bad_audio_path");
    assert_eq!(probs[0].at, "lines.story.zzz_evil");
}

#[test]
fn bogus_speaker_voice_preset_warns_and_is_not_counted_as_babble_and_unknown_effect_lists_valid() {
    let bogus_story = VOICE_STORY.replace(r#""voice": "gruff""#, r#""voice": "bogus_fake_voice_xyz""#);
    let story = Story::parse("assets/story/main.json", &bogus_story).unwrap();
    let probs = story.validate("assets/story/main.json");
    assert!(
        probs.iter().any(|p| p.code == "unknown_voice_preset" && p.at == "speakers.warden.voice"),
        "{probs:?}"
    );
    let speech = evaluate_project_speech("en", &[&story], &[], None, &[]);
    assert_eq!(speech.mode, SpeechMode::CaptionsOnly);
    assert_eq!((speech.babble_count, speech.captions_only_count()), (0, 2));

    let bad_eff = VOICE_STORY.replace(
        r#""ending": true"#,
        r#""on_enter": [{"make_soup": ["x", 1]}], "ending": true"#,
    );
    let errs = Story::parse("assets/story/main.json", &bad_eff).unwrap_err();
    let unk = errs.iter().find(|p| p.code == "unknown_effect").expect("unknown_effect");
    assert!(unk.message.contains("rep_add") && unk.message.contains("flag_set") && unk.message.contains("xp_add"), "{}", unk.message);
}
