//! Sound and music through the engine's audio service: the procedural sound recipes in
//! `games/sepulcra/assets/sounds/` and the music pieces in `music/` (no recorded assets),
//! rendered on a worker thread at start-up and played from the simulation's events, in 3D
//! around the camera. Map 1's theme loops on the music bus and ducks under the voice bus (the
//! boss call, the victory and defeat stings) and a little under effects; a won or lost run
//! crossfades it into the victory or defeat cue.
//!
//! Sound follows the game, never the other way round: nothing here touches the simulation, so
//! replays and hashes don't depend on it. Headless engines have no audio unless started with
//! `--audio null`, and `--mute` runs never play; agents hear what played with `audio_played`
//! and `audio_levels`, and read the game's side in `play_state` (`audio`).

use sepulcra::{CellId, Content, Event};
use specula::audio_service::AudioService;
use specula::sight::Camera;
use specula_audio::babble::{self, BabbleProfile, Manner};
use specula_audio::music::{self, Music, MusicSource};
use specula_audio::music_set::MusicSet;
use specula_audio::{Bus, DuckRule, Listener, PlayParams, RenderOptions, Sound, Spatial, VoiceId};
use specula_core::math::Vec3;
use specula_core::Json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// Who the game's plays are recorded as (`audio_played`'s `by`).
const BY: &str = "sepulcra";

/// Every sound the game plays: (name, recipe).
const RECIPES: [(&str, &str); 37] = [
    ("astral_mortar_blast", include_str!("../../sepulcra/assets/sounds/astral_mortar_blast.json")),
    ("bolt_fire", include_str!("../../sepulcra/assets/sounds/bolt_fire.json")),
    ("bolt_hit", include_str!("../../sepulcra/assets/sounds/bolt_hit.json")),
    ("boss_call", include_str!("../../sepulcra/assets/sounds/boss_call.json")),
    ("brazier_crackle_loop", include_str!("../../sepulcra/assets/sounds/brazier_crackle_loop.json")),
    ("brazier_whoosh", include_str!("../../sepulcra/assets/sounds/brazier_whoosh.json")),
    ("colossus_collapse", include_str!("../../sepulcra/assets/sounds/colossus_collapse.json")),
    ("defeat", include_str!("../../sepulcra/assets/sounds/defeat.json")),
    ("fulmen_strike", include_str!("../../sepulcra/assets/sounds/fulmen_strike.json")),
    ("gelu_freeze", include_str!("../../sepulcra/assets/sounds/gelu_freeze.json")),
    ("gelu_shatter", include_str!("../../sepulcra/assets/sounds/gelu_shatter.json")),
    ("night_ambience", include_str!("../../sepulcra/assets/sounds/night_ambience.json")),
    ("obelisk_zap", include_str!("../../sepulcra/assets/sounds/obelisk_zap.json")),
    ("pillar_pulse", include_str!("../../sepulcra/assets/sounds/pillar_pulse.json")),
    ("reliquary_chime", include_str!("../../sepulcra/assets/sounds/reliquary_chime.json")),
    ("root_ignite", include_str!("../../sepulcra/assets/sounds/root_ignite.json")),
    ("runner_death", include_str!("../../sepulcra/assets/sounds/runner_death.json")),
    ("saxum_heave", include_str!("../../sepulcra/assets/sounds/saxum_heave.json")),
    ("sell", include_str!("../../sepulcra/assets/sounds/sell.json")),
    ("shambler_death", include_str!("../../sepulcra/assets/sounds/shambler_death.json")),
    ("siphon_cryo", include_str!("../../sepulcra/assets/sounds/siphon_cryo.json")),
    ("stone_place", include_str!("../../sepulcra/assets/sounds/stone_place.json")),
    ("sylva_ward", include_str!("../../sepulcra/assets/sounds/sylva_ward.json")),
    ("tombstone_lost", include_str!("../../sepulcra/assets/sounds/tombstone_lost.json")),
    ("tumidus_burst", include_str!("../../sepulcra/assets/sounds/tumidus_burst.json")),
    ("ui_click", include_str!("../../sepulcra/assets/sounds/ui_click.json")),
    ("ui_error", include_str!("../../sepulcra/assets/sounds/ui_error.json")),
    ("ui_hover", include_str!("../../sepulcra/assets/sounds/ui_hover.json")),
    ("upgrade_chime", include_str!("../../sepulcra/assets/sounds/upgrade_chime.json")),
    ("ventus_gust", include_str!("../../sepulcra/assets/sounds/ventus_gust.json")),
    ("victory", include_str!("../../sepulcra/assets/sounds/victory.json")),
    ("wall_broken", include_str!("../../sepulcra/assets/sounds/wall_broken.json")),
    ("wall_hit", include_str!("../../sepulcra/assets/sounds/wall_hit.json")),
    ("wall_place", include_str!("../../sepulcra/assets/sounds/wall_place.json")),
    ("wave_cleared", include_str!("../../sepulcra/assets/sounds/wave_cleared.json")),
    ("wave_start", include_str!("../../sepulcra/assets/sounds/wave_start.json")),
    ("wraith_death", include_str!("../../sepulcra/assets/sounds/wraith_death.json")),
];

