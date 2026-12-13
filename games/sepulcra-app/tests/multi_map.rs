//! Multi-map integration tests (M6 Part 7):
//! - 6-face cube scene build (bottom fragments, cross-edge rim guides, biome environment themes, props)
//! - `Face::Bottom` ray-picking (`SlabGeo::pick`), inverted stone placement, and `-84°..+86°` orbit
//! - Wave-5 roots + `Sylva` cyan-veined immunized roots vs burning roots
//! - Dynamic 6–7 stone HUD (`ui_check` on Map 2 & Map 3), 6-face threat indicator, Title Map Select,
//!   `play_new { map }`, `play_command` with biome stones, CLI `--map`, and `Ventus` recharge readout
//! - `Fulmen` active WCAG 2.3.1 Flash Governor (`<= 3` full flashes/sec)
//! - Swappable `specula.music_set.v1` + `campaign.story.json` babble narrator (zero sim hash impact)
//! - Cross-map save/load round-trips (loading Map 2 & Map 3 saves into a Map 1 host)

use sepulcra::{Command, Content, Event, Face, MapCatalog, RootVisual, State};
use sepulcra_app::controls::{Controls, MIN_PITCH, MIN_PITCH_BOTTOM};
use sepulcra_app::scene::Scene;
use sepulcra_app::slab::SlabGeo;
use sepulcra_app::SepulcraGame;
use specula::audio_service::AudioService;
use specula::game::{Clock, Ctx, Frame, Game, GameWorld, UiPick};
use specula::world::World;
use specula_core::math::Vec3;
use specula_core::Json;
use specula_platform::{Event as InputEvent, MouseButton};
use specula_ui::check::{check_with, CheckOpts, Severity, Target};
use specula_ui::Display;
use std::sync::Arc;

fn tool_json(game: &mut SepulcraGame, world: &mut World, clock: &Clock, windowed: bool, name: &str, args: &str) -> (bool, Json) {
    let out = game.call_tool(
        &mut Ctx { world: GameWorld::new(world), clock, agent: "sepulcra", windowed },
        name,
        &Json::parse(args).unwrap(),
    );
    let text = match &out.content[0] {
        specula_protocol::Content::Text(t) => t.clone(),
        _ => String::new(),
    };
    (out.is_error, Json::parse(&text).unwrap_or(Json::Str(text)))
}

fn start_game(map_id: &str, seed: u64, windowed: bool, with_audio: bool, mute: bool) -> (SepulcraGame, World, Clock) {
    let content = Arc::new(MapCatalog::load_builtin(map_id).unwrap());
    let mut game = SepulcraGame::new(content, seed);
    if mute {
        game.configure(&["--mute".to_owned()]).unwrap();
    }
    if with_audio {
        game.use_audio(AudioService::start(specula::audio_service::Mode::Null));
    }
    let mut world = World::default();
    let clock = Clock::new(game.tick_hz());
    game.start(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed });
    game.display(&Display::new([1280, 800]));
    (game, world, clock)
}

#[test]
fn maps_2_and_3_build_six_face_cube_edge_guides_biome_themes_and_props() {
    let (mut g1, w1, _) = start_game("map_1", 1, false, false, false);
    let (mut g2, w2, _) = start_game("map_2", 1, false, false, false);
    let (mut g3, w3, _) = start_game("map_3", 1, false, false, false);

    // Map 1 stays 5-face (no bottom face, no edge_guides, graveyard props).
    assert!(w1.find_path("/slab/bottom").is_err(), "Map 1 must keep classic underside without /slab/bottom");
    assert!(w1.find_path("/slab/edge_guides").is_err(), "Map 1 has no 6-face edge guides");
    assert!(w1.find_path("/props/graveyard").is_ok(), "Map 1 builds /props/graveyard");

    // Map 2 & Map 3 build 6-face cube bottom, glowing cross-edge rim guides, and biome props.
    for (id, w, prop_dir) in [("map_2", &w2, "/props/frozen"), ("map_3", &w3, "/props/volcanic")] {
        let bot = w.find_path("/slab/bottom").unwrap_or_else(|e| panic!("{id}: missing /slab/bottom ({e})"));
        assert!(w.children_of(Some(bot)).count() >= 2, "{id}: /slab/bottom has fragments & lanes");
        let guides = w.find_path("/slab/edge_guides").unwrap_or_else(|e| panic!("{id}: missing /slab/edge_guides ({e})"));
        assert!(w.children_of(Some(guides)).count() >= 12, "{id}: glowing cross-edge rim markers + chevrons");
        let props = w.find_path(prop_dir).unwrap_or_else(|e| panic!("{id}: missing {prop_dir} ({e})"));
        assert!(w.children_of(Some(props)).count() >= 12, "{id}: {prop_dir} biome props built");
    }

    // Data-driven BiomeTheme drives distinct sky/fog environment patches across the 3 slabs.
    assert_ne!(w1.env().background, w2.env().background, "Map 2 Frozen sky differs from Map 1");
    assert_ne!(w1.env().background, w3.env().background, "Map 3 Volcanic sky differs from Map 1");
    assert_ne!(w2.env().background, w3.env().background, "Map 2 and Map 3 skies differ");
    assert_eq!(g1.state().content().theme.id, "map_1");
    assert_eq!(g2.state().content().theme.id, "map_2");
    assert_eq!(g3.state().content().theme.id, "map_3");
    // Suppress unused mut warnings cleanly.
    let _ = (&mut g1, &mut g2, &mut g3);
}

