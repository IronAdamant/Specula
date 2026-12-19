//! Loading module libraries and calling them through the SDK's C ABI.
//!
//! [`ModuleCode::open`] copies the library to a versioned name and loads the copy, so Cargo can
//! rebuild the original while the module runs (Windows locks a loaded DLL's file). It checks the
//! ABI table before calling anything. [`ModuleCode::of`] wraps a module type linked into the
//! engine instead (tests, and later shipping builds on platforms without dynamic loading, F6):
//! both go through the same `call` function pointer and byte messages.

use specula_sdk::abi::{self, status, HostApi, ModuleApi, Slice};
use specula_sdk::{Module, Value};
use specula_sys::dynlib::Library;
use specula_sys::fpenv;
use std::ffi::c_void;
use std::fmt;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

type CallFn = unsafe extern "C" fn(*const HostApi, u32, *const u8, usize) -> u32;
type EntryFn = extern "C" fn() -> *const ModuleApi;

/// Most bytes a module may send in one reply (an answer to a hook, an error): beyond it the call
/// fails rather than growing without bound (replies reach agents, and tokens are a cost).
pub const MAX_REPLY_BYTES: usize = 256 << 10;

/// Why a library couldn't become a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    /// `missing`, `tampered`, `hash_unavailable`, `hash_failed`, `copy_failed`, `load_failed`,
    /// `no_entry`, `bad_table`, `abi_mismatch`, `unsupported`.
    pub code: &'static str,
    pub message: String,
    pub path: PathBuf,
    /// OS error (`GetLastError`) for `load_failed`.
    pub os_code: Option<u32>,
    /// The module's ABI version for `abi_mismatch`.
    pub module_abi: Option<u32>,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.path.display(), self.code, self.message)
    }
}

impl std::error::Error for LoadError {}

impl LoadError {
    fn new(code: &'static str, path: &Path, message: impl Into<String>) -> LoadError {
        LoadError { code, message: message.into(), path: path.to_owned(), os_code: None, module_abi: None }
    }
}

/// Answers a module's requests during a call (the engine's world, state store, RNG...).
pub trait Handler {
    /// `Ok(answer)` or `Err(error map {code, message, ...})`.
    fn request(&mut self, req: &Value) -> Result<Value, Value>;
}

/// How a call went.
#[derive(Clone, Debug, PartialEq)]
pub struct CallOutcome {
    /// [`specula_sdk::abi::status`].
    pub status: u32,
    /// The module's reply: the result, or an error map `{code, message, location?}`.
    pub reply: Value,
    /// Requests the module made.
    pub requests: u64,
    /// The module left the floating-point control register changed (found when it made a request
    /// or returned, and restored there; DETERMINISM.md rule 6): the first change seen.
    pub fp_changed: Option<fpenv::Drift>,
    /// The register was already changed before the call began (by something other than this
    /// module; restored before calling it).
    pub fp_before: Option<fpenv::Drift>,
}

impl CallOutcome {
    pub fn ok(&self) -> bool {
        self.status == status::OK
    }
}

/// A module's code: a loaded library (or a linked-in module type) and its ABI table.
pub struct ModuleCode {
    call: CallFn,
    sdk_version: String,
    /// Hash of the library's bytes (the build hash journaled with each load, F2); for a linked-in
    /// module, a hash of its type name.
    build_hash: u64,
    bytes: u64,
    /// The library loaded from (or `static:<type>`).
    source: PathBuf,
    /// The versioned copy actually loaded; removed after unloading.
    copy: Option<PathBuf>,
    /// Keeps the code mapped while `call` may run; dropped before the copy is deleted.
    lib: Option<Library>,
}

impl fmt::Debug for ModuleCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleCode").field("source", &self.source).field("build_hash", &self.build_hash).finish()
    }
}

static COPIES: AtomicU64 = AtomicU64::new(0);

