//! Minimal Streamable HTTP MCP client and engine process wrapper for native live checks.
//!
//! Mirrors `scripts/specula_mcp.py` in pure Rust std: connects to `127.0.0.1` before setting the
//! read/write timeout (so Windows does not add connect-timeout jitter to measured calls), parses
//! both plain JSON and Server-Sent Event (`text/event-stream`) replies, keeps `Mcp-Session-Id`,
//! and runs `specula` / `sepulcra` in their own process group with `--settings off` (and
//! `--no-activate` when windowed) so Ctrl+Break shuts them down cleanly.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use specula_core::Json;

use super::Cx;
use crate::run::{stop_tree, target_dir};

/// Tools that answer concisely by default (`docs/design/TOOLS.md`).
const DETAILED_BY_DEFAULT: &[&str] = &[
    "sight_frame",
    "perf_frame",
    "engine_info",
    "world_list",
    "world_query",
    "world_history",
    "play_state",
    "logic_status",
    "playtest_run",
    "playtest_report",
];

/// Longer than the engine may hold a call (startgate + the call's own 30 s).
const HTTP_TIMEOUT: Duration = Duration::from_secs(180);
const START_TIMEOUT: Duration = Duration::from_secs(60);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// An HTTP response from an engine's MCP endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub content_type: Option<String>,
    pub session: Option<String>,
    pub body: String,
}

/// Parses `http://127.0.0.1:<port><path>` into `(port, path_and_query)`.
pub fn parse_url(url: &str) -> Result<(u16, String), String> {
    let rest = url
        .strip_prefix("http://127.0.0.1:")
        .ok_or_else(|| format!("MCP client accepts http://127.0.0.1:<port>/... only: {url}"))?;
    let (port_str, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("invalid port in URL: {url}"))?;
    Ok((port, path.to_owned()))
}

pub fn url_for(port: u64) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// Decodes an HTTP `Transfer-Encoding: chunked` body.
fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        let end = raw[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "malformed chunked HTTP body: missing size CRLF".to_owned())?;
        let line = std::str::from_utf8(&raw[pos..pos + end])
            .map_err(|e| format!("malformed chunk size: {e}"))?;
        let hex = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16)
            .map_err(|_| format!("malformed chunk size '{hex}'"))?;
        pos += end + 2;
        if size == 0 {
            break;
        }
        if pos + size > raw.len() {
            return Err("malformed chunked HTTP body: truncated chunk".to_owned());
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

/// Parses a raw HTTP/1.1 response read to EOF.
fn parse_http_response(raw: &[u8]) -> Result<HttpReply, String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "incomplete HTTP response (no header terminator)".to_owned())?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let body_raw = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("malformed HTTP status line: {status_line}"))?;
    let mut content_type = None;
    let mut session = None;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "content-type" => content_type = Some(val.to_owned()),
            "mcp-session-id" => session = Some(val.to_owned()),
            "transfer-encoding" if val.to_ascii_lowercase().contains("chunked") => chunked = true,
            "content-length" => content_length = val.parse().ok(),
            _ => {}
        }
    }
    let body_bytes = if chunked {
        decode_chunked(body_raw)?
    } else if let Some(n) = content_length {
        body_raw[..n.min(body_raw.len())].to_vec()
    } else {
        body_raw.to_vec()
    };
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    Ok(HttpReply {
        status,
        content_type,
        session,
        body,
    })
}

