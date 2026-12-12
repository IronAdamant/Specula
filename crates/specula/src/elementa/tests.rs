//! Elementa in the engine: the host's change feed, ticks, saves, events and predictions, on a
//! world with no engine around it (the engine's own wiring: `engine_tests`).

use super::*;
use crate::project::{FileKind, ProjectFile};
use crate::world::{EntityKey, SpawnSpec, UpdateSpec};

mod engine_tests;
mod fire_tests;

const HZ: u32 = 60;

/// A cube named `name` at `at`, `size` on a side, with `tags` and an `element` prop if given.
pub(super) fn cube(w: &mut World, name: &str, at: Vec3, size: f32, tags: &[&str], element: Option<Json>) -> u64 {
    let mut s = SpawnSpec::new(Shape::Cube);
    s.name = Some(name.into());
    s.position = at;
    s.scale = Vec3::new(size, size, size);
    s.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    if let Some(e) = element {
        s.props = Json::obj([(PROP, e)]);
    }
    w.spawn(s, "t").unwrap().id
}

fn elements_file(w: &mut World, text: &str) {
    w.put_file_raw(FILE, Some(ProjectFile::new(FileKind::Elements, text.into(), 1, "t".into())), false);
}

/// A row of wood crates 1 m apart (gaps of 0.2 m), the first lit.
fn crates(w: &mut World, n: usize) -> Vec<u64> {
    elements_file(w, r#"{"elements": 1, "tags": {"crate": "wood"}}"#);
    (0..n)
        .map(|i| {
            let lit = (i == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
            cube(w, &format!("c{i}"), Vec3::new(i as f32, 0.4, 0.0), 0.8, &["crate"], lit)
        })
        .collect()
}

type Told = Vec<(&'static str, Value)>;

/// One tick as the engine runs it, without the engine: the host's tick, its events as the rules
/// hear them, and the tick's hash recorded (no destruction: that is the engine's, `engine_tests`).
fn step(h: &mut Host, w: &World, t: u64) -> Told {
    h.tick(w, 0, HZ, t);
    let told = h.told_events(w, t, Vec::new());
    h.record_hash(t);
    told
}

fn ticks(h: &mut Host, w: &World, from: u64, n: u64) -> Vec<(u64, Option<u64>, Told)> {
    (from..from + n)
        .map(|t| {
            let told = step(h, w, t);
            (t, h.hash(), told)
        })
        .collect()
}

#[test]
fn a_tag_or_the_prop_tracks_a_thing_and_a_wrong_prop_is_said_by_id() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tree": "wood"}}"#);
    let tree = cube(&mut w, "tree", Vec3::new(0.0, 1.0, 0.0), 1.0, &["tree"], None);
    let grass = cube(&mut w, "grass", Vec3::new(3.0, 0.2, 0.0), 0.4, &[], Some(Json::from("grass")));
    let _out = cube(&mut w, "kept_out", Vec3::new(6.0, 1.0, 0.0), 1.0, &["tree"], Some(Json::Bool(false)));
    let wrong = cube(&mut w, "wrong", Vec3::new(9.0, 1.0, 0.0), 1.0, &[], Some(Json::from("unobtanium")));
    let bad_key = cube(&mut w, "bad_key", Vec3::new(12.0, 1.0, 0.0), 1.0, &[], Some(Json::obj([("material", Json::from("wood")), ("colour", Json::from(1))])));
    let sized = cube(&mut w, "sized", Vec3::new(15.0, 1.0, 0.0), 1.0, &[], Some(Json::obj([("material", Json::from("wood")), ("size", Json::arr([Json::from(2.0), Json::from(4.0), Json::from(2.0)]))])));
    let _plain = cube(&mut w, "plain", Vec3::new(18.0, 1.0, 0.0), 1.0, &[], None);
    let mut h = Host::default();
    step(&mut h, &w, 0);
    let sim = h.sim().expect("it runs");
    let ids: Vec<u64> = sim.nodes().iter().map(|n| n.id).collect();
    assert_eq!(ids, vec![tree, grass, sized]);
    assert_eq!(h.problems().keys().copied().collect::<Vec<_>>(), vec![wrong, bad_key]);
    assert_eq!(h.problems()[&wrong].get("error").and_then(Json::as_str), Some("unknown_material"));
    assert_eq!(h.problems()[&bad_key].get("error").and_then(Json::as_str), Some("unknown_key"));
    // The box: the entity's world bounds, offset; `size` its own, on the entity's position.
    let t = sim.node(tree).unwrap();
    assert_eq!((t.center - offset(), t.half), (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.5, 0.5, 0.5)));
    assert_eq!(sim.node(sized).unwrap().half, Vec3::new(1.0, 2.0, 1.0));
    // Taking the tag away untracks it; putting the prop right tracks it.
    w.update(&EntityKey::Id(tree), UpdateSpec { remove_tags: vec!["tree".into()], ..UpdateSpec::default() }, "t").unwrap();
    w.update(&EntityKey::Id(wrong), UpdateSpec { props: Some(Json::obj([(PROP, Json::from("stone"))])), ..UpdateSpec::default() }, "t").unwrap();
    step(&mut h, &w, 1);
    let sim = h.sim().unwrap();
    assert!(sim.node(tree).is_none() && sim.node(wrong).is_some());
    assert!(!h.problems().contains_key(&wrong));
    // A thing larger than the crate takes is said, never tracked in part.
    let huge = cube(&mut w, "huge", Vec3::new(0.0, 0.0, 50.0), 100.0, &[], Some(Json::from("wood")));
    step(&mut h, &w, 2);
    assert_eq!(h.problems()[&huge].get("error").and_then(Json::as_str), Some("too_large"));
    assert!(h.sim().unwrap().node(huge).is_none());
}

#[test]
fn nothing_runs_in_a_world_with_nothing_to_burn() {
    let mut w = World::default();
    cube(&mut w, "a", Vec3::ZERO, 1.0, &[], None);
    let mut h = Host::default();
    for t in 0..10 {
        assert!(step(&mut h, &w, t).is_empty());
    }
    assert!(h.hash().is_none() && !h.is_active(), "an ordinary world's hashes and saves are as before");
    assert!(h.save_section(&w, 0).is_none());
}

/// A fire along a row of crates: each catches in turn, and the rules are told at the step's
/// tick, by id, with the place it is at in the world (the offset taken back).
#[test]
fn a_row_of_crates_burns_in_turn_and_the_rules_are_told() {
    let mut w = World::default();
    let ids = crates(&mut w, 5);
    let mut h = Host::default();
    let mut ignited: Vec<(u64, u64)> = Vec::new();
    for (t, _, told) in ticks(&mut h, &w, 0, 60 * 60) {
        for (name, v) in told {
            assert_eq!(name, "element");
            if v.get("kind").and_then(Value::as_str) == Some("ignited") {
                let id = v.get("id").and_then(Value::as_u64).unwrap();
                let at = v.get("at").and_then(Value::as_vec3).unwrap();
                let want = w.get(id).unwrap().world_position();
                assert!((at - want).length() < 1e-4, "{at:?} {want:?}");
                assert_eq!(v.get("tick").and_then(Value::as_u64), Some(t));
                ignited.push((t, id));
            }
        }
    }
    let order: Vec<u64> = ignited.iter().map(|(_, id)| *id).collect();
    assert_eq!(order, ids, "each catches in turn: {ignited:?}");
    assert!(ignited.windows(2).all(|p| p[0].0 < p[1].0));
}

/// The same world and the same changes at the same ticks: the same hash at every tick.
#[test]
fn a_fire_hashes_the_same_at_every_tick_run_twice() {
    let run = || {
        let mut w = World::default();
        let ids = crates(&mut w, 6);
        let mut h = Host::default();
        let mut hashes = Vec::new();
        for t in 0..1200 {
            if t == 300 {
                w.update(&EntityKey::Id(ids[4]), UpdateSpec { position: Some(Vec3::new(4.2, 0.4, 0.3)), ..UpdateSpec::default() }, "t").unwrap();
            }
            step(&mut h, &w, t);
            hashes.push(h.hash());
        }
        hashes
    };
    let (a, b) = (run(), run());
    assert!(a.iter().all(Option::is_some));
    assert_eq!(a, b);
}

/// The fixed order of the change feed: two agents' moves and tags in one tick, made in either
/// order, reach the same state, with queries cut part-way by a tight work limit (where the
/// crate's result depends on the order of the calls).
#[test]
fn changes_made_in_any_order_within_a_tick_reach_the_same_state() {
    let setup = || {
        let mut w = World::default();
        elements_file(&mut w, r#"{"elements": 1, "tags": {"tuft": "grass"}, "limits": {"work": 1024, "burning": 4096}}"#);
        let mut ids = Vec::new();
        for i in 0..400u32 {
            let lit = (i % 37 == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
            ids.push(cube(&mut w, &format!("t{i}"), Vec3::new((i % 20) as f32 * 0.5, 0.2, (i / 20) as f32 * 0.5), 0.4, &["tuft"], lit));
        }
        (w, ids)
    };
    let (mut a, ids) = setup();
    let (mut b, ids_b) = setup();
    assert_eq!(ids, ids_b);
    let (mut ha, mut hb) = (Host::default(), Host::default());
    let mut cut = 0;
    for t in 0..240u64 {
        if t % 7 == 3 {
            let movers: Vec<(u64, Vec3)> = (0..12)
                .map(|k| {
                    let id = ids[((t as usize) * 13 + k * 31) % ids.len()];
                    let p = a.get(id).unwrap().position;
                    (id, p + Vec3::new(0.05 * (k as f32 - 6.0), 0.0, 0.1))
                })
                .collect();
            let tagger = ids[(t as usize * 7) % ids.len()];
            for (id, p) in &movers {
                a.update(&EntityKey::Id(*id), UpdateSpec { position: Some(*p), ..UpdateSpec::default() }, "alice").unwrap();
            }
            a.update(&EntityKey::Id(tagger), UpdateSpec { add_tags: vec!["marked".into()], ..UpdateSpec::default() }, "bob").unwrap();
            // The other world: bob first, then alice's moves in the opposite order.
            b.update(&EntityKey::Id(tagger), UpdateSpec { add_tags: vec!["marked".into()], ..UpdateSpec::default() }, "bob").unwrap();
            for (id, p) in movers.iter().rev() {
                b.update(&EntityKey::Id(*id), UpdateSpec { position: Some(*p), ..UpdateSpec::default() }, "alice").unwrap();
            }
        }
        step(&mut ha, &a, t);
        step(&mut hb, &b, t);
        cut += ha.sim().unwrap().last_report().truncated;
        assert_eq!(ha.hash(), hb.hash(), "tick {t}");
    }
    assert!(cut > 0, "the work limit cut queries part-way");
}

/// A save taken at any tick of a short fire, loaded into a new host with the world as it was,
/// goes on to the same hash at every later tick.
#[test]
fn a_fire_saved_and_loaded_at_every_tick_goes_on_bit_for_bit() {
    let script = |w: &mut World, ids: &[u64], t: u64| {
        if t == 40 {
            w.update(&EntityKey::Id(ids[3]), UpdateSpec { position: Some(Vec3::new(3.1, 0.4, 0.0)), ..UpdateSpec::default() }, "t").unwrap();
        }
        if t == 90 {
            w.delete(&EntityKey::Id(ids[5]), None).unwrap();
        }
    };
    let mut w = World::default();
    let ids = crates(&mut w, 8);
    let mut h = Host::default();
    const N: u64 = 150;
    let mut saves = Vec::new();
    let mut hashes = Vec::new();
    for t in 0..N {
        // (A save is taken between ticks: the world as it is, and the section.)
        saves.push((w.clone(), h.save_section(&w, 0)));
        script(&mut w, &ids, t);
        step(&mut h, &w, t);
        hashes.push(h.hash());
    }
    assert!(h.sim().unwrap().nodes().iter().any(|n| n.phase != Phase::Intact), "a fire ran");
    for (t0, (world, section)) in saves.into_iter().enumerate() {
        let mut w2 = world;
        let mut h2 = Host::default();
        let restored = section.as_deref().map(|b| Host::parse_section(b).expect("loads"));
        h2.restore(restored, &w2, 0);
        for t in t0 as u64..N {
            script(&mut w2, &ids, t);
            step(&mut h2, &w2, t);
            assert_eq!(h2.hash(), hashes[t as usize], "saved before tick {t0}, at tick {t}");
            assert_eq!(h2.hash(), h2.sim().map(|s| h2.fire.hash_full(s)), "saved before tick {t0}, at tick {t}: a load's sums");
        }
    }
}

#[test]
fn an_act_waiting_between_two_ticks_is_saved_and_hashed() {
    let mut w = World::default();
    crates(&mut w, 3);
    let mut h = Host::default();
    step(&mut h, &w, 0);
    let before = h.hash();
    h.queue(vec![Asked::check(ActKind::Wet, Target::Sphere { at: Vec3::new(1.0, 0.4, 0.0), radius: 0.5 }, 0.8).unwrap()]);
    assert_ne!(h.hash(), before, "a waiting act is state");
    let bytes = h.save_section(&w, 0).unwrap();
    let r = Host::parse_section(&bytes).unwrap();
    assert_eq!(r.fire.pending, h.pending());
    let mut h2 = Host::default();
    h2.restore(Some(r), &w, 0);
    assert_eq!(h2.hash(), h.hash());
    step(&mut h, &w, 1);
    step(&mut h2, &w, 1);
    assert_eq!(h2.hash(), h.hash());
    assert!(h.pending().is_empty());
    // Past the ceiling a tick, the rest are dropped (and counted), never kept unbounded.
    h.queue(vec![Asked::check(ActKind::Ignite, Target::Node(1), 1.0).unwrap(); MAX_PENDING_ACTS + 5]);
    assert_eq!(h.pending().len(), MAX_PENDING_ACTS);
}

/// What `elementa_info` says between two ticks is the state now (it reads what the tick
/// counted): its hash is the one computed afresh, with an act waiting and after a load, and its
/// counts by phase are the nodes' (after a load too, before any tick has run).
#[test]
fn info_says_the_state_now_between_ticks() {
    let fresh = |h: &Host| {
        let sim = h.sim().unwrap();
        let burning = sim.nodes().iter().filter(|n| n.phase == Phase::Burning).count();
        let burnt = sim.nodes().iter().filter(|n| n.phase == Phase::Burnt).count();
        (format!("{:016x}", h.hash().unwrap()), burning as u64, burnt as u64, sim.pending_grid_ops_bound())
    };
    let said = |h: &Host, w: &World| {
        let i = h.info_json(w, None);
        let n = |k: &str| i.get(k).and_then(Json::as_u64).unwrap_or(u64::MAX);
        (i.get("hash").and_then(Json::as_str).unwrap_or("").to_owned(), n("burning"), n("burnt"), n("pending_grid_ops_at_most"))
    };
    let mut w = World::default();
    crates(&mut w, 6);
    let mut h = Host::default();
    let mut seen_burning = false;
    for t in 0..900 {
        step(&mut h, &w, t);
        assert_eq!(said(&h, &w), fresh(&h), "tick {t}");
        seen_burning |= fresh(&h).1 > 0;
        if t == 200 {
            h.queue(vec![Asked::check(ActKind::Wet, Target::Sphere { at: Vec3::new(3.0, 0.4, 0.0), radius: 0.5 }, 0.8).unwrap()]);
            assert_eq!(said(&h, &w), fresh(&h), "an act waits");
        }
        if t == 400 {
            let r = Host::parse_section(&h.save_section(&w, 0).unwrap()).unwrap();
            let mut h2 = Host::default();
            h2.restore(Some(r), &w, 0);
            assert_eq!(said(&h2, &w), fresh(&h2), "after a load, before a tick");
            // (The grid work pending is a count, not hashed state: a loaded simulation has its
            // grid work pending again, 132 here against the run's 0; the hash is the same.)
            let state = |h: &Host| {
                let (hash, burning, burnt, _) = fresh(h);
                (hash, burning, burnt)
            };
            assert_eq!(state(&h2), state(&h), "the load is the run's state");
        }
    }
    assert!(seen_burning, "a fire ran");
}

/// The first feed of a large world is a walk by id, [`WALK_PER_TICK`] entities a tick: each
/// tick takes in the next slice, what changes behind the walk comes through the change record
/// and what changes ahead of it is read when the walk gets there; a save taken at any tick of
/// the walk (and after it) loads and goes on to the same hash at every later tick, and no
/// prediction is offered while it walks (`walking`).
#[test]
fn a_large_world_is_walked_a_slice_a_tick_and_a_save_mid_walk_goes_on_alike() {
    const N: usize = 2 * WALK_PER_TICK + WALK_PER_TICK / 2;
    let script = |w: &mut World, ids: &[u64], t: u64| match t {
        // Behind the walk (read at tick 0) and ahead of it (read at tick 2).
        1 => {
            w.update(&EntityKey::Id(ids[10]), UpdateSpec { position: Some(Vec3::new(0.0, 0.4, -3.0)), ..UpdateSpec::default() }, "t").unwrap();
            w.update(&EntityKey::Id(ids[N - 10]), UpdateSpec { position: Some(Vec3::new(0.0, 0.4, -6.0)), ..UpdateSpec::default() }, "t").unwrap();
            w.delete(&EntityKey::Id(ids[N - 20]), None).unwrap();
        }
        2 => {
            w.update(&EntityKey::Id(ids[WALK_PER_TICK + 5]), UpdateSpec { remove_tags: vec!["crate".into()], ..UpdateSpec::default() }, "t").unwrap();
        }
        _ => {}
    };
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"crate": "wood"}, "limits": {"nodes": 32768}}"#);
    let ids: Vec<u64> = (0..N)
        .map(|i| {
            let lit = (i == 7).then(|| Json::obj([("heat", Json::from(1.0))]));
            cube(&mut w, &format!("c{i}"), Vec3::new((i % 100) as f32, 0.4, (i / 100) as f32), 0.8, &["crate"], lit)
        })
        .collect();
    let mut h = Host::default();
    const T: u64 = 240;
    let (mut saves, mut hashes, mut nodes) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..T {
        saves.push((w.clone(), h.save_section(&w, 0)));
        script(&mut w, &ids, t);
        step(&mut h, &w, t);
        hashes.push(h.hash());
        // The kept sums are the state, whatever path reached it.
        assert_eq!(h.hash(), h.sim().map(|s| h.fire.hash_full(s)), "tick {t}: the kept sums parted from the state");
        nodes.push((h.sim().unwrap().nodes().len(), h.walking(&w, 0).is_some()));
    }
    // A slice a tick, by id: the first two ticks walk, the third reads the rest and ends it.
    assert_eq!(nodes[0], (WALK_PER_TICK, true));
    assert_eq!(nodes[1], (2 * WALK_PER_TICK, true));
    assert_eq!(nodes[2], (N - 2, false), "all but the deleted one and the one untagged");
    let sim = h.sim().unwrap();
    assert!(sim.node(ids[N - 20]).is_none() && sim.node(ids[WALK_PER_TICK + 5]).is_none());
    assert!((sim.node(ids[10]).unwrap().center - offset() - Vec3::new(0.0, 0.4, -3.0)).length() < 1e-5, "a change behind the walk comes in");
    assert!((sim.node(ids[N - 10]).unwrap().center - offset() - Vec3::new(0.0, 0.4, -6.0)).length() < 1e-5, "one ahead of it is read as it is then");
    assert!(sim.nodes().iter().any(|n| n.phase != Phase::Intact), "a fire ran");
    // A twin run, and a load from a save at every tick of the walk and some after it.
    for t0 in (0..6).chain([60, 200]) {
        let (world, section) = saves[t0].clone();
        let mut w2 = world;
        let mut h2 = Host::default();
        h2.restore(section.as_deref().map(|b| Host::parse_section(b).expect("loads")), &w2, 0);
        for t in t0 as u64..T {
            script(&mut w2, &ids, t);
            step(&mut h2, &w2, t);
            assert_eq!(h2.hash(), hashes[t as usize], "saved before tick {t0}, at tick {t}");
            assert_eq!(h2.hash(), h2.sim().map(|s| h2.fire.hash_full(s)), "saved before tick {t0}, at tick {t}: a load's sums");
        }
    }
}

/// The change feed's one order, held against the crate fed by hand: what changed in a tick
/// (things moved, given to the world in a scrambled order, things new and things deleted) reaches
/// the crate as one batched remove, the moves by id and one `add_many` by id, under a work limit
/// tight enough that the crate's result depends on the order of its calls; the host's state is
/// the hand-fed crate's at every tick.
#[test]
fn the_feed_gives_the_crate_its_calls_in_the_one_order() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tuft": "grass"}, "limits": {"work": 1024, "burning": 4096}}"#);
    let mut ids = Vec::new();
    for i in 0..400u32 {
        let lit = (i % 37 == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
        ids.push(cube(&mut w, &format!("t{i}"), Vec3::new((i % 20) as f32 * 0.5, 0.2, (i / 20) as f32 * 0.5), 0.4, &["tuft"], lit));
    }
    let mut h = Host::default();
    // The first feed walks the world a slice a tick: the hand-fed crate starts after it.
    let mut first = 0;
    while first == 0 || h.walking(&w, 0).is_some() {
        step(&mut h, &w, first);
        first += 1;
    }
    let mut r: Elementa = h.sim().unwrap().clone();
    let config = r.config().clone();
    let want = |w: &World, id: u64| match member(&config, w.get(id).unwrap()) {
        Ok(Some(x)) => x,
        other => panic!("{id} is tracked: {other:?}"),
    };
    let mut scratch = Events::default();
    let (mut made, mut cut) = (0u32, 0u32);
    for t in first..240u64 {
        if t % 7 == 3 {
            let alive: Vec<u64> = ids.iter().copied().filter(|id| w.get(*id).is_some()).collect();
            let pick = |k: usize| alive[((t as usize) * 13 + k * 31) % alive.len()];
            let mut gone: Vec<u64> = (0..3).map(|k| pick(k + 40)).collect();
            gone.sort_unstable();
            gone.dedup();
            let mut movers: Vec<u64> = (0..12).map(pick).filter(|id| !gone.contains(id)).collect();
            movers.sort_unstable();
            movers.dedup();
            // Given to the world scrambled: the last mover first, the deletions between.
            for (k, id) in movers.iter().rev().enumerate() {
                let p = w.get(*id).unwrap().position;
                w.update(&EntityKey::Id(*id), UpdateSpec { position: Some(p + Vec3::new(0.05 * (k as f32 - 6.0), 0.0, 0.1)), ..UpdateSpec::default() }, "alice").unwrap();
                if k == 4 {
                    for g in gone.iter().rev() {
                        w.delete(&EntityKey::Id(*g), None).unwrap();
                    }
                }
            }
            let mut new = Vec::new();
            for k in 0..3 {
                made += 1;
                new.push(cube(&mut w, &format!("n{made}"), Vec3::new(k as f32 * 0.5, 0.2, -1.0 - (t as f32) * 0.01), 0.4, &["tuft"], None));
                ids.push(*new.last().unwrap());
            }
            // By hand, in the one order.
            r.remove_many(&gone);
            for id in &movers {
                let x = want(&w, *id);
                r.move_node(*id, x.center, x.half).unwrap();
            }
            let descs: Vec<NodeDesc> = new.iter().map(|id| want(&w, *id).desc(*id)).collect();
            r.add_many(&descs).unwrap();
        }
        step(&mut h, &w, t);
        r.step();
        r.swap_events(&mut scratch);
        cut += r.last_report().truncated;
        assert_eq!(h.sim().unwrap().hash(), r.hash(), "tick {t}");
    }
    assert!(cut > 0, "the work limit cut queries part-way");
}

/// Past the node limit the lowest ids are tracked and the rest wait, and are taken in, lowest
/// first, as room comes; a load holds the same waiting set, and adds the same.
#[test]
fn past_the_node_limit_the_lowest_ids_are_in_and_a_load_waits_alike() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"crate": "wood"}, "limits": {"nodes": 1024}}"#);
    let ids: Vec<u64> = (0..1100).map(|i| cube(&mut w, &format!("c{i}"), Vec3::new((i % 40) as f32 * 2.0, 0.4, (i / 40) as f32 * 2.0), 0.8, &["crate"], None)).collect();
    let mut h = Host::default();
    // The walk reads them a slice a tick; past it, the lowest are in and the rest wait.
    for t in 0..64 {
        step(&mut h, &w, t);
        if h.walking(&w, 0).is_none() {
            break;
        }
    }
    let tracked = |h: &Host| h.sim().unwrap().nodes().iter().map(|n| n.id).collect::<Vec<_>>();
    assert_eq!(tracked(&h), ids[..1024]);
    assert_eq!(h.waiting().keys().copied().collect::<Vec<_>>(), ids[1024..]);
    assert_eq!(h.sim().unwrap().refused(), 0, "nothing was refused by the crate");
    let saved = (w.clone(), h.save_section(&w, 0).unwrap());
    // Three go: the three lowest waiting come in.
    for id in &ids[10..13] {
        w.delete(&EntityKey::Id(*id), None).unwrap();
    }
    step(&mut h, &w, 100);
    assert!(tracked(&h).contains(&ids[1024]) && tracked(&h).contains(&ids[1026]) && !tracked(&h).contains(&ids[1027]));
    let (mut w2, bytes) = saved;
    let mut h2 = Host::default();
    h2.restore(Some(Host::parse_section(&bytes).unwrap()), &w2, 0);
    for id in &ids[10..13] {
        w2.delete(&EntityKey::Id(*id), None).unwrap();
    }
    step(&mut h2, &w2, 100);
    assert_eq!(tracked(&h2), tracked(&h));
    assert_eq!(h2.waiting(), h.waiting());
    assert_eq!(h2.hash(), h.hash());
}

