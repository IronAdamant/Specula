//! MCP over Streamable HTTP: request routing, JSON-RPC 2.0 framing, lifecycle and tools.
//!
//! [`State::handle`] maps one complete HTTP request to one HTTP response; it knows nothing about
//! sockets, which keeps the protocol logic testable and the connection loop small.

use crate::http::{Head, Request, Response};
use crate::{
    is_valid_tool_name, Authenticator, Content, DoorEvent, DoorEventKind, LoopbackOpen, ServerConfig, SessionAuth,
    SessionInfo, ToolHandler, ToolOutput, LATEST_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS,
};
use specula_core::Json;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::net::IpAddr;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The MCP endpoint path.
pub(crate) const ENDPOINT: &str = "/mcp";

/// Open sessions beyond this evict the oldest (a local client looping on `initialize` cannot
/// grow memory without bound).
const MAX_SESSIONS: usize = 1024;

/// Sessions unused for this long are left out of [`State::sessions`] (agent listings), so agents
/// that went away without `DELETE` stop being shown. They stay valid: an agent returning after a
/// long pause carries on in the same session. (Memory stays bounded by [`MAX_SESSIONS`].)
const SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

// JSON-RPC 2.0 error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
/// Implementation-defined server error used for transport-level rejections (as the reference
/// TypeScript SDK does), so dual-era clients do not mistake them for modern MCP errors.
const TRANSPORT_ERROR: i64 = -32000;
/// Unknown / expired session (same code as the reference SDK).
const SESSION_NOT_FOUND: i64 = -32001;

/// Outcome of pre-body HTTP head validation (kill switch, door backoff, auth, Host/Origin).
pub(crate) struct HeadCheck {
    pub pre_auth: Option<SessionAuth>,
    pub token_id: Option<String>,
    pub is_remote: bool,
}

pub(crate) struct State {
    config: ServerConfig,
    has_custom_auth: bool,
    authenticator: Arc<dyn Authenticator>,
    handler: Arc<dyn ToolHandler>,
    sessions: Mutex<Sessions>,
    /// Tool names already reported as invalid (warn once, not on every `tools/list`).
    warned_names: Mutex<HashSet<String>>,
    id_counter: AtomicU64,
    bound_ip: Option<IpAddr>,
    remote_killed: Arc<AtomicBool>,
}

/// One open session.
struct Open {
    /// Creation sequence (listing order).
    seq: u64,
    info: SessionInfo,
    /// Its last request.
    used: Instant,
    /// The handler's [`ToolHandler::list_version`] the session last saw (in `tools/list`, or
    /// told about with `notifications/tools/list_changed`).
    listed: u64,
    /// True if created over a non-loopback socket or a remote-authenticated token.
    remote: bool,
}

#[derive(Default)]
struct Sessions {
    /// id → the session.
    map: HashMap<String, Open>,
    next_seq: u64,
}

/// A classified JSON-RPC message.
enum Message<'a> {
    Request { id: &'a Json, method: &'a str, params: Option<&'a Json> },
    Notification,
    Response,
}

/// Rejection of a message that is not valid JSON-RPC; `id` is echoed when it could be read.
struct Invalid {
    id: Json,
    message: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Handlers run under catch_unwind, so poisoning only follows a bug in this crate; the data
    // (a session map) stays consistent either way.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    #[cfg(test)]
    pub fn new(config: ServerConfig, handler: Arc<dyn ToolHandler>) -> State {
        State::new_with_transport(config, handler, None, Arc::new(AtomicBool::new(false)))
    }

    pub fn new_with_transport(
        config: ServerConfig,
        handler: Arc<dyn ToolHandler>,
        bound_ip: Option<IpAddr>,
        remote_killed: Arc<AtomicBool>,
    ) -> State {
        let has_custom_auth = config.authenticator.is_some();
        let authenticator = config.authenticator.clone().unwrap_or_else(|| Arc::new(LoopbackOpen));
        State {
            config,
            has_custom_auth,
            authenticator,
            handler,
            sessions: Mutex::new(Sessions::default()),
            warned_names: Mutex::new(HashSet::new()),
            id_counter: AtomicU64::new(0),
            bound_ip,
            remote_killed,
        }
    }

    pub(crate) fn require_auth_before_route(&self) -> bool {
        self.config.require_auth_before_route
    }

    pub(crate) fn emit_door(
        &self,
        kind: DoorEventKind,
        peer_ip: Option<IpAddr>,
        token_id: Option<String>,
        detail: impl Into<String>,
    ) {
        if let Some(hook) = &self.config.door_hook {
            let ev = DoorEvent { kind, peer_ip, token_id, detail: detail.into() };
            let _ = specula_core::trace::catch_unwind(AssertUnwindSafe(|| hook(ev)));
        }
    }

    fn door_backoff(&self, peer_ip: IpAddr) -> Option<u64> {
        let check = self.config.door_check.as_ref()?;
        specula_core::trace::catch_unwind(AssertUnwindSafe(|| check(peer_ip))).ok().flatten()
    }