/// Sends one HTTP/1.1 POST to an engine MCP endpoint (connect first, timeout after).
pub fn raw_post(
    url: &str,
    body: &str,
    session: Option<&str>,
    accept: &str,
) -> Result<HttpReply, String> {
    let (port, path) = parse_url(url)?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    // Connect without a timeout first (mirrors specula_mcp.Connection).
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("connect {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HTTP_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HTTP_TIMEOUT));
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: {accept}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(sid) = session {
        req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write {url}: {e}"))?;
    let _ = stream.flush();
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("read {url}: {e}"))?;
    parse_http_response(&buf)
}

/// Best-effort HTTP DELETE to close an MCP session so its agent name is released immediately.
pub fn raw_delete(url: &str, session: &str) {
    let Ok((port, path)) = parse_url(url) else {
        return;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect(addr) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let req = format!(
        "DELETE {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nMcp-Session-Id: {session}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_ok() {
        let mut sink = Vec::new();
        let _ = stream.read_to_end(&mut sink);
    }
}

/// Returns true once something answers HTTP on `127.0.0.1:port/mcp`.
pub fn server_up(port: u64) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port as u16));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut head = [0u8; 16];
    matches!(stream.read(&mut head), Ok(n) if n >= 4 && head.starts_with(b"HTTP"))
}

/// Extracts every JSON message carried by `data: ` lines in an SSE response.
pub fn sse_messages(text: &str) -> Result<Vec<Json>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                let msg = Json::parse(trimmed)
                    .map_err(|e| format!("bad SSE JSON '{trimmed}': {e}"))?;
                out.push(msg);
            }
        }
    }
    Ok(out)
}

/// Parses a POST reply body: empty (`Ok(None)`), plain JSON, or SSE stream (last message with an
/// `id`, else the last message).
pub fn reply_of(body: &str) -> Result<Option<Json>, String> {
    let trimmed = body.trim_start();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !(trimmed.starts_with("event:")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("id:")
        || trimmed.starts_with(':'))
    {
        return Json::parse(trimmed).map(Some).map_err(|e| {
            format!(
                "bad JSON reply ({e}): {}",
                trimmed.chars().take(300).collect::<String>()
            )
        });
    }
    let msgs = sse_messages(trimmed)?;
    if let Some(with_id) = msgs.iter().rev().find(|m| m.get("id").is_some()) {
        return Ok(Some(with_id.clone()));
    }
    Ok(msgs.into_iter().last())
}

/// Adds `"response_format": "detailed"` when `tool` defaults to concise answers and the caller
/// did not pick one.
pub fn detailed(tool: &str, args: Json) -> Json {
    if !DETAILED_BY_DEFAULT.contains(&tool) {
        return args;
    }
    match args {
        Json::Obj(mut pairs) => {
            if !pairs.iter().any(|(k, _)| k == "response_format") {
                pairs.push(("response_format".to_owned(), Json::Str("detailed".to_owned())));
            }
            Json::Obj(pairs)
        }
        other => other,
    }
}

/// Extracts the first `type == "text"` content entry from a `tools/call` result.
pub fn first_text(result: &Json) -> Option<&str> {
    result
        .get("content")
        .and_then(Json::as_array)?
        .iter()
        .find(|c| c.get("type").and_then(Json::as_str) == Some("text"))
        .and_then(|c| c.get("text"))
        .and_then(Json::as_str)
}

/// Parses the first text entry of a `tools/call` result as JSON.
pub fn body_json(result: &Json) -> Result<Json, String> {
    let text = first_text(result)
        .ok_or_else(|| format!("tool result has no text content: {}", super::short(result)))?;
    Json::parse(text).map_err(|e| format!("tool result text is not JSON ({e}): {text}"))
}

/// Minimal MCP session client over Streamable HTTP.
pub struct Mcp {
    url: String,
    session: Option<String>,
    next_id: u64,
    detailed: bool,
}

