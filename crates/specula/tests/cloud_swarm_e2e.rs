#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Cloud-swarm security, transport, and fairness end-to-end test suite (M6 Part 9):
//! - Shape 1 (`--require-tokens` loopback): CLI token issuance/listing/revocation, hard 30-day
//!   expiry cap, zero secret/hash leakage, bare pre-route 401, Host/Origin 403 -> `Channel::Door`,
//!   remote `lead` zero-capability defaults, remote `owner` refusal unless opted in, live mid-run
//!   revocation, per-token `max_sessions` 429 cap, and `Server::kill_remote_sessions` 503 cutoff.
//! - Shape 2 (`#[cfg(windows)]`): live Windows SChannel OS TLS 1.2/1.3 encrypted MCP session with
//!   `TokenStore` + `require_auth_before_route`.
//! - Non-loopback bind refusal without BOTH authenticator and OS TLS (naming Tailscale/SSH/WireGuard).
//! - 64-agent hostile saturation fairness drill over `specula::schedule::FairQueue`.

use specula::inputguard;
use specula::schedule::FairQueue;
use specula::tokens::{
    cli_token_list, cli_token_new, cli_token_revoke, NewTokenSpec, TokenStore, MAX_EXPIRES_DAYS,
    TOKENS_FORMAT,
};
use specula_core::Json;
use specula_protocol::{
    Capabilities, RateLimits, Server, ServerConfig, SessionInfo, ToolDef, ToolHandler, ToolOutput,
};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("specula-cswarm-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct SwarmTestTools;

impl ToolHandler for SwarmTestTools {
    fn tools(&self) -> Vec<ToolDef> {
        vec![ToolDef {
            name: "world_ping".into(),
            description: "Echoes verified session auth context".into(),
            input_schema: Json::obj([("type", Json::from("object"))]),
        }]
    }

    fn call(&self, session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
        if name != "world_ping" {
            return ToolOutput::error("unknown tool");
        }
        let auth = &session.auth;
        let out = Json::obj([
            ("token_id", auth.token_id.as_deref().map_or(Json::Null, Json::from)),
            ("granted_role", auth.granted_role.as_deref().map_or(Json::Null, Json::from)),
            ("bound_name", auth.bound_name.as_deref().map_or(Json::Null, Json::from)),
            ("remote", Json::Bool(auth.remote)),
            (
                "capabilities",
                Json::obj([
                    ("native", Json::Bool(auth.capabilities.native)),
                    ("window", Json::Bool(auth.capabilities.window)),
                    ("source", Json::Bool(auth.capabilities.source)),
                    ("disk", Json::Bool(auth.capabilities.disk)),
                ]),
            ),
            ("calls_per_sec", Json::from(auth.rate.calls_per_sec)),
            ("max_sessions", auth.max_sessions.map_or(Json::Null, Json::from)),
            ("echo", args.get("msg").cloned().unwrap_or(Json::Null)),
        ]);
        ToolOutput::text(out.to_string())
    }
}

#[derive(Debug)]
struct HttpResp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn body_str(&self) -> &str {
        std::str::from_utf8(&self.body).expect("utf-8 body")
    }

    fn json(&self) -> Json {
        Json::parse(self.body_str()).expect("valid JSON response")
    }

    fn tool_json(&self) -> Json {
        let rpc = self.json();
        let text = rpc
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(Json::as_array)
            .and_then(|c| c.first())
            .and_then(|item| item.get("text"))
            .and_then(Json::as_str)
            .expect("tool text content");
        Json::parse(text).expect("tool JSON payload")
    }
}

fn send_http<S: Read + Write>(
    stream: &mut S,
    host: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> HttpResp {
    let mut head = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).expect("write head");
    stream.write_all(body).expect("write body");
    stream.flush().expect("flush");

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).expect("read status");
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("bad status line: {status_line:?}"));

    let mut resp_headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read header");
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            resp_headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let content_len: usize = resp_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut resp_body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut resp_body).expect("read body");
    }
    HttpResp { status, headers: resp_headers, body: resp_body }
}

fn post_plain(addr: SocketAddr, host: &str, headers: &[(&str, &str)], body: &[u8]) -> HttpResp {
    let mut tcp = TcpStream::connect(addr).expect("tcp connect");
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
    send_http(&mut tcp, host, headers, body)
}

const INIT_BODY: &[u8] = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"swarm-test","version":"1.0"}}}"#;
const LIST_BODY: &[u8] = br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
const CALL_BODY: &[u8] = br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"world_ping","arguments":{"msg":"hello"}}}"#;

