#![forbid(unsafe_code)]
//! Deterministic syllable planner, glottal/formant DSP engine, and BS.1770 loudness normaliser
//! for [`crate::babble`].

use super::{
    BabbleMood, BabbleProfile, BabbleTimbre, LipFlapEnvelope, Manner, MAX_LIP_FLAP_FPS, MAX_LIP_FLAP_SAMPLES, MIN_LIP_FLAP_FPS, MIN_SAMPLE_RATE, PEAK_CEILING_DBFS, TARGET_LUFS,
};
use crate::analysis;
use crate::dsp::{self, hash_noise, OnePole, Svf, SvfMode, TAU};
use crate::meter::{self, Meter};
use crate::mixer::{Bus, TapBlock, MAX_BLOCK};
use specula_core::dmath;
use specula_core::rng::Rng;

/// Six cardinal vowel formant targets `(F1, F2, F3)` in Hz plus natural jaw openness (`0.58..=1.0`).
const VOWELS: [([f64; 3], f32); 6] = [
    ([730.0, 1090.0, 2440.0], 1.00), // /a/
    ([530.0, 1840.0, 2480.0], 0.80), // /e/
    ([270.0, 2290.0, 3010.0], 0.58), // /i/
    ([570.0, 840.0, 2410.0], 0.88),  // /o/
    ([300.0, 870.0, 2240.0], 0.62),  // /u/
    ([500.0, 1500.0, 2500.0], 0.74), // schwa
];

#[derive(Clone, Copy)]
enum PhraseEnd {
    Statement,
    Question,
    Exclaim,
}

#[derive(Clone, Copy)]
pub(super) struct Syllable {
    start_s: f32,
    dur_s: f32,
    vowel: usize,
    prev_vowel: usize,
    pitch_start_st: f32,
    pitch_end_st: f32,
    stress: f32,
    consonant: f32,
}

struct TimbreSpec {
    formant_scale: f64,
    q: [f64; 3],
    gains: [f32; 3],
    tilt_mult: f64,
    breath_base: f32,
    grit: f32,
    sub_mix: f32,
    robotic: bool,
    jitter: f32,
}

fn timbre_spec(t: BabbleTimbre) -> TimbreSpec {
    match t {
        BabbleTimbre::Warm => TimbreSpec { formant_scale: 0.94, q: [5.0, 7.0, 9.0], gains: [1.0, 0.55, 0.28], tilt_mult: 3.0, breath_base: 0.08, grit: 0.0, sub_mix: 0.0, robotic: false, jitter: 0.015 },
        BabbleTimbre::Bright => TimbreSpec { formant_scale: 1.12, q: [5.5, 8.0, 10.5], gains: [0.85, 0.75, 0.48], tilt_mult: 5.5, breath_base: 0.10, grit: 0.0, sub_mix: 0.0, robotic: false, jitter: 0.012 },
        BabbleTimbre::Nasal => TimbreSpec { formant_scale: 1.04, q: [7.5, 11.0, 13.0], gains: [0.75, 0.95, 0.35], tilt_mult: 4.0, breath_base: 0.06, grit: 0.05, sub_mix: 0.0, robotic: false, jitter: 0.015 },
        BabbleTimbre::Gruff => TimbreSpec { formant_scale: 0.84, q: [4.5, 6.5, 8.0], gains: [1.0, 0.50, 0.25], tilt_mult: 2.6, breath_base: 0.10, grit: 0.45, sub_mix: 0.22, robotic: false, jitter: 0.045 },
        BabbleTimbre::Airy => TimbreSpec { formant_scale: 1.05, q: [4.0, 5.5, 7.0], gains: [0.85, 0.65, 0.40], tilt_mult: 4.5, breath_base: 0.32, grit: 0.0, sub_mix: 0.0, robotic: false, jitter: 0.018 },
        BabbleTimbre::Robotic => TimbreSpec { formant_scale: 1.00, q: [9.5, 13.0, 15.0], gains: [0.90, 0.80, 0.55], tilt_mult: 6.5, breath_base: 0.04, grit: 0.20, sub_mix: 0.0, robotic: true, jitter: 0.0 },
        BabbleTimbre::Creature => TimbreSpec { formant_scale: 0.78, q: [6.0, 8.5, 10.5], gains: [1.0, 0.65, 0.38], tilt_mult: 3.6, breath_base: 0.16, grit: 0.55, sub_mix: 0.35, robotic: false, jitter: 0.055 },
    }
}

