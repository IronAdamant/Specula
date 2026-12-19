//! Optional OS SHA-256 pack seal (`seal_pack` / `verify_seal`).
//!
//! Per AGENTS.md rule 12, cryptography is never hand-rolled: digests come exclusively from the
//! operating system via `specula_sys::digest::sha256` (CNG `bcrypt.dll` on Windows). On platforms
//! where no OS SHA-256 backend is wired yet, both functions honestly return
//! [`SealStatus::UnsupportedPlatform`] rather than silently faking verification.

use crate::error::PackError;
use crate::format::{decode_toc, PackHeader, HEADER_LEN};
use crate::reader::PackReader;
use specula_core::Json;
use specula_sys::digest;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Maximum `.spak` file size read for OS SHA-256 sealing/verification (`512 MiB`).
pub const MAX_SEAL_BYTES: u64 = 512 * 1024 * 1024;

/// Machine-readable OS SHA-256 seal record for a `.spak` archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackSeal {
    /// Lowercase 64-character SHA-256 hex digest of the entire `.spak` file.
    pub sha256_hex: String,
    /// Exact length of the `.spak` file in bytes.
    pub byte_len: u64,
    /// Entry count recorded in the SPAK header.
    pub entry_count: u32,
    /// TOC CRC-32 recorded in the SPAK header.
    pub toc_crc32: u32,
}

impl PackSeal {
    /// Serialize this seal to `specula.pack_seal.v1` JSON.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("format", Json::from("specula.pack_seal.v1")),
            ("sha256", Json::from(self.sha256_hex.as_str())),
            ("byte_len", Json::from(self.byte_len)),
            ("entry_count", Json::from(self.entry_count)),
            ("toc_crc32", Json::from(self.toc_crc32)),
        ])
    }

    /// Parse a `specula.pack_seal.v1` JSON object.
    pub fn from_json(json: &Json) -> Result<PackSeal, PackError> {
        let format = json
            .get("format")
            .and_then(Json::as_str)
            .ok_or_else(|| PackError::InvalidSeal {
                message: "missing string field \"format\"".into(),
            })?;
        if format != "specula.pack_seal.v1" {
            return Err(PackError::InvalidSeal {
                message: format!("unsupported seal format {format:?}"),
            });
        }
        let sha256_hex = json
            .get("sha256")
            .and_then(Json::as_str)
            .ok_or_else(|| PackError::InvalidSeal {
                message: "missing string field \"sha256\"".into(),
            })?;
        validate_sha256_hex(sha256_hex)?;
        let byte_len = json
            .get("byte_len")
            .and_then(Json::as_u64)
            .ok_or_else(|| PackError::InvalidSeal {
                message: "missing integer field \"byte_len\"".into(),
            })?;
        let entry_count = json
            .get("entry_count")
            .and_then(Json::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| PackError::InvalidSeal {
                message: "missing u32 field \"entry_count\"".into(),
            })?;
        let toc_crc32 = json
            .get("toc_crc32")
            .and_then(Json::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| PackError::InvalidSeal {
                message: "missing u32 field \"toc_crc32\"".into(),
            })?;
        Ok(PackSeal {
            sha256_hex: sha256_hex.to_ascii_lowercase(),
            byte_len,
            entry_count,
            toc_crc32,
        })
    }
}

/// Outcome of computing or verifying an OS SHA-256 pack seal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SealStatus {
    /// OS SHA-256 succeeded (and matched the expected digest when verifying).
    Verified(PackSeal),
    /// OS SHA-256 succeeded, but the archive's digest did not match the expected value.
    Mismatch { expected: String, actual: String },
    /// No OS SHA-256 backend is available on this platform (`specula_sys::digest::sha256`).
    UnsupportedPlatform,
}

/// Compute an OS SHA-256 seal for the `.spak` file at `pack_path`.
///
/// Validates the 40-byte SPAK header, file size cap ([`MAX_SEAL_BYTES`]), and TOC structure
/// directly from a single open file handle before reading the file body for OS SHA-256 hashing.
pub fn seal_pack(pack_path: &Path) -> Result<SealStatus, PackError> {
    let bytes = read_validated_pack_bytes(pack_path)?;
    seal_bytes(&bytes)
}

