#![forbid(unsafe_code)]
//! Zero-dependency deterministic formant/prosody babble synthesiser and presentation-only
//! [`LipFlapEnvelope`] extractor (docs/design/GAME_SYSTEMS.md §3).
//!
//! Babble is non-language vocalisation (never translation-dependent, never reported as human or
//! TTS speech). Given a `(speaker_id, line_id)` pair, caption text, [`BabbleProfile`] and
//! [`Manner`], synthesis produces bit-identical mono PCM normalised via the crate's own BS.1770
//! [`crate::meter::Meter`] to `-20.0 LUFS` with a hard `-1.0 dBFS` / `-1.0 dBTP` ceiling, plus a
//! synchronised [`LipFlapEnvelope`] for Part 5's 29-bone facial rig.

mod synth;

pub(crate) use synth::measure_pcm_bs1770;

use crate::dsp::OnePole;
use crate::error::{AudioError, ErrorCode, Result};
use crate::sound::Sound;
use specula_core::hash::StableHasher;
use specula_core::rng::Rng;
use specula_core::Json;

pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;
pub const MIN_SAMPLE_RATE: u32 = 8_000;
pub const MAX_SAMPLE_RATE: u32 = 96_000;
/// Hard cap on rendered babble duration (seconds), enforced before allocation.
pub const MAX_BABBLE_S: f32 = 30.0;
/// Hard cap on input caption bytes, enforced before parsing syllables.
pub const MAX_TEXT_BYTES: usize = 1024;
/// Hard cap on `speaker_id` / `line_id` bytes.
pub const MAX_ID_BYTES: usize = 128;
pub const MIN_PITCH_HZ: f32 = 75.0;
pub const MAX_PITCH_HZ: f32 = 420.0;
pub const MIN_PITCH_SPAN: f32 = 0.0;
pub const MAX_PITCH_SPAN: f32 = 1.0;
pub const MIN_PACE_SPS: f32 = 3.0;
pub const MAX_PACE_SPS: f32 = 11.0;
/// BS.1770 loudness target (LUFS) and hard peak ceiling (dBFS / dBTP).
pub const TARGET_LUFS: f64 = -20.0;
pub const PEAK_CEILING_DBFS: f64 = -1.0;
/// Presentation-only lip-flap envelope sampling defaults and bounds.
pub const DEFAULT_LIP_FLAP_FPS: u32 = 30;
pub const MIN_LIP_FLAP_FPS: u32 = 15;
pub const MAX_LIP_FLAP_FPS: u32 = 60;
pub const MAX_LIP_FLAP_SAMPLES: usize = 4_096;

/// Named vocal-tract formant timbre preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BabbleTimbre {
    #[default]
    Warm,
    Bright,
    Nasal,
    Gruff,
    Airy,
    Robotic,
    Creature,
}

impl BabbleTimbre {
    pub const ALL: [BabbleTimbre; 7] = [
        BabbleTimbre::Warm,
        BabbleTimbre::Bright,
        BabbleTimbre::Nasal,
        BabbleTimbre::Gruff,
        BabbleTimbre::Airy,
        BabbleTimbre::Robotic,
        BabbleTimbre::Creature,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BabbleTimbre::Warm => "warm",
            BabbleTimbre::Bright => "bright",
            BabbleTimbre::Nasal => "nasal",
            BabbleTimbre::Gruff => "gruff",
            BabbleTimbre::Airy => "airy",
            BabbleTimbre::Robotic => "robotic",
            BabbleTimbre::Creature => "creature",
        }
    }

    pub fn from_name(name: &str) -> Option<BabbleTimbre> {
        BabbleTimbre::ALL.into_iter().find(|t| t.as_str() == name)
    }
}

/// Speaker baseline emotional colouring for babble synthesis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BabbleMood {
    #[default]
    Neutral,
    Cheerful,
    Solemn,
    Angry,
    Fearful,
    Sly,
}

