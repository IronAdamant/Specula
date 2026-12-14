//! Specula agent protocol: MCP (Model Context Protocol) served over HTTP/HTTPS.
//!
//! Implements the MCP **Streamable HTTP** transport subset agents need, on `std::net` + OS TLS
//! (`specula-sys::tls`) only:
//!
//! - `POST /mcp` with one JSON-RPC 2.0 message per request (`Content-Type: application/json`).
//!   Requests get a single `application/json` response; notifications and responses get `202 Accepted`.
//! - `initialize` creates a session and returns its id in the `Mcp-Session-Id` header; later requests
//!   must send it (missing → 400, unknown → 404). `DELETE /mcp` ends a session. `GET /mcp` → 405
//!   (no server-initiated SSE stream yet). The URL's query (`/mcp?tools=world,sight`) is handed to
//!   [`ToolHandler::session_opened`] at `initialize`.
//! - **Tool list changes** (`capabilities.tools.listChanged: true`): when a session's
//!   [`ToolHandler::list_version`] has changed since it last read `tools/list`, the answer to its
//!   next request (the call that changed it, or any later one) is a `text/event-stream` carrying
//!   `notifications/tools/list_changed` and then the response, as Streamable HTTP allows. Only
//!   clients whose `Accept` names `text/event-stream` get one; others see the change at their next
//!   `tools/list`.
//! - Methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`.
//!   Unknown method → JSON-RPC `-32601`; bad params / unknown tool → `-32602`.
//! - Security: loopback by default; non-loopback binding requires BOTH an [`Authenticator`] and
//!   OS TLS ([`ServerConfig::tls`]). Rejects disallowed `Host` and `Origin` headers with `403`
//!   (DNS-rebinding protection), supports pre-route bare `401` responses, per-IP and per-token
//!   connection/session caps, live token revocation eviction, and an operator kill switch.
//!
//! Tool names must match `^[a-zA-Z0-9_-]{1,64}$` (Claude Code rejects others) — e.g. `world_spawn`.
//!
//! Revision targeted: **2025-11-25** (the latest session-based revision; `2025-06-18` and
//! `2025-03-26` are also accepted). Revision 2026-07-28 drops `initialize` and sessions; per its
//! backward-compatibility rules a dual-era client that probes with a modern request gets a plain
//! `400` here and falls back to `initialize`.
//!
//! Limits: request bodies up to 16 MiB (`413` beyond); idle connections close after 60 s;
//! at most 256 concurrent connections (beyond that, a proper `503` with `Retry-After: 1`, never a
//! reset) and 1024 open sessions (oldest evicted).

#![forbid(unsafe_code)]

mod auth;
mod http;
mod mcp;
mod server;

pub use auth::{
    AuthError, Authenticator, Capabilities, DoorCheck, DoorEvent, DoorEventKind, DoorHook, LoopbackOpen, RateLimits,
    SessionAuth,
};

use specula_core::Json;
use std::fmt;
use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::JoinHandle;

/// Protocol revisions accepted in `initialize` and the `MCP-Protocol-Version` header, newest first.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];

/// Answered in `initialize` when the client asks for a revision we do not support.
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";

/// Default per-IP concurrent connection cap.
pub const DEFAULT_MAX_CONNS_PER_IP: usize = 32;
/// Default per-token concurrent connection cap.
pub const DEFAULT_MAX_CONNS_PER_TOKEN: usize = 16;

/// Whether `name` matches `^[a-zA-Z0-9_-]{1,64}$` (tools with other names are not listed).
pub fn is_valid_tool_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Clone)]
pub struct ServerConfig {
    /// e.g. `127.0.0.1:7471`. Use port 0 in tests for an ephemeral port.
    pub bind: String,
    pub server_name: String,
    pub server_version: String,
    /// Sent in the `initialize` result to guide agents.
    pub instructions: Option<String>,
    /// Optional HTTP request authenticator (`None` defaults to [`LoopbackOpen`]).
    pub authenticator: Option<Arc<dyn Authenticator>>,
    /// Extra allowed `Host` header values. Loopback binds auto-allow `localhost`, `127.0.0.1`,
    /// and `[::1]`; non-loopback binds allow only their bound concrete IP (never `0.0.0.0` or
    /// `[::]`) and explicit `allowed_hosts` entries. Anything else is rejected with bare `403` +
    /// door callback.
    pub allowed_hosts: Vec<String>,
    /// Optional OS TLS server acceptor (Windows SChannel via `specula-sys::tls`).
    pub tls: Option<specula_sys::tls::TlsServerAcceptor>,
    /// Maximum concurrent TCP connections allowed from one peer IP (`0` = unlimited).
    pub max_conns_per_ip: usize,
    /// Maximum concurrent TCP connections allowed for one authenticated token (`0` = unlimited).
    pub max_conns_per_token: usize,
    /// When `true`, unauthenticated requests receive a bare `401 Unauthorized` +
    /// `WWW-Authenticate: Bearer` BEFORE route/method/JSON-RPC parsing (leaking zero engine info).
    pub require_auth_before_route: bool,
    /// Optional callback receiving transport-door security events (`Channel::Door`).
    pub door_hook: Option<DoorHook>,
    /// Optional per-IP backoff check returning `Some(retry_after_s)` when an IP is backed off.
    pub door_check: Option<DoorCheck>,
}

