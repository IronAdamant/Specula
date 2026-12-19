//! `SPAK` v1 binary container layout, constants, header/TOC encoding, and hostile-pack validation.
//!
//! Layout on disk (little-endian throughout, zero timestamps):
//! ```text
//! [0 .. 40)                       PackHeader (40 bytes)
//! [40 .. toc_offset)              Entry payload blobs in canonical lexicographic path order
//! [toc_offset .. toc_offset+len)  Table of Contents (entry_count records), CRC-32 protected
//! ```
//!
//! Header fields (40 bytes):
//! - `magic`: `[u8; 8] = *b"SPAK\0\x01\0\0"`
//! - `flags`: `u32` (bit 0 = [`FLAG_DELTA`]; all other bits must be 0)
//! - `entry_count`: `u32` (`<= MAX_ENTRIES`)
//! - `toc_offset`: `u64`
//! - `toc_len`: `u64`
//! - `toc_crc32`: `u32` (IEEE CRC-32 over raw TOC bytes)
//! - `reserved`: `u32` (must be 0 in v1)
//!
//! TOC entry record (34 + `path_len` bytes):
//! - `path_len`: `u16`
//! - `path`: `[u8; path_len]` (UTF-8 canonical relative path)
//! - `op`: `u8` (`0` = Put, `1` = Tombstone)
//! - `compression`: `u8` (`0` = Stored, `1` = Deflate)
//! - `reserved_entry`: `u16` (must be 0 in v1)
//! - `offset`: `u64`
//! - `packed_len`: `u64`
//! - `raw_len`: `u64`
//! - `raw_crc32`: `u32`

use crate::error::PackError;
use crate::path::{validate_asset_path, MAX_PATH_LEN};
use specula_core::bytes::{ByteReader, ByteWriter};
use specula_core::checksum::crc32;
use std::collections::BTreeSet;

/// SPAK v1 file magic (`"SPAK"`, version bytes `\0\x01\0\0`).
pub const MAGIC: [u8; 8] = *b"SPAK\0\x01\0\0";

/// Exact byte length of [`PackHeader`].
pub const HEADER_LEN: usize = 40;

/// Header flag bit 0: archive is a delta patch (may contain tombstones and partial overrides).
pub const FLAG_DELTA: u32 = 1 << 0;

/// Bitmask of all defined SPAK v1 flags.
pub const KNOWN_FLAGS: u32 = FLAG_DELTA;

/// Hard cap on entries per pack (`65_536`).
pub const MAX_ENTRIES: u32 = 65_536;

/// Hard cap on a single entry's uncompressed byte size (`256 MiB`).
pub const MAX_ENTRY_RAW_LEN: u64 = 256 * 1024 * 1024;

/// Hard cap on the sum of all entries' uncompressed byte sizes across one pack (`4 GiB`).
pub const MAX_TOTAL_RAW_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Hard cap on TOC size (`80 MiB`, comfortably holding 65,536 max-length paths).
pub const MAX_TOC_LEN: u64 = 80 * 1024 * 1024;

/// Minimum encoded byte length of one TOC record (34 fixed bytes + 1-byte path).
pub const MIN_TOC_ENTRY_LEN: u64 = 35;

/// Operation carried by a TOC entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum EntryOp {
    /// Entry supplies file contents (stored or deflated).
    Put = 0,
    /// Entry hides any file at the same path in lower layers of a [`crate::PackStack`].
    Tombstone = 1,
}

impl EntryOp {
    pub fn from_u8(v: u8, path: &str) -> Result<EntryOp, PackError> {
        match v {
            0 => Ok(EntryOp::Put),
            1 => Ok(EntryOp::Tombstone),
            other => Err(PackError::InvalidEntry {
                path: path.to_owned(),
                reason: format!("unknown entry op {other}"),
            }),
        }
    }
}