#[test]
fn bottom_face_ray_picking_inverted_anchors_and_full_sphere_orbit_work() {
    for map_id in ["map_2", "map_3"] {
        let content = MapCatalog::load_builtin(map_id).unwrap();
        let map = &content.map;
        assert!(map.has_bottom(), "{map_id} has a bottom face");
        let geo = SlabGeo::new(map);

        // Pick a bottom buildable fragment and a bottom walkable lane from underneath.
        let bot_frag = map.cells().iter().find(|c| c.face == Face::Bottom && c.kind.buildable()).unwrap();
        let (pos, normal) = geo.anchor(map, bot_frag.id);
        assert!((normal.y + 1.0).abs() < 1e-4, "{map_id}: Face::Bottom normal points along -Y, got {normal:?}");
        assert!(pos.y < -geo.depth, "{map_id}: bottom fragment sits below -depth ({} vs -{})", pos.y, geo.depth);

        // Ray straight up (+Y) from below the slab hits the bottom fragment cleanly.
        let origin = Vec3::new(pos.x, -geo.depth - 20.0, pos.z);
        let picked = geo.pick(map, origin, Vec3::Y);
        assert_eq!(picked, Some(bot_frag.id), "{map_id}: ray from underneath picks bottom fragment {}", map.cell_name(bot_frag.id));

        // Ray straight up onto a bottom lane hits that bottom lane cell.
        let bot_lane = map.cells().iter().find(|c| c.face == Face::Bottom && c.kind.walkable(true)).unwrap();
        let (lpos, _) = geo.anchor(map, bot_lane.id);
        let picked_lane = geo.pick(map, Vec3::new(lpos.x, -geo.depth - 20.0, lpos.z), Vec3::Y);
        assert_eq!(picked_lane, Some(bot_lane.id), "{map_id}: ray from underneath picks bottom lane {}", map.cell_name(bot_lane.id));

        // Full-sphere non-flipping orbit unlocks down to -84 deg on 6-face maps.
        let mut c = Controls::new();
        c.orbit.snap_face(Face::Bottom, true);
        for step in 0..40 {
            c.frame_at(step as f64 * 0.05, &[], &[], 0.05, (1280, 720), &geo, map);
        }
        assert!(c.orbit.pitch < -45.0 && c.orbit.pitch >= MIN_PITCH_BOTTOM, "{map_id}: bottom snap pitch {}", c.orbit.pitch);
        assert_eq!(c.orbit.current_face(true), Face::Bottom);

        // Dragging further upward (negative dy lowers pitch) clamps cleanly at -84 deg (never flips past -90 deg).
        let drag_under = [
            InputEvent::MouseMove { x: 640, y: 360 },
            InputEvent::MouseDown { button: MouseButton::Right, x: 640, y: 360 },
            InputEvent::MouseMove { x: 640, y: -600 },
        ];
        c.frame_at(3.0, &drag_under, &[], 0.016, (1280, 720), &geo, map);
        assert!((c.orbit.pitch - MIN_PITCH_BOTTOM).abs() < 1e-3, "{map_id}: expected bottom clamp {MIN_PITCH_BOTTOM}, got {}", c.orbit.pitch);

        // Snap back to top face.
        c.orbit.snap_face(Face::Top, true);
        for step in 0..40 {
            c.frame_at(4.0 + step as f64 * 0.05, &[], &[], 0.05, (1280, 720), &geo, map);
        }
        assert_eq!(c.orbit.current_face(true), Face::Top);
    }

    // Map 1 stays strictly clamped to classic +6..+86 deg (zero regression!).
    let m1 = Content::builtin();
    let geo1 = SlabGeo::new(&m1.map);
    let mut c1 = Controls::new();
    c1.orbit.snap_face(Face::Bottom, false);
    let drag_under = [
        InputEvent::MouseMove { x: 640, y: 360 },
        InputEvent::MouseDown { button: MouseButton::Right, x: 640, y: 360 },
        InputEvent::MouseMove { x: 640, y: -600 },
    ];
    c1.frame_at(1.0, &drag_under, &[], 0.016, (1280, 720), &geo1, &m1.map);
    assert!((c1.orbit.pitch - MIN_PITCH).abs() < 1e-3, "Map 1 pitch must clamp at {MIN_PITCH}, got {}", c1.orbit.pitch);
}