    fn token_active(&self, token_id: &str) -> bool {
        specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.authenticator.is_token_active(token_id)))
            .unwrap_or(false)
    }

    /// Evicts any sessions belonging to revoked/expired tokens.
    ///
    /// Called on protocol worker threads (request entry, `initialize`, `DELETE`) — NEVER on the
    /// engine thread (`sessions()` / `all_sessions()`) so custom authenticators cannot acquire
    /// disk locks or block the 60 FPS frame loop.
    pub fn prune_revoked_sessions(&self) {
        if !self.has_custom_auth {
            return;
        }
        let token_ids: Vec<String> = {
            let sessions = lock(&self.sessions);
            let mut unique = HashSet::new();
            for open in sessions.map.values() {
                if let Some(tid) = open.info.auth.token_id.as_deref() {
                    unique.insert(tid.to_owned());
                }
            }
            unique.into_iter().collect()
        };
        if token_ids.is_empty() {
            return;
        }
        let inactive: HashSet<String> = token_ids.into_iter().filter(|tid| !self.token_active(tid)).collect();
        if inactive.is_empty() {
            return;
        }
        let stale: Vec<(String, String)> = {
            let mut sessions = lock(&self.sessions);
            let to_drop: Vec<(String, String)> = sessions
                .map
                .iter()
                .filter_map(|(sid, open)| {
                    let tid = open.info.auth.token_id.as_deref()?;
                    inactive.contains(tid).then(|| (sid.clone(), tid.to_owned()))
                })
                .collect();
            for (sid, _) in &to_drop {
                sessions.map.remove(sid);
            }
            to_drop
        };
        for (sid, tid) in stale {
            self.closed(&sid);
            self.emit_door(DoorEventKind::TokenRevoked, None, Some(tid), "session evicted: token inactive");
        }
    }

    /// Evicts all sessions whose `token_id` matches `tid`.
    fn evict_token_sessions(&self, tid: &str, peer_ip: Option<IpAddr>) {
        let gone: Vec<String> = {
            let mut sessions = lock(&self.sessions);
            let ids: Vec<String> = sessions
                .map
                .iter()
                .filter(|(_, open)| open.info.auth.token_id.as_deref() == Some(tid))
                .map(|(sid, _)| sid.clone())
                .collect();
            for sid in &ids {
                sessions.map.remove(sid);
            }
            ids
        };
        for sid in gone {
            self.closed(&sid);
            self.emit_door(DoorEventKind::TokenRevoked, peer_ip, Some(tid.to_owned()), "session evicted: token revoked");
        }
    }

    /// Evicts all remote/non-loopback sessions (invoked by the kill switch).
    pub fn evict_remote_sessions(&self) -> usize {
        let gone: Vec<String> = {
            let mut sessions = lock(&self.sessions);
            let ids: Vec<String> = sessions
                .map
                .iter()
                .filter(|(_, open)| open.remote || open.info.auth.remote)
                .map(|(sid, _)| sid.clone())
                .collect();
            for sid in &ids {
                sessions.map.remove(sid);
            }
            ids
        };
        let n = gone.len();
        for sid in gone {
            self.closed(&sid);
        }
        n
    }

    /// Sessions used within [`SESSION_IDLE_TIMEOUT`], oldest first.
    ///
    /// Strictly in-memory (never invokes `Authenticator::is_token_active`) so 60 FPS engine-thread
    /// callers never block on disk or external auth locks.
    pub fn sessions(&self) -> Vec<SessionInfo> {
        let sessions = lock(&self.sessions);
        let now = Instant::now();
        let mut list: Vec<&Open> =
            sessions.map.values().filter(|o| now.duration_since(o.used) < SESSION_IDLE_TIMEOUT).collect();
        list.sort_by_key(|o| o.seq);
        list.into_iter().map(|o| o.info.clone()).collect()
    }

    /// Every open session, idle ones included (they stay usable), oldest first.
    ///
    /// Strictly in-memory (never invokes `Authenticator::is_token_active`) so 60 FPS engine-thread
    /// callers never block on disk or external auth locks.
    pub fn all_sessions(&self) -> Vec<SessionInfo> {
        let sessions = lock(&self.sessions);
        let mut list: Vec<&Open> = sessions.map.values().collect();
        list.sort_by_key(|o| o.seq);
        list.into_iter().map(|o| o.info.clone()).collect()
    }

    pub fn clear_sessions(&self) {
        lock(&self.sessions).map.clear();
    }

    /// Handles one HTTP request (without peer IP context — unit tests).
    #[cfg(test)]
    pub fn handle(&self, req: &Request) -> Response {
        match self.check_head(&req.head, None) {
            Ok(check) => self.handle_checked(req, None, check),
            Err(resp) => resp,
        }
    }

    /// Validates an HTTP request head BEFORE body framing, `100 Continue`, or reading any body
    /// bytes: kill switch, per-IP backoff, pre-body auth, and Host/Origin DNS-rebinding guards.
    pub(crate) fn check_head(&self, head: &Head, peer_ip: Option<IpAddr>) -> Result<HeadCheck, Response> {
        let peer_remote = peer_ip.is_some_and(|ip| !ip.is_loopback());

        // 1. Remote kill switch cuts off non-loopback peers immediately.
        if peer_remote && self.remote_killed.load(Ordering::SeqCst) {
            self.emit_door(DoorEventKind::RemoteKilled, peer_ip, None, "remote access disabled by kill switch");
            return Err(if self.config.require_auth_before_route {
                Response::new(503)
            } else {
                remote_killed_response()
            });
        }

        // 2. Per-IP door backoff (429 + Retry-After).
        if let Some(ip) = peer_ip {
            if let Some(retry_after_s) = self.door_backoff(ip) {
                let retry = retry_after_s.max(1);
                let resp = if self.config.require_auth_before_route {
                    Response::new(429).header("Retry-After", retry.to_string())
                } else {
                    error_response(429, TRANSPORT_ERROR, "Too Many Requests: IP temporarily backed off")
                        .header("Retry-After", retry.to_string())
                };
                return Err(resp);
            }
        }

        // 3. Pre-body authentication:
        //    - When `require_auth_before_route` is true, ALWAYS runs BEFORE Host/Origin, framing,
        //      and body reading, returning bare HTTP 401/403 with zero engine info or Host oracle.
        //    - Whenever a custom `authenticator` is configured (`has_custom_auth`), ALSO runs
        //      pre-body on every method and route so unauthenticated callers never trigger
        //      100-Continue or buffer up to 16 MiB before returning 401/404/405.
        //    - Under `LoopbackOpen` (`!require_auth_before_route && !has_custom_auth`), behavior
        //      is unchanged.
        let should_pre_auth = self.config.require_auth_before_route || self.has_custom_auth;
        let pre_auth = if should_pre_auth {
            let bare = self.config.require_auth_before_route;
            let auth = self.authenticate_head(head, peer_ip, bare)?;
            self.check_active_and_kill(&auth, peer_ip, peer_remote, bare)?;
            self.prune_revoked_sessions();
            Some(auth)
        } else {
            None
        };

        let token_id = pre_auth.as_ref().and_then(|a| a.token_id.clone());
        let is_remote = peer_remote || pre_auth.as_ref().is_some_and(|a| a.remote);

        // 4. Host and Origin validation (DNS-rebinding protection) BEFORE reading body, and strictly
        //    AFTER auth when `require_auth_before_route` is enabled. Rejects with bare 400/403
        //    (zero JSON-RPC envelope and never echoing raw Origin/Host).
        self.check_host_and_origin(head, peer_ip, token_id.as_deref())?;

        Ok(HeadCheck { pre_auth, token_id, is_remote })
    }

    fn check_host_and_origin(
        &self,
        head: &Head,
        peer_ip: Option<IpAddr>,
        token_id: Option<&str>,
    ) -> Result<(), Response> {
        let hosts: Vec<&str> = head.headers_named("host").collect();
        let non_loopback_server = self.bound_ip.is_some_and(|ip| !ip.is_loopback());
        let require_host = head.minor_version >= 1 || self.config.require_auth_before_route || non_loopback_server;
        if hosts.len() > 1 {
            self.emit_door(DoorEventKind::BadHost, peer_ip, token_id.map(str::to_owned), "multiple Host headers");
            return Err(Response::new(403));
        }
        if let Some(&host) = hosts.first() {
            if !host_allowed(host, self.bound_ip, &self.config.allowed_hosts) {
                self.emit_door(
                    DoorEventKind::BadHost,
                    peer_ip,
                    token_id.map(str::to_owned),
                    format!("disallowed Host {}", clip_echo(host)),
                );
                return Err(Response::new(403));
            }
        } else if require_host {
            self.emit_door(DoorEventKind::BadHost, peer_ip, token_id.map(str::to_owned), "missing Host header");
            return Err(Response::new(400));
        }

        let origins: Vec<&str> = head.headers_named("origin").collect();
        if origins.len() > 1 {
            self.emit_door(DoorEventKind::BadOrigin, peer_ip, token_id.map(str::to_owned), "multiple Origin headers");
            return Err(Response::new(403));
        }
        if let Some(&origin) = origins.first() {
            if !origin_allowed(origin) {
                self.emit_door(
                    DoorEventKind::BadOrigin,
                    peer_ip,
                    token_id.map(str::to_owned),
                    format!("disallowed Origin {}", clip_echo(origin)),
                );
                return Err(Response::new(403));
            }
        }
        Ok(())
    }

    /// Executes an HTTP request whose head already passed [`State::check_head`].
    pub(crate) fn handle_checked(&self, req: &Request, peer_ip: Option<IpAddr>, check: HeadCheck) -> Response {
        let peer_remote = peer_ip.is_some_and(|ip| !ip.is_loopback());
        // Re-verify liveness and kill switch in case revocation or kill switch fired while the
        // request body was in flight.
        if let Some(auth) = check.pre_auth.as_ref() {
            if let Err(resp) = self.check_active_and_kill(auth, peer_ip, peer_remote, self.config.require_auth_before_route) {
                return resp;
            }
        } else if peer_remote && self.remote_killed.load(Ordering::SeqCst) {
            self.emit_door(DoorEventKind::RemoteKilled, peer_ip, None, "remote access disabled by kill switch");
            return remote_killed_response();
        }

        if req.head.path() != ENDPOINT {
            return error_response(404, TRANSPORT_ERROR, format!("Not Found: the MCP endpoint is {ENDPOINT}"));
        }

        match req.head.method.as_str() {
            "POST" => self.post(req, peer_ip, peer_remote, check.pre_auth),
            "DELETE" => self.delete(req, peer_ip, peer_remote, check.pre_auth),
            _ => error_response(
                405,
                TRANSPORT_ERROR,
                "Method Not Allowed: use POST (and DELETE to end a session); no SSE stream is offered",
            )
            .header("Allow", "POST, DELETE"),
        }
    }

    /// Checks token liveness and remote kill switch after successful authentication.
    fn check_active_and_kill(
        &self,
        auth: &SessionAuth,
        peer_ip: Option<IpAddr>,
        peer_remote: bool,
        bare_401: bool,
    ) -> Result<(), Response> {
        if let Some(tid) = auth.token_id.as_deref() {
            if !self.token_active(tid) {
                self.evict_token_sessions(tid, peer_ip);
                let resp = if bare_401 {
                    bare_unauthorized()
                } else {
                    error_response(401, TRANSPORT_ERROR, "Unauthorized: token is no longer active")
                        .header("WWW-Authenticate", "Bearer")
                };
                return Err(resp);
            }
        }
        if (auth.remote || peer_remote) && self.remote_killed.load(Ordering::SeqCst) {
            self.emit_door(
                DoorEventKind::RemoteKilled,
                peer_ip,
                auth.token_id.clone(),
                "remote access disabled by kill switch",
            );
            return Err(remote_killed_response());
        }
        Ok(())
    }

    /// Authenticates `head` via the configured [`Authenticator`]. Never logs or echoes the
    /// `Authorization` header (including if a custom authenticator panics).
    fn authenticate_head(&self, head: &Head, peer_ip: Option<IpAddr>, bare: bool) -> Result<SessionAuth, Response> {
        let header = head.header("authorization");
        let outcome = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.authenticator.authenticate(header)));
        match outcome {
            Ok(Ok(auth)) => Ok(auth),
            Ok(Err(e)) => {
                // If the caller presented a session whose token was just revoked, evict it now.
                if let Some(sid) = head.header("mcp-session-id") {
                    self.evict_if_session_token_inactive(sid, peer_ip);
                }
                let status = if (400..=599).contains(&e.status) { e.status } else { 401 };
                self.emit_door(DoorEventKind::AuthFailed, peer_ip, None, e.message.clone());
                if bare {
                    let mut resp = Response::new(status);
                    if status == 401 {
                        resp = resp.header("WWW-Authenticate", "Bearer");
                    }
                    return Err(resp);
                }
                let mut resp = error_response(status, TRANSPORT_ERROR, &e.message);
                if status == 401 {
                    resp = resp.header("WWW-Authenticate", "Bearer");
                }
                Err(resp)
            }
            Err(_) => {
                self.emit_door(DoorEventKind::AuthFailed, peer_ip, None, "authenticator panicked");
                Err(if bare {
                    Response::new(500)
                } else {
                    error_response(500, INTERNAL_ERROR, "Internal error: authentication failed")
                })
            }
        }
    }

    /// Evicts all sessions of `sid`'s bound token if that token is no longer active.
    fn evict_if_session_token_inactive(&self, sid: &str, peer_ip: Option<IpAddr>) {
        let tid = {
            let sessions = lock(&self.sessions);
            sessions.map.get(sid).and_then(|o| o.info.auth.token_id.clone())
        };
        if let Some(tid) = tid {
            if !self.token_active(&tid) {
                self.evict_token_sessions(&tid, peer_ip);
            }
        }
    }

    fn delete(
        &self,
        req: &Request,
        peer_ip: Option<IpAddr>,
        peer_remote: bool,
        pre_auth: Option<SessionAuth>,
    ) -> Response {
        let auth = match pre_auth {
            Some(a) => a,
            None => match self.authenticate_head(&req.head, peer_ip, false) {
                Ok(a) => {
                    if let Err(resp) = self.check_active_and_kill(&a, peer_ip, peer_remote, false) {
                        return resp;
                    }
                    a
                }
                Err(resp) => return resp,
            },
        };
        self.prune_revoked_sessions();
        let Some(id) = req.header("mcp-session-id") else {
            return error_response(400, TRANSPORT_ERROR, "Bad Request: DELETE needs an Mcp-Session-Id header");
        };
        let session_tid = {
            let sessions = lock(&self.sessions);
            sessions.map.get(id).and_then(|o| o.info.auth.token_id.clone())
        };
        if let Some(tid) = session_tid {
            if !self.token_active(&tid) {
                self.evict_token_sessions(&tid, peer_ip);
                return error_response(401, TRANSPORT_ERROR, "Unauthorized: token is no longer active")
                    .header("WWW-Authenticate", "Bearer");
            }
        }
        let outcome = {
            let mut sessions = lock(&self.sessions);
            match sessions.map.get(id) {
                Some(open) if !open.info.auth.same_identity(&auth) => Err(403u16),
                Some(_) => {
                    sessions.map.remove(id);
                    Ok(())
                }
                None => Err(404u16),
            }
        };
        match outcome {
            Ok(()) => {
                self.closed(id);
                Response::new(200)
            }
            Err(403) => error_response(
                403,
                TRANSPORT_ERROR,
                "Forbidden: credentials do not match the session's authenticated identity",
            ),
            Err(_) => error_response(404, SESSION_NOT_FOUND, "Session not found"),
        }
    }

    /// Tells the handler a session ended (a panic in it is the handler's bug; the session is gone
    /// either way).
    fn closed(&self, id: &str) {
        let _ = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.session_closed(id)));
    }

    fn post(
        &self,
        req: &Request,
        peer_ip: Option<IpAddr>,
        peer_remote: bool,
        pre_auth: Option<SessionAuth>,
    ) -> Response {
        let auth = match pre_auth {
            Some(a) => a,
            None => match self.authenticate_head(&req.head, peer_ip, false) {
                Ok(a) => {
                    if let Err(resp) = self.check_active_and_kill(&a, peer_ip, peer_remote, false) {
                        return resp;
                    }
                    a
                }
                Err(resp) => return resp,
            },
        };

        if let Some(ct) = req.header("content-type") {
            if !media_type_is(ct, "application/json") {
                return error_response(
                    415,
                    TRANSPORT_ERROR,
                    format!("Unsupported Media Type: Content-Type must be application/json, got {ct:?}"),
                );
            }
        }
        if let Some(accept) = req.header("accept") {
            if !accepts_json(accept) {
                return error_response(406, TRANSPORT_ERROR, "Not Acceptable: client must accept application/json");
            }
        }
        let Ok(text) = std::str::from_utf8(&req.body) else {
            return error_response(400, PARSE_ERROR, "Parse error: body is not valid UTF-8");
        };
        let msg = match Json::parse(text) {
            Ok(msg) => msg,
            Err(e) => return error_response(400, PARSE_ERROR, format!("Parse error: {e}")),
        };
        if msg.as_array().is_some() {
            return error_response(
                400,
                INVALID_REQUEST,
                "Invalid Request: JSON-RPC batches are not supported; send one message per POST",
            );
        }
        let message = match classify(&msg) {
            Ok(m) => m,
            Err(Invalid { id, message }) => {
                return json_response(400, &rpc_error(id, INVALID_REQUEST, &format!("Invalid Request: {message}")));
            }
        };

        if let Message::Request { id, method: "initialize", params } = message {
            let query = req.head.target.split_once('?').map_or("", |(_, q)| q);
            return self.initialize(id, params, query, auth, peer_ip, peer_remote);
        }
        let session = match self.session_for(req, &auth, peer_ip) {
            Ok(s) => s,
            Err(resp) => return resp,
        };
        match message {
            Message::Notification | Message::Response => Response::new(202),
            Message::Request { id, method, params } => {
                // tools/list reads the version first: a change while it builds the list is told
                // at the next request rather than lost.
                let listing = method == "tools/list";
                let before = if listing { Some(self.list_version(&session)) } else { None };
                let reply = match self.dispatch(&session, method, params) {
                    Ok(result) => rpc_result(id.clone(), result),
                    Err((code, message)) => rpc_error(id.clone(), code, &message),
                };
                let sse = req.header("accept").is_some_and(accepts_event_stream);
                let version = before.unwrap_or_else(|| self.list_version(&session));
                if self.list_changed(&session.id, version, listing || !sse) {
                    let note =
                        Json::obj([("jsonrpc", Json::from("2.0")), ("method", Json::from("notifications/tools/list_changed"))]);
                    event_stream_response(&[note, reply])
                } else {
                    json_response(200, &reply)
                }
            }
        }
    }

    /// Session and protocol-version checks for everything but `initialize`.
    fn session_for(&self, req: &Request, auth: &SessionAuth, peer_ip: Option<IpAddr>) -> Result<SessionInfo, Response> {
        let Some(id) = req.header("mcp-session-id") else {
            return Err(error_response(
                400,
                TRANSPORT_ERROR,
                "Bad Request: Mcp-Session-Id header is required (send initialize first)",
            ));
        };
        let session_tid = {
            let sessions = lock(&self.sessions);
            sessions.map.get(id).and_then(|o| o.info.auth.token_id.clone())
        };
        if let Some(tid) = session_tid {
            if !self.token_active(&tid) {
                self.evict_token_sessions(&tid, peer_ip);
                return Err(error_response(401, TRANSPORT_ERROR, "Unauthorized: token is no longer active")
                    .header("WWW-Authenticate", "Bearer"));
            }
        }
        enum Lookup {
            Ok(Box<SessionInfo>),
            Forbidden,
            NotFound,
        }
        let found = {
            let mut sessions = lock(&self.sessions);
            match sessions.map.get_mut(id) {
                Some(open) if !open.info.auth.same_identity(auth) => Lookup::Forbidden,
                Some(open) => {
                    open.used = Instant::now();
                    // Refresh dynamic token policy (role/bound_name/quotas/scopes/capabilities) live.
                    open.info.auth = auth.clone();
                    if auth.remote {
                        open.remote = true;
                    }
                    Lookup::Ok(Box::new(open.info.clone()))
                }
                None => Lookup::NotFound,
            }
        };
        let session = match found {
            Lookup::Ok(s) => *s,
            Lookup::Forbidden => {
                return Err(error_response(
                    403,
                    TRANSPORT_ERROR,
                    "Forbidden: credentials do not match the session's authenticated identity",
                ));
            }
            Lookup::NotFound => return Err(error_response(404, SESSION_NOT_FOUND, "Session not found")),
        };
        if let Some(v) = req.header("mcp-protocol-version") {
            if !SUPPORTED_PROTOCOL_VERSIONS.contains(&v) {
                return Err(error_response(
                    400,
                    TRANSPORT_ERROR,
                    format!(
                        "Bad Request: unsupported MCP-Protocol-Version {v:?} (supported: {})",
                        SUPPORTED_PROTOCOL_VERSIONS.join(", ")
                    ),
                ));
            }
        }
        Ok(session)
    }

    fn initialize(
        &self,
        id: &Json,
        params: Option<&Json>,
        query: &str,
        auth: SessionAuth,
        peer_ip: Option<IpAddr>,
        peer_remote: bool,
    ) -> Response {
        let empty = Json::obj::<&str>([]);
        let params = params.unwrap_or(&empty);
        let Some(requested) = params.get("protocolVersion").and_then(Json::as_str) else {
            let reply = rpc_error(id.clone(), INVALID_PARAMS, "initialize: params.protocolVersion (string) is required");
            return json_response(200, &reply);
        };
        // Prune revoked sessions on the protocol thread before checking per-token `max_sessions`.
        self.prune_revoked_sessions();
        // Enforce per-token max_sessions BEFORE allocating handler state for this session.
        if let (Some(tid), Some(cap)) = (auth.token_id.as_deref(), auth.max_sessions.filter(|&c| c > 0)) {
            let existing = {
                let sessions = lock(&self.sessions);
                sessions.map.values().filter(|o| o.info.auth.token_id.as_deref() == Some(tid)).count()
            };
            if existing >= cap {
                self.emit_door(
                    DoorEventKind::RateLimited,
                    peer_ip,
                    Some(tid.to_owned()),
                    format!("per-token session cap reached ({cap})"),
                );
                return error_response(
                    429,
                    TRANSPORT_ERROR,
                    format!("Too Many Requests: token already holds the maximum of {cap} active session(s); DELETE an existing session first"),
                )
                .header("Retry-After", "5");
            }
        }
        let negotiated =
            if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) { requested } else { LATEST_PROTOCOL_VERSION };
        let client = params.get("clientInfo");
        let field = |k: &str| client.and_then(|c| c.get(k)).and_then(Json::as_str).unwrap_or("").to_owned();
        let is_remote = auth.remote || peer_remote;
        let info = SessionInfo {
            id: self.new_session_id(),
            client_name: field("name"),
            client_version: field("version"),
            protocol_version: negotiated.to_owned(),
            auth,
        };
        let opened = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.session_opened(&info, query)))
            .unwrap_or_else(|p| Err(format!("Internal error: session_opened panicked: {}", panic_message(&*p))));
        if let Err(message) = opened {
            return json_response(200, &rpc_error(id.clone(), INVALID_PARAMS, &format!("initialize: {message}")));
        }
        let listed = self.list_version(&info);
        let insert_outcome = {
            let mut sessions = lock(&self.sessions);
            // Re-check per-token cap under the lock so concurrent initializes cannot race past it.
            if let (Some(tid), Some(cap)) = (info.auth.token_id.as_deref(), info.auth.max_sessions.filter(|&c| c > 0)) {
                let existing =
                    sessions.map.values().filter(|o| o.info.auth.token_id.as_deref() == Some(tid)).count();
                if existing >= cap {
                    Err(cap)
                } else {
                    Ok(insert_session(&mut sessions, info.clone(), listed, is_remote))
                }
            } else {
                Ok(insert_session(&mut sessions, info.clone(), listed, is_remote))
            }
        };
        let evicted = match insert_outcome {
            Ok(evicted) => evicted,
            Err(cap) => {
                self.closed(&info.id);
                self.emit_door(
                    DoorEventKind::RateLimited,
                    peer_ip,
                    info.auth.token_id.clone(),
                    format!("per-token session cap reached ({cap})"),
                );
                return error_response(
                    429,
                    TRANSPORT_ERROR,
                    format!("Too Many Requests: token already holds the maximum of {cap} active session(s); DELETE an existing session first"),
                )
                .header("Retry-After", "5");
            }
        };
        if let Some(gone) = evicted {
            self.closed(&gone);
        }

        let mut result = Json::obj([
            ("protocolVersion", Json::from(negotiated)),
            ("capabilities", Json::obj([("tools", Json::obj([("listChanged", Json::from(true))]))])),
            (
                "serverInfo",
                Json::obj([
                    ("name", Json::from(self.config.server_name.as_str())),
                    ("version", Json::from(self.config.server_version.as_str())),
                ]),
            ),
        ]);
        // (The handler's, made now from its state, or the fixed text; a handler that panics
        // gives the fixed text.)
        let made = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.instructions(&info))).ok().flatten();
        if let Some(instructions) = made.as_deref().or(self.config.instructions.as_deref()) {
            result.set("instructions", Json::from(instructions));
        }
        json_response(200, &rpc_result(id.clone(), result)).header("Mcp-Session-Id", info.id)
    }

    /// The handler's list version for `session` (0 if asking it panics).
    fn list_version(&self, session: &SessionInfo) -> u64 {
        specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.list_version(session))).unwrap_or(0)
    }

    /// Whether to tell session `id` about list `version` now. With `just_seen` (it was just
    /// listed, or the client can't take an event stream and will see the change at its next
    /// `tools/list`) the version is only recorded; otherwise news is recorded and told.
    fn list_changed(&self, id: &str, version: u64, just_seen: bool) -> bool {
        let mut sessions = lock(&self.sessions);
        let Some(open) = sessions.map.get_mut(id) else { return false };
        let news = open.listed != version;
        open.listed = version;
        news && !just_seen
    }

    fn dispatch(&self, session: &SessionInfo, method: &str, params: Option<&Json>) -> Result<Json, (i64, String)> {
        match method {
            "ping" => Ok(Json::obj::<&str>([])),
            "tools/list" => self.tools_list(session),
            "tools/call" => self.tools_call(session, params),
            _ => Err((METHOD_NOT_FOUND, format!("Method not found: {method}"))),
        }
    }

    /// `session`'s valid tool definitions; invalid names are dropped with a one-time stderr warning.
    fn valid_tools(&self, session: &SessionInfo) -> Result<Vec<crate::ToolDef>, (i64, String)> {
        let tools = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.tools_for(session)))
            .map_err(|p| (INTERNAL_ERROR, format!("Internal error: tool list panicked: {}", panic_message(&*p))))?;
        let mut warned = lock(&self.warned_names);
        Ok(tools
            .into_iter()
            .filter(|t| {
                let ok = is_valid_tool_name(&t.name);
                if !ok && warned.insert(t.name.clone()) {
                    eprintln!(
                        "specula-protocol: omitting tool {:?}: names must match ^[a-zA-Z0-9_-]{{1,64}}$",
                        t.name
                    );
                }
                ok
            })
            .collect())
    }

    fn tools_list(&self, session: &SessionInfo) -> Result<Json, (i64, String)> {
        let tools = self.valid_tools(session)?;
        let list = tools.into_iter().map(|t| {
            Json::obj([
                ("name", Json::from(t.name)),
                ("description", Json::from(t.description)),
                ("inputSchema", t.input_schema),
            ])
        });
        Ok(Json::obj([("tools", Json::arr(list))]))
    }

    fn tools_call(&self, session: &SessionInfo, params: Option<&Json>) -> Result<Json, (i64, String)> {
        let params = params.ok_or((INVALID_PARAMS, "tools/call: params are required".to_owned()))?;
        let name = params
            .get("name")
            .and_then(Json::as_str)
            .ok_or((INVALID_PARAMS, "tools/call: params.name (string) is required".to_owned()))?;
        let empty = Json::obj::<&str>([]);
        let arguments = match params.get("arguments") {
            None | Some(Json::Null) => &empty,
            Some(args @ Json::Obj(_)) => args,
            Some(_) => return Err((INVALID_PARAMS, "tools/call: params.arguments must be an object".to_owned())),
        };
        // Any tool the handler has, listed for this session or not (the handler decides what a
        // session may call).
        let known = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.has_tool(name)))
            .map_err(|p| (INTERNAL_ERROR, format!("Internal error: tool lookup panicked: {}", panic_message(&*p))))?;
        if !known || !is_valid_tool_name(name) {
            // Only the start of a name is echoed (tool names are at most 64 characters; a 4 MB
            // one would come back whole otherwise).
            return Err((INVALID_PARAMS, format!("Unknown tool: {}", clip_echo(name))));
        }
        let output = specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.call(session, name, arguments)))
            .unwrap_or_else(|p| ToolOutput::error(format!("tool {name:?} panicked: {}", panic_message(&*p))));
        Ok(tool_output_json(output))
    }

    /// 32 lowercase hex chars (128 bits) from the OS CSPRNG (`specula-sys::random`), falling back
    /// to keyed SipHash only if the OS RNG fails.
    fn new_session_id(&self) -> String {
        if let Ok(bytes) = specula_sys::random::bytes::<16>() {
            let mut id = String::with_capacity(32);
            for b in bytes {
                let _ = write!(id, "{b:02x}");
            }
            return id;
        }
        let count = self.id_counter.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let mut id = String::with_capacity(32);
        for lane in 0u8..2 {
            let mut h = RandomState::new().build_hasher();
            h.write_u128(nanos);
            h.write_u64(count);
            h.write_u8(lane);
            h.write_u32(std::process::id());
            h.write_usize(&count as *const u64 as usize);
            let _ = write!(id, "{:016x}", h.finish());
        }
        id
    }
}

