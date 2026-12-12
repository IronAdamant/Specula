//! Unit tests for `fabula` story parsing, cross-prop condition evaluation, line stepping,
//! caption/music state publication, and forged-notice refusal.

use super::*;
use specula::logic::tools::no_journal;
use specula::logic::LogicHost;
use specula::world::{EntityKey, Shape, SpawnSpec, World, WorldError};
use specula_core::Json;
use specula_logic::ModuleCode;

const HZ: u32 = 30;

#[test]
fn shipped_story_parses_and_rejects_bad_schema() {
    let d = Data::parse(DATA).unwrap();
    assert_eq!(d.id, "ashen_watch");
    assert_eq!(d.start, "arrival");
    assert_eq!(d.beats.values().filter(|b| b.ending).count(), 3);

    let bad_fmt = DATA.replace("specula.story.v1", "specula.story.v0");
    assert_eq!(Data::parse(&bad_fmt).unwrap_err().code, "bad_data");

    let hidden = DATA.replace("The mist is rising", "The mist\u{202E}is rising");
    assert_eq!(Data::parse(&hidden).unwrap_err().code, "bad_data");

    let unknown = DATA.replace(r#""start": "arrival","#, r#""start": "arrival", "mystery": 1,"#);
    assert_eq!(Data::parse(&unknown).unwrap_err().code, "bad_data");
}

#[test]
fn facts_evaluate_across_story_reputation_rpg_quests_inventory_and_colloquium() {
    let data = Data::parse(DATA).unwrap();
    let mut st = StoryState::fresh(&data);
    st.flags.insert("sworn_watch".into());
    st.visited.insert("arrival".into());
    st.vars.insert("resolve_tokens".into(), 4);

    let actor = specula_sdk::Entity {
        id: Id(1),
        data: Value::parse_json(
            r#"{"props": {
                "reputation": {"format": 1, "scores": {"watch": 60}, "tiers": {"watch": "trusted"}},
                "rpg": {"format": 1, "level": 3, "attrs": {"grit": 9}, "derived": {"max_hp": 155}, "perks": ["iron_nerve"]},
                "quests": {"watch_fires": {"state": "active"}},
                "inventory": {"slots": [{"item": "lantern", "count": 1}]},
                "colloquium": {"flags": {"helped_sexton": true}}
            }}"#,
        )
        .unwrap(),
    };
    let f = Facts { actor: &actor, story: &st };
    assert!(f.holds(&Cond::Flag("sworn_watch".into())));
    assert!(f.holds(&Cond::Flag("helped_sexton".into())));
    assert!(f.holds(&Cond::BeatVisited("arrival".into())));
    assert!(f.holds(&Cond::Var { name: "resolve_tokens".into(), op: CmpOp::Gte, value: 4 }));
    assert!(f.holds(&Cond::Rep { target: "watch".into(), op: CmpOp::Gte, value: 50 }));
    assert!(f.holds(&Cond::RepTier { target: "watch".into(), tier: "trusted".into() }));
    assert!(f.holds(&Cond::Level { op: CmpOp::Eq, value: 3 }));
    assert!(f.holds(&Cond::Stat { stat: "grit".into(), op: CmpOp::Gte, value: 9 }));
    assert!(f.holds(&Cond::Stat { stat: "max_hp".into(), op: CmpOp::Gt, value: 150 }));
    assert!(f.holds(&Cond::Perk("iron_nerve".into())));
    assert!(f.holds(&Cond::Quest { quest: "watch_fires".into(), status: QuestStatus::Active }));
    assert!(f.holds(&Cond::HasItem { item: "lantern".into(), count: 1 }));
    assert!(!f.holds(&Cond::HasItem { item: "lantern".into(), count: 2 }));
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
fn host_steps_lines_publishes_caption_and_mood_and_rejects_forged_quest_started() {
    let mut host = LogicHost::new();
    let mut world = World::default();
    let mut tick = 0u64;
    host.load(ModuleCode::of::<Fabula>(), Default::default(), Some(3), &mut world, 0, HZ, &mut no_journal()).unwrap();
    let mut g = SpawnSpec::new(Shape::Group);
    g.name = Some("ambulo".into());
    world.spawn(g, "tester").unwrap();
    let mut p = SpawnSpec::new(Shape::Sphere);
    p.name = Some("player".into());
    p.parent = Some(EntityKey::Path("/ambulo".into()));
    let pid = world.spawn(p, "tester").unwrap().id;

    let hook = |h: &mut LogicHost, w: &mut World, t: u64, name: &str, args: &str| -> Result<Json, WorldError> {
        h.call_hook(name, &Json::parse(args).unwrap(), "test", "tester", w, t, HZ, &mut no_journal())
    };

    let st = hook(&mut host, &mut world, tick, "fabula/start", &format!(r#"{{"actor": {pid}}}"#)).unwrap();
    assert_eq!(st.get("beat").and_then(Json::as_str), Some("arrival"));
    assert_eq!(st.get("music_mood").and_then(Json::as_str), Some("explore"));
    assert_eq!(st.get("caption").and_then(|c| c.get("key")).and_then(Json::as_str), Some("story.ashen_watch.arrival.01"));
    assert_eq!(st.get("caption").and_then(|c| c.get("manner")).and_then(Json::as_str), Some("urgent"));

    // Advance steps to second line of arrival beat.
    let st2 = hook(&mut host, &mut world, tick, "fabula/advance", &format!(r#"{{"actor": {pid}}}"#)).unwrap();
    assert_eq!(st2.get("caption").and_then(|c| c.get("key")).and_then(Json::as_str), Some("story.ashen_watch.arrival.02"));
    assert_eq!(st2.get("caption").and_then(|c| c.get("seq")).and_then(Json::as_i64), Some(2));
    // Advancing past the last line on a choice beat refuses with choice_required.
    let err = hook(&mut host, &mut world, tick, "fabula/advance", &format!(r#"{{"actor": {pid}}}"#)).unwrap_err();
    assert!(format!("{err:?}").contains("choice_required"), "{err:?}");

    // Forged quaestio_started from another module must NOT jump beats and emits fabula_refused(forged).
    host.load(ModuleCode::of::<Forger>(), Default::default(), None, &mut world, tick, HZ, &mut no_journal()).unwrap();
    hook(&mut host, &mut world, tick, "forger/emit", &format!(r#"{{"name": "quaestio_started", "data": {{"actor": {pid}, "quest": "watch_fires"}}}}"#)).unwrap();
    for _ in 0..2 {
        host.tick(&mut world, tick, HZ, &mut no_journal());
        tick += 1;
    }
    let after = hook(&mut host, &mut world, tick, "fabula/state", &format!(r#"{{"actor": {pid}}}"#)).unwrap();
    assert_eq!(after.get("beat").and_then(Json::as_str), Some("arrival"), "forged quest_started must not move beat");
    let status = host.status(None, true).unwrap();
    let refused = status
        .get("events")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .any(|e| e.get("name").and_then(Json::as_str) == Some("fabula_refused") && e.get("data").and_then(|d| d.get("code")).and_then(Json::as_str) == Some("forged"));
    assert!(refused, "forged quaestio_started must emit fabula_refused");
}
