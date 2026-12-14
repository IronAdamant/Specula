//! Self-contained zero-dependency Rust mock `steam_api64.dll` fixture for real FFI tests.
//!
//! Compiled on demand by `tests/mock_ffi.rs` via `rustc --edition=2021 --crate-type=cdylib`.
//! Supports `--cfg legacy_mock`, `--cfg incomplete_mock`, and `--cfg partial_subsystem_mock`
//! to exercise fallback paths and structured `MissingSymbol` errors across a real OS DLL boundary.

#![cfg_attr(incomplete_mock, allow(dead_code, unused_imports))]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Mutex, OnceLock};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputDigitalActionData {
    pub b_state: u8,
    pub b_active: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputAnalogActionData {
    pub e_mode: i32,
    pub x: f32,
    pub y: f32,
    pub b_active: u8,
}

struct MockState {
    initialized: bool,
    init_result: i32,
    restart_app_id: u32,
    restart_should_relaunch: bool,
    callbacks_count: u32,
    shutdown_count: u32,
    request_stats_count: u32,
    store_stats_count: u32,
    achievements: BTreeSet<String>,
    stats_i32: BTreeMap<String, i32>,
    cloud_enabled_account: bool,
    cloud_enabled_app: bool,
    cloud_write_fail: bool,
    cloud_quota_total: u64,
    cloud_files: BTreeMap<String, Vec<u8>>,
    last_filename_cstr: CString,
    input_initialized: bool,
    input_run_frame_count: u32,
    input_shutdown_count: u32,
    controllers: Vec<u64>,
    action_sets: BTreeMap<String, u64>,
    active_action_set: BTreeMap<u64, u64>,
    digital_handles: BTreeMap<String, u64>,
    analog_handles: BTreeMap<String, u64>,
    digital_data: BTreeMap<(u64, u64), InputDigitalActionData>,
    analog_data: BTreeMap<(u64, u64), InputAnalogActionData>,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            initialized: false,
            init_result: 0,
            restart_app_id: 0,
            restart_should_relaunch: false,
            callbacks_count: 0,
            shutdown_count: 0,
            request_stats_count: 0,
            store_stats_count: 0,
            achievements: BTreeSet::new(),
            stats_i32: BTreeMap::new(),
            cloud_enabled_account: true,
            cloud_enabled_app: true,
            cloud_write_fail: false,
            cloud_quota_total: 100 * 1024 * 1024,
            cloud_files: BTreeMap::new(),
            last_filename_cstr: CString::new("").unwrap(),
            input_initialized: false,
            input_run_frame_count: 0,
            input_shutdown_count: 0,
            controllers: Vec::new(),
            action_sets: BTreeMap::new(),
            active_action_set: BTreeMap::new(),
            digital_handles: BTreeMap::new(),
            analog_handles: BTreeMap::new(),
            digital_data: BTreeMap::new(),
            analog_data: BTreeMap::new(),
        }
    }
}

fn state() -> &'static Mutex<MockState> {
    static STATE: OnceLock<Mutex<MockState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(MockState::default()))
}

const USER_STATS_PTR: usize = 0x1001;
const REMOTE_STORAGE_PTR: usize = 0x1002;
const INPUT_PTR: usize = 0x1003;

fn read_cstr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: test mock receives NUL-terminated strings validated by `specula-steam`.
    unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(str::to_owned)
}

fn intern_handle(map: &mut BTreeMap<String, u64>, name: String) -> u64 {
    if let Some(&h) = map.get(&name) {
        return h;
    }
    let next = (map.len() as u64) + 1;
    map.insert(name, next);
    next
}

// ---- Lifecycle ----

