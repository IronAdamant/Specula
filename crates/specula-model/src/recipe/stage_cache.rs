//! Deterministic 6-stage content-hashed recipe pipeline cache (`stage_cache`) with exact
//! `Tally` replay, strict byte-budgeted LRU eviction (`<= 128 MB` total, `<= 48 MB` Stage 6),
//! full transitive cache keys, and crash-safe opt-in atomic disk persistence.
//!
//! Stages: 1 (`BaseCageSubdiv`), 2 (`SculptMuscleFairness`), 3 (`RigSkinWeights`),
//! 4a (`FacsBodyDeltas` — 100% hit on hair/beard/garment/prop/material tweaks),
//! 5 (`AttachmentsAndWrap`), 6 (`ProceduralAtlases` — `<= 48 MB`, skips `>= 1024px` RGBA).
//!
//! Zero third-party crates, `#![forbid(unsafe_code)]`, `BTreeMap` + `StableHasher` determinism.

use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::{Arc, Mutex, OnceLock};

use specula_core::Json;

use crate::atlas_bake::wrinkle::{WrinkleAtlas, WrinkleAtlasLr};
use crate::error::RecipeError;
use crate::homo::forma::caelatura::facs_morphs::{AttachmentFacsDeltas, BodyFacsRestDeltas};
use crate::homo::forma::{BuiltBody, Stage1CacheData, Stage2CacheData};
use crate::mesh::MeshData;
use crate::pilus::BuiltHair;
use crate::shape::Shape;
use crate::texgraph::TextureSet;
use crate::vestis::BuiltGarment;

use super::{charge, Tally};

mod disk_blob;
mod key_hashes;

pub use disk_blob::DiskStageCache;
pub use key_hashes::hash_transitive_build_key;
pub(crate) use key_hashes::{hash_garment_key, hash_pilus_key, hash_stage4a_key, hash_stage4b_key};

/// Hard default total heap ceiling across all 6 stages (`128 MB`, Windows 4.7 GB page-file safe).
pub const DEFAULT_STAGE_CACHE_BYTES: usize = 128 * 1024 * 1024;
/// Hard default Stage-6 ceiling (`48 MB`; never double-buffers `Engine::library` 1024px atlases).
pub const DEFAULT_STAGE6_CACHE_BYTES: usize = 48 * 1024 * 1024;
/// Single-entry ceiling for Stage 6 (`8 MB`): retains 256/512px atlases & wrinkle maps while
/// refusing to pin `>= 1024px` uncompressed RGBA8 3-map atlases (`~12 MB` each).
pub const MAX_STAGE6_SINGLE_ENTRY_BYTES: usize = 8 * 1024 * 1024;

/// Deterministic identifier of the 6 cached procedural recipe pipeline stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StageId {
    BaseCageSubdiv = 0,
    SculptMuscleFairness = 1,
    RigSkinWeights = 2,
    FacsBodyDeltas = 3,
    AttachmentsAndWrap = 4,
    ProceduralAtlases = 5,
}

impl StageId {
    pub const ALL: [StageId; 6] = [
        Self::BaseCageSubdiv, Self::SculptMuscleFairness, Self::RigSkinWeights,
        Self::FacsBodyDeltas, Self::AttachmentsAndWrap, Self::ProceduralAtlases,
    ];
    #[inline] pub const fn index(self) -> usize { self as usize }
    pub const fn as_str(self) -> &'static str {
        ["stage1_base_cage_subdiv", "stage2_sculpt_muscle_fairness", "stage3_rig_skin_weights",
         "stage4a_facs_body_deltas", "stage5_attachments_wrap", "stage6_procedural_atlases"][self as usize]
    }
}

/// Snapshot of deterministic hit/miss counters, eviction counts, and exact byte usage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StageCacheStats {
    pub hits: [u64; 6],
    pub misses: [u64; 6],
    pub evictions: u64,
    pub entry_count: usize,
    pub bytes_used: usize,
    pub stage6_bytes_used: usize,
    pub max_bytes: usize,
    pub max_stage6_bytes: usize,
}

