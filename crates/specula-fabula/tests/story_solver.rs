use specula_core::hash::StableHasher;
use specula_fabula::{
    check_project, solve_reachability, solve_reachability_with_budget, CheckContext, CombinedLookup, Effect, ExternalRefs, ProjectInput, Reputation, ReputationState, Rpg, RpgState, Severity, Story,
    StoryState, ValidationMode, MAX_SOLVER_STATES,
};
use std::collections::BTreeSet;

const COUNCIL_REP: &str = r#"{
  "format": "specula.reputation.v1",
  "default_bounds": { "min": -100, "max": 100 },
  "tiers": [
    { "id": "hostile", "label": { "key": "rep.hostile", "text": "Hostile" }, "min": -100, "max": -20 },
    { "id": "neutral", "label": { "key": "rep.neutral", "text": "Neutral" }, "min": -19, "max": 39 },
    { "id": "allied",  "label": { "key": "rep.allied",  "text": "Allied" },  "min": 40,  "max": 100 }
  ],
  "factions": {
    "council": {
      "name": { "key": "f.council", "text": "High Council" },
      "initial": 0,
      "spillover": [{ "target": "rebels", "num": -1, "den": 2 }]
    },
    "rebels": {
      "name": { "key": "f.rebels", "text": "Ash Rebels" },
      "initial": 0
    }
  }
}"#;

const HERO_RPG: &str = r#"{
  "format": "specula.rpg.v1",
  "max_level": 5,
  "start_level": 1,
  "xp_curve": [0, 100, 250, 500, 900],
  "points_per_level": 2,
  "perk_points_per_level": 1,
  "attributes": {
    "grit": { "name": { "key": "a.grit", "text": "Grit" }, "base": 5, "min": 1, "max": 50, "per_level": 1 }
  },
  "derived": {
    "might": {
      "name": { "key": "d.might", "text": "Might" },
      "expr": { "mul": [{ "var": "grit" }, { "const": 2 }] }
    }
  },
  "perks": {
    "iron_will": {
      "name": { "key": "p.iron", "text": "Iron Will" },
      "description": { "key": "p.iron.d", "text": "Resolve." },
      "min_level": 2,
      "cost": 1,
      "attr_req": { "grit": 6 },
      "bonuses": { "grit": 1 }
    },
    "legendary": {
      "name": { "key": "p.leg", "text": "Legendary" },
      "description": { "key": "p.leg.d", "text": "Level 5 only." },
      "min_level": 5,
      "cost": 2
    }
  }
}"#;

#[test]
fn runtime_story_state_evaluates_guards_applies_effects_and_reaches_endings() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "watch",
      "title": { "key": "story.watch.title", "text": "The Watch" },
      "start": "gate",
      "flags": ["helped"],
      "vars": { "tokens": { "default": 1, "min": 0, "max": 5 } },
      "speakers": {
        "warden": { "name": { "key": "sp.warden", "text": "Warden" }, "voice": "gruff", "default_manner": "urgent" }
      },
      "beats": {
        "gate": {
          "speaker": "warden",
          "lines": [{ "key": "story.gate.01", "text": "Hold the gate." }],
          "on_enter": [{ "var_add": ["tokens", 1] }],
          "choices": [
            {
              "id": "aid",
              "line": { "key": "story.gate.aid", "text": "I will help." },
              "if": { "all": [{ "var": ["tokens", "gte", 2] }, { "rep": ["council", "gte", 0] }] },
              "do": [{ "flag_set": "helped" }, { "rep_add": ["council", 50] }, { "xp_add": 100 }],
              "next": "summit"
            },
            {
              "id": "locked_early",
              "line": { "key": "story.gate.lock", "text": "Demand alliance." },
              "if": { "rep_tier": ["council", "allied"] },
              "next": "victory"
            }
          ]
        },
        "summit": {
          "speaker": "warden",
          "lines": [{ "key": "story.summit.01", "text": "The council listens." }],
          "next": "victory"
        },
        "victory": {
          "speaker": "warden",
          "lines": [{ "key": "story.win.01", "text": "Peace holds." }],
          "ending": true,
          "ending_kind": "victory"
        }
      }
    }"#;

    let story = Story::parse("assets/story/watch.json", story_json).unwrap();
    let rep = Reputation::parse("assets/reputation.json", COUNCIL_REP).unwrap();
    let rpg = Rpg::parse("assets/rpg.json", HERO_RPG).unwrap();

    let mut rep_state = ReputationState::from_def(&rep);
    let mut rpg_state = RpgState::from_def(&rpg);
    let (mut state, start_out) = StoryState::start(&story).unwrap();
    assert_eq!(state.vars["tokens"], 2);
    assert!(state.visited.contains("gate"));
    assert!(!start_out.ended);

    {
        let lookup = CombinedLookup::new(&state)
            .with_reputation(&rep, &rep_state)
            .with_rpg(&rpg, &rpg_state);
        let avail = state.available_choices(&story, &lookup).unwrap();
        assert_eq!(avail.len(), 1);
        assert_eq!(avail[0].id, "aid");
    }
    assert_eq!(
        state
            .choose_with_context(&story, "locked_early", Some((&rep, &rep_state)), Some((&rpg, &rpg_state)))
            .unwrap_err()
            .code,
        "guard_failed"
    );

    let step = state
        .choose_with_context(&story, "aid", Some((&rep, &rep_state)), Some((&rpg, &rpg_state)))
        .unwrap();
    assert_eq!(step.beat, "summit");
    assert!(state.flags.contains("helped"));
    for eff in &step.effects {
        match eff {
            Effect::RepAdd { target, delta } => {
                rep_state.apply_delta(&rep, target, *delta).unwrap();
            }
            Effect::XpAdd(xp) => {
                rpg_state.grant_xp(&rpg, *xp).unwrap();
            }
            _ => {}
        }
    }
    assert_eq!(rep_state.score(&rep, "council"), Some(50));
    assert_eq!(rep_state.score(&rep, "rebels"), Some(-25));
    assert_eq!(rpg_state.level, 2);

    let end = state.advance(&story).unwrap();
    assert!(end.ended);
    assert_eq!(end.ending_kind.as_deref(), Some("victory"));
    assert_eq!(state.ending_beat.as_deref(), Some("victory"));
    assert_eq!(state.advance(&story).unwrap_err().code, "story_ended");
}

