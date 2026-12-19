//! Deterministic SPAK v1 pack writer and delta-patch builder.
//!
//! Identical input files always yield bit-for-bit identical `.spak` output:
//! - entries are ordered strictly by canonical UTF-8 byte order (`BTreeMap`);
//! - zero wall-clock timestamps or OS metadata enter the container;
//! - DEFLATE compression uses `specula_core::deflate::compress`, whose band layout is independent
//!   of CPU core count;
//! - pre-compressed formats (`.png`, `.ogg`, `.glb`, `.jpg`, `.jpeg`) and incompressible entries
//!   automatically fall back to `Compression::Stored`.

use crate::error::PackError;
use crate::format::{
    encode_toc, Compression, EntryOp, PackEntry, PackHeader, FLAG_DELTA, HEADER_LEN, MAX_ENTRIES,
    MAX_ENTRY_RAW_LEN, MAX_TOTAL_RAW_BYTES,
};
use crate::path::{should_store_uncompressed, validate_asset_path, walk_shippable_files};
use crate::reader::PackReader;
use specula_core::checksum::crc32;
use specula_core::deflate::{compress, Level};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

/// Configuration for building a `.spak` archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackOptions {
    /// DEFLATE compression effort for compressible entries.
    pub compression_level: Level,
    /// Mark the archive with [`FLAG_DELTA`] (automatically enabled if any tombstone is added).
    pub delta: bool,
}

impl Default for PackOptions {
    fn default() -> PackOptions {
        PackOptions {
            compression_level: Level::Default,
            delta: false,
        }
    }
}

/// Summary statistics from writing a `.spak` archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackStats {
    pub entry_count: u32,
    pub put_count: u32,
    pub tombstone_count: u32,
    pub stored_count: u32,
    pub deflated_count: u32,
    pub raw_bytes: u64,
    pub packed_bytes: u64,
    pub total_bytes: u64,
    pub toc_crc32: u32,
}

impl PackStats {
    /// Ratio of total `.spak` bytes to total uncompressed asset bytes (`0.0` when `raw_bytes == 0`).
    pub fn pack_ratio(&self) -> f64 {
        if self.raw_bytes == 0 {
            0.0
        } else {
            self.total_bytes as f64 / self.raw_bytes as f64
        }
    }
}

/// Summary statistics from building a delta `.spak` against a base pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeltaStats {
    pub added: u32,
    pub modified: u32,
    pub deleted: u32,
    pub unchanged: u32,
    pub pack: PackStats,
}

enum StagedItem {
    Put(Vec<u8>),
    Tombstone,
}

/// Deterministic in-memory builder for SPAK v1 archives (base packs, delta patches, and mod packs).
pub struct PackBuilder {
    options: PackOptions,
    items: BTreeMap<String, StagedItem>,
}

impl Default for PackBuilder {
    fn default() -> PackBuilder {
        PackBuilder::new()
    }
}

impl PackBuilder {
    /// Start an empty base pack builder (`delta = false`, `Level::Default`).
    pub fn new() -> PackBuilder {
        PackBuilder::with_options(PackOptions::default())
    }

    /// Start an empty delta pack builder (`FLAG_DELTA` set).
    pub fn new_delta() -> PackBuilder {
        PackBuilder::with_options(PackOptions {
            delta: true,
            ..PackOptions::default()
        })
    }

    /// Start an empty builder with explicit [`PackOptions`].
    pub fn with_options(options: PackOptions) -> PackBuilder {
        PackBuilder {
            options,
            items: BTreeMap::new(),
        }
    }

    /// Stage a file payload at canonical relative `path`.
    pub fn add_bytes(&mut self, path: impl Into<String>, data: Vec<u8>) -> Result<&mut Self, PackError> {
        let path = path.into();
        validate_asset_path(&path)?;
        let raw_len = data.len() as u64;
        if raw_len > MAX_ENTRY_RAW_LEN {
            return Err(PackError::EntryTooLarge {
                path,
                raw_len,
                max: MAX_ENTRY_RAW_LEN,
            });
        }
        if self.items.keys().any(|k| k.eq_ignore_ascii_case(&path)) {
            return Err(PackError::DuplicatePath { path });
        }
        if self.items.len() >= MAX_ENTRIES as usize {
            return Err(PackError::TooManyEntries {
                count: (self.items.len() + 1) as u32,
                max: MAX_ENTRIES,
            });
        }
        self.items.insert(path, StagedItem::Put(data));
        Ok(self)
    }