#[test]
fn shape1_loopback_tokens_door_revocation_caps_and_kill_switch() {
    let tmp = TempDir::new("shape1");
    let token_file = tmp.0.join("tokens.json");

    // 1. Issue builder, reviewer, lead, and owner tokens via CLI helpers; enforce 30-day hard cap.
    let builder_spec = NewTokenSpec {
        name: "builder_1".into(),
        role: "agent".into(),
        tools: Some(vec!["world".into()]),
        capabilities: Capabilities::none(),
        world_scopes: vec!["/courtyard".into()],
        expires_days: 7,
        rate: RateLimits { calls_per_sec: 5, ..Default::default() },
        max_sessions: 1,
    };
    let reviewer_spec = NewTokenSpec {
        name: "rev_1".into(),
        role: "reviewer".into(),
        expires_days: 7,
        max_sessions: 2,
        ..Default::default()
    };
    let lead_spec = NewTokenSpec {
        name: "lead_1".into(),
        role: "lead".into(),
        expires_days: 7,
        max_sessions: 2,
        ..Default::default()
    };
    let owner_spec = NewTokenSpec {
        name: "owner_1".into(),
        role: "owner".into(),
        expires_days: 7,
        max_sessions: 2,
        ..Default::default()
    };

    // Hard 30-day expiry cap refused.
    for bad_days in [0, MAX_EXPIRES_DAYS + 1, 90] {
        let bad = NewTokenSpec { expires_days: bad_days, ..builder_spec.clone() };
        assert!(cli_token_new(&token_file, &bad).is_err(), "expected refusal for {bad_days} days");
    }

    let b_json = cli_token_new(&token_file, &builder_spec).expect("issue builder");
    let r_json = cli_token_new(&token_file, &reviewer_spec).expect("issue reviewer");
    let l_json = cli_token_new(&token_file, &lead_spec).expect("issue lead");
    let o_json = cli_token_new(&token_file, &owner_spec).expect("issue owner");

    let extract = |j: &Json| -> (String, String) {
        (
            j.get("id").and_then(Json::as_str).expect("id").to_owned(),
            j.get("token").and_then(Json::as_str).expect("raw token").to_owned(),
        )
    };
    let (b_id, b_raw) = extract(&b_json);
    let (r_id, r_raw) = extract(&r_json);
    let (l_id, l_raw) = extract(&l_json);
    let (o_id, o_raw) = extract(&o_json);

    // On-disk tokens.json holds ZERO raw secrets.
    let disk_text = std::fs::read_to_string(&token_file).expect("read tokens.json");
    assert!(disk_text.contains(TOKENS_FORMAT));
    for raw in [&b_raw, &r_raw, &l_raw, &o_raw] {
        assert!(!disk_text.contains(raw), "raw secret written to tokens.json!");
    }

    // cli_token_list exposes ZERO hashes and ZERO raw secrets.
    let listed = cli_token_list(&token_file).expect("list tokens").to_string();
    assert!(!listed.contains("sha256"), "hash leaked in cli_token_list: {listed}");
    for raw in [&b_raw, &r_raw, &l_raw, &o_raw] {
        assert!(!listed.contains(raw), "raw secret leaked in cli_token_list");
    }
    for id in [&b_id, &r_id, &l_id, &o_id] {
        assert!(listed.contains(id), "token id {id} missing from list");
    }

    // 2. Start live Server with TokenStore (remote policy, allow_remote_owner = false) + Door hook.
    let store = TokenStore::open(token_file.clone(), true, false).expect("open token store");
    let server = Server::start(
        ServerConfig {
            bind: "127.0.0.1:0".into(),
            server_name: "specula-secret-engine-name".into(),
            server_version: "9.8.7-internal".into(),
            authenticator: Some(Arc::new(store)),
            require_auth_before_route: true,
            door_hook: Some(Arc::new(|ev| {
                let _ = inputguard::record_door_event(&ev);
            })),
            ..Default::default()
        },
        Arc::new(SwarmTestTools),
    )
    .expect("start server");
    let addr = server.local_addr();
    let baseline_seq = inputguard::wait_events(0, false, 100, Duration::ZERO).next;

    // 3. Unauthenticated request -> bare 401 with WWW-Authenticate: Bearer and ZERO engine leak.
    let unauth = post_plain(addr, "127.0.0.1", &[], INIT_BODY);
    assert_eq!(unauth.status, 401);
    assert_eq!(unauth.header("WWW-Authenticate"), Some("Bearer"));
    assert!(unauth.body.is_empty(), "bare 401 must have empty body: {:?}", unauth.body_str());
    assert!(!unauth.body_str().contains("specula-secret-engine-name"));
    assert!(!unauth.body_str().contains("9.8.7-internal"));

    // 4. Unauthenticated bad Host -> bare 401 (no Host-allowlist enumeration oracle).
    let unauth_bad_host = post_plain(addr, "evil.rebind.invalid:7471", &[], INIT_BODY);
    assert_eq!(unauth_bad_host.status, 401);
    assert!(unauth_bad_host.body.is_empty(), "bare 401 must have empty body: {:?}", unauth_bad_host.body_str());

    // 4b. Authenticated bad Host header -> 403 + Channel::Door event recorded in inputguard.
    let b_auth = format!("Bearer {b_raw}");
    let bad_host = post_plain(addr, "evil.rebind.invalid:7471", &[("Authorization", &b_auth)], INIT_BODY);
    assert_eq!(bad_host.status, 403);

    // 5. Authenticated bad Origin header -> 403 + Channel::Door event recorded in inputguard.
    let bad_origin = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &b_auth), ("Origin", "https://evil.example")],
        INIT_BODY,
    );
    assert_eq!(bad_origin.status, 403);

    let door_page = inputguard::wait_events(baseline_seq, false, 100, Duration::ZERO);
    let has_door = |kind: &str| {
        door_page.events.iter().any(|e| {
            e.get("channel").and_then(Json::as_str) == Some("door")
                && e.get("what").and_then(Json::as_str) == Some(kind)
        })
    };
    assert!(has_door("bad_host"), "missing bad_host door event: {:?}", door_page.events);
    assert!(has_door("bad_origin"), "missing bad_origin door event: {:?}", door_page.events);

    // 6. Remote owner token refused with 403 unless allow_remote_owner is enabled.
    let o_auth = format!("Bearer {o_raw}");
    let owner_refused = post_plain(addr, "127.0.0.1", &[("Authorization", &o_auth)], INIT_BODY);
    assert_eq!(owner_refused.status, 403);
    assert!(!owner_refused.body_str().contains(&o_raw));

    // Confirm allow_remote_owner = true admits the same owner token.
    let owner_store = TokenStore::open(token_file.clone(), true, true).expect("open owner-allowed store");
    let owner_auth = specula_protocol::Authenticator::authenticate(&owner_store, Some(&o_auth))
        .expect("owner allowed when opted in");
    assert_eq!(owner_auth.granted_role.as_deref(), Some("owner"));

    // 7. Valid Bearer tokens authenticate initialize -> tools/list -> tools/call.
    let r_auth = format!("Bearer {r_raw}");
    let l_auth = format!("Bearer {l_raw}");

    let init_b = post_plain(addr, "127.0.0.1", &[("Authorization", &b_auth)], INIT_BODY);
    assert_eq!(init_b.status, 200);
    let b_sid = init_b.header("Mcp-Session-Id").expect("builder sid").to_owned();

    let list_b = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &b_auth), ("Mcp-Session-Id", &b_sid)],
        LIST_BODY,
    );
    assert_eq!(list_b.status, 200);
    assert!(list_b.body_str().contains("world_ping"));

    let call_b = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &b_auth), ("Mcp-Session-Id", &b_sid)],
        CALL_BODY,
    );
    assert_eq!(call_b.status, 200);
    let b_payload = call_b.tool_json();
    assert_eq!(b_payload.get("bound_name").and_then(Json::as_str), Some("builder_1"));
    assert_eq!(b_payload.get("calls_per_sec").and_then(Json::as_u64), Some(5));
    assert_eq!(b_payload.get("max_sessions").and_then(Json::as_u64), Some(1));

    // Per-token max_sessions = 1 rejects a 2nd session for builder with HTTP 429.
    let cap_b = post_plain(addr, "127.0.0.1", &[("Authorization", &b_auth)], INIT_BODY);
    assert_eq!(cap_b.status, 429, "exceeding max_sessions=1 must return 429");

    // Reviewer & remote lead authenticate; remote lead has native/window/source/disk all false.
    let init_r = post_plain(addr, "127.0.0.1", &[("Authorization", &r_auth)], INIT_BODY);
    assert_eq!(init_r.status, 200);
    let r_sid = init_r.header("Mcp-Session-Id").expect("reviewer sid").to_owned();
    let call_r = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &r_auth), ("Mcp-Session-Id", &r_sid)],
        CALL_BODY,
    );
    assert_eq!(call_r.status, 200);
    let r_payload = call_r.tool_json();
    assert_eq!(r_payload.get("granted_role").and_then(Json::as_str), Some("reviewer"));

    let init_l = post_plain(addr, "127.0.0.1", &[("Authorization", &l_auth)], INIT_BODY);
    assert_eq!(init_l.status, 200);
    let l_sid = init_l.header("Mcp-Session-Id").expect("lead sid").to_owned();
    let call_l = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &l_auth), ("Mcp-Session-Id", &l_sid)],
        CALL_BODY,
    );
    assert_eq!(call_l.status, 200);
    let l_payload = call_l.tool_json();
    assert_eq!(l_payload.get("granted_role").and_then(Json::as_str), Some("lead"));
    let caps = l_payload.get("capabilities").expect("capabilities");
    assert_eq!(caps.get("native"), Some(&Json::Bool(false)));
    assert_eq!(caps.get("window"), Some(&Json::Bool(false)));
    assert_eq!(caps.get("source"), Some(&Json::Bool(false)));
    assert_eq!(caps.get("disk"), Some(&Json::Bool(false)));

    // 8. Live mid-run revocation via cli_token_revoke immediately rejects active builder session (401).
    let len_before = std::fs::metadata(&token_file).unwrap().len();
    let rev = cli_token_revoke(&token_file, &b_id).expect("revoke builder");
    assert_eq!(rev.get("revoked"), Some(&Json::Bool(true)));
    let len_after = std::fs::metadata(&token_file).unwrap().len();
    assert_ne!(len_before, len_after, "revoked: false->true updates file stamp without sleeping");

    let after_revoke = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &b_auth), ("Mcp-Session-Id", &b_sid)],
        CALL_BODY,
    );
    assert_eq!(after_revoke.status, 401, "revoked active session must be rejected immediately");

    // 9. Server::kill_remote_sessions evicts remaining remote sessions and returns 503 thereafter.
    let evicted = server.kill_remote_sessions();
    assert_eq!(evicted, 2, "reviewer and lead remote sessions must be evicted");
    assert!(server.all_sessions().is_empty());

    let after_kill = post_plain(
        addr,
        "127.0.0.1",
        &[("Authorization", &l_auth), ("Mcp-Session-Id", &l_sid)],
        CALL_BODY,
    );
    assert_eq!(after_kill.status, 503, "remote traffic must get 503 after kill switch");

    server.shutdown();
}

