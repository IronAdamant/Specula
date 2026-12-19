//! `specula-mod-host`: isolated out-of-process worker executable for opt-in native Specula code
//! mods (M6 Part 9).
//!
//! Launched by [`specula_logic::sandbox::OsProcessSandboxHost`] inside a Windows AppContainer or
//! Restricted Token + Low Integrity Level + JobObject sandbox. Communicates exclusively over
//! length-prefixed binary IPC frames on `stdin` and `stdout` (zero console printing).

#![forbid(unsafe_code)]

use specula_logic::abi::status;
use specula_logic::loader::{self, Handler, ModuleCode};
use specula_logic::sandbox::ipc::{
    decode_call, encode_init_err, encode_outcome, read_frame, write_frame, FrameError, TAG_BOOT,
    TAG_CALL, TAG_HOST_ERR, TAG_HOST_OK, TAG_INIT_ERR, TAG_OUTCOME, TAG_READY, TAG_REQUEST,
    TAG_SHUTDOWN,
};
use specula_logic::sandbox::{DEFAULT_MAX_REQUESTS, MAX_FRAME_BYTES};
use specula_logic::Value;
use std::io::{stdin, stdout, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

enum Mode {
    Module {
        path: PathBuf,
        crc32: u32,
        sha256: Option<String>,
    },
    #[cfg(debug_assertions)]
    Test {
        kind: String,
        arg: Option<String>,
    },
}

fn parse_hex_u32(raw: &str) -> Result<u32, String> {
    let trimmed = raw
        .trim()
        .strip_prefix("0x")
        .or_else(|| raw.trim().strip_prefix("0X"))
        .unwrap_or(raw.trim());
    u32::from_str_radix(trimmed, 16).map_err(|_| format!("invalid hex CRC-32 {raw:?}"))
}

fn parse_args() -> Result<Mode, String> {
    let mut it = std::env::args().skip(1);
    let mut module_path: Option<PathBuf> = None;
    let mut crc32: Option<u32> = None;
    let mut sha256: Option<String> = None;
    #[cfg(debug_assertions)]
    let mut test_mode: Option<(String, Option<String>)> = None;

    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--module" => {
                let val = it.next().ok_or_else(|| "--module requires a path".to_owned())?;
                module_path = Some(PathBuf::from(val));
            }
            "--crc32" => {
                let val = it.next().ok_or_else(|| "--crc32 requires a hex value".to_owned())?;
                crc32 = Some(parse_hex_u32(&val)?);
            }
            "--sha256" => {
                let val = it.next().ok_or_else(|| "--sha256 requires a hex digest".to_owned())?;
                sha256 = Some(val);
            }
            #[cfg(debug_assertions)]
            "--test-mode" => {
                let kind = it.next().ok_or_else(|| "--test-mode requires a mode name".to_owned())?;
                let arg = it.next();
                test_mode = Some((kind, arg));
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }

    #[cfg(debug_assertions)]
    if let Some((kind, arg)) = test_mode {
        return Ok(Mode::Test { kind, arg });
    }

    let path = module_path.ok_or_else(|| "missing required --module PATH".to_owned())?;
    let crc = crc32.ok_or_else(|| "missing required --crc32 HEX".to_owned())?;
    Ok(Mode::Module {
        path,
        crc32: crc,
        sha256,
    })
}

struct IpcHandler<'a, R: Read, W: Write> {
    reader: &'a mut R,
    writer: &'a mut W,
    broken: bool,
}

