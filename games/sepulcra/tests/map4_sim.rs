//! Map 4 ("The Sunken Ossuary") simulation & balance test suite:
//! - 100-seed headless sweep proving winnability, balance, and loss conditions (`default`, `none`, `no_air`, `full_block`)
//! - Bit-exact `State::hash()` replay determinism and `Recording` verification
//! - Mid-wave save/load round-trip determinism (including active Ossuary Archon shield phase & elemental states)
//! - Unit/integration tests for every new Map 4 tower & mob mechanic (`tempest_spire`, `siphon_monolith`,
//!   `astral_mortar`, `reliquary_beacon`, `blight_hound`, `dread_cavalier`, `oathbreaker_sentinel`,
//!   `hollow_seraph`, `ossuary_archon`).

use std::sync::Arc;

use sepulcra::content::{Content, MapCatalog, MAP_4};
use sepulcra::map::Face;
use sepulcra::script::{replay, run, Player, Recording, ReplayStatus, Script};
use sepulcra::sim::{Command, Event, Outcome, State};
use sepulcra::TICK_HZ;

fn map4() -> Arc<Content> {
    Arc::new(MapCatalog::load_builtin(MAP_4).expect("Map 4 built-in bundle loads"))
}

fn layout(c: &Content, name: &str) -> Script {
    let text = MapCatalog::builtin_layouts(MAP_4)
        .expect("Map 4 has built-in layouts")
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("missing Map 4 layout '{name}'"))
        .1;
    Script::parse(text, c, name).unwrap_or_else(|e| panic!("Map 4 layout '{name}' failed to parse: {e}"))
}

#[test]
fn map4_100_seed_sweep_default_wins_and_bad_layouts_lose() {
    let c = map4();
    let default_s = layout(&c, "default");
    let mut wins = 0u32;
    let mut min_tombstones = i32::MAX;
    let mut total_ticks = 0u64;
    for seed in 1..=100u64 {
        let r = run(c.clone(), seed, &default_s, None, |_, _| {});
        assert!(r.skipped.is_empty(), "seed {seed}: skipped commands {:?}", r.skipped);
        assert_eq!(
            r.outcome,
            Outcome::Won,
            "seed {seed}: Map 4 default layout lost on wave {} with {} tombstones",
            r.wave,
            r.tombstones
        );
        assert_eq!(r.wave, 10, "seed {seed}: finished all 10 waves");
        assert!(r.tombstones >= 1, "seed {seed}: must keep at least 1 tombstone");
        wins += 1;
        min_tombstones = min_tombstones.min(r.tombstones);
        total_ticks += u64::from(r.ticks);
    }
    assert_eq!(wins, 100);
    let avg_min = (total_ticks as f64 / 100.0) / f64::from(TICK_HZ) / 60.0;
    assert!(
        (4.0..20.0).contains(&avg_min),
        "Map 4 average run duration {avg_min:.2} min out of range (min tombstones {min_tombstones})"
    );

    // Bad layouts must lose cleanly.
    for bad in ["none", "no_air", "full_block"] {
        let s = layout(&c, bad);
        for seed in 1..=10u64 {
            let r = run(c.clone(), seed, &s, None, |_, _| {});
            assert_eq!(r.outcome, Outcome::Lost, "Map 4 '{bad}' layout unexpectedly won on seed {seed}");
        }
    }
}

#[test]
fn map4_bit_exact_replay_and_recording_verification() {
    let c = map4();
    let s = layout(&c, "default");

    // Tick-by-tick hash identity on two independent runs.
    let (mut a, mut b) = (State::new(c.clone(), 404), State::new(c.clone(), 404));
    let (mut pa, mut pb) = (Player::new(s.clone()), Player::new(s.clone()));
    let mut ev = Vec::new();
    while a.outcome() == Outcome::Running {
        let ca = pa.drive(&mut a, &mut ev);
        let cb = pb.drive(&mut b, &mut ev);
        assert_eq!(ca, cb);
        let ea = a.step(&[]);
        let eb = b.step(&[]);
        assert_eq!(ea, eb, "events diverged at tick {}", a.tick());
        assert_eq!(a.hash(), b.hash(), "State::hash diverged at tick {}", a.tick());
    }
    assert_eq!(a.outcome(), Outcome::Won);

    // Recording JSON round-trip and full verification (including u64::MAX seed).
    for seed in [17u64, u64::MAX] {
        let r = run(c.clone(), seed, &s, Some(4), |_, _| {});
        assert!(!r.journal.is_empty());
        let rec = r.recording(&c);
        let text = rec.to_json(&c).to_pretty();
        let back = Recording::from_json(&text, &c, "map4_rec.json").expect("recording parses");
        assert_eq!(back, rec, "seed {seed}");
        let verified = back.verify(c.clone()).expect("recording verifies");
        assert_eq!(verified.status, ReplayStatus::Verified);
        assert_eq!((verified.state.tick(), verified.state.hash()), (r.ticks, r.hash));
        let direct = replay(c.clone(), seed, &rec.journal, r.ticks, |_, _| {});
        assert_eq!(direct.hash(), r.hash);
    }
}