impl ModuleCode {
    /// Loads the module library at `path`: copies it into `copies_dir` under a name no other
    /// load uses (`<stem>-<pid>-<n>.<ext>`), loads the copy and checks its ABI table. Copies
    /// left by engines that are no longer running are deleted on the way.
    pub fn open(path: &Path, copies_dir: &Path) -> Result<ModuleCode, LoadError> {
        let bytes = std::fs::read(path).map_err(|e| LoadError::new("missing", path, format!("cannot read the library: {e}")))?;
        if !cfg!(windows) {
            return Err(LoadError::new("unsupported", path, "loading module libraries is not implemented on this platform yet"));
        }
        crate::disk::make_dir(crate::disk::Kind::Modules, copies_dir)
            .map_err(|e| LoadError::new("copy_failed", copies_dir, format!("cannot create the copies folder: {e}")))?;
        sweep_stale_copies(copies_dir);
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("module");
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("dll");
        let n = COPIES.fetch_add(1, Ordering::Relaxed);
        let copy = copies_dir.join(format!("{stem}-{}-{n}.{ext}", std::process::id()));
        crate::disk::write(crate::disk::Kind::Modules, &copy, &bytes, false).map_err(|e| LoadError::new("copy_failed", &copy, format!("cannot write the copy: {e}")))?;
        let build_hash = build_hash_of(&bytes);
        let fail = |e: LoadError| {
            let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &copy);
            e
        };
        if copy.to_str().is_none() {
            return Err(fail(LoadError::new("copy_failed", &copy, "the copy's path is not UTF-8")));
        }
        Self::open_loaded(path, &copy, &bytes, build_hash, Some(copy.clone())).map_err(fail)
    }

    /// Loads a pre-compiled shipped module library from `path` after verifying its IEEE CRC-32 and
    /// (when `expected_sha256` is given) its OS SHA-256 digest (failing closed if SHA-256 is
    /// unavailable). To eliminate TOCTOU between verification and OS loading, the verified bytes
    /// are staged into a private temporary file before calling `Library::open_path`, and removed
    /// automatically on load failure or drop.
    pub fn open_verified(path: &Path, expected_crc32: u32, expected_sha256: Option<&str>) -> Result<ModuleCode, LoadError> {
        let bytes = std::fs::read(path).map_err(|e| LoadError::new("missing", path, format!("cannot read the library: {e}")))?;
        verify_module_bytes(path, &bytes, expected_crc32, expected_sha256)?;
        if !cfg!(windows) {
            return Err(LoadError::new("unsupported", path, "loading module libraries is not implemented on this platform yet"));
        }
        let copy = stage_verified_copy(path, &bytes)?;
        let build_hash = build_hash_of(&bytes);
        let fail = |e: LoadError| {
            let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &copy);
            e
        };
        if copy.to_str().is_none() {
            return Err(fail(LoadError::new("copy_failed", &copy, "the staged copy's path is not UTF-8")));
        }
        Self::open_loaded(path, &copy, &bytes, build_hash, Some(copy.clone())).map_err(fail)
    }

    /// Loads a pre-staged module library directly inside a read-only OS-sandboxed worker
    /// (`specula-mod-host`), where the trusted host already staged the file with RX-only ACLs and
    /// AppContainer / Low-IL forbids writing temporary files. Still verifies CRC-32 and fails
    /// closed on SHA-256 mismatch or unavailable OS SHA-256.
    #[doc(hidden)]
    pub fn open_verified_pre_staged(path: &Path, expected_crc32: u32, expected_sha256: Option<&str>) -> Result<ModuleCode, LoadError> {
        let bytes = std::fs::read(path).map_err(|e| LoadError::new("missing", path, format!("cannot read the library: {e}")))?;
        verify_module_bytes(path, &bytes, expected_crc32, expected_sha256)?;
        if !cfg!(windows) {
            return Err(LoadError::new("unsupported", path, "loading module libraries is not implemented on this platform yet"));
        }
        let build_hash = build_hash_of(&bytes);
        Self::open_loaded(path, path, &bytes, build_hash, None)
    }

    fn open_loaded(path: &Path, load_path: &Path, bytes: &[u8], build_hash: u64, copy: Option<PathBuf>) -> Result<ModuleCode, LoadError> {
        // Loaded by its full path (its dependencies from its folder and System32 only,
        // docs/design/SECURITY.md).
        let lib = Library::open_path(load_path).map_err(|e| {
            LoadError { os_code: e.os_code, ..LoadError::new("load_failed", path, format!("the OS refused the library: {}", e.message)) }
        })?;
        let Some(sym) = lib.symbol(abi::ENTRY_SYMBOL) else {
            drop(lib);
            return Err(LoadError::new(
                "no_entry",
                path,
                format!("the library exports no '{}': call specula_sdk::export_module!(YourModule) in it", abi::ENTRY_SYMBOL),
            ));
        };
        // SAFETY: the symbol is the SDK's `extern "C" fn() -> *const ModuleApi` (its name is
        // reserved for that by the ABI); a library exporting it with another signature breaks the
        // ABI contract, which the version check below can't detect.
        let entry: EntryFn = unsafe { std::mem::transmute::<*mut c_void, EntryFn>(sym) };
        let table = entry();
        if table.is_null() {
            drop(lib);
            return Err(LoadError::new("bad_table", path, "the entry returned no ABI table"));
        }
        // SAFETY: the entry returns a pointer to a static `ModuleApi` in the library, valid while
        // it stays loaded; only the first two `u32`s are read before the version is checked.
        let (version, size) = unsafe { ((*table).abi_version, (*table).api_size) };
        if version != abi::ABI_VERSION {
            drop(lib);
            return Err(LoadError {
                module_abi: Some(version),
                ..LoadError::new(
                    "abi_mismatch",
                    path,
                    format!(
                        "the module was built against module ABI {version}, this engine speaks {}: rebuild it with this engine's specula-sdk",
                        abi::ABI_VERSION
                    ),
                )
            });
        }
        if (size as usize) < std::mem::size_of::<ModuleApi>() {
            drop(lib);
            return Err(LoadError::new("bad_table", path, format!("the ABI table is {size} bytes, expected at least {}", std::mem::size_of::<ModuleApi>())));
        }
        // SAFETY: same table, version and size checked: it is a whole `ModuleApi`.
        let (call, sdk) = unsafe { ((*table).call, (*table).sdk_version) };
        Ok(ModuleCode {
            call,
            sdk_version: abi::sdk_version_str(&sdk),
            build_hash,
            bytes: bytes.len() as u64,
            source: path.to_owned(),
            copy,
            lib: Some(lib),
        })
    }

    /// Module type `M` linked into this program (no library): same ABI, same messages.
    pub fn of<M: Module>() -> ModuleCode {
        let api = abi::module_api::<M>();
        let name = std::any::type_name::<M>();
        ModuleCode {
            call: api.call,
            sdk_version: abi::sdk_version_str(&api.sdk_version),
            build_hash: specula_core::hash::hash_str(name),
            bytes: 0,
            source: PathBuf::from(format!("static:{name}")),
            copy: None,
            lib: None,
        }
    }

    pub fn sdk_version(&self) -> &str {
        &self.sdk_version
    }

    pub fn build_hash(&self) -> u64 {
        self.build_hash
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn source(&self) -> &Path {
        &self.source
    }

    /// Calls entry `entry` with `input`; the module's requests go to `handler`, at most
    /// `max_requests` of them (past that each is refused with `too_many_requests` and the call
    /// fails).
    ///
    /// The floating-point environment is guarded on the way in and out, and whenever the module
    /// calls back: the module starts in the default environment, the engine's handler always runs
    /// in it, and a module that changes it is found, put right and reported
    /// ([`CallOutcome::fp_changed`]).
    pub fn call(&self, entry: u32, input: &Value, handler: &mut dyn Handler, max_requests: u64) -> CallOutcome {
        let bytes = if input.is_null() { Vec::new() } else { input.encode() };
        let fp_before = fpenv::check_and_restore();
        let mut cx = CallCtx { handler, answer: Vec::new(), reply: None, requests: 0, max_requests, overflowed: false, bad_reply: None, fp_changed: None };
        let host = HostApi {
            abi_version: abi::ABI_VERSION,
            api_size: std::mem::size_of::<HostApi>() as u32,
            ctx: (&mut cx as *mut CallCtx<'_>).cast::<c_void>(),
            request: host_request,
            reply: host_reply,
        };
        // SAFETY: `call` came from a checked ABI table (or a linked-in module) whose library
        // stays loaded as long as `self`; `host` and its context `cx` live until it returns, and
        // `bytes` is our own buffer.
        let status = unsafe { (self.call)(&host, entry, bytes.as_ptr(), bytes.len()) };
        if let Some(d) = fpenv::check_and_restore() {
            cx.fp_changed.get_or_insert(d);
        }
        let fp_changed = cx.fp_changed;
        let reply = match (cx.bad_reply.take(), cx.reply.take()) {
            (Some(e), _) => return CallOutcome { status: status::ERROR, reply: e, requests: cx.requests, fp_changed, fp_before },
            (None, Some(r)) => Value::decode(&r).unwrap_or_else(|e| error("bad_reply", &format!("the module's reply was not a value: {e}"))),
            (None, None) => Value::Null,
        };
        if cx.overflowed {
            let e = error("too_many_requests", &format!("the module made more than {max_requests} requests in one call"));
            return CallOutcome { status: status::ERROR, reply: e, requests: cx.requests, fp_changed, fp_before };
        }
        CallOutcome { status, reply, requests: cx.requests, fp_changed, fp_before }
    }
}

impl Drop for ModuleCode {
    fn drop(&mut self) {
        // Unload first: Windows won't delete a loaded library's file.
        self.lib = None;
        if let Some(copy) = self.copy.take() {
            let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &copy);
        }
    }
}