/// A save from before Elementa (no section) loads, and the run starts it from the world at
/// the first tick, as a fresh run does.
#[test]
fn a_save_without_the_section_starts_from_the_world() {
    let mut w = World::default();
    crates(&mut w, 4);
    let mut fresh = Host::default();
    let mut loaded = Host::default();
    assert!(loaded.restore(None, &w, 0).is_none());
    for t in 0..120 {
        step(&mut fresh, &w, t);
        step(&mut loaded, &w, t);
        assert_eq!(fresh.hash(), loaded.hash());
    }
}

/// A changed elements.json starts Elementa again from the world (traced); one that does not
/// parse leaves what ran running and says why.
#[test]
fn a_changed_file_restarts_and_a_broken_one_is_said() {
    let mut w = World::default();
    crates(&mut w, 4);
    let mut h = Host::default();
    ticks(&mut h, &w, 0, 400);
    assert!(h.sim().unwrap().burning() > 0);
    elements_file(&mut w, r#"{"elements": 1, "tags": {"crate": "wood"}, "cell_m": 1}"#);
    step(&mut h, &w, 400);
    assert_eq!(h.sim().unwrap().config().cell_m, 1.0);
    elements_file(&mut w, r#"{"elements": 1, "tags": {"crate": "unknown"}}"#);
    step(&mut h, &w, 401);
    assert_eq!(h.sim().unwrap().config().cell_m, 1.0, "the broken file does not run");
    let info = h.info_json(&w, None);
    assert!(info.get("config_problem").is_some(), "{info}");
}

/// A damaged section is refused with a structured error, never a panic or a hang: cut at
/// every length, every bit flipped, and random edits; every section that loads steps on.
#[test]
fn a_damaged_section_is_refused_and_never_panics() {
    let mut w = World::default();
    crates(&mut w, 6);
    let mut h = Host::default();
    for t in 0..200 {
        step(&mut h, &w, t);
    }
    h.queue(vec![Asked::check(ActKind::Ignite, Target::Node(1), 0.5).unwrap(), Asked::check(ActKind::Chill, Target::Sphere { at: Vec3::new(1.0, 2.0, 3.0), radius: 2.0 }, 1.5).unwrap()]);
    let good = h.save_section(&w, 0).unwrap();
    assert!(Host::parse_section(&good).is_ok());
    let try_it = |bytes: &[u8]| match Host::parse_section(bytes) {
        Ok(r) => {
            let mut h2 = Host::default();
            h2.restore(Some(r), &w, 0);
            for t in 200..230 {
                step(&mut h2, &w, t);
            }
            true
        }
        Err(e) => {
            assert_eq!(e.section.as_deref(), Some("elementa"), "{e:?}");
            assert!(!e.message.is_empty());
            false
        }
    };
    for n in 0..good.len() {
        assert!(!try_it(&good[..n]), "cut at {n} loads");
    }
    let mut loaded = 0;
    for bit in 0..good.len() * 8 {
        let mut b = good.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        // (Every seventh flip that loads is stepped.)
        if Host::parse_section(&b).is_ok() {
            loaded += 1;
            if loaded % 7 == 0 {
                try_it(&b);
            }
        }
    }
    let mut rng = specula_core::rng::Rng::named(7, "elementa/fuzz");
    for _ in 0..2000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(b.len() as u32) as usize;
            b[at] = match rng.below(4) {
                0 => 0,
                1 => 0xff,
                _ => rng.below(256) as u8,
            };
        }
        try_it(&b);
    }
    // A count past every cap is refused before anything is allocated.
    let mut huge = good.clone();
    huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Host::parse_section(&huge).is_err());
    // Another version is said by name.
    let mut v2 = good.clone();
    v2[0..4].copy_from_slice(&(SECTION_VERSION + 1).to_le_bytes());
    assert_eq!(Host::parse_section(&v2).err().map(|e| e.code), Some("unsupported_version"));
    // A version 1 section (the crate's state, the acts, the doomed and the destroyed ids) still
    // loads; its next feed reads every entity.
    let mut w1 = ByteWriter::with_capacity(64);
    w1.u32(1);
    w1.blob(&h.sim().unwrap().save());
    for _ in 0..2 {
        w1.len_u32(0);
    }
    w1.len_u32(1);
    w1.u64(7);
    let old = Host::parse_section(&w1.into_bytes()).expect("a version 1 section loads");
    assert!(old.fire.doomed.is_empty() && old.dirty == Dirty::All);
}