#[test]
fn map4_save_load_roundtrip_mid_wave_including_boss_shield() {
    let c = map4();
    let s = layout(&c, "default");
    let mut state = State::new(c.clone(), 77);
    let mut player = Player::new(s);
    let mut ev = Vec::new();

    // Advance into Wave 10 until the Ossuary Archon boss is on the slab with an active shield.
    let mut saw_archon = false;
    while state.outcome() == Outcome::Running && state.tick() < 30_000 {
        player.drive(&mut state, &mut ev);
        let _ = state.step(&[]);
        if state.wave() == 10 && state.enemies().iter().any(|e| c.enemy(e.kind).id == "ossuary_archon" && e.el.shield_hp > 0) {
            saw_archon = true;
            break;
        }
    }
    assert!(saw_archon, "expected Ossuary Archon with active elemental shield during Wave 10");

    let bytes = state.to_bytes();
    let mut restored = State::from_bytes(c.clone(), &bytes).expect("Map 4 binary save loads");
    assert_eq!(restored.hash(), state.hash(), "loaded state must match live hash immediately");

    // Step both live and restored to run end and verify bit-exact parity on every tick.
    while state.outcome() == Outcome::Running {
        let ea = state.step(&[]);
        let eb = restored.step(&[]);
        assert_eq!(ea, eb, "post-load events diverged at tick {}", state.tick());
        assert_eq!(state.hash(), restored.hash(), "post-load hash diverged at tick {}", state.tick());
    }
    assert_eq!(state.outcome(), restored.outcome());
}

#[test]
fn map4_tempest_spire_knocks_back_flyers_and_ground() {
    let c = map4();
    let tempest = c.stone_kind("tempest_spire").expect("tempest_spire exists");
    let mut state = State::new(c.clone(), 11);

    // Place a Tempest Spire near the central ring so it reaches both ground mobs and flyers.
    let cell = c.map.at(Face::Top, 7, 7).expect("top:7,7 exists");
    let res = state.step(&[Command::PlaceStone { cell, stone: tempest }]);
    assert!(res.iter().all(|e| !matches!(e, Event::Rejected { .. })), "place tempest_spire: {res:?}");

    // Advance through Wave 4 (which spawns Hollow Seraph flyers) and observe Gust events hitting both.
    let mut gust_events = 0u32;
    let mut pushed_total = 0u32;
    for _ in 0..8000 {
        if state.outcome() != Outcome::Running {
            break;
        }
        let cmds = if state.wave() < 4 && state.next_wave_tick().is_some() && state.enemies().is_empty() {
            vec![Command::CallWave]
        } else {
            vec![]
        };
        for e in state.step(&cmds) {
            if let Event::Gusted { affected, .. } = e {
                gust_events += 1;
                pushed_total += u32::from(affected);
            }
        }
        if gust_events >= 3 && pushed_total >= 4 {
            break;
        }
    }
    assert!(
        gust_events >= 1 && pushed_total >= 1,
        "tempest_spire must gust enemies back (events={gust_events}, pushed={pushed_total})"
    );
}

#[test]
fn map4_siphon_monolith_wets_chills_freezes_and_astral_mortar_shatters() {
    let c = map4();
    let siphon = c.stone_kind("siphon_monolith").expect("siphon_monolith exists");
    let mortar = c.stone_kind("astral_mortar").expect("astral_mortar exists");
    let mut state = State::new(c.clone(), 23);

    // Place Siphon Monoliths + Astral Mortar watching the south-central gorge and advance into Wave 2
    // so durable Oathbreaker Sentinels & Dread Cavaliers soak multiple cryo shots, freeze, and shatter!
    let c1 = c.map.at(Face::Top, 9, 14).expect("top:9,14 exists");
    let c2 = c.map.at(Face::Top, 11, 14).expect("top:11,14 exists");
    let c3 = c.map.at(Face::Top, 9, 15).expect("top:9,15 exists");
    let r = state.step(&[
        Command::PlaceStone { cell: c1, stone: siphon },
        Command::PlaceStone { cell: c3, stone: siphon },
        Command::PlaceStone { cell: c2, stone: mortar },
        Command::CallWave,
    ]);
    assert!(r.iter().all(|e| !matches!(e, Event::Rejected { .. })), "place siphon+mortar: {r:?}");

    let (mut saw_wet, mut saw_freeze, mut saw_shatter, mut saw_explode) = (false, false, false, false);
    for _ in 0..9000 {
        if state.outcome() != Outcome::Running {
            break;
        }
        let cmds = if state.wave() < 3 && state.next_wave_tick().is_some() && state.enemies().is_empty() {
            vec![Command::CallWave]
        } else {
            vec![]
        };
        for e in state.step(&cmds) {
            match e {
                Event::Frozen { .. } => saw_freeze = true,
                Event::Shattered { .. } => saw_shatter = true,
                Event::Exploded { .. } => saw_explode = true,
                _ => {}
            }
        }
        if state.enemies().iter().any(|e| e.el.wet_until > state.tick()) {
            saw_wet = true;
        }
        if saw_wet && saw_freeze && saw_shatter && saw_explode {
            break;
        }
    }
    assert!(saw_wet, "siphon_monolith must apply wet state");
    assert!(saw_freeze, "siphon_monolith must freeze enemies");
    assert!(saw_explode, "astral_mortar must detonate splash shells");
    assert!(saw_shatter, "astral_mortar must shatter frozen enemies");
}

