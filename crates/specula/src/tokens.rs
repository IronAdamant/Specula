//! Per-agent bearer tokens, OS SHA-256 verification, hot-reload store, and CLI helpers
//! (docs/design/CLOUD_SWARMS.md, Steps 1–2).
//!
//! - Format: `spc_<12-hex-id>_<43-char-base64url-256bit-secret>` generated strictly via OS CSPRNG
//!   (`specula_sys::random::bytes`).
//! - On-disk JSON (`format: "specula.tokens.v1"`) stores ONLY the OS SHA-256 hex hash of each
//!   token (`specula_sys::digest::sha256`), never raw secrets.
//! - Verification uses OS SHA-256 + `specula_sys::random::constant_time_eq` and never logs or
//!   echoes raw token secrets in any error message.
//! - Hot-reloads atomically on protocol threads when the file's `(len, mtime)` changes (never on
//!   the engine thread).

use crate::authority::{self, ROLE_DIRECTOR, ROLE_LEAD, ROLE_OWNER, ROLE_REVIEWER};
use specula_core::Json;
use specula_protocol::{AuthError, Authenticator, Capabilities, RateLimits, SessionAuth};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Safe default per-token rate limits applied when individual fields are omitted inside a
/// `"rate": { ... }` object (prevents partial overrides from silently granting unlimited quotas).
pub const DEFAULT_REMOTE_RATE: RateLimits = RateLimits {
    calls_per_sec: 30,
    max_in_flight: 8,
    bytes_per_min: 16 * 1024 * 1024,
    captures_per_min: 60,
    write_ops_per_min: 300,
    disk_quota_mb: 256,
};

/// Filesystem mtime grace window: if a file was modified within this window, verify bytes
/// out-of-lock even when `(len, mtime)` matches so same-tick, same-length edits are caught.
const COARSE_MTIME_WINDOW: Duration = Duration::from_millis(50);

/// On-disk JSON format identifier.
pub const TOKENS_FORMAT: &str = "specula.tokens.v1";

/// Maximum accepted token store file size (2 MiB).
pub const MAX_TOKENS_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Hard upper bound on token lifetime in days (1..=30; longer lifetimes are refused).
pub const MAX_EXPIRES_DAYS: u32 = 30;

/// Default token lifetime in days when `--expires-days` is omitted.
pub const DEFAULT_EXPIRES_DAYS: u32 = 7;

/// Default maximum concurrent MCP sessions per token.
pub const DEFAULT_MAX_SESSIONS: usize = 2;

const SECONDS_PER_DAY: u64 = 86_400;

/// Role label for a plain agent (no elevated authority grant).
const ROLE_AGENT: &str = "agent";

/// One stored token record (contains ONLY the SHA-256 digest of the token, never the secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRecord {
    pub id: String,
    pub sha256: String,
    pub sha256_bytes: [u8; 32],
    pub name: String,
    pub role: String,
    pub tools: Option<Vec<String>>,
    pub capabilities: Capabilities,
    pub world_scopes: Vec<String>,
    pub max_sessions: usize,
    pub rate: RateLimits,
    pub created_at_s: u64,
    pub expires_at_s: u64,
    pub revoked: bool,
}

impl TokenRecord {
    fn to_json(&self) -> Json {
        Json::obj([
            ("id", Json::from(self.id.as_str())),
            ("sha256", Json::from(self.sha256.as_str())),
            ("name", Json::from(self.name.as_str())),
            ("role", Json::from(self.role.as_str())),
            (
                "tools",
                match &self.tools {
                    Some(list) => Json::arr(list.iter().map(|s| Json::from(s.as_str()))),
                    None => Json::Null,
                },
            ),
            ("capabilities", capabilities_to_json(self.capabilities)),
            (
                "world_scopes",
                Json::arr(self.world_scopes.iter().map(|s| Json::from(s.as_str()))),
            ),
            ("max_sessions", Json::from(self.max_sessions)),
            ("rate", rate_to_json(self.rate)),
            ("created_at_s", Json::from(self.created_at_s)),
            ("expires_at_s", Json::from(self.expires_at_s)),
            ("revoked", Json::Bool(self.revoked)),
        ])
    }

    /// Sanitized public representation for `specula token list` (ZERO hashes or secrets).
    pub fn to_sanitized_json(&self, now_s: u64) -> Json {
        Json::obj([
            ("id", Json::from(self.id.as_str())),
            ("name", Json::from(self.name.as_str())),
            ("role", Json::from(self.role.as_str())),
            (
                "tools",
                match &self.tools {
                    Some(list) => Json::arr(list.iter().map(|s| Json::from(s.as_str()))),
                    None => Json::Null,
                },
            ),
            ("capabilities", capabilities_to_json(self.capabilities)),
            (
                "world_scopes",
                Json::arr(self.world_scopes.iter().map(|s| Json::from(s.as_str()))),
            ),
            ("max_sessions", Json::from(self.max_sessions)),
            ("rate", rate_to_json(self.rate)),
            ("created_at_s", Json::from(self.created_at_s)),
            ("expires_at_s", Json::from(self.expires_at_s)),
            ("revoked", Json::Bool(self.revoked)),
            ("expired", Json::Bool(now_s >= self.expires_at_s)),
        ])
    }

