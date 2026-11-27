//! Elementa through the engine: a module's acts and the events it hears at the next tick, the
//! journal's replay, a twin run, and a save and load mid-fire, on a headless engine (skipped
//! cleanly without Vulkan, as every engine test is).

use crate::journal::{self, Writer};
use crate::world::{Shape, SpawnSpec};
use specula_core::math::Vec3;
use specula_core::Json;
use specula_sdk::{Cx, Module, ModuleInfo, SdkError, Value, Vec3 as SVec3};

/// Watches the fire: lights the row at tick 10 and writes down every `element` event it hears
/// (the tick it heard it, the tick it happened, its kind, the thing, and what fire does next).
/// It deletes nothing: fire destroys what burns out itself (the owner, 2026-11-24).
#[derive(Default)]
struct Firewatch;

impl Module for Firewatch {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo { name: "firewatch", version: "1", ..ModuleInfo::default() }
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let now = cx.tick();
        let mut heard = cx.state("heard")?.as_list().map(<[Value]>::to_vec).unwrap_or_default();
        for e in cx.take_events() {
            if e.name != "element" {
                continue;
            }
            let kind = e.data.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned();
            let id = e.data.get("id").and_then(Value::as_u64).unwrap_or(0);
            let at = e.data.get("tick").and_then(Value::as_u64).unwrap_or(u64::MAX);
            let then = e.data.get("then").or_else(|| e.data.get("how")).and_then(Value::as_str).unwrap_or_default().to_owned();
            if heard.len() < 64 {
                heard.push(Value::List(vec![Value::from(now), Value::from(at), Value::from(kind.as_str()), Value::from(id), Value::from(then.as_str())]));
            }
        }
        cx.set_state("heard", Value::List(heard))?;
        if now == 10 {
            cx.ignite(SVec3::new(0.0, 0.4, 0.0), 0.6, 1.0)?;
            // Read as of this tick's start: tracked, and not burning yet.
            let first = cx.find("/c0")?.expect("the first crate");
            let seen = cx.element(first)?.expect("it is tracked");
            cx.set_state("seen", Value::map().with("phase", seen.phase.as_str()).with("material", seen.material.as_str()))?;
        }
        Ok(())
    }
}

/// Each engine's own saves folder.
static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn engine() -> Option<crate::Engine> {
    engine_with(true)
}

