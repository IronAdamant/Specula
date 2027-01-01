//! Deterministic binary codec and pluggable disk-store trait for cross-process [`StageCache`]
//! persistence of the two heaviest procedural stages: Stage 4a (`BodyFacsRestDeltas`, 79-target
//! elastic blendshape library) and Stage 6 (`TextureSet` + 6-zone `WrinkleAtlas`/`WrinkleAtlasLr`).
//!
//! Pure std-only Rust (`#![forbid(unsafe_code)]`), ZERO direct filesystem I/O so `specula-model`
//! remains WASM-safe and `disk_guard`-clean while engine/test callers route writes through
//! `crate::disk::book()`.

use std::sync::Arc;

use crate::atlas_bake::wrinkle::{WrinkleAtlas, WrinkleAtlasLr};
use crate::homo::forma::caelatura::facs_morphs::BodyFacsRestDeltas;
use crate::morph::{BlendshapeLibrary, CorrectiveDriver, CorrectiveTarget, MorphDelta, MorphTarget};
use crate::texgraph::TextureSet;

use super::stage_cache::{DiskStageCache, StageId, StagePayload, TallyReplay};

/// Compile-time 64-bit source hash of `crates/specula-model/src/` (emitted by `build.rs`), shared
/// identically between test binaries and spawned `specula` servers built from the same sources.
pub const MODEL_SOURCE_FINGERPRINT: &str = env!("SPECULA_MODEL_SRC_HASH");

const PAYLOAD_TAG_STAGE4A: u8 = 1;
const PAYLOAD_TAG_STAGE6_TEX: u8 = 2;
const PAYLOAD_TAG_STAGE6_WRINKLE: u8 = 3;

/// Pluggable crash-safe disk backend attached to [`super::StageCache`].
/// Implementations route writes through `disk::book()` (engine) or atomic test storage.
pub trait StageDiskStore: Send + Sync {
    fn load_blob(&self, stage: StageId, key: u64) -> Option<Vec<u8>>;
    fn save_blob(&self, stage: StageId, key: u64, encoded_blob: &[u8]);
    fn invalidate_blob(&self, _stage: StageId, _key: u64) {}
}

#[inline]
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_bits().to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

fn put_opt_bytes(out: &mut Vec<u8>, opt: Option<&[u8]>) {
    match opt {
        Some(b) => {
            out.push(1);
            put_bytes(out, b);
        }
        None => out.push(0),
    }
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    put_bytes(out, s.as_bytes());
}

fn put_deltas(out: &mut Vec<u8>, deltas: &[MorphDelta]) {
    put_u32(out, deltas.len() as u32);
    for d in deltas {
        put_u32(out, d.vert);
        for v in d.dpos { put_f32(out, v); }
        for v in d.dnrm { put_f32(out, v); }
    }
}

fn put_morph_targets(out: &mut Vec<u8>, targets: &[MorphTarget]) {
    put_u32(out, targets.len() as u32);
    for mt in targets {
        put_str(out, &mt.name);
        put_deltas(out, &mt.deltas);
    }
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.buf.len() { return None; }
        let sl = &self.buf[self.pos..end];
        self.pos = end;
        Some(sl)
    }
    fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
    fn u64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)) }
    fn f32(&mut self) -> Option<f32> { Some(f32::from_bits(self.u32()?)) }
    fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.u32()? as usize;
        Some(self.take(n)?.to_vec())
    }
    fn opt_bytes(&mut self) -> Option<Option<Vec<u8>>> {
        match self.u8()? {
            0 => Some(None),
            1 => Some(Some(self.bytes()?)),
            _ => None,
        }
    }
    fn string(&mut self) -> Option<String> { String::from_utf8(self.bytes()?).ok() }
    fn deltas(&mut self) -> Option<Vec<MorphDelta>> {
        let n = self.u32()? as usize;
        if n > 2_000_000 { return None; }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let vert = self.u32()?;
            let dpos = [self.f32()?, self.f32()?, self.f32()?];
            let dnrm = [self.f32()?, self.f32()?, self.f32()?];
            out.push(MorphDelta { vert, dpos, dnrm });
        }
        Some(out)
    }
    fn morph_targets(&mut self) -> Option<Vec<MorphTarget>> {
        let n = self.u32()? as usize;
        if n > 512 { return None; }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let name = self.string()?;
            let deltas = self.deltas()?;
            out.push(MorphTarget { name, deltas });
        }
        Some(out)
    }
    fn finished(&self) -> bool { self.pos == self.buf.len() }
}