fn insert_session(sessions: &mut Sessions, info: SessionInfo, listed: u64, remote: bool) -> Option<String> {
    let mut evicted = None;
    if sessions.map.len() >= MAX_SESSIONS {
        let stalest = sessions.map.iter().min_by_key(|(_, o)| o.used).map(|(k, _)| k.clone());
        if let Some(stalest) = stalest {
            sessions.map.remove(&stalest);
            evicted = Some(stalest);
        }
    }
    let seq = sessions.next_seq;
    sessions.next_seq += 1;
    sessions.map.insert(info.id.clone(), Open { seq, info, used: Instant::now(), listed, remote });
    evicted
}

fn bare_unauthorized() -> Response {
    Response::new(401).header("WWW-Authenticate", "Bearer")
}

fn remote_killed_response() -> Response {
    error_response(503, TRANSPORT_ERROR, "Service Unavailable: remote access has been disabled by the operator")
}

fn tool_output_json(output: ToolOutput) -> Json {
    let content = output.content.into_iter().map(|c| match c {
        Content::Text(text) => Json::obj([("type", Json::from("text")), ("text", Json::from(text))]),
        Content::Image { mime_type, data_base64 } => Json::obj([
            ("type", Json::from("image")),
            ("data", Json::from(data_base64)),
            ("mimeType", Json::from(mime_type)),
        ]),
    });
    Json::obj([("content", Json::arr(content)), ("isError", Json::from(output.is_error))])
}

