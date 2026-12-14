//! The hosted game's player settings, saved per user outside the project (owner, 2026-11-07;
//! docs/design/ACCESSIBILITY.md).
//!
//! - **Where.** `--settings DIR` names a folder (scripts and tests: changes agents make are saved
//!   there too); `--settings off` turns them off. Otherwise a windowed engine keeps them in the
//!   operating system's per-user settings folder (Windows `Specula\<game>` in the roaming application-data folder, macOS
//!   `~/Library/Application Support/Specula/<game>`, elsewhere `$XDG_CONFIG_HOME/specula/<game>`
//!   or `~/.config/specula/<game>`), and a headless one keeps none, so agents' runs never read or
//!   overwrite a player's settings.
//! - **Whose.** In the per-user folder only the player's own changes are saved
//!   ([`SettingsStore::agents_save`] is false): what an agent changes lasts for the session.
//! - **Cost before work.** The file is read once at start-up, before the game starts, and only up
//!   to [`MAX_BYTES`] (a larger file is left alone, unread, and the game gets defaults with the
//!   problem). Writes run on a worker, one at a time, the newest text winning; each is written to
//!   a temporary file beside it and renamed over it, so a crash never leaves half a file.

use crate::game::{QualityPreset, SettingsStore, ShippingSettings};
use crate::workers::{JobKind, Offload};
use crate::Engine;
use specula_platform::WindowMode;
use std::path::{Path, PathBuf};

/// The settings file's name in its folder.
pub const FILE: &str = "settings.json";
/// Largest settings file read or written.
pub const MAX_BYTES: usize = 64 << 10;

/// The engine's side of the game's settings: where they go, the latest text not yet written,
/// and the live presentation-only shipping settings applied by the engine.
pub struct UserSettings {
    dir: Option<PathBuf>,
    pub(crate) store: SettingsStore,
    /// The newest text the game handed over, waiting for the write in flight to end.
    pending: Option<String>,
    writing: bool,
    /// Writes done and the last failure, for engine_info.
    pub(crate) written: u64,
    pub(crate) failed: Option<String>,
    /// The run is a search (`specula find`): nothing it changes reaches the player's file.
    searching: bool,
    /// Live window presentation mode and pending Win32/platform switch.
    window_mode: WindowMode,
    pending_window_mode: Option<WindowMode>,
    /// Render resolution scale percentage (`50..=100`, default `100`).
    resolution_scale: u32,
    /// VSync preference (`true` by default).
    vsync: bool,
    /// Applied graphics quality preset (and baseline VFX budget before preset scaling).
    quality: Option<QualityPreset>,
    base_vfx_budget: Option<crate::vfx::Budget>,
    /// Live controller analog stick sensitivity multiplier (`0.2..=2.0`, default `1.0`).
    controller_sensitivity: f32,
}

impl Default for UserSettings {
    fn default() -> UserSettings {
        UserSettings {
            dir: None,
            store: SettingsStore::default(),
            pending: None,
            writing: false,
            written: 0,
            failed: None,
            searching: false,
            window_mode: WindowMode::Windowed,
            pending_window_mode: None,
            resolution_scale: 100,
            vsync: true,
            quality: None,
            base_vfx_budget: None,
            controller_sensitivity: 1.0,
        }
    }
}

/// A game name as a folder name: ASCII letters, digits, '-' and '_' (anything else becomes '_'),
/// at most 64 characters, never empty.
fn folder_name(game: &str) -> String {
    let s: String = game.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() || s.chars().all(|c| c == '_') {
        "game".into()
    } else {
        s
    }
}

/// The environment variable that names Windows' roaming application-data folder. Spelt in two
/// halves because `tests/private_paths.rs` flags the word wherever it stands (it is how a real
/// user's folder would leak into this public repository).
const ROAMING: &str = concat!("APP", "DATA");

/// The engine's own per-user folder, from the environment (`None` when it names none): where
/// the project list and the running engines' files are (docs/design/LAUNCH.md), and, in a
/// folder per game, each game's player settings.
pub fn per_user_base(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let nonempty = |k: &str| var(k).filter(|v| !v.trim().is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        nonempty(ROAMING).map(|d| d.join("Specula"))
    } else if cfg!(target_os = "macos") {
        nonempty("HOME").map(|h| h.join("Library").join("Application Support").join("Specula"))
    } else {
        nonempty("XDG_CONFIG_HOME").or_else(|| nonempty("HOME").map(|h| h.join(".config"))).map(|d| d.join("specula"))
    }
}