    fn from_json(v: &Json) -> Result<TokenRecord, String> {
        let id = v
            .get("id")
            .and_then(Json::as_str)
            .filter(|s| is_valid_token_id(s))
            .ok_or_else(|| "token record missing valid 12-hex 'id'".to_owned())?
            .to_owned();
        let sha256 = v
            .get("sha256")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("token '{id}' missing 'sha256'"))?
            .to_ascii_lowercase();
        let sha256_bytes = decode_hex_32(&sha256).ok_or_else(|| format!("token '{id}' has invalid 64-hex 'sha256'"))?;
        let name = v.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
        validate_token_name(&name).map_err(|e| format!("token '{id}': {e}"))?;
        let raw_role = v.get("role").and_then(Json::as_str).unwrap_or(ROLE_AGENT);
        let role = normalize_role(raw_role)?;
        let tools = match v.get("tools") {
            None | Some(Json::Null) => None,
            Some(Json::Arr(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    let s = item
                        .as_str()
                        .ok_or_else(|| format!("token '{id}' has non-string entry in 'tools'"))?;
                    if !s.is_empty() {
                        out.push(s.to_owned());
                    }
                }
                Some(out)
            }
            Some(_) => return Err(format!("token '{id}' 'tools' must be an array or null")),
        };
        let capabilities = match v.get("capabilities") {
            None | Some(Json::Null) => Capabilities::none(),
            Some(obj) => capabilities_from_json(obj)?,
        };
        let world_scopes = match v.get("world_scopes") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Arr(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    let s = item
                        .as_str()
                        .ok_or_else(|| format!("token '{id}' has non-string entry in 'world_scopes'"))?;
                    if !s.is_empty() {
                        out.push(s.to_owned());
                    }
                }
                out
            }
            Some(_) => return Err(format!("token '{id}' 'world_scopes' must be an array")),
        };
        let max_sessions = v
            .get("max_sessions")
            .and_then(Json::as_u64)
            .map_or(DEFAULT_MAX_SESSIONS, |n| (n as usize).max(1));
        let rate = match v.get("rate") {
            None | Some(Json::Null) => RateLimits::default(),
            Some(obj) => rate_from_json(obj).map_err(|e| format!("token '{id}': {e}"))?,
        };
        let created_at_s = v
            .get("created_at_s")
            .and_then(Json::as_u64)
            .filter(|&t| t > 0)
            .ok_or_else(|| format!("token '{id}' missing valid positive 'created_at_s'"))?;
        let expires_at_s = v
            .get("expires_at_s")
            .and_then(Json::as_u64)
            .ok_or_else(|| format!("token '{id}' missing 'expires_at_s'"))?;
        let max_lifetime = u64::from(MAX_EXPIRES_DAYS) * SECONDS_PER_DAY;
        if expires_at_s <= created_at_s || expires_at_s - created_at_s > max_lifetime {
            return Err(format!(
                "token '{id}' lifetime must be between 1 second and {MAX_EXPIRES_DAYS} days"
            ));
        }
        let revoked = v.get("revoked").and_then(Json::as_bool).unwrap_or(false);
        Ok(TokenRecord {
            id,
            sha256,
            sha256_bytes,
            name,
            role,
            tools,
            capabilities,
            world_scopes,
            max_sessions,
            rate,
            created_at_s,
            expires_at_s,
            revoked,
        })
    }
}

/// Specification for generating a new token (`specula token new`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTokenSpec {
    pub name: String,
    pub role: String,
    pub tools: Option<Vec<String>>,
    pub capabilities: Capabilities,
    pub world_scopes: Vec<String>,
    pub expires_days: u32,
    pub rate: RateLimits,
    pub max_sessions: usize,
}

impl Default for NewTokenSpec {
    fn default() -> NewTokenSpec {
        NewTokenSpec {
            name: String::new(),
            role: ROLE_AGENT.to_owned(),
            tools: None,
            capabilities: Capabilities::none(),
            world_scopes: Vec::new(),
            expires_days: DEFAULT_EXPIRES_DAYS,
            rate: RateLimits::default(),
            max_sessions: DEFAULT_MAX_SESSIONS,
        }
    }
}

/// Generated raw token secret (printed once by CLI) paired with its hash-only stored record.
#[derive(Clone, Debug)]
pub struct IssuedToken {
    pub raw_token: String,
    pub record: TokenRecord,
}

/// Generates a fresh token (`spc_<12-hex-id>_<43-char-base64url-256bit-secret>`) using OS CSPRNG
/// and OS SHA-256 hashing. Enforces `1..=30` day expiry hard cap.
pub fn issue_token(spec: &NewTokenSpec, now_s: u64) -> Result<IssuedToken, String> {
    validate_token_name(&spec.name)?;
    if now_s == 0 {
        return Err("invalid token creation timestamp (must be > 0)".to_owned());
    }
    let role = normalize_role(&spec.role)?;
    if spec.expires_days == 0 || spec.expires_days > MAX_EXPIRES_DAYS {
        return Err(format!(
            "--expires-days must be between 1 and {MAX_EXPIRES_DAYS} (got {}): longer token lifetimes are refused",
            spec.expires_days
        ));
    }
    let id_bytes = specula_sys::random::bytes::<6>().map_err(|e| format!("OS CSPRNG failed: {e}"))?;
    let secret_bytes = specula_sys::random::bytes::<32>().map_err(|e| format!("OS CSPRNG failed: {e}"))?;
    let mut id = String::with_capacity(12);
    for b in id_bytes {
        let _ = write!(id, "{b:02x}");
    }
    let secret = encode_base64url_unpadded(&secret_bytes);
    debug_assert_eq!(secret.len(), 43);
    let raw_token = format!("spc_{id}_{secret}");
    let digest = specula_sys::digest::sha256(raw_token.as_bytes())
        .map_err(|e| format!("OS SHA-256 digest failed: {e}"))?;
    let sha256 = specula_sys::digest::hex(&digest);
    let expires_at_s = now_s.saturating_add(u64::from(spec.expires_days).saturating_mul(SECONDS_PER_DAY));
    let record = TokenRecord {
        id,
        sha256,
        sha256_bytes: digest,
        name: spec.name.clone(),
        role,
        tools: spec.tools.clone(),
        capabilities: spec.capabilities,
        world_scopes: spec.world_scopes.clone(),
        max_sessions: spec.max_sessions.max(1),
        rate: spec.rate,
        created_at_s: now_s,
        expires_at_s,
        revoked: false,
    };
    Ok(IssuedToken { raw_token, record })
}

