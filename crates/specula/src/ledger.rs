//! Compaction-proof Look Ledger store and MCP tool handlers
//! (docs/design/LIVING_CHARACTERS_FOUNDATIONS.md §1.2).
//!
//! - **Operator-configured root:** `--look-ledger DIR` resolves to `<DIR>/<project_slug>-<8hex>/`
//!   so multiple projects share an external drive with zero ID collisions; when omitted, defaults
//!   to gitignored `<project>/.specula/look_ledger`. MCP tool arguments NEVER accept host paths.
//! - **Crash-safe & disk-book compliant:** every write goes through `DiskBook::write_atomic`
//!   under [`Category::LookLedger`] (default `2048 MiB`, never silently auto-pruned; refuses full
//!   writes with structured `limit` error suggesting `ledger_purge`), writing `entries/look_NNNNN.png`,
//!   `entries/look_NNNNN.json`, and `index.json` LAST. Every delete goes through
//!   `disk::remove_file_inside` + `DiskBook::wrote`.
//! - **Caller/worker-thread only:** never called from the engine thread (`engine_thread_guard`
//!   compliant). Content digests use OS SHA-256 (`specula_sys::digest::sha256`; AGENTS rule 12).

use crate::authority::Authority;
use crate::disk::{self, Category, DiskBook, DiskError, Need};
use crate::remote_hygiene::ArtifactRegistry;
use specula_core::{base64, Json};
use specula_gustus::ledger::{self as core_ledger, LookSlots, LookSource, MixMode, MixRequest, SlotName, MAX_MIX_SOURCES};
use specula_protocol::{Content, ToolDef, ToolOutput};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Schema identifier for `index.json`.
pub const INDEX_SCHEMA: &str = "specula.look_ledger_index.v1";
/// Schema identifier for `entries/look_<nnnnn>.json`.
pub const ENTRY_SCHEMA: &str = "specula.look_ledger_entry.v1";
/// Maximum entries returned by a single `ledger_list` call.
pub const MAX_LIST_LIMIT: usize = 64;
/// Default page size for `ledger_list`.
pub const DEFAULT_LIST_LIMIT: usize = 20;
/// Strict ceiling on serialized `agent_hello` `look_ledger` summary length (characters).
pub const MAX_HELLO_SUMMARY_CHARS: usize = 600;
/// Maximum entry JSON file size read from disk (2 MiB).
pub const MAX_ENTRY_JSON_BYTES: usize = 2 * 1024 * 1024;
/// Maximum index file size read from disk (16 MiB).
pub const MAX_INDEX_JSON_BYTES: usize = 16 * 1024 * 1024;
/// Maximum PNG attachment size read/returned by `ledger_get` (8 MiB, matching `MAX_BYTES_PER_OWNER`).
pub const MAX_PNG_BYTES: usize = 8 * 1024 * 1024;
/// Maximum tags on one ledger entry.
pub const MAX_TAGS: usize = 16;
/// Maximum characters per tag.
pub const MAX_TAG_CHARS: usize = 32;
/// Maximum characters in a ledger entry note.
pub const MAX_NOTE_CHARS: usize = 512;
/// Minimum sources required for `ledger_mix` via MCP tool.
pub const MIN_MIX_SOURCES: usize = 2;
/// Maximum keys accepted in `ledger_mix` map arguments (`weights`, `slot_weights`, `picks`).
pub const MAX_MIX_MAP_KEYS: usize = 32;
/// Maximum pinned entries allowed per non-lead agent (prevents purge-blocking pin floods).
pub const MAX_PINS_PER_AGENT: usize = 32;

/// MCP tool names owned by the Look Ledger.
pub const TOOL_NAMES: [&str; 5] = [
    "ledger_list",
    "ledger_get",
    "ledger_pin",
    "ledger_mix",
    "ledger_purge",
];

/// Returns `true` for ledger tools that write or remove disk state (for `ratelimit::is_disk_write_call`).
pub fn is_disk_write_tool(name: &str) -> bool {
    matches!(name, "ledger_pin" | "ledger_mix" | "ledger_purge")
}

/// Structured Look Ledger error with machine-readable code and optional details.
#[derive(Clone, Debug, PartialEq)]
pub struct LedgerError {
    pub code: &'static str,
    pub message: String,
    pub detail: Vec<(&'static str, Json)>,
}

impl LedgerError {
    pub fn new(code: &'static str, message: impl Into<String>) -> LedgerError {
        LedgerError { code, message: message.into(), detail: Vec::new() }
    }

    pub fn with(mut self, key: &'static str, val: Json) -> LedgerError {
        self.detail.push((key, val));
        self
    }

    pub fn from_disk(e: DiskError) -> LedgerError {
        LedgerError { code: e.code, message: e.message, detail: e.detail }
    }

    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("error", Json::from(self.code)),
            ("message", Json::from(self.message.as_str())),
        ];
        fields.extend(self.detail.iter().cloned());
        Json::obj(fields)
    }

    pub fn to_tool_output(&self) -> ToolOutput {
        ToolOutput::error(self.to_json().to_string())
    }
}

impl std::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for LedgerError {}

/// Operator launch configuration for the Look Ledger root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerConfig {
    /// Launch-only `--look-ledger DIR` override (never accepted from MCP tool arguments).
    pub override_dir: Option<PathBuf>,
    /// Project root directory (used to compute `<project>/.specula/look_ledger` or the namespace slug).
    pub project_root: PathBuf,
    /// Optional human/project slug override (defaults to `project_root`'s folder name).
    pub project_name: Option<String>,
}

fn absolutize_path(path: &Path) -> Result<PathBuf, LedgerError> {
    if path.is_absolute() {
        return Ok(disk::canonical(path));
    }
    let abs = std::path::absolute(path).or_else(|_| std::env::current_dir().map(|cwd| cwd.join(path))).map_err(|e| {
        LedgerError::new(
            "invalid_path",
            format!("could not resolve relative Look Ledger path '{}': {e}", path.display()),
        )
    })?;
    Ok(disk::canonical(&abs))
}

impl LedgerConfig {
    /// Resolves the physical directory for this project's Look Ledger:
    /// - When `override_dir` (`--look-ledger DIR`) is set: `<DIR>/<project_slug>-<8hex>/`.
    /// - When omitted: `<project>/.specula/look_ledger`.
    ///
    /// Relative paths are always resolved against `std::env::current_dir()` and canonicalized
    /// before computing the project slug directory so `DiskBook` registers an absolute root.
    pub fn resolve_root(&self) -> Result<PathBuf, LedgerError> {
        let proj = absolutize_path(&self.project_root)?;
        match &self.override_dir {
            Some(dir) => {
                let base_dir = absolutize_path(dir)?;
                let raw_name = self
                    .project_name
                    .as_deref()
                    .or_else(|| proj.file_name().and_then(|n| n.to_str()))
                    .unwrap_or("project");
                let slug = canonical_slug(raw_name);
                let canon_key = proj.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
                let digest = sha256_hex(canon_key.as_bytes())?;
                let short = &digest[..8];
                Ok(base_dir.join(format!("{slug}-{short}")))
            }
            None => Ok(proj.join(".specula").join("look_ledger")),
        }
    }
}

