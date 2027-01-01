//! Part-9-ready read-only layered VFS (`AssetSource`, `LooseDir`, `PackStack`).
//!
//! Layers are mounted in ascending precedence (`Base` -> `Patch(1)` -> `Patch(2)` -> `Mod("...")`).
//! Lookups resolve top-down: a higher-layer `Put` replaces lower layers, and a higher-layer
//! `Tombstone` hides lower layers unless an even higher layer restores the path with a new `Put`.
//! Every visible asset reports its [`PackOrigin`], and the stack exposes deterministic override
//! and multi-mod conflict reports for Part 9 mod tooling.

use crate::error::PackError;
use crate::format::EntryOp;
use crate::path::{is_reparse_or_symlink, validate_asset_path, validate_prefix, walk_shippable_files};
use crate::reader::PackReader;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Provenance layer that supplied an asset in an [`AssetSource`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackOrigin {
    /// Shipped base archive (`base.spak`).
    Base,
    /// Numbered official delta patch (`patch_001.spak`, ...).
    Patch(u32),
    /// Named user/community mod pack (Part 9 seam).
    Mod(String),
    /// Unpacked loose file on disk (dev mode / hot iteration).
    Loose,
}

impl fmt::Display for PackOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackOrigin::Base => f.write_str("base"),
            PackOrigin::Patch(n) => write!(f, "patch:{n}"),
            PackOrigin::Mod(name) => write!(f, "mod:{name}"),
            PackOrigin::Loose => f.write_str("loose"),
        }
    }
}

/// Read-only asset source shared by loose dev trees (`LooseDir`) and packed releases (`PackStack`).
pub trait AssetSource: Send + Sync {
    /// Read the raw bytes of canonical relative `path`.
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError>;

    /// Read canonical relative `path` as UTF-8 text.
    fn read_text(&self, path: &str) -> Result<String, PackError> {
        let bytes = self.read_bytes(path)?;
        String::from_utf8(bytes).map_err(|e| PackError::InvalidUtf8 {
            path: path.to_owned(),
            message: e.to_string(),
        })
    }

    /// True when `path` is valid and currently visible in this source.
    fn exists(&self, path: &str) -> bool;

    /// Resolve two spellings of one asset. Prefer the requested spelling on a tie,
    /// but never let a low layer outrank a later replacement or deletion.
    fn resolve_alias<'a>(&self, requested: &'a str, alternate: &'a str) -> Option<&'a str> {
        [requested, alternate].into_iter().find(|path| self.exists(path))
    }

    /// Sorted canonical paths of all visible assets starting with `prefix` (`""` lists all).
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, PackError>;

    /// Which layer currently supplies `path` (`None` if absent or hidden by a tombstone).
    fn origin_of(&self, path: &str) -> Option<PackOrigin>;
}

/// Loose filesystem directory implementing [`AssetSource`] with strict path confinement.
#[derive(Clone, Debug)]
pub struct LooseDir {
    root: PathBuf,
}

impl LooseDir {
    /// Open an existing directory as a confined read-only [`AssetSource`].
    pub fn open(root: &Path) -> Result<LooseDir, PackError> {
        let root_meta = fs::symlink_metadata(root).map_err(|e| PackError::io(Some(root), e))?;
        if is_reparse_or_symlink(&root_meta) {
            return Err(PackError::InvalidPath {
                path: root.display().to_string(),
                reason: "LooseDir root must not be a symlink or reparse point".into(),
            });
        }
        let canonical = fs::canonicalize(root).map_err(|e| PackError::io(Some(root), e))?;
        let meta = fs::metadata(&canonical).map_err(|e| PackError::io(Some(&canonical), e))?;
        if !meta.is_dir() {
            return Err(PackError::Io {
                path: Some(canonical.display().to_string()),
                message: "expected a directory".into(),
            });
        }
        Ok(LooseDir { root: canonical })
    }

    /// Canonical root path of this loose directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve_file(&self, path: &str) -> Result<Option<PathBuf>, PackError> {
        validate_asset_path(path)?;
        let mut candidate = self.root.clone();
        let segments: Vec<&str> = path.split('/').collect();
        for (idx, seg) in segments.iter().enumerate() {
            candidate.push(seg);
            let meta = match fs::symlink_metadata(&candidate) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(PackError::io(Some(&candidate), e)),
            };
            if is_reparse_or_symlink(&meta) {
                return Err(PackError::InvalidPath {
                    path: path.to_owned(),
                    reason: "symlinks and reparse points are not permitted inside LooseDir".into(),
                });
            }
            if idx + 1 == segments.len() && !meta.is_file() {
                return Ok(None);
            }
        }
        let canonical = fs::canonicalize(&candidate).map_err(|e| PackError::io(Some(&candidate), e))?;
        if !canonical.starts_with(&self.root) {
            return Err(PackError::InvalidPath {
                path: path.to_owned(),
                reason: "resolved path escapes LooseDir root".into(),
            });
        }
        Ok(Some(canonical))
    }
}