fn put_tally_replay(out: &mut Vec<u8>, replay: &TallyReplay) {
    put_u64(out, replay.work_spent);
    put_str(out, &replay.work_path);
    put_u64(out, replay.predicted_triangles as u64);
    put_u32(out, replay.notes.len() as u32);
    for n in &replay.notes { put_str(out, n); }
    put_u32(out, replay.stats.len() as u32);
    for (k, v) in &replay.stats {
        put_str(out, k);
        put_str(out, &v.to_string());
    }
    put_u32(out, replay.made_counts);
    put_u32(out, replay.round_used);
}

fn read_tally_replay(r: &mut Reader<'_>) -> Option<TallyReplay> {
    let work_spent = r.u64()?;
    let work_path = r.string()?;
    let pred_raw = r.u64()?;
    let predicted_triangles = usize::try_from(pred_raw).ok()?;
    if predicted_triangles > 64_000_000 { return None; }
    let n_notes = r.u32()? as usize;
    if n_notes > 4096 { return None; }
    let mut notes = Vec::with_capacity(n_notes);
    for _ in 0..n_notes { notes.push(r.string()?); }
    let n_stats = r.u32()? as usize;
    if n_stats > 128 { return None; }
    let mut stats = Vec::with_capacity(n_stats);
    for _ in 0..n_stats {
        let k = r.string()?;
        let s = r.string()?;
        let v = specula_core::Json::parse(&s).ok()?;
        stats.push((k, v));
    }
    let made_counts = r.u32()?;
    let round_used = r.u32()?;
    Some(TallyReplay { work_spent, work_path, predicted_triangles, notes, stats, made_counts, round_used })
}

/// Encodes cacheable Stage 4a / Stage 6 payloads and exact [`TallyReplay`] into a verified `SPCLSTG1` disk blob.
pub(crate) fn encode_stage_payload(stage: StageId, key: u64, payload: &StagePayload, replay: &TallyReplay) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    match (stage, payload) {
        (StageId::FacsBodyDeltas, StagePayload::Stage4aFacs(f)) => {
            raw.push(PAYLOAD_TAG_STAGE4A);
            put_u32(&mut raw, f.body_vertex_count as u32);
            put_morph_targets(&mut raw, &f.legacy);
            put_morph_targets(&mut raw, &f.library.atomic);
            put_u32(&mut raw, f.library.correctives.len() as u32);
            for ct in &f.library.correctives {
                put_str(&mut raw, &ct.name);
                put_u32(&mut raw, ct.drivers.len() as u32);
                for drv in &ct.drivers {
                    match drv {
                        CorrectiveDriver::Single(a) => {
                            raw.push(0);
                            put_str(&mut raw, a);
                        }
                        CorrectiveDriver::MeanPair(a, b) => {
                            raw.push(1);
                            put_str(&mut raw, a);
                            put_str(&mut raw, b);
                        }
                    }
                }
                put_deltas(&mut raw, &ct.deltas);
            }
        }
        (StageId::ProceduralAtlases, StagePayload::Stage6Texture(t)) => {
            raw.push(PAYLOAD_TAG_STAGE6_TEX);
            put_str(&mut raw, &t.name);
            put_u32(&mut raw, t.size);
            put_bytes(&mut raw, &t.base_color);
            put_opt_bytes(&mut raw, t.normal.as_deref());
            put_bytes(&mut raw, &t.metallic_roughness);
            put_opt_bytes(&mut raw, t.emissive.as_deref());
            put_f32(&mut raw, t.alpha_cutoff);
            put_u64(&mut raw, t.hash);
            put_u64(&mut raw, t.work);
        }
        (StageId::ProceduralAtlases, StagePayload::Stage6Wrinkle(w4, w6)) => {
            raw.push(PAYLOAD_TAG_STAGE6_WRINKLE);
            put_u32(&mut raw, w4.size);
            put_bytes(&mut raw, &w4.zones);
            put_u32(&mut raw, w6.size);
            put_bytes(&mut raw, &w6.zones_primary);
            put_bytes(&mut raw, &w6.zones_extra);
        }
        _ => return None,
    }
    put_tally_replay(&mut raw, replay);
    DiskStageCache::encode_blob(stage, key, &raw).ok()
}