#[cfg(all(not(incomplete_mock), not(legacy_mock)))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_InitFlat(err_msg: *mut u8) -> i32 {
    let mut s = state().lock().unwrap();
    if s.init_result == 0 {
        s.initialized = true;
        return 0;
    }
    if !err_msg.is_null() {
        let msg = b"mock Steam client not running\0";
        // SAFETY: `SteamErrMsg` is a 1024-byte writable buffer provided by the caller.
        unsafe { std::ptr::copy_nonoverlapping(msg.as_ptr(), err_msg, msg.len()) };
    }
    s.init_result
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_Init() -> u8 {
    let mut s = state().lock().unwrap();
    if s.init_result == 0 { s.initialized = true; 1 } else { 0 }
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_Shutdown() {
    let mut s = state().lock().unwrap();
    s.initialized = false;
    s.shutdown_count += 1;
}

#[no_mangle]
pub unsafe extern "C" fn SteamAPI_RunCallbacks() {
    state().lock().unwrap().callbacks_count += 1;
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_RestartAppIfNecessary(app_id: u32) -> u8 {
    let s = state().lock().unwrap();
    u8::from(s.restart_should_relaunch && (s.restart_app_id == 0 || s.restart_app_id == app_id))
}

// ---- ISteamUserStats ----

#[cfg(all(not(incomplete_mock), not(legacy_mock)))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamUserStats_v013() -> *mut c_void {
    if state().lock().unwrap().initialized { USER_STATS_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(all(not(incomplete_mock), legacy_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamUserStats_v012() -> *mut c_void {
    if state().lock().unwrap().initialized { USER_STATS_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(all(not(incomplete_mock), not(partial_subsystem_mock)))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_SetAchievement(iface: *mut c_void, pch_name: *const c_char) -> u8 {
    if iface as usize != USER_STATS_PTR { return 0; }
    let Some(name) = read_cstr(pch_name) else { return 0 };
    state().lock().unwrap().achievements.insert(name);
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_ClearAchievement(iface: *mut c_void, pch_name: *const c_char) -> u8 {
    if iface as usize != USER_STATS_PTR { return 0; }
    let Some(name) = read_cstr(pch_name) else { return 0 };
    state().lock().unwrap().achievements.remove(&name);
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_GetAchievement(iface: *mut c_void, pch_name: *const c_char, pb_achieved: *mut u8) -> u8 {
    if iface as usize != USER_STATS_PTR || pb_achieved.is_null() { return 0; }
    let Some(name) = read_cstr(pch_name) else { return 0 };
    let achieved = state().lock().unwrap().achievements.contains(&name);
    // SAFETY: `pb_achieved` verified non-null above.
    unsafe { *pb_achieved = u8::from(achieved) };
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_SetStatInt32(iface: *mut c_void, pch_name: *const c_char, n_data: i32) -> u8 {
    if iface as usize != USER_STATS_PTR { return 0; }
    let Some(name) = read_cstr(pch_name) else { return 0 };
    state().lock().unwrap().stats_i32.insert(name, n_data);
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_GetStatInt32(iface: *mut c_void, pch_name: *const c_char, p_data: *mut i32) -> u8 {
    if iface as usize != USER_STATS_PTR || p_data.is_null() { return 0; }
    let Some(name) = read_cstr(pch_name) else { return 0 };
    let val = state().lock().unwrap().stats_i32.get(&name).copied().unwrap_or(0);
    // SAFETY: `p_data` verified non-null above.
    unsafe { *p_data = val };
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_StoreStats(iface: *mut c_void) -> u8 {
    if iface as usize != USER_STATS_PTR { return 0; }
    state().lock().unwrap().store_stats_count += 1;
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamUserStats_RequestCurrentStats(iface: *mut c_void) -> u8 {
    if iface as usize != USER_STATS_PTR { return 0; }
    state().lock().unwrap().request_stats_count += 1;
    1
}

// ---- ISteamRemoteStorage ----

#[cfg(all(not(incomplete_mock), not(legacy_mock)))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamRemoteStorage_v016() -> *mut c_void {
    if state().lock().unwrap().initialized { REMOTE_STORAGE_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(all(not(incomplete_mock), legacy_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamRemoteStorage_v014() -> *mut c_void {
    if state().lock().unwrap().initialized { REMOTE_STORAGE_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_FileWrite(iface: *mut c_void, pch_file: *const c_char, pv_data: *const c_void, cub_data: i32) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR || cub_data < 0 { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    let mut s = state().lock().unwrap();
    if s.cloud_write_fail { return 0; }
    let bytes = if cub_data == 0 {
        Vec::new()
    } else if pv_data.is_null() {
        return 0;
    } else {
        // SAFETY: `pv_data` is non-null and valid for `cub_data` bytes.
        unsafe { std::slice::from_raw_parts(pv_data.cast::<u8>(), cub_data as usize).to_vec() }
    };
    s.cloud_files.insert(name, bytes);
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_FileRead(iface: *mut c_void, pch_file: *const c_char, pv_data: *mut c_void, cub_data_to_read: i32) -> i32 {
    if iface as usize != REMOTE_STORAGE_PTR || cub_data_to_read < 0 { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    let s = state().lock().unwrap();
    let Some(bytes) = s.cloud_files.get(&name) else { return 0 };
    let n = bytes.len().min(cub_data_to_read as usize);
    if n > 0 {
        if pv_data.is_null() { return 0; }
        // SAFETY: `pv_data` is non-null and writable for `cub_data_to_read >= n` bytes.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pv_data.cast::<u8>(), n) };
    }
    n as i32
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_GetFileSize(iface: *mut c_void, pch_file: *const c_char) -> i32 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    state().lock().unwrap().cloud_files.get(&name).map_or(0, |b| b.len() as i32)
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_FileExists(iface: *mut c_void, pch_file: *const c_char) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    u8::from(state().lock().unwrap().cloud_files.contains_key(&name))
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_FileDelete(iface: *mut c_void, pch_file: *const c_char) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    u8::from(state().lock().unwrap().cloud_files.remove(&name).is_some())
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_GetFileCount(iface: *mut c_void) -> i32 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    state().lock().unwrap().cloud_files.len() as i32
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_GetFileNameAndSize(iface: *mut c_void, i_file: i32, pn_file_size_in_bytes: *mut i32) -> *const c_char {
    if iface as usize != REMOTE_STORAGE_PTR || i_file < 0 { return std::ptr::null(); }
    let mut s = state().lock().unwrap();
    let Some((name, len)) = s.cloud_files.iter().nth(i_file as usize).map(|(k, v)| (k.clone(), v.len() as i32)) else {
        return std::ptr::null();
    };
    if !pn_file_size_in_bytes.is_null() {
        // SAFETY: caller supplied writable non-null out-pointer.
        unsafe { *pn_file_size_in_bytes = len };
    }
    s.last_filename_cstr = CString::new(name).unwrap_or_else(|_| CString::new("").unwrap());
    s.last_filename_cstr.as_ptr()
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_GetQuota(iface: *mut c_void, pn_total_bytes: *mut u64, pu_available_bytes: *mut u64) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR || pn_total_bytes.is_null() || pu_available_bytes.is_null() { return 0; }
    let s = state().lock().unwrap();
    let used: u64 = s.cloud_files.values().map(|b| b.len() as u64).sum();
    let avail = s.cloud_quota_total.saturating_sub(used);
    // SAFETY: both out-pointers verified non-null above.
    unsafe { *pn_total_bytes = s.cloud_quota_total; *pu_available_bytes = avail; }
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_IsCloudEnabledForAccount(iface: *mut c_void) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    u8::from(state().lock().unwrap().cloud_enabled_account)
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamRemoteStorage_IsCloudEnabledForApp(iface: *mut c_void) -> u8 {
    if iface as usize != REMOTE_STORAGE_PTR { return 0; }
    u8::from(state().lock().unwrap().cloud_enabled_app)
}

// ---- ISteamInput ----

#[cfg(all(not(incomplete_mock), not(legacy_mock)))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamInput_v006() -> *mut c_void {
    if state().lock().unwrap().initialized { INPUT_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(all(not(incomplete_mock), legacy_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_SteamInput_v005() -> *mut c_void {
    if state().lock().unwrap().initialized { INPUT_PTR as *mut c_void } else { std::ptr::null_mut() }
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_Init(iface: *mut c_void, _explicit: u8) -> u8 {
    if iface as usize != INPUT_PTR { return 0; }
    state().lock().unwrap().input_initialized = true;
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_Shutdown(iface: *mut c_void) -> u8 {
    if iface as usize != INPUT_PTR { return 0; }
    let mut s = state().lock().unwrap();
    s.input_initialized = false;
    s.input_shutdown_count += 1;
    1
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_RunFrame(iface: *mut c_void, _reserved: u8) {
    if iface as usize != INPUT_PTR { return; }
    state().lock().unwrap().input_run_frame_count += 1;
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetConnectedControllers(iface: *mut c_void, handles_out: *mut u64) -> i32 {
    if iface as usize != INPUT_PTR || handles_out.is_null() { return 0; }
    let s = state().lock().unwrap();
    let count = s.controllers.len().min(16);
    for (i, &h) in s.controllers.iter().take(count).enumerate() {
        // SAFETY: Steamworks contract guarantees `handles_out` has room for 16 `u64`s.
        unsafe { *handles_out.add(i) = h };
    }
    count as i32
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetActionSetHandle(iface: *mut c_void, name: *const c_char) -> u64 {
    if iface as usize != INPUT_PTR { return 0; }
    let Some(name) = read_cstr(name) else { return 0 };
    intern_handle(&mut state().lock().unwrap().action_sets, name)
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_ActivateActionSet(iface: *mut c_void, controller: u64, set: u64) {
    if iface as usize != INPUT_PTR { return; }
    state().lock().unwrap().active_action_set.insert(controller, set);
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetDigitalActionHandle(iface: *mut c_void, name: *const c_char) -> u64 {
    if iface as usize != INPUT_PTR { return 0; }
    let Some(name) = read_cstr(name) else { return 0 };
    intern_handle(&mut state().lock().unwrap().digital_handles, name)
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetDigitalActionData(iface: *mut c_void, controller: u64, action: u64) -> InputDigitalActionData {
    if iface as usize != INPUT_PTR { return InputDigitalActionData::default(); }
    state().lock().unwrap().digital_data.get(&(controller, action)).copied()
        .unwrap_or(InputDigitalActionData { b_state: 0, b_active: 1 })
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetAnalogActionHandle(iface: *mut c_void, name: *const c_char) -> u64 {
    if iface as usize != INPUT_PTR { return 0; }
    let Some(name) = read_cstr(name) else { return 0 };
    intern_handle(&mut state().lock().unwrap().analog_handles, name)
}

#[cfg(not(incomplete_mock))]
#[no_mangle]
pub unsafe extern "C" fn SteamAPI_ISteamInput_GetAnalogActionData(iface: *mut c_void, controller: u64, action: u64) -> InputAnalogActionData {
    if iface as usize != INPUT_PTR { return InputAnalogActionData::default(); }
    state().lock().unwrap().analog_data.get(&(controller, action)).copied()
        .unwrap_or(InputAnalogActionData { e_mode: 0, x: 0.0, y: 0.0, b_active: 1 })
}

// ---- Test-control hooks ----

#[no_mangle] pub unsafe extern "C" fn MockSteam_CallbacksCount() -> u32 { state().lock().unwrap().callbacks_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_StoreStatsCount() -> u32 { state().lock().unwrap().store_stats_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_RequestStatsCount() -> u32 { state().lock().unwrap().request_stats_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_ShutdownCount() -> u32 { state().lock().unwrap().shutdown_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_InputRunFrameCount() -> u32 { state().lock().unwrap().input_run_frame_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_InputShutdownCount() -> u32 { state().lock().unwrap().input_shutdown_count }
#[no_mangle] pub unsafe extern "C" fn MockSteam_SetInitResult(code: i32) { state().lock().unwrap().init_result = code; }
#[no_mangle] pub unsafe extern "C" fn MockSteam_SetCloudWriteFail(fail: u8) { state().lock().unwrap().cloud_write_fail = fail != 0; }
#[no_mangle] pub unsafe extern "C" fn MockSteam_ActiveActionSet(c: u64) -> u64 { state().lock().unwrap().active_action_set.get(&c).copied().unwrap_or(0) }

#[no_mangle]
pub unsafe extern "C" fn MockSteam_SetRestartApp(app_id: u32, should_restart: u8) {
    let mut s = state().lock().unwrap();
    s.restart_app_id = app_id;
    s.restart_should_relaunch = should_restart != 0;
}

#[no_mangle]
pub unsafe extern "C" fn MockSteam_SetCloudEnabled(account: u8, app: u8) {
    let mut s = state().lock().unwrap();
    s.cloud_enabled_account = account != 0;
    s.cloud_enabled_app = app != 0;
}

#[no_mangle]
pub unsafe extern "C" fn MockSteam_SeedCloudFile(pch_file: *const c_char, data: *const u8, len: i32) -> u8 {
    if len < 0 { return 0; }
    let Some(name) = read_cstr(pch_file) else { return 0 };
    let bytes = if len == 0 {
        Vec::new()
    } else if data.is_null() {
        return 0;
    } else {
        // SAFETY: caller provides `len` readable bytes.
        unsafe { std::slice::from_raw_parts(data, len as usize).to_vec() }
    };
    state().lock().unwrap().cloud_files.insert(name, bytes);
    1
}

#[no_mangle]
pub unsafe extern "C" fn MockSteam_AddController(handle: u64) {
    let mut s = state().lock().unwrap();
    if !s.controllers.contains(&handle) {
        s.controllers.push(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn MockSteam_SetDigitalState(controller: u64, action_name: *const c_char, pressed: u8, active: u8) {
    let Some(name) = read_cstr(action_name) else { return };
    let mut s = state().lock().unwrap();
    let h = intern_handle(&mut s.digital_handles, name);
    s.digital_data.insert((controller, h), InputDigitalActionData { b_state: pressed, b_active: active });
}

#[no_mangle]
pub unsafe extern "C" fn MockSteam_SetAnalogState(controller: u64, action_name: *const c_char, mode: i32, x: f32, y: f32, active: u8) {
    let Some(name) = read_cstr(action_name) else { return };
    let mut s = state().lock().unwrap();
    let h = intern_handle(&mut s.analog_handles, name);
    s.analog_data.insert((controller, h), InputAnalogActionData { e_mode: mode, x, y, b_active: active });
}
