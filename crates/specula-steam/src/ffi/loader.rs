//! Windows runtime DLL loading, flat C ABI vtable binding, and lifecycle calls.

use std::ffi::{c_char, c_void};
use std::path::Path;

use specula_sys::dynlib::{Library, LoadError};

use super::{LoadOutcome, RawAnalogActionData, RawDigitalActionData, SteamVersions};
use crate::error::{SteamError, SteamErrorCode, MAX_C_STRING_READ, STEAM_DLL_NAME};

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_MOD_NOT_FOUND: u32 = 126;

pub(super) type InitFlatFn = unsafe extern "C" fn(*mut u8) -> i32;
pub(super) type InitLegacyFn = unsafe extern "C" fn() -> u8;
pub(super) type ShutdownFn = unsafe extern "C" fn();
pub(super) type RunCallbacksFn = unsafe extern "C" fn();
pub(super) type RestartAppIfNecessaryFn = unsafe extern "C" fn(u32) -> u8;
pub(super) type AccessorFn = unsafe extern "C" fn() -> *mut c_void;

pub(super) type SetAchievementFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u8;
pub(super) type ClearAchievementFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u8;
pub(super) type GetAchievementFn = unsafe extern "C" fn(*mut c_void, *const c_char, *mut u8) -> u8;
pub(super) type SetStatInt32Fn = unsafe extern "C" fn(*mut c_void, *const c_char, i32) -> u8;
pub(super) type GetStatInt32Fn = unsafe extern "C" fn(*mut c_void, *const c_char, *mut i32) -> u8;
pub(super) type StoreStatsFn = unsafe extern "C" fn(*mut c_void) -> u8;
pub(super) type RequestCurrentStatsFn = unsafe extern "C" fn(*mut c_void) -> u8;

pub(super) type FileWriteFn = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, i32) -> u8;
pub(super) type FileReadFn = unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, i32) -> i32;
pub(super) type GetFileSizeFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> i32;
pub(super) type FileExistsFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u8;
pub(super) type FileDeleteFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u8;
pub(super) type GetFileCountFn = unsafe extern "C" fn(*mut c_void) -> i32;
pub(super) type GetFileNameAndSizeFn = unsafe extern "C" fn(*mut c_void, i32, *mut i32) -> *const c_char;
pub(super) type GetQuotaFn = unsafe extern "C" fn(*mut c_void, *mut u64, *mut u64) -> u8;
pub(super) type IsCloudEnabledFn = unsafe extern "C" fn(*mut c_void) -> u8;

pub(super) type InputInitFn = unsafe extern "C" fn(*mut c_void, u8) -> u8;
pub(super) type InputShutdownFn = unsafe extern "C" fn(*mut c_void) -> u8;
pub(super) type InputRunFrameFn = unsafe extern "C" fn(*mut c_void, u8);
pub(super) type GetConnectedControllersFn = unsafe extern "C" fn(*mut c_void, *mut u64) -> i32;
pub(super) type GetActionSetHandleFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u64;
pub(super) type ActivateActionSetFn = unsafe extern "C" fn(*mut c_void, u64, u64);
pub(super) type GetDigitalActionHandleFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u64;
pub(super) type GetDigitalActionDataFn = unsafe extern "C" fn(*mut c_void, u64, u64) -> RawDigitalActionData;
pub(super) type GetAnalogActionHandleFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> u64;
pub(super) type GetAnalogActionDataFn = unsafe extern "C" fn(*mut c_void, u64, u64) -> RawAnalogActionData;

const USER_STATS_ACCESSORS: [&str; 3] = [
    "SteamAPI_SteamUserStats_v013",
    "SteamAPI_SteamUserStats_v012",
    "SteamAPI_SteamUserStats_v011",
];
const REMOTE_STORAGE_ACCESSORS: [&str; 3] = [
    "SteamAPI_SteamRemoteStorage_v016",
    "SteamAPI_SteamRemoteStorage_v014",
    "SteamAPI_SteamRemoteStorage_v013",
];
const INPUT_ACCESSORS: [&str; 3] = [
    "SteamAPI_SteamInput_v006",
    "SteamAPI_SteamInput_v005",
    "SteamAPI_SteamInput_v002",
];