impl BabbleMood {
    pub const ALL: [BabbleMood; 6] = [
        BabbleMood::Neutral,
        BabbleMood::Cheerful,
        BabbleMood::Solemn,
        BabbleMood::Angry,
        BabbleMood::Fearful,
        BabbleMood::Sly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BabbleMood::Neutral => "neutral",
            BabbleMood::Cheerful => "cheerful",
            BabbleMood::Solemn => "solemn",
            BabbleMood::Angry => "angry",
            BabbleMood::Fearful => "fearful",
            BabbleMood::Sly => "sly",
        }
    }

    pub fn from_name(name: &str) -> Option<BabbleMood> {
        BabbleMood::ALL.into_iter().find(|m| m.as_str() == name)
    }
}

/// Per-line speaking delivery modifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Manner {
    #[default]
    Neutral,
    Calm,
    Excited,
    Angry,
    Sad,
    Whisper,
    Urgent,
    Question,
}

impl Manner {
    pub const ALL: [Manner; 8] = [
        Manner::Neutral,
        Manner::Calm,
        Manner::Excited,
        Manner::Angry,
        Manner::Sad,
        Manner::Whisper,
        Manner::Urgent,
        Manner::Question,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Manner::Neutral => "neutral",
            Manner::Calm => "calm",
            Manner::Excited => "excited",
            Manner::Angry => "angry",
            Manner::Sad => "sad",
            Manner::Whisper => "whisper",
            Manner::Urgent => "urgent",
            Manner::Question => "question",
        }
    }

    pub fn from_name(name: &str) -> Option<Manner> {
        Manner::ALL.into_iter().find(|m| m.as_str() == name)
    }

    /// Maps `specula.story.v1` caption manner strings (`shout`, `warm`, `cold`, `happy`,
    /// `mysterious`, etc.) as well as canonical [`Manner`] names into a [`Manner`].
    pub fn from_story_manner(name: &str) -> Option<Manner> {
        Manner::from_name(name).or(match name {
            "shout" | "happy" => Some(Manner::Excited),
            "warm" | "cold" => Some(Manner::Calm),
            "mysterious" => Some(Manner::Whisper),
            _ => None,
        })
    }
}

/// Speaker voice configuration for zero-dependency babble synthesis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BabbleProfile {
    /// Fundamental frequency in Hz (`75.0..=420.0`).
    pub pitch_hz: f32,
    /// Prosodic pitch excursion scale (`0.0..=1.0`).
    pub pitch_span: f32,
    /// Speaking rate in syllables per second (`3.0..=11.0`).
    pub pace_sps: f32,
    pub timbre: BabbleTimbre,
    pub mood: BabbleMood,
}

impl Default for BabbleProfile {
    fn default() -> Self {
        BabbleProfile { pitch_hz: 165.0, pitch_span: 0.4, pace_sps: 5.5, timbre: BabbleTimbre::Warm, mood: BabbleMood::Neutral }
    }
}