/// A section in the layout an earlier head's writer wrote, rebuilt here from that writer (no
/// section of those heads was kept on disk): version 2 as `save_section` wrote it at
/// `d147658f` (the crate's state, the acts, the doomed, the charred, the waiting, the problems,
/// then the feed mark 0 or 1), version 3 as at `7f1762d7` (the same, and the walk's mark 2). The
/// crate's own layout inside is unchanged since then (its version is 2 at all three heads and
/// its writer's fields are the same), so the crate's save of now stands for theirs.
fn older_section(h: &Host, w: &World, version: u32) -> Vec<u8> {
    let mut b = ByteWriter::with_capacity(4096);
    b.u32(version);
    b.blob(&h.sim().unwrap().save());
    b.len_u32(h.fire.pending.len());
    for a in &h.fire.pending {
        b.u8(kind_code(a.kind));
        match a.target {
            Target::Node(id) => {
                b.u8(0);
                b.u64(id);
            }
            Target::Sphere { at, radius } => {
                b.u8(1);
                b.vec3(at);
                b.f32(radius);
            }
        }
        b.f32(a.amount);
    }
    write_ids(&mut b, h.fire.doomed.iter());
    write_ids(&mut b, h.fire.charred.iter());
    b.len_u32(h.fire.waiting.len());
    for (id, x) in h.fire.waiting.iter() {
        b.u64(*id);
        b.u16(x.material);
        b.vec3(x.center);
        b.vec3(x.half);
        for v in [x.fuel_s, x.heat, x.wet] {
            b.bool(v.is_some());
            b.f32(v.unwrap_or(0.0));
        }
    }
    write_ids(&mut b, h.problem_ids.iter());
    match (h.changed(w, 0), h.fire.walk) {
        (None, _) => b.u8(0),
        (Some(ids), None) => {
            b.u8(1);
            write_ids(&mut b, ids.iter());
        }
        (Some(ids), Some(after)) => {
            assert!(version >= 3, "version 2 knew no walk");
            b.u8(2);
            b.bool(after.is_some());
            b.u64(after.unwrap_or(0));
            write_ids(&mut b, ids.iter());
        }
    }
    b.into_bytes()
}