fn mood_mods(mood: BabbleMood) -> (f32, f32, f32, f32) {
    // (pitch_st_offset, pace_mult, span_mult, vibrato_st)
    match mood {
        BabbleMood::Neutral => (0.0, 1.0, 1.0, 0.08),
        BabbleMood::Cheerful => (1.8, 1.08, 1.25, 0.14),
        BabbleMood::Solemn => (-2.0, 0.84, 0.75, 0.06),
        BabbleMood::Angry => (0.6, 1.14, 1.20, 0.12),
        BabbleMood::Fearful => (2.4, 1.10, 1.15, 0.38),
        BabbleMood::Sly => (-0.5, 0.94, 1.30, 0.10),
    }
}

fn manner_mods(manner: Manner) -> (f32, f32, f32) {
    // (pitch_st_offset, pace_mult, span_mult)
    match manner {
        Manner::Neutral => (0.0, 1.0, 1.0),
        Manner::Calm => (-0.6, 0.86, 0.72),
        Manner::Excited => (2.2, 1.18, 1.35),
        Manner::Angry => (0.8, 1.12, 1.25),
        Manner::Sad => (-1.8, 0.80, 0.80),
        Manner::Whisper => (0.4, 0.92, 0.65),
        Manner::Urgent => (1.4, 1.26, 1.15),
        Manner::Question => (0.5, 1.02, 1.25),
    }
}

fn estimate_word_syllables(word: &str) -> usize {
    let mut vowels = 0usize;
    let mut in_vowel = false;
    let mut alnum = 0usize;
    for ch in word.chars() {
        if ch.is_alphanumeric() {
            alnum += 1;
            let v = matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
            if v && !in_vowel {
                vowels += 1;
            }
            in_vowel = v;
        } else {
            in_vowel = false;
        }
    }
    if vowels > 0 {
        vowels.clamp(1, 5)
    } else if alnum > 0 {
        alnum.div_ceil(3).clamp(1, 4)
    } else {
        1
    }
}