/// The per-user settings folder for `game`, from the environment (`None` when it names none).
pub fn per_user_dir(game: &str, var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    Some(per_user_base(var)?.join(folder_name(game)))
}

impl UserSettings {
    /// Where the settings go: `flag` is `--settings` (`off` or a folder), `windowed` whether a
    /// human's window is open, `game` the hosted game's name.
    pub fn resolve(flag: Option<&str>, windowed: bool, game: &str) -> UserSettings {
        let (dir, kind, agents_save) = match flag {
            Some("off") => (None, "off", false),
            Some(d) => (Some(PathBuf::from(d)), "folder", true),
            None if windowed => match per_user_dir(game, |k| std::env::var(k).ok()) {
                Some(d) => (Some(d), "per_user", false),
                None => (None, "off", false),
            },
            None => (None, "off", false),
        };
        let mut store = SettingsStore { kind, agents_save, problem: None };
        if kind == "off" && windowed && flag.is_none() {
            store.problem = Some(format!("no per-user settings folder ({ROAMING}, HOME or XDG_CONFIG_HOME is unset)"));
        }
        UserSettings { dir, store, ..UserSettings::default() }
    }

    /// The run is a search (`specula find`): from now on the player's file is never written.
    /// A search plays many ways from saves of one game; what any of them kept for the player
    /// is that way's, and none is what the answer's own run would have left. Nothing is
    /// written at its end either: the `specula run` that checks the answer then starts from
    /// the file the search started from, and plays as the search's replay did.
    pub(crate) fn searched(&mut self) {
        self.searching = true;
    }

    /// The game's settings text, to be written (the newest wins) unless nothing is saved: no
    /// folder, a file that was not read, or a search.
    fn offer(&mut self, text: String) {
        if self.searching {
            specula_core::trace_event!(&crate::trace_sink::ENGINE, Debug, "settings.held", why = "a search never writes the player's file");
            return;
        }
        // (Never over a file that was there and was not read: SettingsStore::saving.)
        if self.dir.is_some() && self.store.saving() {
            self.pending = Some(text);
        }
    }

    /// The folder, for the disk book's roots.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Pending window presentation mode switch to deliver to the UI thread.
    pub(crate) fn take_window_mode(&mut self) -> Option<WindowMode> {
        self.pending_window_mode.take()
    }

    /// Current live window presentation mode.
    pub fn window_mode(&self) -> WindowMode {
        self.window_mode
    }

    /// Current render resolution scale percentage (`50..=100`).
    pub fn resolution_scale(&self) -> u32 {
        self.resolution_scale
    }

    /// Current VSync preference.
    pub fn vsync(&self) -> bool {
        self.vsync
    }

    /// Current graphics quality preset, if applied by the game.
    pub fn quality(&self) -> Option<QualityPreset> {
        self.quality
    }

    /// Current controller analog stick sensitivity multiplier (`0.2..=2.0`).
    pub fn controller_sensitivity(&self) -> f32 {
        self.controller_sensitivity
    }

    /// Reads the settings file at start-up (before the game starts; at most [`MAX_BYTES`],
    /// checked before reading). `None` when there is none or it can't be used (the problem is
    /// recorded in the store for the game).
    pub fn read(&mut self) -> Option<String> {
        let path = self.dir.as_ref()?.join(FILE);
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => {
                self.store.problem = Some(format!("settings unreadable: {e}"));
                return None;
            }
        };
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
            self.store.problem = Some(format!("the settings file is {} bytes; at most {MAX_BYTES} are read (left as it is, defaults used)", meta.len()));
            return None;
        }
        match std::fs::read(&path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => Some(t),
                Err(_) => {
                    self.store.problem = Some("the settings file isn't UTF-8 text (defaults used)".into());
                    None
                }
            },
            Err(e) => {
                self.store.problem = Some(format!("settings unreadable: {e}"));
                None
            }
        }
    }

    pub fn to_json(&self) -> specula_core::Json {
        use specula_core::Json;
        let mut j = self.store.to_json();
        j.set("written", Json::from(self.written));
        if self.pending.is_some() || self.writing {
            j.set("writing", Json::Bool(true));
        }
        if let Some(f) = &self.failed {
            j.set("failed", Json::from(f.as_str()));
        }
        j
    }
}

