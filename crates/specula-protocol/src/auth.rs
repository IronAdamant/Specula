//! Authentication and door-event seam for the MCP server (Part 9 `P9-B` / Track A).
//!
//! By default ([`LoopbackOpen`]), loopback connections carry a default [`SessionAuth`] (no token,
//! `remote = false`, all capabilities enabled, unlimited rate limits) so existing loopback
//! behavior is unchanged. Token-based and remote transports plug in a custom [`Authenticator`]
//! via [`crate::ServerConfig::authenticator`].

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

/// Fine-grained capabilities granted to a session by its token (all `true` under [`LoopbackOpen`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Native code module tools (`logic_build`, `logic_reload`, `logic_unload`).
    pub native: bool,
    /// Human window interaction / capture tools (`window_view`, `editor_input`, `review_screen`).
    pub window: bool,
    /// Project source modification tools (`project_write`, `project_patch`, `project_upload`).
    pub source: bool,
    /// Disk / world-save tools (`disk_prune`, `world_save`, `save_write`).
    pub disk: bool,
}

impl Capabilities {
    /// All capabilities enabled (default for local [`LoopbackOpen`] sessions).
    pub const fn all() -> Capabilities {
        Capabilities { native: true, window: true, source: true, disk: true }
    }

    /// No privileged capabilities enabled (baseline for remote agents).
    pub const fn none() -> Capabilities {
        Capabilities { native: false, window: false, source: false, disk: false }
    }
}

impl Default for Capabilities {
    fn default() -> Capabilities {
        Capabilities::all()
    }
}

/// Per-token rate and quota limits (`0` = unlimited, the default under [`LoopbackOpen`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RateLimits {
    /// Maximum tool calls per second (burst = `calls_per_sec`).
    pub calls_per_sec: u32,
    /// Maximum concurrent in-flight tool calls.
    pub max_in_flight: u32,
    /// Maximum request + response payload bytes per minute.
    pub bytes_per_min: u64,
    /// Maximum GPU/image capture calls per minute.
    pub captures_per_min: u32,
    /// Maximum mutating world/project write calls per minute.
    pub write_ops_per_min: u32,
    /// Maximum cumulative disk / artifact quota in MiB.
    pub disk_quota_mb: u64,
}

impl RateLimits {
    /// True when every limit is `0` (unlimited).
    pub const fn is_unlimited(&self) -> bool {
        self.calls_per_sec == 0
            && self.max_in_flight == 0
            && self.bytes_per_min == 0
            && self.captures_per_min == 0
            && self.write_ops_per_min == 0
            && self.disk_quota_mb == 0
    }
}

/// Verified authentication attributes attached to a [`crate::SessionInfo`].
///
/// Populated exclusively by the server's [`Authenticator`] (never from JSON-RPC params or
/// agent-supplied fields). Under [`LoopbackOpen`] this is [`SessionAuth::default`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAuth {
    /// Stable identifier of the presented token (never the raw secret).
    pub token_id: Option<String>,
    /// Operator-verified authority role granted to this token (e.g. `owner`, `lead`, `reviewer`).
    pub granted_role: Option<String>,
    /// Optional agent name this token is bound to (the session may only act as this name).
    pub bound_name: Option<String>,
    /// True when authenticated via a remote/token policy (triggers path scrubbing & kill switch).
    pub remote: bool,
    /// Fine-grained capabilities granted to this session.
    pub capabilities: Capabilities,
    /// Optional tool/family allow-list cap from the token (a session cannot widen past it).
    pub allowed_tools: Option<Vec<String>>,
    /// Optional world entity path prefixes the token may access (empty = unrestricted).
    pub world_scopes: Vec<String>,
    /// Maximum concurrent MCP sessions allowed for this token (`None` = unlimited).
    pub max_sessions: Option<usize>,
    /// Per-token rate and quota limits (`0` fields = unlimited).
    pub rate: RateLimits,
}

impl SessionAuth {
    /// Identity key equality for session ownership checks (`Mcp-Session-Id` belongs to the same
    /// authenticated identity even when a token's role, bound name, quotas, or capabilities
    /// hot-reload).
    pub(crate) fn same_identity(&self, other: &SessionAuth) -> bool {
        if self.token_id.is_some() || other.token_id.is_some() {
            self.token_id == other.token_id
        } else {
            self.granted_role == other.granted_role && self.bound_name == other.bound_name
        }
    }
}

/// Why an [`Authenticator`] rejected an HTTP request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthError {
    /// HTTP status code (`401` Unauthorized or `403` Forbidden).
    pub status: u16,
    /// Secret-free error message returned to the client.
    pub message: String,
}

impl AuthError {
    pub fn unauthorized(message: impl Into<String>) -> AuthError {
        AuthError { status: 401, message: message.into() }
    }

    pub fn forbidden(message: impl Into<String>) -> AuthError {
        AuthError { status: 403, message: message.into() }
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HTTP {}: {}", self.status, self.message)
    }
}

impl std::error::Error for AuthError {}

/// Verifies incoming MCP HTTP requests from their `Authorization` header.
///
/// Implementations must never log or echo raw tokens or secrets in [`AuthError::message`] or
/// [`SessionAuth::token_id`].
pub trait Authenticator: Send + Sync {
    fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError>;

    /// Whether a previously issued `token_id` is still active (not revoked and not expired).
    /// Returning `false` causes the server to evict active sessions for that token immediately.
    fn is_token_active(&self, _token_id: &str) -> bool {
        true
    }
}

/// Default loopback authenticator: admits every request with [`SessionAuth::default`].
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopbackOpen;

impl Authenticator for LoopbackOpen {
    fn authenticate(&self, _authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
        Ok(SessionAuth::default())
    }
}

/// Kind of HTTP/transport-door security event reported to [`crate::ServerConfig::door_hook`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorEventKind {
    AuthFailed,
    BadHost,
    BadOrigin,
    RateLimited,
    TokenRevoked,
    ConnCap,
    RemoteKilled,
}

impl DoorEventKind {
    pub const fn name(self) -> &'static str {
        match self {
            DoorEventKind::AuthFailed => "auth_failed",
            DoorEventKind::BadHost => "bad_host",
            DoorEventKind::BadOrigin => "bad_origin",
            DoorEventKind::RateLimited => "rate_limited",
            DoorEventKind::TokenRevoked => "token_revoked",
            DoorEventKind::ConnCap => "conn_cap",
            DoorEventKind::RemoteKilled => "remote_killed",
        }
    }
}

/// One transport-door security event (never contains raw token secrets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorEvent {
    pub kind: DoorEventKind,
    pub peer_ip: Option<IpAddr>,
    pub token_id: Option<String>,
    pub detail: String,
}

/// Callback fed with transport-door security events (used by the engine's `Channel::Door`).
pub type DoorHook = Arc<dyn Fn(DoorEvent) + Send + Sync>;

/// Per-IP backoff predicate: returns `Some(retry_after_seconds)` when `ip` is backed off.
pub type DoorCheck = Arc<dyn Fn(IpAddr) -> Option<u64> + Send + Sync>;
