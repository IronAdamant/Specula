//! Sockets and threads: an accept thread plus one thread per connection.
//!
//! Shutdown: set `stopping`, self-connect to wake the blocked `accept`, then the accept thread
//! waits for every request that is running to be answered, shuts down every open connection
//! socket (unblocking their reads) and joins the workers.
//!
//! Supports optional OS TLS via [`specula_sys::tls::TlsServerAcceptor`] (`ConnStream::Tls`),
//! per-IP and per-token concurrent connection caps, and an operator kill switch
//! ([`Shared::kill_remote_sessions`]) that cuts off remote traffic while leaving local loopback
//! traffic alive.

use crate::http::{self, ReadError, Request, Response};
use crate::mcp::{self, State};
use crate::DoorEventKind;
use specula_sys::tls::{TlsServerAcceptor, TlsStream};
use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Largest accepted request body.
pub(crate) const MAX_BODY: usize = 16 * 1024 * 1024;
/// A request's head (and the wait for its first byte) must be whole this long after the
/// server began to wait for it, however its bytes come: a peer that sends a byte now and then
/// cannot hold a connection past it (a deadline, not an idle limit that every byte restarts).
const HEAD_DEADLINE: Duration = Duration::from_secs(60);
/// A request's body must be whole this long after its head was.
const BODY_DEADLINE: Duration = Duration::from_secs(120);
/// Maximum time allowed for a TLS server handshake before dropping the socket.
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// Granularity at which blocked reads re-check the shutdown / kill-switch flag.
const POLL_STEP: Duration = Duration::from_millis(100);
/// A client that stops reading its response for this long is dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a stopping server waits for answers to be written, once every handler has
/// returned.
const STOP_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long an erroring connection keeps draining client input before closing.
const LINGER: Duration = Duration::from_secs(2);
const LINGER_STEP: Duration = Duration::from_millis(250);
/// Concurrent connections beyond this are answered 503 and closed.
const MAX_CONNECTIONS: usize = 256;
/// Rejected connections waiting for their 503 (beyond this they are closed outright).
const REJECT_QUEUE: usize = 64;
/// How long a rejected connection's close lingers while the client finishes sending.
const REJECT_LINGER: Duration = Duration::from_millis(500);

/// `TcpStream` wrapper that enforces cumulative deadlines, server shutdown, and the remote kill
/// switch on every underlying TLS socket read (handshake, `Head`, `Body`, and `Linger`) so a
/// trickled or empty-record TLS peer can never hold a connection past its deadline.
struct DeadlineTcpStream {
    stream: TcpStream,
    deadline: Option<Instant>,
    write_deadline: Option<Instant>,
    stopping: Arc<AtomicBool>,
    remote_killed: Arc<AtomicBool>,
    entry: Arc<ConnEntry>,
}

impl DeadlineTcpStream {
    fn new(
        stream: TcpStream,
        handshake_deadline: Instant,
        stopping: Arc<AtomicBool>,
        remote_killed: Arc<AtomicBool>,
        entry: Arc<ConnEntry>,
    ) -> Self {
        Self {
            stream,
            deadline: Some(handshake_deadline),
            write_deadline: Some(handshake_deadline),
            stopping,
            remote_killed,
            entry,
        }
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    fn clear_write_deadline(&mut self) {
        self.write_deadline = None;
    }

    fn get_ref(&self) -> &TcpStream {
        &self.stream
    }
}

impl Read for DeadlineTcpStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.stopping.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "server shutting down"));
            }
            if self.entry.is_remote() && self.remote_killed.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "remote access killed"));
            }
            if let Some(deadline) = self.deadline {
                let Some(rem) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "connection deadline exceeded"));
                };
                let _ = self.stream.set_read_timeout(Some(POLL_STEP.min(rem)));
            } else {
                let _ = self.stream.set_read_timeout(Some(POLL_STEP));
            }
            match self.stream.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                    ) =>
                {
                    if self.deadline.is_none() {
                        return Err(e);
                    }
                    continue;
                }
                other => return other,
            }
        }
    }
}

impl Write for DeadlineTcpStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(deadline) = self.write_deadline {
            if self.stopping.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "server shutting down"));
            }
            if self.entry.is_remote() && self.remote_killed.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "remote access killed"));
            }
            let Some(rem) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "TLS handshake deadline exceeded"));
            };
            let _ = self.stream.set_write_timeout(Some(rem));
        }
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(deadline) = self.write_deadline {
            if self.stopping.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "server shutting down"));
            }
            if self.entry.is_remote() && self.remote_killed.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "remote access killed"));
            }
            let Some(rem) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "TLS handshake deadline exceeded"));
            };
            let _ = self.stream.set_write_timeout(Some(rem));
        }
        self.stream.flush()
    }
}

/// Transport stream for one accepted connection (plaintext TCP or OS SChannel TLS).
enum ConnStream {
    Plain(TcpStream),
    Tls(TlsStream<DeadlineTcpStream>),
}

impl ConnStream {
    fn set_deadline(&mut self, deadline: Option<Instant>) {
        if let ConnStream::Tls(t) = self {
            t.get_mut().set_deadline(deadline);
        }
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) {
        match self {
            ConnStream::Plain(s) => {
                let _ = s.set_read_timeout(timeout);
            }
            ConnStream::Tls(t) => {
                let _ = t.get_ref().get_ref().set_read_timeout(timeout);
            }
        }
    }