/// Item 7 of stage 6's second review: sections of versions 2, 3 and 4 (the earlier heads' and
/// this one's) load and go on as the saving run does, tick for tick, from a state with acts
/// waiting, things waiting for room, a wrong `element` and a fire; version 1 loads (above).
#[test]
fn sections_of_every_version_load_and_go_on_as_the_saving_run() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"crate": "wood"}, "limits": {"nodes": 5}}"#);
    for i in 0..8 {
        let lit = (i == 0).then(|| Json::obj([("heat", Json::from(1.0))]));
        cube(&mut w, &format!("c{i}"), Vec3::new(i as f32, 0.4, 0.0), 0.8, &["crate"], lit);
    }
    cube(&mut w, "wrong", Vec3::new(0.0, 0.4, 5.0), 0.8, &[], Some(Json::from("unobtainium")));
    let mut h = Host::default();
    for t in 0..30 {
        step(&mut h, &w, t);
    }
    h.queue(vec![Asked::check(ActKind::Wet, Target::Sphere { at: Vec3::new(6.0, 0.4, 0.0), radius: 1.0 }, 0.5).unwrap()]);
    assert!(!h.waiting().is_empty() && !h.problems().is_empty() && !h.pending().is_empty(), "the state holds what each part of a section keeps");
    let sections = [(2, older_section(&h, &w, 2)), (3, older_section(&h, &w, 3)), (4, h.save_section(&w, 0).unwrap())];
    assert_eq!(&sections[0].1[4..], &sections[1].1[4..], "with no walk, versions 2 and 3 are one layout");
    let run: Vec<Option<u64>> = (30..90).map(|t| {
        step(&mut h, &w, t);
        h.hash()
    }).collect();
    for (version, bytes) in sections {
        let mut h2 = Host::default();
        h2.restore(Some(Host::parse_section(&bytes).unwrap_or_else(|e| panic!("version {version}: {e:?}"))), &w, 0);
        let again: Vec<Option<u64>> = (30..90).map(|t| {
            step(&mut h2, &w, t);
            h2.hash()
        }).collect();
        assert_eq!(again, run, "version {version} goes on as the saving run");
    }
}

