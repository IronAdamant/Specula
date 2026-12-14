//! Low-level runtime-loaded Steamworks flat C ABI bindings.
//!
//! This module tree (`ffi/`) is the **only** place in `specula-steam` permitted to contain
//! `unsafe` code. Every external function comes from `specula_sys::dynlib::Library`
//! (`open_beside_exe` or `open_path`), NEVER `#[link(..., kind = "raw-dylib")]` (AGENTS.md rule 2).

use crate::error::SteamError;

/// Raw C ABI layout of `InputDigitalActionData_t` (2 bytes, alignment 1).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RawDigitalActionData {
    pub state: u8,
    pub active: u8,
}

/// Raw C ABI layout of `InputAnalogActionData_t` (16 bytes, alignment 4).
///
/// Layout matches Valve's `isteaminput.h` under both pack(4) and pack(8):
/// `eMode` (`i32` @ 0), `x` (`f32` @ 4), `y` (`f32` @ 8), `bActive` (`u8` @ 12) + 3 bytes pad.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RawAnalogActionData {
    pub mode: i32,
    pub x: f32,
    pub y: f32,
    pub active: u8,
}

/// Which versioned Steamworks entry points were resolved in the loaded library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamVersions {
    /// `true` if `SteamAPI_InitFlat` is present; `false` if using `SteamAPI_Init` fallback.
    pub init_flat: bool,
    /// Resolved `ISteamUserStats` accessor symbol (e.g. `"SteamAPI_SteamUserStats_v013"`).
    pub user_stats: Option<&'static str>,
    /// Resolved `ISteamRemoteStorage` accessor symbol (e.g. `"SteamAPI_SteamRemoteStorage_v016"`).
    pub remote_storage: Option<&'static str>,
    /// Resolved `ISteamInput` accessor symbol (e.g. `"SteamAPI_SteamInput_v006"`).
    pub input: Option<&'static str>,
}

/// Outcome of loading `steam_api64.dll` before `SteamAPI_Init*` is called.
pub(crate) enum LoadOutcome {
    #[cfg_attr(not(windows), allow(dead_code))]
    Loaded(Box<SteamRawApi>),
    #[cfg_attr(not(windows), allow(dead_code))]
    Absent,
    #[cfg_attr(windows, allow(dead_code))]
    UnsupportedPlatform,
    #[cfg_attr(not(windows), allow(dead_code))]
    Error(SteamError),
}

#[cfg(windows)]
mod loader;
#[cfg(windows)]
mod ops;

#[cfg(windows)]
pub(crate) use loader::SteamRawApi;

#[cfg(not(windows))]
mod non_windows {
    use std::ffi::CStr;
    use std::path::Path;

    use super::{LoadOutcome, RawAnalogActionData, RawDigitalActionData, SteamVersions};
    use crate::error::SteamError;

    /// Uninhabited on non-Windows targets: runtime loading always yields `UnsupportedPlatform`.
    pub(crate) enum SteamRawApi {}

    impl SteamRawApi {
        pub(crate) fn load_beside_exe() -> LoadOutcome { LoadOutcome::UnsupportedPlatform }
        pub(crate) fn load_from_path(_path: &Path) -> LoadOutcome { LoadOutcome::UnsupportedPlatform }
        pub(crate) fn versions(&self) -> &SteamVersions { match *self {} }
        pub(crate) fn user_stats_error(&self) -> Option<&SteamError> { match *self {} }
        pub(crate) fn remote_storage_error(&self) -> Option<&SteamError> { match *self {} }
        pub(crate) fn input_error(&self) -> Option<&SteamError> { match *self {} }
        pub(crate) fn restart_app_if_necessary(&self, _app_id: u32) -> bool { match *self {} }
        pub(crate) fn init(&self) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn run_callbacks(&self) { match *self {} }
        pub(crate) fn shutdown(&self) { match *self {} }
        pub(crate) fn request_current_stats(&self) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn set_achievement(&self, _id: &CStr) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn clear_achievement(&self, _id: &CStr) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn get_achievement(&self, _id: &CStr) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn set_stat_i32(&self, _name: &CStr, _value: i32) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn get_stat_i32(&self, _name: &CStr) -> Result<i32, SteamError> { match *self {} }
        pub(crate) fn store_stats(&self) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn is_cloud_enabled_for_account(&self) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn is_cloud_enabled_for_app(&self) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn file_write(&self, _name: &CStr, _data: &[u8], _len: i32) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn file_exists(&self, _name: &CStr) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn get_file_size(&self, _name: &CStr) -> Result<u64, SteamError> { match *self {} }
        pub(crate) fn file_read(&self, _name: &CStr) -> Result<Vec<u8>, SteamError> { match *self {} }
        pub(crate) fn file_delete(&self, _name: &CStr) -> Result<bool, SteamError> { match *self {} }
        pub(crate) fn list_files(&self) -> Result<Vec<(String, u64)>, SteamError> { match *self {} }
        pub(crate) fn get_quota(&self) -> Result<(u64, u64), SteamError> { match *self {} }
        pub(crate) fn input_init(&self, _explicit_run_frame: bool) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn input_shutdown(&self) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn input_run_frame(&self) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn get_connected_controllers(&self) -> Result<Vec<u64>, SteamError> { match *self {} }
        pub(crate) fn get_action_set_handle(&self, _name: &CStr) -> Result<u64, SteamError> { match *self {} }
        pub(crate) fn activate_action_set(&self, _controller: u64, _set: u64) -> Result<(), SteamError> { match *self {} }
        pub(crate) fn get_digital_action_handle(&self, _name: &CStr) -> Result<u64, SteamError> { match *self {} }
        pub(crate) fn get_digital_action_data(&self, _c: u64, _a: u64) -> Result<RawDigitalActionData, SteamError> { match *self {} }
        pub(crate) fn get_analog_action_handle(&self, _name: &CStr) -> Result<u64, SteamError> { match *self {} }
        pub(crate) fn get_analog_action_data(&self, _c: u64, _a: u64) -> Result<RawAnalogActionData, SteamError> { match *self {} }
    }
}

#[cfg(not(windows))]
pub(crate) use non_windows::SteamRawApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_input_structs_match_valve_c_abi_layout() {
        assert_eq!(std::mem::size_of::<RawDigitalActionData>(), 2);
        assert_eq!(std::mem::align_of::<RawDigitalActionData>(), 1);
        assert_eq!(std::mem::size_of::<RawAnalogActionData>(), 16);
        assert_eq!(std::mem::align_of::<RawAnalogActionData>(), 4);
    }
}
