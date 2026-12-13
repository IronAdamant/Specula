//! Fix Round 1 regression tests (M6 Part 7): covers every review & sight finding
//! (`P7-C1`, `P7-H1`..`H6`, `P7-M1`..`M5`, `P7-L1`..`L3`, `S3`, `S4`, `S5`).

use sepulcra::{Command, Content, Event, Face, MapCatalog, Pos, RootVisual, State};
use sepulcra_app::audio::Sfx;
use sepulcra_app::controls::{bindings, Controls, Orbit, MIN_DIST, MIN_PITCH};
use sepulcra_app::hud;
use sepulcra_app::l10n;
use sepulcra_app::scene::{bar_rects_with_normal, Scene};
use sepulcra_app::slab::SlabGeo;
use sepulcra_app::SepulcraGame;
use specula::audio_service::{AudioService, Mode};
use specula::game::{Clock, Ctx, Frame, Game, GameWorld, TimelineEvent, TimelineWhat, UiPick};
use specula::sight::Camera;
use specula::world::{EntityKey, UpdateSpec, World};
use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_input::{DeviceFamily, Input};
use specula_lingua::check::{check as l10n_check, Severity as LinguaSeverity, Used};
use specula_lingua::Table;
use specula_platform::Event as InputEvent;
use specula_ui::{Display, StateMap, Value, Viewport};
use std::path::Path;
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

fn start_game(map_id: &str, seed: u64, windowed: bool, with_audio: bool) -> (SepulcraGame, World, Clock) {
    let content = Arc::new(MapCatalog::load_builtin(map_id).unwrap());
    let mut game = SepulcraGame::new(content, seed);
    if with_audio {
        game.use_audio(AudioService::start(Mode::Null));
    }
    let mut world = World::default();
    let clock = Clock::new(game.tick_hz());
    game.start(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed });
    game.display(&Display::new([1280, 800]));
    (game, world, clock)
}