/// Payload compression codec for a `Put` entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Compression {
    /// Payload bytes are stored verbatim (`packed_len == raw_len`).
    Stored = 0,
    /// Payload bytes are a raw RFC 1951 DEFLATE stream (`specula_core::deflate`).
    Deflate = 1,
}

impl Compression {
    pub fn from_u8(v: u8, path: &str) -> Result<Compression, PackError> {
        match v {
            0 => Ok(Compression::Stored),
            1 => Ok(Compression::Deflate),
            other => Err(PackError::InvalidEntry {
                path: path.to_owned(),
                reason: format!("unknown compression codec {other}"),
            }),
        }
    }
}

/// Fixed 40-byte SPAK v1 file header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackHeader {
    pub flags: u32,
    pub entry_count: u32,
    pub toc_offset: u64,
    pub toc_len: u64,
    pub toc_crc32: u32,
    pub reserved: u32,
}

impl PackHeader {
    /// True when bit 0 (`FLAG_DELTA`) is set.
    pub fn is_delta(&self) -> bool {
        self.flags & FLAG_DELTA != 0
    }

    /// Encode this header to its exact 40-byte little-endian representation.
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut w = ByteWriter::with_capacity(HEADER_LEN);
        w.raw(&MAGIC);
        w.u32(self.flags);
        w.u32(self.entry_count);
        w.u64(self.toc_offset);
        w.u64(self.toc_len);
        w.u32(self.toc_crc32);
        w.u32(self.reserved);
        let bytes = w.into_bytes();
        let mut out = [0u8; HEADER_LEN];
        out.copy_from_slice(&bytes);
        out
    }

    /// Decode and validate a 40-byte SPAK v1 header against `file_len`.
    pub fn decode(bytes: &[u8], file_len: u64) -> Result<PackHeader, PackError> {
        if bytes.len() < HEADER_LEN || file_len < HEADER_LEN as u64 {
            return Err(PackError::TruncatedHeader {
                actual_len: file_len.min(bytes.len() as u64),
                required_len: HEADER_LEN as u64,
            });
        }
        let mut magic = [0u8; 8];
        magic.copy_from_slice(&bytes[..8]);
        if magic != MAGIC {
            return Err(PackError::BadMagic { found: magic });
        }
        let mut r = ByteReader::new(&bytes[8..HEADER_LEN]);
        let flags = r.u32("flags").expect("40-byte header slice");
        let entry_count = r.u32("entry_count").expect("40-byte header slice");
        let toc_offset = r.u64("toc_offset").expect("40-byte header slice");
        let toc_len = r.u64("toc_len").expect("40-byte header slice");
        let toc_crc32 = r.u32("toc_crc32").expect("40-byte header slice");
        let reserved = r.u32("reserved").expect("40-byte header slice");

        if flags & !KNOWN_FLAGS != 0 {
            return Err(PackError::UnsupportedFlags { flags });
        }
        if reserved != 0 {
            return Err(PackError::InvalidHeader {
                reason: format!("reserved header field must be 0, found {reserved:#010x}"),
            });
        }
        if entry_count > MAX_ENTRIES {
            return Err(PackError::TooManyEntries {
                count: entry_count,
                max: MAX_ENTRIES,
            });
        }
        if toc_offset < HEADER_LEN as u64 {
            return Err(PackError::InvalidTocBounds {
                toc_offset,
                toc_len,
                file_len,
            });
        }
        if toc_len > MAX_TOC_LEN {
            return Err(PackError::InvalidTocBounds {
                toc_offset,
                toc_len,
                file_len,
            });
        }
        let Some(toc_end) = toc_offset.checked_add(toc_len) else {
            return Err(PackError::InvalidTocBounds {
                toc_offset,
                toc_len,
                file_len,
            });
        };
        if toc_end > file_len {
            return Err(PackError::TruncatedToc {
                toc_offset,
                toc_len,
                file_len,
                reason: format!("TOC ends at byte {toc_end}, past EOF {file_len}"),
            });
        }
        if toc_end < file_len {
            return Err(PackError::InvalidTocBounds {
                toc_offset,
                toc_len,
                file_len,
            });
        }
        let min_needed = u64::from(entry_count).saturating_mul(MIN_TOC_ENTRY_LEN);
        if toc_len < min_needed {
            return Err(PackError::TruncatedToc {
                toc_offset,
                toc_len,
                file_len,
                reason: format!(
                    "TOC length {toc_len} cannot hold {entry_count} entries (need at least {min_needed} bytes)"
                ),
            });
        }

        Ok(PackHeader {
            flags,
            entry_count,
            toc_offset,
            toc_len,
            toc_crc32,
            reserved,
        })
    }
}

