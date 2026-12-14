//! Structured errors, hard bounds, and strict string/path validation for `specula-steam`.
//!
//! Every boundary into `steam_api64.dll` and local save storage enforces explicit limits
//! (AGENTS.md rules 5 and 15): bounded file sizes, bounded identifier/filename lengths,
//! valid UTF-8 with no interior NULs, and path-traversal rejection.

use std::ffi::CString;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// The runtime-loaded Steamworks DLL name beside the game executable.
pub const STEAM_DLL_NAME: &str = "steam_api64.dll";
/// Maximum single Steam Cloud save file size (64 MiB).
pub const MAX_CLOUD_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum byte length of an achievement ID, stat name, action name, or cloud filename.
pub const MAX_NAME_LEN: usize = 256;
/// Maximum simultaneous controllers reported by `ISteamInput` (`STEAM_INPUT_MAX_COUNT`).
pub const MAX_CONTROLLERS: usize = 16;
/// Maximum cloud file entries enumerated in a single listing call.
pub const MAX_CLOUD_FILES: usize = 4096;
/// Maximum bytes scanned when reading a NUL-terminated C string returned across FFI.
pub const MAX_C_STRING_READ: usize = 1024;

/// Machine-readable error categories for Steam integration (AGENTS.md rule 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SteamErrorCode {
    /// Runtime Steamworks loading is not implemented on this OS yet.
    UnsupportedPlatform,
    /// `steam_api64.dll` is not present (normal non-Steam / offline launch).
    LibraryAbsent,
    /// `steam_api64.dll` exists but failed to load (e.g. corrupt image or missing dependency).
    LoadFailed,
    /// Loaded library is missing one or more required flat C ABI symbols.
    MissingSymbol,
    /// `SteamAPI_InitFlat` / `SteamAPI_Init` returned failure.
    InitFailed,
    /// A Steam API call was attempted while Steam was not initialized.
    NotInitialized,
    /// Steam returned a null interface pointer for the requested subsystem.
    InterfaceUnavailable,
    /// Caller supplied an empty, malformed, NUL-containing, or path-escaping argument.
    InvalidArgument,
    /// Data or name exceeded a hard safety limit (e.g. > 64 MiB cloud file or > 256 B name).
    SizeExceeded,
    /// A string returned across FFI was not valid UTF-8 or lacked a NUL terminator within bounds.
    InvalidUtf8,
    /// The underlying Steamworks C ABI function returned failure (`false` / negative count).
    ApiCallFailed,
    /// Local fallback or mirror disk I/O failed.
    IoError,
    /// Steam Cloud is disabled for the account or application.
    CloudDisabled,
    /// Requested cloud or local save file does not exist.
    NotFound,
}

impl SteamErrorCode {
    /// Stable snake_case identifier for traces, logs, and structured tool output.
    pub fn as_str(self) -> &'static str {
        match self {
            SteamErrorCode::UnsupportedPlatform => "unsupported_platform",
            SteamErrorCode::LibraryAbsent => "library_absent",
            SteamErrorCode::LoadFailed => "load_failed",
            SteamErrorCode::MissingSymbol => "missing_symbol",
            SteamErrorCode::InitFailed => "init_failed",
            SteamErrorCode::NotInitialized => "not_initialized",
            SteamErrorCode::InterfaceUnavailable => "interface_unavailable",
            SteamErrorCode::InvalidArgument => "invalid_argument",
            SteamErrorCode::SizeExceeded => "size_exceeded",
            SteamErrorCode::InvalidUtf8 => "invalid_utf8",
            SteamErrorCode::ApiCallFailed => "api_call_failed",
            SteamErrorCode::IoError => "io_error",
            SteamErrorCode::CloudDisabled => "cloud_disabled",
            SteamErrorCode::NotFound => "not_found",
        }
    }
}

/// Structured error returned by `specula-steam` operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamError {
    pub code: SteamErrorCode,
    pub message: String,
    /// Win32 or OS error code, when one applies.
    pub os_code: Option<u32>,
}

impl SteamError {
    pub fn new(code: SteamErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), os_code: None }
    }

    pub fn with_os(code: SteamErrorCode, message: impl Into<String>, os_code: Option<u32>) -> Self {
        Self { code, message: message.into(), os_code }
    }

    pub fn unsupported_platform() -> Self {
        Self::new(
            SteamErrorCode::UnsupportedPlatform,
            format!(
                "specula-steam: runtime Steamworks loading is unsupported on this platform ({}); offline fallbacks remain active",
                std::env::consts::OS
            ),
        )
    }

    pub fn from_io(context: &str, err: &std::io::Error) -> Self {
        let os_code = err.raw_os_error().and_then(|c| u32::try_from(c).ok());
        Self::with_os(SteamErrorCode::IoError, format!("{context}: {err}"), os_code)
    }
}

impl fmt::Display for SteamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)?;
        if let Some(os) = self.os_code {
            write!(f, " (OS error {os})")?;
        }
        Ok(())
    }
}

impl std::error::Error for SteamError {}

/// Validates an API identifier (achievement ID, stat name, action set, or action name)
/// and converts it to a NUL-terminated `CString` for FFI.
///
/// Rejects empty strings, strings exceeding [`MAX_NAME_LEN`] bytes, interior NUL bytes,
/// and ASCII control characters.
pub(crate) fn validate_api_name(name: &str, kind: &str) -> Result<CString, SteamError> {
    if name.is_empty() {
        return Err(SteamError::new(SteamErrorCode::InvalidArgument, format!("{kind} must not be empty")));
    }
    if name.len() > MAX_NAME_LEN {
        return Err(SteamError::new(
            SteamErrorCode::SizeExceeded,
            format!("{kind} is {} bytes (maximum {MAX_NAME_LEN})", name.len()),
        ));
    }
    if name.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7f) {
        return Err(SteamError::new(
            SteamErrorCode::InvalidArgument,
            format!("{kind} contains NUL or control characters"),
        ));
    }
    CString::new(name).map_err(|_| {
        SteamError::new(SteamErrorCode::InvalidArgument, format!("{kind} contains an interior NUL byte"))
    })
}