/// A library's build hash: a hash of its bytes, with the link time stamps a Windows (PE) linker
/// writes left out (the COFF header's TimeDateStamp, the optional header's CheckSum, and the
/// export and debug directories' TimeDateStamps). Two builds of the same source then hash the
/// same, so a replay recorded with one still matches the other (DETERMINISM.md rule 8: the build
/// is part of a run's input), while any change to the code changes it. Other formats (ELF) are
/// hashed whole.
pub fn build_hash_of(bytes: &[u8]) -> u64 {
    match pe_stamp_offsets(bytes) {
        Some(offsets) if !offsets.is_empty() => {
            let mut b = bytes.to_vec();
            for (at, len) in offsets {
                b[at..at + len].fill(0);
            }
            specula_core::hash::hash_bytes(&b)
        }
        _ => specula_core::hash::hash_bytes(bytes),
    }
}

/// Where a PE image's time stamps and checksum are: `(file offset, length)`, every range inside
/// `b`; `None` if it isn't a PE image.
fn pe_stamp_offsets(b: &[u8]) -> Option<Vec<(usize, usize)>> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    if b.get(..2) != Some(b"MZ") {
        return None;
    }
    let pe = u32_at(0x3c)?;
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        return None;
    }
    let coff = pe + 4;
    let sections = u16_at(coff + 2)?;
    let opt_size = u16_at(coff + 16)?;
    let opt = coff + 20;
    let (dirs, n_dirs) = match u16_at(opt)? {
        0x10b => (opt + 96, u32_at(opt + 92)?),  // PE32
        0x20b => (opt + 112, u32_at(opt + 108)?), // PE32+
        _ => return None,
    };
    let mut out = vec![(coff + 4, 4), (opt + 64, 4)];
    // RVA → file offset through the section table.
    let table = opt + opt_size;
    let file_of = |rva: usize| -> Option<usize> {
        (0..sections.min(96)).find_map(|i| {
            let s = table + i * 40;
            let (vsize, vaddr, raw_size, raw_at) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
            (rva >= vaddr && rva < vaddr + vsize.max(raw_size)).then(|| raw_at + (rva - vaddr))
        })
    };
    let dir = |i: usize| -> Option<(usize, usize)> { (i < n_dirs).then(|| Some((u32_at(dirs + i * 8)?, u32_at(dirs + i * 8 + 4)?))).flatten() };
    // The export directory's TimeDateStamp (directory 0, +4).
    if let Some((rva, size)) = dir(0).filter(|(rva, size)| *rva != 0 && *size >= 40) {
        if let Some(at) = file_of(rva).filter(|at| at + 8 <= b.len()) {
            out.push((at + 4, 4));
        }
        let _ = size;
    }
    // Each debug directory entry's TimeDateStamp (directory 6: 28-byte entries, +4).
    if let Some((rva, size)) = dir(6).filter(|(rva, _)| *rva != 0) {
        if let Some(at) = file_of(rva) {
            for k in 0..(size / 28).min(64) {
                let e = at + k * 28;
                if e + 8 <= b.len() {
                    out.push((e + 4, 4));
                }
            }
        }
    }
    out.retain(|(at, len)| at + len <= b.len());
    Some(out)
}