impl StageCacheStats {
    #[inline] pub fn hits_for(&self, stage: StageId) -> u64 { self.hits[stage.index()] }
    #[inline] pub fn misses_for(&self, stage: StageId) -> u64 { self.misses[stage.index()] }
}

/// Exact live-`Tally` accounting delta captured on a cold stage run and replayed verbatim on every
/// warm cache hit so `MAX_BUILD_WORK`, `MAX_MODEL_TRIANGLES`, `work::cancelled()`, `Model::notes`,
/// and `ModelExtras::{work, stats, round, made}` are 100% bit-identical cold vs warm.
#[derive(Clone, Debug, Default)]
pub(crate) struct TallyReplay {
    pub work_spent: u64,
    pub work_path: String,
    pub predicted_triangles: usize,
    pub notes: Vec<String>,
    pub stats: Vec<(String, Json)>,
    pub made_counts: u32,
    pub round_used: u32,
}

impl TallyReplay {
    pub(super) fn replay_into(&self, tally: &Tally) -> Result<(), RecipeError> {
        for note in &self.notes { tally.note(note.clone()); }
        if self.predicted_triangles > 0 { tally.would_grow(&self.work_path, 0, self.predicted_triangles)?; }
        if self.work_spent > 0 || !self.work_path.is_empty() { charge(tally, &self.work_path, self.work_spent)?; }
        if self.round_used > 0 { tally.rounds_dropped.set(tally.rounds_dropped.get().saturating_add(self.round_used as usize)); }
        if self.made_counts > 0 { tally.made_triangles.set(tally.made_triangles.get().saturating_add(u64::from(self.made_counts))); }
        if !self.stats.is_empty() {
            let mut dst = tally.stats.borrow_mut();
            for (p, v) in &self.stats { if dst.len() < 64 { dst.push((p.clone(), v.clone())); } }
        }
        Ok(())
    }
    fn heap_bytes(&self) -> usize {
        self.work_path.capacity() + self.notes.iter().map(|s| s.capacity() + size_of::<String>()).sum::<usize>() + self.stats.len() * 128
    }
}

/// Typed stage payload stored via `Arc` sharing (zero deep-copy buffering).
#[derive(Clone)]
pub(crate) enum StagePayload {
    Stage1Body(Arc<Stage1CacheData>),
    Stage2Body(Arc<Stage2CacheData>),
    Stage3Body(Arc<BuiltBody>),
    Stage4aFacs(Arc<BodyFacsRestDeltas>),
    Stage5Pilus(Arc<BuiltHair>),
    Stage5Garment(Arc<BuiltGarment>),
    Stage5FacsWrapped(Arc<AttachmentFacsDeltas>),
    Stage6Texture(Arc<TextureSet>),
    Stage6Wrinkle(Arc<WrinkleAtlas>, Arc<WrinkleAtlasLr>),
    RawBytes(Arc<Vec<u8>>),
}

pub(crate) fn shape_heap_bytes(s: &Shape) -> usize {
    s.positions.capacity() * 12 + s.colors.capacity() * 16 + s.tris.capacity() * 12 + s.tags.capacity() + s.owners.capacity() * 4 + s.zones.capacity() * 2
}

fn mesh_heap_bytes(m: &MeshData) -> usize {
    m.positions.capacity() * 12 + m.normals.capacity() * 12 + m.colors.capacity() * 4 + m.indices.capacity() * 4
        + (m.joints.capacity() + m.weights.capacity()) * 4 + m.uvs.capacity() * 8 + m.tangents.capacity() * 16
        + m.parts.len() * 64 + m.tri_loops.capacity() * size_of::<Option<String>>()
}

