//! Unified dual-backend module sandbox (`SandboxHost`) for Specula (M6 Part 9):
//!
//! - [`InProcessSandbox`]: trusted first-party / sealed shipped modules linked or verified in-process.
//! - [`WasmSandboxHost`]: **default sandbox for untrusted code mods** via `specula-wasm`
//!   (deterministic, `#![forbid(unsafe_code)]`, strict fuel metering, linear memory page ceiling,
//!   reply size ceiling, and strict two-import allowlist across every OS).
//! - [`OsProcessSandboxHost`]: opt-in out-of-process OS sandbox for native `.dll` code mods,
//!   launching `specula-mod-host` inside [`specula_sys::sandbox::SandboxedChild`] (Windows
//!   AppContainer or Restricted Token + Low Integrity Level + JobObject enforcing memory,
//!   active-process, UI restrictions, and kill-on-close) over framed binary stdin/stdout IPC with
//!   strict call-timeout kill and quarantine.
//!
//! Zero `unsafe` code lives in this module.

use crate::disk::{self, Kind as DiskKind};
use crate::loader::{self, CallOutcome, Handler, ModuleCode};
use specula_sdk::abi::status;
use specula_sdk::Value;
use specula_sys::sandbox::{IsolationLevel, SandboxConfig, SandboxedChild};
use specula_wasm::{WasmConfig, WasmHandler, WasmModule, PAGE_SIZE};
use std::fmt;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Default maximum host requests accepted during a single sandboxed module call.
pub const DEFAULT_MAX_REQUESTS: u64 = 10_000;

/// Maximum binary IPC frame payload accepted between host and `specula-mod-host`
/// (`loader::MAX_REPLY_BYTES` = 256 KiB value payload plus 64 bytes of framing headroom for
/// `TAG_CALL` / `TAG_OUTCOME` headers).
pub const MAX_FRAME_BYTES: usize = loader::MAX_REPLY_BYTES + 64;

/// Minimum timeout applied to the one-time `specula-mod-host` startup handshake so heavy parallel
/// test runs never spuriously time out process creation while per-call timeouts stay tight.
const STARTUP_HANDSHAKE_FLOOR: Duration = Duration::from_secs(10);

/// Execution backend backing a [`SandboxHost`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxBackend {
    /// Trusted in-process native module (`ModuleCode`).
    InProcess,
    /// Portable deterministic WebAssembly sandbox (`specula-wasm`, default for untrusted mods).
    Wasm,
    /// Out-of-process OS sandbox (`specula-mod-host` under `SandboxedChild`).
    OsProcess,
}

impl SandboxBackend {
    /// Canonical lowercase label for logs, JSON, and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            SandboxBackend::InProcess => "in_process",
            SandboxBackend::Wasm => "wasm",
            SandboxBackend::OsProcess => "os_process",
        }
    }
}

impl fmt::Display for SandboxBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resource and isolation limits enforced by a [`SandboxHost`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Maximum WebAssembly execution fuel per call (`WasmSandboxHost`).
    pub fuel: u64,
    /// Memory ceiling in bytes (WASM linear memory page cap and OS JobObject committed ceiling).
    pub max_memory_bytes: usize,
    /// Maximum active processes in the OS JobObject (`1` blocks child spawning).
    pub max_processes: u32,
    /// Apply `JobObjectBasicUIRestrictions` (clipboard, desktop, display, external USER handles).
    pub ui_restrictions: bool,
    /// Maximum wall-clock duration allowed for a single out-of-process call before kill + quarantine.
    pub call_timeout: Duration,
    /// Maximum serialized reply payload accepted from a module (bytes).
    pub max_reply_bytes: usize,
    /// When `true`, fail closed if Windows AppContainer cannot be applied.
    pub require_appcontainer: bool,
    /// When `true`, skip AppContainer and launch directly with Restricted Token + Low Integrity.
    pub prefer_restricted_token: bool,
}

impl Default for SandboxLimits {
    fn default() -> SandboxLimits {
        SandboxLimits {
            fuel: 50_000_000,
            max_memory_bytes: 64 << 20,
            max_processes: 1,
            ui_restrictions: true,
            call_timeout: Duration::from_millis(250),
            max_reply_bytes: loader::MAX_REPLY_BYTES,
            require_appcontainer: true,
            prefer_restricted_token: false,
        }
    }
}

/// Structured, machine-readable error returned by [`SandboxHost`] creation or invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxError {
    /// Machine-readable cause (`timeout`, `crashed`, `quarantined`, `protocol_error`,
    /// `missing_host`, `unsupported`, `tampered`, `load_failed`, `abi_mismatch`, ...).
    pub code: &'static str,
    pub message: String,
    pub os_code: Option<u32>,
}

impl SandboxError {
    pub fn new(code: &'static str, message: impl Into<String>) -> SandboxError {
        SandboxError {
            code,
            message: message.into(),
            os_code: None,
        }
    }

    pub fn with_os_code(code: &'static str, message: impl Into<String>, os_code: Option<u32>) -> SandboxError {
        SandboxError {
            code,
            message: message.into(),
            os_code,
        }
    }
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(c) = self.os_code {
            write!(f, " (OS code {c:#x})")?;
        }
        Ok(())
    }
}

impl std::error::Error for SandboxError {}

/// Uniform execution interface implemented by every module backend.
pub trait SandboxHost: Send {
    /// Which execution backend backs this host.
    fn backend(&self) -> SandboxBackend;

    /// Concrete OS/VM isolation tier (`"in_process"`, `"wasm32"`, `"appcontainer"`,
    /// `"restricted_low_il"`, or `"unsupported"`).
    fn isolation_label(&self) -> &'static str;

    /// Invokes SDK `entry` with `input`, routing guest host requests through `handler`.
    fn call(&mut self, entry: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError>;

    /// `true` once the host has been fault-isolated (killed/disabled) and will refuse future calls.
    fn is_quarantined(&self) -> bool;
}

/// Framed binary IPC wire format shared between [`OsProcessSandboxHost`] and `specula-mod-host`.
#[doc(hidden)]
pub mod ipc {
    use super::MAX_FRAME_BYTES;
    use std::io::{self, Read, Write};

    /// Host -> Child: `[entry: u32 LE][input_value_bytes]`.
    pub const TAG_CALL: u8 = 1;
    /// Child -> Host: `[request_value_bytes]`.
    pub const TAG_REQUEST: u8 = 2;
    /// Host -> Child: `[answer_value_bytes]`.
    pub const TAG_HOST_OK: u8 = 3;
    /// Host -> Child: `[error_value_bytes]`.
    pub const TAG_HOST_ERR: u8 = 4;
    /// Host -> Child: empty payload requesting clean worker exit.
    pub const TAG_SHUTDOWN: u8 = 5;
    /// Child -> Host: `[status: u32 LE][requests: u64 LE][reply_value_bytes]`.
    pub const TAG_OUTCOME: u8 = 6;
    /// Child -> Host: empty payload signalling module verified & loaded successfully.
    pub const TAG_READY: u8 = 7;
    /// Child -> Host: `[code_len: u32 LE][code_utf8][message_utf8]` when module init failed.
    pub const TAG_INIT_ERR: u8 = 8;
    /// Child -> Host: empty payload emitted immediately on worker startup before parsing args or
    /// touching any untrusted module binary, proving the OS launched the worker under this tier.
    pub const TAG_BOOT: u8 = 9;

    /// One framed binary IPC packet: `[tag: u8][len: u32 LE][payload: len bytes]`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Frame {
        pub tag: u8,
        pub payload: Vec<u8>,
    }

    /// Why reading a frame failed.
    #[derive(Debug)]
    pub enum FrameError {
        Eof,
        TooLarge { len: usize, max: usize },
        Io(io::Error),
    }

    /// Writes one length-prefixed binary frame and flushes `w`.
    pub fn write_frame<W: Write>(w: &mut W, tag: u8, payload: &[u8]) -> io::Result<()> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("IPC frame payload {} bytes exceeds limit {MAX_FRAME_BYTES}", payload.len()),
            ));
        }
        let mut header = [0u8; 5];
        header[0] = tag;
        header[1..5].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        w.write_all(&header)?;
        if !payload.is_empty() {
            w.write_all(payload)?;
        }
        w.flush()
    }

    fn read_exact_retry<R: Read>(r: &mut R, mut buf: &mut [u8]) -> Result<(), FrameError> {
        while !buf.is_empty() {
            match r.read(buf) {
                Ok(0) => return Err(FrameError::Eof),
                Ok(n) => buf = &mut buf[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof || e.kind() == io::ErrorKind::BrokenPipe => {
                    return Err(FrameError::Eof);
                }
                Err(e) => return Err(FrameError::Io(e)),
            }
        }
        Ok(())
    }

    /// Reads one length-prefixed binary frame, enforcing `max_len`.
    pub fn read_frame<R: Read>(r: &mut R, max_len: usize) -> Result<Frame, FrameError> {
        let mut first = [0u8; 1];
        read_exact_retry(r, &mut first)?;
        let mut len_buf = [0u8; 4];
        read_exact_retry(r, &mut len_buf)?;
        let len = u32::from_le_bytes(len_buf) as usize;
        if len > max_len {
            return Err(FrameError::TooLarge { len, max: max_len });
        }
        let mut payload = vec![0u8; len];
        if len > 0 {
            read_exact_retry(r, &mut payload)?;
        }
        Ok(Frame { tag: first[0], payload })
    }

    /// Encodes `TAG_CALL` payload: `[entry: u32 LE][input_value_bytes]`.
    pub fn encode_call(entry: u32, input_bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + input_bytes.len());
        out.extend_from_slice(&entry.to_le_bytes());
        out.extend_from_slice(input_bytes);
        out
    }

    /// Decodes `TAG_CALL` payload into `(entry, input_value_bytes)`.
    pub fn decode_call(payload: &[u8]) -> Option<(u32, &[u8])> {
        if payload.len() < 4 {
            return None;
        }
        let entry = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
        Some((entry, &payload[4..]))
    }

    /// Encodes `TAG_OUTCOME` payload: `[status: u32 LE][requests: u64 LE][reply_value_bytes]`.
    pub fn encode_outcome(status_code: u32, requests: u64, reply_bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + reply_bytes.len());
        out.extend_from_slice(&status_code.to_le_bytes());
        out.extend_from_slice(&requests.to_le_bytes());
        out.extend_from_slice(reply_bytes);
        out
    }

    /// Decodes `TAG_OUTCOME` payload into `(status, requests, reply_value_bytes)`.
    pub fn decode_outcome(payload: &[u8]) -> Option<(u32, u64, &[u8])> {
        if payload.len() < 12 {
            return None;
        }
        let st = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let reqs = u64::from_le_bytes([
            payload[4], payload[5], payload[6], payload[7], payload[8], payload[9], payload[10], payload[11],
        ]);
        Some((st, reqs, &payload[12..]))
    }

    /// Encodes `TAG_INIT_ERR` payload: `[code_len: u32 LE][code_utf8][message_utf8]`.
    pub fn encode_init_err(code: &str, message: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + code.len() + message.len());
        out.extend_from_slice(&(code.len() as u32).to_le_bytes());
        out.extend_from_slice(code.as_bytes());
        out.extend_from_slice(message.as_bytes());
        out
    }

    /// Decodes `TAG_INIT_ERR` payload into `(code, message)`.
    pub fn decode_init_err(payload: &[u8]) -> Option<(String, String)> {
        if payload.len() < 4 {
            return None;
        }
        let code_len = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        let code_end = 4usize.checked_add(code_len)?;
        if code_end > payload.len() {
            return None;
        }
        let code = String::from_utf8_lossy(&payload[4..code_end]).into_owned();
        let message = String::from_utf8_lossy(&payload[code_end..]).into_owned();
        Some((code, message))
    }
}