/// Parses a `specula.tokens.v1` JSON document.
pub fn parse_tokens_doc(text: &str) -> Result<Vec<TokenRecord>, String> {
    let doc = Json::parse(text).map_err(|e| format!("invalid token store JSON: {e}"))?;
    let fmt = doc.get("format").and_then(Json::as_str);
    if fmt != Some(TOKENS_FORMAT) {
        return Err(format!("token store 'format' must be {:?}, got {fmt:?}", TOKENS_FORMAT));
    }
    let arr = doc
        .get("tokens")
        .and_then(Json::as_array)
        .ok_or_else(|| "token store missing 'tokens' array".to_owned())?;
    let mut records = Vec::with_capacity(arr.len());
    for item in arr {
        records.push(TokenRecord::from_json(item)?);
    }
    Ok(records)
}

/// Serializes token records as `specula.tokens.v1` JSON (hashes only, never raw secrets).
pub fn format_tokens_doc(records: &[TokenRecord]) -> String {
    Json::obj([
        ("format", Json::from(TOKENS_FORMAT)),
        ("tokens", Json::arr(records.iter().map(TokenRecord::to_json))),
    ])
    .to_pretty()
}

type FileStamp = (u64, Option<SystemTime>);

struct StoreInner {
    last_stamp: Option<FileStamp>,
    last_bytes: Option<Vec<u8>>,
    records: Vec<TokenRecord>,
}

/// Hot-reloading token store implementing [`specula_protocol::Authenticator`].
///
/// Runs strictly on protocol connection threads (never on the engine thread). Uses a [`RwLock`]
/// with `(len, mtime)` gating and out-of-lock disk reads so concurrent requests never contend on
/// a global mutex.
pub struct TokenStore {
    path: Option<PathBuf>,
    inner: RwLock<StoreInner>,
    remote_mode: bool,
    allow_remote_owner: bool,
}

impl TokenStore {
    /// Opens and validates a `specula.tokens.v1` JSON file on disk.
    pub fn open(path: PathBuf, remote_mode: bool, allow_remote_owner: bool) -> Result<TokenStore, String> {
        let (records, bytes, stamp) = read_tokens_file(&path)?;
        Ok(TokenStore {
            path: Some(path),
            inner: RwLock::new(StoreInner {
                last_stamp: Some(stamp),
                last_bytes: Some(bytes),
                records,
            }),
            remote_mode,
            allow_remote_owner,
        })
    }

    /// In-memory store for deterministic tests.
    pub fn from_records(records: Vec<TokenRecord>, remote_mode: bool, allow_remote_owner: bool) -> TokenStore {
        TokenStore {
            path: None,
            inner: RwLock::new(StoreInner {
                last_stamp: None,
                last_bytes: None,
                records,
            }),
            remote_mode,
            allow_remote_owner,
        }
    }

    fn read(&self) -> RwLockReadGuard<'_, StoreInner> {
        self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, StoreInner> {
        self.inner.write().unwrap_or_else(|e| e.into_inner())
    }

    fn fail_closed(&self, why: String) {
        let mut inner = self.write();
        if !inner.records.is_empty() || inner.last_bytes.is_some() {
            specula_core::trace_event!(
                &crate::trace_sink::ENGINE,
                Warn,
                "tokens.reload_failed_closed",
                why = why.as_str()
            );
        }
        inner.records.clear();
        inner.last_bytes = None;
        inner.last_stamp = None;
    }

    /// Atomically reloads the token file when its `(len, mtime)` changes on disk.
    ///
    /// Runs strictly on protocol connection threads during `authenticate`. All disk metadata and
    /// file reads happen **outside** the `RwLock`, so concurrent authentication calls take only a
    /// shared read lock on the steady-state fast path. Transient Windows sharing/access errors
    /// (e.g. concurrent atomic rename on NTFS) are retried briefly before failing closed.
    fn reload_if_changed(&self) {
        let Some(path) = self.path.as_deref() else { return };
        const MAX_RETRIES: usize = 5;
        let mut meta_err: Option<String> = None;
        let mut meta_ok = None;
        for attempt in 0..MAX_RETRIES {
            match std::fs::metadata(path) {
                Ok(m) => {
                    meta_ok = Some(m);
                    break;
                }
                Err(e) if is_transient_sharing_error(&e) && attempt + 1 < MAX_RETRIES => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) => {
                    meta_err = Some(format!("cannot stat token file: {e}"));
                    break;
                }
            }
        }
        let Some(meta) = meta_ok else {
            self.fail_closed(meta_err.unwrap_or_else(|| "cannot stat token file".to_owned()));
            return;
        };
        if !meta.is_file() || meta.len() > MAX_TOKENS_FILE_BYTES {
            self.fail_closed(format!(
                "token file is not a regular file or exceeds {MAX_TOKENS_FILE_BYTES} bytes"
            ));
            return;
        }
        let stamp = (meta.len(), meta.modified().ok());
        // Fast path under shared read lock: if `(len, mtime)` matches and the mtime is past the
        // coarse filesystem tick window, skip reading disk entirely.
        let mtime_settled = stamp
            .1
            .and_then(|mt| SystemTime::now().duration_since(mt).ok())
            .is_some_and(|age| age >= COARSE_MTIME_WINDOW);
        if mtime_settled {
            let inner = self.read();
            if inner.last_stamp == Some(stamp) && inner.last_bytes.is_some() {
                return;
            }
        }

