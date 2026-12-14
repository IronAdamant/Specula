//! End-to-end tests over real sockets, with a minimal std-only HTTP/1.1 client.

use specula_core::Json;
use specula_protocol::{
    AuthError, Authenticator, Content, Server, ServerConfig, SessionAuth, SessionInfo, ToolDef, ToolHandler, ToolOutput,
    LATEST_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

// ── test handler ─────────────────────────────────────────────────────────────

struct TestTools;

impl ToolHandler for TestTools {
    fn tools(&self) -> Vec<ToolDef> {
        let schema = |props: Json| Json::obj([("type", Json::from("object")), ("properties", props)]);
        vec![
            ToolDef {
                name: "echo".into(),
                description: "Returns its text".into(),
                input_schema: schema(Json::obj([("text", Json::obj([("type", Json::from("string"))]))])),
            },
            ToolDef {
                name: "picture".into(),
                description: "Returns an image".into(),
                input_schema: schema(Json::obj::<&str>([])),
            },
            ToolDef { name: "boom".into(), description: "Panics".into(), input_schema: schema(Json::obj::<&str>([])) },
            ToolDef { name: "whoami".into(), description: "Session".into(), input_schema: schema(Json::obj::<&str>([])) },
            ToolDef {
                name: "bad.name".into(),
                description: "Invalid name; must be omitted".into(),
                input_schema: schema(Json::obj::<&str>([])),
            },
        ]
    }

    fn call(&self, session: &SessionInfo, name: &str, arguments: &Json) -> ToolOutput {
        match name {
            "echo" => ToolOutput::text(arguments.get("text").and_then(Json::as_str).unwrap_or("")),
            "picture" => ToolOutput {
                content: vec![
                    Content::Text("a picture".into()),
                    Content::Image { mime_type: "image/png".into(), data_base64: "iVBORw0KGgo=".into() },
                ],
                is_error: false,
            },
            "boom" => panic!("kaboom {}", 42),
            "whoami" => ToolOutput::text(format!("{} {}", session.client_name, session.protocol_version)),
            other => ToolOutput::error(format!("unexpected {other}")),
        }
    }
}

fn start() -> Server {
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "specula-test".into(),
        server_version: "9.9.9".into(),
        instructions: Some("Be nice.".into()),
        authenticator: None,
        ..Default::default()
    };
    Server::start(config, Arc::new(TestTools)).expect("server starts")
}

// ── minimal HTTP client ──────────────────────────────────────────────────────

#[derive(Debug)]
struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Json {
        Json::parse(std::str::from_utf8(&self.body).expect("utf-8 body")).expect("JSON body")
    }

    fn error_code(&self) -> Option<i64> {
        self.json().get("error")?.get("code")?.as_i64()
    }
}

struct Client {
    reader: BufReader<TcpStream>,
}

impl Client {
    fn connect(addr: SocketAddr) -> Client {
        let stream = TcpStream::connect(addr).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        Client { reader: BufReader::new(stream) }
    }

    fn write(&mut self, bytes: &[u8]) {
        self.reader.get_mut().write_all(bytes).expect("write");
    }

    fn request(&mut self, method: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
        self.request_at("/mcp", method, headers, body)
    }

    fn request_at(&mut self, target: &str, method: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
        let mut head = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty() || method == "POST" {
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        head.push_str("\r\n");
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(body);
        self.write(&bytes);
        self.read_response()
    }

    fn read_response(&mut self) -> Resp {
        let mut line = String::new();
        self.reader.read_line(&mut line).expect("status line");
        let status: u16 = line.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("bad status {line:?}"));
        let mut headers = Vec::new();
        loop {
            let mut h = String::new();
            self.reader.read_line(&mut h).expect("header");
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            let (k, v) = h.split_once(':').expect("header colon");
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
        let len: usize = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .map(|(_, v)| v.parse().expect("content-length"))
            .expect("every response carries Content-Length");
        let mut body = vec![0; len];
        self.reader.read_exact(&mut body).expect("body");
        Resp { status, headers, body }
    }

    /// True if the server closed the connection.
    fn is_closed(&mut self) -> bool {
        let mut buf = [0u8; 1];
        matches!(self.reader.read(&mut buf), Ok(0) | Err(_))
    }
}

/// POSTs one JSON-RPC message with the usual MCP headers.
fn post(c: &mut Client, session: Option<&str>, body: &str) -> Resp {
    let mut headers = vec![("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream")];
    if let Some(s) = session {
        headers.push(("Mcp-Session-Id", s));
    }
    c.request("POST", &headers, body.as_bytes())
}

fn initialize(c: &mut Client, version: &str, client_name: &str) -> (String, Resp) {
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"{version}","capabilities":{{}},"clientInfo":{{"name":"{client_name}","version":"1.0"}}}}}}"#
    );
    let resp = post(c, None, &body);
    assert_eq!(resp.status, 200, "{:?}", String::from_utf8_lossy(&resp.body));
    let id = resp.header("Mcp-Session-Id").expect("session header").to_owned();
    (id, resp)
}

/// A ready session: initialize + notifications/initialized.
fn session(c: &mut Client) -> String {
    let (id, _) = initialize(c, "2025-06-18", "tester");
    let resp = post(c, Some(&id), r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(resp.status, 202);
    id
}

fn call(c: &mut Client, session: &str, id: u32, tool: &str, args: &str) -> Resp {
    let body = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{args}}}}}"#);
    post(c, Some(session), &body)
}

// ── tests ────────────────────────────────────────────────────────────────────

#[test]
fn full_flow_on_one_keep_alive_connection() {
    let server = start();
    let mut c = Client::connect(server.local_addr());

    let (sid, init) = initialize(&mut c, "2025-06-18", "tester");
    assert_eq!(sid.len(), 32);
    assert!(sid.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(init.header("Content-Type"), Some("application/json"));
    let v = init.json();
    assert_eq!(v.get("id").and_then(Json::as_u64), Some(1));
    let result = v.get("result").unwrap();
    assert_eq!(result.get("protocolVersion").and_then(Json::as_str), Some("2025-06-18"));
    assert_eq!(result.get("capabilities").unwrap().to_string(), r#"{"tools":{"listChanged":true}}"#);
    assert_eq!(result.get("serverInfo").unwrap().to_string(), r#"{"name":"specula-test","version":"9.9.9"}"#);
    assert_eq!(result.get("instructions").and_then(Json::as_str), Some("Be nice."));

    let resp = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!((resp.status, resp.body.len()), (202, 0));

    let list = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":"list","method":"tools/list","params":{}}"#);
    assert_eq!(list.status, 200);
    let v = list.json();
    assert_eq!(v.get("id").and_then(Json::as_str), Some("list"));
    let tools = v.get("result").unwrap().get("tools").unwrap().as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.get("name").unwrap().as_str().unwrap()).collect();
    assert_eq!(names, ["echo", "picture", "boom", "whoami"], "invalid names omitted");
    assert_eq!(tools[0].get("description").and_then(Json::as_str), Some("Returns its text"));
    assert_eq!(tools[0].get("inputSchema").unwrap().get("type").and_then(Json::as_str), Some("object"));

    let echo = call(&mut c, &sid, 3, "echo", r#"{"text":"héllo \"world\""}"#);
    assert_eq!(
        echo.json().get("result").unwrap().to_string(),
        r#"{"content":[{"type":"text","text":"héllo \"world\""}],"isError":false}"#
    );

    let pic = call(&mut c, &sid, 4, "picture", "{}");
    assert_eq!(
        pic.json().get("result").unwrap().to_string(),
        r#"{"content":[{"type":"text","text":"a picture"},{"type":"image","data":"iVBORw0KGgo=","mimeType":"image/png"}],"isError":false}"#
    );

    let who = call(&mut c, &sid, 5, "whoami", "{}");
    let text = who.json().get("result").unwrap().get("content").unwrap().as_array().unwrap()[0].get("text").cloned();
    assert_eq!(text, Some(Json::from("tester 2025-06-18")));

    let ping = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#);
    assert_eq!(ping.json().to_string(), r#"{"jsonrpc":"2.0","id":6,"result":{}}"#);

    let sessions = server.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, sid);
    assert_eq!(sessions[0].client_name, "tester");
    assert_eq!(sessions[0].client_version, "1.0");
    server.shutdown();
}

#[test]
fn version_negotiation() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    for (asked, answered) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", LATEST_PROTOCOL_VERSION),
        ("1999-01-01", LATEST_PROTOCOL_VERSION),
        // The session-less revision isn't served: a client asking for it is offered ours.
        ("2026-07-28", "2025-11-25"),
    ] {
        let (_, resp) = initialize(&mut c, asked, "v");
        let got = resp.json().get("result").unwrap().get("protocolVersion").and_then(Json::as_str).map(str::to_owned);
        assert_eq!(got.as_deref(), Some(answered), "asked {asked}");
    }
    let resp = post(&mut c, None, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
    assert_eq!(resp.error_code(), Some(-32602));
    assert_eq!(server.sessions().len(), 5);
}

/// The MCP revisions are pinned: moving to another (2026-07-28 drops `initialize` and sessions) is
/// the owner's decision, so it must be a deliberate change to this test too.
#[test]
fn supported_revisions_are_pinned() {
    assert_eq!(SUPPORTED_PROTOCOL_VERSIONS, ["2025-11-25", "2025-06-18", "2025-03-26"]);
    assert_eq!(LATEST_PROTOCOL_VERSION, "2025-11-25");
    assert_eq!(SUPPORTED_PROTOCOL_VERSIONS[0], LATEST_PROTOCOL_VERSION);
}

#[test]
fn session_header_rules() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    let missing = post(&mut c, None, ping);
    assert_eq!(missing.status, 400);
    assert!(missing.json().get("error").is_some());

    let unknown = post(&mut c, Some("0123456789abcdef0123456789abcdef"), ping);
    assert_eq!(unknown.status, 404);

    let note = post(&mut c, None, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(note.status, 400, "notifications need a session too");

    let sid = session(&mut c);
    let ok = c.request("POST", &[("Mcp-Session-Id", sid.as_str()), ("MCP-Protocol-Version", "2025-06-18")], ping.as_bytes());
    assert_eq!(ok.status, 200);
    let bad = c.request("POST", &[("Mcp-Session-Id", sid.as_str()), ("mcp-protocol-version", "2099-01-01")], ping.as_bytes());
    assert_eq!(bad.status, 400);
    assert!(String::from_utf8_lossy(&bad.body).contains("2099-01-01"));
}

#[test]
fn origin_checks() {
    let server = start();
    let addr = server.local_addr();
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
    let mut c1 = Client::connect(addr);
    let evil = c1.request("POST", &[("Origin", "http://evil.example")], init.as_bytes());
    assert_eq!(evil.status, 403);
    assert!(evil.body.is_empty(), "bad Origin must be bare 403 without echoing Origin: {:?}", String::from_utf8_lossy(&evil.body));
    assert!(evil.header("Mcp-Session-Id").is_none());
    assert!(c1.is_closed(), "pre-body 403 closes connection");

    let mut c2 = Client::connect(addr);
    let rebinding = c2.request("POST", &[("Origin", "http://localhost.evil.example:7471")], init.as_bytes());
    assert_eq!(rebinding.status, 403);
    assert!(rebinding.body.is_empty());
    assert!(c2.is_closed());
    assert!(server.sessions().is_empty());

    let mut c = Client::connect(addr);
    for origin in ["http://localhost:5173", "http://127.0.0.1", "https://[::1]:7471"] {
        let ok = c.request("POST", &[("Origin", origin)], init.as_bytes());
        assert_eq!(ok.status, 200, "{origin}");
    }
}

#[test]
fn notifications_and_responses_are_accepted() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);
    for msg in [
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}"#,
        r#"{"jsonrpc":"2.0","method":"anything/at/all"}"#,
        r#"{"jsonrpc":"2.0","id":9,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":9,"error":{"code":-1,"message":"no"}}"#,
    ] {
        let resp = post(&mut c, Some(&sid), msg);
        assert_eq!((resp.status, resp.body.len()), (202, 0), "{msg}");
        assert_eq!(resp.header("Content-Length"), Some("0"));
    }
}

