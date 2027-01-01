//! Crash-safe `.scache` binary header envelope (`SPCLSTG1`) and zero-I/O path layout.

use std::path::{Path, PathBuf};

use specula_core::hash::StableHasher;

use super::StageId;

const DISK_MAGIC: [u8; 8] = *b"SPCLSTG1";
const DISK_FORMAT_VERSION: u32 = 2;
pub(super) const DISK_HEADER_BYTES: usize = 36;

/// Pure crash-safe disk cache codec & path layout for content-hashed stage blobs (magic,
/// format-version, stage, key, and payload-hash verification). Performs zero direct filesystem
/// I/O so callers route every write through the engine disk book (`disk_guard`).
#[derive(Clone, Debug)]
pub struct DiskStageCache { root: PathBuf }

impl DiskStageCache {
    pub fn new(root: impl Into<PathBuf>) -> Self { Self { root: root.into() } }
    pub fn root(&self) -> &Path { &self.root }
    pub fn entry_path(&self, stage: StageId, key: u64) -> PathBuf { self.root.join(format!("s{}_{:016x}.scache", stage.index(), key)) }

    pub fn encode_blob(stage: StageId, key: u64, payload: &[u8]) -> std::io::Result<Vec<u8>> {
        let len_u32 = u32::try_from(payload.len())
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "stage payload > 4 GiB"))?;
        let mut ph = StableHasher::with_seed(0x6469_736b_7374_6731);
        ph.write_bytes(payload);
        let payload_hash = ph.finish();
        let mut out = Vec::with_capacity(DISK_HEADER_BYTES + payload.len());
        out.extend_from_slice(&DISK_MAGIC);
        out.extend_from_slice(&DISK_FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&[stage.index() as u8, 0, 0, 0]);
        out.extend_from_slice(&key.to_le_bytes());
        out.extend_from_slice(&len_u32.to_le_bytes());
        out.extend_from_slice(&payload_hash.to_le_bytes());
        out.extend_from_slice(payload);
        Ok(out)
    }

    pub fn decode_blob(stage: StageId, key: u64, raw: &[u8]) -> Option<Vec<u8>> {
        if raw.len() < DISK_HEADER_BYTES || raw[0..8] != DISK_MAGIC { return None; }
        let ver = u32::from_le_bytes(raw[8..12].try_into().ok()?);
        let fkey = u64::from_le_bytes(raw[16..24].try_into().ok()?);
        let plen = u32::from_le_bytes(raw[24..28].try_into().ok()?) as usize;
        if ver != DISK_FORMAT_VERSION || raw[12] != stage.index() as u8 || fkey != key || raw.len() != DISK_HEADER_BYTES + plen { return None; }
        let mut ph = StableHasher::with_seed(0x6469_736b_7374_6731);
        ph.write_bytes(&raw[DISK_HEADER_BYTES..]);
        (ph.finish() == u64::from_le_bytes(raw[28..36].try_into().ok()?)).then(|| raw[DISK_HEADER_BYTES..].to_vec())
    }

    pub fn save_with<F>(&self, stage: StageId, key: u64, payload: &[u8], write_atomic: F) -> std::io::Result<PathBuf>
    where
        F: FnOnce(&Path, &[u8]) -> std::io::Result<()>,
    {
        let encoded = Self::encode_blob(stage, key, payload)?;
        let dst = self.entry_path(stage, key);
        write_atomic(&dst, &encoded)?;
        Ok(dst)
    }

    pub fn load_with<F>(&self, stage: StageId, key: u64, read_bytes: F) -> Option<Vec<u8>>
    where
        F: FnOnce(&Path) -> std::io::Result<Vec<u8>>,
    {
        let raw = read_bytes(&self.entry_path(stage, key)).ok()?;
        Self::decode_blob(stage, key, &raw)
    }
}
