//! Exhaustive tests for Part 6 audio systems:
//! - Deterministic formant/prosody babble synthesis & BS.1770 compliance across all 7 timbres x 6 moods
//! - Presentation-only LipFlapEnvelope synchronization (babble + WAV + Ogg Vorbis PCM)
//! - Zero-dep VoiceProvider & MusicSetProvider extension traits and fallback priority
//! - Hostile MusicSet manifest rejection & offline BS.1770 loudness auditing
//! - Full render & BS.1770 audit of every cue in both starter music sets (`fantasy_acoustic`, `synth_scifi`)

use specula_audio::babble::{
    self, BabbleMood, BabbleOptions, BabbleProfile, BabbleTimbre, LipFlapEnvelope, Manner, MAX_BABBLE_S, MAX_LIP_FLAP_SAMPLES, MAX_TEXT_BYTES, PEAK_CEILING_DBFS, TARGET_LUFS,
};
use specula_audio::music_set::{audit_music_set, AuditSeverity, MusicCue, MusicSet, MAX_AUDIT_JUMP_LU, MAX_MOODS};
use specula_audio::providers::{
    AudioAssets, BabbleProvider, ChainedVoiceProvider, DefaultMusicSetProvider, DirAssets, MemoryAssets, MusicSetProvider, PatternMusicProvider, SilentCaptionProvider, VoiceClip,
    VoicePackManifest, VoicePackProvider, VoiceProvider, VoiceRequest, VoiceSourceKind, VorbisPackProvider, MAX_JSON_ASSET_BYTES,
};
use specula_audio::starter_music::{fantasy_acoustic, starter_set, synth_scifi, STARTER_SET_IDS};
use specula_audio::{analysis, meter, wav, Audio, AudioConfig, Backend, ErrorCode, Sound, StreamParams};
use specula_core::Json;
use std::sync::Arc;

const VORBIS_MONO: &[u8] = include_bytes!("data/vorbis/sweep_mono_22k.ogg");