/// Decodes and integrity-checks a `SPCLSTG1` disk blob back into a typed [`StagePayload`] and [`TallyReplay`].
pub(crate) fn decode_stage_payload(stage: StageId, key: u64, blob: &[u8]) -> Option<(StagePayload, TallyReplay)> {
    let raw = DiskStageCache::decode_blob(stage, key, blob)?;
    let mut r = Reader::new(&raw);
    let tag = r.u8()?;
    let out = match (stage, tag) {
        (StageId::FacsBodyDeltas, PAYLOAD_TAG_STAGE4A) => {
            let body_vertex_count = r.u32()? as usize;
            let legacy = r.morph_targets()?;
            let atomic = r.morph_targets()?;
            let n_corr = r.u32()? as usize;
            if n_corr > 128 { return None; }
            let mut correctives = Vec::with_capacity(n_corr);
            for _ in 0..n_corr {
                let name = r.string()?;
                let n_drv = r.u32()? as usize;
                if n_drv > 16 { return None; }
                let mut drivers = Vec::with_capacity(n_drv);
                for _ in 0..n_drv {
                    match r.u8()? {
                        0 => drivers.push(CorrectiveDriver::Single(r.string()?)),
                        1 => drivers.push(CorrectiveDriver::MeanPair(r.string()?, r.string()?)),
                        _ => return None,
                    }
                }
                let deltas = r.deltas()?;
                correctives.push(CorrectiveTarget { name, drivers, deltas });
            }
            let mut body = BodyFacsRestDeltas {
                legacy,
                library: BlendshapeLibrary { atomic, correctives },
                body_vertex_count,
            };
            body.shrink_to_fit();
            StagePayload::Stage4aFacs(Arc::new(body))
        }
        (StageId::ProceduralAtlases, PAYLOAD_TAG_STAGE6_TEX) => {
            let name = r.string()?;
            let size = r.u32()?;
            let base_color = r.bytes()?;
            let normal = r.opt_bytes()?;
            let metallic_roughness = r.bytes()?;
            let emissive = r.opt_bytes()?;
            let alpha_cutoff = r.f32()?;
            let hash = r.u64()?;
            let work = r.u64()?;
            StagePayload::Stage6Texture(Arc::new(TextureSet {
                name, size, base_color, normal, metallic_roughness, emissive, alpha_cutoff, hash, work,
            }))
        }
        (StageId::ProceduralAtlases, PAYLOAD_TAG_STAGE6_WRINKLE) => {
            let w4 = WrinkleAtlas { size: r.u32()?, zones: r.bytes()? };
            let w6 = WrinkleAtlasLr { size: r.u32()?, zones_primary: r.bytes()?, zones_extra: r.bytes()? };
            StagePayload::Stage6Wrinkle(Arc::new(w4), Arc::new(w6))
        }
        _ => return None,
    };
    let replay = read_tally_replay(&mut r)?;
    r.finished().then_some((out, replay))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage4a_and_stage6_binary_codecs_roundtrip_bit_exact() {
        assert_eq!(MODEL_SOURCE_FINGERPRINT.len(), 16);
        let body = BodyFacsRestDeltas {
            legacy: vec![MorphTarget {
                name: "au4_brow_frown".into(),
                deltas: vec![MorphDelta { vert: 42, dpos: [0.001, -0.002, 0.003], dnrm: [0.1, 0.2, 0.3] }],
            }],
            library: BlendshapeLibrary {
                atomic: vec![MorphTarget {
                    name: "jawOpen".into(),
                    deltas: vec![MorphDelta { vert: 7, dpos: [0.0, -0.015, 0.004], dnrm: [0.0, -0.1, 0.05] }],
                }],
                correctives: vec![CorrectiveTarget {
                    name: "corr_jawOpen_upperUp_lowerDown".into(),
                    drivers: vec![
                        CorrectiveDriver::Single("jawOpen".into()),
                        CorrectiveDriver::MeanPair("mouthUpperUpL".into(), "mouthUpperUpR".into()),
                    ],
                    deltas: vec![MorphDelta { vert: 19, dpos: [0.002, 0.001, -0.001], dnrm: [0.01, 0.02, 0.03] }],
                }],
            },
            body_vertex_count: 12345,
        };
        let replay = TallyReplay {
            work_spent: 12_345,
            work_path: "parts[0].shape".into(),
            predicted_triangles: 8_192,
            notes: vec!["facs:79".into(), "wrap:ok".into()],
            stats: vec![("parts[0].tris".into(), specula_core::Json::from(8192.0))],
            made_counts: 42,
            round_used: 3,
        };
        let assert_replay = |got: &TallyReplay| {
            assert_eq!(got.work_spent, replay.work_spent);
            assert_eq!(got.work_path, replay.work_path);
            assert_eq!(got.predicted_triangles, replay.predicted_triangles);
            assert_eq!(got.notes, replay.notes);
            assert_eq!(got.stats, replay.stats);
            assert_eq!(got.made_counts, replay.made_counts);
            assert_eq!(got.round_used, replay.round_used);
        };
        let blob4a = encode_stage_payload(StageId::FacsBodyDeltas, 0xfeed, &StagePayload::Stage4aFacs(Arc::new(body.clone())), &replay).expect("encode 4a");
        match decode_stage_payload(StageId::FacsBodyDeltas, 0xfeed, &blob4a) {
            Some((StagePayload::Stage4aFacs(dec), dec_r)) => { assert_eq!(*dec, body); assert_replay(&dec_r); }
            _ => panic!("failed to decode stage 4a"),
        }

        let tex = TextureSet {
            name: "atlas_skin".into(),
            size: 4,
            base_color: vec![128; 64],
            normal: Some(vec![200; 64]),
            metallic_roughness: vec![64; 64],
            emissive: None,
            alpha_cutoff: 0.0,
            hash: 0x1234_5678_9abc_def0,
            work: 999,
        };
        let blob6t = encode_stage_payload(StageId::ProceduralAtlases, 0xcafe, &StagePayload::Stage6Texture(Arc::new(tex.clone())), &replay).expect("encode 6t");
        match decode_stage_payload(StageId::ProceduralAtlases, 0xcafe, &blob6t) {
            Some((StagePayload::Stage6Texture(dec), dec_r)) => {
                assert_eq!(dec.name, tex.name);
                assert_eq!(dec.hash, tex.hash);
                assert_eq!(dec.base_color, tex.base_color);
                assert_eq!(dec.normal, tex.normal);
                assert_replay(&dec_r);
            }
            _ => panic!("failed to decode stage 6 texture"),
        }

        let w4 = WrinkleAtlas { size: 2, zones: vec![128; 16] };
        let w6 = WrinkleAtlasLr { size: 2, zones_primary: vec![128; 16], zones_extra: vec![200; 16] };
        let blob6w = encode_stage_payload(StageId::ProceduralAtlases, 0xbabe, &StagePayload::Stage6Wrinkle(Arc::new(w4.clone()), Arc::new(w6.clone())), &replay).expect("encode 6w");
        match decode_stage_payload(StageId::ProceduralAtlases, 0xbabe, &blob6w) {
            Some((StagePayload::Stage6Wrinkle(dw4, dw6), dec_r)) => {
                assert_eq!(dw4.zones, w4.zones);
                assert_eq!(dw6.zones_extra, w6.zones_extra);
                assert_replay(&dec_r);
            }
            _ => panic!("failed to decode stage 6 wrinkle"),
        }
    }
}