/// Metadata for a single entry in a SPAK v1 Table of Contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackEntry {
    pub path: String,
    pub op: EntryOp,
    pub compression: Compression,
    pub offset: u64,
    pub packed_len: u64,
    pub raw_len: u64,
    pub raw_crc32: u32,
}

/// Encode a sorted list of [`PackEntry`] records into canonical TOC bytes.
pub fn encode_toc(entries: &[PackEntry]) -> Result<Vec<u8>, PackError> {
    if entries.len() > MAX_ENTRIES as usize {
        return Err(PackError::TooManyEntries {
            count: u32::try_from(entries.len()).unwrap_or(u32::MAX),
            max: MAX_ENTRIES,
        });
    }
    let mut w = ByteWriter::with_capacity(entries.len() * 64);
    for entry in entries {
        validate_asset_path(&entry.path)?;
        let path_bytes = entry.path.as_bytes();
        let path_len = u16::try_from(path_bytes.len()).map_err(|_| PackError::InvalidPath {
            path: entry.path.clone(),
            reason: format!("path length {} exceeds u16", path_bytes.len()),
        })?;
        w.u16(path_len);
        w.raw(path_bytes);
        w.u8(entry.op as u8);
        w.u8(entry.compression as u8);
        w.u16(0); // reserved_entry
        w.u64(entry.offset);
        w.u64(entry.packed_len);
        w.u64(entry.raw_len);
        w.u32(entry.raw_crc32);
    }
    Ok(w.into_bytes())
}