#[test]
fn solver_catches_logic_locked_ending_with_best_reachable_reputation() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "treaty",
      "title": { "key": "s.t", "text": "Treaty" },
      "start": "entry",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Envoy" } } },
      "beats": {
        "entry": {
          "speaker": "n",
          "lines": [{ "key": "s.e", "text": "The council convenes." }],
          "choices": [
            {
              "id": "pledge",
              "line": { "key": "s.c1", "text": "Offer grain." },
              "do": [{ "rep_add": ["council", 25] }],
              "next": "summit"
            }
          ]
        },
        "summit": {
          "speaker": "n",
          "lines": [{ "key": "s.s", "text": "Final vote." }],
          "choices": [
            {
              "id": "sign_treaty",
              "line": { "key": "s.sign", "text": "Sign the peace treaty." },
              "if": { "rep": ["council", "gte", 40] },
              "next": "treaty_prep"
            },
            {
              "id": "walk_out",
              "line": { "key": "s.walk", "text": "Walk out." },
              "next": "stalemate"
            }
          ]
        },
        "treaty_prep": {
          "speaker": "n",
          "lines": [{ "key": "s.prep", "text": "Seals prepared." }],
          "next": "peace_treaty"
        },
        "peace_treaty": {
          "speaker": "n",
          "lines": [{ "key": "s.peace", "text": "Treaty signed." }],
          "ending": true,
          "ending_kind": "victory"
        },
        "stalemate": {
          "speaker": "n",
          "lines": [{ "key": "s.stale", "text": "No deal." }],
          "ending": true,
          "ending_kind": "neutral"
        }
      }
    }"#;

    let story = Story::parse("assets/story/treaty.json", story_json).unwrap();
    let rep = Reputation::parse("assets/reputation.json", COUNCIL_REP).unwrap();
    let report = solve_reachability(&story, "assets/story/treaty.json", Some(&rep), None);

    assert!(!report.truncated);
    assert_eq!(report.unreachable_endings, vec!["peace_treaty"]);
    assert_eq!(report.unreachable_beats, vec!["treaty_prep"]);
    assert_eq!(report.unreachable_choices, vec![("summit".to_owned(), "sign_treaty".to_owned())]);

    let ending_err = report
        .problems
        .iter()
        .find(|p| p.code == "guard_unreachable_ending")
        .expect("guard_unreachable_ending error");
    assert_eq!(ending_err.severity, Severity::Error);
    assert!(ending_err.message.contains("peace_treaty"), "{}", ending_err.message);
    assert!(ending_err.message.contains("reputation.council >= 40"), "{}", ending_err.message);
    assert!(ending_err.message.contains("25"), "{}", ending_err.message);

    // Project check must also fail with ok == false and report 1/2 endings reachable.
    let proj = check_project(&[("assets/story/treaty.json", story_json)], Some(("assets/reputation.json", COUNCIL_REP)), None);
    assert!(!proj.ok);
    assert_eq!((proj.endings_total, proj.endings_reachable), (2, 1));
}