impl Default for ServerConfig {
    fn default() -> ServerConfig {
        ServerConfig {
            bind: "127.0.0.1:0".into(),
            server_name: "specula".into(),
            server_version: env!("CARGO_PKG_VERSION").into(),
            instructions: None,
            authenticator: None,
            allowed_hosts: Vec::new(),
            tls: None,
            max_conns_per_ip: DEFAULT_MAX_CONNS_PER_IP,
            max_conns_per_token: DEFAULT_MAX_CONNS_PER_TOKEN,
            require_auth_before_route: false,
            door_hook: None,
            door_check: None,
        }
    }
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerConfig")
            .field("bind", &self.bind)
            .field("server_name", &self.server_name)
            .field("server_version", &self.server_version)
            .field("instructions", &self.instructions)
            .field("authenticator", &self.authenticator.as_ref().map(|_| "<authenticator>"))
            .field("allowed_hosts", &self.allowed_hosts)
            .field("tls", &self.tls.as_ref().map(|_| "<tls>"))
            .field("max_conns_per_ip", &self.max_conns_per_ip)
            .field("max_conns_per_token", &self.max_conns_per_token)
            .field("require_auth_before_route", &self.require_auth_before_route)
            .field("door_hook", &self.door_hook.as_ref().map(|_| "<door_hook>"))
            .field("door_check", &self.door_check.as_ref().map(|_| "<door_check>"))
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// JSON Schema object for the arguments.
    pub input_schema: Json,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    /// MCP image content: `{"type":"image","mimeType":…,"data":<base64>}`.
    Image { mime_type: String, data_base64: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolOutput {
    pub content: Vec<Content>,
    /// Tool-level failure (reported to the agent as `isError: true`, not a JSON-RPC error).
    pub is_error: bool,
}

impl ToolOutput {
    pub fn text(text: impl Into<String>) -> ToolOutput {
        ToolOutput { content: vec![Content::Text(text.into())], is_error: false }
    }

    pub fn error(text: impl Into<String>) -> ToolOutput {
        ToolOutput { content: vec![Content::Text(text.into())], is_error: true }
    }
}

/// One connected agent (created by `initialize`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub client_name: String,
    pub client_version: String,
    /// Negotiated MCP protocol version.
    pub protocol_version: String,
    /// Verified authentication attributes from the server's [`Authenticator`] (default: empty).
    pub auth: SessionAuth,
}

/// Implemented by the engine. Called from server threads, possibly concurrently.
///
/// Only `tools` and `call` are required; the rest give each session its own tool list (a scope):
/// `session_opened` reads the connect-time options from the URL, `tools_for` answers that
/// session's `tools/list`, and when `list_version` changes the server tells the session with
/// `notifications/tools/list_changed` (see [`crate`]'s docs).
pub trait ToolHandler: Send + Sync + 'static {
    /// Every tool (what `tools/call` accepts, whether or not a session lists it).
    fn tools(&self) -> Vec<ToolDef>;
    fn call(&self, session: &SessionInfo, name: &str, arguments: &Json) -> ToolOutput;

    /// The tools `session`'s `tools/list` shows (default: all of them).
    fn tools_for(&self, _session: &SessionInfo) -> Vec<ToolDef> {
        self.tools()
    }

    /// Whether a tool of this name exists (`tools/call` refuses others with -32602). Override it
    /// when building [`ToolHandler::tools`] is costly: it is asked on every call.
    fn has_tool(&self, name: &str) -> bool {
        self.tools().iter().any(|t| t.name == name)
    }

    /// A session was created by `initialize` posted to `/mcp?<query>` (`query` without the `?`,
    /// empty when there was none). `Err(message)` refuses the `initialize` with that message (the
    /// session isn't created), so a client with a mistyped option finds out when it connects.
    fn session_opened(&self, _session: &SessionInfo, _query: &str) -> Result<(), String> {
        Ok(())
    }

    /// The session with this id ended: a client's `DELETE`, or the server evicting it past its
    /// session limit. Per-session state kept for it can go.
    fn session_closed(&self, _session_id: &str) {}

    /// The `instructions` the `initialize` result gives `session`, made at the handshake from
    /// the handler's state then (`None`: [`ServerConfig::instructions`], a fixed text). Asked
    /// after [`ToolHandler::session_opened`] accepted the session.
    fn instructions(&self, _session: &SessionInfo) -> Option<String> {
        None
    }

