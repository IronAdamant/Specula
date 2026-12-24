//! Ephemeral `Engine`-owned collaborative multi-stream store for Sight v4/v6 (`SightStreams`),
//! modeled after [`crate::compare::Marks`].
//!
//! Each named stream locks a [`StreamSnapshot`] so multiple agents can inspect cached channels,
//! drop spatial [`StreamPin`]s, cache bounded `auto_audit` entries, and record verified
//! [`StreamVerdict`]s against the exact same frozen frame. Access is split into
//! [`SightStream::can_collaborate`] (read/sync/pin/verdict/audit/diff/bundle/consensus) and
//! [`SightStream::can_manage`] (destructive refresh/close/share updates), always gated by
//! `world_scopes`. Total memory is strictly bounded by [`MAX_STREAM_BYTES`] (128 MiB LRU eviction).

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_core::Json;

use crate::authority::{name_problem, path_in_world_scopes, skeleton, Authority, WriterAuthority};
use crate::sight::Camera;
use crate::sight_probe::DrawProvenance;

/// Maximum number of open streams held concurrently.
pub const MAX_STREAMS: usize = 16;
/// Maximum number of spatial defect pins per stream.
pub const MAX_PINS_PER_STREAM: usize = 64;
/// Maximum number of corroboration/refutation verdicts per stream.
pub const MAX_VERDICTS_PER_STREAM: usize = 128;
/// Maximum number of collaborator names in `SightStream::share_with`.
pub const MAX_SHARE_WITH: usize = 8;
/// Maximum number of cached `auto_audit` entries per stream (FIFO ring).
pub const MAX_CACHED_AUDITS: usize = 16;
/// Maximum character length of `StreamVerdict::evidence_ref`.
pub const MAX_EVIDENCE_REF_LEN: usize = 128;
/// Global LRU memory ceiling across all cached stream buffers (128 MiB).
pub const MAX_STREAM_BYTES: usize = 128 * 1024 * 1024;
/// Maximum length of a stream name.
pub const MAX_STREAM_NAME_LEN: usize = 64;

const PIN_OVERHEAD_BYTES: usize = 128;
const VERDICT_OVERHEAD_BYTES: usize = 128;
const AUDIT_OVERHEAD_BYTES: usize = 128;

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
    FalsePositive,
    Clarify,
    Resolved,
}

impl VerdictDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Corroborate => "corroborate",
            Self::Refute => "refute",
            Self::FalsePositive => "false_positive",
            Self::Clarify => "clarify",
            Self::Resolved => "resolved",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "corroborate" => Some(Self::Corroborate),
            "refute" => Some(Self::Refute),
            "false_positive" => Some(Self::FalsePositive),
            "clarify" => Some(Self::Clarify),
            "resolved" => Some(Self::Resolved),
            _ => None,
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
    pub evidence_ref: Option<String>,
}

impl StreamVerdict {
    fn estimated_bytes(&self) -> usize {
        VERDICT_OVERHEAD_BYTES
            + self.by.len()
            + self.note.len()
            + self.evidence_ref.as_ref().map_or(0, String::len)
            + json_approx_bytes(&self.agent_reported)
    }

    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("verdict_id", Json::from(self.verdict_id)),
            ("pin_id", Json::from(self.pin_id)),
            ("snapshot_seq", Json::from(self.snapshot_seq)),
            ("by", Json::from(self.by.as_str())),
            ("by_authority", Json::from(self.by_authority.name())),
            ("decision", Json::from(self.decision.as_str())),
            ("agent_reported", self.agent_reported.clone()),
            ("note", Json::from(self.note.as_str())),
        ]);
        if let Some(ev) = &self.evidence_ref {
            obj.set("evidence_ref", Json::from(ev.as_str()));
        }
        obj
    }
}

/// Bounded cached result of an engine-run `auto_audit` pass tied to one `snapshot.seq`.
#[derive(Clone, Debug)]
pub struct CachedAuditEntry {
    pub id: String,
    pub seq: u64,
    pub preset: String,
    pub passed: bool,
    pub metrics: Json,
    pub failures: Vec<String>,
    pub defect_classes: Vec<String>,
    pub estimated_bytes: usize,
}