// ---------------------------------------------------------------------------
// 1. InProcessSandbox (trusted first-party / shipped sealed modules)
// ---------------------------------------------------------------------------

/// Wraps a trusted [`ModuleCode`] in the unified [`SandboxHost`] interface.
#[derive(Debug)]
pub struct InProcessSandbox {
    code: ModuleCode,
    max_requests: u64,
    quarantined: bool,
}

impl InProcessSandbox {
    pub fn new(code: ModuleCode) -> InProcessSandbox {
        InProcessSandbox {
            code,
            max_requests: DEFAULT_MAX_REQUESTS,
            quarantined: false,
        }
    }

    pub fn with_max_requests(code: ModuleCode, max_requests: u64) -> InProcessSandbox {
        InProcessSandbox {
            code,
            max_requests,
            quarantined: false,
        }
    }

    pub fn code(&self) -> &ModuleCode {
        &self.code
    }

    pub fn quarantine(&mut self) {
        self.quarantined = true;
    }
}

impl SandboxHost for InProcessSandbox {
    fn backend(&self) -> SandboxBackend {
        SandboxBackend::InProcess
    }

    fn isolation_label(&self) -> &'static str {
        "in_process"
    }

    fn call(&mut self, entry: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError> {
        if self.quarantined {
            return Err(SandboxError::new("quarantined", "in-process module host is quarantined"));
        }
        Ok(self.code.call(entry, input, handler, self.max_requests))
    }

    fn is_quarantined(&self) -> bool {
        self.quarantined
    }
}

// ---------------------------------------------------------------------------
// 2. WasmSandboxHost (DEFAULT for untrusted downloaded code mods)
// ---------------------------------------------------------------------------

struct WasmHandlerBridge<'a> {
    handler: &'a mut dyn Handler,
    requests: u64,
    max_requests: u64,
}

impl WasmHandler for WasmHandlerBridge<'_> {
    fn request(&mut self, req: &Value) -> Result<Value, Value> {
        self.requests = self.requests.saturating_add(1);
        if self.requests > self.max_requests {
            return Err(loader::error(
                "too_many_requests",
                &format!("wasm module exceeded {} requests in one call", self.max_requests),
            ));
        }
        match specula_core::trace::catch_unwind(AssertUnwindSafe(|| self.handler.request(req))) {
            Ok(res) => res,
            Err(_) => Err(loader::error(
                "engine_panic",
                "the engine failed answering this request (an engine bug)",
            )),
        }
    }
}

/// Portable, deterministic, fuel-metered WebAssembly sandbox wrapping [`specula_wasm::WasmModule`].
pub struct WasmSandboxHost {
    module: WasmModule,
    limits: SandboxLimits,
    max_requests: u64,
    quarantined: bool,
    last_fuel_used: u64,
}

impl fmt::Debug for WasmSandboxHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WasmSandboxHost")
            .field("build_hash", &self.module.build_hash())
            .field("bytes_len", &self.module.bytes_len())
            .field("quarantined", &self.quarantined)
            .finish()
    }
}

impl WasmSandboxHost {
    /// Loads, validates, and instantiates a `.wasm` code mod under `limits`.
    pub fn from_bytes(bytes: &[u8], limits: SandboxLimits) -> Result<WasmSandboxHost, SandboxError> {
        let max_memory_pages = (limits.max_memory_bytes / PAGE_SIZE).clamp(1, 256) as u32;
        let cfg = WasmConfig {
            max_memory_pages,
            max_call_depth: 256,
            max_reply_bytes: limits.max_reply_bytes.min(loader::MAX_REPLY_BYTES),
            default_fuel: limits.fuel,
            max_requests: DEFAULT_MAX_REQUESTS,
        };
        let module = WasmModule::load(bytes, cfg).map_err(|e| SandboxError::new(e.code, e.to_string()))?;
        Ok(WasmSandboxHost {
            module,
            limits,
            max_requests: DEFAULT_MAX_REQUESTS,
            quarantined: false,
            last_fuel_used: 0,
        })
    }

    pub fn build_hash(&self) -> u64 {
        self.module.build_hash()
    }

    pub fn bytes_len(&self) -> u64 {
        self.module.bytes_len()
    }

    pub fn limits(&self) -> SandboxLimits {
        self.limits
    }

    pub fn last_fuel_used(&self) -> u64 {
        self.last_fuel_used
    }

    pub fn reset(&mut self) -> Result<(), SandboxError> {
        self.module
            .reset()
            .map_err(|e| SandboxError::new(e.code, e.to_string()))
    }

    pub fn quarantine(&mut self) {
        self.quarantined = true;
    }
}

impl SandboxHost for WasmSandboxHost {
    fn backend(&self) -> SandboxBackend {
        SandboxBackend::Wasm
    }

    fn isolation_label(&self) -> &'static str {
        "wasm32"
    }

    fn call(&mut self, entry: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError> {
        if self.quarantined {
            return Err(SandboxError::new("quarantined", "wasm sandbox host is quarantined"));
        }
        let fp_before = specula_sys::fpenv::check_and_restore();
        let mut bridge = WasmHandlerBridge {
            handler,
            requests: 0,
            max_requests: self.max_requests,
        };
        let out = self.module.call(entry, input, &mut bridge, Some(self.limits.fuel));
        let fp_changed = specula_sys::fpenv::check_and_restore();
        self.last_fuel_used = out.fuel_used;
        if let Some(trap) = out.trap {
            self.quarantined = true;
            let code = match &trap {
                specula_wasm::Trap::OutOfFuel => "out_of_fuel",
                specula_wasm::Trap::HostError(m) if m == "too_many_requests" => "too_many_requests",
                specula_wasm::Trap::HostError(m) if m == "request_too_large" => "request_too_large",
                _ => "trap",
            };
            let msg = out
                .reply
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| trap.to_string());
            return Err(SandboxError::new(code, msg));
        }
        Ok(CallOutcome {
            status: out.status,
            reply: out.reply,
            requests: out.requests,
            fp_changed,
            fp_before,
        })
    }

    fn is_quarantined(&self) -> bool {
        self.quarantined
    }
}

// ---------------------------------------------------------------------------
// 3. OsProcessSandboxHost (Windows AppContainer / Restricted Low-IL + JobObject)
// ---------------------------------------------------------------------------

static STAGED_SEQ: AtomicU64 = AtomicU64::new(0);

/// Locates the `specula-mod-host` worker executable beside `current_exe()`, falling back to the
/// Cargo target profile directory when running from Cargo's `deps/` or `build/<pkg>/<hash>/out/`
/// test output layouts.
pub fn locate_mod_host_exe() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "specula-mod-host.exe"
    } else {
        "specula-mod-host"
    };
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let beside = dir.join(bin_name);
    if beside.is_file() {
        return Some(beside);
    }
    if dir.file_name().and_then(|n| n.to_str()) == Some("deps") {
        let parent_bin = dir.parent()?.join(bin_name);
        if parent_bin.is_file() {
            return Some(parent_bin);
        }
    }
    if dir.file_name().and_then(|n| n.to_str()) == Some("out") {
        // Cargo's new build-dir layout places unit-test binaries in
        // `<target>/<profile>/build/<pkg>/<hash>/out/<test>.exe` while binaries live in
        // `<target>/<profile>/<bin>.exe`.
        let mut anc = dir.parent();
        for _ in 0..4 {
            let Some(p) = anc else { break };
            if p.file_name().and_then(|n| n.to_str()) == Some("build") {
                if let Some(profile_dir) = p.parent() {
                    let cand = profile_dir.join(bin_name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
                break;
            }
            anc = p.parent();
        }
    }
    None
}

type WriteRequest = (u8, Vec<u8>, mpsc::SyncSender<Result<(), String>>);

/// Out-of-process OS-sandboxed host running `specula-mod-host` under [`SandboxedChild`].
///
/// Any timeout, crash, OOM kill, or IPC protocol violation immediately terminates the entire OS
/// `JobObject` and permanently quarantines this host so the engine/player survives untouched.
pub struct OsProcessSandboxHost {
    child: SandboxedChild,
    write_tx: Option<mpsc::SyncSender<WriteRequest>>,
    writer: Option<JoinHandle<()>>,
    writer_done: Option<Receiver<()>>,
    rx: Option<Receiver<Result<ipc::Frame, ipc::FrameError>>>,
    reader: Option<JoinHandle<()>>,
    reader_done: Option<Receiver<()>>,
    limits: SandboxLimits,
    max_requests: u64,
    quarantined: bool,
    staged_file: Option<PathBuf>,
}

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn random_hex_16() -> Result<String, SandboxError> {
    let bytes = match specula_sys::random::bytes::<16>() {
        Ok(b) => b,
        Err(e) if e.code == "unsupported" => {
            // Deterministic fallback only on platforms without an OS CSPRNG yet.
            let seq = STAGED_SEQ.fetch_add(1, Ordering::Relaxed);
            let mut out = [0u8; 16];
            out[..4].copy_from_slice(&std::process::id().to_le_bytes());
            out[4..12].copy_from_slice(&seq.to_le_bytes());
            out
        }
        Err(e) => {
            return Err(SandboxError::with_os_code(
                "stage_failed",
                format!("OS CSPRNG unavailable for native mod staging: {}", e.message),
                e.os_code,
            ));
        }
    };
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(32);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    Ok(s)
}

impl fmt::Debug for OsProcessSandboxHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsProcessSandboxHost")
            .field("pid", &self.child.pid())
            .field("isolation", &self.child.isolation())
            .field("quarantined", &self.quarantined)
            .finish()
    }
}