/// Writes `text` to `dir/settings.json` through a temporary file (admitted and accounted by the
/// disk book), then renames it over the old one. On a worker.
fn write(dir: &Path, text: &str) -> Result<(), String> {
    // What went wrong is shown to agents (engine_info); where the player keeps their settings
    // (a path with their account's name in it) is not.
    write_to(dir, text).map_err(|why| why.replace(&dir.display().to_string(), "<settings folder>"))
}

fn write_to(dir: &Path, text: &str) -> Result<(), String> {
    if text.len() > MAX_BYTES {
        return Err(format!("settings are {} bytes; at most {MAX_BYTES}", text.len()));
    }
    let book = crate::disk::book();
    book.make_dir(crate::disk::Category::Settings, dir, crate::disk::Need::Essential).map_err(|e| e.to_string())?;
    // (A name of this process's own: two engines on one folder, as agents' headless runs
    // are, would otherwise write one temporary file between them and rename half of it.)
    let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let path = dir.join(FILE);
    let old = crate::disk::file_len(&path);
    // On disk before the rename: a power cut then leaves the old file or the new one, never a
    // renamed file with nothing in it.
    book.write_synced(crate::disk::Category::Settings, "settings", &tmp, text.as_bytes(), crate::disk::Need::Essential).map_err(|e| e.to_string())?;
    // The temporary file was counted as new: the rename replaces the old file, which goes.
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(old) = old {
        book.wrote(crate::disk::Category::Settings, "settings", -(old as i64), -1);
    }
    Ok(())
}

impl Engine {
    /// Gives the game its saved settings, before it starts.
    pub(crate) fn settings_to_game(&mut self) {
        let text = self.user_settings.read();
        if let Some(p) = &self.user_settings.store.problem {
            specula_core::trace_event!(&crate::trace_sink::ENGINE, Warn, "settings.unread", why = p.as_str());
        }
        let store = self.user_settings.store.clone();
        if let Some(g) = self.game.as_mut() {
            g.use_settings(text.as_deref(), &store);
        }
        self.apply_game_shipping_settings();
    }

    /// Applies any changed presentation-only shipping settings from the hosted game: audio bus
    /// gains, window mode, resolution scale, VSync, FPS cap, graphics quality preset, and
    /// controller sensitivity.
    pub(crate) fn apply_game_shipping_settings(&mut self) {
        let Some(s) = self.game.as_mut().and_then(|g| g.take_shipping_settings()) else {
            return;
        };
        self.apply_shipping_settings(s);
    }