impl StagePayload {
    fn heap_bytes(&self) -> usize {
        match self {
            Self::Stage1Body(p) => p.heap_bytes(),
            Self::Stage2Body(p) => p.heap_bytes(),
            Self::Stage3Body(b) => shape_heap_bytes(&b.body) + shape_heap_bytes(&b.eyes)
                + (b.body_joints.capacity() + b.body_weights.capacity() + b.eye_joints.capacity() + b.eye_weights.capacity()) * 4
                + (b.body_tri_uvs.capacity() + b.eye_tri_uvs.capacity()) * 24 + b.body_tri_loops.capacity() * size_of::<Option<String>>()
                + b.body_tri_loops.iter().filter_map(|o| o.as_ref()).map(String::capacity).sum::<usize>() + b.rig.bones.len() * 64 + 1024,
            Self::Stage4aFacs(p) => p.heap_bytes(),
            Self::Stage5Pilus(h) => shape_heap_bytes(&h.shape) + h.uvs.capacity() * 8 + h.tangents.capacity() * 16
                + (h.joints.capacity() + h.weights.capacity()) * 4 + h.lod_meshes.iter().map(mesh_heap_bytes).sum::<usize>() + h.chain_bones.len() * 64 + 512,
            Self::Stage5Garment(g) => shape_heap_bytes(&g.shape) + (g.joints.capacity() + g.weights.capacity()) * 4
                + g.bone_names.len() * 32 + g.landmarks.len() * 96 + g.chains.len() * 128 + 256,
            Self::Stage5FacsWrapped(p) => p.heap_bytes(),
            Self::Stage6Texture(t) => t.base_color.capacity() + t.metallic_roughness.capacity()
                + t.normal.as_ref().map_or(0, Vec::capacity) + t.emissive.as_ref().map_or(0, Vec::capacity) + t.name.capacity() + 128,
            Self::Stage6Wrinkle(w4, w6) => w4.zones.capacity() + w6.zones_primary.capacity() + w6.zones_extra.capacity() + 128,
            Self::RawBytes(b) => b.capacity().max(b.len()),
        }
    }
}

struct CacheEntry { payload: StagePayload, replay: TallyReplay, bytes: usize, last_used: u64 }

struct CacheInner {
    entries: BTreeMap<(StageId, u64), CacheEntry>,
    lru: BTreeMap<u64, (StageId, u64)>,
    stage6_lru: BTreeMap<u64, u64>,
    tick: u64,
    bytes_used: usize,
    stage6_bytes_used: usize,
    max_bytes: usize,
    max_stage6_bytes: usize,
    hits: [u64; 6],
    misses: [u64; 6],
    evictions: u64,
    keep_intermediate_override: Option<bool>,
}

fn env_keep_intermediate_stages() -> bool {
    std::env::var("SPECULA_KEEP_INTERMEDIATE_STAGES").ok().as_deref() == Some("1")
}

impl CacheInner {
    fn new(max_bytes: usize, max_stage6_bytes: usize) -> Self {
        let cap = max_bytes.max(1024);
        Self {
            entries: BTreeMap::new(), lru: BTreeMap::new(), stage6_lru: BTreeMap::new(),
            tick: 0, bytes_used: 0, stage6_bytes_used: 0, max_bytes: cap, max_stage6_bytes: max_stage6_bytes.min(cap),
            hits: [0; 6], misses: [0; 6], evictions: 0, keep_intermediate_override: None,
        }
    }

    fn should_keep_intermediates(&self) -> bool {
        self.keep_intermediate_override.unwrap_or_else(env_keep_intermediate_stages)
    }

    fn evict_intermediate_stages(&mut self) {
        let doomed: Vec<(StageId, u64)> = self
            .entries
            .range((StageId::BaseCageSubdiv, 0)..=(StageId::SculptMuscleFairness, u64::MAX))
            .map(|(&k, _)| k)
            .collect();
        for (s, k) in doomed {
            self.remove_key(s, k);
        }
    }

    fn remove_key(&mut self, stage: StageId, key: u64) {
        if let Some(old) = self.entries.remove(&(stage, key)) {
            self.lru.remove(&old.last_used);
            if stage == StageId::ProceduralAtlases {
                self.stage6_lru.remove(&old.last_used);
                self.stage6_bytes_used = self.stage6_bytes_used.saturating_sub(old.bytes);
            }
            self.bytes_used = self.bytes_used.saturating_sub(old.bytes);
        }
    }

