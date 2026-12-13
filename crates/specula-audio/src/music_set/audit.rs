#![forbid(unsafe_code)]
//! Offline BS.1770 loudness and true-peak auditor for [`MusicSet`].

use super::MusicSet;
use crate::babble::measure_pcm_bs1770;
use crate::dsp;
use crate::error::{AudioError, ErrorCode, Result};
use crate::providers::MusicSetProvider;
use crate::sound::{MAX_RATE, MIN_RATE};
use specula_core::{dmath, Json};
use std::collections::BTreeMap;

/// Maximum seconds decoded/rendered per cue during an offline audit (same ceiling as `audio_preview`).
pub const MAX_AUDIT_S: f64 = 120.0;
/// Maximum loudness spread (LU) allowed between the quietest and loudest audible cues in one set.
pub const MAX_AUDIT_JUMP_LU: f64 = 6.0;
/// Tracks at or below this integrated LUFS are flagged as silent.
pub const SILENCE_LUFS: f64 = -70.0;
const AUDIT_REF_RATE: u32 = 48_000;
const MAX_AUDIT_SAMPLES: usize = (MAX_AUDIT_S as usize) * (AUDIT_REF_RATE as usize) * 2;

/// Severity of one [`MusicAuditFinding`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditSeverity {
    Error,
    Warning,
}

impl AuditSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditSeverity::Error => "error",
            AuditSeverity::Warning => "warning",
        }
    }
}

/// One structured diagnostic produced by [`audit_music_set`].
#[derive(Clone, Debug, PartialEq)]
pub struct MusicAuditFinding {
    pub mood: Option<String>,
    pub severity: AuditSeverity,
    pub code: String,
    pub message: String,
    pub measured: Option<f64>,
    pub limit: Option<f64>,
}

impl MusicAuditFinding {
    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("severity", Json::from(self.severity.as_str())),
            ("code", Json::from(self.code.as_str())),
            ("message", Json::from(self.message.as_str())),
        ];
        if let Some(m) = &self.mood {
            fields.push(("mood", Json::from(m.as_str())));
        }
        if let Some(v) = self.measured {
            fields.push(("measured", Json::from(round2(v))));
        }
        if let Some(v) = self.limit {
            fields.push(("limit", Json::from(round2(v))));
        }
        Json::obj(fields)
    }
}

/// Per-cue measurements gathered by [`audit_music_set`].
#[derive(Clone, Debug, PartialEq)]
pub struct CueAudit {
    pub mood: String,
    pub source: String,
    pub duration_s: f64,
    pub truncated: bool,
    pub integrated_lufs: Option<f64>,
    pub peak_dbfs: Option<f64>,
    pub true_peak_dbtp: Option<f64>,
    pub clipped_samples: u64,
    pub ok: bool,
}

impl CueAudit {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("mood", Json::from(self.mood.as_str())),
            ("source", Json::from(self.source.as_str())),
            ("duration_s", Json::from(round3(self.duration_s))),
            ("truncated", Json::from(self.truncated)),
            ("integrated_lufs", opt_json_round2(self.integrated_lufs)),
            ("peak_dbfs", opt_json_round2(self.peak_dbfs)),
            ("true_peak_dbtp", opt_json_round2(self.true_peak_dbtp)),
            ("clipped_samples", Json::from(self.clipped_samples)),
            ("ok", Json::from(self.ok)),
        ])
    }
}

/// Full offline BS.1770 audit result for a [`MusicSet`].
#[derive(Clone, Debug, PartialEq)]
pub struct MusicAuditReport {
    pub set_id: String,
    pub ok: bool,
    pub target_lufs: f64,
    pub lufs_tolerance_lu: f64,
    pub peak_ceiling_dbtp: f64,
    pub loudness_spread_lu: Option<f64>,
    pub cues: BTreeMap<String, CueAudit>,
    pub findings: Vec<MusicAuditFinding>,
    pub summary: String,
}

impl MusicAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("set_id", Json::from(self.set_id.as_str())),
            ("ok", Json::from(self.ok)),
            ("target_lufs", Json::from(round2(self.target_lufs))),
            ("lufs_tolerance_lu", Json::from(round2(self.lufs_tolerance_lu))),
            ("peak_ceiling_dbtp", Json::from(round2(self.peak_ceiling_dbtp))),
            ("loudness_spread_lu", opt_json_round2(self.loudness_spread_lu)),
            ("cues", Json::obj(self.cues.iter().map(|(k, v)| (k.as_str(), v.to_json())))),
            ("findings", Json::arr(self.findings.iter().map(MusicAuditFinding::to_json))),
            ("summary", Json::from(self.summary.as_str())),
        ])
    }
}