/// Item 7: the walk's feed mark (mark 2: its place and the ids changed besides), saved
/// mid-walk, fuzzed: a few hundred damaged copies are each a structured refusal or a section
/// that loads and steps on, never a panic or a hang; version 3's walk loads too.
#[test]
fn a_damaged_walk_mark_is_refused_and_never_panics() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tree": "wood"}}"#);
    for i in 0..3 * WALK_PER_TICK {
        cube(&mut w, &format!("t{i}"), Vec3::new((i % 60) as f32 * 1.5, 0.4, (i / 60) as f32 * 1.5), 0.8, &["tree"], None);
    }
    let mut h = Host::default();
    step(&mut h, &w, 0);
    assert!(matches!(h.walking(&w, 0), Some(Some(_))), "mid-walk");
    let good = h.save_section(&w, 0).unwrap();
    let parsed = Host::parse_section(&good).unwrap();
    assert!(matches!(parsed.dirty, Dirty::Walk(Some(_), _)), "the walk's mark");
    let v3 = Host::parse_section(&older_section(&h, &w, 3)).expect("version 3's walk loads");
    assert_eq!(v3.dirty, parsed.dirty);
    // The mark is the section's tail: its bytes and the few before them are where it is read.
    let tail = good.len() - 32.min(good.len());
    let try_it = |b: &[u8]| match Host::parse_section(b) {
        Ok(r) => {
            let mut h2 = Host::default();
            h2.restore(Some(r), &w, 0);
            for t in 1..5 {
                step(&mut h2, &w, t);
            }
        }
        Err(e) => {
            assert_eq!(e.section.as_deref(), Some("elementa"), "{e:?}");
            assert!(!e.message.is_empty());
        }
    };
    for n in tail..good.len() {
        try_it(&good[..n]);
    }
    for bit in tail * 8..good.len() * 8 {
        let mut b = good.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        try_it(&b);
    }
    let mut rng = specula_core::rng::Rng::named(11, "elementa/walk-mark");
    for _ in 0..300 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(3) {
            let at = tail + rng.below((good.len() - tail) as u32) as usize;
            b[at] = match rng.below(3) {
                0 => 0,
                1 => 0xff,
                _ => rng.below(256) as u8,
            };
        }
        try_it(&b);
    }
}

/// A prediction from the state now equals a run in which nothing moves and the same acts come
/// at the next tick: the same counts and the same end hash.
#[test]
fn a_prediction_equals_the_run() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tuft": "grass", "tree": "wood"}}"#);
    for i in 0..300u32 {
        let (x, z) = ((i % 20) as f32 * 0.7, (i / 20) as f32 * 0.7);
        cube(&mut w, &format!("g{i}"), Vec3::new(x, 0.2, z), 0.4, &[if i % 5 == 0 { "tree" } else { "tuft" }], None);
    }
    let mut h = Host::default();
    for t in 0..30 {
        step(&mut h, &w, t);
    }
    let ask = Asked::check(ActKind::Ignite, Target::Sphere { at: Vec3::new(3.0, 0.2, 3.0), radius: 1.0 }, 1.0).unwrap();
    let scenario = specula_elementa::Scenario { acts: vec![ask.act()], wind: None, ambient: None, ticks: 900, max_ops: specula_elementa::MAX_CHECK_OPS };
    let p = h.sim().unwrap().check(&scenario).unwrap();
    assert!(p.ignited > 10 && !p.cut, "{p:?}");
    h.queue(vec![ask]);
    let mut ignited = 0u64;
    for (_, _, told) in ticks(&mut h, &w, 30, 900) {
        ignited += told.iter().filter(|(_, v)| v.get("kind").and_then(Value::as_str) == Some("ignited")).count() as u64;
    }
    assert_eq!(h.sim().unwrap().hash(), p.hash);
    assert_eq!(ignited, p.ignited);
}

/// The offset: a world on whole coordinates (unit cubes whose sides lie on whole metres, a
/// 1 m cell and reach: the crate's own worst case) looks up the cells it would off the
/// boundaries, and one whose cubes sit on whole coordinates is no worse for it.
#[test]
fn the_offset_keeps_whole_coordinates_off_the_cell_boundaries() {
    let json = r#"{"elements": 1, "materials": {"wood": {"burn_s": 3600}}, "cell_m": 1, "reach_m": 1, "limits": {"nodes": 4096, "burning": 4096, "work": 524288}}"#;
    let cells = |shift: f32, off: f32| {
        let config = Config::parse(json).unwrap();
        let wood = config.material("wood").unwrap();
        let mut e = Elementa::new(config, HZ, SEED).unwrap();
        let d: Vec<NodeDesc> = (0..100u64)
            .map(|i| {
                let p = Vec3::new((i % 5) as f32, (i / 5 % 5) as f32, (i / 25) as f32) * 3.0 + Vec3::new(shift, shift, shift);
                NodeDesc::new(i, wood, p + Vec3::new(off, off, off), Vec3::new(0.5, 0.5, 0.5)).heat(1.0)
            })
            .collect();
        e.add_many(&d).unwrap();
        for _ in 0..12 {
            e.step();
        }
        let r = loop {
            let r = *e.step();
            if r.spread {
                break r;
            }
        };
        assert_eq!(r.processed, 100);
        r.cells / r.processed
    };
    // Sides on whole metres (centres at x.5): the margin takes in a cell more on each low side.
    assert_eq!(cells(0.5, 0.0), 125);
    assert_eq!(cells(0.5, OFFSET), 64);
    // Centres on whole metres: no worse with the offset.
    assert!(cells(0.0, OFFSET) <= cells(0.0, 0.0));
}

/// The forest the crate was built for, through the engine's change feed: 20,000 tagged things,
/// lit in the middle; every tick's counted cost within the bound the limits say before a run.
/// The time is printed beside it as one machine's figure (never asserted).
#[test]
fn a_forest_of_20000_things_steps_within_its_counted_bound() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tree": "wood", "tuft": "grass"}, "reach_m": 1, "limits": {"nodes": 20000}}"#);
    let mut n = 0u32;
    'grid: for z in 0..142 {
        for x in 0..141 {
            if n == 20_000 {
                break 'grid;
            }
            let tree = (x + z) % 3 == 0;
            let mut s = SpawnSpec::new(Shape::Cube);
            s.position = Vec3::new(x as f32, if tree { 1.5 } else { 0.2 }, z as f32);
            s.scale = if tree { Vec3::new(0.7, 3.0, 0.7) } else { Vec3::new(0.6, 0.4, 0.6) };
            s.tags = [if tree { "tree" } else { "tuft" }.to_owned()].into_iter().collect();
            if x == 70 && z == 70 {
                s.props = Json::obj([(PROP, Json::obj([("heat", Json::from(1.0))]))]);
            }
            w.spawn(s, "t").unwrap();
            n += 1;
        }
    }
    let mut h = Host::default();
    // The first feed walks the world a slice a tick: the slowest of those ticks is said.
    let mut first_ms = 0f64;
    let mut t0 = 0;
    loop {
        let started = std::time::Instant::now();
        step(&mut h, &w, t0);
        first_ms = first_ms.max(started.elapsed().as_secs_f64() * 1000.0);
        t0 += 1;
        if h.walking(&w, 0).is_none() {
            break;
        }
    }
    assert_eq!(t0, 20_000u64.div_ceil(WALK_PER_TICK as u64), "a slice a tick");
    let worst = h.sim().unwrap().config().worst_case();
    assert_eq!(h.sim().unwrap().nodes().len(), 20_000);
    let (mut most_ops, mut most_ms, mut spread_ms) = (0u64, 0f64, Vec::new());
    for t in t0..t0 + 1200 {
        let s = std::time::Instant::now();
        step(&mut h, &w, t);
        let ms = s.elapsed().as_secs_f64() * 1000.0;
        let (_, r) = h.last().copied().unwrap();
        let ops = r.ops() + r.calls_ops;
        assert!(ops <= worst.tick_ops(0, 0, 2), "tick {t}: {ops} ops over the bound {}", worst.tick_ops(0, 0, 2));
        assert!(r.work <= h.sim().unwrap().config().limits.work);
        assert!(r.burning <= h.sim().unwrap().config().limits.burning);
        most_ops = most_ops.max(ops);
        most_ms = most_ms.max(ms);
        if r.spread {
            spread_ms.push(ms);
        }
    }
    let burning = h.sim().unwrap().burning();
    let caught = h.sim().unwrap().nodes().iter().filter(|n| n.phase != Phase::Intact).count();
    assert!(caught > 100, "the fire spread: {caught}");
    spread_ms.sort_by(f64::total_cmp);
    let median = spread_ms[spread_ms.len() / 2];
    // One machine's figure, said as a trace event (stderr shows warn and up), never asserted.
    specula_core::trace_event!(
        &ELEMENTA,
        Warn,
        "test.forest_measured",
        note = "one machine's figure, this build",
        first_tick_ms = first_ms,
        spread_median_ms = median,
        slowest_tick_ms = most_ms,
        most_ops_a_tick = most_ops,
        bound = worst.tick_ops(0, 0, 2),
        caught = caught as u64,
        burning = u64::from(burning)
    );
}

