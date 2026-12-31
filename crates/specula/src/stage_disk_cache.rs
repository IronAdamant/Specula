//! Cross-process disk-backed [`StageDiskStore`] for `specula_model::shared_stage_cache()`.
//!
//! Routes every write and delete through [`crate::disk::book`] (`Category::Cache`, `Need::Agent`)
//! using crash-safe `write_atomic` + `remove_file_inside` / `remove_tree_inside` so `disk_guard`
//! and `engine_thread_guard` stay 100% enforced, self-heals torn or corrupted `.scache` files, and
//! prunes stale sibling `<old_fingerprint>` directories on startup.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::ThreadId;
use std::time::{SystemTime, UNIX_EPOCH};

use specula_model::{
    attach_shared_stage_disk_store, DiskStageCache, StageDiskStore, StageId,
    MODEL_SOURCE_FINGERPRINT,
};

use crate::disk::{self, Category, Need};

/// Exact byte length of the `SPCLSTG1` `.scache` framing header (`stage_cache.rs`).
const MIN_VALID_SCACHE_BYTES: u64 = 36;

struct BookStageDiskStore {
    layout: DiskStageCache,
    engine_thread: Option<ThreadId>,
}

impl BookStageDiskStore {
    #[inline]
    fn assert_off_engine_thread(&self) {
        debug_assert!(
            self.engine_thread != Some(std::thread::current().id()),
            "stage_disk_cache I/O must never run on the engine thread"
        );
    }
}

impl StageDiskStore for BookStageDiskStore {
    fn load_blob(&self, stage: StageId, key: u64) -> Option<Vec<u8>> {
        self.assert_off_engine_thread();
        std::fs::read(self.layout.entry_path(stage, key)).ok()
    }

    fn save_blob(&self, stage: StageId, key: u64, encoded_blob: &[u8]) {
        self.assert_off_engine_thread();
        let dst = self.layout.entry_path(stage, key);
        if std::fs::metadata(&dst).is_ok_and(|m| m.is_file() && m.len() >= MIN_VALID_SCACHE_BYTES) {
            return;
        }
        let _ = disk::book().write_atomic(
            Category::Cache,
            "stage_cache",
            &dst,
            encoded_blob,
            Need::Agent,
        );
    }

    fn invalidate_blob(&self, stage: StageId, key: u64) {
        self.assert_off_engine_thread();
        let dst = self.layout.entry_path(stage, key);
        if let Ok(bytes) = disk::remove_file_inside(self.layout.root(), &dst) {
            disk::book().wrote(Category::Cache, "stage_cache", -(bytes as i64), -1);
        }
    }
}

fn is_fingerprint_dir_name(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn dir_recency(dir: &Path, dir_meta: &std::fs::Metadata) -> SystemTime {
    let mut newest = dir_meta.modified().unwrap_or(UNIX_EPOCH);
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten().take(64) {
            if let Ok(t) = std::fs::symlink_metadata(entry.path()).and_then(|m| m.modified()) {
                if t > newest {
                    newest = t;
                }
            }
        }
    }
    newest
}

/// Prunes stale sibling `<old_fingerprint>` folders directly under `base_dir`, keeping the active
/// `MODEL_SOURCE_FINGERPRINT` plus at most 1 most recently updated sibling folder.
pub fn prune_stale_stage_cache_siblings(base_dir: &Path) -> usize {
    let canon_base = disk::canonical(base_dir);
    let Ok(rd) = std::fs::read_dir(&canon_base) else {
        return 0;
    };
    let mut siblings: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else { continue };
        if !is_fingerprint_dir_name(name) || name == MODEL_SOURCE_FINGERPRINT {
            continue;
        }
        let dir = canon_base.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&dir) else { continue };
        let ft = meta.file_type();
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        siblings.push((dir_recency(&dir, &meta), dir));
    }
    siblings.sort_by(|a, b| b.cmp(a));
    let mut pruned = 0;
    for (_, stale_dir) in siblings.into_iter().skip(1) {
        if let Ok((files, bytes)) = disk::remove_tree_inside(&canon_base, &stale_dir) {
            disk::book().wrote(Category::Cache, "stage_cache", -(bytes as i64), -(files as i64));
            pruned += 1;
        }
    }
    pruned
}