fn classify(msg: &Json) -> Result<Message<'_>, Invalid> {
    let invalid = |id: Json, message: &str| Invalid { id, message: message.to_owned() };
    if msg.as_object().is_none() {
        return Err(invalid(Json::Null, "message must be a JSON object"));
    }
    // MCP ids are strings or numbers (never null).
    let id = match msg.get("id") {
        None => None,
        Some(Json::Num(n)) if !n.is_finite() => return Err(invalid(Json::Null, "id must be a finite number")),
        Some(id @ (Json::Str(_) | Json::Num(_))) => Some(id),
        Some(_) => return Err(invalid(Json::Null, "id must be a string or a number")),
    };
    let echo_id = id.cloned().unwrap_or(Json::Null);
    if msg.get("jsonrpc").and_then(Json::as_str) != Some("2.0") {
        return Err(invalid(echo_id, "jsonrpc must be \"2.0\""));
    }
    match msg.get("method") {
        Some(Json::Str(method)) => {
            let params = msg.get("params");
            if let Some(p) = params {
                if p.as_object().is_none() {
                    return Err(invalid(echo_id, "params must be an object"));
                }
            }
            Ok(match id {
                Some(id) => Message::Request { id, method, params },
                None => Message::Notification,
            })
        }
        Some(_) => Err(invalid(echo_id, "method must be a string")),
        None => {
            let has_result = msg.get("result").is_some();
            let has_error = msg.get("error").is_some();
            if id.is_some() && has_result != has_error {
                Ok(Message::Response)
            } else {
                Err(invalid(echo_id, "not a request, notification or response"))
            }
        }
    }
}

