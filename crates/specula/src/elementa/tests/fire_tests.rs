//! Fire through the engine at scale and against claims: every burn-out is destroyed however
//! many come at one step, the prediction does what the run does (destruction, the room it
//! makes, the things waiting for it) at every tick, a forest burns out to nothing, an agent
//! cannot make fire take another agent's claimed things by writing elements.json, and the
//! claim's holder undoes fire's work on what it holds and gets it back whole.

use crate::journal::{self, Writer};
use crate::world::{Shape, SpawnSpec};
use specula_core::math::Vec3;
use specula_core::Json;

fn t() -> Writer<'static> {
    Writer::new("t", Some("t"))
}

fn spawn(e: &mut crate::Engine, w: Writer, name: &str, parent: Option<&str>, at: Vec3, tags: &[&str], element: Option<Json>) -> u64 {
    let mut s = SpawnSpec::new(Shape::Cube);
    s.name = Some(name.into());
    s.parent = parent.map(|p| crate::world::EntityKey::Path(p.into()));
    s.position = at;
    s.scale = Vec3::new(0.8, 0.8, 0.8);
    s.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    if let Some(x) = element {
        s.props = Json::obj([(super::super::PROP, x)]);
    }
    let by = w.name.to_owned();
    e.world.commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| wd.spawn(s, &by).map(|x| x.id)).unwrap().0
}

fn group(e: &mut crate::Engine, w: Writer, name: &str) {
    let mut s = SpawnSpec::new(Shape::Group);
    s.name = Some(name.into());
    let by = w.name.to_owned();
    e.world.commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| wd.spawn(s, &by).map(|x| x.id)).unwrap();
}

fn elements(e: &mut crate::Engine, text: &str) {
    let file = crate::project::ProjectFile::new(crate::project::FileKind::Elements, text.into(), 1, "t".into());
    e.world.commit(&mut e.swarm, 0, t(), journal::Kind::File, crate::write_policy::Rule::Project, |wd| {
        wd.put_file(super::super::FILE, Some(file), false);
        Ok(())
    })
    .unwrap();
}

fn tick(e: &mut crate::Engine) -> Option<u64> {
    e.clock.step(1);
    e.advance_clock();
    e.elementa.hash()
}

fn engine() -> Option<crate::Engine> {
    let mut e = crate::workers::charge_tests::engine()?;
    e.clock.set_paused(true);
    Some(e)
}

/// Most of fire's deletions in one tick (journal entries of `elementa`'s at that tick).
fn most_deleted_a_tick(e: &crate::Engine) -> usize {
    let mut by_tick: std::collections::BTreeMap<u64, usize> = std::collections::BTreeMap::new();
    for x in e.swarm.journal().entries().filter(|x| &*x.by == super::super::AGENT && x.kind == journal::Kind::Delete) {
        *by_tick.entry(x.tick).or_default() += x.changes.len();
    }
    by_tick.values().copied().max().unwrap_or(0)
}

/// B1: 200 tufts burn out at one step (the crate's events name 64 of them): every one is
/// destroyed, 64 a tick, lowest id first; the prediction from the start says the same, with the
/// same state hash at every tick.
#[test]
fn every_burn_out_is_destroyed_however_many_come_at_one_step() {
    let Some(mut e) = engine() else { return };
    let lit = || Some(Json::obj([("material", Json::from("grass")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(1.0))]));
    let mut tufts: Vec<u64> = (0..200).map(|i| spawn(&mut e, t(), &format!("g{i}"), None, Vec3::new((i % 20) as f32 * 3.0, 0.2, (i / 20) as f32 * 3.0), &[], lit())).collect();
    tufts.sort_unstable();
    tick(&mut e);
    let (p, predicted) = hashes_of_prediction(&e, 120);
    let mut run = Vec::new();
    for _ in 0..120 {
        run.push(tick(&mut e).unwrap());
    }
    assert_eq!(p.burnt, 200, "{p:?}");
    let left = e.world.persistent_entities().filter(|x| x.name.starts_with('g')).count();
    assert_eq!(left, 0, "every burnt-out tuft is gone");
    assert!(e.elementa.sim().is_none_or(|s| s.nodes().is_empty()) && e.elementa.doomed().is_empty());
    assert_eq!(most_deleted_a_tick(&e), super::super::MAX_DESTROY_PER_TICK, "64 a tick, the rest at the next ticks");
    assert_eq!(e.elementa.destroyed_count, 200);
    // Lowest id first: the first tick's 64 are the 64 lowest ids.
    let first = e.swarm.journal().entries().find(|x| &*x.by == super::super::AGENT && x.kind == journal::Kind::Delete).unwrap();
    let mut ids: Vec<u64> = first.changes.iter().filter_map(|c| match c {
        crate::world::Change::Delete { before, .. } => Some(before.id),
        _ => None,
    }).collect();
    ids.sort_unstable();
    assert_eq!(ids, tufts[..64].to_vec(), "the lowest ids first");
    assert_eq!(predicted, run, "the prediction's state hash equals the run's at every tick");
}

