//! Safe, hostile-input-hardened reader for SPAK v1 `.spak` archives.
//!
//! Opening a pack validates the 40-byte header, TOC bounds, TOC CRC-32, canonical path rules,
//! strict lexicographic ordering, entry count cap, single-entry size cap, and payload non-overlap
//! before any entry is served. Reading an entry enforces exact inflate output bounds and IEEE
//! CRC-32 verification (`PackError::CorruptEntry`).

use crate::error::PackError;
use crate::format::{decode_toc, Compression, EntryOp, PackEntry, PackHeader, HEADER_LEN};
use crate::path::validate_asset_path;
use specula_core::checksum::crc32;
use specula_core::deflate::decompress_exact_with_limit;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

enum Backing {
    File { path: PathBuf, file: Mutex<File> },
    Memory(Vec<u8>),
}

/// Validated reader for a single `.spak` file or in-memory `.spak` buffer.
pub struct PackReader {
    header: PackHeader,
    entries: Vec<PackEntry>,
    backing: Backing,
}

impl PackReader {
    /// Open and validate a `.spak` archive on disk.
    ///
    /// Only the 40-byte header and the TOC are loaded into memory; entry payloads are read on
    /// demand through a mutex-guarded file handle (`Send + Sync`).
    pub fn open(path: &Path) -> Result<PackReader, PackError> {
        let mut file = File::open(path).map_err(|e| PackError::io(Some(path), e))?;
        let file_len = file
            .metadata()
            .map_err(|e| PackError::io(Some(path), e))?
            .len();
        if file_len < HEADER_LEN as u64 {
            return Err(PackError::TruncatedHeader {
                actual_len: file_len,
                required_len: HEADER_LEN as u64,
            });
        }
        let mut hdr_buf = [0u8; HEADER_LEN];
        file.read_exact(&mut hdr_buf)
            .map_err(|e| PackError::io(Some(path), e))?;
        let header = PackHeader::decode(&hdr_buf, file_len)?;

        file.seek(SeekFrom::Start(header.toc_offset))
            .map_err(|e| PackError::io(Some(path), e))?;
        let toc_len = usize::try_from(header.toc_len).map_err(|_| PackError::InvalidTocBounds {
            toc_offset: header.toc_offset,
            toc_len: header.toc_len,
            file_len,
        })?;
        let mut toc_buf = vec![0u8; toc_len];
        file.read_exact(&mut toc_buf)
            .map_err(|e| PackError::io(Some(path), e))?;
        let entries = decode_toc(&header, &toc_buf)?;

        Ok(PackReader {
            header,
            entries,
            backing: Backing::File {
                path: path.to_path_buf(),
                file: Mutex::new(file),
            },
        })
    }

