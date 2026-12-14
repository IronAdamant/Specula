//! Read-only `.spak` virtual filesystem helpers for shipped games and standalone executables.
//!
//! Discovers `base.spak` + lexicographically sorted `patch_*.spak` archives beside the running
//! executable (or in a specified folder), optionally verifies their OS SHA-256 seals when listed
//! in `release.json`, and mounts them into a layered [`PackStack`] implementing [`AssetSource`].
//! All disk reads here happen once at startup before the engine loop begins.

pub use specula_pack::{AssetSource, PackOrigin, PackReader, PackSeal, PackStack, SealStatus};
use specula_core::Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Discovers `base.spak` followed by lexicographically sorted `patch_*.spak` files inside `dir`.
/// Returns an empty list if `base.spak` is not present.
pub fn discover_pack_paths(dir: &Path) -> Vec<PathBuf> {
    let base = dir.join("base.spak");
    if !base.is_file() {
        return Vec::new();
    }
    let mut out = vec![base];
    let mut patches: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with("patch_") && name.ends_with(".spak") {
                patches.push((name.to_owned(), path));
            }
        }
    }
    patches.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(patches.into_iter().map(|(_, p)| p));
    out
}

/// Discovers `base.spak` + sorted `patch_*.spak` in the directory containing the current executable.
pub fn discover_packs_beside_exe() -> Vec<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(discover_pack_paths))
        .unwrap_or_default()
}

/// Maximum size of a `release.json` manifest read beside an executable.
const MAX_RELEASE_JSON_BYTES: u64 = 1024 * 1024;

/// Reads expected `(pack_file, sha256)` seal entries from `dir/release.json` when present.
/// Returns `Ok(Vec::new())` if no `release.json` sits in `dir`, and `Err` if `release.json`
/// exists but is malformed (failing closed instead of silently skipping seal verification).
pub fn read_release_seals(dir: &Path) -> Result<Vec<(String, Option<String>)>, String> {
    let path = dir.join("release.json");
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("cannot stat {}: {e}", path.display())),
    };
    if !meta.is_file() || meta.len() > MAX_RELEASE_JSON_BYTES {
        return Err(format!("{} is not a valid release manifest file", path.display()));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let root = Json::parse(&text).map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    if root.get("format").and_then(Json::as_str) != Some("specula.release.v1") {
        return Err(format!("{}: unsupported release manifest format", path.display()));
    }
    let mut seals = Vec::new();
    if let Some(arr) = root.get("packs") {
        let items = arr.as_array().ok_or_else(|| format!("{}: \"packs\" must be an array", path.display()))?;
        for (idx, item) in items.iter().enumerate() {
            let file = item
                .get("file")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{}: packs[{idx}] missing string \"file\"", path.display()))?;
            let sha256 = match item.get("sha256") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_str()
                        .ok_or_else(|| format!("{}: packs[{idx}].sha256 must be a string or null", path.display()))?
                        .to_owned(),
                ),
            };
            seals.push((file.replace('\\', "/"), sha256));
        }
    }
    Ok(seals)
}

/// Opens ordered `.spak` files into a [`PackStack`] (`paths[0]` as [`PackOrigin::Base`],
/// subsequent files as [`PackOrigin::Patch`]`(1..)`).
pub fn open_pack_stack(paths: &[PathBuf]) -> Result<PackStack, String> {
    open_pack_stack_verified(paths, &[])
}

/// Opens ordered `.spak` files into a [`PackStack`], verifying OS SHA-256 seals for any file
/// present in `expected_seals` when OS SHA-256 is supported (Windows CNG).
pub fn open_pack_stack_verified(paths: &[PathBuf], expected_seals: &[(String, Option<String>)]) -> Result<PackStack, String> {
    open_pack_stack_verified_in(None, paths, expected_seals).map(|(stack, _)| stack)
}

