//! Achievements & integer stats facade (`ISteamUserStats`) with seamless offline fallback.
//!
//! When `steam_api64.dll` is loaded and initialized, operations forward directly to the
//! versioned `ISteamUserStats` flat C ABI (`v013` / `v012` / `v011`) while mirroring state
//! locally. When Steam is absent, unsupported, or reports a transient failure, [`Achievements`]
//! continues seamlessly in local/offline mode and can persist state to an optional JSON file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_core::{trace_event, Json};

use crate::client::SteamHandle;
use crate::error::{atomic_write_file, validate_api_name, SteamError, SteamErrorCode};
use crate::TRACE_SUB;

const LOCAL_FORMAT: &str = "specula.achievements.v1";

/// Whether an achievement or stat mutation was mirrored to Steam or recorded locally only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    /// Applied both locally and on live Steamworks.
    Synced,
    /// Applied locally because Steam is offline, absent, or returned an error.
    LocalOnly { reason: String },
}

impl SyncOutcome {
    pub fn is_synced(&self) -> bool {
        matches!(self, SyncOutcome::Synced)
    }
}

/// Achievements and `i32` stats manager with transparent local/offline fallback.
pub struct Achievements {
    steam: SteamHandle,
    local_path: Option<PathBuf>,
    unlocked: BTreeSet<String>,
    stats: BTreeMap<String, i32>,
    dirty: bool,
}

impl Achievements {
    /// Creates an `Achievements` facade backed by `steam` and an optional local JSON file.
    ///
    /// If `local_path` exists on disk, its unlocked achievements and stats are loaded first.
    /// If `steam` is ready, [`Self::request_current_stats`] is issued automatically.
    pub fn new(steam: SteamHandle, local_path: Option<PathBuf>) -> Result<Self, SteamError> {
        let mut mgr = Self {
            steam,
            local_path,
            unlocked: BTreeSet::new(),
            stats: BTreeMap::new(),
            dirty: false,
        };
        mgr.load_local_if_present()?;
        if mgr.steam.is_ready() {
            let _ = mgr.request_current_stats();
        }
        Ok(mgr)
    }

    /// Creates a purely offline `Achievements` facade without Steam.
    pub fn offline(local_path: Option<PathBuf>) -> Result<Self, SteamError> {
        Self::new(SteamHandle::offline(), local_path)
    }

