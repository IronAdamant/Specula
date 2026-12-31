//! Multi-agent consensus review protocol & bundle packer for Sight v6 (`S6-8`):
//! `sight_stream action="bundle" | "consensus"`.
//!
//! Security & anti-handwave invariants:
//! - Collaborator access (`can_collaborate`) + `world_scopes` enforced on every read.
//! - Pins from older `snapshot_seq != current_seq` are tagged `"stale_seq"` and excluded from
//!   current pass/fail consensus.
//! - Authority checks compare [`WriterAuthority`] enum variants directly (zero role strings).
//! - Clearing an [`PinProvenance::EngineMeasured`] pin requires either (1) a passing engine
//!   `last_audits` entry at `current_seq` covering its `defect_class`, or (2) an elevated-authority
//!   verdict (`>= WriterAuthority::Reviewer`) citing a verified `evidence_ref` present in
//!   `stream.last_audits` (at `current_seq`) or `self.studio.shared.records()`.

use std::collections::BTreeSet;

use specula_core::Json;
use specula_protocol::SessionInfo;

use crate::authority::{skeleton, trusted, WriterAuthority};
use crate::capture::Answer;
use crate::records::{Kind as RecordKind, Records};
use crate::sight_compact::{shape_sight_output, ResolvedSightOutput};
use crate::sight_lab_stream::stream_err;
use crate::sight_stream::{
    CachedAuditEntry, PinProvenance, SightStream, StreamPin, StreamVerdict, VerdictDecision,
    MAX_EVIDENCE_REF_LEN,
};
use crate::swarm::Swarm;
use crate::Engine;

/// Verifies whether `ev_ref` refers to a genuine engine artifact: either a cached `auto_audit`
/// entry at `stream.snapshot.seq`, or an epoch-pinned engine record in `records` (`self.studio.shared`)
/// produced by a session authorized to collaborate on `stream` (matching `world_scopes` and tenancy).
/// Any forged, unknown, epoch-less, stale-seq, wrong-epoch, or cross-tenant reference returns `false`.
pub(crate) fn verify_evidence_ref(ev_ref: &str, stream: &SightStream, records: &Records, swarm: &Swarm) -> bool {
    let r = ev_ref.trim();
    if r.is_empty() || r.len() > MAX_EVIDENCE_REF_LEN { return false; }
    if stream.last_audits.iter().any(|a| a.seq == stream.snapshot.seq && a.id == r) { return true; }
    let (capture_only, rest) = if let Some(x) = r.strip_prefix("capture:") { (true, x) }
        else if let Some(x) = r.strip_prefix("record:") { (false, x) }
        else { return false; };
    let Some((epoch, id_s)) = rest.split_once(':') else { return false };
    if epoch != records.epoch() { return false; }
    let Ok(id) = id_s.parse::<u64>() else { return false };
    let Some(rec) = records.get(id) else { return false };
    if capture_only && rec.kind != RecordKind::Capture { return false; }
    let maker = SessionInfo { id: rec.session.clone(), ..Default::default() };
    let (maker_key, maker_name) = (swarm.key(&maker), swarm.name_of(&rec.session).unwrap_or_default());
    let (maker_auth, maker_scopes) = (trusted(swarm, &rec.session), swarm.world_scopes_of_key(&rec.session));
    stream.can_collaborate(&maker_key, &maker_name, maker_auth, maker_scopes)
}

/// Returns `true` when `entry` is a passing engine audit covering `pin_defect_class`.
pub(crate) fn audit_covers_defect(entry: &CachedAuditEntry, pin_defect_class: &str) -> bool {
    if !entry.passed { return false; }
    entry.preset == pin_defect_class
        || entry.defect_classes.iter().any(|d| d == pin_defect_class)
        || preset_defect_classes(&entry.preset).contains(&pin_defect_class)
}