impl AssetSource for LooseDir {
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError> {
        let Some(disk_path) = self.resolve_file(path)? else {
            return Err(PackError::NotFound { path: path.to_owned() });
        };
        fs::read(&disk_path).map_err(|e| PackError::io(Some(&disk_path), e))
    }

    fn exists(&self, path: &str) -> bool {
        matches!(self.resolve_file(path), Ok(Some(_)))
    }

    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, PackError> {
        validate_prefix(prefix)?;
        let files = walk_shippable_files(&self.root)?;
        Ok(files
            .into_keys()
            .filter(|rel| rel.starts_with(prefix))
            .collect())
    }

    fn origin_of(&self, path: &str) -> Option<PackOrigin> {
        self.exists(path).then_some(PackOrigin::Loose)
    }
}

/// Kind of cross-layer override recorded by [`PackStack::overrides`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverrideKind {
    /// A higher layer replaced an active file from a lower layer.
    Replaced,
    /// A higher layer tombstoned (hid) an active file from a lower layer.
    Tombstoned,
    /// A higher layer put back a file that an intermediate layer had tombstoned.
    Restored,
}

/// Record of one layer overriding or hiding another layer on a specific asset path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerOverride {
    pub path: String,
    pub shadowed: PackOrigin,
    pub winner: PackOrigin,
    pub kind: OverrideKind,
}

/// Report of a path touched by two or more `Mod(_)` layers (Part 9 mod conflict diagnostics).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModConflict {
    pub path: String,
    /// Mod names that touch this path, in ascending mount order (last mod takes precedence among them).
    pub mods: Vec<String>,
    /// Final winning origin for this path across the whole stack (`None` if tombstoned on top).
    pub winner: Option<PackOrigin>,
}

struct MountedLayer {
    origin: PackOrigin,
    reader: PackReader,
}

/// Ordered stack of mounted `.spak` archives (`Base` -> `Patch` -> optional `Mod`).
pub struct PackStack {
    layers: Vec<MountedLayer>,
    /// Precomputed visible asset index: `canonical_path -> index into self.layers`.
    active: BTreeMap<String, usize>,
}

impl Default for PackStack {
    fn default() -> PackStack {
        PackStack::new()
    }
}

impl PackStack {
    /// Create an empty pack stack with no mounted layers.
    pub fn new() -> PackStack {
        PackStack {
            layers: Vec::new(),
            active: BTreeMap::new(),
        }
    }

    /// Open and mount ordered `(origin, spak_path)` layers (lowest precedence first, highest last).
    pub fn open(layers: &[(PackOrigin, &Path)]) -> Result<PackStack, PackError> {
        let mut stack = PackStack::new();
        for (origin, path) in layers {
            let reader = PackReader::open(path)?;
            stack.push(origin.clone(), reader);
        }
        Ok(stack)
    }

    /// Build a stack from already-opened `(origin, PackReader)` layers (lowest precedence first).
    pub fn from_layers(layers: Vec<(PackOrigin, PackReader)>) -> PackStack {
        let mut stack = PackStack::new();
        for (origin, reader) in layers {
            stack.push(origin, reader);
        }
        stack
    }