/// Compute an OS SHA-256 seal for in-memory `.spak` bytes after validating header and TOC.
pub fn seal_bytes(bytes: &[u8]) -> Result<SealStatus, PackError> {
    let header = validate_pack_bytes(bytes)?;
    match digest::sha256(bytes) {
        Ok(raw) => Ok(SealStatus::Verified(PackSeal {
            sha256_hex: digest::hex(&raw),
            byte_len: bytes.len() as u64,
            entry_count: header.entry_count,
            toc_crc32: header.toc_crc32,
        })),
        Err(e) if e.code == "unsupported" => Ok(SealStatus::UnsupportedPlatform),
        Err(e) => Err(PackError::SealFailed {
            os_err_code: e.code,
            message: e.message,
            os_code: e.os_code,
        }),
    }
}

/// Verify the `.spak` file at `pack_path` against `expected_sha256_hex` using OS SHA-256.
///
/// Follows authenticate-then-parse: enforces [`MAX_SEAL_BYTES`] from a single open handle,
/// compares OS SHA-256 against `expected_sha256_hex` first (reporting [`SealStatus::Mismatch`]
/// for any tampered header, payload, or TOC byte without trusting tampered structure), and only
/// parses the SPAK header and TOC after the cryptographic seal matches (or when OS SHA-256 is
/// unsupported on this platform).
pub fn verify_seal(pack_path: &Path, expected_sha256_hex: &str) -> Result<SealStatus, PackError> {
    validate_sha256_hex(expected_sha256_hex)?;
    let bytes = read_bounded_pack_bytes(pack_path)?;
    verify_seal_bytes(&bytes, expected_sha256_hex)
}

/// Verify `pack_path` against `expected_sha256_hex` and open a [`PackReader`] backed by those
/// exact verified bytes, eliminating TOCTOU races between verification and opening.
///
/// Follows authenticate-then-parse: compares OS SHA-256 against `expected_sha256_hex` before
/// parsing header/TOC so any tampered byte (header, payload, or TOC) returns
/// `Ok((SealStatus::Mismatch { .. }, None))`. Returns `Ok((SealStatus::Verified(seal), Some(reader)))`
/// only when OS SHA-256 matches and the SPAK header and TOC validate cleanly. On `Mismatch` or
/// `UnsupportedPlatform`, returns `None` for the reader.
pub fn verify_and_open(
    pack_path: &Path,
    expected_sha256_hex: &str,
) -> Result<(SealStatus, Option<PackReader>), PackError> {
    validate_sha256_hex(expected_sha256_hex)?;
    let bytes = read_bounded_pack_bytes(pack_path)?;
    let expected = expected_sha256_hex.to_ascii_lowercase();
    match digest::sha256(&bytes) {
        Ok(raw) => {
            let actual = digest::hex(&raw);
            if actual != expected {
                return Ok((SealStatus::Mismatch { expected, actual }, None));
            }
            let byte_len = bytes.len() as u64;
            let reader = PackReader::from_bytes(bytes)?;
            let header = *reader.header();
            Ok((
                SealStatus::Verified(PackSeal {
                    sha256_hex: actual,
                    byte_len,
                    entry_count: header.entry_count,
                    toc_crc32: header.toc_crc32,
                }),
                Some(reader),
            ))
        }
        Err(e) if e.code == "unsupported" => {
            let _ = validate_pack_bytes(&bytes)?;
            Ok((SealStatus::UnsupportedPlatform, None))
        }
        Err(e) => Err(PackError::SealFailed {
            os_err_code: e.code,
            message: e.message,
            os_code: e.os_code,
        }),
    }
}

/// Verify in-memory `.spak` bytes against `expected_sha256_hex` using OS SHA-256.
pub fn verify_seal_bytes(bytes: &[u8], expected_sha256_hex: &str) -> Result<SealStatus, PackError> {
    validate_sha256_hex(expected_sha256_hex)?;
    let expected = expected_sha256_hex.to_ascii_lowercase();
    match digest::sha256(bytes) {
        Ok(raw) => {
            let actual = digest::hex(&raw);
            if actual != expected {
                return Ok(SealStatus::Mismatch { expected, actual });
            }
            let header = validate_pack_bytes(bytes)?;
            Ok(SealStatus::Verified(PackSeal {
                sha256_hex: actual,
                byte_len: bytes.len() as u64,
                entry_count: header.entry_count,
                toc_crc32: header.toc_crc32,
            }))
        }
        Err(e) if e.code == "unsupported" => {
            let _ = validate_pack_bytes(bytes)?;
            Ok(SealStatus::UnsupportedPlatform)
        }
        Err(e) => Err(PackError::SealFailed {
            os_err_code: e.code,
            message: e.message,
            os_code: e.os_code,
        }),
    }
}