    /// Validate and open an in-memory `.spak` byte buffer.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<PackReader, PackError> {
        let file_len = bytes.len() as u64;
        let header = PackHeader::decode(&bytes, file_len)?;
        let start = header.toc_offset as usize;
        let end = start + header.toc_len as usize;
        let entries = decode_toc(&header, &bytes[start..end])?;
        Ok(PackReader {
            header,
            entries,
            backing: Backing::Memory(bytes),
        })
    }

    /// Decoded SPAK v1 header.
    pub fn header(&self) -> &PackHeader {
        &self.header
    }

    /// True when this pack carries `FLAG_DELTA`.
    pub fn is_delta(&self) -> bool {
        self.header.is_delta()
    }

    /// All TOC entries in verified canonical lexicographic path order.
    pub fn entries(&self) -> &[PackEntry] {
        &self.entries
    }

    /// Number of TOC entries (`Put` + `Tombstone`).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the pack has zero entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up TOC metadata for `path` via binary search.
    pub fn entry(&self, path: &str) -> Option<&PackEntry> {
        let idx = self.entries.binary_search_by(|e| e.path.as_str().cmp(path)).ok()?;
        self.entries.get(idx)
    }

    /// True when `path` is present as an active `Put` entry (not absent and not tombstoned).
    pub fn contains_put(&self, path: &str) -> bool {
        matches!(self.entry(path), Some(e) if e.op == EntryOp::Put)
    }

    /// Read, decompress (if deflated), and CRC-verify the bytes of `path`.
    pub fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError> {
        validate_asset_path(path)?;
        let entry = self
            .entry(path)
            .filter(|e| e.op == EntryOp::Put)
            .ok_or_else(|| PackError::NotFound { path: path.to_owned() })?;
        self.read_entry_bytes(entry)
    }

    /// Read a `Put` entry and decode it as UTF-8 text.
    pub fn read_text(&self, path: &str) -> Result<String, PackError> {
        let bytes = self.read_bytes(path)?;
        String::from_utf8(bytes).map_err(|e| PackError::InvalidUtf8 {
            path: path.to_owned(),
            message: e.to_string(),
        })
    }

    /// Verify every `Put` entry in the pack by decompressing and checking its CRC-32.
    pub fn verify_all(&self) -> Result<(), PackError> {
        for entry in &self.entries {
            if entry.op == EntryOp::Put {
                let _ = self.read_entry_bytes(entry)?;
            }
        }
        Ok(())
    }

    pub(crate) fn read_entry_bytes(&self, entry: &PackEntry) -> Result<Vec<u8>, PackError> {
        let packed = self.read_slice(entry.offset, entry.packed_len)?;
        let raw_cap = usize::try_from(entry.raw_len).map_err(|_| PackError::EntryTooLarge {
            path: entry.path.clone(),
            raw_len: entry.raw_len,
            max: crate::format::MAX_ENTRY_RAW_LEN,
        })?;
        let raw = match entry.compression {
            Compression::Stored => packed,
            Compression::Deflate => decompress_exact_with_limit(&packed, raw_cap).map_err(|e| {
                PackError::CorruptEntry {
                    path: entry.path.clone(),
                    expected_crc: Some(entry.raw_crc32),
                    actual_crc: None,
                    reason: format!("deflate inflate failed: {e}"),
                }
            })?,
        };
        if raw.len() as u64 != entry.raw_len {
            return Err(PackError::CorruptEntry {
                path: entry.path.clone(),
                expected_crc: Some(entry.raw_crc32),
                actual_crc: None,
                reason: format!(
                    "uncompressed length {} does not match header raw_len {}",
                    raw.len(),
                    entry.raw_len
                ),
            });
        }
        let actual_crc = crc32(&raw);
        if actual_crc != entry.raw_crc32 {
            return Err(PackError::CorruptEntry {
                path: entry.path.clone(),
                expected_crc: Some(entry.raw_crc32),
                actual_crc: Some(actual_crc),
                reason: "entry CRC-32 mismatch".into(),
            });
        }
        Ok(raw)
    }

    fn read_slice(&self, offset: u64, len: u64) -> Result<Vec<u8>, PackError> {
        let len_usize = usize::try_from(len).map_err(|_| PackError::InvalidHeader {
            reason: format!("slice length {len} exceeds addressable memory"),
        })?;
        if len_usize == 0 {
            return Ok(Vec::new());
        }
        match &self.backing {
            Backing::Memory(buf) => {
                let start = usize::try_from(offset).map_err(|_| PackError::InvalidHeader {
                    reason: format!("slice offset {offset} exceeds addressable memory"),
                })?;
                let end = start.checked_add(len_usize).ok_or_else(|| PackError::InvalidHeader {
                    reason: "slice range overflow".into(),
                })?;
                buf.get(start..end).map(|s| s.to_vec()).ok_or_else(|| PackError::InvalidHeader {
                    reason: format!("slice [{start}..{end}] outside buffer of len {}", buf.len()),
                })
            }
            Backing::File { path, file } => {
                let mut guard = file.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .seek(SeekFrom::Start(offset))
                    .map_err(|e| PackError::io(Some(path), e))?;
                let mut out = vec![0u8; len_usize];
                guard
                    .read_exact(&mut out)
                    .map_err(|e| PackError::io(Some(path), e))?;
                Ok(out)
            }
        }
    }
}