/// The state hash after each tick of a prediction of `ticks` from now.
fn hashes_of_prediction(e: &crate::Engine, ticks: u32) -> (specula_elementa::Prediction, Vec<u64>) {
    let (copy, forecast) = e.elementa.forecast(&e.world, e.world_generation).unwrap();
    let mut acts = e.elementa.pending().to_vec();
    acts.truncate(super::super::MAX_PENDING_ACTS);
    let spec = crate::elementa_tools::CheckSpec { acts, ticks, wind: None, ambient: None, max_ops: specula_elementa::MAX_CHECK_OPS };
    let cell = std::cell::RefCell::new(forecast);
    let p = copy.check_hooked(&spec.scenario(), |sim| cell.borrow_mut().before(sim), |sim, _| cell.borrow_mut().after(sim), || false).unwrap();
    (p, cell.into_inner().hashes)
}

/// B1 at scale: a forest of 3,000 tufts lit at one corner burns out over many ticks, and at the
/// end nothing burnt out that fire should take is left; the prediction equals the run.
#[test]
fn a_forest_of_thousands_burns_out_to_nothing() {
    let build = || {
        let mut e = engine()?;
        elements(&mut e, r#"{"elements": 1, "tags": {"tuft": "grass"}, "limits": {"nodes": 4096, "burning": 4096}}"#);
        for i in 0..3000 {
            let lit = (i == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
            spawn(&mut e, t(), &format!("t{i}"), None, Vec3::new((i % 60) as f32 * 0.5, 0.2, (i / 60) as f32 * 0.5), &["tuft"], lit);
        }
        // Until the walk has read them all (a prediction is from a state no walk is reading).
        tick(&mut e);
        while e.elementa.walking(&e.world, e.world_generation).is_some() {
            tick(&mut e);
        }
        Some(e)
    };
    let Some(mut e) = build() else { return };
    const N: u32 = 2400;
    let (p, predicted) = hashes_of_prediction(&e, N);
    let run: Vec<u64> = (0..N).map(|_| tick(&mut e).unwrap()).collect();
    assert_eq!(predicted, run, "the prediction equals the run at every tick");
    assert!(p.burnt > 2900, "the forest burnt: {p:?}");
    let left: Vec<String> = e.world.persistent_entities().filter(|x| x.tags.contains("tuft")).filter(|x| e.elementa.sim().and_then(|s| s.node(x.id)).is_none_or(|n| n.phase == specula_elementa::Phase::Burnt)).map(|x| x.name.clone()).take(5).collect();
    assert!(left.is_empty(), "nothing burnt out is left: {left:?}");
    assert!(e.elementa.doomed().is_empty());
    assert!(most_deleted_a_tick(&e) <= super::super::MAX_DESTROY_PER_TICK);
}

/// M3: under a node limit, things wait; fire's destruction makes room and they come in at the
/// next tick. The prediction does the same, at several limits, with the same state hash at
/// every tick.
#[test]
fn a_prediction_admits_what_waits_as_the_run_does_at_every_tick() {
    for nodes in [3u32, 6, 9] {
        let build = || {
            let mut e = engine()?;
            elements(&mut e, &format!(r#"{{"elements": 1, "tags": {{"tuft": "grass"}}, "limits": {{"nodes": {nodes}, "burning": {nodes}}}}}"#));
            for i in 0..9 {
                let lit = (i == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
                spawn(&mut e, t(), &format!("t{i}"), None, Vec3::new(i as f32 * 0.5, 0.2, 0.0), &["tuft"], lit);
            }
            spawn(&mut e, t(), "far", None, Vec3::new(20.0, 0.2, 0.0), &["tuft"], None);
            tick(&mut e);
            tick(&mut e);
            Some(e)
        };
        let Some(mut e) = build() else { return };
        assert!(!e.elementa.waiting().is_empty() || nodes >= 10, "{nodes}: some wait");
        let (p, predicted) = hashes_of_prediction(&e, 1200);
        let run: Vec<u64> = (0..1200).map(|_| tick(&mut e).unwrap()).collect();
        assert_eq!(predicted.len(), run.len());
        if let Some(t) = predicted.iter().zip(&run).position(|(a, b)| a != b) {
            panic!("limit {nodes}: the prediction parts from the run at tick {}", t + 1);
        }
        assert_eq!(p.burnt, e.elementa.destroyed_count, "limit {nodes}: as many burnt as fire destroyed");
    }
}

/// M1: an agent cannot make fire take another agent's claimed things by mapping their tag in
/// elements.json (refused `claimed`, naming the claim and the count); the holder may, and then
/// it is told, by entry, and undoes fire's deletions without force: they come back whole.
#[test]
fn fire_and_another_agents_claim() {
    let Some(mut e) = engine() else { return };
    let bob = Writer::new("bob", Some("bob"));
    let mallory = Writer::new("mallory", Some("mallory"));
    group(&mut e, bob, "bobs");
    for i in 0..4 {
        spawn(&mut e, bob, &format!("tree{i}"), Some("/bobs"), Vec3::new(i as f32, 0.4, 0.0), &["tree"], None);
    }
    let now = std::time::Instant::now();
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/bobs").unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    e.swarm.claims.take(&e.world, "bob", "bob", spec, now).unwrap();
    let file = r#"{"elements": 1, "tags": {"tree": "wood"}, "materials": {"wood": {"burn_s": 3}}}"#;
    let err = e.elementa.check_file_claims(&e.world, &e.swarm.claims, mallory, now, file).unwrap_err();
    assert_eq!(err.code, "claimed", "{}", err.message);
    assert_eq!(err.detail("count").and_then(Json::as_u64), Some(4));
    assert_eq!(err.detail("owner").and_then(Json::as_str), Some("bob"));
    assert!(err.detail("claim").is_some());
    // The holder may write it, and a file that tracks nothing of bob's is not refused.
    assert!(e.elementa.check_file_claims(&e.world, &e.swarm.claims, bob, now, file).is_ok());
    assert!(e.elementa.check_file_claims(&e.world, &e.swarm.claims, mallory, now, r#"{"elements": 1, "tags": {"rock": "stone"}}"#).is_ok());
    // Bob's own file: mallory lights a brand beside his trees; they burn (the simulation never
    // reads a claim), fire deletes them, and bob is told of each with its entry.
    elements(&mut e, file);
    spawn(&mut e, mallory, "brand", None, Vec3::new(-1.0, 0.4, 0.0), &[], Some(Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(2.0))])));
    for _ in 0..900 {
        tick(&mut e);
    }
    let trees: Vec<u64> = (0..4).filter_map(|i| e.world.find_path(&format!("/bobs/tree{i}")).ok()).collect();
    assert!(trees.is_empty(), "the trees burnt out and fire deleted them");
    let notices = e.swarm.claim_notices(Some("bob"), 64);
    let notices = notices.as_array().unwrap();
    assert!(notices.len() >= 4, "{notices:?}");
    let entries: Vec<u64> = notices.iter().filter_map(|n| n.get("entry").and_then(Json::as_u64)).collect();
    assert!(notices.iter().all(|n| n.get("undo").is_some()), "each notice says the holder may undo it");
    // Each named entry is fire's, and bob may undo it without force; mallory may not.
    let mut seqs = entries.clone();
    seqs.sort_unstable();
    seqs.dedup();
    let req = journal::UndoRequest { ids: Some(seqs.clone()), count: 1, force: false };
    assert!(e.fire_undo_by_holder(&req, bob), "the holder undoes fire's entries on what it holds");
    assert!(!e.fire_undo_by_holder(&req, mallory), "nobody else does");
    let forced = journal::UndoRequest { force: true, ..req };
    let tick_now = e.clock.tick();
    e.world.undo(&mut e.swarm, tick_now, bob, &forced).map_err(|x| x.to_json().to_string()).expect("bob's undo");
    tick(&mut e);
    for i in 0..4 {
        let id = e.world.find_path(&format!("/bobs/tree{i}")).expect("back");
        let n = e.elementa.sim().unwrap().node(id).expect("tracked afresh");
        assert!(n.phase == specula_elementa::Phase::Intact && n.fuel == 3.0, "back whole, with its material's fuel: {n:?}");
    }
}

/// Fire deletes things other parts of the engine hang on: a dynamic physics body, a thing with
/// a point light, a model (its build from a worker may come after). Physics, the frame and the hashes go on
/// with no dangling handle and no panic, and a twin run reaches the same hashes.
#[test]
fn fire_deletes_what_physics_lights_and_models_hang_on_cleanly() {
    let build = || {
        let mut e = engine()?;
        let lit = || Some(Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(1.0))]));
        let by = "t".to_owned();
        let mut specs = Vec::new();
        let mut body = SpawnSpec::new(Shape::Cube);
        body.name = Some("crate_body".into());
        body.position = Vec3::new(0.0, 2.0, 0.0);
        body.body = Some(crate::world::Body::new(crate::world::BodyKind::Dynamic, 5.0));
        specs.push(body);
        let mut lamp = SpawnSpec::new(Shape::Cube);
        lamp.name = Some("lamp".into());
        lamp.position = Vec3::new(3.0, 0.4, 0.0);
        lamp.light = Some(crate::world::LightSpec { intensity: 1.0, range: 2.0, color: None, offset: Vec3::ZERO });
        specs.push(lamp);
        let mut model = SpawnSpec::model(crate::world::ModelSpec::new("recipes/warding_stone.json"));
        model.name = Some("statue".into());
        model.position = Vec3::new(6.0, 0.4, 0.0);
        specs.push(model);
        for mut s in specs {
            s.props = Json::obj([(super::super::PROP, lit().unwrap())]);
            e.world.commit(&mut e.swarm, 0, t(), journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| wd.spawn(s, &by).map(|x| x.id)).unwrap();
        }
        Some(e)
    };
    let Some(mut a) = build() else { return };
    tick(&mut a);
    let mut run = Vec::new();
    for _ in 0..400 {
        let h = tick(&mut a);
        run.push((a.state_hash(), h));
    }
    for name in ["crate_body", "lamp", "statue"] {
        assert!(a.world.find_path(&format!("/{name}")).is_err(), "{name} burnt out and is gone");
    }
    assert!(a.world.lit_entities().next().is_none(), "no light left behind");
    let Some(mut b) = build() else { return };
    tick(&mut b);
    let mut twin = Vec::new();
    for _ in 0..400 {
        let h = tick(&mut b);
        twin.push((b.state_hash(), h));
    }
    assert_eq!(twin.len(), run.len());
    assert_eq!(twin.last(), run.last(), "a twin run ends at the same hashes");
}

/// A module that answers fire: it deletes the second crate when it hears it ignited, and lights
/// the fireproof barrel again each time it hears a `burnt`. Every event is heard once, at the
/// next tick, in the order told; what the module asks is bounded (64 acts a tick), and the run
/// replays and twins.
#[derive(Default)]
struct Answerer;

impl specula_sdk::Module for Answerer {
    fn describe(&self) -> specula_sdk::ModuleInfo {
        specula_sdk::ModuleInfo { name: "answerer", version: "1", ..specula_sdk::ModuleInfo::default() }
    }

    fn tick(&self, cx: &mut specula_sdk::Cx) -> Result<(), specula_sdk::SdkError> {
        use specula_sdk::Value;
        let now = cx.tick();
        let mut heard = cx.state("heard")?.as_list().map(<[Value]>::to_vec).unwrap_or_default();
        for e in cx.take_events() {
            if e.name != "element" {
                continue;
            }
            let kind = e.data.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned();
            let id = e.data.get("id").and_then(Value::as_u64).unwrap_or(0);
            let at = e.data.get("tick").and_then(Value::as_u64).unwrap_or(u64::MAX);
            heard.push(Value::List(vec![Value::from(now), Value::from(at), Value::from(kind.as_str()), Value::from(id)]));
            if kind == "ignited" && cx.find("/c1")?.is_some_and(|c| c.0 == id) {
                cx.delete(specula_sdk::Id(id))?;
            }
            if kind == "burnt" {
                if let Some(barrel) = cx.find("/c5")? {
                    for _ in 0..80 {
                        // More than a tick takes: the rest are refused, never queued past 64.
                        let _ = cx.ignite_entity(barrel, 1.0);
                    }
                }
            }
        }
        heard.truncate(512);
        cx.set_state("heard", Value::List(heard))?;
        if now == 10 {
            cx.ignite(specula_sdk::Vec3::new(0.0, 0.4, 0.0), 0.6, 1.0)?;
        }
        Ok(())
    }
}

#[test]
fn a_module_that_deletes_on_ignited_and_ignites_on_burnt_is_bounded_and_replays() {
    let build = || {
        let mut e = crate::workers::charge_tests::engine()?;
        for i in 0..6 {
            let tags: &[&str] = if i == 5 { &[super::super::FIREPROOF_TAG] } else { &[] };
            spawn(&mut e, t(), &format!("c{i}"), None, Vec3::new(i as f32, 0.4, 0.0), tags, Some(Json::obj([("material", Json::from("wood")), ("fuel_s", Json::from(4.0))])));
        }
        let (world, swarm, logic) = (&mut e.world, &mut e.swarm, &mut e.logic);
        world
            .session(swarm, 0, crate::write_policy::Opener::Modules, |wd, swarm| {
                logic.load(specula_logic::ModuleCode::of::<Answerer>(), crate::logic::Origin::default(), None, wd, 0, 60, &mut crate::write_policy::module_tick_commit(swarm, 0))
            })
            .unwrap()
            .unwrap();
        e.clock.set_paused(true);
        Some(e)
    };
    let Some(mut a) = build() else { return };
    let mut run = Vec::new();
    for _ in 0..900 {
        let h = tick(&mut a);
        run.push((a.state_hash(), h));
        assert!(a.elementa.pending().len() <= super::super::MAX_PENDING_ACTS);
    }
    let heard = a.logic.state_of("answerer").and_then(|s| s.get("heard").cloned()).and_then(|v| v.as_list().map(<[specula_sdk::Value]>::to_vec)).unwrap_or_default();
    let rows: Vec<(u64, u64, String, u64)> = heard.iter().filter_map(|h| h.as_list().map(|l| (l[0].as_u64().unwrap(), l[1].as_u64().unwrap(), l[2].as_str().unwrap().to_owned(), l[3].as_u64().unwrap()))).collect();
    assert!(rows.iter().all(|(now, at, ..)| *now == at + 1), "heard at the next tick");
    // Each (tick, kind, id) once.
    let mut seen: Vec<(u64, &str, u64)> = rows.iter().filter(|r| r.2 != "more").map(|r| (r.1, r.2.as_str(), r.3)).collect();
    let n = seen.len();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), n, "every event heard once");
    assert!(rows.iter().any(|r| r.2 == "ignited") && rows.iter().any(|r| r.2 == "burnt"), "{rows:?}");
    assert!(a.world.find_path("/c1").is_err(), "the module deleted the crate it heard catch");
    assert!(a.world.find_path("/c5").is_ok(), "the barrel is fireproof: lit again and again, never destroyed");
    assert_eq!(a.swarm.journal().replay().expect("replayable").state_hash(), a.state_hash(), "the journal replays to the live world");
    let Some(mut b) = build() else { return };
    for (i, want) in run.iter().enumerate() {
        let h = tick(&mut b);
        assert_eq!(&(b.state_hash(), h), want, "twin, tick {i}");
    }
}