pub(super) struct LifecycleVtable {
    pub init_flat: Option<InitFlatFn>,
    pub init_legacy: Option<InitLegacyFn>,
    pub shutdown: ShutdownFn,
    pub run_callbacks: RunCallbacksFn,
    pub restart_app_if_necessary: RestartAppIfNecessaryFn,
}

pub(super) struct UserStatsVtable {
    pub accessor: AccessorFn,
    pub set_achievement: SetAchievementFn,
    pub clear_achievement: ClearAchievementFn,
    pub get_achievement: GetAchievementFn,
    pub set_stat_i32: SetStatInt32Fn,
    pub get_stat_i32: GetStatInt32Fn,
    pub store_stats: StoreStatsFn,
    pub request_current_stats: Option<RequestCurrentStatsFn>,
}

pub(super) struct RemoteStorageVtable {
    pub accessor: AccessorFn,
    pub file_write: FileWriteFn,
    pub file_read: FileReadFn,
    pub get_file_size: GetFileSizeFn,
    pub file_exists: FileExistsFn,
    pub file_delete: FileDeleteFn,
    pub get_file_count: GetFileCountFn,
    pub get_file_name_and_size: GetFileNameAndSizeFn,
    pub get_quota: GetQuotaFn,
    pub is_cloud_enabled_for_account: IsCloudEnabledFn,
    pub is_cloud_enabled_for_app: IsCloudEnabledFn,
}

pub(super) struct InputVtable {
    pub accessor: AccessorFn,
    pub init: InputInitFn,
    pub shutdown: InputShutdownFn,
    pub run_frame: InputRunFrameFn,
    pub get_connected_controllers: GetConnectedControllersFn,
    pub get_action_set_handle: GetActionSetHandleFn,
    pub activate_action_set: ActivateActionSetFn,
    pub get_digital_action_handle: GetDigitalActionHandleFn,
    pub get_digital_action_data: GetDigitalActionDataFn,
    pub get_analog_action_handle: GetAnalogActionHandleFn,
    pub get_analog_action_data: GetAnalogActionDataFn,
}

/// Runtime-loaded Steamworks library and resolved flat C ABI vtables.
pub(crate) struct SteamRawApi {
    pub(super) lifecycle: LifecycleVtable,
    pub(super) user_stats: Result<UserStatsVtable, SteamError>,
    pub(super) remote_storage: Result<RemoteStorageVtable, SteamError>,
    pub(super) input: Result<InputVtable, SteamError>,
    pub(super) versions: SteamVersions,
    // Kept last so the OS module stays mapped until after every other field drops.
    _library: Library,
}

/// Looks up a symbol and transmutes it to function pointer type `F`.
///
/// # Safety
/// `F` must match the exact C ABI signature of `name`, and must not outlive `lib`.
unsafe fn load_opt<F: Copy>(lib: &Library, name: &str) -> Option<F> {
    let ptr = lib.symbol(name)?;
    // SAFETY: caller guarantees `F` matches the symbol's C ABI and lives no longer than `lib`.
    Some(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&ptr) })
}

/// Looks up a required symbol or returns a structured `MissingSymbol` error.
///
/// # Safety
/// Same preconditions as [`load_opt`].
unsafe fn load_req<F: Copy>(lib: &Library, name: &str) -> Result<F, SteamError> {
    // SAFETY: forwarded from caller.
    unsafe { load_opt(lib, name) }.ok_or_else(|| {
        SteamError::new(
            SteamErrorCode::MissingSymbol,
            format!("{} does not export required symbol `{name}`", lib.name()),
        )
    })
}