impl<R: Read, W: Write> Handler for IpcHandler<'_, R, W> {
    fn request(&mut self, req: &Value) -> Result<Value, Value> {
        if self.broken {
            return Err(loader::error("ipc_closed", "host IPC channel closed"));
        }
        let bytes = if req.is_null() { Vec::new() } else { req.encode() };
        if write_frame(self.writer, TAG_REQUEST, &bytes).is_err() {
            self.broken = true;
            return Err(loader::error("ipc_closed", "failed sending request to host"));
        }
        match read_frame(self.reader, MAX_FRAME_BYTES) {
            Ok(frame) if frame.tag == TAG_HOST_OK => {
                if frame.payload.is_empty() {
                    Ok(Value::Null)
                } else {
                    Value::decode(&frame.payload).map_err(|e| loader::error("bad_answer", &e.to_string()))
                }
            }
            Ok(frame) if frame.tag == TAG_HOST_ERR => {
                if frame.payload.is_empty() {
                    Err(loader::error("host_error", "empty host error"))
                } else {
                    Err(Value::decode(&frame.payload)
                        .unwrap_or_else(|e| loader::error("bad_answer", &e.to_string())))
                }
            }
            _ => {
                self.broken = true;
                Err(loader::error("ipc_closed", "host closed IPC channel while answering request"))
            }
        }
    }
}

fn send_outcome<W: Write>(w: &mut W, st: u32, requests: u64, reply: &Value) -> bool {
    let bytes = if reply.is_null() { Vec::new() } else { reply.encode() };
    let payload = encode_outcome(st, requests, &bytes);
    write_frame(w, TAG_OUTCOME, &payload).is_ok()
}

fn serve_module<R: Read, W: Write>(code: &ModuleCode, reader: &mut R, writer: &mut W) -> ExitCode {
    if write_frame(writer, TAG_READY, &[]).is_err() {
        return ExitCode::from(1);
    }
    loop {
        let frame = match read_frame(reader, MAX_FRAME_BYTES) {
            Ok(f) => f,
            Err(FrameError::Eof) => return ExitCode::SUCCESS,
            Err(_) => return ExitCode::from(3),
        };
        match frame.tag {
            TAG_SHUTDOWN => return ExitCode::SUCCESS,
            TAG_CALL => {
                let Some((entry, input_bytes)) = decode_call(&frame.payload) else {
                    if !send_outcome(
                        writer,
                        status::BAD_INPUT,
                        0,
                        &loader::error("bad_input", "truncated TAG_CALL payload"),
                    ) {
                        return ExitCode::from(3);
                    }
                    continue;
                };
                let input = if input_bytes.is_empty() {
                    Value::Null
                } else {
                    match Value::decode(input_bytes) {
                        Ok(v) => v,
                        Err(e) => {
                            if !send_outcome(
                                writer,
                                status::BAD_INPUT,
                                0,
                                &loader::error("bad_input", &e.to_string()),
                            ) {
                                return ExitCode::from(3);
                            }
                            continue;
                        }
                    }
                };
                let mut handler = IpcHandler {
                    reader,
                    writer,
                    broken: false,
                };
                let outcome = code.call(entry, &input, &mut handler, DEFAULT_MAX_REQUESTS);
                if handler.broken || !send_outcome(writer, outcome.status, outcome.requests, &outcome.reply) {
                    return ExitCode::from(3);
                }
            }
            _ => return ExitCode::from(3),
        }
    }
}