#[test]
fn solver_applies_one_hop_spillover_and_rpg_stat_and_perk_math() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "rpg_spill",
      "title": { "key": "s.r", "text": "Spill and RPG" },
      "start": "intro",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Guide" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "lines": [{ "key": "s.i", "text": "Train and negotiate." }],
          "on_enter": [{ "rep_add": ["council", 30] }, { "xp_add": 100 }],
          "choices": [
            {
              "id": "rebel_pact",
              "line": { "key": "s.rp", "text": "Join rebels." },
              "if": { "rep": ["rebels", "gte", 0] },
              "next": "rebel_end"
            },
            {
              "id": "lift_ok",
              "line": { "key": "s.lo", "text": "Lift gate (achievable with spent points)." },
              "if": { "stat": ["grit", "gte", 8] },
              "next": "win_end"
            },
            {
              "id": "lift_impossible",
              "line": { "key": "s.li", "text": "Lift mountain (impossible)." },
              "if": { "stat": ["grit", "gte", 20] },
              "next": "impossible_end"
            },
            {
              "id": "need_legendary",
              "line": { "key": "s.pl", "text": "Invoke legend." },
              "if": { "perk": "legendary" },
              "next": "perk_end"
            }
          ]
        },
        "rebel_end": { "speaker": "n", "lines": [{ "key": "s.re", "text": "Rebels." }], "ending": true },
        "win_end": { "speaker": "n", "lines": [{ "key": "s.we", "text": "Win." }], "ending": true },
        "impossible_end": { "speaker": "n", "lines": [{ "key": "s.ie", "text": "Nope." }], "ending": true },
        "perk_end": { "speaker": "n", "lines": [{ "key": "s.pe", "text": "Legend." }], "ending": true }
      }
    }"#;

    let story = Story::parse("s.json", story_json).unwrap();
    let rep = Reputation::parse("r.json", COUNCIL_REP).unwrap();
    let rpg = Rpg::parse("g.json", HERO_RPG).unwrap();
    let reach = solve_reachability(&story, "s.json", Some(&rep), Some(&rpg));

    assert!(!reach.truncated);
    // At level 2: grit base(5) + per_level(1) + spendable(2) + buyable iron_will(1) = 9 >= 8 -> win_end reachable!
    assert!(reach.reachable_endings.contains("win_end"));
    // Spillover from council +30 drove rebels to -15 -> rebel_end impossible!
    assert!(reach.unreachable_endings.contains(&"rebel_end".to_owned()));
    // Max reachable grit is 9 < 20 -> impossible_end impossible!
    assert!(reach.unreachable_endings.contains(&"impossible_end".to_owned()));
    // Perk legendary requires min_level 5 while max level is 2 -> perk_end impossible!
    assert!(reach.unreachable_endings.contains(&"perk_end".to_owned()));
}

#[test]
fn solver_truncation_at_4096_states_never_emits_false_unreachable_errors() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "big_loop",
      "title": { "key": "s.b", "text": "Counter" },
      "start": "loop",
      "vars": { "steps": { "default": 0, "min": 0, "max": 5000 } },
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Clock" } } },
      "beats": {
        "loop": {
          "speaker": "n",
          "lines": [{ "key": "s.l", "text": "Tick." }],
          "choices": [
            {
              "id": "tick",
              "line": { "key": "s.t", "text": "Step." },
              "do": [{ "var_add": ["steps", 1] }],
              "next": "loop"
            },
            {
              "id": "finish",
              "line": { "key": "s.f", "text": "Finish after 4500 steps." },
              "if": { "var": ["steps", "gte", 4500] },
              "next": "done"
            }
          ]
        },
        "done": {
          "speaker": "n",
          "lines": [{ "key": "s.d", "text": "Finished." }],
          "ending": true
        }
      }
    }"#;

    let story = Story::parse("assets/story/big_loop.json", story_json).unwrap();
    let reach = solve_reachability(&story, "assets/story/big_loop.json", None, None);
    assert!(reach.truncated);
    assert_eq!(reach.states_explored, MAX_SOLVER_STATES);
    assert!(reach.problems.is_empty(), "truncated solver must never emit false unreachable errors: {:?}", reach.problems);
    assert!(reach.unreachable_endings.is_empty());

    // Custom tight edge budget also truncates cleanly.
    let tight = solve_reachability_with_budget(&story, "assets/story/big_loop.json", None, None, 100, 10);
    assert!(tight.truncated);
    assert!(tight.problems.is_empty());
}