/// Audits every cue in `set` offline using `provider` (bounded by `max_audit_s <= MAX_AUDIT_S`):
/// checks cue availability, decode/cost validity, silence, clipping / true peak ceiling, target
/// LUFS tolerance, and inter-cue loudness jumps (`> 6.0 LU`).
pub fn audit_music_set(set: &MusicSet, provider: &dyn MusicSetProvider, max_audit_s: f64) -> Result<MusicAuditReport> {
    if !max_audit_s.is_finite() || !(0.5..=MAX_AUDIT_S).contains(&max_audit_s) {
        return Err(AudioError::at(ErrorCode::OutOfRange, "max_audit_s", format!("max_audit_s must be 0.5..={MAX_AUDIT_S}")).with_numbers(max_audit_s, MAX_AUDIT_S));
    }
    let mut cues = BTreeMap::new();
    let mut findings = Vec::new();
    let mut audible: Vec<(String, f64)> = Vec::new();

    for (mood, cue) in &set.moods {
        let mut src = match provider.open_cue(cue) {
            Ok(s) => s,
            Err(e) => {
                let (code, msg) = if e.code == ErrorCode::NotFound {
                    ("missing_source", format!("Music mood '{mood}' references '{}' which could not be found.", cue.source))
                } else {
                    ("invalid_source", format!("Music mood '{mood}' ('{}') could not be loaded: {}", cue.source, e.message))
                };
                findings.push(MusicAuditFinding { mood: Some(mood.clone()), severity: AuditSeverity::Error, code: code.into(), message: msg, measured: e.measured, limit: e.limit });
                cues.insert(mood.clone(), CueAudit { mood: mood.clone(), source: cue.source.clone(), duration_s: 0.0, truncated: false, integrated_lufs: None, peak_dbfs: None, true_peak_dbtp: None, clipped_samples: 0, ok: false });
                continue;
            }
        };
        let rate = src.rate();
        let ch = src.channels();
        if !(MIN_RATE..=MAX_RATE).contains(&rate) || !(1..=2).contains(&ch) {
            findings.push(MusicAuditFinding {
                mood: Some(mood.clone()),
                severity: AuditSeverity::Error,
                code: "invalid_source".into(),
                message: format!("Music mood '{mood}' ('{}') has unsupported format ({ch} ch @ {rate} Hz).", cue.source),
                measured: Some(rate as f64),
                limit: Some(MAX_RATE as f64),
            });
            cues.insert(mood.clone(), CueAudit { mood: mood.clone(), source: cue.source.clone(), duration_s: 0.0, truncated: false, integrated_lufs: None, peak_dbfs: None, true_peak_dbtp: None, clipped_samples: 0, ok: false });
            continue;
        }
        let max_frames_f = (max_audit_s * rate as f64).min((MAX_AUDIT_SAMPLES / 2) as f64);
        let max_frames = (dmath::floor_f64(max_frames_f) as usize).max(1);
        let gain = dsp::db_to_gain(cue.gain_db as f64) as f32;
        let mut stereo = Vec::new();
        let mut chunk = vec![0.0f32; 4096 * ch];
        let mut frames_read = 0usize;
        let mut truncated = false;
        let mut read_err: Option<AudioError> = None;

        while frames_read < max_frames {
            let want = (max_frames - frames_read).min(4096);
            match src.read(&mut chunk[..want * ch]) {
                Ok(0) => break,
                Ok(n) => {
                    let n = n.min(want);
                    if ch == 1 {
                        for &s in &chunk[..n] {
                            let v = s * gain;
                            stereo.push(v);
                            stereo.push(v);
                        }
                    } else {
                        for &s in &chunk[..n * 2] {
                            stereo.push(s * gain);
                        }
                    }
                    frames_read += n;
                }
                Err(e) => {
                    read_err = Some(e);
                    break;
                }
            }
        }
        if read_err.is_none() && frames_read >= max_frames {
            let mut probe = [0.0f32; 2];
            if matches!(src.read(&mut probe[..ch]), Ok(n) if n > 0) {
                truncated = true;
            }
        }
        if let Some(e) = read_err {
            findings.push(MusicAuditFinding {
                mood: Some(mood.clone()),
                severity: AuditSeverity::Error,
                code: "invalid_source".into(),
                message: format!("Music mood '{mood}' ('{}') failed while decoding: {}", cue.source, e.message),
                measured: e.measured,
                limit: e.limit,
            });
            cues.insert(mood.clone(), CueAudit { mood: mood.clone(), source: cue.source.clone(), duration_s: frames_read as f64 / rate as f64, truncated, integrated_lufs: None, peak_dbfs: None, true_peak_dbtp: None, clipped_samples: 0, ok: false });
            continue;
        }

        let clipped_samples = stereo.iter().filter(|&&s| !s.is_finite() || s.abs() >= 1.0).count() as u64;
        let (lufs, peak_db, tp_db) = measure_pcm_bs1770(&stereo, 2, rate);
        let duration_s = frames_read as f64 / rate as f64;
        let mut cue_ok = true;

        if !lufs.is_finite() || lufs <= SILENCE_LUFS {
            cue_ok = false;
            findings.push(MusicAuditFinding {
                mood: Some(mood.clone()),
                severity: AuditSeverity::Error,
                code: "silent_track".into(),
                message: format!("Music mood '{mood}' ('{}') is silent (integrated loudness at or below {SILENCE_LUFS:.0} LUFS).", cue.source),
                measured: lufs.is_finite().then_some(lufs),
                limit: Some(SILENCE_LUFS),
            });
        } else {
            audible.push((mood.clone(), lufs));
            let diff = lufs - set.target_lufs;
            if diff.abs() > set.lufs_tolerance_lu {
                let action = if diff > 0.0 { "reduce" } else { "raise" };
                findings.push(MusicAuditFinding {
                    mood: Some(mood.clone()),
                    severity: AuditSeverity::Warning,
                    code: "loudness_off_target".into(),
                    message: format!(
                        "Music mood '{mood}' measures {lufs:.1} LUFS (target {:.1} +/- {:.1} LUFS); {action} gain_db by about {:.1} dB.",
                        set.target_lufs,
                        set.lufs_tolerance_lu,
                        diff.abs()
                    ),
                    measured: Some(lufs),
                    limit: Some(set.target_lufs),
                });
            }
        }
        let max_peak = peak_db.max(tp_db);
        if clipped_samples > 0 || (max_peak.is_finite() && max_peak > set.peak_ceiling_dbtp) {
            cue_ok = false;
            findings.push(MusicAuditFinding {
                mood: Some(mood.clone()),
                severity: AuditSeverity::Error,
                code: "peak_exceeded".into(),
                message: format!(
                    "Music mood '{mood}' peaks at {:.1} dBTP (ceiling {:.1} dBTP, {clipped_samples} clipped samples); lower gain_db to stop clipping.",
                    if max_peak.is_finite() { max_peak } else { 0.0 },
                    set.peak_ceiling_dbtp
                ),
                measured: max_peak.is_finite().then_some(max_peak),
                limit: Some(set.peak_ceiling_dbtp),
            });
        }

        cues.insert(
            mood.clone(),
            CueAudit {
                mood: mood.clone(),
                source: cue.source.clone(),
                duration_s,
                truncated,
                integrated_lufs: lufs.is_finite().then_some(lufs),
                peak_dbfs: peak_db.is_finite().then_some(peak_db),
                true_peak_dbtp: tp_db.is_finite().then_some(tp_db),
                clipped_samples,
                ok: cue_ok,
            },
        );
    }

    let loudness_spread_lu = if audible.len() >= 2 {
        let mut min_entry = (&audible[0].0, audible[0].1);
        let mut max_entry = (&audible[0].0, audible[0].1);
        for (m, l) in &audible[1..] {
            if *l < min_entry.1 {
                min_entry = (m, *l);
            }
            if *l > max_entry.1 {
                max_entry = (m, *l);
            }
        }
        let spread = max_entry.1 - min_entry.1;
        if spread > MAX_AUDIT_JUMP_LU {
            findings.push(MusicAuditFinding {
                mood: None,
                severity: AuditSeverity::Error,
                code: "loudness_jump".into(),
                message: format!(
                    "Music set '{}' has a {spread:.1} LU loudness jump between '{}' ({:.1} LUFS) and '{}' ({:.1} LUFS), exceeding the {MAX_AUDIT_JUMP_LU:.1} LU limit.",
                    set.id, min_entry.0, min_entry.1, max_entry.0, max_entry.1
                ),
                measured: Some(spread),
                limit: Some(MAX_AUDIT_JUMP_LU),
            });
        }
        Some(spread)
    } else {
        None
    };

    let errors = findings.iter().filter(|f| f.severity == AuditSeverity::Error).count();
    let warnings = findings.iter().filter(|f| f.severity == AuditSeverity::Warning).count();
    let ok = errors == 0;
    let summary = if ok && warnings == 0 {
        format!(
            "Music set '{}' passed BS.1770 audit ({} cue(s) checked, target {:.1} +/- {:.1} LUFS, ceiling {:.1} dBTP).",
            set.id,
            cues.len(),
            set.target_lufs,
            set.lufs_tolerance_lu,
            set.peak_ceiling_dbtp
        )
    } else if ok {
        format!("Music set '{}' passed with {warnings} loudness warning(s) across {} cue(s).", set.id, cues.len())
    } else {
        format!("Music set '{}' failed BS.1770 audit with {errors} error(s) and {warnings} warning(s) across {} cue(s).", set.id, cues.len())
    };

    Ok(MusicAuditReport {
        set_id: set.id.clone(),
        ok,
        target_lufs: set.target_lufs,
        lufs_tolerance_lu: set.lufs_tolerance_lu,
        peak_ceiling_dbtp: set.peak_ceiling_dbtp,
        loudness_spread_lu,
        cues,
        findings,
        summary,
    })
}

fn round2(v: f64) -> f64 {
    dmath::round_f64(v * 100.0) / 100.0
}

fn round3(v: f64) -> f64 {
    dmath::round_f64(v * 1000.0) / 1000.0
}

fn opt_json_round2(v: Option<f64>) -> Json {
    match v {
        Some(x) if x.is_finite() => Json::from(round2(x)),
        _ => Json::Null,
    }
}