#[test]
fn json_rpc_errors() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);

    let unknown_method = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#);
    assert_eq!(unknown_method.status, 200);
    assert_eq!(unknown_method.error_code(), Some(-32601));
    assert_eq!(unknown_method.json().get("id").and_then(Json::as_u64), Some(2));

    let unknown_tool = call(&mut c, &sid, 3, "nope", "{}");
    assert_eq!(unknown_tool.error_code(), Some(-32602));
    let invalid_name_tool = call(&mut c, &sid, 3, "bad.name", "{}");
    assert_eq!(invalid_name_tool.error_code(), Some(-32602), "omitted tools are not callable");

    let bad_args = call(&mut c, &sid, 4, "echo", "[1]");
    assert_eq!(bad_args.error_code(), Some(-32602));
    let no_name = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{}}"#);
    assert_eq!(no_name.error_code(), Some(-32602));
    let no_args = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"echo"}}"#);
    assert_eq!(no_args.json().get("result").unwrap().get("isError"), Some(&Json::Bool(false)));

    let malformed = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":7,"method":"#);
    assert_eq!(malformed.status, 400);
    assert_eq!(malformed.error_code(), Some(-32700));
    assert!(malformed.json().get("id").unwrap().is_null());

    let not_utf8 = c.request("POST", &[("Mcp-Session-Id", sid.as_str())], b"\xff\xfe{}");
    assert_eq!(not_utf8.error_code(), Some(-32700));

    let batch = post(&mut c, Some(&sid), r#"[{"jsonrpc":"2.0","id":8,"method":"ping"}]"#);
    assert_eq!((batch.status, batch.error_code()), (400, Some(-32600)));

    let invalid = post(&mut c, Some(&sid), r#"{"jsonrpc":"1.0","id":9,"method":"ping"}"#);
    assert_eq!((invalid.status, invalid.error_code()), (400, Some(-32600)));
    assert_eq!(invalid.json().get("id").and_then(Json::as_u64), Some(9));

    // The connection survives all of the above.
    let ping = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":10,"method":"ping"}"#);
    assert_eq!(ping.status, 200);
}

#[test]
fn panicking_tool_reports_is_error_and_server_survives() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);
    let resp = call(&mut c, &sid, 2, "boom", "{}");
    assert_eq!(resp.status, 200);
    let result = resp.json().get("result").cloned().unwrap();
    assert_eq!(result.get("isError"), Some(&Json::Bool(true)));
    let text = result.get("content").unwrap().as_array().unwrap()[0].get("text").unwrap().as_str().unwrap().to_owned();
    assert!(text.contains("kaboom 42"), "{text}");

    let after = call(&mut c, &sid, 3, "echo", r#"{"text":"still here"}"#);
    assert!(String::from_utf8_lossy(&after.body).contains("still here"));
    let mut fresh = Client::connect(server.local_addr());
    session(&mut fresh);
}

#[test]
fn http_level_routing() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    assert_eq!(c.request("GET", &[], b"").status, 405);
    let options = c.request("OPTIONS", &[], b"");
    assert_eq!(options.status, 405);
    assert_eq!(options.header("Allow"), Some("POST, DELETE"));

    c.write(b"POST /other HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}");
    assert_eq!(c.read_response().status, 404);

    let wrong_type = c.request("POST", &[("Content-Type", "text/plain")], b"{}");
    assert_eq!(wrong_type.status, 415);
    let wrong_accept = c.request("POST", &[("Accept", "text/event-stream")], b"{}");
    assert_eq!(wrong_accept.status, 406);

    let mut raw = Client::connect(server.local_addr());
    raw.write(b"THIS IS NOT HTTP\r\n\r\n");
    let resp = raw.read_response();
    assert_eq!(resp.status, 400);
    assert_eq!(resp.header("Connection"), Some("close"));
    assert!(raw.is_closed());
}

#[test]
fn oversized_body_is_413() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    c.write(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 16777217\r\n\r\n");
    let resp = c.read_response();
    assert_eq!(resp.status, 413);
    assert!(c.is_closed());

    // Chunked bodies are limited too, and the 413 survives a client that keeps sending.
    let mut c = Client::connect(server.local_addr());
    c.write(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n");
    let chunk = vec![b'x'; 1 << 20];
    let mut sent = 0;
    while sent <= 16 << 20 {
        let mut piece = format!("{:x}\r\n", chunk.len()).into_bytes();
        piece.extend_from_slice(&chunk);
        piece.extend_from_slice(b"\r\n");
        if c.reader.get_mut().write_all(&piece).is_err() {
            break;
        }
        sent += chunk.len();
    }
    assert_eq!(c.read_response().status, 413);

    // Exactly at the limit is accepted at the HTTP layer (then fails JSON parsing).
    let mut c = Client::connect(server.local_addr());
    let body = vec![b' '; 16 << 20];
    let resp = c.request("POST", &[], &body);
    assert_eq!((resp.status, resp.error_code()), (400, Some(-32700)));
}

#[test]
fn chunked_request_body() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);
    let body = r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"echo","arguments":{"text":"chunky"}}}"#;
    let (a, b) = body.split_at(20);
    let raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nMcp-Session-Id: {sid}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x};ext=1\r\n{b}\r\n0\r\n\r\n",
        a.len(),
        b.len()
    );
    c.write(raw.as_bytes());
    let resp = c.read_response();
    assert_eq!(resp.status, 200);
    assert!(String::from_utf8_lossy(&resp.body).contains("chunky"));
}

#[test]
fn expect_continue_and_pipelining() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    c.write(
        format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nMcp-Session-Id: {sid}\r\nExpect: 100-continue\r\nContent-Length: {}\r\n\r\n", body.len())
            .as_bytes(),
    );
    let interim = c.read_response_head_only();
    assert_eq!(interim, "HTTP/1.1 100 Continue");
    c.write(body.as_bytes());
    assert_eq!(c.read_response().status, 200);

    // Two requests in one write: both answered in order.
    let one = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nMcp-Session-Id: {sid}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    c.write(format!("{one}{}", one.replace("\"id\":1", "\"id\":2")).as_bytes());
    assert_eq!(c.read_response().json().get("id").and_then(Json::as_u64), Some(1));
    assert_eq!(c.read_response().json().get("id").and_then(Json::as_u64), Some(2));
}

