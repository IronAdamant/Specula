//! The replay suite (DESIGN.md, "How we test it"): scripted layouts must reach known outcomes,
//! the same seed and inputs must give the same hash on every tick, and a couple of full runs
//! are pinned by their final hash.

use std::sync::Arc;

use sepulcra::content::Content;
use sepulcra::script::{replay, run, Player, Recording, ReplayError, ReplayStatus, RunReport, Script};
use sepulcra::sim::{Command, Event, Outcome, Rejection, State};
use sepulcra::{EnemyKind, ErrorCode, TICK_HZ};

const CENTRE: &str = include_str!("../data/layouts/centre.json");
const NO_AIR: &str = include_str!("../data/layouts/no_air.json");
const FULL_BLOCK: &str = include_str!("../data/layouts/full_block.json");
const NONE: &str = include_str!("../data/layouts/none.json");

fn content() -> Arc<Content> {
    Arc::new(Content::builtin())
}

fn script(c: &Content, text: &str) -> Script {
    Script::parse(text, c, "layout").expect("layout parses")
}

fn play(c: &Arc<Content>, layout: &str, seed: u64) -> RunReport {
    let r = run(c.clone(), seed, &script(c, layout), None, |_, _| {});
    assert!(r.skipped.is_empty(), "layout entries skipped: {:?}", r.skipped);
    r
}

#[test]
fn no_defence_loses_early() {
    let c = content();
    for seed in 1..=10 {
        let r = play(&c, NONE, seed);
        assert_eq!(r.outcome, Outcome::Lost, "seed {seed}");
        assert!(r.wave <= 2, "seed {seed}: lost in wave {}", r.wave);
    }
}

#[test]
fn no_anti_air_loses_to_wraiths_by_wave_6() {
    let c = content();
    let wraith = c.enemy_kind("wraith").unwrap();
    for seed in 1..=10 {
        let mut lost_to = [0i32; 8];
        let r = run(c.clone(), seed, &script(&c, NO_AIR), None, |_, ev| {
            for e in ev {
                if let Event::TombstonesLost { kind: EnemyKind(k), lost, .. } = e {
                    lost_to[usize::from(*k)] += lost;
                }
            }
            // Once the run is lost, nothing else happens in that tick.
            if let Some(i) = ev.iter().position(|e| *e == Event::Lost) {
                let after = &ev[i + 1..];
                assert!(after.iter().all(|e| matches!(e, Event::TombstonesLost { .. })), "seed {seed}: events after Lost: {after:?}");
            }
        });
        assert_eq!(r.outcome, Outcome::Lost, "seed {seed}");
        assert!((4..=6).contains(&r.wave), "seed {seed}: lost in wave {}", r.wave);
        let to_wraiths = lost_to[usize::from(wraith.0)];
        assert!(to_wraiths >= 8, "seed {seed}: wraiths took {to_wraiths} of 10 tombstones ({lost_to:?})");
    }
}

#[test]
fn centre_heavy_layout_survives_all_ten_waves() {
    let c = content();
    for seed in 1..=10 {
        let r = play(&c, CENTRE, seed);
        assert_eq!(r.outcome, Outcome::Won, "seed {seed}");
        assert_eq!(r.wave, 10);
        assert!(r.tombstones >= 1);
        let minutes = f64::from(r.ticks) / f64::from(TICK_HZ) / 60.0;
        assert!((11.0..13.5).contains(&minutes), "seed {seed}: a run lasts about 12 minutes, got {minutes:.1}");
    }
}

#[test]
fn a_full_wall_block_makes_enemies_break_a_wall() {
    let c = content();
    let (mut attacks, mut broken) = (0, 0);
    let r = run(c.clone(), 1, &script(&c, FULL_BLOCK), None, |_, ev| {
        for e in ev {
            match e {
                Event::AttackingWall { .. } => attacks += 1,
                Event::WallBroken { .. } => broken += 1,
                _ => {}
            }
        }
    });
    assert!(attacks > 0 && broken > 0, "attacks {attacks}, broken {broken}");
    assert_eq!(r.outcome, Outcome::Lost, "walls alone don't hold: they only buy time");
}