/// What fire does to a burnt-out thing, from the world alone: deleted with its subtree; charred
/// when something below it is fireproof (however deep) or when more than 4,096 things are below
/// it; spared when it is fireproof itself or its material keeps it; and the tracked things a
/// deletion takes are it and its tracked descendants.
#[test]
fn a_fate_is_decided_from_the_subtree() {
    let mut w = World::default();
    let root = cube(&mut w, "root", Vec3::ZERO, 1.0, &[], Some(Json::from("wood")));
    let mid = w.spawn(SpawnSpec { name: Some("mid".into()), parent: Some(EntityKey::Id(root)), ..SpawnSpec::new(Shape::Group) }, "t").unwrap().id;
    let leaf = w.spawn(SpawnSpec { name: Some("leaf".into()), parent: Some(EntityKey::Id(mid)), props: Json::obj([(PROP, Json::from("wood"))]), ..SpawnSpec::new(Shape::Cube) }, "t").unwrap().id;
    assert_eq!(fate(&w, Burnt::Gone, root), Fate::Gone);
    // The tracked things a deletion takes are found by a prediction's reading (root and leaf tracked).
    let mut reader = FateReader::new(vec![(root, Burnt::Gone)], vec![root, leaf]);
    assert!(reader.read(&w, usize::MAX));
    let mut children: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (c, p) in &reader.parent {
        children.entry(*p).or_default().push(*c);
    }
    assert_eq!(tracked_below(&children, root), vec![root, leaf], "it and its tracked descendants");
    assert_eq!(fate(&w, Burnt::Kept, root), Fate::Spared);
    assert_eq!(fate(&w, Burnt::Charred, root), Fate::Charred);
    w.update(&EntityKey::Id(leaf), UpdateSpec { add_tags: vec![FIREPROOF_TAG.to_owned()], ..UpdateSpec::default() }, "t").unwrap();
    assert_eq!(fate(&w, Burnt::Gone, root), Fate::Charred, "a fireproof thing two levels down keeps it from deletion");
    assert_eq!(fate(&w, Burnt::Gone, leaf), Fate::Spared, "the fireproof thing itself is spared");
    // More than MAX_WALK below: charred, never deleted unseen.
    let big = cube(&mut w, "big", Vec3::new(10.0, 0.0, 0.0), 1.0, &[], Some(Json::from("wood")));
    for i in 0..MAX_WALK {
        w.spawn(SpawnSpec { name: Some(format!("k{i}")), parent: Some(EntityKey::Id(big)), ..SpawnSpec::new(Shape::Group) }, "t").unwrap();
    }
    assert_eq!(fate_walk(&w, Burnt::Gone, big), (Fate::Gone, MAX_WALK), "exactly 4,096 below: deleted");
    w.spawn(SpawnSpec { name: Some("one_more".into()), parent: Some(EntityKey::Id(big)), ..SpawnSpec::new(Shape::Group) }, "t").unwrap();
    assert_eq!(fate(&w, Burnt::Gone, big), Fate::Charred, "4,097 below: charred");
}

/// What Elementa costs the engine thread at 100,000 tracked things (32,768 nodes, the rest
/// waiting for room): a tick of the walk, a tick with nothing burning (nothing changed: the hash
/// is the kept sums, and the crate's step looks at no node), `elementa_info` after a load and a
/// step of an `elements.json` write's claims check, each within the one budget EFFECTUS.md states
/// ("Elementa's budget on the engine thread"), measured from outside each call.
///
/// Quiet measurements (the test build, this test alone, the development laptop, 2026-11-28): at a
/// walk of 1,024 a tick, a walk tick at most 3.6 ms (32.8 ms before the crate's step stopped
/// looking at every node and the merge of new nodes stopped moving the old), a tick with nothing
/// burning 0.003 ms (5.5 ms before), `elementa_info` after a load 1.42 ms (2.9 before), a claims
/// slice of 2,048 things 0.81 ms; the walk is 256 a tick since (see `WALK_PER_TICK`). Budgets: the
/// walk tick 4 ms and the claims slice 4 ms (five times); a quiet tick 1 ms (more than five
/// times: a millisecond is the least a busy laptop's scheduler can be held to); `elementa_info`
/// 4 ms. Measured again by the sixth builder (this test alone, a quiet machine, two runs): a
/// walk tick at most 0.50 and 0.59 ms (the tick reaching the node limit 0.19 ms: it was the
/// crate's buffers doubling), a quiet tick 0.001 ms, `elementa_info` mid-walk 0.11 ms, after a
/// load 0.03 ms (it passes over nothing held now), in a large fire 0.045 ms, a claims slice 0.52
/// to 0.54 ms: every budget is more than five times its figure.
#[test]
fn a_walk_tick_a_quiet_tick_and_info_after_a_load_keep_their_budgets_at_100000_things() {
    use std::time::{Duration, Instant};
    const N: usize = 100_000;
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tree": "wood"}, "limits": {"nodes": 32768}}"#);
    for i in 0..N {
        cube(&mut w, &format!("t{i}"), Vec3::new((i % 320) as f32 * 1.5, 0.4, (i / 320) as f32 * 1.5), 0.8, &["tree"], None);
    }
    let mut h = Host::default();
    let (mut t, mut walk_most, mut walk_ticks) = (0u64, Duration::ZERO, 0);
    let (mut limit_tick, mut info_mid, mut walk_at) = (None, Duration::ZERO, 0);
    loop {
        let s = Instant::now();
        step(&mut h, &w, t);
        let took = s.elapsed();
        if took > walk_most {
            (walk_most, walk_at) = (took, walk_ticks);
        }
        if limit_tick.is_none() && h.sim().is_some_and(|x| x.nodes().len() == 32_768) {
            // The tick at which the node limit is reached (the one tick over budget before the
            // crate made its buffers for the limit at once).
            limit_tick = Some((walk_ticks, took));
        }
        if walk_ticks == 200 {
            let s = Instant::now();
            let _ = h.info_json(&w, None);
            info_mid = s.elapsed();
        }
        t += 1;
        walk_ticks += 1;
        if h.walking(&w, 0).is_none() {
            break;
        }
        assert!(walk_ticks <= N.div_ceil(WALK_PER_TICK), "the walk ends");
    }
    assert_eq!(walk_ticks, N.div_ceil(WALK_PER_TICK), "a slice a tick");
    assert_eq!((h.sim().unwrap().nodes().len(), h.waiting().len()), (32_768, N - 32_768));
    let mut quiet_most = Duration::ZERO;
    for _ in 0..120 {
        let s = Instant::now();
        step(&mut h, &w, t);
        quiet_most = quiet_most.max(s.elapsed());
        t += 1;
    }
    let bytes = h.save_section(&w, 0).unwrap();
    let mut h2 = Host::default();
    h2.restore(Some(Host::parse_section(&bytes).unwrap()), &w, 0);
    let s = Instant::now();
    let info = h2.info_json(&w, None);
    let info_ms = s.elapsed();
    assert_eq!(info.get("hash").and_then(Json::as_str).map(str::to_owned), h.hash().map(|x| format!("{x:016x}")), "info after a load says the state's hash");
    // A large fire: everything within the largest act's reach set alight, a few spread steps on.
    h.queue(vec![fire_spread_act(Vec3::new(240.0, 0.4, 75.0), specula_elementa::sim::MAX_ACT_RADIUS, 1.0).unwrap()]);
    for _ in 0..30 {
        step(&mut h, &w, t);
        t += 1;
    }
    assert!(h.sim().unwrap().burning() > 400, "a large fire burns: {}", h.sim().unwrap().burning());
    let s = Instant::now();
    let _ = h.info_json(&w, None);
    let info_fire = s.elapsed();
    // The claims check of a file that remaps the 100,000 things' tag, one step's slice at a time
    // (M6): the most a slice holds the engine thread.
    let mut claims = crate::claims::Claims::default();
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/t5").unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    let now = std::time::Instant::now();
    claims.take(&w, "bob", "bob", spec, now).unwrap();
    let mallory = crate::journal::Writer::new("mallory", Some("mallory"));
    let mut check = ClaimsCheck::start(&h, &w, 0, &claims, mallory, now, Some(r#"{"elements": 1, "tags": {"tree": "grass"}, "limits": {"nodes": 32768}}"#)).expect("bob's claim stops mallory");
    let (mut slice_most, mut slices) = (Duration::ZERO, 0);
    loop {
        let s = Instant::now();
        let done = check.read(&h, &w, CLAIM_READS_PER_STEP);
        slice_most = slice_most.max(s.elapsed());
        slices += 1;
        if done {
            break;
        }
    }
    assert!(slices >= N / CLAIM_READS_PER_STEP, "{slices} slices");
    assert!(check.verdict(&w, &claims, now).is_ok(), "grass takes what wood took: nothing newly");
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let (at_limit, limit_ms) = limit_tick.expect("the walk reaches the node limit");
    let said = format!(
        "walk tick at most {:.3} ms (tick {walk_at}) over {walk_ticks} (the tick reaching the node limit, {at_limit}: {:.3} ms), quiet tick at most {:.3} ms, info mid-walk {:.3} ms, after a load {:.3} ms, in a large fire {:.3} ms, a claims slice at most {:.3} ms over {slices}",
        ms(walk_most),
        ms(limit_ms),
        ms(quiet_most),
        ms(info_mid),
        ms(info_ms),
        ms(info_fire),
        ms(slice_most)
    );
    assert!(walk_most < specula_core::speed_budget(Duration::from_millis(WALK_TICK_BUDGET_MS)), "{said}");
    assert!(quiet_most < specula_core::speed_budget(Duration::from_millis(QUIET_TICK_BUDGET_MS)), "{said}");
    assert!(limit_ms < specula_core::speed_budget(Duration::from_millis(WALK_TICK_BUDGET_MS)), "{said}");
    assert!(info_ms < specula_core::speed_budget(Duration::from_millis(INFO_BUDGET_MS)), "{said}");
    assert!(info_mid < specula_core::speed_budget(Duration::from_millis(INFO_BUDGET_MS)), "{said}");
    assert!(info_fire < specula_core::speed_budget(Duration::from_millis(INFO_BUDGET_MS)), "{said}");
    // (To read the figures of a passing run without a print: SPECULA_ELEMENTA_SAY=1 fails it with them.)
    assert!(std::env::var_os("SPECULA_ELEMENTA_SAY").is_none(), "{said}");
    assert!(slice_most < specula_core::speed_budget(Duration::from_millis(CLAIM_STEP_BUDGET_MS)), "{said}");
}

/// A prediction's reading of fates (review 2 of stage 6, M4) reads each entity below burnable
/// things once, however deep the burnable things nest, in steps of any size, and decides every
/// fate as a run decides it (`fate`): chains of nested burnable groups over many cubes, one with
/// a fireproof cube deep down, one with more below it than `MAX_WALK`.
#[test]
fn a_predictions_reading_reads_each_entity_below_burnable_things_once() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "tags": {"tree": "wood"}, "limits": {"nodes": 32768}}"#);
    let mut burnable = Vec::new();
    for (chain, cubes) in [(0usize, 400usize), (1, 400), (2, 4_200), (3, 300)] {
        let mut parent: Option<u64> = None;
        for d in 0..40 {
            let mut s = SpawnSpec::new(Shape::Group);
            s.name = Some(format!("g{chain}_{d}"));
            s.position = Vec3::new(chain as f32 * 20.0, 0.0, 0.0);
            s.tags = ["tree".to_owned()].into_iter().collect();
            s.parent = parent.map(EntityKey::Id);
            let id = w.spawn(s, "t").unwrap().id;
            burnable.push(id);
            parent = Some(id);
        }
        for i in 0..cubes {
            let mut s = SpawnSpec::new(Shape::Cube);
            s.name = Some(format!("c{chain}_{i}"));
            s.parent = parent.map(EntityKey::Id);
            s.position = Vec3::new((i % 20) as f32 * 0.1, 0.0, (i / 20) as f32 * 0.1);
            s.scale = Vec3::new(0.05, 0.05, 0.05);
            if chain == 1 && i == 7 {
                s.tags = [FIREPROOF_TAG.to_owned()].into_iter().collect();
            }
            w.spawn(s, "t").unwrap();
        }
    }
    let mut h = Host::default();
    let mut t = 0;
    while t < 4 || h.walking(&w, 0).is_some() {
        step(&mut h, &w, t);
        t += 1;
    }
    let (sim, fire, mut reader) = h.forecast_start(&w, 0).unwrap();
    let mut steps = 0;
    while !reader.read(&w, 1_000) {
        steps += 1;
    }
    assert!(steps > 3, "read in steps: {steps}");
    let entities = w.persistent_len();
    assert!(reader.reads <= 2 * entities, "each entity read about once: {} reads of {entities}", reader.reads);
    let (_, f) = Host::forecast_finish(sim, fire, reader);
    for id in &burnable {
        let (want, seen) = fate_walk(&w, Burnt::Gone, *id);
        let (got, size) = f.fates[id];
        assert_eq!(got, want, "entity {id}");
        if want == Fate::Gone {
            assert_eq!(size, seen + 1, "entity {id}: what a deletion takes");
        }
    }
    assert!(f.fates.values().any(|(x, _)| *x == Fate::Gone) && f.fates.values().any(|(x, _)| *x == Fate::Charred));
    assert!(f.inexact.is_some(), "the chain over 4,200 is said");
    // The same read whole at once.
    let (_, whole) = h.forecast(&w, 0).unwrap();
    assert_eq!(whole.fates, f.fates);
    assert_eq!(whole.children, f.children);
}