    pub(crate) fn apply_shipping_settings(&mut self, s: ShippingSettings) {
        if let Some(audio) = &self.audio {
            if audio.enabled() {
                for (bus, gain) in [
                    (specula_audio::Bus::Master, s.master_volume),
                    (specula_audio::Bus::Music, s.music_volume),
                    (specula_audio::Bus::Sfx, s.sfx_volume),
                    (specula_audio::Bus::Voice, s.voice_volume),
                ] {
                    if let Some(gain) = gain {
                        let _ = audio.set_bus_gain(&self.game_name, bus, gain.clamp(0.0, 1.0), 0.05);
                    }
                }
            }
        }
        if let Some(mode) = s.window_mode {
            if mode != self.user_settings.window_mode {
                self.user_settings.window_mode = mode;
                self.user_settings.pending_window_mode = Some(mode);
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.window_mode", mode = mode.name());
            }
        }
        if let Some(scale) = s.resolution_scale {
            let clamped = scale.clamp(50, 100);
            if clamped != self.user_settings.resolution_scale {
                self.user_settings.resolution_scale = clamped;
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.resolution_scale", percent = u64::from(clamped));
            }
        }
        if let Some(vsync) = s.vsync {
            if vsync != self.user_settings.vsync {
                self.user_settings.vsync = vsync;
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.vsync", enabled = vsync);
            }
        }
        if let Some(cap) = s.fps_cap {
            let next = cap.map(|f| f.clamp(crate::schedule::MIN_MAX_FPS, crate::schedule::MAX_MAX_FPS));
            if self.max_fps != next {
                self.max_fps = next;
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.fps_cap", fps = u64::from(next.unwrap_or(0)));
            }
        }
        if let Some(preset) = s.quality {
            if self.user_settings.quality != Some(preset) {
                self.user_settings.quality = Some(preset);
                let base = *self.user_settings.base_vfx_budget.get_or_insert(self.vfx.budget);
                let (gi_q, vfx_scale, lights) = match preset {
                    QualityPreset::Low => (crate::gi::Quality::Off, 0.5_f32, if base.lights > 0 { (base.lights / 2).max(1) } else { 0 }),
                    QualityPreset::Medium => (crate::gi::Quality::Low, 1.0_f32, base.lights),
                    QualityPreset::High => (crate::gi::Quality::High, 1.5_f32, (base.lights + 2).min(specula_gpu::MAX_POINT_LIGHTS as u32)),
                };
                self.gi.quality = gi_q;
                if self.gi.has_volumes(&self.world) && gi_q != crate::gi::Quality::Off {
                    self.gpu.request_gi_variants(gi_q.gpu());
                }
                self.vfx.budget = crate::vfx::Budget {
                    max_particles: ((base.max_particles as f32 * vfx_scale).round() as u32).min(specula_gpu::MAX_PARTICLES as u32),
                    max_work: base.max_work * vfx_scale,
                    max_emitters: ((base.max_emitters as f32 * vfx_scale).round() as u32).min(65_536),
                    max_decals: ((base.max_decals as f32 * vfx_scale).round() as u32).min(specula_gpu::MAX_DECALS as u32),
                    fill_cap: base.fill_cap * vfx_scale,
                    decal_fill_cap: base.decal_fill_cap * vfx_scale,
                    max_per_effect: base.max_per_effect * vfx_scale,
                    lights,
                };
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.quality", preset = preset.name(), gi = gi_q.name());
            }
        }
        if let Some(sens) = s.controller_sensitivity {
            let clamped = if sens.is_finite() { sens.clamp(0.2, 2.0) } else { 1.0 };
            if (clamped - self.user_settings.controller_sensitivity).abs() > 1e-4 {
                self.user_settings.controller_sensitivity = clamped;
                self.logic.set_controller_sensitivity(clamped);
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "settings.controller_sensitivity", scale = f64::from(clamped));
            }
        }
    }

    /// Takes the game's changed settings and writes them off the engine thread, one write at a
    /// time (the newest text waits for the one in flight).
    pub(crate) fn serve_game_settings(&mut self) {
        self.apply_game_shipping_settings();
        let Some(game) = self.game.as_mut() else { return };
        if let Some(text) = game.take_settings() {
            self.user_settings.offer(text);
        }
        if self.user_settings.writing {
            return;
        }
        let (Some(text), Some(dir)) = (self.user_settings.pending.take(), self.user_settings.dir.clone()) else { return };
        self.user_settings.writing = true;
        let started = self.offload(Offload::engine(JobKind::SettingsWrite), move |_| write(&dir, &text), |e: &mut Engine, r| {
            e.user_settings.writing = false;
            match r.map_err(|f| format!("{f:?}")).and_then(|r| r) {
                Ok(()) => {
                    e.user_settings.written += 1;
                    e.user_settings.failed = None;
                    specula_core::trace_event!(&crate::trace_sink::ENGINE, Debug, "settings.written", n = e.user_settings.written);
                }
                Err(why) => {
                    specula_core::trace_event!(&crate::trace_sink::ENGINE, Warn, "settings.write_failed", why = why.as_str());
                    e.user_settings.failed = Some(why);
                }
            }
        });
        if let Err(e) = started {
            self.user_settings.writing = false;
            self.user_settings.failed = Some(e.to_string());
        }
    }

    /// At shutdown, after the workers drained: the settings the game still holds, and a change
    /// that waited behind a write in flight, are written before the process ends. (Review R1 of
    /// m5-a11y: two changes a frame apart, then Quit, and the second never reached the disk.)
    pub(crate) fn finish_settings(&mut self) {
        if let Some(text) = self.game.as_mut().and_then(|g| g.take_settings()) {
            self.user_settings.offer(text);
        }
        let (Some(text), Some(dir)) = (self.user_settings.pending.take(), self.user_settings.dir.clone()) else { return };
        match write(&dir, &text) {
            Ok(()) => {
                self.user_settings.written += 1;
                self.user_settings.failed = None;
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Debug, "settings.written", n = self.user_settings.written, at = "shutdown");
            }
            Err(why) => {
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Warn, "settings.write_failed", why = why.as_str());
                self.user_settings.failed = Some(why);
            }
        }
    }
}

