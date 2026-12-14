#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Remote-session hygiene guard tests (M6 Part 9):
//! - Host-path scrubbing (`scrub_host_paths` and `scrub_json`) across Windows drive paths,
//!   mixed-slash paths, backslash & forward-slash UNC paths, Unix host roots, and configured
//!   project/temp roots while preserving relative asset paths, world entity paths, URLs, and
//!   opaque artifact handles (`art_<16-hex>`).
//! - `ArtifactRegistry` + `artifact_read` tool behavior: PNG & JSON payload round-trips,
//!   `art_<16-hex>` format, 64-handle / 32 MiB LRU ceilings, oversized refusal, and structured
//!   `not_found` errors for unknown/evicted handles.

use specula::remote_hygiene::{
    scrub_host_paths, scrub_json, ArtifactRegistry, MAX_ARTIFACTS, MAX_ARTIFACT_TOTAL_BYTES,
    MAX_BYTES_PER_OWNER, MAX_PER_OWNER, REDACTED_HOST_PATH,
};
use specula_core::{base64, Json};
use specula_protocol::{Content, Server, ServerConfig, SessionInfo, ToolDef, ToolHandler, ToolOutput};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn win_home(user: &str, tail: &str) -> String {
    format!("{}:\\{}\\{user}\\{tail}", "C", "Users")
}

fn unix_home(root: &str, user: &str, tail: &str) -> String {
    format!("/{root}/{user}/{tail}")
}