#[cfg(windows)]
#[test]
fn shape2_windows_schannel_tls_live_mcp_session() {
    use specula_sys::tls::{ServerCertConfig, TlsClientConfig, TlsServerAcceptor, TlsStream};

    let tmp = TempDir::new("shape2_tls");
    let token_file = tmp.0.join("tokens.json");
    let issued = cli_token_new(
        &token_file,
        &NewTokenSpec {
            name: "tls_agent".into(),
            role: "agent".into(),
            expires_days: 7,
            ..Default::default()
        },
    )
    .expect("issue tls token");
    let raw_tok = issued.get("token").and_then(Json::as_str).unwrap().to_owned();
    let auth_hdr = format!("Bearer {raw_tok}");

    let store = TokenStore::open(token_file, true, false).expect("open store");
    let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
        common_name: "localhost".into(),
    })
    .expect("create ephemeral SChannel TLS acceptor");

    let server = Server::start(
        ServerConfig {
            bind: "127.0.0.1:0".into(),
            server_name: "specula-tls-swarm".into(),
            server_version: "1.0.0".into(),
            authenticator: Some(Arc::new(store)),
            tls: Some(acceptor),
            require_auth_before_route: true,
            ..Default::default()
        },
        Arc::new(SwarmTestTools),
    )
    .expect("start TLS MCP server");
    let addr = server.local_addr();

    let post_tls = |headers: &[(&str, &str)], body: &[u8]| -> HttpResp {
        let tcp = TcpStream::connect(addr).expect("tcp connect");
        tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut tls = TlsStream::connect_client(
            tcp,
            &TlsClientConfig {
                server_name: Some("localhost".into()),
                accept_invalid_certs_for_test: true,
            },
        )
        .expect("SChannel TLS client handshake");
        let resp = send_http(&mut tls, "localhost", headers, body);
        let _ = tls.shutdown();
        resp
    };

    // Unauthenticated over TLS -> bare 401 with WWW-Authenticate: Bearer.
    let unauth = post_tls(&[], INIT_BODY);
    assert_eq!(unauth.status, 401);
    assert_eq!(unauth.header("WWW-Authenticate"), Some("Bearer"));
    assert!(unauth.body.is_empty());

    // Authenticated over TLS -> initialize, tools/list, tools/call succeed.
    let init = post_tls(&[("Authorization", &auth_hdr)], INIT_BODY);
    assert_eq!(init.status, 200);
    let sid = init.header("Mcp-Session-Id").expect("tls session id").to_owned();

    let list = post_tls(
        &[("Authorization", &auth_hdr), ("Mcp-Session-Id", &sid)],
        LIST_BODY,
    );
    assert_eq!(list.status, 200);
    assert!(list.body_str().contains("world_ping"));

    let call = post_tls(
        &[("Authorization", &auth_hdr), ("Mcp-Session-Id", &sid)],
        CALL_BODY,
    );
    assert_eq!(call.status, 200);
    let payload = call.tool_json();
    assert_eq!(payload.get("bound_name").and_then(Json::as_str), Some("tls_agent"));
    assert_eq!(payload.get("echo").and_then(Json::as_str), Some("hello"));

    server.shutdown();
}

