//! Read-only `.spak` virtual filesystem helpers for shipped games, standalone executables, and
//! opt-in mod mounting (M6 Parts 8 & 9).
//!
//! Discovers `base.spak` + lexicographically sorted `patch_*.spak` archives beside the running
//! executable (or in a specified folder), optionally verifies their OS SHA-256 seals when listed
//! in `release.json`, mounts them into a layered [`PackStack`] implementing [`AssetSource`], and
//! (only when explicitly enabled by `release.json`'s `"mods"` policy and not suppressed by
//! `--no-mods`) discovers, resolves, validates, quarantines, and mounts `.spak` mods from `mods/`.
//! All disk reads here happen once at startup before the engine loop begins.

pub use specula_pack::{
    AssetSource, ModConflict, ModKind, ModManifest, ModOrderConfig, ModPolicy, PackOrigin,
    PackReader, PackSeal, PackStack, SealStatus,
};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// True when `meta` (from `symlink_metadata`) is a symlink or, on Windows, any NTFS reparse point
/// (such as a directory junction, which `FileType::is_symlink` does not report).
fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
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

enum ConfineErr {
    NotFound(String),
    Invalid(String),
}

impl ConfineErr {
    fn into_string(self) -> String {
        match self {
            ConfineErr::NotFound(m) | ConfineErr::Invalid(m) => m,
        }
    }
}

fn check_confined_entry(
    root: &Path,
    rel: &str,
    label: &str,
    expect_dir: bool,
) -> Result<PathBuf, ConfineErr> {
    if rel.is_empty() || rel.len() > 260 {
        return Err(ConfineErr::Invalid(format!("{label}: invalid relative path length")));
    }
    if rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') || rel.contains('\0') {
        return Err(ConfineErr::Invalid(format!(
            "{label}: path {rel:?} must be relative without drive prefixes"
        )));
    }
    let mut cur = root.to_path_buf();
    let segments: Vec<&str> = rel.split(['/', '\\']).collect();
    for (idx, seg) in segments.iter().enumerate() {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return Err(ConfineErr::Invalid(format!(
                "{label}: path {rel:?} contains invalid segment {seg:?}"
            )));
        }
        cur.push(seg);
        let meta = match std::fs::symlink_metadata(&cur) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConfineErr::NotFound(format!(
                    "{label}: cannot stat {}: {e}",
                    cur.display()
                )));
            }
            Err(e) => {
                return Err(ConfineErr::Invalid(format!(
                    "{label}: cannot stat {}: {e}",
                    cur.display()
                )));
            }
        };
        if is_reparse_or_symlink(&meta) {
            return Err(ConfineErr::Invalid(format!(
                "{label}: symlinks and reparse points are not permitted ({})",
                cur.display()
            )));
        }
        let is_last = idx + 1 == segments.len();
        if is_last && !expect_dir {
            if !meta.is_file() {
                return Err(ConfineErr::Invalid(format!(
                    "{label}: {} is not a regular file",
                    cur.display()
                )));
            }
        } else if !meta.is_dir() {
            return Err(ConfineErr::Invalid(format!(
                "{label}: {} is not a directory",
                cur.display()
            )));
        }
    }
    Ok(cur)
}

/// Validates a relative bundle file path (`rel`), walks every segment from `root` verifying no
/// symlink or Windows NTFS reparse point exists along the path, and confirms the target is a
/// regular file inside `root`.
pub fn check_confined_regular_file(root: &Path, rel: &str, label: &str) -> Result<PathBuf, String> {
    check_confined_entry(root, rel, label, false).map_err(ConfineErr::into_string)
}

type ConfinedEntryList = (Vec<(String, PathBuf)>, Vec<(String, String)>);

/// Lists sorted regular non-symlink entries in `dir` matching `predicate`, plus any matching
/// filenames rejected because they are symlinks or Windows NTFS reparse points.
fn list_confined_entries(
    dir: &Path,
    predicate: impl Fn(&str) -> bool,
) -> ConfinedEntryList {
    let mut regular = Vec::new();
    let mut refused = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !predicate(name) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_reparse_or_symlink(&meta) {
                refused.push((
                    name.to_owned(),
                    format!("{}: symlinks and reparse points are not permitted", path.display()),
                ));
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            regular.push((name.to_owned(), path));
        }
    }
    regular.sort_by(|a, b| a.0.cmp(&b.0));
    refused.sort_by(|a, b| a.0.cmp(&b.0));
    (regular, refused)
}

/// Discovers `base.spak` followed by lexicographically sorted `patch_*.spak` regular non-link
/// files inside `dir`. Returns an empty list if `base.spak` is not present.
pub fn discover_pack_paths(dir: &Path) -> Vec<PathBuf> {
    let base = dir.join("base.spak");
    let Ok(base_meta) = std::fs::symlink_metadata(&base) else {
        return Vec::new();
    };
    if is_reparse_or_symlink(&base_meta) || !base_meta.is_file() {
        return Vec::new();
    }
    let mut out = vec![base];
    let (patches, _) = list_confined_entries(dir, |name| {
        name.starts_with("patch_") && name.ends_with(".spak")
    });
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
/// Maximum number of `.spak` archives declared in `release.json`.
const MAX_RELEASE_PACKS: usize = 64;

/// One `(relative_pack_file, optional_sha256_hex)` seal entry declared in `release.json`.
pub type ReleaseSeal = (String, Option<String>);

fn read_confined_text_if_present(
    dir: &Path,
    filename: &str,
    max_bytes: u64,
    label: &str,
) -> Result<Option<String>, String> {
    let path = dir.join(filename);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot stat {}: {e}", path.display())),
    };
    if is_reparse_or_symlink(&meta) {
        return Err(format!("{}: symlinks and reparse points are not permitted", path.display()));
    }
    if !meta.is_file() || meta.len() > max_bytes {
        return Err(format!("{} is not a valid {label} file", path.display()));
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn read_release_json_root(dir: &Path) -> Result<Option<(PathBuf, Json)>, String> {
    let Some(text) = read_confined_text_if_present(
        dir,
        "release.json",
        MAX_RELEASE_JSON_BYTES,
        "release manifest",
    )? else {
        return Ok(None);
    };
    let path = dir.join("release.json");
    let root = Json::parse(&text).map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    if root.get("format").and_then(Json::as_str) != Some("specula.release.v1") {
        return Err(format!("{}: unsupported release manifest format", path.display()));
    }
    Ok(Some((path, root)))
}

/// Reads expected `(pack_file, sha256)` seal entries from `dir/release.json` when present.
///
/// - Returns `Ok(None)` if no `release.json` sits in `dir`.
/// - Returns `Ok(Some(seals))` when `release.json` is present and valid (the caller must mount
///   **only** the declared packs so unlisted `patch_*.spak` files cannot bypass seal checks).
/// - Returns `Err` if `release.json` is a symlink/reparse point, malformed, or declares invalid
///   pack paths (failing closed instead of silently skipping seal verification).
pub fn read_release_seals(dir: &Path) -> Result<Option<Vec<ReleaseSeal>>, String> {
    let Some((path, root)) = read_release_json_root(dir)? else {
        return Ok(None);
    };
    let mut seals = Vec::new();
    if let Some(arr) = root.get("packs") {
        let items = arr
            .as_array()
            .ok_or_else(|| format!("{}: \"packs\" must be an array", path.display()))?;
        if items.len() > MAX_RELEASE_PACKS {
            return Err(format!(
                "{}: too many packs ({}, max {MAX_RELEASE_PACKS})",
                path.display(),
                items.len()
            ));
        }
        for (idx, item) in items.iter().enumerate() {
            let file = item
                .get("file")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{}: packs[{idx}] missing string \"file\"", path.display()))?;
            let _ = check_confined_regular_file(dir, file, &format!("release.packs[{idx}]"))?;
            let sha256 = match item.get("sha256") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_str()
                        .ok_or_else(|| {
                            format!("{}: packs[{idx}].sha256 must be a string or null", path.display())
                        })?
                        .to_owned(),
                ),
            };
            seals.push((file.replace('\\', "/"), sha256));
        }
    }
    Ok(Some(seals))
}