fn canonical_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in raw.chars() {
        let lc = c.to_ascii_lowercase();
        if lc.is_ascii_alphanumeric() || lc == '_' {
            out.push(lc);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() { "project".into() } else { trimmed }
}

/// Computes lowercase OS SHA-256 hex digest via `specula_sys::digest::sha256` (AGENTS rule 12).
pub fn sha256_hex(bytes: &[u8]) -> Result<String, LedgerError> {
    let d = specula_sys::digest::sha256(bytes)
        .map_err(|e| LedgerError::new("digest_error", format!("OS SHA-256 failed: {e}")))?;
    Ok(specula_sys::digest::hex(&d))
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Canonical deduplication key `(recipe_sha256, params_hash, style_sha256, stage_hash)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedupKey {
    pub recipe_sha256: String,
    pub params_hash: String,
    pub style_sha256: String,
    pub stage_hash: String,
}

impl DedupKey {
    pub fn compute(
        recipe_json: &Json,
        params_json: Option<&Json>,
        style_bytes: Option<&[u8]>,
        stage_json: Option<&Json>,
    ) -> Result<DedupKey, LedgerError> {
        let recipe_c = canonical_json_string(recipe_json);
        let params_c = params_json.map(canonical_json_string).unwrap_or_default();
        let stage_c = stage_json.map(canonical_json_string).unwrap_or_default();
        Ok(DedupKey {
            recipe_sha256: sha256_hex(recipe_c.as_bytes())?,
            params_hash: sha256_hex(params_c.as_bytes())?,
            style_sha256: sha256_hex(style_bytes.unwrap_or(&[]))?,
            stage_hash: sha256_hex(stage_c.as_bytes())?,
        })
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("recipe_sha256", Json::from(self.recipe_sha256.as_str())),
            ("params_hash", Json::from(self.params_hash.as_str())),
            ("style_sha256", Json::from(self.style_sha256.as_str())),
            ("stage_hash", Json::from(self.stage_hash.as_str())),
        ])
    }

    pub fn from_json(j: &Json) -> Option<DedupKey> {
        Some(DedupKey {
            recipe_sha256: j.get("recipe_sha256")?.as_str()?.to_owned(),
            params_hash: j.get("params_hash")?.as_str()?.to_owned(),
            style_sha256: j.get("style_sha256")?.as_str()?.to_owned(),
            stage_hash: j.get("stage_hash")?.as_str()?.to_owned(),
        })
    }
}

/// Deterministic sorted-key JSON canonicalization so equivalent objects hash identically.
fn canonical_json_string(j: &Json) -> String {
    canonicalize_json(j).to_string()
}

fn canonicalize_json(j: &Json) -> Json {
    match j {
        Json::Obj(pairs) => {
            let mut sorted: BTreeMap<String, Json> = BTreeMap::new();
            for (k, v) in pairs {
                sorted.insert(k.clone(), canonicalize_json(v));
            }
            Json::obj(sorted)
        }
        Json::Arr(items) => Json::Arr(items.iter().map(canonicalize_json).collect()),
        other => other.clone(),
    }
}

/// Lightweight entry summary stored in `index.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexEntry {
    pub id: String,
    pub seq: u64,
    pub created_unix: u64,
    pub subject: String,
    pub source_tool: String,
    pub by: String,
    pub dna_id: Option<String>,
    pub pinned: bool,
    pub pinned_by: Option<String>,
    pub pinned_authority: Option<Authority>,
    pub tags: Vec<String>,
    pub note: Option<String>,
    pub dedup: DedupKey,
    pub has_png: bool,
    pub png_bytes: u64,
    pub json_bytes: u64,
}

impl IndexEntry {
    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("id", Json::from(self.id.as_str())),
            ("seq", Json::from(self.seq)),
            ("created_unix", Json::from(self.created_unix)),
            ("subject", Json::from(self.subject.as_str())),
            ("source_tool", Json::from(self.source_tool.as_str())),
            ("by", Json::from(self.by.as_str())),
            ("pinned", Json::Bool(self.pinned)),
            ("tags", Json::arr(self.tags.iter().map(|t| Json::from(t.as_str())))),
            ("dedup", self.dedup.to_json()),
            ("has_png", Json::Bool(self.has_png)),
            ("png_bytes", Json::from(self.png_bytes)),
            ("json_bytes", Json::from(self.json_bytes)),
        ];
        if let Some(pb) = &self.pinned_by {
            f.push(("pinned_by", Json::from(pb.as_str())));
        }
        if let Some(pa) = self.pinned_authority {
            f.push(("pinned_authority", Json::from(pa.name())));
        }
        if let Some(d) = &self.dna_id {
            f.push(("dna_id", Json::from(d.as_str())));
        }
        if let Some(n) = &self.note {
            f.push(("note", Json::from(n.as_str())));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Option<IndexEntry> {
        let tags = j
            .get("tags")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        Some(IndexEntry {
            id: j.get("id")?.as_str()?.to_owned(),
            seq: j.get("seq")?.as_u64()?,
            created_unix: j.get("created_unix")?.as_u64()?,
            subject: j.get("subject")?.as_str()?.to_owned(),
            source_tool: j.get("source_tool")?.as_str()?.to_owned(),
            by: j.get("by")?.as_str()?.to_owned(),
            dna_id: j.get("dna_id").and_then(Json::as_str).map(str::to_owned),
            pinned: j.get("pinned").and_then(Json::as_bool).unwrap_or(false),
            pinned_by: j.get("pinned_by").and_then(Json::as_str).map(str::to_owned),
            pinned_authority: j.get("pinned_authority").and_then(Json::as_str).and_then(Authority::parse),
            tags,
            note: j.get("note").and_then(Json::as_str).map(str::to_owned),
            dedup: DedupKey::from_json(j.get("dedup")?)?,
            has_png: j.get("has_png").and_then(Json::as_bool).unwrap_or(false),
            png_bytes: j.get("png_bytes").and_then(Json::as_u64).unwrap_or(0),
            json_bytes: j.get("json_bytes").and_then(Json::as_u64).unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, Default)]
struct LedgerIndex {
    next_seq: u64,
    entries: Vec<IndexEntry>,
}

impl LedgerIndex {
    fn to_json(&self) -> Json {
        Json::obj([
            ("schema", Json::from(INDEX_SCHEMA)),
            ("next_seq", Json::from(self.next_seq.max(1))),
            ("entries", Json::arr(self.entries.iter().map(IndexEntry::to_json))),
        ])
    }

    fn from_json(j: &Json) -> Result<LedgerIndex, LedgerError> {
        let next_seq = j.get("next_seq").and_then(Json::as_u64).unwrap_or(1).max(1);
        let entries = j
            .get("entries")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(IndexEntry::from_json).collect())
            .unwrap_or_default();
        Ok(LedgerIndex { next_seq, entries })
    }
}

/// Full entry stored in `entries/look_<nnnnn>.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct LedgerEntry {
    pub id: String,
    pub seq: u64,
    pub created_unix: u64,
    pub subject: String,
    pub source_tool: String,
    pub by: String,
    pub updated_by: Option<String>,
    pub dna_id: Option<String>,
    pub pinned: bool,
    pub pinned_by: Option<String>,
    pub pinned_authority: Option<Authority>,
    pub tags: Vec<String>,
    pub note: Option<String>,
    pub dedup: DedupKey,
    pub recipe_json: Json,
    pub slots: LookSlots,
    pub params: Option<Json>,
    pub has_png: bool,
    pub png_bytes: u64,
    pub parent_ids: Vec<String>,
}

impl LedgerEntry {
    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("schema", Json::from(ENTRY_SCHEMA)),
            ("id", Json::from(self.id.as_str())),
            ("seq", Json::from(self.seq)),
            ("created_unix", Json::from(self.created_unix)),
            ("subject", Json::from(self.subject.as_str())),
            ("source_tool", Json::from(self.source_tool.as_str())),
            ("by", Json::from(self.by.as_str())),
            ("pinned", Json::Bool(self.pinned)),
            ("tags", Json::arr(self.tags.iter().map(|t| Json::from(t.as_str())))),
            ("dedup", self.dedup.to_json()),
            ("recipe", self.recipe_json.clone()),
            ("slots", self.slots.to_json()),
            ("has_png", Json::Bool(self.has_png)),
            ("png_bytes", Json::from(self.png_bytes)),
        ];
        if let Some(u) = &self.updated_by {
            f.push(("updated_by", Json::from(u.as_str())));
        }
        if let Some(pb) = &self.pinned_by {
            f.push(("pinned_by", Json::from(pb.as_str())));
        }
        if let Some(pa) = self.pinned_authority {
            f.push(("pinned_authority", Json::from(pa.name())));
        }
        if let Some(d) = &self.dna_id {
            f.push(("dna_id", Json::from(d.as_str())));
        }
        if let Some(n) = &self.note {
            f.push(("note", Json::from(n.as_str())));
        }
        if let Some(p) = &self.params {
            f.push(("params", p.clone()));
        }
        if !self.parent_ids.is_empty() {
            f.push(("parent_ids", Json::arr(self.parent_ids.iter().map(|p| Json::from(p.as_str())))));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<LedgerEntry, LedgerError> {
        let bad = |f: &str| LedgerError::new("corrupt_entry", format!("ledger entry missing field '{f}'"));
        let id = j.get("id").and_then(Json::as_str).ok_or_else(|| bad("id"))?.to_owned();
        let seq = j.get("seq").and_then(Json::as_u64).ok_or_else(|| bad("seq"))?;
        let created_unix = j.get("created_unix").and_then(Json::as_u64).unwrap_or(0);
        let subject = j.get("subject").and_then(Json::as_str).unwrap_or("unknown").to_owned();
        let source_tool = j.get("source_tool").and_then(Json::as_str).unwrap_or("unknown").to_owned();
        let by = j.get("by").and_then(Json::as_str).unwrap_or("agent").to_owned();
        let updated_by = j.get("updated_by").and_then(Json::as_str).map(str::to_owned);
        let dna_id = j.get("dna_id").and_then(Json::as_str).map(str::to_owned);
        let pinned = j.get("pinned").and_then(Json::as_bool).unwrap_or(false);
        let pinned_by = j.get("pinned_by").and_then(Json::as_str).map(str::to_owned);
        let pinned_authority = j.get("pinned_authority").and_then(Json::as_str).and_then(Authority::parse);
        let tags = j
            .get("tags")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let note = j.get("note").and_then(Json::as_str).map(str::to_owned);
        let dedup = j.get("dedup").and_then(DedupKey::from_json).ok_or_else(|| bad("dedup"))?;
        let recipe_json = j.get("recipe").cloned().ok_or_else(|| bad("recipe"))?;
        let slots = match j.get("slots") {
            Some(s) => LookSlots::from_json(s).map_err(|e| LedgerError::new("corrupt_entry", e.to_string()))?,
            None => core_ledger::extract_slots(&recipe_json).map_err(|e| LedgerError::new("corrupt_entry", e.to_string()))?,
        };
        let params = j.get("params").cloned();
        let has_png = j.get("has_png").and_then(Json::as_bool).unwrap_or(false);
        let png_bytes = j.get("png_bytes").and_then(Json::as_u64).unwrap_or(0);
        let parent_ids = j
            .get("parent_ids")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        Ok(LedgerEntry {
            id,
            seq,
            created_unix,
            subject,
            source_tool,
            by,
            updated_by,
            dna_id,
            pinned,
            pinned_by,
            pinned_authority,
            tags,
            note,
            dedup,
            recipe_json,
            slots,
            params,
            has_png,
            png_bytes,
            parent_ids,
        })
    }

    /// Public metadata JSON returned by `ledger_get` (never exposes host paths).
    pub fn metadata_json(&self, include_recipe: bool) -> Json {
        let mut f = vec![
            ("id", Json::from(self.id.as_str())),
            ("seq", Json::from(self.seq)),
            ("created_unix", Json::from(self.created_unix)),
            ("subject", Json::from(self.subject.as_str())),
            ("source_tool", Json::from(self.source_tool.as_str())),
            ("by", Json::from(self.by.as_str())),
            ("pinned", Json::Bool(self.pinned)),
            ("tags", Json::arr(self.tags.iter().map(|t| Json::from(t.as_str())))),
            ("dedup", self.dedup.to_json()),
            ("slots", self.slots.to_json()),
            ("has_png", Json::Bool(self.has_png)),
            ("png_bytes", Json::from(self.png_bytes)),
        ];
        if let Some(u) = &self.updated_by {
            f.push(("updated_by", Json::from(u.as_str())));
        }
        if let Some(pb) = &self.pinned_by {
            f.push(("pinned_by", Json::from(pb.as_str())));
        }
        if let Some(pa) = self.pinned_authority {
            f.push(("pinned_authority", Json::from(pa.name())));
        }
        if let Some(d) = &self.dna_id {
            f.push(("dna_id", Json::from(d.as_str())));
        }
        if let Some(n) = &self.note {
            f.push(("note", Json::from(n.as_str())));
        }
        if !self.parent_ids.is_empty() {
            f.push(("parent_ids", Json::arr(self.parent_ids.iter().map(|p| Json::from(p.as_str())))));
        }
        if include_recipe {
            f.push(("recipe", self.recipe_json.clone()));
        }
        Json::obj(f)
    }
}

/// Request passed to [`LedgerStore::record_entry`] by `studio_sheet`/`studio_check`/`studio_stage`/`taste_decide`.
#[derive(Clone, Debug)]
pub struct RecordRequest {
    /// Pass `Some("off")` to opt out of Look Ledger auto-save.
    pub ledger_mode: Option<String>,
    pub subject: String,
    pub source_tool: String,
    pub by: String,
    pub dna_id: Option<String>,
    pub recipe_json: Json,
    pub params_json: Option<Json>,
    pub style_bytes: Option<Vec<u8>>,
    pub stage_json: Option<Json>,
    pub png_bytes: Option<Vec<u8>>,
    pub tags: Vec<String>,
    pub note: Option<String>,
    pub pinned: bool,
    pub parent_ids: Vec<String>,
}

/// Outcome of [`LedgerStore::record_entry`].
#[derive(Clone, Debug, PartialEq)]
pub enum RecordOutcome {
    /// Caller explicitly passed `ledger: "off"`.
    Skipped,
    /// Identical `(recipe_sha256, params_hash, style_sha256, stage_hash)` already exists.
    Deduplicated { id: String, seq: u64 },
    /// New entry written atomically to the Look Ledger.
    Recorded { id: String, seq: u64, bytes: u64 },
}

/// Output of [`LedgerStore::ledger_get`].
#[derive(Clone, Debug)]
pub struct LedgerGetOutput {
    pub metadata: Json,
    pub png_bytes: Option<Vec<u8>>,
    pub image_artifact_handle: Option<String>,
    /// Bytes inserted into `ArtifactRegistry` for remote sessions (charged to `disk_quota_mb`).
    pub image_artifact_bytes: u64,
}

impl LedgerGetOutput {
    pub fn to_tool_output(&self) -> ToolOutput {
        let mut meta = self.metadata.clone();
        if let Some(h) = &self.image_artifact_handle {
            meta.set("image_artifact_handle", Json::from(h.as_str()));
        }
        let mut content = Vec::new();
        if let Some(png) = &self.png_bytes {
            content.push(Content::Image {
                mime_type: "image/png".into(),
                data_base64: base64::encode(png),
            });
        }
        content.push(Content::Text(meta.to_string()));
        ToolOutput { content, is_error: false }
    }
}

/// Optional project-file write payload returned by [`LedgerStore::ledger_mix`] so the engine can
/// commit it atomically through `write_policy::Rule::Project`.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitPayload {
    pub path: String,
    pub content: String,
    pub expect_version: Option<u64>,
    pub write_policy_rule: &'static str,
}

/// Output of [`LedgerStore::ledger_mix`].
#[derive(Clone, Debug, PartialEq)]
pub struct LedgerMixOutput {
    pub recipe_json: Json,
    pub slots: LookSlots,
    pub normalized_weights: BTreeMap<String, f64>,
    pub primary_id: String,
    pub dna_id: Option<String>,
    pub dna_broken: bool,
    pub clamps_applied: Vec<String>,
    pub commit_payload: Option<CommitPayload>,
    pub recorded_id: Option<String>,
}

impl LedgerMixOutput {
    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("primary", Json::from(self.primary_id.as_str())),
            ("normalized_weights", Json::obj(self.normalized_weights.iter().map(|(k, v)| (k.clone(), Json::from((*v * 10_000.0).round() / 10_000.0))))),
            ("dna_broken", Json::Bool(self.dna_broken)),
            ("clamps_applied", Json::arr(self.clamps_applied.iter().map(|c| Json::from(c.as_str())))),
            ("slots", self.slots.to_json()),
            ("recipe", self.recipe_json.clone()),
        ];
        if let Some(d) = &self.dna_id {
            f.push(("dna_id", Json::from(d.as_str())));
        }
        if let Some(r) = &self.recorded_id {
            f.push(("recorded_id", Json::from(r.as_str())));
        }
        if let Some(c) = &self.commit_payload {
            f.push((
                "commit",
                Json::obj([
                    ("path", Json::from(c.path.as_str())),
                    ("write_policy_rule", Json::from(c.write_policy_rule)),
                    ("bytes", Json::from(c.content.len())),
                ]),
            ));
        }
        Json::obj(f)
    }
}

#[derive(Clone)]
enum BookRef {
    Global,
    Local(Arc<DiskBook>),
}

impl BookRef {
    fn get(&self) -> &DiskBook {
        match self {
            BookRef::Global => disk::book(),
            BookRef::Local(b) => b.as_ref(),
        }
    }
}

/// Thread-safe, caller/worker-thread Look Ledger store.
#[derive(Clone)]
pub struct LedgerStore {
    root: PathBuf,
    book: BookRef,
    io_lock: Arc<Mutex<()>>,
}

impl LedgerStore {
    /// Opens or initializes a Look Ledger backed by the global `disk::book()`.
    pub fn open(cfg: &LedgerConfig) -> Result<LedgerStore, LedgerError> {
        let root = cfg.resolve_root()?;
        disk::book().add_root(Category::LookLedger, root.clone());
        Ok(LedgerStore { root, book: BookRef::Global, io_lock: Arc::new(Mutex::new(())) })
    }