/// Resolves the newest available versioned interface accessor from `candidates`.
///
/// # Safety
/// Each candidate symbol must have C signature `void* (*)(void)` and not outlive `lib`.
unsafe fn load_accessor(
    lib: &Library,
    candidates: &[&'static str],
) -> Result<(&'static str, AccessorFn), SteamError> {
    for &name in candidates {
        // SAFETY: candidate is a documented `SteamAPI_<Interface>_vNNN` zero-arg accessor.
        if let Some(f) = unsafe { load_opt::<AccessorFn>(lib, name) } {
            return Ok((name, f));
        }
    }
    Err(SteamError::new(
        SteamErrorCode::MissingSymbol,
        format!("{} exports none of [{}]", lib.name(), candidates.join(", ")),
    ))
}

fn is_missing_os_code(os_code: Option<u32>) -> bool {
    matches!(os_code, Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_MOD_NOT_FOUND))
}

fn classify_beside_exe_err(err: LoadError) -> LoadOutcome {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(STEAM_DLL_NAME)));
    if !beside.is_some_and(|p| p.exists()) && is_missing_os_code(err.os_code) {
        return LoadOutcome::Absent;
    }
    LoadOutcome::Error(SteamError::with_os(SteamErrorCode::LoadFailed, err.to_string(), err.os_code))
}

impl SteamRawApi {
    pub(crate) fn load_beside_exe() -> LoadOutcome {
        match Library::open_beside_exe(STEAM_DLL_NAME) {
            Ok(lib) => Self::bind(lib),
            Err(err) => classify_beside_exe_err(err),
        }
    }

    pub(crate) fn load_from_path(path: &Path) -> LoadOutcome {
        if !path.exists() {
            return LoadOutcome::Absent;
        }
        match Library::open_path(path) {
            Ok(lib) => Self::bind(lib),
            Err(err) => LoadOutcome::Error(SteamError::with_os(
                SteamErrorCode::LoadFailed,
                err.to_string(),
                err.os_code,
            )),
        }
    }

    fn bind(library: Library) -> LoadOutcome {
        // SAFETY: each symbol name matches Valve's documented `steam_api_flat.h` C ABI,
        // and `library` is stored inside the returned `SteamRawApi` so pointers never outlive it.
        let lifecycle = unsafe {
            let init_flat = load_opt::<InitFlatFn>(&library, "SteamAPI_InitFlat");
            let init_legacy = load_opt::<InitLegacyFn>(&library, "SteamAPI_Init");
            if init_flat.is_none() && init_legacy.is_none() {
                return LoadOutcome::Error(SteamError::new(
                    SteamErrorCode::MissingSymbol,
                    format!("{} exports neither `SteamAPI_InitFlat` nor `SteamAPI_Init`", library.name()),
                ));
            }
            let shutdown = match load_req(&library, "SteamAPI_Shutdown") {
                Ok(f) => f,
                Err(e) => return LoadOutcome::Error(e),
            };
            let run_callbacks = match load_req(&library, "SteamAPI_RunCallbacks") {
                Ok(f) => f,
                Err(e) => return LoadOutcome::Error(e),
            };
            let restart_app_if_necessary = match load_req(&library, "SteamAPI_RestartAppIfNecessary") {
                Ok(f) => f,
                Err(e) => return LoadOutcome::Error(e),
            };
            LifecycleVtable { init_flat, init_legacy, shutdown, run_callbacks, restart_app_if_necessary }
        };

        let (user_stats_ver, user_stats) = Self::bind_user_stats(&library);
        let (remote_storage_ver, remote_storage) = Self::bind_remote_storage(&library);
        let (input_ver, input) = Self::bind_input(&library);
        let versions = SteamVersions {
            init_flat: lifecycle.init_flat.is_some(),
            user_stats: user_stats_ver,
            remote_storage: remote_storage_ver,
            input: input_ver,
        };
        LoadOutcome::Loaded(Box::new(SteamRawApi {
            lifecycle,
            user_stats,
            remote_storage,
            input,
            versions,
            _library: library,
        }))
    }