impl BabbleProfile {
    /// Named built-in starter voice presets (e.g. `"gruff_baritone"` from `GAME_SYSTEMS.md`).
    pub fn preset(name: &str) -> Option<BabbleProfile> {
        match name {
            "warm_alto" => Some(BabbleProfile { pitch_hz: 210.0, pitch_span: 0.45, pace_sps: 5.5, timbre: BabbleTimbre::Warm, mood: BabbleMood::Neutral }),
            "gruff_baritone" => Some(BabbleProfile { pitch_hz: 112.0, pitch_span: 0.3, pace_sps: 4.6, timbre: BabbleTimbre::Gruff, mood: BabbleMood::Solemn }),
            "bright_tenor" => Some(BabbleProfile { pitch_hz: 245.0, pitch_span: 0.55, pace_sps: 6.4, timbre: BabbleTimbre::Bright, mood: BabbleMood::Cheerful }),
            "nasal_trickster" => Some(BabbleProfile { pitch_hz: 265.0, pitch_span: 0.7, pace_sps: 7.2, timbre: BabbleTimbre::Nasal, mood: BabbleMood::Sly }),
            "airy_soprano" => Some(BabbleProfile { pitch_hz: 315.0, pitch_span: 0.5, pace_sps: 5.2, timbre: BabbleTimbre::Airy, mood: BabbleMood::Neutral }),
            "robotic_drone" => Some(BabbleProfile { pitch_hz: 148.0, pitch_span: 0.15, pace_sps: 6.0, timbre: BabbleTimbre::Robotic, mood: BabbleMood::Neutral }),
            "creature_growl" => Some(BabbleProfile { pitch_hz: 96.0, pitch_span: 0.5, pace_sps: 4.8, timbre: BabbleTimbre::Creature, mood: BabbleMood::Angry }),
            _ => None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        check_f32_range(self.pitch_hz, "pitch_hz", MIN_PITCH_HZ, MAX_PITCH_HZ)?;
        check_f32_range(self.pitch_span, "pitch_span", MIN_PITCH_SPAN, MAX_PITCH_SPAN)?;
        check_f32_range(self.pace_sps, "pace_sps", MIN_PACE_SPS, MAX_PACE_SPS)?;
        Ok(())
    }

    pub fn from_json(doc: &Json) -> Result<BabbleProfile> {
        const FIELDS: &[&str] = &["pitch_hz", "pitch_span", "pace_sps", "timbre", "mood"];
        let pairs = doc.as_object().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "", "babble profile must be a JSON object"))?;
        for (i, (k, _)) in pairs.iter().enumerate() {
            if !FIELDS.contains(&k.as_str()) {
                return Err(AudioError::at(ErrorCode::UnknownField, k, format!("unknown field `{k}` (allowed: {})", FIELDS.join(", "))));
            }
            if pairs[..i].iter().any(|(prev, _)| prev == k) {
                return Err(AudioError::at(ErrorCode::Duplicate, k, format!("duplicate field `{k}`")));
            }
        }
        let mut p = BabbleProfile::default();
        if let Some(v) = doc.get("pitch_hz") {
            p.pitch_hz = v.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "pitch_hz", "expected a number"))? as f32;
        }
        if let Some(v) = doc.get("pitch_span") {
            p.pitch_span = v.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "pitch_span", "expected a number"))? as f32;
        }
        if let Some(v) = doc.get("pace_sps") {
            p.pace_sps = v.as_f64().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "pace_sps", "expected a number"))? as f32;
        }
        if let Some(v) = doc.get("timbre") {
            let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "timbre", "expected a timbre name"))?;
            let valid: Vec<&str> = BabbleTimbre::ALL.iter().map(|t| t.as_str()).collect();
            p.timbre = BabbleTimbre::from_name(s)
                .ok_or_else(|| AudioError::at(ErrorCode::UnknownName, "timbre", format!("unknown timbre `{s}` (valid: {})", valid.join(", "))))?;
        }
        if let Some(v) = doc.get("mood") {
            let s = v.as_str().ok_or_else(|| AudioError::at(ErrorCode::WrongType, "mood", "expected a mood name"))?;
            let valid: Vec<&str> = BabbleMood::ALL.iter().map(|m| m.as_str()).collect();
            p.mood = BabbleMood::from_name(s)
                .ok_or_else(|| AudioError::at(ErrorCode::UnknownName, "mood", format!("unknown mood `{s}` (valid: {})", valid.join(", "))))?;
        }
        p.validate()?;
        Ok(p)
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pitch_hz", Json::from(self.pitch_hz)),
            ("pitch_span", Json::from(self.pitch_span)),
            ("pace_sps", Json::from(self.pace_sps)),
            ("timbre", Json::from(self.timbre.as_str())),
            ("mood", Json::from(self.mood.as_str())),
        ])
    }
}

/// Bounded render options for babble synthesis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BabbleOptions {
    pub sample_rate: u32,
    pub max_duration_s: f32,
    pub lip_flap_fps: u32,
}