/// Six crates of wood 1 m apart, the last fireproof, and the module if `module`.
fn engine_with(module: bool) -> Option<crate::Engine> {
    let mut e = crate::workers::charge_tests::engine()?;
    // Saves go to a scratch folder of the test's own, never into the source tree.
    e.saves_dir = std::env::temp_dir().join(format!("specula-elementa-saves-{}-{}", std::process::id(), SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let w = Writer::new("t", Some("t"));
    for i in 0..6 {
        let mut s = SpawnSpec::new(Shape::Cube);
        s.name = Some(format!("c{i}"));
        s.position = Vec3::new(i as f32, 0.4, 0.0);
        s.scale = Vec3::new(0.8, 0.8, 0.8);
        s.props = Json::obj([(super::PROP, Json::obj([("material", Json::from("wood")), ("fuel_s", Json::from(4.0))]))]);
        // The last is the player's barrel: fireproof, it burns and is never destroyed.
        if i == 5 {
            s.tags = [super::FIREPROOF_TAG.to_owned()].into_iter().collect();
        }
        e.world.commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| wd.spawn(s, "t").map(|x| x.id)).unwrap();
    }
    if !module {
        e.clock.set_paused(true);
        return Some(e);
    }
    let (world, swarm, logic) = (&mut e.world, &mut e.swarm, &mut e.logic);
    world
        .session(swarm, 0, crate::write_policy::Opener::Modules, |wd, swarm| {
            logic.load(specula_logic::ModuleCode::of::<Firewatch>(), crate::logic::Origin::default(), None, wd, 0, 60, &mut crate::write_policy::module_tick_commit(swarm, 0))
        })
        .unwrap()
        .unwrap();
    e.clock.set_paused(true);
    Some(e)
}

/// One tick: the world's hash and Elementa's after it.
fn tick(e: &mut crate::Engine) -> (u64, Option<u64>) {
    e.clock.step(1);
    e.advance_clock();
    (e.state_hash(), e.elementa.hash())
}

#[test]
fn a_modules_fire_is_heard_at_the_next_tick_replays_twins_and_survives_a_load() {
    const N: usize = 900;
    let Some(mut a) = engine() else { return };
    let run_a: Vec<(u64, Option<u64>)> = (0..N).map(|_| tick(&mut a)).collect();
    // What the module saw and heard.
    let state = a.logic.state_of("firewatch").cloned().unwrap_or_default();
    let seen = state.get("seen").cloned().unwrap_or_default();
    assert_eq!((seen.get("phase").and_then(Value::as_str), seen.get("material").and_then(Value::as_str)), (Some("intact"), Some("wood")), "{seen:?}");
    let heard = state.get("heard").and_then(Value::as_list).map(<[Value]>::to_vec).unwrap_or_default();
    let kinds: Vec<String> = heard.iter().filter_map(|h| h.as_list().and_then(|l| l[2].as_str()).map(str::to_owned)).collect();
    assert!(kinds.iter().filter(|k| *k == "ignited").count() >= 3 && kinds.iter().any(|k| k == "burnt"), "{kinds:?}");
    for h in &heard {
        let l = h.as_list().unwrap();
        assert_eq!(l[0].as_u64().unwrap(), l[1].as_u64().unwrap() + 1, "heard at the next tick: {h:?}");
    }
    // Fire destroyed what burnt out, by itself, journaled under `elementa`; the rules were told
    // of each burning out with what came next, and of each destruction.
    let heard_of = |kind: &str| heard.iter().filter(|h| h.as_list().is_some_and(|l| l[2].as_str() == Some(kind))).count();
    let destroyed = heard_of("destroyed");
    assert!(destroyed >= 2, "{kinds:?}");
    let left: Vec<String> = a.world.persistent_entities().filter(|x| x.name.starts_with('c')).map(|x| x.name.clone()).collect();
    assert_eq!(left.len(), 6 - destroyed, "{left:?}");
    assert!(left.contains(&"c5".to_owned()) || !kinds.iter().any(|k| k == "burnt"), "the fireproof barrel stays: {left:?}");
    let by_fire: Vec<u64> = a.swarm.journal().entries().filter(|x| &*x.by == super::AGENT).map(|x| x.seq).collect();
    assert!(!by_fire.is_empty(), "fire's writes are in the journal under its name");
    // Elementa wrote nothing in the world: the journal replays to the live world hash.
    let replayed = a.swarm.journal().replay().expect("replayable");
    assert_eq!(replayed.state_hash(), a.state_hash(), "the journal's replay reaches the live world hash");
    // Undone (with force: the entry is fire's, and no claim is held), a destroyed crate comes
    // back whole: tracked afresh with its own fuel, and not taken again unless fire reaches it.
    let seq = by_fire[0];
    let gone: Vec<u64> = a.swarm.journal().entries().find(|x| x.seq == seq).unwrap().changes.iter().filter_map(|c| match c {
        crate::world::Change::Delete { before, .. } => Some(before.id),
        _ => None,
    }).collect();
    let req = crate::journal::UndoRequest { ids: Some(vec![seq]), count: 1, force: true };
    let tick_now = a.clock.tick();
    a.world.undo(&mut a.swarm, tick_now, Writer::new("t", Some("t")), &req).map_err(|e| e.to_json().to_string()).expect("undoes");
    assert!(gone.iter().all(|id| a.world.get(*id).is_some()), "back: {gone:?}");
    tick(&mut a);
    for id in &gone {
        let n = a.elementa.sim().unwrap().node(*id).expect("tracked again");
        assert!(n.phase == specula_elementa::Phase::Intact && n.fuel == 4.0, "back whole: {n:?}");
    }
    for _ in 0..600 {
        tick(&mut a);
    }
    assert!(gone.iter().all(|id| a.world.get(*id).is_some()), "not taken again: the fire was out");
    // A twin run, and a run saved and loaded mid-fire, give the same hashes at every tick.
    let Some(mut b) = engine() else { return };
    const SAVE_AT: usize = 300;
    for (t, want) in run_a.iter().enumerate().take(SAVE_AT) {
        assert_eq!(&tick(&mut b), want, "twin, tick {t}");
    }
    assert!(b.elementa.sim().unwrap().nodes().iter().any(|n| n.phase != specula_elementa::Phase::Intact), "mid-fire");
    let answer = b.save_and_load_now("elementa_mid_fire").map_err(|e| e.to_json().to_string()).expect("saves and loads");
    let subs = answer.get("subsystems").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
    assert!(subs.iter().any(|s| s.get("name").and_then(Json::as_str) == Some("elementa") && s.get("match").and_then(Json::as_bool) == Some(true)), "{answer}");
    for (t, want) in run_a.iter().enumerate().skip(SAVE_AT) {
        assert_eq!(&tick(&mut b), want, "after the load, tick {t}");
    }
    let _ = std::fs::remove_dir_all(&b.saves_dir);
    // world_hash says Elementa's own hash beside the world's.
    let report = a.hash_report(4, None);
    let text = match &report.content[0] {
        specula_protocol::Content::Text(t) => t.clone(),
        specula_protocol::Content::Image { .. } => String::new(),
    };
    assert!(Json::parse(&text).unwrap().get("elementa").is_some(), "{text}");
}

/// Charring, the other fate: the thing stays, coloured as ash and tagged, under `elementa`.
#[test]
fn a_charred_thing_stays_as_ash_under_fires_name() {
    let Some(mut e) = engine() else { return };
    let id = e.world.find_path("/c2").unwrap();
    let told = e.elementa_destroy(vec![super::Taken { id, fate: super::Fate::Charred, count: 1, whole: true }], 7);
    let x = e.world.get(id).unwrap();
    assert_eq!(x.color, super::CHAR_COLOR);
    assert!(x.tags.contains(super::CHARRED_TAG));
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].get("how").and_then(Value::as_str), Some("charred"));
    let last = e.swarm.journal().entries().last().unwrap();
    assert_eq!((&*last.by, last.kind), (super::AGENT, crate::journal::Kind::Set));
}