#[test]
fn sylva_cyan_immunized_and_burning_root_visuals_sync_into_scene_and_state() {
    let (mut game, mut world, mut clock) = start_game("map_3", 42, false, false, false);
    let content = Arc::clone(game.state().content_arc());
    let map = &content.map;

    // Pick a top-face buildable fragment next to a top-face lane cell, plus a second adjacent fragment for Sylva.
    let (frag_a, frag_b, lane_cell) = map
        .cells()
        .iter()
        .filter(|c| c.face == Face::Top && c.kind.buildable() && map.blocking_prop(c.id).is_none())
        .find_map(|fa| {
            let lane = map.cells().iter().find(|l| {
                l.face == Face::Top
                    && l.kind.wallable()
                    && (i32::from(l.col) - i32::from(fa.col)).abs() + (i32::from(l.row) - i32::from(fa.row)).abs() == 1
            })?;
            let fb = map.cells().iter().find(|fb| {
                fb.id != fa.id
                    && fb.face == Face::Top
                    && fb.kind.buildable()
                    && map.blocking_prop(fb.id).is_none()
                    && (i32::from(fb.col) - i32::from(lane.col)).abs() + (i32::from(fb.row) - i32::from(lane.row)).abs() <= 2
            })?;
            Some((fa.id, fb.id, lane.id))
        })
        .expect("found buildable fragments beside a top-face lane on map_3");

    // Place a tier-2 volcanic_warding on frag_a so Wave 5 sprouts living roots onto lane_cell.
    let warding = content.stone_kind("volcanic_warding").unwrap();
    let sylva = content.stone_kind("sylva").unwrap();
    game.command(&mut GameWorld::new(&mut world), Command::PlaceStone { cell: frag_a, stone: warding }).unwrap();
    game.command(&mut GameWorld::new(&mut world), Command::Upgrade { cell: frag_a }).unwrap();

    // Advance to Wave 5 by calling waves early (granting bonus dust too).
    for _ in 0..5 {
        let _ = game.command(&mut GameWorld::new(&mut world), Command::CallWave);
        for _ in 0..4 {
            game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
            clock.finish_tick();
        }
    }
    assert!(game.state().wave() >= 5, "reached wave 5");
    assert_eq!(game.state().root_visual(lane_cell), RootVisual::Normal, "Wave-5 roots sprouted beside tier-2 stone");

    let roots_g = world.find_path("/units/roots").expect("/units/roots exists");
    let root_name = map.cell_name(lane_cell);
    let normal_ent = world
        .children_of(Some(roots_g))
        .find(|&id| world.get(id).is_some_and(|e| e.name == root_name))
        .expect("normal root entity present");
    assert!(world.get(normal_ent).unwrap().tags.iter().any(|t| t == "normal"));

    // Place Sylva beside the rooted lane -> root flips immediately to Immune with glowing cyan veins + ward bars!
    game.command(&mut GameWorld::new(&mut world), Command::PlaceStone { cell: frag_b, stone: sylva }).unwrap();
    game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
    clock.finish_tick();

    assert_eq!(game.state().root_visual(lane_cell), RootVisual::Immune, "Sylva immunizes nearby roots");
    let (_, st) = tool_json(&mut game, &mut world, &clock, false, "play_state", "{}");
    assert!(st.get("roots_immune").and_then(Json::as_u64).unwrap_or(0) >= 1, "play_state reports roots_immune: {st}");

    let immune_ent = world
        .children_of(Some(roots_g))
        .find(|&id| world.get(id).is_some_and(|e| e.name == root_name))
        .expect("immune root entity present");
    let e = world.get(immune_ent).unwrap();
    assert!(e.tags.iter().any(|t| t == "immune"), "immune root tagged 'immune': {:?}", e.tags);
    let children: Vec<String> = world.children_of(Some(immune_ent)).filter_map(|id| world.get(id).map(|c| c.name.clone())).collect();
    for expected in ["vein_a", "vein_b", "vein_c", "ward_n", "ward_s", "ward_e", "ward_w"] {
        assert!(children.iter().any(|n| n == expected), "immune root missing cyan vein/ward part '{expected}': {children:?}");
    }
}

