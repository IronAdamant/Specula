//! Golden schema/semantic parity and full 7-module linked-host RPG integration proof:
//! `inventarium` + `facultas` + `colloquium` + `quaestio` + `fama` + `gradus` + `fabula`.
//!
//! Proves:
//! 1. Golden parity: shipped `story.json`, `reputation.json`, and `rpg.json` pass
//!    `specula_fabula::validate_project` (including the 4,096-state behavioral solver with 0
//!    errors, 0 warnings, and 3/3 reachable endings) and match SDK module semantics bit-for-bit.
//! 2. Two distinct branching RPG paths reaching two distinct endings (`watch_victory` and
//!    `guild_ending`), exercising quest init (`quest_hooks`), 1-hop reputation spillover, XP
//!    multi-level-up, inventory-checked equipment, perk ability unlocks (`facultas_learn`),
//!    attribute/reputation-gated dialogue choices, and `shell.rs` caption + music mood state.
//! 3. Twin-run `world_hash` & module-state determinism, full journal replay parity, mid-story
//!    save/load parity, and forged-event refusal across all new modules.

use specula::journal::Journal;
use specula::logic::LogicHost;
use specula::swarm::Swarm;
use specula::world::{EntityKey, Recording, Shape, SpawnSpec, World, WorldError};
use specula::write_policy::module_tick_commit;
use specula_core::Json;
use specula_fabula::{
    validate_project, ExternalRefs, ProjectInput, Reputation, ReputationState, Rpg, RpgState, Story, StoryState as FabStoryState,
};
use specula_logic::ModuleCode;
use specula_sdk::{Cx, HookDef, Module, ModuleInfo, SdkError, Value};
use std::collections::BTreeSet;

const HZ: u32 = 30;
const SEED: u64 = 17;

fn keys_of(json_text: &str, field: &str) -> BTreeSet<String> {
    let doc = Json::parse(json_text).expect("valid module json");
    doc.get(field)
        .and_then(Json::as_object)
        .expect("object map")
        .iter()
        .map(|(k, _)| k.clone())
        .collect()
}

