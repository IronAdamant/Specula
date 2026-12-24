//! Ephemeral `Engine`-owned collaborative multi-stream store for Sight v4 (`SightStreams`),
//! modeled after [`crate::compare::Marks`].
//!
//! Each named stream locks a [`StreamSnapshot`] so multiple agents can inspect cached channels,
//! drop spatial [`StreamPin`]s, and record verified [`StreamVerdict`]s against the exact same
//! frozen frame. Total memory is strictly bounded by [`MAX_STREAM_BYTES`] (128 MiB LRU eviction).

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_core::Json;

use crate::authority::{path_in_world_scopes, Authority, WriterAuthority};
use crate::sight::Camera;
use crate::sight_probe::DrawProvenance;

/// Maximum number of open streams held concurrently.
pub const MAX_STREAMS: usize = 16;
/// Maximum number of spatial defect pins per stream.
pub const MAX_PINS_PER_STREAM: usize = 64;
/// Maximum number of corroboration/refutation verdicts per stream.
pub const MAX_VERDICTS_PER_STREAM: usize = 128;
/// Global LRU memory ceiling across all cached stream buffers (128 MiB).
pub const MAX_STREAM_BYTES: usize = 128 * 1024 * 1024;
/// Maximum length of a stream name.
pub const MAX_STREAM_NAME_LEN: usize = 64;

const PIN_OVERHEAD_BYTES: usize = 128;
const VERDICT_OVERHEAD_BYTES: usize = 128;

/// Frozen visual and structural snapshot owned by a [`SightStream`].
#[derive(Clone, Debug)]
pub struct StreamSnapshot {
    pub seq: u64,
    pub world_revision: u64,
    pub tick: u64,
    pub state_hash: u64,
    pub camera_version: u64,
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
    pub pbr_rgba: Arc<Vec<u8>>,
    pub draw_ids: Arc<Vec<u32>>,
    pub depth: Arc<Vec<f32>>,
    pub draw_provenances: Arc<Vec<DrawProvenance>>,
    pub aovs: BTreeMap<String, Arc<Vec<u8>>>,
    pub numbers: Json,
    pub nodes: Json,
}

/// Estimated heap bytes held by a slice of [`DrawProvenance`] entries (struct slots + owned strings).
pub fn draw_provenances_bytes(provs: &[DrawProvenance]) -> usize {
    provs.iter().map(|p| {
        std::mem::size_of::<DrawProvenance>()
            + p.entity_path.len()
            + p.part_name.len()
            + p.material_name.len()
            + p.provenance_prefix.len()
    }).sum()
}

impl StreamSnapshot {
    /// Estimated heap bytes held by this snapshot's cached pixel, ID, depth, provenance, AOV, and metadata buffers.
    pub fn estimated_bytes(&self) -> usize {
        let aov_bytes: usize = self.aovs.iter().map(|(k, v)| k.len() + v.len()).sum();
        self.pbr_rgba.len()
            + self.draw_ids.len() * 4
            + self.depth.len() * 4
            + draw_provenances_bytes(&self.draw_provenances)
            + aov_bytes
            + json_approx_bytes(&self.numbers)
            + json_approx_bytes(&self.nodes)
    }

    /// Returns `true` when `channel` is already populated in this locked snapshot.
    pub fn has_channel(&self, channel: &str) -> bool {
        match channel {
            "pbr" | "color" | "rgba" => !self.pbr_rgba.is_empty(),
            "id" | "ids" | "draw_ids" => !self.draw_ids.is_empty(),
            "depth" => !self.depth.is_empty(),
            "numbers" => !matches!(self.numbers, Json::Null),
            "nodes" => !matches!(self.nodes, Json::Null),
            "aov" => !self.aovs.is_empty(),
            other => self.aovs.get(other).is_some_and(|b| !b.is_empty()),
        }
    }