impl Mcp {
    /// Connects and completes `initialize` + `notifications/initialized`. Pass `tools: None` to
    /// omit `?tools=...` (connecting with the engine's default core scope).
    pub fn connect(
        url: &str,
        client_name: &str,
        detailed: bool,
        tools: Option<&str>,
    ) -> Result<Mcp, String> {
        let full_url = match tools {
            Some(t) if !url.contains('?') => format!("{url}?tools={t}"),
            _ => url.to_owned(),
        };
        let mut mcp = Mcp {
            url: full_url,
            session: None,
            next_id: 1,
            detailed,
        };
        let init = Json::obj([
            ("protocolVersion", Json::from("2025-11-25")),
            ("capabilities", Json::obj([] as [(&str, Json); 0])),
            (
                "clientInfo",
                Json::obj([
                    ("name", Json::from(client_name)),
                    ("version", Json::from("0")),
                ]),
            ),
        ]);
        mcp.request("initialize", init)?;
        let note = Json::obj([
            ("jsonrpc", Json::from("2.0")),
            ("method", Json::from("notifications/initialized")),
        ]);
        let _ = mcp.post(&note)?;
        Ok(mcp)
    }

    pub fn post(&mut self, msg: &Json) -> Result<Option<Json>, String> {
        let reply = raw_post(
            &self.url,
            &msg.to_string(),
            self.session.as_deref(),
            "application/json, text/event-stream",
        )?;
        if reply.status >= 400 {
            return Err(format!(
                "HTTP {} from {}: {}",
                reply.status,
                self.url,
                reply.body.chars().take(400).collect::<String>()
            ));
        }
        if self.session.is_none() {
            self.session = reply.session;
        }
        reply_of(&reply.body)
    }

