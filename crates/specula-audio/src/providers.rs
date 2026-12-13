#![forbid(unsafe_code)]
//! Zero-dependency downstream extension traits for voice playback ([`VoiceProvider`]) and
//! swappable music sets ([`MusicSetProvider`]) (docs/design/GAME_SYSTEMS.md §3, §6, §7).
//!
//! External studios embedding `specula-audio` may plug their own third-party voice or music
//! backends into [`ChainedVoiceProvider`] or [`MusicSetProvider`] without adding dependencies to
//! Specula itself.

mod pack;

pub use pack::{locale_fallback_chain, VoicePackLine, VoicePackManifest, MAX_VOICE_LINE_S, MAX_VOICE_PACK_BYTES, MAX_VOICE_PACK_LINES, VOICE_PACK_FORMAT};

use crate::babble::{self, BabbleOptions, BabbleProfile, LipFlapEnvelope, Manner};
use crate::dsp;
use crate::error::{AudioError, ErrorCode, Result};
use crate::music::{self, Music, MusicSource};
use crate::music_set::{is_safe_rel_path, MusicCue};
use crate::sound::Sound;
use crate::stream::{StreamSource, VorbisSource};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

/// Maximum JSON asset size loaded by built-in providers (`512 KiB`, cost before work).
pub const MAX_JSON_ASSET_BYTES: usize = 512 * 1024;
/// Maximum binary audio asset (`.ogg` / `.wav`) size loaded by built-in providers (`64 MiB`).
pub const MAX_BINARY_ASSET_BYTES: usize = 64 * 1024 * 1024;
/// Minimum combined voice gain (`pack.gain_db + line.gain_db`) in dB (`-24 + -24 = -48 dB`).
pub const MIN_COMBINED_VOICE_GAIN_DB: f32 = -48.0;
/// Maximum combined voice gain (`pack.gain_db + line.gain_db`) in dB (`+12 + +12 = +24 dB`).
pub const MAX_COMBINED_VOICE_GAIN_DB: f32 = 24.0;

/// Combines pack-level and line-level voice gain in dB and clamps to
/// [`MIN_COMBINED_VOICE_GAIN_DB`]..=[`MAX_COMBINED_VOICE_GAIN_DB`] (`-48..=+24 dB`), protecting
/// against programmatic out-of-range or non-finite values.
pub fn effective_voice_gain_db(pack_gain_db: f32, line_gain_db: f32) -> f32 {
    let sum = pack_gain_db + line_gain_db;
    if sum.is_finite() {
        sum.clamp(MIN_COMBINED_VOICE_GAIN_DB, MAX_COMBINED_VOICE_GAIN_DB)
    } else {
        0.0
    }
}

/// Read-only asset byte loader shared by built-in voice and music providers.
pub trait AudioAssets: Send + Sync {
    /// Returns the raw bytes for a safe relative path, or `Ok(None)` if not present.
    fn load_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>>;
}

/// In-memory [`AudioAssets`] backed by a deterministic `BTreeMap` (project stores, starter sets, tests).
#[derive(Clone, Debug, Default)]
pub struct MemoryAssets {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemoryAssets {
    pub fn new() -> MemoryAssets {
        MemoryAssets { files: BTreeMap::new() }
    }

    pub fn insert_bytes(&mut self, rel_path: impl Into<String>, bytes: Vec<u8>) {
        self.files.insert(rel_path.into(), bytes);
    }

    pub fn insert_text(&mut self, rel_path: impl Into<String>, text: impl Into<String>) {
        self.files.insert(rel_path.into(), text.into().into_bytes());
    }

    pub fn from_text_map(map: BTreeMap<String, String>) -> MemoryAssets {
        let files = map.into_iter().map(|(k, v)| (k, v.into_bytes())).collect();
        MemoryAssets { files }
    }
}

impl AudioAssets for MemoryAssets {
    fn load_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.files.get(rel_path).cloned())
    }
}

/// Filesystem [`AudioAssets`] rooted at a directory, rejecting path traversal before touching disk.
#[derive(Clone, Debug)]
pub struct DirAssets {
    root: PathBuf,
}

impl DirAssets {
    pub fn new(root: impl Into<PathBuf>) -> DirAssets {
        DirAssets { root: root.into() }
    }
}