    /// Lists all cached channel names in deterministic order.
    pub fn cached_channels(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.pbr_rgba.is_empty() { out.push("pbr".to_owned()); }
        if !self.draw_ids.is_empty() { out.push("draw_ids".to_owned()); }
        if !self.depth.is_empty() { out.push("depth".to_owned()); }
        for (k, v) in &self.aovs { if !v.is_empty() { out.push(k.clone()); } }
        if !matches!(self.numbers, Json::Null) { out.push("numbers".to_owned()); }
        if !matches!(self.nodes, Json::Null) { out.push("nodes".to_owned()); }
        out
    }
}

/// Origin of a [`StreamPin`] (AGENTS.md Rule 15: engine-measured facts vs agent-reported notes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinProvenance {
    EngineMeasured,
    #[default]
    AgentReported,
}

impl PinProvenance {
    pub fn as_str(self) -> &'static str {
        match self {
            PinProvenance::EngineMeasured => "engine_measured",
            PinProvenance::AgentReported => "agent_reported",
        }
    }
}

/// Spatial defect or inspection pin attached to a snapshot of a [`SightStream`].
#[derive(Clone, Debug)]
pub struct StreamPin {
    pub pin_id: u64,
    pub snapshot_seq: u64,
    pub by: String,
    pub by_authority: WriterAuthority,
    pub provenance: PinProvenance,
    pub pixel_uv: [f32; 2],
    pub world_pos: [f32; 3],
    pub provenance_handle: String,
    pub defect_class: String,
    pub note: String,
}

impl StreamPin {
    fn estimated_bytes(&self) -> usize {
        PIN_OVERHEAD_BYTES + self.by.len() + self.provenance_handle.len() + self.defect_class.len() + self.note.len()
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pin_id", Json::from(self.pin_id)),
            ("snapshot_seq", Json::from(self.snapshot_seq)),
            ("by", Json::from(self.by.as_str())),
            ("by_authority", Json::from(self.by_authority.name())),
            ("provenance", Json::from(self.provenance.as_str())),
            ("pixel_uv", Json::arr(self.pixel_uv.map(Json::from))),
            ("world_pos", Json::arr(self.world_pos.map(Json::from))),
            ("provenance_handle", Json::from(self.provenance_handle.as_str())),
            ("defect_class", Json::from(self.defect_class.as_str())),
            ("note", Json::from(self.note.as_str())),
        ])
    }
}

/// Decision recorded by an inspecting agent on an existing [`StreamPin`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerdictDecision {
    Corroborate,
    Refute,
    Clarify,
    Resolved,
}

impl VerdictDecision {
    pub fn as_str(self) -> &'static str {
        match self { Self::Corroborate => "corroborate", Self::Refute => "refute", Self::Clarify => "clarify", Self::Resolved => "resolved" }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "corroborate" => Some(Self::Corroborate), "refute" => Some(Self::Refute),
            "clarify" => Some(Self::Clarify), "resolved" => Some(Self::Resolved), _ => None,
        }
    }
}

/// Agent-reported verdict linked to a [`StreamPin`] in a [`SightStream`].
#[derive(Clone, Debug)]
pub struct StreamVerdict {
    pub verdict_id: u64,
    pub pin_id: u64,
    pub snapshot_seq: u64,
    pub by: String,
    pub by_authority: WriterAuthority,
    pub decision: VerdictDecision,
    pub agent_reported: Json,
    pub note: String,
}

impl StreamVerdict {
    fn estimated_bytes(&self) -> usize {
        VERDICT_OVERHEAD_BYTES + self.by.len() + self.note.len() + json_approx_bytes(&self.agent_reported)
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("verdict_id", Json::from(self.verdict_id)),
            ("pin_id", Json::from(self.pin_id)),
            ("snapshot_seq", Json::from(self.snapshot_seq)),
            ("by", Json::from(self.by.as_str())),
            ("by_authority", Json::from(self.by_authority.name())),
            ("decision", Json::from(self.decision.as_str())),
            ("agent_reported", self.agent_reported.clone()),
            ("note", Json::from(self.note.as_str())),
        ])
    }
}