fn preset_defect_classes(preset: &str) -> &'static [&'static str] {
    match preset {
        "general" => &["surface_ridge", "general"],
        "back_trap" => &["back_trap_ridge"],
        "eye_macro" => &["eyelid_horizontal_ridge"],
        "viseme_oo" => &["viseme_oo_teeth_visible", "viseme_oo_aperture", "viseme_oo_cheek_trench", "annular_normal_buckling", "annular_loop_buckling", "aperture_intrusion", "aperture_fringe_intrusion", "perioral_tear_slit", "fringe_tear_slit"],
        "chin_beard" => &["chin_beard_skin_bleed", "translucent_edge_speckle", "aperture_intrusion", "aperture_fringe_intrusion", "perioral_tear_slit", "fringe_tear_slit"],
        "hairline" => &["hairline_pre_seam_band"],
        "crown_shingle" => &["crown_shingle_periodicity"],
        "wrist_grip" => &["wrist_grip_crease", "wrist_grip_dark_crease"],
        "translucent_fringe" => &["translucent_edge_speckle", "aperture_intrusion", "aperture_fringe_intrusion", "perioral_tear_slit", "fringe_tear_slit", "translucent_fringe"],
        "loop_buckling" => &["annular_normal_buckling", "annular_loop_buckling", "mesh_loop_buckling", "loop_buckling"],
        "silhouette_smoothness" => &["silhouette_corner", "silhouette_angularity", "silhouette_smoothness"],
        "stripe_audit" => &["surface_or_baked_stripe", "stripe_audit"],
        _ => &[],
    }
}

/// Deterministic consensus summary for one [`StreamPin`].
#[derive(Clone, Debug)]
pub(crate) struct PinConsensus {
    pub pin_id: u64, pub snapshot_seq: u64, pub provenance: PinProvenance,
    pub defect_class: String, pub status: &'static str, pub reason: &'static str,
    pub cleared_by: Option<String>, pub rejected_evidence_refs: Vec<String>,
    pub verdict_count: usize, pub superseded_by_passing_audit: bool,
}

impl PinConsensus {
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("pin_id", Json::from(self.pin_id)), ("snapshot_seq", Json::from(self.snapshot_seq)),
            ("provenance", Json::from(self.provenance.as_str())), ("defect_class", Json::from(self.defect_class.as_str())),
            ("status", Json::from(self.status)), ("reason", Json::from(self.reason)), ("verdict_count", Json::from(self.verdict_count)),
        ]);
        if let Some(by) = &self.cleared_by { obj.set("cleared_by", Json::from(by.as_str())); }
        if !self.rejected_evidence_refs.is_empty() {
            obj.set("rejected_evidence_refs", Json::arr(self.rejected_evidence_refs.iter().map(|s| Json::from(s.as_str()))));
        }
        if self.superseded_by_passing_audit { obj.set("superseded_by_passing_audit", Json::Bool(true)); }
        obj
    }
}

/// Deterministic full-stream consensus evaluation.
#[derive(Clone, Debug)]
pub(crate) struct ConsensusReport {
    pub stream: String, pub current_seq: u64, pub quorum: u32, pub overall_status: &'static str,
    pub ready_to_approve: bool, pub blocking_pins: Vec<u64>, pub disputed_pins: Vec<u64>,
    pub resolved_pins: Vec<u64>, pub stale_seq_count: usize, pub pins: Vec<PinConsensus>,
}

impl ConsensusReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("stream", Json::from(self.stream.as_str())), ("current_seq", Json::from(self.current_seq)),
            ("quorum", Json::from(self.quorum)), ("overall_status", Json::from(self.overall_status)),
            ("ready_to_approve", Json::Bool(self.ready_to_approve)),
            ("blocking_pins", Json::arr(self.blocking_pins.iter().map(|&id| Json::from(id)))),
            ("disputed_pins", Json::arr(self.disputed_pins.iter().map(|&id| Json::from(id)))),
            ("resolved_pins", Json::arr(self.resolved_pins.iter().map(|&id| Json::from(id)))),
            ("stale_seq_count", Json::from(self.stale_seq_count)),
            ("pins", Json::arr(self.pins.iter().map(PinConsensus::to_json))),
        ])
    }
}