/// A spawn through the write policy, as an agent's would be.
fn put(e: &mut crate::Engine, rule: crate::write_policy::Rule, s: SpawnSpec) -> u64 {
    e.world.commit(&mut e.swarm, 0, t(), journal::Kind::Spawn, rule, |wd| wd.spawn(s, "t").map(|x| x.id)).unwrap().0
}

fn element(material: &str, heat: f32, fuel_s: f32) -> Json {
    Json::obj([(super::super::PROP, Json::obj([("material", Json::from(material)), ("heat", Json::from(heat)), ("fuel_s", Json::from(fuel_s))]))])
}

/// Elementa steps after physics in the tick: a falling body's node is where physics put the body
/// at this tick, never where it was at the last.
#[test]
fn the_step_sees_where_physics_put_things_this_tick() {
    let Some(mut e) = engine() else { return };
    let mut body = SpawnSpec::new(Shape::Cube);
    body.name = Some("falling".into());
    body.position = Vec3::new(0.0, 20.0, 0.0);
    body.body = Some(crate::world::Body::new(crate::world::BodyKind::Dynamic, 5.0));
    body.props = Json::obj([(super::super::PROP, Json::from("wood"))]);
    let id = put(&mut e, crate::write_policy::Rule::World, body);
    tick(&mut e);
    let mut fell = 0.0f32;
    for k in 0..30 {
        let before = e.world.get(id).unwrap().world_position();
        tick(&mut e);
        let now = e.world.get(id).unwrap().world_position();
        fell += before.y - now.y;
        let node = e.elementa.sim().unwrap().node(id).expect("tracked").center - super::super::offset();
        assert!((node - now).length() < 1e-3, "tick {k}: the node is at {node:?}, the body at {now:?} (it was at {before:?})");
    }
    assert!(fell > 0.5, "physics moved it: {fell} m");
}