fn verify_sha256_result(
    path: &Path,
    expected_sha256: Option<&str>,
    digest_res: Result<[u8; 32], specula_sys::digest::DigestError>,
) -> Result<(), LoadError> {
    let Some(want_sha) = expected_sha256 else {
        return Ok(());
    };
    match digest_res {
        Ok(digest) => {
            let got_sha = specula_sys::digest::hex(&digest);
            if !got_sha.eq_ignore_ascii_case(want_sha) {
                return Err(LoadError::new(
                    "tampered",
                    path,
                    format!("module SHA-256 mismatch: expected {want_sha}, got {got_sha}"),
                ));
            }
            Ok(())
        }
        Err(e) if e.code == "unsupported" => Err(LoadError {
            os_code: e.os_code,
            ..LoadError::new(
                "hash_unavailable",
                path,
                format!("cannot verify expected module SHA-256: {}", e.message),
            )
        }),
        Err(e) => Err(LoadError {
            os_code: e.os_code,
            ..LoadError::new("hash_failed", path, format!("cannot verify module SHA-256: {}", e.message))
        }),
    }
}

fn verify_module_bytes(
    path: &Path,
    bytes: &[u8],
    expected_crc32: u32,
    expected_sha256: Option<&str>,
) -> Result<(), LoadError> {
    let got_crc = specula_core::checksum::crc32(bytes);
    if got_crc != expected_crc32 {
        return Err(LoadError::new(
            "tampered",
            path,
            format!("module CRC-32 mismatch: expected {expected_crc32:#010x}, got {got_crc:#010x}"),
        ));
    }
    if expected_sha256.is_some() {
        verify_sha256_result(path, expected_sha256, specula_sys::digest::sha256(bytes))?;
    }
    Ok(())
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

fn random_hex_16(path: &Path) -> Result<String, LoadError> {
    let bytes = match specula_sys::random::bytes::<16>() {
        Ok(b) => b,
        Err(e) if e.code == "unsupported" => {
            let seq = COPIES.fetch_add(1, Ordering::Relaxed);
            let mut out = [0u8; 16];
            out[..4].copy_from_slice(&std::process::id().to_le_bytes());
            out[4..12].copy_from_slice(&seq.to_le_bytes());
            out
        }
        Err(e) => {
            return Err(LoadError {
                os_code: e.os_code,
                ..LoadError::new(
                    "copy_failed",
                    path,
                    format!("OS CSPRNG unavailable for verified module staging: {}", e.message),
                )
            });
        }
    };
    let mut s = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    Ok(s)
}

fn verified_staging_dir() -> PathBuf {
    std::env::temp_dir().join(format!("specula-verified-{}", std::process::id()))
}

fn sanitize_copy_stem(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .take(48)
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() { "module".to_owned() } else { clean }
}

/// Stages verified `bytes` into a private per-process temporary file via `crate::disk` so the OS
/// loader never re-reads the caller's original path (closing the TOCTOU window).
fn stage_verified_copy(path: &Path, bytes: &[u8]) -> Result<PathBuf, LoadError> {
    let dir = verified_staging_dir();
    if let Ok(meta) = std::fs::symlink_metadata(&dir) {
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err(LoadError::new(
                "copy_failed",
                &dir,
                "verified module staging folder must be a real directory (not a symlink/reparse point)",
            ));
        }
    }
    crate::disk::make_dir(crate::disk::Kind::Modules, &dir)
        .map_err(|e| LoadError::new("copy_failed", &dir, format!("cannot create verified module staging folder: {e}")))?;
    let stem = sanitize_copy_stem(path.file_stem().and_then(|s| s.to_str()).unwrap_or("module"));
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("dll");
    let n = COPIES.fetch_add(1, Ordering::Relaxed);
    let rand = random_hex_16(path)?;
    let copy = dir.join(format!("{stem}-{}-{n}-{rand}.{ext}", std::process::id()));
    match std::fs::symlink_metadata(&copy) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => {
            return Err(LoadError::new(
                "copy_failed",
                &copy,
                "refusing to overwrite existing verified staging file",
            ));
        }
    }
    crate::disk::write(crate::disk::Kind::Modules, &copy, bytes, false)
        .map_err(|e| LoadError::new("copy_failed", &copy, format!("cannot stage verified module copy: {e}")))?;
    let meta = std::fs::symlink_metadata(&copy).map_err(|e| {
        let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &copy);
        LoadError::new("copy_failed", &copy, format!("cannot stat staged module copy: {e}"))
    })?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &copy);
        return Err(LoadError::new("copy_failed", &copy, "staged module copy is not a regular file"));
    }
    Ok(copy)
}