fn sanitize_mod_stem(id: &str) -> String {
    let mut out = String::with_capacity(id.len().min(48));
    for ch in id.chars().take(48) {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("mod");
    }
    out
}

fn map_init_code(raw: &str) -> &'static str {
    match raw {
        "missing" => "missing",
        "tampered" => "tampered",
        "hash_unavailable" => "hash_unavailable",
        "hash_failed" => "hash_failed",
        "load_failed" => "load_failed",
        "no_entry" => "no_entry",
        "bad_table" => "bad_table",
        "abi_mismatch" => "abi_mismatch",
        "unsupported" => "unsupported",
        "bad_args" => "bad_args",
        _ => "init_failed",
    }
}

impl OsProcessSandboxHost {
    /// Spawns `specula-mod-host` (discovered via [`locate_mod_host_exe`]) for the verified native
    /// module library at `module_path`.
    pub fn spawn(
        module_path: &Path,
        expected_crc32: u32,
        expected_sha256: Option<&str>,
        limits: SandboxLimits,
    ) -> Result<OsProcessSandboxHost, SandboxError> {
        let host_exe = locate_mod_host_exe().ok_or_else(|| {
            SandboxError::new(
                "missing_host",
                "cannot locate specula-mod-host executable beside the running binary",
            )
        })?;
        Self::spawn_with_exe(&host_exe, module_path, expected_crc32, expected_sha256, limits)
    }

    /// Spawns a specific `host_exe` (`specula-mod-host`) for the verified native module library at
    /// `module_path`.
    pub fn spawn_with_exe(
        host_exe: &Path,
        module_path: &Path,
        expected_crc32: u32,
        expected_sha256: Option<&str>,
        limits: SandboxLimits,
    ) -> Result<OsProcessSandboxHost, SandboxError> {
        grant_sandbox_path_acls(module_path, limits);
        let mut args = vec![
            "--module".to_owned(),
            module_path.to_string_lossy().into_owned(),
            "--crc32".to_owned(),
            format!("{expected_crc32:08x}"),
        ];
        if let Some(sha) = expected_sha256 {
            args.push("--sha256".to_owned());
            args.push(sha.to_owned());
        }
        Self::spawn_args(host_exe, &args, limits, None)
    }

