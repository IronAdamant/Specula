//! Opt-in mod manifests (`specula.mod.v1`), deterministic load-order resolution (`specula.mods_order.v1`),
//! mod policy gating, and `.spak` mod packaging/inspection.
//!
//! Zero third-party dependencies, zero `unsafe` code, and strictly deterministic (`BTreeMap` /
//! `BTreeSet` only): [`resolve_load_order`] yields the exact same active order and rejection list
//! regardless of filesystem directory-listing order.

use crate::error::PackError;
use crate::format::EntryOp;
use crate::path::{is_reparse_or_symlink, validate_asset_path, walk_shippable_files};
use crate::reader::PackReader;
use crate::spdx::validate_spdx_expression;
use crate::writer::{PackBuilder, PackStats};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

/// Required value of `"format"` in a `mod.json` manifest.
pub const MOD_MANIFEST_FORMAT: &str = "specula.mod.v1";
/// Required value of `"format"` in a `mods.json` load-order file.
pub const MOD_ORDER_FORMAT: &str = "specula.mods_order.v1";
/// Current modding API contract version.
pub const MOD_API_VERSION: u32 = 1;
/// Canonical relative path of a mod manifest inside a mod directory or `.spak` archive.
pub const MOD_MANIFEST_PATH: &str = "mod.json";
/// Conventional filename of a mod load-order configuration.
pub const MOD_ORDER_PATH: &str = "mods.json";
/// Hard cap on active mods resolved in a single load plan.
pub const MAX_MODS: usize = 128;
/// Hard cap on UTF-8 byte length of `mod.json` or `mods.json`.
pub const MAX_MOD_MANIFEST_BYTES: usize = 64 * 1024;
/// Hard cap on `depends` entries declared by a single mod.
pub const MAX_MOD_DEPENDS: usize = 32;
/// Hard cap on `conflicts` entries declared by a single mod.
pub const MAX_MOD_CONFLICTS: usize = 32;

/// Stable [`ModRejection::code`] values.
pub const REJ_MODS_DISABLED: &str = "mods_disabled";
pub const REJ_CODE_MODS_DISABLED: &str = "code_mods_disabled";
pub const REJ_NATIVE_CODE_MODS_DISABLED: &str = "native_code_mods_disabled";
pub const REJ_API_MISMATCH: &str = "api_mismatch";
pub const REJ_DUPLICATE_ID: &str = "duplicate_id";
pub const REJ_MISSING_DEPENDENCY: &str = "missing_dependency";
pub const REJ_DEPENDENCY_CYCLE: &str = "dependency_cycle";
pub const REJ_CONFLICT: &str = "conflict";
pub const REJ_DISABLED_BY_CONFIG: &str = "disabled_by_config";
pub const REJ_INVALID_MANIFEST: &str = "invalid_manifest";

const MAX_MOD_ID_LEN: usize = 48;
const MAX_MOD_NAME_CHARS: usize = 128;
const MAX_MOD_VERSION_CHARS: usize = 32;
const MAX_MOD_AUTHOR_CHARS: usize = 128;
const MAX_MOD_LICENSE_CHARS: usize = 256;
const MAX_MOD_DESCRIPTION_CHARS: usize = 512;

/// Kind of mod declared in `mod.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModKind {
    /// Data/asset-only mod mounted as a VFS layer (`entry` must be absent).
    Data,
    /// Sandboxed WebAssembly code mod (`entry` must be a `.wasm` canonical asset path).
    Wasm,
    /// OS-sandboxed native code mod (`entry` must be a canonical relative asset path).
    Native,
}

impl ModKind {
    /// Canonical lowercase JSON string representation.
    pub fn as_str(self) -> &'static str {
        match self {
            ModKind::Data => "data",
            ModKind::Wasm => "wasm",
            ModKind::Native => "native",
        }
    }

    /// Parse a canonical lowercase kind name (`"data"`, `"wasm"`, `"native"`).
    pub fn parse(s: &str) -> Option<ModKind> {
        match s {
            "data" => Some(ModKind::Data),
            "wasm" => Some(ModKind::Wasm),
            "native" => Some(ModKind::Native),
            _ => None,
        }
    }
}

impl fmt::Display for ModKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Game-declared opt-in mod policy (`game.json` / `release.json` `"mods"` block).
///
/// Mods are disabled by default. WASM is the default code-mod sandbox (`allow_code_mods`), while
/// native code mods require an additional explicit opt-in (`allow_native_code_mods`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModPolicy {
    pub enabled: bool,
    pub allow_code_mods: bool,
    pub allow_native_code_mods: bool,
    pub mod_api_version: u32,
}

impl Default for ModPolicy {
    fn default() -> ModPolicy {
        ModPolicy {
            enabled: false,
            allow_code_mods: false,
            allow_native_code_mods: false,
            mod_api_version: MOD_API_VERSION,
        }
    }
}

impl ModPolicy {
    /// True when this policy allows loading a mod of `kind`.
    pub fn permits(&self, kind: ModKind) -> bool {
        if !self.enabled {
            return false;
        }
        match kind {
            ModKind::Data => true,
            ModKind::Wasm => self.allow_code_mods,
            ModKind::Native => self.allow_code_mods && self.allow_native_code_mods,
        }
    }

    /// Serialize to a JSON object matching `game.json` / `release.json`'s `"mods"` block.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("enabled", Json::from(self.enabled)),
            ("allow_code_mods", Json::from(self.allow_code_mods)),
            ("allow_native_code_mods", Json::from(self.allow_native_code_mods)),
            ("mod_api_version", Json::from(self.mod_api_version)),
        ])
    }

    /// Parse a `"mods"` policy object with strict unknown-key rejection.
    pub fn from_json(v: &Json) -> Result<ModPolicy, PackError> {
        const KNOWN: &[&str] = &[
            "enabled",
            "allow_code_mods",
            "allow_native_code_mods",
            "mod_api_version",
        ];
        check_unknown_keys(v, KNOWN, "mods")?;
        let mut policy = ModPolicy::default();
        if let Some(val) = v.get("enabled") {
            policy.enabled = val
                .as_bool()
                .ok_or_else(|| bad_entry("mods.enabled", "expected boolean"))?;
        }
        if let Some(val) = v.get("allow_code_mods") {
            policy.allow_code_mods = val
                .as_bool()
                .ok_or_else(|| bad_entry("mods.allow_code_mods", "expected boolean"))?;
        }
        if let Some(val) = v.get("allow_native_code_mods") {
            policy.allow_native_code_mods = val
                .as_bool()
                .ok_or_else(|| bad_entry("mods.allow_native_code_mods", "expected boolean"))?;
        }
        if let Some(val) = v.get("mod_api_version") {
            policy.mod_api_version = parse_positive_u32(val, "mods.mod_api_version")?;
        }
        if policy.allow_code_mods && !policy.enabled {
            return Err(bad_entry(
                "mods.allow_code_mods",
                "\"allow_code_mods\" cannot be true while \"enabled\" is false",
            ));
        }
        if policy.allow_native_code_mods && (!policy.enabled || !policy.allow_code_mods) {
            return Err(bad_entry(
                "mods.allow_native_code_mods",
                "\"allow_native_code_mods\" requires both \"enabled\" and \"allow_code_mods\" to be true",
            ));
        }
        Ok(policy)
    }
}