/// Splits a `Host` header value into `(lowercased host, optional port)`.
fn split_host_port(raw: &str) -> Option<(String, Option<u16>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'/' | b'\\' | b'@' | b'?' | b'#'))
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (host, port_str) = if lower.starts_with('[') {
        let close = lower.find(']')?;
        let host = &lower[..=close];
        let rest = &lower[close + 1..];
        if rest.is_empty() {
            (host, None)
        } else {
            let p = rest.strip_prefix(':')?;
            (host, Some(p))
        }
    } else if let Some((h, p)) = lower.split_once(':') {
        // Reject unbracketed IPv6 or extra colons.
        if p.contains(':') {
            return None;
        }
        (h, Some(p))
    } else {
        (lower.as_str(), None)
    };
    if host.is_empty() {
        return None;
    }
    let port = match port_str {
        None => None,
        Some(p) => {
            if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(p.parse::<u16>().ok()?)
        }
    };
    Some((host.to_owned(), port))
}

fn is_wildcard_host(host: &str) -> bool {
    if matches!(host, "0.0.0.0" | "[::]") {
        return true;
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Ok(v6) = inner.parse::<std::net::Ipv6Addr>() {
            return v6.is_unspecified();
        }
    } else if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
        return v4.is_unspecified();
    }
    false
}