fn parse_release_mods_field(path: &Path, root: &Json) -> Result<ModPolicy, String> {
    let Some(mods_val) = root.get("mods") else {
        return Ok(ModPolicy::default());
    };
    if matches!(mods_val, Json::Null) {
        return Ok(ModPolicy::default());
    }
    ModPolicy::from_json(mods_val)
        .map_err(|e| format!("{}: invalid \"mods\" policy: {e}", path.display()))
}

/// Reads the opt-in `"mods"` [`ModPolicy`] from `dir/release.json` when present.
///
/// - Returns `Ok(ModPolicy::default())` (`enabled: false`) when no `release.json` exists or when
///   `"mods"` is absent / `null`.
/// - Fails closed (`Err`) if `release.json` is a symlink/reparse point, malformed JSON, has an
///   unsupported format, or declares an invalid `"mods"` policy.
pub fn read_release_mods_policy(dir: &Path) -> Result<ModPolicy, String> {
    let Some((path, root)) = read_release_json_root(dir)? else {
        return Ok(ModPolicy::default());
    };
    parse_release_mods_field(&path, &root)
}

/// Reads the opt-in `"mods"` [`ModPolicy`] for a project or exported release directory.
///
/// Checks `dir/release.json` first; only when `release.json` is genuinely absent (`NotFound`)
/// falls back to `dir/game.json` (`GameFile::mods`). Returns `Ok(ModPolicy::default())` only
/// when both files are genuinely absent, failing closed on any symlink, reparse point,
/// directory, IO error, size limit, or parse error.
pub fn read_project_mods_policy(dir: &Path) -> Result<ModPolicy, String> {
    if let Some((path, root)) = read_release_json_root(dir)? {
        return parse_release_mods_field(&path, &root);
    }
    let game_path = match check_confined_entry(dir, specula_ludus::game::FILE, "game.json", false) {
        Ok(p) => p,
        Err(ConfineErr::NotFound(_)) => return Ok(ModPolicy::default()),
        Err(ConfineErr::Invalid(msg)) => return Err(msg),
    };
    let text = crate::safe_path::read_bounded(&game_path, specula_ludus::game::MAX_BYTES, "game.json")
        .map_err(|e| e.message)?;
    let game = specula_ludus::GameFile::parse(&text)
        .map_err(|e| format!("{}: {e}", game_path.display()))?;
    Ok(ModPolicy {
        enabled: game.mods.enabled,
        allow_code_mods: game.mods.allow_code_mods,
        allow_native_code_mods: game.mods.allow_native_code_mods,
        mod_api_version: game.mods.mod_api_version,
    })
}

/// Active validated mod mounted onto a [`PackStack`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedMod {
    pub manifest: ModManifest,
    /// Filename inside `mods/` (e.g. `"frost_pack.spak"`).
    pub file: String,
    pub path: PathBuf,
    pub asset_count: usize,
}

/// Quarantined / excluded mod recorded without mounting it onto the live [`PackStack`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuarantinedMod {
    /// Declared mod id when parsed, or the `.spak` filename when the archive/manifest was invalid.
    pub id: String,
    pub file: String,
    pub code: &'static str,
    pub message: String,
}

impl QuarantinedMod {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("id", Json::from(self.id.as_str())),
            ("file", Json::from(self.file.as_str())),
            ("code", Json::from(self.code)),
            ("message", Json::from(self.message.as_str())),
        ])
    }
}

/// Verified code-mod payload ready to be instantiated inside [`specula_logic::sandbox::WasmSandboxHost`]
/// or [`specula_logic::sandbox::OsProcessSandboxHost`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeModEntry {
    pub id: String,
    pub kind: ModKind,
    pub file: String,
    pub entry_path: String,
    /// Raw code payload bytes (empty when collected via [`mount_opt_in_mods_metadata`]).
    pub bytes: Vec<u8>,
    /// Verified uncompressed byte length of the code entry (always populated even in metadata mode).
    pub bytes_len: usize,
    pub crc32: u32,
    pub sha256: Option<String>,
}

/// Already-opened, validated mod archive ready to be pushed onto a [`PackStack`] without
/// re-opening the `.spak` file from disk.
pub struct PreparedMod {
    pub mounted: MountedMod,
    pub reader: PackReader,
}

/// Complete deterministic report from [`mount_opt_in_mods`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MountedModsReport {
    pub policy: ModPolicy,
    pub safe_mode: bool,
    pub active: Vec<MountedMod>,
    pub quarantined: Vec<QuarantinedMod>,
    pub conflicts: Vec<ModConflict>,
    pub code_mods: Vec<CodeModEntry>,
}

impl MountedModsReport {
    pub fn empty(policy: ModPolicy, safe_mode: bool) -> MountedModsReport {
        MountedModsReport {
            policy,
            safe_mode,
            active: Vec::new(),
            quarantined: Vec::new(),
            conflicts: Vec::new(),
            code_mods: Vec::new(),
        }
    }
}