    fn shutdown_write(&mut self) {
        match self {
            ConnStream::Plain(s) => {
                let _ = s.shutdown(Shutdown::Write);
            }
            ConnStream::Tls(t) => {
                let _ = t.shutdown();
                let _ = t.get_ref().get_ref().shutdown(Shutdown::Write);
            }
        }
    }
}

impl Read for ConnStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            ConnStream::Plain(s) => s.read(buf),
            ConnStream::Tls(t) => t.read(buf),
        }
    }
}

impl Write for ConnStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            ConnStream::Plain(s) => s.write(buf),
            ConnStream::Tls(t) => t.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            ConnStream::Plain(s) => s.flush(),
            ConnStream::Tls(t) => t.flush(),
        }
    }
}

/// Metadata kept per active connection for shutdown, per-IP/token caps, and remote kill switch.
struct ConnEntry {
    /// Cloned raw socket handle so shutdown and kill switch can unblock reads cleanly.
    stream: TcpStream,
    peer_ip: IpAddr,
    /// True once the connection came from a non-loopback peer or authenticated as remote.
    remote: AtomicBool,
    /// Authenticated token id bound to this connection, if any.
    token_id: Mutex<Option<String>>,
}

impl ConnEntry {
    fn new(stream: TcpStream, peer_ip: IpAddr) -> ConnEntry {
        ConnEntry {
            stream,
            peer_ip,
            remote: AtomicBool::new(!peer_ip.is_loopback()),
            token_id: Mutex::new(None),
        }
    }

    fn is_remote(&self) -> bool {
        !self.peer_ip.is_loopback() || self.remote.load(Ordering::SeqCst)
    }
}

pub(crate) struct Shared {
    pub state: State,
    tls: Option<TlsServerAcceptor>,
    max_conns_per_ip: usize,
    enforce_loopback_ip_cap: bool,
    max_conns_per_token: usize,
    remote_killed: Arc<AtomicBool>,
    /// (Set with `running` held, so that a request either began before the stop and is
    /// counted, or does not begin.)
    stopping: Arc<AtomicBool>,
    /// Requests being answered now: (with the handler, having their answer written).
    running: Mutex<(usize, usize)>,
    /// A request moved on (to its write, or out).
    moved: Condvar,
    /// Live connections, so shutdown and the kill switch can unblock their reads.
    conns: Mutex<HashMap<u64, Arc<ConnEntry>>>,
    /// How long a request's head and its body may take ([`HEAD_DEADLINE`], [`BODY_DEADLINE`];
    /// tests set them short).
    deadlines: (Duration, Duration),
    /// Cumulative deadline for a TLS handshake ([`TLS_HANDSHAKE_TIMEOUT`]; tests may shorten it).
    tls_handshake_timeout: Duration,
}

enum TokenBindResult {
    Ok,
    Switched,
    CapExceeded,
}

impl Shared {
    #[cfg(test)]
    pub fn new(state: State) -> Shared {
        Shared::new_with_limits(
            state,
            None,
            crate::DEFAULT_MAX_CONNS_PER_IP,
            false,
            crate::DEFAULT_MAX_CONNS_PER_TOKEN,
            Arc::new(AtomicBool::new(false)),
        )
    }

    pub fn new_with_limits(
        state: State,
        tls: Option<TlsServerAcceptor>,
        max_conns_per_ip: usize,
        enforce_loopback_ip_cap: bool,
        max_conns_per_token: usize,
        remote_killed: Arc<AtomicBool>,
    ) -> Shared {
        Shared {
            state,
            tls,
            max_conns_per_ip,
            enforce_loopback_ip_cap,
            max_conns_per_token,
            remote_killed,
            stopping: Arc::new(AtomicBool::new(false)),
            running: Mutex::new((0, 0)),
            moved: Condvar::new(),
            conns: Mutex::new(HashMap::new()),
            deadlines: (HEAD_DEADLINE, BODY_DEADLINE),
            tls_handshake_timeout: TLS_HANDSHAKE_TIMEOUT,
        }
    }

    pub fn is_remote_killed(&self) -> bool {
        self.remote_killed.load(Ordering::SeqCst)
    }

    /// Sets the remote kill switch, closes all remote/non-loopback sockets, and evicts all
    /// remote MCP sessions while leaving local loopback traffic alive.
    pub fn kill_remote_sessions(&self) -> usize {
        self.remote_killed.store(true, Ordering::SeqCst);
        let to_close: Vec<TcpStream> = {
            let conns = self.conns();
            conns
                .values()
                .filter(|entry| entry.is_remote())
                .filter_map(|entry| entry.stream.try_clone().ok())
                .collect()
        };
        for s in to_close {
            let _ = s.shutdown(Shutdown::Both);
        }
        let evicted = self.state.evict_remote_sessions();
        self.state.emit_door(
            DoorEventKind::RemoteKilled,
            None,
            None,
            format!("remote kill switch tripped ({evicted} session(s) evicted)"),
        );
        evicted
    }