#[test]
fn non_loopback_bind_refused_unless_both_tls_and_authenticator_are_configured() {
    // Missing both TLS and authenticator.
    let err_both = Server::start(
        ServerConfig { bind: "0.0.0.0:0".into(), ..Default::default() },
        Arc::new(SwarmTestTools),
    )
    .err()
    .expect("0.0.0.0 without TLS/auth must fail");
    for tunnel in ["Tailscale", "SSH", "WireGuard"] {
        assert!(
            err_both.message.contains(tunnel),
            "refusal should recommend {tunnel}: {}",
            err_both.message
        );
    }

    // Authenticator present, TLS missing -> still refused.
    let store = TokenStore::from_records(Vec::new(), true, false);
    let err_no_tls = Server::start(
        ServerConfig {
            bind: "0.0.0.0:0".into(),
            authenticator: Some(Arc::new(store)),
            tls: None,
            ..Default::default()
        },
        Arc::new(SwarmTestTools),
    )
    .err()
    .expect("0.0.0.0 without TLS must fail");
    assert!(err_no_tls.message.contains("OS TLS"), "{}", err_no_tls.message);

    // TLS present, authenticator missing -> still refused (Windows SChannel).
    #[cfg(windows)]
    {
        use specula_sys::tls::{ServerCertConfig, TlsServerAcceptor};
        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral acceptor");
        let err_no_auth = Server::start(
            ServerConfig {
                bind: "0.0.0.0:0".into(),
                authenticator: None,
                tls: Some(acceptor),
                ..Default::default()
            },
            Arc::new(SwarmTestTools),
        )
        .err()
        .expect("0.0.0.0 without authenticator must fail");
        assert!(err_no_auth.message.contains("token authentication"), "{}", err_no_auth.message);
    }
}