/// Maximum uncompressed size of a single JSON asset validated inside an untrusted mod pack (4 MiB).
const MAX_MOD_JSON_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum cumulative uncompressed bytes validated across all JSON assets in one mod pack (64 MiB).
const MAX_MOD_VALIDATED_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum uncompressed size accepted for a `.wasm` code-mod entry (16 MiB, matching `specula-wasm`).
pub const MAX_WASM_MOD_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum uncompressed size accepted for an opt-in native code-mod entry (64 MiB).
pub const MAX_NATIVE_MOD_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum cumulative uncompressed bytes inflated across all code mods in one session (128 MiB).
pub const MAX_TOTAL_CODE_MOD_BYTES: u64 = 128 * 1024 * 1024;

/// Returns the per-entry uncompressed byte cap for a code mod of `kind`.
pub fn max_code_mod_entry_bytes(kind: ModKind) -> u64 {
    match kind {
        ModKind::Wasm => MAX_WASM_MOD_BYTES,
        ModKind::Native => MAX_NATIVE_MOD_BYTES,
        ModKind::Data => 0,
    }
}

/// Validates data assets inside an already-opened mod [`PackReader`] against `manifest`.
///
/// Checks:
/// - Rejects any `Put` or `Tombstone` targeting reserved engine/release files (`game.json`,
///   `release.json`, `licenses.json`, `mods.json`, with or without an `assets/` prefix,
///   case-insensitively), as well as non-canonical `MOD.JSON` or tombstones on `mod.json`;
/// - Enforces per-entry (`4 MiB`) and cumulative (`64 MiB`) uncompressed byte caps before
///   inflating or parsing JSON assets;
/// - Every `Put` `.json` asset (case-insensitive, outside `mod.json` and `manifest.entry`) decodes
///   as valid UTF-8 and parses as valid [`Json`];
/// - `assets/story/*.json` (or `story/*.json`, case-insensitive) passes [`specula_fabula::Story::parse`];
/// - `assets/reputation.json` (or `reputation.json`, case-insensitive) passes [`specula_fabula::Reputation::parse`];
/// - `assets/rpg.json` (or `rpg.json`, case-insensitive) passes [`specula_fabula::Rpg::parse`].
pub fn validate_mod_reader(reader: &PackReader, manifest: &ModManifest) -> Result<(), String> {
    let mut validated_bytes: u64 = 0;
    for entry in reader.entries() {
        let lower = entry.path.to_ascii_lowercase();
        let lower_norm = lower.strip_prefix("assets/").unwrap_or(&lower);
        if matches!(
            lower_norm,
            "game.json" | "release.json" | "licenses.json" | "mods.json"
        ) {
            return Err(format!(
                "{}: mods may not override or tombstone reserved engine file",
                entry.path
            ));
        }
        if lower == specula_pack::MOD_MANIFEST_PATH
            && (entry.path != specula_pack::MOD_MANIFEST_PATH
                || entry.op != specula_pack::EntryOp::Put)
        {
            return Err(format!(
                "{}: non-canonical or tombstoned mod manifest entry is not permitted",
                entry.path
            ));
        }
        if entry.op != specula_pack::EntryOp::Put {
            continue;
        }
        if entry.path == specula_pack::MOD_MANIFEST_PATH {
            continue;
        }
        if manifest.entry.as_deref() == Some(entry.path.as_str()) {
            continue;
        }
        if !lower_norm.ends_with(".json") {
            continue;
        }
        if entry.raw_len > MAX_MOD_JSON_ENTRY_BYTES {
            return Err(format!(
                "{}: JSON entry is {} bytes; maximum allowed in a mod is {} bytes",
                entry.path, entry.raw_len, MAX_MOD_JSON_ENTRY_BYTES
            ));
        }
        validated_bytes = validated_bytes
            .checked_add(entry.raw_len)
            .ok_or_else(|| format!("{}: cumulative validated mod JSON size overflow", entry.path))?;
        if validated_bytes > MAX_MOD_VALIDATED_BYTES {
            return Err(format!(
                "{}: cumulative validated mod JSON size exceeds {} bytes",
                entry.path, MAX_MOD_VALIDATED_BYTES
            ));
        }
        let text = reader
            .read_text(&entry.path)
            .map_err(|e| format!("{}: {e}", entry.path))?;
        Json::parse(&text).map_err(|e| format!("{}: invalid JSON: {e}", entry.path))?;

        if lower_norm.starts_with("story/") {
            if let Err(problems) = specula_fabula::Story::parse(&entry.path, &text) {
                let first = problems
                    .first()
                    .map(|p| format!("{}: {}", p.code, p.message))
                    .unwrap_or_else(|| "invalid story file".to_owned());
                return Err(format!("{}: {first}", entry.path));
            }
        } else if lower_norm == "reputation.json" {
            if let Err(problems) = specula_fabula::Reputation::parse(&entry.path, &text) {
                let first = problems
                    .first()
                    .map(|p| format!("{}: {}", p.code, p.message))
                    .unwrap_or_else(|| "invalid reputation file".to_owned());
                return Err(format!("{}: {first}", entry.path));
            }
        } else if lower_norm == "rpg.json" {
            if let Err(problems) = specula_fabula::Rpg::parse(&entry.path, &text) {
                let first = problems
                    .first()
                    .map(|p| format!("{}: {}", p.code, p.message))
                    .unwrap_or_else(|| "invalid RPG file".to_owned());
                return Err(format!("{}: {first}", entry.path));
            }
        }
    }
    Ok(())
}

/// Discovers, resolves, and validates opt-in `.spak` mods from `dir/mods/`, returning the
/// deterministic [`MountedModsReport`] alongside already-opened, validated [`PreparedMod`] readers
/// in topological mount order so callers (such as `specula-player`) can activate code mods first
/// and push surviving readers directly onto their live [`PackStack`] without re-opening from disk.
pub fn prepare_opt_in_mods(
    dir: &Path,
    policy: &ModPolicy,
    no_mods: bool,
) -> Result<(MountedModsReport, Vec<PreparedMod>), String> {
    prepare_opt_in_mods_inner(dir, policy, no_mods, true)
}

/// Discovers, resolves, validates, quarantines, and mounts opt-in `.spak` mods from `dir/mods/`
/// onto `stack`.
///
/// - When `no_mods || !policy.enabled`, mounts ZERO mods and returns an empty report without
///   touching `dir/mods/`.
/// - Invalid packs, policy-disallowed code mods, dependency/conflict rejections, oversized code
///   entries, and mods whose data assets fail validation are recorded in
///   [`MountedModsReport::quarantined`] and never mounted, leaving the base game and healthy mods
///   intact.
pub fn mount_opt_in_mods(
    stack: &mut PackStack,
    dir: &Path,
    policy: &ModPolicy,
    no_mods: bool,
) -> Result<MountedModsReport, String> {
    let (mut report, prepared) = prepare_opt_in_mods_inner(dir, policy, no_mods, true)?;
    for item in prepared {
        stack.push(PackOrigin::Mod(item.mounted.manifest.id.clone()), item.reader);
    }
    report.conflicts = stack.mod_conflicts();
    Ok(report)
}