    /// Verifies native module `bytes` (optional SHA-256 + IEEE CRC-32), writes a temporary staged
    /// file through `specula_logic::disk` inside `staging_dir`, spawns `specula-mod-host` under OS
    /// sandbox isolation, and removes the staged file automatically on drop.
    pub fn spawn_from_bytes(
        mod_id: &str,
        bytes: &[u8],
        expected_sha256: Option<&str>,
        staging_dir: &Path,
        limits: SandboxLimits,
    ) -> Result<OsProcessSandboxHost, SandboxError> {
        let crc = specula_core::checksum::crc32(bytes);
        let computed_sha = verify_module_sha256(mod_id, expected_sha256, specula_sys::digest::sha256(bytes))?;

        let host_exe = locate_mod_host_exe().ok_or_else(|| {
            SandboxError::new(
                "missing_host",
                "cannot locate specula-mod-host executable beside the running binary",
            )
        })?;

        if let Ok(meta) = std::fs::symlink_metadata(staging_dir) {
            if is_reparse_or_symlink(&meta) || !meta.is_dir() {
                return Err(SandboxError::new(
                    "stage_failed",
                    format!("staging root {} must be a real directory (not a symlink/reparse point)", staging_dir.display()),
                ));
            }
        }
        disk::make_dir(DiskKind::Modules, staging_dir).map_err(|e| {
            SandboxError::new(
                "stage_failed",
                format!("cannot create native mod staging folder {}: {e}", staging_dir.display()),
            )
        })?;
        grant_sandbox_path_acls(staging_dir, limits);
        let seq = STAGED_SEQ.fetch_add(1, Ordering::Relaxed);
        let rand_hex = random_hex_16()?;
        let ext = if cfg!(windows) { "dll" } else { "so" };
        let staged = staging_dir.join(format!(
            "{}-{}-{seq}-{rand_hex}.{ext}",
            sanitize_mod_stem(mod_id),
            std::process::id()
        ));
        match std::fs::symlink_metadata(&staged) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(SandboxError::new(
                    "stage_failed",
                    format!("refusing to overwrite existing staged module {}", staged.display()),
                ));
            }
        }
        disk::write(DiskKind::Modules, &staged, bytes, false).map_err(|e| {
            SandboxError::new(
                "stage_failed",
                format!("cannot stage native mod {}: {e}", staged.display()),
            )
        })?;
        let staged_meta = std::fs::symlink_metadata(&staged).map_err(|e| {
            let _ = disk::remove_file(DiskKind::Modules, &staged);
            SandboxError::new(
                "stage_failed",
                format!("cannot verify staged native mod {}: {e}", staged.display()),
            )
        })?;
        if is_reparse_or_symlink(&staged_meta) || !staged_meta.is_file() {
            let _ = disk::remove_file(DiskKind::Modules, &staged);
            return Err(SandboxError::new(
                "stage_failed",
                format!("staged native mod {} is not a regular file", staged.display()),
            ));
        }
        grant_sandbox_path_acls(&staged, limits);

        let mut args = vec![
            "--module".to_owned(),
            staged.to_string_lossy().into_owned(),
            "--crc32".to_owned(),
            format!("{crc:08x}"),
        ];
        if let Some(sha) = &computed_sha {
            args.push("--sha256".to_owned());
            args.push(sha.clone());
        }

        match Self::spawn_args(&host_exe, &args, limits, Some(staged.clone())) {
            Ok(host) => Ok(host),
            Err(err) => {
                let _ = disk::remove_file(DiskKind::Modules, &staged);
                Err(err)
            }
        }
    }

    /// Spawns `specula-mod-host` in a deterministic debug-only `--test-mode` for sandbox escape
    /// and fault-isolation tests.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn spawn_test_mode(
        host_exe: &Path,
        mode: &str,
        arg: Option<&str>,
        limits: SandboxLimits,
    ) -> Result<OsProcessSandboxHost, SandboxError> {
        let mut args = vec!["--test-mode".to_owned(), mode.to_owned()];
        if let Some(extra) = arg {
            args.push(extra.to_owned());
        }
        Self::spawn_args(host_exe, &args, limits, None)
    }

    fn spawn_args(
        host_exe: &Path,
        args: &[String],
        limits: SandboxLimits,
        staged_file: Option<PathBuf>,
    ) -> Result<OsProcessSandboxHost, SandboxError> {
        match Self::spawn_once(host_exe, args, limits, limits.prefer_restricted_token, staged_file.clone()) {
            Ok(host) => Ok(host),
            Err((_err, retry_restricted))
                if retry_restricted && !limits.require_appcontainer && !limits.prefer_restricted_token =>
            {
                Self::spawn_once(host_exe, args, limits, true, staged_file).map_err(|(e, _)| e)
            }
            Err((err, _)) => Err(err),
        }
    }

    fn spawn_once(
        host_exe: &Path,
        args: &[String],
        limits: SandboxLimits,
        prefer_restricted_token: bool,
        staged_file: Option<PathBuf>,
    ) -> Result<OsProcessSandboxHost, (SandboxError, bool)> {
        if !prefer_restricted_token {
            let _ = specula_sys::sandbox::grant_appcontainer_rx(host_exe);
        } else {
            let _ = specula_sys::sandbox::grant_restricted_rx(host_exe);
        }
        let cfg = SandboxConfig {
            memory_bytes: limits.max_memory_bytes,
            max_processes: limits.max_processes,
            ui_restrictions: limits.ui_restrictions,
            require_appcontainer: limits.require_appcontainer && !prefer_restricted_token,
            prefer_restricted_token,
            profile_name: "Specula.ModHost".to_owned(),
        };
        let mut child = SandboxedChild::spawn(host_exe, args, None, &cfg)
            .map_err(|e| (SandboxError::with_os_code(e.code, e.message, e.os_code), false))?;

        let stdin = child.take_stdin().ok_or_else(|| {
            (SandboxError::new("pipe_failed", "sandboxed child missing stdin pipe"), false)
        })?;
        let mut stdout = child.take_stdout().ok_or_else(|| {
            (SandboxError::new("pipe_failed", "sandboxed child missing stdout pipe"), false)
        })?;
        // Close parent's read end of stderr immediately so unexpected stderr output can never fill
        // a pipe buffer and deadlock the child.
        drop(child.take_stderr());

        let (write_tx, write_rx) = mpsc::sync_channel::<WriteRequest>(1);
        let (writer_done_tx, writer_done_rx) = mpsc::sync_channel::<()>(0);
        let writer = std::thread::Builder::new()
            .name("specula-mod-ipc-w".to_owned())
            .spawn(move || {
                let _done = writer_done_tx;
                let mut stdin = stdin;
                while let Ok((tag, payload, ack)) = write_rx.recv() {
                    let res = ipc::write_frame(&mut stdin, tag, &payload).map_err(|e| e.to_string());
                    let failed = res.is_err();
                    let _ = ack.send(res);
                    if failed {
                        break;
                    }
                }
            })
            .map_err(|e| {
                let _ = child.kill();
                let _ = child.wait();
                (SandboxError::new("thread_failed", format!("cannot spawn IPC writer thread: {e}")), false)
            })?;

        let (tx, rx) = mpsc::sync_channel::<Result<ipc::Frame, ipc::FrameError>>(8);
        let (reader_done_tx, reader_done_rx) = mpsc::sync_channel::<()>(0);
        let reader = match std::thread::Builder::new()
            .name("specula-mod-ipc".to_owned())
            .spawn(move || {
                let _done = reader_done_tx;
                loop {
                    let res = ipc::read_frame(&mut stdout, MAX_FRAME_BYTES);
                    let stop = res.is_err();
                    if tx.send(res).is_err() || stop {
                        break;
                    }
                }
            }) {
            Ok(h) => h,
            Err(e) => {
                drop(write_tx);
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                return Err((
                    SandboxError::new("thread_failed", format!("cannot spawn IPC reader thread: {e}")),
                    false,
                ));
            }
        };

        let mut host = OsProcessSandboxHost {
            child,
            write_tx: Some(write_tx),
            writer: Some(writer),
            writer_done: Some(writer_done_rx),
            rx: Some(rx),
            reader: Some(reader),
            reader_done: Some(reader_done_rx),
            limits,
            max_requests: DEFAULT_MAX_REQUESTS,
            quarantined: false,
            staged_file,
        };

        let handshake_deadline = Instant::now() + limits.call_timeout.max(STARTUP_HANDSHAKE_FLOOR);

        // Phase 1: wait for TAG_BOOT emitted at the very top of specula-mod-host::main() before
        // any untrusted DLL is touched. ONLY an EOF/disconnect BEFORE TAG_BOOT may fall back from
        // AppContainer to RestrictedLowIl (indicating OS loader ACL failure on the worker binary).
        let boot = host.recv_frame_or_exit(handshake_deadline);
        match boot {
            Ok(Ok(frame)) if frame.tag == ipc::TAG_BOOT => {}
            Ok(Ok(other)) => {
                host.kill_and_reap();
                return Err((
                    SandboxError::new(
                        "protocol_error",
                        format!("expected startup TAG_BOOT from specula-mod-host, got tag {}", other.tag),
                    ),
                    false,
                ));
            }
            Ok(Err(ipc::FrameError::Eof)) | Err(RecvTimeoutError::Disconnected) => {
                let was_appcontainer = host.child.isolation() == IsolationLevel::AppContainer;
                host.kill_and_reap();
                return Err((
                    SandboxError::new(
                        "crashed",
                        "specula-mod-host exited before emitting startup TAG_BOOT",
                    ),
                    was_appcontainer,
                ));
            }
            Ok(Err(ipc::FrameError::TooLarge { len, max })) => {
                host.kill_and_reap();
                return Err((
                    SandboxError::new(
                        "protocol_error",
                        format!("startup IPC frame too large ({len} bytes, max {max})"),
                    ),
                    false,
                ));
            }
            Ok(Err(ipc::FrameError::Io(e))) => {
                host.kill_and_reap();
                return Err((SandboxError::new("crashed", format!("startup IPC read error: {e}")), false));
            }
            Err(RecvTimeoutError::Timeout) => {
                host.kill_and_reap();
                return Err((
                    SandboxError::new("timeout", "specula-mod-host timed out before startup TAG_BOOT"),
                    false,
                ));
            }
        }

        // Phase 2: TAG_BOOT succeeded — NEVER downgrade to RestrictedLowIl on any subsequent fault.
        let handshake = host.recv_frame_or_exit(handshake_deadline);
        match handshake {
            Ok(Ok(frame)) if frame.tag == ipc::TAG_READY => Ok(host),
            Ok(Ok(frame)) if frame.tag == ipc::TAG_INIT_ERR => {
                host.kill_and_reap();
                let (code, msg) = ipc::decode_init_err(&frame.payload)
                    .unwrap_or_else(|| ("init_failed".to_owned(), "malformed init error frame".to_owned()));
                Err((SandboxError::new(map_init_code(&code), msg), false))
            }
            Ok(Ok(other)) => {
                host.kill_and_reap();
                Err((
                    SandboxError::new(
                        "protocol_error",
                        format!("unexpected startup frame tag {} from specula-mod-host", other.tag),
                    ),
                    false,
                ))
            }
            Ok(Err(ipc::FrameError::Eof)) | Err(RecvTimeoutError::Disconnected) => {
                host.kill_and_reap();
                Err((
                    SandboxError::new(
                        "crashed",
                        "specula-mod-host exited after TAG_BOOT before completing startup handshake",
                    ),
                    false,
                ))
            }
            Ok(Err(ipc::FrameError::TooLarge { len, max })) => {
                host.kill_and_reap();
                Err((
                    SandboxError::new(
                        "protocol_error",
                        format!("startup IPC frame too large ({len} bytes, max {max})"),
                    ),
                    false,
                ))
            }
            Ok(Err(ipc::FrameError::Io(e))) => {
                host.kill_and_reap();
                Err((SandboxError::new("crashed", format!("startup IPC read error: {e}")), false))
            }
            Err(RecvTimeoutError::Timeout) => {
                host.kill_and_reap();
                Err((
                    SandboxError::new("timeout", "specula-mod-host timed out during startup handshake"),
                    false,
                ))
            }
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn isolation(&self) -> IsolationLevel {
        self.child.isolation()
    }

    /// Terminates the sandboxed worker job immediately and marks this host permanently quarantined.
    pub fn quarantine(&mut self) {
        self.quarantined = true;
        self.kill_and_reap();
    }

    fn recv_frame_or_exit(
        &mut self,
        deadline: Instant,
    ) -> Result<Result<ipc::Frame, ipc::FrameError>, RecvTimeoutError> {
        const POLL_SLICE: Duration = Duration::from_millis(25);
        const EXIT_DRAIN_GRACE: Duration = Duration::from_millis(100);
        loop {
            let now = Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            let wait = remaining.min(POLL_SLICE);
            let res = match self.rx.as_ref() {
                Some(rx) => rx.recv_timeout(wait),
                None => return Err(RecvTimeoutError::Disconnected),
            };
            match res {
                Ok(frame_res) => return Ok(frame_res),
                Err(RecvTimeoutError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
                Err(RecvTimeoutError::Timeout) => {
                    // If the worker process has already exited (crash/abort) while an unrelated
                    // sibling process in the host transiently inherited a pipe handle, detect the
                    // exit promptly after a brief drain grace for any already-buffered final frame.
                    if matches!(self.child.try_wait(), Ok(Some(_))) {
                        let drain = deadline
                            .saturating_duration_since(Instant::now())
                            .min(EXIT_DRAIN_GRACE);
                        if let Some(rx) = self.rx.as_ref() {
                            match rx.recv_timeout(drain) {
                                Ok(frame_res) => return Ok(frame_res),
                                Err(RecvTimeoutError::Disconnected) => {
                                    return Err(RecvTimeoutError::Disconnected);
                                }
                                Err(RecvTimeoutError::Timeout) => {}
                            }
                        }
                        return Ok(Err(ipc::FrameError::Eof));
                    }
                    if Instant::now() >= deadline {
                        return Err(RecvTimeoutError::Timeout);
                    }
                }
            }
        }
    }

    fn kill_and_reap(&mut self) {
        const JOIN_GRACE: Duration = Duration::from_millis(250);
        // Drop channels BEFORE killing/joining so an idle writer exits and a reader blocked in
        // `sync_channel::SyncSender::send` from a stdout-flooding child unblocks immediately.
        self.write_tx = None;
        self.rx = None;
        // Terminate the JobObject immediately so any writer thread blocked in `WriteFile` on a
        // full 4 KiB stdin pipe (or reader blocked in `ReadFile`) unblocks with BrokenPipe/EOF.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.writer.take() {
            let exited = self
                .writer_done
                .take()
                .is_none_or(|done| !matches!(done.recv_timeout(JOIN_GRACE), Err(RecvTimeoutError::Timeout)));
            if exited {
                let _ = handle.join();
            }
        }
        if let Some(handle) = self.reader.take() {
            let exited = self
                .reader_done
                .take()
                .is_none_or(|done| !matches!(done.recv_timeout(JOIN_GRACE), Err(RecvTimeoutError::Timeout)));
            if exited {
                let _ = handle.join();
            }
        }
    }

    fn write_to_child(&mut self, tag: u8, payload: Vec<u8>, deadline: Instant) -> Result<(), SandboxError> {
        let now = Instant::now();
        if now >= deadline {
            self.quarantine();
            return Err(SandboxError::new(
                "timeout",
                format!(
                    "native mod exceeded call timeout ({} ms) while writing IPC frame; worker job terminated and quarantined",
                    self.limits.call_timeout.as_millis()
                ),
            ));
        }
        let remaining = deadline.saturating_duration_since(now);
        let Some(tx) = self.write_tx.as_ref() else {
            self.quarantine();
            return Err(SandboxError::new("crashed", "sandbox worker stdin pipe is closed"));
        };
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if tx.try_send((tag, payload, ack_tx)).is_err() {
            self.quarantine();
            return Err(SandboxError::new("crashed", "sandbox worker stdin IPC writer is unavailable"));
        }
        match ack_rx.recv_timeout(remaining) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(msg)) => {
                self.quarantine();
                Err(SandboxError::new("crashed", format!("failed writing IPC frame to worker: {msg}")))
            }
            Err(RecvTimeoutError::Timeout) => {
                self.quarantine();
                Err(SandboxError::new(
                    "timeout",
                    format!(
                        "native mod exceeded call timeout ({} ms) while writing IPC frame; worker job terminated and quarantined",
                        self.limits.call_timeout.as_millis()
                    ),
                ))
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.quarantine();
                Err(SandboxError::new("crashed", "sandbox worker stdin IPC writer disconnected"))
            }
        }
    }
}

impl SandboxHost for OsProcessSandboxHost {
    fn backend(&self) -> SandboxBackend {
        SandboxBackend::OsProcess
    }