    /// Opens a Look Ledger backed by an explicit [`DiskBook`] (for isolated tests).
    pub fn open_with_book(cfg: &LedgerConfig, book: Arc<DiskBook>) -> Result<LedgerStore, LedgerError> {
        let root = cfg.resolve_root()?;
        book.add_root(Category::LookLedger, root.clone());
        Ok(LedgerStore { root, book: BookRef::Local(book), io_lock: Arc::new(Mutex::new(())) })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Root path to add to `Tools::scrub_roots` so remote sessions never see host paths.
    pub fn scrub_root(&self) -> PathBuf {
        self.root.clone()
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("index.json")
    }

    fn entries_dir(&self) -> PathBuf {
        self.root.join("entries")
    }

    fn entry_json_path(&self, id: &str) -> PathBuf {
        self.entries_dir().join(format!("{id}.json"))
    }

    fn entry_png_path(&self, id: &str) -> PathBuf {
        self.entries_dir().join(format!("{id}.png"))
    }

    fn load_index(&self) -> Result<LedgerIndex, LedgerError> {
        let p = self.index_path();
        let bytes = match read_bounded_bytes(&self.root, &p, MAX_INDEX_JSON_BYTES)? {
            Some(b) => b,
            None => return Ok(LedgerIndex { next_seq: 1, entries: Vec::new() }),
        };
        let text = std::str::from_utf8(&bytes)
            .map_err(|e| LedgerError::new("corrupt_index", format!("ledger index is not UTF-8: {e}")))?;
        let j = Json::parse(text)
            .map_err(|e| LedgerError::new("corrupt_index", format!("ledger index parse failed: {e}")))?;
        LedgerIndex::from_json(&j)
    }

    fn save_index(&self, idx: &LedgerIndex, need: Need) -> Result<(), LedgerError> {
        let text = idx.to_json().to_pretty() + "\n";
        self.book
            .get()
            .write_atomic(Category::LookLedger, "ledger", &self.index_path(), text.as_bytes(), need)
            .map_err(LedgerError::from_disk)
    }

    fn rollback_entry_files(&self, id: &str, remove_json: bool, remove_png: bool) {
        let candidates = [
            remove_json.then(|| self.entry_json_path(id)),
            remove_png.then(|| self.entry_png_path(id)),
        ];
        for path in candidates.into_iter().flatten() {
            if let Ok(n) = disk::remove_file_inside(&self.root, &path) {
                self.book.get().wrote(Category::LookLedger, "ledger", -(n as i64), -1);
            }
        }
    }

    fn load_entry(&self, id: &str) -> Result<LedgerEntry, LedgerError> {
        validate_entry_id(id)?;
        let p = self.entry_json_path(id);
        let bytes = read_bounded_bytes(&self.root, &p, MAX_ENTRY_JSON_BYTES)?
            .ok_or_else(|| LedgerError::new("not_found", format!("no ledger entry '{id}'")).with("id", Json::from(id)))?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|e| LedgerError::new("corrupt_entry", format!("entry '{id}' is not UTF-8: {e}")))?;
        let j = Json::parse(text)
            .map_err(|e| LedgerError::new("corrupt_entry", format!("entry '{id}' JSON invalid: {e}")))?;
        LedgerEntry::from_json(&j)
    }

    /// Auto-save hook for `studio_sheet`, `studio_check`, `studio_stage`, and `taste_decide`.
    /// Respects `ledger: "off"`, deduplicates via OS SHA-256, and writes atomically through
    /// `DiskBook::write_atomic` under `Category::LookLedger`.
    pub fn record_entry(&self, req: RecordRequest) -> Result<RecordOutcome, LedgerError> {
        self.record_entry_at(req, unix_now())
    }

    /// Deterministic-timestamp variant of [`LedgerStore::record_entry`].
    pub fn record_entry_at(&self, req: RecordRequest, now_unix: u64) -> Result<RecordOutcome, LedgerError> {
        if req.ledger_mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("off")) {
            return Ok(RecordOutcome::Skipped);
        }
        let slots = core_ledger::extract_slots(&req.recipe_json)
            .map_err(|e| LedgerError::new("bad_recipe", format!("could not extract look slots: {e}")))?;
        let dna_id = req.dna_id.or_else(|| slots.dna_id.clone());
        let dedup = DedupKey::compute(
            &req.recipe_json,
            req.params_json.as_ref(),
            req.style_bytes.as_deref(),
            req.stage_json.as_ref(),
        )?;
        let tags = sanitize_tags(&req.tags)?;
        let note = sanitize_note(req.note.as_deref())?;

        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut idx = self.load_index()?;

        if let Some(existing) = idx.entries.iter().find(|e| e.dedup == dedup) {
            if self.entry_json_path(&existing.id).is_file() {
                return Ok(RecordOutcome::Deduplicated { id: existing.id.clone(), seq: existing.seq });
            }
        }

        let seq = idx.next_seq.max(1);
        let id = format!("look_{seq:05}");
        let png_bytes_len = req.png_bytes.as_ref().map_or(0u64, |b| b.len() as u64);
        let has_png = png_bytes_len > 0;

        let pinned_by = req.pinned.then(|| req.by.clone());
        let pinned_authority = req.pinned.then_some(Authority::Agent);
        let entry = LedgerEntry {
            id: id.clone(),
            seq,
            created_unix: now_unix,
            subject: req.subject,
            source_tool: req.source_tool,
            by: req.by,
            updated_by: None,
            dna_id: dna_id.clone(),
            pinned: req.pinned,
            pinned_by: pinned_by.clone(),
            pinned_authority,
            tags: tags.clone(),
            note: note.clone(),
            dedup: dedup.clone(),
            recipe_json: req.recipe_json,
            slots,
            params: req.params_json,
            has_png,
            png_bytes: png_bytes_len,
            parent_ids: req.parent_ids,
        };
        let entry_text = entry.to_json().to_pretty() + "\n";
        let entry_len = entry_text.len() as u64;

        // Ensure directory exists via DiskBook (admitted & accounted).
        self.book
            .get()
            .make_dir(Category::LookLedger, &self.entries_dir(), Need::Agent)
            .map_err(LedgerError::from_disk)?;

        // Crash-safe write order: PNG first, entry JSON second, index.json LAST.
        if let Some(png) = &req.png_bytes {
            if !png.is_empty() {
                self.book
                    .get()
                    .write_atomic(Category::LookLedger, "ledger", &self.entry_png_path(&id), png, Need::Agent)
                    .map_err(LedgerError::from_disk)?;
            }
        }
        if let Err(e) = self
            .book
            .get()
            .write_atomic(Category::LookLedger, "ledger", &self.entry_json_path(&id), entry_text.as_bytes(), Need::Agent)
            .map_err(LedgerError::from_disk)
        {
            self.rollback_entry_files(&id, false, has_png);
            return Err(e);
        }

        idx.next_seq = seq + 1;
        idx.entries.push(IndexEntry {
            id: id.clone(),
            seq,
            created_unix: now_unix,
            subject: entry.subject,
            source_tool: entry.source_tool,
            by: entry.by,
            dna_id,
            pinned: entry.pinned,
            pinned_by,
            pinned_authority,
            tags,
            note,
            dedup,
            has_png,
            png_bytes: png_bytes_len,
            json_bytes: entry_len,
        });
        if let Err(e) = self.save_index(&idx, Need::Agent) {
            // Roll back both PNG and JSON files on index failure so no unpurgeable orphans remain.
            self.rollback_entry_files(&id, true, has_png);
            return Err(e);
        }