impl Default for BabbleOptions {
    fn default() -> Self {
        BabbleOptions { sample_rate: DEFAULT_SAMPLE_RATE, max_duration_s: MAX_BABBLE_S, lip_flap_fps: DEFAULT_LIP_FLAP_FPS }
    }
}

/// Presentation-only jaw openness envelope `(time_s, openness)` in `0.0..=1.0` for Part 5's
/// 29-bone facial rig (`expression: talk`). Never enters simulation state or `world_hash`.
#[derive(Clone, Debug, PartialEq)]
pub struct LipFlapEnvelope {
    pub fps: u32,
    pub samples: Vec<(f32, f32)>,
}

impl LipFlapEnvelope {
    /// Extracts a presentation-only lip-flap curve from mono or interleaved multi-channel PCM.
    /// Produces the same `(time_s, openness 0.0..=1.0)` curve for `.ogg` / `.wav` voice packs as
    /// babble synthesis, capped at [`MAX_LIP_FLAP_SAMPLES`].
    pub fn from_pcm(samples: &[f32], sample_rate: u32, channels: u16) -> LipFlapEnvelope {
        LipFlapEnvelope::from_pcm_at_fps(samples, sample_rate, channels, DEFAULT_LIP_FLAP_FPS)
    }

    /// Extracts a lip-flap curve at `fps` (clamped to `15..=60` Hz), automatically widening the
    /// hop if needed so output stays within [`MAX_LIP_FLAP_SAMPLES`].
    pub fn from_pcm_at_fps(samples: &[f32], sample_rate: u32, channels: u16, fps: u32) -> LipFlapEnvelope {
        let fps = fps.clamp(MIN_LIP_FLAP_FPS, MAX_LIP_FLAP_FPS);
        let ch = channels as usize;
        if samples.is_empty() || sample_rate == 0 || ch == 0 {
            return LipFlapEnvelope { fps, samples: Vec::new() };
        }
        let frames = samples.len() / ch;
        if frames == 0 {
            return LipFlapEnvelope { fps, samples: Vec::new() };
        }
        let base_hop = (sample_rate / fps).max(1) as usize;
        let hop = base_hop.max(frames.div_ceil(MAX_LIP_FLAP_SAMPLES)).max(1);
        let eff_fps = (sample_rate as usize / hop).max(1) as u32;

        // Speech-band pre-filter (120 Hz HP -> 3200 Hz LP) so rumble and hiss don't flap the jaw.
        let fs = sample_rate as f64;
        let mut hp = OnePole::new(true);
        let mut lp = OnePole::new(false);
        hp.set(120.0, fs);
        lp.set(3200.0, fs);

        let count = frames.div_ceil(hop).min(MAX_LIP_FLAP_SAMPLES);
        let mut raw = Vec::with_capacity(count);
        let mut times = Vec::with_capacity(count);
        let mut peak_rms = 0.0f64;

        for w in 0..count {
            let start = w * hop;
            let end = (start + hop).min(frames);
            let mut sq = 0.0f64;
            for f in start..end {
                let mut mono = 0.0f32;
                for c in 0..ch {
                    let v = samples[f * ch + c];
                    if v.is_finite() {
                        mono += v;
                    }
                }
                mono /= ch as f32;
                let band = lp.process(hp.process(mono));
                sq += (band as f64) * (band as f64);
            }
            let rms = (sq / (end - start).max(1) as f64).sqrt();
            if rms > peak_rms {
                peak_rms = rms;
            }
            raw.push(rms);
            times.push(start as f32 / sample_rate as f32);
        }

        // Noise floor (-48 dBFS ~ 0.004) prevents silence from normalising up to full jaw open.
        const FLOOR: f64 = 0.004;
        let ref_rms = peak_rms.max(FLOOR * 4.0);
        let mut out = Vec::with_capacity(count);
        let mut smoothed = 0.0f32;
        for (&r, &t) in raw.iter().zip(&times) {
            let norm = if r <= FLOOR {
                0.0
            } else {
                let x = ((r - FLOOR) / (ref_rms - FLOOR)).clamp(0.0, 1.0);
                x.sqrt() as f32
            };
            let alpha = if norm > smoothed { 0.72 } else { 0.48 };
            smoothed += alpha * (norm - smoothed);
            if smoothed < 0.015 && norm == 0.0 {
                smoothed = 0.0;
            }
            out.push((t, smoothed.clamp(0.0, 1.0)));
        }
        LipFlapEnvelope { fps: eff_fps, samples: out }
    }