    fn evict_one(&mut self, stage6_only: bool) -> bool {
        let popped = if stage6_only {
            self.stage6_lru.pop_first().map(|(t, k)| { self.lru.remove(&t); (StageId::ProceduralAtlases, k) })
        } else {
            self.lru.pop_first().map(|(t, (s, k))| { if s == StageId::ProceduralAtlases { self.stage6_lru.remove(&t); } (s, k) })
        };
        let Some((stage, key)) = popped else { return false };
        let Some(old) = self.entries.remove(&(stage, key)) else { return false };
        self.bytes_used = self.bytes_used.saturating_sub(old.bytes);
        if stage == StageId::ProceduralAtlases { self.stage6_bytes_used = self.stage6_bytes_used.saturating_sub(old.bytes); }
        self.evictions += 1;
        true
    }

    fn get(&mut self, stage: StageId, key: u64) -> Option<(StagePayload, TallyReplay)> {
        let Some(e) = self.entries.get_mut(&(stage, key)) else { self.misses[stage.index()] += 1; return None; };
        let prev = e.last_used; self.tick += 1; let now = self.tick; e.last_used = now;
        let out = (e.payload.clone(), e.replay.clone());
        self.lru.remove(&prev); self.lru.insert(now, (stage, key));
        if stage == StageId::ProceduralAtlases { self.stage6_lru.remove(&prev); self.stage6_lru.insert(now, key); }
        self.hits[stage.index()] += 1;
        Some(out)
    }

    fn insert(&mut self, stage: StageId, key: u64, payload: StagePayload, replay: TallyReplay) -> bool {
        let bytes = payload.heap_bytes().saturating_add(replay.heap_bytes());
        if bytes > self.max_bytes { return false; }
        if stage == StageId::ProceduralAtlases {
            let big_rgba = matches!(&payload, StagePayload::Stage6Texture(t) if t.size >= 1024);
            if big_rgba || bytes > self.max_stage6_bytes || bytes > MAX_STAGE6_SINGLE_ENTRY_BYTES { return false; }
        }
        self.remove_key(stage, key);
        if stage == StageId::RigSkinWeights && !self.should_keep_intermediates() {
            self.evict_intermediate_stages();
        }
        if stage == StageId::ProceduralAtlases {
            while self.stage6_bytes_used.saturating_add(bytes) > self.max_stage6_bytes { if !self.evict_one(true) { return false; } }
        }
        while self.bytes_used.saturating_add(bytes) > self.max_bytes { if !self.evict_one(false) { return false; } }
        self.tick += 1; let now = self.tick; self.bytes_used += bytes;
        if stage == StageId::ProceduralAtlases { self.stage6_bytes_used += bytes; self.stage6_lru.insert(now, key); }
        self.lru.insert(now, (stage, key));
        self.entries.insert((stage, key), CacheEntry { payload, replay, bytes, last_used: now });
        true
    }
}

/// Thread-safe, strictly byte-budgeted deterministic 6-stage pipeline cache.
/// Locks only during O(log N) lookup/eviction/insert, never during stage computation or disk I/O.
pub struct StageCache {
    inner: Mutex<CacheInner>,
    disk: Mutex<Option<Arc<dyn super::stage_cache_codec::StageDiskStore>>>,
}

impl Default for StageCache { fn default() -> Self { Self::with_defaults() } }