    /// Stage a tombstone hiding `path` in lower pack layers (automatically sets `FLAG_DELTA`).
    pub fn add_tombstone(&mut self, path: impl Into<String>) -> Result<&mut Self, PackError> {
        let path = path.into();
        validate_asset_path(&path)?;
        if self.items.keys().any(|k| k.eq_ignore_ascii_case(&path)) {
            return Err(PackError::DuplicatePath { path });
        }
        if self.items.len() >= MAX_ENTRIES as usize {
            return Err(PackError::TooManyEntries {
                count: (self.items.len() + 1) as u32,
                max: MAX_ENTRIES,
            });
        }
        self.options.delta = true;
        self.items.insert(path, StagedItem::Tombstone);
        Ok(self)
    }

    /// Stage every shippable file under `root` (skipping hidden/cache junk).
    pub fn add_dir(&mut self, root: &Path) -> Result<&mut Self, PackError> {
        let files = walk_shippable_files(root)?;
        for (rel, disk_path) in files {
            let data = fs::read(&disk_path).map_err(|e| PackError::io(Some(&disk_path), e))?;
            self.add_bytes(rel, data)?;
        }
        Ok(self)
    }

    /// Number of staged entries (`Put` + `Tombstone`).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when no entries have been staged.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Encode the complete `.spak` archive into memory.
    pub fn build_bytes(&self) -> Result<(Vec<u8>, PackStats), PackError> {
        let mut out = Vec::new();
        let stats = self.write_to(&mut out)?;
        Ok((out, stats))
    }

    /// Encode the complete `.spak` archive into any [`Write`] sink.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<PackStats, PackError> {
        let entry_count = u32::try_from(self.items.len()).map_err(|_| PackError::TooManyEntries {
            count: u32::MAX,
            max: MAX_ENTRIES,
        })?;
        if entry_count > MAX_ENTRIES {
            return Err(PackError::TooManyEntries {
                count: entry_count,
                max: MAX_ENTRIES,
            });
        }

        let mut entries = Vec::with_capacity(self.items.len());
        let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(self.items.len());
        let mut cursor = HEADER_LEN as u64;
        let mut put_count = 0u32;
        let mut tombstone_count = 0u32;
        let mut stored_count = 0u32;
        let mut deflated_count = 0u32;
        let mut raw_bytes = 0u64;
        let mut packed_bytes = 0u64;

        for (path, item) in &self.items {
            match item {
                StagedItem::Tombstone => {
                    tombstone_count += 1;
                    entries.push(PackEntry {
                        path: path.clone(),
                        op: EntryOp::Tombstone,
                        compression: Compression::Stored,
                        offset: 0,
                        packed_len: 0,
                        raw_len: 0,
                        raw_crc32: 0,
                    });
                }
                StagedItem::Put(raw) => {
                    put_count += 1;
                    let raw_len = raw.len() as u64;
                    let raw_crc32 = crc32(raw);
                    let (compression, packed) = pack_payload(path, raw, self.options.compression_level);
                    let packed_len = packed.len() as u64;
                    match compression {
                        Compression::Stored => stored_count += 1,
                        Compression::Deflate => deflated_count += 1,
                    }
                    let offset = cursor;
                    cursor = cursor.checked_add(packed_len).ok_or_else(|| PackError::InvalidHeader {
                        reason: "pack size overflowed u64".into(),
                    })?;
                    raw_bytes = raw_bytes
                        .checked_add(raw_len)
                        .filter(|&sum| sum <= MAX_TOTAL_RAW_BYTES)
                        .ok_or_else(|| PackError::EntryTooLarge {
                            path: path.clone(),
                            raw_len: raw_bytes.saturating_add(raw_len),
                            max: MAX_TOTAL_RAW_BYTES,
                        })?;
                    packed_bytes = packed_bytes.saturating_add(packed_len);
                    entries.push(PackEntry {
                        path: path.clone(),
                        op: EntryOp::Put,
                        compression,
                        offset,
                        packed_len,
                        raw_len,
                        raw_crc32,
                    });
                    payloads.push(packed);
                }
            }
        }

        let toc_bytes = encode_toc(&entries)?;
        let toc_offset = cursor;
        let toc_len = toc_bytes.len() as u64;
        let toc_crc32 = crc32(&toc_bytes);
        let flags = if self.options.delta || tombstone_count > 0 {
            FLAG_DELTA
        } else {
            0
        };
        let header = PackHeader {
            flags,
            entry_count,
            toc_offset,
            toc_len,
            toc_crc32,
            reserved: 0,
        };

        writer.write_all(&header.encode()).map_err(|e| PackError::io(None, e))?;
        for blob in &payloads {
            writer.write_all(blob).map_err(|e| PackError::io(None, e))?;
        }
        writer.write_all(&toc_bytes).map_err(|e| PackError::io(None, e))?;
        writer.flush().map_err(|e| PackError::io(None, e))?;

