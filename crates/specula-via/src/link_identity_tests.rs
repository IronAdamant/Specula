//! The link a path search chose is the link that is crossed, also where several links join the
//! same two polygons.

use crate::crowd::{AgentParams, AgentStatus, Crowd, CrowdSettings};
use crate::mesh::tests::{build_all, quad, room_config};
use crate::query::horizontal_distance;
use crate::{Filter, LinkKind, NavMesh, OffMeshLink, Source};
use specula_core::math::Vec3;
use specula_core::Json;

const JUMP_AREA: u8 = 3;
const EXT: Vec3 = Vec3::new(1.0, 2.0, 1.0);
const FROM: Vec3 = Vec3::new(-5.0, 0.0, 2.0);
const TO: Vec3 = Vec3::new(5.0, 0.0, 2.0);
const DT: f32 = 1.0 / 30.0;
const JUMP: u32 = 0;
const LADDER: u32 = 1;
/// Where they cross (both inside the tile z -0.4..4.4).
const JUMP_Z: f32 = 0.8;
const LADDER_Z: f32 = 3.2;

/// Two floors with a gap between them, and two links from one polygon to one other: a jump
/// (link 0) and a ladder (link 1).
fn two_link_mesh(jump_cost: f32, ladder_cost: f32) -> NavMesh {
    let mut m = NavMesh::new(room_config()).unwrap();
    build_all(&mut m, &[Source::new(quad(-10.0, -10.0, -1.0, 10.0, 0.0), false), Source::new(quad(1.0, -10.0, 10.0, 10.0, 0.0), false)]);
    let link = |z: f32, kind, cost, area| OffMeshLink { from: Vec3::new(-1.5, 0.0, z), to: Vec3::new(1.5, 0.0, z), kind, bidirectional: true, cost, area, radius: 0.5 };
    m.set_offmesh_links(vec![link(JUMP_Z, LinkKind::Jump, jump_cost, JUMP_AREA), link(LADDER_Z, LinkKind::Ladder, ladder_cost, 0)]);
    let (a, b) = (m.resolved_link(0).unwrap(), m.resolved_link(1).unwrap());
    assert_eq!((a.start, a.end), (b.start, b.end), "both links join the same polygons");
    m
}

fn no_jumps() -> Filter {
    Filter { exclude: 1 << JUMP_AREA, ..Filter::default() }
}

fn crowd(filter: Filter, from: Vec3, to: Vec3) -> Crowd {
    let mut c = Crowd::new(CrowdSettings::default());
    c.upsert(1, AgentParams::default(), from).unwrap();
    c.set_filter(1, filter);
    c.set_target(1, Some(to));
    c
}

/// Steps until the agent arrives; the links it crossed, in order.
fn crossed(c: &mut Crowd, m: &NavMesh) -> Vec<(u32, LinkKind)> {
    let mut out = Vec::new();
    let mut crossing = false;
    for _ in 0..600 {
        c.step(m, DT);
        let a = c.agent(1).unwrap();
        if let (Some(x), false) = (a.crossing, crossing) {
            out.push((x.link, x.kind));
        }
        crossing = a.crossing.is_some();
        if a.status == AgentStatus::Arrived {
            return out;
        }
    }
    panic!("never arrived: {:?}", c.agent(1));
}

fn assert_path_takes(m: &NavMesh, filter: &Filter, from: Vec3, to: Vec3, kind: LinkKind, z: f32) {
    let p = m.find_path_filtered(from, to, EXT, 4096, filter).unwrap();
    assert!(p.complete(), "{p:?}");
    let [(k, got)] = p.offmesh[..] else { panic!("one link: {p:?}") };
    assert_eq!(got, kind, "{p:?}");
    assert!((p.corners[k].z - z).abs() < 0.3 && (p.corners[k + 1].z - z).abs() < 0.3, "{:?}", p.corners);
}

#[test]
fn a_path_keeps_the_allowed_ladder_beside_an_excluded_jump() {
    let m = two_link_mesh(1.0, 1.0);
    assert_path_takes(&m, &no_jumps(), FROM, TO, LinkKind::Ladder, LADDER_Z);
    assert_path_takes(&m, &no_jumps(), TO, FROM, LinkKind::Ladder, LADDER_Z);
}

#[test]
fn a_path_keeps_the_cheaper_link() {
    assert_path_takes(&two_link_mesh(3.0, 1.0), &Filter::default(), FROM, TO, LinkKind::Ladder, LADDER_Z);
    assert_path_takes(&two_link_mesh(1.0, 3.0), &Filter::default(), FROM, TO, LinkKind::Jump, JUMP_Z);
}

#[test]
fn an_agent_crosses_the_link_its_path_chose() {
    let m = two_link_mesh(1.0, 1.0);
    for (from, to) in [(FROM, TO), (TO, FROM)] {
        assert_eq!(crossed(&mut crowd(no_jumps(), from, to), &m), [(LADDER, LinkKind::Ladder)]);
    }
    let costly_jump = two_link_mesh(3.0, 1.0);
    assert_eq!(crossed(&mut crowd(Filter::default(), FROM, TO), &costly_jump), [(LADDER, LinkKind::Ladder)]);
    let costly_ladder = two_link_mesh(1.0, 3.0);
    assert_eq!(crossed(&mut crowd(Filter::default(), FROM, TO), &costly_ladder), [(JUMP, LinkKind::Jump)]);
}

