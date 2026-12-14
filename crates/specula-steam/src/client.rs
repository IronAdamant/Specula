//! Lifecycle management for an optional runtime-loaded Steamworks client.
//!
//! [`SteamClient`] never panics when `steam_api64.dll` is absent, incomplete, or on a
//! non-Windows OS: it records its [`SteamStatus`] cleanly so games can continue with
//! offline achievements, local-first cloud saves, and XInput gamepads.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use specula_core::trace_event;

use crate::error::{SteamError, SteamErrorCode};
use crate::ffi::{LoadOutcome, SteamRawApi, SteamVersions};
use crate::TRACE_SUB;

/// Runtime availability and initialization state of Steamworks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SteamStatus {
    /// Library loaded, symbols resolved, and `SteamAPI_Init*` succeeded.
    Ready,
    /// Library loaded and lifecycle symbols resolved, awaiting [`SteamClient::init`].
    Loaded,
    /// `steam_api64.dll` is absent (normal DRM-free / non-Steam / offline launch).
    Absent,
    /// Runtime Steamworks loading is unsupported on this operating system.
    UnsupportedPlatform,
    /// Loading or initialization failed with a structured error.
    Error(SteamError),
}

pub(crate) struct SteamInner {
    api: Option<Box<SteamRawApi>>,
    status: SteamStatus,
    input_initialized: bool,
}

impl SteamInner {
    fn shutdown_locked(&mut self) {
        if self.status != SteamStatus::Ready {
            return;
        }
        if let Some(api) = &self.api {
            if self.input_initialized {
                let _ = api.input_shutdown();
                self.input_initialized = false;
            }
            api.shutdown();
            self.status = SteamStatus::Loaded;
            trace_event!(&TRACE_SUB, Info, "steam.shutdown");
        }
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.status == SteamStatus::Ready && self.api.is_some()
    }

    pub(crate) fn ready_api(&self) -> Result<&SteamRawApi, SteamError> {
        match (&self.status, self.api.as_deref()) {
            (SteamStatus::Ready, Some(api)) => Ok(api),
            (SteamStatus::Absent, _) => Err(SteamError::new(
                SteamErrorCode::LibraryAbsent,
                "steam_api64.dll is absent; operating in offline mode",
            )),
            (SteamStatus::UnsupportedPlatform, _) => Err(SteamError::unsupported_platform()),
            (SteamStatus::Error(err), _) => Err(err.clone()),
            _ => Err(SteamError::new(
                SteamErrorCode::NotInitialized,
                "SteamClient is loaded but init() has not succeeded yet",
            )),
        }
    }

    pub(crate) fn input_initialized(&self) -> bool {
        self.input_initialized
    }

    pub(crate) fn set_input_initialized(&mut self, active: bool) {
        self.input_initialized = active;
    }
}

impl Drop for SteamInner {
    fn drop(&mut self) {
        self.shutdown_locked();
    }
}

/// Shareable handle passed to [`crate::Achievements`], [`crate::CloudSaves`], and
/// [`crate::SteamInput`].
///
/// Holding a `SteamHandle` keeps the underlying loaded DLL mapped until every facade and
/// [`SteamClient`] is dropped, preventing use-after-unload by construction.
#[derive(Clone)]
pub struct SteamHandle {
    inner: Arc<Mutex<SteamInner>>,
}