/// Pure deterministic consensus evaluator over a [`SightStream`] and an evidence-ref verifier.
pub(crate) fn evaluate_stream_consensus(
    stream: &SightStream, quorum: u32, verify_ev: impl Fn(&str) -> bool,
) -> ConsensusReport {
    let (cur_seq, quorum_n) = (stream.snapshot.seq, quorum.clamp(1, 8) as usize);
    let (mut blocking, mut disputed, mut resolved, mut stale_seq_count) = (Vec::new(), Vec::new(), Vec::new(), 0usize);
    let mut entries = Vec::with_capacity(stream.pins.len());

    for pin in &stream.pins {
        let passing_audit = stream.last_audits.iter().rev()
            .find(|a| a.seq == cur_seq && a.seq >= pin.snapshot_seq && audit_covers_defect(a, &pin.defect_class));
        if pin.snapshot_seq != cur_seq {
            stale_seq_count += 1;
            entries.push(PinConsensus {
                pin_id: pin.pin_id, snapshot_seq: pin.snapshot_seq, provenance: pin.provenance,
                defect_class: pin.defect_class.clone(), status: "stale_seq", reason: "pin_from_earlier_snapshot_seq",
                cleared_by: passing_audit.map(|a| a.id.clone()), rejected_evidence_refs: Vec::new(),
                verdict_count: stream.verdicts_for(pin.pin_id).len(), superseded_by_passing_audit: passing_audit.is_some(),
            });
            continue;
        }
        let verdicts: Vec<&StreamVerdict> = stream.verdicts.iter()
            .filter(|v| v.pin_id == pin.pin_id && v.snapshot_seq == cur_seq).collect();
        let pc = match pin.provenance {
            PinProvenance::EngineMeasured => eval_engine_measured_pin(pin, &verdicts, passing_audit, &verify_ev),
            PinProvenance::AgentReported => eval_agent_reported_pin(pin, &verdicts, quorum_n),
        };
        match pc.status {
            "verified_resolved" => resolved.push(pin.pin_id),
            "disputed_needs_tiebreak" => disputed.push(pin.pin_id),
            _ => blocking.push(pin.pin_id),
        }
        entries.push(pc);
    }

    let ready_to_approve = blocking.is_empty() && disputed.is_empty();
    let overall_status = if !blocking.is_empty() { "blocked" }
        else if !disputed.is_empty() { "disputed_needs_tiebreak" }
        else { "ready_to_approve" };
    ConsensusReport {
        stream: stream.name.clone(), current_seq: cur_seq, quorum: quorum.clamp(1, 8), overall_status,
        ready_to_approve, blocking_pins: blocking, disputed_pins: disputed, resolved_pins: resolved,
        stale_seq_count, pins: entries,
    }
}

fn eval_engine_measured_pin(
    pin: &StreamPin, verdicts: &[&StreamVerdict], passing_audit: Option<&CachedAuditEntry>,
    verify_ev: &impl Fn(&str) -> bool,
) -> PinConsensus {
    if let Some(audit) = passing_audit {
        return PinConsensus {
            pin_id: pin.pin_id, snapshot_seq: pin.snapshot_seq, provenance: pin.provenance,
            defect_class: pin.defect_class.clone(), status: "verified_resolved", reason: "engine_audit_passed",
            cleared_by: Some(audit.id.clone()), rejected_evidence_refs: Vec::new(),
            verdict_count: verdicts.len(), superseded_by_passing_audit: false,
        };
    }
    let (mut rejected, mut elevated_unverified, mut agent_challenge, mut corroborated) = (Vec::new(), false, false, false);
    for v in verdicts {
        match v.decision {
            VerdictDecision::Refute | VerdictDecision::FalsePositive | VerdictDecision::Resolved => {
                if v.by_authority >= WriterAuthority::Reviewer {
                    if let Some(ev) = v.evidence_ref.as_deref() {
                        if verify_ev(ev) {
                            return PinConsensus {
                                pin_id: pin.pin_id, snapshot_seq: pin.snapshot_seq, provenance: pin.provenance,
                                defect_class: pin.defect_class.clone(), status: "verified_resolved",
                                reason: "elevated_authority_with_verified_evidence", cleared_by: Some(ev.to_owned()),
                                rejected_evidence_refs: rejected, verdict_count: verdicts.len(), superseded_by_passing_audit: false,
                            };
                        }
                        rejected.push(ev.to_owned());
                    }
                    elevated_unverified = true;
                } else {
                    agent_challenge = true;
                }
            }
            VerdictDecision::Corroborate => corroborated = true,
            VerdictDecision::Clarify => {}
        }
    }
    let (status, reason) = if elevated_unverified { ("disputed_needs_tiebreak", "elevated_authority_missing_verified_evidence") }
        else if agent_challenge { ("disputed_needs_tiebreak", "agent_refute_cannot_clear_engine_measured") }
        else if corroborated { ("corroborated", "engine_measured_corroborated") }
        else { ("unresolved", "engine_measured_open") };
    PinConsensus {
        pin_id: pin.pin_id, snapshot_seq: pin.snapshot_seq, provenance: pin.provenance,
        defect_class: pin.defect_class.clone(), status, reason, cleared_by: None,
        rejected_evidence_refs: rejected, verdict_count: verdicts.len(), superseded_by_passing_audit: false,
    }
}