#[test]
fn same_seed_and_inputs_give_the_same_hash_every_tick() {
    let c = content();
    let s = script(&c, CENTRE);
    let (mut a, mut b) = (State::new(c.clone(), 42), State::new(c.clone(), 42));
    let (mut pa, mut pb) = (Player::new(s.clone()), Player::new(s));
    let mut ev = Vec::new();
    while a.outcome() == Outcome::Running {
        let ca = pa.drive(&mut a, &mut ev);
        let cb = pb.drive(&mut b, &mut ev);
        assert_eq!(ca, cb);
        let (ea, eb) = (a.step(&[]), b.step(&[]));
        assert_eq!(ea, eb, "tick {}", a.tick());
        assert_eq!(a.hash(), b.hash(), "tick {}", a.tick());
    }
    assert_eq!(b.outcome(), a.outcome());
}

#[test]
fn different_seeds_give_different_runs() {
    let c = content();
    let hashes: Vec<u64> = (1..=4).map(|seed| run(c.clone(), seed, &script(&c, CENTRE), Some(3), |_, _| {}).hash).collect();
    for i in 0..hashes.len() {
        for j in i + 1..hashes.len() {
            assert_ne!(hashes[i], hashes[j], "seeds {} and {}", i + 1, j + 1);
        }
    }
    assert_ne!(State::new(c.clone(), 1).hash(), State::new(c, 2).hash());
}

#[test]
fn a_recording_replays_bit_for_bit_and_checks_itself() {
    let c = content();
    // A seed above 2^53 must survive JSON (it is written as a decimal string).
    for seed in [5, u64::MAX, (1 << 53) + 1] {
        let r = run(c.clone(), seed, &script(&c, CENTRE), Some(4), |_, _| {});
        assert!(!r.journal.is_empty());
        let rec = r.recording(&c);
        let text = rec.to_json(&c).to_pretty();
        let back = Recording::from_json(&text, &c, "rec.json").expect("recording parses");
        assert_eq!(back, rec, "seed {seed}");
        let done = back.verify(c.clone()).expect("replay matches");
        assert_eq!(done.status, ReplayStatus::Verified);
        assert_eq!((done.state.tick(), done.state.hash()), (r.ticks, r.hash));
        let replayed = replay(c.clone(), seed, &rec.journal, r.ticks, |_, _| {});
        assert_eq!(replayed.hash(), r.hash);
    }
}

#[test]
fn a_tampered_recording_does_not_verify() {
    let c = content();
    let r = run(c.clone(), 3, &script(&c, CENTRE), Some(2), |_, _| {});
    let rec = r.recording(&c);

    // A dropped command changes the run.
    let mut t = rec.clone();
    t.journal.pop();
    assert!(matches!(t.verify(c.clone()), Err(ReplayError::Mismatch { .. })));

    // A command that the rules refuse (a second stone on an occupied cell) is caught.
    let mut t = rec.clone();
    let (tick, cmd) = t.journal[0];
    t.journal.insert(1, (tick, cmd));
    match t.verify(c.clone()) {
        Err(ReplayError::Rejected { tick: at, command, reason }) => assert_eq!((at, command, reason), (tick, cmd, Rejection::Occupied)),
        other => panic!("{other:?}"),
    }

    // A command stamped at or after the end never ran.
    let mut t = rec.clone();
    t.journal.push((r.ticks, Command::CallWave));
    assert_eq!(t.verify(c.clone()).unwrap_err(), ReplayError::NotApplied { tick: r.ticks, ended_at: r.ticks });

    // Without an end there is nothing to compare: say so instead of claiming success.
    let mut t = rec.clone();
    t.end = None;
    let done = t.verify(c.clone()).expect("replays");
    assert_eq!(done.status, ReplayStatus::Unverified);
    let back = Recording::from_json(&t.to_json(&c).to_pretty(), &c, "rec.json").unwrap();
    assert_eq!(back.end, None);
}