#[test]
fn a_restored_agent_crosses_the_same_link() {
    let m = two_link_mesh(1.0, 1.0);
    let mut a = crowd(no_jumps(), FROM, TO);
    for _ in 0..20 {
        a.step(&m, DT);
    }
    assert!(a.agent(1).unwrap().crossing.is_none() && a.agent(1).unwrap().repaths == 1, "saved on the way to the link");
    let mut b = Crowd::new(CrowdSettings::default());
    b.restore(&Json::parse(&a.save().to_string()).unwrap()).unwrap();
    assert_eq!(a.hash(), b.hash());
    let mut ladder = false;
    for _ in 0..400 {
        a.step(&m, DT);
        b.step(&m, DT);
        assert_eq!(a.hash(), b.hash());
        assert_eq!(a.agent(1), b.agent(1));
        if let Some(x) = b.agent(1).unwrap().crossing {
            assert_eq!(x.link, LADDER);
            ladder = true;
        }
    }
    assert!(ladder && b.agent(1).unwrap().status == AgentStatus::Arrived);
}

/// Removes the saved link list (`links`: none, as saves had before it) or replaces it.
fn with_links(saved: &Json, links: Option<Json>) -> Json {
    let mut saved = saved.clone();
    let Some(Json::Arr(mut agents)) = saved.get("agents").cloned() else { panic!("agents") };
    let Some(Json::Obj(fields)) = agents[0].get("agent").cloned() else { panic!("agent") };
    let mut agent = Json::Obj(fields.into_iter().filter(|(k, _)| k != "links").collect());
    if let Some(l) = links {
        agent.set("links", l);
    }
    agents[0].set("agent", agent);
    saved.set("agents", Json::Arr(agents));
    saved
}

#[test]
fn a_save_from_before_links_were_kept_still_avoids_the_excluded_jump() {
    let m = two_link_mesh(1.0, 1.0);
    let mut a = crowd(no_jumps(), FROM, TO);
    for _ in 0..20 {
        a.step(&m, DT);
    }
    let mut b = Crowd::new(CrowdSettings::default());
    b.restore(&with_links(&a.save(), None)).unwrap();
    assert_eq!(crossed(&mut b, &m), [(LADDER, LinkKind::Ladder)]);
}

#[test]
fn a_damaged_link_list_is_refused() {
    let m = two_link_mesh(1.0, 1.0);
    let mut a = crowd(no_jumps(), FROM, TO);
    a.step(&m, DT);
    let saved = a.save();
    for bad in [Json::arr([Json::from(1u64)]), Json::from(3u64), Json::arr([Json::from("ladder")])] {
        let mut b = Crowd::new(CrowdSettings::default());
        assert!(b.restore(&with_links(&saved, Some(bad.clone()))).is_err(), "{bad:?}");
    }
}

#[test]
fn an_agent_never_takes_off_across_a_link_excluded_since_its_search() {
    let m = two_link_mesh(1.0, 3.0);
    let mut c = crowd(Filter::default(), FROM, TO);
    c.step(&m, DT);
    // The new search waits for its budget while the agent walks up to the jump it had chosen.
    c.settings.repaths_per_step = 0;
    c.set_filter(1, no_jumps());
    for _ in 0..200 {
        c.step(&m, DT);
        assert!(c.agent(1).unwrap().crossing.is_none());
    }
    assert!(horizontal_distance(c.agent(1).unwrap().pos, Vec3::new(-1.5, 0.0, JUMP_Z)) < 0.5, "it waits at the take-off");
    c.settings.repaths_per_step = 32;
    assert_eq!(crossed(&mut c, &m), [(LADDER, LinkKind::Ladder)]);
}

#[test]
fn a_link_chosen_between_neighbours_is_crossed_not_walked_around() {
    let mut m = NavMesh::new(room_config()).unwrap();
    build_all(&mut m, &[Source::new(quad(-10.0, -10.0, 10.0, 10.0, 0.0), false)]);
    m.set_offmesh_links(vec![OffMeshLink { from: Vec3::new(-4.0, 0.0, 2.0), to: Vec3::new(4.0, 0.0, 2.0), kind: LinkKind::Jump, bidirectional: false, cost: 0.1, area: 0, radius: 0.5 }]);
    let r = m.resolved_link(0).unwrap();
    assert!(m.portal_between(r.start, r.end).is_some(), "the two polygons also touch");
    assert_path_takes(&m, &Filter::default(), FROM, TO, LinkKind::Jump, 2.0);
    assert_eq!(crossed(&mut crowd(Filter::default(), FROM, TO), &m), [(0, LinkKind::Jump)]);
    // Back again there is only the floor.
    assert_eq!(crossed(&mut crowd(Filter::default(), TO, FROM), &m), []);
}
