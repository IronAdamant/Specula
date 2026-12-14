//! Steam Deck / controller-only and 800p legibility verification for Sepulcra (M6 Part 8).
//!
//! 1. `controller_only_playthrough_exercises_full_game_loop`: drives a windowed `SepulcraGame`
//!    at 1280x800 strictly via `GamepadState` (`Event` slice is always empty — zero keyboard or
//!    mouse events!) through Title -> Map 2 (6-face) select -> Start -> right-stick camera orbit
//!    -> `Face::Bottom` / `Face::Top` snaps -> left-stick cursor aiming -> stone placement,
//!    upgrade and sell -> wave call + live combat ticks -> Pause -> Settings toggle + persistence
//!    -> Resume.
//! 2. `handheld_800p_ui_is_legible_with_zero_clipping_or_overlap`: verifies every screen across
//!    Map 1, Map 2, and Map 3 at 1280x800 (1.0x and Steam Deck's 1.15x default) has zero
//!    `specula_ui::check` errors and >= 12 px physical font height for every theme text role.

use sepulcra::map::Face;
use sepulcra::Content;
use sepulcra_app::settings::Settings;
use sepulcra_app::SepulcraGame;
use specula::game::{Clock, Ctx, Frame, Game, GameWorld, SettingsStore, TimelineEvent, TimelineRequest, TimelineWhat, UiPick};
use specula::sight::Camera;
use specula::world::World;
use specula_core::Json;
use specula_platform::{DeadZones, GamepadButton, GamepadState, RawGamepad};
use specula_ui::check::{check_with, CheckOpts, Severity, Target};
use specula_ui::geom::Dir;
use specula_ui::{Display, Panel};
use std::sync::Arc;

struct PadHost {
    game: SepulcraGame,
    world: World,
    clock: Clock,
    size: (u32, u32),
    cam: Option<Camera>,
    dead_zones: DeadZones,
}