#[test]
fn solver_handles_external_guards_optimistically_with_kleene_logic() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "ext",
      "title": { "key": "s.e", "text": "External Guards" },
      "start": "door",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Door" } } },
      "beats": {
        "door": {
          "speaker": "n",
          "lines": [{ "key": "s.d", "text": "A locked door." }],
          "choices": [
            {
              "id": "use_key",
              "line": { "key": "s.k", "text": "Use iron key." },
              "if": { "has_item": ["iron_key", 1] },
              "next": "vault"
            },
            {
              "id": "key_and_impossible_rep",
              "line": { "key": "s.kr", "text": "Use key and council decree." },
              "if": { "all": [{ "has_item": ["iron_key", 1] }, { "rep": ["council", "gte", 50] }] },
              "next": "impossible_vault"
            },
            {
              "id": "key_or_impossible_rep",
              "line": { "key": "s.ko", "text": "Use key or council decree." },
              "if": { "any": [{ "has_item": ["iron_key", 1] }, { "rep": ["council", "gte", 50] }] },
              "next": "alt_vault"
            }
          ]
        },
        "vault": { "speaker": "n", "lines": [{ "key": "s.v", "text": "Opened." }], "ending": true },
        "impossible_vault": { "speaker": "n", "lines": [{ "key": "s.iv", "text": "Locked." }], "ending": true },
        "alt_vault": { "speaker": "n", "lines": [{ "key": "s.av", "text": "Alt." }], "ending": true }
      }
    }"#;

    let story = Story::parse("s.json", story_json).unwrap();
    let rep = Reputation::parse("r.json", COUNCIL_REP).unwrap();
    let reach = solve_reachability(&story, "s.json", Some(&rep), None);

    assert!(!reach.truncated);
    assert!(reach.external_guards_assumed.contains("has_item:iron_key>=1"));
    assert!(reach.reachable_endings.contains("vault"));
    assert!(reach.reachable_endings.contains("alt_vault"));
    assert_eq!(reach.unreachable_endings, vec!["impossible_vault"]);
}

#[test]
fn catches_meaningless_choices_exitless_cycles_and_hostile_ast() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "bad_graph",
      "title": { "key": "s.bg", "text": "Bad Graph" },
      "start": "gate",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Guard" } } },
      "beats": {
        "gate": {
          "speaker": "n",
          "lines": [{ "key": "s.g", "text": "Halt." }],
          "choices": [
            { "id": "bribe", "line": { "key": "s.b", "text": "Bribe." }, "do": [{ "music_mood": "tension" }], "next": "loop_a" },
            { "id": "threaten", "line": { "key": "s.t", "text": "Threaten." }, "next": "loop_a" }
          ]
        },
        "loop_a": { "speaker": "n", "lines": [{ "key": "s.la", "text": "Round." }], "next": "loop_b" },
        "loop_b": { "speaker": "n", "lines": [{ "key": "s.lb", "text": "And round." }], "next": "loop_a" }
      }
    }"#;

    let story = Story::parse("s.json", story_json).unwrap();
    let draft = story.validate("s.json");
    assert!(draft.iter().any(|p| p.code == "meaningless_choice" && p.severity == Severity::Warning), "{draft:?}");
    assert!(draft.iter().any(|p| p.code == "exitless_cycle" && p.severity == Severity::Warning), "{draft:?}");

    let strict = story.validate_strict("s.json", None, None, None);
    assert!(strict.iter().any(|p| p.code == "exitless_cycle" && p.severity == Severity::Error), "{strict:?}");

    // Deeply nested guard (> MAX_COND_DEPTH = 6) rejected at parse time.
    let deep_guard = r#"{
      "format": "specula.story.v1",
      "id": "deep",
      "title": { "key": "s.d", "text": "Deep" },
      "start": "a",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "a": {
          "speaker": "n",
          "choices": [{
            "id": "c",
            "line": { "key": "s.c", "text": "Go." },
            "if": {"not":{"not":{"not":{"not":{"not":{"not":{"not":{"flag":"x"}}}}}}}},
            "next": "b"
          }]
        },
        "b": { "speaker": "n", "ending": true }
      }
    }"#;
    assert!(Story::parse("d.json", deep_guard).unwrap_err().iter().any(|p| p.code == "cond_too_deep"));
}