    /// Binds `token_id` to connection `conn_id` BEFORE reading body or executing any handler,
    /// rejecting keep-alive token switches and enforcing `max_conns_per_token`.
    fn register_token_conn(&self, conn_id: u64, entry: &Arc<ConnEntry>, token_id: Option<&str>) -> TokenBindResult {
        let conns = self.conns();
        let existing = entry.token_id.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match (existing.as_deref(), token_id) {
            (Some(prev), Some(next)) if prev == next => TokenBindResult::Ok,
            (Some(_), _) => TokenBindResult::Switched,
            (None, None) => TokenBindResult::Ok,
            (None, Some(tid)) => {
                if self.max_conns_per_token > 0 {
                    let others = conns
                        .iter()
                        .filter(|(&id, other)| {
                            id != conn_id
                                && other.token_id.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(tid)
                        })
                        .count();
                    if others >= self.max_conns_per_token {
                        return TokenBindResult::CapExceeded;
                    }
                }
                *entry.token_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(tid.to_owned());
                TokenBindResult::Ok
            }
        }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, (usize, usize)> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A request begins: counted until its answer is written (the value's drop). `None` once
    /// the server is stopping: the request is not begun.
    fn begin(&self) -> Option<Running<'_>> {
        let mut running = self.running();
        if self.stopping.load(Ordering::SeqCst) {
            return None;
        }
        running.0 += 1;
        Some(Running { shared: self, writing: false })
    }

    /// The stop: no request begins from here on.
    fn stop_beginning(&self) {
        let _held = self.running();
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// Waits until every request that began is answered: for its handler as long as that
    /// takes, then for the writes at most `writes`.
    fn wait_answered(&self, writes: Duration) {
        let mut running = self.running();
        while running.0 > 0 {
            running = self.moved.wait(running).unwrap_or_else(|e| e.into_inner());
        }
        let since = Instant::now();
        while running.1 > 0 {
            let Some(left) = writes.checked_sub(since.elapsed()).filter(|d| !d.is_zero()) else { break };
            running = self.moved.wait_timeout(running, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn conns(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Arc<ConnEntry>>> {
        self.conns.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(crate) fn spawn_accept(listener: TcpListener, shared: Arc<Shared>) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new().name("specula-mcp-accept".into()).spawn(move || accept_loop(listener, shared))
}

/// Stops the server whose accept thread is `accept`, listening on `addr`.
pub(crate) fn stop(shared: &Shared, addr: SocketAddr, accept: JoinHandle<()>) {
    shared.stop_beginning();
    // Wake the blocked accept(); retry briefly in case the backlog is momentarily full.
    let wake_addr = if addr.ip().is_unspecified() {
        match addr {
            SocketAddr::V4(v4) => SocketAddr::from((Ipv4Addr::LOCALHOST, v4.port())),
            SocketAddr::V6(v6) => SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, v6.port())),
        }
    } else {
        addr
    };
    for _ in 0..50 {
        if accept.is_finished() || TcpStream::connect_timeout(&wake_addr, Duration::from_millis(200)).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = accept.join();
    shared.state.clear_sessions();
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    let mut workers: Vec<JoinHandle<()>> = Vec::new();
    let mut next_id: u64 = 0;
    let (reject, rejected) = mpsc::sync_channel::<TcpStream>(REJECT_QUEUE);
    let rejecter = thread::Builder::new()
        .name("specula-mcp-reject".into())
        .spawn({
            let shared = Arc::clone(&shared);
            move || rejected.into_iter().for_each(|stream| answer_busy(&shared.stopping, stream))
        })
        .ok();
    for incoming in listener.incoming() {
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        let stream = match incoming {
            Ok(stream) => stream,
            Err(e) => {
                eprintln!("specula-protocol: accept failed: {e}");
                thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        let Ok(peer_ip) = stream.peer_addr().map(|a| a.ip()) else {
            // Fail closed: never treat a socket with an unknown peer address as loopback.
            continue;
        };
        // If remote kill switch is tripped, refuse non-loopback sockets before TLS handshake.
        if !peer_ip.is_loopback() && shared.is_remote_killed() {
            shared.state.emit_door(
                DoorEventKind::RemoteKilled,
                Some(peer_ip),
                None,
                "rejected non-loopback connection: remote kill switch active",
            );
            continue;
        }
        workers.retain(|h| !h.is_finished());
        if workers.len() >= MAX_CONNECTIONS {
            if shared.tls.is_none() {
                if let Err(TrySendError::Full(stream) | TrySendError::Disconnected(stream)) = reject.try_send(stream) {
                    let _ = (&stream).write_all(&busy_response().to_bytes(false));
                }
            }
            continue;
        }
        // Per-IP concurrent connection cap (always enforced for non-loopback peers, and on
        // loopback when auth is enabled or a custom cap was configured).
        if shared.max_conns_per_ip > 0 && (!peer_ip.is_loopback() || shared.enforce_loopback_ip_cap) {
            let ip_count = shared.conns().values().filter(|e| e.peer_ip == peer_ip).count();
            if ip_count >= shared.max_conns_per_ip {
                shared.state.emit_door(
                    DoorEventKind::ConnCap,
                    Some(peer_ip),
                    None,
                    format!("per-IP connection cap reached ({})", shared.max_conns_per_ip),
                );
                if shared.tls.is_none() {
                    if let Err(TrySendError::Full(stream) | TrySendError::Disconnected(stream)) = reject.try_send(stream)
                    {
                        let _ = (&stream).write_all(&busy_response().to_bytes(false));
                    }
                }
                continue;
            }
        }
        let Ok(handle) = stream.try_clone() else { continue };
        let id = next_id;
        next_id += 1;
        let entry = Arc::new(ConnEntry::new(handle, peer_ip));
        shared.conns().insert(id, Arc::clone(&entry));
        let worker_shared = Arc::clone(&shared);
        let spawned = thread::Builder::new().name(format!("specula-mcp-conn-{id}")).spawn(move || {
            let _guard = ConnGuard { shared: &worker_shared, id };
            serve_connection(&worker_shared, stream, id, entry);
        });
        match spawned {
            Ok(h) => workers.push(h),
            Err(e) => {
                eprintln!("specula-protocol: could not spawn connection thread: {e}");
                shared.conns().remove(&id);
            }
        }
    }
    drop(reject);
    if let Some(r) = rejecter {
        let _ = r.join();
    }
    shared.wait_answered(STOP_WRITE_TIMEOUT);
    let open: Vec<Arc<ConnEntry>> = shared.conns().drain().map(|(_, s)| s).collect();
    for s in open {
        let _ = s.stream.shutdown(Shutdown::Both);
    }
    for h in workers {
        let _ = h.join();
    }
}

fn busy_response() -> Response {
    mcp::error_response(503, -32000, "Service Unavailable: too many connections; retry shortly").header("Retry-After", "1")
}

/// What a request that was whole only after the stop began is told, where it can still be
/// told (review R3: it was closed on with nothing said): it was not begun.
fn stopping_response() -> Response {
    mcp::error_response(
        503,
        -32000,
        "Service Unavailable: the server is stopping; the request was not begun and nothing was applied",
    )
}

/// Answers a connection over the limit with 503, then closes it gently (see [`send_http_error`]).
fn answer_busy(stopping: &AtomicBool, stream: TcpStream) {
    if stopping.load(Ordering::SeqCst) {
        return;
    }
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let mut head = [0u8; 16 * 1024];
    let _ = (&stream).read(&mut head);
    let mut plain = ConnStream::Plain(stream);
    if !send(&mut plain, &busy_response(), false) {
        return;
    }
    linger(&mut plain, REJECT_LINGER, Some(stopping));
}

/// A request that began and is not yet answered ([`Shared::begin`]): with its handler, then
/// (after [`Running::answered`]) having its answer written.
struct Running<'a> {
    shared: &'a Shared,
    writing: bool,
}

impl Running<'_> {
    fn answered(&mut self) {
        let mut running = self.shared.running();
        running.0 -= 1;
        running.1 += 1;
        self.writing = true;
        self.shared.moved.notify_all();
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut running = self.shared.running();
        if self.writing {
            running.1 -= 1;
        } else {
            running.0 -= 1;
        }
        self.shared.moved.notify_all();
    }
}

/// Deregisters a connection when its thread ends, even by panic.
struct ConnGuard<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        self.shared.conns().remove(&self.id);
    }
}

/// Which part of a request a deadline ran out on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Head,
    Body,
}

/// The connection's read side. Reads poll in short steps so a blocked read notices shutdown or
/// remote kill switch and enforces whole-head / whole-body deadlines.
struct ConnReader<'a> {
    stream: ConnStream,
    shared: &'a Shared,
    entry: Arc<ConnEntry>,
    /// The part being read, and by when it must be whole.
    deadline: (Part, Instant),
    /// Set when a read found the deadline passed.
    expired: Option<Part>,
    /// Bytes read since the part began (beyond what the buffer already held).
    received: usize,
}

impl ConnReader<'_> {
    fn expect(&mut self, part: Part, within: Duration) {
        let deadline = Instant::now() + within;
        self.deadline = (part, deadline);
        self.stream.set_deadline(Some(deadline));
        self.received = 0;
    }
}

impl Read for ConnReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.shared.stopping.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "server shutting down"));
            }
            if self.entry.is_remote() && self.shared.is_remote_killed() {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "remote access killed"));
            }
            if Instant::now() >= self.deadline.1 {
                self.expired = Some(self.deadline.0);
                return Err(io::Error::new(io::ErrorKind::TimedOut, "request deadline passed"));
            }
            match self.stream.read(buf) {
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Ok(n) => {
                    self.received += n;
                    return Ok(n);
                }
                other => return other,
            }
        }
    }
}