/// Same as [`mount_opt_in_mods`], but drops raw code-mod byte buffers immediately after size
/// checks and hashing (preserving [`CodeModEntry::bytes_len`], `crc32`, and `sha256`) so read-only
/// diagnostics (`specula mod list`) never retain large code payloads in memory.
pub fn mount_opt_in_mods_metadata(
    stack: &mut PackStack,
    dir: &Path,
    policy: &ModPolicy,
    no_mods: bool,
) -> Result<MountedModsReport, String> {
    let (mut report, prepared) = prepare_opt_in_mods_inner(dir, policy, no_mods, false)?;
    for item in prepared {
        stack.push(PackOrigin::Mod(item.mounted.manifest.id.clone()), item.reader);
    }
    report.conflicts = stack.mod_conflicts();
    Ok(report)
}

fn prepare_opt_in_mods_inner(
    dir: &Path,
    policy: &ModPolicy,
    no_mods: bool,
    retain_code_bytes: bool,
) -> Result<(MountedModsReport, Vec<PreparedMod>), String> {
    let mut report = MountedModsReport::empty(*policy, no_mods);
    let mut prepared = Vec::new();
    if no_mods || !policy.enabled {
        return Ok((report, prepared));
    }

    let mods_dir = match check_confined_entry(dir, "mods", "mods", true) {
        Ok(p) => p,
        Err(ConfineErr::NotFound(_)) => return Ok((report, prepared)),
        Err(ConfineErr::Invalid(msg)) => return Err(msg),
    };

    let order_cfg = match read_confined_text_if_present(
        &mods_dir,
        specula_pack::MOD_ORDER_PATH,
        specula_pack::MAX_MOD_MANIFEST_BYTES as u64,
        "mods.json",
    )? {
        Some(text) => Some(
            ModOrderConfig::parse(&text)
                .map_err(|e| format!("{}: {e}", mods_dir.join(specula_pack::MOD_ORDER_PATH).display()))?,
        ),
        None => None,
    };

    let (spak_files, refused_links) = list_confined_entries(&mods_dir, |name| name.ends_with(".spak"));
    for (file, reason) in refused_links {
        report.quarantined.push(QuarantinedMod {
            id: file.clone(),
            file,
            code: "symlink_refused",
            message: reason,
        });
    }

    struct DiscoveredMod {
        file: String,
        path: PathBuf,
        reader: PackReader,
    }

    let mut manifests = Vec::new();
    let mut by_id: BTreeMap<String, Vec<DiscoveredMod>> = BTreeMap::new();
    for (file, spak_path) in spak_files {
        // Open each confined regular .spak archive ONCE and inspect the opened reader directly
        // to avoid double-open TOCTOU between manifest inspection and asset/code loading.
        let reader = match PackReader::open(&spak_path) {
            Ok(r) => r,
            Err(e) => {
                report.quarantined.push(QuarantinedMod {
                    id: file.clone(),
                    file,
                    code: "invalid_pack",
                    message: e.to_string(),
                });
                continue;
            }
        };
        let manifest = match specula_pack::inspect_mod_reader(&reader) {
            Ok(m) => m,
            Err(e) => {
                report.quarantined.push(QuarantinedMod {
                    id: file.clone(),
                    file,
                    code: "invalid_pack",
                    message: e.to_string(),
                });
                continue;
            }
        };
        by_id.entry(manifest.id.clone()).or_default().push(DiscoveredMod {
            file,
            path: spak_path,
            reader,
        });
        manifests.push(manifest);
    }

    let plan = specula_pack::resolve_load_order(&manifests, order_cfg.as_ref(), policy);
    for rej in plan.rejected {
        let file = by_id
            .get(&rej.id)
            .and_then(|v| v.first())
            .map(|d| d.file.clone())
            .unwrap_or_default();
        report.quarantined.push(QuarantinedMod {
            id: rej.id,
            file,
            code: rej.code,
            message: rej.message,
        });
    }

    let mut quarantined_ids: BTreeSet<String> = BTreeSet::new();
    let mut total_code_mod_bytes: u64 = 0;
    for manifest in plan.active {
        let Some(mut entries) = by_id.remove(&manifest.id) else {
            continue;
        };
        let Some(discovered) = entries.pop() else {
            continue;
        };
        if let Some(dep) = manifest.depends.iter().find(|d| quarantined_ids.contains(d.as_str())) {
            quarantined_ids.insert(manifest.id.clone());
            report.quarantined.push(QuarantinedMod {
                id: manifest.id,
                file: discovered.file,
                code: specula_pack::REJ_MISSING_DEPENDENCY,
                message: format!("dependency {dep:?} was quarantined during validation"),
            });
            continue;
        }
        if let Err(reason) = validate_mod_reader(&discovered.reader, &manifest) {
            quarantined_ids.insert(manifest.id.clone());
            report.quarantined.push(QuarantinedMod {
                id: manifest.id,
                file: discovered.file,
                code: "asset_validation_failed",
                message: reason,
            });
            continue;
        }

        let code_entry = if manifest.kind != ModKind::Data {
            if !policy.permits(manifest.kind) {
                quarantined_ids.insert(manifest.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: manifest.id,
                    file: discovered.file,
                    code: specula_pack::REJ_CODE_MODS_DISABLED,
                    message: format!("policy does not permit {:?} code mod", manifest.kind),
                });
                continue;
            }
            let Some(entry_path) = manifest.entry.clone() else {
                quarantined_ids.insert(manifest.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: manifest.id,
                    file: discovered.file,
                    code: specula_pack::REJ_INVALID_MANIFEST,
                    message: "code mod is missing its entry path".to_owned(),
                });
                continue;
            };
            let Some(toc_entry) = discovered
                .reader
                .entries()
                .iter()
                .find(|e| e.path == entry_path && e.op == specula_pack::EntryOp::Put)
            else {
                quarantined_ids.insert(manifest.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: manifest.id,
                    file: discovered.file,
                    code: "read_failed",
                    message: format!("code entry {entry_path:?} missing from archive"),
                });
                continue;
            };
            let per_mod_cap = max_code_mod_entry_bytes(manifest.kind);
            if toc_entry.raw_len > per_mod_cap {
                quarantined_ids.insert(manifest.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: manifest.id,
                    file: discovered.file,
                    code: "code_entry_too_large",
                    message: format!(
                        "code entry {entry_path:?} is {} bytes; maximum allowed for {} mod is {} bytes",
                        toc_entry.raw_len,
                        manifest.kind.as_str(),
                        per_mod_cap
                    ),
                });
                continue;
            }
            let next_total = match total_code_mod_bytes.checked_add(toc_entry.raw_len) {
                Some(n) if n <= MAX_TOTAL_CODE_MOD_BYTES => n,
                _ => {
                    quarantined_ids.insert(manifest.id.clone());
                    report.quarantined.push(QuarantinedMod {
                        id: manifest.id,
                        file: discovered.file,
                        code: "code_budget_exceeded",
                        message: format!(
                            "code entry {entry_path:?} ({} bytes) exceeds cumulative code-mod cap of {} bytes",
                            toc_entry.raw_len, MAX_TOTAL_CODE_MOD_BYTES
                        ),
                    });
                    continue;
                }
            };
            total_code_mod_bytes = next_total;

            let bytes = match discovered.reader.read_bytes(&entry_path) {
                Ok(b) => b,
                Err(e) => {
                    quarantined_ids.insert(manifest.id.clone());
                    report.quarantined.push(QuarantinedMod {
                        id: manifest.id,
                        file: discovered.file,
                        code: "read_failed",
                        message: format!("cannot read code entry {entry_path:?}: {e}"),
                    });
                    continue;
                }
            };
            let bytes_len = bytes.len();
            let crc32 = specula_core::checksum::crc32(&bytes);
            let sha256 = match specula_sys::digest::sha256(&bytes) {
                Ok(raw) => {
                    let hex = specula_sys::digest::hex(&raw);
                    if let Some(want) = &manifest.sha256 {
                        if !hex.eq_ignore_ascii_case(want) {
                            quarantined_ids.insert(manifest.id.clone());
                            report.quarantined.push(QuarantinedMod {
                                id: manifest.id,
                                file: discovered.file,
                                code: "tampered",
                                message: format!(
                                    "code entry {entry_path:?} SHA-256 mismatch: expected {want}, got {hex}"
                                ),
                            });
                            continue;
                        }
                    }
                    Some(hex)
                }
                Err(e) if e.code == "unsupported" => {
                    if manifest.sha256.is_some() {
                        quarantined_ids.insert(manifest.id.clone());
                        report.quarantined.push(QuarantinedMod {
                            id: manifest.id,
                            file: discovered.file,
                            code: "hash_unavailable",
                            message: format!(
                                "cannot verify declared SHA-256 for code entry {entry_path:?}: {}",
                                e.message
                            ),
                        });
                        continue;
                    }
                    None
                }
                Err(e) => {
                    quarantined_ids.insert(manifest.id.clone());
                    report.quarantined.push(QuarantinedMod {
                        id: manifest.id,
                        file: discovered.file,
                        code: "hash_failed",
                        message: format!("cannot hash code entry {entry_path:?}: {}", e.message),
                    });
                    continue;
                }
            };
            Some(CodeModEntry {
                id: manifest.id.clone(),
                kind: manifest.kind,
                file: discovered.file.clone(),
                entry_path,
                bytes: if retain_code_bytes { bytes } else { Vec::new() },
                bytes_len,
                crc32,
                sha256,
            })
        } else {
            None
        };

        let asset_count = discovered.reader.entries().len();
        let mounted = MountedMod {
            manifest,
            file: discovered.file,
            path: discovered.path,
            asset_count,
        };
        report.active.push(mounted.clone());
        prepared.push(PreparedMod {
            mounted,
            reader: discovered.reader,
        });
        if let Some(ce) = code_entry {
            report.code_mods.push(ce);
        }
    }

    report.quarantined.sort_by(|a, b| {
        a.id.cmp(&b.id)
            .then_with(|| a.code.cmp(b.code))
            .then_with(|| a.file.cmp(&b.file))
    });
    Ok((report, prepared))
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