impl Client {
    /// Reads an interim `1xx` response (status line + empty line) and returns its status line.
    fn read_response_head_only(&mut self) -> String {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let mut blank = String::new();
        self.reader.read_line(&mut blank).unwrap();
        assert_eq!(blank, "\r\n");
        line.trim_end().to_owned()
    }
}

#[test]
fn connection_close_is_honoured() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let resp = c.request("GET", &[("Connection", "close")], b"");
    assert_eq!(resp.status, 405);
    assert_eq!(resp.header("Connection"), Some("close"));
    assert!(c.is_closed());

    let mut c = Client::connect(server.local_addr());
    c.write(b"GET /mcp HTTP/1.0\r\n\r\n");
    assert_eq!(c.read_response().status, 405);
    assert!(c.is_closed(), "HTTP/1.0 defaults to close");
}

#[test]
fn delete_ends_session() {
    let server = start();
    let mut c = Client::connect(server.local_addr());
    let sid = session(&mut c);
    assert_eq!(server.sessions().len(), 1);

    assert_eq!(c.request("DELETE", &[], b"").status, 400);
    let resp = c.request("DELETE", &[("Mcp-Session-Id", sid.as_str())], b"");
    assert!(resp.status == 200 || resp.status == 204);
    assert!(server.sessions().is_empty());

    let after = post(&mut c, Some(&sid), r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
    assert_eq!(after.status, 404);
    assert_eq!(c.request("DELETE", &[("Mcp-Session-Id", sid.as_str())], b"").status, 404);
}

#[test]
fn concurrent_sessions_from_threads() {
    let server = start();
    let addr = server.local_addr();
    let workers: Vec<_> = (0..2)
        .map(|t| {
            std::thread::spawn(move || {
                let mut c = Client::connect(addr);
                let sid = session(&mut c);
                for i in 0..50 {
                    let text = format!("thread {t} call {i}");
                    let resp = call(&mut c, &sid, i, "echo", &format!(r#"{{"text":"{text}"}}"#));
                    assert!(String::from_utf8_lossy(&resp.body).contains(&text));
                }
                sid
            })
        })
        .collect();
    let ids: Vec<String> = workers.into_iter().map(|w| w.join().expect("worker")).collect();
    assert_ne!(ids[0], ids[1]);
    let mut open: Vec<String> = server.sessions().into_iter().map(|s| s.id).collect();
    open.sort();
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(open, expected);
}

#[test]
fn shutdown_is_prompt_with_idle_connections() {
    let server = start();
    let addr = server.local_addr();
    let mut idle = Client::connect(addr);
    session(&mut idle);
    let _silent = TcpStream::connect(addr).unwrap(); // never sends anything
    let mut half = TcpStream::connect(addr).unwrap();
    half.write_all(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 100\r\n\r\n{").unwrap(); // mid-body

    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    server.shutdown();
    assert!(t.elapsed() < specula_core::speed_budget(std::time::Duration::from_secs(3)), "shutdown took {:?}", t.elapsed());
    assert!(idle.is_closed());
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err() || {
        // Some stacks accept into a dead backlog briefly; the request must still fail.
        let mut c = Client::connect(addr);
        c.write(b"GET /mcp HTTP/1.1\r\n\r\n");
        c.is_closed()
    });
}

/// A tool that says when it began and returns when the test lets it.
struct Held {
    began: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
    go_on: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl ToolHandler for Held {
    fn tools(&self) -> Vec<ToolDef> {
        vec![ToolDef { name: "hold".into(), description: String::new(), input_schema: Json::obj([("type", Json::from("object"))]) }]
    }

    fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
        self.began.lock().unwrap().send(()).unwrap();
        let _ = self.go_on.lock().unwrap().recv_timeout(Duration::from_secs(30));
        ToolOutput::text("held and answered")
    }
}

/// A call that is running when the server stops gets its answer. The server waited for such
/// a call to return and then dropped what it said: it had shut the call's socket first, so
/// the caller read an empty answer to a call that was applied. (Found as one failure of
/// `specula`'s tests/start_fail.rs in a gate: a call refused because the engine's start failed
/// lost the race with the server's stop, and its refusal with it.)
#[test]
fn a_call_running_when_the_server_stops_gets_its_answer() {
    let (began_tx, began) = std::sync::mpsc::channel();
    let (go_on, go_on_rx) = std::sync::mpsc::channel();
    let config = ServerConfig { bind: "127.0.0.1:0".into(), server_name: "specula-test".into(), server_version: "9.9.9".into(), instructions: None, authenticator: None, ..Default::default() };
    let server = Server::start(config, Arc::new(Held { began: std::sync::Mutex::new(began_tx), go_on: std::sync::Mutex::new(go_on_rx) })).expect("server starts");
    let addr = server.local_addr();
    let mut c = Client::connect(addr);
    let s = session(&mut c);
    // The call is sent and not yet answered: its tool is running.
    let body = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"hold","arguments":{}}}"#;
    c.write(format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Session-Id: {s}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    began.recv_timeout(Duration::from_secs(30)).expect("the call began");
    // The server stops meanwhile. It is given the time to do everything it does before it
    // waits for the call (the old one shut the call's socket in this time); the test passes
    // with the new one however long that takes.
    let stopping = std::thread::spawn(move || server.shutdown());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!stopping.is_finished(), "the server waits for the call that is running");
    go_on.send(()).unwrap();
    let resp = c.read_response();
    assert_eq!(resp.status, 200, "{:?}", String::from_utf8_lossy(&resp.body));
    assert!(String::from_utf8_lossy(&resp.body).contains("held and answered"), "{:?}", String::from_utf8_lossy(&resp.body));
    stopping.join().unwrap();
    // And the server did stop: the connection is closed, and nothing new begins.
    assert!(c.is_closed());
}

/// The stop waits for answers to be written, and not for a caller that does not read: one
/// whose answer is too big for the socket to take and who reads none of it holds the stop for
/// a few seconds (the server's `STOP_WRITE_TIMEOUT`), never for the half minute a reader is
/// given while the server runs. (Where the loopback takes the whole answer unread, as on
/// Windows, where it took these 12 MB, no write blocks and the stop is immediate: the wait
/// this bounds exists only where a socket's buffer is smaller than the answer.)
#[test]
fn a_caller_that_does_not_read_its_answer_does_not_hold_the_stop() {
    let server = start();
    let addr = server.local_addr();
    let mut c = Client::connect(addr);
    let s = session(&mut c);
    // An answer of 12 MB, never read: the server's write of it blocks.
    let text = "x".repeat(12 * 1024 * 1024);
    let body = format!(r#"{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":"echo","arguments":{{"text":"{text}"}}}}}}"#);
    c.write(format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Session-Id: {s}\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes());
    c.write(body.as_bytes());
    // (Long enough for the call to have returned and its write to have begun; the test
    // holds whichever side of that the stop finds.)
    std::thread::sleep(Duration::from_millis(500));
    let t = Instant::now();
    server.shutdown();
    assert!(t.elapsed() < Duration::from_secs(15), "the stop took {:?}: it waited for a caller that was not reading", t.elapsed());
    drop(c);
}

#[test]
fn rejects_non_loopback_bind() {
    for bind in ["0.0.0.0:0", "[::]:0", "8.8.8.8:0"] {
        let config = ServerConfig {
            bind: bind.into(),
            server_name: "x".into(),
            server_version: "0".into(),
            instructions: None,
            authenticator: None,
            ..Default::default()
        };
        let err = Server::start(config, Arc::new(TestTools)).err().expect("non-loopback bind must fail");
        assert!(err.message.contains("loopback"), "{err}");
    }
    let config = ServerConfig {
        bind: "not an address".into(),
        server_name: "x".into(),
        server_version: "0".into(),
        instructions: None,
        authenticator: None,
        ..Default::default()
    };
    assert!(Server::start(config, Arc::new(TestTools)).is_err());
}

#[test]
fn drop_stops_the_server() {
    let addr = {
        let server = start();
        server.local_addr()
    };
    let refused = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
    if let Ok(stream) = refused {
        let mut c = Client { reader: BufReader::new(stream) };
        c.reader.get_ref().set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        c.write(b"GET /mcp HTTP/1.1\r\n\r\n");
        assert!(c.is_closed());
    }
}

/// Swarm scale (M1): past the connection limit a client gets a proper `503` response (even when
/// it has already sent its request), never a reset; once connections free up, service resumes.
#[test]
fn connection_limit_answers_503_not_a_reset() {
    const LIMIT: usize = 256;
    let server = start();
    let addr = server.local_addr();
    let held: Vec<TcpStream> = (0..LIMIT).map(|_| TcpStream::connect(addr).expect("connect")).collect();
    // No wait for the accept thread to hand every held connection to a worker: it takes
    // connections in the order they came (one thread, one listener), so each attempt below is
    // taken after all 256, whenever that is. (A sleep of 300 ms stood here, deciding nothing:
    // review 1 of `m6-clock-tests`.)
    for attempt in 0..5 {
        let mut c = Client::connect(addr);
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let resp = post(&mut c, None, body);
        assert_eq!(resp.status, 503, "attempt {attempt}: {:?}", String::from_utf8_lossy(&resp.body));
        assert_eq!(resp.error_code(), Some(-32000));
        assert!(c.is_closed(), "the rejected connection is closed");
    }
    drop(held);
    // Workers notice their clients left; then requests are served again.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut c = Client::connect(addr);
        let (_, resp) = initialize(&mut c, "2025-06-18", "after");
        if resp.status == 200 {
            break;
        }
        assert!(Instant::now() < deadline, "service did not resume");
        std::thread::sleep(Duration::from_millis(50));
    }
    server.shutdown();
}

/// Reviewer finding: shutdown waited for every queued rejection to linger (up to ~2.5 s each).
#[test]
fn shutdown_is_prompt_with_rejections_queued() {
    let server = start();
    let addr = server.local_addr();
    let held: Vec<TcpStream> = (0..256).map(|_| TcpStream::connect(addr).expect("connect")).collect();
    std::thread::sleep(Duration::from_millis(300));
    // Silent clients over the limit: each would linger until its timeout.
    let queued: Vec<TcpStream> = (0..40).map(|_| TcpStream::connect(addr).expect("connect")).collect();
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    server.shutdown();
    assert!(t.elapsed() < specula_core::speed_budget(std::time::Duration::from_secs(3)), "shutdown took {:?}", t.elapsed());
    drop((held, queued));
}

// ── scoped tool lists ────────────────────────────────────────────────────────

/// Each session lists `echo` only until it calls `widen` (or connected with `?all`); `widen`
/// changes its list version, so the server tells it `notifications/tools/list_changed`.
struct ScopedTools {
    wide: std::sync::Mutex<std::collections::BTreeMap<String, u64>>,
    /// Sessions the server said ended.
    closed: std::sync::Mutex<Vec<String>>,
}

impl ToolHandler for ScopedTools {
    fn tools(&self) -> Vec<ToolDef> {
        let schema = Json::obj([("type", Json::from("object"))]);
        ["echo", "widen", "hidden"].iter().map(|n| ToolDef { name: (*n).into(), description: String::new(), input_schema: schema.clone() }).collect()
    }

    fn call(&self, session: &SessionInfo, name: &str, _: &Json) -> ToolOutput {
        if name == "widen" {
            *self.wide.lock().unwrap().entry(session.id.clone()).or_insert(0) += 1;
        }
        ToolOutput::text(name)
    }

    fn tools_for(&self, session: &SessionInfo) -> Vec<ToolDef> {
        let wide = self.list_version(session) > 0;
        self.tools().into_iter().filter(|t| wide || t.name != "hidden").collect()
    }

    fn session_opened(&self, session: &SessionInfo, query: &str) -> Result<(), String> {
        match query {
            "" => Ok(()),
            "all" => {
                self.wide.lock().unwrap().insert(session.id.clone(), 1);
                Ok(())
            }
            other => Err(format!("unknown option '{other}'")),
        }
    }

    fn session_closed(&self, session_id: &str) {
        self.wide.lock().unwrap().remove(session_id);
        self.closed.lock().unwrap().push(session_id.to_owned());
    }

    fn list_version(&self, session: &SessionInfo) -> u64 {
        self.wide.lock().unwrap().get(&session.id).copied().unwrap_or(0)
    }
}

/// The JSON-RPC messages of an event-stream answer, in order.
fn events(r: &Resp) -> Vec<Json> {
    let text = std::str::from_utf8(&r.body).unwrap();
    text.split("\n\n").filter(|e| !e.trim().is_empty()).map(|e| {
        let data = e.lines().find_map(|l| l.strip_prefix("data: ")).expect("a data line");
        Json::parse(data).unwrap()
    }).collect()
}

#[test]
fn scoped_lists_options_and_list_changed() {
    let config = ServerConfig { bind: "127.0.0.1:0".into(), server_name: "t".into(), server_version: "0".into(), instructions: None, authenticator: None, ..Default::default() };
    let handler = Arc::new(ScopedTools { wide: Default::default(), closed: Default::default() });
    let server = Server::start(config, handler.clone()).unwrap();
    let mut c = Client::connect(server.local_addr());
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
    let headers = [("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream")];
    let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
    let names = |r: &Resp| -> Vec<String> {
        r.json().get("result").unwrap().get("tools").unwrap().as_array().unwrap().iter().map(|t| t.get("name").unwrap().as_str().unwrap().to_owned()).collect()
    };

    // A bad connect option refuses the initialize (no session) with the handler's message.
    let bad = c.request_at("/mcp?nope", "POST", &headers, init.as_bytes());
    assert!(bad.header("Mcp-Session-Id").is_none());
    let err = bad.json();
    assert_eq!(err.get("error").unwrap().get("code").and_then(Json::as_i64), Some(-32602));
    assert!(err.to_string().contains("unknown option 'nope'"), "{err}");

    // The URL's query reaches session_opened.
    let wide = c.request_at("/mcp?all", "POST", &headers, init.as_bytes());
    let wide = wide.header("Mcp-Session-Id").unwrap().to_owned();
    assert_eq!(names(&post(&mut c, Some(&wide), list)), ["echo", "widen", "hidden"]);

    // A session's own list; tools it doesn't list are still callable.
    let narrow = session(&mut c);
    assert_eq!(names(&post(&mut c, Some(&narrow), list)), ["echo", "widen"]);
    let hidden = call(&mut c, &narrow, 3, "hidden", "{}");
    assert_eq!(hidden.header("Content-Type"), Some("application/json"));
    assert_eq!(hidden.json().get("result").unwrap().get("isError").and_then(Json::as_bool), Some(false));

    // The call that changes the list answers as an event stream: the notification, then the answer.
    let widen = call(&mut c, &narrow, 4, "widen", "{}");
    assert_eq!(widen.header("Content-Type"), Some("text/event-stream"));
    let ev = events(&widen);
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[0].to_string(), r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#);
    assert_eq!(ev[1].get("id").and_then(Json::as_u64), Some(4));
    assert_eq!(ev[1].get("result").unwrap().get("isError").and_then(Json::as_bool), Some(false));
    // Told once: the next answers are plain JSON again.
    assert_eq!(call(&mut c, &narrow, 5, "echo", "{}").header("Content-Type"), Some("application/json"));
    assert_eq!(names(&post(&mut c, Some(&narrow), list)), ["echo", "widen", "hidden"]);

    // A change made while the session wasn't asking is told at its next request (any method).
    call(&mut c, &narrow, 6, "widen", "{}");
    let ping = post(&mut c, Some(&narrow), r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#);
    assert_eq!(ping.header("Content-Type"), Some("application/json"), "already told by the widen call itself");

    // A client that doesn't take event streams gets plain JSON; it sees changes at tools/list.
    let json_only = [("Content-Type", "application/json"), ("Accept", "application/json")];
    let body = r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"widen","arguments":{}}}"#;
    let plain = c.request_at("/mcp", "POST", &[json_only[0], json_only[1], ("Mcp-Session-Id", &narrow)], body.as_bytes());
    assert_eq!(plain.header("Content-Type"), Some("application/json"));
    assert_eq!(plain.json().get("id").and_then(Json::as_u64), Some(8));
    // Listing marks it seen: no stale notification afterwards.
    post(&mut c, Some(&narrow), list);
    assert_eq!(call(&mut c, &narrow, 9, "echo", "{}").header("Content-Type"), Some("application/json"));
    // DELETE tells the handler, so per-session state goes with the session.
    let gone = c.request("DELETE", &[("Mcp-Session-Id", &narrow)], b"");
    assert_eq!(gone.status, 200);
    assert_eq!(*handler.closed.lock().unwrap(), std::slice::from_ref(&narrow));
    assert!(!handler.wide.lock().unwrap().contains_key(&narrow));
    server.shutdown();
}

/// Part-9 Auth Seam (`P9-B`): a custom `Authenticator` verifies the HTTP `Authorization` header,
/// rejects missing/invalid tokens with 401 without echoing secrets, binds `SessionAuth` to the
/// created `SessionInfo`, and blocks cross-token session reuse/deletion with 403.
#[test]
fn custom_authenticator_grants_and_rejects_over_http() {
    struct MockAuth;
    impl Authenticator for MockAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            match authorization {
                Some("Bearer secret-lead-token-xyz") => Ok(SessionAuth {
                    token_id: Some("tok-lead-1".into()),
                    granted_role: Some("lead".into()),
                    bound_name: Some("lee".into()),
                    ..Default::default()
                }),
                Some("Bearer secret-agent-token-abc") => Ok(SessionAuth {
                    token_id: Some("tok-agent-2".into()),
                    granted_role: None,
                    bound_name: Some("ann".into()),
                    ..Default::default()
                }),
                Some(_) => Err(AuthError::unauthorized("invalid bearer token")),
                None => Err(AuthError::unauthorized("Authorization header required")),
            }
        }
    }

    struct AuthEcho;
    impl ToolHandler for AuthEcho {
        fn tools(&self) -> Vec<ToolDef> {
            vec![ToolDef {
                name: "auth_info".into(),
                description: "Returns verified SessionAuth fields".into(),
                input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj::<&str>([]))]),
            }]
        }
        fn call(&self, session: &SessionInfo, name: &str, _: &Json) -> ToolOutput {
            assert_eq!(name, "auth_info");
            ToolOutput::text(
                Json::obj([
                    ("token_id", session.auth.token_id.as_deref().map_or(Json::Null, Json::from)),
                    ("granted_role", session.auth.granted_role.as_deref().map_or(Json::Null, Json::from)),
                    ("bound_name", session.auth.bound_name.as_deref().map_or(Json::Null, Json::from)),
                ])
                .to_string(),
            )
        }
    }

    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "auth-test".into(),
        server_version: "1.0".into(),
        instructions: None,
        authenticator: Some(Arc::new(MockAuth)),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(AuthEcho)).expect("auth server starts");
    let addr = server.local_addr();
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"c","version":"1"}}}"#;
    let base = [("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream")];

    // 1. Missing Authorization header -> 401 with WWW-Authenticate: Bearer.
    let mut c_unauth = Client::connect(addr);
    let no_auth = c_unauth.request("POST", &base, init);
    assert_eq!(no_auth.status, 401);
    assert_eq!(no_auth.header("WWW-Authenticate"), Some("Bearer"));
    assert!(no_auth.header("Mcp-Session-Id").is_none());

    // 2. Wrong secret -> 401 and raw secret is never echoed back.
    let bad_secret = "Bearer super-secret-wrong-token-999";
    let mut c_bad = Client::connect(addr);
    let bad = c_bad.request("POST", &[base[0], base[1], ("Authorization", bad_secret)], init);
    assert_eq!(bad.status, 401);
    let bad_body = String::from_utf8_lossy(&bad.body);
    assert!(!bad_body.contains("super-secret-wrong-token-999"), "secret must never be echoed: {bad_body}");

    // 3. Valid lead token -> initialize succeeds and propagates SessionAuth into tools/call.
    let mut c = Client::connect(addr);
    let lead_hdr = ("Authorization", "Bearer secret-lead-token-xyz");
    let ok = c.request("POST", &[base[0], base[1], lead_hdr], init);
    assert_eq!(ok.status, 200);
    let sid = ok.header("Mcp-Session-Id").expect("session id").to_owned();

    let call_body = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"auth_info","arguments":{}}}"#;
    let called = c.request("POST", &[base[0], base[1], lead_hdr, ("Mcp-Session-Id", &sid)], call_body);
    assert_eq!(called.status, 200);
    let text = called.json().get("result").unwrap().get("content").unwrap().as_array().unwrap()[0].get("text").unwrap().as_str().unwrap().to_owned();
    let info = Json::parse(&text).unwrap();
    assert_eq!(info.get("token_id").and_then(Json::as_str), Some("tok-lead-1"));
    assert_eq!(info.get("granted_role").and_then(Json::as_str), Some("lead"));
    assert_eq!(info.get("bound_name").and_then(Json::as_str), Some("lee"));

    // 4. Different valid token (on its own connection) cannot hijack the lead's session via POST or DELETE -> 403.
    let mut c_agent = Client::connect(addr);
    let agent_hdr = ("Authorization", "Bearer secret-agent-token-abc");
    let hijack_post = c_agent.request("POST", &[base[0], base[1], agent_hdr, ("Mcp-Session-Id", &sid)], call_body);
    assert_eq!(hijack_post.status, 403);
    let hijack_del = c_agent.request("DELETE", &[agent_hdr, ("Mcp-Session-Id", &sid)], b"");
    assert_eq!(hijack_del.status, 403);

    // 5. Same lead token can DELETE its own session -> 200.
    let closed = c.request("DELETE", &[lead_hdr, ("Mcp-Session-Id", &sid)], b"");
    assert_eq!(closed.status, 200);

    server.shutdown();
}