/// A thing named `name` below `parent` (a path), with `tags`.
fn child(w: &mut World, name: &str, parent: &str, at: Vec3, tags: &[&str]) -> u64 {
    let mut s = SpawnSpec::new(Shape::Cube);
    s.name = Some(name.into());
    s.parent = Some(EntityKey::Path(parent.into()));
    s.position = at;
    s.scale = Vec3::new(0.8, 0.8, 0.8);
    s.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    w.spawn(s, "t").unwrap().id
}

/// A claim of bob's on `path`, as of `now`.
fn bobs_claim(w: &World, claims: &mut crate::claims::Claims, path: &str, now: std::time::Instant) {
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path(path).unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    claims.take(w, "bob", "bob", spec, now).unwrap();
}

/// m1 of stage 6's second review: one rule ([`fire_newly_reaches`]) refuses every write of
/// elements.json, by an agent that is neither the holder nor a lead, after which fire could
/// newly take or alter a thing another agent holds: a material's `burnt` from kept to charred or
/// gone, a material made burnable, a tag mapped to a more dangerous material, and a claimed
/// thing below an unclaimed one fire would newly take. A write that reaches nothing claimed, or
/// makes fire do less, is accepted; so is the holder's.
#[test]
fn a_write_that_turns_fire_on_another_agents_claimed_things_is_refused_by_one_rule() {
    let mut w = World::default();
    let running = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "wood"}, "materials": {"wood": {"burnt": "kept"}}}"#;
    elements_file(&mut w, running);
    cube(&mut w, "bobs", Vec3::ZERO, 0.1, &[], None);
    child(&mut w, "oak", "/bobs", Vec3::new(1.0, 0.4, 0.0), &["tree"]);
    child(&mut w, "boulder", "/bobs", Vec3::new(3.0, 0.4, 0.0), &["rock"]);
    cube(&mut w, "pine", Vec3::new(9.0, 0.4, 0.0), 0.8, &["tree"], None);
    // An unclaimed hedge with a part below it that bob holds.
    cube(&mut w, "hedge", Vec3::new(-9.0, 0.4, 0.0), 0.8, &["hedge"], None);
    child(&mut w, "nest", "/hedge", Vec3::new(-9.0, 1.4, 0.0), &[]);
    let mut h = Host::default();
    for t in 0..4 {
        step(&mut h, &w, t);
    }
    assert_eq!(h.sim().unwrap().nodes().len(), 4, "oak, boulder, pine and hedge are tracked");
    let now = std::time::Instant::now();
    let mut claims = crate::claims::Claims::default();
    bobs_claim(&w, &mut claims, "/bobs", now);
    let mallory = crate::journal::Writer::new("mallory", Some("mallory"));
    let bob = crate::journal::Writer::new("bob", Some("bob"));
    let code = |claims: &crate::claims::Claims, who, text: &str| h.check_file_claims(&w, claims, who, now, text).err().map(|e| (e.code, e.detail("entity_path").and_then(Json::as_str).map(str::to_owned)));
    let refused = |path: &str| Some(("claimed", Some(path.to_owned())));
    let gone = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "wood"}, "materials": {"wood": {"burnt": "gone"}}}"#;
    assert_eq!(code(&claims, mallory, gone), refused("/bobs/oak"), "kept to gone: fire would take the oak");
    let charred = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "wood"}, "materials": {"wood": {"burnt": "charred"}}}"#;
    assert_eq!(code(&claims, mallory, charred), refused("/bobs/oak"), "kept to charred: fire would alter it");
    let lit_stone = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "wood"}, "materials": {"wood": {"burnt": "kept"}, "stone": {"ignite": 0.5, "burn_s": 5}}}"#;
    assert_eq!(code(&claims, mallory, lit_stone), refused("/bobs/boulder"), "stone made burnable");
    let remapped = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "grass", "hedge": "wood"}, "materials": {"wood": {"burnt": "kept"}}}"#;
    assert_eq!(code(&claims, mallory, remapped), refused("/bobs/boulder"), "rock mapped to a material fire takes");
    let hedge_gone = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "grass"}, "materials": {"wood": {"burnt": "kept"}}}"#;
    assert_eq!(code(&claims, mallory, hedge_gone), None, "the hedge is nobody's and nothing claimed is below it yet");
    bobs_claim(&w, &mut claims, "/hedge/nest", now);
    assert_eq!(code(&claims, mallory, hedge_gone), refused("/hedge"), "fire taking the hedge would take the nest bob holds");
    // Accepted: nothing claimed is reached, fire does less, or the holder writes it.
    let less = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone"}, "materials": {"wood": {"burnt": "kept"}}}"#;
    assert_eq!(code(&claims, mallory, less), None, "fire does less (the hedge untracked)");
    let moss = r#"{"elements": 1, "tags": {"tree": "wood", "rock": "stone", "hedge": "wood", "moss": "grass"}, "materials": {"wood": {"burnt": "kept"}}}"#;
    assert_eq!(code(&claims, mallory, moss), None, "a new tag nothing claimed carries");
    assert_eq!(code(&claims, bob, gone), None, "the holder may");
    assert_eq!(code(&claims, bob, hedge_gone), None, "the holder may");
}