impl AudioAssets for DirAssets {
    fn load_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>> {
        if !is_safe_rel_path(rel_path, &[".json", ".ogg", ".wav"]) {
            return Err(AudioError::at(ErrorCode::OutOfRange, rel_path, "unsafe relative asset path"));
        }
        let cap = if rel_path.to_ascii_lowercase().ends_with(".json") { MAX_JSON_ASSET_BYTES } else { MAX_BINARY_ASSET_BYTES };
        let mut full = self.root.clone();
        for seg in rel_path.split('/') {
            full.push(seg);
        }
        let file = match std::fs::File::open(&full) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(AudioError::at(ErrorCode::Os, rel_path, format!("could not open `{rel_path}`: {e}"))),
        };
        if let Ok(meta) = file.metadata() {
            if meta.len() > cap as u64 {
                return Err(AudioError::at(ErrorCode::Limit, rel_path, format!("asset `{rel_path}` exceeds {cap} byte cap")).with_numbers(meta.len() as f64, cap as f64));
            }
        }
        let mut buf = Vec::new();
        file.take(cap as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| AudioError::at(ErrorCode::Os, rel_path, format!("could not read `{rel_path}`: {e}")))?;
        if buf.len() > cap {
            return Err(AudioError::at(ErrorCode::Limit, rel_path, format!("asset `{rel_path}` exceeds {cap} byte cap")).with_numbers(buf.len() as f64, cap as f64));
        }
        Ok(Some(buf))
    }
}

/// Honest backing kind of a resolved [`VoiceClip`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceSourceKind {
    VoicePack,
    Babble,
    External,
}

/// Request passed to [`VoiceProvider::resolve`].
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceRequest {
    pub speaker_id: String,
    pub line_id: String,
    pub text: String,
    pub locale: String,
    pub manner: Manner,
    pub profile: Option<BabbleProfile>,
    pub sample_rate: u32,
}

impl VoiceRequest {
    pub fn new(speaker_id: impl Into<String>, line_id: impl Into<String>, text: impl Into<String>) -> VoiceRequest {
        VoiceRequest {
            speaker_id: speaker_id.into(),
            line_id: line_id.into(),
            text: text.into(),
            locale: "en".to_owned(),
            manner: Manner::Neutral,
            profile: None,
            sample_rate: babble::DEFAULT_SAMPLE_RATE,
        }
    }

    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = locale.into();
        self
    }

    pub fn with_manner(mut self, manner: Manner) -> Self {
        self.manner = manner;
        self
    }

    pub fn with_profile(mut self, profile: BabbleProfile) -> Self {
        self.profile = Some(profile);
        self
    }

    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }
}

/// Resolved voice audio clip + presentation-only [`LipFlapEnvelope`].
#[derive(Clone, Debug)]
pub struct VoiceClip {
    pub sound: Sound,
    pub envelope: LipFlapEnvelope,
    pub gain_db: f32,
    pub source: VoiceSourceKind,
    pub provider_id: String,
}

impl VoiceClip {
    pub fn linear_gain(&self) -> f32 {
        dsp::db_to_gain(self.gain_db as f64) as f32
    }
}

/// Modular zero-dep extension trait for resolving spoken lines into audio + lip-flap envelopes.
/// Returning `Ok(None)` cleanly signals captions-only or fall-through to the next provider.
pub trait VoiceProvider: Send + Sync {
    fn name(&self) -> &str;
    fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>>;
}

/// Resolves spoken lines from installed `specula.voice_pack.v1` manifests using BCP 47 locale
/// fallback, decoding `.ogg` / `.wav` cleanly and extracting a [`LipFlapEnvelope`] from the PCM.
pub struct VoicePackProvider {
    assets: Arc<dyn AudioAssets>,
    packs: Vec<(String, VoicePackManifest)>,
}

impl VoicePackProvider {
    pub fn new(assets: Arc<dyn AudioAssets>) -> VoicePackProvider {
        VoicePackProvider { assets, packs: Vec::new() }
    }

    pub fn add_pack(&mut self, prefix: impl Into<String>, manifest: VoicePackManifest) {
        self.packs.push((prefix.into(), manifest));
    }

    pub fn add_pack_json(&mut self, prefix: impl Into<String>, json: &str) -> Result<()> {
        let manifest = VoicePackManifest::parse(json)?;
        self.add_pack(prefix, manifest);
        Ok(())
    }

    pub fn packs(&self) -> &[(String, VoicePackManifest)] {
        &self.packs
    }
}

impl VoiceProvider for VoicePackProvider {
    fn name(&self) -> &str {
        "voice_pack"
    }

    fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>> {
        for want_locale in locale_fallback_chain(&req.locale) {
            for (prefix, pack) in &self.packs {
                if !pack.locale.eq_ignore_ascii_case(want_locale) {
                    continue;
                }
                let Some(line) = pack.lines.get(&req.line_id) else {
                    continue;
                };
                let rel = join_rel(prefix, &line.file);
                if !is_safe_rel_path(&rel, &[".ogg", ".wav"]) {
                    return Err(AudioError::at(ErrorCode::OutOfRange, &rel, "voice pack resolved an unsafe relative audio path"));
                }
                let Some(bytes) = self.assets.load_bytes(&rel)? else {
                    continue;
                };
                if bytes.len() > MAX_BINARY_ASSET_BYTES {
                    return Err(AudioError::at(ErrorCode::Limit, &rel, format!("voice audio `{rel}` exceeds {MAX_BINARY_ASSET_BYTES} byte cap"))
                        .with_numbers(bytes.len() as f64, MAX_BINARY_ASSET_BYTES as f64));
                }
                let sound = pack::decode_voice_bytes(&req.line_id, &rel, &bytes, line.trim_start_s, line.trim_end_s)?;
                let envelope = LipFlapEnvelope::from_pcm(sound.samples(), sound.rate(), sound.channels());
                return Ok(Some(VoiceClip {
                    sound,
                    envelope,
                    gain_db: effective_voice_gain_db(pack.gain_db, line.gain_db),
                    source: VoiceSourceKind::VoicePack,
                    provider_id: pack.id.clone(),
                }));
            }
        }
        Ok(None)
    }
}

/// Renders deterministic zero-dep formant/prosody babble from speaker profiles and line manner.
#[derive(Clone, Debug, Default)]
pub struct BabbleProvider {
    speakers: BTreeMap<String, BabbleProfile>,
    default_profile: Option<BabbleProfile>,
    options: BabbleOptions,
}

impl BabbleProvider {
    pub fn new() -> BabbleProvider {
        BabbleProvider::default()
    }

    pub fn with_default(mut self, profile: BabbleProfile) -> Self {
        self.default_profile = Some(profile);
        self
    }

    pub fn with_options(mut self, options: BabbleOptions) -> Self {
        self.options = options;
        self
    }

    pub fn register_speaker(&mut self, speaker_id: impl Into<String>, profile: BabbleProfile) {
        self.speakers.insert(speaker_id.into(), profile);
    }
}

impl VoiceProvider for BabbleProvider {
    fn name(&self) -> &str {
        "babble"
    }

    fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>> {
        let Some(profile) = req.profile.or_else(|| self.speakers.get(&req.speaker_id).copied()).or(self.default_profile) else {
            return Ok(None);
        };
        let mut opts = self.options;
        opts.sample_rate = req.sample_rate;
        let rendered = babble::synthesize_with_options(&req.speaker_id, &req.line_id, &req.text, &profile, req.manner, opts)?;
        Ok(Some(VoiceClip {
            sound: rendered.sound,
            envelope: rendered.envelope,
            gain_db: 0.0,
            source: VoiceSourceKind::Babble,
            provider_id: "babble".to_owned(),
        }))
    }
}

/// Captions-only [`VoiceProvider`] that always returns `Ok(None)` cleanly.
#[derive(Clone, Copy, Debug, Default)]
pub struct SilentCaptionProvider;

impl VoiceProvider for SilentCaptionProvider {
    fn name(&self) -> &str {
        "silent_caption"
    }

    fn resolve(&self, _req: &VoiceRequest) -> Result<Option<VoiceClip>> {
        Ok(None)
    }
}

/// Ordered fallback chain (e.g. `VoicePackProvider -> BabbleProvider -> SilentCaptionProvider`),
/// allowing downstream studios to insert custom third-party [`VoiceProvider`] implementations at
/// any priority position.
#[derive(Default)]
pub struct ChainedVoiceProvider {
    providers: Vec<Box<dyn VoiceProvider>>,
}

impl ChainedVoiceProvider {
    pub fn new(providers: Vec<Box<dyn VoiceProvider>>) -> ChainedVoiceProvider {
        ChainedVoiceProvider { providers }
    }

    pub fn push(&mut self, provider: Box<dyn VoiceProvider>) {
        self.providers.push(provider);
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }
}

impl VoiceProvider for ChainedVoiceProvider {
    fn name(&self) -> &str {
        "chained"
    }

    fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>> {
        for p in &self.providers {
            if let Some(clip) = p.resolve(req)? {
                return Ok(Some(clip));
            }
        }
        Ok(None)
    }
}

/// Modular zero-dep extension trait for opening a [`MusicCue`] as a streaming audio source.
/// (`StreamSource` itself requires `Send`, so `Box<dyn StreamSource>` plugs directly into
/// [`crate::Audio::play_stream`] and [`crate::Audio::crossfade`].)
pub trait MusicSetProvider: Send + Sync {
    fn name(&self) -> &str;
    fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>>;
}