    /// Evaluates jaw openness in `0.0..=1.0` at `time_s` via linear interpolation.
    pub fn sample_at(&self, time_s: f32) -> f32 {
        if self.samples.is_empty() || !time_s.is_finite() || time_s < 0.0 {
            return 0.0;
        }
        let last = self.samples[self.samples.len() - 1];
        if time_s >= last.0 {
            return if time_s <= last.0 + (1.0 / self.fps.max(1) as f32) { last.1 } else { 0.0 };
        }
        let idx = self.samples.partition_point(|&(t, _)| t <= time_s);
        if idx == 0 {
            return self.samples[0].1;
        }
        let (t0, v0) = self.samples[idx - 1];
        let (t1, v1) = self.samples[idx];
        let span = (t1 - t0).max(1e-6);
        let u = ((time_s - t0) / span).clamp(0.0, 1.0);
        (v0 + (v1 - v0) * u).clamp(0.0, 1.0)
    }

    pub fn duration_s(&self) -> f32 {
        self.samples.last().map_or(0.0, |&(t, _)| t)
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("fps", Json::from(self.fps)),
            ("samples", Json::arr(self.samples.iter().map(|&(t, v)| Json::arr([Json::from(t), Json::from(v)])))),
        ])
    }
}

/// Output of [`synthesize`] / [`synthesize_with_options`].
#[derive(Clone, Debug)]
pub struct BabbleRender {
    pub sound: Sound,
    pub envelope: LipFlapEnvelope,
    pub lufs: f64,
    pub peak_dbfs: f64,
    pub true_peak_dbtp: f64,
    pub seed: u64,
}

/// Deterministic 64-bit seed derived from `(speaker_id, line_id)`.
pub fn babble_seed(speaker_id: &str, line_id: &str) -> u64 {
    let mut h = StableHasher::with_seed(0xBABA_B1E0_2026_0001);
    h.write_str(speaker_id);
    h.write_str(line_id);
    h.finish()
}

/// Synthesises deterministic formant/prosody babble at 48 kHz with default caps.
pub fn synthesize(speaker_id: &str, line_id: &str, text: &str, profile: &BabbleProfile, manner: Manner) -> Result<BabbleRender> {
    synthesize_with_options(speaker_id, line_id, text, profile, manner, BabbleOptions::default())
}

