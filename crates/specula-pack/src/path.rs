//! Canonical asset relative-path validation, compression hints, and shippable-file discovery.
//!
//! Every asset inside a `.spak` archive or `AssetSource` is addressed by a canonical forward-slash
//! UTF-8 relative path (for example `recipes/tombstone.json`). Path validation is enforced at both
//! pack creation and pack open/read time so hostile archives can never traverse directories,
//! escape roots, alias paths, or carry OS-specific separators.

use crate::error::PackError;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Hard cap on canonical asset path length in UTF-8 bytes.
pub const MAX_PATH_LEN: usize = 1024;

/// Extensions already compressed at the container/codec level: stored verbatim without DEFLATE.
const PRECOMPRESSED_EXTENSIONS: [&str; 5] = ["png", "ogg", "glb", "jpg", "jpeg"];

/// OS cache files skipped when walking a shippable asset directory.
const IGNORED_EXACT_NAMES: [&str; 3] = ["thumbs.db", "desktop.ini", "ehthumbs.db"];

/// Backup/temp suffixes skipped when walking a shippable asset directory.
const IGNORED_SUFFIXES: [&str; 6] = ["~", ".tmp", ".bak", ".swp", ".swo", ".orig"];

/// Validate a canonical relative asset path.
///
/// Rejects empty paths, paths exceeding [`MAX_PATH_LEN`], NUL or control bytes, backslashes,
/// leading or trailing `/`, empty segments (`//`), `.` or `..` segments, and `:` (Windows drive
/// prefixes such as `C:` and NTFS alternate data streams).
pub fn validate_asset_path(path: &str) -> Result<(), PackError> {
    if path.is_empty() {
        return Err(invalid(path, "path must not be empty"));
    }
    if path.len() > MAX_PATH_LEN {
        return Err(invalid(path, format!("path length {} exceeds limit {}", path.len(), MAX_PATH_LEN)));
    }
    if path.bytes().any(|b| b == 0) {
        return Err(invalid(path, "path contains a NUL byte"));
    }
    if path.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(invalid(path, "path contains an ASCII control character"));
    }
    if path.contains('\\') {
        return Err(invalid(path, "path contains backslash '\\' (use forward slashes)"));
    }
    if path.starts_with('/') {
        return Err(invalid(path, "path must be relative (leading '/' forbidden)"));
    }
    if path.ends_with('/') {
        return Err(invalid(path, "file path must not end with '/'"));
    }
    if path.contains(':') {
        return Err(invalid(path, "path contains ':' (drive prefixes and stream names forbidden)"));
    }
    for seg in path.split('/') {
        if seg.is_empty() {
            return Err(invalid(path, "path contains empty segment ('//')"));
        }
        if seg == "." || seg == ".." {
            return Err(invalid(path, format!("path contains traversal segment {seg:?}")));
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(invalid(path, format!("path segment {seg:?} must not end with '.' or space")));
        }
        if is_windows_reserved_device_name(seg) {
            return Err(invalid(path, format!("path segment {seg:?} uses a reserved Windows device name")));
        }
    }
    Ok(())
}