        Ok(RecordOutcome::Recorded { id, seq, bytes: png_bytes_len + entry_len })
    }

    /// Compaction-proof summary for `agent_hello` (guaranteed `<= 600` serialized characters).
    pub fn hello_summary(&self) -> Json {
        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let idx = self.load_index().unwrap_or_default();
        build_hello_summary(&idx)
    }

    /// Serialized `hello_summary` string guaranteed `<= MAX_HELLO_SUMMARY_CHARS` (`600`).
    pub fn hello_summary_text(&self) -> String {
        self.hello_summary().to_string()
    }

    /// MCP `ledger_list`: paginated query filtered by `subject`, `dna_id`, `pinned`, `tag`, `limit <= 64`.
    pub fn ledger_list(&self, args: &Json) -> Result<Json, LedgerError> {
        let subject = args.get("subject").and_then(Json::as_str);
        let dna_id = args.get("dna_id").and_then(Json::as_str);
        let pinned = args.get("pinned").and_then(Json::as_bool);
        let tag = args.get("tag").and_then(Json::as_str);
        let offset = args.get("offset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let limit = match args.get("limit").and_then(Json::as_u64) {
            None => DEFAULT_LIST_LIMIT,
            Some(n) if (1..=MAX_LIST_LIMIT as u64).contains(&n) => n as usize,
            Some(n) => {
                return Err(LedgerError::new(
                    "invalid_argument",
                    format!("limit must be 1..={MAX_LIST_LIMIT} (got {n})"),
                )
                .with("limit", Json::from(n)));
            }
        };

        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let idx = self.load_index()?;

        // Most recent first for convenient agent browsing.
        let filtered: Vec<&IndexEntry> = idx
            .entries
            .iter()
            .rev()
            .filter(|e| subject.is_none_or(|s| e.subject == s))
            .filter(|e| dna_id.is_none_or(|d| e.dna_id.as_deref() == Some(d)))
            .filter(|e| pinned.is_none_or(|p| e.pinned == p))
            .filter(|e| tag.is_none_or(|t| e.tags.iter().any(|x| x == t)))
            .collect();

        let total = filtered.len();
        let page: Vec<Json> = filtered.iter().skip(offset).take(limit).map(|e| e.to_json()).collect();
        let has_more = offset.saturating_add(page.len()) < total;

        Ok(Json::obj([
            ("entries", Json::Arr(page)),
            ("total", Json::from(total)),
            ("offset", Json::from(offset)),
            ("limit", Json::from(limit)),
            ("has_more", Json::Bool(has_more)),
        ]))
    }

    /// MCP `ledger_get`: returns metadata + slots + optional recipe + optional bounded PNG / remote artifact handle.
    pub fn ledger_get(
        &self,
        args: &Json,
        artifacts: Option<&ArtifactRegistry>,
        owner: Option<&str>,
        remote: bool,
    ) -> Result<LedgerGetOutput, LedgerError> {
        let id = args
            .get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| LedgerError::new("invalid_argument", "id is required (e.g. 'look_00001')"))?;
        validate_entry_id(id)?;
        let include_image = args.get("include_image").and_then(Json::as_bool).unwrap_or(false);
        let include_recipe = args.get("include_recipe").and_then(Json::as_bool).unwrap_or(false);

        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let entry = self.load_entry(id)?;
        let metadata = entry.metadata_json(include_recipe);

        let mut png_bytes = None;
        let mut image_artifact_handle = None;
        let mut image_artifact_bytes = 0u64;
        if include_image && entry.has_png {
            if let Some(bytes) = read_bounded_bytes(&self.root, &self.entry_png_path(id), MAX_PNG_BYTES)? {
                if remote {
                    if let Some(reg) = artifacts {
                        let owner_key = owner.unwrap_or("remote:ledger");
                        let len = bytes.len() as u64;
                        let handle = reg
                            .put_for(owner_key, "image/png", format!("ledger_{id}"), bytes)
                            .map_err(|e| LedgerError::new("artifact_limit", e))?;
                        image_artifact_handle = Some(handle);
                        image_artifact_bytes = len;
                    } else {
                        png_bytes = Some(bytes);
                    }
                } else {
                    png_bytes = Some(bytes);
                }
            }
        }

        Ok(LedgerGetOutput { metadata, png_bytes, image_artifact_handle, image_artifact_bytes })
    }

    /// MCP `ledger_pin`: pins/unpins, tags, and annotates a ledger entry with authority checks
    /// and per-agent pin limits.
    pub fn ledger_pin(&self, args: &Json, by: &str, authority: Authority) -> Result<Json, LedgerError> {
        let id = args
            .get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| LedgerError::new("invalid_argument", "id is required"))?;
        validate_entry_id(id)?;

        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut idx = self.load_index()?;
        let mut entry = self.load_entry(id)?;
        let prev_entry_text = entry.to_json().to_pretty() + "\n";

        let want_pinned = args.get("pinned").and_then(Json::as_bool);

        // Protect pinned entries from being hijacked (`pinned: true`), unpinned (`pinned: false`),
        // or tampered with by lower-authority or unrelated plain agents.
        if entry.pinned {
            let pinner = entry.pinned_by.as_deref().unwrap_or(entry.by.as_str());
            let pinner_auth = entry.pinned_authority.unwrap_or(Authority::Agent);
            let same_pinner = pinner == by && authority >= pinner_auth;
            let elevated_override = authority >= Authority::Lead && authority >= pinner_auth;
            if !same_pinner && !elevated_override {
                return Err(LedgerError::new(
                    "authority_required",
                    format!(
                        "cannot unpin or modify pinned entry '{id}' (pinned by '{pinner}' with '{}' authority; requires '{}' or higher authority)",
                        pinner_auth.name(),
                        pinner_auth.max(Authority::Lead).name()
                    ),
                )
                .with("id", Json::from(id))
                .with("pinned_by", Json::from(pinner))
                .with("pinned_authority", Json::from(pinner_auth.name()))
                .with("actual", Json::from(authority.name())));
            }
        }

        if let Some(p) = want_pinned {
            if p && (!entry.pinned || entry.pinned_by.as_deref() != Some(by)) {
                // Enforce per-agent pin ceiling for non-lead agents so a single agent cannot pin
                // unlimited junk entries to block `ledger_purge { keep_pinned: true }`.
                if authority < Authority::Lead {
                    let agent_pins = idx
                        .entries
                        .iter()
                        .filter(|e| {
                            e.pinned
                                && e.id != id
                                && e.pinned_by.as_deref().unwrap_or(e.by.as_str()) == by
                        })
                        .count();
                    if agent_pins >= MAX_PINS_PER_AGENT {
                        return Err(LedgerError::new(
                            "limit",
                            format!(
                                "agent '{by}' already holds {agent_pins} pinned entries (limit {MAX_PINS_PER_AGENT}); unpin an older entry first"
                            ),
                        )
                        .with("limit", Json::from(MAX_PINS_PER_AGENT)));
                    }
                }
                entry.pinned = true;
                entry.pinned_by = Some(by.to_owned());
                entry.pinned_authority = Some(authority);
            } else if !p {
                entry.pinned = false;
                entry.pinned_by = None;
                entry.pinned_authority = None;
            }
        }
        if let Some(t_arr) = args.get("tags").and_then(Json::as_array) {
            let raw: Vec<String> = t_arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
            entry.tags = sanitize_tags(&raw)?;
        }
        if let Some(add_arr) = args.get("add_tags").and_then(Json::as_array) {
            let mut merged = entry.tags.clone();
            for v in add_arr {
                if let Some(s) = v.as_str() {
                    merged.push(s.to_owned());
                }
            }
            entry.tags = sanitize_tags(&merged)?;
        }
        if let Some(rem_arr) = args.get("remove_tags").and_then(Json::as_array) {
            let rem: BTreeSet<&str> = rem_arr.iter().filter_map(Json::as_str).collect();
            entry.tags.retain(|t| !rem.contains(t.as_str()));
        }
        if let Some(note_val) = args.get("note") {
            entry.note = if note_val.is_null() {
                None
            } else {
                sanitize_note(note_val.as_str())?
            };
        }
        entry.updated_by = Some(by.to_owned());

        // Unpinning frees capacity so operators/agents can recover a Look Ledger at disk cap.
        let need = if want_pinned == Some(false) { Need::Essential } else { Need::Agent };
        let entry_path = self.entry_json_path(id);
        let text = entry.to_json().to_pretty() + "\n";
        let json_len = text.len() as u64;
        self.book
            .get()
            .write_atomic(Category::LookLedger, "ledger", &entry_path, text.as_bytes(), need)
            .map_err(LedgerError::from_disk)?;

        if let Some(ie) = idx.entries.iter_mut().find(|e| e.id == id) {
            ie.pinned = entry.pinned;
            ie.pinned_by = entry.pinned_by.clone();
            ie.pinned_authority = entry.pinned_authority;
            ie.tags = entry.tags.clone();
            ie.note = entry.note.clone();
            ie.json_bytes = json_len;
        }
        if let Err(err) = self.save_index(&idx, need) {
            let _ = self
                .book
                .get()
                .write_atomic(Category::LookLedger, "ledger", &entry_path, prev_entry_text.as_bytes(), Need::Essential);
            return Err(err);
        }

        Ok(entry.metadata_json(false))
    }

    /// MCP `ledger_mix`: grafts or weighted-blends slots from `2..=8` ledger entries and returns
    /// preview recipe JSON plus an optional atomic `CommitPayload` for `write_policy::Rule::Project`.
    pub fn ledger_mix(&self, args: &Json, by: &str) -> Result<LedgerMixOutput, LedgerError> {
        let (mut out, pending_record) = self.ledger_mix_prepare(args, by)?;
        if let Some(req) = pending_record {
            out.recorded_id = match self.record_entry(req)? {
                RecordOutcome::Recorded { id, .. } | RecordOutcome::Deduplicated { id, .. } => Some(id),
                RecordOutcome::Skipped => None,
            };
        }
        Ok(out)
    }

    /// Computes a `ledger_mix` result and optional deferred `RecordRequest` WITHOUT writing to the
    /// ledger yet, so `ledger::call` can commit `project_write` FIRST and only record on success.
    fn ledger_mix_prepare(&self, args: &Json, by: &str) -> Result<(LedgerMixOutput, Option<RecordRequest>), LedgerError> {
        let mut source_ids: Vec<String> = Vec::new();
        let mut weights_from_sources: BTreeMap<String, f64> = BTreeMap::new();

        if let Some(arr) = args.get("sources").and_then(Json::as_array) {
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| LedgerError::new("invalid_argument", "sources array must contain ledger entry IDs"))?;
                validate_entry_id(s)?;
                source_ids.push(s.to_owned());
            }
        } else if let Some(obj) = args.get("sources").and_then(Json::as_object) {
            if obj.len() > MAX_MIX_SOURCES {
                return Err(LedgerError::new(
                    "invalid_argument",
                    format!("sources object has {} entries (at most {MAX_MIX_SOURCES})", obj.len()),
                ));
            }
            for (k, v) in obj {
                validate_entry_id(k)?;
                let w = v
                    .as_f64()
                    .filter(|x| x.is_finite() && *x >= 0.0)
                    .ok_or_else(|| LedgerError::new("invalid_argument", format!("weight for '{k}' must be a finite number >= 0")))?;
                source_ids.push(k.clone());
                weights_from_sources.insert(k.clone(), w);
            }
        }

        if !(MIN_MIX_SOURCES..=MAX_MIX_SOURCES).contains(&source_ids.len()) {
            return Err(LedgerError::new(
                "invalid_argument",
                format!("ledger_mix requires {MIN_MIX_SOURCES}..={MAX_MIX_SOURCES} source entry IDs (got {})", source_ids.len()),
            ));
        }

        let mode_s = args.get("mode").and_then(Json::as_str).unwrap_or(if args.get("picks").is_some() { "graft" } else { "blend" });
        let mode = match mode_s {
            "graft" => {
                let mut picks = BTreeMap::new();
                let obj = args
                    .get("picks")
                    .and_then(Json::as_object)
                    .ok_or_else(|| LedgerError::new("invalid_argument", "graft mode requires picks: {slot: entry_id}"))?;
                if obj.len() > MAX_MIX_MAP_KEYS {
                    return Err(LedgerError::new(
                        "invalid_argument",
                        format!("picks may have at most {MAX_MIX_MAP_KEYS} entries (got {})", obj.len()),
                    ));
                }
                for (k, v) in obj {
                    let slot = SlotName::parse(k)
                        .ok_or_else(|| LedgerError::new("invalid_argument", format!("unknown slot '{k}'")))?;
                    let src = v
                        .as_str()
                        .ok_or_else(|| LedgerError::new("invalid_argument", format!("pick for slot '{k}' must be an entry id")))?;
                    validate_entry_id(src)?;
                    picks.insert(slot, src.to_owned());
                }
                MixMode::Graft { picks }
            }
            "blend" => {
                let mut weights = weights_from_sources;
                if let Some(obj) = args.get("weights").and_then(Json::as_object) {
                    if obj.len() > MAX_MIX_MAP_KEYS {
                        return Err(LedgerError::new(
                            "invalid_argument",
                            format!("weights may have at most {MAX_MIX_MAP_KEYS} entries (got {})", obj.len()),
                        ));
                    }
                    weights.clear();
                    for (k, v) in obj {
                        let w = v
                            .as_f64()
                            .filter(|x| x.is_finite() && *x >= 0.0)
                            .ok_or_else(|| LedgerError::new("invalid_argument", format!("weight for '{k}' must be a finite number >= 0")))?;
                        weights.insert(k.clone(), w);
                    }
                }
                let mut slot_weights = BTreeMap::new();
                if let Some(sw_obj) = args.get("slot_weights").and_then(Json::as_object) {
                    if sw_obj.len() > MAX_MIX_MAP_KEYS {
                        return Err(LedgerError::new(
                            "invalid_argument",
                            format!("slot_weights may have at most {MAX_MIX_MAP_KEYS} entries (got {})", sw_obj.len()),
                        ));
                    }
                    for (slot_k, map_v) in sw_obj {
                        let slot = SlotName::parse(slot_k)
                            .ok_or_else(|| LedgerError::new("invalid_argument", format!("unknown slot '{slot_k}' in slot_weights")))?;
                        let inner = map_v
                            .as_object()
                            .ok_or_else(|| LedgerError::new("invalid_argument", "slot_weights entries must be {id: weight}"))?;
                        if inner.len() > MAX_MIX_MAP_KEYS {
                            return Err(LedgerError::new(
                                "invalid_argument",
                                format!("slot_weights['{slot_k}'] may have at most {MAX_MIX_MAP_KEYS} entries (got {})", inner.len()),
                            ));
                        }
                        let mut m = BTreeMap::new();
                        for (id_k, w_v) in inner {
                            let w = w_v
                                .as_f64()
                                .filter(|x| x.is_finite() && *x >= 0.0)
                                .ok_or_else(|| LedgerError::new("invalid_argument", format!("weight for '{id_k}' must be finite >= 0")))?;
                            m.insert(id_k.clone(), w);
                        }
                        slot_weights.insert(slot, m);
                    }
                }
                MixMode::Blend { weights, slot_weights }
            }
            other => {
                return Err(LedgerError::new("invalid_argument", format!("unknown mix mode '{other}' (expected 'graft' or 'blend')")));
            }
        };

        let primary = args.get("primary").and_then(Json::as_str).map(str::to_owned);
        if let Some(p) = &primary {
            validate_entry_id(p)?;
        }
        let unlock_dna = args.get("unlock_dna").and_then(Json::as_bool).unwrap_or(false);
        let dna_id = args.get("dna_id").and_then(Json::as_str).map(str::to_owned);
        let commit_path = match args.get("commit_path").and_then(Json::as_str) {
            Some(p) => Some(validate_project_recipe_path(p)?),
            None => None,
        };
        let expect_version = match args.get("expect_version") {
            None | Some(Json::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .filter(|&n| n <= (u64::MAX >> 11))
                    .ok_or_else(|| LedgerError::new("invalid_argument", "expect_version must be a non-negative integer"))?,
            ),
        };
        let record_preview = args.get("record").and_then(Json::as_bool).unwrap_or(false);

        let loaded: Vec<LedgerEntry> = {
            let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
            source_ids.iter().map(|id| self.load_entry(id)).collect::<Result<_, _>>()?
        };

        let sources: Vec<LookSource> = loaded
            .iter()
            .map(|e| LookSource { id: e.id.clone(), slots: e.slots.clone(), dna_id: e.dna_id.clone() })
            .collect();

        let mix = core_ledger::mix_looks(
            &sources,
            &MixRequest { mode, primary, unlock_dna, dna_id },
        )
        .map_err(|e| {
            let mut le = LedgerError::new(e.code, e.message);
            if let Some(f) = e.field {
                le = le.with("field", Json::from(f));
            }
            le
        })?;

        let primary_entry = loaded
            .iter()
            .find(|e| e.id == mix.primary_id)
            .unwrap_or(&loaded[0]);

        let recipe_json = core_ledger::apply_slots(&primary_entry.recipe_json, &mix.slots)
            .map_err(|e| LedgerError::new(e.code, e.message))?;

        let commit_payload = commit_path.map(|path| CommitPayload {
            path,
            content: recipe_json.to_pretty() + "\n",
            expect_version,
            write_policy_rule: "project",
        });

        let pending_record = record_preview.then(|| RecordRequest {
            ledger_mode: None,
            subject: primary_entry.subject.clone(),
            source_tool: "ledger_mix".into(),
            by: by.to_owned(),
            dna_id: mix.dna_id.clone(),
            recipe_json: recipe_json.clone(),
            params_json: None,
            style_bytes: None,
            stage_json: None,
            png_bytes: None,
            tags: vec!["mixed".into()],
            note: Some(format!("mixed from {}", source_ids.join(", "))),
            pinned: false,
            parent_ids: source_ids,
        });

        Ok((
            LedgerMixOutput {
                recipe_json,
                slots: mix.slots,
                normalized_weights: mix.normalized_weights,
                primary_id: mix.primary_id,
                dna_id: mix.dna_id,
                dna_broken: mix.dna_broken,
                clamps_applied: mix.clamps_applied,
                commit_payload,
                recorded_id: None,
            },
            pending_record,
        ))
    }

    /// MCP `ledger_purge`: **Lead/Owner-gated**, `dry_run: true` default, `keep_pinned: true` default.
    pub fn ledger_purge(&self, args: &Json, authority: Authority) -> Result<Json, LedgerError> {
        self.ledger_purge_at(args, authority, unix_now())
    }

    /// Deterministic-clock variant of [`LedgerStore::ledger_purge`].
    pub fn ledger_purge_at(&self, args: &Json, authority: Authority, now_unix: u64) -> Result<Json, LedgerError> {
        if authority < Authority::Lead {
            return Err(LedgerError::new(
                "authority_required",
                format!(
                    "ledger_purge requires lead or owner authority (caller has '{}')",
                    authority.name()
                ),
            )
            .with("required", Json::from("lead_or_owner"))
            .with("actual", Json::from(authority.name())));
        }

        let dry_run = args.get("dry_run").and_then(Json::as_bool).unwrap_or(true);
        let keep_pinned = args.get("keep_pinned").and_then(Json::as_bool).unwrap_or(true);
        let unpinned_only = args.get("unpinned_only").and_then(Json::as_bool).unwrap_or(false);
        let spare_pinned = keep_pinned || unpinned_only;
        let older_than_days = args.get("older_than_days").and_then(Json::as_u64);
        let keep_last = args.get("keep_last").and_then(Json::as_u64).map(|n| n as usize);
        let subject = args.get("subject").and_then(Json::as_str);

        let cutoff_unix = older_than_days.map(|days| now_unix.saturating_sub(days.saturating_mul(86_400)));

        let _guard = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut idx = self.load_index()?;

        // Determine per-subject (or overall) protected tail when `keep_last` is set.
        let mut protected_ids: BTreeSet<String> = BTreeSet::new();
        if let Some(keep_n) = keep_last {
            let mut by_subj: BTreeMap<&str, Vec<&IndexEntry>> = BTreeMap::new();
            for e in &idx.entries {
                if subject.is_none_or(|s| e.subject == s) {
                    by_subj.entry(e.subject.as_str()).or_default().push(e);
                }
            }
            for list in by_subj.values() {
                for e in list.iter().rev().take(keep_n) {
                    protected_ids.insert(e.id.clone());
                }
            }
        }

        let mut victims: Vec<IndexEntry> = Vec::new();
        let mut survivors: Vec<IndexEntry> = Vec::new();

        for e in idx.entries.drain(..) {
            let matches_subject = subject.is_none_or(|s| e.subject == s);
            let matches_age = cutoff_unix.is_none_or(|cut| e.created_unix < cut);
            let allowed_pin = !spare_pinned || !e.pinned;
            let not_kept_tail = !protected_ids.contains(&e.id);

            if matches_subject && matches_age && allowed_pin && not_kept_tail {
                victims.push(e);
            } else {
                survivors.push(e);
            }
        }

        let mut freed_bytes = 0u64;
        let mut freed_files = 0u64;
        let mut purged_ids: Vec<String> = Vec::new();

        if dry_run {
            for v in &victims {
                freed_bytes = freed_bytes.saturating_add(v.json_bytes).saturating_add(v.png_bytes);
                freed_files += 1 + u64::from(v.has_png);
                purged_ids.push(v.id.clone());
            }
        } else {
            for v in &victims {
                let mut removed_b = 0u64;
                let mut removed_f = 0u64;
                if let Ok(n) = disk::remove_file_inside(&self.root, &self.entry_json_path(&v.id)) {
                    removed_b = removed_b.saturating_add(n);
                    removed_f += 1;
                }
                if v.has_png {
                    if let Ok(n) = disk::remove_file_inside(&self.root, &self.entry_png_path(&v.id)) {
                        removed_b = removed_b.saturating_add(n);
                        removed_f += 1;
                    }
                }
                if removed_f > 0 {
                    self.book
                        .get()
                        .wrote(Category::LookLedger, "ledger_purge", -(removed_b as i64), -(removed_f as i64));
                }
                freed_bytes = freed_bytes.saturating_add(removed_b);
                freed_files += removed_f;
                purged_ids.push(v.id.clone());
            }
            idx.entries = survivors;
            // Use `Need::Essential` for post-purge index rewrite so shrinking/purging succeeds
            // even if the LookLedger category was previously over cap or below disk floor.
            self.save_index(&idx, Need::Essential)?;
        }

        Ok(Json::obj([
            ("dry_run", Json::Bool(dry_run)),
            ("keep_pinned", Json::Bool(spare_pinned)),
            ("purged_entries", Json::from(purged_ids.len())),
            ("freed_files", Json::from(freed_files)),
            ("freed_bytes", Json::from(freed_bytes)),
            ("ids", Json::arr(purged_ids.iter().take(64).map(|s| Json::from(s.as_str())))),
        ]))
    }
}

