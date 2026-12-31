//! Unit tests for [`super::StageCache`], self-healing `.scache` invalidation,
//! Stage-4a `HeadLandmarks` key completeness, and intermediate cage eviction.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::homo::caput::HeadLandmarks;
use crate::homo::forma::caelatura::facs_morphs::BodyFacsRestDeltas;
use crate::mesh::MeshData;
use crate::morph::{BlendshapeLibrary, MorphDelta, MorphTarget};
use crate::recipe::stage_cache_codec::StageDiskStore;

use super::disk_blob::DISK_HEADER_BYTES;
use super::{hash_stage4a_key, StageCache, StageId, StagePayload, TallyReplay};

struct MockDiskStore {
    blobs: Mutex<BTreeMap<(StageId, u64), Vec<u8>>>,
    invalidations: AtomicUsize,
}
impl StageDiskStore for MockDiskStore {
    fn load_blob(&self, stage: StageId, key: u64) -> Option<Vec<u8>> {
        self.blobs.lock().unwrap().get(&(stage, key)).cloned()
    }
    fn save_blob(&self, stage: StageId, key: u64, encoded_blob: &[u8]) {
        let mut g = self.blobs.lock().unwrap();
        if g.get(&(stage, key)).is_some_and(|b| b.len() >= DISK_HEADER_BYTES) { return; }
        g.insert((stage, key), encoded_blob.to_vec());
    }
    fn invalidate_blob(&self, stage: StageId, key: u64) {
        self.invalidations.fetch_add(1, Ordering::Relaxed);
        self.blobs.lock().unwrap().remove(&(stage, key));
    }
}

#[test]
fn corrupt_scache_blob_is_invalidated_and_overwritten_cleanly() {
    let store = Arc::new(MockDiskStore { blobs: Mutex::new(BTreeMap::new()), invalidations: AtomicUsize::new(0) });
    let key = 0x51a9_e4a0_0000_0001;
    store.blobs.lock().unwrap().insert((StageId::FacsBodyDeltas, key), vec![0xde; 64]);
    let cache = StageCache::with_defaults();
    cache.set_disk_store(Some(store.clone()));
    assert!(cache.get(StageId::FacsBodyDeltas, key).is_none());
    assert_eq!(store.invalidations.load(Ordering::Relaxed), 1);

    let body = BodyFacsRestDeltas {
        legacy: vec![MorphTarget { name: "au1".into(), deltas: vec![MorphDelta { vert: 0, dpos: [1.0, 2.0, 3.0], dnrm: [0.0; 3] }] }],
        library: BlendshapeLibrary { atomic: Vec::new(), correctives: Vec::new() },
        body_vertex_count: 1,
    };
    assert!(cache.insert(StageId::FacsBodyDeltas, key, StagePayload::Stage4aFacs(Arc::new(body.clone())), TallyReplay::default()));
    let reader = StageCache::with_defaults();
    reader.set_disk_store(Some(store));
    match reader.get(StageId::FacsBodyDeltas, key) {
        Some((StagePayload::Stage4aFacs(got), _)) => assert_eq!(*got, body),
        _ => panic!("expected recovered Stage 4a payload after corrupt blob invalidation"),
    }
}

#[test]
fn hash_stage4a_key_distinguishes_all_scalar_head_landmarks() {
    let mesh = MeshData::default();
    let base = HeadLandmarks {
        points: BTreeMap::from([("head.vertex".into(), [0.0, 1.78, -0.02])]),
        head_origin: [0.0, 1.56, 0.0], vertex: [0.0, 1.78, -0.02], neck_head: [0.0, 1.50, -0.01],
        neck_base_half: [0.06, 0.055], neck_mid_radius: 0.054, neck_bottom_y: 1.44,
        head_half: [0.078, 0.098], head_square: 0.22, eye_radius: 0.0122, eye_opening: 0.028,
        eye_height: 0.011, nose_root: 0.015, ear_length: 0.063, ear_breadth: 0.033,
        ear_protrusion: 0.019, ear_thickness: 0.009, face_scale: 1.0,
    };
    let h0 = hash_stage4a_key(&mesh, &base, None);
    let mutations: [fn(&mut HeadLandmarks); 17] = [
        |l| l.head_origin[1] += 0.005, |l| l.vertex[1] += 0.005, |l| l.neck_head[2] -= 0.004,
        |l| l.neck_base_half[0] += 0.003, |l| l.neck_mid_radius += 0.003, |l| l.neck_bottom_y -= 0.005,
        |l| l.head_half[1] += 0.004, |l| l.head_square += 0.05, |l| l.eye_radius += 0.001,
        |l| l.eye_opening += 0.002, |l| l.eye_height += 0.001, |l| l.nose_root += 0.002,
        |l| l.ear_length += 0.003, |l| l.ear_breadth += 0.002, |l| l.ear_protrusion += 0.002,
        |l| l.ear_thickness += 0.001, |l| l.face_scale += 0.05,
    ];
    for (idx, mutate) in mutations.into_iter().enumerate() {
        let mut lm = base.clone();
        mutate(&mut lm);
        assert_ne!(hash_stage4a_key(&mesh, &lm, None), h0, "mutation #{idx} collided with base key");
    }
}

#[test]
fn stage3_insert_evicts_stage1_and_stage2_unless_kept() {
    let cache = StageCache::with_defaults();
    cache.set_keep_intermediate_stages(false);
    assert!(cache.put_raw_bytes(StageId::BaseCageSubdiv, 101, vec![1u8; 4096]));
    assert!(cache.put_raw_bytes(StageId::SculptMuscleFairness, 202, vec![2u8; 4096]));
    assert!(cache.put_raw_bytes(StageId::FacsBodyDeltas, 404, vec![4u8; 2048]));
    assert!(cache.put_raw_bytes(StageId::RigSkinWeights, 303, vec![3u8; 2048]));
    assert!(cache.get_raw_bytes(StageId::BaseCageSubdiv, 101).is_none());
    assert!(cache.get_raw_bytes(StageId::SculptMuscleFairness, 202).is_none());
    assert!(cache.get_raw_bytes(StageId::RigSkinWeights, 303).is_some());
    assert!(cache.get_raw_bytes(StageId::FacsBodyDeltas, 404).is_some());
    assert_eq!(cache.stats().evictions, 0);

    let kept = StageCache::with_defaults();
    kept.set_keep_intermediate_stages(true);
    assert!(kept.put_raw_bytes(StageId::BaseCageSubdiv, 101, vec![1u8; 1024]));
    assert!(kept.put_raw_bytes(StageId::SculptMuscleFairness, 202, vec![2u8; 1024]));
    assert!(kept.put_raw_bytes(StageId::RigSkinWeights, 303, vec![3u8; 1024]));
    assert!(kept.get_raw_bytes(StageId::BaseCageSubdiv, 101).is_some());
    assert!(kept.get_raw_bytes(StageId::SculptMuscleFairness, 202).is_some());
}