#[test]
fn recordings_parse_strictly_and_refuse_other_content() {
    let c = content();
    let r = run(c.clone(), 3, &script(&c, CENTRE), Some(2), |_, _| {});
    let text = r.recording(&c).to_json(&c).to_pretty();
    let hash = format!("{:016x}", c.hash);
    let bad = |from: &str, to: &str| {
        assert!(text.contains(from), "fixture {from:?}");
        Recording::from_json(&text.replacen(from, to, 1), &c, "rec.json").unwrap_err()
    };
    // One spelling per value: decimal seeds without sign or leading zeros...
    for seed in ["\"03\"", "\"+3\"", "\"\"", "\"3.0\"", "3", "\"18446744073709551616\""] {
        let e = bad("\"seed\": \"3\"", &format!("\"seed\": {seed}"));
        assert_eq!(e.field, "seed", "{seed}");
        assert!(matches!(e.code, ErrorCode::BadType | ErrorCode::OutOfRange), "{seed}: {e}");
    }
    // ...and exactly 16 lowercase hex digits for hashes.
    for h in [format!("0x{hash}"), hash.to_uppercase(), hash[1..].to_owned(), format!("{hash}0")] {
        let e = bad(&format!("\"content_hash\": \"{hash}\""), &format!("\"content_hash\": \"{h}\""));
        assert_eq!((e.code, e.field.as_str()), (ErrorCode::BadType, "content_hash"), "{h}");
    }

    let other = Content::from_texts(
        sepulcra::content::SLAB_01_JSON,
        sepulcra::content::STONES_JSON,
        sepulcra::content::ENEMIES_JSON,
        &sepulcra::content::WAVES_JSON.replace("\"start_dust\": 150", "\"start_dust\": 151"),
    )
    .unwrap();
    let e = Recording::from_json(&text, &other, "rec.json").unwrap_err();
    assert_eq!((e.code, e.field.as_str()), (ErrorCode::ContentMismatch, "content_hash"));
}

/// Cosmetic edits (notes, display names, whitespace, key order) keep the content hash, so they
/// don't invalidate recordings; a rule change doesn't.
#[test]
fn the_content_hash_covers_rules_not_cosmetics() {
    use sepulcra::content::{ENEMIES_JSON, SLAB_01_JSON, STONES_JSON, WAVES_JSON};
    let base = Content::builtin().hash;
    let with = |stones: &str, waves: &str| Content::from_texts(SLAB_01_JSON, stones, ENEMIES_JSON, waves).unwrap().hash;
    let stones = STONES_JSON
        .replace("\"name\": \"Warding stone\"", "\"name\": \"Ward\"")
        .replace("\"glyph\": \"W\"", "\"glyph\": \"V\"")
        .replace("\"notes\": \"", "\"notes\": \"edited. ")
        .replace("\"cost\": 15, \"hp\": 300", "\"hp\": 300,    \"cost\": 15")
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    assert_ne!(stones, STONES_JSON);
    assert_eq!(with(&stones, WAVES_JSON), base);
    assert_ne!(with(STONES_JSON, &WAVES_JSON.replace("\"start_dust\": 150", "\"start_dust\": 151")), base);
    assert_ne!(with(&STONES_JSON.replace("\"id\": \"warding\"", "\"id\": \"ward\""), WAVES_JSON), base, "ids are what recordings name");
}