#[test]
fn golden_schema_and_behavioral_solver_parity() {
    let external_refs = ExternalRefs {
        items: Some(keys_of(include_str!("../../inventarium/items.json"), "items")),
        abilities: Some(keys_of(include_str!("../../facultas/abilities.json"), "abilities")),
        dialogues: Some(keys_of(include_str!("../../colloquium/dialogue.json"), "graphs")),
        quests: Some(keys_of(include_str!("../../quaestio/quests.json"), "quests")),
        timelines: None,
    };

    let report = validate_project(&ProjectInput {
        stories: &[("assets/story/ashen_watch.json", fabula::DATA)],
        reputation: Some(("assets/reputation.json", fama::DATA)),
        rpg: Some(("assets/rpg.json", gradus::DATA)),
        voice_packs: &[],
        external_refs,
    });
    assert!(report.ok, "validate_project errors: {:?}", report.problems);
    assert_eq!(report.error_count(), 0, "{:?}", report.problems);
    assert_eq!(report.warning_count(), 0, "{:?}", report.problems);
    assert_eq!((report.stories_checked, report.endings_total, report.endings_reachable), (1, 3, 3));
    assert!(!report.solver_truncated);
    assert!(report.solver_states_explored > 0);

    // Semantic parity: Reputation (`fama` vs `specula-fabula`).
    let sdk_rep = fama::Data::parse(fama::DATA).unwrap();
    let fab_rep = Reputation::parse("assets/reputation.json", fama::DATA).unwrap();
    let mut sdk_rs = fama::State::from_data(&sdk_rep);
    let mut fab_rs = ReputationState::from_def(&fab_rep);
    for (target, delta) in [("watch", 30), ("warden", 40), ("guild", 25), ("broker", 30), ("watch", -150)] {
        sdk_rs.apply_delta(&sdk_rep, target, delta).unwrap();
        fab_rs.apply_delta(&fab_rep, target, delta).unwrap();
        assert_eq!(sdk_rs.scores, fab_rs.standings);
        for id in sdk_rs.scores.keys() {
            assert_eq!(sdk_rs.tier_id(&sdk_rep, id), fab_rs.tier_id(&fab_rep, id));
        }
    }

    // Semantic parity: RPG (`gradus` vs `specula-fabula`).
    let sdk_rpg = gradus::Data::parse(gradus::DATA).unwrap();
    let fab_rpg = Rpg::parse("assets/rpg.json", gradus::DATA).unwrap();
    let mut sdk_gs = gradus::State::from_data(&sdk_rpg);
    let mut fab_gs = RpgState::from_def(&fab_rpg);
    sdk_gs.grant_xp(&sdk_rpg, 270).unwrap();
    fab_gs.grant_xp(&fab_rpg, 270).unwrap();
    sdk_gs.spend_points(&sdk_rpg, "grit", 1).unwrap();
    fab_gs.spend_points(&fab_rpg, "grit", 1).unwrap();
    sdk_gs.equip(&sdk_rpg, Some("tool"), "lantern").unwrap();
    fab_gs.equip(&fab_rpg, "lantern").unwrap();
    sdk_gs.unlock_perk(&sdk_rpg, "iron_nerve").unwrap();
    fab_gs.unlock_perk(&fab_rpg, "iron_nerve").unwrap();
    assert_eq!((sdk_gs.level, sdk_gs.xp, sdk_gs.unspent_points, sdk_gs.unspent_perk_points), (fab_gs.level, fab_gs.xp, fab_gs.unspent_points, fab_gs.unspent_perk_points));
    assert_eq!(sdk_gs.eval_all_derived(&sdk_rpg).unwrap(), fab_gs.eval_all_derived(&fab_rpg).unwrap());

    // Semantic parity: Story (`fabula` vs `specula-fabula`).
    let sdk_story = fabula::Data::parse(fabula::DATA).unwrap();
    let fab_story = Story::parse("assets/story/ashen_watch.json", fabula::DATA).unwrap();
    assert_eq!(sdk_story.beats.len(), fab_story.beats.len());
    let (mut fab_ss, _) = FabStoryState::start(&fab_story).unwrap();
    let rep_init = ReputationState::from_def(&fab_rep);
    let rpg_init = RpgState::from_def(&fab_rpg);
    let out = fab_ss.choose_with_context(&fab_story, "pledge_watch", Some((&fab_rep, &rep_init)), Some((&fab_rpg, &rpg_init))).unwrap();
    assert_eq!(out.beat, "watch_briefing");
    assert!(fab_ss.flags.contains("sworn_watch"));
    assert_eq!(fab_ss.vars.get("resolve_tokens"), Some(&2));

    // Hostile fixture parity: both `specula-fabula` and SDK parsers reject every malformed input.
    let bad_rep = fama::DATA.replace(r#""min": 0, "max": 49"#, r#""min": 2, "max": 49"#);
    assert!(fama::Data::parse(&bad_rep).is_err() && Reputation::parse("r.json", &bad_rep).is_err());

    let bad_rpg = gradus::DATA.replace("[0, 100, 250, 500, 900]", "[0, 300, 250, 500, 900]");
    assert!(gradus::Data::parse(&bad_rpg).is_err() && Rpg::parse("g.json", &bad_rpg).is_err());

    let bad_story = fabula::DATA.replace(r#""start": "arrival","#, r#""start": "missing_beat","#);
    assert!(fabula::Data::parse(&bad_story).is_err());
    let fab_bad = Story::parse("s.json", &bad_story).unwrap();
    assert!(fab_bad.validate("s.json").iter().any(|p| p.code == "missing_start"));
}

struct RpgRun {
    host: LogicHost,
    world: World,
    swarm: Swarm,
    tick: u64,
}

impl RpgRun {
    fn new() -> RpgRun {
        let mut world = World::default();
        let mut g = SpawnSpec::new(Shape::Group);
        g.name = Some("ambulo".into());
        world.spawn(g, "tester").unwrap();
        let mut p = SpawnSpec::new(Shape::Sphere);
        p.name = Some("player".into());
        p.parent = Some(EntityKey::Path("/ambulo".into()));
        world.spawn(p, "tester").unwrap();

        let swarm = Swarm::with_journal(Journal::new(&world, "base"));
        world.set_recording(Recording::Full);

        let mut r = RpgRun { host: LogicHost::new(), world, swarm, tick: 0 };
        r.load_all_seven();
        r.ticks(1);
        r
    }

    fn load_all_seven(&mut self) {
        let codes = [
            ModuleCode::of::<inventarium::Inventarium>(),
            ModuleCode::of::<facultas::Facultas>(),
            ModuleCode::of::<colloquium::Colloquium>(),
            ModuleCode::of::<quaestio::Quaestio>(),
            ModuleCode::of::<fama::Fama>(),
            ModuleCode::of::<gradus::Gradus>(),
            ModuleCode::of::<fabula::Fabula>(),
        ];
        for code in codes {
            let mut commit = module_tick_commit(&mut self.swarm, self.tick);
            self.host.load(code, Default::default(), Some(SEED), &mut self.world, self.tick, HZ, &mut commit).expect("module loads");
        }
    }

    fn ticks(&mut self, n: u64) {
        for _ in 0..n {
            let mut commit = module_tick_commit(&mut self.swarm, self.tick);
            self.host.tick(&mut self.world, self.tick, HZ, &mut commit);
            self.tick += 1;
        }
    }

    fn hook(&mut self, hook: &str, args: &str) -> Result<Json, WorldError> {
        let mut commit = module_tick_commit(&mut self.swarm, self.tick);
        self.host.call_hook(hook, &Json::parse(args).unwrap(), "test", "tester", &mut self.world, self.tick, HZ, &mut commit)
    }

    fn player(&self) -> &specula::world::Entity {
        self.world.get(self.world.find_path("/ambulo/player").unwrap()).unwrap()
    }

    fn player_id(&self) -> u64 {
        self.world.find_path("/ambulo/player").unwrap()
    }

    fn module_state(&self, module: &str, key: &str) -> Option<Value> {
        self.host.states().find(|(m, _)| *m == module).and_then(|(_, map)| map.get(key).cloned())
    }

    fn events(&self, name: &str) -> Vec<Json> {
        let s = self.host.status(None, true).unwrap();
        s.get("events")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter(|e| e.get("name").and_then(Json::as_str) == Some(name))
            .map(|e| e.get("data").cloned().unwrap_or(Json::Null))
            .collect()
    }

    fn hashes(&mut self) -> (u64, Option<u64>) {
        (self.world.state_hash(), self.host.state_hash())
    }

    fn assert_all_running(&self) {
        for m in ["inventarium", "facultas", "colloquium", "quaestio", "fama", "gradus", "fabula"] {
            assert!(self.host.running(m), "{m} stopped: {}", self.host.status(Some(m), true).unwrap());
        }
    }
}

/// First half of Path A (Watch Guardian): start -> pledge_watch -> quest_hooks("watch_fires") ->
/// fires_lit -> verify spillover, level-up, negative dialogue gate, equip lantern, spend grit,
/// unlock iron_nerve -> facultas learns ward.
fn path_a_first_half(r: &mut RpgRun) {
    let st = r.hook("fabula/start", r#"{"actor": "/ambulo/player"}"#).unwrap();
    assert_eq!(st.get("beat").and_then(Json::as_str), Some("arrival"));
    assert_eq!(r.module_state("fabula", "music_mood"), Some(Value::from("explore")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("story.ashen_watch.arrival.01")));

    // Step to second caption line of arrival.
    r.hook("fabula/advance", r#"{"actor": "/ambulo/player"}"#).unwrap();
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("story.ashen_watch.arrival.02")));

    // Pledge to the Watch: emits rep, XP, lantern item, and watch_fires quest_start.
    r.hook("fabula/choose", r#"{"actor": "/ambulo/player", "choice": "pledge_watch"}"#).unwrap();
    assert_eq!(r.module_state("fabula", "music_mood"), Some(Value::from("tension")));

    // Tick 1: inventarium gives lantern, quaestio starts watch_fires, fama applies watch +30
    // (guild -15 spillover -> wary), gradus grants 120 XP (level 2).
    r.ticks(1);
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(30));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("guild")).and_then(Json::as_i64), Some(-15));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("tiers")).and_then(|t| t.get("guild")).and_then(Json::as_str), Some("wary"));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("level")).and_then(Json::as_i64), Some(2));
    assert_eq!(r.player().props.get("quests").and_then(|q| q.get("watch_fires")).and_then(|w| w.get("state")).and_then(Json::as_str), Some("active"));

    // Tick 2: fabula reacts to genuine quaestio_started("watch_fires") via quest_hooks -> fires_lit!
    r.ticks(1);
    assert_eq!(r.player().props.get("story").and_then(|s| s.get("beat")).and_then(Json::as_str), Some("fires_lit"));
    assert_eq!(r.module_state("fabula", "music_mood"), Some(Value::from("combat")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("story.ashen_watch.fires.01")));

    // Tick 3: colloquium starts warden_council (before watch hits 50 -> gated choice locked!),
    // fama applies warden +40 (spillover watch +20 -> 50 trusted!), gradus grants +150 XP (level 3).
    r.ticks(1);
    let preview = r.hook("colloquium/state", r#"{"actor": "/ambulo/player"}"#).unwrap();
    assert_eq!(preview.get("choices").and_then(Json::as_array).map(|c| c.len()), Some(1), "gated dialogue choice must stay locked before watch >= 50");
    assert_eq!(r.module_state("colloquium", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("dialogue.warden.council")));
    r.hook("colloquium/end", r#"{"actor": "/ambulo/player"}"#).unwrap();
    assert_eq!(r.module_state("colloquium", "caption"), None, "colloquium caption clears on talk end");

    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(50));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("tiers")).and_then(|t| t.get("watch")).and_then(Json::as_str), Some("trusted"));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("level")).and_then(Json::as_i64), Some(3));

    // Equip check: unowned silver_key is refused; owned lantern succeeds (+2 focus).
    let err = r.hook("gradus/equip", r#"{"actor": "/ambulo/player", "slot": "trinket", "item": "silver_key"}"#).unwrap_err();
    assert!(format!("{err:?}").contains("missing_item"), "{err:?}");
    let eq = r.hook("gradus/equip", r#"{"actor": "/ambulo/player", "slot": "tool", "item": "lantern"}"#).unwrap();
    assert_eq!(eq.get("attrs").and_then(|a| a.get("focus")).and_then(Json::as_i64), Some(6));
    assert_eq!(eq.get("derived").and_then(|d| d.get("crit_milli")).and_then(Json::as_i64), Some(75));

    // Spend grit +1 and unlock iron_nerve perk -> emits facultas_learn("ward").
    r.hook("gradus/spend", r#"{"actor": "/ambulo/player", "attr": "grit", "points": 1}"#).unwrap();
    let pk = r.hook("gradus/perk", r#"{"actor": "/ambulo/player", "perk": "iron_nerve"}"#).unwrap();
    assert_eq!(pk.get("attrs").and_then(|a| a.get("grit")).and_then(Json::as_i64), Some(10));
    r.ticks(1);
    let known = r.player().props.get("abilities").and_then(|a| a.get("known")).cloned().unwrap();
    assert_eq!(known, Json::parse(r#"["flare", "ward"]"#).unwrap(), "iron_nerve perk must unlock ward in facultas");
}

/// Second half of Path A: re-enter warden_council with unlocked gated choice -> triggers
/// fabula_choose("hold_the_wall") -> watch_victory ending + watch_fires quest completion rewards.
fn path_a_second_half(r: &mut RpgRun) {
    let talk = r.hook("colloquium/start", r#"{"actor": "/ambulo/player", "graph": "warden_council"}"#).unwrap();
    assert_eq!(talk.get("choices").and_then(Json::as_array).map(|c| c.len()), Some(2), "attribute+reputation-gated choice must unlock now");
    assert_eq!(talk.get("manner").and_then(Json::as_str), Some("urgent"));
    r.hook("colloquium/choose", r#"{"actor": "/ambulo/player", "choice": 1}"#).unwrap();
    assert_eq!(r.module_state("colloquium", "caption").and_then(|c| c.get("manner").cloned()), Some(Value::from("warm")));
    r.hook("colloquium/next", r#"{"actor": "/ambulo/player"}"#).unwrap();

    // Deliver dialogue effects -> fabula enters watch_victory & signals watch_fires -> quaestio
    // completes watch_fires & delivers reputation (+15) + XP (+100) rewards.
    r.ticks(3);

    let story = r.player().props.get("story").cloned().unwrap();
    assert_eq!(story.get("ended"), Some(&Json::Bool(true)));
    assert_eq!(story.get("ending").and_then(Json::as_str), Some("watch_victory"));
    assert_eq!(story.get("ending_kind").and_then(Json::as_str), Some("victory"));
    assert_eq!(r.module_state("fabula", "music_mood"), Some(Value::from("victory")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("story.ashen_watch.end.watch")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("manner").cloned()), Some(Value::from("happy")));

    assert_eq!(r.player().props.get("quests").and_then(|q| q.get("watch_fires")).and_then(|w| w.get("state")).and_then(Json::as_str), Some("done"));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(75));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("xp")).and_then(Json::as_i64), Some(400));
    r.assert_all_running();
}

/// Alternate branching path (Lantern Guild -> guild_ending).
fn play_path_b(r: &mut RpgRun) {
    r.hook("fabula/start", r#"{"actor": "/ambulo/player"}"#).unwrap();
    r.hook("fabula/choose", r#"{"actor": "/ambulo/player", "choice": "pact_guild"}"#).unwrap();
    r.ticks(1);

    assert_eq!(r.player().props.get("story").and_then(|s| s.get("beat")).and_then(Json::as_str), Some("guild_hall"));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("guild")).and_then(Json::as_i64), Some(55));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("tiers")).and_then(|t| t.get("guild")).and_then(Json::as_str), Some("trusted"));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(-20));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("level")).and_then(Json::as_i64), Some(3));

    // Equip silver_key granted by pact_guild -> boosts guile (+2) and max_hp (+15).
    let eq = r.hook("gradus/equip", r#"{"actor": "/ambulo/player", "slot": "trinket", "item": "silver_key"}"#).unwrap();
    assert_eq!(eq.get("attrs").and_then(|a| a.get("guile")).and_then(Json::as_i64), Some(5));
    assert_eq!(eq.get("derived").and_then(|d| d.get("max_hp")).and_then(Json::as_i64), Some(150));

    // Seal Guild monopoly -> free perk keen_eye unlocks dash in facultas and enters guild_ending.
    r.hook("fabula/choose", r#"{"actor": "/ambulo/player", "choice": "seal_monopoly"}"#).unwrap();
    r.ticks(2);

    let story = r.player().props.get("story").cloned().unwrap();
    assert_eq!(story.get("ended"), Some(&Json::Bool(true)));
    assert_eq!(story.get("ending").and_then(Json::as_str), Some("guild_ending"));
    assert_eq!(story.get("ending_kind").and_then(Json::as_str), Some("neutral"));
    assert_eq!(r.module_state("fabula", "music_mood"), Some(Value::from("town")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("key").cloned()), Some(Value::from("story.ashen_watch.end.guild")));
    assert_eq!(r.module_state("fabula", "caption").and_then(|c| c.get("manner").cloned()), Some(Value::from("mysterious")));

    let known = r.player().props.get("abilities").and_then(|a| a.get("known")).cloned().unwrap();
    assert_eq!(known, Json::parse(r#"["flare", "dash"]"#).unwrap(), "keen_eye story perk must unlock dash in facultas");
    r.assert_all_running();
}

#[test]
fn seven_module_host_plays_two_branching_paths_to_distinct_endings() {
    let mut a = RpgRun::new();
    path_a_first_half(&mut a);
    path_a_second_half(&mut a);

    let mut b = RpgRun::new();
    play_path_b(&mut b);

    assert_ne!(a.world.state_hash(), b.world.state_hash(), "distinct RPG story branches must produce distinct world states");
}

#[test]
fn twin_run_determinism_and_journal_replay_parity() {
    let (mut a1, mut a2) = (RpgRun::new(), RpgRun::new());
    assert_eq!(a1.hashes(), a2.hashes());
    path_a_first_half(&mut a1);
    path_a_first_half(&mut a2);
    assert_eq!(a1.hashes(), a2.hashes(), "twin runs must match at mid-story checkpoint");
    path_a_second_half(&mut a1);
    path_a_second_half(&mut a2);
    assert_eq!(a1.hashes(), a2.hashes(), "twin runs must match at ending");
    assert_eq!(a1.tick, a2.tick);

    let replayed_a = a1.swarm.journal().replay().expect("journal replayable");
    assert_eq!(replayed_a.state_hash(), a1.world.state_hash(), "Path A journal replay must equal live world_hash");

    let (mut b1, mut b2) = (RpgRun::new(), RpgRun::new());
    play_path_b(&mut b1);
    play_path_b(&mut b2);
    assert_eq!(b1.hashes(), b2.hashes());
    let replayed_b = b1.swarm.journal().replay().expect("journal replayable");
    assert_eq!(replayed_b.state_hash(), b1.world.state_hash(), "Path B journal replay must equal live world_hash");
}

#[test]
fn mid_story_save_load_parity() {
    let mut a = RpgRun::new();
    path_a_first_half(&mut a);

    let saved_modules = a.host.save_state().expect("modules ran");
    let files = specula::persist::render(&a.world);
    let mut world = specula::persist::load_with(|f| {
        files
            .iter()
            .find(|(n, _)| n == f)
            .map(|(_, t)| t.clone())
            .ok_or_else(|| specula::persist::PersistError::new("not_found", f.to_owned()))
    })
    .unwrap()
    .0;
    let swarm = Swarm::with_journal(Journal::new(&world, "loaded"));
    world.set_recording(Recording::Full);

    let mut b = RpgRun { host: LogicHost::new(), world, swarm, tick: a.tick };
    b.load_all_seven();
    let notes = b.host.restore_state(&saved_modules).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(b.hashes(), a.hashes(), "loaded mid-story run must match saved run immediately");

    path_a_second_half(&mut a);
    path_a_second_half(&mut b);
    assert_eq!(b.hashes(), a.hashes(), "loaded run must finish with identical world and module hashes");
}

#[derive(Default)]
struct Forger;
impl Module for Forger {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "forger",
            hooks: vec![HookDef { name: "emit", doc: "emits a forged notice", args: r#"{"type": "object"}"# }],
            ..ModuleInfo::default()
        }
    }
    fn hook(&self, cx: &mut Cx, _name: &str, args: &Value) -> Result<Value, SdkError> {
        let name = args.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        cx.emit(&name, args.get("data").cloned().unwrap_or_default())?;
        Ok(Value::Null)
    }
}

#[test]
fn forged_events_across_all_new_modules_are_refused() {
    let mut r = RpgRun::new();
    r.hook("fabula/start", r#"{"actor": "/ambulo/player"}"#).unwrap();
    // Give lantern and equip it so we can verify a forged inventarium_changed(count: 0) fails to drop it.
    r.hook("inventarium/give", r#"{"owner": "/ambulo/player", "item": "lantern", "count": 1}"#).unwrap();
    r.hook("gradus/equip", r#"{"actor": "/ambulo/player", "slot": "tool", "item": "lantern"}"#).unwrap();
    r.ticks(1);

    let pid = r.player_id();
    {
        let mut commit = module_tick_commit(&mut r.swarm, r.tick);
        r.host.load(ModuleCode::of::<Forger>(), Default::default(), None, &mut r.world, r.tick, HZ, &mut commit).unwrap();
    }

    for (ev, data) in [
        ("quaestio_started", format!(r#"{{"actor": {pid}, "quest": "watch_fires"}}"#)),
        ("fabula_ending", format!(r#"{{"actor": {pid}, "beat": "watch_victory"}}"#)),
        ("fama_changed", format!(r#"{{"actor": {pid}, "target": "watch", "new_score": 100}}"#)),
        ("inventarium_changed", format!(r#"{{"owner": {pid}, "item": "lantern", "delta": -1, "count": 0}}"#)),
        ("gradus_leveled", format!(r#"{{"actor": {pid}, "new_level": 5}}"#)),
        ("gradus_initialized", format!(r#"{{"actor": {pid}}}"#)),
        ("gradus_perk", format!(r#"{{"actor": {pid}, "perk": "keen_eye", "free": true}}"#)),
        ("gradus_unlock_perk", format!(r#"{{"actor": {pid}, "perk": "iron_nerve", "free": true}}"#)),
    ] {
        r.hook("forger/emit", &format!(r#"{{"name": "{ev}", "data": {data}}}"#)).unwrap();
    }
    r.ticks(2);

    assert!(r.events("fabula_refused").iter().any(|e| e.get("code").and_then(Json::as_str) == Some("forged")));
    assert!(r.events("fama_refused").iter().any(|e| e.get("code").and_then(Json::as_str) == Some("forged")));
    let gradus_refused = r.events("gradus_refused");
    assert!(
        gradus_refused.iter().any(|e| e.get("event").and_then(Json::as_str) == Some("gradus_perk") && e.get("code").and_then(Json::as_str) == Some("forged")),
        "forged free:true gradus_perk must be refused: {gradus_refused:?}"
    );
    assert!(
        gradus_refused.iter().any(|e| e.get("event").and_then(Json::as_str) == Some("gradus_unlock_perk") && e.get("code").and_then(Json::as_str) == Some("forged")),
        "forged free:true gradus_unlock_perk must be refused: {gradus_refused:?}"
    );

    // State remained completely untouched by all forged notices (initial reputation preserved,
    // no perks granted, lantern still equipped, beat unchanged).
    assert_eq!(r.player().props.get("story").and_then(|s| s.get("beat")).and_then(Json::as_str), Some("arrival"));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("equipped")).and_then(|e| e.get("tool")).and_then(Json::as_str), Some("lantern"));
    assert_eq!(r.player().props.get("rpg").and_then(|x| x.get("perks")).and_then(Json::as_array).map(<[Json]>::len), Some(0));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(0));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("scores")).and_then(|s| s.get("warden")).and_then(Json::as_i64), Some(10));
    assert_eq!(r.player().props.get("reputation").and_then(|x| x.get("tiers")).and_then(|t| t.get("warden")).and_then(Json::as_str), Some("neutral"));
}

#[test]
fn reputation_initial_scores_and_on_enter_choice_refresh_work_end_to_end() {
    let mut r = RpgRun::new();

    // 1. Fresh player after boot tick immediately has configured initial reputation (`warden = 10`,
    //    `neutral` tier) AND initial RPG progression (`level = 1`, `grit = 5`) before any
    //    `fama_change` or `gradus_xp` ever occurs (`H4`, `R2-H3`).
    let rep = r.player().props.get("reputation").expect("fama initializes props.reputation on boot");
    assert_eq!(rep.get("scores").and_then(|s| s.get("warden")).and_then(Json::as_i64), Some(10), "{rep}");
    assert_eq!(rep.get("tiers").and_then(|t| t.get("warden")).and_then(Json::as_str), Some("neutral"), "{rep}");
    assert_eq!(rep.get("scores").and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(0), "{rep}");
    assert_eq!(rep.get("tiers").and_then(|t| t.get("watch")).and_then(Json::as_str), Some("neutral"), "{rep}");
    let rpg = r.player().props.get("rpg").expect("gradus initializes props.rpg on boot");
    assert_eq!(rpg.get("level").and_then(Json::as_i64), Some(1), "{rpg}");
    assert_eq!(rpg.get("attrs").and_then(|a| a.get("grit")).and_then(Json::as_i64), Some(5), "{rpg}");

    // Verify `level >= 1` and `stat >= base` guards evaluate true at tick 0 without prior XP!
    let player_ent = r.player().clone();
    let e_val = specula_sdk::Value::map().with(
        "props",
        specula_sdk::Value::map()
            .with("reputation", specula_sdk::Value::map().with("scores", specula_sdk::Value::map().with("warden", 10)).with("tiers", specula_sdk::Value::map().with("warden", "neutral")))
            .with(
                "rpg",
                specula_sdk::Value::map()
                    .with("format", 1)
                    .with("level", rpg.get("level").and_then(Json::as_i64).unwrap())
                    .with("attrs", specula_sdk::Value::map().with("grit", rpg.get("attrs").and_then(|a| a.get("grit")).and_then(Json::as_i64).unwrap())),
            ),
    );
    let sdk_ent = specula_sdk::Entity { id: specula_sdk::Id(player_ent.id), data: e_val };
    let story_data = fabula::Data::parse(fabula::DATA).unwrap();
    let fresh_st = fabula::StoryState::fresh(&story_data);
    let facts = fabula::Facts { actor: &sdk_ent, story: &fresh_st };
    assert!(facts.holds(&fabula::Cond::Level { op: fabula::CmpOp::Gte, value: 1 }));
    assert!(facts.holds(&fabula::Cond::Stat { stat: "grit".into(), op: fabula::CmpOp::Gte, value: 5 }));

    // 2. A late-spawned secondary actor gets BOTH `props.reputation` and `props.rpg` initialized
    //    via `fama_init`/`gradus_init` on `fabula/start` so neither drifts to null/0.
    let mut late = SpawnSpec::new(Shape::Sphere);
    late.name = Some("late_hero".into());
    let late_id = r.world.spawn(late, "tester").unwrap().id;
    assert!(r.world.get(late_id).unwrap().props.get("reputation").is_none());
    assert!(r.world.get(late_id).unwrap().props.get("rpg").is_none());
    r.hook("fabula/start", &format!(r#"{{"actor": {late_id}}}"#)).unwrap();
    r.ticks(1);
    let late_rep = r.world.get(late_id).unwrap().props.get("reputation").expect("fabula_start triggers fama_init");
    assert_eq!(late_rep.get("scores").and_then(|s| s.get("warden")).and_then(Json::as_i64), Some(10), "{late_rep}");
    assert_eq!(late_rep.get("tiers").and_then(|t| t.get("warden")).and_then(Json::as_str), Some("neutral"), "{late_rep}");
    let late_rpg = r.world.get(late_id).unwrap().props.get("rpg").expect("fabula_start triggers gradus_init");
    assert_eq!(late_rpg.get("level").and_then(Json::as_i64), Some(1), "{late_rpg}");
    assert_eq!(late_rpg.get("attrs").and_then(|a| a.get("grit")).and_then(Json::as_i64), Some(5), "{late_rpg}");

    // 2b. A second late actor starting `colloquium/start` on `warden_council` initializes both
    //     `reputation` and `rpg` via `fama_init`/`gradus_init`. Initially only choice `[1]`
    //     ("prepare") is offered; once `fama_change` (`watch +50`) and `gradus_xp`/`spend`
    //     satisfy `watch >= 50, level >= 2, grit >= 7`, `colloquium` refreshes `choices` to
    //     `[0, 1]` automatically without re-entering the node (`R2-H3`)!
    let mut late2 = SpawnSpec::new(Shape::Sphere);
    late2.name = Some("late_talker".into());
    let late2_id = r.world.spawn(late2, "tester").unwrap().id;
    r.hook("colloquium/start", &format!(r#"{{"actor": {late2_id}, "graph": "warden_council"}}"#)).unwrap();
    r.ticks(2);
    assert!(r.world.get(late2_id).unwrap().props.get("reputation").is_some(), "colloquium/start must initialize props.reputation");
    assert!(r.world.get(late2_id).unwrap().props.get("rpg").is_some(), "colloquium/start must initialize props.rpg");
    let before_talk_choices = r.world.get(late2_id).unwrap().props.get("colloquium").and_then(|c| c.get("choices")).cloned();
    assert_eq!(before_talk_choices, Some(Json::parse("[1]").unwrap()), "before rep/rpg gains only choice 1 is offered");
    r.hook("fama/change", &format!(r#"{{"actor": {late2_id}, "target": "watch", "delta": 50}}"#)).unwrap();
    r.hook("gradus/xp", &format!(r#"{{"actor": {late2_id}, "amount": 100}}"#)).unwrap();
    r.hook("gradus/spend", &format!(r#"{{"actor": {late2_id}, "attr": "grit", "points": 2}}"#)).unwrap();
    r.ticks(2);
    let after_talk_choices = r.world.get(late2_id).unwrap().props.get("colloquium").and_then(|c| c.get("choices")).cloned();
    assert_eq!(after_talk_choices, Some(Json::parse("[0, 1]").unwrap()), "colloquium must refresh offered choices when fama/gradus state updates");

    // 3. Entering `guild_hall` emits `on_enter` `rep_add` (`broker +30` -> spillover `guild +15`,
    //    total `guild = 55 trusted`) and `xp_add` (`+150`, total level 3). Before cross-module
    //    effects land, `props.story.choices` does NOT include `seal_monopoly`; once `fama_changed`
    //    and `gradus_leveled` reach `fabula`, `props.story.choices` refreshes automatically!
    r.hook("fabula/start", r#"{"actor": "/ambulo/player"}"#).unwrap();
    r.hook("fabula/choose", r#"{"actor": "/ambulo/player", "choice": "pact_guild"}"#).unwrap();
    let before = r.player().props.get("story").and_then(|s| s.get("choices")).cloned().unwrap();
    assert_eq!(before, Json::parse(r#"["broker_truce"]"#).unwrap(), "before cross-module tick, seal_monopoly is not yet unlocked");

    // Tick 1: fama applies rep_add and emits fama_changed; gradus applies xp_add and emits gradus_leveled/stat_changed.
    // Tick 2: fabula sees fama_changed / gradus_leveled and refreshes props.story.choices automatically!
    r.ticks(2);
    let after = r.player().props.get("story").and_then(|s| s.get("choices")).cloned().unwrap();
    assert_eq!(
        after,
        Json::parse(r#"["seal_monopoly", "broker_truce"]"#).unwrap(),
        "props.story.choices must automatically unlock seal_monopoly after on_enter rep_add/xp_add"
    );
}
