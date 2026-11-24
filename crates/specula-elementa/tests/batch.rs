//! What the engine's feed and its fire need of the crate in bulk: a batched removal that is the
//! same as removing one at a time (in ascending id order) and costs one pass, every node that
//! burnt out at a step (however many: the events name at most 64 of a kind), an older save's
//! layout still loading, and what fire leaves of flesh.

mod common;

use common::{forest, forest_centre, mat, sim};
use specula_core::bytes::{ByteReader, ByteWriter};
use specula_core::math::Vec3;
use specula_elementa::config::{default_burnt, Burnt};
use specula_elementa::sim::MAX_EVENTS_PER_KIND;
use specula_elementa::{Act, ActKind, Config, Elementa, EventKind, NodeDesc, Phase, Target};

fn lit_forest(work: u32) -> Elementa {
    let json = format!(r#"{{"elements": 1, "limits": {{"nodes": 8192, "burning": 2048, "work": {work}}}}}"#);
    let mut e = sim(&json, 5);
    e.add_many(&forest(&e, 4000, 1)).unwrap();
    e.act(Act { kind: ActKind::Ignite, target: Target::Sphere { at: forest_centre(4000), radius: 8.0 }, amount: 1.0 }).unwrap();
    e
}

#[test]
fn a_batched_removal_is_the_same_as_removing_one_at_a_time_and_costs_one_pass() {
    // A tight work limit, so that the removal comes while a query is cut part-way (the cut
    // lists are in use), and a roomy one.
    for work in [1024u32, 262_144] {
        let mut a = lit_forest(work);
        let mut cut_seen = false;
        for t in 0..400u32 {
            let r = *a.step();
            a.take_events();
            if r.spread && (t % 20 == 0 || (a.cursor().is_mid() && !cut_seen)) {
                cut_seen |= a.cursor().is_mid();
                let mut b = a.clone();
                // Every seventh node, the cut node among them when there is one, given unsorted
                // with a repeat and an id nobody holds.
                let mut ids: Vec<u64> = a.nodes().iter().map(|n| n.id).filter(|id| id % 7 == u64::from(t) % 7).collect();
                if a.cursor().is_mid() {
                    ids.push(a.cursor().id);
                }
                ids.reverse();
                ids.push(ids[0]);
                ids.push(9_999_999);
                let mut sorted = ids.clone();
                sorted.sort_unstable();
                sorted.dedup();
                let n = a.nodes().len() as u64;
                for id in &sorted {
                    a.remove(*id);
                }
                let gone = b.remove_many(&ids);
                assert_eq!(gone as usize, sorted.len() - 1, "the repeat and the stranger are left alone");
                assert_eq!(a.hash(), b.hash(), "work {work}, tick {t}: the batch is the singles");
                assert_eq!(a.cursor(), b.cursor());
                // The batch's cost: one pass, never the singles' shifting.
                let r = *b.step();
                assert!(r.calls_ops <= Elementa::remove_many_ops(n, ids.len() as u64), "work {work}: {} over the batch's bound", r.calls_ops);
                let worst = b.config().worst_case();
                assert!(r.ops() + r.calls_ops <= worst.tick_ops(0, 0, 1), "a tick with one batch is within the worst case");
                a.step();
                assert_eq!(a.hash(), b.hash(), "work {work}, tick {t}: and the steps after it");
            }
        }
        if work == 1024 {
            assert!(cut_seen, "the tight work limit cut a query at a removal");
        }
    }
}

#[test]
fn a_removal_of_thousands_is_linear() {
    // 8,000 nodes removed in one batch: what was quadratic (each single remove shifting the
    // list) is counted as one pass plus a few searches each.
    let mut e = sim(r#"{"elements": 1, "limits": {"nodes": 8192}}"#, 1);
    e.add_many(&forest(&e, 8000, 1)).unwrap();
    e.step();
    let ids: Vec<u64> = e.nodes().iter().map(|n| n.id).collect();
    assert_eq!(e.remove_many(&ids), 8000);
    assert!(e.nodes().is_empty());
    let r = *e.step();
    // With no query cut, a search each and one pass: 8,000 + 8,000 x 14.
    assert_eq!(r.calls_ops, 8000 + 8000 * 14);
    assert!(r.calls_ops <= Elementa::remove_many_ops(8000, 8000));
    // Against 8,000 single removes, the shifting is gone: 7,999 passes over the list fewer.
    assert_eq!(8000 * Elementa::call_ops(8000) - Elementa::remove_many_ops(8000, 8000), 7999 * 8000);
}

#[test]
fn every_node_that_burnt_out_at_a_step_is_listed_however_many() {
    let mut e = sim(r#"{"elements": 1, "limits": {"nodes": 1024, "burning": 1024}}"#, 2);
    let grass = mat(&e, "grass");
    for i in 0..200u64 {
        e.add(NodeDesc::new(10 + i, grass, Vec3::new((i % 20) as f32 * 3.0, 0.2, (i / 20) as f32 * 3.0), Vec3::new(0.3, 0.2, 0.3)).fuel(0.05).heat(1.0)).unwrap();
    }
    let mut all = Vec::new();
    let mut named = 0usize;
    for _ in 0..60 {
        let r = *e.step();
        let now: Vec<u64> = e.burnt_now().collect();
        if !r.spread {
            assert!(now.is_empty(), "no step, nothing burnt out");
        }
        let ev = e.take_events();
        named += ev.list.iter().filter(|x| x.kind == EventKind::Burnt).count();
        assert_eq!(now.len() as u64, ev.count(EventKind::Burnt), "listed and counted agree");
        all.extend(now);
    }
    assert_eq!(all.len(), 200, "every one, though the events named only {named}");
    assert!(named <= 2 * MAX_EVENTS_PER_KIND && named < 200);
    let mut sorted = all.clone();
    sorted.sort_unstable();
    assert_eq!(all, sorted, "in id order (they burnt out at one step)");
    assert!(e.nodes().iter().all(|n| n.phase == Phase::Burnt));
}

/// A version 2 section rewritten as version 1 was laid out: no `burnt` byte per material.
fn as_version_1(v2: &[u8]) -> Vec<u8> {
    let mut r = ByteReader::new(v2);
    let mut w = ByteWriter::with_capacity(v2.len());
    assert_eq!(r.u32("version").unwrap(), 2);
    w.u32(1);
    let n = r.u32("materials").unwrap();
    w.u32(n);
    for _ in 0..n {
        let name = r.str("name", 64).unwrap().to_owned();
        w.str(&name);
        w.bool(r.bool("has_ignite").unwrap());
        for _ in 0..6 {
            w.f32(r.f32("f").unwrap());
        }
        w.bool(r.bool("conducts").unwrap());
        r.u8("burnt").unwrap();
        w.bool(r.bool("has_freeze").unwrap());
        for _ in 0..3 {
            w.f32(r.f32("f").unwrap());
        }
    }
    let rest = &v2[v2.len() - r.remaining()..];
    let mut out = w.into_bytes();
    out.extend_from_slice(rest);
    out
}

#[test]
fn a_version_1_section_still_loads_with_the_default_of_each_material() {
    let mut e = lit_forest(262_144);
    for _ in 0..30 {
        e.step();
    }
    let v2 = e.save();
    let v1 = as_version_1(&v2);
    let old = Elementa::load(&v1).unwrap_or_else(|err| panic!("a version 1 section is refused: {err}"));
    // Every material here is built in and at its default, so the state is the same.
    assert_eq!(old.hash(), e.hash());
    for m in &old.config().materials {
        assert_eq!(m.burnt, default_burnt(&m.name, m.ignite), "{}", m.name);
    }
    let mut bad = v2.clone();
    bad[0] = 3;
    assert_eq!(Elementa::load(&bad).unwrap_err().code, "unsupported_version");
}

#[test]
fn flesh_is_charred_by_default_and_what_burns_else_is_gone() {
    let c = Config::default();
    let of = |name: &str| c.materials[usize::from(c.material(name).unwrap())].burnt;
    assert_eq!(of("flesh"), Burnt::Charred, "a creature is the rules' to end");
    for name in ["wood", "cloth", "grass", "oil"] {
        assert_eq!(of(name), Burnt::Gone, "{name}");
    }
    for name in ["stone", "metal", "water", "ice", "snow"] {
        assert_eq!(of(name), Burnt::Kept, "{name}");
    }
    // A file may still say otherwise.
    let f = Config::parse(r#"{"elements": 1, "materials": {"flesh": {"burnt": "gone"}}}"#).unwrap();
    assert_eq!(f.materials[usize::from(f.material("flesh").unwrap())].burnt, Burnt::Gone);
}

#[test]
fn a_node_limit_alone_holds_the_burning_limit_to_it() {
    let c = Config::parse(r#"{"elements": 1, "limits": {"nodes": 6}}"#).unwrap();
    assert_eq!((c.limits.nodes, c.limits.burning), (6, 6));
    // Given, it is checked as before: never above the node limit.
    let e = Config::parse(r#"{"elements": 1, "limits": {"nodes": 6, "burning": 7}}"#).unwrap_err();
    assert_eq!(e.code, "out_of_range");
}