#[cfg(debug_assertions)]
fn serve_test_mode<R: Read, W: Write>(kind: &str, arg: Option<&str>, reader: &mut R, writer: &mut W) -> ExitCode {
    if kind == "exit_before_ready" {
        // TAG_BOOT was already emitted at the top of main(); exit before TAG_READY so tests can
        // verify the host NEVER downgrades from AppContainer to RestrictedLowIl after TAG_BOOT.
        return ExitCode::from(4);
    }
    if write_frame(writer, TAG_READY, &[]).is_err() {
        return ExitCode::from(1);
    }
    if kind == "stall_stdin" {
        // Deliberately stop draining stdin so a >4 KiB TAG_CALL fills the Windows pipe buffer;
        // host must time out via async IPC writer, terminate the JobObject, and quarantine cleanly.
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    loop {
        let frame = match read_frame(reader, MAX_FRAME_BYTES) {
            Ok(f) => f,
            Err(FrameError::Eof) => return ExitCode::SUCCESS,
            Err(_) => return ExitCode::from(3),
        };
        if frame.tag == TAG_SHUTDOWN {
            return ExitCode::SUCCESS;
        }
        if frame.tag != TAG_CALL {
            return ExitCode::from(3);
        }
        let Some((entry, input_bytes)) = decode_call(&frame.payload) else {
            return ExitCode::from(3);
        };
        let input = if input_bytes.is_empty() {
            Value::Null
        } else {
            Value::decode(input_bytes).unwrap_or(Value::Null)
        };

        match kind {
            "echo" => {
                if entry == specula_logic::abi::entry::DESCRIBE {
                    let info = Value::map().with("name", "test_echo").with("version", "1");
                    if !send_outcome(writer, status::OK, 0, &info) {
                        return ExitCode::from(3);
                    }
                } else if let Some(req) = input.get("ask_host") {
                    let mut h = IpcHandler {
                        reader,
                        writer,
                        broken: false,
                    };
                    let (ok, ans) = match h.request(req) {
                        Ok(v) => (true, v),
                        Err(e) => (false, e),
                    };
                    if h.broken {
                        return ExitCode::from(3);
                    }
                    let reply = Value::map()
                        .with("host_ok", ok)
                        .with("host_reply", ans)
                        .with("echo", input);
                    if !send_outcome(writer, status::OK, 1, &reply) {
                        return ExitCode::from(3);
                    }
                } else {
                    let reply = Value::map()
                        .with("entry", i64::from(entry))
                        .with("input", input);
                    if !send_outcome(writer, status::OK, 0, &reply) {
                        return ExitCode::from(3);
                    }
                }
            }
            "hang" => loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
            },
            "flood_hang" => {
                // Blast >= 16 IPC frames onto stdout without waiting for host responses so the
                // parent's sync_channel(8) fills completely and blocks the reader thread before
                // the call times out / kills the worker (regression test for C2 deadlock).
                let req = Value::map().with("op", "echo_req").with("value", 1i64).encode();
                for _ in 0..16 {
                    if write_frame(writer, TAG_REQUEST, &req).is_err() {
                        return ExitCode::from(3);
                    }
                }
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            }
            "big_reply" => {
                // Reply with a Value whose encoded byte length is EXACTLY loader::MAX_REPLY_BYTES
                // (256 KiB) so TAG_OUTCOME payload is 256 KiB + 12 bytes (regression test for H5).
                let overhead = Value::Str(String::new()).encode().len();
                let payload = Value::Str("A".repeat(loader::MAX_REPLY_BYTES - overhead));
                if !send_outcome(writer, status::OK, 0, &payload) {
                    return ExitCode::from(3);
                }
            }
            "spam_requests" => {
                // Spam more than DEFAULT_MAX_REQUESTS host requests while swallowing errors, then
                // try to return status::OK (regression test for H1 quarantine enforcement).
                let mut h = IpcHandler {
                    reader,
                    writer,
                    broken: false,
                };
                let req = Value::map().with("op", "echo_req").with("value", 1i64);
                for _ in 0..=DEFAULT_MAX_REQUESTS.saturating_add(5) {
                    let _ = h.request(&req);
                    if h.broken {
                        return ExitCode::from(3);
                    }
                }
                if !send_outcome(writer, status::OK, DEFAULT_MAX_REQUESTS + 5, &Value::Null) {
                    return ExitCode::from(3);
                }
            }
            "corrupt_reply" => {
                // Send TAG_OUTCOME claiming status::OK with undecodable reply bytes (MEDIUM-1).
                let payload = encode_outcome(status::OK, 999_999, &[0xFF, 0xFF, 0xFF]);
                if write_frame(writer, TAG_OUTCOME, &payload).is_err() {
                    return ExitCode::from(3);
                }
            }
            "spoof_reqs" => {
                // Send TAG_OUTCOME with a spoofed worker request count (999_999) despite making 0
                // host requests; host must report authoritative host_requests == 0 (MEDIUM-1).
                if !send_outcome(writer, status::OK, 999_999, &Value::Null) {
                    return ExitCode::from(3);
                }
            }
            "crash" => {
                std::process::abort();
            }
            "oom" => {
                let mut chunks: Vec<Vec<u8>> = Vec::new();
                loop {
                    let mut buf = vec![0u8; 4 << 20];
                    for page in buf.chunks_mut(4096) {
                        page[0] = 0xAA;
                    }
                    chunks.push(buf);
                }
            }
            "spawn_escape" => {
                let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
                let cmd = PathBuf::from(root).join("System32").join("cmd.exe");
                let cfg = specula_sys::sandbox::SandboxConfig {
                    memory_bytes: 32 << 20,
                    max_processes: 1,
                    ui_restrictions: true,
                    require_appcontainer: false,
                    prefer_restricted_token: true,
                    profile_name: "Specula.ModHost.Escape".to_owned(),
                };
                match specula_sys::sandbox::SandboxedChild::spawn(
                    &cmd,
                    &["/C".to_owned(), "echo".to_owned(), "escaped".to_owned()],
                    None,
                    &cfg,
                ) {
                    Ok(mut child) => {
                        let _ = child.kill();
                        let reply = Value::map().with("escaped", true);
                        if !send_outcome(writer, status::OK, 0, &reply) {
                            return ExitCode::from(3);
                        }
                    }
                    Err(e) => {
                        let mut reply = Value::map()
                            .with("escaped", false)
                            .with("code", e.code)
                            .with("message", e.message);
                        if let Some(code) = e.os_code {
                            reply.insert("os_code", i64::from(code));
                        }
                        if !send_outcome(writer, status::ERROR, 0, &reply) {
                            return ExitCode::from(3);
                        }
                    }
                }
            }
            "write_escape" => {
                let target = PathBuf::from(arg.unwrap_or(""));
                match specula_logic::disk::write(
                    specula_logic::disk::Kind::Modules,
                    &target,
                    b"escaped_from_sandbox",
                    false,
                ) {
                    Ok(()) => {
                        let reply = Value::map().with("escaped", true);
                        if !send_outcome(writer, status::OK, 0, &reply) {
                            return ExitCode::from(3);
                        }
                    }
                    Err(e) => {
                        let mut reply = Value::map()
                            .with("escaped", false)
                            .with("code", "blocked")
                            .with("message", e.to_string());
                        if let Some(code) = e.raw_os_error() {
                            reply.insert("os_code", i64::from(code));
                        }
                        if !send_outcome(writer, status::ERROR, 0, &reply) {
                            return ExitCode::from(3);
                        }
                    }
                }
            }
            other => {
                let _ = write_frame(
                    writer,
                    TAG_INIT_ERR,
                    &encode_init_err("bad_args", &format!("unknown test mode {other:?}")),
                );
                return ExitCode::from(2);
            }
        }
    }
}

