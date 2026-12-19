//! Game rules, tested through the public API with small custom waves.

use std::sync::Arc;

use sepulcra::content::{Content, ENEMIES_JSON, SLAB_01_JSON, STONES_JSON};
use sepulcra::sim::{DustSource, Event, Motion, Outcome, Rejection, State};
use sepulcra::{CellId, Command, Face};

/// The default slab, stones and enemies, with one custom wave after a 1 s build time.
fn one_wave(groups: &str, enemies: &str) -> Arc<Content> {
    let waves = format!(r#"{{"start_dust": 2000, "tombstones": 10, "build_time_s": 1, "waves": [{{"duration_s": 600, "groups": [{groups}]}}]}}"#);
    Arc::new(Content::from_texts(SLAB_01_JSON, STONES_JSON, enemies, &waves).expect("test content"))
}

fn cell(c: &Content, s: &str) -> CellId {
    c.map.cell_ref(s).unwrap_or_else(|| panic!("no cell {s}"))
}

fn apply(state: &mut State, cmd: Command) {
    let mut ev = Vec::new();
    state.apply(&cmd, &mut ev).unwrap_or_else(|r| panic!("{cmd:?} refused: {r}"));
}

/// Steps without commands until `stop` returns true or `max` ticks pass. Returns all events.
fn run_for(state: &mut State, max: u32, mut stop: impl FnMut(&State, &[Event]) -> bool) -> Vec<Event> {
    let mut all = Vec::new();
    for _ in 0..max {
        let ev = state.step(&[]);
        let done = stop(state, &ev);
        all.extend(ev);
        if done || state.outcome() != Outcome::Running {
            break;
        }
    }
    all
}

fn leaked(ev: &[Event]) -> usize {
    ev.iter().filter(|e| matches!(e, Event::TombstonesLost { .. })).count()
}

fn no_enemy_on_a_wall(s: &State) {
    for e in s.enemies() {
        if let Some(c) = e.cell() {
            assert!(s.wall(c).is_none(), "enemy {} stands on a wall at {}", e.id, s.content().map.cell_name(c));
        }
    }
}

const GATES: [&str; 4] = ["top:10,7", "top:12,10", "top:9,12", "top:7,9"];

#[test]
fn an_open_route_is_always_taken_however_long() {
    let c = one_wave(r#"{"enemy": "runner", "count": 1, "from": "gorge_east"}"#, ENEMIES_JSON);
    let mut base = State::new(c.clone(), 1);
    run_for(&mut base, 3000, |_, ev| leaked(ev) > 0);
    let direct = base.tick();

    let mut s = State::new(c.clone(), 1);
    for g in &GATES[..3] {
        apply(&mut s, Command::PlaceWall { cell: cell(&c, g) });
    }
    let ev = run_for(&mut s, 3000, |s, ev| {
        no_enemy_on_a_wall(s);
        leaked(ev) > 0
    });
    assert_eq!(leaked(&ev), 1, "the runner walked round to the open west gate");
    assert!(!ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })), "no wall is attacked while a route is open");
    assert!(s.walls().all(|(_, w)| w.hp == w.max_hp));
    assert!(s.tick() > direct + 60, "the long way round: {} vs {direct} ticks", s.tick());
}

#[test]
fn a_wall_placed_mid_run_reroutes_and_cannot_land_on_an_enemy() {
    let c = one_wave(r#"{"enemy": "runner", "count": 1, "from": "gorge_mid"}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    let at = |s: &State| s.enemies().first().and_then(|e| e.cell());
    run_for(&mut s, 600, |s, _| at(s) == Some(cell(&c, "top:9,17")));
    let here = at(&s).expect("runner on the connector");
    let mut ev = Vec::new();
    let id = s.enemies()[0].id;
    assert_eq!(s.apply(&Command::PlaceWall { cell: here }, &mut ev), Err(Rejection::EnemyInTheWay { enemy: id }));
    apply(&mut s, Command::PlaceWall { cell: cell(&c, "top:9,14") });
    let wall = cell(&c, "top:9,14");
    let ev = run_for(&mut s, 3000, |s, ev| {
        no_enemy_on_a_wall(s);
        for e in s.enemies() {
            if let Motion::Ground { to, .. } = e.motion {
                assert_ne!(to, wall, "walked into the new wall");
            }
        }
        leaked(ev) > 0
    });
    assert_eq!(leaked(&ev), 1);
    assert!(!ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })));
}

#[test]
fn a_full_block_makes_enemies_break_the_wall_on_the_shortest_route() {
    let c = one_wave(r#"{"enemy": "shambler", "count": 1, "from": "gorge_mid"}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    for g in GATES {
        apply(&mut s, Command::PlaceWall { cell: cell(&c, g) });
    }
    let south = cell(&c, "top:9,12");
    let ev = run_for(&mut s, 5000, |s, ev| {
        no_enemy_on_a_wall(s);
        leaked(ev) > 0
    });
    let attacked: Vec<CellId> = ev.iter().filter_map(|e| if let Event::AttackingWall { wall, .. } = e { Some(*wall) } else { None }).collect();
    assert_eq!(attacked, vec![south], "the central lane leads straight to the south gate");
    assert!(ev.contains(&Event::WallBroken { cell: south }));
    let marks: Vec<i32> = ev
        .iter()
        .filter_map(|e| if let Event::WallDamaged { cell, hp, max_hp } = e { (*cell == south).then_some(hp * 100 / max_hp) } else { None })
        .collect();
    assert_eq!(marks.len(), 3, "reported at 75, 50 and 25 %: {marks:?}");
    assert!(marks[0] <= 75 && marks[0] > 70 && marks[1] <= 50 && marks[2] <= 25, "{marks:?}");
    assert_eq!(leaked(&ev), 1, "through the breach");
    assert_eq!(s.walls().count(), 3, "the other walls stand untouched");
    assert!(s.walls().all(|(_, w)| w.hp == w.max_hp));
}