/// Every built-in music piece across Maps 1, 2 and 3: (stem, JSON).
const PIECES: [(&str, &str); 13] = [
    ("map1", include_str!("../../sepulcra/assets/music/map1.json")),
    ("victory", include_str!("../../sepulcra/assets/music/victory.json")),
    ("defeat", include_str!("../../sepulcra/assets/music/defeat.json")),
    ("map2_explore", include_str!("../../sepulcra/assets/music/map2_explore.json")),
    ("map2_combat", include_str!("../../sepulcra/assets/music/map2_combat.json")),
    ("map2_boss", include_str!("../../sepulcra/assets/music/map2_boss.json")),
    ("map2_victory", include_str!("../../sepulcra/assets/music/map2_victory.json")),
    ("map2_defeat", include_str!("../../sepulcra/assets/music/map2_defeat.json")),
    ("map3_explore", include_str!("../../sepulcra/assets/music/map3_explore.json")),
    ("map3_combat", include_str!("../../sepulcra/assets/music/map3_combat.json")),
    ("map3_boss", include_str!("../../sepulcra/assets/music/map3_boss.json")),
    ("map3_victory", include_str!("../../sepulcra/assets/music/map3_victory.json")),
    ("map3_defeat", include_str!("../../sepulcra/assets/music/map3_defeat.json")),
];

/// Swappable `specula.music_set.v1` manifests for the four slabs.
const MUSIC_SETS: [(&str, &str); 4] = [
    ("music/map1_set.json", include_str!("../../sepulcra/assets/music/map1_set.json")),
    ("music/map2_frost_set.json", include_str!("../../sepulcra/assets/music/map2_frost_set.json")),
    ("music/map3_volcano_set.json", include_str!("../../sepulcra/assets/music/map3_volcano_set.json")),
    ("music/map4_ossuary_set.json", include_str!("../../sepulcra/assets/music/map4_ossuary_set.json")),
];

/// Variations rendered of the sounds that repeat a lot (so a volley isn't one sample, F3: a
/// few renders, not one per shot).
const VARIED: [&str; 11] = [
    "bolt_fire", "bolt_hit", "obelisk_zap", "brazier_whoosh", "shambler_death", "runner_death",
    "wall_hit", "fulmen_strike", "gelu_freeze", "astral_mortar_blast", "siphon_cryo",
];
const VARIATIONS: u32 = 3;
/// Music fades in at the start and crossfades between pieces over these times (seconds).
const MUSIC_FADE_IN: f32 = 4.0;
const CUE_CROSSFADE: f32 = 1.5;
const BACK_TO_THEME: f32 = 2.5;

/// The least time between two plays of one sound (seconds of presentation time), so fast-forward
/// and big volleys don't stack dozens of copies.
fn min_gap(name: &str) -> f32 {
    match name {
        "bolt_hit" | "wall_hit" => 0.07,
        "bolt_fire" | "obelisk_zap" | "brazier_whoosh" => 0.05,
        "fulmen_strike" => 0.12,
        "gelu_freeze" | "gelu_shatter" | "siphon_cryo" => 0.08,
        "astral_mortar_blast" => 0.10,
        "pillar_pulse" | "root_ignite" => 0.25,
        "sylva_ward" | "reliquary_chime" => 0.30,
        _ => 0.03,
    }
}

type Rendered = Vec<(String, Result<Sound, String>)>;
type Pieces = Vec<(String, Result<Arc<music::Rendered>, String>)>;

enum Loaded {
    Sounds(Rendered),
    Music(Pieces),
    Babble(u64, Result<Sound, String>),
}

fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn piece_stem(source: &str) -> &str {
    source.strip_prefix("music/").unwrap_or(source).strip_suffix(".json").unwrap_or(source)
}

fn parse_music_set(rel_path: &str, source: Option<&dyn specula_pack::AssetSource>) -> Result<MusicSet, String> {
    if let Some(src) = source {
        if let Some(text) = specula::pack_source::read_text_compat(src, rel_path) {
            return MusicSet::parse(&text).map_err(|e| e.to_string());
        }
    }
    let text = MUSIC_SETS
        .iter()
        .find(|(p, _)| *p == rel_path)
        .map(|(_, t)| *t)
        .ok_or_else(|| format!("unknown music set {rel_path:?}"))?;
    MusicSet::parse(text).map_err(|e| e.to_string())
}

fn set_piece_names(set: &MusicSet) -> Vec<String> {
    let mut names: Vec<String> = set.moods.values().map(|c| piece_stem(&c.source).to_owned()).collect();
    names.sort();
    names.dedup();
    names
}

/// Renders the music pieces named (from `source` or `dir` when present, else the built-in copies).
fn render_pieces(dir: Option<&PathBuf>, source: Option<&dyn specula_pack::AssetSource>, names: &[String]) -> Pieces {
    names
        .iter()
        .map(|name| {
            let builtin = PIECES.iter().find(|(n, _)| *n == name.as_str()).map(|(_, t)| *t);
            let from_src = match source {
                Some(src) => specula::pack_source::read_text_compat(src, &format!("music/{name}.json")),
                None => dir.and_then(|d| std::fs::read_to_string(d.join(format!("{name}.json"))).ok()),
            };
            let r = match from_src.as_deref().or(builtin) {
                None => Err(format!("no music piece {name}")),
                Some(text) => Music::parse(text).and_then(|m| music::render(&m)).map(Arc::new).map_err(|e| e.to_string()),
            };
            (name.clone(), r)
        })
        .collect()
}