/// Validates a Steam Cloud / local save filename as a safe relative forward-slash path.
///
/// Rejects empty names, names > [`MAX_NAME_LEN`] bytes, NUL/control bytes, backslashes,
/// colons (drive prefixes / NTFS alternate data streams), leading/trailing slashes,
/// empty segments (`//`), and `.` or `..` traversal components.
pub(crate) fn validate_cloud_filename(name: &str) -> Result<CString, SteamError> {
    if name.is_empty() {
        return Err(SteamError::new(SteamErrorCode::InvalidArgument, "cloud filename must not be empty"));
    }
    if name.len() > MAX_NAME_LEN {
        return Err(SteamError::new(
            SteamErrorCode::SizeExceeded,
            format!("cloud filename is {} bytes (maximum {MAX_NAME_LEN})", name.len()),
        ));
    }
    if name.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7f) {
        return Err(SteamError::new(
            SteamErrorCode::InvalidArgument,
            "cloud filename contains NUL or control characters",
        ));
    }
    if name.contains('\\') || name.contains(':') {
        return Err(SteamError::new(
            SteamErrorCode::InvalidArgument,
            format!("cloud filename '{name}' must not contain backslashes or colons"),
        ));
    }
    if name.starts_with('/') || name.ends_with('/') {
        return Err(SteamError::new(
            SteamErrorCode::InvalidArgument,
            format!("cloud filename '{name}' must be a relative path without leading or trailing '/'"),
        ));
    }
    for segment in name.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(SteamError::new(
                SteamErrorCode::InvalidArgument,
                format!("cloud filename '{name}' contains an invalid path component"),
            ));
        }
    }
    CString::new(name).map_err(|_| {
        SteamError::new(SteamErrorCode::InvalidArgument, "cloud filename contains an interior NUL byte")
    })
}

/// Enforces the 64 MiB single-file limit for Steam Cloud reads and writes.
pub(crate) fn validate_cloud_size(len: usize) -> Result<i32, SteamError> {
    if len > MAX_CLOUD_FILE_BYTES {
        return Err(SteamError::new(
            SteamErrorCode::SizeExceeded,
            format!("cloud file is {len} bytes (maximum {MAX_CLOUD_FILE_BYTES})"),
        ));
    }
    i32::try_from(len).map_err(|_| {
        SteamError::new(
            SteamErrorCode::SizeExceeded,
            format!("cloud file length {len} exceeds 32-bit FFI limit"),
        )
    })
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to `path` atomically via a sibling temporary file + rename.
pub(crate) fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<(), SteamError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| SteamError::from_io("create parent directory", &e))?;
        }
    }
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("steam");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(SteamError::from_io("write temporary file", &e));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(SteamError::from_io("rename temporary file", &e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_name_validation_enforces_bounds_and_nul() {
        assert!(validate_api_name("ACH_FIRST_WIN", "achievement").is_ok());
        assert!(validate_api_name(&"a".repeat(MAX_NAME_LEN), "achievement").is_ok());
        assert_eq!(validate_api_name("", "achievement").unwrap_err().code, SteamErrorCode::InvalidArgument);
        assert_eq!(
            validate_api_name(&"a".repeat(MAX_NAME_LEN + 1), "achievement").unwrap_err().code,
            SteamErrorCode::SizeExceeded
        );
        assert_eq!(
            validate_api_name("BAD\0NAME", "achievement").unwrap_err().code,
            SteamErrorCode::InvalidArgument
        );
        assert_eq!(
            validate_api_name("BAD\nNAME", "achievement").unwrap_err().code,
            SteamErrorCode::InvalidArgument
        );
    }

    #[test]
    fn cloud_filename_validation_blocks_traversal_and_bad_chars() {
        assert!(validate_cloud_filename("slot1.sav").is_ok());
        assert!(validate_cloud_filename("saves/profile_0/slot1.sav").is_ok());
        for bad in [
            "",
            "/etc/passwd",
            "saves/",
            "../escape.sav",
            "saves/../escape.sav",
            "./slot.sav",
            "saves//slot.sav",
            "saves\\slot.sav",
            "C:slot.sav",
            "slot\0.sav",
            "slot\r.sav",
        ] {
            assert_eq!(
                validate_cloud_filename(bad).unwrap_err().code,
                SteamErrorCode::InvalidArgument,
                "expected rejection for {bad:?}"
            );
        }
        assert_eq!(
            validate_cloud_filename(&"x".repeat(MAX_NAME_LEN + 1)).unwrap_err().code,
            SteamErrorCode::SizeExceeded
        );
    }

    #[test]
    fn cloud_size_enforces_64_mib_cap() {
        assert_eq!(validate_cloud_size(0).unwrap(), 0);
        assert_eq!(validate_cloud_size(MAX_CLOUD_FILE_BYTES).unwrap(), MAX_CLOUD_FILE_BYTES as i32);
        assert_eq!(
            validate_cloud_size(MAX_CLOUD_FILE_BYTES + 1).unwrap_err().code,
            SteamErrorCode::SizeExceeded
        );
    }
}