#[test]
fn hostile_64_agent_saturation_fair_queue_prevents_starvation() {
    let mut queue: FairQueue<(String, usize)> = FairQueue::new();

    // 1 flooding token enqueues 256 calls FIRST.
    for seq in 0..256 {
        queue.push("token:flood", ("token:flood".to_owned(), seq));
    }
    // 63 honest agents each enqueue 2 calls after the flood.
    for idx in 1..64 {
        let id = format!("token:honest_{idx:02}");
        queue.push(id.clone(), (id.clone(), 0));
        queue.push(id.clone(), (id, 1));
    }
    assert_eq!(queue.len(), 256 + 63 * 2);

    let mut dequeued = Vec::with_capacity(queue.len());
    while let Some(item) = queue.pop() {
        dequeued.push(item);
    }
    assert!(queue.is_empty());
    assert_eq!(dequeued.len(), 256 + 63 * 2);

    // Every single one of the 63 honest agents completes its first call within the first 64 dequeues!
    let round1 = &dequeued[..64];
    assert_eq!(
        round1.iter().filter(|(id, _)| id == "token:flood").count(),
        1,
        "flooder must get at most 1 slot in the first round of 64"
    );
    for idx in 1..64 {
        let id = format!("token:honest_{idx:02}");
        assert!(
            round1.iter().any(|(a, seq)| a == &id && *seq == 0),
            "{id} was starved out of the first 64 dequeues"
        );
    }

    // Every honest agent finishes its second call within the first 128 dequeues.
    let round2 = &dequeued[..128];
    for idx in 1..64 {
        let id = format!("token:honest_{idx:02}");
        assert!(
            round2.iter().any(|(a, seq)| a == &id && *seq == 1),
            "{id} did not finish its second call within 128 dequeues"
        );
    }

    // Strict per-identity FIFO ordering holds across all 64 identities.
    let mut last_seq: BTreeMap<&str, usize> = BTreeMap::new();
    for (id, seq) in &dequeued {
        if let Some(&prev) = last_seq.get(id.as_str()) {
            assert_eq!(*seq, prev + 1, "FIFO order violated for {id}");
        } else {
            assert_eq!(*seq, 0, "first call for {id} must be seq 0");
        }
        last_seq.insert(id.as_str(), *seq);
    }
}