/// The game's sound: the engine's audio service, the rendered sounds and music, swappable
/// `specula.music_set.v1` pack, and what plays.
pub struct Sfx {
    audio: Option<Arc<AudioService>>,
    assets: Option<PathBuf>,
    asset_source: Option<Arc<dyn specula_pack::AssetSource>>,
    music_set: MusicSet,
    music_set_path: String,
    current_mood: String,
    sounds: BTreeMap<String, Vec<Sound>>,
    pieces: BTreeMap<String, Arc<music::Rendered>>,
    loading: Vec<Receiver<Loaded>>,
    /// Reloads waiting for the running render (names), and where to read them.
    pending_sounds: std::collections::BTreeSet<String>,
    pending_pieces: std::collections::BTreeSet<String>,
    reload_from: Option<PathBuf>,
    last: BTreeMap<&'static str, f32>,
    ambience: Option<VoiceId>,
    /// Brazier fires crackling, by cell.
    crackles: BTreeMap<CellId, VoiceId>,
    /// The music voice and its piece stem, and the desired mood (pending piece render).
    music: Option<(VoiceId, String, bool)>,
    music_want: Option<(String, f32)>,
    /// Active narrator babble voice and generation counter (stale worker results are dropped).
    babble_voice: Option<VoiceId>,
    babble_gen: u64,
    /// Number of duck-rule slots currently installed on the audio service (cleared on shrink).
    duck_slots: usize,
    /// Plays started, and plays skipped (too soon after the same sound, or not loaded yet).
    played: u64,
    skipped: u64,
    pub problem: Option<String>,
    volume: f32,
    counter: u32,
}

impl Default for Sfx {
    fn default() -> Self {
        Sfx::off("not started")
    }
}

impl Sfx {
    /// No audio (headless, `--mute`): every call is a no-op.
    pub fn off(why: &str) -> Sfx {
        let music_set = MusicSet::parse(MUSIC_SETS[0].1).expect("built-in map1_set.json is valid");
        Sfx {
            audio: None,
            assets: None,
            asset_source: None,
            music_set,
            music_set_path: MUSIC_SETS[0].0.to_owned(),
            current_mood: "explore".to_owned(),
            sounds: BTreeMap::new(),
            pieces: BTreeMap::new(),
            loading: Vec::new(),
            pending_sounds: Default::default(),
            pending_pieces: Default::default(),
            reload_from: None,
            last: BTreeMap::new(),
            ambience: None,
            crackles: BTreeMap::new(),
            music: None,
            music_want: None,
            babble_voice: None,
            babble_gen: 0,
            duck_slots: 0,
            played: 0,
            skipped: 0,
            problem: Some(why.to_owned()),
            volume: 1.0,
            counter: 0,
        }
    }

    /// Plays through the engine's audio service with Map 1's default music set.
    pub fn start(audio: Arc<AudioService>, assets: Option<PathBuf>) -> Sfx {
        Sfx::start_with_set(audio, assets, MUSIC_SETS[0].0)
    }

    /// Plays through the engine's audio service (off when the service is off), rendering the
    /// sound set and the active `music_set` pieces on a worker thread.
    pub fn start_with_set(audio: Arc<AudioService>, assets: Option<PathBuf>, music_set_path: &str) -> Sfx {
        Sfx::start_with_source(audio, assets, None, music_set_path)
    }

    /// Plays through the engine's audio service, reading sound/music JSON from `asset_source`
    /// (`.spak`) when present, else loose `assets`, else the built-in copies.
    pub fn start_with_source(
        audio: Arc<AudioService>,
        assets: Option<PathBuf>,
        asset_source: Option<Arc<dyn specula_pack::AssetSource>>,
        music_set_path: &str,
    ) -> Sfx {
        if !audio.enabled() {
            return Sfx::off("the engine's audio is off (--audio off, the headless default)");
        }
        let mut sfx = Sfx::off("loading");
        sfx.problem = None;
        sfx.assets = assets.clone();
        sfx.asset_source = asset_source.clone();
        match parse_music_set(music_set_path, asset_source.as_deref()) {
            Ok(set) => {
                sfx.music_set = set;
                sfx.music_set_path = music_set_path.to_owned();
            }
            Err(e) => sfx.problem = Some(format!("music_set {music_set_path}: {e}")),
        }
        let sound_dir = assets.as_ref().map(|a| a.join("sounds"));
        let music_dir = assets.as_ref().map(|a| a.join("music"));
        let piece_names = set_piece_names(&sfx.music_set);
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("sepulcra-sounds".into()).spawn(move || {
            let mut out: Rendered = Vec::new();
            for (name, builtin) in RECIPES {
                let from_src = match &asset_source {
                    Some(src) => specula::pack_source::read_text_compat(src.as_ref(), &format!("sounds/{name}.json")),
                    None => sound_dir.as_ref().and_then(|d| std::fs::read_to_string(d.join(format!("{name}.json"))).ok()),
                };
                let text = from_src.as_deref().unwrap_or(builtin);
                let n = if VARIED.contains(&name) { VARIATIONS } else { 1 };
                for variation in 0..n {
                    let r = specula_audio::load_recipe(text, &RenderOptions { variation, ..RenderOptions::default() }).map_err(|e| e.to_string());
                    out.push((name.to_owned(), r));
                }
            }
            // Sounds first (the game needs them at once); the music takes longer to render.
            let _ = tx.send(Loaded::Sounds(out));
            let _ = tx.send(Loaded::Music(render_pieces(music_dir.as_ref(), asset_source.as_deref(), &piece_names)));
        });
        let start_mood = sfx.music_set.default_mood.clone();
        sfx.current_mood = start_mood.clone();
        sfx.music_want = Some((start_mood, MUSIC_FADE_IN));
        match spawned {
            Ok(_) => sfx.loading.push(rx),
            Err(e) => sfx.problem = Some(format!("sound thread: {e}")),
        }
        sfx.audio = Some(audio);
        sfx.apply_ducks();
        sfx
    }