fn eval_agent_reported_pin(pin: &StreamPin, verdicts: &[&StreamVerdict], quorum: usize) -> PinConsensus {
    let (mut support, mut resolved_a, mut refute_a, mut elevated_clear) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), false);
    let pin_sk = skeleton(&pin.by);
    if !pin_sk.is_empty() { support.insert(pin_sk); }
    for v in verdicts {
        let sk = skeleton(&v.by);
        match v.decision {
            VerdictDecision::Resolved => {
                if v.by_authority >= WriterAuthority::Reviewer { elevated_clear = true; }
                if !sk.is_empty() { resolved_a.insert(sk); }
            }
            VerdictDecision::Refute | VerdictDecision::FalsePositive => {
                if v.by_authority >= WriterAuthority::Reviewer { elevated_clear = true; }
                if !sk.is_empty() { refute_a.insert(sk); }
            }
            VerdictDecision::Corroborate => { if !sk.is_empty() { support.insert(sk); } }
            VerdictDecision::Clarify => {}
        }
    }
    let (status, reason) = if elevated_clear { ("verified_resolved", "elevated_authority") }
        else if resolved_a.len() >= quorum { ("verified_resolved", "resolved_by_quorum") }
        else if !refute_a.is_empty() { ("disputed_needs_tiebreak", "disputed_by_refutation") }
        else if support.len() >= quorum { ("corroborated", "corroborated_by_quorum") }
        else { ("unresolved", "awaiting_verdicts") };
    PinConsensus {
        pin_id: pin.pin_id, snapshot_seq: pin.snapshot_seq, provenance: pin.provenance,
        defect_class: pin.defect_class.clone(), status, reason, cleared_by: None,
        rejected_evidence_refs: Vec::new(), verdict_count: verdicts.len(), superseded_by_passing_audit: false,
    }
}