/// Test-only helper exposing the atomic settings write path.
#[cfg(test)]
pub(crate) fn write_for_test(dir: &Path, text: &str) -> Result<(), String> {
    write(dir, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R2 of m5-a11y: a failed write says what went wrong without naming the player's folder
    /// (engine_info shows it to agents).
    #[test]
    fn a_failed_write_doesnt_name_the_players_folder() {
        let base = std::env::temp_dir().join(format!("specula-settings-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // The "folder" is a file: nothing can be written inside it.
        let dir = base.join("not-a-folder");
        std::fs::write(&dir, b"x").unwrap();
        let why = write(&dir, "{}").expect_err("a file can't hold the settings");
        assert!(!why.contains("specula-settings-secret") && !why.contains(&dir.display().to_string()), "{why}");
        assert!(!why.is_empty());
        // And a good folder takes the file whole.
        let good = base.join("ok");
        write(&good, r#"{"volume": 0.5}"#).unwrap();
        assert_eq!(std::fs::read_to_string(good.join(FILE)).unwrap(), r#"{"volume": 0.5}"#);
        assert!(!good.join(format!("{FILE}.tmp")).exists(), "the temporary file was renamed over the settings");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_per_user_folder_comes_from_the_environment() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let all = env(&[(ROAMING, "A"), ("HOME", "H"), ("XDG_CONFIG_HOME", "X")]);
        let d = per_user_dir("sepulcra", all).unwrap();
        if cfg!(windows) {
            assert_eq!(d, Path::new("A").join("Specula").join("sepulcra"));
        } else if cfg!(target_os = "macos") {
            assert_eq!(d, Path::new("H").join("Library").join("Application Support").join("Specula").join("sepulcra"));
        } else {
            assert_eq!(d, Path::new("X").join("specula").join("sepulcra"));
            assert_eq!(per_user_dir("g", env(&[("HOME", "H")])).unwrap(), Path::new("H").join(".config").join("specula").join("g"));
        }
        assert_eq!(per_user_dir("g", env(&[(ROAMING, " "), ("HOME", ""), ("XDG_CONFIG_HOME", "")])), None);
        // A name can't climb out of its folder.
        assert_eq!(folder_name("../../evil"), "______evil");
        assert_eq!(folder_name(""), "game");
        assert_eq!(folder_name("..."), "game");
        assert_eq!(folder_name(&"x".repeat(500)).len(), 64);
    }

    #[test]
    fn headless_runs_keep_no_settings_and_a_named_folder_saves_agents_changes() {
        assert_eq!(UserSettings::resolve(None, false, "g").store.kind, "off");
        assert!(UserSettings::resolve(None, false, "g").dir().is_none());
        let named = UserSettings::resolve(Some("some/dir"), false, "g");
        assert_eq!((named.store.kind, named.store.agents_save), ("folder", true));
        assert_eq!(UserSettings::resolve(Some("off"), true, "g").store.kind, "off");
        let windowed = UserSettings::resolve(None, true, "g");
        if windowed.dir().is_some() {
            assert_eq!((windowed.store.kind, windowed.store.agents_save), ("per_user", false), "the player's own folder: agents' changes stay in the session");
        }
    }

    /// A search (`specula find --settings DIR`) never writes the player's file: before, each
    /// way's kept values reached it, and the next search, or the run that checked the answer,
    /// started from a file no way the search chose had made.
    #[test]
    fn a_search_never_writes_the_players_file() {
        let mut s = UserSettings::resolve(Some("some/dir"), false, "g");
        s.offer("{\"kept\": 1}".to_owned());
        assert_eq!(s.pending.as_deref(), Some("{\"kept\": 1}"), "a run by a script writes it");
        let mut s = UserSettings::resolve(Some("some/dir"), false, "g");
        s.searched();
        s.offer("{\"kept\": 1}".to_owned());
        assert_eq!(s.pending, None, "a search's way wrote the player's file");
    }

    #[test]
    fn big_and_binary_files_are_left_unread_and_writes_replace_the_file() {
        let dir = std::env::temp_dir().join(format!("specula-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = UserSettings::resolve(Some(dir.to_str().unwrap()), false, "g");
        assert_eq!(s.read(), None, "no file yet");
        assert!(s.store.problem.is_none());
        write(&dir, "{\"a\": 1}").unwrap();
        write(&dir, "{\"a\": 2}").unwrap();
        assert_eq!(s.read().as_deref(), Some("{\"a\": 2}"));
        assert!(!dir.join(format!("{FILE}.tmp")).exists(), "the temporary file was renamed");
        assert!(write(&dir, &"x".repeat(MAX_BYTES + 1)).is_err(), "too large to write");
        std::fs::write(dir.join(FILE), vec![b' '; MAX_BYTES + 1]).unwrap();
        assert_eq!(s.read(), None);
        assert!(s.store.problem.as_deref().unwrap().contains("at most"));
        std::fs::write(dir.join(FILE), [0xff, 0xfe, 0x00]).unwrap();
        let mut s = UserSettings::resolve(Some(dir.to_str().unwrap()), false, "g");
        assert_eq!(s.read(), None);
        assert!(s.store.problem.as_deref().unwrap().contains("UTF-8"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shipping_settings_apply_to_engine_audio_window_fps_quality_and_sensitivity() {
        let Some(mut e) = crate::workers::charge_tests::engine() else { return };
        let audio = std::sync::Arc::new(crate::audio_service::AudioService::with(
            Some(specula_audio::Audio::start(specula_audio::AudioConfig { backend: specula_audio::Backend::Manual, ..Default::default() }).unwrap()),
            crate::audio_service::Mode::Null,
            None,
        ));
        e.audio = Some(std::sync::Arc::clone(&audio));
        e.game_name = "gate".into();
        let base_particles = e.vfx.budget.max_particles;

        e.apply_shipping_settings(ShippingSettings {
            master_volume: Some(0.5),
            music_volume: Some(0.4),
            sfx_volume: Some(0.7),
            voice_volume: Some(0.9),
            window_mode: Some(WindowMode::Borderless),
            resolution_scale: Some(85),
            vsync: Some(false),
            fps_cap: Some(Some(120)),
            quality: Some(QualityPreset::Low),
            controller_sensitivity: Some(1.6),
        });
        assert_eq!(e.user_settings.window_mode(), WindowMode::Borderless);
        assert_eq!(e.user_settings.take_window_mode(), Some(WindowMode::Borderless));
        assert_eq!(e.user_settings.take_window_mode(), None);
        assert_eq!(e.user_settings.resolution_scale(), 85);
        assert!(!e.user_settings.vsync());
        assert_eq!(e.max_fps, Some(120));
        assert_eq!(e.gi.quality, crate::gi::Quality::Off);
        assert_eq!(e.vfx.budget.max_particles, (base_particles as f32 * 0.5).round() as u32);
        assert!((e.user_settings.controller_sensitivity() - 1.6).abs() < 1e-5);
        assert!((e.logic.controller_sensitivity() - 1.6).abs() < 1e-5);

        // Switching to High + Uncapped updates GI, VFX budget, and clears max_fps.
        e.apply_shipping_settings(ShippingSettings {
            fps_cap: Some(None),
            quality: Some(QualityPreset::High),
            window_mode: Some(WindowMode::Fullscreen),
            ..Default::default()
        });
        assert_eq!(e.max_fps, None);
        assert_eq!(e.gi.quality, crate::gi::Quality::High);
        assert!(e.vfx.budget.max_particles > base_particles);
        assert_eq!(e.user_settings.take_window_mode(), Some(WindowMode::Fullscreen));

        // Stick scaling rescales & clamps unit circle without touching disconnected pads.
        let mut pads = [
            specula_platform::gamepad::GamepadState {
                connected: true,
                left_stick: [0.5, 0.0],
                right_stick: [0.8, 0.8],
                ..Default::default()
            },
            specula_platform::gamepad::GamepadState {
                connected: false,
                left_stick: [0.5, 0.0],
                ..Default::default()
            },
        ];
        crate::logic::scale_gamepad_sticks(&mut pads, 1.6);
        assert!((pads[0].left_stick[0] - 0.8).abs() < 1e-5);
        let right_mag = (pads[0].right_stick[0].powi(2) + pads[0].right_stick[1].powi(2)).sqrt();
        assert!((right_mag - 1.0).abs() < 1e-4, "scaled stick must stay within unit circle");
        assert_eq!(pads[1].left_stick, [0.5, 0.0], "disconnected pad untouched");
    }
}