        // Perform full file read and JSON validation completely out-of-lock.
        let mut read_err: Option<String> = None;
        let mut loaded: Option<Vec<u8>> = None;
        for attempt in 0..MAX_RETRIES {
            match std::fs::read(path) {
                Ok(b) => {
                    loaded = Some(b);
                    break;
                }
                Err(e) if is_transient_sharing_error(&e) && attempt + 1 < MAX_RETRIES => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) => {
                    read_err = Some(format!("cannot read token file: {e}"));
                    break;
                }
            }
        }
        let Some(bytes) = loaded else {
            self.fail_closed(read_err.unwrap_or_else(|| "cannot read token file".to_owned()));
            return;
        };
        if bytes.len() as u64 > MAX_TOKENS_FILE_BYTES {
            self.fail_closed(format!("token file exceeds {MAX_TOKENS_FILE_BYTES} bytes"));
            return;
        }
        {
            let inner = self.read();
            if inner.last_bytes.as_deref() == Some(bytes.as_slice()) && inner.last_stamp == Some(stamp) {
                return;
            }
        }
        let text = match std::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(e) => {
                self.fail_closed(format!("token file is not valid UTF-8: {e}"));
                return;
            }
        };
        match parse_tokens_doc(text) {
            Ok(records) => {
                let mut inner = self.write();
                inner.records = records;
                inner.last_bytes = Some(bytes);
                inner.last_stamp = Some(stamp);
            }
            Err(e) => {
                self.fail_closed(format!("token file failed validation: {e}"));
            }
        }
    }

    /// Verifies an `Authorization` header at an explicit Unix timestamp (seconds).
    pub fn authenticate_at(&self, authorization: Option<&str>, now_s: u64) -> Result<SessionAuth, AuthError> {
        let raw = parse_bearer_token(authorization)?;
        let digest = specula_sys::digest::sha256(raw.as_bytes())
            .map_err(|_| AuthError::unauthorized("token verification unavailable on this host"))?;

        self.reload_if_changed();
        let inner = self.read();

        // Compare against every stored digest in constant time without early exit on mismatch.
        let mut matched: Option<TokenRecord> = None;
        for rec in &inner.records {
            if specula_sys::random::constant_time_eq(&digest, &rec.sha256_bytes) {
                matched = Some(rec.clone());
            }
        }
        drop(inner);

        let rec = matched.ok_or_else(|| AuthError::unauthorized("invalid bearer token"))?;
        if rec.revoked {
            return Err(AuthError::unauthorized("token has been revoked"));
        }
        if now_s >= rec.expires_at_s {
            return Err(AuthError::unauthorized("token has expired"));
        }
        if self.remote_mode && rec.role == ROLE_OWNER && !self.allow_remote_owner {
            return Err(AuthError::forbidden(format!(
                "{ROLE_OWNER} tokens are refused in remote mode (start with --allow-remote-owner to permit)"
            )));
        }
        Ok(self.record_to_auth(&rec))
    }

    /// Checks whether `token_id` is still active at an explicit Unix timestamp (seconds).
    ///
    /// Purely in-memory (zero disk I/O) so engine-thread callers (such as `Server::sessions`)
    /// never block on filesystem operations. Protocol threads refresh the in-memory table via
    /// [`TokenStore::authenticate_at`].
    pub fn is_token_active_at(&self, token_id: &str, now_s: u64) -> bool {
        let inner = self.read();
        let Some(rec) = inner.records.iter().find(|r| r.id == token_id) else {
            return false;
        };
        if rec.revoked || now_s >= rec.expires_at_s {
            return false;
        }
        if self.remote_mode && rec.role == ROLE_OWNER && !self.allow_remote_owner {
            return false;
        }
        true
    }

    fn record_to_auth(&self, rec: &TokenRecord) -> SessionAuth {
        let granted_role = if rec.role == ROLE_AGENT { None } else { Some(rec.role.clone()) };
        // In remote mode, even an elevated token only receives capabilities explicitly set true
        // in its record (`native`, `window`, `source`, `disk` all default to false).
        let capabilities = rec.capabilities;
        SessionAuth {
            token_id: Some(rec.id.clone()),
            granted_role,
            bound_name: (!rec.name.is_empty()).then(|| rec.name.clone()),
            remote: self.remote_mode,
            capabilities,
            allowed_tools: rec.tools.clone(),
            world_scopes: rec.world_scopes.clone(),
            max_sessions: Some(rec.max_sessions.max(1)),
            rate: rec.rate,
        }
    }
}