#[test]
fn opening_a_route_stops_the_attack() {
    let c = one_wave(r#"{"enemy": "shambler", "count": 1, "from": "gorge_mid"}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    for g in GATES {
        apply(&mut s, Command::PlaceWall { cell: cell(&c, g) });
    }
    run_for(&mut s, 3000, |_, ev| ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })));
    let south = cell(&c, "top:9,12");
    assert_eq!(s.enemies()[0].attacking, Some(south));
    apply(&mut s, Command::RemoveWall { cell: cell(&c, "top:10,7") });
    s.step(&[]);
    let hp = s.wall(south).unwrap().hp;
    assert_eq!(s.enemies()[0].attacking, None, "an open route exists again");
    let ev = run_for(&mut s, 5000, |_, ev| leaked(ev) > 0);
    assert_eq!(s.wall(south).unwrap().hp, hp, "no more damage to the south gate");
    assert_eq!(leaked(&ev), 1, "round to the reopened north gate");
}

#[test]
fn runners_leap_cracked_ledges_by_seeded_chance() {
    let sure = ENEMIES_JSON.replace("\"chance\": 0.4", "\"chance\": 1.0");
    let never = ENEMIES_JSON.replace("\"chance\": 0.4", "\"chance\": 0.0");
    let jumps = |enemies: &str, count: u32, seed: u64| {
        let c = one_wave(&format!(r#"{{"enemy": "runner", "count": {count}, "from": "gorge_west", "every_s": 0.5}}"#), enemies);
        let mut s = State::new(c.clone(), seed);
        // Close the connector east of the west gorge, so runners climb the west lane.
        apply(&mut s, Command::PlaceWall { cell: cell(&c, "top:5,17") });
        let ev = run_for(&mut s, 5000, |s, _| s.wave_stats()[0].cleared_at.is_some());
        let leaps: Vec<(CellId, CellId)> = ev.iter().filter_map(|e| if let Event::Jumped { from, to, .. } = e { Some((*from, *to)) } else { None }).collect();
        (c, leaps)
    };
    let (c, leaps) = jumps(&sure, 1, 1);
    assert_eq!(leaps, vec![(cell(&c, "top:4,13"), cell(&c, "top:4,11"))]);
    assert!(jumps(&never, 5, 1).1.is_empty());
    let n = jumps(ENEMIES_JSON, 30, 7).1.len();
    assert!((5..=20).contains(&n), "about 40% of 30 runners jump: {n}");
    assert_eq!(n, jumps(ENEMIES_JSON, 30, 7).1.len(), "same seed, same leaps");
}

/// Review finding: a runner sealed in a lane whose only way out is a cracked ledge has an open
/// route (the leap), so the owner's rule says it must take it, on every seed, without
/// attacking a wall. Walkers that can't leap must break a wall instead.
#[test]
fn a_leap_that_is_the_only_open_route_is_always_taken() {
    let sealed = |enemies: &str, seed: u64| {
        let c = one_wave(r#"{"enemy": "runner", "count": 1, "from": "gorge_west"}"#, enemies);
        let mut s = State::new(c.clone(), seed);
        apply(&mut s, Command::PlaceWall { cell: cell(&c, "top:5,17") });
        apply(&mut s, Command::PlaceWall { cell: cell(&c, "top:5,13") });
        let ev = run_for(&mut s, 5000, |s, ev| {
            no_enemy_on_a_wall(s);
            leaked(ev) > 0
        });
        (c, s, ev)
    };
    for seed in 1..=50 {
        let (c, s, ev) = sealed(ENEMIES_JSON, seed);
        let leaps: Vec<&Event> = ev.iter().filter(|e| matches!(e, Event::Jumped { .. })).collect();
        assert_eq!(leaps.len(), 1, "seed {seed}");
        assert!(matches!(leaps[0], Event::Jumped { from, to, .. } if *from == cell(&c, "top:4,13") && *to == cell(&c, "top:4,11")));
        assert!(!ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })), "seed {seed}: attacked a wall with a leap open");
        assert_eq!(leaked(&ev), 1, "seed {seed}");
        assert!(s.walls().all(|(_, w)| w.hp == w.max_hp));
    }
    // Leaping is a capability (the `jump` object), not the roll: a runner that never takes a
    // ledge by chance still leaps when the ledge is its only open route.
    let no_roll = ENEMIES_JSON.replace("\"chance\": 0.4", "\"chance\": 0.0");
    let (_, _, ev) = sealed(&no_roll, 1);
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::Jumped { .. })).count(), 1);
    assert!(!ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })));
    // A runner that can't leap at all has no open route: it breaks a wall.
    let cant = ENEMIES_JSON.replace("\"jump\": { \"chance\": 0.4, \"max_detour_m\": 4.0 },", "");
    assert_ne!(cant, ENEMIES_JSON);
    let (_, _, ev) = sealed(&cant, 1);
    assert!(ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })));
    assert!(!ev.iter().any(|e| matches!(e, Event::Jumped { .. })));
}