fn check_verified_open(
    path: &Path,
    res: Result<(SealStatus, Option<PackReader>), specula_pack::PackError>,
) -> Result<(String, PackReader), String> {
    match res {
        Ok((SealStatus::Verified(seal), Some(reader))) => Ok((seal.sha256_hex, reader)),
        Ok((SealStatus::Verified(_), None)) => Err(format!("verified pack {} could not be opened", path.display())),
        Ok((SealStatus::UnsupportedPlatform, _)) => Err(format!(
            "cannot verify required pack seal for {}: OS SHA-256 verification is unsupported on this platform",
            path.display()
        )),
        Ok((SealStatus::Mismatch { expected, actual }, _)) => {
            Err(format!("pack seal mismatch for {}: expected {expected}, got {actual}", path.display()))
        }
        Err(e) => Err(format!("failed to verify pack seal for {}: {e}", path.display())),
    }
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
        if let (Some(root), Some(rel)) = (base_dir, rel_key.as_deref()) {
            let _ = check_confined_regular_file(root, rel, "pack")?;
        } else if let Ok(meta) = std::fs::symlink_metadata(path) {
            if is_reparse_or_symlink(&meta) {
                return Err(format!("pack {}: symlinks and reparse points are not permitted", path.display()));
            }
        }
        let name_key = path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        let lookup_key = rel_key.as_deref().or(name_key.as_deref());
        let expected = expected_seals.iter().find(|(k, _)| {
            let kn = k.replace('\\', "/");
            rel_key.as_deref() == Some(kn.as_str()) || (base_dir.is_none() && name_key.as_deref() == Some(kn.as_str()))
        });
        let reader = if let Some((_, Some(expected_sha))) = expected {
            let (sha, reader) = check_verified_open(path, specula_pack::verify_and_open(path, expected_sha))?;
            if let Some(k) = lookup_key {
                digests.insert(k.to_owned(), sha);
            }
            reader
        } else {
            PackReader::open(path).map_err(|e| format!("cannot open pack {}: {e}", path.display()))?
        };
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

// Choose the layer before reading: a failed read of a winning mod must not
// silently return an older asset through the other root.
fn resolve_asset(source: &dyn AssetSource, rel: &str) -> Option<String> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    match norm.strip_prefix("assets/") {
        Some(stripped) => source.resolve_alias(norm, stripped).map(str::to_owned),
        None => source.resolve_alias(norm, &format!("assets/{norm}")).map(str::to_owned),
    }
}

/// Reads a UTF-8 asset from an assets-rooted or project-rooted layer.
pub fn read_text_compat(source: &dyn AssetSource, rel: &str) -> Option<String> {
    source.read_text(&resolve_asset(source, rel)?).ok()
}

/// Reads raw bytes of an asset from `source`, trying both `rel` and `assets/<rel>`.
pub fn read_bytes_compat(source: &dyn AssetSource, rel: &str) -> Option<Vec<u8>> {
    source.read_bytes(&resolve_asset(source, rel)?).ok()
}

