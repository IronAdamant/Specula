//! The engine's audio service: one output device for the engine and its hosted game, and the
//! record of what played that the `audio_*` tools read (docs/design/AUDIO.md).
//!
//! The engine owns the device (`--audio device|null|off`; headless engines default to off, so
//! headless runs stay silent). A hosted game gets the service in [`crate::game::Game::use_audio`]
//! and plays through it, naming itself; agents read what played, how loud each bus is and the
//! streams' health from any thread. Nothing here touches the world or the simulation: sound
//! follows the game, never the other way round, so replays and `world_hash` don't depend on it.
//!
//! Every method takes `&self` and is cheap (a command pushed to the audio thread, a short lock on
//! the play log): call them from the engine thread or a caller thread alike.

use specula_audio::babble::{BabbleProfile, BabbleTimbre, LipFlapEnvelope};
use specula_audio::meter::{self, TRACKS};
use specula_audio::music_set::{MusicCue, MusicSet, MAX_CROSSFADE_S};
use specula_audio::providers::{
    AudioAssets, BabbleProvider, ChainedVoiceProvider, DefaultMusicSetProvider, MusicSetProvider, SilentCaptionProvider, VoicePackManifest, VoicePackProvider, VoiceProvider, VoiceRequest,
    VoiceSourceKind,
};
use specula_audio::starter_music::{starter_set, STARTER_SET_IDS};
use specula_audio::{Audio, AudioConfig, AudioError, Backend, Bus, DuckRule, ErrorCode, Listener, PlayParams, Sound, StreamHandle, StreamParams, StreamSource, VoiceId};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// Plays remembered for `audio_played` (oldest dropped first, and counted).
pub const MAX_RECORDS: usize = 4096;
/// Distinct sound names interned for the log (more are logged as `other`).
const MAX_NAMES: usize = 512;
/// Streams remembered (finished ones are dropped first).
const MAX_STREAM_RECORDS: usize = 32;

/// How the engine opens audio (`--audio`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The default output device (the null backend when there is none).
    Device,
    /// Mix in real time and discard the output: meters and logs without a device.
    Null,
    /// No audio at all (the headless default).
    Off,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "device" => Some(Mode::Device),
            "null" => Some(Mode::Null),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Device => "device",
            Mode::Null => "null",
            Mode::Off => "off",
        }
    }
}

/// One play, as `audio_played` reports it.
#[derive(Clone, Debug)]
pub struct PlayRecord {
    pub seq: u64,
    /// The audio clock when it started (seconds of audio mixed).
    pub at_s: f64,
    pub voice: u64,
    pub name: Arc<str>,
    pub bus: Bus,
    pub gain: f32,
    pub position: Option<[f32; 3]>,
    pub by: Arc<str>,
    pub stream: bool,
    pub looping: bool,
    pub duration_s: Option<f64>,
}

impl PlayRecord {
    fn to_json(&self, now: f64) -> Json {
        let r3 = |v: f64| Json::from((v * 1000.0).round() / 1000.0);
        let mut j = vec![
            ("ago_s", r3(now - self.at_s)),
            ("at_s", r3(self.at_s)),
            ("name", Json::from(&*self.name)),
            ("bus", Json::from(self.bus.name())),
            ("gain", Json::from((self.gain as f64 * 1000.0).round() / 1000.0)),
            ("by", Json::from(&*self.by)),
            ("voice", Json::from(self.voice)),
            ("kind", Json::from(if self.stream { "stream" } else { "sound" })),
        ];
        if let Some(p) = self.position {
            j.push(("position", Json::arr(p.iter().map(|&v| Json::from((v as f64 * 100.0).round() / 100.0)))));
        }
        if self.looping {
            j.push(("looping", Json::Bool(true)));
        }
        if let Some(d) = self.duration_s {
            j.push(("duration_s", r3(d)));
        }
        Json::obj(j)
    }
}

/// What [`AudioService::record`] logs about one play.
struct Played<'a> {
    name: &'a str,
    by: &'a str,
    bus: Bus,
    gain: f32,
    position: Option<[f32; 3]>,
    stream: bool,
    looping: bool,
    duration_s: Option<f64>,
}

impl<'a> Played<'a> {
    fn stream(name: &'a str, by: &'a str, p: &StreamParams, total_s: Option<f64>) -> Played<'a> {
        Played { name, by, bus: p.bus, gain: p.gain, position: None, stream: true, looping: p.looping, duration_s: if p.looping { None } else { total_s } }
    }
}

#[derive(Default)]
struct Log {
    records: VecDeque<PlayRecord>,
    seq: u64,
    dropped: u64,
    names: BTreeMap<String, Arc<str>>,
}

impl Log {
    fn intern(&mut self, name: &str) -> Arc<str> {
        if let Some(n) = self.names.get(name) {
            return Arc::clone(n);
        }
        if self.names.len() >= MAX_NAMES {
            return Arc::from("other");
        }
        let n: Arc<str> = Arc::from(name);
        self.names.insert(name.to_owned(), Arc::clone(&n));
        n
    }
}

struct StreamRecord {
    voice: VoiceId,
    handle: StreamHandle,
    by: Arc<str>,
    bus: Bus,
    started_s: f64,
}

/// Bus volumes and duck rules as last set, and by whom.
struct Settings {
    gains: [(f32, Arc<str>); specula_audio::mixer::BUS_COUNT],
    ducks: [Option<(DuckRule, Arc<str>)>; specula_audio::mixer::MAX_DUCKS],
}

/// Output sample rate used by lazy presentation streams fed into the audio worker.
const LAZY_STREAM_RATE: u32 = 48_000;
/// Maximum per-speaker lip-flap envelopes kept in memory at once.
const MAX_LIP_FLAP_SPEAKERS: usize = 32;

/// Cheaply indexed lookup of which speakers/lines have any voice backing (computed at most once
/// per project file revision so captions-only speakers never start silent streams).
#[derive(Default)]
struct VoiceIndex {
    pack_lines: BTreeSet<String>,
    speaker_profiles: BTreeMap<String, BabbleProfile>,
    #[cfg(test)]
    built_on_thread: Option<std::thread::ThreadId>,
}

/// Read-only snapshot of project audio, story, music-set and voice-pack files mirrored from the
/// project store (asset-relative paths such as `"music_sets/default.json"`, `"story/main.json"`,
/// `"voices/en_studio/pack.json"`, `"voices/en_studio/s1.ogg"`).
#[derive(Default)]
pub struct ProjectAudioSnapshot {
    pub revision: u64,
    pub texts: BTreeMap<String, Arc<str>>,
    pub blobs: BTreeMap<String, crate::blobs::BlobId>,
    /// Optional in-memory binary bytes (used by unit tests without an on-disk `ContentStore`).
    pub raw_bytes: BTreeMap<String, Arc<[u8]>>,
    pub content: Option<Arc<crate::blobs::ContentStore>>,
    pub asset_source: Option<Arc<dyn crate::pack_source::AssetSource>>,
    voice_index: Arc<OnceLock<VoiceIndex>>,
}

impl Clone for ProjectAudioSnapshot {
    fn clone(&self) -> Self {
        ProjectAudioSnapshot {
            revision: self.revision,
            texts: self.texts.clone(),
            blobs: self.blobs.clone(),
            raw_bytes: self.raw_bytes.clone(),
            content: self.content.clone(),
            asset_source: self.asset_source.clone(),
            voice_index: Arc::clone(&self.voice_index),
        }
    }
}

impl ProjectAudioSnapshot {
    /// Builds a read-only project audio snapshot from asset-relative maps (used by caller-thread
    /// tools and tests).
    pub fn new(
        revision: u64,
        texts: BTreeMap<String, Arc<str>>,
        blobs: BTreeMap<String, crate::blobs::BlobId>,
        content: Option<Arc<crate::blobs::ContentStore>>,
    ) -> ProjectAudioSnapshot {
        ProjectAudioSnapshot { revision, texts, blobs, raw_bytes: BTreeMap::new(), content, asset_source: None, voice_index: Arc::new(OnceLock::new()) }
    }

    /// Builds a snapshot from `(path, FileKind, text)` tuples returned by `ProjectCall::Snapshot`.
    pub fn from_entries(entries: &[(String, crate::project::FileKind, Arc<str>)], content: Option<Arc<crate::blobs::ContentStore>>) -> ProjectAudioSnapshot {
        use crate::project::FileKind;
        let mut texts = BTreeMap::new();
        let mut blobs = BTreeMap::new();
        for (path, kind, text) in entries {
            let Some(rel) = path.strip_prefix("assets/") else { continue };
            match kind {
                FileKind::MusicSet | FileKind::Music | FileKind::Story | FileKind::VoicePack => {
                    texts.insert(rel.to_owned(), Arc::clone(text));
                }
                FileKind::Ogg | FileKind::Wav => {
                    if let Some((id, _)) = crate::blobs::parse_pointer(text) {
                        blobs.insert(rel.to_owned(), id);
                    }
                }
                _ => {}
            }
        }
        ProjectAudioSnapshot::new(0, texts, blobs, content)
    }

    fn voice_index(&self) -> &VoiceIndex {
        self.voice_index.get_or_init(|| {
            let mut idx = VoiceIndex::default();
            #[cfg(test)]
            {
                idx.built_on_thread = Some(std::thread::current().id());
            }
            for (rel, text) in &self.texts {
                if let Some(dir) = rel.strip_prefix("voices/").and_then(|r| r.strip_suffix("/pack.json")).filter(|d| !d.contains('/')) {
                    if let Ok(manifest) = VoicePackManifest::parse(text) {
                        if manifest.id == dir {
                            for key in manifest.lines.keys() {
                                idx.pack_lines.insert(key.clone());
                            }
                        }
                    }
                } else if rel.starts_with("story/") && rel.ends_with(".json") {
                    if let Ok(story) = specula_fabula::Story::parse(rel, text) {
                        for (speaker_id, sp) in &story.speakers {
                            if let Some(profile) = sp.voice.as_deref().and_then(resolve_babble_profile) {
                                idx.speaker_profiles.entry(speaker_id.clone()).or_insert(profile);
                            }
                        }
                    }
                }
            }
            idx
        })
    }

    /// True once the lazy [`VoiceIndex`] has been populated (always done off the engine thread).
    pub fn voice_index_ready(&self) -> bool {
        self.voice_index.get().is_some()
    }

    /// Cheap O(files) key check without parsing any JSON (safe on the engine thread).
    fn has_voice_or_story_texts(&self) -> bool {
        self.texts
            .keys()
            .any(|rel| (rel.starts_with("voices/") && rel.ends_with("/pack.json")) || (rel.starts_with("story/") && rel.ends_with(".json")))
    }

    /// Non-blocking engine-thread check: returns `false` immediately when `req` is provably
    /// captions-only (using any already-built worker index or empty-text check), and `true` when
    /// `req` has an explicit profile/preset OR project voice/story files need off-thread lookup.
    /// Never parses multi-MiB JSON on the calling thread.
    fn has_voice_candidate_nonblocking(&self, req: &VoiceRequest, voice_preset: Option<&str>) -> bool {
        if req.profile.is_some() || voice_preset.and_then(resolve_babble_profile).is_some() {
            return true;
        }
        if let Some(idx) = self.voice_index.get() {
            return idx.pack_lines.contains(&req.line_id) || idx.speaker_profiles.contains_key(&req.speaker_id);
        }
        self.has_voice_or_story_texts()
    }
}

impl AudioAssets for ProjectAudioSnapshot {
    fn load_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>, AudioError> {
        let rel = rel_path.strip_prefix("assets/").unwrap_or(rel_path);
        if let Some(bytes) = self.raw_bytes.get(rel) {
            return Ok(Some(bytes.to_vec()));
        }
        if let Some(text) = self.texts.get(rel) {
            return Ok(Some(text.as_bytes().to_vec()));
        }
        if let Some(blob_id) = self.blobs.get(rel) {
            if let Some(store) = &self.content {
                return store
                    .get(*blob_id)
                    .map(Some)
                    .map_err(|e| AudioError::at(ErrorCode::Os, rel, format!("could not read content blob for `{rel}`: {}", e.message)));
            }
        }
        if let Some(src) = &self.asset_source {
            return Ok(crate::pack_source::read_bytes_compat(src.as_ref(), rel));
        }
        Ok(None)
    }
}