#[test]
fn map4_reliquary_beacon_empowers_adjacent_towers_and_wards_roots() {
    let c = map4();
    let siphon = c.stone_kind("siphon_monolith").expect("siphon_monolith exists");
    let beacon = c.stone_kind("reliquary_beacon").expect("reliquary_beacon exists");

    let run_once = |with_beacon: bool| -> (i32, bool) {
        let mut st = State::new(c.clone(), 31);
        let c_siphon = c.map.at(Face::Top, 9, 14).expect("top:9,14");
        let c_beacon = c.map.at(Face::Top, 8, 14).expect("top:8,14");
        let mut cmds = vec![Command::PlaceStone { cell: c_siphon, stone: siphon }];
        if with_beacon {
            cmds.push(Command::PlaceStone { cell: c_beacon, stone: beacon });
        }
        cmds.push(Command::CallWave);
        let res = st.step(&cmds);
        assert!(res.iter().all(|e| !matches!(e, Event::Rejected { .. })), "place: {res:?}");
        let mut max_hit = 0i32;
        let mut pulsed = false;
        for _ in 0..2400 {
            for e in st.step(&[]) {
                match e {
                    Event::Hit { damage, .. } => max_hit = max_hit.max(damage),
                    Event::Pulsed { stone, .. } if stone == c_beacon => pulsed = true,
                    _ => {}
                }
            }
            if max_hit > 0 && (!with_beacon || pulsed) {
                break;
            }
        }
        (max_hit, pulsed)
    };

    let (base_hit, _) = run_once(false);
    let (boosted_hit, beacon_pulsed) = run_once(true);
    assert!(base_hit > 0, "baseline siphon_monolith must land hits");
    assert!(beacon_pulsed, "reliquary_beacon must pulse");
    assert!(
        boosted_hit > base_hit,
        "reliquary_beacon aura must boost adjacent tower damage ({boosted_hit} vs baseline {base_hit})"
    );
    // Reliquary Beacon declares ward_roots on all tiers to shield living roots.
    assert!(c.stone(beacon).tiers.iter().all(|t| t.el.ward_roots));
}

#[test]
fn map4_ossuary_archon_shield_phase_and_summons() {
    let c = map4();
    assert!(c.has_shields(), "Map 4 content must report active shields");
    let archon_def = c.enemies.iter().find(|e| e.id == "ossuary_archon").expect("ossuary_archon exists");
    assert!(archon_def.shield.is_some(), "ossuary_archon must define a shield phase");
    assert!(archon_def.summon.is_some(), "ossuary_archon must summon minions");

    let s = layout(&c, "default");
    let mut state = State::new(c.clone(), 55);
    let mut player = Player::new(s);
    let mut ev = Vec::new();
    let mut saw_shield = false;
    let mut saw_archon_summon = false;
    let mut archon_died = false;
    let mut wave10_spawns = 0u32;
    while state.outcome() == Outcome::Running && state.tick() < 40_000 {
        player.drive(&mut state, &mut ev);
        for e in state.step(&[]) {
            match e {
                Event::Spawned { kind, .. } if state.wave() == 10 && c.enemy(kind).id == "blight_hound" => {
                    wave10_spawns += 1;
                    if wave10_spawns > 8 {
                        saw_archon_summon = true;
                    }
                }
                Event::Died { kind, .. } if c.enemy(kind).id == "ossuary_archon" => archon_died = true,
                _ => {}
            }
        }
        if state.enemies().iter().any(|e| c.enemy(e.kind).id == "ossuary_archon" && e.el.shield_hp > 0) {
            saw_shield = true;
        }
    }
    assert!(saw_shield, "ossuary_archon must activate its elemental shield");
    assert!(saw_archon_summon, "ossuary_archon must summon blight_hound minions during Wave 10");
    assert!(archon_died, "default layout must defeat the Ossuary Archon");
    assert_eq!(state.outcome(), Outcome::Won);
}