impl Authenticator for TokenStore {
    fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
        self.authenticate_at(authorization, unix_now_s())
    }

    fn is_token_active(&self, token_id: &str) -> bool {
        self.is_token_active_at(token_id, unix_now_s())
    }
}

// ── CLI helpers (`specula token new | list | revoke`) ────────────────────────

/// Creates a new token and atomically writes its hash-only record into `file`.
/// Returns JSON containing the one-time raw secret `"token"` and sanitized metadata.
pub fn cli_token_new(file: &Path, spec: &NewTokenSpec) -> Result<Json, String> {
    let now_s = unix_now_s();
    let _lock = crate::launch_store::acquire_lock(file, now_s)?;
    let mut records = read_tokens_file_optional(file)?.unwrap_or_default();
    let issued = issue_token(spec, now_s)?;
    if records.iter().any(|r| r.id == issued.record.id) {
        return Err("token id collision; retry token generation".to_owned());
    }
    records.push(issued.record.clone());
    write_tokens_file(file, &records)?;
    let mut out = issued.record.to_sanitized_json(now_s);
    out.set("token", Json::from(issued.raw_token.as_str()));
    out.set("file", Json::from(file.display().to_string()));
    Ok(out)
}

/// Lists all tokens in `file` without exposing hashes or secrets.
pub fn cli_token_list(file: &Path) -> Result<Json, String> {
    let now_s = unix_now_s();
    let records = read_tokens_file_optional(file)?.unwrap_or_default();
    Ok(Json::obj([
        ("format", Json::from(TOKENS_FORMAT)),
        ("count", Json::from(records.len())),
        (
            "tokens",
            Json::arr(records.iter().map(|r| r.to_sanitized_json(now_s))),
        ),
    ]))
}

/// Marks the token with `id` as revoked atomically in `file`.
pub fn cli_token_revoke(file: &Path, id: &str) -> Result<Json, String> {
    let now_s = unix_now_s();
    let _lock = crate::launch_store::acquire_lock(file, now_s)?;
    let mut records = read_tokens_file(file)?.0;
    let rec = records
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| format!("no token with id {:?} found in {}", crate::bounds::echo(id), file.display()))?;
    let already_revoked = rec.revoked;
    rec.revoked = true;
    write_tokens_file(file, &records)?;
    Ok(Json::obj([
        ("id", Json::from(id)),
        ("revoked", Json::Bool(true)),
        ("already_revoked", Json::Bool(already_revoked)),
    ]))
}

// ── helpers ─────────────────────────────────────────────────────────────────

/// True for transient OS sharing/access violations (Windows ERROR_ACCESS_DENIED=5,
/// ERROR_SHARING_VIOLATION=32, ERROR_LOCK_VIOLATION=33) during concurrent atomic renames.
fn is_transient_sharing_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

pub fn unix_now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn validate_token_name(name: &str) -> Result<(), String> {
    if name.is_empty() || authority::name_problem(name).is_some() {
        return Err(format!("invalid token agent name {:?}", crate::bounds::echo(name)));
    }
    if authority::reserved_writer(name) {
        return Err(format!(
            "token agent name {:?} is reserved for engine writers",
            crate::bounds::echo(name)
        ));
    }
    Ok(())
}

fn read_tokens_file(path: &Path) -> Result<(Vec<TokenRecord>, Vec<u8>, FileStamp), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read token file {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("token path {} is not a regular file", path.display()));
    }
    if meta.len() > MAX_TOKENS_FILE_BYTES {
        return Err(format!(
            "token file {} is {} bytes (limit: {MAX_TOKENS_FILE_BYTES})",
            path.display(),
            meta.len()
        ));
    }
    let stamp = (meta.len(), meta.modified().ok());
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read token file {}: {e}", path.display()))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| format!("token file {} is not valid UTF-8: {e}", path.display()))?;
    let records = parse_tokens_doc(text)?;
    Ok((records, bytes, stamp))
}

fn read_tokens_file_optional(path: &Path) -> Result<Option<Vec<TokenRecord>>, String> {
    match read_tokens_file(path) {
        Ok((records, _, _)) => Ok(Some(records)),
        Err(e) if e.contains("cannot find") || e.contains("No such file") || e.contains("os error 2") => Ok(None),
        Err(e) => Err(e),
    }
}

fn write_tokens_file(path: &Path, records: &[TokenRecord]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        crate::launch_store::make_dir(parent)
            .map_err(|e| format!("cannot create token directory {}: {e}", parent.display()))?;
    }
    let text = format_tokens_doc(records);
    crate::launch_store::write_whole(path, &text)
        .map_err(|e| format!("cannot write token file {}: {e}", path.display()))
}

fn parse_bearer_token(authorization: Option<&str>) -> Result<&str, AuthError> {
    let header = authorization.ok_or_else(|| AuthError::unauthorized("Authorization header required"))?;
    let trimmed = header.trim();
    let Some((scheme, rest)) = trimmed.split_once(char::is_whitespace) else {
        return Err(AuthError::unauthorized("Authorization header must use Bearer scheme"));
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err(AuthError::unauthorized("Authorization header must use Bearer scheme"));
    }
    let token = rest.trim();
    // Format: spc_<12-hex>_<43-base64url> (total length 60, bounded <= 128).
    if token.len() < 20 || token.len() > 128 || !token.starts_with("spc_") {
        return Err(AuthError::unauthorized("invalid bearer token"));
    }
    Ok(token)
}