/// Resolves a speaker voice string from `specula.story.v1` or caption metadata into a
/// [`BabbleProfile`]: accepts full presets (`"gruff_baritone"`, `"warm_alto"`, ...) as well as
/// timbre shorthands (`"gruff"`, `"warm"`, `"bright"`, `"nasal"`, `"airy"`, `"robotic"`, `"creature"`).
pub fn resolve_babble_profile(name: &str) -> Option<BabbleProfile> {
    if let Some(preset) = BabbleProfile::preset(name) {
        return Some(preset);
    }
    let timbre = BabbleTimbre::from_name(name)?;
    Some(BabbleProfile { timbre, ..BabbleProfile::default() })
}

/// Resolves a music set by id from the project's `assets/music_sets/*.json` files first, then the
/// built-in starter sets (`"fantasy_acoustic"`, `"synth_scifi"`).
pub fn resolve_music_set(set_id: &str, snapshot: &Arc<ProjectAudioSnapshot>) -> Result<(MusicSet, Arc<dyn AudioAssets>, &'static str), AudioError> {
    let direct = format!("music_sets/{set_id}.json");
    if let Some(text) = snapshot.texts.get(&direct) {
        let set = MusicSet::parse(text)?;
        let assets: Arc<dyn AudioAssets> = snapshot.clone();
        return Ok((set, assets, "project"));
    }
    for (rel, text) in &snapshot.texts {
        if rel.starts_with("music_sets/") && rel.ends_with(".json") {
            if let Ok(set) = MusicSet::parse(text) {
                if set.id == set_id {
                    let assets: Arc<dyn AudioAssets> = snapshot.clone();
                    return Ok((set, assets, "project"));
                }
            }
        }
    }
    if let Some(starter) = starter_set(set_id) {
        let set = starter.parse()?;
        let assets: Arc<dyn AudioAssets> = Arc::new(starter.assets());
        return Ok((set, assets, "starter"));
    }
    Err(AudioError::at(
        ErrorCode::NotFound,
        "set",
        format!("music set '{set_id}' not found in assets/music_sets/ or built-in starters ({})", STARTER_SET_IDS.join(", ")),
    ))
}

/// Active presentation-only lip-flap envelope for a speaking character (read by Part 5 facial rigs
/// without ever touching simulation state or `world_hash`).
#[derive(Clone, Debug)]
pub struct ActiveLipFlap {
    pub speaker_id: String,
    pub line_id: String,
    pub source: &'static str,
    pub provider_id: String,
    pub started_s: f64,
    pub envelope: LipFlapEnvelope,
}

struct PendingDucks {
    by: String,
    slots: Vec<(usize, Option<DuckRule>)>,
}

#[derive(Default)]
struct MusicDirector {
    generation: u64,
    active_set: Option<String>,
    source: Option<&'static str>,
    active_mood: Option<String>,
    voice: Option<VoiceId>,
    handle: Option<StreamHandle>,
    manifest: Option<MusicSet>,
    ducks_applied: usize,
    pending_ducks: Option<PendingDucks>,
    shell_owned: bool,
    last_shell_want: Option<(Option<String>, String)>,
    last_error: Option<String>,
}

#[derive(Default)]
struct VoiceDirector {
    generation: u64,
    active_voice: Option<VoiceId>,
    envelopes: BTreeMap<String, ActiveLipFlap>,
    latest: Option<ActiveLipFlap>,
}

impl VoiceDirector {
    fn record_envelope(&mut self, entry: ActiveLipFlap) {
        if self.envelopes.len() >= MAX_LIP_FLAP_SPEAKERS && !self.envelopes.contains_key(&entry.speaker_id) {
            if let Some(oldest) = self.envelopes.iter().min_by(|a, b| a.1.started_s.total_cmp(&b.1.started_s)).map(|(k, _)| k.clone()) {
                self.envelopes.remove(&oldest);
            }
        }
        if !entry.speaker_id.is_empty() {
            self.envelopes.insert(entry.speaker_id.clone(), entry.clone());
        }
        self.latest = Some(entry);
    }
}

/// Wraps a [`StreamSource`] under a stable log name (`"music_set:<set>:<mood>"`).
struct NamedStream {
    name: String,
    inner: Box<dyn StreamSource>,
}

impl StreamSource for NamedStream {
    fn name(&self) -> &str {
        &self.name
    }
    fn rate(&self) -> u32 {
        self.inner.rate()
    }
    fn channels(&self) -> usize {
        self.inner.channels()
    }
    fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
        self.inner.read(out)
    }
    fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
        self.inner.seek(frame)
    }
    fn total_frames(&self) -> Option<u64> {
        self.inner.total_frames()
    }
    fn loop_points(&self) -> Option<(u64, u64)> {
        self.inner.loop_points()
    }
}

enum LazyMusicTarget {
    Resolved {
        cue: MusicCue,
        assets: Arc<dyn AudioAssets>,
    },
    Deferred {
        set_id: String,
        wanted_mood: Option<String>,
        by: String,
        snapshot: Arc<ProjectAudioSnapshot>,
        generation: u64,
        music_state: Arc<Mutex<MusicDirector>>,
    },
}

/// Off-engine-thread music cue stream: defers `MusicSet::parse`, pattern rendering, and Vorbis
/// opening to the first `read()` on `specula-audio-worker`, routing through any registered custom
/// [`MusicSetProvider`] and presenting fixed 48 kHz stereo to the stream ring.
struct LazyMusicStream {
    name: String,
    target: LazyMusicTarget,
    custom_provider: Option<Arc<dyn MusicSetProvider>>,
    inner: Option<Box<dyn StreamSource>>,
    cue_gain: f32,
    looping: bool,
    loop_start: u64,
    loop_end: Option<u64>,
    src_frame: u64,
    failed: bool,
    scratch: Vec<f32>,
    in_buf: Vec<f32>,
    in_pos: f64,
    in_eof: bool,
}