/// Region claims are checked like path claims, by the one rule: a thing the new file lets fire
/// newly take or alter inside a region another agent holds is refused `claimed`, and so is an
/// unclaimed thing fire would newly take whole when something below it lies in such a region
/// (fire takes it with everything below), read over several steps of a small budget. A write that
/// reaches nothing in the region, and the holder's, are accepted.
#[test]
fn a_write_that_turns_fire_on_what_lies_in_another_agents_region_is_refused() {
    let mut w = World::default();
    let tags = |hedge: &str, bush: &str, burnt: &str| format!(r#"{{"elements": 1, "tags": {{"tree": "wood", "hedge": "{hedge}", "bush": "{bush}"}}, "materials": {{"wood": {{"burnt": "{burnt}"}}}}}}"#);
    elements_file(&mut w, &tags("wood", "wood", "kept"));
    cube(&mut w, "oak", Vec3::new(1.0, 0.4, 0.0), 0.8, &["tree"], None);
    cube(&mut w, "hedge", Vec3::new(-30.0, 0.4, 0.0), 0.8, &["hedge"], None);
    // Below the hedge, two levels down, a nest inside bob's region.
    child(&mut w, "twig", "/hedge", Vec3::new(1.0, 0.0, 0.0), &[]);
    // (Local to parents scaled 0.8: the nest stands at about (0, 1.4, 0.6) in the world.)
    let nest = child(&mut w, "nest", "/hedge/twig", Vec3::new(45.6, 1.6, 1.0), &[]);
    let at = w.get(nest).unwrap().world_position();
    assert!(at.x.abs() < 1.0 && at.z.abs() < 1.0, "the nest is in bob's region: {at:?}");
    cube(&mut w, "bush", Vec3::new(30.0, 0.4, 0.0), 0.8, &["bush"], None);
    let mut h = Host::default();
    for t in 0..4 {
        step(&mut h, &w, t);
    }
    assert_eq!(h.sim().unwrap().nodes().len(), 3, "oak, hedge and bush are tracked");
    let now = std::time::Instant::now();
    let mut claims = crate::claims::Claims::default();
    let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::region(Vec3::new(-5.0, -1.0, -5.0), Vec3::new(5.0, 5.0, 5.0)).unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
    claims.take(&w, "bob", "bob", spec, now).unwrap();
    let (mallory, bob) = (crate::journal::Writer::new("mallory", Some("mallory")), crate::journal::Writer::new("bob", Some("bob")));
    // Read in steps of 1 thing, so that the walk below the hedge spans steps.
    let verdict = |who, text: &str| {
        let mut c = ClaimsCheck::start(&h, &w, 0, &claims, who, now, Some(text))?;
        let mut steps = 0;
        while !c.read(&h, &w, 1) {
            steps += 1;
            assert!(steps < 1_000);
        }
        c.verdict(&w, &claims, now).err().map(|e| (e.code, e.detail("entity_path").and_then(Json::as_str).map(str::to_owned)))
    };
    let refused = |path: &str| Some(("claimed", Some(path.to_owned())));
    assert_eq!(verdict(mallory, &tags("wood", "wood", "gone")), refused("/oak"), "fire would newly take the oak in bob's region");
    assert_eq!(verdict(mallory, &tags("grass", "wood", "kept")), refused("/hedge/twig/nest"), "fire taking the hedge would take the nest in bob's region");
    assert_eq!(verdict(mallory, &tags("wood", "grass", "kept")), None, "the bush is outside the region and has nothing below it");
    assert_eq!(verdict(bob, &tags("grass", "wood", "gone")), None, "the holder may");
    assert_eq!(h.check_file_claims(&w, &claims, mallory, now, &tags("grass", "wood", "kept")).err().map(|e| e.code), Some("claimed"), "the check made at once says the same");
}

/// M6 of stage 6's second review: the claims check reads in steps, and what changed between two
/// steps is decided again as the step job decides it (each changed id), so the verdict is of the
/// world as it is at the last step: a claimed thing untagged mid-read is let go, one tagged
/// mid-read is refused. Each step reads its slice.
#[test]
fn a_claims_check_in_steps_decides_the_world_as_it_is_at_its_last_step() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1}"#);
    cube(&mut w, "bobs", Vec3::ZERO, 0.1, &[], None);
    let oak = child(&mut w, "oak", "/bobs", Vec3::new(1.0, 0.4, 0.0), &["tree"]);
    let elm = child(&mut w, "elm", "/bobs", Vec3::new(2.0, 0.4, 0.0), &[]);
    for i in 0..9_000 {
        cube(&mut w, &format!("t{i}"), Vec3::new((i % 100) as f32 * 1.5, 0.4, 10.0 + (i / 100) as f32 * 1.5), 0.8, &["tree"], None);
    }
    let mut h = Host::default();
    let mut t = 0;
    while t < 4 || h.walking(&w, 0).is_some() {
        step(&mut h, &w, t);
        t += 1;
    }
    let now = std::time::Instant::now();
    let mut claims = crate::claims::Claims::default();
    bobs_claim(&w, &mut claims, "/bobs", now);
    let mallory = crate::journal::Writer::new("mallory", Some("mallory"));
    let file = r#"{"elements": 1, "tags": {"tree": "wood"}}"#;
    for (untag, tag) in [(true, false), (false, true), (false, false)] {
        let mut w = w.clone();
        let mut check = ClaimsCheck::start(&h, &w, 0, &claims, mallory, now, Some(file)).expect("a claim stops mallory");
        let epoch = w.draw_epoch();
        assert!(!check.read(&h, &w, CLAIM_READS_PER_STEP), "9,001 tagged things are more than a step");
        assert_eq!(check.reads, CLAIM_READS_PER_STEP);
        let set = |w: &mut World, id: u64, tags: &[&str]| {
            let u = UpdateSpec { tags: Some(tags.iter().map(|t| (*t).to_owned()).collect()), ..UpdateSpec::default() };
            w.update(&EntityKey::Id(id), u, "bob").unwrap();
        };
        if untag {
            set(&mut w, oak, &[]);
        }
        if tag {
            set(&mut w, elm, &["tree"]);
        }
        let changed: Vec<u64> = w.draw_changes_since(epoch).expect("the record says").collect();
        for id in changed {
            check.decide(&w, id);
        }
        let mut steps = 1;
        while !check.read(&h, &w, CLAIM_READS_PER_STEP) {
            steps += 1;
        }
        assert!(steps >= 4, "{steps} steps");
        let verdict = check.verdict(&w, &claims, now);
        let said = |v: &Result<(), WorldError>| v.as_ref().err().map(|e| (e.code, e.detail("entity_path").and_then(Json::as_str).map(str::to_owned), e.detail("count").and_then(Json::as_u64)));
        let want = match (untag, tag) {
            (true, _) => None,
            (false, true) => Some(("claimed", Some("/bobs/oak".to_owned()), Some(2))),
            (false, false) => Some(("claimed", Some("/bobs/oak".to_owned()), Some(1))),
        };
        assert_eq!(said(&verdict), want, "untag {untag}, tag {tag}");
    }
}

/// Deleting `elements.json` reverts Elementa to [`Config::default`], where `wood` burns to `gone`:
/// a non-lead agent cannot delete `elements.json` when doing so would newly let fire destroy or
/// alter another agent's claimed entity.
#[test]
fn deleting_elements_json_reverts_to_default_config_and_is_refused_against_claims() {
    let mut w = World::default();
    elements_file(&mut w, r#"{"elements": 1, "materials": {"wood": {"burnt": "kept"}}}"#);
    cube(&mut w, "bobs", Vec3::ZERO, 0.1, &[], None);
    let oak = child(&mut w, "oak", "/bobs", Vec3::new(1.0, 0.4, 0.0), &[]);
    w.update(&EntityKey::Id(oak), UpdateSpec { props: Some(Json::obj([(PROP, Json::from("wood"))])), ..UpdateSpec::default() }, "bob").unwrap();
    let mut h = Host::default();
    for t in 0..4 {
        step(&mut h, &w, t);
    }
    assert_eq!(h.sim().unwrap().nodes().len(), 1, "oak is tracked as wood");
    let now = std::time::Instant::now();
    let mut claims = crate::claims::Claims::default();
    bobs_claim(&w, &mut claims, "/bobs", now);
    let mallory = crate::journal::Writer::new("mallory", Some("mallory"));
    let bob = crate::journal::Writer::new("bob", Some("bob"));
    let mut check = ClaimsCheck::start(&h, &w, 0, &claims, mallory, now, None).expect("bob's claim stops mallory's delete");
    while !check.read(&h, &w, CLAIM_READS_PER_STEP) {}
    let err = check.verdict(&w, &claims, now).expect_err("deleting elements.json would revert wood from kept to gone");
    assert_eq!(err.code, "claimed");
    assert_eq!(err.detail("entity_path").and_then(Json::as_str), Some("/bobs/oak"));
    assert!(ClaimsCheck::start(&h, &w, 0, &claims, bob, now, None).is_none(), "the holder may delete it");
}