    /// Requests current stats/achievements from Steam (`RequestCurrentStats`).
    ///
    /// Returns `Ok(true)` if synced (including `v013` where Steam syncs automatically),
    /// or `Ok(false)` when Steam is offline/absent.
    pub fn request_current_stats(&mut self) -> Result<bool, SteamError> {
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else {
            return Ok(false);
        };
        match api.request_current_stats() {
            Ok(ok) => Ok(ok),
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.achievements.request_failed",
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                Ok(false)
            }
        }
    }

    /// Unlocks achievement `id` locally and mirrors it to Steam when live (`SetAchievement`).
    pub fn unlock(&mut self, id: &str) -> Result<SyncOutcome, SteamError> {
        let c_id = validate_api_name(id, "achievement id")?;
        self.unlocked.insert(id.to_owned());
        self.dirty = true;

        let guard = self.steam.lock();
        let api = match guard.ready_api() {
            Ok(api) => api,
            Err(err) => return Ok(SyncOutcome::LocalOnly { reason: err.to_string() }),
        };
        match api.set_achievement(&c_id) {
            Ok(()) => {
                trace_event!(&TRACE_SUB, Info, "steam.achievement.unlocked", id = id);
                Ok(SyncOutcome::Synced)
            }
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.achievement.unlock_fallback",
                    id = id,
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                Ok(SyncOutcome::LocalOnly { reason: err.to_string() })
            }
        }
    }

    /// Clears achievement `id` locally and on Steam when live (`ClearAchievement`).
    pub fn clear(&mut self, id: &str) -> Result<SyncOutcome, SteamError> {
        let c_id = validate_api_name(id, "achievement id")?;
        self.unlocked.remove(id);
        self.dirty = true;

        let guard = self.steam.lock();
        let api = match guard.ready_api() {
            Ok(api) => api,
            Err(err) => return Ok(SyncOutcome::LocalOnly { reason: err.to_string() }),
        };
        match api.clear_achievement(&c_id) {
            Ok(()) => Ok(SyncOutcome::Synced),
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.achievement.clear_fallback",
                    id = id,
                    code = err.code.as_str()
                );
                Ok(SyncOutcome::LocalOnly { reason: err.to_string() })
            }
        }
    }

    /// Queries whether achievement `id` is unlocked (`GetAchievement`, falling back to local).
    pub fn is_unlocked(&self, id: &str) -> Result<bool, SteamError> {
        let c_id = validate_api_name(id, "achievement id")?;
        let guard = self.steam.lock();
        if let Ok(api) = guard.ready_api() {
            if let Ok(achieved) = api.get_achievement(&c_id) {
                return Ok(achieved);
            }
        }
        Ok(self.unlocked.contains(id))
    }

    /// Sets integer stat `name` to `value` locally and on Steam when live (`SetStatInt32`).
    pub fn set_stat_i32(&mut self, name: &str, value: i32) -> Result<SyncOutcome, SteamError> {
        let c_name = validate_api_name(name, "stat name")?;
        self.stats.insert(name.to_owned(), value);
        self.dirty = true;

        let guard = self.steam.lock();
        let api = match guard.ready_api() {
            Ok(api) => api,
            Err(err) => return Ok(SyncOutcome::LocalOnly { reason: err.to_string() }),
        };
        match api.set_stat_i32(&c_name, value) {
            Ok(()) => Ok(SyncOutcome::Synced),
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.stat.set_fallback",
                    stat = name,
                    code = err.code.as_str()
                );
                Ok(SyncOutcome::LocalOnly { reason: err.to_string() })
            }
        }
    }

    /// Reads integer stat `name` (`GetStatInt32`, falling back to local store or `0`).
    pub fn get_stat_i32(&self, name: &str) -> Result<i32, SteamError> {
        let c_name = validate_api_name(name, "stat name")?;
        let guard = self.steam.lock();
        if let Ok(api) = guard.ready_api() {
            if let Ok(value) = api.get_stat_i32(&c_name) {
                return Ok(value);
            }
        }
        Ok(self.stats.get(name).copied().unwrap_or(0))
    }

    /// Persists local JSON state (if configured) and flushes stats to Steam (`StoreStats`).
    pub fn store_stats(&mut self) -> Result<SyncOutcome, SteamError> {
        self.save_local_if_configured()?;
        self.dirty = false;

        let guard = self.steam.lock();
        let api = match guard.ready_api() {
            Ok(api) => api,
            Err(err) => return Ok(SyncOutcome::LocalOnly { reason: err.to_string() }),
        };
        match api.store_stats() {
            Ok(()) => Ok(SyncOutcome::Synced),
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.stats.store_fallback",
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                Ok(SyncOutcome::LocalOnly { reason: err.to_string() })
            }
        }
    }

    /// Locally known unlocked achievement IDs in deterministic lexicographic order.
    pub fn unlocked_ids(&self) -> Vec<String> {
        self.unlocked.iter().cloned().collect()
    }

    /// Locally tracked integer stats in deterministic key order.
    pub fn local_stats(&self) -> &BTreeMap<String, i32> {
        &self.stats
    }

    /// Whether there are unstored local mutations since the last [`Self::store_stats`].
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn load_local_if_present(&mut self) -> Result<(), SteamError> {
        let Some(path) = &self.local_path else { return Ok(()) };
        if !path.exists() {
            return Ok(());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| SteamError::from_io("read local achievements file", &e))?;
        let root = Json::parse(&text).map_err(|e| {
            SteamError::new(
                SteamErrorCode::InvalidArgument,
                format!("corrupt local achievements JSON at {}: {e}", path.display()),
            )
        })?;
        if let Some(arr) = root.get("unlocked").and_then(Json::as_array) {
            for item in arr {
                if let Some(id) = item.as_str() {
                    if validate_api_name(id, "achievement id").is_ok() {
                        self.unlocked.insert(id.to_owned());
                    }
                }
            }
        }
        if let Some(pairs) = root.get("stats").and_then(Json::as_object) {
            for (k, v) in pairs {
                if validate_api_name(k, "stat name").is_ok() {
                    if let Some(n) = v.as_i64().and_then(|n| i32::try_from(n).ok()) {
                        self.stats.insert(k.clone(), n);
                    }
                }
            }
        }
        Ok(())
    }

    fn save_local_if_configured(&self) -> Result<(), SteamError> {
        let Some(path) = &self.local_path else { return Ok(()) };
        let unlocked = Json::arr(self.unlocked.iter().cloned().map(Json::Str));
        let stats = Json::obj(self.stats.iter().map(|(k, &v)| (k.clone(), Json::Num(f64::from(v)))));
        let doc = Json::obj([
            ("format", Json::Str(LOCAL_FORMAT.into())),
            ("unlocked", unlocked),
            ("stats", stats),
        ]);
        let mut pretty = doc.to_pretty();
        pretty.push('\n');
        atomic_write_file(path, pretty.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_achievements_persist_and_reload_cleanly() {
        let dir = std::env::temp_dir().join(format!("specula-steam-ach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("achievements.json");

        let mut ach = Achievements::offline(Some(file.clone())).expect("offline init");
        assert!(!ach.request_current_stats().unwrap());
        assert!(!ach.is_unlocked("ACH_WIN").unwrap());
        assert_eq!(ach.get_stat_i32("runs").unwrap(), 0);

        assert!(!ach.unlock("ACH_WIN").unwrap().is_synced());
        assert!(!ach.set_stat_i32("runs", 7).unwrap().is_synced());
        assert!(ach.is_unlocked("ACH_WIN").unwrap());
        assert_eq!(ach.get_stat_i32("runs").unwrap(), 7);
        assert!(ach.is_dirty());

        assert!(!ach.store_stats().unwrap().is_synced());
        assert!(!ach.is_dirty());

        let mut reloaded = Achievements::offline(Some(file.clone())).expect("reload");
        assert!(reloaded.is_unlocked("ACH_WIN").unwrap());
        assert_eq!(reloaded.get_stat_i32("runs").unwrap(), 7);
        assert_eq!(reloaded.unlocked_ids(), vec!["ACH_WIN".to_owned()]);

        reloaded.clear("ACH_WIN").unwrap();
        assert!(!reloaded.is_unlocked("ACH_WIN").unwrap());

        assert_eq!(reloaded.unlock("").unwrap_err().code, SteamErrorCode::InvalidArgument);
        assert_eq!(reloaded.set_stat_i32("bad\0stat", 1).unwrap_err().code, SteamErrorCode::InvalidArgument);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
