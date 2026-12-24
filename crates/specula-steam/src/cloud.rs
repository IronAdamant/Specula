//! Steam Cloud saves (`ISteamRemoteStorage`) with local-directory-first authoritative storage.
//!
//! Design invariant: **local disk is always authoritative.** Every [`CloudSaves::write`] writes
//! atomically inside `local_dir` first, then mirrors to Steam Cloud when Steam is ready and
//! cloud is enabled for both account and app. If Steam is absent, disabled, or returns a write
//! failure, the local save succeeds intact and reports the degradation in [`CloudWriteReport`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use specula_core::trace_event;

use crate::client::SteamHandle;
use crate::error::{
    atomic_write_file, validate_cloud_filename, validate_cloud_size, SteamError, SteamErrorCode,
    MAX_CLOUD_FILES, MAX_CLOUD_FILE_BYTES,
};
use crate::TRACE_SUB;

/// Steam Cloud storage quota in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloudQuota {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

/// Summary of one file across local storage and Steam Cloud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFileEntry {
    pub name: String,
    pub local_size: Option<u64>,
    pub cloud_size: Option<u64>,
}

/// Outcome of a local-first [`CloudSaves::write`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudWriteReport {
    pub bytes_written: usize,
    pub mirrored_to_cloud: bool,
    pub cloud_error: Option<SteamError>,
}

/// Outcome of [`CloudSaves::delete`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudDeleteReport {
    pub deleted_local: bool,
    pub deleted_cloud: bool,
    pub cloud_error: Option<SteamError>,
}

/// Outcome of a bulk sync operation ([`CloudSaves::sync_to_cloud`] / [`CloudSaves::pull_missing_from_cloud`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudSyncSummary {
    pub transferred: usize,
    pub skipped: usize,
    pub failed: Vec<(String, SteamError)>,
}

/// Local-first save store with transparent Steam Cloud mirroring.
pub struct CloudSaves {
    steam: SteamHandle,
    local_dir: PathBuf,
}

impl CloudSaves {
    /// Creates a `CloudSaves` facade anchored at `local_dir`.
    pub fn new(steam: SteamHandle, local_dir: PathBuf) -> Result<Self, SteamError> {
        std::fs::create_dir_all(&local_dir)
            .map_err(|e| SteamError::from_io("create local save directory", &e))?;
        Ok(Self { steam, local_dir })
    }

    /// Creates a purely local `CloudSaves` store without Steam.
    pub fn offline(local_dir: PathBuf) -> Result<Self, SteamError> {
        Self::new(SteamHandle::offline(), local_dir)
    }

    /// Local authoritative save directory.
    pub fn local_dir(&self) -> &Path {
        &self.local_dir
    }

    /// Whether Steam Cloud is enabled for the user's account (`IsCloudEnabledForAccount`).
    pub fn is_cloud_enabled_for_account(&self) -> bool {
        let guard = self.steam.lock();
        guard
            .ready_api()
            .and_then(|api| api.is_cloud_enabled_for_account())
            .unwrap_or(false)
    }

    /// Whether Steam Cloud is enabled for this application (`IsCloudEnabledForApp`).
    pub fn is_cloud_enabled_for_app(&self) -> bool {
        let guard = self.steam.lock();
        guard
            .ready_api()
            .and_then(|api| api.is_cloud_enabled_for_app())
            .unwrap_or(false)
    }