/// A prediction that meets fire destroying what burnt out (the copy loses the nodes a run's
/// destruction takes away, at the same place between two steps) ends where the run does.
#[test]
fn a_prediction_with_destruction_equals_the_run() {
    let Some(mut e) = engine_with(false) else { return };
    for _ in 0..5 {
        tick(&mut e);
    }
    let spec = crate::elementa_tools::CheckSpec {
        acts: vec![super::Asked::check(specula_elementa::ActKind::Ignite, specula_elementa::Target::Sphere { at: Vec3::new(2.0, 0.4, 0.0), radius: 0.6 }, 1.0).unwrap()],
        ticks: 1200,
        wind: None,
        ambient: None,
        max_ops: specula_elementa::MAX_CHECK_OPS,
    };
    let (p, hash) = predict(&e, &spec);
    assert!(p.burnt >= 2, "{p:?}");
    e.elementa.queue(spec.acts.clone());
    for _ in 0..1200 {
        tick(&mut e);
    }
    assert_eq!(e.elementa.hash(), Some(hash), "the prediction ends where the run does");
    // Without the destruction in the copy it would not: the run took nodes away.
    let plain = e.elementa.sim().unwrap().nodes().len();
    assert!(plain < 6, "fire destroyed some: {plain} left");
}

/// A prediction as `elementa_check` makes it (the forecast on this thread, the copy run with the
/// run's own code between its steps): the prediction and the state hash it ends at.
pub(super) fn predict(e: &crate::Engine, spec: &crate::elementa_tools::CheckSpec) -> (specula_elementa::Prediction, u64) {
    let (copy, forecast) = e.elementa.forecast(&e.world, e.world_generation).expect("something runs");
    let mut acts = e.elementa.pending().to_vec();
    acts.extend(spec.acts.iter().copied());
    let spec = crate::elementa_tools::CheckSpec { acts, ..spec.clone() };
    let cell = std::cell::RefCell::new(forecast);
    let p = copy.check_hooked(&spec.scenario(), |sim| cell.borrow_mut().before(sim), |sim, _| cell.borrow_mut().after(sim), || false).unwrap();
    (p, cell.into_inner().hash)
}