#[test]
fn host_allow_list_and_bare_pre_auth_401_over_http() {
    use specula_protocol::{DoorEvent, DoorEventKind};
    use std::sync::Mutex;

    struct StrictAuth;
    impl Authenticator for StrictAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            match authorization {
                Some("Bearer valid-token") => Ok(SessionAuth {
                    token_id: Some("tok-ok".into()),
                    remote: true,
                    max_sessions: Some(2),
                    ..Default::default()
                }),
                _ => Err(AuthError::unauthorized("unauthorized")),
            }
        }
    }

    let events: Arc<Mutex<Vec<DoorEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let hook = Arc::clone(&events);
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "hidden-engine".into(),
        server_version: "0.0.1".into(),
        authenticator: Some(Arc::new(StrictAuth)),
        allowed_hosts: vec!["swarm.internal".into()],
        require_auth_before_route: true,
        door_hook: Some(Arc::new(move |ev| hook.lock().unwrap().push(ev))),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("server starts");
    let addr = server.local_addr();

    // 1a. Unauthenticated probe with disallowed Host -> bare 401 (NO Host oracle!).
    let mut c = Client::connect(addr);
    c.write(b"POST /mcp HTTP/1.1\r\nHost: evil.attacker.example:7471\r\nContent-Length: 2\r\n\r\n{}");
    let unauth_bad_host = c.read_response();
    assert_eq!(unauth_bad_host.status, 401);
    assert_eq!(unauth_bad_host.header("WWW-Authenticate"), Some("Bearer"));
    assert!(unauth_bad_host.body.is_empty());

    // 1b. Authenticated request with disallowed Host -> bare 403 + DoorEventKind::BadHost.
    let mut c = Client::connect(addr);
    c.write(b"POST /mcp HTTP/1.1\r\nHost: evil.attacker.example:7471\r\nAuthorization: Bearer valid-token\r\nContent-Length: 2\r\n\r\n{}");
    let bad_host = c.read_response();
    assert_eq!(bad_host.status, 403);
    assert!(bad_host.body.is_empty(), "disallowed Host must return bare 403, got {:?}", String::from_utf8_lossy(&bad_host.body));

    // 2. Unauthenticated request on unknown path & method -> bare 401 with zero body leak.
    let mut c = Client::connect(addr);
    c.write(b"GET /secret-probe HTTP/1.1\r\nHost: swarm.internal\r\n\r\n");
    let unauth = c.read_response();
    assert_eq!(unauth.status, 401);
    assert_eq!(unauth.header("WWW-Authenticate"), Some("Bearer"));
    assert!(unauth.body.is_empty(), "bare 401 leaked body: {:?}", String::from_utf8_lossy(&unauth.body));

    // 3. Authenticated request with configured allowed Host succeeds.
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"c","version":"1"}}}"#;
    let mut c = Client::connect(addr);
    c.write(
        format!(
            "POST /mcp HTTP/1.1\r\nHost: swarm.internal:7471\r\nAuthorization: Bearer valid-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            init.len()
        )
        .as_bytes(),
    );
    c.write(init);
    let ok = c.read_response();
    assert_eq!(ok.status, 200);
    assert!(ok.header("Mcp-Session-Id").is_some());

    let recorded = events.lock().unwrap();
    assert!(recorded.iter().any(|e| e.kind == DoorEventKind::BadHost), "{recorded:?}");
    assert!(recorded.iter().any(|e| e.kind == DoorEventKind::AuthFailed), "{recorded:?}");
    server.shutdown();
}