/// Decode and strictly validate a TOC buffer against `header`.
pub fn decode_toc(header: &PackHeader, toc_bytes: &[u8]) -> Result<Vec<PackEntry>, PackError> {
    if header.flags & !KNOWN_FLAGS != 0 {
        return Err(PackError::UnsupportedFlags { flags: header.flags });
    }
    if header.reserved != 0 {
        return Err(PackError::InvalidHeader {
            reason: format!("reserved header field must be 0, found {:#010x}", header.reserved),
        });
    }
    if header.entry_count > MAX_ENTRIES {
        return Err(PackError::TooManyEntries {
            count: header.entry_count,
            max: MAX_ENTRIES,
        });
    }
    if header.toc_offset < HEADER_LEN as u64
        || header.toc_len > MAX_TOC_LEN
        || header.toc_offset.checked_add(header.toc_len).is_none()
    {
        return Err(PackError::InvalidTocBounds {
            toc_offset: header.toc_offset,
            toc_len: header.toc_len,
            file_len: header.toc_offset.saturating_add(header.toc_len),
        });
    }
    let min_needed = u64::from(header.entry_count).saturating_mul(MIN_TOC_ENTRY_LEN);
    if header.toc_len < min_needed {
        return Err(PackError::TruncatedToc {
            toc_offset: header.toc_offset,
            toc_len: header.toc_len,
            file_len: header.toc_offset.saturating_add(header.toc_len),
            reason: format!(
                "TOC length {} cannot hold {} entries (need at least {min_needed} bytes)",
                header.toc_len, header.entry_count
            ),
        });
    }
    if toc_bytes.len() as u64 != header.toc_len {
        return Err(PackError::TruncatedToc {
            toc_offset: header.toc_offset,
            toc_len: header.toc_len,
            file_len: header.toc_offset.saturating_add(toc_bytes.len() as u64),
            reason: format!("read {} TOC bytes, header declares {}", toc_bytes.len(), header.toc_len),
        });
    }
    let actual_crc = crc32(toc_bytes);
    if actual_crc != header.toc_crc32 {
        return Err(PackError::CorruptToc {
            expected_crc: header.toc_crc32,
            actual_crc,
            reason: "TOC CRC-32 mismatch".into(),
        });
    }

    let count = header.entry_count as usize;
    let mut r = ByteReader::new(toc_bytes);
    let mut entries = Vec::with_capacity(count);
    let mut spans: Vec<(u64, u64, usize)> = Vec::with_capacity(count);
    let mut seen_lower: BTreeSet<String> = BTreeSet::new();
    let mut total_raw_bytes: u64 = 0;

    for idx in 0..count {
        let entry = decode_one_entry(header, &mut r)?;
        if let Some(prev) = entries.last() {
            let prev: &PackEntry = prev;
            match prev.path.as_str().cmp(entry.path.as_str()) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => {
                    return Err(PackError::DuplicatePath { path: entry.path });
                }
                std::cmp::Ordering::Greater => {
                    return Err(PackError::UnsortedToc {
                        path: entry.path,
                        previous: prev.path.clone(),
                    });
                }
            }
        }
        let lower = entry.path.to_ascii_lowercase();
        if !seen_lower.insert(lower) {
            return Err(PackError::DuplicatePath { path: entry.path });
        }
        total_raw_bytes = total_raw_bytes
            .checked_add(entry.raw_len)
            .filter(|&sum| sum <= MAX_TOTAL_RAW_BYTES)
            .ok_or_else(|| PackError::EntryTooLarge {
                path: entry.path.clone(),
                raw_len: total_raw_bytes.saturating_add(entry.raw_len),
                max: MAX_TOTAL_RAW_BYTES,
            })?;
        if entry.op == EntryOp::Put && entry.packed_len > 0 {
            spans.push((entry.offset, entry.offset + entry.packed_len, idx));
        }
        entries.push(entry);
    }

    if r.remaining() != 0 {
        return Err(PackError::CorruptToc {
            expected_crc: header.toc_crc32,
            actual_crc,
            reason: format!("{} unexpected trailing bytes inside TOC", r.remaining()),
        });
    }

    // Verify no two payload ranges overlap or alias the same bytes, and no unreferenced gaps exist.
    spans.sort_unstable_by_key(|&(start, end, _)| (start, end));
    for pair in spans.windows(2) {
        let (_, prev_end, _) = pair[0];
        let (cur_start, _, cur_idx) = pair[1];
        if cur_start < prev_end {
            return Err(PackError::OverlappingEntries {
                path: entries[cur_idx].path.clone(),
                offset: cur_start,
                previous_end: prev_end,
            });
        }
    }
    let mut expected_cursor = HEADER_LEN as u64;
    for &(start, end, idx) in &spans {
        if start != expected_cursor {
            return Err(PackError::InvalidEntry {
                path: entries[idx].path.clone(),
                reason: format!(
                    "unexpected payload gap before offset {start} (expected {expected_cursor})"
                ),
            });
        }
        expected_cursor = end;
    }
    if expected_cursor != header.toc_offset {
        return Err(PackError::InvalidHeader {
            reason: format!(
                "unreferenced bytes between payload end ({expected_cursor}) and TOC offset ({})",
                header.toc_offset
            ),
        });
    }

    Ok(entries)
}