#[test]
fn twin_run_determinism_hash_matches_bit_for_bit() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "det",
      "title": { "key": "s.det", "text": "Det" },
      "start": "a",
      "flags": ["f1"],
      "vars": { "v": { "default": 0, "min": 0, "max": 10 } },
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "a": {
          "speaker": "n",
          "lines": [{ "key": "s.a", "text": "Start." }],
          "choices": [
            { "id": "go", "line": { "key": "s.go", "text": "Go." }, "do": [{ "flag_set": "f1" }, { "var_add": ["v", 3] }, { "rep_add": ["council", 40] }, { "xp_add": 100 }], "next": "b" }
          ]
        },
        "b": { "speaker": "n", "lines": [{ "key": "s.b", "text": "End." }], "ending": true, "ending_kind": "victory" }
      }
    }"#;

    let run_once = || -> (u64, String) {
        let story = Story::parse("a.json", story_json).unwrap();
        let rep = Reputation::parse("r.json", COUNCIL_REP).unwrap();
        let rpg = Rpg::parse("g.json", HERO_RPG).unwrap();
        let (mut st, _) = StoryState::start(&story).unwrap();
        let mut rs = ReputationState::from_def(&rep);
        let mut gs = RpgState::from_def(&rpg);
        let snap = st.clone();
        let lookup = CombinedLookup::new(&snap).with_reputation(&rep, &rs).with_rpg(&rpg, &gs);
        let step = st.choose(&story, "go", &lookup).unwrap();
        for eff in &step.effects {
            match eff {
                Effect::RepAdd { target, delta } => {
                    rs.apply_delta(&rep, target, *delta).unwrap();
                }
                Effect::XpAdd(xp) => {
                    gs.grant_xp(&rpg, *xp).unwrap();
                }
                _ => {}
            }
        }
        let mut h = StableHasher::new();
        st.hash_state(&mut h);
        rs.hash_state(&mut h);
        gs.hash_state(&rpg, &mut h);
        assert!(story
            .validate_with_context(
                "a.json",
                CheckContext {
                    mode: ValidationMode::Strict,
                    reputation: Some(&rep),
                    rpg: Some(&rpg),
                    external: None,
                },
            )
            .is_empty());
        let report = specula_fabula::validate_project(&ProjectInput {
            stories: &[("a.json", story_json)],
            reputation: Some(("r.json", COUNCIL_REP)),
            rpg: Some(("g.json", HERO_RPG)),
            voice_packs: &[],
            external_refs: ExternalRefs {
                quests: Some(BTreeSet::new()),
                ..ExternalRefs::default()
            },
        });
        assert!(report.ok);
        (h.finish(), report.to_json().to_string())
    };

    let first = run_once();
    let second = run_once();
    assert_eq!(first, second);
}

#[test]
fn solver_allows_externally_completed_story_started_quest_and_catches_premature_active() {
    let story_json = r#"{
      "format": "specula.story.v1",
      "id": "quest_lifecycle",
      "title": { "key": "s.ql", "text": "Quest Lifecycle" },
      "start": "intro",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Warden" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "lines": [{ "key": "s.ql.1", "text": "Light the fires." }],
          "choices": [
            {
              "id": "start_watch",
              "line": { "key": "s.ql.go", "text": "Accept quest." },
              "do": [{ "quest_start": "watch_fires" }],
              "next": "after_start"
            },
            {
              "id": "too_early",
              "line": { "key": "s.ql.early", "text": "Claim active before start." },
              "if": { "quest": ["watch_fires", "active"] },
              "next": "premature_end"
            }
          ]
        },
        "after_start": {
          "speaker": "n",
          "lines": [{ "key": "s.ql.2", "text": "Return when done." }],
          "choices": [
            {
              "id": "claim_done",
              "line": { "key": "s.ql.done", "text": "The fires are lit." },
              "if": { "all": [{ "quest": ["watch_fires", "done"] }, { "not": { "quest": ["watch_fires", "active"] } }] },
              "next": "done_end"
            },
            {
              "id": "still_none",
              "line": { "key": "s.ql.none", "text": "Pretend never started." },
              "if": { "quest": ["watch_fires", "none"] },
              "next": "never_started_end"
            }
          ]
        },
        "done_end": { "speaker": "n", "lines": [{ "key": "s.ql.de", "text": "Victory." }], "ending": true, "ending_kind": "victory" },
        "premature_end": { "speaker": "n", "lines": [{ "key": "s.ql.pe", "text": "Impossible." }], "ending": true },
        "never_started_end": { "speaker": "n", "lines": [{ "key": "s.ql.ne", "text": "Impossible." }], "ending": true }
      }
    }"#;

    let story = Story::parse("assets/story/ql.json", story_json).unwrap();
    let (mut st, _) = StoryState::start(&story).unwrap();
    assert_eq!(st.to_json().get("ending_beat"), Some(&specula_core::Json::Null));
    let _ = st.enter_beat(&story, "done_end").unwrap();
    assert_eq!(st.to_json().get("ending_beat").and_then(specula_core::Json::as_str), Some("done_end"));
    assert_eq!(st.to_json().get("ending_kind").and_then(specula_core::Json::as_str), Some("victory"));

    let reach = solve_reachability(&story, "assets/story/ql.json", None, None);
    assert!(!reach.truncated);
    // Externally completable quest must NOT emit a false-positive error on done && !active.
    assert!(reach.reachable_endings.contains("done_end"), "{reach:?}");
    // Premature active check before quest_start and impossible none check after quest_start ARE caught.
    assert!(reach.unreachable_endings.contains(&"premature_end".to_owned()), "{reach:?}");
    assert!(reach.unreachable_endings.contains(&"never_started_end".to_owned()), "{reach:?}");
}