#[test]
fn per_token_session_cap_live_revocation_and_kill_switch_over_http() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct DualAuth {
        remote_active: AtomicBool,
    }
    impl Authenticator for DualAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            match authorization {
                Some("Bearer remote-1") if self.remote_active.load(Ordering::SeqCst) => Ok(SessionAuth {
                    token_id: Some("tok-r1".into()),
                    remote: true,
                    max_sessions: Some(2),
                    ..Default::default()
                }),
                Some("Bearer remote-2") => Ok(SessionAuth {
                    token_id: Some("tok-r2".into()),
                    remote: true,
                    max_sessions: Some(2),
                    ..Default::default()
                }),
                Some("Bearer local-human") => Ok(SessionAuth {
                    token_id: Some("tok-local".into()),
                    remote: false,
                    max_sessions: Some(2),
                    ..Default::default()
                }),
                _ => Err(AuthError::unauthorized("invalid or revoked token")),
            }
        }
        fn is_token_active(&self, token_id: &str) -> bool {
            token_id != "tok-r1" || self.remote_active.load(Ordering::SeqCst)
        }
    }

    let auth = Arc::new(DualAuth { remote_active: AtomicBool::new(true) });
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "kill-test".into(),
        server_version: "1.0".into(),
        authenticator: Some(auth.clone()),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("server starts");
    let kill = server.kill_switch();
    let addr = server.local_addr();
    let mut c = Client::connect(addr);
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"a","version":"1"}}}"#;
    let ping = br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
    let base = [("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream")];
    let r1 = ("Authorization", "Bearer remote-1");
    let r2 = ("Authorization", "Bearer remote-2");
    let loc = ("Authorization", "Bearer local-human");

    // Per-token session cap (max_sessions = 2): 3rd initialize returns 429.
    let s1 = c.request("POST", &[base[0], base[1], r1], init);
    assert_eq!(s1.status, 200);
    let sid1 = s1.header("Mcp-Session-Id").unwrap().to_owned();
    let s2 = c.request("POST", &[base[0], base[1], r1], init);
    assert_eq!(s2.status, 200);
    let s3 = c.request("POST", &[base[0], base[1], r1], init);
    assert_eq!(s3.status, 429);

    // Live revocation evicts active sessions immediately.
    auth.remote_active.store(false, Ordering::SeqCst);
    let revoked_resp = c.request("POST", &[base[0], base[1], r1, ("Mcp-Session-Id", &sid1)], ping);
    assert_eq!(revoked_resp.status, 401);
    assert!(server.all_sessions().is_empty());

    // Open one remote session (remote-2) on a fresh connection and one local session (local-human).
    let mut c_r2 = Client::connect(addr);
    let rem = c_r2.request("POST", &[base[0], base[1], r2], init);
    assert_eq!(rem.status, 200);
    let rem_sid = rem.header("Mcp-Session-Id").unwrap().to_owned();

    let mut local_c = Client::connect(addr);
    let loc_init = local_c.request("POST", &[base[0], base[1], loc], init);
    assert_eq!(loc_init.status, 200);
    let loc_sid = loc_init.header("Mcp-Session-Id").unwrap().to_owned();

    // Trip kill switch: remote session evicted & further remote traffic gets 503; local survives!
    let evicted = kill.kill_remote_sessions();
    assert_eq!(evicted, 1);
    assert!(kill.is_remote_killed());

    let mut c2 = Client::connect(addr);
    let blocked = c2.request("POST", &[base[0], base[1], r2, ("Mcp-Session-Id", &rem_sid)], ping);
    assert_eq!(blocked.status, 503);

    let local_alive = local_c.request("POST", &[base[0], base[1], loc, ("Mcp-Session-Id", &loc_sid)], ping);
    assert_eq!(local_alive.status, 200, "local non-remote session must remain alive after kill switch");

    server.shutdown();
}