/// Checks whether an asset exists in `source`, trying both `rel` and `assets/<rel>`.
pub fn exists_compat(source: &dyn AssetSource, rel: &str) -> bool {
    resolve_asset(source, rel).is_some()
}

/// Lists all visible entries under a directory prefix (`"ui/"`, `"strings/"`, `"recipes/"`, ...),
/// checking both `<prefix>` and `assets/<prefix>` and returning paths relative to the assets root.
pub fn list_dir_compat(source: &dyn AssetSource, prefix: &str) -> Vec<String> {
    let norm = normalize_asset_rel(prefix);
    let mut out = Vec::new();
    for root in [&norm, &format!("assets/{norm}")] {
        if let Ok(list) = source.list_prefix(root) {
            for p in list {
                out.push(normalize_asset_rel(&p));
            }
        }
    }
    out.sort();
    out.dedup();
    out.retain(|rel| exists_compat(source, rel));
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
        if kind.is_binary() || files.contains_key(&format!("assets/{rel}")) {
            continue;
        }
        if let Some(text) = read_text_compat(source, rel) {
            files.insert(
                format!("assets/{rel}"),
                crate::project::ProjectFile::new(kind, Arc::from(text), 1, Arc::clone(&by)),
            );
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_pack::PackBuilder;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("sp_mods_{tag}_{}_{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("mkdir temp");
            TempDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_spak(path: &Path, entries: &[(&str, &[u8])]) {
        let mut pb = PackBuilder::new();
        for (rel, bytes) in entries {
            pb.add_bytes(*rel, bytes.to_vec()).expect("add entry");
        }
        pb.write_file(path).expect("write spak");
    }

    fn base_stack(dir: &Path) -> PackStack {
        let base = dir.join("base.spak");
        write_spak(
            &base,
            &[
                ("assets/strings/en.json", br#"{"title":"Base Game"}"#),
                ("assets/recipes/hero.json", br#"{"name":"base_hero"}"#),
            ],
        );
        open_pack_stack(&[base]).expect("open base stack")
    }

    fn mod_manifest(id: &str, kind: &str, entry: Option<&str>) -> String {
        let entry_line = entry
            .map(|e| format!(",\n  \"entry\": \"{e}\""))
            .unwrap_or_default();
        format!(
            r#"{{
  "format": "specula.mod.v1",
  "id": "{id}",
  "name": "Mod {id}",
  "version": "1.0.0",
  "mod_api_version": 1,
  "kind": "{kind}"{entry_line}
}}"#
        )
    }

    #[test]
    fn mixed_pack_roots_respect_mount_order_for_reads_lists_and_deletions() {
        let tmp = TempDir::new("mixed-roots");
        let base = tmp.path().join("base.spak");
        let overlay = tmp.path().join("overlay.spak");
        let deleted = tmp.path().join("deleted.spak");
        let rel = "strings/en.json";
        let prefixed = "assets/strings/en.json";
        write_spak(&base, &[(rel, b"base")]);
        write_spak(&overlay, &[(prefixed, b"translated")]);
        let mut stack = open_pack_stack(std::slice::from_ref(&base)).unwrap();
        stack.push(PackOrigin::Mod("z".into()), PackReader::open(&overlay).unwrap());
        for path in [prefixed, rel] {
            assert_eq!(read_text_compat(&stack, path).as_deref(), Some("translated"));
            assert_eq!(read_bytes_compat(&stack, path).unwrap(), b"translated");
        }
        assert_eq!(list_dir_compat(&stack, "strings/"), [rel]);
        assert_eq!(list_dir_compat(&stack, "assets/strings/"), [rel]);
        stack.push(PackOrigin::Mod("a".into()), PackReader::open(&base).unwrap());
        assert_eq!(read_text_compat(&stack, prefixed).as_deref(), Some("base"));
        let mut patch = PackBuilder::new();
        patch.add_tombstone(prefixed).unwrap();
        patch.write_file(&deleted).unwrap();
        stack.push(PackOrigin::Mod("delete".into()), PackReader::open(&deleted).unwrap());
        assert!(!exists_compat(&stack, rel));
        assert!(list_dir_compat(&stack, "strings/").is_empty());
        assert!(read_text_compat(&stack, prefixed).is_none());
        assert!(read_bytes_compat(&stack, rel).is_none());
        assert!(stack.exists(rel), "raw VFS lookups remain exact");
    }

    #[test]
    fn read_release_mods_policy_defaults_disabled_and_fails_closed() {
        let tmp = TempDir::new("policy");
        // Missing release.json -> disabled default.
        assert_eq!(
            read_release_mods_policy(tmp.path()).expect("absent release.json"),
            ModPolicy::default()
        );

        // release.json without "mods" -> disabled default.
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","packs":[]}"#,
        )
        .unwrap();
        assert_eq!(
            read_release_mods_policy(tmp.path()).expect("no mods key"),
            ModPolicy::default()
        );

        // Valid opt-in policy.
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","mods":{"enabled":true,"allow_code_mods":true,"allow_native_code_mods":false,"mod_api_version":1}}"#,
        )
        .unwrap();
        let p = read_release_mods_policy(tmp.path()).expect("valid policy");
        assert!(p.enabled && p.allow_code_mods && !p.allow_native_code_mods);

        // Invalid cross-field combinations fail closed.
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","mods":{"enabled":true,"allow_code_mods":false,"allow_native_code_mods":true}}"#,
        )
        .unwrap();
        assert!(read_release_mods_policy(tmp.path()).is_err());

        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","mods":{"enabled":false,"allow_code_mods":true,"allow_native_code_mods":false}}"#,
        )
        .unwrap();
        assert!(read_release_mods_policy(tmp.path()).is_err());

        // Malformed JSON fails closed.
        std::fs::write(tmp.path().join("release.json"), "{broken").unwrap();
        assert!(read_release_mods_policy(tmp.path()).is_err());
    }

    #[test]
    fn sealed_disabled_policy_and_no_mods_safe_mode_ignore_mods_folder() {
        let tmp = TempDir::new("disabled");
        let mods_dir = tmp.path().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let m = mod_manifest("alpha", "data", None);
        write_spak(
            &mods_dir.join("alpha.spak"),
            &[
                ("mod.json", m.as_bytes()),
                ("assets/strings/en.json", br#"{"title":"Modded"}"#),
            ],
        );

        // Policy enabled: false -> 0 mods mounted, base asset untouched.
        let mut stack = base_stack(tmp.path());
        let report = mount_opt_in_mods(&mut stack, tmp.path(), &ModPolicy::default(), false)
            .expect("disabled policy");
        assert!(report.active.is_empty());
        assert!(report.quarantined.is_empty());
        assert_eq!(
            stack.read_text("assets/strings/en.json").unwrap(),
            r#"{"title":"Base Game"}"#
        );

        // Policy enabled: true, but --no-mods safe mode -> 0 mods mounted.
        let enabled = ModPolicy {
            enabled: true,
            ..ModPolicy::default()
        };
        let mut stack2 = base_stack(tmp.path());
        let report2 = mount_opt_in_mods(&mut stack2, tmp.path(), &enabled, true).expect("safe mode");
        assert!(report2.safe_mode);
        assert!(report2.active.is_empty());
        assert_eq!(
            stack2.read_text("assets/strings/en.json").unwrap(),
            r#"{"title":"Base Game"}"#
        );
    }

    #[test]
    fn opt_in_data_override_conflicts_and_invalid_asset_quarantine() {
        let tmp = TempDir::new("data_override");
        let mods_dir = tmp.path().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let m_a = mod_manifest("mod_a", "data", None);
        let m_b = mod_manifest("mod_b", "data", None);
        let m_bad_json = mod_manifest("mod_bad_json", "data", None);
        let m_bad_story = mod_manifest("mod_bad_story", "data", None);

        write_spak(
            &mods_dir.join("a.spak"),
            &[
                ("mod.json", m_a.as_bytes()),
                ("assets/strings/en.json", br#"{"title":"From A"}"#),
            ],
        );
        write_spak(
            &mods_dir.join("b.spak"),
            &[
                ("mod.json", m_b.as_bytes()),
                ("assets/strings/en.json", br#"{"title":"From B"}"#),
                ("assets/recipes/hero.json", br#"{"name":"mod_b_hero"}"#),
            ],
        );
        write_spak(
            &mods_dir.join("bad_json.spak"),
            &[
                ("mod.json", m_bad_json.as_bytes()),
                ("assets/lex/rules.json", b"NOT VALID JSON {{{"),
            ],
        );
        write_spak(
            &mods_dir.join("bad_story.spak"),
            &[
                ("mod.json", m_bad_story.as_bytes()),
                ("assets/story/broken.json", br#"{"format":"wrong"}"#),
            ],
        );

        let policy = ModPolicy {
            enabled: true,
            ..ModPolicy::default()
        };
        let mut stack = base_stack(tmp.path());
        let report = mount_opt_in_mods(&mut stack, tmp.path(), &policy, false).expect("mount mods");

        let active_ids: Vec<&str> = report.active.iter().map(|m| m.manifest.id.as_str()).collect();
        assert_eq!(active_ids, vec!["mod_a", "mod_b"]);

        let q_ids: Vec<(&str, &str)> = report
            .quarantined
            .iter()
            .map(|q| (q.id.as_str(), q.code))
            .collect();
        assert_eq!(
            q_ids,
            vec![
                ("mod_bad_json", "asset_validation_failed"),
                ("mod_bad_story", "asset_validation_failed"),
            ]
        );

        // mod_b mounted after mod_a wins assets/strings/en.json, and mod_conflicts records the overlap.
        assert_eq!(
            stack.read_text("assets/strings/en.json").unwrap(),
            r#"{"title":"From B"}"#
        );
        assert_eq!(
            stack.origin_of("assets/strings/en.json"),
            Some(PackOrigin::Mod("mod_b".to_owned()))
        );
        assert_eq!(report.conflicts.len(), 1);
        assert_eq!(report.conflicts[0].path, "assets/strings/en.json");
        assert_eq!(report.conflicts[0].mods, vec!["mod_a", "mod_b"]);
        assert!(!stack.exists("assets/lex/rules.json"));
        assert!(!stack.exists("assets/story/broken.json"));
    }

    #[test]
    fn code_mod_policy_permits_wasm_while_refusing_native_until_opted_in() {
        let tmp = TempDir::new("code_policy");
        let mods_dir = tmp.path().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let m_wasm = mod_manifest("wmod", "wasm", Some("code/mod.wasm"));
        let m_native = mod_manifest("nmod", "native", Some("code/mod.dll"));
        write_spak(
            &mods_dir.join("wmod.spak"),
            &[
                ("mod.json", m_wasm.as_bytes()),
                ("code/mod.wasm", b"\x00asm\x01\x00\x00\x00"),
            ],
        );
        write_spak(
            &mods_dir.join("nmod.spak"),
            &[
                ("mod.json", m_native.as_bytes()),
                ("code/mod.dll", b"MZ_fake_native"),
            ],
        );

        // allow_code_mods: true, allow_native_code_mods: false -> Wasm active, Native quarantined!
        let wasm_only = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let mut stack1 = base_stack(tmp.path());
        let rep1 = mount_opt_in_mods(&mut stack1, tmp.path(), &wasm_only, false).expect("wasm only");
        assert_eq!(rep1.code_mods.len(), 1);
        assert_eq!(rep1.code_mods[0].id, "wmod");
        assert_eq!(rep1.code_mods[0].kind, ModKind::Wasm);
        assert_eq!(rep1.quarantined.len(), 1);
        assert_eq!(rep1.quarantined[0].id, "nmod");
        assert_eq!(
            rep1.quarantined[0].code,
            specula_pack::REJ_NATIVE_CODE_MODS_DISABLED
        );

        // allow_code_mods: true, allow_native_code_mods: true -> both Wasm and Native collected!
        let allow_all = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: true,
            mod_api_version: 1,
        };
        let mut stack2 = base_stack(tmp.path());
        let rep2 = mount_opt_in_mods(&mut stack2, tmp.path(), &allow_all, false).expect("allow all");
        let code_ids: Vec<(&str, ModKind)> = rep2
            .code_mods
            .iter()
            .map(|c| (c.id.as_str(), c.kind))
            .collect();
        assert_eq!(
            code_ids,
            vec![("nmod", ModKind::Native), ("wmod", ModKind::Wasm)]
        );
        assert!(rep2.quarantined.is_empty());

        // Metadata mode preserves bytes_len/crc32 while dropping raw code-mod byte buffers.
        let mut stack3 = base_stack(tmp.path());
        let rep3 = mount_opt_in_mods_metadata(&mut stack3, tmp.path(), &allow_all, false)
            .expect("metadata mount");
        assert_eq!(rep3.code_mods.len(), 2);
        for ce in &rep3.code_mods {
            assert!(ce.bytes.is_empty(), "metadata mode must drop raw code bytes for {}", ce.id);
            assert!(ce.bytes_len > 0, "metadata mode must preserve bytes_len for {}", ce.id);
        }
    }

    #[test]
    fn read_project_mods_policy_falls_back_to_game_json_and_fails_closed_structurally() {
        let tmp = TempDir::new("proj_policy");

        // 1. Neither release.json nor game.json -> default disabled.
        assert_eq!(
            read_project_mods_policy(tmp.path()).expect("both absent"),
            ModPolicy::default()
        );

        // 2. game.json present (no release.json) -> honors game.json mods block.
        std::fs::write(
            tmp.path().join("game.json"),
            r#"{"format":"specula.game.v1","title":"Demo","mods":{"enabled":true,"allow_code_mods":true,"allow_native_code_mods":false,"mod_api_version":1}}"#,
        )
        .unwrap();
        let gp = read_project_mods_policy(tmp.path()).expect("game.json fallback");
        assert!(gp.enabled && gp.allow_code_mods && !gp.allow_native_code_mods);

        // 3. release.json present without "mods" overrides game.json (stays disabled!).
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","packs":[]}"#,
        )
        .unwrap();
        assert_eq!(
            read_project_mods_policy(tmp.path()).expect("release wins over game.json"),
            ModPolicy::default()
        );
        std::fs::remove_file(tmp.path().join("release.json")).unwrap();

        // 4. Malformed game.json fails closed.
        std::fs::write(tmp.path().join("game.json"), "{broken").unwrap();
        assert!(read_project_mods_policy(tmp.path()).is_err());

        // 5. game.json replaced by a directory -> fails closed structurally (not treated as NotFound).
        std::fs::remove_file(tmp.path().join("game.json")).unwrap();
        std::fs::create_dir(tmp.path().join("game.json")).unwrap();
        let err = read_project_mods_policy(tmp.path()).unwrap_err();
        assert!(
            err.contains("not a regular file"),
            "expected structural non-file error, got: {err}"
        );
    }

    #[test]
    fn validate_mod_reader_blocks_assets_aliases_case_variants_and_mod_manifest_tricks() {
        let m_data = ModManifest::parse(&mod_manifest("case_mod", "data", None)).unwrap();

        let bad_cases: &[(&str, &[u8])] = &[
            ("assets/game.json", br#"{"format":"specula.game.v1"}"#),
            ("ASSETS/RELEASE.JSON", br#"{"format":"specula.release.v1"}"#),
            ("assets/licenses.json", br#"{"format":"specula.licenses.v1"}"#),
            ("mods.json", br#"{"format":"specula.mods_order.v1"}"#),
            ("assets/MODS.JSON", br#"{"format":"specula.mods_order.v1"}"#),
            ("MOD.JSON", br#"{}"#),
            ("assets/broken.JSON", b"{{not json"),
            ("ASSETS/STORY/BAD.JSON", br#"{"format":"wrong"}"#),
            ("assets/REPUTATION.JSON", br#"{"format":"wrong"}"#),
            ("RPG.JSON", br#"{"format":"wrong"}"#),
        ];

        for &(path, payload) in bad_cases {
            let mut pb = PackBuilder::new();
            if !path.eq_ignore_ascii_case("mod.json") {
                pb.add_bytes("mod.json", m_data.to_json().to_string().into_bytes())
                    .unwrap();
            }
            pb.add_bytes(path, payload.to_vec()).unwrap();
            let reader = PackReader::from_bytes(pb.build_bytes().unwrap().0).unwrap();
            assert!(
                validate_mod_reader(&reader, &m_data).is_err(),
                "validate_mod_reader must reject {path}"
            );
        }

        // Tombstoning mod.json or assets/game.json must also be rejected.
        for tomb in ["mod.json", "assets/game.json", "assets/mods.json"] {
            let mut pb = PackBuilder::new_delta();
            if tomb != "mod.json" {
                pb.add_bytes("mod.json", m_data.to_json().to_string().into_bytes())
                    .unwrap();
            }
            pb.add_tombstone(tomb).unwrap();
            let reader = PackReader::from_bytes(pb.build_bytes().unwrap().0).unwrap();
            assert!(
                validate_mod_reader(&reader, &m_data).is_err(),
                "validate_mod_reader must reject tombstone on {tomb}"
            );
        }
    }

    #[test]
    fn oversized_wasm_code_mod_is_quarantined_before_inflating() {
        let tmp = TempDir::new("oversized_wasm");
        let mods_dir = tmp.path().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let m_big = mod_manifest("huge_wasm", "wasm", Some("code/huge.wasm"));
        let mut pb = PackBuilder::new();
        pb.add_bytes("mod.json", m_big.into_bytes()).unwrap();
        pb.add_bytes("code/huge.wasm", vec![0u8; (MAX_WASM_MOD_BYTES as usize) + 1])
            .unwrap();
        pb.write_file(&mods_dir.join("huge.spak")).unwrap();

        let policy = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let mut stack = base_stack(tmp.path());
        let report = mount_opt_in_mods(&mut stack, tmp.path(), &policy, false).expect("mount");
        assert!(report.active.is_empty());
        assert!(report.code_mods.is_empty());
        assert_eq!(report.quarantined.len(), 1);
        assert_eq!(report.quarantined[0].id, "huge_wasm");
        assert_eq!(report.quarantined[0].code, "code_entry_too_large");
    }

    #[test]
    fn verified_open_uses_single_read_and_fails_closed_on_unsupported_platform() {
        let tmp = TempDir::new("verify_open");
        let pack_path = tmp.path().join("base.spak");
        let mut pb = PackBuilder::new();
        pb.add_bytes("assets/hello.txt", b"world".to_vec()).unwrap();
        pb.write_file(&pack_path).unwrap();

        // Fail closed when OS SHA-256 verification is unavailable and a seal was required.
        let unsupported = check_verified_open(&pack_path, Ok((SealStatus::UnsupportedPlatform, None)));
        let err = match unsupported {
            Ok(_) => panic!("UnsupportedPlatform must fail closed when expected_sha is Some"),
            Err(e) => e,
        };
        assert!(err.contains("unsupported"), "expected unsupported error, got: {err}");

        // On platforms with OS SHA-256, open_pack_stack_verified_in verifies and opens in one read,
        // and rejects any mismatched seal.
        if let Ok(SealStatus::Verified(seal)) = specula_pack::seal_pack(&pack_path) {
            let (stack, digests) = open_pack_stack_verified_in(
                Some(tmp.path()),
                std::slice::from_ref(&pack_path),
                &[("base.spak".into(), Some(seal.sha256_hex.clone()))],
            )
            .expect("valid sealed pack must open");
            assert_eq!(digests.get("base.spak"), Some(&seal.sha256_hex));
            assert_eq!(stack.read_text("assets/hello.txt").unwrap(), "world");

            let bad_sha = "0".repeat(64);
            assert!(
                open_pack_stack_verified_in(
                    Some(tmp.path()),
                    &[pack_path],
                    &[("base.spak".into(), Some(bad_sha))],
                )
                .is_err(),
                "mismatched seal must be rejected"
            );
        }
    }
}