#[test]
fn a_clone_continues_identically() {
    let c = content();
    let s = script(&c, CENTRE);
    let mut a = State::new(c.clone(), 11);
    let mut p = Player::new(s);
    let mut ev = Vec::new();
    for _ in 0..30 * 200 {
        p.drive(&mut a, &mut ev);
        a.step(&[]);
    }
    let mut b = a.clone();
    let mut q = p.clone();
    for _ in 0..30 * 200 {
        p.drive(&mut a, &mut ev);
        q.drive(&mut b, &mut ev);
        a.step(&[]);
        b.step(&[]);
    }
    assert_eq!(a.hash(), b.hash());
}

#[test]
fn layouts_round_trip_as_json() {
    let c = content();
    for text in [CENTRE, NO_AIR, FULL_BLOCK, NONE] {
        let s = script(&c, text);
        let again = Script::parse(&s.to_json(&c).to_pretty(), &c, "again").unwrap();
        assert_eq!(s, again);
    }
}

/// Pinned full runs. These hashes change whenever the rules or the default content change; if
/// that was intended, update them in the same commit and say so. If they change unexpectedly,
/// the simulation is no longer deterministic or a change leaked into the rules.
#[test]
fn pinned_runs() {
    let c = content();
    let cases: [(&str, &str, u64, Outcome, u32, i32, u64); 3] = [
        // 2026-11-06: map 1's props (their blocking cells are in the content hash) changed every
        // hash; outcomes, ticks and tombstones are as before (no layout builds on a prop's cell).
        ("centre", CENTRE, 1, Outcome::Won, 21838, 5, 0xf169_f62d_0fe6_954b),
        ("no_air", NO_AIR, 7, Outcome::Lost, 11782, 0, 0xae3d_b911_b937_870e),
        ("none", NONE, 3, Outcome::Lost, 3385, 0, 0xcdd2_102f_d191_6489),
    ];
    let mut report = String::new();
    let mut ok = true;
    for (name, layout, seed, outcome, ticks, tombs, hash) in cases {
        let r = play(&c, layout, seed);
        report.push_str(&format!("(\"{name}\", {}, {seed}, Outcome::{:?}, {}, {}, 0x{:016x}),\n", name.to_uppercase(), r.outcome, r.ticks, r.tombstones, r.hash));
        ok &= (r.outcome, r.ticks, r.tombstones, r.hash) == (outcome, ticks, tombs, hash);
    }
    assert!(ok, "pinned runs changed; now:\n{report}");
}