/// True when `id` matches `[a-z0-9][a-z0-9_-]{0,47}`.
pub fn is_valid_mod_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if bytes.len() > MAX_MOD_ID_LEN {
        return false;
    }
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Parsed and validated `specula.mod.v1` mod manifest (`mod.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModManifest {
    pub format: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub mod_api_version: u32,
    pub kind: ModKind,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub entry: Option<String>,
    pub author: Option<String>,
    pub license: Option<String>,
    pub description: Option<String>,
    pub sha256: Option<String>,
}

impl ModManifest {
    /// Parse and validate a `specula.mod.v1` JSON document with strict unknown-key rejection.
    pub fn parse(json_text: &str) -> Result<ModManifest, PackError> {
        if json_text.len() > MAX_MOD_MANIFEST_BYTES {
            return Err(PackError::EntryTooLarge {
                path: MOD_MANIFEST_PATH.to_owned(),
                raw_len: json_text.len() as u64,
                max: MAX_MOD_MANIFEST_BYTES as u64,
            });
        }
        let json = Json::parse(json_text)
            .map_err(|e| bad_entry(MOD_MANIFEST_PATH, format!("JSON parse error: {e}")))?;
        ModManifest::from_json(&json)
    }

    /// Parse and validate a `specula.mod.v1` JSON object with strict unknown-key rejection.
    pub fn from_json(json: &Json) -> Result<ModManifest, PackError> {
        const KNOWN: &[&str] = &[
            "format",
            "id",
            "name",
            "version",
            "mod_api_version",
            "kind",
            "depends",
            "conflicts",
            "entry",
            "author",
            "license",
            "description",
            "sha256",
        ];
        check_unknown_keys(json, KNOWN, MOD_MANIFEST_PATH)?;

        let format = req_str(json, "format", MOD_MANIFEST_PATH)?;
        let id = req_str(json, "id", MOD_MANIFEST_PATH)?;
        let name = req_str(json, "name", MOD_MANIFEST_PATH)?;
        let version = req_str(json, "version", MOD_MANIFEST_PATH)?;
        let api_val = json
            .get("mod_api_version")
            .ok_or_else(|| bad_entry("mod.json.mod_api_version", "missing required integer"))?;
        let mod_api_version = parse_positive_u32(api_val, "mod.json.mod_api_version")?;
        let kind_str = req_str(json, "kind", MOD_MANIFEST_PATH)?;
        let kind = ModKind::parse(&kind_str).ok_or_else(|| {
            bad_entry(
                "mod.json.kind",
                format!("unknown mod kind {kind_str:?}; expected \"data\", \"wasm\", or \"native\""),
            )
        })?;
        let depends = opt_id_list(json, "depends", MAX_MOD_DEPENDS, MOD_MANIFEST_PATH)?;
        let conflicts = opt_id_list(json, "conflicts", MAX_MOD_CONFLICTS, MOD_MANIFEST_PATH)?;
        let entry = opt_str(json, "entry", MOD_MANIFEST_PATH)?;
        let author = opt_str(json, "author", MOD_MANIFEST_PATH)?;
        let license = opt_str(json, "license", MOD_MANIFEST_PATH)?;
        let description = opt_str(json, "description", MOD_MANIFEST_PATH)?;
        let sha256 = opt_str(json, "sha256", MOD_MANIFEST_PATH)?.map(|s| s.to_ascii_lowercase());

        let manifest = ModManifest {
            format,
            id,
            name,
            version,
            mod_api_version,
            kind,
            depends,
            conflicts,
            entry,
            author,
            license,
            description,
            sha256,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    /// Re-verify every schema and cross-field invariant on this manifest.
    pub fn validate(&self) -> Result<(), PackError> {
        if self.format != MOD_MANIFEST_FORMAT {
            return Err(bad_entry(
                "mod.json.format",
                format!("unsupported format {:?}, expected {:?}", self.format, MOD_MANIFEST_FORMAT),
            ));
        }
        if !is_valid_mod_id(&self.id) {
            return Err(bad_entry(
                "mod.json.id",
                format!(
                    "invalid mod id {:?}: must match [a-z0-9][a-z0-9_-]{{0,{}}}",
                    self.id,
                    MAX_MOD_ID_LEN - 1
                ),
            ));
        }
        validate_text_field(&self.name, "mod.json.name", MAX_MOD_NAME_CHARS, false)?;
        validate_text_field(&self.version, "mod.json.version", MAX_MOD_VERSION_CHARS, false)?;
        if self.mod_api_version == 0 {
            return Err(bad_entry("mod.json.mod_api_version", "must be >= 1"));
        }
        validate_relation_list(&self.id, &self.depends, "mod.json.depends", MAX_MOD_DEPENDS, "self-dependency")?;
        validate_relation_list(&self.id, &self.conflicts, "mod.json.conflicts", MAX_MOD_CONFLICTS, "self-conflict")?;
        for dep in &self.depends {
            if self.conflicts.iter().any(|c| c == dep) {
                return Err(bad_entry(
                    "mod.json.conflicts",
                    format!("mod {:?} cannot both depend on and conflict with {:?}", self.id, dep),
                ));
            }
        }
        match (self.kind, self.entry.as_deref()) {
            (ModKind::Data, Some(_)) => {
                return Err(bad_entry("mod.json.entry", "data mods must not declare an \"entry\" path"));
            }
            (ModKind::Data, None) => {}
            (ModKind::Wasm, None) => {
                return Err(bad_entry("mod.json.entry", "wasm mods must declare a .wasm \"entry\" path"));
            }
            (ModKind::Wasm, Some(p)) => {
                validate_asset_path(p)?;
                if !p.ends_with(".wasm") {
                    return Err(bad_entry(
                        "mod.json.entry",
                        format!("wasm mod entry {p:?} must end with \".wasm\""),
                    ));
                }
            }
            (ModKind::Native, None) => {
                return Err(bad_entry("mod.json.entry", "native mods must declare an \"entry\" path"));
            }
            (ModKind::Native, Some(p)) => {
                validate_asset_path(p)?;
            }
        }
        if let Some(author) = &self.author {
            validate_text_field(author, "mod.json.author", MAX_MOD_AUTHOR_CHARS, false)?;
        }
        if let Some(license) = &self.license {
            if license.chars().count() > MAX_MOD_LICENSE_CHARS {
                return Err(bad_entry(
                    "mod.json.license",
                    format!("license expression exceeds {MAX_MOD_LICENSE_CHARS} characters"),
                ));
            }
            validate_spdx_expression(license)
                .map_err(|e| bad_entry("mod.json.license", e.to_string()))?;
        }
        if let Some(desc) = &self.description {
            validate_text_field(desc, "mod.json.description", MAX_MOD_DESCRIPTION_CHARS, true)?;
        }
        if let Some(sha) = &self.sha256 {
            if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad_entry(
                    "mod.json.sha256",
                    format!("expected 64 hex characters for sha256, got {} bytes", sha.len()),
                ));
            }
        }
        Ok(())
    }

    /// Serialize this manifest to canonical `specula.mod.v1` JSON.
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("format", Json::from(self.format.as_str())),
            ("id", Json::from(self.id.as_str())),
            ("name", Json::from(self.name.as_str())),
            ("version", Json::from(self.version.as_str())),
            ("mod_api_version", Json::from(self.mod_api_version)),
            ("kind", Json::from(self.kind.as_str())),
            ("depends", Json::arr(self.depends.iter().map(|s| Json::from(s.as_str())))),
            ("conflicts", Json::arr(self.conflicts.iter().map(|s| Json::from(s.as_str())))),
        ]);
        if let Some(entry) = &self.entry {
            obj.set("entry", Json::from(entry.as_str()));
        }
        if let Some(author) = &self.author {
            obj.set("author", Json::from(author.as_str()));
        }
        if let Some(license) = &self.license {
            obj.set("license", Json::from(license.as_str()));
        }
        if let Some(description) = &self.description {
            obj.set("description", Json::from(description.as_str()));
        }
        if let Some(sha256) = &self.sha256 {
            obj.set("sha256", Json::from(sha256.as_str()));
        }
        obj
    }
}

/// Player/operator mod enablement and priority configuration (`mods.json`, `specula.mods_order.v1`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModOrderConfig {
    /// Optional explicit allowlist of enabled mod IDs (`None` enables all discovered mods).
    pub enabled: Option<Vec<String>>,
    /// Explicit priority ordering (earlier index = higher priority for conflict resolution and
    /// topological tie-breaking; unlisted mods sort after listed ones by ASCII lexicographic `id`).
    pub priority: Vec<String>,
}

impl ModOrderConfig {
    /// Parse a `specula.mods_order.v1` JSON document with strict unknown-key rejection.
    pub fn parse(json_text: &str) -> Result<ModOrderConfig, PackError> {
        if json_text.len() > MAX_MOD_MANIFEST_BYTES {
            return Err(PackError::EntryTooLarge {
                path: MOD_ORDER_PATH.to_owned(),
                raw_len: json_text.len() as u64,
                max: MAX_MOD_MANIFEST_BYTES as u64,
            });
        }
        let json = Json::parse(json_text)
            .map_err(|e| bad_entry(MOD_ORDER_PATH, format!("JSON parse error: {e}")))?;
        ModOrderConfig::from_json(&json)
    }

    /// Parse a `specula.mods_order.v1` JSON object with strict unknown-key rejection.
    pub fn from_json(json: &Json) -> Result<ModOrderConfig, PackError> {
        const KNOWN: &[&str] = &["format", "enabled", "priority"];
        check_unknown_keys(json, KNOWN, MOD_ORDER_PATH)?;
        let format = req_str(json, "format", MOD_ORDER_PATH)?;
        if format != MOD_ORDER_FORMAT {
            return Err(bad_entry(
                "mods.json.format",
                format!("unsupported format {format:?}, expected {MOD_ORDER_FORMAT:?}"),
            ));
        }
        let enabled = match json.get("enabled") {
            None | Some(Json::Null) => None,
            Some(_) => Some(opt_id_list(json, "enabled", MAX_MODS, MOD_ORDER_PATH)?),
        };
        let priority = opt_id_list(json, "priority", MAX_MODS, MOD_ORDER_PATH)?;
        Ok(ModOrderConfig { enabled, priority })
    }

    /// Serialize this order configuration to `specula.mods_order.v1` JSON.
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([("format", Json::from(MOD_ORDER_FORMAT))]);
        if let Some(enabled) = &self.enabled {
            obj.set("enabled", Json::arr(enabled.iter().map(|s| Json::from(s.as_str()))));
        }
        obj.set(
            "priority",
            Json::arr(self.priority.iter().map(|s| Json::from(s.as_str()))),
        );
        obj
    }

    fn rank_of(&self, id: &str) -> usize {
        self.priority
            .iter()
            .position(|entry| entry == id)
            .unwrap_or(usize::MAX)
    }
}

/// Structured reason why a mod was quarantined / excluded from [`ModPlan::active`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRejection {
    pub id: String,
    pub code: &'static str,
    pub message: String,
}

impl ModRejection {
    /// Serialize this rejection to JSON for CLI and MCP diagnostic reports.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("id", Json::from(self.id.as_str())),
            ("code", Json::from(self.code)),
            ("message", Json::from(self.message.as_str())),
        ])
    }
}

/// Deterministic output of [`resolve_load_order`]: active mods in mount order plus rejected mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModPlan {
    /// Active mods in deterministic load/mount order (every dependency precedes its dependents).
    pub active: Vec<ModManifest>,
    /// Quarantined/excluded mods sorted deterministically by `(id, code)`.
    pub rejected: Vec<ModRejection>,
}

/// Deterministically resolve active mod load order and quarantine every rejected mod.
///
/// Resolution rules (independent of input slice order):
/// 1. **Duplicates (`duplicate_id`)**: if two or more manifests declare the same `id`, all copies
///    are quarantined so directory-listing order never silently picks a winner.
/// 2. **Manifest validation (`invalid_manifest`)**: re-validates every manifest invariant.
/// 3. **Policy & config filter**: rejects all mods with `mods_disabled` when `!policy.enabled`;
///    filters by `order.enabled` (`disabled_by_config`); enforces `policy.permits(kind)`
///    (`code_mods_disabled` / `native_code_mods_disabled`) and `mod_api_version` (`api_mismatch`);
///    enforces `MAX_MODS` deterministically by `(priority_rank, id)`.
/// 4. **Pre-conflict dependency & cycle pruning**: removes mods with missing dependencies
///    (`missing_dependency`, cascading) and quarantines dependency cycles via Kahn's algorithm
///    (`dependency_cycle` for cycle participants, `missing_dependency` for strictly downstream
///    dependents) so broken mods never displace healthy conflicting mods.
/// 5. **Bidirectional conflict resolution (`conflict`)**: an edge `{A, B}` exists whenever `A`
///    lists `B` in `conflicts` OR `B` lists `A` in `conflicts`. Candidates are evaluated in strict
///    ascending `(priority_rank, id)` order (earlier in `order.priority`, then lexicographically
///    earlier `id`). The higher-priority mod stays active; any lower-priority mod conflicting with
///    an already-accepted mod is rejected with `conflict`.
/// 6. **Post-conflict cascading dependency pruning**: any mod whose dependency lost a conflict is
///    rejected with `missing_dependency`.
/// 7. **Final topological order**: Kahn's algorithm with deterministic `BTreeSet` tie-breaking on
///    `(priority_rank, id)` ensures every dependency loads strictly before its dependents.
pub fn resolve_load_order(
    manifests: &[ModManifest],
    order: Option<&ModOrderConfig>,
    policy: &ModPolicy,
) -> ModPlan {
    let mut rejected = Vec::new();
    let mut candidates = deduplicate_and_validate(manifests, &mut rejected);
    filter_by_policy_and_config(&mut candidates, order, policy, &mut rejected);
    prune_missing_dependencies(&mut candidates, &mut rejected);
    quarantine_cycles(&mut candidates, &mut rejected);
    resolve_bidirectional_conflicts(&mut candidates, order, &mut rejected);
    prune_missing_dependencies(&mut candidates, &mut rejected);

    let ordered_ids = kahn_toposort(&candidates, order);
    let active = ordered_ids
        .into_iter()
        .filter_map(|id| candidates.remove(&id))
        .collect();
    rejected.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.code.cmp(b.code)));
    ModPlan { active, rejected }
}

/// Validate that `out_spak` is not a symlink/reparse point and does not sit inside `dir`.
pub fn check_mod_output_path(dir: &Path, out_spak: &Path) -> Result<(), PackError> {
    check_output_pack_path(dir, out_spak)
}

/// Build a deterministic `.spak` mod archive in memory from `dir` without writing anything to disk.
///
/// Rejects symlinks and Windows NTFS reparse points on `dir`, `dir/mod.json`, and every walked
/// entry; validates `mod.json`; and verifies `entry` exists inside `dir` when
/// `kind != ModKind::Data`.
pub fn build_mod_pack_bytes(dir: &Path) -> Result<(ModManifest, Vec<u8>, PackStats), PackError> {
    let dir_meta = fs::symlink_metadata(dir).map_err(|e| PackError::io(Some(dir), e))?;
    if is_reparse_or_symlink(&dir_meta) {
        return Err(PackError::InvalidPath {
            path: dir.display().to_string(),
            reason: "mod directory must not be a symlink or reparse point".into(),
        });
    }
    if !dir_meta.is_dir() {
        return Err(PackError::Io {
            path: Some(dir.display().to_string()),
            message: "expected a mod directory".into(),
        });
    }

    let manifest_disk = dir.join(MOD_MANIFEST_PATH);
    let manifest_meta = match fs::symlink_metadata(&manifest_disk) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(PackError::NotFound {
                path: MOD_MANIFEST_PATH.to_owned(),
            });
        }
        Err(e) => return Err(PackError::io(Some(&manifest_disk), e)),
    };
    if is_reparse_or_symlink(&manifest_meta) {
        return Err(PackError::InvalidPath {
            path: MOD_MANIFEST_PATH.to_owned(),
            reason: "mod.json must not be a symlink or reparse point".into(),
        });
    }
    if !manifest_meta.is_file() {
        return Err(bad_entry(MOD_MANIFEST_PATH, "mod.json must be a regular file"));
    }
    if manifest_meta.len() > MAX_MOD_MANIFEST_BYTES as u64 {
        return Err(PackError::EntryTooLarge {
            path: MOD_MANIFEST_PATH.to_owned(),
            raw_len: manifest_meta.len(),
            max: MAX_MOD_MANIFEST_BYTES as u64,
        });
    }
    let manifest_bytes = fs::read(&manifest_disk).map_err(|e| PackError::io(Some(&manifest_disk), e))?;
    let manifest_text = String::from_utf8(manifest_bytes).map_err(|e| PackError::InvalidUtf8 {
        path: MOD_MANIFEST_PATH.to_owned(),
        message: e.to_string(),
    })?;
    let manifest = ModManifest::parse(&manifest_text)?;

    let files = walk_shippable_files(dir)?;
    if !files.contains_key(MOD_MANIFEST_PATH) {
        return Err(PackError::NotFound {
            path: MOD_MANIFEST_PATH.to_owned(),
        });
    }
    if manifest.kind != ModKind::Data {
        let entry_path = manifest
            .entry
            .as_deref()
            .ok_or_else(|| bad_entry("mod.json.entry", "code mod missing entry path"))?;
        if !files.contains_key(entry_path) {
            return Err(PackError::NotFound {
                path: entry_path.to_owned(),
            });
        }
    }

    let mut builder = PackBuilder::new();
    for (rel, disk_path) in files {
        let data = fs::read(&disk_path).map_err(|e| PackError::io(Some(&disk_path), e))?;
        builder.add_bytes(rel, data)?;
    }
    let (bytes, stats) = builder.build_bytes()?;
    Ok((manifest, bytes, stats))
}

/// Write pre-validated `.spak` bytes to `out_spak` after re-checking output confinement relative
/// to `dir`.
pub fn write_mod_pack_bytes(dir: &Path, out_spak: &Path, bytes: &[u8]) -> Result<(), PackError> {
    check_output_pack_path(dir, out_spak)?;
    if let Some(parent) = out_spak.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| PackError::io(Some(parent), e))?;
    }
    fs::write(out_spak, bytes).map_err(|e| PackError::io(Some(out_spak), e))
}

/// Pack a mod directory (`dir/mod.json` + assets/code) into a deterministic `.spak` archive.
///
/// Rejects symlinks and Windows NTFS reparse points on `dir`, `dir/mod.json`, every walked entry,
/// and `out_spak`; validates `mod.json`; and verifies `entry` exists inside `dir` when
/// `kind != ModKind::Data`.
pub fn pack_mod_dir(dir: &Path, out_spak: &Path) -> Result<(ModManifest, PackStats), PackError> {
    check_output_pack_path(dir, out_spak)?;
    let (manifest, bytes, stats) = build_mod_pack_bytes(dir)?;
    write_mod_pack_bytes(dir, out_spak, &bytes)?;
    Ok((manifest, stats))
}

/// Inspect and validate a `.spak` mod archive on disk without mounting or activating it.
///
/// Rejects symlinks and Windows NTFS reparse points on `spak`, verifies the SPAK header/TOC,
/// bounds-checks and parses `mod.json`, and confirms `entry` is present as a `Put` entry when
/// `kind != ModKind::Data`.
pub fn inspect_mod_pack(spak: &Path) -> Result<ModManifest, PackError> {
    let meta = fs::symlink_metadata(spak).map_err(|e| PackError::io(Some(spak), e))?;
    if is_reparse_or_symlink(&meta) {
        return Err(PackError::InvalidPath {
            path: spak.display().to_string(),
            reason: "mod pack must not be a symlink or reparse point".into(),
        });
    }
    if !meta.is_file() {
        return Err(PackError::Io {
            path: Some(spak.display().to_string()),
            message: "expected a regular .spak file".into(),
        });
    }
    let reader = PackReader::open(spak)?;
    inspect_mod_reader(&reader)
}

/// Inspect and validate an already-opened [`PackReader`] as a `specula.mod.v1` mod archive.
pub fn inspect_mod_reader(reader: &PackReader) -> Result<ModManifest, PackError> {
    let manifest_entry = reader
        .entry(MOD_MANIFEST_PATH)
        .filter(|e| e.op == EntryOp::Put)
        .ok_or_else(|| PackError::NotFound {
            path: MOD_MANIFEST_PATH.to_owned(),
        })?;
    if manifest_entry.raw_len > MAX_MOD_MANIFEST_BYTES as u64 {
        return Err(PackError::EntryTooLarge {
            path: MOD_MANIFEST_PATH.to_owned(),
            raw_len: manifest_entry.raw_len,
            max: MAX_MOD_MANIFEST_BYTES as u64,
        });
    }
    if manifest_entry.packed_len > MAX_MOD_MANIFEST_BYTES as u64 {
        return Err(PackError::EntryTooLarge {
            path: MOD_MANIFEST_PATH.to_owned(),
            raw_len: manifest_entry.packed_len,
            max: MAX_MOD_MANIFEST_BYTES as u64,
        });
    }
    let text = reader.read_text(MOD_MANIFEST_PATH)?;
    let manifest = ModManifest::parse(&text)?;
    if manifest.kind != ModKind::Data {
        let entry_path = manifest
            .entry
            .as_deref()
            .ok_or_else(|| bad_entry("mod.json.entry", "code mod missing entry path"))?;
        if !reader.contains_put(entry_path) {
            return Err(PackError::NotFound {
                path: entry_path.to_owned(),
            });
        }
    }
    Ok(manifest)
}

fn check_output_pack_path(dir: &Path, out_spak: &Path) -> Result<(), PackError> {
    if out_spak
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(PackError::InvalidPath {
            path: out_spak.display().to_string(),
            reason: "output .spak path must not contain '..' parent directory components".into(),
        });
    }
    if let Ok(meta) = fs::symlink_metadata(out_spak) {
        if is_reparse_or_symlink(&meta) {
            return Err(PackError::InvalidPath {
                path: out_spak.display().to_string(),
                reason: "output .spak path must not be a symlink or reparse point".into(),
            });
        }
    }
    let check_parent = match out_spak.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut first_existing: Option<&Path> = None;
    for anc in check_parent.ancestors() {
        let probe = if anc.as_os_str().is_empty() { Path::new(".") } else { anc };
        match fs::symlink_metadata(probe) {
            Ok(meta) => {
                if is_reparse_or_symlink(&meta) {
                    return Err(PackError::InvalidPath {
                        path: out_spak.display().to_string(),
                        reason: format!(
                            "output .spak ancestor {} must not be a symlink or reparse point",
                            probe.display()
                        ),
                    });
                }
                if first_existing.is_none() {
                    first_existing = Some(probe);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(PackError::io(Some(probe), e)),
        }
    }
    if let (Ok(canon_dir), Some(existing)) = (fs::canonicalize(dir), first_existing) {
        let canon_ancestor = fs::canonicalize(existing).map_err(|e| PackError::io(Some(existing), e))?;
        if canon_ancestor.starts_with(&canon_dir) {
            return Err(PackError::InvalidPath {
                path: out_spak.display().to_string(),
                reason: "output .spak must not be written inside the source mod directory".into(),
            });
        }
    }
    Ok(())
}

fn priority_rank(id: &str, order: Option<&ModOrderConfig>) -> usize {
    order.map_or(usize::MAX, |cfg| cfg.rank_of(id))
}

fn deduplicate_and_validate(
    manifests: &[ModManifest],
    rejected: &mut Vec<ModRejection>,
) -> BTreeMap<String, ModManifest> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for m in manifests {
        *counts.entry(m.id.as_str()).or_default() += 1;
    }
    for (id, count) in &counts {
        if *count > 1 {
            rejected.push(ModRejection {
                id: (*id).to_owned(),
                code: REJ_DUPLICATE_ID,
                message: format!(
                    "duplicate mod id {id:?} declared by {count} manifests; all copies quarantined"
                ),
            });
        }
    }
    let mut unique = BTreeMap::new();
    for m in manifests {
        if counts.get(m.id.as_str()).copied().unwrap_or(0) > 1 {
            continue;
        }
        if let Err(err) = m.validate() {
            rejected.push(ModRejection {
                id: m.id.clone(),
                code: REJ_INVALID_MANIFEST,
                message: err.to_string(),
            });
            continue;
        }
        unique.insert(m.id.clone(), m.clone());
    }
    unique
}

fn filter_by_policy_and_config(
    candidates: &mut BTreeMap<String, ModManifest>,
    order: Option<&ModOrderConfig>,
    policy: &ModPolicy,
    rejected: &mut Vec<ModRejection>,
) {
    let enabled_set: Option<BTreeSet<&str>> = order.and_then(|cfg| {
        cfg.enabled
            .as_ref()
            .map(|list| list.iter().map(String::as_str).collect())
    });

    let mut drop_ids = Vec::new();
    for (id, m) in candidates.iter() {
        if !policy.enabled {
            drop_ids.push((
                id.clone(),
                REJ_MODS_DISABLED,
                "mods are disabled by game policy".to_owned(),
            ));
            continue;
        }
        if let Some(allow) = &enabled_set {
            if !allow.contains(id.as_str()) {
                drop_ids.push((
                    id.clone(),
                    REJ_DISABLED_BY_CONFIG,
                    format!("mod {id:?} is not listed in mods.json enabled list"),
                ));
                continue;
            }
        }
        if !policy.permits(m.kind) {
            let (code, msg) = match m.kind {
                ModKind::Wasm => (
                    REJ_CODE_MODS_DISABLED,
                    format!("wasm mod {id:?} refused: allow_code_mods is false"),
                ),
                ModKind::Native if !policy.allow_code_mods => (
                    REJ_CODE_MODS_DISABLED,
                    format!("native mod {id:?} refused: allow_code_mods is false"),
                ),
                ModKind::Native => (
                    REJ_NATIVE_CODE_MODS_DISABLED,
                    format!("native mod {id:?} refused: allow_native_code_mods is false"),
                ),
                ModKind::Data => (
                    REJ_MODS_DISABLED,
                    "mods are disabled by game policy".to_owned(),
                ),
            };
            drop_ids.push((id.clone(), code, msg));
            continue;
        }
        if m.mod_api_version != policy.mod_api_version {
            drop_ids.push((
                id.clone(),
                REJ_API_MISMATCH,
                format!(
                    "mod {id:?} targets mod_api_version {}, policy requires {}",
                    m.mod_api_version, policy.mod_api_version
                ),
            ));
        }
    }
    for (id, code, message) in drop_ids {
        candidates.remove(&id);
        rejected.push(ModRejection { id, code, message });
    }

    if candidates.len() > MAX_MODS {
        let mut ranked: Vec<(usize, String)> = candidates
            .keys()
            .map(|id| (priority_rank(id, order), id.clone()))
            .collect();
        ranked.sort();
        for (_, id) in ranked.into_iter().skip(MAX_MODS) {
            candidates.remove(&id);
            rejected.push(ModRejection {
                id,
                code: REJ_INVALID_MANIFEST,
                message: format!("exceeded MAX_MODS ({MAX_MODS}) active mod limit"),
            });
        }
    }
}

fn prune_missing_dependencies(
    candidates: &mut BTreeMap<String, ModManifest>,
    rejected: &mut Vec<ModRejection>,
) {
    loop {
        let mut missing_this_round = Vec::new();
        for (id, m) in candidates.iter() {
            if let Some(dep) = m.depends.iter().find(|d| !candidates.contains_key(d.as_str())) {
                missing_this_round.push((id.clone(), dep.clone()));
            }
        }
        if missing_this_round.is_empty() {
            break;
        }
        for (id, dep) in missing_this_round {
            candidates.remove(&id);
            rejected.push(ModRejection {
                id,
                code: REJ_MISSING_DEPENDENCY,
                message: format!("required dependency {dep:?} is missing or rejected"),
            });
        }
    }
}

fn quarantine_cycles(
    candidates: &mut BTreeMap<String, ModManifest>,
    rejected: &mut Vec<ModRejection>,
) {
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, m) in candidates.iter() {
        in_degree.insert(id.clone(), m.depends.len());
        for dep in &m.depends {
            dependents.entry(dep.clone()).or_default().push(id.clone());
        }
    }

    let mut ready: BTreeSet<String> = in_degree
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut acyclic = BTreeSet::new();
    while let Some(id) = ready.pop_first() {
        acyclic.insert(id.clone());
        if let Some(children) = dependents.get(&id) {
            for child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg -= 1;
                    if *deg == 0 {
                        ready.insert(child.clone());
                    }
                }
            }
        }
    }

    let mut remaining: BTreeSet<String> = candidates
        .keys()
        .filter(|id| !acyclic.contains(*id))
        .cloned()
        .collect();
    if remaining.is_empty() {
        return;
    }

    // Peel strictly downstream nodes (no dependents inside `remaining`) so only true cycle members
    // receive `dependency_cycle` while downstream dependents receive `missing_dependency`.
    let mut downstream: BTreeSet<String> = BTreeSet::new();
    loop {
        let leaves: Vec<String> = remaining
            .iter()
            .filter(|id| {
                !dependents
                    .get(*id)
                    .is_some_and(|ch| ch.iter().any(|c| remaining.contains(c)))
            })
            .cloned()
            .collect();
        if leaves.is_empty() {
            break;
        }
        for leaf in leaves {
            remaining.remove(&leaf);
            downstream.insert(leaf);
        }
    }

    for id in &remaining {
        candidates.remove(id);
        rejected.push(ModRejection {
            id: id.clone(),
            code: REJ_DEPENDENCY_CYCLE,
            message: format!("mod {id:?} participates in a dependency cycle"),
        });
    }
    for id in &downstream {
        let blocker = candidates
            .get(id)
            .and_then(|m| {
                m.depends
                    .iter()
                    .find(|d| remaining.contains(d.as_str()) || downstream.contains(d.as_str()))
                    .cloned()
            })
            .unwrap_or_else(|| "cyclic dependency".to_owned());
        candidates.remove(id);
        rejected.push(ModRejection {
            id: id.clone(),
            code: REJ_MISSING_DEPENDENCY,
            message: format!("dependency {blocker:?} was quarantined due to a dependency cycle"),
        });
    }
}

fn resolve_bidirectional_conflicts(
    candidates: &mut BTreeMap<String, ModManifest>,
    order: Option<&ModOrderConfig>,
    rejected: &mut Vec<ModRejection>,
) {
    let mut conflict_graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, m) in candidates.iter() {
        for other in &m.conflicts {
            if candidates.contains_key(other.as_str()) {
                conflict_graph
                    .entry(id.clone())
                    .or_default()
                    .insert(other.clone());
                conflict_graph
                    .entry(other.clone())
                    .or_default()
                    .insert(id.clone());
            }
        }
    }

    let mut ranked: Vec<(usize, String)> = candidates
        .keys()
        .map(|id| (priority_rank(id, order), id.clone()))
        .collect();
    ranked.sort();

    let mut accepted: Vec<String> = Vec::new();
    let mut losers: Vec<(String, String)> = Vec::new();
    for (_, id) in ranked {
        let winner = conflict_graph.get(&id).and_then(|peers| {
            accepted
                .iter()
                .find(|kept| peers.contains(kept.as_str()))
                .cloned()
        });
        if let Some(winner_id) = winner {
            losers.push((id, winner_id));
        } else {
            accepted.push(id);
        }
    }

    for (id, winner_id) in losers {
        candidates.remove(&id);
        rejected.push(ModRejection {
            id: id.clone(),
            code: REJ_CONFLICT,
            message: format!(
                "mod {id:?} conflicts with higher-priority active mod {winner_id:?}"
            ),
        });
    }
}

fn kahn_toposort(
    candidates: &BTreeMap<String, ModManifest>,
    order: Option<&ModOrderConfig>,
) -> Vec<String> {
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, m) in candidates {
        in_degree.insert(id.clone(), m.depends.len());
        for dep in &m.depends {
            dependents.entry(dep.clone()).or_default().push(id.clone());
        }
    }

    let mut ready: BTreeSet<(usize, String)> = in_degree
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(id, _)| (priority_rank(id, order), id.clone()))
        .collect();

    let mut ordered = Vec::with_capacity(candidates.len());
    while let Some((_, id)) = ready.pop_first() {
        ordered.push(id.clone());
        if let Some(children) = dependents.get(&id) {
            for child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg -= 1;
                    if *deg == 0 {
                        ready.insert((priority_rank(child, order), child.clone()));
                    }
                }
            }
        }
    }
    ordered
}

fn check_unknown_keys(json: &Json, known: &[&str], ctx: &str) -> Result<(), PackError> {
    let Some(fields) = json.as_object() else {
        return Err(bad_entry(ctx, "expected a JSON object"));
    };
    if let Some((key, _)) = fields.iter().find(|(k, _)| !known.contains(&k.as_str())) {
        return Err(bad_entry(
            &format!("{ctx}.{key}"),
            format!("unknown key {key:?}; allowed keys: {}", known.join(", ")),
        ));
    }
    Ok(())
}

fn req_str(json: &Json, key: &str, ctx: &str) -> Result<String, PackError> {
    json.get(key)
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| bad_entry(&format!("{ctx}.{key}"), format!("missing required string {key:?}")))
}

fn opt_str(json: &Json, key: &str, ctx: &str) -> Result<Option<String>, PackError> {
    match json.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(s.to_owned()))
            .ok_or_else(|| bad_entry(&format!("{ctx}.{key}"), format!("field {key:?} must be a string"))),
    }
}

fn opt_id_list(
    json: &Json,
    key: &str,
    max: usize,
    ctx: &str,
) -> Result<Vec<String>, PackError> {
    let Some(val) = json.get(key) else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    let arr = val
        .as_array()
        .ok_or_else(|| bad_entry(&format!("{ctx}.{key}"), format!("field {key:?} must be an array of mod IDs")))?;
    if arr.len() > max {
        return Err(bad_entry(
            &format!("{ctx}.{key}"),
            format!("array length {} exceeds limit {max}", arr.len()),
        ));
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut seen = BTreeSet::new();
    for (idx, item) in arr.iter().enumerate() {
        let Some(id) = item.as_str() else {
            return Err(bad_entry(&format!("{ctx}.{key}[{idx}]"), "expected mod ID string"));
        };
        if !is_valid_mod_id(id) {
            return Err(bad_entry(
                &format!("{ctx}.{key}[{idx}]"),
                format!("invalid mod id {id:?}"),
            ));
        }
        if !seen.insert(id.to_owned()) {
            return Err(bad_entry(
                &format!("{ctx}.{key}[{idx}]"),
                format!("duplicate mod id {id:?}"),
            ));
        }
        out.push(id.to_owned());
    }
    Ok(out)
}

fn parse_positive_u32(val: &Json, ctx: &str) -> Result<u32, PackError> {
    let n = val
        .as_u64()
        .and_then(|u| u32::try_from(u).ok())
        .filter(|&u| u >= 1)
        .ok_or_else(|| bad_entry(ctx, "expected whole integer >= 1"))?;
    Ok(n)
}

fn validate_text_field(
    text: &str,
    ctx: &str,
    max_chars: usize,
    allow_newline: bool,
) -> Result<(), PackError> {
    let count = text.chars().count();
    if text.trim().is_empty() || count > max_chars {
        return Err(bad_entry(
            ctx,
            format!("must be non-blank text of 1..={max_chars} characters"),
        ));
    }
    if text
        .chars()
        .any(|c| c.is_control() && !(allow_newline && c == '\n'))
    {
        return Err(bad_entry(ctx, "must not contain control characters"));
    }
    Ok(())
}

fn validate_relation_list(
    self_id: &str,
    list: &[String],
    ctx: &str,
    max: usize,
    self_reason: &str,
) -> Result<(), PackError> {
    if list.len() > max {
        return Err(bad_entry(ctx, format!("length {} exceeds limit {max}", list.len())));
    }
    let mut seen = BTreeSet::new();
    for (idx, id) in list.iter().enumerate() {
        if !is_valid_mod_id(id) {
            return Err(bad_entry(&format!("{ctx}[{idx}]"), format!("invalid mod id {id:?}")));
        }
        if id == self_id {
            return Err(bad_entry(
                &format!("{ctx}[{idx}]"),
                format!("{self_reason} on {self_id:?} is forbidden"),
            ));
        }
        if !seen.insert(id.as_str()) {
            return Err(bad_entry(&format!("{ctx}[{idx}]"), format!("duplicate mod id {id:?}")));
        }
    }
    Ok(())
}

fn bad_entry(path: &str, reason: impl Into<String>) -> PackError {
    PackError::InvalidEntry {
        path: path.to_owned(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> TempDir {
            let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "specula_pack_mods_{label}_{}_{}",
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn data_mod(id: &str) -> ModManifest {
        ModManifest {
            format: MOD_MANIFEST_FORMAT.to_owned(),
            id: id.to_owned(),
            name: format!("Mod {id}"),
            version: "1.0.0".to_owned(),
            mod_api_version: MOD_API_VERSION,
            kind: ModKind::Data,
            depends: Vec::new(),
            conflicts: Vec::new(),
            entry: None,
            author: Some("Specula Test".to_owned()),
            license: Some("MIT".to_owned()),
            description: None,
            sha256: None,
        }
    }

    fn wasm_mod(id: &str) -> ModManifest {
        let mut m = data_mod(id);
        m.kind = ModKind::Wasm;
        m.entry = Some("code/mod.wasm".to_owned());
        m
    }

    fn native_mod(id: &str) -> ModManifest {
        let mut m = data_mod(id);
        m.kind = ModKind::Native;
        m.entry = Some("bin/mod.dll".to_owned());
        m
    }

    fn policy_all() -> ModPolicy {
        ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: true,
            mod_api_version: MOD_API_VERSION,
        }
    }

    #[test]
    fn mod_kind_and_policy_permits_truth_table() {
        assert_eq!(ModKind::parse("data"), Some(ModKind::Data));
        assert_eq!(ModKind::parse("wasm"), Some(ModKind::Wasm));
        assert_eq!(ModKind::parse("native"), Some(ModKind::Native));
        assert_eq!(ModKind::parse("DATA"), None);
        assert_eq!(ModKind::Wasm.as_str(), "wasm");

        let off = ModPolicy::default();
        assert!(!off.permits(ModKind::Data));
        assert!(!off.permits(ModKind::Wasm));
        assert!(!off.permits(ModKind::Native));

        let off_with_flags = ModPolicy {
            enabled: false,
            allow_code_mods: true,
            allow_native_code_mods: true,
            mod_api_version: 1,
        };
        assert!(!off_with_flags.permits(ModKind::Data));
        assert!(!off_with_flags.permits(ModKind::Wasm));
        assert!(!off_with_flags.permits(ModKind::Native));

        let data_only = ModPolicy { enabled: true, ..ModPolicy::default() };
        assert!(data_only.permits(ModKind::Data));
        assert!(!data_only.permits(ModKind::Wasm));
        assert!(!data_only.permits(ModKind::Native));

        let wasm_allowed = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        assert!(wasm_allowed.permits(ModKind::Data));
        assert!(wasm_allowed.permits(ModKind::Wasm));
        assert!(!wasm_allowed.permits(ModKind::Native));

        let native_without_code = ModPolicy {
            enabled: true,
            allow_code_mods: false,
            allow_native_code_mods: true,
            mod_api_version: 1,
        };
        assert!(!native_without_code.permits(ModKind::Native));

        let all = policy_all();
        assert!(all.permits(ModKind::Data));
        assert!(all.permits(ModKind::Wasm));
        assert!(all.permits(ModKind::Native));
        assert_eq!(ModPolicy::from_json(&all.to_json()).unwrap(), all);

        let unknown = Json::parse(r#"{"enabled": true, "extra": 1}"#).unwrap();
        assert_eq!(ModPolicy::from_json(&unknown).unwrap_err().code(), "invalid_entry");
        let zero_api = Json::parse(r#"{"mod_api_version": 0}"#).unwrap();
        assert_eq!(ModPolicy::from_json(&zero_api).unwrap_err().code(), "invalid_entry");
        let code_without_enabled = Json::parse(r#"{"enabled": false, "allow_code_mods": true}"#).unwrap();
        assert_eq!(ModPolicy::from_json(&code_without_enabled).unwrap_err().code(), "invalid_entry");
        let native_without_code = Json::parse(r#"{"enabled": true, "allow_code_mods": false, "allow_native_code_mods": true}"#).unwrap();
        assert_eq!(ModPolicy::from_json(&native_without_code).unwrap_err().code(), "invalid_entry");
        let native_without_enabled = Json::parse(r#"{"enabled": false, "allow_code_mods": false, "allow_native_code_mods": true}"#).unwrap();
        assert_eq!(ModPolicy::from_json(&native_without_enabled).unwrap_err().code(), "invalid_entry");
    }

    #[test]
    fn manifest_parse_round_trip_and_strict_validation() {
        let text = r#"{
            "format": "specula.mod.v1",
            "id": "frost_overhaul-2",
            "name": "Frost Overhaul",
            "version": "1.2.3",
            "mod_api_version": 1,
            "kind": "wasm",
            "depends": ["base_lib"],
            "conflicts": ["volcanic_overhaul"],
            "entry": "wasm/frost.wasm",
            "author": "Studio Example",
            "license": "MIT OR Apache-2.0",
            "description": "Adds frost variants",
            "sha256": "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef"
        }"#;
        let parsed = ModManifest::parse(text).unwrap();
        assert_eq!(parsed.kind, ModKind::Wasm);
        assert_eq!(
            parsed.sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        let rt = ModManifest::from_json(&parsed.to_json()).unwrap();
        assert_eq!(rt, parsed);

        // Unknown key refused.
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","bogus":true}"#).is_err());
        // Self-dependency & self-conflict refused.
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","depends":["a"]}"#).is_err());
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","conflicts":["a"]}"#).is_err());
        // Contradictory depends + conflicts refused.
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","depends":["b"],"conflicts":["b"]}"#).is_err());
        // Entry rules by kind.
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","entry":"x.json"}"#).is_err());
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"wasm"}"#).is_err());
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"wasm","entry":"bin/mod.dll"}"#).is_err());
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"wasm","entry":"../evil.wasm"}"#).is_err());
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"native"}"#).is_err());
        // Invalid SPDX rejected.
        assert!(ModManifest::parse(r#"{"format":"specula.mod.v1","id":"a","name":"A","version":"1","mod_api_version":1,"kind":"data","license":"TotallyFake-9.0"}"#).is_err());
        // Invalid ID rejected.
        for bad_id in ["", "-bad", "_bad", "Upper", "bad/id", &"a".repeat(49)] {
            assert!(!is_valid_mod_id(bad_id), "should reject {bad_id:?}");
        }
        // Oversized manifest refused before parse.
        let huge = format!("{{\"format\":\"specula.mod.v1\",\"description\":\"{}\"}}", "x".repeat(MAX_MOD_MANIFEST_BYTES));
        assert_eq!(ModManifest::parse(&huge).unwrap_err().code(), "entry_too_large");
    }

    #[test]
    fn mod_order_config_strict_parse_and_round_trip() {
        let raw = r#"{
            "format": "specula.mods_order.v1",
            "enabled": ["alpha", "beta"],
            "priority": ["beta", "alpha"]
        }"#;
        let cfg = ModOrderConfig::parse(raw).unwrap();
        assert_eq!(cfg.enabled.as_deref(), Some(&["alpha".to_owned(), "beta".to_owned()][..]));
        assert_eq!(cfg.priority, vec!["beta", "alpha"]);
        assert_eq!(ModOrderConfig::from_json(&cfg.to_json()).unwrap(), cfg);

        // Unknown key and duplicate ID rejected.
        assert!(ModOrderConfig::parse(r#"{"format":"specula.mods_order.v1","extra":1}"#).is_err());
        assert!(ModOrderConfig::parse(r#"{"format":"specula.mods_order.v1","priority":["a","a"]}"#).is_err());
        assert!(ModOrderConfig::parse(r#"{"format":"wrong","priority":[]}"#).is_err());
    }

    #[test]
    fn resolve_load_order_filters_policy_api_config_and_duplicates() {
        let mut v2 = data_mod("future_mod");
        v2.mod_api_version = 2;

        let manifests = vec![
            data_mod("ok_data"),
            wasm_mod("ok_wasm"),
            native_mod("blocked_native"),
            v2,
            data_mod("dup_mod"),
            data_mod("dup_mod"),
            data_mod("turned_off"),
        ];
        let order = ModOrderConfig {
            enabled: Some(vec![
                "ok_data".into(),
                "ok_wasm".into(),
                "blocked_native".into(),
                "future_mod".into(),
                "dup_mod".into(),
            ]),
            priority: vec![],
        };
        let policy = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let plan = resolve_load_order(&manifests, Some(&order), &policy);
        let active_ids: Vec<&str> = plan.active.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(active_ids, vec!["ok_data", "ok_wasm"]);

        let rej_map: BTreeMap<&str, &str> = plan
            .rejected
            .iter()
            .map(|r| (r.id.as_str(), r.code))
            .collect();
        assert_eq!(rej_map.get("blocked_native"), Some(&REJ_NATIVE_CODE_MODS_DISABLED));
        assert_eq!(rej_map.get("future_mod"), Some(&REJ_API_MISMATCH));
        assert_eq!(rej_map.get("dup_mod"), Some(&REJ_DUPLICATE_ID));
        assert_eq!(rej_map.get("turned_off"), Some(&REJ_DISABLED_BY_CONFIG));

        // Disabled game policy rejects everything with mods_disabled (except duplicates/invalid).
        let disabled_plan = resolve_load_order(&[data_mod("a"), wasm_mod("b")], None, &ModPolicy::default());
        assert!(disabled_plan.active.is_empty());
        assert!(disabled_plan.rejected.iter().all(|r| r.code == REJ_MODS_DISABLED));

        // Data-only policy rejects both wasm and native with code_mods_disabled.
        let data_only = ModPolicy { enabled: true, ..ModPolicy::default() };
        let data_plan = resolve_load_order(&[data_mod("a"), wasm_mod("b"), native_mod("c")], None, &data_only);
        assert_eq!(data_plan.active.len(), 1);
        assert_eq!(data_plan.rejected.len(), 2);
        assert!(data_plan.rejected.iter().all(|r| r.code == REJ_CODE_MODS_DISABLED));
    }

    #[test]
    fn resolve_load_order_handles_bidirectional_conflicts_and_cascading_deps() {
        // `alpha` does not list `beta`, but `beta` lists `conflicts: ["alpha"]` (bidirectional).
        // `gamma` depends on `alpha`; with priority `["beta", "alpha"]`, `beta` wins,
        // `alpha` is rejected (`conflict`), and `gamma` cascades to `missing_dependency`.
        let alpha = data_mod("alpha");
        let mut beta = data_mod("beta");
        beta.conflicts = vec!["alpha".to_owned()];
        let mut gamma = data_mod("gamma");
        gamma.depends = vec!["alpha".to_owned()];
        let delta = data_mod("delta");

        let order = ModOrderConfig {
            enabled: None,
            priority: vec!["beta".to_owned(), "alpha".to_owned()],
        };
        let plan = resolve_load_order(&[gamma.clone(), beta.clone(), delta.clone(), alpha.clone()], Some(&order), &policy_all());
        let active_ids: Vec<&str> = plan.active.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(active_ids, vec!["beta", "delta"]);

        let rej: BTreeMap<&str, &str> = plan.rejected.iter().map(|r| (r.id.as_str(), r.code)).collect();
        assert_eq!(rej.get("alpha"), Some(&REJ_CONFLICT));
        assert_eq!(rej.get("gamma"), Some(&REJ_MISSING_DEPENDENCY));

        // Without priority config, lexicographically earlier id (`alpha`) wins over `beta`,
        // so `alpha` loads before `gamma`, and `beta` is rejected with `conflict`.
        let no_order = resolve_load_order(&[gamma, beta, delta, alpha], None, &policy_all());
        let active_ids2: Vec<&str> = no_order.active.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(active_ids2, vec!["alpha", "delta", "gamma"]);
        assert_eq!(no_order.rejected.len(), 1);
        assert_eq!(no_order.rejected[0].id, "beta");
        assert_eq!(no_order.rejected[0].code, REJ_CONFLICT);
    }

    #[test]
    fn resolve_load_order_quarantines_cycles_while_loading_independent_acyclic_mods() {
        let mut cyc_a = data_mod("cyc_a");
        cyc_a.depends = vec!["cyc_b".to_owned()];
        let mut cyc_b = data_mod("cyc_b");
        cyc_b.depends = vec!["cyc_a".to_owned()];
        let mut downstream = data_mod("downstream");
        downstream.depends = vec!["cyc_a".to_owned()];

        let core = data_mod("core");
        let mut addon = data_mod("addon");
        addon.depends = vec!["core".to_owned()];
        let solo = data_mod("solo");

        let order = ModOrderConfig {
            enabled: None,
            priority: vec!["solo".to_owned(), "addon".to_owned(), "core".to_owned()],
        };
        let input_a = vec![
            downstream.clone(),
            addon.clone(),
            cyc_b.clone(),
            solo.clone(),
            core.clone(),
            cyc_a.clone(),
        ];
        let input_b = vec![cyc_a, core, solo, cyc_b, addon, downstream];

        let plan_a = resolve_load_order(&input_a, Some(&order), &policy_all());
        let plan_b = resolve_load_order(&input_b, Some(&order), &policy_all());
        assert_eq!(plan_a, plan_b, "load order must be invariant to input slice permutation");

        let active_ids: Vec<&str> = plan_a.active.iter().map(|m| m.id.as_str()).collect();
        // `solo` (rank 0) runs first; `core` (rank 2) must precede `addon` (rank 1).
        assert_eq!(active_ids, vec!["solo", "core", "addon"]);

        let rej: BTreeMap<&str, &str> = plan_a.rejected.iter().map(|r| (r.id.as_str(), r.code)).collect();
        assert_eq!(rej.get("cyc_a"), Some(&REJ_DEPENDENCY_CYCLE));
        assert_eq!(rej.get("cyc_b"), Some(&REJ_DEPENDENCY_CYCLE));
        assert_eq!(rej.get("downstream"), Some(&REJ_MISSING_DEPENDENCY));
    }

    #[test]
    fn pack_mod_dir_and_inspect_mod_pack_round_trip_and_guards() {
        let tmp = TempDir::new("pack_inspect");
        let mod_dir = tmp.0.join("frost_mod");
        fs::create_dir_all(mod_dir.join("code")).unwrap();
        fs::create_dir_all(mod_dir.join("recipes")).unwrap();

        let manifest = wasm_mod("frost_mod");
        fs::write(mod_dir.join("mod.json"), manifest.to_json().to_pretty()).unwrap();
        fs::write(mod_dir.join("code/mod.wasm"), b"\0asm\x01\0\0\0").unwrap();
        fs::write(mod_dir.join("recipes/ice.json"), r#"{"name":"ice"}"#).unwrap();

        let spak = tmp.0.join("frost_mod.spak");
        let (packed_manifest, stats) = pack_mod_dir(&mod_dir, &spak).unwrap();
        assert_eq!(packed_manifest, manifest);
        assert_eq!(stats.put_count, 3);

        let inspected = inspect_mod_pack(&spak).unwrap();
        assert_eq!(inspected, manifest);

        // Missing entry file for wasm mod must fail pack_mod_dir.
        fs::remove_file(mod_dir.join("code/mod.wasm")).unwrap();
        let err = pack_mod_dir(&mod_dir, &tmp.0.join("broken.spak")).unwrap_err();
        assert_eq!(err.code(), "not_found");

        // Archive containing wasm mod.json without entry must fail inspect_mod_pack.
        let mut pb = PackBuilder::new();
        pb.add_bytes("mod.json", manifest.to_json().to_pretty().into_bytes()).unwrap();
        let bad_spak = tmp.0.join("no_entry.spak");
        pb.write_file(&bad_spak).unwrap();
        assert_eq!(inspect_mod_pack(&bad_spak).unwrap_err().code(), "not_found");

        // Writing output .spak inside source mod_dir (including under a non-existent subdir) is refused.
        fs::write(mod_dir.join("code/mod.wasm"), b"\0asm\x01\0\0\0").unwrap();
        assert_eq!(
            pack_mod_dir(&mod_dir, &mod_dir.join("self.spak")).unwrap_err().code(),
            "invalid_path"
        );
        let nested_out = mod_dir.join("new_sub/nested/self.spak");
        assert_eq!(
            pack_mod_dir(&mod_dir, &nested_out).unwrap_err().code(),
            "invalid_path"
        );
        assert!(!mod_dir.join("new_sub").exists(), "refused nested output must not create subdir");

        // Oversized mod.json inside a .spak is rejected before inflating.
        let mut big_pb = PackBuilder::new();
        big_pb
            .add_bytes("mod.json", vec![b' '; MAX_MOD_MANIFEST_BYTES + 1])
            .unwrap();
        let big_spak = tmp.0.join("oversized.spak");
        big_pb.write_file(&big_spak).unwrap();
        assert_eq!(inspect_mod_pack(&big_spak).unwrap_err().code(), "entry_too_large");
    }

    #[test]
    fn broken_or_invalid_mods_do_not_block_healthy_peers_and_mount_into_pack_stack() {
        use crate::vfs::{AssetSource, PackOrigin, PackStack};

        // A mod with a missing dependency declares a conflict against `healthy`, plus a hand-built
        // invalid manifest sits beside them: `healthy` must still load cleanly.
        let mut broken_conflict = data_mod("broken_high");
        broken_conflict.depends = vec!["nonexistent".to_owned()];
        broken_conflict.conflicts = vec!["healthy".to_owned()];

        let mut hand_invalid = data_mod("bad_struct");
        hand_invalid.format = "wrong.format".to_owned();

        let healthy = data_mod("healthy");
        let order = ModOrderConfig {
            enabled: None,
            priority: vec!["broken_high".to_owned(), "healthy".to_owned()],
        };
        let plan = resolve_load_order(&[broken_conflict, hand_invalid, healthy], Some(&order), &policy_all());
        assert_eq!(plan.active.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["healthy"]);
        let rej: BTreeMap<&str, &str> = plan.rejected.iter().map(|r| (r.id.as_str(), r.code)).collect();
        assert_eq!(rej.get("broken_high"), Some(&REJ_MISSING_DEPENDENCY));
        assert_eq!(rej.get("bad_struct"), Some(&REJ_INVALID_MANIFEST));

        // End-to-end: pack two data mods touching the same asset, resolve load order, mount into
        // PackStack as PackOrigin::Mod, and verify override + PackStack::mod_conflicts().
        let tmp = TempDir::new("stack_e2e");
        let dir_a = tmp.0.join("mod_a");
        let dir_b = tmp.0.join("mod_b");
        fs::create_dir_all(dir_a.join("strings")).unwrap();
        fs::create_dir_all(dir_b.join("strings")).unwrap();

        let mod_a = data_mod("mod_a");
        let mut mod_b = data_mod("mod_b");
        mod_b.depends = vec!["mod_a".to_owned()];
        fs::write(dir_a.join("mod.json"), mod_a.to_json().to_pretty()).unwrap();
        fs::write(dir_a.join("strings/en.json"), r#"{"title":"From A"}"#).unwrap();
        fs::write(dir_b.join("mod.json"), mod_b.to_json().to_pretty()).unwrap();
        fs::write(dir_b.join("strings/en.json"), r#"{"title":"From B"}"#).unwrap();

        let spak_a = tmp.0.join("mod_a.spak");
        let spak_b = tmp.0.join("mod_b.spak");
        let (ma, _) = pack_mod_dir(&dir_a, &spak_a).unwrap();
        let (mb, _) = pack_mod_dir(&dir_b, &spak_b).unwrap();

        let resolved = resolve_load_order(&[mb, ma], None, &ModPolicy { enabled: true, ..ModPolicy::default() });
        assert_eq!(resolved.active.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["mod_a", "mod_b"]);

        let mut stack = PackStack::new();
        for m in &resolved.active {
            let spak = if m.id == "mod_a" { &spak_a } else { &spak_b };
            stack.push(PackOrigin::Mod(m.id.clone()), PackReader::open(spak).unwrap());
        }
        assert_eq!(stack.read_text("strings/en.json").unwrap(), r#"{"title":"From B"}"#);
        assert_eq!(stack.origin_of("strings/en.json"), Some(PackOrigin::Mod("mod_b".to_owned())));
        assert!(!stack.exists(MOD_MANIFEST_PATH), "mod.json must never enter active PackStack VFS");
        let conflicts = stack.mod_conflicts();
        assert_eq!(conflicts.len(), 1, "mod.json must not create spurious conflict: {conflicts:?}");
        assert_eq!(conflicts[0].path, "strings/en.json");
        assert_eq!(conflicts[0].mods, vec!["mod_a", "mod_b"]);
        assert_eq!(conflicts[0].winner, Some(PackOrigin::Mod("mod_b".to_owned())));

        // Case-variant MOD.JSON inside PackOrigin::Mod(_) layers is also filtered out of VFS/conflicts.
        let mut pb_upper_a = PackBuilder::new();
        pb_upper_a.add_bytes("MOD.JSON", b"{}".to_vec()).unwrap();
        pb_upper_a.add_bytes("data/a.txt", b"a".to_vec()).unwrap();
        let mut pb_upper_b = PackBuilder::new();
        pb_upper_b.add_bytes("MOD.JSON", b"{}".to_vec()).unwrap();
        pb_upper_b.add_bytes("data/b.txt", b"b".to_vec()).unwrap();
        let mut case_stack = PackStack::new();
        case_stack.push(
            PackOrigin::Mod("upper_a".into()),
            PackReader::from_bytes(pb_upper_a.build_bytes().unwrap().0).unwrap(),
        );
        case_stack.push(
            PackOrigin::Mod("upper_b".into()),
            PackReader::from_bytes(pb_upper_b.build_bytes().unwrap().0).unwrap(),
        );
        assert!(!case_stack.exists("MOD.JSON"));
        assert!(case_stack.history_of("MOD.JSON").is_empty());
        assert!(case_stack.overrides().is_empty());
        assert!(case_stack.mod_conflicts().is_empty());
    }
}