pub(super) fn plan_syllables(text: &str, profile: &BabbleProfile, manner: Manner, max_duration_s: f32, rng: &mut Rng) -> (Vec<Syllable>, f32) {
    let (mood_st, mood_pace, mood_span, _) = mood_mods(profile.mood);
    let (man_st, man_pace, man_span) = manner_mods(manner);
    let eff_pace = (profile.pace_sps * mood_pace * man_pace).clamp(2.5, 13.0);
    let slot_s = 1.0 / eff_pace;
    let span_st = (profile.pitch_span * 6.0 * mood_span * man_span).clamp(0.4, 10.0);
    let base_st = mood_st + man_st;
    let word_gap = if manner == Manner::Urgent { 0.035 } else { 0.055 };

    let mut phrases: Vec<(Vec<usize>, PhraseEnd, f32)> = Vec::new();
    let mut cur_words: Vec<usize> = Vec::new();
    for raw_tok in text.split_whitespace() {
        let trimmed = raw_tok.trim_matches(|c: char| !c.is_alphanumeric());
        if !trimmed.is_empty() {
            cur_words.push(estimate_word_syllables(trimmed));
        }
        let (end_kind, pause) = match raw_tok.chars().last() {
            Some('?') => (Some(PhraseEnd::Question), 0.24),
            Some('!') => (Some(PhraseEnd::Exclaim), 0.22),
            Some('.') => (Some(PhraseEnd::Statement), 0.22),
            Some(',' | ';' | ':') => (Some(PhraseEnd::Statement), 0.13),
            _ => (None, 0.0),
        };
        if let Some(kind) = end_kind {
            if !cur_words.is_empty() {
                phrases.push((std::mem::take(&mut cur_words), kind, pause));
            }
        }
    }
    if !cur_words.is_empty() {
        phrases.push((cur_words, PhraseEnd::Statement, 0.08));
    }
    if phrases.is_empty() {
        let end = if text.contains('?') { PhraseEnd::Question } else if text.contains('!') { PhraseEnd::Exclaim } else { PhraseEnd::Statement };
        phrases.push((vec![2], end, 0.08));
    }

    let mut out = Vec::new();
    let mut cursor = 0.02f32;
    let mut prev_vowel = rng.below(VOWELS.len() as u32) as usize;
    let tail_pad = 0.06f32;

    'outer: for (pi, (words, mut end_kind, phrase_pause)) in phrases.iter().enumerate() {
        if pi + 1 == phrases.len() && manner == Manner::Question {
            end_kind = PhraseEnd::Question;
        }
        let phrase_syls: usize = words.iter().sum::<usize>().max(1);
        let mut idx_in_phrase = 0usize;
        for (wi, &nsyl) in words.iter().enumerate() {
            for si in 0..nsyl {
                let jitter = rng.range_f32(0.88, 1.12);
                let dur = (slot_s * 0.78 * jitter).clamp(0.055, 0.28);
                let gap = (slot_s * 0.22 * jitter).clamp(0.015, 0.07);
                if cursor + dur + tail_pad > max_duration_s {
                    break 'outer;
                }
                let mut vowel = rng.below(VOWELS.len() as u32) as usize;
                if vowel == prev_vowel {
                    vowel = (vowel + 1 + rng.below((VOWELS.len() - 1) as u32) as usize) % VOWELS.len();
                }
                let u0 = idx_in_phrase as f32 / phrase_syls as f32;
                let u1 = (idx_in_phrase + 1) as f32 / phrase_syls as f32;
                let (p0, p1) = contour_st(u0, u1, base_st, span_st, profile.mood, end_kind, rng);
                let stress = if si == 0 { 1.0 } else { 0.82 } * match end_kind {
                    PhraseEnd::Exclaim if idx_in_phrase + 1 == phrase_syls => 1.18,
                    _ => 1.0,
                };
                out.push(Syllable {
                    start_s: cursor,
                    dur_s: dur,
                    vowel,
                    prev_vowel,
                    pitch_start_st: p0,
                    pitch_end_st: p1,
                    stress: stress.min(1.25),
                    consonant: if si == 0 { 1.0 } else { 0.4 },
                });
                prev_vowel = vowel;
                cursor += dur + gap;
                idx_in_phrase += 1;
            }
            if wi + 1 < words.len() {
                cursor += word_gap;
            }
        }
        if pi + 1 < phrases.len() {
            cursor += *phrase_pause;
        }
    }

    // Guarantee at least 0.45 s so BS.1770 400 ms gating always sees a complete block.
    if out.len() == 1 && cursor < 0.42 && cursor + 0.20 + tail_pad <= max_duration_s {
        let first = out[0];
        let v = (first.vowel + 2) % VOWELS.len();
        let turn = if manner == Manner::Question || text.contains('?') { span_st * 0.7 } else { -span_st * 0.35 };
        out.push(Syllable {
            start_s: cursor + 0.03,
            dur_s: 0.16,
            vowel: v,
            prev_vowel: first.vowel,
            pitch_start_st: first.pitch_end_st,
            pitch_end_st: first.pitch_end_st + turn,
            stress: 0.9,
            consonant: 0.5,
        });
        cursor += 0.21;
    }
    let total_s = (cursor + tail_pad).clamp(0.45f32.min(max_duration_s), max_duration_s);
    (out, total_s)
}

fn contour_st(u0: f32, u1: f32, base: f32, span: f32, mood: BabbleMood, end: PhraseEnd, rng: &mut Rng) -> (f32, f32) {
    let shape = |u: f32| -> f32 {
        let mood_wave = match mood {
            BabbleMood::Cheerful => 0.35 * dmath::sin(u * std::f32::consts::PI),
            BabbleMood::Sly => 0.30 * dmath::sin(u * std::f32::consts::TAU),
            BabbleMood::Solemn => -0.25 * u,
            BabbleMood::Angry => 0.20 * (1.0 - u) - 0.15 * u,
            BabbleMood::Fearful => 0.25 * u,
            BabbleMood::Neutral => 0.10 * dmath::sin(u * std::f32::consts::PI),
        };
        let end_turn = match end {
            PhraseEnd::Statement => -0.55 * u,
            PhraseEnd::Question => {
                if u > 0.55 {
                    let r = (u - 0.55) / 0.45;
                    1.05 * r * r
                } else {
                    -0.12 * u
                }
            }
            PhraseEnd::Exclaim => {
                if u > 0.65 {
                    let r = (u - 0.65) / 0.35;
                    0.55 * dmath::sin(r * std::f32::consts::PI) + 0.15
                } else {
                    0.18 * u
                }
            }
        };
        base + span * (mood_wave + end_turn)
    };
    let wobble = rng.range_f32(-0.22, 0.22) * span;
    let tilt = rng.range_f32(-0.15, 0.15) * span;
    (shape(u0) + wobble, shape(u1) + wobble + tilt)
}