impl SteamHandle {
    /// Creates an explicit offline handle (`SteamStatus::Absent`) without touching disk.
    pub fn offline() -> Self {
        Self {
            inner: Arc::new(Mutex::new(SteamInner {
                api: None,
                status: SteamStatus::Absent,
                input_initialized: false,
            })),
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, SteamInner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Current status of the underlying Steam client.
    pub fn status(&self) -> SteamStatus {
        self.lock().status.clone()
    }

    /// Whether Steam is loaded and initialized.
    pub fn is_ready(&self) -> bool {
        self.lock().is_ready()
    }
}

/// Optional runtime-loaded Steamworks client.
pub struct SteamClient {
    handle: SteamHandle,
}

impl SteamClient {
    /// Attempts to load `steam_api64.dll` from beside the running executable
    /// (`specula_sys::dynlib::Library::open_beside_exe`).
    ///
    /// Never panics: returns a client with [`SteamStatus::Absent`] when no DLL sits beside
    /// the executable, [`SteamStatus::UnsupportedPlatform`] on non-Windows, or
    /// [`SteamStatus::Error`] when a present DLL fails to load or lacks required symbols.
    pub fn load_beside_exe() -> Self {
        Self::from_outcome(SteamRawApi::load_beside_exe(), "beside_exe")
    }

    /// Attempts to load a Steamworks library from an explicit filesystem path
    /// (`specula_sys::dynlib::Library::open_path`), for tests or custom distribution layouts.
    pub fn load_from_path(path: &Path) -> Self {
        Self::from_outcome(SteamRawApi::load_from_path(path), "path")
    }

    /// Creates an offline client (`SteamStatus::Absent`) without loading any DLL.
    pub fn offline() -> Self {
        Self { handle: SteamHandle::offline() }
    }

    fn from_outcome(outcome: LoadOutcome, source: &'static str) -> Self {
        let (api, status) = match outcome {
            LoadOutcome::Loaded(raw) => {
                trace_event!(
                    &TRACE_SUB,
                    Info,
                    "steam.loaded",
                    source = source,
                    init_flat = raw.versions().init_flat
                );
                (Some(raw), SteamStatus::Loaded)
            }
            LoadOutcome::Absent => {
                trace_event!(&TRACE_SUB, Info, "steam.absent", source = source);
                (None, SteamStatus::Absent)
            }
            LoadOutcome::UnsupportedPlatform => {
                trace_event!(&TRACE_SUB, Info, "steam.unsupported_platform", source = source);
                (None, SteamStatus::UnsupportedPlatform)
            }
            LoadOutcome::Error(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.load_error",
                    source = source,
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                (None, SteamStatus::Error(err))
            }
        };
        Self {
            handle: SteamHandle {
                inner: Arc::new(Mutex::new(SteamInner { api, status, input_initialized: false })),
            },
        }
    }

    /// Returns a cheap cloneable handle for [`crate::Achievements`], [`crate::CloudSaves`],
    /// and [`crate::SteamInput`].
    pub fn handle(&self) -> SteamHandle {
        self.handle.clone()
    }

    /// Current status of the Steamworks client.
    pub fn status(&self) -> SteamStatus {
        self.handle.status()
    }

    /// Structured error if [`Self::status`] is [`SteamStatus::Error`].
    pub fn error(&self) -> Option<SteamError> {
        match self.handle.status() {
            SteamStatus::Error(e) => Some(e),
            _ => None,
        }
    }

    /// `true` when Steam is loaded and initialized.
    pub fn is_ready(&self) -> bool {
        self.handle.is_ready()
    }

    /// Which versioned flat C ABI accessors were resolved, if the DLL loaded cleanly.
    pub fn versions(&self) -> Option<SteamVersions> {
        self.handle.lock().api.as_ref().map(|api| api.versions().clone())
    }

    /// Subsystem binding diagnostics when a loaded DLL is missing subsystem-specific symbols.
    pub fn subsystem_errors(&self) -> (Option<SteamError>, Option<SteamError>, Option<SteamError>) {
        let guard = self.handle.lock();
        match &guard.api {
            Some(api) => (
                api.user_stats_error().cloned(),
                api.remote_storage_error().cloned(),
                api.input_error().cloned(),
            ),
            None => (None, None, None),
        }
    }

    /// Calls `SteamAPI_RestartAppIfNecessary(app_id)` when loaded.
    ///
    /// Returns `Ok(false)` when Steam is absent or unsupported (so non-Steam launches
    /// continue normally), or `Ok(true)` when Steam is relaunching the app and the caller
    /// should exit promptly.
    pub fn restart_app_if_necessary(&self, app_id: u32) -> Result<bool, SteamError> {
        if app_id == 0 {
            return Err(SteamError::new(
                SteamErrorCode::InvalidArgument,
                "Steam app_id must be non-zero",
            ));
        }
        let guard = self.handle.lock();
        match (&guard.status, guard.api.as_deref()) {
            (SteamStatus::Loaded | SteamStatus::Ready, Some(api)) => {
                Ok(api.restart_app_if_necessary(app_id))
            }
            (SteamStatus::Absent | SteamStatus::UnsupportedPlatform, _) => Ok(false),
            (SteamStatus::Error(err), _) => Err(err.clone()),
            (_, None) => Ok(false),
        }
    }

    /// Initializes Steamworks (`SteamAPI_InitFlat`, falling back to `SteamAPI_Init`).
    ///
    /// Idempotent when already [`SteamStatus::Ready`].
    pub fn init(&mut self) -> Result<(), SteamError> {
        let mut guard = self.handle.lock();
        match &guard.status {
            SteamStatus::Ready => return Ok(()),
            SteamStatus::Absent => {
                return Err(SteamError::new(
                    SteamErrorCode::LibraryAbsent,
                    "steam_api64.dll is absent; operating in offline mode",
                ));
            }
            SteamStatus::UnsupportedPlatform => return Err(SteamError::unsupported_platform()),
            SteamStatus::Error(err) => return Err(err.clone()),
            SteamStatus::Loaded => {}
        }
        let res = match &guard.api {
            Some(api) => api.init(),
            None => Err(SteamError::new(
                SteamErrorCode::LibraryAbsent,
                "steam_api64.dll is not loaded",
            )),
        };
        match res {
            Ok(()) => {
                guard.status = SteamStatus::Ready;
                trace_event!(&TRACE_SUB, Info, "steam.init_ok");
                Ok(())
            }
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.init_failed",
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                guard.status = SteamStatus::Error(err.clone());
                Err(err)
            }
        }
    }

    /// Pumps Steamworks callbacks (`SteamAPI_RunCallbacks`). No-op when not [`SteamStatus::Ready`].
    pub fn run_callbacks(&self) {
        let guard = self.handle.lock();
        if let Ok(api) = guard.ready_api() {
            api.run_callbacks();
        }
    }

    /// Shuts down Steamworks (`SteamAPI_Shutdown`) cleanly. Safe to call multiple times.
    pub fn shutdown(&mut self) {
        self.handle.lock().shutdown_locked();
    }
}

impl Drop for SteamClient {
    fn drop(&mut self) {
        self.handle.lock().shutdown_locked();
    }
}
