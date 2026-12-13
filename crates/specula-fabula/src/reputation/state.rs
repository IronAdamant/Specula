//! Deterministic runtime reputation state (`props.reputation` single source of truth).
//!
//! Applies direct standing deltas with exact 1-hop rational integer spillover (`delta * num / den`,
//! truncated toward zero, never cascading) and emits structured tier-transition notices.

use super::{Reputation, Tier};
use crate::report::{clamp_i32, clamp_i64};
use specula_core::hash::StableHasher;
use specula_core::Json;
use std::collections::BTreeMap;
use std::fmt;

/// Structured runtime error returned by [`ReputationState`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReputationError {
    pub code: &'static str,
    pub target: String,
    pub message: String,
}

impl ReputationError {
    pub(crate) fn unknown_subject(target: &str) -> ReputationError {
        ReputationError {
            code: "unknown_subject",
            target: target.to_owned(),
            message: format!("reputation target \"{target}\" is not a known faction or NPC"),
        }
    }
}

impl fmt::Display for ReputationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ReputationError {}

/// One standing change produced by [`ReputationState::apply_delta`] or [`ReputationState::set_score`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingChange {
    pub target: String,
    pub old_score: i32,
    pub new_score: i32,
    pub old_tier: Option<String>,
    pub new_tier: Option<String>,
    /// `true` when this change came from a 1-hop spillover link rather than the direct target.
    pub from_spillover: bool,
}

impl StandingChange {
    /// Returns `true` if this standing change crossed a tier boundary.
    pub fn tier_changed(&self) -> bool {
        self.old_tier != self.new_tier
    }
}

/// One tier-transition notice emitted when a subject crosses from one standing tier to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierChange {
    pub target: String,
    pub old_tier: String,
    pub new_tier: String,
    pub old_score: i32,
    pub new_score: i32,
    pub from_spillover: bool,
}

/// Combined standing changes and tier-transition notices from one reputation update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReputationOutcome {
    pub changes: Vec<StandingChange>,
    pub tier_changes: Vec<TierChange>,
}

/// Deterministic runtime reputation standings for an actor (`props.reputation`).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReputationState {
    pub standings: BTreeMap<String, i32>,
}

impl ReputationState {
    /// Initializes standings for every faction and NPC from its declared `initial` score.
    pub fn from_def(rep: &Reputation) -> ReputationState {
        ReputationState { standings: rep.initial_standings() }
    }

    /// Returns the current integer standing for `target`, falling back to its declared `initial`.
    pub fn score(&self, rep: &Reputation, target: &str) -> Option<i32> {
        let subject = rep.subject(target)?;
        Some(self.standings.get(target).copied().unwrap_or(subject.initial))
    }

    /// Resolves the current standing [`Tier`] for `target`.
    pub fn tier<'a>(&self, rep: &'a Reputation, target: &str) -> Option<&'a Tier> {
        let score = self.score(rep, target)?;
        rep.tier_for(target, score)
    }

    /// Resolves the current standing tier id for `target`.
    pub fn tier_id<'a>(&self, rep: &'a Reputation, target: &str) -> Option<&'a str> {
        self.tier(rep, target).map(|t| t.id.as_str())
    }

    /// Applies a direct delta to `target` and exact 1-hop rational integer spillover
    /// (`delta * num / den`, truncated toward zero) to each configured spillover target.
    ///
    /// Spillover targets clamp to their own bounds and NEVER trigger secondary spillover hops.
    pub fn apply_delta(&mut self, rep: &Reputation, target: &str, delta: i32) -> Result<ReputationOutcome, ReputationError> {
        let Some(subject) = rep.subject(target) else {
            return Err(ReputationError::unknown_subject(target));
        };
        let mut outcome = ReputationOutcome::default();
        self.apply_single(rep, subject, i64::from(delta), false, &mut outcome);

        // Strictly 1-hop spillover: direct delta drives direct spillover links only.
        for sp in &subject.spillover {
            let Some(other) = rep.subject(&sp.target) else { continue };
            if sp.den == 0 {
                continue;
            }
            let spill = (i64::from(delta) * i64::from(sp.num)) / i64::from(sp.den);
            if spill == 0 {
                continue;
            }
            self.apply_single(rep, other, spill, true, &mut outcome);
        }
        Ok(outcome)
    }

    /// Sets `target` directly to `value` clamped to its bounds (no spillover) and records any
    /// resulting standing or tier change.
    pub fn set_score(&mut self, rep: &Reputation, target: &str, value: i32) -> Result<ReputationOutcome, ReputationError> {
        let Some(subject) = rep.subject(target) else {
            return Err(ReputationError::unknown_subject(target));
        };
        let mut outcome = ReputationOutcome::default();
        let old_score = self.standings.get(target).copied().unwrap_or(subject.initial);
        let new_score = clamp_i32(value, subject.bounds.min, subject.bounds.max);
        self.standings.insert(target.to_owned(), new_score);
        record_change(rep, target, old_score, new_score, false, &mut outcome);
        Ok(outcome)
    }

    fn apply_single(&mut self, rep: &Reputation, subject: &super::Subject, delta: i64, from_spillover: bool, outcome: &mut ReputationOutcome) {
        let old_score = self.standings.get(&subject.id).copied().unwrap_or(subject.initial);
        let new_score = clamp_i64(
            i64::from(old_score).saturating_add(delta),
            i64::from(subject.bounds.min),
            i64::from(subject.bounds.max),
        ) as i32;
        self.standings.insert(subject.id.clone(), new_score);
        record_change(rep, &subject.id, old_score, new_score, from_spillover, outcome);
    }

    /// Serializes to the canonical `props.reputation` world-state shape (`format: 1`, `scores`,
    /// `tiers`), matching `games/fama`.
    pub fn to_json(&self, rep: &Reputation) -> Json {
        let mut scores = Vec::with_capacity(self.standings.len());
        let mut tiers = Vec::with_capacity(self.standings.len());
        for (k, &v) in &self.standings {
            scores.push((k.clone(), Json::from(v)));
            if let Some(tier) = rep.tier_for(k, v) {
                tiers.push((k.clone(), Json::from(tier.id.as_str())));
            }
        }
        Json::obj([("format", Json::from(1i32)), ("scores", Json::Obj(scores)), ("tiers", Json::Obj(tiers))])
    }

    /// Feeds the canonical sorted standings into a deterministic [`StableHasher`].
    pub fn hash_state(&self, h: &mut StableHasher) {
        h.write_u64(self.standings.len() as u64);
        for (k, &v) in &self.standings {
            h.write_str(k);
            h.write_i64(i64::from(v));
        }
    }
}

fn record_change(
    rep: &Reputation,
    target: &str,
    old_score: i32,
    new_score: i32,
    from_spillover: bool,
    outcome: &mut ReputationOutcome,
) {
    if new_score == old_score {
        return;
    }
    let old_tier = rep.tier_for(target, old_score).map(|t| t.id.clone());
    let new_tier = rep.tier_for(target, new_score).map(|t| t.id.clone());
    if let (Some(from), Some(to)) = (&old_tier, &new_tier) {
        if from != to {
            outcome.tier_changes.push(TierChange {
                target: target.to_owned(),
                old_tier: from.clone(),
                new_tier: to.clone(),
                old_score,
                new_score,
                from_spillover,
            });
        }
    }
    outcome.changes.push(StandingChange {
        target: target.to_owned(),
        old_score,
        new_score,
        old_tier,
        new_tier,
        from_spillover,
    });
}