    fn bind_user_stats(lib: &Library) -> (Option<&'static str>, Result<UserStatsVtable, SteamError>) {
        // SAFETY: all resolved symbols follow Valve's `steam_api_flat.h` ISteamUserStats C ABI.
        unsafe {
            let (ver, accessor) = match load_accessor(lib, &USER_STATS_ACCESSORS) {
                Ok(v) => v,
                Err(e) => return (None, Err(e)),
            };
            let table = (|| -> Result<UserStatsVtable, SteamError> {
                Ok(UserStatsVtable {
                    accessor,
                    set_achievement: load_req(lib, "SteamAPI_ISteamUserStats_SetAchievement")?,
                    clear_achievement: load_req(lib, "SteamAPI_ISteamUserStats_ClearAchievement")?,
                    get_achievement: load_req(lib, "SteamAPI_ISteamUserStats_GetAchievement")?,
                    set_stat_i32: load_req(lib, "SteamAPI_ISteamUserStats_SetStatInt32")?,
                    get_stat_i32: load_req(lib, "SteamAPI_ISteamUserStats_GetStatInt32")?,
                    store_stats: load_req(lib, "SteamAPI_ISteamUserStats_StoreStats")?,
                    request_current_stats: load_opt(lib, "SteamAPI_ISteamUserStats_RequestCurrentStats"),
                })
            })();
            (Some(ver), table)
        }
    }

    fn bind_remote_storage(lib: &Library) -> (Option<&'static str>, Result<RemoteStorageVtable, SteamError>) {
        // SAFETY: all resolved symbols follow Valve's `steam_api_flat.h` ISteamRemoteStorage C ABI.
        unsafe {
            let (ver, accessor) = match load_accessor(lib, &REMOTE_STORAGE_ACCESSORS) {
                Ok(v) => v,
                Err(e) => return (None, Err(e)),
            };
            let table = (|| -> Result<RemoteStorageVtable, SteamError> {
                Ok(RemoteStorageVtable {
                    accessor,
                    file_write: load_req(lib, "SteamAPI_ISteamRemoteStorage_FileWrite")?,
                    file_read: load_req(lib, "SteamAPI_ISteamRemoteStorage_FileRead")?,
                    get_file_size: load_req(lib, "SteamAPI_ISteamRemoteStorage_GetFileSize")?,
                    file_exists: load_req(lib, "SteamAPI_ISteamRemoteStorage_FileExists")?,
                    file_delete: load_req(lib, "SteamAPI_ISteamRemoteStorage_FileDelete")?,
                    get_file_count: load_req(lib, "SteamAPI_ISteamRemoteStorage_GetFileCount")?,
                    get_file_name_and_size: load_req(lib, "SteamAPI_ISteamRemoteStorage_GetFileNameAndSize")?,
                    get_quota: load_req(lib, "SteamAPI_ISteamRemoteStorage_GetQuota")?,
                    is_cloud_enabled_for_account: load_req(lib, "SteamAPI_ISteamRemoteStorage_IsCloudEnabledForAccount")?,
                    is_cloud_enabled_for_app: load_req(lib, "SteamAPI_ISteamRemoteStorage_IsCloudEnabledForApp")?,
                })
            })();
            (Some(ver), table)
        }
    }