#[cfg(windows)]
#[test]
fn schannel_tls_mcp_initialize_and_tools_list_roundtrip() {
    use specula_sys::tls::{ServerCertConfig, TlsClientConfig, TlsServerAcceptor, TlsStream};

    let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
        common_name: "localhost".into(),
    })
    .expect("create ephemeral SChannel TLS acceptor");

    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "specula-tls-test".into(),
        server_version: "1.0".into(),
        tls: Some(acceptor),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("TLS server starts");
    let addr = server.local_addr();

    let tcp = TcpStream::connect(addr).expect("tcp connect");
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
    let tls = TlsStream::connect_client(
        tcp,
        &TlsClientConfig {
            server_name: Some("localhost".into()),
            accept_invalid_certs_for_test: true,
        },
    )
    .expect("SChannel TLS client handshake");

    fn send_tls_req(
        reader: &mut BufReader<TlsStream<TcpStream>>,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Resp {
        let mut head = format!(
            "POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        reader.get_mut().write_all(head.as_bytes()).expect("tls write head");
        reader.get_mut().write_all(body).expect("tls write body");
        reader.get_mut().flush().expect("tls flush");

        let mut line = String::new();
        reader.read_line(&mut line).expect("tls status");
        let status: u16 = line.split(' ').nth(1).and_then(|s| s.parse().ok()).expect("status");
        let mut resp_headers = Vec::new();
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).expect("tls header");
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            let (k, v) = h.split_once(':').expect("header colon");
            resp_headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
        let len: usize = resp_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .map(|(_, v)| v.parse().expect("cl"))
            .expect("content-length");
        let mut resp_body = vec![0u8; len];
        reader.read_exact(&mut resp_body).expect("tls body");
        Resp { status, headers: resp_headers, body: resp_body }
    }

    let mut reader = BufReader::new(tls);
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"tls-agent","version":"1.0"}}}"#;
    let init_resp = send_tls_req(&mut reader, &[], init);
    assert_eq!(init_resp.status, 200);
    let sid = init_resp.header("Mcp-Session-Id").expect("session id over TLS").to_owned();
    assert_eq!(
        init_resp.json().get("result").and_then(|r| r.get("serverInfo")).and_then(|s| s.get("name")).and_then(Json::as_str),
        Some("specula-tls-test")
    );

    let list = br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
    let list_resp = send_tls_req(&mut reader, &[("Mcp-Session-Id", &sid)], list);
    assert_eq!(list_resp.status, 200);
    let list_json = list_resp.json();
    let tools = list_json.get("result").unwrap().get("tools").unwrap().as_array().unwrap();
    assert!(tools.iter().any(|t| t.get("name").and_then(Json::as_str) == Some("echo")));

    let call = br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"over-schannel"}}}"#;
    let call_resp = send_tls_req(&mut reader, &[("Mcp-Session-Id", &sid)], call);
    assert_eq!(call_resp.status, 200);
    assert!(String::from_utf8_lossy(&call_resp.body).contains("over-schannel"));

    server.shutdown();
}

// ── Adversarial Review Round #1 regression tests (C5, C6, C7, M5) ────────────

/// C5: Unauthenticated POST with huge Content-Length, Expect: 100-continue, bad Host, or invalid
/// framing on a `require_auth_before_route` server MUST receive bare `401` with empty body
/// BEFORE reading body bytes, BEFORE sending `100 Continue`, and WITHOUT leaking Host or framing
/// oracles.
#[test]
fn pre_auth_rejects_large_unauthenticated_post_and_bad_host_without_reading_body() {
    use specula_protocol::{DoorEvent, DoorEventKind};
    use std::sync::Mutex;

    struct TokenAuth;
    impl Authenticator for TokenAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            match authorization {
                Some("Bearer good") => Ok(SessionAuth {
                    token_id: Some("tok-good".into()),
                    remote: true,
                    ..Default::default()
                }),
                _ => Err(AuthError::unauthorized("unauthorized")),
            }
        }
    }

    let events: Arc<Mutex<Vec<DoorEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let hook = Arc::clone(&events);
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "secret-box".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(TokenAuth)),
        allowed_hosts: vec!["real-host.example".into()],
        require_auth_before_route: true,
        door_hook: Some(Arc::new(move |ev| hook.lock().unwrap().push(ev))),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("server starts");
    let addr = server.local_addr();

    // (a) Unauthenticated POST with Content-Length: 10000000 (body NEVER sent!), Expect: 100-continue,
    //     and bad Host -> MUST answer bare 401 immediately without waiting for body or emitting BadHost!
    let mut c = Client::connect(addr);
    c.write(
        b"POST /mcp HTTP/1.1\r\nHost: probe-invalid.example\r\nExpect: 100-continue\r\nContent-Length: 10000000\r\n\r\n",
    );
    let resp = c.read_response();
    assert_eq!(resp.status, 401, "must return 401 (not 403/100/413): {:?}", String::from_utf8_lossy(&resp.body));
    assert_eq!(resp.header("WWW-Authenticate"), Some("Bearer"));
    assert!(resp.body.is_empty(), "bare 401 must have empty body");
    assert!(c.is_closed());

    // Framing errors (413/501/400) must also NOT leak before auth succeeds.
    for raw in [
        &b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 99999999\r\n\r\n"[..],
        &b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: gzip\r\n\r\n"[..],
        &b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n"[..],
    ] {
        let mut c2 = Client::connect(addr);
        c2.write(raw);
        let r = c2.read_response();
        assert_eq!(r.status, 401, "unauthenticated framing probe must return 401");
        assert!(r.body.is_empty());
    }

    // Confirm ZERO BadHost door events were emitted for unauthenticated probes.
    let recorded = events.lock().unwrap();
    assert!(recorded.iter().all(|e| e.kind == DoorEventKind::AuthFailed), "unexpected events: {recorded:?}");
    drop(recorded);

    // Once authenticated, framing error (413) DOES fire normally.
    let mut c3 = Client::connect(addr);
    c3.write(
        b"POST /mcp HTTP/1.1\r\nHost: real-host.example\r\nAuthorization: Bearer good\r\nContent-Length: 99999999\r\n\r\n",
    );
    assert_eq!(c3.read_response().status, 413);

    server.shutdown();
}

/// C6 + M5: HTTP/1.1 without Host is rejected in loopback mode, HTTP/1.0 without Host is rejected
/// in remote/auth-gated mode, duplicate Host is rejected with bare 403, and duplicate Origin is
/// rejected with bare 403 without echoing raw Origin.
#[test]
fn host_and_origin_dns_rebinding_negative_checks() {
    // 1. Loopback server: HTTP/1.1 missing Host -> 400; duplicate Host -> bare 403;
    //    duplicate Origin (even when first Origin is localhost!) -> bare 403 without echoing Origin.
    let loop_srv = start();
    let loop_addr = loop_srv.local_addr();

    let mut c = Client::connect(loop_addr);
    c.write(b"POST /mcp HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}");
    let no_host = c.read_response();
    assert_eq!(no_host.status, 400);
    assert!(no_host.body.is_empty());

    let mut c = Client::connect(loop_addr);
    c.write(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}");
    let dup_host = c.read_response();
    assert_eq!(dup_host.status, 403);
    assert!(dup_host.body.is_empty());

    let mut c = Client::connect(loop_addr);
    c.write(
        b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://localhost\r\nOrigin: https://evil.example/marker\r\nContent-Length: 2\r\n\r\n{}",
    );
    let dup_origin = c.read_response();
    assert_eq!(dup_origin.status, 403);
    assert!(dup_origin.body.is_empty(), "bare 403 must not echo Origin: {:?}", String::from_utf8_lossy(&dup_origin.body));

    // Also verify two identical localhost Origins are rejected (count > 1).
    let mut c = Client::connect(loop_addr);
    c.write(
        b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://localhost\r\nOrigin: http://localhost\r\nContent-Length: 2\r\n\r\n{}",
    );
    let dup_same_origin = c.read_response();
    assert_eq!(dup_same_origin.status, 403);
    assert!(dup_same_origin.body.is_empty());

    loop_srv.shutdown();

    // 2. Remote/auth-gated mode (`require_auth_before_route: true`): HTTP/1.0 without Host is rejected!
    struct OkAuth;
    impl Authenticator for OkAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            if authorization == Some("Bearer ok") {
                Ok(SessionAuth { token_id: Some("t1".into()), remote: true, ..Default::default() })
            } else {
                Err(AuthError::unauthorized("unauthorized"))
            }
        }
    }
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "remote-check".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(OkAuth)),
        require_auth_before_route: true,
        ..Default::default()
    };
    let remote_srv = Server::start(config, Arc::new(TestTools)).expect("remote server starts");
    let mut c = Client::connect(remote_srv.local_addr());
    c.write(b"POST /mcp HTTP/1.0\r\nAuthorization: Bearer ok\r\nContent-Length: 2\r\n\r\n{}");
    let http10_no_host = c.read_response();
    assert_eq!(http10_no_host.status, 400, "HTTP/1.0 without Host must be rejected in remote/auth-gated mode");
    assert!(http10_no_host.body.is_empty());
    remote_srv.shutdown();
}