fn pcm_bytes(sound: &Sound) -> Vec<u8> {
    let mut out = Vec::with_capacity(sound.samples().len() * 4);
    for &s in sound.samples() {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn babble_is_deterministic_by_speaker_and_line_id() {
    let profile = BabbleProfile::preset("gruff_baritone").unwrap();
    let a = babble::synthesize("warden", "story.arrival.01", "The mist rises early tonight!", &profile, Manner::Urgent).unwrap();
    let b = babble::synthesize("warden", "story.arrival.01", "The mist rises early tonight!", &profile, Manner::Urgent).unwrap();
    assert_eq!(a.seed, b.seed);
    assert_eq!(pcm_bytes(&a.sound), pcm_bytes(&b.sound), "identical PCM bytes for same (speaker, line_id)");
    assert_eq!(a.envelope, b.envelope, "identical lip-flap envelope");

    let diff_line = babble::synthesize("warden", "story.arrival.02", "The mist rises early tonight!", &profile, Manner::Urgent).unwrap();
    let diff_speaker = babble::synthesize("guard", "story.arrival.01", "The mist rises early tonight!", &profile, Manner::Urgent).unwrap();
    assert_ne!(a.seed, diff_line.seed);
    assert_ne!(a.seed, diff_speaker.seed);
    assert_ne!(pcm_bytes(&a.sound), pcm_bytes(&diff_line.sound));
    assert_ne!(pcm_bytes(&a.sound), pcm_bytes(&diff_speaker.sound));
}

#[test]
fn babble_complies_with_lufs_and_peak_limits_across_all_timbres_and_moods() {
    let text = "Will you light the watch fires before dawn?";
    let (mut min_lufs, mut max_lufs) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut max_peak, mut max_tp) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for timbre in BabbleTimbre::ALL {
        for mood in BabbleMood::ALL {
            let profile = BabbleProfile { pitch_hz: 175.0, pitch_span: 0.5, pace_sps: 5.5, timbre, mood };
            let r = babble::synthesize("speaker", "line_matrix", text, &profile, Manner::Neutral)
                .unwrap_or_else(|e| panic!("{timbre:?}/{mood:?}: {e}"));
            assert_eq!(r.sound.channels(), 1);
            assert_eq!(r.sound.rate(), 48_000);
            assert!(r.sound.samples().iter().all(|s| s.is_finite()), "{timbre:?}/{mood:?}: finite samples");
            assert!(r.sound.samples().iter().all(|s| s.abs() < 1.0), "{timbre:?}/{mood:?}: zero clipping");

            let metrics = analysis::analyze(r.sound.samples(), 1, r.sound.rate());
            assert_eq!(metrics.clipped, 0, "{timbre:?}/{mood:?}: clipped");
            assert!(metrics.peak_dbfs <= PEAK_CEILING_DBFS + 0.05, "{timbre:?}/{mood:?}: peak {} > -1.0 dBFS", metrics.peak_dbfs);
            let tp_db = specula_audio::dsp::gain_to_db(meter::true_peak(r.sound.samples(), 1) as f64);
            assert!(tp_db <= PEAK_CEILING_DBFS + 0.05, "{timbre:?}/{mood:?}: true peak {tp_db} > -1.0 dBTP");
            assert!(
                (r.lufs - TARGET_LUFS).abs() <= 1.5,
                "{timbre:?}/{mood:?}: meter LUFS {:.2} far from {TARGET_LUFS}",
                r.lufs
            );
            assert!(
                (metrics.lufs - TARGET_LUFS).abs() <= 1.5,
                "{timbre:?}/{mood:?}: analysis LUFS {:.2} far from {TARGET_LUFS}",
                metrics.lufs
            );
            assert!(r.lufs > -60.0 && metrics.active_s > 0.25, "{timbre:?}/{mood:?}: must not be silent");
            min_lufs = min_lufs.min(r.lufs);
            max_lufs = max_lufs.max(r.lufs);
            max_peak = max_peak.max(metrics.peak_dbfs);
            max_tp = max_tp.max(tp_db);
        }
    }
    eprintln!("babble 7x6 matrix: LUFS [{min_lufs:.2}, {max_lufs:.2}], max peak {max_peak:.2} dBFS, max true peak {max_tp:.2} dBTP");
}

#[test]
fn babble_all_manners_prosody_and_strict_caps() {
    let base = BabbleProfile::default();
    let mut whisper_centroid = 0.0;
    let mut neutral_centroid = 0.0;
    for manner in Manner::ALL {
        let r = babble::synthesize("narrator", "manner_check", "Stay quiet, listen closely!", &base, manner).unwrap();
        assert!(r.lufs.is_finite() && (r.lufs - TARGET_LUFS).abs() <= 1.5, "{manner:?}: {}", r.lufs);
        assert!(r.peak_dbfs <= PEAK_CEILING_DBFS + 0.05, "{manner:?}: {}", r.peak_dbfs);
        assert!(r.true_peak_dbtp <= PEAK_CEILING_DBFS + 0.05, "{manner:?}: {}", r.true_peak_dbtp);
        let m = analysis::analyze(r.sound.samples(), 1, r.sound.rate());
        if manner == Manner::Whisper {
            whisper_centroid = m.centroid_hz;
        } else if manner == Manner::Neutral {
            neutral_centroid = m.centroid_hz;
        }
    }
    assert!(whisper_centroid > neutral_centroid, "whisper ({whisper_centroid:.0} Hz) should be breathier/brighter than neutral ({neutral_centroid:.0} Hz)");

    let stmt = babble::synthesize("s", "q_test", "We march at dawn.", &base, Manner::Neutral).unwrap();
    let ques = babble::synthesize("s", "q_test", "We march at dawn?", &base, Manner::Question).unwrap();
    assert_ne!(pcm_bytes(&stmt.sound), pcm_bytes(&ques.sound), "question prosody differs from statement");

    // Strict cost-before-work cap rejections.
    let huge = "a".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(babble::synthesize("s", "l", &huge, &base, Manner::Neutral).unwrap_err().code, ErrorCode::Limit);
    assert_eq!(babble::synthesize("s", "l", "", &base, Manner::Neutral).unwrap_err().code, ErrorCode::Limit);
    let bad_opts = BabbleOptions { sample_rate: 4_000, ..Default::default() };
    assert_eq!(babble::synthesize_with_options("s", "l", "hi", &base, Manner::Neutral, bad_opts).unwrap_err().code, ErrorCode::OutOfRange);
    let too_long = BabbleOptions { max_duration_s: MAX_BABBLE_S + 1.0, ..Default::default() };
    assert_eq!(babble::synthesize_with_options("s", "l", "hi", &base, Manner::Neutral, too_long).unwrap_err().code, ErrorCode::Limit);

    let bad_json = Json::parse(r#"{"pitch_hz": 180, "bogus": 1}"#).unwrap();
    assert_eq!(BabbleProfile::from_json(&bad_json).unwrap_err().code, ErrorCode::UnknownField);
    let dup_json = Json::parse(r#"{"pitch_hz": 180, "pitch_hz": 200}"#).unwrap();
    assert_eq!(BabbleProfile::from_json(&dup_json).unwrap_err().code, ErrorCode::Duplicate);
}

#[test]
fn lip_flap_envelope_tracks_syllables_versus_pauses_and_pcm_voice_packs() {
    let profile = BabbleProfile { pitch_hz: 180.0, pitch_span: 0.4, pace_sps: 5.0, timbre: BabbleTimbre::Warm, mood: BabbleMood::Neutral };
    let r = babble::synthesize("warden", "pause_test", "Hello. Goodbye!", &profile, Manner::Neutral).unwrap();
    let env = &r.envelope;
    assert!(!env.samples.is_empty());
    assert!(env.samples.len() <= MAX_LIP_FLAP_SAMPLES);
    // Monotonic timestamps and openness strictly within 0..=1.
    for w in env.samples.windows(2) {
        assert!(w[0].0 <= w[1].0, "non-monotonic lip-flap time");
    }
    assert!(env.samples.iter().all(|&(t, v)| t >= 0.0 && (0.0..=1.0).contains(&v)));

    // Peak openness occurs on syllables while pauses drop cleanly to zero.
    let max_open = env.samples.iter().map(|&(_, v)| v).fold(0.0f32, f32::max);
    let zeros = env.samples.iter().filter(|&&(_, v)| v == 0.0).count();
    assert!(max_open >= 0.55, "syllable peak openness too low: {max_open}");
    assert!(zeros >= 5, "expected clear pause frames at zero openness, got {zeros}");

    // Extract from rendered PCM via LipFlapEnvelope::from_pcm and confirm syllable-vs-pause contrast.
    let pcm_env = LipFlapEnvelope::from_pcm(r.sound.samples(), r.sound.rate(), r.sound.channels());
    assert!(!pcm_env.samples.is_empty() && pcm_env.samples.len() <= MAX_LIP_FLAP_SAMPLES);
    let pcm_max = pcm_env.samples.iter().map(|&(_, v)| v).fold(0.0f32, f32::max);
    let pcm_low = pcm_env.samples.iter().filter(|&&(_, v)| v < 0.15).count();
    assert!(pcm_max >= 0.65, "PCM lip-flap peak too low: {pcm_max}");
    assert!(pcm_low >= 4, "PCM lip-flap did not close during pauses: {pcm_low}");

    // Construct explicit burst-silence-burst WAV and verify from_pcm opens during bursts and closes during silence.
    let rate = 24_000u32;
    let mut burst_pcm = vec![0.0f32; rate as usize * 2]; // 2.0 s total
    for (i, sample) in burst_pcm.iter_mut().enumerate() {
        // Burst 1: 0.10..0.45 s; Silence: 0.55..1.15 s; Burst 2: 1.25..1.65 s.
        let t = i as f32 / rate as f32;
        if (0.10..0.45).contains(&t) {
            *sample = 0.4 * specula_core::dmath::sin(t * 440.0 * std::f32::consts::TAU);
        } else if (1.25..1.65).contains(&t) {
            *sample = 0.4 * specula_core::dmath::sin(t * 520.0 * std::f32::consts::TAU);
        }
    }
    let wav_env = LipFlapEnvelope::from_pcm(&burst_pcm, rate, 1);
    assert!(wav_env.sample_at(0.28) > 0.6, "burst 1 should open mouth: {}", wav_env.sample_at(0.28));
    assert!(wav_env.sample_at(0.85) < 0.05, "silence gap should close mouth: {}", wav_env.sample_at(0.85));
    assert!(wav_env.sample_at(1.45) > 0.6, "burst 2 should open mouth: {}", wav_env.sample_at(1.45));
}

#[test]
fn voice_provider_fallback_priority_locale_chain_and_custom_downstream_impl() {
    // Build a real WAV and use the existing Vorbis Ogg fixture in MemoryAssets.
    let rate = 22_050u32;
    let tone: Vec<f32> = (0..rate as usize / 2).map(|i| 0.35 * specula_core::dmath::sin(i as f32 * 500.0 * std::f32::consts::TAU / rate as f32)).collect();
    let wav_bytes = wav::encode(&tone, 1, rate, wav::WavFormat::Pcm16).unwrap();

    let mut assets = MemoryAssets::new();
    assets.insert_bytes("en/line_wav.wav", wav_bytes);
    assets.insert_bytes("en_us/line_ogg.ogg", VORBIS_MONO.to_vec());

    let mut pack_provider = VoicePackProvider::new(Arc::new(assets));
    pack_provider
        .add_pack_json(
            "en",
            r#"{
              "format": "specula.voice_pack.v1",
              "id": "en_base",
              "locale": "en",
              "licence": "CC0-1.0 Test",
              "gain_db": -1.0,
              "lines": {
                "story.line.wav": { "file": "line_wav.wav", "gain_db": -2.0, "trim_start_s": 0.05, "trim_end_s": 0.45 }
              }
            }"#,
        )
        .unwrap();
    pack_provider
        .add_pack_json(
            "en_us",
            r#"{
              "format": "specula.voice_pack.v1",
              "id": "en_us_pack",
              "locale": "en-US",
              "licence": "CC0-1.0 Test",
              "lines": {
                "story.line.ogg": "line_ogg.ogg"
              }
            }"#,
        )
        .unwrap();

    let mut babble_provider = BabbleProvider::new();
    babble_provider.register_speaker("warden", BabbleProfile::preset("gruff_baritone").unwrap());

    let chain = ChainedVoiceProvider::new(vec![
        Box::new(pack_provider),
        Box::new(babble_provider),
        Box::new(SilentCaptionProvider),
    ]);

    // 1) VoicePack wins for en-US (exact match, Ogg Vorbis).
    let req_ogg = VoiceRequest::new("warden", "story.line.ogg", "Welcome.").with_locale("en-US");
    let clip_ogg = chain.resolve(&req_ogg).unwrap().expect("voice pack resolves .ogg");
    assert_eq!(clip_ogg.source, VoiceSourceKind::VoicePack);
    assert_eq!(clip_ogg.provider_id, "en_us_pack");
    assert!(!clip_ogg.envelope.samples.is_empty());

    // 2) BCP 47 fallback: en-US falls back to en pack for WAV line with trim + combined gain_db.
    let req_wav = VoiceRequest::new("warden", "story.line.wav", "Hold fast.").with_locale("en-US");
    let clip_wav = chain.resolve(&req_wav).unwrap().expect("BCP 47 fallback resolves .wav");
    assert_eq!(clip_wav.source, VoiceSourceKind::VoicePack);
    assert_eq!(clip_wav.provider_id, "en_base");
    assert!((clip_wav.gain_db - -3.0).abs() < 1e-5);
    assert!((clip_wav.sound.duration_s() - 0.40).abs() < 0.02);

    // 3) Line missing from voice pack falls back to BabbleProvider for a configured speaker.
    let req_bab = VoiceRequest::new("warden", "story.line.unvoiced", "Who goes there?").with_locale("en-US").with_manner(Manner::Question);
    let clip_bab = chain.resolve(&req_bab).unwrap().expect("babble fallback");
    assert_eq!(clip_bab.source, VoiceSourceKind::Babble);
    assert!(!clip_bab.envelope.samples.is_empty());

    // 4) Speaker with neither voice pack nor babble profile falls back cleanly to SilentCaptionProvider (Ok(None)).
    let req_silent = VoiceRequest::new("unconfigured_npc", "story.line.unvoiced", "Silence.").with_locale("fr-FR");
    assert!(chain.resolve(&req_silent).unwrap().is_none());

    // 5) Downstream studio custom VoiceProvider plugs cleanly ahead of built-in providers.
    struct CustomStudioTts;
    impl VoiceProvider for CustomStudioTts {
        fn name(&self) -> &str {
            "custom_studio_tts"
        }
        fn resolve(&self, req: &VoiceRequest) -> specula_audio::Result<Option<VoiceClip>> {
            if req.line_id == "story.custom.01" {
                let sound = Sound::new("custom", 24_000, 1, vec![0.2; 12_000]).unwrap();
                let envelope = LipFlapEnvelope::from_pcm(sound.samples(), 24_000, 1);
                return Ok(Some(VoiceClip { sound, envelope, gain_db: 0.0, source: VoiceSourceKind::External, provider_id: "custom_studio".into() }));
            }
            Ok(None)
        }
    }
    let custom_chain = ChainedVoiceProvider::new(vec![Box::new(CustomStudioTts), Box::new(SilentCaptionProvider)]);
    let custom_clip = custom_chain.resolve(&VoiceRequest::new("npc", "story.custom.01", "Custom.")).unwrap().unwrap();
    assert_eq!(custom_clip.source, VoiceSourceKind::External);
    assert_eq!(custom_clip.provider_id, "custom_studio");

    // Hostile voice pack manifest rejections.
    assert_eq!(VoicePackManifest::parse(r#"{"format":"specula.voice_pack.v1","id":"p","locale":"en","lines":{}}"#).unwrap_err().code, ErrorCode::MissingField);
    assert_eq!(
        VoicePackManifest::parse(r#"{"format":"specula.voice_pack.v1","id":"p","locale":"en","licence":"CC0","lines":{"a.b":"../escape.ogg"}}"#)
            .unwrap_err()
            .code,
        ErrorCode::OutOfRange
    );
    // Zero-length trim_end_s: 0.0 (without trim_start_s) must be rejected at parse time.
    assert_eq!(
        VoicePackManifest::parse(r#"{"format":"specula.voice_pack.v1","id":"p","locale":"en","licence":"CC0","lines":{"a.b":{"file":"a.wav","trim_end_s":0.0}}}"#)
            .unwrap_err()
            .code,
        ErrorCode::OutOfRange
    );

    // Unsafe VoicePackProvider prefix is rejected before hitting the asset loader.
    let mut bad_prefix = VoicePackProvider::new(Arc::new(MemoryAssets::new()));
    bad_prefix
        .add_pack_json(
            "../outside",
            r#"{"format":"specula.voice_pack.v1","id":"p","locale":"en","licence":"CC0","lines":{"a.b":"clip.wav"}}"#,
        )
        .unwrap();
    assert_eq!(bad_prefix.resolve(&VoiceRequest::new("s", "a.b", "hi")).unwrap_err().code, ErrorCode::OutOfRange);
    let mut abs_prefix = VoicePackProvider::new(Arc::new(MemoryAssets::new()));
    abs_prefix
        .add_pack_json(
            "/etc",
            r#"{"format":"specula.voice_pack.v1","id":"p","locale":"en","licence":"CC0","lines":{"a.b":"clip.wav"}}"#,
        )
        .unwrap();
    assert_eq!(abs_prefix.resolve(&VoiceRequest::new("s", "a.b", "hi")).unwrap_err().code, ErrorCode::OutOfRange);

    // Oversized JSON blob is refused before UTF-8/JSON parsing in PatternMusicProvider and DirAssets.
    let mut big_mem = MemoryAssets::new();
    big_mem.insert_bytes("music/huge.json", vec![b' '; MAX_JSON_ASSET_BYTES + 1]);
    let pat_big = PatternMusicProvider::new(Arc::new(big_mem));
    let huge_cue = MusicCue { mood: "m".into(), source: "music/huge.json".into(), looping: true, crossfade_s: None, gain_db: 0.0, loop_start_frame: None, loop_end_frame: None, next_mood: None };
    assert_eq!(pat_big.open_cue(&huge_cue).err().unwrap().code, ErrorCode::Limit);

    let tmp_dir = std::env::temp_dir().join(format!("specula_audio_dir_assets_cap_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(tmp_dir.join("music"));
    let huge_file = tmp_dir.join("music").join("oversized.json");
    std::fs::write(&huge_file, vec![b' '; MAX_JSON_ASSET_BYTES + 8]).unwrap();
    let dir_assets = DirAssets::new(&tmp_dir);
    assert_eq!(dir_assets.load_bytes("music/oversized.json").unwrap_err().code, ErrorCode::Limit);
    let _ = std::fs::remove_file(&huge_file);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn high_sample_rate_audit_does_not_falsely_truncate() {
    // 96 kHz stereo cue of 8.0 s (1.536M samples << MAX_AUDIT_SAMPLES) audited with max_audit_s = 10.0.
    struct Tone96k {
        pos: usize,
        total: usize,
    }
    impl specula_audio::StreamSource for Tone96k {
        fn name(&self) -> &str {
            "tone96k"
        }
        fn rate(&self) -> u32 {
            96_000
        }
        fn channels(&self) -> usize {
            2
        }
        fn read(&mut self, out: &mut [f32]) -> specula_audio::Result<usize> {
            let want = (out.len() / 2).min(self.total - self.pos);
            for f in 0..want {
                let s = 0.06 * specula_core::dmath::sin((self.pos + f) as f32 * 440.0 * std::f32::consts::TAU / 96_000.0);
                out[2 * f] = s;
                out[2 * f + 1] = s;
            }
            self.pos += want;
            Ok(want)
        }
        fn seek(&mut self, frame: u64) -> specula_audio::Result<()> {
            self.pos = (frame as usize).min(self.total);
            Ok(())
        }
        fn total_frames(&self) -> Option<u64> {
            Some(self.total as u64)
        }
    }
    struct Prov96k;
    impl MusicSetProvider for Prov96k {
        fn name(&self) -> &str {
            "prov96k"
        }
        fn open_cue(&self, _cue: &MusicCue) -> specula_audio::Result<Box<dyn specula_audio::StreamSource>> {
            Ok(Box::new(Tone96k { pos: 0, total: 96_000 * 8 }))
        }
    }
    let set = MusicSet::parse(r#"{"format":"specula.music_set.v1","id":"hi_rate","target_lufs":-24.0,"moods":{"explore":{"source":"music/hi.ogg","looping":false}}}"#).unwrap();
    let report = audit_music_set(&set, &Prov96k, 10.0).unwrap();
    let cue = &report.cues["explore"];
    assert!(!cue.truncated, "8 s at 96 kHz must not truncate under 10 s cap");
    assert!((cue.duration_s - 8.0).abs() < 0.01, "expected full 8.0 s, got {}", cue.duration_s);
}

#[test]
fn hostile_music_set_manifests_are_rejected() {
    let valid = r#"{
      "format": "specula.music_set.v1",
      "id": "valid_set",
      "licence": "CC0-1.0",
      "default_mood": "explore",
      "default_crossfade_s": 2.0,
      "target_lufs": -24.0,
      "ducks": [{ "source": "voice", "target": "music", "depth_db": 10.0 }],
      "moods": {
        "explore": { "source": "music/explore.json", "looping": true },
        "victory": { "source": "music/victory.ogg", "looping": false, "next_mood": "explore" }
      }
    }"#;
    let parsed = MusicSet::parse(valid).unwrap();
    assert_eq!(parsed.default_mood, "explore");
    assert_eq!(parsed.licence.as_deref(), Some("CC0-1.0"));
    assert_eq!(parsed.ducks.len(), 1);

    // Unknown root field.
    assert_eq!(MusicSet::parse(&valid.replace(r#""licence": "CC0-1.0","#, r#""bogus": 1,"#)).unwrap_err().code, ErrorCode::UnknownField);
    // Duplicate root field.
    assert_eq!(MusicSet::parse(&valid.replace(r#""id": "valid_set","#, r#""id": "valid_set", "id": "other","#)).unwrap_err().code, ErrorCode::Duplicate);
    // Both crossfade_s and default_crossfade_s.
    assert_eq!(MusicSet::parse(&valid.replace(r#""default_crossfade_s": 2.0,"#, r#""crossfade_s": 1.0, "default_crossfade_s": 2.0,"#)).unwrap_err().code, ErrorCode::Duplicate);
    // Crossfade > 10.0.
    assert_eq!(MusicSet::parse(&valid.replace(r#""default_crossfade_s": 2.0,"#, r#""default_crossfade_s": 10.5,"#)).unwrap_err().code, ErrorCode::OutOfRange);
    // target_lufs outside -36..=-10.
    assert_eq!(MusicSet::parse(&valid.replace(r#""target_lufs": -24.0,"#, r#""target_lufs": -8.0,"#)).unwrap_err().code, ErrorCode::OutOfRange);
    assert_eq!(MusicSet::parse(&valid.replace(r#""target_lufs": -24.0,"#, r#""target_lufs": -40.0,"#)).unwrap_err().code, ErrorCode::OutOfRange);
    // Bad default_mood.
    assert_eq!(MusicSet::parse(&valid.replace(r#""default_mood": "explore","#, r#""default_mood": "missing","#)).unwrap_err().code, ErrorCode::UnknownName);
    // Dangling next_mood.
    assert_eq!(MusicSet::parse(&valid.replace(r#""next_mood": "explore""#, r#""next_mood": "nowhere""#)).unwrap_err().code, ErrorCode::UnknownName);
    // Traversal and bad extensions.
    for bad_path in ["../secret.ogg", "/abs.ogg", "music\\\\win.json", "C:drive.ogg", ".hidden/a.json", "music/a.mp3"] {
        let bad = valid.replace("music/explore.json", bad_path);
        assert_eq!(MusicSet::parse(&bad).unwrap_err().code, ErrorCode::OutOfRange, "path {bad_path}");
    }
    // Duck targeting master or self.
    assert_eq!(MusicSet::parse(&valid.replace(r#""target": "music""#, r#""target": "master""#)).unwrap_err().code, ErrorCode::OutOfRange);
    assert_eq!(MusicSet::parse(&valid.replace(r#""target": "music""#, r#""target": "voice""#)).unwrap_err().code, ErrorCode::OutOfRange);
    // > 32 moods rejected.
    let mut many = String::from(r#"{"format":"specula.music_set.v1","id":"too_many","moods":{"#);
    for i in 0..=MAX_MOODS {
        if i > 0 {
            many.push(',');
        }
        many.push_str(&format!(r#""m{i}":{{"source":"music/m{i}.json"}}"#));
    }
    many.push_str("}}");
    assert_eq!(MusicSet::parse(&many).unwrap_err().code, ErrorCode::Limit);
}

#[test]
fn audit_music_set_catches_missing_silence_clipping_and_loudness_jumps_and_handles_vorbis() {
    let base_piece = |name: &str, loudness: i32| {
        format!(
            r#"{{"music":1,"name":"{name}","tempo":120,"bars":1,"loudness":{loudness},"instruments":{{"t":{{"sound":{{"sound":1,"name":"tone","duration":1.0,"layers":[{{"source":{{"wave":"sine","freq":440}},"env":{{"attack":0.01,"decay":0.1,"sustain":0.9,"release":0.05}}}}]}},"root":"A4","release":0.05}}}},"patterns":{{"p":{{"bars":1,"notes":[[0,"A4",14,0.8]]}}}},"tracks":[{{"instrument":"t","sequence":["p"]}}]}}"#
        )
    };
    let silent_piece = r#"{"music":1,"name":"silent","tempo":120,"bars":1,"instruments":{"t":{"sound":{"sound":1,"name":"s","duration":0.5,"layers":[{"source":{"wave":"sine","freq":440},"gain_db":-96}]},"root":"A4"}},"patterns":{"p":{"bars":1,"notes":[[0,"A4",8,0.0]]}},"tracks":[{"instrument":"t","sequence":["p"]}]}"#;

    let mut assets = MemoryAssets::new();
    assets.insert_text("music/quiet.json", base_piece("quiet", -30));
    assets.insert_text("music/loud.json", base_piece("loud", -8));
    assets.insert_text("music/silent.json", silent_piece);
    assets.insert_text("music/corrupt.json", "{not json");
    assets.insert_bytes("music/real.ogg", VORBIS_MONO.to_vec());

    let manifest = r#"{
      "format": "specula.music_set.v1",
      "id": "audit_test",
      "default_mood": "quiet",
      "target_lufs": -24.0,
      "lufs_tolerance_lu": 2.0,
      "peak_ceiling_dbtp": -1.0,
      "moods": {
        "quiet":   { "source": "music/quiet.json" },
        "loud":    { "source": "music/loud.json", "gain_db": 12.0 },
        "silent":  { "source": "music/silent.json" },
        "missing": { "source": "music/absent.json" },
        "corrupt": { "source": "music/corrupt.json" },
        "vorbis":  { "source": "music/real.ogg", "looping": false }
      }
    }"#;
    let set = MusicSet::parse(manifest).unwrap();
    let provider = DefaultMusicSetProvider::new(Arc::new(assets));
    let report = audit_music_set(&set, &provider, 4.0).unwrap();

    assert!(!report.ok);
    let codes: Vec<&str> = report.findings.iter().map(|f| f.code.as_str()).collect();
    assert!(codes.contains(&"missing_source"), "{codes:?}");
    assert!(codes.contains(&"invalid_source"), "{codes:?}");
    assert!(codes.contains(&"silent_track"), "{codes:?}");
    assert!(codes.contains(&"peak_exceeded"), "{codes:?}");
    assert!(codes.contains(&"loudness_off_target"), "{codes:?}");
    assert!(codes.contains(&"loudness_jump"), "{codes:?}");
    assert!(report.loudness_spread_lu.unwrap_or(0.0) > MAX_AUDIT_JUMP_LU);
    assert!(report.cues["vorbis"].integrated_lufs.is_some(), "Vorbis Ogg cue decoded and measured");
    assert!(!report.summary.is_empty());

    // Direct provider extension checks.
    let mut mem = MemoryAssets::new();
    mem.insert_bytes("music/real.ogg", VORBIS_MONO.to_vec());
    let mem: Arc<dyn AudioAssets> = Arc::new(mem);
    let ogg_cue = MusicCue { mood: "v".into(), source: "music/real.ogg".into(), looping: false, crossfade_s: None, gain_db: 0.0, loop_start_frame: None, loop_end_frame: None, next_mood: None };
    let pat = PatternMusicProvider::new(Arc::clone(&mem));
    assert_eq!(pat.open_cue(&ogg_cue).err().unwrap().code, ErrorCode::Unsupported);
    let vorb = VorbisPackProvider::new(mem);
    assert!(vorb.open_cue(&ogg_cue).is_ok());
}

#[test]
fn both_starter_music_sets_render_and_pass_bs1770_audit_on_every_cue() {
    assert_eq!(STARTER_SET_IDS, &["fantasy_acoustic", "synth_scifi"]);
    let expected_moods = ["combat", "defeat", "explore", "title", "victory"];

    for id in STARTER_SET_IDS {
        let starter = starter_set(id).expect("known starter set");
        let set = starter.parse().unwrap_or_else(|e| panic!("{id} manifest failed: {e}"));
        let moods: Vec<&str> = set.moods.keys().map(String::as_str).collect();
        assert_eq!(moods, expected_moods, "{id} must cover all 5 starter moods");

        // Audit every single cue offline with real pattern synthesis & BS.1770 metering.
        let report = starter.audit(12.0).unwrap_or_else(|e| panic!("{id} audit error: {e}"));
        assert!(
            report.ok,
            "{id} failed BS.1770 audit: {}\nfindings: {:?}",
            report.summary,
            report.findings
        );
        assert!(
            report.findings.iter().all(|f| f.severity != AuditSeverity::Error),
            "{id} had error findings: {:?}",
            report.findings
        );
        for mood in expected_moods {
            let cue = &report.cues[mood];
            assert!(cue.ok, "{id}/{mood} failed audit");
            assert_eq!(cue.clipped_samples, 0, "{id}/{mood} clipped");
            let lufs = cue.integrated_lufs.unwrap_or_else(|| panic!("{id}/{mood} was silent"));
            assert!(
                (lufs - -24.0).abs() <= 2.0,
                "{id}/{mood} LUFS {lufs:.2} outside -24.0 +/- 2.0"
            );
            let tp = cue.true_peak_dbtp.unwrap();
            let pk = cue.peak_dbfs.unwrap();
            eprintln!("starter {id}/{mood}: {lufs:.2} LUFS, peak {pk:.2} dBFS, true_peak {tp:.2} dBTP, dur {:.2} s", cue.duration_s);
            assert!(tp <= -1.0, "{id}/{mood} true peak {tp:.2} > -1.0 dBTP");
            assert!(pk <= -1.0, "{id}/{mood} sample peak {pk:.2} > -1.0 dBFS");
        }
        let spread = report.loudness_spread_lu.unwrap();
        eprintln!("starter {id} spread: {spread:.2} LU");
        assert!(spread <= MAX_AUDIT_JUMP_LU, "{id} inter-cue spread {spread:.2} LU > {MAX_AUDIT_JUMP_LU}");
    }

    // Smoke-test streaming and crossfading between starter cues through Audio (Backend::Manual).
    let starter = fantasy_acoustic();
    let set = starter.parse().unwrap();
    let provider = starter.provider();
    let audio = Audio::start(AudioConfig { backend: Backend::Manual, ..Default::default() }).unwrap();
    audio.apply_settings(&[], &set.duck_slots(), 0.0).unwrap();
    let explore_cue = set.cue("explore").unwrap();
    let combat_cue = set.cue("combat").unwrap();
    let (v1, _) = audio.play_stream(provider.open_cue(explore_cue).unwrap(), explore_cue.stream_params(set.default_crossfade_s)).unwrap();
    let mut mix = vec![0.0f32; 4800 * 2];
    audio.pull(&mut mix).unwrap();
    audio.service();
    let (_v2, _) = audio
        .crossfade(Some(v1), provider.open_cue(combat_cue).unwrap(), StreamParams { looping: true, ..Default::default() }, set.effective_crossfade_s("combat"))
        .unwrap();
    for _ in 0..8 {
        audio.pull(&mut mix).unwrap();
        audio.service();
    }
    assert!(mix.iter().any(|s| s.abs() > 1e-3), "starter music streamed audio into mixer");
    // Also verify synth_scifi constructor directly.
    assert_eq!(synth_scifi().id, "synth_scifi");
}

#[test]
fn audit_clamps_overreporting_stream_source_and_voice_gain_clamps_combined_db() {
    use specula_audio::providers::{effective_voice_gain_db, VoicePackLine, MAX_COMBINED_VOICE_GAIN_DB, MIN_COMBINED_VOICE_GAIN_DB};
    use std::collections::BTreeMap;

    // 1. A custom StreamSource whose read() returns n > want must never panic audit_music_set.
    struct OverReportingSource {
        calls: usize,
    }
    impl specula_audio::StreamSource for OverReportingSource {
        fn name(&self) -> &str {
            "over_reporter"
        }
        fn rate(&self) -> u32 {
            48_000
        }
        fn channels(&self) -> usize {
            2
        }
        fn read(&mut self, out: &mut [f32]) -> specula_audio::Result<usize> {
            if self.calls >= 2 {
                return Ok(0);
            }
            self.calls += 1;
            for (i, s) in out.iter_mut().enumerate() {
                *s = 0.08 * specula_core::dmath::sin(i as f32 * 0.03);
            }
            // Deliberately claim far more frames than out.len() / 2.
            Ok(out.len() * 4)
        }
        fn seek(&mut self, _frame: u64) -> specula_audio::Result<()> {
            self.calls = 0;
            Ok(())
        }
        fn total_frames(&self) -> Option<u64> {
            None
        }
    }
    struct OverProvider;
    impl MusicSetProvider for OverProvider {
        fn name(&self) -> &str {
            "over"
        }
        fn open_cue(&self, _cue: &MusicCue) -> specula_audio::Result<Box<dyn specula_audio::StreamSource>> {
            Ok(Box::new(OverReportingSource { calls: 0 }))
        }
    }
    let set = MusicSet::parse(r#"{"format":"specula.music_set.v1","id":"over_set","target_lufs":-24.0,"moods":{"explore":{"source":"music/x.ogg","looping":false}}}"#).unwrap();
    let report = audit_music_set(&set, &OverProvider, 1.0).unwrap();
    assert!(report.cues["explore"].duration_s > 0.0);

    // 2. Combined pack + line gain clamps cleanly to [-48, +24] dB even for programmatic manifests.
    assert_eq!(effective_voice_gain_db(-40.0, -40.0), MIN_COMBINED_VOICE_GAIN_DB);
    assert_eq!(effective_voice_gain_db(20.0, 20.0), MAX_COMBINED_VOICE_GAIN_DB);
    assert_eq!(effective_voice_gain_db(f32::NAN, 0.0), 0.0);
    let tone: Vec<f32> = (0..12_000).map(|i| 0.25 * specula_core::dmath::sin(i as f32 * 0.08)).collect();
    let wav_bytes = wav::encode(&tone, 1, 24_000, wav::WavFormat::Pcm16).unwrap();
    let mut mem = MemoryAssets::new();
    mem.insert_bytes("en/line.wav", wav_bytes);
    let mut pack = VoicePackProvider::new(Arc::new(mem));
    let mut lines = BTreeMap::new();
    lines.insert("l.hi".into(), VoicePackLine { file: "line.wav".into(), gain_db: 50.0, trim_start_s: None, trim_end_s: None });
    lines.insert("l.lo".into(), VoicePackLine { file: "line.wav".into(), gain_db: -50.0, trim_start_s: None, trim_end_s: None });
    pack.add_pack("en", VoicePackManifest { id: "en".into(), locale: "en".into(), licence: "CC0".into(), source: None, gain_db: 20.0, lines });
    let hi = pack.resolve(&VoiceRequest::new("s", "l.hi", "hi")).unwrap().unwrap();
    assert_eq!(hi.gain_db, MAX_COMBINED_VOICE_GAIN_DB);
    let lo = pack.resolve(&VoiceRequest::new("s", "l.lo", "lo")).unwrap().unwrap();
    assert_eq!(lo.gain_db, -30.0); // 20 + -50 = -30 inside [-48, +24]
}