/// Builds the compact `agent_hello` `look_ledger` summary strictly `<= MAX_HELLO_SUMMARY_CHARS` (`600`).
fn build_hello_summary(idx: &LedgerIndex) -> Json {
    let total = idx.entries.len();
    let pinned_count = idx.entries.iter().filter(|e| e.pinned).count();
    let mut dna_ids: BTreeSet<&str> = BTreeSet::new();
    let mut pinned_by_subj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut recent_by_subj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();

    for e in idx.entries.iter().rev() {
        if let Some(d) = e.dna_id.as_deref() {
            dna_ids.insert(d);
        }
        if e.pinned {
            let list = pinned_by_subj.entry(e.subject.as_str()).or_default();
            if list.len() < 3 {
                list.push(e.id.as_str());
            }
        }
        let rlist = recent_by_subj.entry(e.subject.as_str()).or_default();
        if rlist.len() < 3 {
            rlist.push(e.id.as_str());
        }
    }

    let dna_vec: Vec<&str> = dna_ids.into_iter().collect();
    // Try progressively tighter per-subject caps until serialized JSON fits strictly <= 600 chars.
    for (max_subjs, max_ids, max_dnas) in [(8usize, 3usize, 8usize), (5, 2, 6), (3, 1, 4), (2, 1, 2), (0, 0, 2), (0, 0, 0)] {
        let mut fields = vec![
            ("entries", Json::from(total)),
            ("pinned_count", Json::from(pinned_count)),
        ];
        if max_dnas > 0 && !dna_vec.is_empty() {
            fields.push((
                "dna_ids",
                Json::arr(dna_vec.iter().take(max_dnas).map(|d| Json::from(truncate_chars(d, 24)))),
            ));
        }
        if max_subjs > 0 && !pinned_by_subj.is_empty() {
            fields.push((
                "pinned",
                Json::obj(pinned_by_subj.iter().take(max_subjs).map(|(s, ids)| {
                    (truncate_chars(s, 24), Json::arr(ids.iter().take(max_ids).map(|i| Json::from(*i))))
                })),
            ));
        }
        if max_subjs > 0 && !recent_by_subj.is_empty() {
            fields.push((
                "recent",
                Json::obj(recent_by_subj.iter().take(max_subjs).map(|(s, ids)| {
                    (truncate_chars(s, 24), Json::arr(ids.iter().take(max_ids).map(|i| Json::from(*i))))
                })),
            ));
        }
        let j = Json::obj(fields);
        if j.to_string().len() <= MAX_HELLO_SUMMARY_CHARS {
            return j;
        }
    }

    Json::obj([("entries", Json::from(total)), ("pinned_count", Json::from(pinned_count))])
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_owned(),
        None => s.to_owned(),
    }
}

fn validate_entry_id(id: &str) -> Result<(), LedgerError> {
    let ok = id
        .strip_prefix("look_")
        .is_some_and(|rest| (5..=12).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_digit()));
    if !ok {
        return Err(LedgerError::new(
            "invalid_argument",
            format!("invalid ledger entry id '{id}' (expected 'look_00001')"),
        )
        .with("id", Json::from(id)));
    }
    Ok(())
}

fn validate_project_recipe_path(raw: &str) -> Result<String, LedgerError> {
    let clean = raw.replace('\\', "/");
    let p = Path::new(&clean);
    let ok = !clean.is_empty()
        && clean.len() <= 256
        && !clean.contains(':')
        && !clean.starts_with('/')
        && !clean.contains('\0')
        && !p.is_absolute()
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && clean.ends_with(".json");
    if !ok {
        return Err(LedgerError::new(
            "path_not_allowed",
            "commit_path must be a relative project .json path (no absolute paths, drive letters, or '..')",
        ));
    }
    Ok(clean)
}

fn sanitize_tags(raw: &[String]) -> Result<Vec<String>, LedgerError> {
    let mut set = BTreeSet::new();
    for t in raw {
        let trimmed = t.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > MAX_TAG_CHARS {
            return Err(LedgerError::new("invalid_argument", format!("tag '{trimmed}' exceeds {MAX_TAG_CHARS} chars")));
        }
        set.insert(trimmed.to_owned());
        if set.len() > MAX_TAGS {
            return Err(LedgerError::new("invalid_argument", format!("at most {MAX_TAGS} tags per ledger entry")));
        }
    }
    Ok(set.into_iter().collect())
}

fn sanitize_note(raw: Option<&str>) -> Result<Option<String>, LedgerError> {
    let Some(s) = raw else { return Ok(None) };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_NOTE_CHARS {
        return Err(LedgerError::new("invalid_argument", format!("note exceeds {MAX_NOTE_CHARS} characters")));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Bounded confined file read inside `root` (refuses symlinks/junctions and files over `max_bytes`).
fn read_bounded_bytes(root: &Path, path: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, LedgerError> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(LedgerError::new("io", format!("could not stat ledger file: {e}"))),
        Ok(m) => {
            if disk::is_link(&m) || !m.is_file() {
                return Err(LedgerError::new("path_not_allowed", "ledger file must be a regular non-link file"));
            }
            if m.len() as usize > max_bytes {
                return Err(LedgerError::new(
                    "limit",
                    format!("ledger file exceeds bounded read cap ({} > {max_bytes} bytes)", m.len()),
                ));
            }
        }
    }
    disk::check_inside(root, path).map_err(|e| LedgerError::new("path_not_allowed", e))?;
    let bytes = std::fs::read(path).map_err(|e| LedgerError::new("io", format!("could not read ledger file: {e}")))?;
    if bytes.len() > max_bytes {
        return Err(LedgerError::new("limit", format!("ledger file exceeds {max_bytes} bytes")));
    }
    Ok(Some(bytes))
}

/// MCP `ToolDef` schemas for all five Look Ledger tools (ready for integration wiring).
pub fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "ledger_list".into(),
            description: "List Look Ledger entries with pagination and filters (subject, dna_id, pinned, tag, limit <= 64).".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("subject", Json::obj([("type", Json::from("string"))])),
                        ("dna_id", Json::obj([("type", Json::from("string"))])),
                        ("pinned", Json::obj([("type", Json::from("boolean"))])),
                        ("tag", Json::obj([("type", Json::from("string"))])),
                        ("offset", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0))])),
                        ("limit", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(1)), ("maximum", Json::from(MAX_LIST_LIMIT))])),
                    ]),
                ),
            ]),
        },
        ToolDef {
            name: "ledger_get".into(),
            description: "Read one Look Ledger entry's metadata, slots, optional recipe JSON, and optional bounded PNG/artifact.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                ("required", Json::arr([Json::from("id")])),
                (
                    "properties",
                    Json::obj([
                        ("id", Json::obj([("type", Json::from("string"))])),
                        ("include_image", Json::obj([("type", Json::from("boolean"))])),
                        ("include_recipe", Json::obj([("type", Json::from("boolean"))])),
                    ]),
                ),
            ]),
        },
        ToolDef {
            name: "ledger_pin".into(),
            description: "Pin/unpin, tag, or annotate a Look Ledger entry with attribution.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                ("required", Json::arr([Json::from("id")])),
                (
                    "properties",
                    Json::obj([
                        ("id", Json::obj([("type", Json::from("string"))])),
                        ("pinned", Json::obj([("type", Json::from("boolean"))])),
                        ("tags", Json::obj([("type", Json::from("array")), ("items", Json::obj([("type", Json::from("string"))]))])),
                        ("add_tags", Json::obj([("type", Json::from("array")), ("items", Json::obj([("type", Json::from("string"))]))])),
                        ("remove_tags", Json::obj([("type", Json::from("array")), ("items", Json::obj([("type", Json::from("string"))]))])),
                        ("note", Json::obj([("type", Json::from("string"))])),
                    ]),
                ),
            ]),
        },
        ToolDef {
            name: "ledger_mix".into(),
            description: "Graft or Oklab/convex-blend orthogonal look slots from 2..=8 Look Ledger entries into a preview recipe JSON and optional project commit.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                ("required", Json::arr([Json::from("sources")])),
                (
                    "properties",
                    Json::obj([
                        ("mode", Json::obj([("type", Json::from("string")), ("enum", Json::arr([Json::from("graft"), Json::from("blend")]))])),
                        ("sources", Json::obj([("type", Json::from("array")), ("minItems", Json::from(MIN_MIX_SOURCES)), ("maxItems", Json::from(MAX_MIX_SOURCES))])),
                        ("weights", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(MAX_MIX_MAP_KEYS))])),
                        (
                            "slot_weights",
                            Json::obj([
                                ("type", Json::from("object")),
                                ("maxProperties", Json::from(MAX_MIX_MAP_KEYS)),
                                (
                                    "description",
                                    Json::from("Optional per-slot source weight overrides for blend mode. Valid slot names: body, head, hair, expression, palette, garments, props."),
                                ),
                            ]),
                        ),
                        (
                            "picks",
                            Json::obj([
                                ("type", Json::from("object")),
                                ("maxProperties", Json::from(MAX_MIX_MAP_KEYS)),
                                (
                                    "description",
                                    Json::from("Map of slot name to source look ID for graft mode. Valid slot names: body, head, hair, expression, palette, garments, props."),
                                ),
                            ]),
                        ),
                        ("primary", Json::obj([("type", Json::from("string"))])),
                        ("unlock_dna", Json::obj([("type", Json::from("boolean"))])),
                        ("dna_id", Json::obj([("type", Json::from("string"))])),
                        ("commit_path", Json::obj([("type", Json::from("string"))])),
                        ("expect_version", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0))])),
                        ("record", Json::obj([("type", Json::from("boolean"))])),
                    ]),
                ),
            ]),
        },
        ToolDef {
            name: "ledger_purge".into(),
            description: "Lead/Owner-only: dry-run or purge old unpinned Look Ledger entries (dry_run: true, keep_pinned: true by default).".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("dry_run", Json::obj([("type", Json::from("boolean"))])),
                        ("keep_pinned", Json::obj([("type", Json::from("boolean"))])),
                        ("unpinned_only", Json::obj([("type", Json::from("boolean"))])),
                        ("older_than_days", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0))])),
                        ("keep_last", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0))])),
                        ("subject", Json::obj([("type", Json::from("string"))])),
                    ]),
                ),
            ]),
        },
    ]
}