/// What a peer whose request was not whole by its deadline is told (when it had sent part of
/// one), before the connection closes.
fn deadline_error(part: Part, within: Duration) -> http::HttpError {
    let what = match part {
        Part::Head => "head",
        Part::Body => "body",
    };
    http::HttpError::new(408, format!("request deadline: the request's {what} was not whole within {} ms", within.as_millis()))
}

fn serve_connection(shared: &Shared, stream: TcpStream, conn_id: u64, entry: Arc<ConnEntry>) {
    let _ = stream.set_nodelay(true);
    let conn_stream = if let Some(acceptor) = &shared.tls {
        let deadline = Instant::now() + shared.tls_handshake_timeout;
        let wrapped = DeadlineTcpStream::new(
            stream,
            deadline,
            Arc::clone(&shared.stopping),
            Arc::clone(&shared.remote_killed),
            Arc::clone(&entry),
        );
        match acceptor.accept_with_deadline(wrapped, Some(deadline)) {
            Ok(mut tls_stream) => {
                tls_stream.get_mut().clear_write_deadline();
                tls_stream.get_mut().set_deadline(Some(Instant::now() + shared.deadlines.0));
                let _ = tls_stream.get_ref().get_ref().set_read_timeout(Some(POLL_STEP));
                let _ = tls_stream.get_ref().get_ref().set_write_timeout(Some(WRITE_TIMEOUT));
                ConnStream::Tls(tls_stream)
            }
            Err(_) => return,
        }
    } else {
        let _ = stream.set_read_timeout(Some(POLL_STEP));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        ConnStream::Plain(stream)
    };

    let (head_within, body_within) = shared.deadlines;
    let deadline = (Part::Head, Instant::now() + head_within);
    let mut reader = BufReader::new(ConnReader {
        stream: conn_stream,
        shared,
        entry: Arc::clone(&entry),
        deadline,
        expired: None,
        received: 0,
    });
    while !shared.stopping.load(Ordering::SeqCst) {
        if entry.is_remote() && shared.is_remote_killed() {
            return;
        }
        reader.get_mut().expect(Part::Head, head_within);
        let head = match http::read_head(&mut reader) {
            Ok(Some(head)) => head,
            Ok(None) => return,
            Err(ReadError::Closed) => {
                if reader.get_ref().expired.is_some() && reader.get_ref().received > 0 {
                    return send_http_error(
                        &mut reader.get_mut().stream,
                        deadline_error(Part::Head, head_within),
                        shared.state.require_auth_before_route(),
                        &shared.stopping,
                    );
                }
                return;
            }
            Err(ReadError::Http(e)) => {
                return send_http_error(
                    &mut reader.get_mut().stream,
                    e,
                    shared.state.require_auth_before_route(),
                    &shared.stopping,
                );
            }
        };

        // Validate kill switch, backoff, pre-body auth, Host/Origin, and per-token connection
        // binding strictly BEFORE framing checks, 100-Continue, body reading, or handler dispatch.
        let check = match shared.state.check_head(&head, Some(entry.peer_ip)) {
            Ok(check) => check,
            Err(resp) => {
                return send_early_reject(&mut reader.get_mut().stream, &resp, &shared.stopping);
            }
        };
        if check.is_remote {
            entry.remote.store(true, Ordering::SeqCst);
        }
        match shared.register_token_conn(conn_id, &entry, check.token_id.as_deref()) {
            TokenBindResult::Ok => {}
            TokenBindResult::Switched => {
                shared.state.emit_door(
                    DoorEventKind::AuthFailed,
                    Some(entry.peer_ip),
                    check.token_id.clone(),
                    "token switched on keep-alive connection",
                );
                return send_early_reject(&mut reader.get_mut().stream, &Response::new(403), &shared.stopping);
            }
            TokenBindResult::CapExceeded => {
                shared.state.emit_door(
                    DoorEventKind::ConnCap,
                    Some(entry.peer_ip),
                    check.token_id.clone(),
                    format!("per-token connection cap reached ({})", shared.max_conns_per_token),
                );
                let resp = mcp::error_response(
                    429,
                    -32000,
                    format!(
                        "Too Many Requests: token already holds {} concurrent connection(s)",
                        shared.max_conns_per_token
                    ),
                )
                .header("Retry-After", "1");
                return send_early_reject(&mut reader.get_mut().stream, &resp, &shared.stopping);
            }
        }

        reader.get_mut().expect(Part::Body, body_within);
        let framing = match http::framing(&head, MAX_BODY) {
            Ok(f) => f,
            Err(e) => return send_http_error(&mut reader.get_mut().stream, e, false, &shared.stopping),
        };
        if head.expects_continue() && framing != http::Framing::Length(0) {
            if reader.get_mut().stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
                return;
            }
            let _ = reader.get_mut().stream.flush();
        }
        let body = match http::read_body(&mut reader, framing, MAX_BODY) {
            Ok(body) => body,
            Err(ReadError::Closed) if reader.get_ref().expired == Some(Part::Body) => {
                return send_http_error(
                    &mut reader.get_mut().stream,
                    deadline_error(Part::Body, body_within),
                    false,
                    &shared.stopping,
                );
            }
            Err(ReadError::Closed) => return,
            Err(ReadError::Http(e)) => {
                return send_http_error(&mut reader.get_mut().stream, e, false, &shared.stopping);
            }
        };
        let req = Request { head, body };
        let Some(mut running) = shared.begin() else {
            send(&mut reader.get_mut().stream, &stopping_response(), false);
            return;
        };
        let response = shared.state.handle_checked(&req, Some(entry.peer_ip), check);
        running.answered();
        let keep_alive = req.head.keep_alive()
            && !shared.stopping.load(Ordering::SeqCst)
            && !(entry.is_remote() && shared.is_remote_killed());
        let sent = send(&mut reader.get_mut().stream, &response, keep_alive);
        drop(running);
        if !sent || !keep_alive {
            return;
        }
    }
}