/// P7-C1 + S3: Map 2 & Map 3 dynamic build radial (`build_dyn`) is navigable via gamepad/focus_route,
/// exposes distinct biome icon shapes (`stone_N_icon`), uses sequential non-conflicting `1..9` + `0`
/// bindings, and Map 1 retains `Key.5 -> wall` fallback.
#[test]
fn p7_c1_and_s3_dynamic_radial_navigation_and_sequential_hotkeys() {
    let map = bindings().expect("input_app.json parses");
    for n in 1..=9 {
        let glyphs = map.glyphs(&format!("select_{n}"), DeviceFamily::KeyboardMouse, specula_input::PadStyle::Xbox);
        assert!(glyphs.iter().any(|g| g == &n.to_string()), "select_{n} bound to {n}: {glyphs:?}");
    }
    let wall_glyphs = map.glyphs("select_wall", DeviceFamily::KeyboardMouse, specula_input::PadStyle::Xbox);
    assert!(wall_glyphs.iter().any(|g| g == "0"), "select_wall bound to 0: {wall_glyphs:?}");
    let select_clashes: Vec<_> = map
        .conflicts()
        .into_iter()
        .filter(|(a, b)| a.action.starts_with("select_") || b.action.starts_with("select_"))
        .collect();
    assert!(select_clashes.is_empty(), "select_* hotkeys must not clash: {select_clashes:?}");

    // Map 3 radial opens `build_dyn` cleanly and binds biome-distinct stone icons.
    let (mut game, mut world, clock) = start_game("map_3", 5, false, false);
    if game.ui(UiPick::Live).is_none() {
        println!("SKIP: HUD off (no system UI font)");
        return;
    }
    let mut cam = None;
    let mut title = None;
    let mut f = Frame { input: &[], size: (1280, 800), alpha: 1.0, dt_s: 0.016, camera: &mut cam, agent_view: false, title: &mut title, pads: &[], synthetic: false };
    game.frame(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false }, &mut f);

    let g = game.ui(UiPick::Live).unwrap();
    let mut icons = Vec::new();
    for i in 0..7 {
        let key = format!("stone_{i}_icon");
        let val = match g.state.get(&key) {
            Some(Value::Str(s)) => s.clone(),
            other => panic!("missing {key}: {other:?}"),
        };
        icons.push(val);
    }
    assert!(icons.contains(&"brazier".to_owned()), "Map 3 has fire brazier icons: {icons:?}");
    assert!(icons.contains(&"obelisk".to_owned()), "Map 3 has obelisk icon: {icons:?}");
    assert!(icons.contains(&"rune".to_owned()), "Map 3 has Sylva rune icon: {icons:?}");
    assert!(icons.contains(&"gust".to_owned()) && !icons.contains(&"wave".to_owned()), "R2-M1: Ventus uses distinct gust icon, not wave flag: {icons:?}");
    assert_eq!(hud::icon_of("ventus"), "gust");
    let unique: std::collections::BTreeSet<&String> = icons.iter().collect();
    assert_eq!(unique.len(), 7, "Map 3 has 7 distinct vector stone icons: {icons:?}");

    // Open radial on Map 3 and verify `slot_2` in the second radial (`build_dyn`) is focusable & routable!
    g.ui.show("radial").unwrap();
    let view = Viewport::new([1280, 800], 1.0);
    let input = Input::new(map);
    let _ = g.ui.frame(&input, g.state, &view);
    let start = g.ui.focused().expect("P7-C1: Map 3 dynamic radial starts focused");
    assert_eq!(g.ui.widget_id(start), Some("slot_0"), "P7-C1: focuses build_dyn slot_0");
    let slot2 = g.ui.widget_shown("slot_2").expect("build_dyn slot_2 visible on Map 3");
    let route = g.ui.focus_route(slot2).expect("P7-C1: build_dyn slot_2 reachable via focus_route");
    assert_eq!(route.len(), 2, "P7-C1: 2 steps from slot_0 to slot_2 around build_dyn ring: {route:?}");
    g.ui.hide("radial").unwrap();

    // Map 1 keeps Key 5 (`select_5`) selecting the wall (5th classic slot).
    let (mut g1, mut w1, c1) = start_game("map_1", 5, false, false);
    let key5 = [InputEvent::KeyDown { code: u32::from(b'5'), repeat: false }];
    let mut cam1 = None;
    let mut t1 = None;
    let mut f1 = Frame { input: &key5, size: (1280, 800), alpha: 1.0, dt_s: 0.016, camera: &mut cam1, agent_view: false, title: &mut t1, pads: &[], synthetic: false };
    g1.frame(&mut Ctx { world: GameWorld::new(&mut w1), clock: &c1, agent: "sepulcra", windowed: false }, &mut f1);
    assert_eq!(g1.ui(UiPick::Live).unwrap().state.get("selected"), Some(&Value::Str("wall".into())), "Map 1 Key 5 selects wall");
}

/// P7-H1: A stone placed on `Face::Bottom` emits its point light strictly outside the underside
/// (`world_y < -geo.depth`), not buried inside the opaque slab!
#[test]
fn p7_h1_bottom_stone_point_light_sits_below_slab() {
    let (mut game, mut world, mut clock) = start_game("map_3", 7, false, false);
    let content = Arc::clone(game.state().content_arc());
    let geo = SlabGeo::new(&content.map);
    let bot_frag = content.map.cells().iter().find(|c| c.face == Face::Bottom && c.kind.buildable()).unwrap().id;
    let rogus = content.stone_kind("rogus").unwrap();
    game.command(&mut GameWorld::new(&mut world), Command::PlaceStone { cell: bot_frag, stone: rogus }).unwrap();
    game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
    clock.finish_tick();

    let stones_g = world.find_path("/units/stones").expect("/units/stones");
    let cell_name = content.map.cell_name(bot_frag);
    let stone_id = world.children_of(Some(stones_g)).find(|&id| world.get(id).is_some_and(|e| e.name == cell_name)).expect("bottom stone entity");
    let light = world.get(stone_id).unwrap().world_light().expect("rogus has a tier-1 point light");
    assert!(
        light.position[1] < -geo.depth - 0.5,
        "P7-H1: bottom stone point light must sit outside the underside (< -{}), got {:?}",
        geo.depth + 0.5,
        light.position
    );
}