/// Whether a `Host` header is allowed:
/// - NEVER allows wildcard/unspecified addresses (`0.0.0.0`, `[::]`).
/// - Auto-allows `localhost`, `127.0.0.1`, `[::1]` ONLY when the server is bound to a loopback
///   address (`bound_ip` is `None` or loopback).
/// - On non-loopback binds, allows ONLY the bound concrete IP (if non-unspecified) and explicit
///   entries in `allowed_hosts` (each with an optional `:port`).
pub(crate) fn host_allowed(host: &str, bound_ip: Option<IpAddr>, allowed_hosts: &[String]) -> bool {
    let Some((req_host, req_port)) = split_host_port(host) else {
        return false;
    };
    if is_wildcard_host(&req_host) {
        return false;
    }
    let loopback_bind = bound_ip.is_none_or(|ip| ip.is_loopback());
    if loopback_bind && matches!(req_host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return true;
    }
    if let Some(ip) = bound_ip {
        if !ip.is_unspecified() {
            let bound = match ip {
                IpAddr::V4(v4) => v4.to_string(),
                IpAddr::V6(v6) => format!("[{v6}]"),
            };
            if req_host == bound.to_ascii_lowercase() {
                return true;
            }
        }
    }
    for entry in allowed_hosts {
        let Some((allow_host, allow_port)) = split_host_port(entry) else {
            continue;
        };
        if is_wildcard_host(&allow_host) {
            continue;
        }
        if req_host == allow_host && (allow_port.is_none() || allow_port == req_port) {
            return true;
        }
    }
    false
}

/// `http(s)://localhost|127.0.0.1|[::1]` with an optional port, nothing else.
pub(crate) fn origin_allowed(origin: &str) -> bool {
    let origin = origin.trim();
    let lower = origin.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else {
        return false;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = if let Some(after) = rest.strip_prefix("[::1]") {
        ("[::1]", after)
    } else {
        match rest.find(':') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        }
    };
    let port_ok = match port.strip_prefix(':') {
        None => port.is_empty(),
        Some(p) => !p.starts_with('0') && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|n| n > 0),
    };
    port_ok && matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

fn media_type_is(value: &str, want: &str) -> bool {
    value.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case(want)
}

/// Whether the client takes an event stream as a request's answer (`text/event-stream` named).
fn accepts_event_stream(accept: &str) -> bool {
    accept.split(',').any(|range| range.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("text/event-stream"))
}

/// A request's answer as a short SSE stream: `messages` in order (notifications, then the
/// response), each one `message` event.
fn event_stream_response(messages: &[Json]) -> Response {
    let mut body = String::new();
    for m in messages {
        let _ = write!(body, "event: message\ndata: {m}\n\n");
    }
    Response::with_body(200, "text/event-stream", body).header("Cache-Control", "no-cache")
}