    fn isolation_label(&self) -> &'static str {
        self.child.isolation().as_str()
    }

    fn call(&mut self, entry: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError> {
        if self.quarantined {
            return Err(SandboxError::new(
                "quarantined",
                "OS-sandboxed mod host is quarantined after a previous fault",
            ));
        }

        let input_bytes = if input.is_null() { Vec::new() } else { input.encode() };
        let call_payload = ipc::encode_call(entry, &input_bytes);
        if input_bytes.len() > loader::MAX_REPLY_BYTES || call_payload.len() > MAX_FRAME_BYTES {
            return Err(SandboxError::new(
                "input_too_large",
                format!("call payload {} bytes exceeds IPC limit {MAX_FRAME_BYTES}", call_payload.len()),
            ));
        }
        let deadline = Instant::now() + self.limits.call_timeout;
        self.write_to_child(ipc::TAG_CALL, call_payload, deadline)?;

        let mut host_requests: u64 = 0;

        loop {
            let now = Instant::now();
            if now >= deadline {
                self.quarantine();
                return Err(SandboxError::new(
                    "timeout",
                    format!(
                        "native mod exceeded call timeout ({} ms); worker job terminated and quarantined",
                        self.limits.call_timeout.as_millis()
                    ),
                ));
            }
            let recv_res = self.recv_frame_or_exit(deadline);
            let frame = match recv_res {
                Ok(Ok(f)) => f,
                Err(RecvTimeoutError::Timeout) => {
                    self.quarantine();
                    return Err(SandboxError::new(
                        "timeout",
                        format!(
                            "native mod exceeded call timeout ({} ms); worker job terminated and quarantined",
                            self.limits.call_timeout.as_millis()
                        ),
                    ));
                }
                Ok(Err(ipc::FrameError::TooLarge { len, max })) => {
                    self.quarantine();
                    return Err(SandboxError::new(
                        "protocol_error",
                        format!("worker sent oversized IPC frame ({len} bytes, max {max}); quarantined"),
                    ));
                }
                Ok(Err(ipc::FrameError::Eof))
                | Ok(Err(ipc::FrameError::Io(_)))
                | Err(RecvTimeoutError::Disconnected) => {
                    self.quarantine();
                    return Err(SandboxError::new(
                        "crashed",
                        "sandboxed mod host terminated unexpectedly during call; quarantined",
                    ));
                }
            };

            match frame.tag {
                ipc::TAG_REQUEST => {
                    host_requests = host_requests.saturating_add(1);
                    if host_requests > self.max_requests {
                        self.quarantine();
                        return Err(SandboxError::new(
                            "too_many_requests",
                            format!(
                                "native mod exceeded {} requests in one call; worker job terminated and quarantined",
                                self.max_requests
                            ),
                        ));
                    }
                    if frame.payload.len() > loader::MAX_REPLY_BYTES {
                        self.quarantine();
                        return Err(SandboxError::new(
                            "request_too_large",
                            format!(
                                "native mod request is {} bytes; maximum is {}",
                                frame.payload.len(),
                                loader::MAX_REPLY_BYTES
                            ),
                        ));
                    }
                    let decoded = if frame.payload.is_empty() {
                        Ok(Value::Null)
                    } else {
                        Value::decode(&frame.payload)
                    };
                    let (tag, ans) = match decoded {
                        Err(e) => (ipc::TAG_HOST_ERR, loader::error("bad_request", &e.to_string())),
                        Ok(req) => match specula_core::trace::catch_unwind(AssertUnwindSafe(|| {
                            handler.request(&req)
                        })) {
                            Ok(Ok(v)) => (ipc::TAG_HOST_OK, v),
                            Ok(Err(e)) => (ipc::TAG_HOST_ERR, e),
                            Err(_) => (
                                ipc::TAG_HOST_ERR,
                                loader::error(
                                    "engine_panic",
                                    "the engine failed answering this request (an engine bug)",
                                ),
                            ),
                        },
                    };
                    let bytes = if ans.is_null() { Vec::new() } else { ans.encode() };
                    if bytes.len() > loader::MAX_REPLY_BYTES {
                        let fallback = loader::error("answer_too_large", "host answer exceeded IPC frame limit").encode();
                        self.write_to_child(ipc::TAG_HOST_ERR, fallback, deadline)?;
                    } else {
                        self.write_to_child(tag, bytes, deadline)?;
                    }
                }
                ipc::TAG_OUTCOME => {
                    let Some((st, _worker_reqs, reply_bytes)) = ipc::decode_outcome(&frame.payload) else {
                        self.quarantine();
                        return Err(SandboxError::new(
                            "protocol_error",
                            "malformed TAG_OUTCOME payload from worker",
                        ));
                    };
                    let max_reply = self.limits.max_reply_bytes.min(loader::MAX_REPLY_BYTES);
                    if reply_bytes.len() > max_reply {
                        return Ok(CallOutcome {
                            status: status::ERROR,
                            reply: loader::error(
                                "reply_too_big",
                                &format!("native mod replied {} bytes; the limit is {max_reply}", reply_bytes.len()),
                            ),
                            requests: host_requests,
                            fp_changed: None,
                            fp_before: None,
                        });
                    }
                    let reply = if reply_bytes.is_empty() {
                        Value::Null
                    } else {
                        match Value::decode(reply_bytes) {
                            Ok(v) => v,
                            Err(e) => {
                                self.quarantine();
                                return Err(SandboxError::new(
                                    "protocol_error",
                                    format!("native mod sent undecodable reply value: {e}; quarantined"),
                                ));
                            }
                        }
                    };
                    return Ok(CallOutcome {
                        status: st,
                        reply,
                        requests: host_requests,
                        fp_changed: None,
                        fp_before: None,
                    });
                }
                other => {
                    self.quarantine();
                    return Err(SandboxError::new(
                        "protocol_error",
                        format!("unexpected IPC frame tag {other} during call; quarantined"),
                    ));
                }
            }
        }
    }

    fn is_quarantined(&self) -> bool {
        self.quarantined
    }
}

impl Drop for OsProcessSandboxHost {
    fn drop(&mut self) {
        if !self.quarantined {
            // Never issue an unbounded blocking stdin write on the dropping thread: dropping
            // `write_tx` signals the writer thread to close stdin so a healthy worker exits cleanly
            // via FrameError::Eof within the brief grace window before JobObject termination.
            self.write_tx = None;
            if let Some(rx) = self.rx.as_ref() {
                let _ = rx.recv_timeout(Duration::from_millis(50));
            }
        }
        self.kill_and_reap();
        if let Some(staged) = self.staged_file.take() {
            let _ = disk::remove_file(DiskKind::Modules, &staged);
        }
    }
}

/// Verifies OS SHA-256 digest results for a staged native module.
/// Fails closed if `expected_sha256` was requested and OS SHA-256 is unavailable.
fn verify_module_sha256(
    mod_id: &str,
    expected_sha256: Option<&str>,
    digest_res: Result<[u8; 32], specula_sys::digest::DigestError>,
) -> Result<Option<String>, SandboxError> {
    match digest_res {
        Ok(raw) => {
            let hex = specula_sys::digest::hex(&raw);
            if let Some(want) = expected_sha256 {
                if !hex.eq_ignore_ascii_case(want) {
                    return Err(SandboxError::new(
                        "tampered",
                        format!("native mod {mod_id:?} SHA-256 mismatch: expected {want}, got {hex}"),
                    ));
                }
            }
            Ok(Some(hex))
        }
        Err(e) if e.code == "unsupported" => {
            if expected_sha256.is_some() {
                return Err(SandboxError::with_os_code(
                    "hash_unavailable",
                    format!("cannot verify expected SHA-256 for native mod {mod_id:?}: {}", e.message),
                    e.os_code,
                ));
            }
            Ok(None)
        }
        Err(e) => Err(SandboxError::with_os_code(
            "hash_failed",
            format!("cannot hash native mod {mod_id:?}: {}", e.message),
            e.os_code,
        )),
    }
}