/// One named collaborative Sight stream holding its latest snapshot, spatial pins, and verdicts.
#[derive(Clone, Debug)]
pub struct SightStream {
    pub name: String,
    pub owner_key: String,
    pub opened_by: String,
    pub by_authority: WriterAuthority,
    pub world_scopes: Vec<String>,
    pub camera_ref: Option<String>,
    pub snapshot: StreamSnapshot,
    pub pins: Vec<StreamPin>,
    pub verdicts: Vec<StreamVerdict>,
    last_used: u64,
}

impl SightStream {
    /// Returns `true` when `(caller_key, caller_auth, caller_scopes)` may read or mutate this stream:
    /// stream owner OR operator-granted Reviewer/Lead/Owner (`Authority >= Authority::Reviewer`)
    /// whose `world_scopes` cover this stream's scopes.
    pub fn can_access(&self, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> bool {
        if self.owner_key != caller_key && caller_auth < Authority::Reviewer { return false; }
        caller_scopes.is_empty() || (!self.world_scopes.is_empty() && self.world_scopes.iter().all(|s| path_in_world_scopes(caller_scopes, s)))
    }

    /// Total estimated heap memory held by this stream (snapshot buffers + pins + verdicts).
    pub fn estimated_bytes(&self) -> usize {
        self.name.len() + self.owner_key.len() + self.opened_by.len()
            + self.world_scopes.iter().map(String::len).sum::<usize>() + self.camera_ref.as_ref().map_or(0, String::len)
            + self.snapshot.estimated_bytes()
            + self.pins.iter().map(StreamPin::estimated_bytes).sum::<usize>()
            + self.verdicts.iter().map(StreamVerdict::estimated_bytes).sum::<usize>()
    }

    /// Compact summary JSON for `list()` and open/refresh replies.
    pub fn summary_json(&self) -> Json {
        let mut obj = Json::obj([
            ("name", Json::from(self.name.as_str())),
            ("opened_by", Json::from(self.opened_by.as_str())),
            ("by_authority", Json::from(self.by_authority.name())),
            ("seq", Json::from(self.snapshot.seq)),
            ("world_revision", Json::from(self.snapshot.world_revision)),
            ("tick", Json::from(self.snapshot.tick)),
            ("state_hash", Json::from(format!("{:016x}", self.snapshot.state_hash))),
            ("camera_version", Json::from(self.snapshot.camera_version)),
            ("width", Json::from(self.snapshot.width)),
            ("height", Json::from(self.snapshot.height)),
            ("channels", Json::arr(self.snapshot.cached_channels().into_iter().map(Json::from))),
            ("pin_count", Json::from(self.pins.len())),
            ("verdict_count", Json::from(self.verdicts.len())),
            ("bytes", Json::from(self.estimated_bytes())),
        ]);
        if let Some(cam) = &self.camera_ref { obj.set("camera_ref", Json::from(cam.as_str())); }
        obj
    }

    pub fn pin(&self, pin_id: u64) -> Option<&StreamPin> {
        self.pins.iter().find(|p| p.pin_id == pin_id)
    }

    pub fn verdicts_for(&self, pin_id: u64) -> Vec<&StreamVerdict> {
        self.verdicts.iter().filter(|v| v.pin_id == pin_id).collect()
    }
}

/// Engine-owned store of all active Sight v4 collaborative streams with strict count and byte LRU caps.
#[derive(Default)]
pub struct SightStreams {
    streams: BTreeMap<String, SightStream>,
    clock: u64,
    next_seq: u64,
    next_pin_id: u64,
    next_verdict_id: u64,
}

impl SightStreams {
    fn evict_lru_except(&mut self, keep: &str) -> bool {
        let victim = self
            .streams
            .iter()
            .filter(|(k, _)| k.as_str() != keep)
            .min_by(|(ka, a), (kb, b)| a.last_used.cmp(&b.last_used).then(ka.cmp(kb)))
            .map(|(k, _)| k.clone());
        match victim {
            Some(k) => self.streams.remove(&k).is_some(),
            None => false,
        }
    }