/// An error map `{code, message}`.
pub fn error(code: &str, message: &str) -> Value {
    Value::map().with("code", code).with("message", message)
}

/// Deletes copies whose engine (the pid in the name) is no longer running.
fn sweep_stale_copies(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let me = std::process::id();
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(stem) = Path::new(&name).file_stem().and_then(|s| s.to_str()) else { continue };
        let mut parts = stem.rsplitn(3, '-');
        let (_n, pid) = (parts.next(), parts.next().and_then(|p| p.parse::<u32>().ok()));
        if let Some(pid) = pid {
            if pid != me && !specula_sys::process_is_running(pid) {
                let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &e.path());
            }
        }
    }
}

struct CallCtx<'a> {
    handler: &'a mut dyn Handler,
    /// The last answer, which the module reads through the slice it was given.
    answer: Vec<u8>,
    reply: Option<Vec<u8>>,
    requests: u64,
    max_requests: u64,
    overflowed: bool,
    bad_reply: Option<Value>,
    /// The first floating-point environment change the module left (see [`ModuleCode::call`]).
    fp_changed: Option<fpenv::Drift>,
}

unsafe extern "C" fn host_request(ctx: *mut c_void, req: *const u8, req_len: usize, out: *mut Slice) -> u32 {
    if ctx.is_null() || out.is_null() || (req.is_null() && req_len > 0) {
        return status::BAD_INPUT;
    }
    // SAFETY: `ctx` is the `CallCtx` that `ModuleCode::call` created for this call; it is alive
    // until the call returns, the module calls back only on the calling thread, and `call` does
    // not touch it while the module runs.
    let cx = unsafe { &mut *ctx.cast::<CallCtx<'_>>() };
    // The engine's handler runs in the default floating-point environment, whatever the module
    // set for itself.
    if let Some(d) = fpenv::check_and_restore() {
        cx.fp_changed.get_or_insert(d);
    }
    let bytes: &[u8] = if req_len == 0 {
        &[]
    } else {
        // SAFETY: the module passes `req_len` readable bytes at `req` for the duration of this call.
        unsafe { std::slice::from_raw_parts(req, req_len) }
    };
    cx.requests += 1;
    let (status, answer) = if cx.requests > cx.max_requests {
        cx.overflowed = true;
        (status::ERROR, error("too_many_requests", "this call made too many requests; it will fail"))
    } else {
        match Value::decode(bytes) {
            Err(e) => (status::BAD_INPUT, error("bad_request", &e.to_string())),
            Ok(req) => {
                // A bug in the engine's handler must not unwind into the module.
                match specula_core::trace::catch_unwind(AssertUnwindSafe(|| cx.handler.request(&req))) {
                    Ok(Ok(v)) => (status::OK, v),
                    Ok(Err(e)) => (status::ERROR, e),
                    Err(_) => (status::ERROR, error("engine_panic", "the engine failed answering this request (an engine bug)")),
                }
            }
        }
    };
    cx.answer.clear();
    answer.encode_into(&mut cx.answer);
    // SAFETY: `out` is the module's writable `Slice`; it points into `cx.answer`, which stays
    // unchanged until the module's next request or the end of the call.
    unsafe { *out = Slice { ptr: cx.answer.as_ptr(), len: cx.answer.len() } };
    status
}

unsafe extern "C" fn host_reply(ctx: *mut c_void, bytes: *const u8, len: usize) {
    if ctx.is_null() || (bytes.is_null() && len > 0) {
        return;
    }
    // SAFETY: as in `host_request`.
    let cx = unsafe { &mut *ctx.cast::<CallCtx<'_>>() };
    if len > MAX_REPLY_BYTES {
        cx.bad_reply = Some(error("reply_too_big", &format!("the module replied {len} bytes; the limit is {MAX_REPLY_BYTES}")));
        return;
    }
    let data: &[u8] = if len == 0 {
        &[]
    } else {
        // SAFETY: the module passes `len` readable bytes at `bytes` for the duration of this call.
        unsafe { std::slice::from_raw_parts(bytes, len) }
    };
    cx.reply = Some(data.to_vec());
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_sdk::{Cx, HookDef, ModuleInfo, SdkError};

    #[derive(Default)]
    struct Probe;

    impl Module for Probe {
        fn describe(&self) -> ModuleInfo {
            ModuleInfo { name: "probe", version: "1", hooks: vec![HookDef { name: "echo", doc: "echoes", args: "" }], ..ModuleInfo::default() }
        }
        fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
            if cx.tick() == 13 {
                panic!("unlucky tick {}", cx.tick());
            }
            if cx.tick() == 99 {
                loop {
                    cx.log("spam")?;
                }
            }
            let id = cx.find("/thing")?;
            cx.set_state("found", id.map(|i| i.0))?;
            Ok(())
        }
        fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
            match name {
                "echo" => Ok(args.clone().with("tick", cx.tick())),
                _ => Err(SdkError::new("unknown_hook", name)),
            }
        }
    }

    #[derive(Default)]
    struct Recorder {
        seen: Vec<Value>,
    }

    impl Handler for Recorder {
        fn request(&mut self, req: &Value) -> Result<Value, Value> {
            self.seen.push(req.clone());
            match req.get("op").and_then(Value::as_str) {
                Some("find") => Ok(Value::Int(42)),
                Some("state_set") | Some("log") => Ok(Value::Null),
                _ => Err(error("unknown_op", "no")),
            }
        }
    }

    #[test]
    fn linked_in_module_round_trip() {
        let code = ModuleCode::of::<Probe>();
        assert_eq!(code.sdk_version(), env!("CARGO_PKG_VERSION"));
        let mut h = Recorder::default();
        let info = code.call(abi::entry::DESCRIBE, &Value::Null, &mut h, 100);
        assert!(info.ok(), "{info:?}");
        assert_eq!(info.reply.get("name").and_then(Value::as_str), Some("probe"));

        let out = code.call(abi::entry::TICK, &Value::map().with("tick", 1).with("tick_hz", 30), &mut h, 100);
        assert!(out.ok(), "{out:?}");
        assert_eq!(out.requests, 2);
        assert_eq!(h.seen[1].get("value"), Some(&Value::Int(42)));

        let hook = code.call(abi::entry::HOOK, &Value::map().with("tick", 5).with("hook", "echo").with("args", Value::map().with("a", 1)), &mut h, 100);
        assert_eq!(hook.reply, Value::map().with("a", 1).with("tick", 5));
        let unknown = code.call(77, &Value::Null, &mut h, 100);
        assert_eq!(unknown.status, status::UNKNOWN_ENTRY);
    }

    /// A module that changes the rounding mode: the engine's handler still runs in the default
    /// environment, the call returns with it restored, and the change is reported.
    #[test]
    fn a_module_changing_the_rounding_mode_is_restored_and_reported() {
        std::thread::spawn(|| {
            if !fpenv::SUPPORTED {
                eprintln!("skipped: no floating-point control register is checked on this target");
                return;
            }
            struct Watch(Vec<Option<u64>>);
            impl Handler for Watch {
                fn request(&mut self, _req: &Value) -> Result<Value, Value> {
                    self.0.push(fpenv::control());
                    Ok(Value::Null)
                }
            }
            let code = ModuleCode::of::<crate::fixtures::FlipRounding>();
            let mut h = Watch(Vec::new());
            let out = code.call(abi::entry::TICK, &Value::map().with("tick", 3), &mut h, 100);
            assert!(out.ok(), "{out:?}");
            assert_eq!(h.0, vec![Some(fpenv::EXPECTED)], "the handler ran in the default environment");
            let d = out.fp_changed.expect("the change is reported");
            assert_eq!(d.rounding(), fpenv::Rounding::TowardZero);
            assert_eq!(out.fp_before, None);
            assert_eq!(fpenv::control(), Some(fpenv::EXPECTED), "restored after the call");
            // The module itself starts each call in the default environment.
            let hook = code.call(abi::entry::HOOK, &Value::map().with("hook", "fp_probe"), &mut h, 100);
            assert_eq!(hook.reply, Value::Int(i64::from((1.0f32 / 3.0).to_bits())), "1/3 to nearest inside the module");
            assert!(hook.fp_changed.is_some());
            // Changed before a call (a driver, say): restored first and reported apart.
            // SAFETY: no float code runs before the call below restores it.
            unsafe { fpenv::set_control(fpenv::rounding_bits(fpenv::Rounding::Up).unwrap()) };
            let out = code.call(abi::entry::DESCRIBE, &Value::Null, &mut h, 100);
            assert_eq!(out.fp_before.map(|d| d.rounding()), Some(fpenv::Rounding::Up));
            assert_eq!(out.fp_changed, None, "describe leaves it alone");
            assert_eq!(fpenv::control(), Some(fpenv::EXPECTED));
        })
        .join()
        .expect("test thread");
    }

    /// A minimal PE32+ image with one section holding an export directory.
    fn tiny_pe(stamp: u32, export_stamp: u32, code: u8) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // one section
        b[coff + 4..coff + 8].copy_from_slice(&stamp.to_le_bytes());
        b[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes()); // optional header size
        let opt = coff + 20;
        b[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        b[opt + 64..opt + 68].copy_from_slice(&stamp.wrapping_mul(7).to_le_bytes()); // checksum
        b[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        b[opt + 112..opt + 116].copy_from_slice(&0x1000u32.to_le_bytes()); // export dir RVA
        b[opt + 116..opt + 120].copy_from_slice(&40u32.to_le_bytes());
        let sec = opt + 240;
        b[sec + 8..sec + 12].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        b[0x204..0x208].copy_from_slice(&export_stamp.to_le_bytes());
        b[0x300] = code;
        b
    }

    #[test]
    fn build_hashes_ignore_link_time_stamps_but_not_code() {
        let a = build_hash_of(&tiny_pe(1, 2, 0x90));
        assert_eq!(a, build_hash_of(&tiny_pe(1_700_000_000, 1_700_000_001, 0x90)), "only the time stamps differ");
        assert_ne!(a, build_hash_of(&tiny_pe(1, 2, 0xc3)), "the code differs");
        let offsets = pe_stamp_offsets(&tiny_pe(1, 2, 0)).unwrap();
        assert_eq!(offsets, vec![(0x88, 4), (0x84 + 20 + 64, 4), (0x204, 4)]);
        // Not a PE image (an ELF library, a damaged file): the whole thing.
        let elf = b"\x7fELF and the rest".to_vec();
        assert_eq!(build_hash_of(&elf), specula_core::hash::hash_bytes(&elf));
        assert_eq!(pe_stamp_offsets(b"MZ"), None, "truncated headers are not read past the end");
    }

    #[test]
    fn panics_become_structured_errors() {
        let code = ModuleCode::of::<Probe>();
        let mut h = Recorder::default();
        let out = code.call(abi::entry::TICK, &Value::map().with("tick", 13), &mut h, 100);
        assert_eq!(out.status, status::PANIC);
        assert_eq!(out.reply.get("code").and_then(Value::as_str), Some("panic"));
        assert_eq!(out.reply.get("message").and_then(Value::as_str), Some("unlucky tick 13"));
        let loc = out.reply.get("location").and_then(Value::as_str).unwrap();
        assert!(loc.contains("loader.rs"), "{loc}");
        // And the next call works.
        assert!(code.call(abi::entry::TICK, &Value::map().with("tick", 14), &mut h, 100).ok());
    }

    #[test]
    fn runaway_requests_are_bounded() {
        let code = ModuleCode::of::<Probe>();
        let mut h = Recorder::default();
        let out = code.call(abi::entry::TICK, &Value::map().with("tick", 99), &mut h, 50);
        assert_eq!(out.status, status::ERROR);
        assert_eq!(out.reply.get("code").and_then(Value::as_str), Some("too_many_requests"));
        assert_eq!(out.requests, 51);
    }

    #[test]
    fn missing_or_bogus_libraries_are_structured_errors() {
        let dir = std::env::temp_dir().join(format!("specula-logic-test-{}", std::process::id()));
        let e = ModuleCode::open(&dir.join("nope.dll"), &dir).unwrap_err();
        assert_eq!(e.code, "missing");
        // Not a library at all: refused by the OS, and its copy is cleaned up.
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake.dll");
        std::fs::write(&fake, b"not a library").unwrap();
        let e = ModuleCode::open(&fake, &dir.join("copies")).unwrap_err();
        assert_eq!(e.code, if cfg!(windows) { "load_failed" } else { "unsupported" }, "{e}");
        let left = std::fs::read_dir(dir.join("copies")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0, "the copy was removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_copies_of_dead_engines_are_swept() {
        let dir = std::env::temp_dir().join(format!("specula-logic-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Pid 0xFFFFFFF0 is never a running process; our own pid is.
        let dead = dir.join("m-4294967280-0.dll");
        let live = dir.join(format!("m-{}-0.dll", std::process::id()));
        std::fs::write(&dead, b"x").unwrap();
        std::fs::write(&live, b"x").unwrap();
        sweep_stale_copies(&dir);
        assert_eq!(dead.exists(), !cfg!(windows), "only Windows can tell a process is gone");
        assert!(live.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_verified_refuses_tampered_crc_and_sha256() {
        let dir = std::env::temp_dir().join(format!("specula-logic-verify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("mod.dll");
        let payload = b"not a real dll payload";
        std::fs::write(&fake, payload).unwrap();
        let crc = specula_core::checksum::crc32(payload);
        // Wrong CRC-32 refused before touching OS loader.
        let err = ModuleCode::open_verified(&fake, crc ^ 1, None).unwrap_err();
        assert_eq!(err.code, "tampered", "{err}");
        // Right CRC-32, wrong SHA-256 refused on Windows before touching OS loader.
        if cfg!(windows) {
            let bad_sha = "0".repeat(64);
            let err = ModuleCode::open_verified(&fake, crc, Some(&bad_sha)).unwrap_err();
            assert_eq!(err.code, "tampered", "{err}");
            // Right CRC-32 and right SHA-256 reaches the OS loader (fails load_failed on bogus bytes).
            let good_sha = specula_sys::digest::hex(&specula_sys::digest::sha256(payload).unwrap());
            let err = ModuleCode::open_verified(&fake, crc, Some(&good_sha)).unwrap_err();
            assert_eq!(err.code, "load_failed", "{err}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_verified_fails_closed_when_sha256_is_unsupported() {
        let path = Path::new("mod.dll");
        let unsupported = Err(specula_sys::digest::DigestError {
            code: "unsupported",
            message: "no OS SHA-256 on this platform".into(),
            os_code: None,
        });
        let err = verify_sha256_result(path, Some(&"a".repeat(64)), unsupported).unwrap_err();
        assert_eq!(err.code, "hash_unavailable", "{err}");
        // When no SHA-256 is requested, unsupported digest is not an error.
        let unsupported2 = Err(specula_sys::digest::DigestError {
            code: "unsupported",
            message: "no OS SHA-256".into(),
            os_code: None,
        });
        assert!(verify_sha256_result(path, None, unsupported2).is_ok());
    }

    #[test]
    fn open_verified_stages_private_copy_and_cleans_up_on_load_failure() {
        let dir = std::env::temp_dir().join(format!("specula-logic-stage-toctou-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("orig.dll");
        let payload = b"verified-bytes-not-a-real-dll";
        std::fs::write(&src, payload).unwrap();

        // Staging writes verified bytes to a private file distinct from `src`; mutating `src`
        // afterward cannot alter the staged copy.
        let staged = stage_verified_copy(&src, payload).expect("stage copy");
        assert_ne!(staged, src);
        std::fs::write(&src, b"attacker-swapped-bytes").unwrap();
        assert_eq!(std::fs::read(&staged).unwrap(), payload);
        let _ = crate::disk::remove_file(crate::disk::Kind::Modules, &staged);

        // Full open_verified path cleans up its staged copy when OS loading fails.
        std::fs::write(&src, payload).unwrap();
        let crc = specula_core::checksum::crc32(payload);
        if cfg!(windows) {
            let sha = specula_sys::digest::hex(&specula_sys::digest::sha256(payload).unwrap());
            let err = ModuleCode::open_verified(&src, crc, Some(&sha)).unwrap_err();
            assert_eq!(err.code, "load_failed", "{err}");
            let staging_dir = verified_staging_dir();
            let leftover: Vec<_> = std::fs::read_dir(&staging_dir)
                .map(|rd| rd.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            assert!(leftover.is_empty(), "open_verified leaked staged files: {leftover:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
