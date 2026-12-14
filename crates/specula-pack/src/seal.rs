//! Optional OS SHA-256 pack seal (`seal_pack` / `verify_seal`).
//!
//! Per AGENTS.md rule 12, cryptography is never hand-rolled: digests come exclusively from the
//! operating system via `specula_sys::digest::sha256` (CNG `bcrypt.dll` on Windows). On platforms
//! where no OS SHA-256 backend is wired yet, both functions honestly return
//! [`SealStatus::UnsupportedPlatform`] rather than silently faking verification.

use crate::error::PackError;
use crate::format::PackHeader;
use specula_core::Json;
use specula_sys::digest;
use std::fs;
use std::path::Path;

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
pub fn seal_pack(pack_path: &Path) -> Result<SealStatus, PackError> {
    let bytes = fs::read(pack_path).map_err(|e| PackError::io(Some(pack_path), e))?;
    seal_bytes(&bytes)
}

/// Compute an OS SHA-256 seal for in-memory `.spak` bytes.
pub fn seal_bytes(bytes: &[u8]) -> Result<SealStatus, PackError> {
    let header = PackHeader::decode(bytes, bytes.len() as u64)?;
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
pub fn verify_seal(pack_path: &Path, expected_sha256_hex: &str) -> Result<SealStatus, PackError> {
    validate_sha256_hex(expected_sha256_hex)?;
    let bytes = fs::read(pack_path).map_err(|e| PackError::io(Some(pack_path), e))?;
    verify_seal_bytes(&bytes, expected_sha256_hex)
}

/// Verify in-memory `.spak` bytes against `expected_sha256_hex` using OS SHA-256.
pub fn verify_seal_bytes(bytes: &[u8], expected_sha256_hex: &str) -> Result<SealStatus, PackError> {
    validate_sha256_hex(expected_sha256_hex)?;
    let expected = expected_sha256_hex.to_ascii_lowercase();
    match seal_bytes(bytes)? {
        SealStatus::Verified(seal) => {
            if seal.sha256_hex == expected {
                Ok(SealStatus::Verified(seal))
            } else {
                Ok(SealStatus::Mismatch {
                    expected,
                    actual: seal.sha256_hex,
                })
            }
        }
        other => Ok(other),
    }
}

fn validate_sha256_hex(hex: &str) -> Result<(), PackError> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PackError::InvalidSeal {
            message: format!("expected 64 hex characters for SHA-256 digest, got {} bytes", hex.len()),
        });
    }
    Ok(())
}