    fn apply_ducks(&mut self) {
        let Some(audio) = &self.audio else { return };
        let mut ducks: Vec<(usize, Option<DuckRule>)> = self.music_set.ducks.iter().enumerate().map(|(i, d)| (i, Some(*d))).collect();
        let voice_amb = DuckRule { source: Bus::Voice, target: Bus::Ambience, depth_db: 6.0, threshold_db: -45.0, attack_s: 0.05, release_s: 0.8 };
        if !self.music_set.ducks.iter().any(|d| d.source == Bus::Voice && d.target == Bus::Ambience) {
            ducks.push((ducks.len(), Some(voice_amb)));
        }
        let active = ducks.len();
        for slot in active..self.duck_slots {
            ducks.push((slot, None));
        }
        self.duck_slots = active;
        if let Err(e) = audio.apply_settings(BY, &[], &ducks, 0.0) {
            self.problem = Some(format!("duck rules: {e}"));
        }
    }

    fn spawn_worker(&mut self, name: &str, f: impl FnOnce(mpsc::Sender<Loaded>) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().name(name.into()).spawn(move || f(tx)) {
            Ok(_) => self.loading.push(rx),
            Err(e) => self.problem = Some(format!("sound thread: {e}")),
        }
    }

    /// Swaps to another `specula.music_set.v1` pack (when changing maps), rendering any uncached
    /// pieces off the engine thread and crossfading cleanly into its `explore` mood.
    pub fn set_music_set(&mut self, music_set_path: &str) {
        if self.music_set_path == music_set_path {
            return;
        }
        match parse_music_set(music_set_path, self.asset_source.as_deref()) {
            Ok(set) => {
                self.music_set = set;
                self.music_set_path = music_set_path.to_owned();
            }
            Err(e) => {
                self.problem = Some(format!("music_set {music_set_path}: {e}"));
                return;
            }
        }
        if self.audio.is_none() {
            return;
        }
        self.apply_ducks();
        let missing: Vec<String> = set_piece_names(&self.music_set).into_iter().filter(|p| !self.pieces.contains_key(p)).collect();
        if !missing.is_empty() {
            let music_dir = self.assets.as_ref().map(|a| a.join("music"));
            let asset_source = self.asset_source.clone();
            self.spawn_worker("sepulcra-music", move |tx| {
                let _ = tx.send(Loaded::Music(render_pieces(music_dir.as_ref(), asset_source.as_deref(), &missing)));
            });
        }
        let default_mood = self.music_set.default_mood.clone();
        self.set_mood(&default_mood, Some(BACK_TO_THEME));
    }

    /// Current music set id (`map1_set`, `map2_frost_set`, `map3_volcano_set`).
    pub fn music_set_id(&self) -> &str {
        &self.music_set.id
    }

    /// Current active music mood (`explore`, `combat`, `boss`, `victory`, `defeat`).
    pub fn mood(&self) -> &str {
        &self.current_mood
    }

    /// Stops any playing narrator babble voice and invalidates in-flight babble synthesis jobs.
    pub fn stop_babble(&mut self) {
        self.babble_gen = self.babble_gen.wrapping_add(1);
        if let (Some(a), Some(v)) = (&self.audio, self.babble_voice.take()) {
            a.stop(v, 0.1);
        }
    }

    /// Current babble generation (monotonic; bumped on every speak/stop/reset).
    pub fn babble_generation(&self) -> u64 {
        self.babble_gen
    }

    /// Synthesises deterministic narrator babble off the engine thread and plays it on
    /// `Bus::Voice` when ready (respects mute / disabled audio; zero simulation impact).
    pub fn speak_babble(&mut self, speaker_id: String, line_id: String, text: String, voice: Option<String>, manner: String) {
        self.stop_babble();
        if self.audio.is_none() || text.is_empty() {
            return;
        }
        let generation = self.babble_gen;
        self.spawn_worker("sepulcra-babble", move |tx| {
            let profile = voice.as_deref().and_then(BabbleProfile::preset).unwrap_or_default();
            let m = Manner::from_story_manner(&manner).unwrap_or(Manner::Neutral);
            let res = babble::synthesize(&speaker_id, &line_id, &text, &profile, m).map(|r| r.sound).map_err(|e| e.to_string());
            let _ = tx.send(Loaded::Babble(generation, res));
        });
    }