#[test]
fn dynamic_hud_title_map_select_play_new_and_ventus_charge_pass_ui_check() {
    // 1. Title screen map select switches maps cleanly while keeping the title open.
    let (mut game, mut world, clock) = start_game("map_1", 7, true, false, false);
    let mut cam = None;
    let mut title = None;
    let mut f = Frame { input: &[], size: (1280, 800), alpha: 1.0, dt_s: 0.016, camera: &mut cam, agent_view: false, title: &mut title, pads: &[], synthetic: false };
    game.frame(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: true }, &mut f);

    if game.ui(UiPick::Live).is_none() {
        println!("SKIP: HUD off (no system UI font)");
        return;
    }

    let (err, j) = tool_json(&mut game, &mut world, &clock, true, "play_ui", r#"{"press": "title_map_2"}"#);
    assert!(!err, "pressing title_map_2 failed: {j}");
    assert_eq!(game.state().content().theme.id, "map_2");
    assert!(game.ui(UiPick::Live).unwrap().ui.is_visible("title"), "selecting map keeps title screen open");

    let (err, j) = tool_json(&mut game, &mut world, &clock, true, "play_ui", r#"{"press": "title_map_3"}"#);
    assert!(!err, "pressing title_map_3 failed: {j}");
    assert_eq!(game.state().content().theme.id, "map_3");
    assert!(game.ui(UiPick::Live).unwrap().ui.is_visible("title"));

    // 2. CLI `--map` configures Map 2 & Map 3 cleanly.
    let mut cli_game = SepulcraGame::new(Arc::new(Content::builtin()), 1);
    cli_game.configure(&["--map".into(), "map_2".into(), "--seed".into(), "99".into()]).unwrap();
    assert_eq!((cli_game.state().content().theme.id.as_str(), cli_game.seed()), ("map_2", 99));

    // 3. `play_new { map }` + biome stone placement (including bottom face!) + Ventus recharge readout + `ui_check`.
    let targets = [
        Target::deck(),
        Target::desktop_1080p(),
        Target::desktop_4k(),
        Target::deck().at_scale(1.15),
        Target { os_scale: Some(1.75), ..Target::new("window_1280x720_os175", [1280, 720], None) },
    ];
    for (map_id, stone_count, test_stone) in [("map_2", 6usize, "ventus"), ("map_3", 7usize, "sylva")] {
        let (err, j) = tool_json(&mut game, &mut world, &clock, false, "play_new", &format!(r#"{{"seed": 11, "map": "{map_id}"}}"#));
        assert!(!err, "play_new {map_id}: {j}");
        assert_eq!(j.get("map_id").and_then(Json::as_str), Some(map_id));

        // Place a biome stone on a bottom-face fragment via play_command!
        let bot_cell = game
            .state()
            .content()
            .map
            .cells()
            .iter()
            .find(|c| c.face == Face::Bottom && c.kind.buildable())
            .map(|c| game.state().content().map.cell_name(c.id))
            .expect("bottom buildable cell");
        let (err, placed) = tool_json(
            &mut game,
            &mut world,
            &clock,
            false,
            "play_command",
            &format!(r#"{{"action": "place", "cell": "{bot_cell}", "stone": "{test_stone}"}}"#),
        );
        assert!(!err, "place {test_stone} on {bot_cell}: {placed}");
        // Inspect the placed stone (verifies Ventus recharge readout on map_2!).
        let (err, _) = tool_json(&mut game, &mut world, &clock, false, "play_ui", &format!(r#"{{"select": "{bot_cell}"}}"#));
        assert!(!err);

        let g = game.ui(UiPick::Live).unwrap();
        assert_eq!(g.state.get("classic_bar"), Some(&specula_ui::Value::Bool(false)), "{map_id} uses dynamic build bar");
        assert_eq!(g.state.get("has_bottom"), Some(&specula_ui::Value::Bool(true)), "{map_id} shows 6-face indicator");
        for slot in 0..stone_count {
            assert_eq!(g.state.get(&format!("has_stone_{slot}")), Some(&specula_ui::Value::Bool(true)), "{map_id} slot {slot}");
        }
        assert_eq!(g.state.get(&format!("has_stone_{stone_count}")), Some(&specula_ui::Value::Bool(false)));
        if test_stone == "ventus" {
            assert!(g.state.get("inspect_charge").is_some(), "Ventus inspection shows recharge readout");
        }

        // Run full `ui_check` on Map 2 & Map 3 HUD, radial, and title!
        for set in [&["hud"][..], &["hud", "radial"], &["title"]] {
            let findings = check_with(g.ui, set, g.state, g.input_map, &targets, &CheckOpts::default()).unwrap();
            let errs: Vec<String> = findings
                .into_iter()
                .filter(|f| f.severity == Severity::Error)
                .map(|f| format!("{map_id} {set:?} [{}] {} {}:{} {}", f.rule, f.target, f.screen, f.widget, f.message))
                .collect();
            assert!(errs.is_empty(), "ui_check failed on {map_id}:\n{}", errs.join("\n"));
        }
    }

    // Invalid map id and mutually exclusive map+data return structured errors.
    let (err, j) = tool_json(&mut game, &mut world, &clock, false, "play_new", r#"{"seed": 1, "map": "map_99"}"#);
    assert!(err && j.get("error").and_then(Json::as_str) == Some("unknown_map"), "{j}");
    let (err, j) = tool_json(&mut game, &mut world, &clock, false, "play_new", r#"{"seed": 1, "map": "map_2", "data": "."}"#);
    assert!(err && j.get("error").and_then(Json::as_str) == Some("bad_argument"), "{j}");
}

#[test]
fn fulmen_flash_governor_enforces_wcag_3_flashes_per_second() {
    let content = Arc::new(MapCatalog::load_builtin("map_2").unwrap());
    let mut state = State::new(Arc::clone(&content), 7);
    let mut evs = Vec::new();
    state.apply(&Command::CallWave, &mut evs).unwrap();
    for _ in 0..90 {
        state.step(&[]);
        if !state.enemies().is_empty() {
            break;
        }
    }
    let enemy_id = state.enemies().first().expect("wave 1 spawned an enemy").id;
    let mut world = World::default();
    let mut scene = Scene::build(&mut GameWorld::new(&mut world), "sepulcra", &state);
    let stone_cell = content.map.cells().iter().find(|c| c.face == Face::Top && c.kind.buildable()).unwrap().id;
    let from = content.map.cell(stone_cell).pos;

    // Fire 12 simultaneous/rapid Fulmen lightning strikes inside a 0.6 s window (simulating
    // multiple Fulmen menhirs firing together): WCAG 2.3.1 caps admitted full flashes at <= 3/sec.
    for i in 0..12 {
        let ev = [Event::Struck {
            stone: stone_cell,
            enemy: enemy_id,
            from,
            damage: 16_000,
            link: 0,
        }];
        let t = 1.0 + i as f32 * 0.05;
        scene.sync(&mut GameWorld::new(&mut world), &state, &ev, t);
    }

    let gov = scene.flash_governor();
    assert!(gov.dimmed_total >= 9, "WCAG 2.3.1 must dim excess flashes beyond 3/s (dimmed_total={})", gov.dimmed_total);
    assert!(12 - gov.dimmed_total <= 3, "at most 3 full flashes/s admitted");
    let mut probe = gov.clone();
    let next = probe.admit(1.65, 0.30, true);
    assert!(next.governed && next.flashes_1s <= 3, "window strictly capped at <= 3/s: {next:?}");
}

#[test]
fn music_sets_and_campaign_story_narrator_preserve_simulation_determinism() {
    let (mut game, mut world, mut clock) = start_game("map_1", 123, false, true, false);
    assert_eq!(game.sfx_music_set_id(), "map1_set");
    assert!(game.campaign_story_loaded(), "campaign.story.json loaded via specula-fabula");

    // Switching maps swaps the active music set cleanly.
    let (err, _) = tool_json(&mut game, &mut world, &clock, false, "play_new", r#"{"seed": 123, "map": "map_2"}"#);
    assert!(!err);
    assert_eq!(game.sfx_music_set_id(), "map2_frost_set");

    let (err, _) = tool_json(&mut game, &mut world, &clock, false, "play_new", r#"{"seed": 123, "map": "map_3"}"#);
    assert!(!err);
    assert_eq!(game.sfx_music_set_id(), "map3_volcano_set");

    // Trigger narrator beats and verify deterministic babble + skip + zero impact on State::hash.
    let before_hash = game.state().hash();
    assert!(game.trigger_story_beat("map3_intro"));
    assert!(game.narrator_active());
    assert!(game.narrator_babble_count() >= 1, "unmuted narrator dispatches deterministic babble");
    assert!(game.trigger_story_beat("ending_wardens_triumph"));
    assert!(game.narrator_active());
    game.skip_narrator();
    assert!(!game.narrator_active(), "narrator caption banner is skippable");
    assert_eq!(game.state().hash(), before_hash, "story & babble never mutate simulation State::hash");

    // Step 30 ticks and verify bit-identical State::hash against a pure headless State without story/audio!
    let mut ref_state = State::new(Arc::new(MapCatalog::load_builtin("map_3").unwrap()), 123);
    for _ in 0..30 {
        game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
        clock.finish_tick();
        ref_state.step(&[]);
    }
    assert_eq!(game.state().hash(), ref_state.hash(), "presentation/music/story leave simulation hash bit-identical");

    // Muted session respects mute (never dispatches babble).
    let (mut muted, _, _) = start_game("map_2", 123, false, true, true);
    assert!(muted.trigger_story_beat("map2_intro"));
    assert_eq!(muted.narrator_babble_count(), 0, "--mute suppresses narrator babble");
}

#[test]
fn maps_2_and_3_round_trip_saves_even_from_a_map_1_host() {
    for (map_id, stones_to_place) in [("map_2", &["gelu", "fulmen"][..]), ("map_3", &["rogus", "sylva", "saxum"][..])] {
        let (mut game, mut world, mut clock) = start_game(map_id, 55, false, false, false);
        let content = Arc::clone(game.state().content_arc());
        let frags: Vec<_> = content
            .map
            .cells()
            .iter()
            .filter(|c| matches!(c.face, Face::Top | Face::Bottom) && c.kind.buildable() && content.map.blocking_prop(c.id).is_none())
            .map(|c| c.id)
            .collect();
        // Call Wave 1 early (+bonus dust) so we can afford all three stones and save mid-wave.
        let _ = game.command(&mut GameWorld::new(&mut world), Command::CallWave);
        for (i, stone_id) in stones_to_place.iter().enumerate() {
            let kind = content.stone_kind(stone_id).unwrap();
            game.command(&mut GameWorld::new(&mut world), Command::PlaceStone { cell: frags[i], stone: kind }).unwrap();
        }
        for _ in 0..60 {
            game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
            clock.finish_tick();
        }
        let saved_bytes = game.save_state().unwrap().unwrap();
        let expected_hash = game.state().hash();
        let expected_stones = game.state().stones().count();

        // Load the Map 2 / Map 3 save into a fresh Map 1 host!
        let (mut host, mut world2, clock2) = start_game("map_1", 1, false, false, false);
        let parsed = host.parse_state(&saved_bytes).unwrap_or_else(|e| panic!("cross-map load of {map_id} failed: {e}"));
        host.apply_state(&mut Ctx { world: GameWorld::new(&mut world2), clock: &clock2, agent: "sepulcra", windowed: false }, parsed);

        assert_eq!(host.state().content().theme.id, map_id);
        assert_eq!(host.state().hash(), expected_hash);
        assert_eq!(host.state().stones().count(), expected_stones);
        assert!(world2.find_path("/slab/bottom").is_ok(), "{map_id} 6-face slab restored on cross-map load");
    }
}