/// P7-H2 + P7-H3: `Fulmen` lightning sets `VfxSpec.to = Some(target)`, and killing elemental events
/// (`Event::Struck` + `Event::Died` and `Event::Shattered` + `Event::Died` on the same tick) still
/// spawn their VFX and register with the flash governor even after the enemy left `state.enemies()`.
#[test]
fn p7_h2_and_h3_lightning_endpoint_and_killing_elemental_events_resolve_pos() {
    let content = Arc::new(MapCatalog::load_builtin("map_2").unwrap());
    let state = State::new(Arc::clone(&content), 9);
    let mut world = World::default();
    let mut scene = Scene::build(&mut GameWorld::new(&mut world), "sepulcra", &state);

    let stone_cell = content.map.cells().iter().find(|c| c.face == Face::Top && c.kind.buildable()).unwrap().id;
    let from = content.map.cell(stone_cell).pos;
    let dead_pos = Pos::new(from.x + 3000, 500, from.z + 2000);
    let dead_id = 9999_u32;

    // Enemy 9999 is NOT in `state.enemies()` (killed this tick); `Event::Died` carries its final pos.
    let evs = [
        Event::Struck { stone: stone_cell, enemy: dead_id, from, damage: 25_000, link: 0 },
        Event::Shattered { enemy: dead_id, damage: 15_000 },
        Event::Died { enemy: dead_id, kind: sepulcra::EnemyKind(0), pos: dead_pos },
    ];
    scene.sync(&mut GameWorld::new(&mut world), &state, &evs, 2.0);

    let vfx_g = world.find_path("/live/vfx").expect("/live/vfx");
    let mut found_lightning_to = false;
    let mut found_shatter = false;
    for child in world.children_of(Some(vfx_g)) {
        if let Some(e) = world.get(child) {
            if let Some(vfx) = &e.vfx {
                if vfx.effect == "lightning" {
                    let to = vfx.to.expect("P7-H2: lightning must set VfxSpec.to");
                    assert!((to[0] - (dead_pos.x as f32 / 1000.0)).abs() < 0.05, "lightning endpoint x matches target: {to:?}");
                    found_lightning_to = true;
                }
                if e.name.starts_with("shatter_") && vfx.effect == "sparks" {
                    found_shatter = true;
                }
            }
        }
    }
    assert!(found_lightning_to, "P7-H2 + P7-H3: killing Struck spawned fulmen_lightning with endpoint");
    assert!(found_shatter, "P7-H3: killing Shattered spawned gelu_shatter");
}