/// Grants RX ACLs on `path` for the active Windows OS sandbox tier (`S-1-15-2-1` for AppContainer,
/// and `S-1-5-12` if the operator explicitly opted into `RestrictedLowIl`).
fn grant_sandbox_path_acls(path: &Path, limits: SandboxLimits) {
    if !limits.prefer_restricted_token {
        let _ = specula_sys::sandbox::grant_appcontainer_rx(path);
    }
    if limits.prefer_restricted_token || !limits.require_appcontainer {
        let _ = specula_sys::sandbox::grant_restricted_rx(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_sdk::{abi::entry, Cx, HookDef, Module, ModuleInfo, SdkError};

    #[derive(Default)]
    struct LocalProbe;

    impl Module for LocalProbe {
        fn describe(&self) -> ModuleInfo {
            ModuleInfo {
                name: "local_probe",
                version: "1",
                hooks: vec![HookDef {
                    name: "ping",
                    doc: "pings host",
                    args: "",
                }],
                ..ModuleInfo::default()
            }
        }

        fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
            match name {
                "ping" => {
                    let prev = cx.state("k")?;
                    cx.set_state("k", 7i64)?;
                    Ok(Value::map().with("prev", prev).with("arg", args.clone()))
                }
                _ => Err(SdkError::new("unknown_hook", name)),
            }
        }
    }

    #[derive(Default)]
    struct MockHandler {
        seen: Vec<Value>,
        kv: std::collections::BTreeMap<String, Value>,
    }

    impl Handler for MockHandler {
        fn request(&mut self, req: &Value) -> Result<Value, Value> {
            self.seen.push(req.clone());
            match req.get("op").and_then(Value::as_str) {
                Some("state_get") => {
                    let k = req.get("key").and_then(Value::as_str).unwrap_or("");
                    Ok(self.kv.get(k).cloned().unwrap_or(Value::Null))
                }
                Some("state_set") => {
                    let k = req.get("key").and_then(Value::as_str).unwrap_or("").to_owned();
                    let v = req.get("value").cloned().unwrap_or(Value::Null);
                    self.kv.insert(k, v);
                    Ok(Value::Null)
                }
                Some("echo_req") => Ok(Value::map()
                    .with("answered", true)
                    .with("value", req.get("value").cloned().unwrap_or(Value::Null))),
                _ => Err(loader::error("unknown_op", "no such op")),
            }
        }
    }

    #[test]
    fn in_process_sandbox_roundtrip_and_quarantine() {
        let mut host = InProcessSandbox::new(ModuleCode::of::<LocalProbe>());
        assert_eq!(host.backend(), SandboxBackend::InProcess);
        assert_eq!(host.isolation_label(), "in_process");
        assert!(!host.is_quarantined());

        let mut h = MockHandler::default();
        let desc = host.call(entry::DESCRIBE, &Value::Null, &mut h).expect("describe");
        assert!(desc.ok());
        assert_eq!(desc.reply.get("name").and_then(Value::as_str), Some("local_probe"));

        let hook_in = Value::map().with("hook", "ping").with("args", Value::Int(99));
        let out = host.call(entry::HOOK, &hook_in, &mut h).expect("hook");
        assert!(out.ok());
        assert_eq!(out.requests, 2);
        assert_eq!(out.reply.get("arg"), Some(&Value::Int(99)));
        assert_eq!(h.kv.get("k"), Some(&Value::Int(7)));

        host.quarantine();
        assert!(host.is_quarantined());
        let err = host.call(entry::DESCRIBE, &Value::Null, &mut h).unwrap_err();
        assert_eq!(err.code, "quarantined");
    }

    // Minimal self-contained Specula ABI WASM assembler for unit tests (zero external tools).
    fn push_u32_leb(out: &mut Vec<u8>, mut v: u32) {
        loop {
            let mut b = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn push_i32_leb(out: &mut Vec<u8>, mut v: i32) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
            out.push(if done { b } else { b | 0x80 });
            if done {
                break;
            }
        }
    }

    fn push_str(out: &mut Vec<u8>, s: &str) {
        push_u32_leb(out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
    }

    fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
        out.push(id);
        push_u32_leb(out, payload.len() as u32);
        out.extend_from_slice(payload);
    }

    /// Builds a Specula-ABI `.wasm` binary with customizable `specula_wasm_call` body and initial
    /// data segment at offset `64`.
    /// Function indices:
    ///   0: import `specula::host_request(i32,i32,i32,i32)->i32`
    ///   1: import `specula::host_reply(i32,i32)`
    ///   2: `specula_wasm_abi_version() -> i32` (returns 1)
    ///   3: `specula_wasm_alloc(len: i32) -> i32` (bump allocator from global 0 = 1024)
    ///   4: `specula_wasm_dealloc(ptr: i32, len: i32)` (no-op)
    ///   5: `specula_wasm_call(entry: i32, in_ptr: i32, in_len: i32) -> i32`
    fn build_specula_test_wasm(call_body: Vec<u8>, data_at_64: &[u8]) -> Vec<u8> {
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

        // Type section (id 1):
        // 0: (i32,i32,i32,i32)->(i32)  host_request
        // 1: (i32,i32)->()             host_reply, dealloc
        // 2: ()->(i32)                 abi_version
        // 3: (i32)->(i32)              alloc
        // 4: (i32,i32,i32)->(i32)      call
        let mut types = Vec::new();
        push_u32_leb(&mut types, 5);
        types.extend_from_slice(&[0x60, 4, 0x7F, 0x7F, 0x7F, 0x7F, 1, 0x7F]);
        types.extend_from_slice(&[0x60, 2, 0x7F, 0x7F, 0]);
        types.extend_from_slice(&[0x60, 0, 1, 0x7F]);
        types.extend_from_slice(&[0x60, 1, 0x7F, 1, 0x7F]);
        types.extend_from_slice(&[0x60, 3, 0x7F, 0x7F, 0x7F, 1, 0x7F]);
        push_section(&mut wasm, 1, &types);

        // Import section (id 2): host_request (0), host_reply (1)
        let mut imports = Vec::new();
        push_u32_leb(&mut imports, 2);
        push_str(&mut imports, "specula");
        push_str(&mut imports, "host_request");
        imports.extend_from_slice(&[0x00, 0]);
        push_str(&mut imports, "specula");
        push_str(&mut imports, "host_reply");
        imports.extend_from_slice(&[0x00, 1]);
        push_section(&mut wasm, 2, &imports);

        // Function section (id 3): abi_version(2), alloc(3), dealloc(1), call(4)
        let funcs = [4u8, 2, 3, 1, 4];
        push_section(&mut wasm, 3, &funcs);

        // Memory section (id 5): 1 page min, 4 pages max
        let mem = [1u8, 0x01, 1, 4];
        push_section(&mut wasm, 5, &mem);

        // Global section (id 6): global 0 mutable i32 = 1024 (bump pointer)
        let mut globals = Vec::new();
        push_u32_leb(&mut globals, 1);
        globals.extend_from_slice(&[0x7F, 0x01, 0x41]);
        push_i32_leb(&mut globals, 1024);
        globals.push(0x0B);
        push_section(&mut wasm, 6, &globals);

        // Export section (id 7)
        let mut exports = Vec::new();
        push_u32_leb(&mut exports, 5);
        push_str(&mut exports, "memory");
        exports.extend_from_slice(&[0x02, 0]);
        push_str(&mut exports, "specula_wasm_abi_version");
        exports.extend_from_slice(&[0x00, 2]);
        push_str(&mut exports, "specula_wasm_alloc");
        exports.extend_from_slice(&[0x00, 3]);
        push_str(&mut exports, "specula_wasm_dealloc");
        exports.extend_from_slice(&[0x00, 4]);
        push_str(&mut exports, "specula_wasm_call");
        exports.extend_from_slice(&[0x00, 5]);
        push_section(&mut wasm, 7, &exports);

        // Code section (id 10)
        // Body 0: abi_version -> i32.const 1; end
        let b_abi = vec![0x00, 0x41, 0x01, 0x0B];
        // Body 1: alloc(len) -> local 1 = global.get 0; global.set 0 (local.get 1 + local.get 0); local.get 1
        let b_alloc = vec![
            0x01, 0x01, 0x7F, // 1 local of i32 (index 1)
            0x23, 0x00, // global.get 0
            0x22, 0x01, // local.tee 1
            0x20, 0x00, // local.get 0 (len)
            0x6A, // i32.add
            0x24, 0x00, // global.set 0
            0x20, 0x01, // local.get 1
            0x0B,
        ];
        // Body 2: dealloc(ptr, len) -> end
        let b_dealloc = vec![0x00, 0x0B];
        // Body 3: call(entry, in_ptr, in_len)
        let mut b_call = vec![0x00]; // 0 extra locals
        b_call.extend_from_slice(&call_body);
        b_call.push(0x0B);

        let mut code = Vec::new();
        push_u32_leb(&mut code, 4);
        for body in [&b_abi, &b_alloc, &b_dealloc, &b_call] {
            push_u32_leb(&mut code, body.len() as u32);
            code.extend_from_slice(body);
        }
        push_section(&mut wasm, 10, &code);

        // Data section (id 11): active segment at offset 64
        if !data_at_64.is_empty() {
            let mut data = Vec::new();
            push_u32_leb(&mut data, 1);
            data.push(0x00); // memory 0 active
            data.push(0x41);
            push_i32_leb(&mut data, 64);
            data.push(0x0B);
            push_u32_leb(&mut data, data_at_64.len() as u32);
            data.extend_from_slice(data_at_64);
            push_section(&mut wasm, 11, &data);
        }

        wasm
    }

    #[test]
    fn wasm_sandbox_host_roundtrip_request_bridge_and_traps() {
        // 1. Roundtrip + host_request bridge: sends encoded request from offset 64, receives host
        //    answer ptr/len at offsets 512/516, forwards host answer straight to host_reply!
        let req_bytes = Value::map().with("op", "echo_req").with("value", 42i64).encode();
        let mut body = Vec::new();
        // call host_request(64, req_len, 512, 516) -> drop status
        body.push(0x41);
        push_i32_leb(&mut body, 64);
        body.push(0x41);
        push_i32_leb(&mut body, req_bytes.len() as i32);
        body.push(0x41);
        push_i32_leb(&mut body, 512);
        body.push(0x41);
        push_i32_leb(&mut body, 516);
        body.extend_from_slice(&[0x10, 0x00, 0x1A]); // call 0; drop
        // call host_reply(i32.load(512), i32.load(516))
        body.push(0x41);
        push_i32_leb(&mut body, 512);
        body.extend_from_slice(&[0x28, 0x02, 0x00]); // i32.load align=2 offset=0
        body.push(0x41);
        push_i32_leb(&mut body, 516);
        body.extend_from_slice(&[0x28, 0x02, 0x00]); // i32.load align=2 offset=0
        body.extend_from_slice(&[0x10, 0x01]); // call 1 (host_reply)
        body.extend_from_slice(&[0x41, 0x00]); // return status::OK (0)

        let wasm = build_specula_test_wasm(body, &req_bytes);
        let mut host = WasmSandboxHost::from_bytes(&wasm, SandboxLimits::default()).expect("load wasm");
        assert_eq!(host.backend(), SandboxBackend::Wasm);
        assert_eq!(host.isolation_label(), "wasm32");
        assert!(!host.is_quarantined());

        let mut h = MockHandler::default();
        let out = host.call(entry::HOOK, &Value::map().with("x", 1i64), &mut h).expect("call");
        assert!(out.ok(), "{out:?}");
        assert_eq!(out.requests, 1);
        assert_eq!(out.reply.get("answered"), Some(&Value::Bool(true)));
        assert_eq!(out.reply.get("value"), Some(&Value::Int(42)));
        assert!(host.last_fuel_used() > 0);

        // 2. Fuel exhaustion trap (`loop { br 0 }`) -> Err(out_of_fuel) + permanent quarantine!
        let spin_body = vec![0x03, 0x40, 0x0C, 0x00, 0x0B, 0x41, 0x00];
        let spin_wasm = build_specula_test_wasm(spin_body, &[]);
        let mut spin_host = WasmSandboxHost::from_bytes(
            &spin_wasm,
            SandboxLimits {
                fuel: 500,
                ..SandboxLimits::default()
            },
        )
        .expect("load spin wasm");
        let spin_err = spin_host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
        assert_eq!(spin_err.code, "out_of_fuel", "{spin_err}");
        assert!(spin_host.is_quarantined());
        assert_eq!(
            spin_host.call(entry::TICK, &Value::Null, &mut h).unwrap_err().code,
            "quarantined"
        );

        // 3. Out-of-bounds memory trap (`i32.const 1_048_576; i32.load; drop; i32.const 0`) -> Err(trap) + quarantine!
        let mut oob_body = vec![0x41];
        push_i32_leb(&mut oob_body, 1_048_576);
        oob_body.extend_from_slice(&[0x28, 0x02, 0x00, 0x1A, 0x41, 0x00]);
        let oob_wasm = build_specula_test_wasm(oob_body, &[]);
        let mut oob_host = WasmSandboxHost::from_bytes(&oob_wasm, SandboxLimits::default()).expect("load oob wasm");
        let oob_err = oob_host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
        assert_eq!(oob_err.code, "trap", "{oob_err}");
        assert!(oob_err.message.contains("memory out of bounds"), "{oob_err}");
        assert!(oob_host.is_quarantined());
        assert_eq!(
            oob_host.call(entry::TICK, &Value::Null, &mut h).unwrap_err().code,
            "quarantined"
        );
    }

    #[test]
    fn ipc_read_frame_retries_on_interrupted() {
        struct FlakyReader {
            data: Vec<u8>,
            pos: usize,
            interrupt_next: bool,
        }
        impl std::io::Read for FlakyReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.interrupt_next {
                    self.interrupt_next = false;
                    return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "EINTR"));
                }
                self.interrupt_next = true;
                if self.pos >= self.data.len() {
                    return Ok(0);
                }
                let n = buf.len().min(self.data.len() - self.pos).min(2);
                buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
                self.pos += n;
                Ok(n)
            }
        }
        let mut wire = Vec::new();
        ipc::write_frame(&mut wire, ipc::TAG_READY, b"hello-eintr").unwrap();
        let mut flaky = FlakyReader {
            data: wire,
            pos: 0,
            interrupt_next: true,
        };
        let frame = ipc::read_frame(&mut flaky, MAX_FRAME_BYTES).expect("must recover from EINTR");
        assert_eq!(frame.tag, ipc::TAG_READY);
        assert_eq!(frame.payload, b"hello-eintr");
    }

    #[test]
    fn wasm_sandbox_host_guards_fpenv_around_call() {
        let wasm = build_specula_test_wasm(vec![0x41, 0x00], &[]);
        let mut host = WasmSandboxHost::from_bytes(&wasm, SandboxLimits::default()).expect("load wasm");
        let mut h = MockHandler::default();
        let out = host.call(entry::TICK, &Value::Null, &mut h).expect("ok call");
        assert!(out.ok());
        assert!(out.fp_before.is_none());
        assert!(out.fp_changed.is_none());
    }

    #[test]
    fn default_sandbox_limits_require_appcontainer() {
        let limits = SandboxLimits::default();
        assert!(limits.require_appcontainer);
        assert!(!limits.prefer_restricted_token);
    }

    #[test]
    fn verify_module_sha256_fails_closed_when_expected_and_os_digest_unsupported() {
        let unsupported = Err(specula_sys::digest::DigestError {
            code: "unsupported",
            message: "no OS SHA-256".into(),
            os_code: None,
        });
        // When no expected SHA-256 is requested, unsupported digest degrades cleanly to CRC-32 only.
        assert_eq!(verify_module_sha256("m", None, unsupported.clone()).unwrap(), None);
        // When an expected SHA-256 IS requested, unsupported digest MUST fail closed.
        let err = verify_module_sha256("m", Some("deadbeef"), unsupported).unwrap_err();
        assert_eq!(err.code, "hash_unavailable");
    }

    #[test]
    fn wasm_sandbox_host_clamps_huge_memory_limit_without_u32_truncation() {
        let wasm = build_specula_test_wasm(vec![0x41, 0x00], &[]);
        // On 64-bit targets, `(1usize << 32) * PAGE_SIZE` truncates to 0 if cast to u32 before clamp.
        let huge = usize::MAX;
        let host = WasmSandboxHost::from_bytes(
            &wasm,
            SandboxLimits {
                max_memory_bytes: huge,
                ..SandboxLimits::default()
            },
        )
        .expect("load wasm with huge max_memory_bytes");
        assert_eq!(host.module.config().max_memory_pages, 256);
    }

    #[cfg(not(windows))]
    #[test]
    fn os_process_sandbox_returns_unsupported_off_windows() {
        let err = OsProcessSandboxHost::spawn_with_exe(
            Path::new("/nonexistent/specula-mod-host"),
            Path::new("/nonexistent/mod.so"),
            0,
            None,
            SandboxLimits::default(),
        )
        .unwrap_err();
        assert_eq!(err.code, "unsupported");
    }

    #[cfg(windows)]
    mod windows_os_sandbox_tests {
        use super::*;

        fn mod_host_exe() -> PathBuf {
            locate_mod_host_exe().expect("specula-mod-host.exe must be built alongside test binary")
        }

        fn parent_already_low_il() -> bool {
            std::process::Command::new("whoami")
                .arg("/groups")
                .output()
                .ok()
                .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("S-1-16-4096"))
        }

        fn test_limits() -> SandboxLimits {
            SandboxLimits {
                max_memory_bytes: 64 << 20,
                max_processes: 1,
                ui_restrictions: true,
                call_timeout: Duration::from_secs(5),
                require_appcontainer: !parent_already_low_il(),
                ..SandboxLimits::default()
            }
        }

        #[test]
        fn os_process_sandbox_roundtrip_and_host_request_bridge() {
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "echo",
                None,
                test_limits(),
            )
            .expect("spawn echo worker");
            assert_eq!(host.backend(), SandboxBackend::OsProcess);
            assert!(
                matches!(host.isolation_label(), "appcontainer" | "restricted_low_il"),
                "unexpected isolation label: {}",
                host.isolation_label()
            );
            assert!(!host.is_quarantined());

            let mut h = MockHandler::default();
            let desc = host.call(entry::DESCRIBE, &Value::Null, &mut h).expect("describe");
            assert!(desc.ok(), "{desc:?}");
            assert_eq!(desc.reply.get("name").and_then(Value::as_str), Some("test_echo"));

            let ask = Value::map().with(
                "ask_host",
                Value::map().with("op", "echo_req").with("value", "from_sandbox"),
            );
            let hook = host.call(entry::HOOK, &ask, &mut h).expect("hook roundtrip");
            assert!(hook.ok(), "{hook:?}");
            assert_eq!(hook.requests, 1);
            assert_eq!(hook.reply.get("host_ok"), Some(&Value::Bool(true)));
            assert_eq!(
                hook.reply
                    .get("host_reply")
                    .and_then(|v| v.get("value"))
                    .and_then(Value::as_str),
                Some("from_sandbox")
            );
        }

        #[test]
        fn os_process_sandbox_kills_and_quarantines_on_timeout() {
            let mut limits = test_limits();
            limits.call_timeout = Duration::from_millis(120);
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "hang",
                None,
                limits,
            )
            .expect("spawn hang worker");
            let pid = host.pid();
            let mut h = MockHandler::default();

            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err.code, "timeout", "{err}");
            assert!(host.is_quarantined());
            assert!(
                !specula_sys::process_is_running(pid),
                "hung worker pid {pid} must be killed immediately on timeout"
            );

            // Subsequent calls are immediately refused as quarantined.
            let err2 = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err2.code, "quarantined");
        }

        #[test]
        fn os_process_sandbox_quarantines_crashing_worker_without_crashing_host() {
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "crash",
                None,
                test_limits(),
            )
            .expect("spawn crash worker");
            let pid = host.pid();
            let mut h = MockHandler::default();

            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err.code, "crashed", "{err}");
            assert!(host.is_quarantined());
            assert!(!specula_sys::process_is_running(pid));
        }

        #[test]
        fn os_process_sandbox_blocks_child_spawn_escape() {
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "spawn_escape",
                None,
                test_limits(),
            )
            .expect("spawn spawn_escape worker");
            let mut h = MockHandler::default();

            let outcome = host.call(entry::TICK, &Value::Null, &mut h).expect("call completed");
            assert_eq!(outcome.status, status::ERROR, "{outcome:?}");
            assert_eq!(
                outcome.reply.get("escaped"),
                Some(&Value::Bool(false)),
                "max_processes=1 must block child spawn escape: {:?}",
                outcome.reply
            );
        }

        #[test]
        fn os_process_sandbox_blocks_medium_integrity_file_write_escape() {
            // 1. Writing into a protected system path MUST always fail with access denied under
            //    both AppContainer and Restricted Low-IL.
            let sys_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            let protected = PathBuf::from(sys_root).join(format!(
                "specula-sandbox-escape-probe-{}.tmp",
                std::process::id()
            ));
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "write_escape",
                Some(&protected.to_string_lossy()),
                test_limits(),
            )
            .expect("spawn write_escape worker (protected path)");
            let mut h = MockHandler::default();
            let outcome = host.call(entry::TICK, &Value::Null, &mut h).expect("call completed");
            assert_eq!(outcome.status, status::ERROR, "{outcome:?}");
            assert_eq!(
                outcome.reply.get("escaped"),
                Some(&Value::Bool(false)),
                "sandboxed worker must never write protected system path: {:?}",
                outcome.reply
            );
            assert!(!protected.exists(), "protected probe file must not exist");

            // 2. When the host test process runs at Medium+ integrity (standard Windows desktop /
            //    CI) or when AppContainer is active, writing a freshly created Medium-integrity
            //    temp file MUST also be blocked by MIC NO_WRITE_UP / AppContainer ACLs.
            let parent_already_low_il = std::process::Command::new("whoami")
                .arg("/groups")
                .output()
                .ok()
                .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("S-1-16-4096"));
            if host.isolation_label() == "appcontainer" || !parent_already_low_il {
                let target = std::env::temp_dir().join(format!(
                    "specula-sandbox-write-escape-{}.txt",
                    std::process::id()
                ));
                let _ = std::fs::remove_file(&target);
                std::fs::write(&target, b"host_secret").expect("create medium-IL host file");

                let mut host2 = OsProcessSandboxHost::spawn_test_mode(
                    &mod_host_exe(),
                    "write_escape",
                    Some(&target.to_string_lossy()),
                    test_limits(),
                )
                .expect("spawn write_escape worker (temp file)");
                let outcome2 = host2
                    .call(entry::TICK, &Value::Null, &mut h)
                    .expect("call completed");
                let intact = std::fs::read(&target).expect("read host file");
                let _ = std::fs::remove_file(&target);

                assert_eq!(outcome2.status, status::ERROR, "{outcome2:?}");
                assert_eq!(
                    outcome2.reply.get("escaped"),
                    Some(&Value::Bool(false)),
                    "Low-IL/AppContainer must block host temp file write: {:?}",
                    outcome2.reply
                );
                assert_eq!(intact, b"host_secret", "host file contents must remain untouched");
            }
        }

        #[test]
        fn os_process_sandbox_kills_and_quarantines_on_oom() {
            let mut limits = test_limits();
            limits.max_memory_bytes = 32 << 20;
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "oom",
                None,
                limits,
            )
            .expect("spawn oom worker");
            let pid = host.pid();
            let mut h = MockHandler::default();

            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert!(
                matches!(err.code, "crashed" | "timeout"),
                "expected OOM abort/kill error, got {err}"
            );
            assert!(host.is_quarantined());
            assert!(!specula_sys::process_is_running(pid));
        }

        #[test]
        fn os_process_sandbox_refuses_tampered_module_in_worker() {
            let dir = std::env::temp_dir().join(format!("specula-sandbox-tamper-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let fake = dir.join("fake.dll");
            let payload = b"not a real native dll";
            std::fs::write(&fake, payload).unwrap();
            let bad_crc = specula_core::checksum::crc32(payload) ^ 1;

            let err = OsProcessSandboxHost::spawn_with_exe(
                &mod_host_exe(),
                &fake,
                bad_crc,
                None,
                test_limits(),
            )
            .unwrap_err();
            let _ = std::fs::remove_dir_all(&dir);
            if parent_already_low_il() {
                assert!(
                    matches!(err.code, "tampered" | "missing"),
                    "expected tampered (or missing if outer Low-IL sandbox blocks DACL grants), got {err}"
                );
            } else {
                assert_eq!(err.code, "tampered", "{err}");
            }
        }

        #[test]
        fn os_process_sandbox_stdout_flood_timeout_never_deadlocks() {
            // Regression test for C2: child floods 16 frames (filling sync_channel(8) and blocking
            // the reader thread inside tx.send), handler stalls past call_timeout, and kill_and_reap
            // MUST drop rx before joining the reader thread so it completes with zero deadlock.
            struct SlowFirstHandler {
                slept: bool,
            }
            impl Handler for SlowFirstHandler {
                fn request(&mut self, _req: &Value) -> Result<Value, Value> {
                    if !self.slept {
                        self.slept = true;
                        let start = Instant::now();
                        while start.elapsed() < Duration::from_millis(180) {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                    Ok(Value::Null)
                }
            }

            let mut limits = test_limits();
            limits.call_timeout = Duration::from_millis(120);
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "flood_hang",
                None,
                limits,
            )
            .expect("spawn flood_hang worker");
            let pid = host.pid();
            let mut h = SlowFirstHandler { slept: false };

            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err.code, "timeout", "{err}");
            assert!(host.is_quarantined());
            assert!(!specula_sys::process_is_running(pid));
        }

        #[test]
        fn os_process_sandbox_256kib_boundary_reply_succeeds() {
            // Regression test for H5: an exact 256 KiB (loader::MAX_REPLY_BYTES) encoded Value
            // plus TAG_OUTCOME's 12-byte header must fit inside MAX_FRAME_BYTES and round-trip.
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "big_reply",
                None,
                test_limits(),
            )
            .expect("spawn big_reply worker");
            let mut h = MockHandler::default();

            let out = host.call(entry::HOOK, &Value::Null, &mut h).expect("256 KiB reply must succeed");
            assert!(out.ok(), "{out:?}");
            assert_eq!(out.reply.encode().len(), loader::MAX_REPLY_BYTES);
        }

        #[test]
        fn os_process_sandbox_quarantines_native_mod_exceeding_max_requests() {
            // Regression test for H1: a native mod that spams past max_requests and ignores host
            // errors must be immediately terminated & quarantined with `too_many_requests`.
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "spam_requests",
                None,
                test_limits(),
            )
            .expect("spawn spam_requests worker");
            host.max_requests = 16;
            let pid = host.pid();
            let mut h = MockHandler::default();

            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err.code, "too_many_requests", "{err}");
            assert!(host.is_quarantined());
            assert!(!specula_sys::process_is_running(pid));
        }

        #[test]
        fn os_process_sandbox_stalled_stdin_large_write_times_out_never_deadlocks() {
            // Regression test for CRITICAL-1: child sends TAG_BOOT + TAG_READY then never reads
            // stdin. Sending a >16 KiB TAG_CALL payload fills Windows' 4 KiB pipe buffer, so the
            // async IPC writer MUST fire call_timeout, terminate the JobObject, quarantine, and
            // join both worker threads without ever deadlocking.
            let mut limits = test_limits();
            limits.call_timeout = Duration::from_millis(150);
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "stall_stdin",
                None,
                limits,
            )
            .expect("spawn stall_stdin worker");
            let pid = host.pid();
            let mut h = MockHandler::default();

            let big_input = Value::Str("X".repeat(20 * 1024));
            let err = host.call(entry::HOOK, &big_input, &mut h).unwrap_err();
            assert_eq!(err.code, "timeout", "{err}");
            assert!(host.is_quarantined());
            assert!(
                !specula_sys::process_is_running(pid),
                "stalled-stdin worker pid {pid} must be terminated on write timeout"
            );
        }

        #[test]
        fn os_process_sandbox_never_downgrades_after_tag_boot() {
            // Regression test for CRITICAL-2: once TAG_BOOT arrives from specula-mod-host, any
            // subsequent exit before TAG_READY MUST fail closed with retry_restricted = false
            // (never downgrading from AppContainer to RestrictedLowIl).
            let args = vec!["--test-mode".to_owned(), "exit_before_ready".to_owned()];

            // Direct RestrictedLowIl launch always reaches TAG_BOOT then exits -> must NOT retry.
            let (err_r, retry_r) =
                OsProcessSandboxHost::spawn_once(&mod_host_exe(), &args, test_limits(), true, None)
                    .unwrap_err();
            assert_eq!(err_r.code, "crashed", "{err_r}");
            assert!(err_r.message.contains("after TAG_BOOT"), "{err_r}");
            assert!(!retry_r, "spawn_once must never request downgrade after TAG_BOOT");

            // Default launch (AppContainer if ACLs permit, else OS loader fails pre-TAG_BOOT):
            // if TAG_BOOT was received under AppContainer, retry_restricted MUST be false!
            let (err_ac, retry_ac) =
                OsProcessSandboxHost::spawn_once(&mod_host_exe(), &args, test_limits(), false, None)
                    .unwrap_err();
            assert_eq!(err_ac.code, "crashed", "{err_ac}");
            if err_ac.message.contains("after TAG_BOOT") {
                assert!(
                    !retry_ac,
                    "AppContainer worker that already emitted TAG_BOOT must NEVER downgrade to RestrictedLowIl"
                );
            }

            // End-to-end spawn_test_mode also fails closed cleanly.
            let final_err = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "exit_before_ready",
                None,
                test_limits(),
            )
            .unwrap_err();
            assert_eq!(final_err.code, "crashed", "{final_err}");
            assert!(final_err.message.contains("after TAG_BOOT"), "{final_err}");
        }

        #[test]
        fn os_process_sandbox_quarantines_corrupt_reply_and_ignores_spoofed_request_count() {
            // Regression test for MEDIUM-1: undecodable TAG_OUTCOME reply bytes must NEVER return
            // status::OK (must fail with protocol_error + quarantine), and worker-claimed request
            // counts must never override authoritative host_requests.
            let mut host = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "corrupt_reply",
                None,
                test_limits(),
            )
            .expect("spawn corrupt_reply worker");
            let mut h = MockHandler::default();
            let err = host.call(entry::TICK, &Value::Null, &mut h).unwrap_err();
            assert_eq!(err.code, "protocol_error", "{err}");
            assert!(host.is_quarantined());

            let mut spoof = OsProcessSandboxHost::spawn_test_mode(
                &mod_host_exe(),
                "spoof_reqs",
                None,
                test_limits(),
            )
            .expect("spawn spoof_reqs worker");
            let out = spoof.call(entry::TICK, &Value::Null, &mut h).expect("spoof_reqs call");
            assert!(out.ok(), "{out:?}");
            assert_eq!(out.requests, 0, "must report authoritative host_requests, not spoofed worker_reqs");
        }

        #[test]
        fn os_process_sandbox_spawn_from_bytes_failure_leaves_zero_leaked_staging_entries() {
            // Regression test for MEDIUM-1: when staging + spawning a bad native DLL fails, the
            // staging directory must contain ZERO leftover staged files or empty subdirectories.
            let dir = std::env::temp_dir().join(format!(
                "specula-sandbox-stage-clean-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();

            let err = OsProcessSandboxHost::spawn_from_bytes(
                "bad_mod",
                b"not a valid PE dll",
                None,
                &dir,
                test_limits(),
            )
            .unwrap_err();
            if parent_already_low_il() {
                assert!(
                    matches!(err.code, "load_failed" | "missing"),
                    "expected load_failed (or missing if outer Low-IL sandbox blocks DACL grants), got {err}"
                );
            } else {
                assert_eq!(err.code, "load_failed", "{err}");
            }

            let leftovers: Vec<_> = std::fs::read_dir(&dir)
                .expect("read staging dir")
                .map(|e| e.unwrap().path())
                .collect();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(
                leftovers.is_empty(),
                "failed spawn_from_bytes leaked staging entries: {leftovers:?}"
            );
        }

        #[test]
        fn os_process_sandbox_spawn_from_bytes_rejects_mismatched_sha256_before_staging() {
            let dir = std::env::temp_dir().join(format!(
                "specula-sandbox-sha-mismatch-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let err = OsProcessSandboxHost::spawn_from_bytes(
                "tampered_mod",
                b"payload",
                Some("0000000000000000000000000000000000000000000000000000000000000000"),
                &dir,
                test_limits(),
            )
            .unwrap_err();
            assert_eq!(err.code, "tampered", "{err}");
            assert!(!dir.exists(), "tampered module must fail before creating staging dir");
        }
    }
}