fn stage_cache_base_dir(default_cache_dir: &Path) -> Option<PathBuf> {
    if std::env::var("SPECULA_DISK_CACHE").ok().as_deref() == Some("0") {
        return None;
    }
    Some(
        std::env::var_os("SPECULA_STAGE_CACHE_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| default_cache_dir.join("stage-cache")),
    )
}

fn attach_at_base(base: &Path, engine_thread: Option<ThreadId>) -> PathBuf {
    let _ = prune_stale_stage_cache_siblings(base);
    let root = base.join(MODEL_SOURCE_FINGERPRINT);
    let canon_root = disk::canonical(&root);
    let under_primary = disk::book()
        .root(Category::Cache)
        .is_some_and(|primary| canon_root.starts_with(&primary));
    if !under_primary {
        disk::book().add_root(Category::Cache, canon_root.clone());
    }
    let _ = disk::book().make_dir(Category::Cache, &canon_root, Need::Agent);
    attach_shared_stage_disk_store(Some(Arc::new(BookStageDiskStore {
        layout: DiskStageCache::new(canon_root),
        engine_thread,
    })));
    root
}

/// Resolves the cross-process stage cache root when enabled (`SPECULA_DISK_CACHE != "0"`):
/// prefers `SPECULA_STAGE_CACHE_DIR` (shared across test binaries and spawned headless servers),
/// otherwise uses `<default_cache_dir>/stage-cache`.
pub fn resolve_stage_cache_root(default_cache_dir: &Path) -> Option<PathBuf> {
    let base = stage_cache_base_dir(default_cache_dir)?;
    Some(base.join(MODEL_SOURCE_FINGERPRINT))
}

/// Attaches the `disk::book()`-accounted cross-process disk store to `shared_stage_cache()`.
/// Safe to call at engine startup (idempotent) before the engine loop enters.
pub fn attach_engine_stage_disk_cache(default_cache_dir: &Path) -> Option<PathBuf> {
    let base = stage_cache_base_dir(default_cache_dir)?;
    Some(attach_at_base(&base, Some(std::thread::current().id())))
}

/// Attaches the shared cross-process disk store for integration tests when `SPECULA_STAGE_CACHE_DIR`
/// is set (and `SPECULA_DISK_CACHE != "0"`), so pure-CPU test binaries and spawned headless
/// `specula` servers share identical Stage 4a & Stage 6 artifacts across processes.
pub fn attach_test_stage_disk_cache_from_env() -> Option<PathBuf> {
    if std::env::var("SPECULA_DISK_CACHE").ok().as_deref() == Some("0") {
        return None;
    }
    let dir = std::env::var_os("SPECULA_STAGE_CACHE_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)?;
    Some(attach_at_base(&dir, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn book_store_atomic_write_and_corrupt_scache_self_healing_plus_sibling_pruning() {
        let base = std::env::temp_dir().join(format!("specula_sdc_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let active = base.join(MODEL_SOURCE_FINGERPRINT);
        let old1 = base.join("0000000000000001");
        let old2 = base.join("0000000000000002");
        let old3 = base.join("0000000000000003");
        let keep_note = base.join("README_not_a_hash");
        for d in [&active, &old1, &old2, &old3, &keep_note] {
            std::fs::create_dir_all(d).unwrap();
        }
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (idx, d) in [&old1, &old2, &old3].into_iter().enumerate() {
            let f = d.join("s3_deadbeef.scache");
            std::fs::write(&f, [0u8; 40]).unwrap();
            let f_open = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
            f_open.set_modified(t0 + Duration::from_secs(idx as u64 * 10)).unwrap();
        }
        let pruned = prune_stale_stage_cache_siblings(&base);
        assert_eq!(pruned, 2);
        assert!(active.is_dir() && old3.is_dir() && keep_note.is_dir());
        assert!(!old1.exists() && !old2.exists());

        let canon_root = disk::canonical(&active);
        disk::book().add_root(Category::Cache, canon_root.clone());
        let store = BookStageDiskStore { layout: DiskStageCache::new(canon_root), engine_thread: None };
        let key = 0xabcd_0123_4567_89ef;
        let dst = store.layout.entry_path(StageId::FacsBodyDeltas, key);

        // 1. Short (< 36 byte) truncated stub is overwritten directly by `save_blob`.
        std::fs::write(&dst, b"torn").unwrap();
        let valid = DiskStageCache::encode_blob(StageId::FacsBodyDeltas, key, &[1, 2, 3, 4]).unwrap();
        store.save_blob(StageId::FacsBodyDeltas, key, &valid);
        assert_eq!(store.load_blob(StageId::FacsBodyDeltas, key).as_deref(), Some(valid.as_slice()));

        // 2. Full-length (>= 36 byte) corrupted blob is removed by `invalidate_blob` and replaced.
        std::fs::write(&dst, vec![0xff; 64]).unwrap();
        store.invalidate_blob(StageId::FacsBodyDeltas, key);
        assert!(!dst.exists());
        store.save_blob(StageId::FacsBodyDeltas, key, &valid);
        assert_eq!(store.load_blob(StageId::FacsBodyDeltas, key).as_deref(), Some(valid.as_slice()));

        let _ = std::fs::remove_dir_all(&base);
    }
}