impl PadHost {
    fn new_deck_windowed() -> Option<PadHost> {
        let mut game = SepulcraGame::new(Arc::new(Content::builtin()), 7);
        let mut world = World::default();
        let clock = Clock::new(game.tick_hz());
        let store = SettingsStore { kind: "per_user", agents_save: false, problem: None };
        game.use_settings(None, &store);
        game.start(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: true });
        let deck = Display { panel: Some(Panel { size: [1280, 800], diagonal_in: 7.0, touch: true }), ..Display::new([1280, 800]) };
        game.display(&deck);
        if game.ui(UiPick::Live).is_none() {
            println!("SKIP: the HUD is off (no UI font available)");
            return None;
        }
        Some(PadHost { game, world, clock, size: (1280, 800), cam: None, dead_zones: DeadZones::default() })
    }

    /// Drives one real window frame with ONLY gamepad state and an empty keyboard/mouse `Event` slice.
    fn frame_raw(&mut self, raw: RawGamepad) {
        let pad = GamepadState::from_raw(raw, &self.dead_zones);
        let pads = [pad];
        let PadHost { game, world, clock, size, cam, .. } = self;
        let mut title = None;
        let mut f = Frame { input: &[], size: *size, alpha: 1.0, dt_s: 0.016, camera: cam, agent_view: false, title: &mut title, pads: &pads, synthetic: false };
        game.frame(&mut Ctx { world: GameWorld::new(world), clock, agent: "sepulcra", windowed: true }, &mut f);
    }

    fn idle_frame(&mut self) {
        self.frame_raw(RawGamepad::default());
    }

    fn press(&mut self, buttons: u32) {
        self.frame_raw(RawGamepad { buttons, ..RawGamepad::default() });
        self.idle_frame();
        self.idle_frame();
    }

    fn press_btn(&mut self, button: GamepadButton) {
        self.press(button.bit());
    }

    fn tick(&mut self) {
        let PadHost { game, world, clock, .. } = self;
        game.tick(&mut Ctx { world: GameWorld::new(world), clock, agent: "sepulcra", windowed: true });
        clock.finish_tick();
    }

    fn top(&mut self) -> String {
        let g = self.game.ui(UiPick::Live).expect("HUD on");
        g.ui.visible_screens().filter(|s| *s != "subtitles").last().unwrap_or("").to_owned()
    }

    /// Walks D-pad focus route to `id` strictly via `GamepadButton::Dpad*` presses.
    fn focus(&mut self, id: &str) {
        for _ in 0..32 {
            let screen = self.top();
            let next = {
                let g = self.game.ui(UiPick::Live).expect("HUD on");
                let w = g.ui.widget_shown(id).unwrap_or_else(|| panic!("widget {id:?} not shown on {screen}"));
                g.ui.focus_route(w).unwrap_or_else(|e| panic!("focus_route({id}): {e}")).first().copied()
            };
            let Some(dir) = next else { return };
            let btn = match dir {
                Dir::Up => GamepadButton::DpadUp,
                Dir::Down => GamepadButton::DpadDown,
                Dir::Left => GamepadButton::DpadLeft,
                Dir::Right => GamepadButton::DpadRight,
            };
            self.press_btn(btn);
        }
        panic!("gamepad D-pad never reached widget {id:?}");
    }

    /// Completes any pending intro timeline as a gamepad skip (matching engine timeline skip behavior).
    fn skip_intro_if_playing(&mut self) {
        let mut reqs = Vec::new();
        self.game.timeline_requests(&mut reqs);
        for req in reqs {
            if let TimelineRequest::Play { path, .. } = req {
                let ev = TimelineEvent { path, t: 0.1, what: TimelineWhat::Ended { how: "skipped", error: None } };
                let PadHost { game, world, clock, .. } = self;
                game.timeline_event(&mut Ctx { world: GameWorld::new(world), clock, agent: "sepulcra", windowed: true }, &ev);
                // Swallow frame after skip, as the engine delivers.
                self.idle_frame();
            }
        }
    }

    /// Sweeps the left analog stick in a deterministic spiral/grid pattern until the gamepad
    /// cursor hovers an empty buildable cell on `want_face` (using only stick input, no mouse).
    fn aim_buildable_cell(&mut self, want_face: Face) -> sepulcra::CellId {
        let sweeps: &[(i16, i16, usize)] = &[
            (0, 0, 2),
            (24000, 0, 12),
            (0, -24000, 12),
            (-24000, 0, 24),
            (0, 24000, 24),
            (24000, 0, 32),
            (0, -24000, 28),
            (-24000, 14000, 28),
            (18000, 18000, 24),
        ];
        for &(lx, ly, steps) in sweeps {
            for _ in 0..steps {
                self.frame_raw(RawGamepad { left_x: lx, left_y: ly, ..RawGamepad::default() });
                if let Some(cell) = self.game.controls_mut().hover {
                    let s = self.game.state();
                    let info = s.content().map.cell(cell);
                    let occupied = s.stones().any(|(c, _)| c == cell) || s.walls().any(|(c, _)| c == cell);
                    let blocked = s.content().map.props_on(cell).next().is_some();
                    if info.face == want_face && info.kind.buildable() && !occupied && !blocked {
                        // Let stick return to neutral while keeping pad_cursor on this cell.
                        self.idle_frame();
                        if self.game.controls_mut().hover == Some(cell) {
                            return cell;
                        }
                    }
                }
            }
        }
        panic!("left-stick sweep did not find a buildable cell on {want_face:?}; last hover={:?}", self.game.controls_mut().hover);
    }
}