/// Opens procedural pattern music pieces (`music/*.json`) via [`MusicSource`].
pub struct PatternMusicProvider {
    assets: Arc<dyn AudioAssets>,
}

impl PatternMusicProvider {
    pub fn new(assets: Arc<dyn AudioAssets>) -> PatternMusicProvider {
        PatternMusicProvider { assets }
    }
}

impl MusicSetProvider for PatternMusicProvider {
    fn name(&self) -> &str {
        "pattern_music"
    }

    fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>> {
        if !is_safe_rel_path(&cue.source, &[".json"]) {
            return Err(AudioError::at(ErrorCode::Unsupported, &cue.source, "PatternMusicProvider only opens safe relative .json pattern pieces"));
        }
        let bytes = self
            .assets
            .load_bytes(&cue.source)?
            .ok_or_else(|| AudioError::at(ErrorCode::NotFound, &cue.source, format!("music pattern piece `{}` not found", cue.source)))?;
        if bytes.len() > MAX_JSON_ASSET_BYTES {
            return Err(AudioError::at(ErrorCode::Limit, &cue.source, format!("music pattern piece `{}` exceeds {MAX_JSON_ASSET_BYTES} byte cap", cue.source))
                .with_numbers(bytes.len() as f64, MAX_JSON_ASSET_BYTES as f64));
        }
        let text = std::str::from_utf8(&bytes).map_err(|e| AudioError::at(ErrorCode::Json, &cue.source, format!("music piece is not valid UTF-8: {e}")))?;
        let piece = Music::parse(text)?;
        let rendered = Arc::new(music::render(&piece)?);
        Ok(Box::new(MusicSource::new(rendered, cue.looping)))
    }
}

/// Opens Ogg Vorbis tracks (`*.ogg`) via [`VorbisSource`].
pub struct VorbisPackProvider {
    assets: Arc<dyn AudioAssets>,
}

impl VorbisPackProvider {
    pub fn new(assets: Arc<dyn AudioAssets>) -> VorbisPackProvider {
        VorbisPackProvider { assets }
    }
}

impl MusicSetProvider for VorbisPackProvider {
    fn name(&self) -> &str {
        "vorbis_pack"
    }

    fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>> {
        if !is_safe_rel_path(&cue.source, &[".ogg"]) {
            return Err(AudioError::at(ErrorCode::Unsupported, &cue.source, "VorbisPackProvider only opens safe relative .ogg streams"));
        }
        let bytes = self
            .assets
            .load_bytes(&cue.source)?
            .ok_or_else(|| AudioError::at(ErrorCode::NotFound, &cue.source, format!("Ogg Vorbis track `{}` not found", cue.source)))?;
        if bytes.len() > MAX_BINARY_ASSET_BYTES {
            return Err(AudioError::at(ErrorCode::Limit, &cue.source, format!("Ogg Vorbis track `{}` exceeds {MAX_BINARY_ASSET_BYTES} byte cap", cue.source))
                .with_numbers(bytes.len() as f64, MAX_BINARY_ASSET_BYTES as f64));
        }
        let src = VorbisSource::new(&cue.mood, bytes)?;
        Ok(Box::new(src))
    }
}

/// Dispatches music cues by file extension: `.json` -> [`PatternMusicProvider`],
/// `.ogg` -> [`VorbisPackProvider`].
pub struct DefaultMusicSetProvider {
    pattern: PatternMusicProvider,
    vorbis: VorbisPackProvider,
}

impl DefaultMusicSetProvider {
    pub fn new(assets: Arc<dyn AudioAssets>) -> DefaultMusicSetProvider {
        DefaultMusicSetProvider {
            pattern: PatternMusicProvider::new(Arc::clone(&assets)),
            vorbis: VorbisPackProvider::new(assets),
        }
    }
}

impl MusicSetProvider for DefaultMusicSetProvider {
    fn name(&self) -> &str {
        "default_music_set"
    }

    fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>> {
        let lower = cue.source.to_ascii_lowercase();
        if lower.ends_with(".json") {
            self.pattern.open_cue(cue)
        } else if lower.ends_with(".ogg") {
            self.vorbis.open_cue(cue)
        } else {
            Err(AudioError::at(ErrorCode::Unsupported, &cue.source, "unsupported music cue extension (expected .json or .ogg)"))
        }
    }
}

fn join_rel(prefix: &str, rel: &str) -> String {
    let p = prefix.strip_suffix('/').unwrap_or(prefix);
    if p.is_empty() {
        rel.to_owned()
    } else {
        format!("{p}/{rel}")
    }
}