/// Fire never deletes or chars reserved data: a burnable thing under /lex burns out and stays,
/// and the refusal is counted (and traced `elementa.destroy_refused`).
#[test]
fn fire_never_takes_reserved_data_and_says_so() {
    let Some(mut e) = engine() else { return };
    let mut root = SpawnSpec::new(Shape::Group);
    root.name = Some("lex".into());
    put(&mut e, crate::write_policy::Rule::Lex, root);
    let mut kept = SpawnSpec::new(Shape::Cube);
    kept.name = Some("rule_box".into());
    kept.parent = Some(crate::world::EntityKey::Path("/lex".into()));
    kept.props = element("grass", 1.0, 1.0);
    let id = put(&mut e, crate::write_policy::Rule::Lex, kept);
    for _ in 0..200 {
        tick(&mut e);
    }
    assert!(e.elementa.sim().unwrap().node(id).is_some_and(|n| n.phase == specula_elementa::Phase::Burnt), "it burnt out");
    assert!(e.world.get(id).is_some(), "fire never deletes reserved data");
    assert!(e.elementa.destroy_refused >= 1, "the refusal is counted");
    assert!(!e.swarm.journal().entries().any(|x| &*x.by == super::super::AGENT), "nothing of fire's is journaled");
}

/// Fire takes a thing the navmesh goes around, and the navmesh mends where it stood (its tiles
/// rebuild as for any deletion).
#[test]
fn fire_takes_a_navmesh_obstacle_and_the_navmesh_mends() {
    let Some(mut e) = engine() else { return };
    let mut floor = SpawnSpec::new(Shape::Cube);
    floor.name = Some("floor".into());
    floor.position = Vec3::new(0.0, -0.5, 0.0);
    floor.scale = Vec3::new(20.0, 1.0, 20.0);
    put(&mut e, crate::write_policy::Rule::World, floor);
    let mut nav = SpawnSpec::new(Shape::Group);
    nav.name = Some("nav".into());
    put(&mut e, crate::write_policy::Rule::Nav, nav);
    let settings = crate::nav::MeshSettings::new(
        specula_via::Config { bounds_min: Vec3::new(-10.0, -1.0, -10.0), bounds_max: Vec3::new(10.0, 4.0, 10.0), tile_cells: 32, ..Default::default() },
        crate::nav::Sources::default(),
        8,
    );
    let mut mesh = SpawnSpec::new(Shape::Group);
    mesh.name = Some("default".into());
    mesh.parent = Some(crate::world::EntityKey::Path("/nav".into()));
    mesh.props = Json::obj([(crate::nav::MESH_KEY, settings.to_json())]);
    put(&mut e, crate::write_policy::Rule::Nav, mesh);
    let mut block = SpawnSpec::new(Shape::Cube);
    block.name = Some("crate".into());
    block.position = Vec3::new(5.0, 0.5, 5.0);
    block.props = element("grass", 1.0, 3.0);
    put(&mut e, crate::write_policy::Rule::World, block);
    let at = Vec3::new(5.0, 0.0, 5.0);
    let hole = |e: &crate::Engine| e.nav.meshes.values().next().is_some_and(|s| s.mesh.poly_count() > 0 && s.mesh.nearest(at, Vec3::new(0.01, 0.5, 0.01)).is_none());
    let mut was_hole = false;
    for _ in 0..600 {
        tick(&mut e);
        was_hole |= hole(&e) && e.world.find_path("/crate").is_ok();
    }
    assert!(was_hole, "the crate was an obstacle");
    assert!(e.world.find_path("/crate").is_err(), "fire took it");
    assert!(e.nav.meshes.values().next().is_some_and(|s| s.mesh.nearest(at, Vec3::new(0.01, 0.5, 0.01)).is_some()), "the navmesh mended where it stood");
}