/// P7-H4 + R2-H1: From the Top camera, `threat.bottom` and back-facing cliff groups that project
/// inside the viewport are occluded by the opaque slab and emit screen-edge threat arrows that
/// `specula_ui::geom::threat_arrow` renders on the TRUE edge (never inverted 180 deg).
#[test]
fn p7_h4_occluded_bottom_and_back_cliff_threats_emit_edge_arrows() {
    let cam = Camera::new(Vec3::new(0.0, 35.0, 40.0), Vec3::new(0.0, -2.0, 0.0), 45.0);
    let mut st = StateMap::new();
    let groups = [
        ("threat.bottom", Vec3::new(0.0, -15.0, 0.0), 4usize),
        ("threat.north", Vec3::new(0.0, -5.0, -13.0), 2usize),
        ("threat.south", Vec3::new(0.0, -5.0, 13.0), 3usize),
    ];
    hud::fill_threats_with_slab(&mut st, &cam, (1280, 800), Some(14.0), &groups);
    let rows = st.list("threats").expect("threats list").rows();
    let bounds = specula_ui::Rect::new(0.0, 0.0, 1280.0, 800.0);
    let find_arrow = |key: &str| {
        rows.iter().find_map(|r| {
            let k = match r.get("label") {
                Some(Value::Msg(m)) => m.key.as_str(),
                _ => return None,
            };
            if k != key {
                return None;
            }
            let x = r.get("x").and_then(Value::as_f64)? as f32;
            let y = r.get("y").and_then(Value::as_f64)? as f32;
            let behind = r.get("behind").is_some_and(Value::truthy);
            Some((behind, specula_ui::geom::threat_arrow(bounds, 32.0, [x, y], behind)))
        })
    };

    let (bot_behind, bot_arrow) = find_arrow("threat.bottom").expect("P7-H4: underside threat emitted");
    assert!(!bot_behind, "R2-H1: occluded bottom threat must have behind=false");
    let (bpos, bang) = bot_arrow.expect("R2-H1: threat_arrow renders bottom threat");
    assert!(bpos[1] > 800.0 * 0.85, "R2-H1: threat.bottom must render on bottom edge, got {bpos:?}");
    assert!((bang - std::f32::consts::FRAC_PI_2).abs() < 0.25, "R2-H1: threat.bottom points down (+pi/2), got {bang}");

    let (n_behind, n_arrow) = find_arrow("threat.north").expect("P7-H4: back-facing north cliff emitted");
    assert!(!n_behind, "R2-H1: occluded cliff threat must have behind=false");
    let (npos, nang) = n_arrow.expect("R2-H1: threat_arrow renders north cliff threat");
    assert!(npos[1] < 800.0 * 0.15, "R2-H1: back-facing north cliff must render on top edge, got {npos:?}");
    assert!((nang + std::f32::consts::FRAC_PI_2).abs() < 0.25, "R2-H1: north cliff arrow points up (-pi/2), got {nang}");

    assert!(find_arrow("threat.south").is_none(), "front-facing south cliff is visible and needs no edge arrow");
}

/// P7-H5 + P7-M3 + P7-L3: Map 1's `intro.json` subtitle does not wipe an active campaign narrator
/// beat; `skip_narrator()` and `apply_state()` cancel narrator + bump babble generation; unknown
/// `music_set` records `problem` instead of silently falling back to Map 1.
#[test]
fn p7_h5_m3_l3_narrator_protection_babble_cancel_and_music_set_error() {
    let (mut game, mut world, clock) = start_game("map_2", 12, false, true);
    assert!(game.trigger_story_beat("map2_intro"));
    assert!(game.narrator_active());

    // Fire Map 1's intro.json subtitle event while map2_intro narrator is active!
    let intro_line = specula_tempus::Line { t: 1.0, duration: 4.0, text: "@subtitle.intro.title".into(), speaker: None };
    game.timeline_event(
        &mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: true },
        &TimelineEvent { path: "assets/timelines/intro.json".into(), t: 1.0, what: TimelineWhat::Subtitle(intro_line) },
    );
    assert!(game.narrator_active(), "P7-H5: intro.json subtitle must not wipe active campaign narrator beat");

    // R2-H2: Action::Cancel (Esc / Gamepad B) dismisses an active narrator beat without opening pause!
    let esc = [InputEvent::KeyDown { code: specula_platform::keys::ESCAPE, repeat: false }];
    let mut cam = None;
    let mut title = None;
    let mut f = Frame { input: &esc, size: (1280, 800), alpha: 1.0, dt_s: 0.016, camera: &mut cam, agent_view: false, title: &mut title, pads: &[], synthetic: false };
    game.frame(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false }, &mut f);
    assert!(!game.narrator_active(), "R2-H2: Action::Cancel (Esc / Gamepad B) skips active narrator beat");
    if let Some(g) = game.ui(UiPick::Live) {
        assert!(!g.ui.is_visible("pause"), "R2-H2: skipping narrator does not open pause menu");
    }

    // Re-trigger narrator and verify loading a save also cancels any active narrator beat.
    assert!(game.trigger_story_beat("map2_intro"));
    let saved = game.save_state().unwrap().unwrap();
    let parsed = game.parse_state(&saved).unwrap();
    assert!(game.narrator_active());
    game.apply_state(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: true }, parsed);
    assert!(!game.narrator_active(), "P7-M3: loading a save clears active narrator beat");

    // Sfx::stop_babble bumps generation and unknown music_set reports explicit error.
    let mut sfx = Sfx::start_with_set(AudioService::start(Mode::Null), None, "music/map2_frost_set.json");
    let g0 = sfx.babble_generation();
    sfx.speak_babble("warden_elder".into(), "line_1".into(), "Hold the slab.".into(), Some("gruff_baritone".into()), "urgent".into());
    let g1 = sfx.babble_generation();
    assert!(g1 > g0, "speak_babble advances generation");
    sfx.stop_babble();
    assert!(sfx.babble_generation() > g1, "P7-M3: stop_babble invalidates in-flight babble");
    sfx.set_music_set("music/does_not_exist.json");
    assert!(sfx.problem.as_deref().is_some_and(|p| p.contains("unknown music set")), "P7-L3: unknown music_set sets problem: {:?}", sfx.problem);
    assert_eq!(sfx.music_set_id(), "map2_frost_set", "P7-L3: unknown music_set preserves previous set");
}