        let total_bytes = toc_offset.saturating_add(toc_len);
        Ok(PackStats {
            entry_count,
            put_count,
            tombstone_count,
            stored_count,
            deflated_count,
            raw_bytes,
            packed_bytes,
            total_bytes,
            toc_crc32,
        })
    }

    /// Write the complete `.spak` archive to `out_path`, creating parent folders if needed.
    pub fn write_file(&self, out_path: &Path) -> Result<PackStats, PackError> {
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| PackError::io(Some(parent), e))?;
        }
        let file = File::create(out_path).map_err(|e| PackError::io(Some(out_path), e))?;
        let mut buf = BufWriter::new(file);
        self.write_to(&mut buf).map_err(|err| match err {
            PackError::Io { path: None, message } => PackError::Io {
                path: Some(out_path.display().to_string()),
                message,
            },
            other => other,
        })
    }
}

/// Pack every shippable file under `src_dir` into a deterministic base `.spak` at `out_path`.
pub fn pack_dir(src_dir: &Path, out_path: &Path) -> Result<PackStats, PackError> {
    pack_dir_with_options(src_dir, out_path, PackOptions::default())
}

/// Pack every shippable file under `src_dir` with explicit [`PackOptions`].
pub fn pack_dir_with_options(
    src_dir: &Path,
    out_path: &Path,
    options: PackOptions,
) -> Result<PackStats, PackError> {
    let mut builder = PackBuilder::with_options(options);
    builder.add_dir(src_dir)?;
    builder.write_file(out_path)
}

/// Compute a compact delta `.spak` transforming `base` into the directory state at `new_dir`.
///
/// Only added/modified files are emitted as `Put` entries, and files present in `base` but absent
/// in `new_dir` are emitted as `Tombstone` entries. Unchanged files are omitted.
pub fn diff_to_delta(base: &PackReader, new_dir: &Path, out_path: &Path) -> Result<DeltaStats, PackError> {
    let (builder, added, modified, deleted, unchanged) = stage_delta(base, new_dir, Level::Default)?;
    let pack = builder.write_file(out_path)?;
    Ok(DeltaStats {
        added,
        modified,
        deleted,
        unchanged,
        pack,
    })
}

/// In-memory variant of [`diff_to_delta`] returning the raw `.spak` bytes and [`DeltaStats`].
pub fn diff_to_delta_bytes(base: &PackReader, new_dir: &Path) -> Result<(Vec<u8>, DeltaStats), PackError> {
    let (builder, added, modified, deleted, unchanged) = stage_delta(base, new_dir, Level::Default)?;
    let (bytes, pack) = builder.build_bytes()?;
    Ok((
        bytes,
        DeltaStats {
            added,
            modified,
            deleted,
            unchanged,
            pack,
        },
    ))
}

fn stage_delta(
    base: &PackReader,
    new_dir: &Path,
    level: Level,
) -> Result<(PackBuilder, u32, u32, u32, u32), PackError> {
    let new_files = walk_shippable_files(new_dir)?;
    let mut builder = PackBuilder::with_options(PackOptions {
        compression_level: level,
        delta: true,
    });
    let (mut added, mut modified, mut deleted, mut unchanged) = (0u32, 0u32, 0u32, 0u32);

    for (rel, disk_path) in &new_files {
        let new_bytes = fs::read(disk_path).map_err(|e| PackError::io(Some(disk_path), e))?;
        match base.entry(rel) {
            Some(existing) if existing.op == EntryOp::Put => {
                let new_crc = crc32(&new_bytes);
                let same = existing.raw_len == new_bytes.len() as u64
                    && existing.raw_crc32 == new_crc
                    && base.read_bytes(rel)? == new_bytes;
                if same {
                    unchanged += 1;
                } else {
                    modified += 1;
                    builder.add_bytes(rel.clone(), new_bytes)?;
                }
            }
            _ => {
                added += 1;
                builder.add_bytes(rel.clone(), new_bytes)?;
            }
        }
    }

    for entry in base.entries() {
        if entry.op == EntryOp::Put && !new_files.contains_key(&entry.path) {
            deleted += 1;
            builder.add_tombstone(entry.path.clone())?;
        }
    }

    Ok((builder, added, modified, deleted, unchanged))
}

fn pack_payload(path: &str, raw: &[u8], level: Level) -> (Compression, Vec<u8>) {
    if raw.is_empty() || should_store_uncompressed(path) {
        return (Compression::Stored, raw.to_vec());
    }
    let deflated = compress(raw, level);
    if deflated.len() < raw.len() {
        (Compression::Deflate, deflated)
    } else {
        (Compression::Stored, raw.to_vec())
    }
}