    /// Opens a new stream or refreshes an existing stream's locked snapshot, returning monotonic
    /// `snapshot.seq`. Enforces tenant/authority isolation, [`MAX_STREAMS`], and [`MAX_STREAM_BYTES`].
    #[allow(clippy::too_many_arguments)]
    pub fn open_or_refresh(
        &mut self,
        name: String,
        owner_key: String,
        opened_by: String,
        caller_auth: Authority,
        by_authority: WriterAuthority,
        world_scopes: Vec<String>,
        camera_ref: Option<String>,
        mut snap: StreamSnapshot,
    ) -> Result<u64, String> {
        if name.is_empty() || name.chars().count() > MAX_STREAM_NAME_LEN {
            return Err(format!("stream name must be 1..={MAX_STREAM_NAME_LEN} chars"));
        }
        if let Some(existing) = self.streams.get(&name) {
            if !existing.can_access(&owner_key, caller_auth, &world_scopes) {
                return Err("stream_access_denied".into());
            }
        }
        let retained_bytes = self.streams.get(&name).map_or_else(
            || name.len() + owner_key.len() + opened_by.len() + world_scopes.iter().map(String::len).sum::<usize>() + camera_ref.as_ref().map_or(0, String::len),
            |e| e.estimated_bytes().saturating_sub(e.snapshot.estimated_bytes()),
        );
        let total_bytes = snap.estimated_bytes().saturating_add(retained_bytes);
        if total_bytes > MAX_STREAM_BYTES {
            return Err(format!("stream snapshot ({total_bytes} bytes) exceeds MAX_STREAM_BYTES ({MAX_STREAM_BYTES})"));
        }
        self.next_seq += 1;
        let seq = self.next_seq;
        snap.seq = seq;
        self.clock += 1;
        let now = self.clock;
        if let Some(existing) = self.streams.get_mut(&name) {
            existing.snapshot = snap;
            if camera_ref.is_some() { existing.camera_ref = camera_ref; }
            existing.last_used = now;
        } else {
            self.streams.insert(
                name.clone(),
                SightStream {
                    name: name.clone(), owner_key, opened_by, by_authority, world_scopes, camera_ref,
                    snapshot: snap, pins: Vec::new(), verdicts: Vec::new(), last_used: now,
                },
            );
        }
        while self.streams.len() > MAX_STREAMS && self.evict_lru_except(&name) {}
        while self.total_bytes() > MAX_STREAM_BYTES && self.evict_lru_except(&name) {}
        Ok(seq)
    }

    /// Looks up a stream visible to `(caller_key, caller_auth, caller_scopes)` and bumps LRU.
    pub fn get_for(&mut self, name: &str, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> Result<&SightStream, &'static str> {
        self.clock += 1;
        let now = self.clock;
        let s = self.streams.get_mut(name).ok_or("stream_not_found")?;
        if !s.can_access(caller_key, caller_auth, caller_scopes) { return Err("stream_access_denied"); }
        s.last_used = now;
        Ok(s)
    }

    /// Read-only tenant-checked lookup without touching LRU timestamps.
    pub fn peek_for(&self, name: &str, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> Result<&SightStream, &'static str> {
        let s = self.streams.get(name).ok_or("stream_not_found")?;
        if !s.can_access(caller_key, caller_auth, caller_scopes) { return Err("stream_access_denied"); }
        Ok(s)
    }

    /// Returns `Err("snapshot_superseded")` if `channel` is not cached in the locked snapshot AND
    /// `current_world_rev != snap.world_revision`, enforcing tenant/authority isolation first.
    pub fn check_channel_ready_for(
        &self, name: &str, channel: &str, current_world_rev: u64,
        caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<(), &'static str> {
        let stream = self.peek_for(name, caller_key, caller_auth, caller_scopes)?;
        if stream.snapshot.has_channel(channel) || current_world_rev == stream.snapshot.world_revision {
            Ok(())
        } else {
            Err("snapshot_superseded")
        }
    }