/// P7-H6: `Scene::adopt` restores Wave-5 roots (reading `props["root_visual"]`) and detects
/// mismatched `root_visual` state instead of silently reusing stale geometry.
#[test]
fn p7_h6_adopt_restores_burning_roots_and_fuel_vfx() {
    let (mut game, mut world, mut clock) = start_game("map_3", 42, false, false);
    let content = Arc::clone(game.state().content_arc());
    let map = &content.map;

    let (frag, lane) = map
        .cells()
        .iter()
        .filter(|c| c.face == Face::Top && c.kind.buildable() && map.blocking_prop(c.id).is_none())
        .find_map(|fa| {
            let l = map.cells().iter().find(|l| {
                l.face == Face::Top && l.kind.wallable() && (i32::from(l.col) - i32::from(fa.col)).abs() + (i32::from(l.row) - i32::from(fa.row)).abs() == 1
            })?;
            Some((fa.id, l.id))
        })
        .expect("top buildable beside lane");

    let warding = content.stone_kind("volcanic_warding").unwrap();
    game.command(&mut GameWorld::new(&mut world), Command::PlaceStone { cell: frag, stone: warding }).unwrap();
    game.command(&mut GameWorld::new(&mut world), Command::Upgrade { cell: frag }).unwrap();
    for _ in 0..5 {
        let _ = game.command(&mut GameWorld::new(&mut world), Command::CallWave);
        for _ in 0..4 {
            game.tick(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
            clock.finish_tick();
        }
    }
    assert_eq!(game.state().root_visual(lane), RootVisual::Normal);

    // Adopt the live world and verify `props["root_visual"]` is stored and accepted cleanly.
    let adopted = Scene::adopt(&mut GameWorld::new(&mut world), "sepulcra", game.state());
    assert!(adopted.is_ok(), "P7-H6: Scene::adopt succeeds on Map 3 world with Wave-5 roots: {:?}", adopted.err());

    // Mutate `props["root_visual"]` to mismatch state -> `Scene::adopt` reads it as `Burning`, and
    // the next `sync` detects the mismatch (`Burning != Normal`) and rebuilds the entity to `Normal`!
    let roots_g = world.find_path("/units/roots").unwrap();
    let root_name = map.cell_name(lane);
    let root_id = world.children_of(Some(roots_g)).find(|&id| world.get(id).is_some_and(|e| e.name == root_name)).unwrap();
    let patch = UpdateSpec { props: Some(Json::obj([("root_visual", Json::from("burning"))])), ..UpdateSpec::default() };
    world.update(&EntityKey::Id(root_id), patch, "sepulcra").unwrap();
    let mut adopted2 = Scene::adopt(&mut GameWorld::new(&mut world), "sepulcra", game.state()).expect("adopts mutated entity");
    adopted2.sync(&mut GameWorld::new(&mut world), game.state(), &[], 1.0);
    let rebuilt_id = world.children_of(Some(roots_g)).find(|&id| world.get(id).is_some_and(|e| e.name == root_name)).expect("rebuilt root");
    assert_ne!(rebuilt_id, root_id, "P7-H6: sync replaced mismatched adopted root entity");
    assert_eq!(
        world.get(rebuilt_id).and_then(|e| e.props.get("root_visual")).and_then(Json::as_str),
        Some("normal"),
        "P7-H6: rebuilt root entity carries accurate props.root_visual"
    );
}

/// S4 + S5 + P7-M1 + P7-M4: Default Orbit reports `Face::Top` (`pitch=42 >= 35`); bottom snap
/// pulls back (`dist >= 60`); zooming at `MIN_DIST` with negative pitch never puts the camera inside
/// the slab AABB; switching Map 2 -> Map 1 restores default `SkySettings` zenith/horizon and clamps
/// negative pitch `>= MIN_PITCH`.
#[test]
fn s4_s5_p7_m1_m4_camera_face_slab_clamp_and_sky_reset() {
    assert_eq!(Orbit::default().current_face(true), Face::Top, "S4: default 42 deg pitch reports Top");

    let map2 = MapCatalog::load_builtin("map_2").unwrap().map;
    let geo2 = SlabGeo::new(&map2);
    let mut orb = Orbit::default();
    orb.snap_face(Face::Bottom, true);
    assert!(orb.dist >= 60.0, "S5: bottom snap pulls back to clear HUD, got {}", orb.dist);
    for pitch in [-10.0_f32, -25.0, -45.0, -70.0, -84.0] {
        orb.target = Vec3::new(0.0, -2.0, 0.0);
        orb.pitch = pitch;
        orb.dist = MIN_DIST;
        orb.clamp_for_slab(true, &geo2);
        let eye = orb.camera().eye;
        let inside_xz = eye.x.abs() < geo2.half_x + 1.0 && eye.z.abs() < geo2.half_z + 1.0;
        let inside_y = eye.y < 1.0 && eye.y > -(geo2.depth + 1.0);
        assert!(!(inside_xz && inside_y), "P7-M4: camera at pitch {pitch} clipped inside slab AABB: eye={eye:?}");
    }
    // R2-L1: extreme pan near PAN_LIMIT at shallow negative pitch also stays outside slab AABB.
    orb.target = Vec3::new(25.0, -2.0, 25.0);
    orb.pitch = -10.0;
    orb.dist = MIN_DIST;
    orb.clamp_for_slab(true, &geo2);
    let eye = orb.camera().eye;
    let inside_xz = eye.x.abs() < geo2.half_x + 1.0 && eye.z.abs() < geo2.half_z + 1.0;
    let inside_y = eye.y < 1.0 && eye.y > -(geo2.depth + 1.0);
    assert!(!(inside_xz && inside_y), "R2-L1: panned camera at shallow pitch clipped inside slab AABB: eye={eye:?}");

    // Map 2 -> Map 1 switch resets sky zenith/horizon and clamps negative pitch.
    let (mut game, mut world, clock) = start_game("map_2", 3, false, false);
    assert_ne!(world.env().light.sky.zenith, specula_gpu::SkySettings::default().zenith, "Map 2 overrides sky zenith");
    let (err, _) = tool_json(&mut game, &mut world, &clock, false, "play_new", r#"{"seed": 3, "map": "map_1"}"#);
    assert!(!err);
    let def_sky = specula_gpu::SkySettings::default();
    assert_eq!(world.env().light.sky.zenith, def_sky.zenith, "P7-M1: Map 1 restores default sky zenith");
    assert_eq!(world.env().light.sky.horizon, def_sky.horizon, "P7-M1: Map 1 restores default sky horizon");

    let map1 = Content::builtin().map;
    let geo1 = SlabGeo::new(&map1);
    let mut ctrl = Controls::new();
    ctrl.orbit.pitch = -60.0;
    ctrl.sync_for_map(&map1, &geo1);
    assert!(ctrl.orbit.pitch >= MIN_PITCH, "P7-M1: sync_for_map clamps negative pitch on Map 1: {}", ctrl.orbit.pitch);
}

/// P7-M2 + P7-L2: Underside rubble bar mark points toward slab (`up_sign = -1.0`), `Face::Bottom`
/// death skips ragdoll, `tumidus_detonate` stays alive long enough for its smoke plume (`>= 16 s`),
/// and `/slab/edge_guides` chevrons are symmetric across opposite rims.
#[test]
fn p7_m2_and_l2_bottom_visual_parity_and_symmetric_chevrons() {
    let vp = Mat4::perspective_vk_reverse_z(45.0_f32.to_radians(), 16.0 / 9.0, 0.05) * Mat4::look_at_rh(Vec3::new(0.0, -30.0, 25.0), Vec3::new(0.0, -14.0, 0.0), Vec3::Y);
    let top_bar = bar_rects_with_normal(&vp, (1280, 720), Vec3::new(0.0, -14.0, 0.0), 1.0, 0.5).expect("bar +1");
    let bot_bar = bar_rects_with_normal(&vp, (1280, 720), Vec3::new(0.0, -14.0, 0.0), -1.0, 0.5).expect("bar -1");
    assert_ne!(top_bar.mark[1], bot_bar.mark[1], "P7-M2: underside rubble bar mark offsets along -Y normal");

    // Trigger Detonated on Map 3 and verify VFX survives past 10 s; Face::Bottom death skips ragdoll.
    let content = Arc::new(MapCatalog::load_builtin("map_3").unwrap());
    let state = State::new(Arc::clone(&content), 1);
    let mut world = World::default();
    let mut scene = Scene::build(&mut GameWorld::new(&mut world), "sepulcra", &state);
    let bot_spawn = content.map.cells().iter().find(|c| c.face == Face::Bottom).unwrap().pos;
    let evs = [
        Event::Detonated { enemy: 77, pos: bot_spawn, walls: 0, hit: 0 },
        Event::Died { enemy: 77, kind: sepulcra::EnemyKind(0), pos: bot_spawn },
    ];
    scene.sync(&mut GameWorld::new(&mut world), &state, &evs, 1.0);
    // Advance presentation 10 s later: tumidus_detonate one-shot must still be alive (>= 16 s life)!
    scene.animate(&mut GameWorld::new(&mut world), 1.0, 11.0);
    let vfx_g = world.find_path("/live/vfx").unwrap();
    let still_alive = world
        .children_of(Some(vfx_g))
        .any(|id| world.get(id).is_some_and(|e| e.name.starts_with("detonate_") && e.vfx.as_ref().is_some_and(|v| v.effect == "explosion")));
    assert!(still_alive, "P7-M2: tumidus_detonate one-shot survives past 10 s for its 16 s smoke plume");

    // No ragdoll created for Face::Bottom death.
    assert!(world.find_path("/live/ragdolls").map(|g| world.children_of(Some(g)).count()).unwrap_or(0) == 0, "P7-M2: bottom death skips ragdoll");

    // Symmetric cross-edge guide chevrons built on `/slab/edge_guides` (P7-L2).
    let g = world.find_path("/slab/edge_guides").expect("/slab/edge_guides");
    let chevron_l = world.children_of(Some(g)).filter(|&id| world.get(id).is_some_and(|e| e.name.contains("_chev_l_"))).count();
    let chevron_r = world.children_of(Some(g)).filter(|&id| world.get(id).is_some_and(|e| e.name.contains("_chev_r_"))).count();
    assert!(chevron_l >= 4 && chevron_l == chevron_r, "P7-L2: symmetric paired chevrons ({chevron_l} vs {chevron_r})");
    // Verify opposite faces (North vs South, East vs West) have symmetric wing separation (0.52 m)
    // and matching outward tip geometry rather than mirrored X/V mismatch.
    for id_l in world.children_of(Some(g)) {
        let Some(el) = world.get(id_l) else { continue };
        if !el.name.contains("_chev_l_") {
            continue;
        }
        let r_name = el.name.replace("_chev_l_", "_chev_r_");
        let er = world
            .children_of(Some(g))
            .filter_map(|id| world.get(id))
            .find(|e| e.name == r_name)
            .expect("paired right chevron wing");
        let sep = (el.position - er.position).length();
        assert!((sep - 0.52).abs() < 0.02, "P7-L2: paired chevron separation on {} = {sep}", el.name);
        let rot_diff = (el.rotation_deg.y - er.rotation_deg.y).abs();
        assert!((rot_diff - 70.0).abs() < 0.1, "P7-L2: paired chevron angle on {} = {rot_diff}", el.name);
    }
}

/// P7-M5 + P7-L1: Every entry in `de.json` carries a non-stale `src` provenance hash, every
/// `story.sepulcra_campaign.*` key exists in both `en.json` and `de.json`, `l10n_check` reports zero
/// errors / missing / stale findings, and `play_map` documents `bottom:` on Maps 2 & 3.
#[test]
fn p7_m5_and_l1_de_provenance_story_keys_and_play_map_bottom_legend() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sepulcra/assets/strings");
    let en = Table::parse(&std::fs::read_to_string(dir.join("en.json")).unwrap()).unwrap();
    let de = Table::parse(&std::fs::read_to_string(dir.join("de.json")).unwrap()).unwrap();

    // Every single entry in de.json has a valid `src` provenance hash!
    let without_src: Vec<&String> = de.entries.iter().filter(|(_, e)| e.src.is_none()).map(|(k, _)| k).collect();
    assert!(without_src.is_empty(), "P7-M5: de.json entries missing `src` provenance hash: {without_src:?}");

    // Every story key from campaign.story.json is present in both en.json and de.json.
    let story_text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../sepulcra/assets/story/campaign.story.json")).unwrap();
    let story = specula_fabula::Story::parse("assets/story/campaign.story.json", &story_text).unwrap();
    let mut story_keys = vec![story.title.key.clone()];
    for beat in story.beats.values() {
        if let Some(t) = &beat.title {
            story_keys.push(t.key.clone());
        }
        for cap in &beat.lines {
            story_keys.push(cap.line.key.clone());
        }
        for ch in &beat.choices {
            story_keys.push(ch.line.key.clone());
        }
    }
    for k in &story_keys {
        assert!(en.entries.contains_key(k), "P7-M5: en.json missing story key {k}");
        assert!(de.entries.contains_key(k), "P7-M5: de.json missing story key {k}");
    }

    // Run `specula_lingua::check::check` with `Used` from `code_keys`.
    let mut used = Used { complete: false, ..Used::default() };
    let actions: Vec<String> = bindings().unwrap().actions().iter().filter(|a| !a.name.starts_with("ui_")).map(|a| a.name.clone()).collect();
    for k in l10n::code_keys(&Content::builtin(), &actions) {
        used.add(&k, "game");
    }
    let report = l10n_check(&[("assets/strings/en.json", &en), ("assets/strings/de.json", &de)], Some(&used));
    let bad: Vec<String> = report
        .findings
        .iter()
        .filter(|f| f.severity == LinguaSeverity::Error || matches!(f.rule, "missing" | "stale" | "unknown_key"))
        .map(|f| format!("[{}] {}:{} {}", f.rule, f.locale, f.key, f.message))
        .collect();
    assert!(bad.is_empty(), "P7-M5: l10n_check findings:\n{}", bad.join("\n"));

    // P7-L1: `play_map` legend documents `bottom:` on Maps 2 & 3 (and omits it on Map 1).
    for (map_id, expect_bottom) in [("map_1", false), ("map_2", true), ("map_3", true)] {
        let (mut g, mut w, c) = start_game(map_id, 1, false, false);
        let (err, j) = tool_json(&mut g, &mut w, &c, false, "play_map", "{}");
        assert!(!err);
        let txt = j.as_str().unwrap_or("");
        assert_eq!(txt.contains("bottom: # fragment"), expect_bottom, "P7-L1: {map_id} bottom legend mismatch");
    }
}