    /// `true` iff Steam is ready and cloud is enabled for both account and app.
    pub fn is_cloud_enabled(&self) -> bool {
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else { return false };
        api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false)
    }

    /// Writes `data` to `local_dir/<name>` atomically first, then mirrors to Steam Cloud
    /// if available and enabled.
    ///
    /// Local writes never fail solely because Steam is absent, disabled, or returns failure.
    pub fn write(&self, name: &str, data: &[u8]) -> Result<CloudWriteReport, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let len_i32 = validate_cloud_size(data.len())?;
        let local_path = self.resolve_confined_local_path(name)?;
        atomic_write_file(&local_path, data)?;

        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else {
            return Ok(CloudWriteReport {
                bytes_written: data.len(),
                mirrored_to_cloud: false,
                cloud_error: None,
            });
        };
        let enabled = api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false);
        if !enabled {
            return Ok(CloudWriteReport {
                bytes_written: data.len(),
                mirrored_to_cloud: false,
                cloud_error: Some(SteamError::new(
                    SteamErrorCode::CloudDisabled,
                    "Steam Cloud is disabled for account or app; kept local save",
                )),
            });
        }
        match api.file_write(&c_name, data, len_i32) {
            Ok(()) => Ok(CloudWriteReport {
                bytes_written: data.len(),
                mirrored_to_cloud: true,
                cloud_error: None,
            }),
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.cloud.write_fallback",
                    file = name,
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                Ok(CloudWriteReport {
                    bytes_written: data.len(),
                    mirrored_to_cloud: false,
                    cloud_error: Some(err),
                })
            }
        }
    }

    /// Reads `name` from local storage first; if absent locally and Steam Cloud is active,
    /// pulls from Steam Cloud and caches it locally before returning.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let local_path = self.resolve_confined_local_path(name)?;
        if local_path.is_file() {
            return read_bounded_local(&local_path);
        }
        let cloud_bytes = {
            let guard = self.steam.lock();
            let api = guard.ready_api().map_err(|_| {
                SteamError::new(SteamErrorCode::NotFound, format!("local save '{name}' not found"))
            })?;
            let enabled = api.is_cloud_enabled_for_account().unwrap_or(false)
                && api.is_cloud_enabled_for_app().unwrap_or(false);
            if !enabled {
                return Err(SteamError::new(
                    SteamErrorCode::NotFound,
                    format!("save '{name}' not found locally and Steam Cloud is disabled"),
                ));
            }
            api.file_read(&c_name)?
        };
        let _ = atomic_write_file(&local_path, &cloud_bytes);
        Ok(cloud_bytes)
    }

    /// Reads `name` directly from Steam Cloud without checking local disk.
    pub fn read_cloud_only(&self, name: &str) -> Result<Vec<u8>, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let guard = self.steam.lock();
        let api = guard.ready_api()?;
        if !(api.is_cloud_enabled_for_account()? && api.is_cloud_enabled_for_app()?) {
            return Err(SteamError::new(
                SteamErrorCode::CloudDisabled,
                "Steam Cloud is disabled for account or app",
            ));
        }
        api.file_read(&c_name)
    }

    /// Returns `true` if `name` exists locally or in Steam Cloud.
    pub fn exists(&self, name: &str) -> Result<bool, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        if self.resolve_confined_local_path(name)?.is_file() {
            return Ok(true);
        }
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else { return Ok(false) };
        let enabled = api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false);
        if !enabled {
            return Ok(false);
        }
        Ok(api.file_exists(&c_name).unwrap_or(false))
    }

    /// Returns `true` if `name` exists on local disk.
    pub fn exists_locally(&self, name: &str) -> Result<bool, SteamError> {
        let _ = validate_cloud_filename(name)?;
        Ok(self.resolve_confined_local_path(name)?.is_file())
    }

    /// Returns `true` if `name` exists in Steam Cloud (returns `Ok(false)` when offline).
    pub fn exists_in_cloud(&self, name: &str) -> Result<bool, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else { return Ok(false) };
        let enabled = api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false);
        if !enabled {
            return Ok(false);
        }
        api.file_exists(&c_name)
    }

    /// Size of `name` in bytes (local-first, falling back to Steam Cloud `GetFileSize`).
    pub fn file_size(&self, name: &str) -> Result<u64, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let local_path = self.resolve_confined_local_path(name)?;
        if local_path.is_file() {
            let meta = std::fs::metadata(&local_path)
                .map_err(|e| SteamError::from_io("stat local save file", &e))?;
            return Ok(meta.len());
        }
        let guard = self.steam.lock();
        let api = guard.ready_api().map_err(|_| {
            SteamError::new(SteamErrorCode::NotFound, format!("save '{name}' not found"))
        })?;
        if !api.file_exists(&c_name)? {
            return Err(SteamError::new(
                SteamErrorCode::NotFound,
                format!("save '{name}' not found locally or in Steam Cloud"),
            ));
        }
        api.get_file_size(&c_name)
    }

    /// Size of `name` in Steam Cloud (`Ok(None)` when absent or offline).
    pub fn cloud_file_size(&self, name: &str) -> Result<Option<u64>, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else { return Ok(None) };
        if !(api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false))
        {
            return Ok(None);
        }
        if !api.file_exists(&c_name)? {
            return Ok(None);
        }
        Ok(Some(api.get_file_size(&c_name)?))
    }

    /// Deletes `name` from local disk and from Steam Cloud when live.
    pub fn delete(&self, name: &str) -> Result<CloudDeleteReport, SteamError> {
        let c_name = validate_cloud_filename(name)?;
        let local_path = self.resolve_confined_local_path(name)?;
        let deleted_local = if local_path.is_file() {
            std::fs::remove_file(&local_path)
                .map_err(|e| SteamError::from_io("delete local save file", &e))?;
            true
        } else {
            false
        };

        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else {
            return Ok(CloudDeleteReport {
                deleted_local,
                deleted_cloud: false,
                cloud_error: None,
            });
        };
        let enabled = api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false);
        if !enabled {
            return Ok(CloudDeleteReport {
                deleted_local,
                deleted_cloud: false,
                cloud_error: None,
            });
        }
        match api.file_delete(&c_name) {
            Ok(deleted_cloud) => Ok(CloudDeleteReport {
                deleted_local,
                deleted_cloud,
                cloud_error: None,
            }),
            Err(err) => Ok(CloudDeleteReport {
                deleted_local,
                deleted_cloud: false,
                cloud_error: Some(err),
            }),
        }
    }

    /// Lists all files merged across local storage and Steam Cloud in deterministic name order.
    pub fn list(&self) -> Result<Vec<CloudFileEntry>, SteamError> {
        let mut merged: BTreeMap<String, CloudFileEntry> = BTreeMap::new();
        let mut local_files = Vec::new();
        walk_local_dir(&self.local_dir, &self.local_dir, &mut local_files)?;
        for (rel, size) in local_files {
            merged.insert(
                rel.clone(),
                CloudFileEntry { name: rel, local_size: Some(size), cloud_size: None },
            );
        }
        let guard = self.steam.lock();
        if let Ok(api) = guard.ready_api() {
            if api.is_cloud_enabled_for_account().unwrap_or(false)
                && api.is_cloud_enabled_for_app().unwrap_or(false)
            {
                if let Ok(cloud_files) = api.list_files() {
                    for (name, size) in cloud_files {
                        if validate_cloud_filename(&name).is_err() {
                            continue;
                        }
                        merged
                            .entry(name.clone())
                            .and_modify(|e| e.cloud_size = Some(size))
                            .or_insert(CloudFileEntry {
                                name,
                                local_size: None,
                                cloud_size: Some(size),
                            });
                    }
                }
            }
        }
        Ok(merged.into_values().collect())
    }

    /// Queries Steam Cloud quota (`GetQuota`). Returns `Ok(None)` when offline or disabled.
    pub fn quota(&self) -> Result<Option<CloudQuota>, SteamError> {
        let guard = self.steam.lock();
        let Ok(api) = guard.ready_api() else { return Ok(None) };
        if !(api.is_cloud_enabled_for_account().unwrap_or(false)
            && api.is_cloud_enabled_for_app().unwrap_or(false))
        {
            return Ok(None);
        }
        let (total_bytes, available_bytes) = api.get_quota()?;
        Ok(Some(CloudQuota { total_bytes, available_bytes }))
    }

    /// Mirrors every local save file up to Steam Cloud (no-op when offline or disabled).
    pub fn sync_to_cloud(&self) -> Result<CloudSyncSummary, SteamError> {
        let mut summary = CloudSyncSummary::default();
        if !self.is_cloud_enabled() {
            return Ok(summary);
        }
        let mut local_files = Vec::new();
        walk_local_dir(&self.local_dir, &self.local_dir, &mut local_files)?;
        for (name, _) in local_files {
            let c_name = match validate_cloud_filename(&name) {
                Ok(c) => c,
                Err(_) => {
                    summary.skipped += 1;
                    continue;
                }
            };
            let local_path = match self.resolve_confined_local_path(&name) {
                Ok(p) => p,
                Err(err) => {
                    summary.failed.push((name, err));
                    continue;
                }
            };
            let bytes = match read_bounded_local(&local_path) {
                Ok(b) => b,
                Err(err) => {
                    summary.failed.push((name, err));
                    continue;
                }
            };
            let len_i32 = match validate_cloud_size(bytes.len()) {
                Ok(l) => l,
                Err(err) => {
                    summary.failed.push((name, err));
                    continue;
                }
            };
            let guard = self.steam.lock();
            match guard.ready_api().and_then(|api| api.file_write(&c_name, &bytes, len_i32)) {
                Ok(()) => summary.transferred += 1,
                Err(err) => summary.failed.push((name, err)),
            }
        }
        Ok(summary)
    }

    /// Downloads any Steam Cloud files not yet present in `local_dir`.
    pub fn pull_missing_from_cloud(&self) -> Result<CloudSyncSummary, SteamError> {
        let mut summary = CloudSyncSummary::default();
        let cloud_entries = {
            let guard = self.steam.lock();
            let Ok(api) = guard.ready_api() else { return Ok(summary) };
            if !(api.is_cloud_enabled_for_account().unwrap_or(false)
                && api.is_cloud_enabled_for_app().unwrap_or(false))
            {
                return Ok(summary);
            }
            api.list_files()?
        };
        for (name, _) in cloud_entries {
            if validate_cloud_filename(&name).is_err() {
                summary.skipped += 1;
                continue;
            }
            let local_path = match self.resolve_confined_local_path(&name) {
                Ok(p) => p,
                Err(err) => {
                    summary.failed.push((name, err));
                    continue;
                }
            };
            if local_path.is_file() {
                summary.skipped += 1;
                continue;
            }
            match self.read_cloud_only(&name) {
                Ok(bytes) => match atomic_write_file(&local_path, &bytes) {
                    Ok(()) => summary.transferred += 1,
                    Err(err) => summary.failed.push((name, err)),
                },
                Err(err) => summary.failed.push((name, err)),
            }
        }
        Ok(summary)
    }

    fn resolve_confined_local_path(&self, validated_name: &str) -> Result<PathBuf, SteamError> {
        check_not_link(&self.local_dir)?;
        let mut path = self.local_dir.clone();
        for segment in validated_name.split('/') {
            path.push(segment);
            check_not_link(&path)?;
        }
        Ok(path)
    }
}