#[test]
fn solver_avoids_false_positives_on_external_quest_hooks_chained_hooks_and_cross_system_channels() {
    // 1. Externally started quest_hook (no `Effect::QuestStart` in story.json):
    //    - `quest: ["ext_raid", "active"]` stays `Unknown` (not `False`)
    //    - `raid_beat` is entered from reachable mid-story state where `met_elder == true`
    //    -> 0 errors, 0 warnings, all endings reachable!
    let ext_hook_story = r#"{
      "format": "specula.story.v1",
      "id": "ext_hook",
      "title": { "key": "s.eh", "text": "External Hook" },
      "start": "intro",
      "quest_hooks": { "ext_raid": "raid_beat" },
      "flags": ["met_elder"],
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Elder" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "lines": [{ "key": "s.eh.1", "text": "Speak with the elder." }],
          "choices": [
            { "id": "greet", "line": { "key": "s.eh.g", "text": "Meet elder." }, "do": [{ "flag_set": "met_elder" }], "next": "town" },
            { "id": "leave", "line": { "key": "s.eh.l", "text": "Depart." }, "next": "quiet_end" }
          ]
        },
        "town": {
          "speaker": "n",
          "lines": [{ "key": "s.eh.2", "text": "Wait in town." }],
          "choices": [
            { "id": "retire", "line": { "key": "s.eh.r", "text": "Retire." }, "next": "quiet_end" }
          ]
        },
        "raid_beat": {
          "speaker": "n",
          "lines": [{ "key": "s.eh.3", "text": "The alarm rings!" }],
          "choices": [
            {
              "id": "rally_elder",
              "line": { "key": "s.eh.rally", "text": "Rally with the elder." },
              "if": { "all": [{ "flag": "met_elder" }, { "quest": ["ext_raid", "active"] }] },
              "next": "raid_victory"
            },
            { "id": "flee", "line": { "key": "s.eh.flee", "text": "Flee." }, "next": "quiet_end" }
          ]
        },
        "raid_victory": { "speaker": "n", "lines": [{ "key": "s.eh.v", "text": "Victory!" }], "ending": true, "ending_kind": "victory" },
        "quiet_end": { "speaker": "n", "lines": [{ "key": "s.eh.q", "text": "Quiet." }], "ending": true }
      }
    }"#;
    let ext_proj = check_project(&[("assets/story/ext_hook.json", ext_hook_story)], None, None);
    assert!(ext_proj.ok, "external quest hook must have 0 errors: {:?}", ext_proj.problems);
    assert_eq!(ext_proj.error_count(), 0, "{:?}", ext_proj.problems);
    assert_eq!(ext_proj.warning_count(), 0, "{:?}", ext_proj.problems);
    assert_eq!((ext_proj.endings_total, ext_proj.endings_reachable), (2, 2));

    // 2. Chained `QuestStart` hooks in `on_enter` (`q1 -> b1 (on_enter: quest_start q2) -> b2`)
    //    must not be discarded in `transition_to`.
    let chained_story = r#"{
      "format": "specula.story.v1",
      "id": "chained_hooks",
      "title": { "key": "s.ch", "text": "Chained" },
      "start": "intro",
      "quest_hooks": { "q1": "b1", "q2": "b2" },
      "flags": ["armed"],
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "choices": [
            { "id": "go", "line": { "key": "s.ch.go", "text": "Go." }, "do": [{ "flag_set": "armed" }, { "quest_start": "q1" }], "next": "fallback_end" }
          ]
        },
        "b1": {
          "speaker": "n",
          "on_enter": [{ "quest_start": "q2" }],
          "next": "fallback_end"
        },
        "b2": {
          "speaker": "n",
          "choices": [
            { "id": "finish", "line": { "key": "s.ch.fin", "text": "Finish." }, "if": { "flag": "armed" }, "next": "chained_end" }
          ]
        },
        "fallback_end": { "speaker": "n", "ending": true },
        "chained_end": { "speaker": "n", "ending": true, "ending_kind": "victory" }
      }
    }"#;
    let chained = check_project(&[("assets/story/chained.json", chained_story)], None, None);
    assert!(chained.ok, "chained quest hooks must reach chained_end: {:?}", chained.problems);
    assert_eq!((chained.endings_total, chained.endings_reachable), (2, 2));

    // 3. Cross-system story with `Effect::Dialogue` where reputation/RPG/colloquium flag can be
    //    granted externally -> downgraded to Warning (0 Errors, ok == true), WHILE a provably
    //    closed-world impossible `var` guard in the same story is STILL caught as Error!
    let cross_ok_story = r#"{
      "format": "specula.story.v1",
      "id": "cross_dialogue",
      "title": { "key": "s.cd", "text": "Cross Dialogue" },
      "start": "intro",
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Envoy" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "on_enter": [{ "dialogue": "council_talk" }],
          "choices": [
            { "id": "ally", "line": { "key": "s.cd.a", "text": "Claim alliance." }, "if": { "all": [{ "rep": ["council", "gte", 40] }, { "flag": "helped_in_dialogue" }] }, "next": "ally_end" },
            { "id": "leave", "line": { "key": "s.cd.l", "text": "Leave." }, "next": "plain_end" }
          ]
        },
        "ally_end": { "speaker": "n", "ending": true, "ending_kind": "victory" },
        "plain_end": { "speaker": "n", "ending": true }
      }
    }"#;
    let cross_ok = check_project(&[("assets/story/cross.json", cross_ok_story)], Some(("assets/reputation.json", COUNCIL_REP)), None);
    assert!(cross_ok.ok, "external-channel rep/flag guard must not produce false-positive Error: {:?}", cross_ok.problems);
    assert_eq!(cross_ok.error_count(), 0, "{:?}", cross_ok.problems);
    assert!(
        cross_ok.problems.iter().any(|p| p.code == "guard_unreachable_ending" && p.severity == Severity::Warning && p.message.contains("external channels")),
        "{:?}",
        cross_ok.problems
    );

    // Closed-world story-internal `var` impossibility is STILL an Error even with `dialogue` present.
    let cross_var_locked = r#"{
      "format": "specula.story.v1",
      "id": "cross_var_locked",
      "title": { "key": "s.cv", "text": "Cross Var Locked" },
      "start": "intro",
      "vars": { "tokens": { "default": 0, "min": 0, "max": 5 } },
      "speakers": { "n": { "name": { "key": "sp.n", "text": "Envoy" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "on_enter": [{ "dialogue": "council_talk" }],
          "choices": [
            { "id": "bad_var", "line": { "key": "s.cv.b", "text": "Impossible." }, "if": { "var": ["tokens", "gte", 5] }, "next": "locked_end" },
            { "id": "leave", "line": { "key": "s.cv.l", "text": "Leave." }, "next": "plain_end" }
          ]
        },
        "locked_end": { "speaker": "n", "ending": true, "ending_kind": "secret" },
        "plain_end": { "speaker": "n", "ending": true }
      }
    }"#;
    let cross_err = check_project(&[("assets/story/cross_var.json", cross_var_locked)], None, None);
    assert!(!cross_err.ok, "closed-world story var lock must still fail with Error: {:?}", cross_err.problems);
    assert!(
        cross_err.problems.iter().any(|p| p.code == "guard_unreachable_ending" && p.severity == Severity::Error && p.at == "beats.locked_end"),
        "{:?}",
        cross_err.problems
    );
}