    /// Hot reload: renders the sounds and pieces named (file stems under `sounds/` and `music/`)
    /// again from `assets` on a worker thread; each replaces the old one when it lands (one that
    /// fails keeps the old), and a piece that is playing crossfades to its new render.
    pub fn reload(&mut self, assets: PathBuf, sounds: &[String], pieces: &[String]) {
        if self.audio.is_none() {
            return;
        }
        self.pending_sounds.extend(sounds.iter().filter(|n| RECIPES.iter().any(|(r, _)| r == n)).cloned());
        self.pending_pieces.extend(pieces.iter().filter(|n| PIECES.iter().any(|(p, _)| p == n)).cloned());
        self.reload_from = Some(assets);
        self.start_reload();
    }

    /// Starts the gathered reloads when no render is running.
    fn start_reload(&mut self) {
        if !self.loading.is_empty() || (self.pending_sounds.is_empty() && self.pending_pieces.is_empty()) {
            return;
        }
        let Some(assets) = self.reload_from.clone() else { return };
        let sounds: Vec<String> = std::mem::take(&mut self.pending_sounds).into_iter().collect();
        let pieces: Vec<String> = std::mem::take(&mut self.pending_pieces).into_iter().collect();
        self.spawn_worker("sepulcra-sounds", move |tx| {
            if !sounds.is_empty() {
                let mut out: Rendered = Vec::new();
                for name in sounds {
                    let r = std::fs::read_to_string(assets.join("sounds").join(format!("{name}.json"))).map_err(|e| e.to_string());
                    let n = if VARIED.contains(&name.as_str()) { VARIATIONS } else { 1 };
                    for variation in 0..n {
                        let s = r.clone().and_then(|t| specula_audio::load_recipe(&t, &RenderOptions { variation, ..RenderOptions::default() }).map_err(|e| e.to_string()));
                        out.push((name.clone(), s));
                    }
                }
                let _ = tx.send(Loaded::Sounds(out));
            }
            if !pieces.is_empty() {
                let _ = tx.send(Loaded::Music(render_pieces(Some(&assets.join("music")), None, &pieces)));
            }
        });
    }

    /// Picks up rendered sounds and music when they're ready (call once a frame or tick).
    pub fn poll(&mut self) {
        self.poll_loaded();
        // A render finished: start the reloads gathered meanwhile.
        self.start_reload();
    }

