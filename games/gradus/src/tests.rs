//! RPG progression schema parity, checked XP curves, safe derived AST, equipment inventory checks,
//! perk ability unlocks, forged-notice refusal, and linked host tests.

use super::*;
use specula::logic::tools::no_journal;
use specula::logic::LogicHost;
use specula::world::{EntityKey, Shape, SpawnSpec, World, WorldError};
use specula_core::Json;
use specula_logic::ModuleCode;

const HZ: u32 = 30;

#[test]
fn shipped_rpg_matches_specula_fabula_and_rejects_bad_data() {
    let sdk = Data::parse(DATA).unwrap();
    let fab = specula_fabula::Rpg::parse("rpg.json", DATA).unwrap();
    assert!(fab.validate("rpg.json").is_empty());

    let mut sdk_st = State::from_data(&sdk);
    let mut fab_st = specula_fabula::RpgState::from_def(&fab);

    // Multi-level-up, point spend, equip, perk unlock, and derived stat parity.
    sdk_st.grant_xp(&sdk, 270).unwrap();
    fab_st.grant_xp(&fab, 270).unwrap();
    assert_eq!((sdk_st.level, sdk_st.xp, sdk_st.unspent_points, sdk_st.unspent_perk_points), (fab_st.level, fab_st.xp, fab_st.unspent_points, fab_st.unspent_perk_points));

    sdk_st.spend_points(&sdk, "grit", 2).unwrap();
    fab_st.spend_points(&fab, "grit", 2).unwrap();
    sdk_st.equip(&sdk, Some("tool"), "lantern").unwrap();
    fab_st.equip(&fab, "lantern").unwrap();
    sdk_st.unlock_perk(&sdk, "iron_nerve").unwrap();
    fab_st.unlock_perk(&fab, "iron_nerve").unwrap();

    for attr in ["grit", "focus", "guile"] {
        assert_eq!(sdk_st.effective_attr(&sdk, attr), fab_st.effective_attr(&fab, attr), "attr {attr}");
    }
    assert_eq!(sdk_st.eval_all_derived(&sdk).unwrap(), fab_st.eval_all_derived(&fab).unwrap());

    // Overflow & negative XP rejection.
    assert_eq!(sdk_st.grant_xp(&sdk, -5).unwrap_err().code, "negative_xp");
    assert_eq!(sdk_st.grant_xp(&sdk, i64::MAX).unwrap_err().code, "xp_overflow");

    // Hostile data rejected by both parsers.
    let non_mono = DATA.replace("[0, 100, 250, 500, 900]", "[0, 250, 250, 500, 900]");
    assert_eq!(Data::parse(&non_mono).unwrap_err().code, "bad_data");
    assert!(specula_fabula::Rpg::parse("r.json", &non_mono).is_err());

    let div0 = DATA.replace(r#"{ "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }"#, r#"{ "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 0] }"#);
    assert_eq!(Data::parse(&div0).unwrap_err().code, "bad_data");
    assert!(specula_fabula::Rpg::parse("r.json", &div0).is_err());

    let cyclic = DATA.replace(r#"{ "var": "grit" }"#, r#"{ "var": "max_hp" }"#);
    assert_eq!(Data::parse(&cyclic).unwrap_err().code, "bad_data");
    let fab_cyc = specula_fabula::Rpg::parse("r.json", &cyclic).unwrap();
    assert!(fab_cyc.validate("r.json").iter().any(|p| p.code == "derived_cycle"));
}

struct Run {
    host: LogicHost,
    world: World,
    tick: u64,
}

impl Run {
    fn new(with_inventory: bool) -> Run {
        let mut r = Run { host: LogicHost::new(), world: World::default(), tick: 0 };
        r.host.load(ModuleCode::of::<Gradus>(), Default::default(), Some(13), &mut r.world, 0, HZ, &mut no_journal()).expect("loads");
        let mut g = SpawnSpec::new(Shape::Group);
        g.name = Some("ambulo".into());
        r.world.spawn(g, "tester").unwrap();
        let mut p = SpawnSpec::new(Shape::Sphere);
        p.name = Some("player".into());
        p.parent = Some(EntityKey::Path("/ambulo".into()));
        if with_inventory {
            p.props = Json::parse(r#"{"inventory": {"format": 1, "slots": [{"item": "lantern", "count": 1}], "max_weight_g": 20000}}"#).unwrap();
        }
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
fn host_progression_equipment_inventory_check_perk_unlock_and_forged_refusal() {
    let mut r = Run::new(true);
    let p = r.player();

    // Multi-level-up from 0 -> 260 XP (level 1 -> 3).
    let st = r.hook("gradus/xp", &format!(r#"{{"actor": {p}, "amount": 260}}"#)).unwrap();
    assert_eq!(st.get("level").and_then(Json::as_i64), Some(3));
    assert_eq!(st.get("unspent_points").and_then(Json::as_i64), Some(4));
    assert_eq!(st.get("unspent_perk_points").and_then(Json::as_i64), Some(2));
    r.ticks(1);
    assert_eq!(r.events("gradus_leveled").len(), 1);

    // Equip owned lantern succeeds; equipping unowned silver_key is refused when inventory is present.
    let eq = r.hook("gradus/equip", &format!(r#"{{"actor": {p}, "slot": "tool", "item": "lantern"}}"#)).unwrap();
    assert_eq!(eq.get("attrs").and_then(|a| a.get("focus")).and_then(Json::as_i64), Some(6));
    let err = r.hook("gradus/equip", &format!(r#"{{"actor": {p}, "slot": "trinket", "item": "silver_key"}}"#)).unwrap_err();
    assert!(format!("{err:?}").contains("missing_item"), "{err:?}");

    // Unlock perk iron_nerve -> emits facultas_learn("ward") and grants +2 grit.
    let pk = r.hook("gradus/perk", &format!(r#"{{"actor": {p}, "perk": "iron_nerve"}}"#)).unwrap();
    assert_eq!(pk.get("attrs").and_then(|a| a.get("grit")).and_then(Json::as_i64), Some(9));
    r.ticks(1);
    assert_eq!(r.events("facultas_learn").last().and_then(|e| e.get("ability")).and_then(Json::as_str), Some("ward"));

    // Forged inventarium_changed cannot strip equipped lantern.
    r.host.load(ModuleCode::of::<Forger>(), Default::default(), None, &mut r.world, r.tick, HZ, &mut no_journal()).unwrap();
    r.hook("forger/emit", &format!(r#"{{"name": "inventarium_changed", "data": {{"owner": {p}, "item": "lantern", "count": 0}}}}"#)).unwrap();
    r.ticks(2);
    assert!(r.events("gradus_refused").iter().any(|e| e.get("code").and_then(Json::as_str) == Some("forged")));
    let after = r.hook("gradus/state", &format!(r#"{{"actor": {p}}}"#)).unwrap();
    assert_eq!(after.get("equipped").and_then(|e| e.get("tool")).and_then(Json::as_str), Some("lantern"));
}