    pub fn request(&mut self, method: &str, params: Json) -> Result<Json, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = Json::obj([
            ("jsonrpc", Json::from("2.0")),
            ("id", Json::Num(id as f64)),
            ("method", Json::from(method)),
            ("params", params),
        ]);
        let reply = self
            .post(&msg)?
            .ok_or_else(|| format!("{method}: empty HTTP reply"))?;
        if let Some(err) = reply.get("error") {
            return Err(format!("{method}: {err}"));
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| format!("{method}: reply missing result: {reply}"))
    }

    /// Calls `tool` and returns the raw MCP `result` object (without checking `isError`).
    pub fn raw_call(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let args = if self.detailed {
            detailed(tool, args)
        } else {
            args
        };
        let params = Json::obj([("name", Json::from(tool)), ("arguments", args)]);
        self.request("tools/call", params)
    }

    /// Calls `tool`, returning the raw MCP `result` object or `Err` when `isError` is true.
    pub fn call(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let result = self.raw_call(tool, args)?;
        if result.get("isError").and_then(Json::as_bool) == Some(true) {
            let msg = first_text(&result).unwrap_or("(no text)");
            return Err(format!("{tool}: {msg}"));
        }
        Ok(result)
    }

    /// Calls `tool` without failing on `isError`, returning `(is_error, parsed_json)`.
    pub fn call_json(&mut self, tool: &str, args: Json) -> Result<(bool, Json), String> {
        let result = self.raw_call(tool, args)?;
        let is_err = result.get("isError").and_then(Json::as_bool) == Some(true);
        let parsed = match body_json(&result) {
            Ok(j) => j,
            Err(_) => {
                let text = first_text(&result).unwrap_or("").to_owned();
                Json::obj([
                    ("error", Json::from("text")),
                    ("message", Json::from(text.as_str())),
                ])
            }
        };
        Ok((is_err, parsed))
    }

    /// Calls `tool` and parses its first text entry as JSON (failing if `isError`).
    pub fn json(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let result = self.call(tool, args)?;
        body_json(&result)
    }

    /// Calls `tool` expecting `isError`; returns the error JSON (or `{}` when unexpectedly accepted).
    pub fn refused(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let (is_err, parsed) = self.call_json(tool, args)?;
        if is_err {
            Ok(parsed)
        } else {
            Ok(Json::obj([] as [(&str, Json); 0]))
        }
    }

    pub fn frame(&mut self, args: Json) -> Result<Json, String> {
        self.json("sight_frame", args)
    }

    /// Calls `sight_frame` and returns `(png_bytes, packet_json)` from the inline content items.
    pub fn frame_bytes(&mut self, args: Json) -> Result<(Vec<u8>, Json), String> {
        let result = self.call("sight_frame", args)?;
        let content = result
            .get("content")
            .and_then(Json::as_array)
            .ok_or_else(|| "sight_frame result has no content array".to_owned())?;
        let b64 = content
            .iter()
            .find(|c| c.get("type").and_then(Json::as_str) == Some("image"))
            .and_then(|c| c.get("data"))
            .and_then(Json::as_str)
            .ok_or_else(|| "sight_frame result has no inline image".to_owned())?;
        let png = specula_core::base64::decode(b64)
            .map_err(|e| format!("sight_frame image base64: {e}"))?;
        let packet = body_json(&result)?;
        Ok((png, packet))
    }

    /// `agent_hello` with optional `token_file` persistence across engine restarts.
    pub fn hello(
        &mut self,
        name: &str,
        role: &str,
        token_file: Option<&Path>,
    ) -> Result<Json, String> {
        let token = token_file
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let mut pairs = vec![
            ("name", Json::from(name)),
            ("role", Json::from(role)),
        ];
        if let Some(tok) = &token {
            pairs.push(("resume_token", Json::from(tok.as_str())));
        }
        let reply = match self.json("agent_hello", Json::obj(pairs)) {
            Ok(r) => r,
            Err(e) if token.is_some() && e.contains("bad_resume_token") => self.json(
                "agent_hello",
                Json::obj([("name", Json::from(name)), ("role", Json::from(role))]),
            )?,
            Err(e) => return Err(e),
        };
        if let (Some(path), Some(tok)) = (
            token_file,
            reply.get("resume_token").and_then(Json::as_str),
        ) {
            let _ = std::fs::write(path, tok);
        }
        Ok(reply)
    }

    pub fn tools(&mut self) -> Result<Vec<String>, String> {
        let res = self.request("tools/list", Json::obj([] as [(&str, Json); 0]))?;
        Ok(res
            .get("tools")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("name").and_then(Json::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn close(&mut self) {
        if let Some(sid) = self.session.take() {
            raw_delete(&self.url, &sid);
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        self.close();
    }
}

/// An engine process started directly on its own port (stopped via Ctrl+Break / SIGINT on drop).
pub struct ProcEngine {
    child: Child,
    port: u64,
    log_path: PathBuf,
    stopped: bool,
    pub exit_code: Option<i32>,
    pub shutdown_log: String,
}

impl ProcEngine {
    pub fn start(
        exe: &Path,
        port: u64,
        log_path: &Path,
        args: &[&str],
        cwd: &Path,
    ) -> Result<ProcEngine, String> {
        if !exe.is_file() {
            return Err(format!("{} not found", exe.display()));
        }
        if server_up(port) {
            return Err(format!(
                "port {port} is already in use; stop whatever serves it or pick another"
            ));
        }
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let log_file = std::fs::File::create(log_path)
            .map_err(|e| format!("{}: {e}", log_path.display()))?;
        let cut = args.iter().position(|a| *a == "--").unwrap_or(args.len());
        let engine_args = &args[..cut];
        let mut cmd = Command::new(exe);
        cmd.args(["--port", &port.to_string()]);
        if !engine_args.contains(&"--settings") {
            cmd.args(["--settings", "off"]);
        }
        if !engine_args.contains(&"--no-activate") && !engine_args.contains(&"--headless") {
            cmd.arg("--no-activate");
        }
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log_file);
        #[cfg(windows)]
        {
            std::os::windows::process::CommandExt::creation_flags(
                &mut cmd,
                specula_sys::interrupt::NEW_GROUP,
            );
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn {}: {e}", exe.display()))?;
        let began = Instant::now();
        while !server_up(port) {
            if let Ok(Some(status)) = child.try_wait() {
                let text = std::fs::read_to_string(log_path).unwrap_or_default();
                return Err(format!(
                    "engine exited early ({status}):\n{}",
                    text.chars()
                        .rev()
                        .take(1000)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<String>()
                ));
            }
            if began.elapsed() > START_TIMEOUT {
                stop_tree(&mut child);
                return Err(format!(
                    "engine MCP server never came up on port {port} ({})",
                    log_path.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(ProcEngine {
            child,
            port,
            log_path: log_path.to_path_buf(),
            stopped: false,
            exit_code: None,
            shutdown_log: String::new(),
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn mcp(&self, client_name: &str) -> Result<Mcp, String> {
        Mcp::connect(&url_for(self.port), client_name, true, Some("all"))
    }

    /// Sends Ctrl+Break (Windows) / SIGINT (Unix) and waits for clean exit.
    pub fn stop(&mut self) -> Result<(Option<i32>, String), String> {
        if self.stopped {
            return Ok((self.exit_code, self.shutdown_log.clone()));
        }
        self.stopped = true;
        if matches!(self.child.try_wait(), Ok(None)) {
            let pid = self.child.id();
            let _ = specula_sys::interrupt::ask(pid);
            let began = Instant::now();
            loop {
                match self.child.try_wait() {
                    Ok(Some(status)) => {
                        self.exit_code = status.code();
                        break;
                    }
                    Ok(None) if began.elapsed() > STOP_TIMEOUT => {
                        stop_tree(&mut self.child);
                        self.exit_code = self.child.try_wait().ok().flatten().and_then(|s| s.code());
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break,
                }
            }
        } else {
            self.exit_code = self.child.try_wait().ok().flatten().and_then(|s| s.code());
        }
        self.shutdown_log = std::fs::read_to_string(&self.log_path).unwrap_or_default();
        Ok((self.exit_code, self.shutdown_log.clone()))
    }

    /// Reads `shut down (N validation errors)` from the last matching log line.
    pub fn validation_errors(log: &str) -> Option<u64> {
        for line in log.lines().rev() {
            if let Some(rest) = line.split("shut down (").nth(1) {
                return rest.split_whitespace().next()?.parse().ok();
            }
        }
        None
    }
}

impl Drop for ProcEngine {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Counts expectations and records failures while letting the rest of a check run.
pub struct Tally<'c> {
    pub cx: &'c mut Cx,
    pub fails: Vec<String>,
    pub tried: usize,
}

impl<'c> Tally<'c> {
    pub fn new(cx: &'c mut Cx) -> Tally<'c> {
        Tally {
            cx,
            fails: Vec::new(),
            tried: 0,
        }
    }

    pub fn check(&mut self, ok: bool, what: impl Into<String>) -> bool {
        let what = what.into();
        self.tried += 1;
        self.cx
            .say(format!("{} {what}", if ok { "ok  " } else { "FAIL" }));
        if !ok {
            self.fails.push(what);
        }
        ok
    }

    pub fn finish(self, summary: String) -> Result<String, String> {
        if self.fails.is_empty() {
            Ok(format!("{summary} ({} checks held)", self.tried))
        } else {
            Err(format!(
                "{} of {} check(s) failed: {}",
                self.fails.len(),
                self.tried,
                self.fails.join(" | ")
            ))
        }
    }
}

/// Path to `target/{debug,release}/<bin>(.exe)`.
pub fn exe_path(bin: &str, release: bool) -> PathBuf {
    let dir = if release { "release" } else { "debug" };
    let name = if cfg!(windows) {
        format!("{bin}.exe")
    } else {
        bin.to_owned()
    };
    target_dir().join(dir).join(name)
}

/// Recursively copies a directory tree (or single file).
pub fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
    }
}

/// Removes a directory tree without following symlinks or Windows directory junctions.
pub fn remove_tree(dir: &Path) -> Result<(), String> {
    if !dir.exists() && std::fs::symlink_metadata(dir).is_err() {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if meta.file_type().is_symlink() || is_reparse_dir(&meta) {
        return remove_link(dir);
    }
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let em = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if em.file_type().is_symlink() || is_reparse_dir(&em) {
            remove_link(&path)?;
        } else if em.is_dir() {
            remove_tree(&path)?;
        } else {
            std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    std::fs::remove_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

#[cfg(windows)]
fn is_reparse_dir(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_dir(_meta: &std::fs::Metadata) -> bool {
    false
}

fn remove_link(path: &Path) -> Result<(), String> {
    std::fs::remove_dir(path)
        .or_else(|_| std::fs::remove_file(path))
        .map_err(|e| format!("remove link {}: {e}", path.display()))
}

/// Restores a repository file byte-for-byte when dropped (even on early return or panic).
pub struct RestoreFile {
    path: PathBuf,
    original: Vec<u8>,
}

impl RestoreFile {
    pub fn snapshot(path: PathBuf) -> Result<RestoreFile, String> {
        let original = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(RestoreFile { path, original })
    }

    pub fn original(&self) -> &[u8] {
        &self.original
    }

    pub fn write(&self, bytes: &[u8]) -> Result<(), String> {
        std::fs::write(&self.path, bytes).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

impl Drop for RestoreFile {
    fn drop(&mut self) {
        let _ = std::fs::write(&self.path, &self.original);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_loopback_urls() {
        assert_eq!(
            parse_url("http://127.0.0.1:7671/mcp"),
            Ok((7671, "/mcp".to_owned()))
        );
        assert_eq!(
            parse_url("http://127.0.0.1:7671/mcp?tools=world,sight"),
            Ok((7671, "/mcp?tools=world,sight".to_owned()))
        );
        assert_eq!(
            parse_url("http://127.0.0.1:8000"),
            Ok((8000, "/".to_owned()))
        );
        assert!(parse_url("http://example.com:80/mcp").is_err());
        assert!(parse_url("http://127.0.0.1:notaport/mcp").is_err());
    }

    #[test]
    fn decodes_http_plain_and_chunked_replies() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: abc\r\nContent-Length: 10\r\n\r\n{\"ok\":true}";
        let r = parse_http_response(plain).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.content_type.as_deref(), Some("application/json"));
        assert_eq!(r.session.as_deref(), Some("abc"));
        assert_eq!(r.body, "{\"ok\":true");

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let r2 = parse_http_response(chunked).unwrap();
        assert_eq!(r2.body, "hello world");
    }

    #[test]
    fn parses_sse_and_json_rpc_replies() {
        assert_eq!(reply_of("   ").unwrap(), None);
        let j = reply_of(r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#)
            .unwrap()
            .unwrap();
        assert_eq!(j.get("id").and_then(Json::as_u64), Some(1));

        let sse = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\r\n\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"added\":[\"sight_frame\"]}}\r\n\r\n";
        let msgs = sse_messages(sse).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(
            msgs[0].get("method").and_then(Json::as_str),
            Some("notifications/tools/list_changed")
        );
        let pick = reply_of(sse).unwrap().unwrap();
        assert_eq!(pick.get("id").and_then(Json::as_u64), Some(2));
    }

    #[test]
    fn adds_detailed_response_format_only_where_appropriate() {
        let a = detailed("sight_frame", Json::obj([("width", Json::Num(320.0))]));
        assert_eq!(
            a.get("response_format").and_then(Json::as_str),
            Some("detailed")
        );
        let b = detailed(
            "sight_frame",
            Json::obj([("response_format", Json::from("concise"))]),
        );
        assert_eq!(
            b.get("response_format").and_then(Json::as_str),
            Some("concise")
        );
        let c = detailed("world_spawn", Json::obj([("shape", Json::from("cube"))]));
        assert!(c.get("response_format").is_none());
    }

    #[test]
    fn reads_validation_error_count_from_log() {
        assert_eq!(
            ProcEngine::validation_errors("starting\nshut down (0 validation errors)\n"),
            Some(0)
        );
        assert_eq!(
            ProcEngine::validation_errors("shut down (3 validation errors)"),
            Some(3)
        );
        assert_eq!(ProcEngine::validation_errors("crashed"), None);
    }
}