    /// Mount an additional layer on top (highest precedence).
    ///
    /// For `PackOrigin::Mod(_)` layers, the root mod manifest (`mod.json`) is skipped so mod
    /// manifests never enter the game's visible asset table or shadow each other.
    pub fn push(&mut self, origin: PackOrigin, reader: PackReader) {
        let idx = self.layers.len();
        let is_mod = matches!(origin, PackOrigin::Mod(_));
        for entry in reader.entries() {
            if is_mod && entry.path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                continue;
            }
            match entry.op {
                EntryOp::Put => {
                    self.active.insert(entry.path.clone(), idx);
                }
                EntryOp::Tombstone => {
                    self.active.remove(&entry.path);
                }
            }
        }
        self.layers.push(MountedLayer { origin, reader });
    }

    /// Number of currently visible (non-tombstoned) assets in the merged view.
    pub fn len(&self) -> usize {
        self.active.len()
    }

    /// True when the merged view has zero visible assets.
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// Mounted layer origins in ascending precedence order (bottom to top).
    pub fn layer_origins(&self) -> Vec<PackOrigin> {
        self.layers.iter().map(|l| l.origin.clone()).collect()
    }

    /// Full layer history of `path` from bottom to top (`Put` and `Tombstone` occurrences).
    pub fn history_of(&self, path: &str) -> Vec<(PackOrigin, EntryOp)> {
        if validate_asset_path(path).is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for layer in &self.layers {
            if matches!(layer.origin, PackOrigin::Mod(_)) && path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                continue;
            }
            if let Some(entry) = layer.reader.entry(path) {
                out.push((layer.origin.clone(), entry.op));
            }
        }
        out
    }

    /// Deterministic report of every cross-layer replacement, tombstone, or restoration.
    pub fn overrides(&self) -> Vec<LayerOverride> {
        let all_paths = self.all_touched_paths();
        let mut out = Vec::new();
        for path in all_paths {
            let mut prev: Option<(PackOrigin, EntryOp)> = None;
            for layer in &self.layers {
                if matches!(layer.origin, PackOrigin::Mod(_)) && path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                    continue;
                }
                let Some(entry) = layer.reader.entry(&path) else {
                    continue;
                };
                if let Some((shadowed, prev_op)) = &prev {
                    let kind = match (*prev_op, entry.op) {
                        (EntryOp::Put, EntryOp::Put) => Some(OverrideKind::Replaced),
                        (EntryOp::Put, EntryOp::Tombstone) => Some(OverrideKind::Tombstoned),
                        (EntryOp::Tombstone, EntryOp::Put) => Some(OverrideKind::Restored),
                        (EntryOp::Tombstone, EntryOp::Tombstone) => None,
                    };
                    if let Some(kind) = kind {
                        out.push(LayerOverride {
                            path: path.clone(),
                            shadowed: shadowed.clone(),
                            winner: layer.origin.clone(),
                            kind,
                        });
                    }
                }
                prev = Some((layer.origin.clone(), entry.op));
            }
        }
        out
    }

    /// Deterministic report of every path touched by two or more `PackOrigin::Mod(_)` layers
    /// (excluding per-mod `mod.json` manifests).
    pub fn mod_conflicts(&self) -> Vec<ModConflict> {
        let all_paths = self.all_touched_paths();
        let mut out = Vec::new();
        for path in all_paths {
            if path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                continue;
            }
            let mut mods = Vec::new();
            for layer in &self.layers {
                if let PackOrigin::Mod(name) = &layer.origin {
                    if layer.reader.entry(&path).is_some() {
                        mods.push(name.clone());
                    }
                }
            }
            if mods.len() >= 2 {
                let winner = self.origin_of(&path);
                out.push(ModConflict { path, mods, winner });
            }
        }
        out
    }

    fn all_touched_paths(&self) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        for layer in &self.layers {
            let is_mod = matches!(layer.origin, PackOrigin::Mod(_));
            for entry in layer.reader.entries() {
                if is_mod && entry.path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                    continue;
                }
                paths.insert(entry.path.clone());
            }
        }
        paths
    }
}

impl AssetSource for PackStack {
    fn resolve_alias<'a>(&self, requested: &'a str, alternate: &'a str) -> Option<&'a str> {
        let candidates = [requested, alternate].map(|p| validate_asset_path(p).ok().map(|_| p));
        for layer in self.layers.iter().rev() {
            for path in candidates.into_iter().flatten() {
                if matches!(layer.origin, PackOrigin::Mod(_)) && path.eq_ignore_ascii_case(crate::mods::MOD_MANIFEST_PATH) {
                    continue;
                }
                if let Some(entry) = layer.reader.entry(path) {
                    return (entry.op == EntryOp::Put).then_some(path);
                }
            }
        }
        None
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError> {
        validate_asset_path(path)?;
        let Some(&layer_idx) = self.active.get(path) else {
            return Err(PackError::NotFound { path: path.to_owned() });
        };
        self.layers[layer_idx].reader.read_bytes(path)
    }

    fn exists(&self, path: &str) -> bool {
        validate_asset_path(path).is_ok() && self.active.contains_key(path)
    }

    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, PackError> {
        validate_prefix(prefix)?;
        Ok(self
            .active
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect())
    }

    fn origin_of(&self, path: &str) -> Option<PackOrigin> {
        validate_asset_path(path).ok()?;
        let &layer_idx = self.active.get(path)?;
        Some(self.layers[layer_idx].origin.clone())
    }
}