fn send(stream: &mut ConnStream, response: &Response, keep_alive: bool) -> bool {
    stream.write_all(&response.to_bytes(keep_alive)).and_then(|_| stream.flush()).is_ok()
}

/// Answers a pre-body rejection (`401`/`403`/`429`/`503`) and closes cleanly without reading
/// or buffering any request body.
fn send_early_reject(stream: &mut ConnStream, resp: &Response, stopping: &AtomicBool) {
    if !send(stream, resp, false) {
        return;
    }
    linger(stream, REJECT_LINGER, Some(stopping));
}

/// Answers a framing-level error and closes: the rest of the stream cannot be trusted.
fn send_http_error(stream: &mut ConnStream, e: http::HttpError, bare: bool, stopping: &AtomicBool) {
    let resp = if bare {
        Response::new(e.status)
    } else {
        mcp::error_response(e.status, -32000, format!("{}: {}", http::reason(e.status), e.message))
    };
    if !send(stream, &resp, false) {
        return;
    }
    linger(stream, LINGER, Some(stopping));
}

/// Half-closes `stream` and discards what the client still sends for up to `how_long`, so the
/// final close doesn't reset the connection before the client has read the response.
fn linger(stream: &mut ConnStream, how_long: Duration, stopping: Option<&AtomicBool>) {
    stream.shutdown_write();
    let deadline = Instant::now() + how_long;
    stream.set_deadline(Some(deadline));
    let step = LINGER_STEP.min(how_long);
    if !step.is_zero() {
        stream.set_read_timeout(Some(step));
    }
    let mut sink = [0u8; 16 * 1024];
    while Instant::now() < deadline && !stopping.is_some_and(|s| s.load(Ordering::SeqCst)) {
        match stream.read(&mut sink) {
            Ok(0) => break,
            Err(e) if !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => break,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ServerConfig, SessionInfo, ToolDef, ToolHandler, ToolOutput};
    use specula_core::Json;

    struct NoTools;

    impl ToolHandler for NoTools {
        fn tools(&self) -> Vec<ToolDef> {
            Vec::new()
        }

        fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
            ToolOutput::text("")
        }
    }

    fn shared() -> Arc<Shared> {
        let config = ServerConfig { bind: "127.0.0.1:0".into(), server_name: "t".into(), server_version: "0".into(), ..Default::default() };
        Arc::new(Shared::new(State::new(config, Arc::new(NoTools))))
    }

    #[test]
    fn a_stop_waits_for_handlers_and_gives_writes_their_limit() {
        let s = shared();
        let handled = s.begin().expect("the server runs: a request begins");
        s.stop_beginning();
        assert!(s.begin().is_none(), "nothing begins once the server is stopping");
        let (done_tx, done) = mpsc::channel();
        let waiter = thread::spawn({
            let s = Arc::clone(&s);
            move || {
                s.wait_answered(Duration::ZERO);
                done_tx.send(()).unwrap();
            }
        });
        assert!(done.recv_timeout(Duration::from_millis(200)).is_err(), "a handler is waited for, whatever the writes' limit");
        drop(handled);
        done.recv_timeout(Duration::from_secs(30)).expect("the wait ends when the request does");
        waiter.join().unwrap();
        let s = shared();
        let mut written = s.begin().unwrap();
        written.answered();
        assert_eq!(*s.running(), (0, 1), "in one count or the other");
        let asked = Instant::now();
        s.wait_answered(Duration::from_millis(50));
        assert!(asked.elapsed() >= Duration::from_millis(50), "the write was given its limit: {:?}", asked.elapsed());
        drop(written);
        assert_eq!(*s.running(), (0, 0));
        s.wait_answered(Duration::from_secs(3600));
        let late = stopping_response();
        assert_eq!(late.status, 503);
        assert!(String::from_utf8_lossy(&late.body).contains("not begun"), "{}", String::from_utf8_lossy(&late.body));
    }

    #[test]
    fn a_trickled_request_is_closed_by_its_deadline() {
        let cases: [(&str, &[u8]); 2] = [
            ("head", b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nX-Slow: "),
            ("body", b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 1000000\r\n\r\n"),
        ];
        for (part, first) in cases {
            let config = ServerConfig { bind: "127.0.0.1:0".into(), server_name: "t".into(), server_version: "0".into(), ..Default::default() };
            let mut s = Shared::new(State::new(config, Arc::new(NoTools)));
            s.deadlines = (Duration::from_millis(300), Duration::from_millis(300));
            let s = Arc::new(s);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let (conn, peer) = listener.accept().unwrap();
            let entry = Arc::new(ConnEntry::new(conn.try_clone().unwrap(), peer.ip()));
            client.write_all(first).unwrap();
            let server = thread::spawn({
                let s = Arc::clone(&s);
                move || serve_connection(&s, conn, 0, entry)
            });
            let mut writer = client.try_clone().unwrap();
            let answered = Arc::new(AtomicBool::new(false));
            let trickle = thread::spawn({
                let answered = Arc::clone(&answered);
                move || {
                    for _ in 0..3000 {
                        if answered.load(Ordering::SeqCst) || writer.write_all(b"a").is_err() {
                            return false;
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                    true
                }
            });
            client.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
            let mut answer = Vec::new();
            let _ = client.read_to_end(&mut answer);
            answered.store(true, Ordering::SeqCst);
            let ran_out = trickle.join().unwrap();
            let answer = String::from_utf8_lossy(&answer);
            assert!(!ran_out, "{part}: the connection was closed only after the bytes stopped coming: {answer:?}");
            assert!(answer.starts_with("HTTP/1.1 408"), "{part}: closed without the deadline's answer: {answer:?}");
            assert!(answer.contains(&format!("request deadline: the request's {part} was not whole")), "{part}: {answer}");
            server.join().unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn slow_loris_tls_handshake_is_closed_at_cumulative_deadline() {
        use specula_sys::tls::{ServerCertConfig, TlsServerAcceptor};

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");
        let config = ServerConfig {
            bind: "127.0.0.1:0".into(),
            server_name: "t".into(),
            server_version: "0".into(),
            ..Default::default()
        };
        let mut s = Shared::new_with_limits(
            State::new(config, Arc::new(NoTools)),
            Some(acceptor),
            crate::DEFAULT_MAX_CONNS_PER_IP,
            false,
            crate::DEFAULT_MAX_CONNS_PER_TOKEN,
            Arc::new(AtomicBool::new(false)),
        );
        s.tls_handshake_timeout = Duration::from_millis(250);
        let s = Arc::new(s);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (conn, peer) = listener.accept().unwrap();
        let entry = Arc::new(ConnEntry::new(conn.try_clone().unwrap(), peer.ip()));

        let server = thread::spawn({
            let s = Arc::clone(&s);
            move || serve_connection(&s, conn, 0, entry)
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stop_trickle = Arc::clone(&stop);
        let trickle = thread::spawn(move || {
            let hdr = [0x16u8, 0x03, 0x01, 0x00, 0x40];
            for i in 0..100usize {
                if stop_trickle.load(Ordering::SeqCst) {
                    return false;
                }
                let b = hdr.get(i).copied().unwrap_or(0);
                if client.write_all(&[b]).is_err() {
                    return false;
                }
                thread::sleep(Duration::from_millis(60));
            }
            true
        });

        let start = Instant::now();
        server.join().unwrap();
        let elapsed = start.elapsed();
        stop.store(true, Ordering::SeqCst);
        let ran_out = trickle.join().unwrap();
        assert!(!ran_out, "slow-loris TLS peer should be cut off before exhausting writes");
        assert!(
            elapsed < specula_core::speed_budget(Duration::from_secs(3)),
            "TLS handshake took {elapsed:?} despite 250ms cumulative deadline"
        );
    }

    #[cfg(windows)]
    #[test]
    fn trickled_post_handshake_tls_records_terminate_at_head_and_linger_deadlines() {
        use specula_sys::tls::{ServerCertConfig, TlsClientConfig, TlsServerAcceptor, TlsStream};

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");

        // Sub-case 1: Post-handshake partial HTTP head followed by a trickled 1-byte/50ms
        // incomplete TLS record must still expire at the 300ms Head deadline (408) instead of
        // hanging inside SChannel's DecryptMessage loop.
        {
            let config = ServerConfig {
                bind: "127.0.0.1:0".into(),
                server_name: "t".into(),
                server_version: "0".into(),
                ..Default::default()
            };
            let mut s = Shared::new_with_limits(
                State::new(config, Arc::new(NoTools)),
                Some(acceptor.clone()),
                crate::DEFAULT_MAX_CONNS_PER_IP,
                false,
                crate::DEFAULT_MAX_CONNS_PER_TOKEN,
                Arc::new(AtomicBool::new(false)),
            );
            s.deadlines = (Duration::from_millis(300), Duration::from_millis(300));
            let s = Arc::new(s);

            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let mut raw_writer = tcp.try_clone().unwrap();
            let (conn, peer) = listener.accept().unwrap();
            let entry = Arc::new(ConnEntry::new(conn.try_clone().unwrap(), peer.ip()));
            let server = thread::spawn({
                let s = Arc::clone(&s);
                move || serve_connection(&s, conn, 0, entry)
            });

            let mut tls = TlsStream::connect_client(
                tcp,
                &TlsClientConfig {
                    server_name: Some("localhost".into()),
                    accept_invalid_certs_for_test: true,
                },
            )
            .expect("client TLS handshake");
            tls.write_all(b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nX-Slow: ").unwrap();
            tls.flush().unwrap();

            let stop = Arc::new(AtomicBool::new(false));
            let stop_trickle = Arc::clone(&stop);
            // Trickle 1 byte every 50ms of an incomplete 16 KiB TLS application-data record.
            let trickle = thread::spawn(move || {
                let hdr = [0x17u8, 0x03, 0x03, 0x40, 0x00];
                for i in 0..400usize {
                    if stop_trickle.load(Ordering::SeqCst) {
                        return false;
                    }
                    let b = hdr.get(i).copied().unwrap_or(0);
                    if raw_writer.write_all(&[b]).is_err() {
                        return false;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                true
            });

            let start = Instant::now();
            tls.get_ref().set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut answer = Vec::new();
            let _ = tls.read_to_end(&mut answer);
            let elapsed = start.elapsed();
            stop.store(true, Ordering::SeqCst);
            let ran_out = trickle.join().unwrap();
            server.join().unwrap();

            let answer = String::from_utf8_lossy(&answer);
            assert!(!ran_out, "post-handshake TLS trickler should have been cut off at Head deadline: {answer:?}");
            assert!(
                answer.starts_with("HTTP/1.1 408"),
                "expected encrypted 408 timeout response, got: {answer:?}"
            );
            assert!(
                answer.contains("request deadline: the request's head was not whole"),
                "unexpected 408 body: {answer:?}"
            );
            assert!(
                elapsed < specula_core::speed_budget(Duration::from_secs(3)),
                "post-handshake trickled TLS head took {elapsed:?} despite 300ms deadline"
            );
        }

        // Sub-case 2: Post-handshake immediate 1-byte/50ms trickled incomplete TLS record (0 HTTP
        // bytes sent) must also terminate promptly at the 300ms Head deadline.
        {
            let config = ServerConfig {
                bind: "127.0.0.1:0".into(),
                server_name: "t".into(),
                server_version: "0".into(),
                ..Default::default()
            };
            let mut s = Shared::new_with_limits(
                State::new(config, Arc::new(NoTools)),
                Some(acceptor.clone()),
                crate::DEFAULT_MAX_CONNS_PER_IP,
                false,
                crate::DEFAULT_MAX_CONNS_PER_TOKEN,
                Arc::new(AtomicBool::new(false)),
            );
            s.deadlines = (Duration::from_millis(300), Duration::from_millis(300));
            let s = Arc::new(s);

            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let (conn, peer) = listener.accept().unwrap();
            let entry = Arc::new(ConnEntry::new(conn.try_clone().unwrap(), peer.ip()));
            let server = thread::spawn({
                let s = Arc::clone(&s);
                move || serve_connection(&s, conn, 0, entry)
            });

            let tls = TlsStream::connect_client(
                tcp,
                &TlsClientConfig {
                    server_name: Some("localhost".into()),
                    accept_invalid_certs_for_test: true,
                },
            )
            .expect("client TLS handshake");
            let mut raw = tls.into_inner();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_trickle = Arc::clone(&stop);
            let trickle = thread::spawn(move || {
                let hdr = [0x17u8, 0x03, 0x03, 0x40, 0x00];
                for i in 0..400usize {
                    if stop_trickle.load(Ordering::SeqCst) {
                        return false;
                    }
                    let b = hdr.get(i).copied().unwrap_or(0);
                    if raw.write_all(&[b]).is_err() {
                        return false;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                true
            });

            let start = Instant::now();
            server.join().unwrap();
            let elapsed = start.elapsed();
            stop.store(true, Ordering::SeqCst);
            let ran_out = trickle.join().unwrap();
            assert!(!ran_out, "trickler must be cut off before exhausting writes");
            assert!(
                elapsed < specula_core::speed_budget(Duration::from_secs(3)),
                "post-handshake trickled TLS connection took {elapsed:?} despite 300ms deadline"
            );
        }

        // Sub-case 3: Malformed HTTP triggering `linger()` over TLS while client trickles
        // 1-byte/50ms incomplete TLS records must terminate at the LINGER deadline instead of hanging.
        {
            let config = ServerConfig {
                bind: "127.0.0.1:0".into(),
                server_name: "t".into(),
                server_version: "0".into(),
                ..Default::default()
            };
            let s = Arc::new(Shared::new_with_limits(
                State::new(config, Arc::new(NoTools)),
                Some(acceptor),
                crate::DEFAULT_MAX_CONNS_PER_IP,
                false,
                crate::DEFAULT_MAX_CONNS_PER_TOKEN,
                Arc::new(AtomicBool::new(false)),
            ));

            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let mut raw_writer = tcp.try_clone().unwrap();
            let (conn, peer) = listener.accept().unwrap();
            let entry = Arc::new(ConnEntry::new(conn.try_clone().unwrap(), peer.ip()));
            let server = thread::spawn({
                let s = Arc::clone(&s);
                move || serve_connection(&s, conn, 0, entry)
            });

            let mut tls = TlsStream::connect_client(
                tcp,
                &TlsClientConfig {
                    server_name: Some("localhost".into()),
                    accept_invalid_certs_for_test: true,
                },
            )
            .expect("client TLS handshake");
            tls.write_all(b"THIS IS NOT HTTP\r\n\r\n").unwrap();
            tls.flush().unwrap();

            let stop = Arc::new(AtomicBool::new(false));
            let stop_trickle = Arc::clone(&stop);
            let trickle = thread::spawn(move || {
                let hdr = [0x17u8, 0x03, 0x03, 0x40, 0x00];
                for i in 0..400usize {
                    if stop_trickle.load(Ordering::SeqCst) {
                        return false;
                    }
                    let b = hdr.get(i).copied().unwrap_or(0);
                    if raw_writer.write_all(&[b]).is_err() {
                        return false;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                true
            });

            let start = Instant::now();
            server.join().unwrap();
            let elapsed = start.elapsed();
            stop.store(true, Ordering::SeqCst);
            let ran_out = trickle.join().unwrap();
            assert!(!ran_out, "linger trickler must be cut off at LINGER deadline");
            assert!(
                elapsed < specula_core::speed_budget(Duration::from_secs(5)),
                "TLS linger took {elapsed:?} despite 2s LINGER deadline"
            );
        }
    }
}