impl LazyMusicStream {
    #[allow(dead_code)]
    fn resolved(name: String, cue: MusicCue, assets: Arc<dyn AudioAssets>, custom_provider: Option<Arc<dyn MusicSetProvider>>) -> LazyMusicStream {
        let looping = cue.looping;
        let loop_start = cue.loop_start_frame.unwrap_or(0);
        let loop_end = cue.loop_end_frame.filter(|&e| e > loop_start);
        LazyMusicStream {
            name,
            target: LazyMusicTarget::Resolved { cue, assets },
            custom_provider,
            inner: None,
            cue_gain: 1.0,
            looping,
            loop_start,
            loop_end,
            src_frame: 0,
            failed: false,
            scratch: Vec::new(),
            in_buf: Vec::new(),
            in_pos: 0.0,
            in_eof: false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn deferred(
        name: String,
        set_id: String,
        wanted_mood: Option<String>,
        by: String,
        snapshot: Arc<ProjectAudioSnapshot>,
        custom_provider: Option<Arc<dyn MusicSetProvider>>,
        generation: u64,
        music_state: Arc<Mutex<MusicDirector>>,
    ) -> LazyMusicStream {
        LazyMusicStream {
            name,
            target: LazyMusicTarget::Deferred { set_id, wanted_mood, by, snapshot, generation, music_state },
            custom_provider,
            inner: None,
            cue_gain: 1.0,
            looping: false,
            loop_start: 0,
            loop_end: None,
            src_frame: 0,
            failed: false,
            scratch: Vec::new(),
            in_buf: Vec::new(),
            in_pos: 0.0,
            in_eof: false,
        }
    }

    fn ensure_open(&mut self) -> Result<(), AudioError> {
        if self.failed || self.inner.is_some() {
            return Ok(());
        }
        let mut explicit_loop_points = false;
        let opened = match &self.target {
            LazyMusicTarget::Resolved { cue, assets } => {
                explicit_loop_points = cue.loop_start_frame.is_some() || cue.loop_end_frame.is_some();
                match &self.custom_provider {
                    Some(p) => p.open_cue(cue),
                    None => DefaultMusicSetProvider::new(Arc::clone(assets)).open_cue(cue),
                }
            }
            LazyMusicTarget::Deferred { set_id, wanted_mood, by, snapshot, generation, music_state } => {
                match resolve_music_set(set_id, snapshot) {
                    Err(e) => {
                        let mut m = lock(music_state);
                        if m.generation == *generation {
                            m.last_error = Some(e.to_string());
                        }
                        Err(e)
                    }
                    Ok((set, assets, src_kind)) => {
                        let chosen_mood = wanted_mood
                            .as_deref()
                            .filter(|mood| set.cue(mood).is_some())
                            .unwrap_or(&set.default_mood)
                            .to_owned();
                        let Some(cue) = set.cue(&chosen_mood).cloned() else {
                            let e = AudioError::at(ErrorCode::UnknownName, "mood", format!("mood '{chosen_mood}' is not in music set '{}'", set.id));
                            let mut m = lock(music_state);
                            if m.generation == *generation {
                                m.last_error = Some(e.to_string());
                            }
                            self.failed = true;
                            return Err(e);
                        };
                        self.cue_gain = specula_audio::dsp::db_to_gain(f64::from(cue.gain_db)) as f32;
                        self.looping = cue.looping;
                        self.loop_start = cue.loop_start_frame.unwrap_or(0);
                        self.loop_end = cue.loop_end_frame.filter(|&e| e > self.loop_start);
                        explicit_loop_points = cue.loop_start_frame.is_some() || cue.loop_end_frame.is_some();
                        let src_res = match &self.custom_provider {
                            Some(p) => p.open_cue(&cue),
                            None => DefaultMusicSetProvider::new(assets).open_cue(&cue),
                        };
                        let duck_slots = set.duck_slots().to_vec();
                        let ducks_applied = set.ducks.len();
                        let mut m = lock(music_state);
                        if m.generation == *generation {
                            m.active_set = Some(set.id.clone());
                            m.source = Some(src_kind);
                            m.active_mood = Some(chosen_mood);
                            m.manifest = Some(set);
                            m.ducks_applied = ducks_applied;
                            m.pending_ducks = src_res.is_ok().then(|| PendingDucks { by: by.clone(), slots: duck_slots });
                            m.last_error = src_res.as_ref().err().map(ToString::to_string);
                        }
                        src_res
                    }
                }
            }
        };
        match opened {
            Ok(src) => {
                if self.looping && !explicit_loop_points {
                    if let Some((s, e)) = src.loop_points() {
                        if e > s {
                            self.loop_start = s;
                            self.loop_end = Some(e);
                        }
                    }
                }
                self.src_frame = 0;
                self.inner = Some(src);
                Ok(())
            }
            Err(e) => {
                self.failed = true;
                Err(e)
            }
        }
    }

    fn read_inner(
        src: &mut dyn StreamSource,
        buf: &mut [f32],
        ch: usize,
        looping: bool,
        loop_start: u64,
        loop_end: Option<u64>,
        src_frame: &mut u64,
    ) -> Result<usize, AudioError> {
        let ch = ch.max(1);
        let want = buf.len() / ch;
        if want == 0 {
            return Ok(0);
        }
        if looping {
            if let Some(end) = loop_end.filter(|&e| e > loop_start) {
                if *src_frame >= end {
                    src.seek(loop_start)?;
                    *src_frame = loop_start;
                }
                let avail = (end - *src_frame) as usize;
                let take = want.min(avail);
                let n = src.read(&mut buf[..take * ch])?.min(take);
                if n > 0 {
                    *src_frame += n as u64;
                    return Ok(n);
                }
                src.seek(loop_start)?;
                *src_frame = loop_start;
                let retry_take = want.min((end - loop_start) as usize);
                let n2 = src.read(&mut buf[..retry_take * ch])?.min(retry_take);
                *src_frame += n2 as u64;
                return Ok(n2);
            }
            let n = src.read(&mut buf[..want * ch])?.min(want);
            if n > 0 {
                *src_frame += n as u64;
                return Ok(n);
            }
            src.seek(loop_start)?;
            *src_frame = loop_start;
            let n2 = src.read(&mut buf[..want * ch])?.min(want);
            *src_frame += n2 as u64;
            return Ok(n2);
        }
        let n = src.read(&mut buf[..want * ch])?.min(want);
        *src_frame += n as u64;
        Ok(n)
    }

    fn apply_gain(&self, samples: &mut [f32]) {
        if (self.cue_gain - 1.0).abs() > 1e-6 {
            for s in samples {
                *s *= self.cue_gain;
            }
        }
    }
}

impl StreamSource for LazyMusicStream {
    fn name(&self) -> &str {
        &self.name
    }
    fn rate(&self) -> u32 {
        LAZY_STREAM_RATE
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
        let want = out.len() / 2;
        if want == 0 {
            return Ok(0);
        }
        self.ensure_open()?;
        let looping = self.looping;
        let loop_start = self.loop_start;
        let loop_end = self.loop_end;
        let Some(src) = self.inner.as_mut() else {
            return Ok(0);
        };
        let src_rate = src.rate();
        let src_ch = src.channels();
        if src_rate == LAZY_STREAM_RATE {
            if src_ch == 2 {
                let n = Self::read_inner(src.as_mut(), out, 2, looping, loop_start, loop_end, &mut self.src_frame)?;
                self.apply_gain(&mut out[..n.min(want) * 2]);
                return Ok(n.min(want));
            }
            self.scratch.resize(want, 0.0);
            let n = Self::read_inner(src.as_mut(), &mut self.scratch[..want], 1, looping, loop_start, loop_end, &mut self.src_frame)?.min(want);
            for (dst, &s) in out.as_chunks_mut::<2>().0.iter_mut().zip(&self.scratch[..n]) {
                *dst = [s, s];
            }
            self.apply_gain(&mut out[..n * 2]);
            return Ok(n);
        }
        // Linear resampling fallback when a music .ogg differs from 48 kHz.
        let step = f64::from(src_rate) / f64::from(LAZY_STREAM_RATE);
        let mut written = 0usize;
        while written < want {
            let i0 = self.in_pos as usize;
            let have_frames = self.in_buf.len() / 2;
            if i0 + 1 >= have_frames {
                if self.in_eof {
                    break;
                }
                let drop = i0.min(have_frames);
                if drop > 0 {
                    self.in_buf.drain(..drop * 2);
                    self.in_pos -= drop as f64;
                }
                let chunk = 1024usize;
                self.scratch.resize(chunk * src_ch, 0.0);
                let n = Self::read_inner(src.as_mut(), &mut self.scratch[..chunk * src_ch], src_ch, looping, loop_start, loop_end, &mut self.src_frame)?.min(chunk);
                if n == 0 {
                    self.in_eof = true;
                    continue;
                }
                if src_ch == 2 {
                    self.in_buf.extend_from_slice(&self.scratch[..n * 2]);
                } else {
                    for &s in &self.scratch[..n] {
                        self.in_buf.push(s);
                        self.in_buf.push(s);
                    }
                }
                continue;
            }
            let frac = (self.in_pos - i0 as f64) as f32;
            let l0 = self.in_buf[i0 * 2];
            let r0 = self.in_buf[i0 * 2 + 1];
            let l1 = self.in_buf[(i0 + 1) * 2];
            let r1 = self.in_buf[(i0 + 1) * 2 + 1];
            out[written * 2] = l0 + (l1 - l0) * frac;
            out[written * 2 + 1] = r0 + (r1 - r0) * frac;
            self.in_pos += step;
            written += 1;
        }
        self.apply_gain(&mut out[..written * 2]);
        Ok(written)
    }
    fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
        self.in_buf.clear();
        self.in_pos = 0.0;
        self.in_eof = false;
        if let Some(src) = self.inner.as_mut() {
            let scaled = if src.rate() == LAZY_STREAM_RATE {
                frame
            } else {
                ((frame as f64) * f64::from(src.rate()) / f64::from(LAZY_STREAM_RATE)) as u64
            };
            src.seek(scaled)?;
            self.src_frame = scaled;
        }
        Ok(())
    }
    fn total_frames(&self) -> Option<u64> {
        None
    }
}

/// Off-engine-thread voice playback stream: checks any registered custom [`VoiceProvider`] first,
/// then falls back to `VoicePackProvider -> BabbleProvider -> SilentCaptionProvider` on
/// `specula-audio-worker`, publishes the presentation-only [`LipFlapEnvelope`] to
/// [`VoiceDirector`], and streams mono 48 kHz PCM onto `Bus::Voice`.
struct LazyVoiceStream {
    name: String,
    req: VoiceRequest,
    voice_preset: Option<String>,
    snapshot: Arc<ProjectAudioSnapshot>,
    custom_provider: Option<Arc<dyn VoiceProvider>>,
    voice_state: Arc<Mutex<VoiceDirector>>,
    generation: u64,
    started_s: f64,
    pcm: Vec<f32>,
    pos: usize,
    resolved: bool,
}

impl LazyVoiceStream {
    fn resolve_on_worker(&mut self) -> Result<(), AudioError> {
        self.resolved = true;
        if lock(&self.voice_state).generation != self.generation {
            return Ok(());
        }
        let mut req = self.req.clone();
        if req.profile.is_none() {
            if let Some(p) = self.voice_preset.as_deref().and_then(resolve_babble_profile) {
                req.profile = Some(p);
            }
        }
        let custom_clip = match &self.custom_provider {
            Some(p) => p.resolve(&req)?,
            None => None,
        };
        let clip = match custom_clip {
            Some(clip) => Some(clip),
            None => {
                let assets: Arc<dyn AudioAssets> = self.snapshot.clone();
                let mut pack_provider = VoicePackProvider::new(assets);
                for (rel, text) in &self.snapshot.texts {
                    if let Some(prefix) = rel.strip_suffix("/pack.json").filter(|p| p.starts_with("voices/")) {
                        let dir = prefix.strip_prefix("voices/").unwrap_or("");
                        if !dir.contains('/') {
                            if let Ok(manifest) = VoicePackManifest::parse(text) {
                                if manifest.id == dir {
                                    pack_provider.add_pack(prefix, manifest);
                                }
                            }
                        }
                    }
                }
                let mut babble_provider = BabbleProvider::new();
                for (speaker_id, profile) in &self.snapshot.voice_index().speaker_profiles {
                    babble_provider.register_speaker(speaker_id.clone(), *profile);
                }
                let chain = ChainedVoiceProvider::new(vec![Box::new(pack_provider), Box::new(babble_provider), Box::new(SilentCaptionProvider)]);
                chain.resolve(&req)?
            }
        };
        let Some(clip) = clip else {
            return Ok(());
        };
        let source_name = match clip.source {
            VoiceSourceKind::VoicePack => "voice_pack",
            VoiceSourceKind::Babble => "babble",
            VoiceSourceKind::External => "external",
        };
        {
            let mut v = lock(&self.voice_state);
            if v.generation != self.generation {
                // Preempted by a newer caption or `stop_voice` while resolving off-thread (`R2-M4`).
                return Ok(());
            }
            v.record_envelope(ActiveLipFlap {
                speaker_id: req.speaker_id.clone(),
                line_id: req.line_id.clone(),
                source: source_name,
                provider_id: clip.provider_id.clone(),
                started_s: self.started_s,
                envelope: clip.envelope.clone(),
            });
        }
        let gain = clip.linear_gain();
        let ch = clip.sound.channels().max(1) as usize;
        let src_rate = clip.sound.rate().max(1);
        let samples = clip.sound.samples();
        let frames = samples.len() / ch;
        let mut mono = Vec::with_capacity(frames);
        for frame in samples.chunks_exact(ch) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push((sum / ch as f32) * gain);
        }
        if src_rate == LAZY_STREAM_RATE || mono.len() < 2 {
            self.pcm = mono;
        } else {
            let out_frames = ((mono.len() as f64) * f64::from(LAZY_STREAM_RATE) / f64::from(src_rate)) as usize;
            let mut resampled = Vec::with_capacity(out_frames);
            let step = f64::from(src_rate) / f64::from(LAZY_STREAM_RATE);
            for i in 0..out_frames {
                let p = i as f64 * step;
                let idx = (p as usize).min(mono.len() - 2);
                let frac = (p - idx as f64) as f32;
                resampled.push(mono[idx] + (mono[idx + 1] - mono[idx]) * frac);
            }
            self.pcm = resampled;
        }
        Ok(())
    }
}