fn polyblep(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

pub(super) fn render_syllables(syllables: &[Syllable], total_frames: usize, rate: u32, profile: &BabbleProfile, manner: Manner, seed: u64) -> Vec<f32> {
    let fs = rate as f64;
    let nyquist = fs * 0.44;
    let spec = timbre_spec(profile.timbre);
    let (_, _, _, vib_st) = mood_mods(profile.mood);
    let q_boost = if manner == Manner::Angry { 1.25 } else { 1.0 };
    let grit = (spec.grit + if manner == Manner::Angry { 0.4 } else { 0.0 }).min(1.0);
    let voicing = if manner == Manner::Whisper { 0.16f32 } else { 1.0f32 };
    let breath_mix = if manner == Manner::Whisper { 0.85f32 } else { spec.breath_base };

    let mut formants = [
        Svf::new(SvfMode::Band, spec.q[0] * q_boost),
        Svf::new(SvfMode::Band, spec.q[1] * q_boost),
        Svf::new(SvfMode::Band, spec.q[2] * q_boost),
    ];
    let q_inv = [
        spec.gains[0] / (spec.q[0] * q_boost) as f32,
        spec.gains[1] / (spec.q[1] * q_boost) as f32,
        spec.gains[2] / (spec.q[2] * q_boost) as f32,
    ];
    let mut glottal_lp = OnePole::new(false);
    let mut breath_hp = OnePole::new(true);
    let mut dc_hp = OnePole::new(true);
    glottal_lp.set((profile.pitch_hz as f64 * spec.tilt_mult).clamp(240.0, nyquist), fs);
    breath_hp.set(900.0, fs);
    dc_hp.set(60.0, fs);

    let init_vowel = syllables.first().map_or(0, |s| s.vowel);
    for (k, flt) in formants.iter_mut().enumerate() {
        flt.set((VOWELS[init_vowel].0[k] * spec.formant_scale).clamp(120.0, nyquist), fs);
    }

    let mut out = vec![0.0f32; total_frames];
    let mut phase = 0.0f64;
    let mut sub_phase = 0.0f64;
    let mut ring_phase = 0.0f64;
    let noise_seed = (seed ^ (seed >> 32)) as u32;
    let mut syl_idx = 0usize;
    let mut last_syl: Option<usize> = None;

    for (i, sample_out) in out.iter_mut().enumerate() {
        let t = i as f32 / rate as f32;
        while syl_idx < syllables.len() && t >= syllables[syl_idx].start_s + syllables[syl_idx].dur_s {
            syl_idx += 1;
        }
        let active = syllables.get(syl_idx).filter(|s| t >= s.start_s && t < s.start_s + s.dur_s);
        let shaped_noise = breath_hp.process(hash_noise(noise_seed, i as u32));

        let exc = if let Some(syl) = active {
            let u = ((t - syl.start_s) / syl.dur_s.max(1e-4)).clamp(0.0, 1.0);
            let amp = if u < 0.16 {
                0.5 - 0.5 * dmath::cos(u / 0.16 * std::f32::consts::PI)
            } else if u > 0.78 {
                0.5 + 0.5 * dmath::cos((u - 0.78) / 0.22 * std::f32::consts::PI)
            } else {
                1.0
            } * syl.stress;

            if last_syl != Some(syl_idx) || i.is_multiple_of(32) {
                last_syl = Some(syl_idx);
                let blend = (u / 0.28).min(1.0) as f64;
                let f_prev = VOWELS[syl.prev_vowel].0;
                let f_cur = VOWELS[syl.vowel].0;
                for (k, flt) in formants.iter_mut().enumerate() {
                    let fc = ((f_prev[k] + (f_cur[k] - f_prev[k]) * blend) * spec.formant_scale).clamp(120.0, nyquist);
                    flt.set(fc, fs);
                }
            }

            let vib_hz = if profile.mood == BabbleMood::Fearful { 6.6 } else { 5.2 };
            let vib = vib_st * dmath::sin(t * vib_hz * std::f32::consts::TAU);
            let jit = spec.jitter * hash_noise(noise_seed ^ 0xA5A5_1357, (i / 48) as u32) * 1.4;
            let mut st = syl.pitch_start_st + (syl.pitch_end_st - syl.pitch_start_st) * u + vib + jit;
            if spec.robotic {
                st = dmath::round(st);
            }
            let f0 = (profile.pitch_hz as f64 * dsp::semitones(st as f64)).clamp(50.0, nyquist * 0.5);
            let dt = f0 / fs;
            phase += dt;
            if phase >= 1.0 {
                phase -= dmath::floor_f64(phase);
            }
            let saw = (2.0 * phase - 1.0 - polyblep(phase, dt)) as f32;
            let mut src = if spec.robotic {
                let p2 = phase + 0.5 - dmath::floor_f64(phase + 0.5);
                let sq = ((if phase < 0.5 { 1.0 } else { -1.0 }) + polyblep(phase, dt) - polyblep(p2, dt)) as f32;
                0.55 * saw + 0.45 * sq
            } else {
                saw
            };
            if spec.sub_mix > 0.0 {
                sub_phase += dt * 0.5;
                if sub_phase >= 1.0 {
                    sub_phase -= dmath::floor_f64(sub_phase);
                }
                let sub = (2.0 * sub_phase - 1.0 - polyblep(sub_phase, dt * 0.5)) as f32;
                src = src * (1.0 - spec.sub_mix) + sub * spec.sub_mix;
            }
            let glottal = glottal_lp.process(src);
            let burst = if u < 0.12 { syl.consonant * (1.0 - u / 0.12) * 0.28 } else { 0.0 };
            (glottal * voicing + shaped_noise * (breath_mix + burst)) * amp
        } else {
            0.0
        };

        let mut vocal = formants[0].process(exc) * q_inv[0] + formants[1].process(exc) * q_inv[1] + formants[2].process(exc) * q_inv[2];
        if spec.robotic {
            ring_phase += 38.0 / fs;
            if ring_phase >= 1.0 {
                ring_phase -= 1.0;
            }
            let rm = dmath::sin_f64(ring_phase * TAU) as f32;
            vocal = vocal * 0.78 + vocal * rm * 0.22;
        }
        if grit > 0.0 {
            let drive = 1.0 + grit * 2.2;
            vocal = dsp::soft_clip(vocal * drive) / drive.sqrt();
        }
        *sample_out = dc_hp.process(vocal);
    }
    out
}

pub(super) fn build_syllable_envelope(syllables: &[Syllable], total_s: f32, fps: u32) -> LipFlapEnvelope {
    let fps = fps.clamp(MIN_LIP_FLAP_FPS, MAX_LIP_FLAP_FPS);
    let count = ((total_s * fps as f32).ceil() as usize + 1).clamp(1, MAX_LIP_FLAP_SAMPLES);
    let dt = if count > 1 { total_s / (count - 1) as f32 } else { 0.0 };
    let mut samples = Vec::with_capacity(count);
    let mut si = 0usize;
    for k in 0..count {
        let t = (k as f32 * dt).min(total_s);
        while si < syllables.len() && t >= syllables[si].start_s + syllables[si].dur_s {
            si += 1;
        }
        let open = match syllables.get(si) {
            Some(syl) if t >= syl.start_s && t < syl.start_s + syl.dur_s => {
                let u = ((t - syl.start_s) / syl.dur_s.max(1e-4)).clamp(0.0, 1.0);
                let arch = dmath::sin(u * std::f32::consts::PI);
                (arch * VOWELS[syl.vowel].1 * syl.stress.min(1.0)).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        samples.push((t, open));
    }
    LipFlapEnvelope { fps, samples }
}

/// Measures interleaved PCM using [`crate::meter::Meter`] (ITU-R BS.1770-4 gated integrated LUFS
/// + 4× oversampled true peak). Mono buffers are fed at constant-power centre pan so integrated
/// LUFS matches both [`analysis::loudness_lufs`] and playback on the mixer.
pub(crate) fn measure_pcm_bs1770(samples: &[f32], channels: usize, rate: u32) -> (f64, f64, f64) {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 || rate == 0 {
        return (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    }
    let mut sample_peak = 0.0f32;
    for &s in samples {
        if s.is_finite() {
            sample_peak = sample_peak.max(s.abs());
        }
    }
    let peak_dbfs = dsp::gain_to_db(sample_peak as f64);
    if rate < MIN_SAMPLE_RATE {
        let lufs = analysis::loudness_lufs(samples, ch, rate);
        let tp = meter::true_peak(samples, ch).max(sample_peak);
        return (lufs, peak_dbfs, dsp::gain_to_db(tp as f64));
    }

    let track = Bus::Voice as usize;
    let mut m = Meter::new(rate);
    let mut tap = TapBlock::boxed();
    tap.rate = rate;
    let mut pos = 0usize;
    while pos < frames {
        let n = (frames - pos).min(MAX_BLOCK);
        tap.frames = n;
        let bus = &mut tap.buses[track];
        if ch == 1 {
            const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
            for f in 0..n {
                let s = samples[pos + f] * C;
                bus[2 * f] = s;
                bus[2 * f + 1] = s;
            }
        } else {
            for f in 0..n {
                bus[2 * f] = samples[(pos + f) * ch];
                bus[2 * f + 1] = samples[(pos + f) * ch + 1];
            }
        }
        m.feed(&tap);
        pos += n;
    }
    let dur_s = frames as f64 / rate as f64;
    let rep = m.report(track, dur_s + 1.0, false);
    let lufs = if rep.window_s > 0.0 { rep.integrated_lufs } else { analysis::loudness_lufs(samples, ch, rate) };

    let tp_lin = if ch == 1 {
        meter::true_peak(samples, 1).max(sample_peak)
    } else {
        let sub_frames = (rate as f64 * meter::SUB_S) as usize;
        let completed = if sub_frames > 0 { (frames / sub_frames) * sub_frames } else { 0 };
        let tail_start = completed.saturating_sub(16);
        let tail_tp = if tail_start < frames && ch == 2 { meter::true_peak(&samples[tail_start * 2..], 2) } else { 0.0 };
        let meter_tp = if rep.true_peak_dbtp.is_finite() { dsp::db_to_gain(rep.true_peak_dbtp) as f32 } else { 0.0 };
        meter_tp.max(tail_tp).max(sample_peak)
    };
    (lufs, peak_dbfs, dsp::gain_to_db(tp_lin as f64))
}

pub(super) fn normalize_babble(samples: &mut [f32], rate: u32) -> (f64, f64, f64) {
    let (lufs1, _, _) = measure_pcm_bs1770(samples, 1, rate);
    if lufs1.is_finite() {
        let g = dsp::db_to_gain(TARGET_LUFS - lufs1).min(100.0) as f32;
        for s in samples.iter_mut() {
            *s *= g;
        }
    }
    const KNEE: f32 = 0.76;
    const HEAD: f32 = 0.10;
    for s in samples.iter_mut() {
        let a = s.abs();
        if a > KNEE {
            let shaped = KNEE + HEAD * dsp::soft_clip((a - KNEE) / HEAD);
            *s = shaped.copysign(*s);
        }
    }
    let (lufs2, peak2, tp2) = measure_pcm_bs1770(samples, 1, rate);
    let ceiling_lin = dsp::db_to_gain(PEAK_CEILING_DBFS - 0.05);
    let cur_peak = dsp::db_to_gain(peak2.max(tp2));
    if lufs2.is_finite() && cur_peak > 0.0 {
        let want = dsp::db_to_gain(TARGET_LUFS - lufs2);
        let g = want.min(ceiling_lin / cur_peak);
        if (g - 1.0).abs() > 1e-4 {
            let gf = g as f32;
            for s in samples.iter_mut() {
                *s *= gf;
            }
            return measure_pcm_bs1770(samples, 1, rate);
        }
    } else if cur_peak > ceiling_lin {
        let gf = (ceiling_lin / cur_peak) as f32;
        for s in samples.iter_mut() {
            *s *= gf;
        }
        return measure_pcm_bs1770(samples, 1, rate);
    }
    (lufs2, peak2, tp2)
}
