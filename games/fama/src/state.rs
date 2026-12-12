//! Deterministic runtime reputation state (`props.reputation` single source of truth).
//!
//! Stores integer scores per subject and writes resolved tier ids beside them so cross-module
//! readers (`fabula`, `colloquium`) inspect `props.reputation` without embedding `reputation.json`.

use crate::data::{Data, Subject, MAX_FACTIONS, MAX_NPCS};
use specula_sdk::{SdkError, Value};
use std::collections::BTreeMap;

pub const FORMAT: i64 = 1;
const MAX_SUBJECTS: usize = MAX_FACTIONS + MAX_NPCS;

/// One standing change produced by [`State::apply_delta`] or [`State::set_score`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingChange {
    pub target: String,
    pub old_score: i32,
    pub new_score: i32,
    pub old_tier: Option<String>,
    pub new_tier: Option<String>,
    pub from_spillover: bool,
}

/// One tier-boundary transition produced when a subject enters a new standing tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierChange {
    pub target: String,
    pub old_tier: String,
    pub new_tier: String,
    pub old_score: i32,
    pub new_score: i32,
    pub from_spillover: bool,
}

/// Combined standing and tier changes from one reputation update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changes: Vec<StandingChange>,
    pub tier_changes: Vec<TierChange>,
}

/// An actor's reputation standings, persisted in `props.reputation`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub scores: BTreeMap<String, i32>,
}

impl State {
    pub fn from_data(data: &Data) -> State {
        State { scores: data.initial_scores() }
    }

    /// Reads `props.reputation`, filling any newly declared subjects with their initial score.
    /// Accepts `"scores"` (canonical) and `"standings"` (fallback for `specula-fabula` fixtures).
    pub fn from_value(v: &Value, data: &Data) -> Result<State, SdkError> {
        let mut scores = data.initial_scores();
        if v.is_null() {
            return Ok(State { scores });
        }
        let bad = |w: &str| SdkError::new("bad_reputation", format!("props.reputation: {w}"));
        if v.get("format").and_then(Value::as_i64) != Some(FORMAT) {
            return Err(bad(&format!("format must be {FORMAT}")));
        }
        let raw = v.get("scores").or_else(|| v.get("standings"));
        if let Some(map) = raw.and_then(Value::as_map) {
            if map.len() > MAX_SUBJECTS {
                return Err(bad("too many reputation entries"));
            }
            for (k, val) in map {
                let Some(n) = val.as_i64().and_then(|x| i32::try_from(x).ok()) else {
                    return Err(bad(&format!("score for '{k}' must be an integer")));
                };
                if let Some(sub) = data.subject(k) {
                    scores.insert(k.clone(), n.clamp(sub.bounds.min, sub.bounds.max));
                } else {
                    scores.insert(k.clone(), n);
                }
            }
        }
        Ok(State { scores })
    }

    /// Serializes to `props.reputation` (`format: 1`, `scores`, and resolved `tiers`).
    pub fn to_value(&self, data: &Data) -> Value {
        let mut scores = Value::map();
        let mut tiers = Value::map();
        for (k, &v) in &self.scores {
            scores.insert(k, v);
            if let Some(tier) = data.tier_for(k, v) {
                tiers.insert(k, tier.id.as_str());
            }
        }
        Value::map().with("format", FORMAT).with("scores", scores).with("tiers", tiers)
    }

    pub fn score(&self, data: &Data, target: &str) -> Option<i32> {
        let sub = data.subject(target)?;
        Some(self.scores.get(target).copied().unwrap_or(sub.initial))
    }

    pub fn tier_id<'a>(&self, data: &'a Data, target: &str) -> Option<&'a str> {
        let score = self.score(data, target)?;
        data.tier_for(target, score).map(|t| t.id.as_str())
    }

    /// Applies direct integer `delta` to `target` and exact 1-hop rational integer spillover
    /// (`delta * num / den`, truncated toward zero, clamped to each subject's `[min, max]`).
    /// Never cascades past 1 hop.
    pub fn apply_delta(&mut self, data: &Data, target: &str, delta: i32) -> Result<Outcome, SdkError> {
        let subject = data.subject_or_err(target)?;
        let mut out = Outcome::default();
        self.apply_one(data, subject, i64::from(delta), false, &mut out);
        for sp in &subject.spillover {
            let Some(other) = data.subject(&sp.target) else { continue };
            if sp.den == 0 {
                continue;
            }
            let spill = (i64::from(delta) * i64::from(sp.num)) / i64::from(sp.den);
            if spill == 0 {
                continue;
            }
            self.apply_one(data, other, spill, true, &mut out);
        }
        Ok(out)
    }

    /// Sets `target` directly to `value` clamped to `[min, max]` (no spillover).
    pub fn set_score(&mut self, data: &Data, target: &str, value: i32) -> Result<Outcome, SdkError> {
        let subject = data.subject_or_err(target)?;
        let mut out = Outcome::default();
        let old_score = self.scores.get(target).copied().unwrap_or(subject.initial);
        let new_score = value.clamp(subject.bounds.min, subject.bounds.max);
        self.scores.insert(target.to_owned(), new_score);
        record_change(data, target, old_score, new_score, false, &mut out);
        Ok(out)
    }

    fn apply_one(&mut self, data: &Data, subject: &Subject, delta: i64, from_spillover: bool, out: &mut Outcome) {
        let old_score = self.scores.get(&subject.id).copied().unwrap_or(subject.initial);
        let raw = i64::from(old_score).saturating_add(delta);
        let new_score = raw.clamp(i64::from(subject.bounds.min), i64::from(subject.bounds.max)) as i32;
        self.scores.insert(subject.id.clone(), new_score);
        record_change(data, &subject.id, old_score, new_score, from_spillover, out);
    }
}

fn record_change(data: &Data, target: &str, old_score: i32, new_score: i32, from_spillover: bool, out: &mut Outcome) {
    if new_score == old_score {
        return;
    }
    let old_tier = data.tier_for(target, old_score).map(|t| t.id.clone());
    let new_tier = data.tier_for(target, new_score).map(|t| t.id.clone());
    if let (Some(from), Some(to)) = (&old_tier, &new_tier) {
        if from != to {
            out.tier_changes.push(TierChange {
                target: target.to_owned(),
                old_tier: from.clone(),
                new_tier: to.clone(),
                old_score,
                new_score,
                from_spillover,
            });
        }
    }
    out.changes.push(StandingChange {
        target: target.to_owned(),
        old_score,
        new_score,
        old_tier,
        new_tier,
        from_spillover,
    });
}