#[test]
fn flyers_ignore_walls_and_only_sky_obelisks_hit_them() {
    let c = one_wave(r#"{"enemy": "wraith", "count": 3, "from": "air", "every_s": 2}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 3);
    for g in GATES {
        apply(&mut s, Command::PlaceWall { cell: cell(&c, g) });
    }
    let warding = c.stone_kind("warding").unwrap();
    for at in ["top:12,9", "top:7,8", "top:8,12", "top:11,7"] {
        apply(&mut s, Command::PlaceStone { cell: cell(&c, at), stone: warding });
    }
    let ev = run_for(&mut s, 5000, |s, _| s.wave_stats()[0].cleared_at.is_some());
    assert_eq!(leaked(&ev), 3, "walls don't stop flyers");
    assert!(!ev.iter().any(|e| matches!(e, Event::Shot { .. })), "warding stones can't target the air");
    assert!(!ev.iter().any(|e| matches!(e, Event::AttackingWall { .. })));

    let mut s = State::new(c.clone(), 3);
    let obelisk = c.stone_kind("sky_obelisk").unwrap();
    for at in ["top:12,11", "top:7,7", "top:11,7", "top:8,12"] {
        apply(&mut s, Command::PlaceStone { cell: cell(&c, at), stone: obelisk });
    }
    let ev = run_for(&mut s, 5000, |s, _| s.wave_stats()[0].cleared_at.is_some());
    assert!(ev.iter().any(|e| matches!(e, Event::Shot { .. })));
    assert!(ev.iter().filter(|e| matches!(e, Event::Died { .. })).count() >= 2, "four obelisks shoot down most wraiths");
}

#[test]
fn climbers_scale_the_cliff_and_cross_the_rim() {
    let c = one_wave(r#"{"enemy": "shambler", "count": 1, "from": "cliff_north_west"}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    let mut faces = Vec::new();
    let ev = run_for(&mut s, 6000, |s, ev| {
        if let Some(f) = s.enemies().first().and_then(|e| e.face(s.content())) {
            if faces.last() != Some(&f) {
                faces.push(f);
            }
        }
        leaked(ev) > 0
    });
    assert_eq!(faces, vec![Face::North, Face::Top]);
    assert_eq!(leaked(&ev), 1);
    // 15 m at 60 % of 0.8 m/s, then about 28 m on top at 0.8 m/s: roughly 66 s.
    let secs = s.tick() / sepulcra::TICK_HZ;
    assert!((55..80).contains(&secs), "{secs} s");
}

#[test]
fn economy_costs_refunds_and_rejections() {
    let c = Arc::new(Content::builtin());
    let mut s = State::new(c.clone(), 1);
    let warding = c.stone_kind("warding").unwrap();
    let frag = cell(&c, "top:12,9");
    let mut ev = Vec::new();
    assert_eq!(s.dust(), 150);
    apply(&mut s, Command::PlaceStone { cell: frag, stone: warding });
    assert_eq!(s.dust(), 100);
    apply(&mut s, Command::Upgrade { cell: frag });
    assert_eq!((s.dust(), s.stone(frag).unwrap().tier, s.stone(frag).unwrap().invested), (40, 1, 110));
    assert_eq!(s.apply(&Command::Upgrade { cell: frag }, &mut ev), Err(Rejection::NotEnoughDust { need: 90, have: 40 }));
    assert_eq!(s.apply(&Command::PlaceStone { cell: frag, stone: warding }, &mut ev), Err(Rejection::Occupied));
    assert_eq!(s.apply(&Command::PlaceStone { cell: cell(&c, "top:9,14"), stone: warding }, &mut ev), Err(Rejection::NotBuildable));
    assert_eq!(s.apply(&Command::PlaceStone { cell: cell(&c, "top:9,9"), stone: warding }, &mut ev), Err(Rejection::NotBuildable));
    assert_eq!(s.apply(&Command::PlaceStone { cell: frag, stone: sepulcra::StoneKind(99) }, &mut ev), Err(Rejection::UnknownStone));
    assert_eq!(s.apply(&Command::Sell { cell: cell(&c, "top:12,8") }, &mut ev), Err(Rejection::NoStone));
    assert_eq!(s.apply(&Command::Sell { cell: CellId(60_000) }, &mut ev), Err(Rejection::UnknownCell));
    ev.clear();
    apply(&mut s, Command::Sell { cell: frag });
    assert_eq!(s.dust(), 40 + 77, "70 % of 110");
    assert!(s.stone(frag).is_none());

    // Walls: top-face lanes only.
    for not_lane in ["top:12,9", "top:9,9", "top:9,19", "north:4,3"] {
        assert_eq!(s.apply(&Command::PlaceWall { cell: cell(&c, not_lane) }, &mut ev), Err(Rejection::NotWallable), "{not_lane}");
    }
    let lane = cell(&c, "top:9,14");
    apply(&mut s, Command::PlaceWall { cell: lane });
    assert_eq!(s.dust(), 117 - 15);
    assert_eq!(s.apply(&Command::PlaceWall { cell: lane }, &mut ev), Err(Rejection::WallExists));
    apply(&mut s, Command::RemoveWall { cell: lane });
    assert_eq!(s.dust(), 102 + 10, "70 % of 15, rounded down");
    assert_eq!(s.apply(&Command::RemoveWall { cell: lane }, &mut ev), Err(Rejection::NoWall));

    // Tier III is the top.
    let mut rich = State::new(Arc::new(Content::from_texts(SLAB_01_JSON, STONES_JSON, ENEMIES_JSON, &sepulcra::content::WAVES_JSON.replace("\"start_dust\": 150", "\"start_dust\": 1000")).unwrap()), 1);
    apply(&mut rich, Command::PlaceStone { cell: frag, stone: warding });
    apply(&mut rich, Command::Upgrade { cell: frag });
    apply(&mut rich, Command::Upgrade { cell: frag });
    assert_eq!(rich.apply(&Command::Upgrade { cell: frag }, &mut ev), Err(Rejection::MaxTier));
    assert_eq!(rich.dust(), 1000 - 50 - 60 - 90);
}

#[test]
fn calling_a_wave_early_pays_for_the_time_left() {
    let c = Arc::new(Content::builtin());
    let mut s = State::new(c.clone(), 1);
    for _ in 0..300 {
        s.step(&[]);
    }
    let ev = s.step(&[Command::CallWave]);
    // 20 s of build time left at 0.5 dust/s; wave 1 has no income.
    assert!(ev.contains(&Event::DustGained { amount: 10, source: DustSource::EarlyCall }), "{ev:?}");
    assert!(ev.contains(&Event::WaveStarted { wave: 1, early: true }));
    assert_eq!(s.dust(), 160);
    assert_eq!(s.next_wave_tick(), Some(300 + 55 * 30));
    for w in 2..=10 {
        let ev = s.step(&[Command::CallWave]);
        assert!(ev.contains(&Event::WaveStarted { wave: w, early: true }));
    }
    assert_eq!(s.next_wave_tick(), None);
    let ev = s.step(&[Command::CallWave]);
    assert!(ev.contains(&Event::Rejected { index: 0, reason: Rejection::NoMoreWaves }));
}

#[test]
fn kills_pay_dust_in_the_enemys_range() {
    let c = Arc::new(Content::builtin());
    let script = sepulcra::Script::parse(include_str!("../data/layouts/centre.json"), &c, "centre.json").unwrap();
    let mut kills = 0;
    sepulcra::run(c.clone(), 4, &script, Some(3), |_, ev| {
        for pair in ev.windows(2) {
            if let [Event::Died { kind, .. }, Event::DustGained { amount, source: DustSource::Kill }] = pair {
                let (lo, hi) = c.enemy(*kind).dust;
                assert!((lo..=hi).contains(amount), "{amount} not in {lo}..={hi}");
                kills += 1;
            }
        }
    });
    assert!(kills > 20, "{kills}");
}

#[test]
fn the_colossus_summons_shamblers() {
    let c = one_wave(r#"{"enemy": "colossus", "count": 1, "from": "gorge_mid"}"#, ENEMIES_JSON);
    let shambler = c.enemy_kind("shambler").unwrap();
    let mut s = State::new(c.clone(), 1);
    let ev = run_for(&mut s, 30 * 16, |_, _| false);
    let summoned = ev.iter().filter(|e| matches!(e, Event::Spawned { kind, .. } if *kind == shambler)).count();
    assert_eq!(summoned, 4, "two every 7 s");
    assert_eq!(s.wave_stats()[0].spawned, 5);
}

#[test]
fn rune_pillars_slow_and_braziers_splash() {
    let c = one_wave(r#"{"enemy": "shambler", "count": 6, "from": "gorge_mid", "every_s": 0.2}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    apply(&mut s, Command::PlaceStone { cell: cell(&c, "top:8,15"), stone: c.stone_kind("rune_pillar").unwrap() });
    apply(&mut s, Command::PlaceStone { cell: cell(&c, "top:10,15"), stone: c.stone_kind("brazier").unwrap() });
    let mut slowed = false;
    let ev = run_for(&mut s, 3000, |s, _| {
        slowed |= s.enemies().iter().any(|e| e.is_slowed(s.tick()));
        s.wave_stats()[0].cleared_at.is_some()
    });
    assert!(slowed && ev.iter().any(|e| matches!(e, Event::Pulsed { affected, .. } if *affected >= 2)));
    let explosion = ev.iter().find_map(|e| if let Event::Exploded { projectile, .. } = e { Some(*projectile) } else { None }).expect("a lob landed");
    let first_hits = ev.iter().filter(|e| matches!(e, Event::Hit { projectile, .. } if *projectile == explosion)).count();
    assert!(first_hits >= 2, "a packed group takes splash damage together: {first_hits}");
}

#[test]
fn roots_grow_from_upgraded_stones_once_nature_wakes() {
    let c = Arc::new(Content::builtin());
    let mut s = State::new(c.clone(), 1);
    let frag = cell(&c, "top:12,9");
    apply(&mut s, Command::PlaceStone { cell: frag, stone: c.stone_kind("warding").unwrap() });
    apply(&mut s, Command::Upgrade { cell: frag });
    let rooted = |s: &State| ["top:13,9", "top:12,10", "top:13,10"].iter().all(|n| s.is_rooted(cell(&c, n)));
    for _ in 0..4 {
        s.step(&[Command::CallWave]);
    }
    assert_eq!(s.wave(), 4);
    assert!(!rooted(&s), "no roots before wave 5");
    s.step(&[Command::CallWave]);
    assert!(rooted(&s), "wave 5: tier II stones root the lanes beside them");
    assert!(!s.is_rooted(cell(&c, "top:9,14")));
    apply(&mut s, Command::Sell { cell: frag });
    assert!(!rooted(&s), "selling the stone pulls its roots");
}

#[test]
fn refused_commands_change_nothing() {
    let c = Arc::new(Content::builtin());
    let mut a = State::new(c.clone(), 9);
    let mut b = a.clone();
    let bad = [
        Command::PlaceStone { cell: cell(&c, "top:9,14"), stone: c.stone_kind("warding").unwrap() },
        Command::Upgrade { cell: cell(&c, "top:12,9") },
        Command::RemoveWall { cell: cell(&c, "top:9,14") },
        Command::PlaceWall { cell: cell(&c, "top:9,9") },
    ];
    let ev = a.step(&bad);
    b.step(&[]);
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::Rejected { .. })).count(), 4);
    assert_eq!(a.hash(), b.hash());
}

#[test]
fn losing_stops_time_and_refuses_commands() {
    let c = Arc::new(Content::builtin());
    let mut s = State::new(c, 1);
    let ev = run_for(&mut s, 30 * 60 * 5, |_, _| false);
    assert_eq!(s.outcome(), Outcome::Lost);
    assert_eq!(s.tombstones(), 0);
    assert_eq!(ev.iter().filter(|e| **e == Event::Lost).count(), 1);
    let tick = s.tick();
    let hash = s.hash();
    let ev = s.step(&[Command::CallWave]);
    assert_eq!(ev, vec![Event::Rejected { index: 0, reason: Rejection::GameOver }]);
    assert_eq!((s.tick(), s.hash()), (tick, hash));
}

#[test]
fn state_ascii_draws_stones_walls_and_enemies() {
    let c = one_wave(r#"{"enemy": "runner", "count": 1, "from": "gorge_mid"}"#, ENEMIES_JSON);
    let mut s = State::new(c.clone(), 1);
    apply(&mut s, Command::PlaceStone { cell: cell(&c, "top:12,9"), stone: c.stone_kind("warding").unwrap() });
    apply(&mut s, Command::PlaceWall { cell: cell(&c, "top:13,9") });
    run_for(&mut s, 31, |_, _| false);
    let a = s.ascii();
    assert!(a.starts_with("tick 31 (1s)  wave 1/1  dust"), "{a}");
    assert!(a.lines().any(|l| l == " 9  ------ ######..GGGGW=###### ------"), "{a}");
    assert!(a.lines().any(|l| l == "19  ------ x###S####r#####S##xx ------"), "{a}");
    // Map 1's big props show as % where they block building; dressing doesn't show.
    assert!(a.lines().any(|l| l == " 0  ------ xx##.%%%#%%%%%%.###x ------"), "{a}");
    assert!(a.lines().any(|l| l == "15  ------ ####.####.#%%%#.#### ------"), "{a}");
    assert!(a.contains("props: % a prop that blocks building"), "{a}");
}

/// The owner's rule (2026-11-06), as map data: big props block building on every cell they
/// cover, with the prop named in the refusal; small dressing doesn't. Refusals change nothing.
#[test]
fn big_props_block_building_and_dressing_does_not() {
    let c = Arc::new(Content::builtin());
    let map = &c.map;
    assert_eq!(map.props.len(), 33, "map 1 has the 33 approved props");
    let warding = c.stone_kind("warding").unwrap();
    let mut blocked = 0;
    for (i, p) in map.props.iter().enumerate() {
        for &at in &p.cells {
            let mut s = State::new(c.clone(), 3);
            let before = s.hash();
            let mut ev = Vec::new();
            let r = s.apply(&Command::PlaceStone { cell: at, stone: warding }, &mut ev);
            if p.blocks_build {
                blocked += 1;
                // The first blocking prop on the cell is named (pediment and column share one).
                let first = map.blocking_prop(at).expect("a blocking cell");
                assert!(map.props[usize::from(first)].blocks_build && map.props[usize::from(first)].cells.contains(&at));
                assert!(first as usize <= i, "{}: the lowest-index blocker is named", p.name);
                assert_eq!(r, Err(Rejection::PropBlocks { prop: first }), "{} at {}", p.name, map.cell_name(at));
                assert_eq!(r.unwrap_err().code(), "prop_blocks");
                assert_eq!(s.hash(), before, "a refusal changes nothing");
                assert_eq!(s.check(&Command::PlaceStone { cell: at, stone: warding }), r, "check agrees with apply");
            } else if map.blocking_prop(at).is_none() {
                assert_eq!(r, Ok(()), "{} at {}: dressing doesn't block", p.name, map.cell_name(at));
                assert!(s.stone(at).is_some());
            }
        }
    }
    assert!(blocked >= 30, "the big pieces cover {blocked} cells");
    // Cells next to the props are free, and walls (lanes) are never affected.
    let mut s = State::new(c.clone(), 3);
    let mut ev = Vec::new();
    assert_eq!(s.apply(&Command::PlaceStone { cell: cell(&c, "top:8,0"), stone: warding }, &mut ev), Ok(()));
    assert_eq!(s.apply(&Command::PlaceWall { cell: cell(&c, "top:13,14") }, &mut ev), Ok(()), "the lane beside the broken fence takes a wall");
    // Every prop stands on fragments: no lane, spawn or graveyard cell, so no path changes.
    for p in &map.props {
        for &at in &p.cells {
            assert_eq!(map.cell(at).kind, sepulcra::CellKind::Fragment, "{}", p.name);
        }
    }
}

/// Props that cover a lane, a cell twice, or say nothing about building are refused as data
/// errors that name the field.
#[test]
fn prop_data_errors_name_the_field() {
    use sepulcra::ErrorCode;
    use sepulcra::ErrorCode::*;
    let ok = r#"{ "name": "statue_angel", "what": "a grave angel", "at": [-3.6, -15.0], "yaw": 15, "blocks_build": true, "cells": ["top:7,2", "top:8,2"] }"#;
    assert!(SLAB_01_JSON.contains(ok));
    let cases: [(&str, &str, ErrorCode); 10] = [
        (r#""blocks_build": true, "cells": ["top:7,2", "top:8,2"]"#, "props[1].blocks_build", Missing),
        (r#""cells": ["top:7,2", "top:8,2"]"#, "props[1].cells[1]", Duplicate),
        (r#""cells": ["top:7,2", "top:8,2"]"#, "props[1].cells[0]", Invalid),
        (r#""cells": ["top:7,2", "top:8,2"]"#, "props[1].cells", Invalid),
        (r#""cells": ["top:7,2", "top:8,2"]"#, "props[1].cells[0]", UnknownRef),
        (r#""at": [-3.6, -15.0]"#, "props[1].at", OutOfRange),
        (r#""name": "statue_angel""#, "props[1].name", Invalid),
        (r#""name": "statue_angel""#, "props[1].name", Duplicate),
        (r#""what": "a grave angel""#, "props[1].what", Invalid),
        (r#""yaw": 15"#, "props[1].yaw", OutOfRange),
    ];
    let to = [
        r#""cells": ["top:7,2", "top:8,2"]"#,
        r#""blocks_build": true, "cells": ["top:7,2", "top:7,2"]"#,
        r#""blocks_build": true, "cells": ["top:4,2", "top:8,2"]"#,
        r#""blocks_build": true, "cells": ["top:7,2"]"#,
        r#""blocks_build": true, "cells": ["top:70,2", "top:8,2"]"#,
        r#""at": [-30.6, -15.0]"#,
        r#""name": "Statue Angel""#,
        r#""name": "mausoleum_domed""#,
        r#""what": """#,
        r#""yaw": 400"#,
    ];
    for ((from, field, code), to) in cases.into_iter().zip(to) {
        let text = SLAB_01_JSON.replacen(ok, &ok.replacen(from, to, 1), 1);
        assert_ne!(text, SLAB_01_JSON, "{from} -> {to}");
        let e = sepulcra::Map::parse(&text, "slab_01.json").expect_err("refused");
        assert_eq!((e.field.as_str(), e.code), (field, code), "{from} -> {to}: {e}");
    }
    // Without props, a map hashes as it did before props existed.
    let bare = SLAB_01_JSON.find("\"props\"").map(|i| &SLAB_01_JSON[..i]).unwrap().trim_end().trim_end_matches(',').to_owned() + "\n}";
    let plain = Content::from_texts(&bare, STONES_JSON, ENEMIES_JSON, sepulcra::content::WAVES_JSON).unwrap();
    assert!(plain.map.props.is_empty());
    assert_ne!(plain.hash, Content::builtin().hash, "blocking cells are part of the content hash");
    // Dressing alone doesn't change the hash: it never changes the rules.
    let dressing_only = SLAB_01_JSON.replace("\"blocks_build\": true", "\"blocks_build\": false");
    let d = Content::from_texts(&dressing_only, STONES_JSON, ENEMIES_JSON, sepulcra::content::WAVES_JSON).unwrap();
    assert_eq!(d.hash, plain.hash);
    assert_eq!(sepulcra::content::content_hash_without_props(&Content::builtin()), plain.hash);
    // A save from before the props is refused (its stones may stand where a statue now does),
    // and the refusal says why.
    let old = State::new(Arc::new(plain), 1).to_bytes();
    let e = State::from_bytes(Arc::new(Content::builtin()), &old).expect_err("refused");
    assert_eq!(e.code, "content_changed");
    assert!(e.message.contains("before this map's props"), "{e}");
}

// ---- 6-face cube (Face::Bottom) gameplay tests ----

const CUBE_MAP: &str = r####"{
  "name": "Cube Integration",
  "cell_m": 2.0,
  "cliff_row_m": 2.5,
  "top": [
    "##.###",
    "##.###",
    "..G...",
    "##.###",
    "##.###",
    "##S###"
  ],
  "cliffs": {
    "north": ["--|---", "--|---", "--|---", "-#|---"],
    "east":  ["--|---", "--|---", "--|---", "--|---"],
    "south": ["--|---", "--|---", "--|---", "--|---"],
    "west":  ["--|---", "--|---", "--|---", "--|---"]
  },
  "bottom": [
    "##.###",
    "##.###",
    "..B...",
    "##.###",
    "##.###",
    "##.###"
  ],
  "spawns": {
    "top_south": "top:2,5",
    "bot_mid": "bottom:2,2"
  },
  "air": { "altitude_m": 4.0, "margin_m": 2.0, "points": 8, "entries": [0, 4] }
}"####;

fn cube_content(groups: &str) -> Arc<Content> {
    let waves = format!(r#"{{"start_dust": 2000, "tombstones": 10, "build_time_s": 0, "waves": [{{"duration_s": 600, "groups": [{groups}]}}]}}"#);
    Arc::new(Content::from_texts(CUBE_MAP, STONES_JSON, ENEMIES_JSON, &waves).expect("6-face content"))
}

#[test]
fn bottom_spawn_climbs_cliff_onto_top_and_walls_on_bottom_reroute() {
    let c = cube_content(r#"{"enemy": "shambler", "count": 1, "from": "bottom"}"#);
    assert!(c.run_bound().walk > 0);
    // Walkers cannot spawn on bottom (requires climbing).
    let walker_waves = r#"{"start_dust": 2000, "tombstones": 10, "build_time_s": 0, "waves": [{"duration_s": 600, "groups": [{"enemy": "runner", "count": 1, "from": "bottom"}]}]}"#;
    let err = Content::from_texts(CUBE_MAP, STONES_JSON, ENEMIES_JSON, walker_waves).unwrap_err();
    assert_eq!(err.code, sepulcra::ErrorCode::Invalid);

    // Unwalled: shambler goes Bottom -> North cliff -> Top -> Graveyard (lowest tie-break id).
    let mut s = State::new(c.clone(), 1);
    let mut faces = Vec::new();
    let ev = run_for(&mut s, 6000, |s, ev| {
        if let Some(f) = s.enemies().first().and_then(|e| e.face(s.content())) {
            if faces.last() != Some(&f) {
                faces.push(f);
            }
        }
        leaked(ev) > 0
    });
    assert_eq!(leaked(&ev), 1);
    assert_eq!(faces, vec![Face::Bottom, Face::North, Face::Top]);

    // Wall off bottom:2,1 (blocking North route) -> reroutes via West cliff (2 steps away vs 3 for East/South)!
    let mut s = State::new(c.clone(), 1);
    apply(&mut s, Command::PlaceWall { cell: cell(&c, "bottom:2,1") });
    let mut faces = Vec::new();
    let ev = run_for(&mut s, 6000, |s, ev| {
        if let Some(f) = s.enemies().first().and_then(|e| e.face(s.content())) {
            if faces.last() != Some(&f) {
                faces.push(f);
            }
        }
        leaked(ev) > 0
    });
    assert_eq!(leaked(&ev), 1);
    assert_eq!(faces, vec![Face::Bottom, Face::West, Face::Top], "bottom wall reroutes climber to West cliff");

    // Wall off both North (bottom:2,1) and West (bottom:1,2) -> reroutes to East cliff!
    let mut s = State::new(c.clone(), 1);
    apply(&mut s, Command::PlaceWall { cell: cell(&c, "bottom:2,1") });
    apply(&mut s, Command::PlaceWall { cell: cell(&c, "bottom:1,2") });
    let mut faces = Vec::new();
    let ev = run_for(&mut s, 6000, |s, ev| {
        if let Some(f) = s.enemies().first().and_then(|e| e.face(s.content())) {
            if faces.last() != Some(&f) {
                faces.push(f);
            }
        }
        leaked(ev) > 0
    });
    assert_eq!(leaked(&ev), 1);
    assert_eq!(faces, vec![Face::Bottom, Face::East, Face::Top], "two bottom walls reroute climber to East cliff");
}

#[test]
fn bottom_stones_shoot_bottom_and_rim_cliffs_never_through_cube_core() {
    // 1. Stone carved on Bottom shoots climber on Bottom, with muzzle below the slab (-depth - 1.5 m).
    let c = cube_content(r#"{"enemy": "shambler", "count": 1, "from": "bottom"}"#);
    let mut s = State::new(c.clone(), 1);
    let bot_spot = cell(&c, "bottom:1,1");
    apply(&mut s, Command::PlaceStone { cell: bot_spot, stone: c.stone_kind("warding").unwrap() });
    let mut saw_bot_muzzle = false;
    let ev = run_for(&mut s, 3000, |s, _| {
        for p in s.projectiles() {
            if p.origin.y == -c.map.depth_mm() - 1500 {
                saw_bot_muzzle = true;
            }
        }
        s.wave_stats()[0].cleared_at.is_some()
    });
    assert!(saw_bot_muzzle, "bottom stone muzzle must sit outside underside at y = -depth - 1.5 m");
    assert!(ev.iter().any(|e| matches!(e, Event::Shot { stone, .. } if *stone == bot_spot)));

    // 2. Bottom rim stone (bottom:1,0 is 1 m from North rim) reaches climber on North cliff;
    //    Top stone (even with 50 m range!) NEVER reaches Bottom across the cube core!
    let long_stones = STONES_JSON.replace("\"range_m\": 7.0", "\"range_m\": 50.0");
    let waves = r#"{"start_dust": 2000, "tombstones": 10, "build_time_s": 0, "waves": [{"duration_s": 600, "groups": [{"enemy": "shambler", "count": 1, "from": "bottom"}]}]}"#;
    let c_long = Arc::new(Content::from_texts(CUBE_MAP, &long_stones, ENEMIES_JSON, waves).unwrap());
    let mut s = State::new(c_long.clone(), 1);
    // Place stone in middle of Top (5 m from every rim, > 3 m edge_reach) with 50 m range:
    // cannot hit climber while it is on Bottom (nor on North cliff far from rim).
    let top_mid = cell(&c_long, "top:3,3");
    apply(&mut s, Command::PlaceStone { cell: top_mid, stone: c_long.stone_kind("warding").unwrap() });
    let mut shot_while_on_bottom = false;
    run_for(&mut s, 600, |s, ev| {
        let on_bottom = s.enemies().first().and_then(|e| e.face(s.content())) == Some(Face::Bottom);
        if on_bottom && ev.iter().any(|e| matches!(e, Event::Shot { stone, .. } if *stone == top_mid)) {
            shot_while_on_bottom = true;
        }
        !on_bottom && s.tick() > 2
    });
    assert!(!shot_while_on_bottom, "Top stone must never shoot Bottom through the cube core");

    // 3. Cliff ledge on bottom row (north:1,3 is 1.25 m from Bottom rim <= 3 m) reaches onto Bottom!
    let mut s = State::new(c.clone(), 1);
    let ledge = cell(&c, "north:1,3");
    apply(&mut s, Command::PlaceStone { cell: ledge, stone: c.stone_kind("warding").unwrap() });
    let mut ledge_shot_on_bottom = false;
    run_for(&mut s, 600, |s, ev| {
        let on_bottom = s.enemies().first().and_then(|e| e.face(s.content())) == Some(Face::Bottom);
        if on_bottom && ev.iter().any(|e| matches!(e, Event::Shot { stone, .. } if *stone == ledge)) {
            ledge_shot_on_bottom = true;
        }
        ledge_shot_on_bottom
    });
    assert!(ledge_shot_on_bottom, "cliff bottom-row ledge must reach onto Face::Bottom");
}

// ---- Map 2 (Frozen Wasteland) & Map 3 (Volcanic Rift) 6-face & Sylva tests ----

#[test]
fn map_2_and_map_3_six_face_cubes_props_and_rosters_hold() {
    use sepulcra::content::{MapCatalog, MAP_2, MAP_3, MAP_4};
    use sepulcra::CellKind;

    assert_eq!(MapCatalog::map_ids(), &["map_1", MAP_2, MAP_3, MAP_4]);
    for (id, want_stones, want_enemies, want_roots_burn, want_music, want_beat) in [
        (MAP_2, 6usize, 4usize, false, "music/map2_frost_set.json", "map2_intro"),
        (MAP_3, 7usize, 5usize, true, "music/map3_volcano_set.json", "map3_intro"),
        (MAP_4, 4usize, 5usize, true, "music/map4_ossuary_set.json", "map1_intro"),
    ] {
        let c = MapCatalog::load_builtin(id).unwrap_or_else(|| panic!("{id} registered"));
        assert!(c.map.has_bottom(), "{id} has Face::Bottom");
        assert_eq!(c.map.faces().len(), 6, "{id} has all 6 cube faces");
        assert_eq!(c.map.depth_mm(), 15_000, "{id} cliffs are 6x2.5 m = 15 m deep");
        assert_eq!(c.stones.len(), want_stones, "{id} stone count");
        assert_eq!(c.enemies.len(), want_enemies, "{id} enemy count");
        assert_eq!(c.waves.len(), 10, "{id} wave count");
        assert_eq!(c.rules.elements.roots_burn, want_roots_burn, "{id} roots_burn");
        assert_eq!(c.theme.id, id);
        assert_eq!(c.theme.music_set, want_music);
        assert_eq!(c.theme.story_beat, want_beat);
        assert!(!c.theme.slab.has_grass);
        // Bottom spawns exist and are climbers_only; jump pairs exist on Top and Bottom.
        let bottom_spawns: Vec<_> = c.map.spawns.iter().filter(|s| c.map.cell(s.cell).face == Face::Bottom).collect();
        assert!(bottom_spawns.len() >= 4, "{id} needs underside spawns across directions");
        assert!(bottom_spawns.iter().all(|s| s.climbers_only));
        let jumps = c.map.jump_pairs();
        assert!(jumps.iter().any(|&(a, _)| c.map.cell(a).face == Face::Top), "{id} top jump pairs");
        assert!(jumps.iter().any(|&(a, _)| c.map.cell(a).face == Face::Bottom), "{id} bottom jump pairs");
        // Every prop sits strictly on Top fragments.
        assert!(!c.map.props.is_empty(), "{id} has biome props");
        for p in &c.map.props {
            for &at in &p.cells {
                let cell = c.map.cell(at);
                assert_eq!((cell.face, cell.kind), (Face::Top, CellKind::Fragment), "{id} prop {}", p.name);
            }
        }
        // Theme covers every stone and creature in the map's roster.
        for s in &c.stones {
            assert!(c.theme.stones.contains_key(&s.id), "{id} theme missing stone {}", s.id);
        }
        for e in &c.enemies {
            assert!(c.theme.creatures.contains_key(&e.id), "{id} theme missing creature {}", e.id);
        }
    }

    // Closed Decision A: Tumidus blast radius is locked at 3.0 m; Closed Decision B: roots burn 6 s / regrow 15 s & Sylva wards roots.
    let m3 = MapCatalog::load_builtin(MAP_3).unwrap();
    let tumidus = m3.enemy(m3.enemy_kind("tumidus").unwrap());
    assert!(tumidus.sapper);
    assert_eq!(tumidus.burst.expect("tumidus explodes").radius, 3_000, "Tumidus blast radius locked at 3.0 m");
    assert_eq!((m3.rules.elements.root_burn_ticks, m3.rules.elements.root_regrow_ticks), (180, 450));
    let sylva = m3.stone(m3.stone_kind("sylva").unwrap());
    assert!(sylva.tiers.iter().all(|t| t.el.ward_roots), "every Sylva tier immunizes roots");
    assert!(!m3.fuel.is_empty(), "Map 3 has ash-bramble fuel lanes");
}

#[test]
fn map_2_uses_bottom_ambush_stones_and_frost_lightning_wind_combos() {
    use sepulcra::content::{MapCatalog, MAP_2};
    use sepulcra::script::{run, Script};

    let c = Arc::new(MapCatalog::load_builtin(MAP_2).unwrap());
    let layout = MapCatalog::builtin_layouts(MAP_2).unwrap().iter().find(|(n, _)| *n == "default").unwrap().1;
    let script = Script::parse(layout, &c, "map_2/default").unwrap();
    let (mut bottom_shots, mut frozen, mut shattered, mut struck, mut gusted, mut jumped, mut root_ignited, mut furor) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let r = run(c.clone(), 1, &script, None, |_, ev| {
        for e in ev {
            match e {
                Event::Shot { stone, .. } | Event::Struck { stone, .. } if c.map.cell(*stone).face == Face::Bottom => bottom_shots += 1,
                Event::Frozen { .. } => frozen += 1,
                Event::Shattered { .. } => shattered += 1,
                Event::Gusted { .. } => gusted += 1,
                Event::Jumped { .. } => jumped += 1,
                Event::RootIgnited(_) => root_ignited += 1,
                Event::Furor { .. } => furor += 1,
                _ => {}
            }
            if matches!(e, Event::Struck { .. }) {
                struck += 1;
            }
        }
    });
    assert_eq!(r.outcome, Outcome::Won);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!((r.stranded(), furor, root_ignited), (0, 0, 0));
    assert!(bottom_shots > 20, "underside Bottom stones actively engage climbers: {bottom_shots}");
    assert!(frozen > 10 && shattered > 10 && struck > 50 && gusted > 5 && jumped > 0, "elements active: frozen={frozen} shattered={shattered} struck={struck} gusted={gusted} jumped={jumped}");
}

#[test]
fn map_3_sylva_protects_wave_5_roots_against_rogus_and_tumidus() {
    use sepulcra::content::{MapCatalog, MAP_3};
    use sepulcra::script::{run, Script};
    use sepulcra::sim::RootVisual;

    let c = Arc::new(MapCatalog::load_builtin(MAP_3).unwrap());
    let layouts = MapCatalog::builtin_layouts(MAP_3).unwrap();
    let def_s = Script::parse(layouts.iter().find(|(n, _)| *n == "default").unwrap().1, &c, "default").unwrap();
    let no_sylva_s = Script::parse(layouts.iter().find(|(n, _)| *n == "no_sylva").unwrap().1, &c, "no_sylva").unwrap();

    let probe = |script: &Script| {
        let (mut root_ignited, mut immune_ticks, mut bottom_shots, mut fuel_caught, mut detonated, mut rubble, mut gusted, mut furor) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
        let watched = cell(&c, "top:10,13");
        let r = run(c.clone(), 1, script, None, |st, ev| {
            if st.root_visual(watched) == RootVisual::Immune {
                immune_ticks += 1;
            }
            for e in ev {
                match e {
                    Event::RootIgnited(_) => root_ignited += 1,
                    Event::Shot { stone, .. } if c.map.cell(*stone).face == Face::Bottom => bottom_shots += 1,
                    Event::CellCaught { .. } => fuel_caught += 1,
                    Event::Detonated { .. } => detonated += 1,
                    Event::RubbleRaised { .. } => rubble += 1,
                    Event::Gusted { .. } => gusted += 1,
                    Event::Furor { .. } => furor += 1,
                    _ => {}
                }
            }
        });
        (r, root_ignited, immune_ticks, bottom_shots, fuel_caught, detonated, rubble, gusted, furor)
    };

    let (r_def, ri_def, imm_def, bot_def, fuel_def, det_def, rub_def, gust_def, fur_def) = probe(&def_s);
    let (r_no, ri_no, imm_no, _, _, _, _, _, fur_no) = probe(&no_sylva_s);

    assert_eq!(r_def.outcome, Outcome::Won, "default with Sylva wins seed 1");
    assert_eq!(r_no.outcome, Outcome::Lost, "no_sylva loses seed 1");
    assert!(r_def.tombstones > r_no.tombstones, "Sylva preserves tombstones: {} vs {}", r_def.tombstones, r_no.tombstones);
    assert!(imm_def > 1000 && imm_no == 0, "Sylva holds top:10,13 immune ({imm_def} ticks vs {imm_no})");
    assert!(ri_no >= ri_def * 4, "no_sylva suffers far more root ignitions: {ri_no} vs {ri_def}");
    assert_eq!((r_def.stranded(), r_no.stranded(), fur_def, fur_no), (0, 0, 0, 0));
    assert!(bot_def > 20 && fuel_def > 5 && det_def > 10 && rub_def > 0 && gust_def > 5, "all Map 3 systems active: bot={bot_def} fuel={fuel_def} det={det_def} rub={rub_def} gust={gust_def}");
}