/// C7: `max_conns_per_token` MUST refuse excess concurrent connections with `429 Too Many Requests`
/// BEFORE reading body or executing any handler side effects.
#[test]
fn max_conns_per_token_refuses_before_handler_side_effects() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct SideEffectTools {
        calls: AtomicUsize,
    }
    impl ToolHandler for SideEffectTools {
        fn tools(&self) -> Vec<ToolDef> {
            vec![ToolDef {
                name: "mutate".into(),
                description: "Increments side-effect counter".into(),
                input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj::<&str>([]))]),
            }]
        }
        fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            ToolOutput::text(format!("called-{n}"))
        }
    }

    struct SingleTokenAuth;
    impl Authenticator for SingleTokenAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            if authorization == Some("Bearer tok-cap") {
                Ok(SessionAuth { token_id: Some("tok-cap-1".into()), remote: true, ..Default::default() })
            } else {
                Err(AuthError::unauthorized("bad token"))
            }
        }
    }

    let handler = Arc::new(SideEffectTools { calls: AtomicUsize::new(0) });
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "cap-test".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(SingleTokenAuth)),
        max_conns_per_token: 1,
        require_auth_before_route: true,
        ..Default::default()
    };
    let server = Server::start(config, handler.clone()).expect("server starts");
    let addr = server.local_addr();
    let base = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
        ("Authorization", "Bearer tok-cap"),
    ];
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"a","version":"1"}}}"#;

    // Connection 1 binds tok-cap-1 (keep-alive open).
    let mut c1 = Client::connect(addr);
    let r1 = c1.request("POST", &base, init);
    assert_eq!(r1.status, 200);
    let sid = r1.header("Mcp-Session-Id").expect("session id").to_owned();
    assert_eq!(handler.calls.load(Ordering::SeqCst), 0);

    // Connection 2 tries to invoke a mutating tool with the same token while c1 is still open.
    // MUST get 429 BEFORE handler executes (side-effect counter stays 0!).
    let mut c2 = Client::connect(addr);
    let mutate = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mutate","arguments":{}}}"#;
    let r2 = c2.request("POST", &[base[0], base[1], base[2], ("Mcp-Session-Id", &sid)], mutate);
    assert_eq!(r2.status, 429, "2nd concurrent connection for token must return 429");
    assert_eq!(r2.header("Retry-After"), Some("1"));
    assert!(c2.is_closed());
    assert_eq!(
        handler.calls.load(Ordering::SeqCst),
        0,
        "handler side effects MUST NOT execute when max_conns_per_token refuses the connection"
    );

    // Connection 1 itself can still execute tools cleanly.
    let ok = c1.request("POST", &[base[0], base[1], base[2], ("Mcp-Session-Id", &sid)], mutate);
    assert_eq!(ok.status, 200);
    assert_eq!(handler.calls.load(Ordering::SeqCst), 1);

    server.shutdown();
}

/// C7: Switching to a different Bearer token on an already-bound keep-alive socket MUST be
/// rejected with bare `403 Forbidden` BEFORE executing handler side effects and MUST close the socket.
#[test]
fn token_switching_on_keep_alive_socket_is_rejected_before_execution() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountTools(AtomicUsize);
    impl ToolHandler for CountTools {
        fn tools(&self) -> Vec<ToolDef> {
            vec![ToolDef {
                name: "mutate".into(),
                description: "Side effect".into(),
                input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj::<&str>([]))]),
            }]
        }
        fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
            self.0.fetch_add(1, Ordering::SeqCst);
            ToolOutput::text("ok")
        }
    }

    struct TwoTokens;
    impl Authenticator for TwoTokens {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            match authorization {
                Some("Bearer tok-a") => Ok(SessionAuth { token_id: Some("id-a".into()), remote: true, ..Default::default() }),
                Some("Bearer tok-b") => Ok(SessionAuth { token_id: Some("id-b".into()), remote: true, ..Default::default() }),
                _ => Err(AuthError::unauthorized("unauthorized")),
            }
        }
    }

    let handler = Arc::new(CountTools(AtomicUsize::new(0)));
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "switch-test".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(TwoTokens)),
        require_auth_before_route: true,
        ..Default::default()
    };
    let server = Server::start(config, handler.clone()).expect("server starts");
    let addr = server.local_addr();
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"a","version":"1"}}}"#;

    // Open a valid session for tok-b on a separate connection so tok-b has a real session id.
    let mut c_b = Client::connect(addr);
    let rb = c_b.request(
        "POST",
        &[("Content-Type", "application/json"), ("Accept", "application/json"), ("Authorization", "Bearer tok-b")],
        init,
    );
    assert_eq!(rb.status, 200);
    let sid_b = rb.header("Mcp-Session-Id").unwrap().to_owned();

    // Open connection `c` and bind it to `tok-a`.
    let mut c = Client::connect(addr);
    let ra = c.request(
        "POST",
        &[("Content-Type", "application/json"), ("Accept", "application/json"), ("Authorization", "Bearer tok-a")],
        init,
    );
    assert_eq!(ra.status, 200);

    // Now attempt to switch to `tok-b` on the SAME keep-alive connection `c`!
    let mutate = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mutate","arguments":{}}}"#;
    let switched = c.request(
        "POST",
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", "Bearer tok-b"),
            ("Mcp-Session-Id", &sid_b),
        ],
        mutate,
    );
    assert_eq!(switched.status, 403, "switching tokens on keep-alive connection must return 403");
    assert!(switched.body.is_empty());
    assert!(c.is_closed(), "connection must be closed after token-switch rejection");
    assert_eq!(handler.0.load(Ordering::SeqCst), 0, "handler MUST NOT execute on token switch");

    server.shutdown();
}

// ── Adversarial Review Round #2 regression tests (R2-C3, R2-C5, R2-M4, R2-L1) ─