/// A save written, read and put in place at every tick of a short fire, through the engine's
/// own save path, each run on from its load: the world's hash and Elementa's are a run without
/// saves at every tick, through ignitions, burn-outs and fire's deletions.
#[test]
fn a_save_and_load_at_every_tick_of_a_fire_goes_on_alike() {
    static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let build = || {
        let mut e = engine()?;
        e.saves_dir = std::env::temp_dir().join(format!("specula-elementa-every-{}-{}", std::process::id(), SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        for i in 0..8 {
            let mut s = SpawnSpec::new(Shape::Cube);
            s.name = Some(format!("g{i}"));
            s.position = Vec3::new(i as f32 * 0.9, 0.2, 0.0);
            s.scale = Vec3::new(0.8, 0.4, 0.8);
            s.props = element("grass", if i == 0 { 1.0 } else { 0.0 }, 0.5);
            put(&mut e, crate::write_policy::Rule::World, s);
        }
        Some(e)
    };
    let Some(mut a) = build() else { return };
    const N: usize = 150;
    let run: Vec<(u64, Option<u64>)> = (0..N).map(|_| (tick(&mut a), a.state_hash())).map(|(h, s)| (s, h)).collect();
    assert!(a.elementa.destroyed_count >= 4, "a fire ran and fire took what burnt out: {}", a.elementa.destroyed_count);
    let Some(mut b) = build() else { return };
    for (t, want) in run.iter().enumerate() {
        b.save_and_load_now("every").map_err(|e| e.to_json().to_string()).expect("saves and loads");
        let h = tick(&mut b);
        assert_eq!(&(b.state_hash(), h), want, "loaded before tick {t}");
    }
    let _ = std::fs::remove_dir_all(&a.saves_dir);
    let _ = std::fs::remove_dir_all(&b.saves_dir);
}

/// What waits for fire between two ticks (more burnt out at one step than a tick takes) is part
/// of a save: loaded while more than 64 wait, the run goes on to the same hashes and destroys them all.
#[test]
fn the_burnt_out_waiting_for_fire_are_saved() {
    static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let build = || {
        let mut e = engine()?;
        e.saves_dir = std::env::temp_dir().join(format!("specula-elementa-doomed-{}-{}", std::process::id(), SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        for i in 0..200 {
            let mut s = SpawnSpec::new(Shape::Cube);
            s.name = Some(format!("g{i}"));
            s.position = Vec3::new((i % 20) as f32 * 3.0, 0.2, (i / 20) as f32 * 3.0);
            s.props = element("grass", 1.0, 1.0);
            put(&mut e, crate::write_policy::Rule::World, s);
        }
        Some(e)
    };
    let Some(mut a) = build() else { return };
    let mut run = Vec::new();
    let mut at = None;
    for t in 0..200 {
        let h = tick(&mut a);
        run.push((a.state_hash(), h));
        if at.is_none() && a.elementa.doomed().len() > 64 {
            at = Some(t);
        }
    }
    let at = at.expect("more burnt out at one step than a tick takes");
    let Some(mut b) = build() else { return };
    for want in &run[..=at] {
        let h = tick(&mut b);
        assert_eq!(&(b.state_hash(), h), want);
    }
    let waiting = b.elementa.doomed().clone();
    assert!(waiting.len() > 64, "{}", waiting.len());
    b.save_and_load_now("doomed").map_err(|e| e.to_json().to_string()).expect("saves and loads");
    assert_eq!(b.elementa.doomed(), &waiting, "the load holds what waits for fire");
    for (t, want) in run.iter().enumerate().skip(at + 1) {
        let h = tick(&mut b);
        assert_eq!(&(b.state_hash(), h), want, "after the load, tick {t}");
    }
    assert_eq!(b.world.persistent_entities().filter(|x| x.name.starts_with('g')).count(), 0, "fire took every one");
    let _ = std::fs::remove_dir_all(&a.saves_dir);
    let _ = std::fs::remove_dir_all(&b.saves_dir);
}

/// M3 (review 2 of stage 6): a tick in which fire deletes the holder's claimed thing and another
/// agent's thing journals them apart, one entry each; the holder undoes its own entry (without
/// force, as `fire_undo_by_holder` allows it), the other thing stays gone, and the simulation is
/// what its kept sums say, with the thing back and tracked afresh.
#[test]
fn fire_journals_a_ticks_deletions_by_whose_they_are() {
    let Some(mut e) = engine() else { return };
    let bob = Writer::new("bob", Some("bob"));
    let carl = Writer::new("carl", Some("carl"));
    group(&mut e, bob, "bobs");
    let lit = || Some(Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(2.0))]));
    let b0 = spawn(&mut e, bob, "b0", Some("/bobs"), Vec3::new(0.0, 0.4, 0.0), &[], lit());
    let c0 = spawn(&mut e, carl, "c0", None, Vec3::new(50.0, 0.4, 0.0), &[], lit());
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/bobs").unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    e.swarm.claims.take(&e.world, "bob", "bob", spec, std::time::Instant::now()).unwrap();
    for _ in 0..900 {
        tick(&mut e);
        if e.world.get(b0).is_none() && e.world.get(c0).is_none() {
            break;
        }
    }
    assert!(e.world.get(b0).is_none() && e.world.get(c0).is_none(), "both burnt out and went");
    let deleted = |x: &journal::Entry| -> Vec<u64> {
        x.changes.iter().filter_map(|c| match c {
            crate::world::Change::Delete { before, .. } => Some(before.id),
            _ => None,
        }).collect()
    };
    let fire: Vec<(u64, u64, Vec<u64>)> = e.swarm.journal().entries().filter(|x| &*x.by == super::super::AGENT && x.kind == journal::Kind::Delete).map(|x| (x.seq, x.tick, deleted(x))).collect();
    let bobs = fire.iter().find(|(_, _, ids)| ids.contains(&b0)).expect("bob's entry").clone();
    let carls = fire.iter().find(|(_, _, ids)| ids.contains(&c0)).expect("carl's entry").clone();
    assert_eq!(bobs.1, carls.1, "the same tick took both");
    assert_ne!(bobs.0, carls.0, "in two entries");
    assert_eq!(bobs.2, vec![b0], "bob's entry holds bob's thing alone");
    let req = journal::UndoRequest { ids: Some(vec![bobs.0]), count: 1, force: false };
    assert!(e.fire_undo_by_holder(&req, bob), "the holder may undo its entry, whatever else burned that tick");
    assert!(!e.fire_undo_by_holder(&journal::UndoRequest { ids: Some(vec![carls.0]), count: 1, force: false }, bob), "not carl's");
    let tick_now = e.clock.tick();
    e.world.undo(&mut e.swarm, tick_now, bob, &journal::UndoRequest { force: true, ..req }).map_err(|x| x.to_json().to_string()).expect("bob's undo");
    tick(&mut e);
    assert!(e.world.get(b0).is_some() && e.world.get(c0).is_none(), "bob's back, carl's still gone");
    let sim = e.elementa.sim().expect("runs");
    let n = sim.node(b0).expect("tracked afresh");
    assert_eq!(n.phase, specula_elementa::Phase::Intact, "back whole: {n:?}");
    assert!(sim.node(c0).is_none() && !e.elementa.doomed().contains(&c0));
    assert_eq!(e.elementa.hash(), Some(e.elementa.fire.hash_full(sim)), "the kept sums are the state after the undo");
}

/// Review 3, M1 (its probe `b2_prop.sh`, made permanent): ann sets the `element` prop on her own
/// `/t1`, below which lies bob's `/t1/nest` under bob's claim. Refused `claimed`, naming bob, his
/// claim and the nest; nothing burns, nothing of fire's is journaled. The holder's own write of
/// the same prop, and a lead's, are let through; a prop fire leaves standing is too.
#[test]
fn a_prop_may_not_turn_fire_on_another_agents_claimed_thing_below() {
    let Some(mut e) = engine() else { return };
    let ann = Writer::new("ann", Some("ann"));
    let bob = Writer::new("bob", Some("bob"));
    spawn(&mut e, ann, "t1", None, Vec3::new(0.0, 0.4, 0.0), &[], None);
    let nest = spawn(&mut e, bob, "nest", Some("/t1"), Vec3::new(0.0, 1.2, 0.0), &[], None);
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/t1/nest").unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    e.swarm.claims.take(&e.world, "bob", "bob", spec, std::time::Instant::now()).unwrap();
    let set = |e: &mut crate::Engine, w: Writer, element: Json| {
        let by = w.name.to_owned();
        let up = crate::world::UpdateSpec { props: Some(Json::obj([(super::super::PROP, element)])), ..crate::world::UpdateSpec::default() };
        e.world.commit(&mut e.swarm, 0, w, journal::Kind::Set, crate::write_policy::Rule::World, |wd| wd.update(&crate::world::EntityKey::Path("/t1".into()), up, &by).map(|_| ()))
    };
    let wood = || Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(2.0))]);
    let err = set(&mut e, ann, wood()).expect_err("ann's prop is refused");
    assert_eq!(err.code, "claimed", "{}", err.message);
    assert_eq!(err.detail("owner").and_then(Json::as_str), Some("bob"));
    assert_eq!(err.detail("entity_path").and_then(Json::as_str), Some("/t1/nest"));
    assert_eq!(err.detail("burnable").and_then(Json::as_str), Some("/t1"));
    assert!(err.detail("claim").is_some());
    for _ in 0..600 {
        tick(&mut e);
    }
    assert!(e.world.get(nest).is_some() && e.world.find_path("/t1").is_ok(), "nothing burnt");
    assert!(!e.swarm.journal().entries().any(|x| &*x.by == super::super::AGENT), "nothing of fire's is journaled");
    // A prop fire leaves standing (stone never burns) is not refused.
    set(&mut e, ann, Json::obj([("material", Json::from("stone"))])).expect("stone");
    // The holder's own write is.
    set(&mut e, bob, wood()).expect("the holder may make its own things burnable");
    set(&mut e, ann, Json::Bool(false)).expect("taking it away");
    // A lead's is (as for an elements.json write).
    e.swarm.grants.grant("lea", crate::authority::Authority::Lead).unwrap();
    let s = specula_protocol::SessionInfo { id: "lea001".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
    e.swarm.hello(&s, "lea".into(), crate::authority::ROLE_LEAD.into(), None, std::slice::from_ref(&s)).unwrap();
    set(&mut e, Writer::new("lea", Some("lea001")), wood()).expect("a lead may");
}

