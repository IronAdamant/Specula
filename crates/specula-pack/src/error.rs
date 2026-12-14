//! Structured error types for asset packs, VFS lookups, seals, and licence audits.
//!
//! Every variant carries machine-readable fields and a stable [`PackError::code`] so agents and
//! export gates can act on failures from data without scraping text (AGENTS.md rule 5).

use crate::license::LicenseAudit;
use std::fmt;
use std::path::Path;

/// Failure returned by pack building, reading, delta diffing, VFS lookup, sealing, or licence audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    /// Filesystem I/O failure.
    Io { path: Option<String>, message: String },
    /// Input is shorter than the fixed 40-byte SPAK v1 header.
    TruncatedHeader { actual_len: u64, required_len: u64 },
    /// First 8 bytes do not match `SPAK\0\x01\0\0`.
    BadMagic { found: [u8; 8] },
    /// Header flags contain unknown bits for SPAK v1.
    UnsupportedFlags { flags: u32 },
    /// Header field violates a SPAK v1 invariant (for example non-zero `reserved`).
    InvalidHeader { reason: String },
    /// Entry count exceeds the hard cap (`65_536`).
    TooManyEntries { count: u32, max: u32 },
    /// TOC offset/length lies outside the payload/file structure or leaves trailing bytes.
    InvalidTocBounds { toc_offset: u64, toc_len: u64, file_len: u64 },
    /// TOC extends past EOF or runs out of bytes mid-entry.
    TruncatedToc { toc_offset: u64, toc_len: u64, file_len: u64, reason: String },
    /// TOC CRC-32 mismatch or trailing garbage inside the TOC slice.
    CorruptToc { expected_crc: u32, actual_crc: u32, reason: String },
    /// Path violates canonical relative-path rules (`..`, leading `/`, `\`, drive prefix, NUL, etc.).
    InvalidPath { path: String, reason: String },
    /// Two entries in the same pack share a path.
    DuplicatePath { path: String },
    /// TOC entries are not in strictly increasing UTF-8 lexicographic order.
    UnsortedToc { path: String, previous: String },
    /// Entry metadata violates format invariants (bad op, bad compression, bad tombstone fields).
    InvalidEntry { path: String, reason: String },
    /// Entry uncompressed length exceeds the 256 MiB single-entry cap.
    EntryTooLarge { path: String, raw_len: u64, max: u64 },
    /// Entry payload range falls outside `[HEADER_LEN, toc_offset]` or overflows `u64`.
    OutOfBoundsOffset { path: String, offset: u64, len: u64, limit: u64 },
    /// Two payload entries reference overlapping byte ranges inside the pack.
    OverlappingEntries { path: String, offset: u64, previous_end: u64 },
    /// Entry payload failed decompression, raw-length check, or CRC-32 check.
    CorruptEntry {
        path: String,
        expected_crc: Option<u32>,
        actual_crc: Option<u32>,
        reason: String,
    },
    /// Requested asset path does not exist (or was hidden by a higher-layer tombstone).
    NotFound { path: String },
    /// Requested text asset is not valid UTF-8.
    InvalidUtf8 { path: String, message: String },
    /// Expected SHA-256 seal string or JSON is malformed.
    InvalidSeal { message: String },
    /// OS SHA-256 computation failed unexpectedly.
    SealFailed { os_err_code: &'static str, message: String, os_code: Option<u32> },
    /// `licenses.json` could not be parsed or violates the `specula.licenses.v1` schema.
    InvalidLicenseManifest { message: String },
    /// Licence verification found missing coverage or invalid metadata; export is hard-refused.
    LicenseAuditFailed(Box<LicenseAudit>),
}