/// Synthesises deterministic formant/prosody babble with explicit rate / duration / FPS bounds.
pub fn synthesize_with_options(speaker_id: &str, line_id: &str, text: &str, profile: &BabbleProfile, manner: Manner, opts: BabbleOptions) -> Result<BabbleRender> {
    profile.validate()?;
    if speaker_id.is_empty() || speaker_id.len() > MAX_ID_BYTES {
        return Err(AudioError::at(ErrorCode::Limit, "speaker_id", format!("speaker_id must be 1..={MAX_ID_BYTES} bytes")).with_numbers(speaker_id.len() as f64, MAX_ID_BYTES as f64));
    }
    if line_id.is_empty() || line_id.len() > MAX_ID_BYTES {
        return Err(AudioError::at(ErrorCode::Limit, "line_id", format!("line_id must be 1..={MAX_ID_BYTES} bytes")).with_numbers(line_id.len() as f64, MAX_ID_BYTES as f64));
    }
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        return Err(AudioError::at(ErrorCode::Limit, "text", format!("text must be 1..={MAX_TEXT_BYTES} bytes")).with_numbers(text.len() as f64, MAX_TEXT_BYTES as f64));
    }
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&opts.sample_rate) {
        return Err(AudioError::at(ErrorCode::OutOfRange, "sample_rate", format!("sample_rate must be {MIN_SAMPLE_RATE}..={MAX_SAMPLE_RATE} Hz")).with_numbers(opts.sample_rate as f64, MAX_SAMPLE_RATE as f64));
    }
    if !opts.max_duration_s.is_finite() || opts.max_duration_s <= 0.0 || opts.max_duration_s > MAX_BABBLE_S {
        return Err(AudioError::at(ErrorCode::Limit, "max_duration_s", format!("max_duration_s must be within (0, {MAX_BABBLE_S}]")).with_numbers(opts.max_duration_s as f64, MAX_BABBLE_S as f64));
    }
    if !(MIN_LIP_FLAP_FPS..=MAX_LIP_FLAP_FPS).contains(&opts.lip_flap_fps) {
        return Err(AudioError::at(ErrorCode::OutOfRange, "lip_flap_fps", format!("lip_flap_fps must be {MIN_LIP_FLAP_FPS}..={MAX_LIP_FLAP_FPS}")).with_numbers(opts.lip_flap_fps as f64, MAX_LIP_FLAP_FPS as f64));
    }

    let seed = babble_seed(speaker_id, line_id);
    let mut rng = Rng::new(seed, 0x51A8_81E5);
    let (syllables, total_s) = synth::plan_syllables(text, profile, manner, opts.max_duration_s, &mut rng);
    let rate = opts.sample_rate;
    let total_frames = ((total_s as f64 * rate as f64).ceil() as usize).max(1).min((opts.max_duration_s as f64 * rate as f64).ceil() as usize);
    let mut pcm = synth::render_syllables(&syllables, total_frames, rate, profile, manner, seed);
    let (lufs, peak_dbfs, true_peak_dbtp) = synth::normalize_babble(&mut pcm, rate);
    let envelope = synth::build_syllable_envelope(&syllables, total_frames as f32 / rate as f32, opts.lip_flap_fps);
    let sound = Sound::new(format!("babble:{speaker_id}:{line_id}"), rate, 1, pcm)?;
    Ok(BabbleRender { sound, envelope, lufs, peak_dbfs, true_peak_dbtp, seed })
}

fn check_f32_range(v: f32, field: &str, lo: f32, hi: f32) -> Result<()> {
    if !v.is_finite() || v < lo || v > hi {
        return Err(AudioError::at(ErrorCode::OutOfRange, field, format!("{field} must be {lo}..={hi}")).with_numbers(v as f64, if v < lo { lo as f64 } else { hi as f64 }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_and_seed_validation() {
        assert!(BabbleProfile::default().validate().is_ok());
        assert!(BabbleProfile::preset("gruff_baritone").is_some());
        let bad = BabbleProfile { pitch_hz: 50.0, ..Default::default() };
        assert_eq!(bad.validate().unwrap_err().code, ErrorCode::OutOfRange);
        let bad = BabbleProfile { pace_sps: 12.0, ..Default::default() };
        assert_eq!(bad.validate().unwrap_err().code, ErrorCode::OutOfRange);
        assert_eq!(babble_seed("warden", "line_01"), babble_seed("warden", "line_01"));
        assert_ne!(babble_seed("warden", "line_01"), babble_seed("warden", "line_02"));
        assert_eq!(Manner::from_story_manner("shout"), Some(Manner::Excited));
        assert_eq!(Manner::from_story_manner("mysterious"), Some(Manner::Whisper));
    }

    #[test]
    fn from_pcm_handles_silence_and_caps_samples() {
        let silence = vec![0.0f32; 48_000];
        let env = LipFlapEnvelope::from_pcm(&silence, 48_000, 1);
        assert!(!env.samples.is_empty());
        assert!(env.samples.iter().all(|&(_, v)| v == 0.0));
        let long = vec![0.0f32; 8_000 * 150];
        let env = LipFlapEnvelope::from_pcm(&long, 8_000, 1);
        assert!(env.samples.len() <= MAX_LIP_FLAP_SAMPLES);
    }
}