impl Engine {
    /// Handles `sight_stream action="bundle"`: packages a compact deterministic review packet
    /// pinned strictly to `stream.snapshot.seq`, separating stale-seq pins cleanly.
    pub(crate) fn handle_sight_stream_bundle(&mut self, name: String, resolved: ResolvedSightOutput, session: &SessionInfo, to: Answer) {
        let (by, key) = (self.swarm.agent_name(session), self.swarm.key(session));
        let caller_auth = trusted(&self.swarm, &session.id);
        let stream = match self.sight_streams.get_for(&name, &key, &by, caller_auth, &session.auth.world_scopes) {
            Ok(s) => s,
            Err(code) => { let _ = to.reply.send(stream_err(code, &name)); return; }
        };
        let cur_seq = stream.snapshot.seq;
        let current_audits: Vec<Json> = stream.last_audits.iter().filter(|a| a.seq == cur_seq).map(CachedAuditEntry::to_json).collect();
        let audits_passed = stream.last_audits.iter().filter(|a| a.seq == cur_seq && a.passed).count();
        let audits_failed = stream.last_audits.iter().filter(|a| a.seq == cur_seq && !a.passed).count();
        let (mut current_pins, mut stale_pins, mut engine_pins, mut agent_pins) = (Vec::new(), Vec::new(), 0usize, 0usize);
        for pin in &stream.pins {
            let mut pj = pin.to_json();
            pj.set("verdicts", Json::Arr(stream.verdicts_for(pin.pin_id).into_iter().map(StreamVerdict::to_json).collect()));
            if pin.snapshot_seq == cur_seq {
                if pin.provenance == PinProvenance::EngineMeasured { engine_pins += 1; } else { agent_pins += 1; }
                current_pins.push(pj);
            } else {
                pj.set("status", Json::from("stale_seq"));
                stale_pins.push(pj);
            }
        }
        let consensus = {
            let recs = self.studio.shared.records();
            evaluate_stream_consensus(stream, 2, |ev| verify_evidence_ref(ev, stream, &recs, &self.swarm))
        };
        let summary = Json::obj([
            ("current_seq", Json::from(cur_seq)), ("current_pins", Json::from(current_pins.len())),
            ("engine_measured_pins", Json::from(engine_pins)), ("agent_reported_pins", Json::from(agent_pins)),
            ("stale_seq_count", Json::from(stale_pins.len())), ("audits_at_current_seq", Json::from(current_audits.len())),
            ("audits_passed", Json::from(audits_passed)), ("audits_failed", Json::from(audits_failed)),
            ("overall_status", Json::from(consensus.overall_status)), ("ready_to_approve", Json::Bool(consensus.ready_to_approve)),
        ]);
        let packet = Json::obj([
            ("stream", Json::from(stream.name.as_str())), ("current_seq", Json::from(cur_seq)),
            ("world_revision", Json::from(stream.snapshot.world_revision)), ("tick", Json::from(stream.snapshot.tick)),
            ("state_hash", Json::from(format!("{:016x}", stream.snapshot.state_hash))),
            ("width", Json::from(stream.snapshot.width)), ("height", Json::from(stream.snapshot.height)),
            ("camera", stream.snapshot.camera.to_json()),
            ("cached_channels", Json::arr(stream.snapshot.cached_channels().into_iter().map(Json::from))),
            ("numbers", stream.snapshot.numbers.clone()), ("audits", Json::Arr(current_audits)),
            ("pins", Json::Arr(current_pins)), ("stale_seq_pins", Json::Arr(stale_pins)),
            ("stale_seq_count", Json::from(consensus.stale_seq_count)), ("consensus", consensus.to_json()), ("summary", summary),
        ]);
        let _ = to.reply.send(shape_sight_output("sight_stream", packet, None, None, resolved));
    }