/// A walk of the world under way before anything is tracked (no elements.json; 4,201 untracked
/// things, then 30 tufts with an `element`, the first lit) is saved with its place: a save and
/// load through the engine's own path at every tick of the walk goes on to the uninterrupted
/// run's world and Elementa hashes at every tick after (review 2 of stage 6, M2).
#[test]
fn a_walk_saved_before_anything_is_tracked_goes_on_from_its_place() {
    const UNTRACKED: usize = 4_201;
    const T: u64 = 45;
    let make = || -> Option<crate::Engine> {
        let mut e = crate::workers::charge_tests::engine()?;
        e.saves_dir = std::env::temp_dir().join(format!("specula-elementa-saves-{}-{}", std::process::id(), SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let w = Writer::new("t", Some("t"));
        e.world
            .commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| {
                for i in 0..UNTRACKED + 30 {
                    let mut s = SpawnSpec::new(Shape::Cube);
                    s.name = Some(format!("x{i}"));
                    s.position = Vec3::new((i % 70) as f32 * 0.5, 0.2, (i / 70) as f32 * 0.5);
                    s.scale = Vec3::new(0.4, 0.4, 0.4);
                    if i >= UNTRACKED {
                        let heat = if i == UNTRACKED { 1.0 } else { 0.0 };
                        s.props = Json::obj([(super::PROP, Json::obj([("material", Json::from("wood")), ("heat", Json::from(heat))]))]);
                    }
                    wd.spawn(s, "t")?;
                }
                Ok(())
            })
            .unwrap();
        e.clock.set_paused(true);
        Some(e)
    };
    let Some(mut a) = make() else { return };
    let run: Vec<(u64, Option<u64>)> = (0..T).map(|_| tick(&mut a)).collect();
    assert!(run[0].1.is_none(), "nothing is tracked after the first slice");
    assert!(run.iter().any(|(_, h)| h.is_some()), "the tufts are tracked once the walk reaches them");
    for at in 0..6u64 {
        let Some(mut b) = make() else { return };
        for t in 0..at {
            assert_eq!(tick(&mut b), run[t as usize], "before the save at {at}, tick {t}");
        }
        b.save_and_load_now("elementa_walk").map_err(|e| e.to_json().to_string()).expect("saves and loads");
        for t in at..T {
            assert_eq!(tick(&mut b), run[t as usize], "saved and loaded after tick {at}, at tick {t}");
        }
        let _ = std::fs::remove_dir_all(&b.saves_dir);
    }
}

/// Fire's cap counts entities (review 2 of stage 6, M5): a lit wood thing with 2,000 untracked
/// things below it, and a small one beside it, are taken over several ticks, never more than
/// `MAX_TAKEN_PER_TICK` entities a tick, what has nothing below it first; a save and load at
/// every tick of it goes on to the uninterrupted run's world and Elementa hashes; a prediction
/// says how many ticks it took and ends at the run's hash.
#[test]
fn fire_takes_a_large_thing_over_several_ticks_counting_what_is_below_it() {
    const BELOW: usize = 2_000;
    const T: u64 = 240;
    let make = || -> Option<crate::Engine> {
        let mut e = crate::workers::charge_tests::engine()?;
        e.saves_dir = std::env::temp_dir().join(format!("specula-elementa-saves-{}-{}", std::process::id(), SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let w = Writer::new("t", Some("t"));
        let wood = |heat: f64| Json::obj([(super::PROP, Json::obj([("material", Json::from("wood")), ("heat", Json::from(heat)), ("fuel_s", Json::from(1.0))]))]);
        e.world
            .commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| {
                for (name, x) in [("big", 0.0f32), ("small", 30.0)] {
                    let mut s = SpawnSpec::new(Shape::Cube);
                    s.name = Some(name.into());
                    s.position = Vec3::new(x, 0.5, 0.0);
                    s.props = wood(1.0);
                    wd.spawn(s, "t")?;
                }
                for i in 0..BELOW {
                    let mut s = SpawnSpec::new(Shape::Cube);
                    s.name = Some(format!("p{i}"));
                    s.parent = Some(crate::world::EntityKey::Path("/big".into()));
                    s.position = Vec3::new((i % 50) as f32 * 0.02, 1.0 + (i / 50) as f32 * 0.02, 0.0);
                    s.scale = Vec3::new(0.01, 0.01, 0.01);
                    wd.spawn(s, "t")?;
                }
                Ok(())
            })
            .unwrap();
        e.clock.set_paused(true);
        Some(e)
    };
    let Some(mut a) = make() else { return };
    // The first ticks track them (the walk reads them, a slice a tick).
    let mut warm = vec![tick(&mut a)];
    while a.elementa.walking(&a.world, a.world_generation).is_some() {
        warm.push(tick(&mut a));
    }
    let big = a.world.resolve(&crate::world::EntityKey::Path("/big".into())).expect("the big thing");
    let spec = crate::elementa_tools::CheckSpec { acts: Vec::new(), ticks: T as u32, wind: None, ambient: None, max_ops: specula_elementa::MAX_CHECK_OPS };
    let (cp, cf) = a.elementa.forecast(&a.world, a.world_generation).expect("something runs");
    let cell = std::cell::RefCell::new(cf);
    let p = cp.check_hooked(&spec.scenario(), |sim| cell.borrow_mut().before(sim), |sim, _| cell.borrow_mut().after(sim), || false).unwrap();
    let forecast = cell.into_inner();
    assert!(p.burnt >= 2, "{p:?}");
    let run: Vec<(u64, Option<u64>)> = warm.iter().copied().chain((0..T).map(|_| tick(&mut a))).collect();
    assert!(a.world.get(big).is_none() && a.world.resolve(&crate::world::EntityKey::Path("/small".into())).is_err(), "both went");
    assert_eq!(a.world.persistent_entities().filter(|x| x.name.starts_with('p')).count(), 0, "everything below went");
    // Never more than a tick's entities, and the big thing over ceil(2001 / 512) ticks.
    let mut by_tick: std::collections::BTreeMap<u64, usize> = std::collections::BTreeMap::new();
    for x in a.swarm.journal().entries().filter(|x| &*x.by == super::AGENT) {
        *by_tick.entry(x.tick).or_insert(0) += x.changes.iter().filter(|c| matches!(c, crate::world::Change::Delete { .. })).count();
    }
    assert!(by_tick.values().all(|n| *n <= super::MAX_TAKEN_PER_TICK), "{by_tick:?}");
    assert!(by_tick.len() >= (BELOW + 1).div_ceil(super::MAX_TAKEN_PER_TICK), "{by_tick:?}");
    // The prediction said so, and ends where the run does (nothing tracked is below the big one).
    let took = forecast.parts.get(&big).copied();
    assert!(matches!(took, Some((first, Some(last))) if last - first + 1 == (BELOW as u32 + 1).div_ceil(super::MAX_TAKEN_PER_TICK as u32)), "{took:?}");
    assert!(forecast.inexact.is_none(), "{:?}", forecast.inexact);
    assert_eq!(Some(forecast.hash), run.last().unwrap().1, "the prediction ends at the run's hash");
    // A save and load at every tick from the first deletion to the last.
    let first = *by_tick.keys().next().unwrap();
    let last = *by_tick.keys().last().unwrap();
    let Some(mut b) = make() else { return };
    for (t, want) in run.iter().enumerate() {
        if (first.saturating_sub(1)..=last).contains(&b.clock.tick()) {
            b.save_and_load_now("elementa_parts").map_err(|e| e.to_json().to_string()).expect("saves and loads");
        }
        assert_eq!(&tick(&mut b), want, "tick {t}, with a load at every tick of the deletion");
    }
    let _ = std::fs::remove_dir_all(&b.saves_dir);
}