/// Caller-thread MCP dispatcher for all five Look Ledger tools (`CallerThread::Ledger`).
pub(crate) fn call(
    tools: &crate::tools::Tools,
    session: &specula_protocol::SessionInfo,
    name: &str,
    args: &Json,
) -> ToolOutput {
    let Some(store) = tools.ledger() else {
        return LedgerError::new("ledger_unavailable", "Look Ledger is not configured on this server").to_tool_output();
    };
    let by = crate::trace_sink::name_of(&session.id)
        .map_or_else(|| crate::swarm::default_name(session), |(n, _)| n);
    let by = by.as_str();
    match name {
        "ledger_list" => match store.ledger_list(args) {
            Ok(j) => ToolOutput::text(j.to_string()),
            Err(e) => e.to_tool_output(),
        },
        "ledger_get" => {
            let owner = crate::tools::artifact_owner_key(session);
            match store.ledger_get(args, Some(tools.artifacts()), Some(&owner), session.auth.remote) {
                Ok(out) => {
                    tools.record_disk_bytes(session, out.image_artifact_bytes);
                    out.to_tool_output()
                }
                Err(e) => e.to_tool_output(),
            }
        }
        "ledger_pin" => {
            let auth = crate::authority::of_session(&session.id);
            match store.ledger_pin(args, by, auth) {
                Ok(j) => ToolOutput::text(j.to_string()),
                Err(e) => e.to_tool_output(),
            }
        }
        "ledger_mix" => {
            // Enforce `allowed_tools` on `project_write` before preparing/committing/recording.
            if args.get("commit_path").is_some_and(|v| !v.is_null())
                && !tools.scopes().allowed_with_auth(session, "project_write")
            {
                return LedgerError::new(
                    "tool_not_allowed",
                    "ledger_mix with commit_path requires 'project_write' in your allowed tools",
                )
                .to_tool_output();
            }
            let (mut out, pending_record) = match store.ledger_mix_prepare(args, by) {
                Ok(pair) => pair,
                Err(e) => return e.to_tool_output(),
            };
            let mut committed_json = None;
            if let Some(cp) = &out.commit_payload {
                // Commit atomically through `project_write` (`write_policy::Rule::Project`, claim-checked,
                // validated, journaled: one tool call = one commit) BEFORE recording to the ledger so a
                // refused write never leaves stray ledger entries. Defaults `expect_version` to 0 to
                // avoid silent clobber of existing recipes unless the caller supplies `expect_version`.
                let pw_args = Json::obj([
                    ("path", Json::from(cp.path.as_str())),
                    ("text", Json::from(cp.content.as_str())),
                    ("expect_version", Json::from(cp.expect_version.unwrap_or(0))),
                ]);
                let pw_out = crate::project_tools::call(tools, session, "project_write", &pw_args);
                if pw_out.is_error {
                    return pw_out;
                }
                committed_json = pw_out.content.iter().find_map(|c| match c {
                    Content::Text(t) => Json::parse(t).ok(),
                    Content::Image { .. } => None,
                });
            }
            if let Some(req) = pending_record {
                match store.record_entry(req) {
                    Ok(RecordOutcome::Recorded { id, .. } | RecordOutcome::Deduplicated { id, .. }) => {
                        out.recorded_id = Some(id);
                    }
                    Ok(RecordOutcome::Skipped) => {}
                    Err(e) => return e.to_tool_output(),
                }
            }
            let mut j = out.to_json();
            if let Some(txt) = committed_json {
                j.set("committed", txt);
            }
            ToolOutput::text(j.to_string())
        }
        "ledger_purge" => {
            let auth = crate::authority::of_session(&session.id);
            if let Err(e) = crate::authority::require(auth, Authority::Lead, crate::authority::Site::LedgerPurge, "ledger_purge") {
                return ToolOutput::error(e.to_json().to_string());
            }
            match store.ledger_purge(args, auth) {
                Ok(j) => ToolOutput::text(j.to_string()),
                Err(e) => e.to_tool_output(),
            }
        }
        _ => LedgerError::new("unknown_tool", format!("unknown ledger tool '{name}'")).to_tool_output(),
    }
}