fn validate_pack_bytes(bytes: &[u8]) -> Result<PackHeader, PackError> {
    let header = PackHeader::decode(bytes, bytes.len() as u64)?;
    let toc_start = usize::try_from(header.toc_offset).map_err(|_| PackError::InvalidTocBounds {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len: bytes.len() as u64,
    })?;
    let toc_len = usize::try_from(header.toc_len).map_err(|_| PackError::InvalidTocBounds {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len: bytes.len() as u64,
    })?;
    let toc_end = toc_start.checked_add(toc_len).ok_or(PackError::InvalidTocBounds {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len: bytes.len() as u64,
    })?;
    let toc_slice = bytes.get(toc_start..toc_end).ok_or(PackError::InvalidTocBounds {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len: bytes.len() as u64,
    })?;
    let _entries = decode_toc(&header, toc_slice)?;
    Ok(header)
}

fn read_bounded_pack_bytes(pack_path: &Path) -> Result<Vec<u8>, PackError> {
    let mut file = File::open(pack_path).map_err(|e| PackError::io(Some(pack_path), e))?;
    let file_len = file
        .metadata()
        .map_err(|e| PackError::io(Some(pack_path), e))?
        .len();
    if file_len > MAX_SEAL_BYTES {
        return Err(PackError::InvalidHeader {
            reason: format!("pack file length {file_len} exceeds seal cap {MAX_SEAL_BYTES}"),
        });
    }
    read_exact_file_bytes(&mut file, pack_path, file_len)
}

fn read_validated_pack_bytes(pack_path: &Path) -> Result<Vec<u8>, PackError> {
    let mut file = File::open(pack_path).map_err(|e| PackError::io(Some(pack_path), e))?;
    let file_len = file
        .metadata()
        .map_err(|e| PackError::io(Some(pack_path), e))?
        .len();
    if file_len < HEADER_LEN as u64 {
        return Err(PackError::TruncatedHeader {
            actual_len: file_len,
            required_len: HEADER_LEN as u64,
        });
    }
    if file_len > MAX_SEAL_BYTES {
        return Err(PackError::InvalidHeader {
            reason: format!("pack file length {file_len} exceeds seal cap {MAX_SEAL_BYTES}"),
        });
    }
    let mut hdr_buf = [0u8; HEADER_LEN];
    file.read_exact(&mut hdr_buf)
        .map_err(|e| PackError::io(Some(pack_path), e))?;
    let header = PackHeader::decode(&hdr_buf, file_len)?;

    file.seek(SeekFrom::Start(header.toc_offset))
        .map_err(|e| PackError::io(Some(pack_path), e))?;
    let toc_len = usize::try_from(header.toc_len).map_err(|_| PackError::InvalidTocBounds {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len,
    })?;
    let mut toc_buf = vec![0u8; toc_len];
    file.read_exact(&mut toc_buf)
        .map_err(|e| PackError::io(Some(pack_path), e))?;
    let _entries = decode_toc(&header, &toc_buf)?;

    file.seek(SeekFrom::Start(0))
        .map_err(|e| PackError::io(Some(pack_path), e))?;
    read_exact_file_bytes(&mut file, pack_path, file_len)
}

fn read_exact_file_bytes(file: &mut File, pack_path: &Path, file_len: u64) -> Result<Vec<u8>, PackError> {
    let expected_len = usize::try_from(file_len).map_err(|_| PackError::InvalidHeader {
        reason: format!("pack file length {file_len} exceeds addressable memory"),
    })?;
    let mut out = Vec::with_capacity(expected_len);
    let mut chunk = [0u8; 64 * 1024];
    let mut limited = file.take(file_len.saturating_add(1));
    loop {
        let n = limited
            .read(&mut chunk)
            .map_err(|e| PackError::io(Some(pack_path), e))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..n]);
        if out.len() > expected_len {
            return Err(PackError::InvalidHeader {
                reason: "pack file grew concurrently while reading for seal verification".into(),
            });
        }
    }
    if out.len() != expected_len {
        return Err(PackError::InvalidHeader {
            reason: format!(
                "pack file changed size concurrently during seal read (expected {expected_len}, read {})",
                out.len()
            ),
        });
    }
    Ok(out)
}

fn validate_sha256_hex(hex: &str) -> Result<(), PackError> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PackError::InvalidSeal {
            message: format!("expected 64 hex characters for SHA-256 digest, got {} bytes", hex.len()),
        });
    }
    Ok(())
}