    /// Appends a spatial pin to stream `name`, enforcing tenant isolation, [`MAX_PINS_PER_STREAM`],
    /// and [`MAX_STREAM_BYTES`].
    pub fn add_pin_for(
        &mut self, name: &str, mut pin: StreamPin,
        caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<u64, &'static str> {
        let extra = pin.estimated_bytes();
        {
            let stream = self.peek_for(name, caller_key, caller_auth, caller_scopes)?;
            if stream.pins.len() >= MAX_PINS_PER_STREAM { return Err("max_pins_reached"); }
        }
        while self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES && self.evict_lru_except(name) {}
        if self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES { return Err("stream_memory_limit"); }
        let stream = self.streams.get_mut(name).ok_or("stream_not_found")?;
        self.next_pin_id += 1;
        pin.pin_id = self.next_pin_id;
        if pin.snapshot_seq == 0 { pin.snapshot_seq = stream.snapshot.seq; }
        self.clock += 1;
        stream.last_used = self.clock;
        stream.pins.push(pin);
        Ok(self.next_pin_id)
    }

    /// Appends a verdict referencing an existing pin, enforcing tenant isolation,
    /// [`MAX_VERDICTS_PER_STREAM`], and [`MAX_STREAM_BYTES`].
    pub fn add_verdict_for(
        &mut self, name: &str, mut verdict: StreamVerdict,
        caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<u64, &'static str> {
        let extra = verdict.estimated_bytes();
        {
            let stream = self.peek_for(name, caller_key, caller_auth, caller_scopes)?;
            if !stream.pins.iter().any(|p| p.pin_id == verdict.pin_id) { return Err("pin_not_found"); }
            if stream.verdicts.len() >= MAX_VERDICTS_PER_STREAM { return Err("max_verdicts_reached"); }
        }
        while self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES && self.evict_lru_except(name) {}
        if self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES { return Err("stream_memory_limit"); }
        let stream = self.streams.get_mut(name).ok_or("stream_not_found")?;
        self.next_verdict_id += 1;
        verdict.verdict_id = self.next_verdict_id;
        if verdict.snapshot_seq == 0 { verdict.snapshot_seq = stream.snapshot.seq; }
        self.clock += 1;
        stream.last_used = self.clock;
        stream.verdicts.push(verdict);
        Ok(self.next_verdict_id)
    }