/// Adversarial Review Round #1 Track A regressions:
/// - C2: `window:owner` and reserved writer names rejected in `tokens.json` & never `Actor::Human`
/// - C3: `world_scopes` path boundary checks (`require_world_scope`)
/// - C8: `bytes_per_min` rejects single payload > capacity and tracks negative response debt
/// - C10: live role downgrade in `tokens.json` hot-reloads immediately on live MCP sessions
/// - H8: cross-tenant `ArtifactRegistry::get_for` isolation & per-owner caps
/// - M3: `2^32` rate limits rejected on load instead of truncating to 0 (unlimited)
#[test]
fn adversarial_round1_regressions_c2_c3_c8_c10_h8_m3() {
    use specula::authority::{require_world_scope, Authority, ROLE_LEAD, WINDOW_OWNER};
    use specula::ratelimit::{CallCost, RateLimiter};
    use specula::remote_hygiene::ArtifactRegistry;
    use specula::tokens::{format_tokens_doc, issue_token, parse_tokens_doc};
    use specula_protocol::Authenticator;

    // C2: `window:owner` & reserved writer names rejected in issue_token and tokens.json;
    // spoofed `name == window:owner` with a token key or non-owner authority never becomes `Actor::Human`.
    let now = 1_700_000_000u64;
    for bad in ["", WINDOW_OWNER, "operator", "physics", "engine:stray", "system"] {
        assert!(
            issue_token(&NewTokenSpec { name: bad.into(), expires_days: 7, ..Default::default() }, now).is_err(),
            "issue_token must reject {bad:?}"
        );
    }
    let valid = issue_token(&NewTokenSpec { name: "scout".into(), expires_days: 7, ..Default::default() }, now).unwrap();
    let valid_doc = format_tokens_doc(std::slice::from_ref(&valid.record));
    let forged_doc = valid_doc.replacen("\"name\": \"scout\"", &format!("\"name\": \"{WINDOW_OWNER}\""), 1);
    assert!(parse_tokens_doc(&forged_doc).is_err(), "forged window:owner in tokens.json must fail validation");
    assert!(matches!(
        inputguard::Actor::keyed("sess-evil", "token:deadbeef0001", WINDOW_OWNER, Authority::Owner),
        inputguard::Actor::Agent { .. }
    ));
    assert!(matches!(
        inputguard::Actor::keyed("sess-evil", "sess-evil", WINDOW_OWNER, Authority::Agent),
        inputguard::Actor::Agent { .. }
    ));

    // C3: `world_scopes` denies sibling prefixes and root paths while allowing subtree paths.
    let scopes = vec!["/courtyard".to_owned()];
    assert!(require_world_scope(&scopes, "/courtyard", "world_set").is_ok());
    assert!(require_world_scope(&scopes, "/courtyard/pillar", "world_set").is_ok());
    assert_eq!(require_world_scope(&scopes, "/courtyard_evil/x", "world_set").unwrap_err().code, "world_scope_denied");
    assert_eq!(require_world_scope(&scopes, "/", "world_env").unwrap_err().code, "world_scope_denied");

    // M3: `2^32` rate limits rejected in tokens.json instead of truncating to 0 (unlimited).
    let overflow_doc = valid_doc.replacen(
        "\"calls_per_sec\": 0",
        &format!("\"calls_per_sec\": {}", 1u64 << 32),
        1,
    );
    assert_ne!(overflow_doc, valid_doc);
    assert!(parse_tokens_doc(&overflow_doc).is_err(), "2^32 rate limit must be rejected");

    // C8: `bytes_per_min` rejects single request > capacity and enforces response debt.
    let rl = RateLimiter::new();
    let lim = RateLimits { bytes_per_min: 500, ..Default::default() };
    let big_err = rl
        .acquire_at("tok-c8", &lim, CallCost { request_bytes: 501, is_capture: false, is_write: false }, 0.0)
        .err()
        .expect("single request exceeding bytes_per_min capacity must be refused");
    assert_eq!(big_err.limit, "bytes_per_min");
    let g = rl
        .acquire_at("tok-c8", &lim, CallCost { request_bytes: 100, is_capture: false, is_write: false }, 0.0)
        .expect("small request fits");
    drop(g);
    rl.record_response_bytes_at("tok-c8", &lim, 900, 0.0);
    // 30s later only 250 bytes refilled from -500 debt -> still in debt (-250), refused!
    assert_eq!(
        rl.acquire_at("tok-c8", &lim, CallCost { request_bytes: 10, is_capture: false, is_write: false }, 30.0)
            .err()
            .unwrap()
            .limit,
        "bytes_per_min"
    );

    // C10: Hot-reload downgrade in tokens.json immediately drops `lead` authority on `TokenStore::authenticate`
    // AND over a live MCP session on `Server`.
    let tmp = TempDir::new("r1-c10");
    let tok_file = tmp.0.join("tokens.json");
    let created = cli_token_new(
        &tok_file,
        &NewTokenSpec { name: "lee".into(), role: ROLE_LEAD.into(), expires_days: 7, ..Default::default() },
    )
    .unwrap();
    let raw = created.get("token").and_then(Json::as_str).unwrap().to_owned();
    let auth_hdr = format!("Bearer {raw}");
    let store = TokenStore::open(tok_file.clone(), true, false).unwrap();
    let before = store.authenticate(Some(&auth_hdr)).unwrap();
    assert_eq!(before.granted_role.as_deref(), Some(ROLE_LEAD));
    let server = Server::start(
        ServerConfig {
            bind: "127.0.0.1:0".into(),
            authenticator: Some(Arc::new(store)),
            require_auth_before_route: true,
            ..Default::default()
        },
        Arc::new(SwarmTestTools),
    )
    .expect("start downgrade test server");
    let addr = server.local_addr();
    let init = post_plain(addr, "127.0.0.1", &[("Authorization", &auth_hdr)], INIT_BODY);
    assert_eq!(init.status, 200);
    let sid = init.header("Mcp-Session-Id").expect("sid").to_owned();
    let call_before = post_plain(addr, "127.0.0.1", &[("Authorization", &auth_hdr), ("Mcp-Session-Id", &sid)], CALL_BODY);
    assert_eq!(call_before.tool_json().get("granted_role").and_then(Json::as_str), Some(ROLE_LEAD));

    // Downgrade role in tokens.json on disk while session `sid` stays open!
    let txt = std::fs::read_to_string(&tok_file).unwrap();
    let downgraded = txt.replacen(&format!("\"role\": \"{ROLE_LEAD}\""), "\"role\": \"agent\"", 1);
    std::fs::write(&tok_file, downgraded).unwrap();
    // Protocol layer immediately refreshes the live session's dynamic policy (granted_role = null)
    // on the very next call without requiring a reconnect.
    let call_old = post_plain(addr, "127.0.0.1", &[("Authorization", &auth_hdr), ("Mcp-Session-Id", &sid)], CALL_BODY);
    assert_eq!(call_old.status, 200);
    assert_eq!(
        call_old.tool_json().get("granted_role"),
        Some(&Json::Null),
        "live session must immediately see downgraded granted_role=null after hot-reload"
    );
    // Re-initializing with the same token also gets the downgraded role (granted_role = null).
    let init2 = post_plain(addr, "127.0.0.1", &[("Authorization", &auth_hdr)], INIT_BODY);
    assert_eq!(init2.status, 200);
    let sid2 = init2.header("Mcp-Session-Id").expect("sid2").to_owned();
    let call_after = post_plain(addr, "127.0.0.1", &[("Authorization", &auth_hdr), ("Mcp-Session-Id", &sid2)], CALL_BODY);
    assert_eq!(call_after.status, 200);
    assert_eq!(
        call_after.tool_json().get("granted_role"),
        Some(&Json::Null),
        "re-authenticated session must see downgraded granted_role=null immediately after hot-reload"
    );
    server.shutdown();

    // H8: Cross-tenant ArtifactRegistry isolation.
    let reg = ArtifactRegistry::new();
    let h_a = reg.put_for("token:c1c1c1c1c1c1", "application/json", "pkt", b"{\"ok\":true}".to_vec()).unwrap();
    assert!(reg.get_for("token:c1c1c1c1c1c1", &h_a).is_some());
    assert!(reg.get_for("token:d2d2d2d2d2d2", &h_a).is_none());
}