    fn bind_input(lib: &Library) -> (Option<&'static str>, Result<InputVtable, SteamError>) {
        // SAFETY: all resolved symbols follow Valve's `steam_api_flat.h` ISteamInput C ABI.
        unsafe {
            let (ver, accessor) = match load_accessor(lib, &INPUT_ACCESSORS) {
                Ok(v) => v,
                Err(e) => return (None, Err(e)),
            };
            let table = (|| -> Result<InputVtable, SteamError> {
                Ok(InputVtable {
                    accessor,
                    init: load_req(lib, "SteamAPI_ISteamInput_Init")?,
                    shutdown: load_req(lib, "SteamAPI_ISteamInput_Shutdown")?,
                    run_frame: load_req(lib, "SteamAPI_ISteamInput_RunFrame")?,
                    get_connected_controllers: load_req(lib, "SteamAPI_ISteamInput_GetConnectedControllers")?,
                    get_action_set_handle: load_req(lib, "SteamAPI_ISteamInput_GetActionSetHandle")?,
                    activate_action_set: load_req(lib, "SteamAPI_ISteamInput_ActivateActionSet")?,
                    get_digital_action_handle: load_req(lib, "SteamAPI_ISteamInput_GetDigitalActionHandle")?,
                    get_digital_action_data: load_req(lib, "SteamAPI_ISteamInput_GetDigitalActionData")?,
                    get_analog_action_handle: load_req(lib, "SteamAPI_ISteamInput_GetAnalogActionHandle")?,
                    get_analog_action_data: load_req(lib, "SteamAPI_ISteamInput_GetAnalogActionData")?,
                })
            })();
            (Some(ver), table)
        }
    }

    pub(crate) fn versions(&self) -> &SteamVersions { &self.versions }
    pub(crate) fn user_stats_error(&self) -> Option<&SteamError> { self.user_stats.as_ref().err() }
    pub(crate) fn remote_storage_error(&self) -> Option<&SteamError> { self.remote_storage.as_ref().err() }
    pub(crate) fn input_error(&self) -> Option<&SteamError> { self.input.as_ref().err() }

    pub(crate) fn restart_app_if_necessary(&self, app_id: u32) -> bool {
        // SAFETY: plain u32 argument, returns 0/1 byte; `_library` stays alive for `&self`.
        unsafe { (self.lifecycle.restart_app_if_necessary)(app_id) != 0 }
    }

    pub(crate) fn init(&self) -> Result<(), SteamError> {
        if let Some(init_flat) = self.lifecycle.init_flat {
            let mut err_buf = [0u8; MAX_C_STRING_READ];
            // SAFETY: `err_buf` is a writable 1024-byte `SteamErrMsg` buffer.
            let rc = unsafe { init_flat(err_buf.as_mut_ptr()) };
            if rc == 0 {
                return Ok(());
            }
            let nul = err_buf.iter().position(|&b| b == 0).unwrap_or(err_buf.len());
            let detail = String::from_utf8_lossy(&err_buf[..nul]).trim().to_owned();
            let kind = match rc {
                1 => "FailedGeneric",
                2 => "NoSteamClient",
                3 => "VersionMismatch",
                _ => "Unknown",
            };
            let msg = if detail.is_empty() {
                format!("SteamAPI_InitFlat failed ({kind}, code {rc})")
            } else {
                format!("SteamAPI_InitFlat failed ({kind}, code {rc}): {detail}")
            };
            return Err(SteamError::new(SteamErrorCode::InitFailed, msg));
        }
        if let Some(init_legacy) = self.lifecycle.init_legacy {
            // SAFETY: zero-argument legacy SteamAPI_Init returning bool-as-u8.
            return if unsafe { init_legacy() != 0 } {
                Ok(())
            } else {
                Err(SteamError::new(SteamErrorCode::InitFailed, "SteamAPI_Init returned false"))
            };
        }
        Err(SteamError::new(SteamErrorCode::MissingSymbol, "neither SteamAPI_InitFlat nor SteamAPI_Init is available"))
    }

    pub(crate) fn run_callbacks(&self) {
        // SAFETY: zero-argument flat C ABI call; called only while initialized.
        unsafe { (self.lifecycle.run_callbacks)() };
    }

    pub(crate) fn shutdown(&self) {
        // SAFETY: zero-argument flat C ABI call; called at most once per successful init.
        unsafe { (self.lifecycle.shutdown)() };
    }
}