#[test]
fn controller_only_playthrough_exercises_full_game_loop() {
    let Some(mut h) = PadHost::new_deck_windowed() else { return };
    h.idle_frame();
    assert_eq!(h.top(), "title", "windowed launch opens on title screen");
    assert_eq!(h.game.ui(UiPick::Live).unwrap().user_scale, 1.15, "Steam Deck defaults to 1.15x UI scale");

    // 1. Title -> select Map 2 (6-face Frozen Wasteland) and start strictly via D-pad + South.
    h.focus("title_map_2");
    h.press_btn(GamepadButton::South);
    assert!(h.game.state().content().map.has_bottom(), "Map 2 must be a 6-face slab with Face::Bottom");
    h.focus("start");
    h.press_btn(GamepadButton::South);
    h.skip_intro_if_playing();
    h.idle_frame();
    assert_eq!(h.top(), "hud", "starting from title reaches gameplay HUD");

    // 2. Right analog stick orbits the camera smoothly.
    let yaw_before = h.game.controls_mut().orbit.yaw;
    for _ in 0..10 {
        h.frame_raw(RawGamepad { right_x: 26000, right_y: -6000, ..RawGamepad::default() });
    }
    h.idle_frame();
    let yaw_after = h.game.controls_mut().orbit.yaw;
    assert!((yaw_after - yaw_before).abs() > 1.0, "right stick must orbit yaw ({yaw_before} -> {yaw_after})");

    // 3. Snap to Face::Bottom via LB + DpadDown chord, then back to Face::Top via LB + DpadUp.
    h.press(GamepadButton::LeftBumper.bit() | GamepadButton::DpadDown.bit());
    for _ in 0..45 {
        h.idle_frame();
    }
    assert_eq!(h.game.controls_mut().orbit.current_face(true), Face::Bottom, "LB+DpadDown snaps camera to Face::Bottom on 6-face map");
    assert!(h.game.controls_mut().orbit.pitch < -35.0, "pitch must look at underside: {}", h.game.controls_mut().orbit.pitch);

    h.press(GamepadButton::LeftBumper.bit() | GamepadButton::DpadUp.bit());
    for _ in 0..45 {
        h.idle_frame();
    }
    assert_eq!(h.game.controls_mut().orbit.current_face(true), Face::Top, "LB+DpadUp snaps camera back to Face::Top");

    // 4. Left-stick cursor aims onto a buildable Top cell; North opens radial menu, South carves stone.
    let target_cell = h.aim_buildable_cell(Face::Top);
    let dust_before = h.game.state().dust();
    assert_eq!(h.game.state().stones().count(), 0);

    h.press_btn(GamepadButton::North);
    assert_eq!(h.top(), "radial", "North opens radial build menu");
    h.focus("slot_0");
    h.press_btn(GamepadButton::South);
    h.idle_frame();
    assert_eq!(h.top(), "hud", "carving from radial closes menu back to HUD");
    assert_eq!(h.game.state().stones().count(), 1, "stone carved via gamepad radial on {target_cell:?}");
    assert!(h.game.state().dust() < dust_before, "carving spends dust");
    let (built_cell, tier_before) = h.game.state().stones().next().map(|(c, st)| (c, st.tier)).unwrap();
    assert_eq!(built_cell, target_cell, "stone placed at the gamepad-hovered cell");

    // 5. Upgrade the stone via GamepadButton::West while hovering it, then sell via GamepadButton::Back.
    assert_eq!(h.game.controls_mut().hover, Some(built_cell));
    h.press_btn(GamepadButton::West);
    let tier_after = h.game.state().stones().next().map(|(_, st)| st.tier).unwrap();
    assert_eq!(tier_after, tier_before + 1, "West upgrades hovered stone");
    let dust_after_upgrade = h.game.state().dust();
    h.press_btn(GamepadButton::Back);
    assert_eq!(h.game.state().stones().count(), 0, "Back sells hovered stone");
    assert!(h.game.state().dust() > dust_after_upgrade, "selling refunds dust");

    // 6. Place one stone directly with South (quick-place) so defences are active, then call wave via L3.
    h.press_btn(GamepadButton::South);
    assert_eq!(h.game.state().stones().count(), 1, "South quick-places selected stone at hovered cell");
    let wave_before = h.game.state().wave();
    h.press_btn(GamepadButton::LeftStick);
    for _ in 0..90 {
        h.tick();
        h.idle_frame();
    }
    assert!(h.game.state().wave() > wave_before || !h.game.state().enemies().is_empty(), "L3 calls wave and combat simulation runs");

    // 7. Start -> Pause -> Settings -> toggle Reduced Motion -> East back to Pause -> East back to HUD.
    h.press_btn(GamepadButton::Start);
    assert_eq!(h.top(), "pause", "Start opens pause menu");
    let tick_paused = h.game.state().tick();
    for _ in 0..10 {
        h.tick();
    }
    assert_eq!(h.game.state().tick(), tick_paused, "simulation holds while paused");

    h.focus("settings");
    h.press_btn(GamepadButton::South);
    assert_eq!(h.top(), "settings", "South opens settings screen");
    h.focus("motion");
    h.press_btn(GamepadButton::South);
    let saved_text = h.game.take_settings().expect("player gamepad toggle persists settings");
    let saved = Settings::parse(&saved_text).settings;
    assert!(saved.reduced_motion, "reduced motion saved via controller-only input");

    h.press_btn(GamepadButton::East);
    assert_eq!(h.top(), "pause", "East leaves settings back to pause");
    h.press_btn(GamepadButton::East);
    assert_eq!(h.top(), "hud", "East resumes from pause back to HUD");

    for _ in 0..20 {
        h.tick();
    }
    assert!(h.game.state().tick() > tick_paused, "simulation resumes after leaving pause");
}