fn decode_one_entry(header: &PackHeader, r: &mut ByteReader<'_>) -> Result<PackEntry, PackError> {
    let trunc = |field: &str| PackError::TruncatedToc {
        toc_offset: header.toc_offset,
        toc_len: header.toc_len,
        file_len: header.toc_offset.saturating_add(header.toc_len),
        reason: format!("unexpected end of TOC while reading {field}"),
    };

    let path_len = r.u16("path_len").map_err(|_| trunc("path_len"))? as usize;
    if path_len == 0 || path_len > MAX_PATH_LEN {
        return Err(PackError::InvalidPath {
            path: String::new(),
            reason: format!("path length {path_len} out of range 1..={MAX_PATH_LEN}"),
        });
    }
    let path_raw = r.raw("path", path_len).map_err(|_| trunc("path"))?;
    let path = std::str::from_utf8(path_raw)
        .map_err(|e| PackError::InvalidPath {
            path: String::from_utf8_lossy(path_raw).into_owned(),
            reason: format!("path is not valid UTF-8: {e}"),
        })?
        .to_owned();
    validate_asset_path(&path)?;

    let op_byte = r.u8("op").map_err(|_| trunc("op"))?;
    let comp_byte = r.u8("compression").map_err(|_| trunc("compression"))?;
    let reserved_entry = r.u16("reserved_entry").map_err(|_| trunc("reserved_entry"))?;
    let offset = r.u64("offset").map_err(|_| trunc("offset"))?;
    let packed_len = r.u64("packed_len").map_err(|_| trunc("packed_len"))?;
    let raw_len = r.u64("raw_len").map_err(|_| trunc("raw_len"))?;
    let raw_crc32 = r.u32("raw_crc32").map_err(|_| trunc("raw_crc32"))?;

    let op = EntryOp::from_u8(op_byte, &path)?;
    let compression = Compression::from_u8(comp_byte, &path)?;
    if reserved_entry != 0 {
        return Err(PackError::InvalidEntry {
            path,
            reason: format!("reserved entry field must be 0, found {reserved_entry:#06x}"),
        });
    }
    if raw_len > MAX_ENTRY_RAW_LEN {
        return Err(PackError::EntryTooLarge {
            path,
            raw_len,
            max: MAX_ENTRY_RAW_LEN,
        });
    }

    match op {
        EntryOp::Tombstone => {
            if !header.is_delta() {
                return Err(PackError::InvalidEntry {
                    path,
                    reason: "tombstone entry is only permitted in delta packs".into(),
                });
            }
            if compression != Compression::Stored
                || offset != 0
                || packed_len != 0
                || raw_len != 0
                || raw_crc32 != 0
            {
                return Err(PackError::InvalidEntry {
                    path,
                    reason: "tombstone entry must have Stored compression and zero offset/lengths/crc".into(),
                });
            }
        }
        EntryOp::Put => {
            if compression == Compression::Stored && packed_len != raw_len {
                return Err(PackError::InvalidEntry {
                    path,
                    reason: format!("stored entry packed_len ({packed_len}) != raw_len ({raw_len})"),
                });
            }
            if compression == Compression::Deflate {
                if packed_len == 0 {
                    return Err(PackError::InvalidEntry {
                        path,
                        reason: "deflated entry cannot have zero packed_len".into(),
                    });
                }
                if packed_len > MAX_ENTRY_RAW_LEN || packed_len > raw_len.saturating_add(64) {
                    return Err(PackError::InvalidEntry {
                        path,
                        reason: format!(
                            "deflated entry packed_len ({packed_len}) exceeds bound for raw_len ({raw_len})"
                        ),
                    });
                }
            }
            let end = offset.checked_add(packed_len).ok_or_else(|| PackError::OutOfBoundsOffset {
                path: path.clone(),
                offset,
                len: packed_len,
                limit: header.toc_offset,
            })?;
            if offset < HEADER_LEN as u64 || end > header.toc_offset {
                return Err(PackError::OutOfBoundsOffset {
                    path,
                    offset,
                    len: packed_len,
                    limit: header.toc_offset,
                });
            }
        }
    }

    Ok(PackEntry {
        path,
        op,
        compression,
        offset,
        packed_len,
        raw_len,
        raw_crc32,
    })
}