#[test]
fn map_2_and_map_3_layouts_reach_expected_outcomes_and_round_trip() {
    use sepulcra::content::{MapCatalog, MAP_2, MAP_3};

    for (map_id, flyer_id) in [(MAP_2, "glacial_wyvern"), (MAP_3, "ember_wyvern")] {
        let c = Arc::new(MapCatalog::load_builtin(map_id).unwrap());
        let layouts = MapCatalog::builtin_layouts(map_id).unwrap();
        let get = |name: &str| layouts.iter().find(|(n, _)| *n == name).unwrap().1;

        // Every built-in layout round-trips through JSON.
        for &(name, text) in layouts {
            let s = script(&c, text);
            let again = Script::parse(&s.to_json(&c).to_pretty(), &c, name).unwrap();
            assert_eq!(s, again, "{map_id}/{name}");
        }

        // `none` loses early.
        let r_none = play(&c, get("none"), 3);
        assert_eq!(r_none.outcome, Outcome::Lost, "{map_id} none");
        assert!(r_none.wave <= 2, "{map_id} none wave {}", r_none.wave);

        // `full_block` makes enemies break walls and loses.
        let (mut attacks, mut broken) = (0u32, 0u32);
        let r_fb = run(c.clone(), 1, &script(&c, get("full_block")), None, |_, ev| {
            for e in ev {
                match e {
                    Event::AttackingWall { .. } => attacks += 1,
                    Event::WallBroken { .. } => broken += 1,
                    _ => {}
                }
            }
        });
        assert_eq!(r_fb.outcome, Outcome::Lost, "{map_id} full_block");
        assert!(attacks > 0 && broken > 0, "{map_id} full_block: attacks={attacks} broken={broken}");

        // `no_air` loses to wyverns by wave 6.
        let flyer = c.enemy_kind(flyer_id).unwrap();
        let mut lost_to_flyers = 0i32;
        let r_na = run(c.clone(), 7, &script(&c, get("no_air")), None, |_, ev| {
            for e in ev {
                if let Event::TombstonesLost { kind, lost, .. } = e {
                    if *kind == flyer {
                        lost_to_flyers += lost;
                    }
                }
            }
        });
        assert_eq!(r_na.outcome, Outcome::Lost, "{map_id} no_air");
        assert!((4..=6).contains(&r_na.wave), "{map_id} no_air wave {}", r_na.wave);
        assert!(lost_to_flyers >= 6, "{map_id} no_air lost {lost_to_flyers} tombstones to {flyer_id}");

        // `default` wins seed 1 cleanly within 11..13.5 game-minutes and recording verifies bit-for-bit.
        let r_def = play(&c, get("default"), 1);
        assert_eq!(r_def.outcome, Outcome::Won, "{map_id} default seed 1");
        assert_eq!((r_def.wave, r_def.stranded()), (10, 0));
        let minutes = f64::from(r_def.ticks) / f64::from(TICK_HZ) / 60.0;
        assert!((11.0..13.5).contains(&minutes), "{map_id} game time {minutes:.2} min");
        let rec = r_def.recording(&c);
        let back = Recording::from_json(&rec.to_json(&c).to_pretty(), &c, "rec.json").unwrap();
        assert_eq!(back, rec, "{map_id} recording round-trip");
        let done = back.verify(c.clone()).expect("replay verified");
        assert_eq!(done.status, ReplayStatus::Verified);
        assert_eq!((done.state.tick(), done.state.hash()), (r_def.ticks, r_def.hash));
    }
}

/// Pinned deterministic runs for Map 2 (Frozen Wasteland) and Map 3 (Volcanic Rift).
#[test]
fn map_2_and_map_3_pinned_runs() {
    use sepulcra::content::{MapCatalog, MAP_2, MAP_3};

    let cases: [(&str, &str, u64, Outcome, u32, i32, u64); 7] = [
        (MAP_2, "default", 1, Outcome::Won, 22299, 10, 0xab70_37d8_e96b_e57e),
        (MAP_2, "no_air", 7, Outcome::Lost, 11431, 0, 0xe6cc_cda3_3079_b6fe),
        (MAP_2, "none", 3, Outcome::Lost, 3509, 0, 0xe91d_76df_e884_f028),
        (MAP_3, "default", 1, Outcome::Won, 22290, 6, 0x5b76_a888_4b4e_990b),
        (MAP_3, "no_sylva", 1, Outcome::Lost, 21248, 0, 0x98e8_35b7_33c7_7791),
        (MAP_3, "no_air", 7, Outcome::Lost, 11135, 0, 0x9c64_f355_78fd_4d65),
        (MAP_3, "none", 3, Outcome::Lost, 3464, 0, 0x2e76_ed58_cef4_fa6b),
    ];
    let mut report = String::new();
    let mut ok = true;
    for (map_id, layout_name, seed, outcome, ticks, tombs, hash) in cases {
        let c = Arc::new(MapCatalog::load_builtin(map_id).unwrap());
        let text = MapCatalog::builtin_layouts(map_id).unwrap().iter().find(|(n, _)| *n == layout_name).unwrap().1;
        let r = play(&c, text, seed);
        report.push_str(&format!("(\"{map_id}\", \"{layout_name}\", {seed}, Outcome::{:?}, {}, {}, 0x{:016x}),\n", r.outcome, r.ticks, r.tombstones, r.hash));
        ok &= (r.outcome, r.ticks, r.tombstones, r.hash) == (outcome, ticks, tombs, hash);
    }
    assert!(ok, "Map 2/3 pinned runs changed; now:\n{report}");
}