#[test]
fn solver_keeps_impossible_bounds_as_errors_and_checks_all_frontiers_for_open_world_endings() {
    // R2-M1(a): Provably impossible bounds (`rep >= 500` over max=100, `level >= 50` over
    // max_level=3, `stat >= 500` over max=50, or unset `flag` with NO `dialogue` channel) must
    // STAY hard Errors even when external channels exist!
    let impossible_bounds_story = r#"{
      "format": "specula.story.v1",
      "id": "impossible_bounds",
      "title": { "key": "s.ib", "text": "Impossible Bounds" },
      "start": "intro",
      "flags": ["never_set"],
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "on_enter": [{ "emit": "external_ping" }],
          "choices": [
            { "id": "bad_rep", "line": { "key": "s.ib.1", "text": "Rep 500." }, "if": { "rep": ["council", "gte", 500] }, "next": "end_rep" },
            { "id": "bad_lvl", "line": { "key": "s.ib.2", "text": "Lvl 50." }, "if": { "level": ["gte", 50] }, "next": "end_lvl" },
            { "id": "bad_stat", "line": { "key": "s.ib.3", "text": "Grit 500." }, "if": { "stat": ["grit", "gte", 500] }, "next": "end_stat" },
            { "id": "bad_flag", "line": { "key": "s.ib.4", "text": "No dialogue flag." }, "if": { "flag": "never_set" }, "next": "end_flag" },
            { "id": "ok", "line": { "key": "s.ib.5", "text": "Leave." }, "next": "end_ok" }
          ]
        },
        "end_rep": { "speaker": "n", "ending": true },
        "end_lvl": { "speaker": "n", "ending": true },
        "end_stat": { "speaker": "n", "ending": true },
        "end_flag": { "speaker": "n", "ending": true },
        "end_ok": { "speaker": "n", "ending": true }
      }
    }"#;
    let rep = check_project(
        &[("assets/story/ib.json", impossible_bounds_story)],
        Some(("assets/reputation.json", COUNCIL_REP)),
        Some(("assets/rpg.json", HERO_RPG)),
    );
    assert!(!rep.ok, "provably impossible bounds must stay Errors: {:?}", rep.problems);
    for ending in ["beats.end_rep", "beats.end_lvl", "beats.end_stat", "beats.end_flag"] {
        assert!(
            rep.problems.iter().any(|p| p.code == "guard_unreachable_ending" && p.severity == Severity::Error && p.at == ending),
            "expected hard Error for {ending}: {:?}",
            rep.problems
        );
    }

    // R2-M1(b): Multi-frontier ending with `a_bad` (closed-world impossible var guard sorting
    // first alphabetically) AND `b_good` (externally satisfiable rep guard within bounds) must
    // inspect ALL frontiers and downgrade cleanly to Warning!
    let multi_frontier_story = r#"{
      "format": "specula.story.v1",
      "id": "multi_frontier",
      "title": { "key": "s.mf", "text": "Multi Frontier" },
      "start": "intro",
      "vars": { "tokens": { "default": 0, "min": 0, "max": 5 } },
      "speakers": { "n": { "name": { "key": "sp.n", "text": "N" } } },
      "beats": {
        "intro": {
          "speaker": "n",
          "on_enter": [{ "dialogue": "council_talk" }],
          "choices": [
            { "id": "go_a", "line": { "key": "s.mf.a", "text": "Path A." }, "next": "a_bad" },
            { "id": "go_b", "line": { "key": "s.mf.b", "text": "Path B." }, "next": "b_good" }
          ]
        },
        "a_bad": {
          "speaker": "n",
          "choices": [
            { "id": "locked_var", "line": { "key": "s.mf.av", "text": "Locked." }, "if": { "var": ["tokens", "gte", 5] }, "next": "shared_end" },
            { "id": "retire_a", "line": { "key": "s.mf.ar", "text": "Retire." }, "next": "plain_end" }
          ]
        },
        "b_good": {
          "speaker": "n",
          "choices": [
            { "id": "ext_rep", "line": { "key": "s.mf.br", "text": "External Rep." }, "if": { "rep": ["council", "gte", 40] }, "next": "shared_end" },
            { "id": "retire_b", "line": { "key": "s.mf.bl", "text": "Retire." }, "next": "plain_end" }
          ]
        },
        "shared_end": { "speaker": "n", "ending": true, "ending_kind": "victory" },
        "plain_end": { "speaker": "n", "ending": true }
      }
    }"#;
    let mf = check_project(&[("assets/story/mf.json", multi_frontier_story)], Some(("assets/reputation.json", COUNCIL_REP)), None);
    assert!(mf.ok, "multi-frontier ending reachable via b_good external rep must downgrade to Warning: {:?}", mf.problems);
    assert_eq!(mf.error_count(), 0, "{:?}", mf.problems);
    assert!(
        mf.problems.iter().any(|p| p.code == "guard_unreachable_ending" && p.severity == Severity::Warning && p.at == "beats.shared_end"),
        "{:?}",
        mf.problems
    );
}