fn is_link_meta(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    m.file_type().is_symlink()
}

fn check_not_link(path: &Path) -> Result<(), SteamError> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if is_link_meta(&m) => Err(SteamError::new(
            SteamErrorCode::InvalidArgument,
            format!("refusing to traverse symlink or reparse point at '{}'", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SteamError::from_io("inspect local save path", &e)),
    }
}

fn read_bounded_local(path: &Path) -> Result<Vec<u8>, SteamError> {
    let meta = std::fs::metadata(path).map_err(|e| SteamError::from_io("stat local save", &e))?;
    if meta.len() as usize > MAX_CLOUD_FILE_BYTES {
        return Err(SteamError::new(
            SteamErrorCode::SizeExceeded,
            format!("local save {} is {} bytes (maximum {MAX_CLOUD_FILE_BYTES})", path.display(), meta.len()),
        ));
    }
    std::fs::read(path).map_err(|e| SteamError::from_io("read local save", &e))
}

fn walk_local_dir(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, u64)>,
) -> Result<(), SteamError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| SteamError::from_io("read local save directory", &e))?;
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if out.len() >= MAX_CLOUD_FILES {
            break;
        }
        let name_str = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name_str.starts_with('.') {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
        if is_link_meta(&meta) {
            continue;
        }
        if meta.is_dir() {
            walk_local_dir(root, &p, out)?;
        } else if meta.is_file() {
            let Ok(rel) = p.strip_prefix(root) else { continue };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if validate_cloud_filename(&rel_str).is_ok() {
                out.push((rel_str, meta.len()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_cloud_saves_round_trip_and_block_traversal() {
        let dir = std::env::temp_dir().join(format!("specula-steam-cloud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let cloud = CloudSaves::offline(dir.clone()).expect("offline cloud");
        assert!(!cloud.is_cloud_enabled());
        assert_eq!(cloud.quota().unwrap(), None);

        let report = cloud.write("saves/slot1.sav", b"hello-sepulcra").unwrap();
        assert_eq!(report.bytes_written, 14);
        assert!(!report.mirrored_to_cloud);
        assert!(report.cloud_error.is_none());

        assert!(cloud.exists("saves/slot1.sav").unwrap());
        assert_eq!(cloud.file_size("saves/slot1.sav").unwrap(), 14);
        assert_eq!(cloud.read("saves/slot1.sav").unwrap(), b"hello-sepulcra");

        let listed = cloud.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "saves/slot1.sav");
        assert_eq!(listed[0].local_size, Some(14));
        assert_eq!(listed[0].cloud_size, None);

        let del = cloud.delete("saves/slot1.sav").unwrap();
        assert!(del.deleted_local);
        assert!(!del.deleted_cloud);
        assert!(!cloud.exists("saves/slot1.sav").unwrap());
        assert_eq!(cloud.read("saves/slot1.sav").unwrap_err().code, SteamErrorCode::NotFound);

        assert_eq!(cloud.write("../escape.sav", b"x").unwrap_err().code, SteamErrorCode::InvalidArgument);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