fn is_valid_artifact_handle(h: &str) -> bool {
    h.len() == 20
        && h.starts_with("art_")
        && h[4..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn scrubs_windows_unc_and_unix_host_paths_generically() {
    let win_user_path = win_home("alice", r"proj\captures\shot.png");
    let win_fwd_path = "d:/work/engine/assets/a.json";
    let win_mixed_path = r"C:\a/b\c.txt";
    let win_verbatim = r"\\?\C:\work\secret\world.json";
    let unc_back = r"\\fileserver\share\secret.txt";
    let unc_fwd = "//fileserver/share/secret.txt";
    let unix_home_path = unix_home("home", "alice", "proj/foo.rs");
    let mac_home_path = unix_home("Users", "bob", "Library/foo");
    let unix_tmp = "/tmp/specula-123/x";
    let unix_var = "/var/log/x";
    let unix_etc = "/etc/passwd";

    let hostile = format!(
        "io errors: {win_user_path}, {win_fwd_path}, {win_mixed_path}, {win_verbatim}, \
         {unc_back}, {unc_fwd}, {unix_home_path}, {mac_home_path}, {unix_tmp}, {unix_var}, \
         {unix_etc}; docs at https://example.com/status"
    );

    let scrubbed = scrub_host_paths(&hostile, &[]);
    for forbidden in [
        "alice",
        "bob",
        "proj",
        "work/engine",
        "fileserver",
        "secret.txt",
        "specula-123",
        "/var/log",
        "/etc/passwd",
        r"C:\a",
        r"\\?\",
    ] {
        assert!(
            !scrubbed.contains(forbidden),
            "host path fragment {forbidden:?} leaked in: {scrubbed}"
        );
    }
    assert_eq!(
        scrubbed.matches(REDACTED_HOST_PATH).count(),
        11,
        "every hostile path must be replaced with <host-path>: {scrubbed}"
    );
    assert!(
        scrubbed.contains("https://example.com/status"),
        "URL must not be mistreated as forward-slash UNC path: {scrubbed}"
    );
}

#[test]
fn scrubs_configured_roots_first_and_preserves_safe_paths_and_handles() {
    let custom_win_root = PathBuf::from(r"E:\StudioVault\SecretGame");
    let custom_unix_root = PathBuf::from("/workspace/private-studio");
    let temp_root = std::env::temp_dir().join("specula-hygiene-test-root");
    let roots = vec![custom_win_root.clone(), custom_unix_root.clone(), temp_root.clone()];

    let mixed_root_ref = format!(
        "failed loading {}\\assets\\x.json and e:/studiovault/secretgame/sub/y.png and \
         /workspace/private-studio/cache/z.bin and {}/tmp.png; \
         keep assets/models/wall.json, mods/extra.spak, /slab/stones/ward_01, \
         /arena/player, and art_0123456789abcdef",
        custom_win_root.display(),
        temp_root.display().to_string().replace('\\', "/"),
    );

    let scrubbed = scrub_host_paths(&mixed_root_ref, &roots);
    for forbidden in ["StudioVault", "SecretGame", "studiovault", "private-studio", "specula-hygiene-test-root"] {
        assert!(!scrubbed.contains(forbidden), "configured root fragment {forbidden:?} leaked: {scrubbed}");
    }
    for kept in [
        "assets/models/wall.json",
        "mods/extra.spak",
        "/slab/stones/ward_01",
        "/arena/player",
        "art_0123456789abcdef",
    ] {
        assert!(scrubbed.contains(kept), "safe token {kept:?} was wrongly scrubbed: {scrubbed}");
    }
}

#[test]
fn scrub_json_recursively_sanitizes_objects_and_arrays_preserving_safe_values() {
    let win_shot = win_home("alice", r"proj\captures\shot.png");
    let unix_src = unix_home("home", "alice", "proj/foo.rs");
    let roots = vec![PathBuf::from(r"C:\StudioRoot")];

    let mut payload = Json::obj([
        ("capture_file", Json::from(win_shot.as_str())),
        ("root_file", Json::from(r"C:\StudioRoot\worlds\main.json")),
        ("unc_back", Json::from(r"\\fileserver\share\secret.txt")),
        ("unc_fwd", Json::from("//fileserver/share/secret.txt")),
        ("asset", Json::from("assets/models/wall.json")),
        ("mod_pack", Json::from("mods/extra.spak")),
        ("entity", Json::from("/slab/stones/ward_01")),
        ("player", Json::from("/arena/player")),
        ("handle", Json::from("art_0123456789abcdef")),
        ("count", Json::from(42)),
        ("ok", Json::Bool(true)),
        ("nothing", Json::Null),
        (
            "nested",
            Json::arr([
                Json::obj([
                    ("err", Json::from(format!("open {unix_src}: denied"))),
                    ("etc", Json::from("/etc/passwd")),
                    ("rel", Json::from("assets/models/wall.json")),
                ]),
                Json::from("/var/log/x"),
                Json::from("/tmp/specula-123/x"),
            ]),
        ),
    ]);

    scrub_json(&mut payload, &roots);

    assert_eq!(payload.get("capture_file").and_then(Json::as_str), Some(REDACTED_HOST_PATH));
    assert_eq!(payload.get("root_file").and_then(Json::as_str), Some(REDACTED_HOST_PATH));
    assert_eq!(payload.get("unc_back").and_then(Json::as_str), Some(REDACTED_HOST_PATH));
    assert_eq!(payload.get("unc_fwd").and_then(Json::as_str), Some(REDACTED_HOST_PATH));
    assert_eq!(payload.get("asset").and_then(Json::as_str), Some("assets/models/wall.json"));
    assert_eq!(payload.get("mod_pack").and_then(Json::as_str), Some("mods/extra.spak"));
    assert_eq!(payload.get("entity").and_then(Json::as_str), Some("/slab/stones/ward_01"));
    assert_eq!(payload.get("player").and_then(Json::as_str), Some("/arena/player"));
    assert_eq!(payload.get("handle").and_then(Json::as_str), Some("art_0123456789abcdef"));
    assert_eq!(payload.get("count").and_then(Json::as_u64), Some(42));
    assert_eq!(payload.get("ok"), Some(&Json::Bool(true)));
    assert_eq!(payload.get("nothing"), Some(&Json::Null));

    let nested = payload.get("nested").and_then(Json::as_array).expect("nested array");
    let obj0 = &nested[0];
    assert_eq!(obj0.get("err").and_then(Json::as_str), Some("open <host-path> denied"));
    assert_eq!(obj0.get("etc").and_then(Json::as_str), Some(REDACTED_HOST_PATH));
    assert_eq!(obj0.get("rel").and_then(Json::as_str), Some("assets/models/wall.json"));
    assert_eq!(nested[1].as_str(), Some(REDACTED_HOST_PATH));
    assert_eq!(nested[2].as_str(), Some(REDACTED_HOST_PATH));
}

#[test]
fn artifact_registry_roundtrips_png_and_json_and_enforces_64_handle_and_32mib_ceilings() {
    assert_eq!(MAX_ARTIFACTS, 64);
    assert_eq!(MAX_ARTIFACT_TOTAL_BYTES, 32 * 1024 * 1024);

    // 1. PNG and JSON payloads return valid `art_<16-hex>` handles and round-trip intact.
    let reg = ArtifactRegistry::new();
    let png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
    let json_bytes = br#"{"entity":"/slab/stones/ward_01","asset":"assets/models/wall.json"}"#.to_vec();

    let h_png = reg.put("image/png", "sight_frame", png_bytes.clone()).expect("put png");
    let h_json = reg.put("application/json", "export_meta", json_bytes.clone()).expect("put json");
    assert!(is_valid_artifact_handle(&h_png), "bad png handle: {h_png}");
    assert!(is_valid_artifact_handle(&h_json), "bad json handle: {h_json}");
    assert_ne!(h_png, h_json);

    let got_png = reg.get(&h_png).expect("get png");
    assert_eq!(got_png.mime_type, "image/png");
    assert_eq!(got_png.label, "sight_frame");
    assert_eq!(got_png.data, png_bytes);

    let got_json = reg.get(&h_json).expect("get json");
    assert_eq!(got_json.mime_type, "application/json");
    assert_eq!(got_json.label, "export_meta");
    assert_eq!(got_json.data, json_bytes);
    assert!(reg.get("art_0000000000000000").is_none());

    // 2. Per-owner 16-handle cap + global 64-handle LRU ceiling across 4 tenants.
    assert_eq!(MAX_PER_OWNER, 16);
    assert_eq!(MAX_BYTES_PER_OWNER, 8 * 1024 * 1024);
    let reg_count = ArtifactRegistry::new();
    let mut handles = Vec::with_capacity(MAX_ARTIFACTS);
    for i in 0..MAX_ARTIFACTS {
        let owner = format!("token:tenant_{}", i / MAX_PER_OWNER);
        handles.push((
            owner.clone(),
            reg_count
                .put_for(&owner, "application/json", format!("item_{i}"), vec![i as u8; 16])
                .expect("put_for"),
        ));
    }
    assert_eq!(reg_count.len(), MAX_ARTIFACTS);
    // Cross-tenant access returns None!
    assert!(reg_count.get_for("token:tenant_1", &handles[0].1).is_none());
    // Touch handles[0] so handles[1] becomes the least recently used entry globally.
    assert!(reg_count.get_for(&handles[0].0, &handles[0].1).is_some());
    // Putting under a 5th tenant pushes total past 64 -> evicts global LRU (handles[1]).
    let h_extra = reg_count
        .put_for("token:tenant_4", "application/json", "overflow", vec![0xFF; 16])
        .expect("put 65th");
    assert_eq!(reg_count.len(), MAX_ARTIFACTS);
    assert!(reg_count.get_for(&handles[1].0, &handles[1].1).is_none(), "LRU entry must be evicted past 64 handles");
    assert!(reg_count.get_for(&handles[0].0, &handles[0].1).is_some(), "recently touched entry must survive");
    assert!(reg_count.get_for("token:tenant_4", &h_extra).is_some());

    // 3. Per-owner 8 MiB cap + global 32 MiB byte ceiling across 4 tenants + refusal of single > 8 MiB.
    let reg_bytes = ArtifactRegistry::new();
    let chunk_8m = MAX_BYTES_PER_OWNER;
    let b0 = reg_bytes.put_for("token:b0", "image/png", "big0", vec![0x11; chunk_8m]).expect("8 MiB #0");
    let b1 = reg_bytes.put_for("token:b1", "image/png", "big1", vec![0x22; chunk_8m]).expect("8 MiB #1");
    let b2 = reg_bytes.put_for("token:b2", "image/png", "big2", vec![0x33; chunk_8m]).expect("8 MiB #2");
    let b3 = reg_bytes.put_for("token:b3", "image/png", "big3", vec![0x44; chunk_8m]).expect("8 MiB #3");
    assert_eq!(reg_bytes.total_bytes(), MAX_ARTIFACT_TOTAL_BYTES);
    // Adding 1 MiB for a 5th tenant pushes past 32 MiB -> evicts oldest 8 MiB entry (b0).
    let b4 = reg_bytes.put_for("token:b4", "image/png", "big4", vec![0x55; 1024 * 1024]).expect("1 MiB");
    assert!(reg_bytes.total_bytes() <= MAX_ARTIFACT_TOTAL_BYTES);
    assert!(reg_bytes.get_for("token:b0", &b0).is_none(), "oldest chunk must be evicted to stay <= 32 MiB");
    assert!(reg_bytes.get_for("token:b1", &b1).is_some() && reg_bytes.get_for("token:b2", &b2).is_some() && reg_bytes.get_for("token:b3", &b3).is_some() && reg_bytes.get_for("token:b4", &b4).is_some());

    // Single artifact exceeding per-owner / global ceiling is refused outright.
    let oversized = reg_bytes.put_for("token:b5", "application/octet-stream", "too_big", vec![0u8; MAX_BYTES_PER_OWNER + 1]);
    assert!(oversized.is_err(), "payload exceeding 8 MiB per-owner cap must be refused");
}

#[test]
fn scrubs_file_uris_spaces_in_paths_and_json_object_keys() {
    let user_with_space = win_home("Alice Smith", r"My Project\captures\shot.png");
    let roots = vec![PathBuf::from(win_home("Alice Smith", "My Project"))];
    let file_uri_win = format!("file:///{}", user_with_space.replace('\\', "/"));
    let file_uri_unix = format!("FILE://{}", unix_home("home", "alice", ".ssh/id_ed25519"));
    let upper_users = unix_home("USERS", "bob", "key");
    let mixed = format!(
        "{file_uri_win} and {file_uri_unix} and {user_with_space} and {upper_users} and /Library/Caches/x and /nix/store/123-pkg; keep /slab/stones/ward_01"
    );
    let scrubbed = scrub_host_paths(&mixed, &roots);
    assert!(!scrubbed.contains("file://") && !scrubbed.contains("FILE://"), "{scrubbed}");
    assert!(!scrubbed.contains("Alice") && !scrubbed.contains("Smith"), "{scrubbed}");
    assert!(!scrubbed.contains("alice") && !scrubbed.contains("bob"), "{scrubbed}");
    assert!(!scrubbed.contains("/Library/") && !scrubbed.contains("/nix/"), "{scrubbed}");
    assert!(scrubbed.contains("/slab/stones/ward_01"), "{scrubbed}");

    // JSON object keys AND string values are both scrubbed.
    let mut obj = Json::obj([
        (user_with_space.as_str(), Json::from(file_uri_unix.as_str())),
        ("/courtyard/gate", Json::from("assets/models/gate.json")),
    ]);
    scrub_json(&mut obj, &roots);
    let s = obj.to_string();
    assert!(!s.contains("Alice") && !s.contains("Smith") && !s.contains("file://") && !s.contains("FILE://"), "{s}");
    assert!(s.contains("/courtyard/gate") && s.contains("assets/models/gate.json"), "{s}");
}

/// Minimal MCP `ToolHandler` exposing `artifact_read` over `ArtifactRegistry` + remote path scrubbing.
struct ArtifactTestHandler {
    artifacts: ArtifactRegistry,
    roots: Vec<PathBuf>,
}

impl ToolHandler for ArtifactTestHandler {
    fn tools(&self) -> Vec<ToolDef> {
        vec![ToolDef {
            name: "artifact_read".into(),
            description: "Read an opaque remote artifact by handle".into(),
            input_schema: Json::obj([("type", Json::from("object"))]),
        }]
    }

    fn call(&self, _session: &SessionInfo, name: &str, arguments: &Json) -> ToolOutput {
        if name != "artifact_read" {
            return ToolOutput::error(Json::obj([("error", Json::from("unknown_tool"))]).to_string());
        }
        let Some(handle) = arguments.get("handle").and_then(Json::as_str) else {
            return ToolOutput::error(Json::obj([("error", Json::from("invalid_argument"))]).to_string());
        };
        if !handle.starts_with("art_") || handle.len() > 64 {
            let mut err = Json::obj([
                ("error", Json::from("invalid_argument")),
                ("message", Json::from("handle must start with art_")),
            ]);
            scrub_json(&mut err, &self.roots);
            return ToolOutput::error(err.to_string());
        }
        let Some(art) = self.artifacts.get(handle) else {
            let mut err = Json::obj([
                ("error", Json::from("not_found")),
                ("message", Json::from("unknown or evicted artifact handle")),
                ("handle", Json::from(handle)),
            ]);
            scrub_json(&mut err, &self.roots);
            return ToolOutput::error(err.to_string());
        };
        let b64 = base64::encode(&art.data);
        if art.mime_type.starts_with("image/") {
            let mut meta = Json::obj([
                ("handle", Json::from(art.handle.as_str())),
                ("mime_type", Json::from(art.mime_type.as_str())),
                ("label", Json::from(art.label.as_str())),
                ("bytes", Json::from(art.data.len())),
            ]);
            scrub_json(&mut meta, &self.roots);
            ToolOutput {
                content: vec![
                    Content::Image { mime_type: art.mime_type, data_base64: b64 },
                    Content::Text(meta.to_string()),
                ],
                is_error: false,
            }
        } else {
            let mut body = Json::obj([
                ("handle", Json::from(art.handle.as_str())),
                ("mime_type", Json::from(art.mime_type.as_str())),
                ("label", Json::from(art.label.as_str())),
                ("bytes", Json::from(art.data.len())),
                ("data_base64", Json::from(b64)),
            ]);
            scrub_json(&mut body, &self.roots);
            ToolOutput::text(body.to_string())
        }
    }
}

fn post_mcp(addr: SocketAddr, sid: Option<&str>, body: &str) -> (u16, Option<String>, Json) {
    let mut stream = TcpStream::connect(addr).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(s) = sid {
        req.push_str(&format!("Mcp-Session-Id: {s}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    stream.write_all(body.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    let status: u16 = status_line.split(' ').nth(1).unwrap().parse().unwrap();
    let mut resp_sid = None;
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("mcp-session-id") {
                resp_sid = Some(v.trim().to_owned());
            } else if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap();
            }
        }
    }
    let mut buf = vec![0u8; content_len];
    reader.read_exact(&mut buf).unwrap();
    let json = Json::parse(std::str::from_utf8(&buf).unwrap()).unwrap();
    (status, resp_sid, json)
}

#[test]
fn artifact_read_tool_serves_png_json_and_structured_not_found_over_mcp() {
    let artifacts = ArtifactRegistry::new();
    let png_payload = b"\x89PNG\r\n\x1a\nTESTPNG".to_vec();
    let json_payload = br#"{"world":"/slab/stones/ward_01"}"#.to_vec();
    let png_handle = artifacts.put("image/png", "sight_frame", png_payload.clone()).unwrap();
    let json_handle = artifacts.put("application/json", "report", json_payload.clone()).unwrap();

    let server = Server::start(
        ServerConfig { bind: "127.0.0.1:0".into(), ..Default::default() },
        Arc::new(ArtifactTestHandler {
            artifacts,
            roots: vec![PathBuf::from(r"C:\StudioRoot")],
        }),
    )
    .expect("start server");
    let addr = server.local_addr();

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"hygiene","version":"1"}}}"#;
    let (st, sid, _) = post_mcp(addr, None, init);
    assert_eq!(st, 200);
    let sid = sid.expect("session id");

    // 1. Read PNG artifact.
    let call_png = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"artifact_read","arguments":{{"handle":"{png_handle}"}}}}}}"#
    );
    let (st, _, resp) = post_mcp(addr, Some(&sid), &call_png);
    assert_eq!(st, 200);
    let result = resp.get("result").expect("result");
    assert_eq!(result.get("isError"), Some(&Json::Bool(false)));
    let content = result.get("content").and_then(Json::as_array).expect("content");
    assert_eq!(content[0].get("type").and_then(Json::as_str), Some("image"));
    assert_eq!(content[0].get("mimeType").and_then(Json::as_str), Some("image/png"));
    assert_eq!(
        content[0].get("data").and_then(Json::as_str),
        Some(base64::encode(&png_payload).as_str())
    );

    // 2. Read JSON artifact.
    let call_json = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"artifact_read","arguments":{{"handle":"{json_handle}"}}}}}}"#
    );
    let (st, _, resp) = post_mcp(addr, Some(&sid), &call_json);
    assert_eq!(st, 200);
    let text = resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(Json::as_array)
        .and_then(|c| c.first())
        .and_then(|item| item.get("text"))
        .and_then(Json::as_str)
        .unwrap();
    let parsed = Json::parse(text).unwrap();
    assert_eq!(parsed.get("mime_type").and_then(Json::as_str), Some("application/json"));
    let decoded = base64::decode(parsed.get("data_base64").and_then(Json::as_str).unwrap()).unwrap();
    assert_eq!(decoded, json_payload);

    // 3. Unknown handle returns structured `not_found` tool error.
    let call_missing = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"artifact_read","arguments":{"handle":"art_0000000000000000"}}}"#;
    let (st, _, resp) = post_mcp(addr, Some(&sid), call_missing);
    assert_eq!(st, 200);
    let res = resp.get("result").expect("result");
    assert_eq!(res.get("isError"), Some(&Json::Bool(true)));
    let err_text = res
        .get("content")
        .and_then(Json::as_array)
        .and_then(|c| c.first())
        .and_then(|item| item.get("text"))
        .and_then(Json::as_str)
        .unwrap();
    let err_json = Json::parse(err_text).unwrap();
    assert_eq!(err_json.get("error").and_then(Json::as_str), Some("not_found"));
    assert_eq!(err_json.get("handle").and_then(Json::as_str), Some("art_0000000000000000"));

    server.shutdown();
}