    pub fn list_for(&self, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> Vec<Json> {
        self.streams.values().filter(|s| s.can_access(caller_key, caller_auth, caller_scopes)).map(SightStream::summary_json).collect()
    }

    pub fn close_for(&mut self, name: &str, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> Result<bool, &'static str> {
        let Some(s) = self.streams.get(name) else { return Ok(false) };
        if !s.can_access(caller_key, caller_auth, caller_scopes) { return Err("stream_access_denied"); }
        Ok(self.streams.remove(name).is_some())
    }

    pub fn total_bytes(&self) -> usize { self.streams.values().map(SightStream::estimated_bytes).sum() }
    pub fn len(&self) -> usize { self.streams.len() }
    pub fn is_empty(&self) -> bool { self.streams.is_empty() }
}

fn json_approx_bytes(v: &Json) -> usize {
    match v {
        Json::Null | Json::Bool(_) => 8,
        Json::Num(_) => 16,
        Json::Str(s) => 24 + s.len(),
        Json::Arr(a) => 24 + a.iter().map(json_approx_bytes).sum::<usize>(),
        Json::Obj(o) => 24 + o.iter().map(|(k, val)| 24 + k.len() + json_approx_bytes(val)).sum::<usize>(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::Vec3;

    fn sample_snap(world_rev: u64, rgba_bytes: usize) -> StreamSnapshot {
        StreamSnapshot {
            seq: 0, world_revision: world_rev, tick: 10, state_hash: 0xabcd_1234, camera_version: 1,
            camera: Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::ZERO, 50.0), width: 64, height: 64,
            pbr_rgba: Arc::new(vec![0u8; rgba_bytes]), draw_ids: Arc::new(Vec::new()), depth: Arc::new(Vec::new()),
            draw_provenances: Arc::new(Vec::new()), aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null,
        }
    }

    fn make_pin(by: &str, auth: WriterAuthority, handle: &str) -> StreamPin {
        StreamPin {
            pin_id: 0, snapshot_seq: 0, by: by.into(), by_authority: auth, provenance: PinProvenance::AgentReported,
            pixel_uv: [0.42, 0.31], world_pos: [0.05, 1.48, 0.02], provenance_handle: handle.into(),
            defect_class: "clipping".into(), note: "clip".into(),
        }
    }

    #[test]
    fn enforces_max_streams_and_lru_byte_eviction() {
        let mut store = SightStreams::default();
        for i in 0..MAX_STREAMS {
            assert_eq!(store.open_or_refresh(format!("s{i:02}"), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, 1024)).unwrap(), (i + 1) as u64);
        }
        assert!(store.get_for("s00", "k_ann", Authority::Agent, &[]).is_ok());
        store.open_or_refresh("overflow".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, 1024)).unwrap();
        assert_eq!(store.len(), MAX_STREAMS);
        assert!(store.peek_for("s00", "k_ann", Authority::Agent, &[]).is_ok() && store.peek_for("s01", "k_ann", Authority::Agent, &[]).is_err());

        let mut big = SightStreams::default();
        let fifty_mib = 50 * 1024 * 1024;
        big.open_or_refresh("a".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, fifty_mib)).unwrap();
        big.open_or_refresh("b".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, fifty_mib)).unwrap();
        assert!(big.get_for("a", "k_ann", Authority::Agent, &[]).is_ok());
        big.open_or_refresh("c".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, fifty_mib)).unwrap();
        assert!(big.total_bytes() <= MAX_STREAM_BYTES && big.peek_for("a", "k_ann", Authority::Agent, &[]).is_ok() && big.peek_for("c", "k_ann", Authority::Agent, &[]).is_ok() && big.peek_for("b", "k_ann", Authority::Agent, &[]).is_err());
        assert_eq!(big.close_for("a", "k_ann", Authority::Agent, &[]), Ok(true));
        assert_eq!(big.close_for("missing", "k_ann", Authority::Agent, &[]), Ok(false));
    }

    #[test]
    fn snapshot_superseded_and_tenant_isolation_protect_streams() {
        let mut store = SightStreams::default();
        let mut snap = sample_snap(42, 64);
        snap.aovs.insert("normal".into(), Arc::new(vec![128u8; 64]));
        store.open_or_refresh("face".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, vec!["/team_a".into()], Some("cam_face".into()), snap).unwrap();
        assert_eq!(store.check_channel_ready_for("face", "pbr", 99, "k_scout", Authority::Agent, &[]), Ok(()));
        assert_eq!(store.check_channel_ready_for("face", "normal", 99, "k_scout", Authority::Agent, &[]), Ok(()));
        assert_eq!(store.check_channel_ready_for("face", "roughness", 42, "k_scout", Authority::Agent, &[]), Ok(()));
        assert_eq!(store.check_channel_ready_for("face", "roughness", 43, "k_scout", Authority::Agent, &[]), Err("snapshot_superseded"));
        assert_eq!(store.check_channel_ready_for("nope", "pbr", 42, "k_scout", Authority::Agent, &[]), Err("stream_not_found"));
        // Foreign plain agent is denied; operator-granted reviewer in scope is allowed; reviewer in wrong scope is denied.
        assert_eq!(store.get_for("face", "k_other", Authority::Agent, &[]).err(), Some("stream_access_denied"));
        assert_eq!(store.close_for("face", "k_other", Authority::Agent, &[]), Err("stream_access_denied"));
        assert!(store.list_for("k_other", Authority::Agent, &[]).is_empty());
        assert!(store.get_for("face", "k_rev", Authority::Reviewer, &["/team_a".into()]).is_ok());
        assert_eq!(store.get_for("face", "k_rev_b", Authority::Reviewer, &["/team_b".into()]).err(), Some("stream_access_denied"));
    }

    #[test]
    fn cross_scope_refresh_cannot_broaden_or_bypass_owner_scopes() {
        let mut store = SightStreams::default();
        let team_a = vec!["/team_a".to_owned()];
        let team_b = vec!["/team_b".to_owned()];
        store.open_or_refresh("scoped".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, team_a.clone(), None, sample_snap(1, 64)).unwrap();
        // Same owner_key with a different or narrower scope cannot read or refresh the stream.
        assert_eq!(store.get_for("scoped", "k_scout", Authority::Agent, &team_b).err(), Some("stream_access_denied"));
        assert_eq!(store.open_or_refresh("scoped".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, team_b.clone(), None, sample_snap(2, 64)), Err("stream_access_denied".into()));
        // Unrestricted stream cannot be accessed or refreshed by same owner_key in a restricted session.
        store.open_or_refresh("unscoped".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(1, 64)).unwrap();
        assert_eq!(store.get_for("unscoped", "k_scout", Authority::Agent, &team_a).err(), Some("stream_access_denied"));
        assert_eq!(store.open_or_refresh("unscoped".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, team_a.clone(), None, sample_snap(2, 64)), Err("stream_access_denied".into()));
        // Unrestricted reviewer refresh preserves existing stream's narrower world_scopes.
        store.open_or_refresh("scoped".into(), "k_rev".into(), "rev".into(), Authority::Reviewer, WriterAuthority::Reviewer, Vec::new(), None, sample_snap(3, 64)).unwrap();
        assert_eq!(store.peek_for("scoped", "k_rev", Authority::Reviewer, &[]).unwrap().world_scopes, team_a);
        // Retained pins count toward MAX_STREAM_BYTES on refresh.
        store.add_pin_for("scoped", make_pin("scout", WriterAuthority::Agent, "h"), "k_scout", Authority::Agent, &team_a).unwrap();
        assert!(store.open_or_refresh("scoped".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent, team_a, None, sample_snap(4, MAX_STREAM_BYTES)).is_err());
    }

    #[test]
    fn multi_agent_pins_verdicts_and_caps() {
        let mut store = SightStreams::default();
        let seq = store.open_or_refresh("collar".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, sample_snap(5, 256)).unwrap();
        let pin_id = store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, "shirt.collar_l"), "k_ann", Authority::Agent, &[]).unwrap();
        let v_id = store.add_verdict_for("collar", StreamVerdict {
            verdict_id: 0, pin_id, snapshot_seq: seq, by: "rev1".into(), by_authority: WriterAuthority::Reviewer,
            decision: VerdictDecision::Corroborate, agent_reported: Json::obj([("max_penetration_mm", Json::from(3.2))]), note: "confirmed".into(),
        }, "k_rev", Authority::Reviewer, &[]).unwrap();
        assert_eq!((pin_id, v_id), (1, 1));
        assert_eq!(store.add_verdict_for("collar", StreamVerdict {
            verdict_id: 0, pin_id: 999, snapshot_seq: seq, by: "rev1".into(), by_authority: WriterAuthority::Reviewer,
            decision: VerdictDecision::Refute, agent_reported: Json::Null, note: "bad".into(),
        }, "k_rev", Authority::Reviewer, &[]), Err("pin_not_found"));
        let s = store.peek_for("collar", "k_rev", Authority::Reviewer, &[]).unwrap();
        assert_eq!(s.pin(pin_id).unwrap().snapshot_seq, seq);
        assert_eq!(s.verdicts_for(pin_id).len(), 1);
        let vj = s.verdicts[0].to_json();
        assert_eq!(vj.get("by_authority").and_then(Json::as_str), Some(WriterAuthority::Reviewer.name()));
        assert!(vj.get("agent_reported").is_some() && vj.get("measured").is_none());
        assert_eq!(store.list_for("k_ann", Authority::Agent, &[]).len(), 1);
        for i in 1..MAX_PINS_PER_STREAM {
            store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, &format!("p{i}")), "k_ann", Authority::Agent, &[]).unwrap();
        }
        assert_eq!(store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, "over"), "k_ann", Authority::Agent, &[]), Err("max_pins_reached"));
    }
}