impl StreamSource for LazyVoiceStream {
    fn name(&self) -> &str {
        &self.name
    }
    fn rate(&self) -> u32 {
        LAZY_STREAM_RATE
    }
    fn channels(&self) -> usize {
        1
    }
    fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
        if !self.resolved {
            self.resolve_on_worker()?;
        }
        let rem = self.pcm.len().saturating_sub(self.pos);
        let n = out.len().min(rem);
        out[..n].copy_from_slice(&self.pcm[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
    fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
        self.pos = (frame as usize).min(self.pcm.len());
        Ok(())
    }
    fn total_frames(&self) -> Option<u64> {
        None
    }
}

/// The engine's audio.
pub struct AudioService {
    audio: Option<Audio>,
    mode: Mode,
    off_reason: Option<String>,
    log: Mutex<Log>,
    streams: Mutex<Vec<StreamRecord>>,
    settings: Mutex<Settings>,
    content: Mutex<Option<Arc<crate::blobs::ContentStore>>>,
    asset_source: Mutex<Option<Arc<dyn crate::pack_source::AssetSource>>>,
    project: Mutex<Arc<ProjectAudioSnapshot>>,
    music: Arc<Mutex<MusicDirector>>,
    voice: Arc<Mutex<VoiceDirector>>,
    custom_voice_provider: Mutex<Option<Arc<dyn VoiceProvider>>>,
    custom_music_set_provider: Mutex<Option<Arc<dyn MusicSetProvider>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl AudioService {
    /// Opens audio in `mode` (a device that can't be opened falls back to the null backend;
    /// a backend that can't start at all leaves the service off, with the reason).
    pub fn start(mode: Mode) -> Arc<AudioService> {
        let backend = match mode {
            Mode::Device => Some(Backend::Auto),
            Mode::Null => Some(Backend::Null),
            Mode::Off => None,
        };
        let (audio, off_reason) = match backend {
            None => (None, Some("audio is off (--audio off; the headless default)".to_owned())),
            Some(b) => match Audio::start(AudioConfig { backend: b, ..AudioConfig::default() }) {
                Ok(a) => (Some(a), None),
                Err(e) => {
                    specula_core::trace_event!(&specula_audio::TRACE, Warn, "audio.start_failed", mode = mode.name(), error = e.to_string());
                    (None, Some(format!("audio failed to start: {e}")))
                }
            },
        };
        Arc::new(AudioService::with(audio, mode, off_reason))
    }

    /// A service over an existing [`Audio`] (tests use the manual backend).
    pub fn with(audio: Option<Audio>, mode: Mode, off_reason: Option<String>) -> AudioService {
        let none: Arc<str> = Arc::from("");
        AudioService {
            audio,
            mode,
            off_reason,
            log: Mutex::new(Log::default()),
            streams: Mutex::new(Vec::new()),
            settings: Mutex::new(Settings { gains: std::array::from_fn(|_| (1.0, Arc::clone(&none))), ducks: [None, None, None, None] }),
            content: Mutex::new(None),
            asset_source: Mutex::new(None),
            project: Mutex::new(Arc::new(ProjectAudioSnapshot::default())),
            music: Arc::new(Mutex::new(MusicDirector::default())),
            voice: Arc::new(Mutex::new(VoiceDirector::default())),
            custom_voice_provider: Mutex::new(None),
            custom_music_set_provider: Mutex::new(None),
        }
    }

    /// Registers (or clears when `None`) a custom downstream [`VoiceProvider`] consulted ahead of
    /// the built-in `VoicePackProvider -> BabbleProvider -> SilentCaptionProvider` chain.
    pub fn set_voice_provider(&self, provider: Option<Arc<dyn VoiceProvider>>) {
        *lock(&self.custom_voice_provider) = provider;
    }

    /// Registers (or clears when `None`) a custom downstream [`MusicSetProvider`] used to open
    /// music-set cues in place of [`DefaultMusicSetProvider`].
    pub fn set_music_set_provider(&self, provider: Option<Arc<dyn MusicSetProvider>>) {
        *lock(&self.custom_music_set_provider) = provider;
    }

    /// A service with no audio (`reason` says why).
    pub fn off(reason: &str) -> Arc<AudioService> {
        Arc::new(AudioService::with(None, Mode::Off, Some(reason.to_owned())))
    }

    pub fn enabled(&self) -> bool {
        self.audio.is_some()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The underlying audio (for the manual backend's `pull` and `service` in tests).
    pub fn audio(&self) -> Option<&Audio> {
        self.audio.as_ref()
    }

    /// Seconds of audio mixed: the clock plays and meters are stamped with.
    pub fn clock_s(&self) -> f64 {
        self.audio.as_ref().map_or(0.0, Audio::clock_s)
    }

    fn record(&self, voice: VoiceId, p: Played<'_>) {
        let at_s = self.clock_s();
        let mut log = lock(&self.log);
        log.seq += 1;
        let seq = log.seq;
        let name = log.intern(p.name);
        let by = log.intern(p.by);
        if log.records.len() >= MAX_RECORDS {
            log.records.pop_front();
            log.dropped += 1;
        }
        log.records.push_back(PlayRecord { seq, at_s, voice: voice.0, name, bus: p.bus, gain: p.gain, position: p.position, by, stream: p.stream, looping: p.looping, duration_s: p.duration_s });
    }

    /// Plays `sound`, recorded as played `by` (a game's or an agent's name).
    pub fn play(&self, by: &str, sound: &Sound, params: PlayParams) -> Option<VoiceId> {
        let a = self.audio.as_ref()?;
        let id = a.play(sound, params).ok()?;
        let duration = (!params.looping).then(|| sound.duration_s() / params.pitch.clamp(1.0 / 16.0, 16.0) as f64);
        self.record(id, Played { name: sound.name(), by, bus: params.bus, gain: params.gain, position: params.spatial.map(|s| s.position), stream: false, looping: params.looping, duration_s: duration });
        Some(id)
    }

    /// Streams `source` (decoded on the audio worker), recorded as played `by`.
    pub fn play_stream(&self, by: &str, source: Box<dyn StreamSource>, params: StreamParams) -> Result<(VoiceId, StreamHandle), AudioError> {
        let a = self.audio.as_ref().ok_or_else(|| self.off_error())?;
        let name = source.name().to_owned();
        let total = source.total_frames().map(|f| f as f64 / source.rate().max(1) as f64);
        let (id, h) = a.play_stream(source, params)?;
        self.remember_stream(id, &h, by, params.bus);
        self.record(id, Played::stream(&name, by, &params, total));
        Ok((id, h))
    }

    /// Fades `from` out while `source` fades in over `seconds` (see [`Audio::crossfade`]).
    pub fn crossfade(&self, by: &str, from: Option<VoiceId>, source: Box<dyn StreamSource>, params: StreamParams, seconds: f32) -> Result<(VoiceId, StreamHandle), AudioError> {
        let a = self.audio.as_ref().ok_or_else(|| self.off_error())?;
        let name = source.name().to_owned();
        let total = source.total_frames().map(|f| f as f64 / source.rate().max(1) as f64);
        let (id, h) = a.crossfade(from, source, params, seconds)?;
        self.remember_stream(id, &h, by, params.bus);
        self.record(id, Played::stream(&name, by, &params, total));
        Ok((id, h))
    }

    /// The structured error of a call made while audio is off.
    fn off_error(&self) -> AudioError {
        AudioError::new(ErrorCode::NoDevice, self.off_reason.clone().unwrap_or_else(|| "audio is off".into()))
    }

    fn remember_stream(&self, voice: VoiceId, handle: &StreamHandle, by: &str, bus: Bus) {
        let started_s = self.clock_s();
        let mut s = lock(&self.streams);
        if s.len() >= MAX_STREAM_RECORDS {
            // Forget finished streams first, then the oldest.
            match s.iter().position(|r| r.handle.status().finished) {
                Some(i) => {
                    s.remove(i);
                }
                None => {
                    s.remove(0);
                }
            }
        }
        s.push(StreamRecord { voice, handle: handle.clone(), by: Arc::from(by), bus, started_s });
    }

    pub fn stop(&self, id: VoiceId, fade_s: f32) {
        if let Some(a) = &self.audio {
            let _ = a.stop(id, fade_s);
        }
    }

    pub fn stop_all(&self, bus: Option<Bus>, fade_s: f32) {
        if let Some(a) = &self.audio {
            let _ = a.stop_all(bus, fade_s);
        }
    }

    pub fn set_gain(&self, id: VoiceId, gain: f32, fade_s: f32) {
        if let Some(a) = &self.audio {
            let _ = a.set_gain(id, gain, fade_s);
        }
    }

    pub fn set_position(&self, id: VoiceId, position: [f32; 3]) {
        if let Some(a) = &self.audio {
            let _ = a.set_position(id, position);
        }
    }

    pub fn set_listener(&self, listener: Listener) {
        if let Some(a) = &self.audio {
            let _ = a.set_listener(listener);
        }
    }

    /// Sets a bus volume (recorded with who set it).
    pub fn set_bus_gain(&self, by: &str, bus: Bus, gain: f32, fade_s: f32) -> Result<(), AudioError> {
        self.apply_settings(by, &[(bus, gain)], &[], fade_s)
    }

    /// Installs or clears duck rule `slot` (recorded with who set it).
    pub fn set_duck(&self, by: &str, slot: usize, rule: Option<DuckRule>) -> Result<(), AudioError> {
        self.apply_settings(by, &[], &[(slot, rule)], 0.0)
    }

    /// Bus gains and duck rules in one change that applies whole or not at all (rules validated
    /// and room for every command checked first), recorded with who made it only once applied.
    pub fn apply_settings(&self, by: &str, gains: &[(Bus, f32)], ducks: &[(usize, Option<DuckRule>)], fade_s: f32) -> Result<(), AudioError> {
        let gains: Vec<(Bus, f32)> = gains.iter().map(|&(b, g)| (b, if g.is_finite() { g.clamp(0.0, 4.0) } else { 1.0 })).collect();
        match &self.audio {
            Some(a) => a.apply_settings(&gains, ducks, fade_s)?,
            None => {
                for &(slot, rule) in ducks {
                    specula_audio::mixer::validate_duck(slot, rule.as_ref())?;
                }
            }
        }
        let mut s = lock(&self.settings);
        for &(bus, g) in &gains {
            s.gains[bus as usize] = (g, Arc::from(by));
        }
        for &(slot, rule) in ducks {
            s.ducks[slot] = rule.map(|r| (r, Arc::from(by)));
        }
        Ok(())
    }

    /// The bus a gain and duck rules refer to by name.
    pub fn bus(name: &str) -> Option<Bus> {
        Bus::from_name(name)
    }

    /// The plays logged after `seq` (oldest first, at most `max`) into `out`, and the cursor to
    /// pass next time (captions follow the log with it; m5-a11y). Bounded: `max` and the log's
    /// own length; a reader that fell behind skips what the log dropped.
    pub fn played_after(&self, seq: u64, max: usize, out: &mut Vec<PlayRecord>) -> u64 {
        out.clear();
        let log = lock(&self.log);
        let mut last = seq;
        // Sequence numbers only grow: find the first newer one without walking the log.
        let start = log.records.partition_point(|r| r.seq <= seq);
        for r in log.records.range(start..).take(max) {
            out.push(r.clone());
            last = r.seq;
        }
        if out.len() < max {
            last = last.max(log.seq);
        }
        last
    }

    /// `audio_played`: plays in the last `seconds`, newest first, filtered, at most `limit`.
    pub fn played_json(&self, seconds: f64, bus: Option<Bus>, by: Option<&str>, prefix: Option<&str>, limit: usize) -> Json {
        let now = self.clock_s();
        let log = lock(&self.log);
        let since = now - seconds;
        let mut matched = 0usize;
        let mut shown = Vec::new();
        for r in log.records.iter().rev() {
            if r.at_s < since {
                break;
            }
            if bus.is_some_and(|b| b != r.bus) || by.is_some_and(|b| &*r.by != b) || prefix.is_some_and(|p| !r.name.starts_with(p)) {
                continue;
            }
            matched += 1;
            if shown.len() < limit {
                shown.push(r.to_json(now));
            }
        }
        // Per-name counts of everything matched, so a long window still says what played.
        let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
        for r in log.records.iter().rev().take_while(|r| r.at_s >= since) {
            if bus.is_some_and(|b| b != r.bus) || by.is_some_and(|b| &*r.by != b) || prefix.is_some_and(|p| !r.name.starts_with(p)) {
                continue;
            }
            *counts.entry(&r.name).or_default() += 1;
        }
        let mut out = vec![
            ("clock_s", Json::from((now * 1000.0).round() / 1000.0)),
            ("window_s", Json::from(seconds)),
            ("matched", Json::from(matched)),
            ("shown", Json::from(shown.len())),
            ("plays", Json::Arr(shown)),
            ("by_name", Json::obj(counts.into_iter().take(64).map(|(k, v)| (k.to_owned(), Json::from(v))))),
        ];
        if matched > limit {
            out.push(("truncated", Json::Bool(true)));
        }
        if log.dropped > 0 {
            out.push(("log_dropped", Json::from(log.dropped)));
        }
        if self.audio.is_none() {
            out.push(("off", Json::from(self.off_reason.as_deref().unwrap_or("off"))));
        }
        Json::obj(out)
    }

    /// The meter's report on `track` (a bus index, or [`TRACKS`]` - 1` for the master output).
    pub fn report(&self, track: usize, window_s: f64, spectrum: bool) -> Option<meter::Report> {
        Some(self.audio.as_ref()?.meter_report(track, window_s, spectrum))
    }

    /// `audio_levels`: per-bus loudness and peaks over `window_s`, the streams, and the device.
    pub fn levels_json(&self, window_s: f64, tracks: &[usize], spectrum: bool) -> Json {
        let Some(a) = &self.audio else {
            return Json::obj([("enabled", Json::Bool(false)), ("off", Json::from(self.off_reason.as_deref().unwrap_or("off")))]);
        };
        let stats = a.stats();
        let mut buses = Vec::new();
        for &t in tracks {
            let r = a.meter_report(t, window_s, spectrum);
            buses.push((meter::Meter::track_name(t).to_owned(), report_json(&r)));
        }
        let streams: Vec<Json> = lock(&self.streams).iter().rev().map(|s| self.stream_json(s)).collect();
        let mut fields = vec![
            ("enabled", Json::Bool(true)),
            ("mode", Json::from(self.mode.name())),
            ("clock_s", Json::from((self.clock_s() * 1000.0).round() / 1000.0)),
            ("window_s", Json::from(window_s)),
            ("buses", Json::Obj(buses)),
            ("streams", Json::Arr(streams)),
            (
                "device",
                Json::obj([
                    ("backend", Json::from(stats.backend.name())),
                    ("rate", Json::from(stats.output_rate)),
                    ("latency_ms", Json::from((stats.latency_ms as f64 * 10.0).round() / 10.0)),
                    ("voices", Json::from(stats.active_voices)),
                    ("streams", Json::from(stats.active_streams)),
                    ("underruns", Json::from(stats.underruns)),
                    ("mix_us_mean", Json::from((stats.mix_us_mean as f64 * 10.0).round() / 10.0)),
                    // Share of one core the mixer and the worker used since audio started.
                    ("mix_cpu_percent", Json::from(cpu_percent(stats.mix_ms_total, self.clock_s()))),
                    ("worker_cpu_percent", Json::from(cpu_percent(stats.worker_ms_total, self.clock_s()))),
                ]),
            ),
            (
                "totals",
                Json::obj([
                    ("clipped_samples", Json::from(stats.clipped_samples)),
                    ("limited_blocks", Json::from(stats.limited_blocks)),
                    ("stream_starved_frames", Json::from(stats.stream_starved_frames)),
                    ("stream_starve_events", Json::from(stats.stream_starve_events)),
                    ("non_finite_samples", Json::from(stats.non_finite_samples)),
                    ("voices_stolen", Json::from(stats.voices_stolen)),
                    ("meter_dropped_blocks", Json::from(stats.tap_dropped)),
                ]),
            ),
        ];
        let lf = self.lip_flap_status_json();
        if lf.get("active") == Some(&Json::Bool(true)) {
            fields.push(("voice_lip_flap", lf));
        }
        Json::obj(fields)
    }

    fn stream_json(&self, s: &StreamRecord) -> Json {
        let st = s.handle.status();
        let rate = self.audio.as_ref().map_or(48_000, |a| a.stats().output_rate).max(1) as f64;
        let mut j = vec![
            ("voice", Json::from(s.voice.0)),
            ("name", Json::from(st.name.as_str())),
            ("by", Json::from(&*s.by)),
            ("bus", Json::from(s.bus.name())),
            ("started_s", Json::from((s.started_s * 1000.0).round() / 1000.0)),
            ("played_s", Json::from((st.played_frames as f64 / rate * 1000.0).round() / 1000.0)),
            ("starved_frames", Json::from(st.starved_frames)),
            ("starve_events", Json::from(st.starve_events)),
            ("loops", Json::from(st.loops)),
            ("buffered_blocks", Json::from(st.buffered_blocks)),
            ("state", Json::from(if st.finished { "finished" } else if st.started { "playing" } else { "buffering" })),
        ];
        if let Some(e) = &st.error {
            j.push(("error", e.to_json()));
        }
        Json::obj(j)
    }

    /// `audio_settings`: bus volumes and duck rules, and who set them.
    pub fn settings_json(&self) -> Json {
        let s = lock(&self.settings);
        let buses = Bus::ALL.iter().map(|b| {
            let (g, by) = &s.gains[*b as usize];
            let mut j = vec![("gain", Json::from((*g as f64 * 1000.0).round() / 1000.0))];
            if !by.is_empty() {
                j.push(("set_by", Json::from(&**by)));
            }
            (b.name().to_owned(), Json::obj(j))
        });
        let ducks = s.ducks.iter().enumerate().filter_map(|(i, d)| {
            let (r, by) = d.as_ref()?;
            Some(Json::obj([
                ("slot", Json::from(i)),
                ("source", Json::from(r.source.name())),
                ("target", Json::from(r.target.name())),
                ("depth_db", Json::from(r.depth_db)),
                ("threshold_db", Json::from(r.threshold_db)),
                ("attack_s", Json::from(r.attack_s)),
                ("release_s", Json::from(r.release_s)),
                ("set_by", Json::from(&**by)),
            ]))
        });
        Json::obj([("enabled", Json::Bool(self.enabled())), ("buses", Json::Obj(buses.collect())), ("ducks", Json::Arr(ducks.collect()))])
    }

    /// A short summary for `engine_info`.
    pub fn summary_json(&self) -> Json {
        match &self.audio {
            None => Json::obj([("mode", Json::from(self.mode.name())), ("off", Json::from(self.off_reason.as_deref().unwrap_or("off")))]),
            Some(a) => {
                let s = a.stats();
                Json::obj([
                    ("mode", Json::from(self.mode.name())),
                    ("backend", Json::from(s.backend.name())),
                    ("voices", Json::from(s.active_voices)),
                    ("streams", Json::from(s.active_streams)),
                    ("plays", Json::from(lock(&self.log).seq)),
                ])
            }
        }
    }

    /// Attaches a read-only `.spak` [`crate::pack_source::AssetSource`] so shipped games resolve audio,
    /// music, story and voice assets without a loose `assets/` folder on disk.
    pub fn set_asset_source(&self, source: Option<Arc<dyn crate::pack_source::AssetSource>>) {
        *lock(&self.asset_source) = source.clone();
        let mut p = lock(&self.project);
        let mut next = (**p).clone();
        next.asset_source = source;
        *p = Arc::new(next);
    }

    /// Attaches the engine's content store once at startup so music/voice streams opened on the
    /// audio worker can read mirrored `.ogg` and `.wav` blobs without touching the engine thread.
    pub fn set_content(&self, store: Arc<crate::blobs::ContentStore>) {
        *lock(&self.content) = Some(Arc::clone(&store));
        let mut p = lock(&self.project);
        let mut next = (**p).clone();
        next.content = Some(store);
        *p = Arc::new(next);
    }

    /// The last project store revision mirrored into this service.
    pub fn project_revision(&self) -> u64 {
        lock(&self.project).revision
    }

    /// Mirrors project audio/story/music-set/voice-pack entries from the live project store into a
    /// shared read-only snapshot (`Arc` clones only; zero disk I/O).
    pub fn sync_project_files(&self, revision: u64, files: &BTreeMap<String, crate::project::ProjectFile>) {
        use crate::project::FileKind;
        let mut texts = BTreeMap::new();
        let mut blobs = BTreeMap::new();
        for (path, f) in files {
            let Some(rel) = path.strip_prefix("assets/") else { continue };
            match f.kind {
                FileKind::MusicSet | FileKind::Music | FileKind::Story | FileKind::VoicePack => {
                    texts.insert(rel.to_owned(), Arc::clone(&f.text));
                }
                FileKind::Ogg | FileKind::Wav => {
                    if let Some((id, _)) = crate::blobs::parse_pointer(&f.text) {
                        blobs.insert(rel.to_owned(), id);
                    }
                }
                _ => {}
            }
        }
        let content = lock(&self.content).clone();
        let asset_source = lock(&self.asset_source).clone();
        *lock(&self.project) = Arc::new(ProjectAudioSnapshot { revision, texts, blobs, raw_bytes: BTreeMap::new(), content, asset_source, voice_index: Arc::new(OnceLock::new()) });
    }

    /// Replaces the mirrored project audio snapshot directly (for unit tests).
    pub fn set_project_snapshot(&self, mut snapshot: ProjectAudioSnapshot) {
        if snapshot.content.is_none() {
            snapshot.content = lock(&self.content).clone();
        }
        *lock(&self.project) = Arc::new(snapshot);
    }

    /// Current read-only snapshot of mirrored project audio files.
    pub fn project_snapshot(&self) -> Arc<ProjectAudioSnapshot> {
        Arc::clone(&lock(&self.project))
    }

    /// Switches the active music set and/or mood with crossfade and duck rules applied.
    /// When `lazy` is `false` (caller-thread MCP tool `music_set_play`), opens the cue eagerly so
    /// missing or corrupt cues return an immediate structured error. When `lazy` is `true`
    /// (engine-thread `Shell`), defers cue rendering/decoding onto `specula-audio-worker`.
    pub fn music_set_play(
        &self,
        by: &str,
        set_id: Option<&str>,
        mood: Option<&str>,
        crossfade_s: Option<f32>,
        snapshot_override: Option<Arc<ProjectAudioSnapshot>>,
        lazy: bool,
    ) -> Result<Json, AudioError> {
        let target_set = match set_id {
            Some(id) => id.to_owned(),
            None => lock(&self.music)
                .active_set
                .clone()
                .ok_or_else(|| AudioError::at(ErrorCode::MissingField, "set", "no active music set: pass `set` (e.g. `fantasy_acoustic`, `synth_scifi`, or a project set under assets/music_sets/)"))?,
        };
        let snapshot = snapshot_override.unwrap_or_else(|| self.project_snapshot());
        let custom_music = lock(&self.custom_music_set_provider).clone();

        if lazy {
            // Engine-thread shell path: never parse `music_sets/*.json` synchronously on the engine
            // thread. Commit baseline state inside the FIRST lock BEFORE dispatching the worker
            // stream (`R2-H4`), so a fast `LazyMusicStream::ensure_open()` can never have its
            // `pending_ducks`, `last_error`, `manifest`, or fallback `active_mood` clobbered.
            let (prev_voice, generation, fade_s, resolved_mood_label) = {
                let mut m = lock(&self.music);
                m.generation = m.generation.wrapping_add(1);
                let fade = crossfade_s
                    .or_else(|| {
                        m.manifest
                            .as_ref()
                            .filter(|s| s.id == target_set)
                            .map(|s| s.effective_crossfade_s(mood.unwrap_or(&s.default_mood)))
                    })
                    .unwrap_or(2.0)
                    .clamp(0.0, MAX_CROSSFADE_S);
                let mood_label = mood
                    .map(str::to_owned)
                    .or_else(|| m.manifest.as_ref().filter(|s| s.id == target_set).map(|s| s.default_mood.clone()))
                    .unwrap_or_else(|| "explore".to_owned());
                let prev = m.voice.take();
                m.handle = None;
                if m.active_set.as_deref() != Some(target_set.as_str()) {
                    m.manifest = None;
                    m.source = None;
                    m.ducks_applied = 0;
                }
                m.active_set = Some(target_set.clone());
                m.active_mood = Some(mood_label.clone());
                m.shell_owned = true;
                m.pending_ducks = None;
                m.last_error = None;
                (prev, m.generation, fade, mood_label)
            };
            let stream_name = format!("music_set:{target_set}:{resolved_mood_label}");
            let params = StreamParams { bus: Bus::Music, gain: 1.0, pan: 0.0, fade_in_s: fade_s, looping: false, loop_start: 0, loop_end: None, start_at: 0 };
            let (voice, handle) = if self.enabled() {
                let source: Box<dyn StreamSource> = Box::new(LazyMusicStream::deferred(
                    stream_name,
                    target_set,
                    mood.map(str::to_owned),
                    by.to_owned(),
                    snapshot,
                    custom_music,
                    generation,
                    Arc::clone(&self.music),
                ));
                let (v, h) = self.crossfade(by, prev_voice, source, params, fade_s)?;
                (Some(v), Some(h))
            } else {
                (None, None)
            };
            {
                let mut m = lock(&self.music);
                if m.generation == generation {
                    m.voice = voice;
                    m.handle = handle;
                }
            }
            return Ok(self.music_set_state_json());
        }

        let (set, assets, src_kind) = resolve_music_set(&target_set, &snapshot)?;
        let target_mood = mood.unwrap_or(&set.default_mood);
        let cue = set.cue(target_mood).ok_or_else(|| {
            let avail: Vec<&str> = set.moods.keys().map(String::as_str).collect();
            AudioError::at(ErrorCode::UnknownName, "mood", format!("mood '{target_mood}' is not in music set '{}' (available: {})", set.id, avail.join(", ")))
        })?;
        let fade_s = crossfade_s.unwrap_or_else(|| set.effective_crossfade_s(target_mood)).clamp(0.0, MAX_CROSSFADE_S);
        let duck_slots = set.duck_slots();
        let ducks_applied = set.ducks.len();
        if let Err(e) = self.apply_settings(by, &[], &duck_slots, 0.0) {
            specula_core::trace_event!(&specula_audio::TRACE, Warn, "music_set.ducks_failed", set = set.id.as_str(), error = e.to_string());
        }
        let stream_name = format!("music_set:{}:{}", set.id, target_mood);
        let params = cue.stream_params(fade_s);
        let prev_voice = lock(&self.music).voice;
        let (voice, handle) = if self.enabled() {
            let inner = match &custom_music {
                Some(p) => p.open_cue(cue)?,
                None => DefaultMusicSetProvider::new(assets).open_cue(cue)?,
            };
            let source: Box<dyn StreamSource> = Box::new(NamedStream { name: stream_name, inner });
            let (v, h) = self.crossfade(by, prev_voice, source, params, fade_s)?;
            (Some(v), Some(h))
        } else {
            (None, None)
        };
        {
            let mut m = lock(&self.music);
            m.generation = m.generation.wrapping_add(1);
            m.active_set = Some(set.id.clone());
            m.source = Some(src_kind);
            m.active_mood = Some(target_mood.to_owned());
            m.voice = voice;
            m.handle = handle;
            m.manifest = Some(set);
            m.ducks_applied = ducks_applied;
            m.shell_owned = false;
            m.pending_ducks = None;
            m.last_error = None;
        }
        Ok(self.music_set_state_json())
    }

    /// Stops active music set playback with a fade-out.
    pub fn music_set_stop(&self, fade_s: f32) -> Json {
        let fade_s = fade_s.clamp(0.0, MAX_CROSSFADE_S);
        let prev = {
            let mut m = lock(&self.music);
            m.generation = m.generation.wrapping_add(1);
            m.active_mood = None;
            m.handle = None;
            m.shell_owned = false;
            m.pending_ducks = None;
            m.voice.take()
        };
        if let Some(v) = prev {
            self.stop(v, fade_s);
        }
        self.music_set_state_json()
    }

    /// Current state of the presentation-only [`MusicSetDirector`].
    pub fn music_set_state_json(&self) -> Json {
        let m = lock(&self.music);
        let stream_state = m.handle.as_ref().map(|h| {
            let st = h.status();
            if st.finished {
                "finished"
            } else if st.started {
                "playing"
            } else {
                "buffering"
            }
        });
        let playing = m.voice.is_some() && stream_state != Some("finished");
        let moods: Vec<Json> = m.manifest.as_ref().map(|s| s.moods.keys().map(|k| Json::from(k.as_str())).collect()).unwrap_or_default();
        let mut out = vec![
            ("enabled", Json::Bool(self.enabled())),
            ("playing", Json::Bool(playing)),
            ("set", m.active_set.as_deref().map_or(Json::Null, Json::from)),
            ("source", m.source.map_or(Json::Null, Json::from)),
            ("mood", m.active_mood.as_deref().map_or(Json::Null, Json::from)),
            ("moods", Json::Arr(moods)),
            ("ducks_applied", Json::from(m.ducks_applied)),
        ];
        if let Some(v) = m.voice {
            out.push(("voice", Json::from(v.0)));
        }
        if let Some(st) = stream_state {
            out.push(("stream_state", Json::from(st)));
        }
        if let Some(err) = &m.last_error {
            out.push(("error", Json::from(err.as_str())));
        }
        if !self.enabled() {
            out.push(("off", Json::from(self.off_reason.as_deref().unwrap_or("off"))));
        }
        Json::obj(out)
    }

    /// Presentation-only shell synchronization: keeps the active music set and mood aligned with
    /// `game.json`, run phase, and module `music.mood` / `music.set` state without blocking the
    /// engine thread (returns in nanoseconds when unchanged). Preserves a Lead agent's live
    /// `music_set_play` / `music_set_stop` until the shell's desired `(set, mood)` transitions.
    pub fn music_set_sync_shell(&self, by: &str, wanted_set: Option<&str>, wanted_mood: &str) {
        if let Some(pending) = lock(&self.music).pending_ducks.take() {
            if let Err(e) = self.apply_settings(&pending.by, &[], &pending.slots, 0.0) {
                specula_core::trace_event!(&specula_audio::TRACE, Warn, "music_set.ducks_failed", error = e.to_string());
            }
        }
        enum Action {
            None,
            Stop,
            Play { set: String, mood: Option<String> },
        }
        let want = (wanted_set.map(str::to_owned), wanted_mood.to_owned());
        let action = {
            let mut m = lock(&self.music);
            let shell_changed = m.last_shell_want.as_ref() != Some(&want);
            m.last_shell_want = Some(want);
            if !m.shell_owned && !shell_changed {
                Action::None
            } else {
                match wanted_set {
                    None => {
                        if m.shell_owned && m.voice.is_some() {
                            Action::Stop
                        } else {
                            Action::None
                        }
                    }
                    Some(set_name) => {
                        let same_set = m.active_set.as_deref() == Some(set_name);
                        if m.shell_owned && !shell_changed && same_set {
                            // Unchanged shell desire: only advance a finished non-looping sting to
                            // its declared `next_mood` (never re-trigger an already-finished sting
                            // or spam retries on a failed set).
                            let finished_next = m
                                .handle
                                .as_ref()
                                .filter(|h| h.status().finished)
                                .and_then(|_| m.active_mood.as_deref())
                                .and_then(|cur| m.manifest.as_ref().and_then(|s| s.cue(cur)))
                                .and_then(|c| c.next_mood.clone());
                            if let Some(next) = finished_next {
                                Action::Play { set: set_name.to_owned(), mood: Some(next) }
                            } else {
                                Action::None
                            }
                        } else if m.shell_owned && same_set && m.active_mood.as_deref() == Some(wanted_mood) {
                            Action::None
                        } else if m.shell_owned && same_set && m.manifest.as_ref().is_some_and(|s| s.cue(wanted_mood).is_none()) {
                            let def = m.manifest.as_ref().map(|s| s.default_mood.clone());
                            if m.active_mood == def {
                                Action::None
                            } else {
                                Action::Play { set: set_name.to_owned(), mood: def }
                            }
                        } else {
                            Action::Play { set: set_name.to_owned(), mood: Some(wanted_mood.to_owned()) }
                        }
                    }
                }
            }
        };
        match action {
            Action::None => {}
            Action::Stop => {
                self.music_set_stop(0.5);
            }
            Action::Play { set, mood } => {
                let res = self.music_set_play(by, Some(&set), mood.as_deref(), None, None, true).or_else(|e| {
                    if e.code == ErrorCode::UnknownName && mood.is_some() {
                        self.music_set_play(by, Some(&set), None, None, None, true)
                    } else {
                        Err(e)
                    }
                });
                if let Err(e) = res {
                    specula_core::trace_event!(&specula_audio::TRACE, Warn, "shell.music_set", set = set.as_str(), error = e.to_string());
                    let mut m = lock(&self.music);
                    m.active_set = Some(set);
                    m.active_mood = mood;
                    m.shell_owned = true;
                    m.last_error = Some(e.to_string());
                }
            }
        }
    }

    /// Presentation-only caption voice playback (`custom VoiceProvider -> VoicePackProvider ->
    /// BabbleProvider -> SilentCaptionProvider`) on `Bus::Voice` with automatic off-thread
    /// decoding/synthesis and lip-flap envelope extraction. Never parses multi-MiB JSON on the
    /// engine thread. Returns `true` if a voiced stream was queued.
    pub fn speak_caption(&self, by: &str, req: VoiceRequest, voice_preset: Option<String>) -> bool {
        let (prev, generation) = {
            let mut v = lock(&self.voice);
            v.generation = v.generation.wrapping_add(1);
            v.latest = None;
            v.envelopes.clear();
            (v.active_voice.take(), v.generation)
        };
        if let Some(v) = prev {
            self.stop(v, 0.03);
        }
        if !self.enabled() {
            return false;
        }
        let custom_voice = lock(&self.custom_voice_provider).clone();
        let snapshot = self.project_snapshot();
        if custom_voice.is_none() && !snapshot.has_voice_candidate_nonblocking(&req, voice_preset.as_deref()) {
            return false;
        }
        let stream_name = format!(
            "voice:{}:{}",
            if req.speaker_id.is_empty() { "narrator" } else { req.speaker_id.as_str() },
            if req.line_id.is_empty() { "line" } else { req.line_id.as_str() }
        );
        let lazy = LazyVoiceStream {
            name: stream_name,
            req,
            voice_preset,
            snapshot,
            custom_provider: custom_voice,
            voice_state: Arc::clone(&self.voice),
            generation,
            started_s: self.clock_s(),
            pcm: Vec::new(),
            pos: 0,
            resolved: false,
        };
        let params = StreamParams { bus: Bus::Voice, gain: 1.0, pan: 0.0, fade_in_s: 0.0, looping: false, loop_start: 0, loop_end: None, start_at: 0 };
        match self.play_stream(by, Box::new(lazy), params) {
            Ok((id, _)) => {
                let mut v = lock(&self.voice);
                if v.generation == generation {
                    v.active_voice = Some(id);
                    true
                } else {
                    drop(v);
                    self.stop(id, 0.0);
                    false
                }
            }
            Err(e) => {
                specula_core::trace_event!(&specula_audio::TRACE, Warn, "voice.play_failed", error = e.to_string());
                false
            }
        }
    }

    /// Stops any active voice line cleanly and resets live lip-flap state.
    pub fn stop_voice(&self, fade_s: f32) {
        let prev = {
            let mut v = lock(&self.voice);
            v.generation = v.generation.wrapping_add(1);
            v.latest = None;
            v.envelopes.clear();
            v.active_voice.take()
        };
        if let Some(v) = prev {
            self.stop(v, fade_s.clamp(0.0, 2.0));
        }
    }

    /// Samples presentation-only jaw openness (`0.0..=1.0`) for `speaker_id` (or the latest
    /// speaker when empty) at the current audio clock. For Part 5 facial rigs; never enters sim.
    pub fn sample_lip_flap(&self, speaker_id: &str) -> f32 {
        let now = self.clock_s();
        let v = lock(&self.voice);
        let entry = if speaker_id.is_empty() { v.latest.as_ref() } else { v.envelopes.get(speaker_id) };
        entry.map_or(0.0, |e| e.envelope.sample_at((now - e.started_s) as f32))
    }

    /// Presentation-only diagnostic status of the latest lip-flap envelope.
    pub fn lip_flap_status_json(&self) -> Json {
        let now = self.clock_s();
        let v = lock(&self.voice);
        match &v.latest {
            None => Json::obj([("active", Json::Bool(false)), ("openness", Json::Num(0.0))]),
            Some(e) => {
                let elapsed = (now - e.started_s) as f32;
                let openness = e.envelope.sample_at(elapsed);
                Json::obj([
                    ("active", Json::Bool(elapsed >= 0.0 && elapsed <= e.envelope.duration_s() + 0.05)),
                    ("speaker", Json::from(e.speaker_id.as_str())),
                    ("line_id", Json::from(e.line_id.as_str())),
                    ("source", Json::from(e.source)),
                    ("provider", Json::from(e.provider_id.as_str())),
                    ("duration_s", Json::from((e.envelope.duration_s() as f64 * 1000.0).round() / 1000.0)),
                    ("openness", Json::from((openness as f64 * 1000.0).round() / 1000.0)),
                ])
            }
        }
    }
}

/// `ms` of CPU over `clock_s` seconds, as a percent of one core (2 decimals).
fn cpu_percent(ms: f64, clock_s: f64) -> f64 {
    if clock_s <= 0.0 {
        return 0.0;
    }
    (ms / (clock_s * 1000.0) * 100.0 * 100.0).round() / 100.0
}

/// Numbers rounded for agents; silence is `null` (JSON has no -inf).
pub fn report_json(r: &meter::Report) -> Json {
    let f = |v: f64| if v.is_finite() { Json::from((v * 10.0).round() / 10.0) } else { Json::Null };
    let mut j = vec![
        ("momentary_lufs", f(r.momentary_lufs)),
        ("short_term_lufs", f(r.short_term_lufs)),
        ("integrated_lufs", f(r.integrated_lufs)),
        ("peak_dbfs", f(r.peak_dbfs)),
        ("true_peak_dbtp", f(r.true_peak_dbtp)),
        ("overs", Json::from(r.overs)),
        ("audible_s", Json::from((r.audible_s * 10.0).round() / 10.0)),
        ("silent_for_s", r.silent_for_s.map_or(Json::Null, |s| Json::from((s * 10.0).round() / 10.0))),
    ];
    if r.silent_for_s.is_none() {
        j.push(("never_audible", Json::Bool(true)));
    }
    if let Some(bands) = &r.spectrum {
        j.push(("spectrum_db", Json::Obj(bands.iter().map(|(hz, db)| (format!("{hz}"), f(*db))).collect())));
    }
    Json::obj(j)
}

/// Meter tracks by name: the buses and `master_out` (every one when `names` is empty).
pub fn tracks(names: &[String]) -> Result<Vec<usize>, String> {
    if names.is_empty() {
        return Ok((0..TRACKS).collect());
    }
    let mut out = Vec::new();
    for n in names {
        let t = (0..TRACKS).find(|&t| meter::Meter::track_name(t) == n).ok_or_else(|| {
            let all: Vec<&str> = (0..TRACKS).map(meter::Meter::track_name).collect();
            format!("unknown bus '{}' (one of: {})", n.chars().take(32).collect::<String>(), all.join(", "))
        })?;
        if out.contains(&t) {
            return Err(format!("bus '{n}' is listed twice"));
        }
        out.push(t);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_audio::stream::SoundSource;

    fn manual() -> AudioService {
        let a = Audio::start(AudioConfig { backend: Backend::Manual, ..AudioConfig::default() }).unwrap();
        AudioService::with(Some(a), Mode::Null, None)
    }

    fn run(s: &AudioService, secs: f64) {
        let a = s.audio().unwrap();
        let mut buf = vec![0f32; 480 * 2];
        for _ in 0..(secs * 100.0) as usize {
            a.pull(&mut buf).unwrap();
            a.service();
        }
    }

    fn tone(name: &str, amp: f32, secs: f32) -> Sound {
        let n = (48_000.0 * secs) as usize;
        Sound::new(name, 48_000, 1, (0..n).map(|i| amp * (i as f32 * 0.05).sin()).collect()).unwrap()
    }

    #[test]
    fn plays_are_logged_with_who_and_filtered() {
        let s = manual();
        s.play("game", &tone("zap", 0.3, 0.2), PlayParams { bus: Bus::Sfx, spatial: Some(specula_audio::Spatial::at([1.0, 2.0, 3.0])), ..PlayParams::default() }).unwrap();
        run(&s, 0.5);
        s.play("agent-a", &tone("click", 0.3, 0.1), PlayParams { bus: Bus::Ui, ..PlayParams::default() }).unwrap();
        s.play_stream("game", Box::new(SoundSource::new(tone("theme", 0.2, 5.0))), StreamParams::default()).unwrap();
        run(&s, 1.0);
        let all = s.played_json(10.0, None, None, None, 50);
        assert_eq!(all.get("matched").and_then(Json::as_u64), Some(3));
        let plays = all.get("plays").and_then(Json::as_array).unwrap();
        // Newest first; the stream is recorded as a stream.
        assert_eq!(plays[0].get("kind").and_then(Json::as_str), Some("stream"));
        let zap = plays.iter().find(|p| p.get("name").and_then(Json::as_str) == Some("zap")).unwrap();
        assert_eq!(zap.get("by").and_then(Json::as_str), Some("game"));
        assert!(zap.get("position").is_some());
        assert!(zap.get("ago_s").and_then(Json::as_f64).unwrap() >= 1.0);
        let ui = s.played_json(10.0, Some(Bus::Ui), None, None, 50);
        assert_eq!(ui.get("matched").and_then(Json::as_u64), Some(1));
        let by = s.played_json(10.0, None, Some("game"), Some("th"), 50);
        assert_eq!(by.get("matched").and_then(Json::as_u64), Some(1));
        // The window excludes older plays; limit truncates but counts all.
        assert_eq!(s.played_json(1.2, None, None, None, 50).get("matched").and_then(Json::as_u64), Some(2));
        let one = s.played_json(10.0, None, None, None, 1);
        assert_eq!(one.get("truncated"), Some(&Json::Bool(true)));
        assert_eq!(one.get("by_name").and_then(|b| b.get("zap")).and_then(Json::as_u64), Some(1));
    }

    #[test]
    fn levels_settings_and_off() {
        let s = manual();
        s.play_stream("game", Box::new(SoundSource::new(tone("theme", 0.3, 5.0))), StreamParams::default()).unwrap();
        run(&s, 2.0);
        let j = s.levels_json(2.0, &[Bus::Music as usize, Bus::Sfx as usize, TRACKS - 1], true);
        let music = j.get("buses").and_then(|b| b.get("music")).unwrap();
        assert!(music.get("integrated_lufs").and_then(Json::as_f64).is_some());
        assert!(music.get("spectrum_db").is_some());
        assert_eq!(j.get("buses").and_then(|b| b.get("sfx")).and_then(|b| b.get("never_audible")), Some(&Json::Bool(true)));
        assert_eq!(j.get("buses").and_then(|b| b.get("sfx")).and_then(|b| b.get("integrated_lufs")), Some(&Json::Null));
        let streams = j.get("streams").and_then(Json::as_array).unwrap();
        assert_eq!(streams[0].get("state").and_then(Json::as_str), Some("playing"));
        assert_eq!(streams[0].get("starved_frames").and_then(Json::as_u64), Some(0));
        s.set_bus_gain("lead-x", Bus::Music, 0.5, 0.0).unwrap();
        s.set_duck("game", 1, Some(DuckRule { source: Bus::Voice, target: Bus::Music, depth_db: 10.0, threshold_db: -40.0, attack_s: 0.05, release_s: 0.5 })).unwrap();
        assert!(s.set_duck("game", 9, None).is_err());
        let set = s.settings_json();
        assert_eq!(set.get("buses").and_then(|b| b.get("music")).and_then(|m| m.get("set_by")).and_then(Json::as_str), Some("lead-x"));
        assert_eq!(set.get("ducks").and_then(Json::as_array).map(|d| d.len()), Some(1));
        assert_eq!(tracks(&["music".into(), "master_out".into()]).unwrap(), vec![Bus::Music as usize, TRACKS - 1]);
        assert!(tracks(&["music".into(), "music".into()]).is_err());
        assert!(tracks(&["nope".into()]).is_err());
        let off = AudioService::off("headless");
        assert!(!off.enabled());
        assert!(off.play("game", &tone("x", 0.1, 0.1), PlayParams::default()).is_none());
        assert_eq!(off.levels_json(1.0, &[0], false).get("enabled"), Some(&Json::Bool(false)));
        assert!(off.played_json(1.0, None, None, None, 5).get("off").is_some());
    }

    #[test]
    fn mode_names_round_trip() {
        for m in [Mode::Device, Mode::Null, Mode::Off] {
            assert_eq!(Mode::parse(m.name()), Some(m));
        }
        assert_eq!(Mode::parse("loud"), None);
    }

    #[test]
    fn music_set_director_crossfades_starters_applies_ducks_and_stops() {
        let s = manual();
        let st = s.music_set_play("game", Some("fantasy_acoustic"), Some("title"), Some(0.2), None, false).unwrap();
        assert_eq!(st.get("playing"), Some(&Json::Bool(true)));
        assert_eq!(st.get("set").and_then(Json::as_str), Some("fantasy_acoustic"));
        assert_eq!(st.get("source").and_then(Json::as_str), Some("starter"));
        assert_eq!(st.get("mood").and_then(Json::as_str), Some("title"));
        assert_eq!(st.get("ducks_applied").and_then(Json::as_u64), Some(2));
        run(&s, 0.5);
        // Crossfade to combat mood on the same set.
        let st2 = s.music_set_play("game", None, Some("combat"), Some(0.3), None, false).unwrap();
        assert_eq!(st2.get("mood").and_then(Json::as_str), Some("combat"));
        run(&s, 0.5);
        let played = s.played_json(10.0, Some(Bus::Music), None, Some("music_set:fantasy_acoustic:"), 10);
        assert_eq!(played.get("matched").and_then(Json::as_u64), Some(2));
        // Duck rules from the set are installed on the mixer.
        let settings = s.settings_json();
        assert_eq!(settings.get("ducks").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        // Unknown mood and unknown set return structured errors.
        assert_eq!(s.music_set_play("game", None, Some("nope"), None, None, false).unwrap_err().code, ErrorCode::UnknownName);
        assert_eq!(s.music_set_play("game", Some("missing_set"), None, None, None, false).unwrap_err().code, ErrorCode::NotFound);
        let stopped = s.music_set_stop(0.1);
        assert_eq!(stopped.get("playing"), Some(&Json::Bool(false)));
    }

    #[test]
    fn shell_music_sync_does_not_clobber_lead_play_or_stop_until_transition() {
        let s = manual();
        // Shell starts in title mood of fantasy_acoustic.
        s.music_set_sync_shell("shell", Some("fantasy_acoustic"), "title");
        assert_eq!(s.music_set_state_json().get("set").and_then(Json::as_str), Some("fantasy_acoustic"));
        assert_eq!(s.music_set_state_json().get("mood").and_then(Json::as_str), Some("title"));

        // Lead agent switches live music to synth_scifi combat.
        s.music_set_play("agent-lead", Some("synth_scifi"), Some("combat"), Some(0.1), None, false).unwrap();
        // Repeated unchanged shell ticks must NOT overwrite the Lead's live set/mood.
        s.music_set_sync_shell("shell", Some("fantasy_acoustic"), "title");
        s.music_set_sync_shell("shell", Some("fantasy_acoustic"), "title");
        let st = s.music_set_state_json();
        assert_eq!(st.get("set").and_then(Json::as_str), Some("synth_scifi"));
        assert_eq!(st.get("mood").and_then(Json::as_str), Some("combat"));

        // Lead agent stops music; unchanged shell ticks must NOT restart it.
        s.music_set_stop(0.1);
        s.music_set_sync_shell("shell", Some("fantasy_acoustic"), "title");
        assert_eq!(s.music_set_state_json().get("playing"), Some(&Json::Bool(false)));

        // When the game actually transitions to a new mood (title -> explore), shell retakes control.
        s.music_set_sync_shell("shell", Some("fantasy_acoustic"), "explore");
        let after = s.music_set_state_json();
        assert_eq!(after.get("playing"), Some(&Json::Bool(true)));
        assert_eq!(after.get("set").and_then(Json::as_str), Some("fantasy_acoustic"));
        assert_eq!(after.get("mood").and_then(Json::as_str), Some("explore"));
    }

    #[test]
    fn voice_director_plays_babble_extracts_lip_flap_and_skips_silent_speakers() {
        let s = manual();
        // Pure captions-only speaker (no voice pack, no babble profile): skips cleanly without logging a play.
        let silent = VoiceRequest::new("narrator", "story.line.01", "Nothing is voiced yet.");
        assert!(!s.speak_caption("game", silent, None));
        assert_eq!(s.played_json(10.0, Some(Bus::Voice), None, None, 10).get("matched").and_then(Json::as_u64), Some(0));

        // Babble speaker plays on Bus::Voice and publishes a non-zero presentation-only lip-flap envelope.
        let req = VoiceRequest::new("warden", "story.main.intro.01", "Light the watch fires before dusk falls!").with_manner(specula_audio::babble::Manner::Urgent);
        assert!(s.speak_caption("game", req, Some("gruff_baritone".to_owned())));
        run(&s, 0.25);
        let played = s.played_json(10.0, Some(Bus::Voice), None, Some("voice:warden:"), 10);
        assert_eq!(played.get("matched").and_then(Json::as_u64), Some(1));
        let lf = s.lip_flap_status_json();
        assert_eq!(lf.get("speaker").and_then(Json::as_str), Some("warden"));
        assert_eq!(lf.get("source").and_then(Json::as_str), Some("babble"));
        assert!(lf.get("duration_s").and_then(Json::as_f64).unwrap_or(0.0) > 0.2, "{lf}");
        let mut max_open = 0.0f32;
        for _ in 0..10 {
            run(&s, 0.05);
            max_open = max_open.max(s.sample_lip_flap("warden"));
        }
        assert!(max_open > 0.05, "expected non-zero jaw openness during babble playback, got {max_open}");
    }

    #[test]
    fn custom_voice_and_music_set_providers_plug_into_audio_service_and_fallback_when_cleared() {
        use specula_audio::providers::VoiceClip;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CustomVoice {
            calls: Arc<AtomicUsize>,
        }
        impl VoiceProvider for CustomVoice {
            fn name(&self) -> &str {
                "studio_tts"
            }
            fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>, AudioError> {
                self.calls.fetch_add(1, Ordering::Relaxed);
                if req.line_id == "story.custom.01" {
                    let sound = tone("custom_voice", 0.35, 0.4);
                    let envelope = LipFlapEnvelope::from_pcm(sound.samples(), sound.rate(), sound.channels());
                    return Ok(Some(VoiceClip {
                        sound,
                        envelope,
                        gain_db: 0.0,
                        source: VoiceSourceKind::External,
                        provider_id: "studio_tts".to_owned(),
                    }));
                }
                Ok(None)
            }
        }

        struct CustomMusic {
            opens: Arc<AtomicUsize>,
        }
        impl MusicSetProvider for CustomMusic {
            fn name(&self) -> &str {
                "studio_music"
            }
            fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>, AudioError> {
                self.opens.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(SoundSource::new(tone(&format!("custom:{}", cue.mood), 0.2, 2.0))))
            }
        }

        let s = manual();
        let voice_calls = Arc::new(AtomicUsize::new(0));
        let music_opens = Arc::new(AtomicUsize::new(0));
        s.set_voice_provider(Some(Arc::new(CustomVoice { calls: Arc::clone(&voice_calls) })));
        s.set_music_set_provider(Some(Arc::new(CustomMusic { opens: Arc::clone(&music_opens) })));

        // Custom VoiceProvider handles a speaker with NO built-in babble profile or voice pack.
        let req = VoiceRequest::new("silent_npc", "story.custom.01", "Custom line.");
        assert!(s.speak_caption("game", req, None));
        run(&s, 0.15);
        assert_eq!(voice_calls.load(Ordering::Relaxed), 1);
        let lf = s.lip_flap_status_json();
        assert_eq!(lf.get("active"), Some(&Json::Bool(true)), "{lf}");
        assert_eq!(lf.get("source").and_then(Json::as_str), Some("external"), "{lf}");
        assert_eq!(lf.get("provider").and_then(Json::as_str), Some("studio_tts"), "{lf}");
        // Active voice lip-flap appears in levels_json.
        let levels = s.levels_json(1.0, &[Bus::Voice as usize], false);
        assert_eq!(levels.get("voice_lip_flap").and_then(|v| v.get("provider")).and_then(Json::as_str), Some("studio_tts"), "{levels}");

        // Custom MusicSetProvider opens cues on both lazy (shell) and eager (tool) paths.
        s.music_set_play("shell", Some("fantasy_acoustic"), Some("explore"), Some(0.1), None, true).unwrap();
        run(&s, 0.15);
        assert_eq!(music_opens.load(Ordering::Relaxed), 1);
        s.music_set_play("lead", Some("fantasy_acoustic"), Some("combat"), Some(0.1), None, false).unwrap();
        assert_eq!(music_opens.load(Ordering::Relaxed), 2);

        // Clearing providers falls back cleanly to built-in zero-dep providers.
        s.set_voice_provider(None);
        s.set_music_set_provider(None);
        s.stop_voice(0.0);
        assert_eq!(s.lip_flap_status_json().get("active"), Some(&Json::Bool(false)));
        assert!(s.levels_json(1.0, &[Bus::Voice as usize], false).get("voice_lip_flap").is_none());
        assert!(!s.speak_caption("game", VoiceRequest::new("silent_npc", "story.custom.01", "Back to silent."), None));
        s.music_set_play("lead", Some("fantasy_acoustic"), Some("title"), Some(0.1), None, false).unwrap();
        assert_eq!(music_opens.load(Ordering::Relaxed), 2, "built-in provider took over after clearing custom provider");
    }

    #[test]
    fn speak_caption_defers_project_voice_index_parsing_off_calling_thread() {
        // Use the real null backend (`Worker::Thread`) rather than `Backend::Manual`, whose
        // synchronous test harness intentionally pumps `Worker::Manual::step()` inline.
        let s = AudioService::start(Mode::Null);
        assert!(s.enabled(), "Mode::Null must start the background audio worker");
        let mut texts = BTreeMap::new();
        texts.insert(
            "story/main.json".to_owned(),
            Arc::from(
                r#"{
                  "format": "specula.story.v1",
                  "id": "main",
                  "title": { "key": "s.t", "text": "T" },
                  "start": "s1",
                  "speakers": { "warden": { "name": { "key": "sp.w", "text": "Warden" }, "voice": "gruff_baritone" } },
                  "beats": { "s1": { "speaker": "warden", "lines": [{ "key": "s.1", "text": "Hold." }], "ending": true } }
                }"#,
            ),
        );
        s.set_project_snapshot(ProjectAudioSnapshot::new(1, texts, BTreeMap::new(), None));
        let snap = s.project_snapshot();
        assert!(!snap.voice_index_ready());

        // Non-blocking check on the calling (engine) thread must NOT trigger JSON parsing.
        let req = VoiceRequest::new("warden", "s.1", "Hold the line!");
        assert!(snap.has_voice_candidate_nonblocking(&req, None));
        assert!(!snap.voice_index_ready(), "non-blocking candidate check must never parse story/pack JSON");

        // Calling speak_caption without an inline preset parses the index on specula-audio-worker,
        // NEVER on the calling (engine) thread.
        let caller_tid = std::thread::current().id();
        assert!(s.speak_caption("shell", req, None));
        let wait_start = std::time::Instant::now();
        while !snap.voice_index_ready() || s.lip_flap_status_json().get("speaker").and_then(Json::as_str) != Some("warden") {
            assert!(
                wait_start.elapsed() < specula_core::HANG_BOUND,
                "timed out waiting for specula-audio-worker to resolve LazyVoiceStream"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let built_tid = snap.voice_index.get().and_then(|i| i.built_on_thread);
        assert!(built_tid.is_some(), "voice index should record its builder thread");
        assert_ne!(
            built_tid,
            Some(caller_tid),
            "voice index must be parsed on the audio worker thread, never on the engine/calling thread"
        );
        assert_eq!(s.lip_flap_status_json().get("speaker").and_then(Json::as_str), Some("warden"));
        assert_eq!(s.lip_flap_status_json().get("source").and_then(Json::as_str), Some("babble"));
    }

    #[test]
    fn lazy_music_preserves_worker_state_and_loop_points_and_voice_clears_stale_envelopes() {
        // R2-H4(a): Even on Mode::Null where specula-audio-worker can finish `ensure_open()`
        // immediately after `self.crossfade(...)`, `music_set_play(..., lazy=true)` must NOT
        // clobber `pending_ducks`, `last_error`, or fallback `active_mood`.
        let s = AudioService::start(Mode::Null);
        s.music_set_play("shell", Some("fantasy_acoustic"), Some("nonexistent_mood"), Some(0.1), None, true).unwrap();
        let wait_start = std::time::Instant::now();
        while lock(&s.music).manifest.is_none() {
            assert!(wait_start.elapsed() < specula_core::HANG_BOUND, "worker did not open fantasy_acoustic");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        {
            let m = lock(&s.music);
            assert_eq!(m.active_mood.as_deref(), Some("explore"), "fallback default_mood must survive");
            assert!(m.pending_ducks.is_some(), "pending_ducks written by worker must not be clobbered");
            assert_eq!(m.ducks_applied, 2);
            assert!(m.last_error.is_none());
        }
        // Invalid music set records `last_error` without being wiped by the calling thread.
        s.music_set_play("shell", Some("missing_music_set"), Some("explore"), Some(0.1), None, true).unwrap();
        let err_wait = std::time::Instant::now();
        while lock(&s.music).last_error.is_none() {
            assert!(err_wait.elapsed() < specula_core::HANG_BOUND, "worker error was clobbered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(s.music_set_state_json().get("error").is_some());

        // R2-H4(b): `LazyMusicStream` honors `cue.loop_start_frame` and `cue.loop_end_frame`.
        struct RampSource {
            pos: u64,
            len: u64,
        }
        impl StreamSource for RampSource {
            fn name(&self) -> &str {
                "ramp"
            }
            fn rate(&self) -> u32 {
                LAZY_STREAM_RATE
            }
            fn channels(&self) -> usize {
                1
            }
            fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
                let mut n = 0usize;
                for slot in out.iter_mut() {
                    if self.pos >= self.len {
                        break;
                    }
                    *slot = self.pos as f32;
                    self.pos += 1;
                    n += 1;
                }
                Ok(n)
            }
            fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
                self.pos = frame.min(self.len);
                Ok(())
            }
            fn total_frames(&self) -> Option<u64> {
                Some(self.len)
            }
        }
        struct RampProvider;
        impl MusicSetProvider for RampProvider {
            fn name(&self) -> &str {
                "ramp"
            }
            fn open_cue(&self, _cue: &MusicCue) -> Result<Box<dyn StreamSource>, AudioError> {
                Ok(Box::new(RampSource { pos: 0, len: 20 }))
            }
        }
        let cue = MusicCue {
            mood: "explore".into(),
            source: "music/loop.ogg".into(),
            looping: true,
            crossfade_s: None,
            gain_db: 0.0,
            loop_start_frame: Some(4),
            loop_end_frame: Some(8),
            next_mood: None,
        };
        let mut lazy = LazyMusicStream::resolved(
            "loop_test".into(),
            cue,
            Arc::new(specula_audio::providers::MemoryAssets::new()),
            Some(Arc::new(RampProvider)),
        );
        // First read reaches loop_end_frame (8): frames 0..8; next reads wrap to [4, 5, 6, 7]!
        let mut got = Vec::new();
        let mut tmp = vec![0.0f32; 8 * 2];
        while got.len() < 16 {
            let n = lazy.read(&mut tmp).unwrap();
            assert!(n > 0);
            for i in 0..n {
                got.push(tmp[i * 2] as u64);
            }
        }
        assert_eq!(got, vec![0, 1, 2, 3, 4, 5, 6, 7, 4, 5, 6, 7, 4, 5, 6, 7]);

        // R2-M4: Interrupting a voiced speaker with an unvoiced caption immediately clears
        // `v.envelopes`, and a preempted `LazyVoiceStream` cannot record a stale envelope.
        let m = manual();
        let voiced = VoiceRequest::new("warden", "l.1", "Stand ready along the northern gate!");
        assert!(m.speak_caption("shell", voiced, Some("gruff_baritone".into())));
        run(&m, 0.12);
        assert!(m.sample_lip_flap("warden") > 0.0 || m.lip_flap_status_json().get("active") == Some(&Json::Bool(true)));
        // Interrupt with an unvoiced caption (returns false) -> warden's stale envelope must be gone!
        assert!(!m.speak_caption("shell", VoiceRequest::new("silent", "l.2", "Quiet."), None));
        assert_eq!(m.sample_lip_flap("warden"), 0.0);
        assert_eq!(m.lip_flap_status_json().get("active"), Some(&Json::Bool(false)));

        // Preempted generation guard: simulate a late `LazyVoiceStream` resolving after `stop_voice`.
        let stale_gen = lock(&m.voice).generation;
        let mut stale_stream = LazyVoiceStream {
            name: "stale".into(),
            req: VoiceRequest::new("warden", "l.stale", "Should never publish."),
            voice_preset: Some("gruff_baritone".into()),
            snapshot: m.project_snapshot(),
            custom_provider: None,
            voice_state: Arc::clone(&m.voice),
            generation: stale_gen,
            started_s: m.clock_s(),
            pcm: Vec::new(),
            pos: 0,
            resolved: false,
        };
        m.stop_voice(0.0); // bumps generation!
        let mut out = vec![0.0f32; 64];
        assert_eq!(stale_stream.read(&mut out).unwrap(), 0);
        assert_eq!(m.sample_lip_flap("warden"), 0.0);
        assert_eq!(m.lip_flap_status_json().get("active"), Some(&Json::Bool(false)));
    }
}