    fn poll_loaded(&mut self) {
        let mut i = 0;
        while i < self.loading.len() {
            match self.loading[i].try_recv() {
                Ok(Loaded::Sounds(rendered)) => {
                    // Reloaded sounds replace the old renders (all of a sound's variations at once).
                    let mut fresh: BTreeMap<String, Vec<Sound>> = BTreeMap::new();
                    for (name, r) in rendered {
                        match r {
                            Ok(s) => fresh.entry(name).or_default().push(s),
                            Err(e) => self.problem = Some(format!("sound {name}: {e}")),
                        }
                    }
                    let first = self.sounds.is_empty();
                    self.sounds.extend(fresh);
                    if first {
                        self.start_ambience();
                    }
                }
                Ok(Loaded::Music(pieces)) => {
                    let mut changed = Vec::new();
                    for (name, r) in pieces {
                        match r {
                            Ok(p) => {
                                self.pieces.insert(name.clone(), p);
                                changed.push(name);
                            }
                            Err(e) => self.problem = Some(format!("music {name}: {e}")),
                        }
                    }
                    // A piece that is playing changed: crossfade to the new render.
                    let playing = self.music.as_ref().map(|(_, n, _)| n.clone());
                    if playing.is_some_and(|p| changed.contains(&p)) {
                        let mood = self.current_mood.clone();
                        self.play_mood(&mood, Some(BACK_TO_THEME), true);
                    }
                }
                Ok(Loaded::Babble(generation, r)) => {
                    if generation != self.babble_gen {
                        continue;
                    }
                    match r {
                        Ok(sound) => {
                            if let Some(a) = &self.audio {
                                if let Some(v) = a.play(BY, &sound, PlayParams { bus: Bus::Voice, gain: 0.75, ..PlayParams::default() }) {
                                    self.babble_voice = Some(v);
                                    self.played += 1;
                                }
                            }
                        }
                        Err(e) => self.problem = Some(format!("babble: {e}")),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading.swap_remove(i);
                    continue;
                }
            }
        }
        // The mood the game wants, once its piece has rendered.
        if let Some((want_mood, fade)) = self.music_want.clone() {
            if let Some(cue) = self.resolve_cue(&want_mood) {
                let stem = piece_stem(&cue.source);
                if self.pieces.contains_key(stem) {
                    self.music_want = None;
                    let fade = if self.music.is_none() { MUSIC_FADE_IN } else { fade };
                    self.play_mood(&want_mood, Some(fade), false);
                }
            }
        }
    }

    fn resolve_cue(&self, mood: &str) -> Option<&specula_audio::music_set::MusicCue> {
        self.music_set
            .moods
            .get(mood)
            .or_else(|| if mood == "boss" { self.music_set.moods.get("combat") } else { None })
            .or_else(|| self.music_set.moods.get(&self.music_set.default_mood))
    }

    fn start_ambience(&mut self) {
        // The night: a quiet bed under everything.
        if let Some(s) = self.sounds.get("night_ambience").and_then(|v| v.first()).cloned() {
            if let Some(a) = &self.audio {
                self.ambience = a.play(BY, &s, PlayParams { bus: Bus::Ambience, gain: 0.55, looping: true, fade_in_s: 2.0, priority: 250, ..PlayParams::default() });
            }
        }
    }

    /// Crossfades the music to `mood` from the active `MusicSet`.
    fn play_mood(&mut self, mood: &str, fade_override: Option<f32>, force: bool) {
        let Some(cue) = self.resolve_cue(mood).cloned() else { return };
        let name = piece_stem(&cue.source);
        self.current_mood = cue.mood.clone();
        // If the same looping piece is already playing (e.g. Map 1's `explore` -> `combat`, both
        // pointing at `music/map1.json`), keep it running seamlessly without restarting.
        if !force && cue.looping && self.music.as_ref().is_some_and(|(_, cur, l)| cur == name && *l) {
            return;
        }
        let (Some(a), Some(piece)) = (&self.audio, self.pieces.get(name)) else { return };
        let from = self.music.as_ref().map(|(v, _, _)| *v);
        let fade = fade_override.unwrap_or_else(|| cue.crossfade_s.unwrap_or(self.music_set.default_crossfade_s));
        let params = cue.stream_params(self.music_set.default_crossfade_s);
        match a.crossfade(BY, from, Box::new(MusicSource::new(Arc::clone(piece), cue.looping)), params, fade) {
            Ok((voice, _)) => self.music = Some((voice, name.to_owned(), cue.looping)),
            // The old piece keeps playing and stays ours to stop (review: it was forgotten).
            Err(e) => self.problem = Some(format!("music {name}: {e}")),
        }
    }

    /// Transitions to `mood` (`explore`, `combat`, `boss`, `victory`, `defeat`): now if its piece
    /// is rendered, else as soon as it lands.
    pub fn set_mood(&mut self, mood: &str, fade_override: Option<f32>) {
        let Some(cue) = self.resolve_cue(mood).cloned() else { return };
        let stem = piece_stem(&cue.source);
        let fade = fade_override.unwrap_or_else(|| cue.crossfade_s.unwrap_or(self.music_set.default_crossfade_s));
        self.current_mood = cue.mood.clone();
        if self.pieces.contains_key(stem) {
            self.music_want = None;
            self.play_mood(mood, Some(fade), false);
        } else {
            self.music_want = Some((mood.to_owned(), fade));
        }
    }

    pub fn enabled(&self) -> bool {
        self.audio.is_some()
    }

    /// The master volume (settings), 0..1.
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        if let Some(a) = &self.audio {
            if let Err(e) = a.set_bus_gain(BY, Bus::Master, self.volume, 0.1) {
                self.problem = Some(format!("volume: {e}"));
            }
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// The ears follow the camera.
    pub fn listen(&self, camera: &Camera) {
        let Some(a) = &self.audio else { return };
        let f = camera.target - camera.eye;
        a.set_listener(Listener { position: arr(camera.eye), forward: arr(f), up: [0.0, 1.0, 0.0] });
    }

    fn play(&mut self, name: &'static str, now: f32, at: Option<Vec3>, gain: f32, bus: Bus) {
        let Some(a) = &self.audio else { return };
        if self.last.get(name).is_some_and(|&t| now - t < min_gap(name) && now >= t) {
            self.skipped += 1;
            return;
        }
        let Some(variants) = self.sounds.get(name).filter(|v| !v.is_empty()) else {
            self.skipped += 1;
            return;
        };
        self.counter = self.counter.wrapping_add(1);
        let sound = &variants[self.counter as usize % variants.len()];
        // The camera hovers 30-80 m over the slab: full volume within 25 m, fading out to 150.
        let spatial = at.map(|p| Spatial { position: arr(p), min_distance: 25.0, max_distance: 150.0, rolloff: 0.7, lowpass: true });
        if a.play(BY, sound, PlayParams { bus, gain, spatial, ..PlayParams::default() }).is_some() {
            self.played += 1;
            self.last.insert(name, now);
        }
    }

    /// A UI sound (click, error).
    pub fn ui(&mut self, name: &'static str, now: f32) {
        self.play(name, now, None, 0.8, Bus::Ui);
    }

    /// Sounds for one tick's events. `anchor` places a cell; `stone_at` names the stone kind
    /// standing on a cell; `enemy_at` locates an enemy for elemental SFX spatialization.
    #[allow(clippy::too_many_arguments)]
    pub fn events(
        &mut self,
        events: &[Event],
        content: &Content,
        now: f32,
        anchor: &dyn Fn(CellId) -> Vec3,
        stone_at: &dyn Fn(CellId) -> Option<u8>,
        enemy_at: &dyn Fn(u32) -> Option<Vec3>,
    ) {
        if self.audio.is_none() {
            return;
        }
        let pos = |p: sepulcra::Pos| {
            let [x, y, z] = p.to_f32();
            Vec3::new(x, y, z)
        };
        for ev in events {
            match *ev {
                Event::Shot { stone, .. } => {
                    let name = match stone_at(stone).map(|k| content.stones[usize::from(k)].id.as_str()) {
                        Some("sky_obelisk" | "frost_obelisk" | "volcanic_obelisk") => "obelisk_zap",
                        Some("brazier" | "volcanic_brazier" | "rogus") => "brazier_whoosh",
                        Some("siphon_monolith") => "siphon_cryo",
                        Some("astral_mortar") => "astral_mortar_blast",
                        _ => "bolt_fire",
                    };
                    self.play(name, now, Some(anchor(stone)), 0.6, Bus::Sfx);
                }
                Event::Pulsed { stone, affected } => {
                    let stone_def = stone_at(stone).and_then(|k| content.stones.get(usize::from(k)));
                    let is_reliquary = stone_def.is_some_and(|d| d.id == "reliquary_beacon");
                    let is_sylva = stone_def.is_some_and(|d| d.tiers.iter().any(|t| t.el.ward_roots));
                    if is_reliquary {
                        self.play("reliquary_chime", now, Some(anchor(stone)), 0.7, Bus::Sfx);
                    } else if is_sylva {
                        self.play("sylva_ward", now, Some(anchor(stone)), 0.7, Bus::Sfx);
                    } else if affected > 0 {
                        self.play("pillar_pulse", now, Some(anchor(stone)), 0.6, Bus::Sfx);
                    }
                }
                Event::Exploded { pos: p, .. } => self.play("bolt_hit", now, Some(pos(p)), 0.9, Bus::Sfx),
                Event::Hit { .. } => {}
                Event::Died { kind, pos: p, .. } => {
                    let name = match content.enemy(kind).id.as_str() {
                        "runner" | "frost_stalker" | "cinder_hound" | "blight_hound" => "runner_death",
                        "wraith" | "glacial_wyvern" | "ember_wyvern" | "hollow_seraph" => "wraith_death",
                        "colossus" | "frost_titan" | "obsidian_colossus" | "ossuary_archon" => "colossus_collapse",
                        _ => "shambler_death",
                    };
                    self.play(name, now, Some(pos(p)), 0.8, Bus::Sfx);
                }
                Event::StonePlaced { cell, stone } => {
                    self.play("stone_place", now, Some(anchor(cell)), 1.0, Bus::Sfx);
                    if content.stone(stone).tiers.first().is_some_and(|t| t.el.ward_roots) {
                        self.play("sylva_ward", now, Some(anchor(cell)), 0.85, Bus::Sfx);
                    }
                }
                Event::StoneUpgraded { cell, .. } => self.play("upgrade_chime", now, Some(anchor(cell)), 1.0, Bus::Sfx),
                Event::StoneSold { cell, .. } | Event::WallRemoved { cell, .. } => self.play("sell", now, Some(anchor(cell)), 1.0, Bus::Sfx),
                Event::WallPlaced { cell } => self.play("wall_place", now, Some(anchor(cell)), 1.0, Bus::Sfx),
                Event::WallDamaged { cell, .. } => self.play("wall_hit", now, Some(anchor(cell)), 0.8, Bus::Sfx),
                Event::WallBroken { cell } => self.play("wall_broken", now, Some(anchor(cell)), 1.0, Bus::Sfx),
                // ---- Elemental SFX (Maps 2 & 3) ----
                Event::Frozen { enemy } => self.play("gelu_freeze", now, enemy_at(enemy), 0.75, Bus::Sfx),
                Event::Shattered { enemy, .. } => self.play("gelu_shatter", now, enemy_at(enemy), 0.85, Bus::Sfx),
                Event::Struck { stone, link: 0, .. } => self.play("fulmen_strike", now, Some(anchor(stone)), 0.8, Bus::Sfx),
                Event::Gusted { stone, .. } => self.play("ventus_gust", now, Some(anchor(stone)), 0.85, Bus::Sfx),
                Event::Heaved { stone, .. } => self.play("saxum_heave", now, Some(anchor(stone)), 0.9, Bus::Sfx),
                Event::Detonated { pos: p, .. } => self.play("tumidus_burst", now, Some(pos(p)), 0.95, Bus::Sfx),
                Event::RootIgnited(cell) => self.play("root_ignite", now, Some(anchor(cell)), 0.8, Bus::Sfx),
                Event::WaveStarted { wave, .. } => {
                    self.play("wave_start", now, None, 0.7, Bus::Ui);
                    if is_boss_wave(content, wave) {
                        // The boss wakes: the music ducks under its call (the voice bus) and
                        // crossfades into the boss mood (or stays combat on Map 1).
                        self.play("boss_call", now, None, 1.0, Bus::Voice);
                        self.set_mood("boss", None);
                    } else {
                        self.set_mood("combat", None);
                    }
                }
                Event::WaveCleared { .. } => self.play("wave_cleared", now, None, 0.7, Bus::Ui),
                Event::TombstonesLost { .. } => self.play("tombstone_lost", now, None, 0.8, Bus::Ui),
                Event::Won => {
                    self.play("victory", now, None, 0.9, Bus::Voice);
                    self.set_mood("victory", Some(CUE_CROSSFADE));
                }
                Event::Lost => {
                    self.play("defeat", now, None, 0.9, Bus::Voice);
                    self.set_mood("defeat", Some(CUE_CROSSFADE));
                }
                _ => {}
            }
        }
    }

    /// Keeps one crackling loop on every brazier (`fires`: cell and where its flame is).
    pub fn fires(&mut self, fires: &[(CellId, Vec3)]) {
        let Some(a) = &self.audio else { return };
        // Fires that went out (sold): stop their crackle. No allocation per frame.
        self.crackles.retain(|c, v| {
            let lit = fires.iter().any(|(f, _)| f == c);
            if !lit {
                a.stop(*v, 0.3);
            }
            lit
        });
        let Some(sound) = self.sounds.get("brazier_crackle_loop").and_then(|v| v.first()) else { return };
        for &(cell, at) in fires {
            if self.crackles.contains_key(&cell) {
                continue;
            }
            let spatial = Some(Spatial { position: arr(at), min_distance: 12.0, max_distance: 90.0, rolloff: 1.0, lowpass: true });
            if let Some(v) = a.play(BY, sound, PlayParams { bus: Bus::Ambience, gain: 0.5, looping: true, fade_in_s: 0.5, spatial, ..PlayParams::default() }) {
                self.crackles.insert(cell, v);
            }
        }
    }

    /// Stops every sound but the ambience, and brings the current music set's explore mood back.
    pub fn reset(&mut self) {
        self.stop_babble();
        if let Some(a) = &self.audio {
            for (_, v) in std::mem::take(&mut self.crackles) {
                a.stop(v, 0.2);
            }
            a.stop_all(Some(Bus::Sfx), 0.2);
            a.stop_all(Some(Bus::Voice), 0.2);
        }
        if self.audio.is_some() {
            let mood = self.music_set.default_mood.clone();
            self.set_mood(&mood, Some(BACK_TO_THEME));
        }
    }

    /// For `play_state`: what the game has loaded and played (the engine's `audio_*` tools say
    /// what was heard).
    pub fn to_json(&self) -> Json {
        let Some(a) = &self.audio else {
            return Json::obj([("off", Json::from(self.problem.as_deref().unwrap_or("off")))]);
        };
        let s = a.summary_json();
        Json::obj([
            ("backend", s.get("backend").cloned().unwrap_or(Json::Null)),
            ("sounds", Json::from(self.sounds.len())),
            ("music_pieces", Json::from(self.pieces.len())),
            ("music", self.music.as_ref().map_or(Json::Null, |(_, n, _)| Json::from(n.as_str()))),
            ("music_set", Json::from(self.music_set.id.as_str())),
            ("mood", Json::from(self.current_mood.as_str())),
            ("loading", Json::from(!self.loading.is_empty())),
            ("voices", s.get("voices").cloned().unwrap_or(Json::Null)),
            ("played", Json::from(self.played)),
            ("skipped", Json::from(self.skipped)),
            ("volume", Json::from(self.volume)),
            ("problem", self.problem.as_deref().map_or(Json::Null, Json::from)),
        ])
    }
}

/// Whether wave `wave` (1-based, as `WaveStarted` counts) brings a boss enemy (summoner or
/// heavy tombstone drain: Colossus, Frost Titan, Obsidian Colossus).
fn is_boss_wave(content: &Content, wave: u16) -> bool {
    let Some(w) = content.waves.get(usize::from(wave).wrapping_sub(1)) else { return false };
    w.groups.iter().any(|g| {
        let def = content.enemy(g.enemy);
        def.summon.is_some() || def.tombstones >= 3
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boss_wave_is_the_colossus_wave() {
        for map_id in ["map_1", "map_2", "map_3", "map_4"] {
            let c = sepulcra::MapCatalog::load_builtin(map_id).unwrap();
            let boss: Vec<u16> = (1..=c.waves.len() as u16).filter(|&w| is_boss_wave(&c, w)).collect();
            assert_eq!(boss, vec![c.waves.len() as u16], "{map_id}: last wave is the boss wave");
            assert!(!is_boss_wave(&c, 0) && !is_boss_wave(&c, 999));
        }
    }

    #[test]
    fn the_built_in_music_and_sounds_parse() {
        for (name, text) in PIECES {
            let m = Music::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(m.name, name);
        }
        for (path, text) in MUSIC_SETS {
            let set = MusicSet::parse(text).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert!(!set.moods.is_empty(), "{path}");
        }
        for (name, text) in RECIPES {
            assert_eq!(specula_audio::Recipe::parse(text).unwrap_or_else(|e| panic!("{name}: {e}")).name, name);
        }
    }

    #[test]
    fn off_engines_make_every_call_a_no_op() {
        let mut s = Sfx::start(AudioService::off("headless"), None);
        assert!(!s.enabled());
        s.poll();
        s.reset();
        s.ui("ui_click", 0.0);
        assert!(s.to_json().get("off").is_some());
    }
}
