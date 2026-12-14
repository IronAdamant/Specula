//! Real FFI integration tests compiling `tests/fixtures/mock_steam_api.rs` into a Windows
//! `cdylib` (`.dll`) on demand and loading it through [`SteamClient::load_from_path`].
//!
//! Per AGENTS.md rule 7, tests needing `rustc` + Windows DLL loading skip cleanly (printing
//! why) on non-Windows or if `rustc` is unavailable.

use std::path::PathBuf;

use specula_steam::{
    Achievements, CloudSaves, SteamClient, SteamErrorCode, SteamGamepadBindings, SteamInput,
    SteamStatus, ZERO_DEAD_ZONES,
};

/// Test 5: `SteamClient::load_beside_exe()` cleanly reports `Absent` (Windows) or
/// `UnsupportedPlatform` (non-Windows) when no `steam_api64.dll` sits beside the test exe.
#[test]
fn load_beside_exe_returns_absent_without_dll() {
    let mut client = SteamClient::load_beside_exe();
    #[cfg(windows)]
    {
        assert_eq!(client.status(), SteamStatus::Absent);
        assert_eq!(client.init().unwrap_err().code, SteamErrorCode::LibraryAbsent);
    }
    #[cfg(not(windows))]
    {
        assert_eq!(client.status(), SteamStatus::UnsupportedPlatform);
        assert_eq!(client.init().unwrap_err().code, SteamErrorCode::UnsupportedPlatform);
    }
    assert!(!client.restart_app_if_necessary(480).unwrap());
    client.run_callbacks();
    client.shutdown();
}

/// Test 4a: missing DLL path reports `Absent`, never crashes, and all facades work offline.
#[test]
fn missing_dll_reports_absent_and_fallbacks_work() {
    let dir = unique_temp_dir("missing-dll");
    let mut client = SteamClient::load_from_path(&dir.join("does_not_exist_steam_api64.dll"));
    #[cfg(windows)]
    assert_eq!(client.status(), SteamStatus::Absent);
    #[cfg(not(windows))]
    assert_eq!(client.status(), SteamStatus::UnsupportedPlatform);
    assert!(!client.restart_app_if_necessary(480).unwrap());
    assert!(client.init().is_err());

    let mut ach = Achievements::new(client.handle(), Some(dir.join("ach.json"))).unwrap();
    assert!(!ach.unlock("ACH_OFFLINE").unwrap().is_synced());
    assert!(ach.is_unlocked("ACH_OFFLINE").unwrap());
    assert!(!ach.set_stat_i32("score", 99).unwrap().is_synced());
    assert_eq!(ach.get_stat_i32("score").unwrap(), 99);
    assert!(!ach.store_stats().unwrap().is_synced());

    let cloud = CloudSaves::new(client.handle(), dir.join("saves")).unwrap();
    let report = cloud.write("slot0.sav", b"offline-bytes").unwrap();
    assert!(!report.mirrored_to_cloud);
    assert_eq!(cloud.read("slot0.sav").unwrap(), b"offline-bytes");

    let mut input = SteamInput::new(client.handle());
    assert!(!input.init().unwrap());
    let xinput = [specula_platform::GamepadState::default(); specula_platform::MAX_GAMEPADS];
    let (_, _, src) = input.resolve_gamepads(&SteamGamepadBindings::standard(), &ZERO_DEAD_ZONES, &xinput);
    assert_eq!(src, specula_steam::InputSource::XInputFallback);
    let _ = std::fs::remove_dir_all(&dir);
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("specula-steam-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test temp dir");
    dir
}

#[cfg(not(windows))]
#[test]
fn windows_mock_ffi_suite_skips_cleanly_off_windows() {
    eprintln!("skipped: real mock cdylib FFI tests require Windows DLL loading");
}

#[cfg(windows)]
mod win_ffi {
    use std::ffi::{c_char, c_void, CString};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    use specula_input::ActionKind;
    use specula_platform::{GamepadButton, GamepadEvent, GamepadState, MAX_GAMEPADS};
    use specula_steam::{
        build_gamepad_state, Achievements, CloudQuota, CloudSaves, ControllerHandle, InputSource,
        SteamClient, SteamErrorCode, SteamGamepadBindings, SteamInput, SteamStatus, SyncOutcome,
        ZERO_DEAD_ZONES,
    };
    use specula_sys::dynlib::Library;