    /// Changes whenever `session`'s tool list does; the server then sends the session
    /// `notifications/tools/list_changed` (default: never changes).
    fn list_version(&self, _session: &SessionInfo) -> u64 {
        0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolError {
    pub message: String,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProtocolError {}

/// Cloneable handle to the server's runtime remote kill switch.
///
/// Triggering [`KillSwitch::kill_remote_sessions`] immediately disables remote/token traffic
/// (`503 Service Unavailable`), shuts down active remote sockets, and evicts remote sessions
/// while leaving local loopback / window human sessions alive.
#[derive(Clone)]
pub struct KillSwitch {
    shared: Arc<server::Shared>,
}

impl fmt::Debug for KillSwitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KillSwitch")
            .field("remote_killed", &self.is_remote_killed())
            .finish()
    }
}

impl KillSwitch {
    /// Immediately kills all active remote sessions, closes remote sockets, and refuses further
    /// remote requests with `503` while keeping local loopback/window traffic alive.
    pub fn kill_remote_sessions(&self) -> usize {
        self.shared.kill_remote_sessions()
    }

    /// Whether the remote kill switch has been tripped.
    pub fn is_remote_killed(&self) -> bool {
        self.shared.is_remote_killed()
    }
}

/// Running server: an accept thread plus one thread per connection.
///
/// Dropping a `Server` shuts it down like [`Server::shutdown`].
pub struct Server {
    local_addr: SocketAddr,
    shared: Arc<server::Shared>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Binds `config.bind` and starts serving.
    ///
    /// Non-loopback addresses are refused unless BOTH [`ServerConfig::authenticator`] AND
    /// [`ServerConfig::tls`] are provided.
    pub fn start(config: ServerConfig, handler: Arc<dyn ToolHandler>) -> Result<Server, ProtocolError> {
        let err = |message: String| ProtocolError { message };
        let addrs: Vec<SocketAddr> = config
            .bind
            .to_socket_addrs()
            .map_err(|e| err(format!("invalid bind address {:?}: {e}", config.bind)))?
            .collect();
        if addrs.is_empty() {
            return Err(err(format!("bind address {:?} resolved to nothing", config.bind)));
        }
        if let Some(bad) = addrs.iter().find(|a| !a.ip().is_loopback()) {
            if config.authenticator.is_none() || config.tls.is_none() {
                return Err(err(format!(
                    "refusing to bind {bad} (from {:?}): binding a non-loopback address requires BOTH token authentication and OS TLS (no bypass exists). Prefer keeping Specula bound to loopback (127.0.0.1) behind a Tailscale, SSH, or WireGuard tunnel first.",
                    config.bind
                )));
            }
        }
        let listener = TcpListener::bind(&addrs[..]).map_err(|e| err(format!("bind {:?} failed: {e}", config.bind)))?;
        let local_addr = listener.local_addr().map_err(|e| err(format!("local_addr failed: {e}")))?;
        let tls = config.tls.clone();
        let max_conns_per_ip = config.max_conns_per_ip;
        let enforce_loopback_ip_cap = config.authenticator.is_some()
            || config.require_auth_before_route
            || config.max_conns_per_ip != DEFAULT_MAX_CONNS_PER_IP;
        let max_conns_per_token = config.max_conns_per_token;
        let remote_killed = Arc::new(AtomicBool::new(false));
        let state = mcp::State::new_with_transport(config, handler, Some(local_addr.ip()), Arc::clone(&remote_killed));
        let shared = Arc::new(server::Shared::new_with_limits(
            state,
            tls,
            max_conns_per_ip,
            enforce_loopback_ip_cap,
            max_conns_per_token,
            remote_killed,
        ));
        let accept = server::spawn_accept(listener, Arc::clone(&shared))
            .map_err(|e| err(format!("could not spawn the accept thread: {e}")))?;
        Ok(Server { local_addr, shared, accept: Some(accept) })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Returns a cloneable [`KillSwitch`] handle for cutting off remote sessions at runtime.
    pub fn kill_switch(&self) -> KillSwitch {
        KillSwitch { shared: Arc::clone(&self.shared) }
    }

    /// Immediately kills active remote/non-loopback sessions and blocks new remote traffic with
    /// `503` while leaving local loopback / window sessions alive. Returns the number of evicted
    /// sessions.
    pub fn kill_remote_sessions(&self) -> usize {
        self.shared.kill_remote_sessions()
    }

    /// Sessions used in the last 30 minutes, oldest first (idle ones stay valid but are not listed).
    pub fn sessions(&self) -> Vec<SessionInfo> {
        self.shared.state.sessions()
    }

    /// Every open session, idle ones included (an idle session can still make calls), oldest
    /// first. Identity and claims go by these.
    pub fn all_sessions(&self) -> Vec<SessionInfo> {
        self.shared.state.all_sessions()
    }

    /// Stop accepting, close connections, join threads.
    ///
    /// Waits for tool calls already running to return, and their answers are written before
    /// their connections close (a call that was applied says so to its caller). A request that
    /// arrives after this began is not begun.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(accept) = self.accept.take() {
            server::stop(&self.shared, self.local_addr, accept);
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names() {
        for ok in ["world_spawn", "sight-frame", "A1", &"a".repeat(64)] {
            assert!(is_valid_tool_name(ok), "{ok}");
        }
        for bad in ["", "world.spawn", "has space", "é", &"a".repeat(65)] {
            assert!(!is_valid_tool_name(bad), "{bad}");
        }
    }
}