/// Opens ordered `.spak` files into a [`PackStack`] relative to `base_dir` (for exact relative-path
/// seal matching), verifies OS SHA-256 seals against `expected_seals`, and returns verified pack
/// digests for crash reporting (`BuildInfo::pack_digests`).
pub fn open_pack_stack_verified_in(
    base_dir: Option<&Path>,
    paths: &[PathBuf],
    expected_seals: &[(String, Option<String>)],
) -> Result<(PackStack, BTreeMap<String, String>), String> {
    if paths.is_empty() {
        return Err("no .spak archive paths were provided".into());
    }
    let mut stack = PackStack::new();
    let mut digests = BTreeMap::new();
    for (idx, path) in paths.iter().enumerate() {
        let rel_key = base_dir
            .and_then(|root| path.strip_prefix(root).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/"));
        let name_key = path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        let lookup_key = rel_key.as_deref().or(name_key.as_deref());
        let expected = expected_seals.iter().find(|(k, _)| {
            let kn = k.replace('\\', "/");
            rel_key.as_deref() == Some(kn.as_str()) || (base_dir.is_none() && name_key.as_deref() == Some(kn.as_str()))
        });
        if let Some((_, Some(expected_sha))) = expected {
            match specula_pack::verify_seal(path, expected_sha) {
                Ok(SealStatus::Verified(seal)) => {
                    if let Some(k) = lookup_key {
                        digests.insert(k.to_owned(), seal.sha256_hex);
                    }
                }
                Ok(SealStatus::UnsupportedPlatform) => {}
                Ok(SealStatus::Mismatch { expected, actual }) => {
                    return Err(format!("pack seal mismatch for {}: expected {expected}, got {actual}", path.display()));
                }
                Err(e) => {
                    return Err(format!("failed to verify pack seal for {}: {e}", path.display()));
                }
            }
        }
        let reader = PackReader::open(path).map_err(|e| format!("cannot open pack {}: {e}", path.display()))?;
        let origin = if idx == 0 { PackOrigin::Base } else { PackOrigin::Patch(idx as u32) };
        stack.push(origin, reader);
    }
    Ok((stack, digests))
}

/// Opens ordered `.spak` files into a shared [`AssetSource`].
pub fn mount_packs(paths: &[PathBuf]) -> Result<Arc<dyn AssetSource>, String> {
    open_pack_stack(paths).map(|s| Arc::new(s) as Arc<dyn AssetSource>)
}

/// Normalizes a path relative to an assets root (slashes, strips leading `./` or `assets/`).
pub fn normalize_asset_rel(path: &str) -> String {
    let s = path.replace('\\', "/");
    let s = s.strip_prefix("./").unwrap_or(&s);
    s.strip_prefix("assets/").unwrap_or(s).to_owned()
}

/// Reads a UTF-8 text asset from `source`, trying both `rel` and `assets/<rel>` (for packs rooted
/// either at the assets folder or at a project folder containing `game.json` + `assets/...`).
pub fn read_text_compat(source: &dyn AssetSource, rel: &str) -> Option<String> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    if let Ok(text) = source.read_text(norm) {
        return Some(text);
    }
    if let Some(stripped) = norm.strip_prefix("assets/") {
        if let Ok(text) = source.read_text(stripped) {
            return Some(text);
        }
    } else {
        let prefixed = format!("assets/{norm}");
        if let Ok(text) = source.read_text(&prefixed) {
            return Some(text);
        }
    }
    None
}

/// Reads raw bytes of an asset from `source`, trying both `rel` and `assets/<rel>`.
pub fn read_bytes_compat(source: &dyn AssetSource, rel: &str) -> Option<Vec<u8>> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    if let Ok(bytes) = source.read_bytes(norm) {
        return Some(bytes);
    }
    if let Some(stripped) = norm.strip_prefix("assets/") {
        if let Ok(bytes) = source.read_bytes(stripped) {
            return Some(bytes);
        }
    } else {
        let prefixed = format!("assets/{norm}");
        if let Ok(bytes) = source.read_bytes(&prefixed) {
            return Some(bytes);
        }
    }
    None
}

/// Checks whether an asset exists in `source`, trying both `rel` and `assets/<rel>`.
pub fn exists_compat(source: &dyn AssetSource, rel: &str) -> bool {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    if source.exists(norm) {
        return true;
    }
    if let Some(stripped) = norm.strip_prefix("assets/") {
        source.exists(stripped)
    } else {
        source.exists(&format!("assets/{norm}"))
    }
}

/// Lists all visible entries under a directory prefix (`"ui/"`, `"strings/"`, `"recipes/"`, ...),
/// checking both `<prefix>` and `assets/<prefix>` and returning paths relative to the assets root.
pub fn list_dir_compat(source: &dyn AssetSource, prefix: &str) -> Vec<String> {
    let norm = prefix.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    let mut out = Vec::new();
    if let Ok(list) = source.list_prefix(norm) {
        for p in list {
            let rel = p.strip_prefix("assets/").unwrap_or(&p).to_owned();
            if !out.contains(&rel) {
                out.push(rel);
            }
        }
    }
    if !norm.starts_with("assets/") {
        let prefixed = format!("assets/{norm}");
        if let Ok(list) = source.list_prefix(&prefixed) {
            for p in list {
                let rel = p.strip_prefix("assets/").unwrap_or(&p).to_owned();
                if !out.contains(&rel) {
                    out.push(rel);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Builds a read-only project file map (`assets/<rel>` plus `game.json`) from a mounted
/// [`AssetSource`] so runtime subsystems (`timeline`, `elementa`, `vfx`, `audio_service`, `shell`)
/// read packed text assets without touching loose directories on disk.
pub(crate) fn project_files_from_source(source: &dyn AssetSource) -> std::collections::BTreeMap<String, crate::project::ProjectFile> {
    let mut files = std::collections::BTreeMap::new();
    let Ok(all) = source.list_prefix("") else {
        return files;
    };
    let by: Arc<str> = Arc::from("pack");
    for raw in all {
        let norm = raw.replace('\\', "/");
        let norm = norm.trim_start_matches("./");
        if norm == "game.json" {
            if let Ok(text) = source.read_text(norm) {
                files.insert(
                    "game.json".to_owned(),
                    crate::project::ProjectFile::new(crate::project::FileKind::Game, Arc::from(text), 1, Arc::clone(&by)),
                );
            }
            continue;
        }
        let rel = norm.strip_prefix("assets/").unwrap_or(norm);
        let Some(kind) = crate::project::kind_for(crate::project::MountKind::Assets, rel) else {
            continue;
        };
        if kind.is_binary() {
            continue;
        }
        if let Ok(text) = source.read_text(norm) {
            files.insert(
                format!("assets/{rel}"),
                crate::project::ProjectFile::new(kind, Arc::from(text), 1, Arc::clone(&by)),
            );
        }
    }
    files
}