impl CachedAuditEntry {
    pub fn new(
        id: String, seq: u64, preset: String, passed: bool,
        metrics: Json, failures: Vec<String>, defect_classes: Vec<String>,
    ) -> Self {
        let estimated_bytes = AUDIT_OVERHEAD_BYTES
            + id.len()
            + preset.len()
            + json_approx_bytes(&metrics)
            + failures.iter().map(String::len).sum::<usize>()
            + defect_classes.iter().map(String::len).sum::<usize>();
        Self { id, seq, preset, passed, metrics, failures, defect_classes, estimated_bytes }
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("id", Json::from(self.id.as_str())),
            ("seq", Json::from(self.seq)),
            ("preset", Json::from(self.preset.as_str())),
            ("passed", Json::Bool(self.passed)),
            ("metrics", self.metrics.clone()),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
            ("defect_classes", Json::arr(self.defect_classes.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Validates and deduplicates collaborator names for `SightStream::share_with`.
pub fn validate_share_with(names: &[String]) -> Result<Vec<String>, String> {
    if names.len() > MAX_SHARE_WITH {
        return Err(format!("'share_with' accepts at most {MAX_SHARE_WITH} agent names"));
    }
    let mut out = Vec::with_capacity(names.len());
    let mut seen = Vec::with_capacity(names.len());
    for n in names {
        if let Some(err) = name_problem(n) {
            return Err(format!("invalid 'share_with' name: {}", err.message));
        }
        let sk = skeleton(n);
        if !seen.iter().any(|s| s == &sk) {
            seen.push(sk);
            out.push(n.clone());
        }
    }
    Ok(out)
}

fn world_scopes_allow(caller_scopes: &[String], stream_scopes: &[String]) -> bool {
    caller_scopes.is_empty()
        || (!stream_scopes.is_empty() && stream_scopes.iter().all(|s| path_in_world_scopes(caller_scopes, s)))
}

/// One named collaborative Sight stream holding its latest snapshot, spatial pins, audits, and verdicts.
#[derive(Clone, Debug)]
pub struct SightStream {
    pub name: String,
    pub owner_key: String,
    pub opened_by: String,
    pub by_authority: WriterAuthority,
    pub world_scopes: Vec<String>,
    pub share_with: Vec<String>,
    pub camera_ref: Option<String>,
    pub snapshot: StreamSnapshot,
    pub pins: Vec<StreamPin>,
    pub verdicts: Vec<StreamVerdict>,
    pub last_audits: Vec<CachedAuditEntry>,
    last_used: u64,
}

impl SightStream {
    /// Non-destructive collaboration check (list/sync/pin/verdict/auto_audit/diff/bundle/consensus):
    /// always gated by `world_scopes`; allows stream creator, elevated authority (`>= Reviewer`),
    /// or any agent whose [`skeleton`] matches an entry in [`Self::share_with`].
    pub fn can_collaborate(&self, caller_key: &str, caller_name: &str, auth: Authority, caller_scopes: &[String]) -> bool {
        if !world_scopes_allow(caller_scopes, &self.world_scopes) {
            return false;
        }
        if self.owner_key == caller_key || auth >= Authority::Reviewer {
            return true;
        }
        if caller_name.is_empty() {
            return false;
        }
        let caller_sk = skeleton(caller_name);
        !caller_sk.is_empty() && self.share_with.iter().any(|n| skeleton(n) == caller_sk)
    }

    /// Destructive management check (`open refresh=true`, `close`, updating `share_with`):
    /// always gated by `world_scopes`; strictly stream creator OR elevated authority (`>= Reviewer`).
    pub fn can_manage(&self, caller_key: &str, auth: Authority, caller_scopes: &[String]) -> bool {
        if !world_scopes_allow(caller_scopes, &self.world_scopes) {
            return false;
        }
        self.owner_key == caller_key || auth >= Authority::Reviewer
    }

    /// Compatibility alias for [`Self::can_manage`].
    pub fn can_access(&self, caller_key: &str, caller_auth: Authority, caller_scopes: &[String]) -> bool {
        self.can_manage(caller_key, caller_auth, caller_scopes)
    }

    /// Total estimated heap memory held by this stream (snapshot buffers + pins + verdicts + audits).
    pub fn estimated_bytes(&self) -> usize {
        self.name.len() + self.owner_key.len() + self.opened_by.len()
            + self.world_scopes.iter().map(String::len).sum::<usize>()
            + self.share_with.iter().map(String::len).sum::<usize>()
            + self.camera_ref.as_ref().map_or(0, String::len)
            + self.snapshot.estimated_bytes()
            + self.pins.iter().map(StreamPin::estimated_bytes).sum::<usize>()
            + self.verdicts.iter().map(StreamVerdict::estimated_bytes).sum::<usize>()
            + self.last_audits.iter().map(|a| a.estimated_bytes).sum::<usize>()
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
            ("audit_count", Json::from(self.last_audits.len())),
            ("bytes", Json::from(self.estimated_bytes())),
        ]);
        if let Some(cam) = &self.camera_ref { obj.set("camera_ref", Json::from(cam.as_str())); }
        if !self.share_with.is_empty() {
            obj.set("share_with", Json::arr(self.share_with.iter().map(|s| Json::from(s.as_str()))));
        }
        obj
    }

    pub fn pin(&self, pin_id: u64) -> Option<&StreamPin> {
        self.pins.iter().find(|p| p.pin_id == pin_id)
    }

    pub fn verdicts_for(&self, pin_id: u64) -> Vec<&StreamVerdict> {
        self.verdicts.iter().filter(|v| v.pin_id == pin_id).collect()
    }
}

/// Engine-owned store of all active Sight v4/v6 collaborative streams with strict count and byte LRU caps.
#[derive(Default)]
pub struct SightStreams {
    streams: BTreeMap<String, SightStream>,
    clock: u64,
    next_seq: u64,
    next_pin_id: u64,
    next_verdict_id: u64,
    next_audit_id: u64,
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
    /// `snapshot.seq`. Enforces `can_manage` on existing streams, clears cached `last_audits` on
    /// refresh, and enforces [`MAX_STREAMS`] and [`MAX_STREAM_BYTES`].
    #[allow(clippy::too_many_arguments)]
    pub fn open_or_refresh(
        &mut self,
        name: String,
        owner_key: String,
        opened_by: String,
        caller_auth: Authority,
        by_authority: WriterAuthority,
        world_scopes: Vec<String>,
        share_with: Option<Vec<String>>,
        camera_ref: Option<String>,
        mut snap: StreamSnapshot,
    ) -> Result<u64, String> {
        if name.is_empty() || name.chars().count() > MAX_STREAM_NAME_LEN {
            return Err(format!("stream name must be 1..={MAX_STREAM_NAME_LEN} chars"));
        }
        let validated_share = match share_with {
            Some(sw) => Some(validate_share_with(&sw)?),
            None => None,
        };
        if let Some(existing) = self.streams.get(&name) {
            if !existing.can_manage(&owner_key, caller_auth, &world_scopes) {
                return Err("stream_access_denied".into());
            }
        }
        let share_bytes_new = validated_share.as_ref().map_or(0, |v| v.iter().map(String::len).sum());
        let retained_bytes = self.streams.get(&name).map_or_else(
            || {
                name.len() + owner_key.len() + opened_by.len()
                    + world_scopes.iter().map(String::len).sum::<usize>()
                    + share_bytes_new
                    + camera_ref.as_ref().map_or(0, String::len)
            },
            |e| {
                let audit_b: usize = e.last_audits.iter().map(|a| a.estimated_bytes).sum();
                let old_share_b: usize = e.share_with.iter().map(String::len).sum();
                let base = e.estimated_bytes().saturating_sub(e.snapshot.estimated_bytes()).saturating_sub(audit_b);
                if validated_share.is_some() { base.saturating_sub(old_share_b).saturating_add(share_bytes_new) } else { base }
            },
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
            existing.last_audits.clear();
            if let Some(sw) = validated_share { existing.share_with = sw; }
            if camera_ref.is_some() { existing.camera_ref = camera_ref; }
            existing.last_used = now;
        } else {
            self.streams.insert(
                name.clone(),
                SightStream {
                    name: name.clone(), owner_key, opened_by, by_authority, world_scopes,
                    share_with: validated_share.unwrap_or_default(), camera_ref,
                    snapshot: snap, pins: Vec::new(), verdicts: Vec::new(), last_audits: Vec::new(), last_used: now,
                },
            );
        }
        while self.streams.len() > MAX_STREAMS && self.evict_lru_except(&name) {}
        while self.total_bytes() > MAX_STREAM_BYTES && self.evict_lru_except(&name) {}
        Ok(seq)
    }

    /// Updates `share_with` on an existing stream in place (requires [`SightStream::can_manage`]).
    pub fn update_share_with_for(
        &mut self, name: &str, share_with: Vec<String>,
        caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<Json, String> {
        let validated = validate_share_with(&share_with)?;
        let (old_b, new_b) = {
            let s = self.peek_manage_for(name, caller_key, caller_auth, caller_scopes).map_err(str::to_owned)?;
            (s.share_with.iter().map(String::len).sum::<usize>(), validated.iter().map(String::len).sum::<usize>())
        };
        let extra = new_b.saturating_sub(old_b);
        while self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES && self.evict_lru_except(name) {}
        if self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES {
            return Err("stream_memory_limit".into());
        }
        let s = self.streams.get_mut(name).ok_or_else(|| "stream_not_found".to_owned())?;
        self.clock += 1;
        s.last_used = self.clock;
        s.share_with = validated;
        Ok(s.summary_json())
    }

    /// Looks up a stream visible to a collaborator (`can_collaborate`) and bumps LRU.
    pub fn get_for(
        &mut self, name: &str, caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<&SightStream, &'static str> {
        self.clock += 1;
        let now = self.clock;
        let s = self.streams.get_mut(name).ok_or("stream_not_found")?;
        if !s.can_collaborate(caller_key, caller_name, caller_auth, caller_scopes) {
            return Err("stream_access_denied");
        }
        s.last_used = now;
        Ok(s)
    }

    /// Read-only collaborator-checked lookup without touching LRU timestamps.
    pub fn peek_for(
        &self, name: &str, caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<&SightStream, &'static str> {
        let s = self.streams.get(name).ok_or("stream_not_found")?;
        if !s.can_collaborate(caller_key, caller_name, caller_auth, caller_scopes) {
            return Err("stream_access_denied");
        }
        Ok(s)
    }

    /// Read-only management-checked lookup (`can_manage`) without touching LRU timestamps.
    pub fn peek_manage_for(
        &self, name: &str, caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<&SightStream, &'static str> {
        let s = self.streams.get(name).ok_or("stream_not_found")?;
        if !s.can_manage(caller_key, caller_auth, caller_scopes) {
            return Err("stream_access_denied");
        }
        Ok(s)
    }

    /// Returns `Err("snapshot_superseded")` if `channel` is not cached in the locked snapshot AND
    /// `current_world_rev != snap.world_revision`, enforcing collaborator access first.
    #[allow(clippy::too_many_arguments)]
    pub fn check_channel_ready_for(
        &self, name: &str, channel: &str, current_world_rev: u64,
        caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<(), &'static str> {
        let stream = self.peek_for(name, caller_key, caller_name, caller_auth, caller_scopes)?;
        if stream.snapshot.has_channel(channel) || current_world_rev == stream.snapshot.world_revision {
            Ok(())
        } else {
            Err("snapshot_superseded")
        }
    }

    /// Appends a spatial pin to stream `name`, enforcing collaborator access, [`MAX_PINS_PER_STREAM`],
    /// and [`MAX_STREAM_BYTES`].
    pub fn add_pin_for(
        &mut self, name: &str, mut pin: StreamPin,
        caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<u64, &'static str> {
        let extra = pin.estimated_bytes();
        {
            let stream = self.peek_for(name, caller_key, caller_name, caller_auth, caller_scopes)?;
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

    /// Appends a verdict referencing an existing pin, enforcing collaborator access,
    /// [`MAX_VERDICTS_PER_STREAM`], and [`MAX_STREAM_BYTES`].
    pub fn add_verdict_for(
        &mut self, name: &str, mut verdict: StreamVerdict,
        caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<u64, &'static str> {
        let extra = verdict.estimated_bytes();
        {
            let stream = self.peek_for(name, caller_key, caller_name, caller_auth, caller_scopes)?;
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

    /// Caches a bounded `auto_audit` result on `name` for `seq`, enforcing collaborator access,
    /// [`MAX_CACHED_AUDITS`] FIFO eviction, and [`MAX_STREAM_BYTES`] LRU eviction.
    #[allow(clippy::too_many_arguments)]
    pub fn record_audit_for(
        &mut self, name: &str, seq: u64, preset: String, passed: bool, metrics: Json,
        failures: Vec<String>, defect_classes: Vec<String>,
        caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<String, &'static str> {
        {
            let stream = self.peek_for(name, caller_key, caller_name, caller_auth, caller_scopes)?;
            if stream.snapshot.seq != seq { return Err("snapshot_seq_changed"); }
        }
        let idx = self.next_audit_id + 1;
        let id = format!("audit:{name}:{seq}:{preset}:{idx}");
        let entry = CachedAuditEntry::new(id.clone(), seq, preset, passed, metrics, failures, defect_classes);
        let extra = entry.estimated_bytes;
        while self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES && self.evict_lru_except(name) {}
        if self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES {
            while self.total_bytes().saturating_add(extra) > MAX_STREAM_BYTES {
                let dropped = self.streams.get_mut(name).is_some_and(|s| !s.last_audits.is_empty() && { s.last_audits.remove(0); true });
                if !dropped { return Err("stream_memory_limit"); }
            }
        }
        let stream = self.streams.get_mut(name).ok_or("stream_not_found")?;
        while stream.last_audits.len() >= MAX_CACHED_AUDITS {
            stream.last_audits.remove(0);
        }
        self.next_audit_id = idx;
        self.clock += 1;
        stream.last_used = self.clock;
        stream.last_audits.push(entry);
        Ok(id)
    }

    pub fn list_for(
        &self, caller_key: &str, caller_name: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Vec<Json> {
        self.streams
            .values()
            .filter(|s| s.can_collaborate(caller_key, caller_name, caller_auth, caller_scopes))
            .map(SightStream::summary_json)
            .collect()
    }

    pub fn close_for(
        &mut self, name: &str, caller_key: &str, caller_auth: Authority, caller_scopes: &[String],
    ) -> Result<bool, &'static str> {
        let Some(s) = self.streams.get(name) else { return Ok(false) };
        if !s.can_manage(caller_key, caller_auth, caller_scopes) { return Err("stream_access_denied"); }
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
            assert_eq!(store.open_or_refresh(format!("s{i:02}"), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, 1024)).unwrap(), (i + 1) as u64);
        }
        assert!(store.get_for("s00", "k_ann", "ann", Authority::Agent, &[]).is_ok());
        store.open_or_refresh("overflow".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, 1024)).unwrap();
        assert_eq!(store.len(), MAX_STREAMS);
        assert!(store.peek_for("s00", "k_ann", "ann", Authority::Agent, &[]).is_ok() && store.peek_for("s01", "k_ann", "ann", Authority::Agent, &[]).is_err());

        let mut big = SightStreams::default();
        let fifty_mib = 50 * 1024 * 1024;
        big.open_or_refresh("a".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, fifty_mib)).unwrap();
        big.open_or_refresh("b".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, fifty_mib)).unwrap();
        assert!(big.get_for("a", "k_ann", "ann", Authority::Agent, &[]).is_ok());
        big.open_or_refresh("c".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, fifty_mib)).unwrap();
        assert!(big.total_bytes() <= MAX_STREAM_BYTES && big.peek_for("a", "k_ann", "ann", Authority::Agent, &[]).is_ok() && big.peek_for("c", "k_ann", "ann", Authority::Agent, &[]).is_ok() && big.peek_for("b", "k_ann", "ann", Authority::Agent, &[]).is_err());
        assert_eq!(big.close_for("a", "k_ann", Authority::Agent, &[]), Ok(true));
        assert_eq!(big.close_for("missing", "k_ann", Authority::Agent, &[]), Ok(false));
    }

    #[test]
    fn split_collaborate_vs_manage_and_world_scope_isolation() {
        let mut store = SightStreams::default();
        let team_a = vec!["/team_a".to_owned()];
        let team_b = vec!["/team_b".to_owned()];
        store.open_or_refresh(
            "face".into(), "k_scout".into(), "scout".into(), Authority::Agent, WriterAuthority::Agent,
            team_a.clone(), Some(vec!["Helper_1".into()]), Some("cam_face".into()), sample_snap(42, 64),
        ).unwrap();
        // Shared collaborator (matched case-blind via skeleton) inside scope can list/sync/pin/verdict/audit.
        assert_eq!(store.list_for("k_help", "helper_1", Authority::Agent, &team_a).len(), 1);
        assert!(store.get_for("face", "k_help", "helper_1", Authority::Agent, &team_a).is_ok());
        assert!(store.add_pin_for("face", make_pin("helper_1", WriterAuthority::Agent, "h"), "k_help", "helper_1", Authority::Agent, &team_a).is_ok());
        // Shared collaborator CANNOT manage (refresh overwrite or close) and CANNOT bypass world_scopes!
        assert_eq!(store.close_for("face", "k_help", Authority::Agent, &team_a), Err("stream_access_denied"));
        assert_eq!(store.open_or_refresh("face".into(), "k_help".into(), "helper_1".into(), Authority::Agent, WriterAuthority::Agent, team_a.clone(), None, None, sample_snap(43, 64)), Err("stream_access_denied".into()));
        assert_eq!(store.get_for("face", "k_help", "helper_1", Authority::Agent, &team_b).err(), Some("stream_access_denied"));
        // Unshared foreign plain agent is denied everything.
        assert!(store.list_for("k_other", "other", Authority::Agent, &team_a).is_empty());
        assert_eq!(store.get_for("face", "k_other", "other", Authority::Agent, &team_a).err(), Some("stream_access_denied"));
        // Elevated authority in scope can both collaborate and manage; wrong scope is denied.
        assert!(store.get_for("face", "k_rev", "rev", Authority::Reviewer, &team_a).is_ok());
        assert_eq!(store.get_for("face", "k_rev_b", "rev_b", Authority::Reviewer, &team_b).err(), Some("stream_access_denied"));
    }

    #[test]
    fn cached_audits_are_capped_counted_and_cleared_on_refresh() {
        let mut store = SightStreams::default();
        let seq1 = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(1, 256)).unwrap();
        let base_bytes = store.total_bytes();
        for i in 0..(MAX_CACHED_AUDITS + 4) {
            let id = store.record_audit_for("s", seq1, format!("p{i}"), true, Json::obj([("v", Json::from(i as u64))]), Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]).unwrap();
            assert!(id.starts_with("audit:s:1:p"));
        }
        assert!(store.total_bytes() > base_bytes, "audit bytes must count in estimated_bytes");
        let s = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        assert_eq!(s.last_audits.len(), MAX_CACHED_AUDITS);
        assert_eq!(s.last_audits[0].preset, "p4");
        // Refreshing clears last_audits and stale seq records are rejected.
        let seq2 = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(2, 256)).unwrap();
        assert_eq!(store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap().last_audits.len(), 0);
        assert_eq!(store.record_audit_for("s", seq1, "old".into(), true, Json::Null, Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]), Err("snapshot_seq_changed"));
        assert!(store.record_audit_for("s", seq2, "fresh".into(), true, Json::Null, Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]).is_ok());
    }

    #[test]
    fn multi_agent_pins_verdicts_evidence_ref_and_caps() {
        let mut store = SightStreams::default();
        let seq = store.open_or_refresh("collar".into(), "k_ann".into(), "ann".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, sample_snap(5, 256)).unwrap();
        let pin_id = store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, "shirt.collar_l"), "k_ann", "ann", Authority::Agent, &[]).unwrap();
        let v_id = store.add_verdict_for("collar", StreamVerdict {
            verdict_id: 0, pin_id, snapshot_seq: seq, by: "rev1".into(), by_authority: WriterAuthority::Reviewer,
            decision: VerdictDecision::FalsePositive, agent_reported: Json::obj([("max_penetration_mm", Json::from(3.2))]),
            note: "confirmed".into(), evidence_ref: Some("record:1".into()),
        }, "k_rev", "rev1", Authority::Reviewer, &[]).unwrap();
        assert_eq!((pin_id, v_id), (1, 1));
        let s = store.peek_for("collar", "k_rev", "rev1", Authority::Reviewer, &[]).unwrap();
        let vj = s.verdicts[0].to_json();
        assert_eq!(vj.get("decision").and_then(Json::as_str), Some("false_positive"));
        assert_eq!(vj.get("evidence_ref").and_then(Json::as_str), Some("record:1"));
        assert_eq!(VerdictDecision::parse("false_positive"), Some(VerdictDecision::FalsePositive));
        for i in 1..MAX_PINS_PER_STREAM {
            store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, &format!("p{i}")), "k_ann", "ann", Authority::Agent, &[]).unwrap();
        }
        assert_eq!(store.add_pin_for("collar", make_pin("ann", WriterAuthority::Agent, "over"), "k_ann", "ann", Authority::Agent, &[]), Err("max_pins_reached"));
    }
}