/// Adversarial Review Round #2 Track A regressions:
/// - R2-C1: `playtest_run` blocked from invoking `window_view`/`logic_unload` without caps,
///   gated on `caps.disk` + `is_disk_write_call` when carrying `record`/`path`/`replay`
/// - R2-C2: `world_batch` Delete-to-Disambiguate and Spawn-then-Rename rolled back atomically
///   by structural `write_policy` `world_scopes`, and `save_read` blocked without `caps.disk`/scope
/// - R2-H4: `world_spawn {path: "/courtyard/pillar"}` and numeric `parent` succeed in scope
/// - R2-M3: `timeline_pause`/`timeline_scrub`/`timeline_stop`/`game_act` require `caps.window`
#[test]
fn adversarial_round2_regressions_c1_c2_h4_m3() {
    use specula::journal::{Kind, Writer};
    use specula::playtest::Spec;
    use specula::ratelimit::is_disk_write_call;
    use specula::swarm::Swarm;
    use specula::world::{EntityKey, Shape, SpawnSpec, UpdateSpec, World};
    use specula::write_policy::{self, Rule};

    let mut scoped_session = SessionInfo { id: "r2-sess".into(), ..Default::default() };
    scoped_session.auth.remote = true;
    scoped_session.auth.token_id = Some("tok-r2".into());
    scoped_session.auth.bound_name = Some("scout".into());
    scoped_session.auth.capabilities = Capabilities::none();
    scoped_session.auth.world_scopes = vec!["/courtyard".into()];

    // R2-C1: playtest_run specs calling window_view / logic_unload without capabilities are refused.
    let wv_spec = Spec::parse(&Json::parse(r#"{"name":"wv","steps":[{"at":0,"call":"window_view"}]}"#).unwrap()).unwrap();
    assert_eq!(
        specula::validate_playtest_spec_auth(&scoped_session, &wv_spec).unwrap_err().code,
        "capability_denied"
    );
    let lu_spec = Spec::parse(&Json::parse(r#"{"name":"lu","steps":[{"at":0,"call":"logic_unload"}]}"#).unwrap()).unwrap();
    assert_eq!(
        specula::validate_playtest_spec_auth(&scoped_session, &lu_spec).unwrap_err().code,
        "capability_denied"
    );
    // playtest_run carrying record / path / replay requires caps.disk and counts as disk write.
    for key in ["record", "path", "replay"] {
        let a = Json::obj([(key, Json::from("run.json"))]);
        assert_eq!(
            specula::check_token_capability(&scoped_session, "playtest_run", &a).unwrap_err().code,
            "capability_denied"
        );
        assert!(is_disk_write_call("playtest_run", &a));
    }
    assert!(specula::check_token_capability(&scoped_session, "playtest_run", &Json::obj([("spec", Json::obj::<&str>([]))])).is_ok());
    assert!(!is_disk_write_call("playtest_run", &Json::obj([("spec", Json::obj::<&str>([]))])));

    // R2-M3: timeline_pause/scrub/stop and game_act require caps.window.
    for tool in ["timeline_pause", "timeline_scrub", "timeline_stop", "game_act"] {
        assert_eq!(
            specula::check_token_capability(&scoped_session, tool, &Json::obj::<&str>([])).unwrap_err().code,
            "capability_denied",
            "{tool} must require caps.window"
        );
    }

    // R2-C2: save_read blocked without caps.disk AND blocked without root world_scope.
    assert_eq!(
        specula::check_token_capability(&scoped_session, "save_read", &Json::obj::<&str>([])).unwrap_err().code,
        "capability_denied"
    );
    assert_eq!(
        specula::check_world_scope_args(&scoped_session, "save_read", &Json::obj::<&str>([])).unwrap_err().code,
        "world_scope_denied"
    );

    // R2-C2: structural write_policy rollback on world_batch Delete-to-Disambiguate & Spawn-then-Rename.
    let mut world = World::default();
    world.set_recording(specula::world::Recording::Full);
    let mut swarm = Swarm::default();
    let setup = Writer::new("setup", Some("setup-sess"));
    let (cy_id, _) = write_policy::commit(&mut world, &mut swarm, 0, setup, Kind::Spawn, Rule::World, |wd| {
        let mut s = SpawnSpec::new(Shape::Group);
        s.name = Some("courtyard".into());
        wd.spawn(s, "setup").map(|e| e.id)
    })
    .unwrap();
    let (sec_id, _) = write_policy::commit(&mut world, &mut swarm, 0, setup, Kind::Spawn, Rule::World, |wd| {
        let mut s = SpawnSpec::new(Shape::Group);
        s.name = Some("secret".into());
        wd.spawn(s, "setup").map(|e| e.id)
    })
    .unwrap();
    let (_cy_foo, _) = write_policy::commit(&mut world, &mut swarm, 0, setup, Kind::Spawn, Rule::World, |wd| {
        let mut s = SpawnSpec::new(Shape::Cube);
        s.name = Some("foo".into());
        s.parent = Some(EntityKey::Id(cy_id));
        wd.spawn(s, "setup").map(|e| e.id)
    })
    .unwrap();
    let (sec_foo, _) = write_policy::commit(&mut world, &mut swarm, 0, setup, Kind::Spawn, Rule::World, |wd| {
        let mut s = SpawnSpec::new(Shape::Cube);
        s.name = Some("foo".into());
        s.parent = Some(EntityKey::Id(sec_id));
        s.color = [0.2, 0.3, 0.4];
        wd.spawn(s, "setup").map(|e| e.id)
    })
    .unwrap();

    // Sync scoped session into Swarm so write_policy enforces ["/courtyard"] structurally.
    swarm.sync_session_auth(&scoped_session);
    let key = swarm.key(&scoped_session);
    let w = Writer::new("scout", Some(&key));

    // Bypass 1: Delete-to-Disambiguate (delete /courtyard/foo so bare name "foo" resolves to /secret/foo).
    let dtd_err = write_policy::commit(&mut world, &mut swarm, 1, w, Kind::Batch, Rule::World, |wd| {
        wd.delete(&EntityKey::Path("/courtyard/foo".into()), None)?;
        wd.update(
            &EntityKey::Name("foo".into()),
            UpdateSpec { color: Some([1.0, 0.0, 0.0]), ..Default::default() },
            "scout",
        )?;
        Ok(())
    })
    .unwrap_err();
    assert_eq!(dtd_err.code, "world_scope_denied");
    // Atomic rollback: /courtyard/foo is still alive and /secret/foo is untouched.
    assert!(world.find_path("/courtyard/foo").is_ok(), "Delete-to-Disambiguate must roll back delete");
    assert_eq!(world.get(sec_foo).unwrap().color, [0.2, 0.3, 0.4]);

    // Bypass 2: Spawn-then-Rename (spawn /courtyard/tmp then move/rename to root /escaped).
    let str_err = write_policy::commit(&mut world, &mut swarm, 2, w, Kind::Batch, Rule::World, |wd| {
        let mut s = SpawnSpec::new(Shape::Cube);
        s.name = Some("tmp".into());
        s.parent = Some(EntityKey::Id(cy_id));
        let spawned = wd.spawn(s, "scout")?.id;
        wd.update(
            &EntityKey::Id(spawned),
            UpdateSpec { parent: Some(None), name: Some("escaped".into()), ..Default::default() },
            "scout",
        )?;
        Ok(())
    })
    .unwrap_err();
    assert_eq!(str_err.code, "world_scope_denied");
    assert!(world.find_path("/courtyard/tmp").is_err(), "Spawn-then-Rename must roll back spawn");
    assert!(world.find_path("/escaped").is_err(), "Spawn-then-Rename must not escape scope");

    // R2-H4: world_spawn with `path: "/courtyard/pillar"` and numeric `parent` succeed in scope,
    // while out-of-scope paths and root spawns are still refused.
    assert!(specula::check_world_scope_args(
        &scoped_session,
        "world_spawn",
        &Json::parse(r#"{"path":"/courtyard/pillar","shape":"cube"}"#).unwrap(),
    )
    .is_ok());
    assert!(specula::check_world_scope_args(
        &scoped_session,
        "world_spawn",
        &Json::parse(r#"{"parent":42,"name":"pillar","shape":"cube"}"#).unwrap(),
    )
    .is_ok());
    assert!(specula::check_world_scope_args(
        &scoped_session,
        "world_batch",
        &Json::parse(r#"{"ops":[{"op":"spawn","parent":42,"name":"pillar","shape":"cube"}]}"#).unwrap(),
    )
    .is_ok());
    assert_eq!(
        specula::check_world_scope_args(
            &scoped_session,
            "world_spawn",
            &Json::parse(r#"{"path":"/secret/pillar","shape":"cube"}"#).unwrap(),
        )
        .unwrap_err()
        .code,
        "world_scope_denied"
    );
    assert_eq!(
        specula::check_world_scope_args(
            &scoped_session,
            "world_spawn",
            &Json::parse(r#"{"name":"root_escape","shape":"cube"}"#).unwrap(),
        )
        .unwrap_err()
        .code,
        "world_scope_denied"
    );
}