/// Adversarial Review Round #2 R2-H3 regression: multi-byte UTF-8 before a configured root or
/// `file:///` URI must never panic on UTF-8 char-boundary slicing in `scrub_host_paths`.
#[test]
fn r2_h3_multibyte_utf8_before_file_uri_and_root_never_panics() {
    let roots = vec![PathBuf::from(r"C:\Proj")];
    let raw = "éaéééC:\\Proj\\a.txt";
    assert_eq!(scrub_host_paths(raw, &roots), format!("éaééé{REDACTED_HOST_PATH}"));

    let uri = "éaéééfile:///C:\\Proj\\a.txt";
    assert_eq!(scrub_host_paths(uri, &roots), format!("éaééé{REDACTED_HOST_PATH}"));
}

/// Adversarial Review Round #2 R2-C4 regression: `attach_remote_artifacts` must NEVER ingest
/// `packet_path` from non-capture tools (e.g. `world_query`), from unset `captures_dir`, or from
/// paths outside `captures_dir` / UNC paths — while still ingesting valid capture packets inside
/// `captures_dir`.
#[test]
fn r2_c4_packet_path_ingestion_restricted_to_capture_tools_inside_captures_dir() {
    let base = std::env::temp_dir().join(format!("specula-r2c4-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let captures_dir = base.join("captures");
    let secret_dir = base.join("secrets");
    std::fs::create_dir_all(&captures_dir).unwrap();
    std::fs::create_dir_all(&secret_dir).unwrap();

    let secret_file = secret_dir.join("tokens.json");
    std::fs::write(&secret_file, r#"{"secret":"do-not-read"}"#).unwrap();
    let capture_pkt = captures_dir.join("frame_00001.json");
    std::fs::write(&capture_pkt, r#"{"schema":1,"subjects":[{"path":"/courtyard/a"}]}"#).unwrap();

    let mut session = SessionInfo { id: "r2c4-sess".into(), ..Default::default() };
    session.auth.remote = true;
    session.auth.token_id = Some("tok-r2c4".into());

    let output_text = |out: &ToolOutput| -> String {
        out.content
            .iter()
            .find_map(|c| match c {
                Content::Text(t) => Some(t.clone()),
                Content::Image { .. } => None,
            })
            .unwrap_or_default()
    };

    // 1. Tools without captures_dir configured NEVER reads packet_path from disk, even on sight_frame.
    let (tools_no_dir, _rx0) = specula::Tools::new_detached(Vec::new());
    let payload_in_cap = Json::obj([("packet_path", Json::from(capture_pkt.display().to_string()))]).to_string();
    let (out0, bytes0) = tools_no_dir.attach_remote_artifacts(&session, "sight_frame", ToolOutput::text(payload_in_cap.clone()));
    assert_eq!(bytes0, 0);
    assert_eq!(tools_no_dir.artifacts().len(), 0);
    assert!(!output_text(&out0).contains("packet_artifact_handle"));

    // 2. Tools WITH captures_dir configured:
    let (tools, _rx) = specula::Tools::new_detached(Vec::new());
    let tools = tools.with_captures_dir(captures_dir.clone()).with_scrub_roots(vec![base.clone()]);

    // 2a. Non-capture tool (`world_query`) returning `packet_path` pointing at secret OR capture file is NEVER ingested.
    let payload_secret = Json::obj([("packet_path", Json::from(secret_file.display().to_string()))]).to_string();
    let (out_wq, bytes_wq) = tools.attach_remote_artifacts(&session, "world_query", ToolOutput::text(payload_secret.clone()));
    assert_eq!(bytes_wq, 0);
    assert_eq!(tools.artifacts().len(), 0);
    assert!(!output_text(&out_wq).contains("packet_artifact_handle"));

    let (out_wq2, bytes_wq2) = tools.attach_remote_artifacts(&session, "world_query", ToolOutput::text(payload_in_cap.clone()));
    assert_eq!(bytes_wq2, 0);
    assert_eq!(tools.artifacts().len(), 0);
    assert!(!output_text(&out_wq2).contains("packet_artifact_handle"));

    // 2b. Capture tool (`sight_frame`) returning `packet_path` OUTSIDE captures_dir or UNC is refused.
    let (out_esc, bytes_esc) = tools.attach_remote_artifacts(&session, "sight_frame", ToolOutput::text(payload_secret));
    assert_eq!(bytes_esc, 0);
    assert_eq!(tools.artifacts().len(), 0);
    assert!(!output_text(&out_esc).contains("packet_artifact_handle"));

    let payload_unc = Json::obj([("packet_path", Json::from(r"\\attacker-smb\share\leak.json"))]).to_string();
    let (out_unc, bytes_unc) = tools.attach_remote_artifacts(&session, "sight_frame", ToolOutput::text(payload_unc));
    assert_eq!(bytes_unc, 0);
    assert_eq!(tools.artifacts().len(), 0);
    assert!(!output_text(&out_unc).contains("packet_artifact_handle"));

    // 2c. Capture tool (`sight_frame`) returning a real packet INSIDE captures_dir IS ingested safely.
    let (out_ok, bytes_ok) = tools.attach_remote_artifacts(&session, "sight_frame", ToolOutput::text(payload_in_cap));
    assert!(bytes_ok > 0);
    assert_eq!(tools.artifacts().len(), 1);
    let j_ok = Json::parse(&output_text(&out_ok)).unwrap();
    let handle = j_ok.get("packet_artifact_handle").and_then(Json::as_str).expect("packet handle");
    assert!(is_valid_artifact_handle(handle));

    let _ = std::fs::remove_dir_all(&base);
}