fn is_windows_reserved_device_name(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or(seg).trim_end_matches(' ');
    let b = stem.as_bytes();
    match b.len() {
        3 => {
            stem.eq_ignore_ascii_case("con")
                || stem.eq_ignore_ascii_case("prn")
                || stem.eq_ignore_ascii_case("aux")
                || stem.eq_ignore_ascii_case("nul")
        }
        4 => {
            let prefix = &stem[..3];
            (prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt"))
                && (b'1'..=b'9').contains(&b[3])
        }
        _ => false,
    }
}

/// Validate a prefix for `list_prefix` or `LicenseMatcher::Prefix`.
///
/// An empty string is permitted (matches all assets). Non-empty prefixes follow the same safety
/// rules as [`validate_asset_path`] except that a single trailing `/` is allowed.
pub fn validate_prefix(prefix: &str) -> Result<(), PackError> {
    if prefix.is_empty() {
        return Ok(());
    }
    let trimmed = prefix.strip_suffix('/').unwrap_or(prefix);
    if trimmed.is_empty() {
        return Err(invalid(prefix, "prefix must not be a bare '/'"));
    }
    validate_asset_path(trimmed)
}

/// True when `path` has a pre-compressed extension (`.png`, `.ogg`, `.glb`, `.jpg`, `.jpeg`).
pub fn should_store_uncompressed(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let Some((_, ext)) = file.rsplit_once('.') else {
        return false;
    };
    PRECOMPRESSED_EXTENSIONS.iter().any(|known| ext.eq_ignore_ascii_case(known))
}

/// True when a directory entry name is hidden (`.foo`) or OS/editor cache junk.
pub fn is_ignored_component(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    if IGNORED_EXACT_NAMES.iter().any(|ignored| name.eq_ignore_ascii_case(ignored)) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    IGNORED_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

/// True when every component of a canonical relative path is shippable (not hidden or cache junk).
pub fn is_shippable_asset_path(path: &str) -> bool {
    validate_asset_path(path).is_ok() && !path.split('/').any(is_ignored_component)
}

/// True when `meta` (from `symlink_metadata`) is a symlink or, on Windows, any NTFS reparse
/// point (such as a directory junction, which `FileType::is_symlink` does not flag).
pub(crate) fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// Walk `root` deterministically and collect every shippable regular file as
/// `canonical_rel_path -> disk_path`, sorted in strict UTF-8 lexicographic order.
///
/// Hidden entries (`.`-prefixed), OS cache files, and temp/backup files are skipped. Symlinks are
/// refused so packs never follow links outside the asset root or loop on cyclic links.
pub fn walk_shippable_files(root: &Path) -> Result<BTreeMap<String, PathBuf>, PackError> {
    let meta = fs::symlink_metadata(root).map_err(|e| PackError::io(Some(root), e))?;
    if is_reparse_or_symlink(&meta) {
        return Err(invalid(
            &root.display().to_string(),
            "asset root directory must not be a symlink or reparse point",
        ));
    }
    if !meta.is_dir() {
        return Err(PackError::Io {
            path: Some(root.display().to_string()),
            message: "expected a directory".into(),
        });
    }
    let mut files = BTreeMap::new();
    walk_recursive(root, "", &mut files)?;
    Ok(files)
}

fn walk_recursive(dir: &Path, prefix: &str, out: &mut BTreeMap<String, PathBuf>) -> Result<(), PackError> {
    let rd = fs::read_dir(dir).map_err(|e| PackError::io(Some(dir), e))?;
    let mut entries = Vec::new();
    for item in rd {
        let entry = item.map_err(|e| PackError::io(Some(dir), e))?;
        entries.push(entry);
    }
    // Sort directory entries before recursing for deterministic error reporting.
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            return Err(invalid(
                &entry.path().display().to_string(),
                "filename is not valid UTF-8",
            ));
        };
        if is_ignored_component(name) {
            continue;
        }
        let disk_path = entry.path();
        let rel = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let meta = fs::symlink_metadata(&disk_path).map_err(|e| PackError::io(Some(&disk_path), e))?;
        if is_reparse_or_symlink(&meta) {
            return Err(invalid(&rel, "symlinks and reparse points are not permitted in asset directories"));
        }
        if meta.is_dir() {
            validate_asset_path(&rel)?;
            walk_recursive(&disk_path, &rel, out)?;
        } else if meta.is_file() {
            validate_asset_path(&rel)?;
            if out.insert(rel.clone(), disk_path).is_some() {
                return Err(PackError::DuplicatePath { path: rel });
            }
        }
    }
    Ok(())
}

fn invalid(path: &str, reason: impl Into<String>) -> PackError {
    PackError::InvalidPath {
        path: path.to_owned(),
        reason: reason.into(),
    }
}