fn accepts_json(accept: &str) -> bool {
    accept.split(',').any(|range| {
        let t = range.split(';').next().unwrap_or("").trim();
        ["application/json", "application/*", "*/*"].iter().any(|w| t.eq_ignore_ascii_case(w))
    })
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn rpc_result(id: Json, result: Json) -> Json {
    Json::obj([("jsonrpc", Json::from("2.0")), ("id", id), ("result", result)])
}

fn rpc_error(id: Json, code: i64, message: &str) -> Json {
    Json::obj([
        ("jsonrpc", Json::from("2.0")),
        ("id", id),
        ("error", Json::obj([("code", Json::from(code)), ("message", Json::from(message))])),
    ])
}

fn json_response(status: u16, body: &Json) -> Response {
    Response::with_body(status, "application/json", body.to_string())
}

/// HTTP error whose body is a JSON-RPC error without a usable id.
pub(crate) fn error_response(status: u16, code: i64, message: impl AsRef<str>) -> Response {
    json_response(status, &rpc_error(Json::Null, code, message.as_ref()))
}

/// A name echoed in an error: its first 64 characters, then its size.
fn clip_echo(name: &str) -> String {
    match name.char_indices().nth(64) {
        None => name.to_owned(),
        Some((cut, _)) => format!("{}... ({} bytes)", &name[..cut], name.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AuthError;
    use std::net::Ipv4Addr;

    struct NoTools;
    impl ToolHandler for NoTools {
        fn tools(&self) -> Vec<crate::ToolDef> {
            Vec::new()
        }
        fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
            ToolOutput::text("")
        }
    }

    /// A 4 MB tool name came back whole in `Unknown tool: ...` (bounds lane, 2026-10-30).
    #[test]
    fn unknown_tool_names_are_echoed_cut() {
        assert_eq!(clip_echo("world_spawm"), "world_spawm");
        let long = "t".repeat(4 << 20);
        let e = clip_echo(&long);
        assert!(e.len() < 120 && e.ends_with("(4194304 bytes)"), "{e}");
    }

    #[test]
    fn origins() {
        for ok in [
            "http://localhost",
            "http://localhost:3000",
            "http://localhost:1",
            "http://localhost:65535",
            "https://127.0.0.1:7471",
            "http://[::1]:8080",
            "HTTP://LOCALHOST",
            "http://localhost/",
        ] {
            assert!(origin_allowed(ok), "{ok}");
        }
        for bad in [
            "null",
            "http://evil.com",
            "http://localhost.evil.com",
            "http://127.0.0.1.nip.io",
            "http://localhost:",
            "http://localhost:80x",
            "http://localhost:0",
            "http://localhost:00000",
            "http://localhost:080",
            "http://localhost:+80",
            "http://localhost:65536",
            "http://localhost:99999",
            "file://localhost",
            "http://[::1]evil",
            "http://localhost@evil.com",
            "",
        ] {
            assert!(!origin_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn host_allow_list_accepts_loopback_bound_and_configured_only() {
        let extra = vec!["studio.example.com".to_owned(), "pinned.local:8443".to_owned()];

        // Loopback bind auto-allows localhost / 127.0.0.1 / [::1] plus configured hosts,
        // and still rejects wildcard 0.0.0.0 / [::].
        let loop_bound = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
        for ok in [
            "localhost",
            "LOCALHOST:7471",
            "127.0.0.1",
            "127.0.0.1:7471",
            "[::1]:7471",
            "studio.example.com",
            "pinned.local:8443",
        ] {
            assert!(host_allowed(ok, loop_bound, &extra), "loopback expected allowed: {ok}");
        }
        for bad in ["0.0.0.0", "0.0.0.0:7471", "[::]", "[::]:7471", "evil.com"] {
            assert!(!host_allowed(bad, loop_bound, &extra), "loopback expected rejected: {bad}");
        }

        // Non-loopback concrete bind allows ONLY its bound IP and explicit `allowed_hosts`;
        // localhost / 127.0.0.1 / [::1] and wildcards are NOT auto-allowed.
        let remote_bound = Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)));
        for ok in [
            "10.0.0.5",
            "10.0.0.5:7471",
            "studio.example.com",
            "studio.example.com:9000",
            "pinned.local:8443",
        ] {
            assert!(host_allowed(ok, remote_bound, &extra), "remote expected allowed: {ok}");
        }
        for bad in [
            "",
            "localhost",
            "LOCALHOST:7471",
            "127.0.0.1",
            "[::1]:7471",
            "0.0.0.0",
            "[::]",
            "evil.com",
            "evil.com:7471",
            "localhost.evil.com",
            "pinned.local:9999",
            "studio.example.com:notaport",
            "localhost/path",
            "user@localhost",
        ] {
            assert!(!host_allowed(bad, remote_bound, &extra), "remote expected rejected: {bad}");
        }

        // Wildcard bind (0.0.0.0 / [::]) NEVER allows 0.0.0.0 or [::] or localhost; only explicit hosts.
        for wild in [IpAddr::V4(Ipv4Addr::UNSPECIFIED), IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED)] {
            assert!(host_allowed("studio.example.com:7471", Some(wild), &extra));
            for bad in ["0.0.0.0", "0.0.0.0:7471", "[::]", "[::]:7471", "[0:0:0:0:0:0:0:0]", "localhost", "127.0.0.1"] {
                assert!(!host_allowed(bad, Some(wild), &extra), "wildcard bind {wild} must reject {bad}");
            }
        }
    }

    #[test]
    fn pre_auth_bare_401_leaks_zero_engine_info() {
        struct RejectAll;
        impl Authenticator for RejectAll {
            fn authenticate(&self, _: Option<&str>) -> Result<SessionAuth, AuthError> {
                Err(AuthError::unauthorized("invalid token"))
            }
        }
        let events: Arc<Mutex<Vec<DoorEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let hook_events = Arc::clone(&events);
        let config = ServerConfig {
            server_name: "secret-engine-name".into(),
            server_version: "9.8.7".into(),
            authenticator: Some(Arc::new(RejectAll)),
            require_auth_before_route: true,
            door_hook: Some(Arc::new(move |ev| hook_events.lock().unwrap().push(ev))),
            ..Default::default()
        };
        let state = State::new(config, Arc::new(NoTools));
        // Wrong path AND wrong method AND invalid JSON: must still return bare 401 with empty body!
        let head = crate::http::Head {
            method: "GET".into(),
            target: "/does-not-exist".into(),
            minor_version: 1,
            headers: vec![("Host".into(), "localhost:7471".into())],
        };
        let resp = state.handle(&Request { head, body: b"not-json".to_vec() });
        assert_eq!(resp.status, 401);
        assert!(resp.headers.iter().any(|(k, v)| k == "WWW-Authenticate" && v == "Bearer"));
        assert!(resp.body.is_empty(), "bare 401 must have empty body, got {:?}", String::from_utf8_lossy(&resp.body));
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].kind, DoorEventKind::AuthFailed);
    }

    #[test]
    fn host_header_rejection_emits_door_event() {
        let events: Arc<Mutex<Vec<DoorEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let hook_events = Arc::clone(&events);
        let config = ServerConfig {
            door_hook: Some(Arc::new(move |ev| hook_events.lock().unwrap().push(ev))),
            ..Default::default()
        };
        let state = State::new(config, Arc::new(NoTools));
        let head = crate::http::Head {
            method: "POST".into(),
            target: ENDPOINT.into(),
            minor_version: 1,
            headers: vec![("Host".into(), "rebind.evil.test:7471".into()), ("Content-Type".into(), "application/json".into())],
        };
        let resp = state.handle(&Request { head, body: b"{}".to_vec() });
        assert_eq!(resp.status, 403);
        assert!(resp.body.is_empty(), "bad Host rejection must be bare 403, got {:?}", String::from_utf8_lossy(&resp.body));
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].kind, DoorEventKind::BadHost);
    }

    #[test]
    fn per_token_session_cap_and_live_revocation_evict_active_sessions() {
        struct ToggleAuth {
            active: AtomicBool,
        }
        impl Authenticator for ToggleAuth {
            fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
                if authorization == Some("Bearer tok") && self.active.load(Ordering::SeqCst) {
                    Ok(SessionAuth {
                        token_id: Some("tok-1".into()),
                        remote: true,
                        max_sessions: Some(2),
                        ..Default::default()
                    })
                } else {
                    Err(AuthError::unauthorized("revoked or missing"))
                }
            }
            fn is_token_active(&self, token_id: &str) -> bool {
                token_id == "tok-1" && self.active.load(Ordering::SeqCst)
            }
        }
        #[derive(Default)]
        struct Closes(Mutex<Vec<String>>);
        impl ToolHandler for Closes {
            fn tools(&self) -> Vec<crate::ToolDef> {
                Vec::new()
            }
            fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
                ToolOutput::text("")
            }
            fn session_closed(&self, id: &str) {
                lock(&self.0).push(id.to_owned());
            }
        }

        let auth = Arc::new(ToggleAuth { active: AtomicBool::new(true) });
        let handler = Arc::new(Closes::default());
        let config = ServerConfig { authenticator: Some(auth.clone()), ..Default::default() };
        let state = State::new(config, handler.clone());
        let post = |sid: Option<&str>, body: &str| {
            let mut headers = vec![
                ("Host".into(), "127.0.0.1".into()),
                ("Content-Type".into(), "application/json".into()),
                ("Authorization".into(), "Bearer tok".into()),
            ];
            if let Some(s) = sid {
                headers.push(("Mcp-Session-Id".into(), s.to_owned()));
            }
            let head = crate::http::Head { method: "POST".into(), target: ENDPOINT.into(), minor_version: 1, headers };
            state.handle(&Request { head, body: body.as_bytes().to_vec() })
        };
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
        let sid_of = |r: &Response| r.headers.iter().find(|(k, _)| k == "Mcp-Session-Id").unwrap().1.clone();

        let r1 = post(None, init);
        assert_eq!(r1.status, 200);
        let s1 = sid_of(&r1);
        let r2 = post(None, init);
        assert_eq!(r2.status, 200);
        let s2 = sid_of(&r2);
        // 3rd session exceeds max_sessions=2 -> 429.
        let r3 = post(None, init);
        assert_eq!(r3.status, 429);
        assert_eq!(state.all_sessions().len(), 2);

        // Revoke token live: active session gets 401 and is immediately evicted.
        auth.active.store(false, Ordering::SeqCst);
        let after = post(Some(&s1), ping);
        assert_eq!(after.status, 401);
        assert!(lock(&handler.0).contains(&s1), "revoked session closed immediately");
        assert!(state.all_sessions().is_empty(), "remaining revoked sessions pruned on listing");
        assert!(lock(&handler.0).contains(&s2));
    }

    #[test]
    fn accept_and_content_type() {
        assert!(accepts_json("application/json, text/event-stream"));
        assert!(accepts_json("text/event-stream;q=1, */*;q=0.1"));
        assert!(!accepts_json("text/event-stream"));
        assert!(media_type_is("Application/JSON; charset=utf-8", "application/json"));
        assert!(!media_type_is("text/plain", "application/json"));
    }

    #[test]
    fn classification() {
        let parse = |s: &str| Json::parse(s).unwrap();
        let m = parse(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(classify(&m), Ok(Message::Request { method: "ping", .. })));
        let m = parse(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(matches!(classify(&m), Ok(Message::Notification)));
        let m = parse(r#"{"jsonrpc":"2.0","id":"a","result":{}}"#);
        assert!(matches!(classify(&m), Ok(Message::Response)));
        for bad in [
            r#"{"id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1e999,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":5}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[1]}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#""text""#,
        ] {
            assert!(classify(&parse(bad)).is_err(), "{bad}");
        }
        let Err(e) = classify(&parse(r#"{"jsonrpc":"1.0","id":7,"method":"ping"}"#)) else { panic!() };
        assert_eq!(e.id, Json::from(7));
    }

    #[test]
    fn eviction_spares_an_active_session() {
        let config = ServerConfig { bind: String::new(), server_name: "t".into(), server_version: "0".into(), ..Default::default() };
        let state = State::new(config, Arc::new(NoTools));
        let post = |session: Option<&str>, body: &str| {
            let mut headers = vec![
                ("Host".to_string(), "localhost".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            if let Some(s) = session {
                headers.push(("Mcp-Session-Id".to_string(), s.to_string()));
            }
            let head = crate::http::Head { method: "POST".into(), target: ENDPOINT.into(), minor_version: 1, headers };
            state.handle(&Request { head, body: body.as_bytes().to_vec() })
        };
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
        let session_of = |r: &Response| r.headers.iter().find(|(k, _)| k == "Mcp-Session-Id").unwrap().1.clone();
        let main = session_of(&post(None, init));
        for i in 0..MAX_SESSIONS + 50 {
            post(None, init); // never deleted
            if i % 100 == 0 {
                assert_eq!(post(Some(&main), ping).status, 200, "active session evicted after {i} others");
            }
        }
        assert_eq!(post(Some(&main), ping).status, 200);
        assert!(lock(&state.sessions).map.len() <= MAX_SESSIONS);
    }

    /// The handshake's `instructions` are the handler's, made then for that session; a handler
    /// that makes none, or panics, leaves the fixed text.
    #[test]
    fn the_handshake_gives_the_handlers_instructions() {
        struct Made(u8);
        impl ToolHandler for Made {
            fn tools(&self) -> Vec<crate::ToolDef> {
                Vec::new()
            }
            fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
                ToolOutput::text("")
            }
            fn instructions(&self, session: &SessionInfo) -> Option<String> {
                match self.0 {
                    0 => None,
                    1 => Some(format!("made for {}", session.client_name)),
                    _ => panic!("a handler that fails"),
                }
            }
        }
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"probe","version":"1"}}}"#;
        for (kind, want) in [(0u8, "fixed"), (1, "made for probe"), (2, "fixed")] {
            let config = ServerConfig { bind: String::new(), server_name: "t".into(), server_version: "0".into(), instructions: Some("fixed".into()), ..Default::default() };
            let state = State::new(config, Arc::new(Made(kind)));
            let head = crate::http::Head {
                method: "POST".into(),
                target: ENDPOINT.into(),
                minor_version: 1,
                headers: vec![
                    ("Host".to_string(), "localhost".to_string()),
                    ("Content-Type".to_string(), "application/json".to_string()),
                ],
            };
            let r = state.handle(&Request { head, body: init.as_bytes().to_vec() });
            let body = Json::parse(std::str::from_utf8(&r.body).unwrap()).unwrap();
            assert_eq!(body.get("result").and_then(|r| r.get("instructions")).and_then(Json::as_str), Some(want), "{kind}");
        }
    }

    /// Review probe (toolscope lane): the handler never heard of ended sessions, so per-session
    /// state (tool scopes) piled up. DELETE and the server's own eviction tell it.
    #[test]
    fn ended_sessions_are_told_to_the_handler() {
        #[derive(Default)]
        struct Closes(Mutex<Vec<String>>);
        impl ToolHandler for Closes {
            fn tools(&self) -> Vec<crate::ToolDef> {
                Vec::new()
            }
            fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
                ToolOutput::text("")
            }
            fn session_closed(&self, id: &str) {
                lock(&self.0).push(id.to_owned());
            }
        }
        let handler = Arc::new(Closes::default());
        let config = ServerConfig { bind: String::new(), server_name: "t".into(), server_version: "0".into(), ..Default::default() };
        let state = State::new(config, handler.clone());
        let request = |method: &str, session: Option<&str>, body: &str| {
            let mut headers = vec![
                ("Host".to_string(), "localhost".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            if let Some(s) = session {
                headers.push(("Mcp-Session-Id".to_string(), s.to_string()));
            }
            let head = crate::http::Head { method: method.into(), target: ENDPOINT.into(), minor_version: 1, headers };
            state.handle(&Request { head, body: body.as_bytes().to_vec() })
        };
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let session_of = |r: &Response| r.headers.iter().find(|(k, _)| k == "Mcp-Session-Id").unwrap().1.clone();
        let first = session_of(&request("POST", None, init));
        assert_eq!(request("DELETE", Some(&first), "").status, 200);
        assert_eq!(*lock(&handler.0), std::slice::from_ref(&first), "DELETE");
        assert_eq!(request("DELETE", Some(&first), "").status, 404);
        assert_eq!(lock(&handler.0).len(), 1, "an unknown session isn't told twice");
        for _ in 0..MAX_SESSIONS + 10 {
            request("POST", None, init);
        }
        assert!(lock(&handler.0).len() >= 11, "evictions told: {}", lock(&handler.0).len());
    }

    #[test]
    fn list_changed_notification_reaches_sse_clients_once() {
        struct Dynamic(AtomicU64);
        impl ToolHandler for Dynamic {
            fn tools(&self) -> Vec<crate::ToolDef> {
                Vec::new()
            }
            fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
                self.0.fetch_add(1, Ordering::SeqCst);
                ToolOutput::text("ok")
            }
            fn list_version(&self, _: &SessionInfo) -> u64 {
                self.0.load(Ordering::SeqCst)
            }
            fn has_tool(&self, name: &str) -> bool {
                name == "bump"
            }
        }
        let handler = Arc::new(Dynamic(AtomicU64::new(0)));
        let config = ServerConfig { bind: String::new(), server_name: "t".into(), server_version: "0".into(), ..Default::default() };
        let state = State::new(config, handler);
        let post = |session: Option<&str>, accept: &str, body: &str| {
            let mut headers = vec![
                ("Host".to_string(), "localhost".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Accept".to_string(), accept.to_string()),
            ];
            if let Some(s) = session {
                headers.push(("Mcp-Session-Id".to_string(), s.to_string()));
            }
            let head = crate::http::Head { method: "POST".into(), target: ENDPOINT.into(), minor_version: 1, headers };
            state.handle(&Request { head, body: body.as_bytes().to_vec() })
        };
        let sse = "application/json, text/event-stream";
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let sid = post(None, sse, init).headers.iter().find(|(k, _)| k == "Mcp-Session-Id").unwrap().1.clone();
        let bump = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"bump","arguments":{}}}"#;
        let r = post(Some(&sid), sse, bump);
        assert!(r.headers.iter().any(|(k, v)| k == "Content-Type" && v == "text/event-stream"));
        let text = String::from_utf8(r.body).unwrap();
        assert!(text.contains("notifications/tools/list_changed"), "{text}");
        let ping = r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#;
        let r2 = post(Some(&sid), sse, ping);
        assert!(r2.headers.iter().any(|(k, v)| k == "Content-Type" && v == "application/json"));
    }

    /// R2-H1: Engine-thread `sessions()` / `all_sessions()` must stay strictly in-memory and NEVER
    /// invoke `Authenticator::is_token_active`; revocation pruning runs on protocol threads via
    /// `prune_revoked_sessions()`.
    #[test]
    fn sessions_and_all_sessions_never_call_authenticator_on_engine_thread() {
        use std::sync::atomic::AtomicUsize;

        struct CountingAuth {
            active: AtomicBool,
            active_checks: AtomicUsize,
        }
        impl Authenticator for CountingAuth {
            fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
                if authorization == Some("Bearer tok") && self.active.load(Ordering::SeqCst) {
                    Ok(SessionAuth { token_id: Some("tok-c".into()), remote: true, ..Default::default() })
                } else {
                    Err(AuthError::unauthorized("revoked"))
                }
            }
            fn is_token_active(&self, token_id: &str) -> bool {
                self.active_checks.fetch_add(1, Ordering::SeqCst);
                token_id == "tok-c" && self.active.load(Ordering::SeqCst)
            }
        }

        let auth = Arc::new(CountingAuth { active: AtomicBool::new(true), active_checks: AtomicUsize::new(0) });
        let config = ServerConfig { authenticator: Some(auth.clone()), ..Default::default() };
        let state = State::new(config, Arc::new(NoTools));
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let head = crate::http::Head {
            method: "POST".into(),
            target: ENDPOINT.into(),
            minor_version: 1,
            headers: vec![
                ("Host".into(), "127.0.0.1".into()),
                ("Content-Type".into(), "application/json".into()),
                ("Authorization".into(), "Bearer tok".into()),
            ],
        };
        assert_eq!(state.handle(&Request { head, body: init.as_bytes().to_vec() }).status, 200);

        // Reset counter and simulate 60 FPS engine-thread polling: ZERO authenticator calls!
        auth.active_checks.store(0, Ordering::SeqCst);
        assert_eq!(state.sessions().len(), 1);
        assert_eq!(state.all_sessions().len(), 1);
        assert_eq!(
            auth.active_checks.load(Ordering::SeqCst),
            0,
            "sessions()/all_sessions() must never invoke Authenticator::is_token_active"
        );

        // Explicit protocol-thread pruning evicts revoked tokens cleanly.
        auth.active.store(false, Ordering::SeqCst);
        state.prune_revoked_sessions();
        assert!(auth.active_checks.load(Ordering::SeqCst) >= 1);
        auth.active_checks.store(0, Ordering::SeqCst);
        assert!(state.all_sessions().is_empty());
        assert_eq!(auth.active_checks.load(Ordering::SeqCst), 0);
    }
}
