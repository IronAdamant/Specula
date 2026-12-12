//! Reputation schema parity, 1-hop spillover math, forged-notice refusal, and linked host tests.

use super::*;
use specula::logic::tools::no_journal;
use specula::logic::LogicHost;
use specula::world::{EntityKey, Shape, SpawnSpec, World, WorldError};
use specula_core::Json;
use specula_logic::ModuleCode;

const HZ: u32 = 30;

#[test]
fn shipped_reputation_matches_specula_fabula_and_rejects_bad_data() {
    let sdk = Data::parse(DATA).unwrap();
    let fab = specula_fabula::Reputation::parse("reputation.json", DATA).unwrap();
    assert!(fab.validate("reputation.json").is_empty());
    assert_eq!(sdk.factions.len(), fab.factions.len());
    assert_eq!(sdk.npcs.len(), fab.npcs.len());

    let mut sdk_st = State::from_data(&sdk);
    let mut fab_st = specula_fabula::ReputationState::from_def(&fab);
    for (target, delta) in [("watch", 30), ("warden", 40), ("guild", -25), ("circle", 12), ("watch", 90)] {
        let o1 = sdk_st.apply_delta(&sdk, target, delta).unwrap();
        let o2 = fab_st.apply_delta(&fab, target, delta).unwrap();
        assert_eq!(sdk_st.scores, fab_st.standings, "scores diverged on ({target}, {delta})");
        assert_eq!(o1.tier_changes.len(), o2.tier_changes.len());
        for (a, b) in o1.tier_changes.iter().zip(&o2.tier_changes) {
            assert_eq!((&a.target, &a.old_tier, &a.new_tier, a.old_score, a.new_score), (&b.target, &b.old_tier, &b.new_tier, b.old_score, b.new_score));
        }
    }

    // Invalid cases rejected by both parsers.
    let gap = DATA.replace(r#""min": 0, "max": 49"#, r#""min": 1, "max": 49"#);
    assert_eq!(Data::parse(&gap).unwrap_err().code, "bad_data");
    assert!(specula_fabula::Reputation::parse("r.json", &gap).is_err());

    let zero_den = DATA.replace(r#""den": 2"#, r#""den": 0"#);
    assert_eq!(Data::parse(&zero_den).unwrap_err().code, "bad_data");
    assert!(specula_fabula::Reputation::parse("r.json", &zero_den).is_err());

    let amp = DATA.replace(r#""num": -1, "den": 2"#, r#""num": -3, "den": 2"#);
    assert_eq!(Data::parse(&amp).unwrap_err().code, "bad_data");
    assert!(specula_fabula::Reputation::parse("r.json", &amp).is_err());
}

#[test]
fn spillover_is_strictly_one_hop_and_clamps_cleanly() {
    let data = Data::parse(DATA).unwrap();
    let mut st = State::from_data(&data);
    // warden -> watch (+1/2). watch -> guild (-1/2) must NOT fire when changing warden.
    let out = st.apply_delta(&data, "warden", 40).unwrap();
    assert_eq!(st.score(&data, "warden"), Some(50));
    assert_eq!(st.score(&data, "watch"), Some(20));
    assert_eq!(st.score(&data, "guild"), Some(0), "second hop must not trigger");
    assert_eq!(out.tier_changes.len(), 1);
    assert_eq!(out.tier_changes[0].target, "warden");
    assert_eq!(out.tier_changes[0].new_tier, "trusted");

    // Clamping at bounds.
    st.apply_delta(&data, "watch", 500).unwrap();
    assert_eq!(st.score(&data, "watch"), Some(100));
    assert_eq!(st.score(&data, "guild"), Some(-100));
}

struct Run {
    host: LogicHost,
    world: World,
    tick: u64,
}

impl Run {
    fn new() -> Run {
        let mut r = Run { host: LogicHost::new(), world: World::default(), tick: 0 };
        r.host.load(ModuleCode::of::<Fama>(), Default::default(), Some(7), &mut r.world, 0, HZ, &mut no_journal()).expect("loads");
        let mut g = SpawnSpec::new(Shape::Group);
        g.name = Some("ambulo".into());
        r.world.spawn(g, "tester").unwrap();
        let mut p = SpawnSpec::new(Shape::Sphere);
        p.name = Some("player".into());
        p.parent = Some(EntityKey::Path("/ambulo".into()));
        r.world.spawn(p, "tester").unwrap();
        r
    }

    fn player(&self) -> u64 {
        self.world.find_path("/ambulo/player").unwrap()
    }

    fn ticks(&mut self, n: u64) {
        for _ in 0..n {
            self.host.tick(&mut self.world, self.tick, HZ, &mut no_journal());
            self.tick += 1;
        }
    }

    fn hook(&mut self, hook: &str, args: &str) -> Result<Json, WorldError> {
        self.host.call_hook(hook, &Json::parse(args).unwrap(), "test", "tester", &mut self.world, self.tick, HZ, &mut no_journal())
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
}

#[derive(Default)]
struct Forger;
impl Module for Forger {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "forger",
            hooks: vec![HookDef { name: "emit", doc: "emits an event", args: r#"{"type": "object"}"# }],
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
fn host_hooks_events_and_forged_notice_refusal() {
    let mut r = Run::new();
    let p = r.player();
    let st = r.hook("fama/change", &format!(r#"{{"actor": {p}, "target": "watch", "delta": 50, "reason": "lit_fires"}}"#)).unwrap();
    assert_eq!(st.get("scores").and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(50));
    assert_eq!(st.get("scores").and_then(|s| s.get("guild")).and_then(Json::as_i64), Some(-25));
    assert_eq!(st.get("tiers").and_then(|t| t.get("watch")).and_then(|w| w.get("id")).and_then(Json::as_str), Some("trusted"));
    assert_eq!(st.get("tiers").and_then(|t| t.get("guild")).and_then(|g| g.get("id")).and_then(Json::as_str), Some("wary"));
    r.ticks(1);
    assert_eq!(r.events("fama_changed").len(), 2);
    assert_eq!(r.events("fama_tier_changed").len(), 2);

    // Forged fama_changed from another module is refused.
    r.host.load(ModuleCode::of::<Forger>(), Default::default(), None, &mut r.world, r.tick, HZ, &mut no_journal()).unwrap();
    r.hook("forger/emit", &format!(r#"{{"name": "fama_changed", "data": {{"actor": {p}, "target": "watch", "new_score": 100}}}}"#)).unwrap();
    r.ticks(2);
    assert!(r.events("fama_refused").iter().any(|e| e.get("code").and_then(Json::as_str) == Some("forged")));

    // Set score directly without spillover.
    let st2 = r.hook("fama/set", &format!(r#"{{"actor": {p}, "target": "circle", "value": 60}}"#)).unwrap();
    assert_eq!(st2.get("scores").and_then(|s| s.get("circle")).and_then(Json::as_i64), Some(60));
    assert_eq!(st2.get("scores").and_then(|s| s.get("watch")).and_then(Json::as_i64), Some(50));
}