impl PackError {
    /// Stable machine-readable error code for agents and tooling.
    pub fn code(&self) -> &'static str {
        match self {
            PackError::Io { .. } => "io_error",
            PackError::TruncatedHeader { .. } => "truncated_header",
            PackError::BadMagic { .. } => "bad_magic",
            PackError::UnsupportedFlags { .. } => "unsupported_flags",
            PackError::InvalidHeader { .. } => "invalid_header",
            PackError::TooManyEntries { .. } => "too_many_entries",
            PackError::InvalidTocBounds { .. } => "invalid_toc_bounds",
            PackError::TruncatedToc { .. } => "truncated_toc",
            PackError::CorruptToc { .. } => "corrupt_toc",
            PackError::InvalidPath { .. } => "invalid_path",
            PackError::DuplicatePath { .. } => "duplicate_path",
            PackError::UnsortedToc { .. } => "unsorted_toc",
            PackError::InvalidEntry { .. } => "invalid_entry",
            PackError::EntryTooLarge { .. } => "entry_too_large",
            PackError::OutOfBoundsOffset { .. } => "out_of_bounds_offset",
            PackError::OverlappingEntries { .. } => "overlapping_entries",
            PackError::CorruptEntry { .. } => "corrupt_entry",
            PackError::NotFound { .. } => "not_found",
            PackError::InvalidUtf8 { .. } => "invalid_utf8",
            PackError::InvalidSeal { .. } => "invalid_seal",
            PackError::SealFailed { .. } => "seal_failed",
            PackError::InvalidLicenseManifest { .. } => "invalid_license_manifest",
            PackError::LicenseAuditFailed(_) => "license_audit_failed",
        }
    }

    /// Construct an I/O error tagged with an optional filesystem path.
    pub fn io(path: Option<&Path>, err: std::io::Error) -> PackError {
        PackError::Io {
            path: path.map(|p| p.display().to_string()),
            message: err.to_string(),
        }
    }

    /// Access the structured [`LicenseAudit`] when this error is [`PackError::LicenseAuditFailed`].
    pub fn license_audit(&self) -> Option<&LicenseAudit> {
        match self {
            PackError::LicenseAuditFailed(audit) => Some(audit),
            _ => None,
        }
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] ", self.code())?;
        match self {
            PackError::Io { path: Some(p), message } => write!(f, "{p}: {message}"),
            PackError::Io { path: None, message } => f.write_str(message),
            PackError::TruncatedHeader { actual_len, required_len } => {
                write!(f, "pack header truncated: got {actual_len} bytes, need at least {required_len}")
            }
            PackError::BadMagic { found } => {
                write!(f, "bad SPAK magic: {:02x?}", found)
            }
            PackError::UnsupportedFlags { flags } => {
                write!(f, "unsupported SPAK flags: {flags:#010x}")
            }
            PackError::InvalidHeader { reason } => write!(f, "invalid header: {reason}"),
            PackError::TooManyEntries { count, max } => {
                write!(f, "pack declares {count} entries, exceeding hard limit of {max}")
            }
            PackError::InvalidTocBounds { toc_offset, toc_len, file_len } => {
                write!(f, "invalid TOC bounds: offset={toc_offset}, len={toc_len}, file_len={file_len}")
            }
            PackError::TruncatedToc { toc_offset, toc_len, file_len, reason } => {
                write!(f, "truncated TOC (offset={toc_offset}, len={toc_len}, file_len={file_len}): {reason}")
            }
            PackError::CorruptToc { expected_crc, actual_crc, reason } => {
                write!(f, "corrupt TOC (expected crc {expected_crc:#010x}, actual {actual_crc:#010x}): {reason}")
            }
            PackError::InvalidPath { path, reason } => {
                write!(f, "invalid asset path {path:?}: {reason}")
            }
            PackError::DuplicatePath { path } => write!(f, "duplicate asset path {path:?}"),
            PackError::UnsortedToc { path, previous } => {
                write!(f, "unsorted TOC: {path:?} must follow {previous:?}")
            }
            PackError::InvalidEntry { path, reason } => {
                write!(f, "invalid entry {path:?}: {reason}")
            }
            PackError::EntryTooLarge { path, raw_len, max } => {
                write!(f, "entry {path:?} raw length {raw_len} exceeds limit {max}")
            }
            PackError::OutOfBoundsOffset { path, offset, len, limit } => {
                write!(f, "entry {path:?} range [{offset}..+{len}] exceeds bound {limit}")
            }
            PackError::OverlappingEntries { path, offset, previous_end } => {
                write!(f, "entry {path:?} at offset {offset} overlaps previous payload ending at {previous_end}")
            }
            PackError::CorruptEntry { path, expected_crc: Some(exp), actual_crc: Some(act), reason } => {
                write!(f, "corrupt entry {path:?} (expected crc {exp:#010x}, actual {act:#010x}): {reason}")
            }
            PackError::CorruptEntry { path, reason, .. } => {
                write!(f, "corrupt entry {path:?}: {reason}")
            }
            PackError::NotFound { path } => write!(f, "asset not found: {path:?}"),
            PackError::InvalidUtf8 { path, message } => {
                write!(f, "asset {path:?} is not valid UTF-8: {message}")
            }
            PackError::InvalidSeal { message } => write!(f, "invalid seal: {message}"),
            PackError::SealFailed { os_err_code, message, os_code } => {
                write!(f, "OS SHA-256 seal failed ({os_err_code}): {message}")?;
                if let Some(code) = os_code {
                    write!(f, " (OS code {code:#x})")?;
                }
                Ok(())
            }
            PackError::InvalidLicenseManifest { message } => {
                write!(f, "invalid licence manifest: {message}")
            }
            PackError::LicenseAuditFailed(audit) => {
                write!(
                    f,
                    "licence audit refused export: {} missing, {} invalid (out of {} assets)",
                    audit.missing.len(),
                    audit.invalid.len(),
                    audit.total_files,
                )
            }
        }
    }
}

impl std::error::Error for PackError {}