    use super::unique_temp_dir;

    struct CompiledMocks {
        full_dll: PathBuf,
        legacy_dll: PathBuf,
        incomplete_dll: PathBuf,
        partial_subsystem_dll: PathBuf,
    }

    fn compile_variant(fixture: &Path, out: &Path, extra_cfg: Option<&str>) -> Result<(), String> {
        let mut cmd = Command::new("rustc");
        cmd.args(["--edition=2021", "--crate-type=cdylib", "-C", "debuginfo=0", "-D", "warnings"]);
        if cfg!(target_env = "gnu") {
            cmd.args(["-C", "link-self-contained=yes"]);
        }
        if let Some(flag) = extra_cfg {
            cmd.args(["--cfg", flag]);
        }
        let output = cmd.arg("-o").arg(out).arg(fixture).output().map_err(|e| format!("failed to run rustc: {e}"))?;
        if !output.status.success() {
            return Err(format!("rustc failed ({}): {}", output.status, String::from_utf8_lossy(&output.stderr)));
        }
        Ok(())
    }

    fn compiled_mocks() -> Option<&'static CompiledMocks> {
        static CACHE: OnceLock<Option<CompiledMocks>> = OnceLock::new();
        CACHE
            .get_or_init(|| {
                if Command::new("rustc").arg("--version").output().is_err() {
                    eprintln!("skipped: `rustc` is not available on PATH to build mock_steam_api.dll");
                    return None;
                }
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_steam_api.rs");
                let root = unique_temp_dir("mock-bins");
                let full_dll = root.join("mock_full.dll");
                let legacy_dll = root.join("mock_legacy.dll");
                let incomplete_dll = root.join("mock_incomplete.dll");
                let partial_subsystem_dll = root.join("mock_partial_sub.dll");
                compile_variant(&fixture, &full_dll, None).expect("compile full mock DLL");
                compile_variant(&fixture, &legacy_dll, Some("legacy_mock")).expect("compile legacy mock DLL");
                compile_variant(&fixture, &incomplete_dll, Some("incomplete_mock")).expect("compile incomplete mock DLL");
                compile_variant(&fixture, &partial_subsystem_dll, Some("partial_subsystem_mock"))
                    .expect("compile partial subsystem mock DLL");
                Some(CompiledMocks { full_dll, legacy_dll, incomplete_dll, partial_subsystem_dll })
            })
            .as_ref()
    }

    /// Copies the compiled template DLL to a unique path so Windows gives each test an
    /// isolated module instance with its own static mock state (safe under parallel threads).
    fn isolate_dll(template: &Path, dir: &Path, name: &str) -> PathBuf {
        let dst = dir.join(name);
        std::fs::copy(template, &dst).expect("copy mock DLL to isolated path");
        dst
    }

    struct MockControl {
        lib: Library,
    }

    impl MockControl {
        fn open(path: &Path) -> Self {
            Self { lib: Library::open_path(path).expect("open mock DLL for control hooks") }
        }

        /// Loads a mock control function pointer by symbol name.
        ///
        /// # Safety
        /// `F` must match the exact `extern "C"` signature exported by `mock_steam_api.rs`.
        unsafe fn sym<F: Copy>(&self, name: &str) -> F {
            let ptr = self.lib.symbol(name).unwrap_or_else(|| panic!("missing mock hook {name}"));
            // SAFETY: caller guarantees `F` matches `name`; `self.lib` stays mapped for `&self`.
            unsafe { std::mem::transmute_copy::<*mut c_void, F>(&ptr) }
        }

        fn u32_query(&self, name: &str) -> u32 {
            // SAFETY: all `MockSteam_*Count` hooks are `extern "C" fn() -> u32`.
            unsafe { self.sym::<unsafe extern "C" fn() -> u32>(name)() }
        }

        fn set_init_result(&self, code: i32) {
            // SAFETY: matches `MockSteam_SetInitResult(i32)`.
            unsafe { self.sym::<unsafe extern "C" fn(i32)>("MockSteam_SetInitResult")(code) };
        }

        fn set_restart_app(&self, app_id: u32, should_restart: bool) {
            // SAFETY: matches `MockSteam_SetRestartApp(u32, u8)`.
            unsafe { self.sym::<unsafe extern "C" fn(u32, u8)>("MockSteam_SetRestartApp")(app_id, u8::from(should_restart)) };
        }

        fn set_cloud_enabled(&self, account: bool, app: bool) {
            // SAFETY: matches `MockSteam_SetCloudEnabled(u8, u8)`.
            unsafe { self.sym::<unsafe extern "C" fn(u8, u8)>("MockSteam_SetCloudEnabled")(u8::from(account), u8::from(app)) };
        }

        fn set_cloud_write_fail(&self, fail: bool) {
            // SAFETY: matches `MockSteam_SetCloudWriteFail(u8)`.
            unsafe { self.sym::<unsafe extern "C" fn(u8)>("MockSteam_SetCloudWriteFail")(u8::from(fail)) };
        }

        fn seed_cloud_file(&self, name: &str, bytes: &[u8]) {
            let c_name = CString::new(name).unwrap();
            // SAFETY: matches `MockSteam_SeedCloudFile(*const c_char, *const u8, i32) -> u8`.
            let ok = unsafe {
                self.sym::<unsafe extern "C" fn(*const c_char, *const u8, i32) -> u8>("MockSteam_SeedCloudFile")(
                    c_name.as_ptr(), bytes.as_ptr(), bytes.len() as i32,
                )
            };
            assert_eq!(ok, 1);
        }

        fn add_controller(&self, handle: u64) {
            // SAFETY: matches `MockSteam_AddController(u64)`.
            unsafe { self.sym::<unsafe extern "C" fn(u64)>("MockSteam_AddController")(handle) };
        }

        fn set_digital(&self, controller: u64, name: &str, pressed: bool, active: bool) {
            let c_name = CString::new(name).unwrap();
            // SAFETY: matches `MockSteam_SetDigitalState(u64, *const c_char, u8, u8)`.
            unsafe {
                self.sym::<unsafe extern "C" fn(u64, *const c_char, u8, u8)>("MockSteam_SetDigitalState")(
                    controller, c_name.as_ptr(), u8::from(pressed), u8::from(active),
                )
            };
        }

        fn set_analog(&self, controller: u64, name: &str, mode: i32, x: f32, y: f32, active: bool) {
            let c_name = CString::new(name).unwrap();
            // SAFETY: matches `MockSteam_SetAnalogState(u64, *const c_char, i32, f32, f32, u8)`.
            unsafe {
                self.sym::<unsafe extern "C" fn(u64, *const c_char, i32, f32, f32, u8)>("MockSteam_SetAnalogState")(
                    controller, c_name.as_ptr(), mode, x, y, u8::from(active),
                )
            };
        }

        fn active_action_set(&self, controller: u64) -> u64 {
            // SAFETY: matches `MockSteam_ActiveActionSet(u64) -> u64`.
            unsafe { self.sym::<unsafe extern "C" fn(u64) -> u64>("MockSteam_ActiveActionSet")(controller) }
        }
    }

    /// Scenario 1: Init -> unlock/query/clear achievement -> set/get i32 stat -> store stats
    /// -> run callbacks -> shutdown.
    #[test]
    fn mock_ffi_lifecycle_achievements_and_stats_round_trip() {
        let Some(mocks) = compiled_mocks() else { return };
        let dir = unique_temp_dir("ach-roundtrip");
        let dll = isolate_dll(&mocks.full_dll, &dir, "steam_ach.dll");

        let mut client = SteamClient::load_from_path(&dll);
        assert_eq!(client.status(), SteamStatus::Loaded);
        let ver = client.versions().expect("versions populated");
        assert!(ver.init_flat);
        assert_eq!(ver.user_stats, Some("SteamAPI_SteamUserStats_v013"));
        assert_eq!(ver.remote_storage, Some("SteamAPI_SteamRemoteStorage_v016"));
        assert_eq!(ver.input, Some("SteamAPI_SteamInput_v006"));
        assert_eq!(client.subsystem_errors(), (None, None, None));

        let ctrl = MockControl::open(&dll);
        assert!(!client.restart_app_if_necessary(480).unwrap());
        ctrl.set_restart_app(480, true);
        assert!(client.restart_app_if_necessary(480).unwrap());
        ctrl.set_restart_app(480, false);

        client.init().expect("SteamAPI_InitFlat succeeds");
        assert_eq!(client.status(), SteamStatus::Ready);

        let local_json = dir.join("local_achievements.json");
        let mut ach = Achievements::new(client.handle(), Some(local_json.clone())).unwrap();
        assert_eq!(ctrl.u32_query("MockSteam_RequestStatsCount"), 1);

        assert!(!ach.is_unlocked("ACH_FIRST_WIN").unwrap());
        assert_eq!(ach.unlock("ACH_FIRST_WIN").unwrap(), SyncOutcome::Synced);
        assert!(ach.is_unlocked("ACH_FIRST_WIN").unwrap());
        assert_eq!(ach.clear("ACH_FIRST_WIN").unwrap(), SyncOutcome::Synced);
        assert!(!ach.is_unlocked("ACH_FIRST_WIN").unwrap());

        assert_eq!(ach.unlock("ACH_BOSS_CLEAR").unwrap(), SyncOutcome::Synced);
        assert_eq!(ach.set_stat_i32("enemies_slain", 137).unwrap(), SyncOutcome::Synced);
        assert_eq!(ach.get_stat_i32("enemies_slain").unwrap(), 137);
        assert_eq!(ach.store_stats().unwrap(), SyncOutcome::Synced);
        assert_eq!(ctrl.u32_query("MockSteam_StoreStatsCount"), 1);
        assert!(local_json.is_file());

        for _ in 0..3 {
            client.run_callbacks();
        }
        assert_eq!(ctrl.u32_query("MockSteam_CallbacksCount"), 3);

        client.shutdown();
        client.shutdown(); // idempotent
        assert_eq!(client.status(), SteamStatus::Loaded);
        assert_eq!(ctrl.u32_query("MockSteam_ShutdownCount"), 1);

        // After shutdown, facade gracefully falls back to local mode without crashing.
        assert!(!ach.unlock("ACH_POST_SHUTDOWN").unwrap().is_synced());
        assert!(ach.is_unlocked("ACH_POST_SHUTDOWN").unwrap());

        drop((ach, client, ctrl));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Scenario 2: Cloud save write -> exists -> size -> list -> read -> quota -> delete
    /// round-trip + local-first fallback when DLL returns failure or cloud is disabled.
    #[test]
    fn mock_ffi_cloud_saves_round_trip_and_local_fallback() {
        let Some(mocks) = compiled_mocks() else { return };
        let dir = unique_temp_dir("cloud-roundtrip");
        let dll = isolate_dll(&mocks.full_dll, &dir, "steam_cloud.dll");

        let mut client = SteamClient::load_from_path(&dll);
        client.init().unwrap();
        let ctrl = MockControl::open(&dll);

        let cloud = CloudSaves::new(client.handle(), dir.join("local_saves")).unwrap();
        assert!(cloud.is_cloud_enabled_for_account() && cloud.is_cloud_enabled_for_app() && cloud.is_cloud_enabled());

        let initial_quota = cloud.quota().unwrap().expect("quota available");
        assert_eq!(initial_quota, CloudQuota { total_bytes: 100 * 1024 * 1024, available_bytes: 100 * 1024 * 1024 });

        let payload = b"sepulcra-save-state-v1";
        let write_rep = cloud.write("saves/slot1.sav", payload).unwrap();
        assert_eq!(write_rep.bytes_written, payload.len());
        assert!(write_rep.mirrored_to_cloud && write_rep.cloud_error.is_none());

        assert!(cloud.exists("saves/slot1.sav").unwrap());
        assert!(cloud.exists_locally("saves/slot1.sav").unwrap());
        assert!(cloud.exists_in_cloud("saves/slot1.sav").unwrap());
        assert_eq!(cloud.file_size("saves/slot1.sav").unwrap(), payload.len() as u64);
        assert_eq!(cloud.cloud_file_size("saves/slot1.sav").unwrap(), Some(payload.len() as u64));
        assert_eq!(cloud.read("saves/slot1.sav").unwrap(), payload);
        assert_eq!(cloud.read_cloud_only("saves/slot1.sav").unwrap(), payload);

        let listed = cloud.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].name.as_str(), listed[0].local_size, listed[0].cloud_size), ("saves/slot1.sav", Some(payload.len() as u64), Some(payload.len() as u64)));
        assert_eq!(cloud.quota().unwrap().unwrap().available_bytes, initial_quota.total_bytes - payload.len() as u64);

        // Remote-only cloud file hydrates local storage on read.
        ctrl.seed_cloud_file("remote_only.sav", b"from-steam-cloud");
        assert!(!cloud.exists_locally("remote_only.sav").unwrap() && cloud.exists_in_cloud("remote_only.sav").unwrap());
        assert_eq!(cloud.read("remote_only.sav").unwrap(), b"from-steam-cloud");
        assert!(cloud.exists_locally("remote_only.sav").unwrap());

        // Atomic overwrite + empty 0-byte save round-trip.
        assert!(cloud.write("saves/slot1.sav", b"updated-v2").unwrap().mirrored_to_cloud);
        assert_eq!(cloud.read_cloud_only("saves/slot1.sav").unwrap(), b"updated-v2");
        let empty_rep = cloud.write("empty.sav", b"").unwrap();
        assert_eq!((empty_rep.bytes_written, empty_rep.mirrored_to_cloud), (0, true));
        assert_eq!(cloud.read_cloud_only("empty.sav").unwrap(), b"");
        assert!(cloud.delete("empty.sav").unwrap().deleted_cloud);

        let del = cloud.delete("saves/slot1.sav").unwrap();
        assert!(del.deleted_local && del.deleted_cloud && del.cloud_error.is_none());
        assert!(!cloud.exists("saves/slot1.sav").unwrap());

        // Fault injection: Steam Cloud write fails -> authoritative local save still succeeds.
        ctrl.set_cloud_write_fail(true);
        let fb = cloud.write("slot_fallback.sav", b"authoritative-local").unwrap();
        assert!(!fb.mirrored_to_cloud && fb.cloud_error.as_ref().map(|e| e.code) == Some(SteamErrorCode::ApiCallFailed));
        assert_eq!(cloud.read("slot_fallback.sav").unwrap(), b"authoritative-local");
        assert!(!cloud.exists_in_cloud("slot_fallback.sav").unwrap());

        // Recovery: sync_to_cloud uploads local-only save; pull_missing fetches new cloud file.
        ctrl.set_cloud_write_fail(false);
        let push = cloud.sync_to_cloud().unwrap();
        assert!(push.transferred >= 1 && push.failed.is_empty());
        assert!(cloud.exists_in_cloud("slot_fallback.sav").unwrap());
        ctrl.seed_cloud_file("pulled_bulk.sav", b"bulk-pull");
        let pull = cloud.pull_missing_from_cloud().unwrap();
        assert_eq!((pull.transferred, pull.failed.len()), (1, 0));
        assert_eq!(cloud.read("pulled_bulk.sav").unwrap(), b"bulk-pull");

        // Cloud disabled for app -> local writes succeed and quota returns None.
        ctrl.set_cloud_enabled(true, false);
        assert!(!cloud.is_cloud_enabled() && cloud.quota().unwrap().is_none());
        let dis = cloud.write("slot_disabled.sav", b"local-when-disabled").unwrap();
        assert!(!dis.mirrored_to_cloud && dis.cloud_error.as_ref().map(|e| e.code) == Some(SteamErrorCode::CloudDisabled));
        assert_eq!(cloud.read("slot_disabled.sav").unwrap(), b"local-when-disabled");

        drop((cloud, client, ctrl));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Scenario 3: Steam Input controller enumeration + digital & analog actions translated
    /// into `GamepadState` / `specula_input::ActionState` + clean yield to XInput on shutdown.
    #[test]
    fn mock_ffi_steam_input_maps_controllers_and_yields_to_xinput() {
        let Some(mocks) = compiled_mocks() else { return };
        let dir = unique_temp_dir("input-roundtrip");
        let dll = isolate_dll(&mocks.full_dll, &dir, "steam_input.dll");

        let mut client = SteamClient::load_from_path(&dll);
        client.init().unwrap();
        let ctrl = MockControl::open(&dll);

        let (c1, c2) = (ControllerHandle(0x1000_0001), ControllerHandle(0x1000_0002));
        ctrl.add_controller(c1.0);
        ctrl.add_controller(c2.0);
        ctrl.set_digital(c1.0, "South", true, true);
        ctrl.set_digital(c1.0, "LeftBumper", true, true);
        ctrl.set_analog(c1.0, "LeftStick", 6, 0.8, -0.4, true);
        ctrl.set_analog(c1.0, "RightTrigger", 10, 0.75, 0.0, true);

        let mut steam_input = SteamInput::new(client.handle());
        assert!(steam_input.init().unwrap() && steam_input.is_active());
        assert_eq!(steam_input.connected_controllers().unwrap(), vec![c1, c2]);

        let bindings = SteamGamepadBindings::standard();
        let xinput_dummy = [GamepadState::default(); MAX_GAMEPADS];
        let (states, events, source) = steam_input.resolve_gamepads(&bindings, &ZERO_DEAD_ZONES, &xinput_dummy);

        assert_eq!(source, InputSource::SteamInput);
        assert!(ctrl.u32_query("MockSteam_InputRunFrameCount") >= 1 && ctrl.active_action_set(c1.0) != 0);
        assert!(states[0].connected && states[0].held(GamepadButton::South) && states[0].held(GamepadButton::LeftBumper) && !states[0].held(GamepadButton::North));
        assert!((states[0].left_stick[0] - 0.8).abs() < 1e-3 && (states[0].left_stick[1] + 0.4).abs() < 1e-3);
        assert!((states[0].right_trigger - 0.75).abs() < 1e-2);
        assert!(states[1].connected && !states[2].connected);
        assert!(events.contains(&GamepadEvent::Connected { pad: 0 }));
        assert!(events.contains(&GamepadEvent::ButtonDown { pad: 0, button: GamepadButton::South }));
        assert!(events.contains(&GamepadEvent::ButtonDown { pad: 0, button: GamepadButton::LeftBumper }));

        let s1 = steam_input.read_digital_action_state(c1, "South").unwrap();
        assert!(s1.held && s1.pressed && !s1.released && s1.value == [1.0, 0.0]);
        let s2 = steam_input.read_digital_action_state(c1, "South").unwrap();
        assert!(s2.held && !s2.pressed && !s2.released);
        ctrl.set_digital(c1.0, "South", false, true);
        let s3 = steam_input.read_digital_action_state(c1, "South").unwrap();
        assert!(!s3.held && !s3.pressed && s3.released);

        let stick = steam_input.read_analog_action_state(c1, "LeftStick", ActionKind::Axis2).unwrap();
        assert!(stick.held && stick.pressed && (stick.value[0] - 0.8).abs() < 1e-5 && (stick.value[1] + 0.4).abs() < 1e-5);

        steam_input.shutdown();
        assert!(!steam_input.is_active() && ctrl.u32_query("MockSteam_InputShutdownCount") == 1);

        let mut xinput_live = [GamepadState::default(); MAX_GAMEPADS];
        xinput_live[0] = build_gamepad_state(GamepadButton::East.bit(), [0.0, 1.0], [0.0, 0.0], 0.0, 0.0, &ZERO_DEAD_ZONES);
        let (fb_states, _, fb_src) = steam_input.resolve_gamepads(&bindings, &ZERO_DEAD_ZONES, &xinput_live);
        assert_eq!(fb_src, InputSource::XInputFallback);
        assert!(fb_states[0].held(GamepadButton::East));

        drop((steam_input, client, ctrl));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Scenario 4b: incomplete mock DLL (`MissingSymbol`), partial subsystem mock,
    /// legacy `SteamAPI_Init` + `v012`/`v014`/`v005` fallback, and `InitFlat` error propagation.
    #[test]
    fn mock_ffi_incomplete_legacy_and_init_error_handling() {
        let Some(mocks) = compiled_mocks() else { return };
        let dir = unique_temp_dir("errors-and-fallbacks");

        // 1. Incomplete mock DLL missing required lifecycle symbols -> MissingSymbol.
        let incomplete_dll = isolate_dll(&mocks.incomplete_dll, &dir, "steam_incomplete.dll");
        let mut inc = SteamClient::load_from_path(&incomplete_dll);
        assert_eq!(inc.error().expect("error").code, SteamErrorCode::MissingSymbol);
        assert_eq!(inc.init().unwrap_err().code, SteamErrorCode::MissingSymbol);
        let mut ach = Achievements::new(inc.handle(), None).unwrap();
        assert!(!ach.unlock("ACH_FALLBACK").unwrap().is_synced() && ach.is_unlocked("ACH_FALLBACK").unwrap());
        drop((ach, inc));

        // 2. Partial subsystem mock: lifecycle OK, ISteamUserStats missing SetAchievement.
        let partial_dll = isolate_dll(&mocks.partial_subsystem_dll, &dir, "steam_partial.dll");
        let mut partial = SteamClient::load_from_path(&partial_dll);
        assert_eq!(partial.status(), SteamStatus::Loaded);
        let (us_err, rs_err, in_err) = partial.subsystem_errors();
        assert_eq!(us_err.as_ref().map(|e| e.code), Some(SteamErrorCode::MissingSymbol));
        assert!(rs_err.is_none() && in_err.is_none());
        partial.init().unwrap();
        let mut pach = Achievements::new(partial.handle(), None).unwrap();
        assert!(!pach.unlock("ACH_LOCAL_ONLY").unwrap().is_synced() && pach.is_unlocked("ACH_LOCAL_ONLY").unwrap());
        drop((pach, partial));

        // 3. Legacy DLL: omits SteamAPI_InitFlat, exports SteamAPI_Init + v012 / v014 / v005.
        let legacy_dll = isolate_dll(&mocks.legacy_dll, &dir, "steam_legacy.dll");
        let mut legacy = SteamClient::load_from_path(&legacy_dll);
        let ver = legacy.versions().expect("legacy versions");
        assert!(!ver.init_flat);
        assert_eq!(ver.user_stats, Some("SteamAPI_SteamUserStats_v012"));
        assert_eq!(ver.remote_storage, Some("SteamAPI_SteamRemoteStorage_v014"));
        assert_eq!(ver.input, Some("SteamAPI_SteamInput_v005"));
        legacy.init().expect("SteamAPI_Init fallback succeeds");
        let mut lach = Achievements::new(legacy.handle(), None).unwrap();
        assert_eq!(lach.unlock("ACH_LEGACY").unwrap(), SyncOutcome::Synced);
        assert!(lach.is_unlocked("ACH_LEGACY").unwrap());
        drop((lach, legacy));

        // 4. SteamAPI_InitFlat failure reports structured InitFailed with SteamErrMsg detail.
        let fail_dll = isolate_dll(&mocks.full_dll, &dir, "steam_init_fail.dll");
        let mut fail = SteamClient::load_from_path(&fail_dll);
        let ctrl = MockControl::open(&fail_dll);
        ctrl.set_init_result(2); // k_ESteamAPIInitResult_NoSteamClient
        let init_err = fail.init().unwrap_err();
        assert_eq!(init_err.code, SteamErrorCode::InitFailed);
        assert!(init_err.message.contains("NoSteamClient") && init_err.message.contains("mock Steam client not running"));
        assert!(matches!(fail.status(), SteamStatus::Error(_)));
        drop((fail, ctrl));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