/// Review 3, M2 (its probe `b_undo.sh`, made permanent): fire takes ann's unclaimed `/t0` with
/// bob's claimed `/t0/nest` below it, and carl's claimed `/c0` in the same tick. Each deleted
/// entity is in the entry of its own holder: bob's entry holds his nest alone, carl's his `/c0`
/// alone, and `/t0` neither. Carl's notice promises the undo and his undo brings back exactly his
/// thing. Bob's nest went with a parent fire took in another entry: his notice does not promise
/// the undo (it would be refused, `parent_gone`), and once a lead has brought `/t0` back, bob's
/// own undo succeeds without being a lead and brings back exactly his nest.
#[test]
fn fire_journals_each_thing_by_its_own_holder_and_promises_only_undos_that_hold() {
    let Some(mut e) = engine() else { return };
    let (ann, bob, carl) = (Writer::new("ann", Some("ann")), Writer::new("bob", Some("bob")), Writer::new("carl", Some("carl")));
    let lit = || Some(Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(2.0))]));
    let t0 = spawn(&mut e, ann, "t0", None, Vec3::new(0.0, 0.4, 0.0), &[], lit());
    let nest = spawn(&mut e, bob, "nest", Some("/t0"), Vec3::new(0.0, 1.2, 0.0), &[], None);
    let c0 = spawn(&mut e, carl, "c0", None, Vec3::new(50.0, 0.4, 0.0), &[], lit());
    let now = std::time::Instant::now();
    for (who, path) in [("bob", "/t0/nest"), ("carl", "/c0")] {
        let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path(path).unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
        e.swarm.claims.take(&e.world, who, who, spec, now).unwrap();
    }
    for _ in 0..900 {
        tick(&mut e);
        if [t0, nest, c0].iter().all(|id| e.world.get(*id).is_none()) {
            break;
        }
    }
    assert!([t0, nest, c0].iter().all(|id| e.world.get(*id).is_none()), "all three went");
    let deleted = |x: &journal::Entry| -> Vec<u64> {
        let mut ids: Vec<u64> = x.changes.iter().filter_map(|c| match c {
            crate::world::Change::Delete { before, .. } => Some(before.id),
            _ => None,
        }).collect();
        ids.sort_unstable();
        ids
    };
    let fire: Vec<(u64, Vec<u64>)> = e.swarm.journal().entries().filter(|x| &*x.by == super::super::AGENT && x.kind == journal::Kind::Delete).map(|x| (x.seq, deleted(x))).collect();
    let entry_of = |id: u64| fire.iter().find(|(_, ids)| ids.contains(&id)).cloned().expect("in an entry");
    let (bobs, carls, anns) = (entry_of(nest), entry_of(c0), entry_of(t0));
    assert_eq!(bobs.1, vec![nest], "bob's entry holds his nest alone");
    assert_eq!(carls.1, vec![c0], "carl's entry holds his thing alone");
    assert!(!anns.1.contains(&nest) && !anns.1.contains(&c0), "the unclaimed /t0 is in an entry of its own: {anns:?}");
    // The notices promise only an undo that is accepted.
    let notice = |holder: &str, path: &str| -> Json {
        let all = e.swarm.claim_notices(Some(holder), 64);
        all.as_array().unwrap().iter().find(|n| n.get("path").and_then(Json::as_str) == Some(path)).cloned().expect("a notice")
    };
    let n = notice("carl", "/c0");
    assert_eq!((n.get("undoable").and_then(Json::as_bool), n.get("entry").and_then(Json::as_u64)), (Some(true), Some(carls.0)), "{n}");
    let n = notice("bob", "/t0/nest");
    assert_eq!((n.get("undoable").and_then(Json::as_bool), n.get("entry").and_then(Json::as_u64)), (Some(false), Some(bobs.0)), "{n}");
    assert!(n.get("undo").and_then(Json::as_str).is_some_and(|u| u.contains("/t0") && !u.contains("you may undo it without force")), "{n}");
    // Carl undoes his entry without being a lead (the dispatcher forces a holder's undo of fire's
    // entry on what it holds): exactly his thing comes back.
    let undo = |e: &mut crate::Engine, w: Writer, seq: u64| {
        let req = journal::UndoRequest { ids: Some(vec![seq]), count: 1, force: true };
        let tick_now = e.clock.tick();
        e.world.undo(&mut e.swarm, tick_now, w, &req)
    };
    let one = |seq| journal::UndoRequest { ids: Some(vec![seq]), count: 1, force: false };
    assert!(e.fire_undo_by_holder(&one(carls.0), carl) && !e.fire_undo_by_holder(&one(carls.0), bob));
    let u = undo(&mut e, carl, carls.0).map_err(|x| x.to_json().to_string()).expect("carl's undo");
    assert_eq!(u.changes, 1, "exactly his thing");
    assert!(e.world.get(c0).is_some() && e.world.get(t0).is_none() && e.world.get(nest).is_none());
    // Bob's entry is his alone, but its nest comes back only under /t0.
    assert!(e.fire_undo_by_holder(&one(bobs.0), bob), "bob's entry holds only what he holds");
    assert!(!e.fire_undo_by_holder(&one(anns.0), bob), "not the unclaimed entry");
    let err = undo(&mut e, bob, bobs.0).expect_err("refused while /t0 is gone");
    assert_eq!(err.code, "parent_gone", "{}", err.message);
    assert!(e.world.get(nest).is_none(), "nothing came back");
    e.swarm.grants.grant("lea", crate::authority::Authority::Lead).unwrap();
    let s = specula_protocol::SessionInfo { id: "lea001".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
    e.swarm.hello(&s, "lea".into(), crate::authority::ROLE_LEAD.into(), None, std::slice::from_ref(&s)).unwrap();
    undo(&mut e, Writer::new("lea", Some("lea001")), anns.0).map_err(|x| x.to_json().to_string()).expect("the lead brings /t0 back");
    let u = undo(&mut e, bob, bobs.0).map_err(|x| x.to_json().to_string()).expect("bob's undo");
    assert_eq!(u.changes, 1, "exactly his nest");
    assert_eq!(e.world.find_path("/t0/nest").ok(), Some(nest), "his nest is back where it was");
}