fn main() -> ExitCode {
    // Prevent Windows Error Reporting from holding stdout pipes open when a hostile mod faults.
    specula_sys::process::suppress_crash_dialogs();
    let stdin_handle = stdin();
    let stdout_handle = stdout();
    let mut reader = BufReader::new(stdin_handle.lock());
    let mut writer = BufWriter::new(stdout_handle.lock());

    // Emit TAG_BOOT immediately BEFORE parsing args or touching any untrusted mod DLL so the host
    // knows the OS launched this worker cleanly under its chosen isolation tier (AppContainer vs
    // RestrictedLowIl) and will NEVER downgrade if an untrusted DLL later exits/aborts.
    if write_frame(&mut writer, TAG_BOOT, &[]).is_err() {
        return ExitCode::from(1);
    }

    let mode = match parse_args() {
        Ok(m) => m,
        Err(msg) => {
            let _ = write_frame(&mut writer, TAG_INIT_ERR, &encode_init_err("bad_args", &msg));
            return ExitCode::from(2);
        }
    };

    match mode {
        Mode::Module { path, crc32, sha256 } => {
            match ModuleCode::open_verified_pre_staged(&path, crc32, sha256.as_deref()) {
                Ok(code) => serve_module(&code, &mut reader, &mut writer),
                Err(e) => {
                    let _ = write_frame(
                        &mut writer,
                        TAG_INIT_ERR,
                        &encode_init_err(e.code, &e.message),
                    );
                    ExitCode::from(2)
                }
            }
        }
        #[cfg(debug_assertions)]
        Mode::Test { kind, arg } => serve_test_mode(&kind, arg.as_deref(), &mut reader, &mut writer),
    }
}