/// Off-engine-thread helper called inside `Engine::offload(JobKind::LedgerRecord)` from
/// `taste.rs::taste_decide` so zero disk I/O ever touches the engine thread.
pub(crate) fn record_gallery_pick(
    store: &LedgerStore,
    captures_root: &Path,
    sheet_png: Option<&Path>,
    mut req: RecordRequest,
) -> Result<RecordOutcome, LedgerError> {
    if req.png_bytes.is_none() {
        if let Some(p) = sheet_png {
            if let Ok(Some(bytes)) = read_bounded_bytes(captures_root, p, MAX_PNG_BYTES) {
                req.png_bytes = Some(bytes);
            }
        }
    }
    store.record_entry(req)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::DiskConfig;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("specula-ledger-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        disk::canonical(&d)
    }

    fn make_recipe(stature: f64, weight: f64, hair_style: &str, curl: &str, skin: &str, dna: Option<&str>) -> Json {
        let mut r = Json::parse(&format!(
            r##"{{
                "name": "hero",
                "rig": {{
                    "homo": {{
                        "sex": "female",
                        "stature": {stature},
                        "weight": {weight},
                        "style": "realistic",
                        "overrides": {{ "eye_scale": 1.05, "mouth.breadth": 0.048 }}
                    }}
                }},
                "parts": [
                    {{
                        "name": "body",
                        "material": "skin",
                        "shape": {{
                            "op": "homo_body",
                            "sex": "female",
                            "stature": {stature},
                            "weight": {weight},
                            "style": "realistic",
                            "traits": {{ "shoulders": 0.4, "legs": 0.3 }},
                            "overrides": {{ "eye_scale": 1.05, "mouth.breadth": 0.048 }},
                            "colors": {{ "skin": "{skin}", "lip": "#b86f6a", "iris": "#3d5e4a", "sclera": "#f0ece4" }}
                        }}
                    }},
                    {{
                        "name": "hair",
                        "material": "hair",
                        "shape": {{
                            "op": "pilus",
                            "host": "body",
                            "style": "{hair_style}",
                            "length": 0.24,
                            "curl": "{curl}",
                            "part": "left",
                            "whorl": "cw",
                            "density": 1.0,
                            "volume": 1.0,
                            "eumelanin": 1.8,
                            "pheomelanin": 0.3,
                            "dye": "#2c221e",
                            "morph": "realistic",
                            "seed": 42
                        }}
                    }}
                ]
            }}"##
        ))
        .unwrap();
        if let Some(d) = dna {
            r.set("dna", Json::from(d));
        }
        r
    }

    fn isolated_store(base: &Path, cap_mb: u64) -> (LedgerStore, Arc<DiskBook>) {
        let proj = base.join("my_game");
        std::fs::create_dir_all(&proj).unwrap();
        let cfg = LedgerConfig { override_dir: None, project_root: proj, project_name: Some("My Game!".into()) };
        let root = cfg.resolve_root().unwrap();
        let book = Arc::new(DiskBook::default());
        let mut dcfg = DiskConfig { free_floor_mb: 0, total_mb: 1000, ..DiskConfig::default() };
        dcfg.caps_mb.insert(Category::LookLedger, cap_mb);
        book.configure_local(dcfg, vec![(Category::LookLedger, root)], None);
        let store = LedgerStore::open_with_book(&cfg, Arc::clone(&book)).unwrap();
        (store, book)
    }

    #[test]
    fn config_resolves_default_and_external_drive_namespaced_slug() {
        let base = temp_dir("cfg");
        let p1 = base.join("proj_a");
        let p2 = base.join("proj_b");
        let ext = base.join("ext_drive");
        std::fs::create_dir_all(&p1).unwrap();
        std::fs::create_dir_all(&p2).unwrap();
        std::fs::create_dir_all(&ext).unwrap();

        let def = LedgerConfig { override_dir: None, project_root: p1.clone(), project_name: None }
            .resolve_root()
            .unwrap();
        assert_eq!(def, p1.join(".specula").join("look_ledger"));

        let ext1 = LedgerConfig { override_dir: Some(ext.clone()), project_root: p1.clone(), project_name: Some("Same Name".into()) }
            .resolve_root()
            .unwrap();
        let ext2 = LedgerConfig { override_dir: Some(ext.clone()), project_root: p2.clone(), project_name: Some("Same Name".into()) }
            .resolve_root()
            .unwrap();
        assert_ne!(ext1, ext2, "same display name at different project paths must get distinct SHA-256 suffixes");
        let n1 = ext1.file_name().unwrap().to_string_lossy();
        assert!(n1.starts_with("same-name-") && n1.len() == "same-name-".len() + 8, "{n1}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn record_deduplicates_respects_off_and_writes_atomically() {
        let base = temp_dir("rec");
        let (store, _book) = isolated_store(&base, 2048);
        let r1 = make_recipe(1.66, 58.0, "bob", "II", "#d1a88f", None);
        let png = b"\x89PNG\r\n\x1a\nFAKEPNGDATA".to_vec();

        // Opt-out via ledger: "off" touches nothing.
        let skipped = store
            .record_entry(RecordRequest {
                ledger_mode: Some("off".into()),
                subject: "hero".into(),
                source_tool: "studio_sheet".into(),
                by: "artist".into(),
                dna_id: None,
                recipe_json: r1.clone(),
                params_json: None,
                style_bytes: Some(b"style=1".to_vec()),
                stage_json: None,
                png_bytes: Some(png.clone()),
                tags: vec![],
                note: None,
                pinned: false,
                parent_ids: vec![],
            })
            .unwrap();
        assert_eq!(skipped, RecordOutcome::Skipped);
        assert!(!store.index_path().exists());

        // First real record writes entries/look_00001.json + .png + index.json atomically.
        let rec1 = store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "hero".into(),
                    source_tool: "studio_sheet".into(),
                    by: "artist".into(),
                    dna_id: None,
                    recipe_json: r1.clone(),
                    params_json: Some(Json::obj([("a", Json::from(1)), ("b", Json::from(2))])),
                    style_bytes: Some(b"style=1".to_vec()),
                    stage_json: Some(Json::obj([("rig", Json::from("neutral"))])),
                    png_bytes: Some(png.clone()),
                    tags: vec!["v1".into()],
                    note: Some("first look".into()),
                    pinned: false,
                    parent_ids: vec![],
                },
                1_700_000_000,
            )
            .unwrap();
        assert!(matches!(rec1, RecordOutcome::Recorded { ref id, seq: 1, .. } if id == "look_00001"));

        // Identical content (even with reordered JSON keys in params!) deduplicates.
        let dup = store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "hero".into(),
                    source_tool: "studio_check".into(),
                    by: "artist".into(),
                    dna_id: None,
                    recipe_json: r1,
                    params_json: Some(Json::obj([("b", Json::from(2)), ("a", Json::from(1))])),
                    style_bytes: Some(b"style=1".to_vec()),
                    stage_json: Some(Json::obj([("rig", Json::from("neutral"))])),
                    png_bytes: Some(png),
                    tags: vec![],
                    note: None,
                    pinned: false,
                    parent_ids: vec![],
                },
                1_700_000_010,
            )
            .unwrap();
        assert_eq!(dup, RecordOutcome::Deduplicated { id: "look_00001".into(), seq: 1 });

        // Verify no leftover .tmp files exist.
        for e in std::fs::read_dir(store.entries_dir()).unwrap().flatten() {
            assert!(!e.file_name().to_string_lossy().contains(".tmp."));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cap_refusal_never_auto_prunes_and_suggests_ledger_purge() {
        let base = temp_dir("cap");
        let (store, book) = isolated_store(&base, 1); // 1 MiB cap
        let r1 = make_recipe(1.65, 57.0, "bob", "II", "#d1a88f", None);
        let r2 = make_recipe(1.70, 61.0, "ponytail", "IV", "#c29478", None);
        let big_png = vec![0x89u8; 700 << 10];

        store
            .record_entry(RecordRequest {
                ledger_mode: None,
                subject: "hero".into(),
                source_tool: "studio_sheet".into(),
                by: "artist".into(),
                dna_id: None,
                recipe_json: r1,
                params_json: None,
                style_bytes: None,
                stage_json: None,
                png_bytes: Some(big_png.clone()),
                tags: vec![],
                note: None,
                pinned: false,
                parent_ids: vec![],
            })
            .unwrap();

        let err = store
            .record_entry(RecordRequest {
                ledger_mode: None,
                subject: "hero".into(),
                source_tool: "studio_sheet".into(),
                by: "artist".into(),
                dna_id: None,
                recipe_json: r2,
                params_json: None,
                style_bytes: None,
                stage_json: None,
                png_bytes: Some(big_png),
                tags: vec![],
                note: None,
                pinned: false,
                parent_ids: vec![],
            })
            .unwrap_err();
        assert_eq!(err.code, "limit", "{err}");
        assert_eq!(err.to_json().get("suggestion").and_then(Json::as_str), Some("ledger_purge"));

        // Disk prune must NEVER auto-delete LookLedger entries!
        book.prune(false, "over_budget", 64 << 20);
        assert!(store.entry_json_path("look_00001").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn list_get_pin_mix_dna_lock_and_purge_end_to_end() {
        let base = temp_dir("e2e");
        let (store, _book) = isolated_store(&base, 2048);
        let png = b"\x89PNG\r\n\x1a\nSAMPLE".to_vec();

        let r1 = make_recipe(1.64, 56.0, "bob", "II", "#e0b8a0", Some("aria"));
        let r2 = make_recipe(1.78, 68.0, "curly_afro", "VI", "#7c523c", None);

        store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "aria".into(),
                    source_tool: "studio_sheet".into(),
                    by: "artist".into(),
                    dna_id: Some("aria".into()),
                    recipe_json: r1,
                    params_json: None,
                    style_bytes: None,
                    stage_json: None,
                    png_bytes: Some(png.clone()),
                    tags: vec!["candidate".into()],
                    note: None,
                    pinned: false,
                    parent_ids: vec![],
                },
                100_000,
            )
            .unwrap();
        store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "aria".into(),
                    source_tool: "taste_decide".into(),
                    by: "artist".into(),
                    dna_id: None,
                    recipe_json: r2,
                    params_json: None,
                    style_bytes: None,
                    stage_json: None,
                    png_bytes: Some(png),
                    tags: vec!["alt".into()],
                    note: None,
                    pinned: false,
                    parent_ids: vec![],
                },
                200_000,
            )
            .unwrap();

        // 1. ledger_list limit > 64 refused; valid filter succeeds.
        assert_eq!(store.ledger_list(&Json::obj([("limit", Json::from(65))])).unwrap_err().code, "invalid_argument");
        let listed = store.ledger_list(&Json::obj([("subject", Json::from("aria")), ("limit", Json::from(10))])).unwrap();
        assert_eq!(listed.get("total").and_then(Json::as_u64), Some(2));

        // 2. ledger_pin pins look_00001 with attribution.
        let pinned = store
            .ledger_pin(
                &Json::obj([
                    ("id", Json::from("look_00001")),
                    ("pinned", Json::Bool(true)),
                    ("add_tags", Json::arr([Json::from("hero_approved")])),
                    ("note", Json::from("final face")),
                ]),
                "reviewer_1",
                Authority::Reviewer,
            )
            .unwrap();
        assert_eq!(pinned.get("pinned").and_then(Json::as_bool), Some(true));
        assert_eq!(pinned.get("updated_by").and_then(Json::as_str), Some("reviewer_1"));
        assert_eq!(pinned.get("pinned_authority").and_then(Json::as_str), Some("reviewer"));

        // 3. ledger_get in remote mode emits opaque art_<16-hex> handle with zero host paths!
        let reg = ArtifactRegistry::new();
        let got = store
            .ledger_get(
                &Json::obj([("id", Json::from("look_00001")), ("include_image", Json::Bool(true))]),
                Some(&reg),
                Some("token:remote_agent"),
                true,
            )
            .unwrap();
        let handle = got.image_artifact_handle.as_deref().expect("remote artifact handle");
        assert!(handle.starts_with("art_") && handle.len() == 20, "{handle}");
        assert!(got.png_bytes.is_none());

        // 4. ledger_mix refuses silent DNA mutation without unlock_dna: true.
        let locked_err = store
            .ledger_mix(
                &Json::obj([
                    ("mode", Json::from("blend")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("primary", Json::from("look_00001")),
                ]),
                "artist",
            )
            .unwrap_err();
        assert_eq!(locked_err.code, "dna_locked");

        // 5. ledger_mix succeeds with unlock_dna: true and produces atomic commit payload!
        let mixed = store
            .ledger_mix(
                &Json::obj([
                    ("mode", Json::from("blend")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("primary", Json::from("look_00001")),
                    ("unlock_dna", Json::Bool(true)),
                    ("commit_path", Json::from("assets/models/aria_v2.json")),
                ]),
                "artist",
            )
            .unwrap();
        assert!(mixed.dna_broken);
        assert_eq!(mixed.commit_payload.as_ref().map(|c| c.path.as_str()), Some("assets/models/aria_v2.json"));
        assert_eq!(mixed.commit_payload.as_ref().map(|c| c.write_policy_rule), Some("project"));

        // 6. ledger_purge: plain Agent is refused; Lead dry_run (default) deletes nothing; real purge spares pinned!
        assert_eq!(store.ledger_purge_at(&Json::obj(std::iter::empty::<(&str, Json)>()), Authority::Agent, 500_000).unwrap_err().code, "authority_required");
        assert_eq!(store.ledger_purge_at(&Json::obj(std::iter::empty::<(&str, Json)>()), Authority::Reviewer, 500_000).unwrap_err().code, "authority_required");

        let dry = store.ledger_purge_at(&Json::obj(std::iter::empty::<(&str, Json)>()), Authority::Lead, 500_000).unwrap();
        assert_eq!(dry.get("dry_run").and_then(Json::as_bool), Some(true));
        assert_eq!(dry.get("purged_entries").and_then(Json::as_u64), Some(1), "only unpinned look_00002 would be purged: {dry}");
        assert!(store.entry_json_path("look_00002").is_file(), "dry_run must delete nothing");

        let purged = store
            .ledger_purge_at(&Json::obj([("dry_run", Json::Bool(false))]), Authority::Owner, 500_000)
            .unwrap();
        assert_eq!(purged.get("purged_entries").and_then(Json::as_u64), Some(1));
        assert!(store.entry_json_path("look_00001").is_file(), "pinned look_00001 must survive");
        assert!(!store.entry_json_path("look_00002").exists(), "unpinned look_00002 removed");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn hello_summary_is_strictly_at_most_600_chars_even_with_many_subjects() {
        let base = temp_dir("hello");
        let (store, _book) = isolated_store(&base, 2048);
        for i in 0..30 {
            let r = make_recipe(1.60 + (i as f64) * 0.005, 55.0 + (i as f64) * 0.4, "bob", "II", "#d0a088", Some(&format!("character_dna_identity_{i:02}")));
            store
                .record_entry_at(
                    RecordRequest {
                        ledger_mode: None,
                        subject: format!("long_character_subject_name_{i:02}"),
                        source_tool: "studio_sheet".into(),
                        by: "artist".into(),
                        dna_id: Some(format!("character_dna_identity_{i:02}")),
                        recipe_json: r,
                        params_json: None,
                        style_bytes: None,
                        stage_json: None,
                        png_bytes: None,
                        tags: vec![],
                        note: None,
                        pinned: i % 2 == 0,
                        parent_ids: vec![],
                    },
                    1_000 + i as u64,
                )
                .unwrap();
        }
        let summary = store.hello_summary_text();
        assert!(
            summary.len() <= MAX_HELLO_SUMMARY_CHARS,
            "hello summary exceeded 600 chars ({} chars): {summary}",
            summary.len()
        );
        let parsed = Json::parse(&summary).unwrap();
        assert_eq!(parsed.get("entries").and_then(Json::as_u64), Some(30));
        assert_eq!(parsed.get("pinned_count").and_then(Json::as_u64), Some(15));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn purge_filters_by_age_keep_last_and_rejects_path_traversal() {
        let base = temp_dir("purge_age");
        let (store, _book) = isolated_store(&base, 2048);
        let day = 86_400u64;
        for (i, ts) in [(0, 10 * day), (1, 20 * day), (2, 29 * day)] {
            let r = make_recipe(1.62 + i as f64 * 0.04, 55.0 + i as f64 * 3.0, "bob", "II", "#d1a88f", None);
            store
                .record_entry_at(
                    RecordRequest {
                        ledger_mode: None,
                        subject: "hero".into(),
                        source_tool: "studio_sheet".into(),
                        by: "artist".into(),
                        dna_id: None,
                        recipe_json: r,
                        params_json: None,
                        style_bytes: None,
                        stage_json: None,
                        png_bytes: None,
                        tags: vec![],
                        note: None,
                        pinned: false,
                        parent_ids: vec![],
                    },
                    ts,
                )
                .unwrap();
        }
        // At day 30 with older_than_days: 5 and keep_last: 2 -> only look_00001 (day 10) is eligible.
        let r = store
            .ledger_purge_at(
                &Json::obj([
                    ("dry_run", Json::Bool(false)),
                    ("older_than_days", Json::from(5)),
                    ("keep_last", Json::from(2)),
                ]),
                Authority::Lead,
                30 * day,
            )
            .unwrap();
        assert_eq!(r.get("purged_entries").and_then(Json::as_u64), Some(1));
        assert!(!store.entry_json_path("look_00001").exists());
        assert!(store.entry_json_path("look_00002").is_file());
        assert!(store.entry_json_path("look_00003").is_file());

        // Path traversal in entry ID and commit_path is strictly refused.
        assert_eq!(
            store.ledger_get(&Json::obj([("id", Json::from("../index"))]), None, None, false).unwrap_err().code,
            "invalid_argument"
        );
        assert_eq!(
            store
                .ledger_mix(
                    &Json::obj([
                        ("mode", Json::from("graft")),
                        ("sources", Json::arr([Json::from("look_00002"), Json::from("look_00003")])),
                        ("picks", Json::obj([("hair", Json::from("look_00003"))])),
                        ("commit_path", Json::from("C:\\evil\\out.json")),
                    ]),
                    "artist"
                )
                .unwrap_err()
                .code,
            "path_not_allowed"
        );
        // Valid graft via ledger_mix succeeds.
        let grafted = store
            .ledger_mix(
                &Json::obj([
                    ("mode", Json::from("graft")),
                    ("sources", Json::arr([Json::from("look_00002"), Json::from("look_00003")])),
                    ("picks", Json::obj([("body", Json::from("look_00002")), ("hair", Json::from("look_00003"))])),
                    ("primary", Json::from("look_00002")),
                ]),
                "artist",
            )
            .unwrap();
        assert_eq!(grafted.primary_id, "look_00002");
        assert_eq!(grafted.slots.body.stature, Some(1.66));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ledger_pin_enforces_authority_and_per_agent_cap_and_mix_bounds_maps() {
        let base = temp_dir("pin_auth_mix_bounds");
        let (store, _book) = isolated_store(&base, 2048);
        let r1 = make_recipe(1.65, 58.0, "bob", "II", "#d1a88f", None);
        let r2 = make_recipe(1.75, 70.0, "ponytail", "III", "#c89678", None);
        for (i, r) in [r1, r2].into_iter().enumerate() {
            store
                .record_entry_at(
                    RecordRequest {
                        ledger_mode: None,
                        subject: "aria".into(),
                        source_tool: "studio_sheet".into(),
                        by: "alice".into(),
                        dna_id: None,
                        recipe_json: r,
                        params_json: None,
                        style_bytes: None,
                        stage_json: None,
                        png_bytes: Some(vec![0x89, 0x50, 0x4E, 0x47, i as u8]),
                        tags: vec![],
                        note: None,
                        pinned: false,
                        parent_ids: vec![],
                    },
                    100 + i as u64,
                )
                .unwrap();
        }

        // Owner pins look_00001 -> plain Agent and Lead CANNOT unpin or modify its note/tags.
        store
            .ledger_pin(
                &Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(true)), ("note", Json::from("owner approved"))]),
                "owner_1",
                Authority::Owner,
            )
            .unwrap();
        assert_eq!(
            store
                .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "mallory", Authority::Agent)
                .unwrap_err()
                .code,
            "authority_required"
        );
        assert_eq!(
            store
                .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("note", Json::from("tampered"))]), "mallory", Authority::Agent)
                .unwrap_err()
                .code,
            "authority_required"
        );
        assert_eq!(
            store
                .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "lead_1", Authority::Lead)
                .unwrap_err()
                .code,
            "authority_required"
        );
        // Owner CAN unpin it.
        store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "owner_2", Authority::Owner)
            .unwrap();

        // Agent A pins look_00001 -> Agent B cannot hijack (`pinned: true`) or unpin (`pinned: false`); Lead CAN unpin.
        store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(true))]), "agent_a", Authority::Agent)
            .unwrap();
        assert_eq!(
            store
                .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(true))]), "agent_b", Authority::Agent)
                .unwrap_err()
                .code,
            "authority_required"
        );
        assert_eq!(
            store
                .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "agent_b", Authority::Agent)
                .unwrap_err()
                .code,
            "authority_required"
        );
        store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "lead_1", Authority::Lead)
            .unwrap();

        // Owner pins look_00001 -> neither plain agent `mallory` (via 2-step pinned:true -> pinned:false)
        // nor `lead_1` can hijack or unpin; also verify JSON carries no duplicate `pinned_by`/`pinned_authority` keys.
        store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(true))]), "owner_1", Authority::Owner)
            .unwrap();
        for (caller, auth, want) in [
            ("mallory", Authority::Agent, true),
            ("mallory", Authority::Agent, false),
            ("lead_1", Authority::Lead, true),
            ("lead_1", Authority::Lead, false),
        ] {
            assert_eq!(
                store
                    .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(want))]), caller, auth)
                    .unwrap_err()
                    .code,
                "authority_required",
                "expected authority_required for {caller} ({auth:?}) pinned={want}"
            );
        }
        let disk_json = std::fs::read_to_string(store.entry_json_path("look_00001")).unwrap();
        assert_eq!(disk_json.matches("\"pinned_by\"").count(), 1, "no duplicate pinned_by in entry JSON");
        assert_eq!(disk_json.matches("\"pinned_authority\"").count(), 1, "no duplicate pinned_authority in entry JSON");
        let meta_str = store
            .ledger_get(&Json::obj([("id", Json::from("look_00001"))]), None, None, false)
            .unwrap()
            .metadata
            .to_string();
        assert_eq!(meta_str.matches("\"pinned_by\"").count(), 1, "no duplicate pinned_by in metadata JSON");
        assert_eq!(meta_str.matches("\"pinned_authority\"").count(), 1, "no duplicate pinned_authority in metadata JSON");
        store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "owner_1", Authority::Owner)
            .unwrap();

        // Oversized weights / picks maps (> 32 keys) are rejected by ledger_mix.
        let big_weights = Json::obj((0..=MAX_MIX_MAP_KEYS).map(|i| (format!("look_{i:05}"), Json::from(1.0))));
        let err = store
            .ledger_mix(
                &Json::obj([
                    ("mode", Json::from("blend")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("weights", big_weights),
                ]),
                "alice",
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_argument");

        // ledger_mix with expect_version forwards it on CommitPayload.
        let mixed = store
            .ledger_mix(
                &Json::obj([
                    ("mode", Json::from("blend")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("commit_path", Json::from("assets/models/aria_mix.json")),
                    ("expect_version", Json::from(3u64)),
                ]),
                "alice",
            )
            .unwrap();
        assert_eq!(mixed.commit_payload.as_ref().and_then(|c| c.expect_version), Some(3));

        // Remote ledger_get uses artifact_owner_key(session) so artifact_read succeeds for the same session.
        let (tools, _rx) = crate::tools::Tools::new_detached(Vec::new());
        let tools = tools.with_ledger(Some(Arc::new(store)));
        let mut session = specula_protocol::SessionInfo { id: "s_led".into(), ..Default::default() };
        session.auth.remote = true;
        session.auth.token_id = Some("tok_led_1".into());
        let out = call(
            &tools,
            &session,
            "ledger_get",
            &Json::obj([("id", Json::from("look_00001")), ("include_image", Json::Bool(true))]),
        );
        assert!(!out.is_error, "{out:?}");
        let txt = out.content.iter().find_map(|c| match c { Content::Text(t) => Some(t.as_str()), _ => None }).unwrap();
        let j = Json::parse(txt).unwrap();
        let handle = j.get("image_artifact_handle").and_then(Json::as_str).expect("artifact handle");
        let owner = crate::tools::artifact_owner_key(&session);
        assert!(tools.artifacts().get_for(&owner, handle).is_some(), "artifact must be stored under artifact_owner_key(session)");

        // ledger_mix with commit_path refuses when project_write is not in allowed_tools (and leaves no stray entry).
        session.auth.allowed_tools = Some(vec!["ledger_mix".into(), "ledger_list".into()]);
        tools.scopes().sync_token_cap(&session.id, session.auth.allowed_tools.as_deref());
        let mix_refused = call(
            &tools,
            &session,
            "ledger_mix",
            &Json::obj([
                ("mode", Json::from("blend")),
                ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                ("commit_path", Json::from("assets/models/forbidden.json")),
                ("record", Json::Bool(true)),
            ]),
        );
        assert!(mix_refused.is_error);
        let listed = call(&tools, &session, "ledger_list", &Json::obj(std::iter::empty::<(&str, Json)>()));
        let lt = listed.content.iter().find_map(|c| match c { Content::Text(t) => Some(t.as_str()), _ => None }).unwrap();
        assert_eq!(Json::parse(lt).unwrap().get("total").and_then(Json::as_u64), Some(2), "refused ledger_mix must not leave stray entry");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ledger_pin_unpins_at_disk_cap_and_rolls_back_entry_on_save_index_failure() {
        let base = temp_dir("pin-cap-rollback");
        let (store, book) = isolated_store(&base, 2048);
        let r1 = make_recipe(1.66, 58.0, "bob", "II", "#d1a88f", None);
        store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "hero".into(),
                    source_tool: "studio_sheet".into(),
                    by: "alice".into(),
                    dna_id: None,
                    recipe_json: r1,
                    params_json: None,
                    style_bytes: None,
                    stage_json: None,
                    png_bytes: None,
                    tags: vec![],
                    note: None,
                    pinned: true,
                    parent_ids: vec![],
                },
                1_700_000_000,
            )
            .unwrap();

        // 1. Force Category::LookLedger cap to 0 MiB: pinning/modifying fails under Need::Agent,
        //    but unpinning (`pinned: false`) succeeds via Need::Essential so space can be recovered!
        let mut cap0 = DiskConfig { free_floor_mb: 0, total_mb: 1000, ..DiskConfig::default() };
        cap0.caps_mb.insert(Category::LookLedger, 0);
        book.configure_local(cap0, vec![(Category::LookLedger, store.root().to_path_buf())], None);

        let pin_err = store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("note", Json::from("blocked at cap"))]), "alice", Authority::Agent)
            .unwrap_err();
        assert_eq!(pin_err.code, "limit", "non-unpin write must respect LookLedger cap");

        let unpinned = store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(false))]), "alice", Authority::Agent)
            .expect("unpinning must succeed via Need::Essential even when LookLedger is at disk cap");
        assert_eq!(unpinned.get("pinned").and_then(Json::as_bool), Some(false));

        // 2. Rollback check: narrow LookLedger root to `entries/` so `entries/look_00001.json`
        //    succeeds, `save_index` (`index.json`) fails deterministically, and `ledger_pin`
        //    rolls `entries/look_00001.json` back to its exact previous bytes!
        let mut cap_ok = DiskConfig { free_floor_mb: 0, total_mb: 1000, ..DiskConfig::default() };
        cap_ok.caps_mb.insert(Category::LookLedger, 2048);
        book.configure_local(cap_ok, vec![(Category::LookLedger, store.root().join("entries"))], None);

        let before_entry = std::fs::read(store.entry_json_path("look_00001")).unwrap();
        let before_idx = std::fs::read(store.index_path()).unwrap();

        let err = store
            .ledger_pin(&Json::obj([("id", Json::from("look_00001")), ("pinned", Json::Bool(true))]), "alice", Authority::Agent)
            .unwrap_err();
        assert!(!err.code.is_empty(), "save_index must fail when index.json is outside configured root");

        let after_entry = std::fs::read(store.entry_json_path("look_00001")).unwrap();
        let after_idx = std::fs::read(store.index_path()).unwrap();
        assert_eq!(after_entry, before_entry, "entries/<id>.json must roll back cleanly on save_index failure");
        assert_eq!(after_idx, before_idx, "index.json must remain unchanged on failure");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn relative_look_ledger_override_resolves_against_cwd_without_polluting_project() {
        // Create an isolated project directory and a NON-EXISTENT relative override dir under
        // `target/` (relative to current working directory) to reproduce Blind E2E #1 Finding #1.
        let base = temp_dir("rel-ledger-proj");
        let proj = base.join("project");
        std::fs::create_dir_all(&proj).unwrap();

        let stamp = format!(
            "specula-rel-ledger-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        );
        let rel_ledger = PathBuf::from("target").join(&stamp).join("ledger");
        let cwd = std::env::current_dir().unwrap();
        let expected_parent = disk::canonical(&cwd.join(&rel_ledger));

        let cfg = LedgerConfig {
            override_dir: Some(rel_ledger.clone()),
            project_root: proj.clone(),
            project_name: Some("rel_test".into()),
        };
        let book = Arc::new(DiskBook::default());
        book.configure_local(DiskConfig { free_floor_mb: 0, total_mb: 1000, ..DiskConfig::default() }, vec![], None);
        let store = LedgerStore::open_with_book(&cfg, Arc::clone(&book)).unwrap();

        assert!(store.root().is_absolute(), "resolved root must be absolute: {}", store.root().display());
        assert!(
            store.root().starts_with(&expected_parent),
            "resolved root {} must live under {}",
            store.root().display(),
            expected_parent.display()
        );
        assert!(
            !store.root().starts_with(disk::canonical(&proj)),
            "resolved root must never live inside --project"
        );

        // Recording (as studio_check auto-save does), listing, and getting must all succeed with zero path_not_allowed!
        let rec = store
            .record_entry_at(
                RecordRequest {
                    ledger_mode: None,
                    subject: "sentinel".into(),
                    source_tool: "studio_check".into(),
                    by: "builder".into(),
                    dna_id: None,
                    recipe_json: make_recipe(1.88, 86.0, "crop", "I", "#9c937e", None),
                    params_json: None,
                    style_bytes: None,
                    stage_json: None,
                    png_bytes: Some(vec![137, 80, 78, 71, 13, 10, 26, 10]),
                    tags: vec!["check".into()],
                    note: None,
                    pinned: false,
                    parent_ids: vec![],
                },
                1_700_000_000,
            )
            .expect("relative --look-ledger must record cleanly without path_not_allowed");
        assert!(matches!(rec, RecordOutcome::Recorded { ref id, seq: 1, .. } if id == "look_00001"));

        let listed = store.ledger_list(&Json::obj(std::iter::empty::<(&str, Json)>())).unwrap();
        assert_eq!(listed.get("total").and_then(Json::as_u64), Some(1));

        let got = store
            .ledger_get(
                &Json::obj([
                    ("id", Json::from("look_00001")),
                    ("include_recipe", Json::Bool(true)),
                    ("include_image", Json::Bool(true)),
                ]),
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(got.metadata.get("id").and_then(Json::as_str), Some("look_00001"));
        assert!(got.png_bytes.is_some());

        // Project directory must remain completely unpolluted (zero entries created inside --project).
        assert_eq!(std::fs::read_dir(&proj).unwrap().count(), 0, "--project must not be polluted by --look-ledger");

        let _ = std::fs::remove_dir_all(cwd.join("target").join(&stamp));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ledger_mix_unlock_dna_strips_stale_dna_field_from_emitted_recipe() {
        let base = temp_dir("mix-unlock-dna");
        let (store, _book) = isolated_store(&base, 2048);

        let r1 = make_recipe(1.68, 60.0, "crop", "I", "#9c937e", Some("oathbreaker"));
        let r2 = make_recipe(1.62, 54.0, "long", "IV", "#d1a88f", None);
        for (i, (r, dna)) in [(r1, Some("oathbreaker".to_owned())), (r2, None)].into_iter().enumerate() {
            store
                .record_entry_at(
                    RecordRequest {
                        ledger_mode: None,
                        subject: "char".into(),
                        source_tool: "studio_sheet".into(),
                        by: "alice".into(),
                        dna_id: dna,
                        recipe_json: r,
                        params_json: None,
                        style_bytes: None,
                        stage_json: None,
                        png_bytes: None,
                        tags: vec![],
                        note: None,
                        pinned: false,
                        parent_ids: vec![],
                    },
                    1_700_000_000 + i as u64,
                )
                .unwrap();
        }

        let (out, _pending) = store
            .ledger_mix_prepare(
                &Json::obj([
                    ("mode", Json::from("graft")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("primary", Json::from("look_00001")),
                    ("picks", Json::obj([("body", Json::from("look_00002"))])),
                    ("unlock_dna", Json::Bool(true)),
                    ("commit_path", Json::from("assets/recipes/mixed.json")),
                ]),
                "alice",
            )
            .expect("unlock_dna: true must allow grafting body");

        assert!(out.dna_broken);
        assert!(out.dna_id.is_none());
        assert!(
            out.recipe_json.get("dna").is_none(),
            "emitted recipe JSON must not retain stale 'dna' key after unlock_dna: {}",
            out.recipe_json
        );
        let commit_doc = Json::parse(&out.commit_payload.as_ref().unwrap().content).unwrap();
        assert!(commit_doc.get("dna").is_none(), "committed recipe text must not retain stale 'dna' key");

        // Grafting a mutable slot (hair) without breaking DNA must keep `"dna": "oathbreaker"`.
        let (kept, _) = store
            .ledger_mix_prepare(
                &Json::obj([
                    ("mode", Json::from("graft")),
                    ("sources", Json::arr([Json::from("look_00001"), Json::from("look_00002")])),
                    ("primary", Json::from("look_00001")),
                    ("picks", Json::obj([("hair", Json::from("look_00002"))])),
                ]),
                "alice",
            )
            .unwrap();
        assert!(!kept.dna_broken);
        assert_eq!(kept.recipe_json.get("dna").and_then(Json::as_str), Some("oathbreaker"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ledger_mix_schema_lists_valid_slots_and_mcp_instructions_omit_retired_python_script() {
        let defs = tool_defs();
        let mix_def = defs.iter().find(|d| d.name == "ledger_mix").expect("ledger_mix definition");
        let picks_desc = mix_def
            .input_schema
            .get("properties")
            .and_then(|p| p.get("picks"))
            .and_then(|p| p.get("description"))
            .and_then(Json::as_str)
            .expect("ledger_mix picks must have description");
        for slot in ["body", "head", "hair", "expression", "palette", "garments", "props"] {
            assert!(picks_desc.contains(slot), "ledger_mix picks description missing slot '{slot}': {picks_desc}");
        }
        assert!(
            !crate::tools::INSTRUCTIONS.contains("specula_mcp.py"),
            "MCP initialize instructions must not reference retired scripts/specula_mcp.py"
        );
    }
}
