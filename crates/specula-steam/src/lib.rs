//! Optional runtime-loaded Steamworks integration for Specula.
//!
//! # Architecture & rules
//! - **Zero third-party crates** and **zero Steamworks SDK headers** (AGENTS.md rule 1).
//! - **Zero `raw-dylib` imports** (AGENTS.md rule 2): `steam_api64.dll` is loaded strictly at
//!   runtime via `specula_sys::dynlib::Library::open_beside_exe` (or `open_path` for tests /
//!   custom layouts).
//! - **Portable** (AGENTS.md rule 4): compiles cleanly on every platform; non-Windows targets
//!   report [`SteamStatus::UnsupportedPlatform`] while keeping offline fallbacks functional.
//! - **Offline-first facades**:
//!   - [`Achievements`] (`ISteamUserStats`) tracks unlocks and `i32` stats locally (optional JSON
//!     persistence) and mirrors to Steam when live.
//!   - [`CloudSaves`] (`ISteamRemoteStorage`) writes atomically to a local save folder first and
//!     mirrors/syncs to Steam Cloud when enabled, never losing saves when offline or on failure.
//!   - [`SteamInput`] (`ISteamInput`) translates connected controllers' digital & analog actions
//!     into [`specula_platform::GamepadState`] and [`specula_input::ActionState`], yielding cleanly
//!     to XInput whenever Steam is absent or inactive.

// Unsafe code is restricted strictly to the flat C ABI boundary in `ffi.rs`.
#![deny(unsafe_code)]

pub mod achievements;
pub mod client;
pub mod cloud;
pub mod error;
#[allow(unsafe_code)]
mod ffi;
pub mod input;
mod input_types;

pub(crate) static TRACE_SUB: specula_core::trace::Subsystem =
    specula_core::trace::Subsystem::new("steam");

pub use achievements::{Achievements, SyncOutcome};
pub use client::{SteamClient, SteamHandle, SteamStatus};
pub use cloud::{
    CloudDeleteReport, CloudFileEntry, CloudQuota, CloudSaves, CloudSyncSummary, CloudWriteReport,
};
pub use error::{
    SteamError, SteamErrorCode, MAX_CLOUD_FILES, MAX_CLOUD_FILE_BYTES, MAX_CONTROLLERS,
    MAX_C_STRING_READ, MAX_NAME_LEN, STEAM_DLL_NAME,
};
pub use ffi::SteamVersions;
pub use input::{
    analog_to_action_state, build_gamepad_state, digital_to_action_state, ActionSetHandle,
    AnalogActionHandle, ControllerHandle, DigitalActionHandle, InputSource, InputSourceMode,
    SteamAnalogData, SteamDigitalData, SteamGamepadBindings, SteamInput, ZERO_DEAD_ZONES,
};