/// R2-C3: Hot-reloading a token's `granted_role` (live role downgrade) or `bound_name` on an
/// active session MUST refresh `SessionInfo::auth` smoothly (200, NO 403), allow `DELETE /mcp`
/// for the token owner, and NEVER brick `max_sessions`.
#[test]
fn live_role_downgrade_refreshes_session_without_403_or_bricking_max_sessions() {
    use std::sync::Mutex;

    struct LivePolicyAuth {
        role: Mutex<Option<String>>,
        bound_name: Mutex<Option<String>>,
    }
    impl Authenticator for LivePolicyAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            if authorization == Some("Bearer live-tok") {
                Ok(SessionAuth {
                    token_id: Some("tok-live-1".into()),
                    granted_role: self.role.lock().unwrap().clone(),
                    bound_name: self.bound_name.lock().unwrap().clone(),
                    remote: true,
                    max_sessions: Some(1),
                    ..Default::default()
                })
            } else {
                Err(AuthError::unauthorized("unauthorized"))
            }
        }
    }

    struct RoleEcho;
    impl ToolHandler for RoleEcho {
        fn tools(&self) -> Vec<ToolDef> {
            vec![ToolDef {
                name: "role_info".into(),
                description: "Reports current verified SessionAuth role and bound_name".into(),
                input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj::<&str>([]))]),
            }]
        }
        fn call(&self, session: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
            ToolOutput::text(
                Json::obj([
                    ("token_id", session.auth.token_id.as_deref().map_or(Json::Null, Json::from)),
                    ("granted_role", session.auth.granted_role.as_deref().map_or(Json::Null, Json::from)),
                    ("bound_name", session.auth.bound_name.as_deref().map_or(Json::Null, Json::from)),
                ])
                .to_string(),
            )
        }
    }

    let auth = Arc::new(LivePolicyAuth {
        role: Mutex::new(Some("lead".into())),
        bound_name: Mutex::new(Some("lee".into())),
    });
    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "r2-c3-test".into(),
        server_version: "1.0".into(),
        authenticator: Some(auth.clone()),
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(RoleEcho)).expect("server starts");
    let addr = server.local_addr();
    let mut c = Client::connect(addr);
    let base = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
        ("Authorization", "Bearer live-tok"),
    ];
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"a","version":"1"}}}"#;
    let role_call = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"role_info","arguments":{}}}"#;

    let r_init = c.request("POST", &base, init);
    assert_eq!(r_init.status, 200);
    let sid = r_init.header("Mcp-Session-Id").expect("session id").to_owned();

    // Confirm max_sessions = 1 is enforced while the session is open.
    let capped = c.request("POST", &base, init);
    assert_eq!(capped.status, 429);

    // Before downgrade: role is "lead", bound_name is "lee".
    let r1 = c.request("POST", &[base[0], base[1], base[2], ("Mcp-Session-Id", &sid)], role_call);
    assert_eq!(r1.status, 200);
    let t1 = r1.json().get("result").unwrap().get("content").unwrap().as_array().unwrap()[0]
        .get("text")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let j1 = Json::parse(&t1).unwrap();
    assert_eq!(j1.get("granted_role").and_then(Json::as_str), Some("lead"));
    assert_eq!(j1.get("bound_name").and_then(Json::as_str), Some("lee"));

    // Hot-reload live role downgrade (`lead` -> `None`) and `bound_name` update (`lee` -> `lee_v2`).
    *auth.role.lock().unwrap() = None;
    *auth.bound_name.lock().unwrap() = Some("lee_v2".into());

    // Active session MUST continue working (200, NO 403!) and immediately reflect the downgraded role!
    let r2 = c.request("POST", &[base[0], base[1], base[2], ("Mcp-Session-Id", &sid)], role_call);
    assert_eq!(r2.status, 200, "live role downgrade must not return 403: {:?}", String::from_utf8_lossy(&r2.body));
    let t2 = r2.json().get("result").unwrap().get("content").unwrap().as_array().unwrap()[0]
        .get("text")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let j2 = Json::parse(&t2).unwrap();
    assert_eq!(j2.get("token_id").and_then(Json::as_str), Some("tok-live-1"));
    assert_eq!(j2.get("granted_role"), Some(&Json::Null));
    assert_eq!(j2.get("bound_name").and_then(Json::as_str), Some("lee_v2"));

    // Server session snapshot ALSO reflects the downgraded role.
    let live = server.sessions();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].auth.granted_role, None);
    assert_eq!(live[0].auth.bound_name.as_deref(), Some("lee_v2"));

    // DELETE /mcp MUST succeed (200) for the token owner after role downgrade.
    let del = c.request("DELETE", &[("Authorization", "Bearer live-tok"), ("Mcp-Session-Id", &sid)], b"");
    assert_eq!(del.status, 200, "DELETE must succeed after role downgrade");
    assert!(server.all_sessions().is_empty());

    // And max_sessions = 1 is NOT bricked: a fresh initialize succeeds cleanly.
    let r_reinit = c.request("POST", &base, init);
    assert_eq!(r_reinit.status, 200, "max_sessions slot must be free after DELETE");

    server.shutdown();
}

/// R2-L1: Out-of-range and zero/leading-zero ports in `Origin` (e.g. `:99999`, `:00000`) MUST be
/// rejected with bare `403`.
#[test]
fn origin_rejects_invalid_and_zero_ports() {
    let server = start();
    let addr = server.local_addr();
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;

    for bad_origin in [
        "http://localhost:99999",
        "http://localhost:00000",
        "http://localhost:0",
        "http://localhost:65536",
        "http://localhost:080",
        "http://localhost:+80",
        "https://127.0.0.1:99999",
        "http://[::1]:00000",
    ] {
        let mut c = Client::connect(addr);
        let resp = c.request("POST", &[("Origin", bad_origin)], init.as_bytes());
        assert_eq!(resp.status, 403, "expected 403 for invalid Origin {bad_origin:?}");
        assert!(resp.body.is_empty(), "expected bare 403 for {bad_origin:?}");
        assert!(c.is_closed());
    }

    let mut c = Client::connect(addr);
    let ok = c.request("POST", &[("Origin", "http://localhost:65535")], init.as_bytes());
    assert_eq!(ok.status, 200);

    server.shutdown();
}

/// R2-M4: Whenever a custom `Authenticator` is configured (even with `require_auth_before_route:
/// false`), pre-body auth runs on ALL methods and paths so unauthenticated callers cannot trigger
/// `100 Continue` or buffer 16 MiB before getting `401`.
#[test]
fn custom_authenticator_enforces_pre_body_auth_on_all_routes() {
    struct CustomAuth;
    impl Authenticator for CustomAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            if authorization == Some("Bearer ok") {
                Ok(SessionAuth { token_id: Some("tok-1".into()), ..Default::default() })
            } else {
                Err(AuthError::unauthorized("missing or invalid token"))
            }
        }
    }

    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "r2-m4-test".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(CustomAuth)),
        require_auth_before_route: false,
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("server starts");
    let addr = server.local_addr();

    // Unauthenticated POST to a non-/mcp route declaring 10 MiB + Expect: 100-continue (body NEVER
    // sent!): MUST immediately get 401 before waiting for body bytes or answering 100/404.
    let mut c = Client::connect(addr);
    c.write(
        b"POST /not-the-mcp-route HTTP/1.1\r\nHost: 127.0.0.1\r\nExpect: 100-continue\r\nContent-Length: 10000000\r\n\r\n",
    );
    let resp = c.read_response();
    assert_eq!(resp.status, 401, "expected pre-body 401, got {:?}", String::from_utf8_lossy(&resp.body));
    assert_eq!(resp.header("WWW-Authenticate"), Some("Bearer"));
    assert!(c.is_closed());

    // Unauthenticated GET to unknown route also returns 401 pre-body.
    let mut c2 = Client::connect(addr);
    c2.write(b"GET /anything HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert_eq!(c2.read_response().status, 401);

    server.shutdown();
}

/// R2-C5 (integration): A remote SChannel TLS peer that trickles 1 raw byte every 50ms of an
/// incomplete TLS record post-handshake MUST be cut off promptly when `kill_remote_sessions()`
/// or `server.shutdown()` fires (never stuck inside SChannel's `DecryptMessage` loop).
#[cfg(windows)]
#[test]
fn schannel_trickled_tls_record_is_interrupted_promptly_on_kill_and_shutdown() {
    use specula_sys::tls::{ServerCertConfig, TlsClientConfig, TlsServerAcceptor, TlsStream};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct RemoteAuth;
    impl Authenticator for RemoteAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            if authorization == Some("Bearer remote-tls") {
                Ok(SessionAuth { token_id: Some("tok-rtls".into()), remote: true, ..Default::default() })
            } else {
                Err(AuthError::unauthorized("unauthorized"))
            }
        }
    }

    let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
        common_name: "localhost".into(),
    })
    .expect("create ephemeral SChannel TLS acceptor");

    let config = ServerConfig {
        bind: "127.0.0.1:0".into(),
        server_name: "r2-c5-tls".into(),
        server_version: "1.0".into(),
        authenticator: Some(Arc::new(RemoteAuth)),
        tls: Some(acceptor),
        require_auth_before_route: true,
        ..Default::default()
    };
    let server = Server::start(config, Arc::new(TestTools)).expect("TLS server starts");
    let addr = server.local_addr();

    let tcp = TcpStream::connect(addr).expect("tcp connect");
    let mut raw_writer = tcp.try_clone().expect("clone tcp");
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut tls = TlsStream::connect_client(
        tcp,
        &TlsClientConfig {
            server_name: Some("localhost".into()),
            accept_invalid_certs_for_test: true,
        },
    )
    .expect("client TLS handshake");

    // Authenticate once over TLS so this connection is bound as remote, then start trickling an
    // incomplete 16 KiB TLS application-data record at 1 byte / 50ms.
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"slow","version":"1"}}}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer remote-tls\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        init.len()
    );
    tls.write_all(req.as_bytes()).unwrap();
    tls.write_all(init).unwrap();
    tls.flush().unwrap();
    let mut reader = BufReader::new(tls);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    assert!(status_line.contains("200"), "unexpected init status: {status_line:?}");
    let mut content_len = 0usize;
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).unwrap();
        let trimmed = h.trim_end();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap();
            }
        }
    }
    let mut body = vec![0u8; content_len];
    reader.read_exact(&mut body).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let stop_trickle = Arc::clone(&stop);
    let (sent_tx, sent_rx) = std::sync::mpsc::channel();
    let trickle = std::thread::spawn(move || {
        let hdr = [0x17u8, 0x03, 0x03, 0x40, 0x00];
        for i in 0..400usize {
            if stop_trickle.load(Ordering::SeqCst) {
                return false;
            }
            let b = hdr.get(i).copied().unwrap_or(0);
            if raw_writer.write_all(&[b]).is_err() {
                return false;
            }
            if i == 4 {
                let _ = sent_tx.send(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    });

    // Wait deterministically for the 5-byte TLS record header to enter `SchannelStream::read`.
    let _ = sent_rx.recv_timeout(Duration::from_secs(5));
    let t = Instant::now();
    let evicted = server.kill_remote_sessions();
    assert_eq!(evicted, 1);
    server.shutdown();
    let elapsed = t.elapsed();
    stop.store(true, Ordering::SeqCst);
    let ran_out = trickle.join().unwrap();
    assert!(!ran_out, "trickled TLS peer must be terminated immediately rather than hanging");
    assert!(
        elapsed < specula_core::speed_budget(Duration::from_secs(3)),
        "kill + shutdown of trickled TLS peer took {elapsed:?}"
    );
}