#[test]
fn handheld_800p_ui_is_legible_with_zero_clipping_or_overlap() {
    let deck_1x = Target::deck();
    let deck_115x = Target::deck().at_scale(1.15);
    let targets = [deck_1x, deck_115x];
    let screen_sets: [&[&str]; 8] = [
        &["title"],
        &["hud"],
        &["hud", "radial"],
        &["hud", "pause"],
        &["hud", "pause", "settings"],
        &["hud", "pause", "controls"],
        &["hud", "pause", "saves"],
        &["hud", "access"],
    ];

    for map_id in ["map_1", "map_2", "map_3"] {
        let content = Arc::new(sepulcra::MapCatalog::load_builtin(map_id).expect("built-in map"));
        let mut game = SepulcraGame::new(content, 7);
        let mut world = World::default();
        let clock = Clock::new(game.tick_hz());
        game.start(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false });
        let deck = Display { panel: Some(Panel { size: [1280, 800], diagonal_in: 7.0, touch: true }), ..Display::new([1280, 800]) };
        game.display(&deck);
        let Some(_) = game.ui(UiPick::Live) else {
            println!("SKIP: the HUD is off (no UI font available)");
            return;
        };
        let (mut cam, mut title) = (None, None);
        let mut f = Frame { input: &[], size: (1280, 800), alpha: 1.0, dt_s: 0.016, camera: &mut cam, agent_view: false, title: &mut title, pads: &[], synthetic: false };
        game.frame(&mut Ctx { world: GameWorld::new(&mut world), clock: &clock, agent: "sepulcra", windowed: false }, &mut f);

        let g = game.ui(UiPick::Live).expect("HUD on");
        let view = deck.viewport(g.ui.theme(), g.user_scale);
        // Verify every theme text role meets the >= 12 px physical font height floor at 1280x800 Deck scale.
        let theme_json = Json::parse(include_str!("../../sepulcra/assets/ui/theme.json")).expect("theme json");
        let roles = theme_json.get("roles").and_then(Json::as_object).expect("roles");
        for (role_name, role_obj) in roles {
            let logical_px = role_obj.get("size").and_then(Json::as_f64).expect("role size") as f32;
            let physical_px = logical_px * view.scale;
            assert!(
                physical_px >= 12.0,
                "{map_id}: role {role_name} is {physical_px:.2} px at 1280x800 (scale {:.2}), below 12 px Deck floor",
                view.scale
            );
        }

        let mut errors = Vec::new();
        for set in screen_sets {
            let findings = check_with(g.ui, set, g.state, g.input_map, &targets, &CheckOpts::default()).unwrap_or_else(|e| panic!("{map_id} {set:?}: {e}"));
            for finding in findings.into_iter().filter(|f| f.severity == Severity::Error) {
                errors.push(format!("{map_id} {set:?} [{}] {} {}:{} {}", finding.rule, finding.target, finding.screen, finding.widget, finding.message));
            }
        }
        assert!(errors.is_empty(), "{map_id} 800p Deck UI errors:\n{}", errors.join("\n"));
    }
}