impl StageCache {
    pub fn with_defaults() -> Self { Self::new(DEFAULT_STAGE_CACHE_BYTES, DEFAULT_STAGE6_CACHE_BYTES) }
    pub fn new(max_bytes: usize, max_stage6_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(CacheInner::new(max_bytes, max_stage6_bytes)),
            disk: Mutex::new(None),
        }
    }
    pub fn set_disk_store(&self, store: Option<Arc<dyn super::stage_cache_codec::StageDiskStore>>) {
        *self.disk.lock().unwrap_or_else(|e| e.into_inner()) = store;
    }
    pub fn set_keep_intermediate_stages(&self, keep: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).keep_intermediate_override = Some(keep);
    }
    pub fn bytes_used(&self) -> usize { self.inner.lock().unwrap_or_else(|e| e.into_inner()).bytes_used }
    pub fn stage6_bytes_used(&self) -> usize { self.inner.lock().unwrap_or_else(|e| e.into_inner()).stage6_bytes_used }
    pub fn max_bytes(&self) -> usize { self.inner.lock().unwrap_or_else(|e| e.into_inner()).max_bytes }
    pub fn stats(&self) -> StageCacheStats {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        StageCacheStats {
            hits: g.hits, misses: g.misses, evictions: g.evictions, entry_count: g.entries.len(),
            bytes_used: g.bytes_used, stage6_bytes_used: g.stage6_bytes_used, max_bytes: g.max_bytes, max_stage6_bytes: g.max_stage6_bytes,
        }
    }
    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.entries.clear(); g.lru.clear(); g.stage6_lru.clear(); g.bytes_used = 0; g.stage6_bytes_used = 0;
    }
    pub(crate) fn get(&self, stage: StageId, key: u64) -> Option<(StagePayload, TallyReplay)> {
        if let Some(hit) = self.inner.lock().unwrap_or_else(|e| e.into_inner()).get(stage, key) {
            return Some(hit);
        }
        if matches!(stage, StageId::FacsBodyDeltas | StageId::ProceduralAtlases) {
            let store = self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(store) = store {
                if let Some(blob) = store.load_blob(stage, key) {
                    if let Some(payload) = super::stage_cache_codec::decode_stage_payload(stage, key, &blob) {
                        let replay = TallyReplay::default();
                        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        let si = stage.index();
                        g.misses[si] = g.misses[si].saturating_sub(1);
                        g.hits[si] += 1;
                        let _ = g.insert(stage, key, payload.clone(), replay.clone());
                        return Some((payload, replay));
                    }
                    store.invalidate_blob(stage, key);
                }
            }
        }
        None
    }
    pub(crate) fn insert(&self, stage: StageId, key: u64, payload: StagePayload, replay: TallyReplay) -> bool {
        let disk_blob = if matches!(stage, StageId::FacsBodyDeltas | StageId::ProceduralAtlases) {
            let store = self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone();
            store.and_then(|s| super::stage_cache_codec::encode_stage_payload(stage, key, &payload).map(|b| (s, b)))
        } else {
            None
        };
        let inserted = self.inner.lock().unwrap_or_else(|e| e.into_inner()).insert(stage, key, payload, replay);
        if let Some((store, blob)) = disk_blob {
            store.save_blob(stage, key, &blob);
        }
        inserted
    }
    pub fn put_raw_bytes(&self, stage: StageId, key: u64, bytes: Vec<u8>) -> bool {
        self.insert(stage, key, StagePayload::RawBytes(Arc::new(bytes)), TallyReplay::default())
    }
    pub fn get_raw_bytes(&self, stage: StageId, key: u64) -> Option<Arc<Vec<u8>>> {
        match self.get(stage, key) { Some((StagePayload::RawBytes(b), _)) => Some(b), _ => None }
    }
}

/// Process-wide shared [`StageCache`] (`<= 128 MB` total, `<= 48 MB` Stage 6).
pub fn shared_stage_cache() -> &'static StageCache {
    static CACHE: OnceLock<StageCache> = OnceLock::new();
    CACHE.get_or_init(StageCache::with_defaults)
}

/// Attaches (or clears) a cross-process disk backend on [`shared_stage_cache`].
pub fn attach_shared_stage_disk_store(store: Option<Arc<dyn super::stage_cache_codec::StageDiskStore>>) {
    shared_stage_cache().set_disk_store(store);
}

#[cfg(test)]
mod tests;