pub fn normalize_role(raw: &str) -> Result<String, String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == ROLE_AGENT {
        Ok(ROLE_AGENT.to_owned())
    } else if lower == ROLE_REVIEWER {
        Ok(ROLE_REVIEWER.to_owned())
    } else if lower == ROLE_LEAD || lower == ROLE_DIRECTOR {
        Ok(ROLE_LEAD.to_owned())
    } else if lower == ROLE_OWNER {
        Ok(ROLE_OWNER.to_owned())
    } else {
        Err(format!(
            "unknown token role {:?} (expected {ROLE_AGENT}, {ROLE_REVIEWER}, {ROLE_LEAD}, or {ROLE_OWNER})",
            crate::bounds::echo(raw)
        ))
    }
}

fn is_valid_token_id(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn encode_base64url_unpadded(bytes: &[u8]) -> String {
    let b64 = specula_core::base64::encode(bytes);
    b64.trim_end_matches('=')
        .bytes()
        .map(|b| match b {
            b'+' => '-',
            b'/' => '_',
            other => other as char,
        })
        .collect()
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let bytes = hex.as_bytes();
    for i in 0..32 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn capabilities_to_json(c: Capabilities) -> Json {
    Json::obj([
        ("native", Json::Bool(c.native)),
        ("window", Json::Bool(c.window)),
        ("source", Json::Bool(c.source)),
        ("disk", Json::Bool(c.disk)),
    ])
}

fn capabilities_from_json(v: &Json) -> Result<Capabilities, String> {
    if v.as_object().is_none() {
        return Err("'capabilities' must be a JSON object".to_owned());
    }
    Ok(Capabilities {
        native: v.get("native").and_then(Json::as_bool).unwrap_or(false),
        window: v.get("window").and_then(Json::as_bool).unwrap_or(false),
        source: v.get("source").and_then(Json::as_bool).unwrap_or(false),
        disk: v.get("disk").and_then(Json::as_bool).unwrap_or(false),
    })
}

fn rate_to_json(r: RateLimits) -> Json {
    Json::obj([
        ("calls_per_sec", Json::from(r.calls_per_sec)),
        ("max_in_flight", Json::from(r.max_in_flight)),
        ("bytes_per_min", Json::from(r.bytes_per_min)),
        ("captures_per_min", Json::from(r.captures_per_min)),
        ("write_ops_per_min", Json::from(r.write_ops_per_min)),
        ("disk_quota_mb", Json::from(r.disk_quota_mb)),
    ])
}

fn rate_u32(v: &Json, field: &str, default: u32) -> Result<u32, String> {
    match v.get(field) {
        None | Some(Json::Null) => Ok(default),
        Some(val) => {
            let raw = val
                .as_u64()
                .ok_or_else(|| format!("rate.{field} must be a non-negative integer"))?;
            u32::try_from(raw).map_err(|_| format!("rate.{field} ({raw}) exceeds u32::MAX"))
        }
    }
}

fn rate_u64(v: &Json, field: &str, default: u64) -> Result<u64, String> {
    match v.get(field) {
        None | Some(Json::Null) => Ok(default),
        Some(val) => val
            .as_u64()
            .ok_or_else(|| format!("rate.{field} must be a non-negative integer")),
    }
}

fn rate_from_json(v: &Json) -> Result<RateLimits, String> {
    if v.as_object().is_none() {
        return Err("'rate' must be a JSON object".to_owned());
    }
    Ok(RateLimits {
        calls_per_sec: rate_u32(v, "calls_per_sec", DEFAULT_REMOTE_RATE.calls_per_sec)?,
        max_in_flight: rate_u32(v, "max_in_flight", DEFAULT_REMOTE_RATE.max_in_flight)?,
        bytes_per_min: rate_u64(v, "bytes_per_min", DEFAULT_REMOTE_RATE.bytes_per_min)?,
        captures_per_min: rate_u32(v, "captures_per_min", DEFAULT_REMOTE_RATE.captures_per_min)?,
        write_ops_per_min: rate_u32(v, "write_ops_per_min", DEFAULT_REMOTE_RATE.write_ops_per_min)?,
        disk_quota_mb: rate_u64(v, "disk_quota_mb", DEFAULT_REMOTE_RATE.disk_quota_mb)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("specula-tokens-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("tokens.json")
    }

    #[test]
    fn issue_token_format_and_expiry_cap() {
        let spec = NewTokenSpec {
            name: "builder_1".into(),
            role: ROLE_AGENT.into(),
            expires_days: 7,
            ..Default::default()
        };
        let issued = issue_token(&spec, 1_700_000_000).unwrap();
        let parts: Vec<&str> = issued.raw_token.splitn(3, '_').collect();
        assert_eq!(parts.len(), 3, "{}", issued.raw_token);
        assert_eq!(parts[0], "spc");
        assert_eq!(parts[1].len(), 12);
        assert_eq!(parts[1], issued.record.id);
        assert_eq!(parts[2].len(), 43);
        assert!(parts[2].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_eq!(issued.record.sha256.len(), 64);

        // Hard 30-day expiry cap: 0 and 31 are both refused.
        for bad_days in [0, 31, 365] {
            let bad = NewTokenSpec { expires_days: bad_days, ..spec.clone() };
            assert!(issue_token(&bad, 1_700_000_000).is_err(), "expected refusal for {bad_days} days");
        }
    }

    #[test]
    fn remote_lead_defaults_and_remote_owner_refusal() {
        let now = 1_700_000_000;
        let lead_spec = NewTokenSpec {
            name: "lee".into(),
            role: ROLE_LEAD.into(),
            expires_days: 7,
            ..Default::default()
        };
        let lead = issue_token(&lead_spec, now).unwrap();
        let owner_spec = NewTokenSpec {
            name: "boss".into(),
            role: ROLE_OWNER.into(),
            expires_days: 7,
            ..Default::default()
        };
        let owner = issue_token(&owner_spec, now).unwrap();

        let store = TokenStore::from_records(vec![lead.record.clone(), owner.record.clone()], true, false);
        let auth = store.authenticate_at(Some(&format!("Bearer {}", lead.raw_token)), now + 10).unwrap();
        assert_eq!(auth.granted_role.as_deref(), Some(ROLE_LEAD));
        assert!(auth.remote);
        assert!(!auth.capabilities.native && !auth.capabilities.window && !auth.capabilities.source);

        // Remote owner token refused unless allow_remote_owner=true.
        let err = store
            .authenticate_at(Some(&format!("Bearer {}", owner.raw_token)), now + 10)
            .unwrap_err();
        assert_eq!(err.status, 403);
        assert!(!err.message.contains(&owner.raw_token), "secret leaked in error");

        let store_allow = TokenStore::from_records(vec![owner.record], true, true);
        let ok = store_allow
            .authenticate_at(Some(&format!("Bearer {}", owner.raw_token)), now + 10)
            .unwrap();
        assert_eq!(ok.granted_role.as_deref(), Some(ROLE_OWNER));
    }

    #[test]
    fn cli_new_list_revoke_and_hot_reload_eviction() {
        let file = scratch_file("hotreload");
        let spec = NewTokenSpec {
            name: "scout".into(),
            role: ROLE_AGENT.into(),
            tools: Some(vec!["world".into(), "sight".into()]),
            world_scopes: vec!["/courtyard".into()],
            expires_days: 5,
            max_sessions: 3,
            rate: RateLimits { calls_per_sec: 10, max_in_flight: 4, ..Default::default() },
            ..Default::default()
        };
        let created = cli_token_new(&file, &spec).unwrap();
        let raw = created.get("token").and_then(Json::as_str).unwrap().to_owned();
        let id = created.get("id").and_then(Json::as_str).unwrap().to_owned();

        // Disk file stores ONLY hash, never raw secret.
        let disk_text = std::fs::read_to_string(&file).unwrap();
        assert!(!disk_text.contains(&raw), "raw secret must never be written to disk");
        assert!(disk_text.contains(TOKENS_FORMAT));

        // cli_token_list exposes zero hashes and zero secrets.
        let listed = cli_token_list(&file).unwrap().to_string();
        assert!(!listed.contains(&raw) && !listed.contains("sha256"), "{listed}");
        assert!(listed.contains(&id));

        // TokenStore verifies live and hot-reloads on revoke!
        let store = TokenStore::open(file.clone(), true, false).unwrap();
        let auth = store.authenticate(Some(&format!("Bearer {raw}"))).unwrap();
        assert_eq!(auth.token_id.as_deref(), Some(id.as_str()));
        assert_eq!(auth.bound_name.as_deref(), Some("scout"));
        assert_eq!(auth.max_sessions, Some(3));
        assert!(store.is_token_active(&id));

        // Revoke on disk -> next protocol-thread authenticate hot-reloads, refuses authenticate,
        // and updates the in-memory table so is_token_active (zero disk I/O) flips to false.
        let rev = cli_token_revoke(&file, &id).unwrap();
        assert_eq!(rev.get("revoked"), Some(&Json::Bool(true)));
        // Before any protocol reload, is_token_active reads purely from memory (zero disk I/O).
        assert!(store.is_token_active(&id));
        let err = store.authenticate(Some(&format!("Bearer {raw}"))).unwrap_err();
        assert_eq!(err.status, 401);
        assert!(!err.message.contains(&raw), "secret leaked");
        assert!(!store.is_token_active(&id));

        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn reserved_and_invalid_names_rejected_on_issue_and_load() {
        let now = 1_700_000_000;
        for bad in ["", "window:owner", "operator", "physics", "engine:stray", "module:foo", " leading"] {
            let spec = NewTokenSpec {
                name: bad.into(),
                role: ROLE_AGENT.into(),
                expires_days: 7,
                ..Default::default()
            };
            assert!(issue_token(&spec, now).is_err(), "issue_token accepted {bad:?}");
        }
        // Forging a reserved or invalid name in tokens.json is also rejected on load.
        let valid = issue_token(
            &NewTokenSpec { name: "scout".into(), role: ROLE_AGENT.into(), expires_days: 7, ..Default::default() },
            now,
        )
        .unwrap();
        for bad in ["", "window:owner", "operator", "physics", "system"] {
            let mut rec = valid.record.to_json();
            rec.set("name", Json::from(bad));
            let doc = Json::obj([("format", Json::from(TOKENS_FORMAT)), ("tokens", Json::arr([rec]))]).to_pretty();
            assert!(parse_tokens_doc(&doc).is_err(), "parse_tokens_doc accepted {bad:?}");
        }
    }

    #[test]
    fn from_json_enforces_30_day_cap_and_u32_rate_overflow() {
        let now = 1_700_000_000u64;
        let valid = issue_token(
            &NewTokenSpec { name: "scout".into(), role: ROLE_AGENT.into(), expires_days: 7, ..Default::default() },
            now,
        )
        .unwrap();
        // 31 days in JSON is refused.
        let mut over = valid.record.to_json();
        over.set("expires_at_s", Json::from(now + 31 * SECONDS_PER_DAY));
        let doc = Json::obj([("format", Json::from(TOKENS_FORMAT)), ("tokens", Json::arr([over]))]).to_pretty();
        assert!(parse_tokens_doc(&doc).is_err(), "31-day lifetime must be refused");

        // created_at_s == 0 is refused.
        let mut zero_created = valid.record.to_json();
        zero_created.set("created_at_s", Json::from(0u64));
        let doc = Json::obj([("format", Json::from(TOKENS_FORMAT)), ("tokens", Json::arr([zero_created]))]).to_pretty();
        assert!(parse_tokens_doc(&doc).is_err(), "created_at_s == 0 must be refused");

        // expires_at_s <= created_at_s is refused.
        let mut inverted = valid.record.to_json();
        inverted.set("expires_at_s", Json::from(now));
        let doc = Json::obj([("format", Json::from(TOKENS_FORMAT)), ("tokens", Json::arr([inverted]))]).to_pretty();
        assert!(parse_tokens_doc(&doc).is_err(), "expires_at_s <= created_at_s must be refused");

        // 2^32 rate limit must be refused rather than truncating to 0 (unlimited).
        for field in ["calls_per_sec", "max_in_flight", "captures_per_min", "write_ops_per_min"] {
            let mut bad_rate = valid.record.to_json();
            bad_rate.set("rate", Json::obj([(field, Json::from(1u64 << 32))]));
            let doc = Json::obj([("format", Json::from(TOKENS_FORMAT)), ("tokens", Json::arr([bad_rate]))]).to_pretty();
            assert!(parse_tokens_doc(&doc).is_err(), "{field} = 2^32 must be refused");
        }
    }

    #[test]
    fn reload_detects_same_length_edit_and_fails_closed_on_delete_or_corruption() {
        let file = scratch_file("failclosed");
        let spec = NewTokenSpec {
            name: "scout".into(),
            role: ROLE_LEAD.into(),
            expires_days: 7,
            ..Default::default()
        };
        let created = cli_token_new(&file, &spec).unwrap();
        let raw = created.get("token").and_then(Json::as_str).unwrap().to_owned();
        let id = created.get("id").and_then(Json::as_str).unwrap().to_owned();
        let store = TokenStore::open(file.clone(), true, false).unwrap();
        assert!(store.authenticate(Some(&format!("Bearer {raw}"))).is_ok());

        // Same-length in-place edit (e.g. changing role from "lead" to "agent" padded with space
        // or changing one char in revoked) is picked up even without mtime advancing.
        let original = std::fs::read_to_string(&file).unwrap();
        let edited = original.replacen("\"role\": \"lead\"", "\"role\":\"agent\"", 1);
        assert_eq!(original.len(), edited.len());
        std::fs::write(&file, &edited).unwrap();
        let auth = store.authenticate(Some(&format!("Bearer {raw}"))).unwrap();
        assert_eq!(auth.granted_role, None, "same-length edit must reload");

        // Corrupting the file fails closed (no stale cached tokens accepted).
        std::fs::write(&file, "{corrupt json").unwrap();
        assert!(store.authenticate(Some(&format!("Bearer {raw}"))).is_err());
        assert!(!store.is_token_active(&id));

        // Restoring valid file recovers cleanly.
        std::fs::write(&file, &original).unwrap();
        assert!(store.authenticate(Some(&format!("Bearer {raw}"))).is_ok());

        // Deleting the file fails closed.
        std::fs::remove_file(&file).unwrap();
        assert!(store.authenticate(Some(&format!("Bearer {raw}"))).is_err());
        assert!(!store.is_token_active(&id));

        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn rate_from_json_defaults_omitted_fields_to_safe_remote_defaults() {
        let partial = Json::obj([("calls_per_sec", Json::from(10u64))]);
        let r = rate_from_json(&partial).unwrap();
        assert_eq!(r.calls_per_sec, 10);
        assert_eq!(r.max_in_flight, DEFAULT_REMOTE_RATE.max_in_flight);
        assert_eq!(r.bytes_per_min, DEFAULT_REMOTE_RATE.bytes_per_min);
        assert_eq!(r.captures_per_min, DEFAULT_REMOTE_RATE.captures_per_min);
        assert_eq!(r.write_ops_per_min, DEFAULT_REMOTE_RATE.write_ops_per_min);
        assert_eq!(r.disk_quota_mb, DEFAULT_REMOTE_RATE.disk_quota_mb);
        assert!(r.max_in_flight > 0 && r.bytes_per_min > 0 && r.disk_quota_mb > 0);

        // Explicit 0 is still honored when the operator deliberately requests unlimited.
        let explicit_zero = Json::obj([
            ("calls_per_sec", Json::from(10u64)),
            ("disk_quota_mb", Json::from(0u64)),
        ]);
        let r2 = rate_from_json(&explicit_zero).unwrap();
        assert_eq!(r2.disk_quota_mb, 0);
        assert_eq!(r2.write_ops_per_min, DEFAULT_REMOTE_RATE.write_ops_per_min);
    }
}