    /// Handles `sight_stream action="consensus"`: evaluates zero-bypass multi-agent consensus over
    /// all pins at `stream.snapshot.seq`.
    pub(crate) fn handle_sight_stream_consensus(&mut self, name: String, quorum: u32, resolved: ResolvedSightOutput, session: &SessionInfo, to: Answer) {
        let (by, key) = (self.swarm.agent_name(session), self.swarm.key(session));
        let caller_auth = trusted(&self.swarm, &session.id);
        let stream = match self.sight_streams.get_for(&name, &key, &by, caller_auth, &session.auth.world_scopes) {
            Ok(s) => s,
            Err(code) => { let _ = to.reply.send(stream_err(code, &name)); return; }
        };
        let report = {
            let recs = self.studio.shared.records();
            evaluate_stream_consensus(stream, quorum, |ev| verify_evidence_ref(ev, stream, &recs, &self.swarm))
        };
        let _ = to.reply.send(shape_sight_output("sight_stream", report.to_json(), None, None, resolved));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::Authority;
    use crate::sight::Camera;
    use crate::sight_stream::{SightStreams, StreamSnapshot};
    use specula_core::math::Vec3;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    fn snap() -> StreamSnapshot {
        StreamSnapshot {
            seq: 0, world_revision: 1, tick: 1, state_hash: 1, camera_version: 1,
            camera: Camera::new(Vec3::new(0.0, 1.5, 2.0), Vec3::ZERO, 45.0), width: 32, height: 32,
            pbr_rgba: Arc::new(vec![0; 32 * 32 * 4]), draw_ids: Arc::new(Vec::new()), depth: Arc::new(Vec::new()),
            draw_provenances: Arc::new(Vec::new()), aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null,
        }
    }

    #[test]
    fn engine_measured_pin_rejects_agent_refute_and_forged_evidence_ref() {
        let (mut store, mut recs, swarm) = (SightStreams::default(), Records::with_epoch("ep1".into()), Swarm::default());
        let cap_id = recs.add(RecordKind::Capture, "sight_frame", "k_a", Vec::new(), None);
        let seq = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, snap()).unwrap();
        let pid = store.add_pin_for("s", StreamPin {
            pin_id: 0, snapshot_seq: seq, by: "a".into(), by_authority: WriterAuthority::Agent,
            provenance: PinProvenance::EngineMeasured, pixel_uv: [0.5, 0.5], world_pos: [0.0; 3],
            provenance_handle: "h".into(), defect_class: "chin_beard_skin_bleed".into(), note: "bleed".into(),
        }, "k_a", "a", Authority::Agent, &[]).unwrap();
        let real_ref = format!("capture:ep1:{cap_id}");
        store.add_verdict_for("s", StreamVerdict {
            verdict_id: 0, pin_id: pid, snapshot_seq: seq, by: "a".into(), by_authority: WriterAuthority::Agent,
            decision: VerdictDecision::FalsePositive, agent_reported: Json::Null, note: "handwave".into(), evidence_ref: Some(real_ref.clone()),
        }, "k_a", "a", Authority::Agent, &[]).unwrap();
        let st = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        let r1 = evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm));
        assert!(!r1.ready_to_approve && r1.pins[0].status == "disputed_needs_tiebreak");

        store.add_verdict_for("s", StreamVerdict {
            verdict_id: 0, pin_id: pid, snapshot_seq: seq, by: "r1".into(), by_authority: WriterAuthority::Reviewer,
            decision: VerdictDecision::Refute, agent_reported: Json::Null, note: "forged".into(), evidence_ref: Some("capture:wrong:1".into()),
        }, "k_r", "r1", Authority::Reviewer, &[]).unwrap();
        let st = store.peek_for("s", "k_r", "r1", Authority::Reviewer, &[]).unwrap();
        let r2 = evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm));
        assert!(!r2.ready_to_approve && r2.pins[0].rejected_evidence_refs == vec!["capture:wrong:1"]);

        store.add_verdict_for("s", StreamVerdict {
            verdict_id: 0, pin_id: pid, snapshot_seq: seq, by: "r1".into(), by_authority: WriterAuthority::Reviewer,
            decision: VerdictDecision::Refute, agent_reported: Json::Null, note: "verified".into(), evidence_ref: Some(real_ref.clone()),
        }, "k_r", "r1", Authority::Reviewer, &[]).unwrap();
        let st = store.peek_for("s", "k_r", "r1", Authority::Reviewer, &[]).unwrap();
        let r3 = evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm));
        assert!(r3.ready_to_approve && r3.pins[0].status == "verified_resolved" && r3.pins[0].cleared_by.as_deref() == Some(real_ref.as_str()));
    }

    #[test]
    fn passing_engine_audit_clears_matching_defect_and_old_seq_pins_are_stale() {
        let (mut store, recs, swarm) = (SightStreams::default(), Records::with_epoch("ep2".into()), Swarm::default());
        let seq1 = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, snap()).unwrap();
        store.add_pin_for("s", StreamPin {
            pin_id: 0, snapshot_seq: seq1, by: "a".into(), by_authority: WriterAuthority::Agent,
            provenance: PinProvenance::EngineMeasured, pixel_uv: [0.5, 0.5], world_pos: [0.0; 3],
            provenance_handle: "h".into(), defect_class: "surface_or_baked_stripe".into(), note: "stripe".into(),
        }, "k_a", "a", Authority::Agent, &[]).unwrap();
        store.record_audit_for("s", seq1, "general".into(), true, Json::Null, Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]).unwrap();
        let st = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        assert!(!evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm)).ready_to_approve);
        let aid = store.record_audit_for("s", seq1, "stripe_audit".into(), true, Json::Null, Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]).unwrap();
        let st = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        let rep = evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm));
        assert!(rep.ready_to_approve && rep.pins[0].cleared_by.as_deref() == Some(aid.as_str()));
        let _seq2 = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, snap()).unwrap();
        let st2 = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        let rep2 = evaluate_stream_consensus(st2, 2, |ev| verify_evidence_ref(ev, st2, &recs, &swarm));
        assert!(rep2.ready_to_approve && rep2.stale_seq_count == 1 && rep2.pins[0].status == "stale_seq");
    }

    #[test]
    fn epoch_less_and_cross_tenant_record_refs_are_rejected() {
        let (mut store, mut recs, mut swarm) = (SightStreams::default(), Records::with_epoch("ep3".into()), Swarm::default());
        let sess_a = SessionInfo { id: "sid_a".into(), auth: specula_protocol::SessionAuth { world_scopes: vec!["/zone_a".into()], ..Default::default() }, ..Default::default() };
        let sess_b = SessionInfo { id: "sid_b".into(), auth: specula_protocol::SessionAuth { world_scopes: vec!["/zone_b".into()], ..Default::default() }, ..Default::default() };
        swarm.sync_session_auth(&sess_a);
        swarm.sync_session_auth(&sess_b);
        let id_a = recs.add(RecordKind::Capture, "sight_frame", "sid_a", Vec::new(), None);
        let id_b = recs.add(RecordKind::Capture, "sight_frame", "sid_b", Vec::new(), None);
        store.open_or_refresh("s".into(), "sid_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, vec!["/zone_a".into()], None, None, snap()).unwrap();
        let st = store.peek_for("s", "sid_a", "a", Authority::Agent, &["/zone_a".into()]).unwrap();
        assert!(!verify_evidence_ref(&format!("record:{id_a}"), st, &recs, &swarm), "epoch-less record:<id> must be rejected");
        assert!(!verify_evidence_ref(&format!("capture:{id_a}"), st, &recs, &swarm), "epoch-less capture:<id> must be rejected");
        assert!(!verify_evidence_ref(&format!("capture:ep3:{id_b}"), st, &recs, &swarm), "cross-tenant record must be rejected");
        assert!(verify_evidence_ref(&format!("capture:ep3:{id_a}"), st, &recs, &swarm));
    }

    #[test]
    fn passing_translucent_fringe_clears_aperture_intrusion_and_tear_slit_pins() {
        let (mut store, recs, swarm) = (SightStreams::default(), Records::with_epoch("ep4".into()), Swarm::default());
        let seq = store.open_or_refresh("s".into(), "k_a".into(), "a".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, snap()).unwrap();
        for cls in ["aperture_fringe_intrusion", "fringe_tear_slit"] {
            store.add_pin_for("s", StreamPin {
                pin_id: 0, snapshot_seq: seq, by: "a".into(), by_authority: WriterAuthority::Agent,
                provenance: PinProvenance::EngineMeasured, pixel_uv: [0.5, 0.5], world_pos: [0.0; 3],
                provenance_handle: "h".into(), defect_class: cls.into(), note: cls.into(),
            }, "k_a", "a", Authority::Agent, &[]).unwrap();
        }
        let aid = store.record_audit_for("s", seq, "translucent_fringe".into(), true, Json::Null, Vec::new(), Vec::new(), "k_a", "a", Authority::Agent, &[]).unwrap();
        let st = store.peek_for("s", "k_a", "a", Authority::Agent, &[]).unwrap();
        let rep = evaluate_stream_consensus(st, 2, |ev| verify_evidence_ref(ev, st, &recs, &swarm));
        assert!(rep.ready_to_approve && rep.resolved_pins.len() == 2);
        assert!(rep.pins.iter().all(|p| p.status == "verified_resolved" && p.cleared_by.as_deref() == Some(aid.as_str())));
    }
}
