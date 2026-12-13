//! Save games for Sepulcra (docs/design/SAVES.md): the game's part of a save, and the pause
//! menu's Save and Load.
//!
//! The game's section holds what the engine can't see: the simulation [`State`] (its own
//! versioned codec in `sepulcra::sim`), the run's recording (every applied command and its
//! tick), the build order being followed, and the game's own pause and speed (they decide how
//! many simulation steps a tick takes). The world, the clock and physics are the engine's part.
//! Presentation is rebuilt from the state, adopting the entities the saved world holds.
//!
//! Players save and load from the pause menu's Save / Load screen (Escape or the pad's Start:
//! menus work with a pad, a mouse, touch or keys, F6): three slots (`sepulcra_slot_1..3`) with
//! what each holds (wave, tombstones, time played, when), saving over, loading and deleting each
//! asking first, plus two autosaves (`sepulcra_autosave_1..2`) written in turn as each wave
//! starts (on by default with a window, off headless; Settings switches it). Saves and loads run
//! in the background: the screen says "Saving..." and a toast says how it went. Agents use
//! `save_write` / `save_read` with any name, or press the same buttons with `play_ui`.

use super::*;
use crate::l10n::{put, Said};
use sepulcra::script::{Recording, Script};
use specula::game::{GameRequest, GameWorld};
use specula_core::bytes::{ByteReader, ByteWriter, DecodeError};

/// The game section's own layout version. 2 adds the Lex rules' state (`--rules lex`); a
/// version 1 section reads forward (a Lex run then replays the recording, as before saves had it).
pub const SECTION_VERSION: u32 = 2;
/// The Lex rules' state in a save (Sepulcra's is tens of KB).
pub const MAX_LEX_BYTES: usize = 8 << 20;
/// The simulation state and the run's recording are each at most this big in a save. Real runs
/// are a few KB (a whole ten-wave run's state about 2 KB, its recording a few hundred commands),
/// so this is room to spare, and a crafted save can't make a load parse much.
pub const MAX_STATE_BYTES: usize = 2 << 20;
pub const MAX_RECORDING_BYTES: usize = 2 << 20;
/// The player's save slots and autosaves on disk: `<prefix><n>`.
pub const PLAYER_PREFIX: &str = "sepulcra_slot_";
pub const AUTO_PREFIX: &str = "sepulcra_autosave_";
pub const PLAYER_SLOTS: u8 = 3;
pub const AUTO_SLOTS: u8 = 2;

/// A slot on the saves screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Player(u8),
    Auto(u8),
}

/// A used slot, as the saves screen shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotInfo {
    pub slot: Slot,
    /// What it holds (its label: wave and tombstones), in the player's language.
    pub title: Said,
    /// Time played and when it was saved.
    pub detail: Option<Said>,
}

/// A parsed game section, waiting for [`SepulcraGame::apply_saved`].
pub(crate) struct Loaded {
    state: State,
    journal: Journal,
    autoplay: Option<(String, Player)>,
    paused: bool,
    speed: u32,
    pres_ticks: u64,
    /// `--rules lex`: the Lex run as saved (`None`: the save was made without one, or is older).
    lex: Option<crate::lexmode::LexRules>,
}

fn bad(e: DecodeError) -> String {
    format!("the game section is damaged: {e}")
}

/// Reads a game section against `content`, changing nothing: what [`SepulcraGame::parse_saved`]
/// and the worker-side parser ([`specula::game::Game::state_parser`]) do.
pub(crate) fn parse_saved(content: &Arc<Content>, data: &[u8]) -> Result<Loaded, String> {
    let mut r = ByteReader::new(data);
    let version = r.u32("version").map_err(bad)?;
    if version == 0 || version > SECTION_VERSION {
        return Err(format!("game section version {version}; this build reads 1..={SECTION_VERSION}"));
    }
    let state_blob = r.blob("state", MAX_STATE_BYTES).map_err(bad)?;
    let (state, active_content) = match State::from_bytes(Arc::clone(content), state_blob) {
        Ok(s) => (s, Arc::clone(content)),
        Err(first_err) => {
            // When running a built-in campaign map, allow loading saves from another built-in
            // map (map_1 / map_2 / map_3); custom/modded content still refuses mismatched hashes.
            let builtins: Vec<Content> = sepulcra::MapCatalog::map_ids()
                .iter()
                .filter_map(|id| sepulcra::MapCatalog::load_builtin(id))
                .collect();
            let host_is_builtin = builtins.iter().any(|c| c.hash == content.hash);
            let mut found = None;
            if host_is_builtin {
                for c in builtins {
                    let arc = Arc::new(c);
                    if let Ok(s) = State::from_bytes(Arc::clone(&arc), state_blob) {
                        found = Some((s, arc));
                        break;
                    }
                }
            }
            found.ok_or_else(|| first_err.to_string())?
        }
    };
    let rec = r.str("recording", MAX_RECORDING_BYTES).map_err(bad)?;
    let journal = Recording::from_json(&rec, &active_content, "save").map_err(|e| format!("the run's recording: {e}"))?.journal;
    let autoplay = if r.bool("autoplay").map_err(bad)? {
        let name = r.str("autoplay.name", 256).map_err(bad)?;
        let text = r.str("autoplay.script", 1 << 20).map_err(bad)?;
        let script = Script::parse(&text, &active_content, "save").map_err(|e| format!("the build order being followed: {e}"))?;
        let at = r.u64("autoplay.next").map_err(bad)? as usize;
        Some((name, Player::resume(script, at)))
    } else {
        None
    };
    let paused = r.bool("paused").map_err(bad)?;
    let speed = r.u32("speed").map_err(bad)?;
    if !SPEEDS.contains(&speed) {
        return Err(format!("speed {speed} isn't one of {SPEEDS:?}"));
    }
    let pres_ticks = r.u64("pres_ticks").map_err(bad)?;
    // Version 2: the Lex rules' run (`--rules lex`), restored against the built-in rule set.
    let lex = if version >= 2 && r.bool("lex").map_err(bad)? {
        let bytes = r.blob("lex.state", MAX_LEX_BYTES).map_err(bad)?;
        let desync = if r.bool("lex.desync").map_err(bad)? { Some((r.u32("lex.desync.tick").map_err(bad)?, r.str("lex.desync.what", 4096).map_err(bad)?)) } else { None };
        let (checked, accepted, refused) = (r.u64("lex.checked").map_err(bad)?, r.u64("lex.accepted").map_err(bad)?, r.u64("lex.refused").map_err(bad)?);
        let l = crate::lexmode::LexRules::restored(bytes, desync, checked, accepted, refused)?;
        if l.sim.tick() != state.tick() {
            return Err(format!("the Lex rules' state is at tick {}, the game's at {}", l.sim.tick(), state.tick()));
        }
        Some(l)
    } else {
        None
    };
    r.finish().map_err(bad)?;
    Ok(Loaded { state, journal, autoplay, paused, speed, pres_ticks, lex })
}

impl SepulcraGame {
    /// The game's section of a save; refused when it couldn't be loaded back (over the caps).
    pub(crate) fn save_bytes(&self) -> Result<Vec<u8>, String> {
        let content = self.state.content();
        let mut w = ByteWriter::new();
        w.u32(SECTION_VERSION);
        let state = self.state.to_bytes();
        if state.len() > MAX_STATE_BYTES {
            return Err(format!("the run's state is {} bytes; saves hold at most {MAX_STATE_BYTES}", state.len()));
        }
        w.blob(&state);
        // The run's recording, in the format play_record writes and replays read.
        let rec = Recording { seed: self.state.seed(), content_hash: content.hash, journal: self.journal.clone(), end: None };
        let rec = rec.to_json(content).to_string();
        if rec.len() > MAX_RECORDING_BYTES {
            return Err(format!("the run's recording is {} bytes; saves hold at most {MAX_RECORDING_BYTES}", rec.len()));
        }
        w.str(&rec);
        match &self.autoplay {
            Some((name, player)) => {
                w.bool(true);
                w.str(name);
                w.str(&player.script().to_json(content).to_string());
                w.u64(player.position() as u64);
            }
            None => w.bool(false),
        }
        w.bool(self.paused);
        w.u32(self.speed);
        w.u64(self.pres_ticks);
        match &self.lex {
            Some(l) => {
                let bytes = l.sim.save_state();
                if bytes.len() > MAX_LEX_BYTES {
                    return Err(format!("the Lex rules' state is {} bytes; saves hold at most {MAX_LEX_BYTES}", bytes.len()));
                }
                w.bool(true);
                w.blob(&bytes);
                match &l.desync {
                    Some((t, what)) => {
                        w.bool(true);
                        w.u32(*t);
                        w.str(&what.chars().take(1000).collect::<String>());
                    }
                    None => w.bool(false),
                }
                w.u64(l.checked);
                w.u64(l.accepted);
                w.u64(l.refused);
            }
            None => w.bool(false),
        }
        Ok(w.into_bytes())
    }

    /// Reads [`SepulcraGame::save_bytes`] against this game's content, changing nothing.
    pub(crate) fn parse_saved(&self, data: &[u8]) -> Result<Loaded, String> {
        parse_saved(&self.content(), data)
    }

    /// Takes a parsed section over the loaded world: the state, then the scene adopting what
    /// the world holds (rebuilt only if it can't be adopted).
    pub(crate) fn apply_saved(&mut self, world: &mut GameWorld<'_>, agent: &str, l: Loaded) {
        // `--rules lex`: the saved Lex run, or (an older save, or one made without it) the
        // recording replayed through Lex to the saved tick; then checked against the state.
        self.lex = if self.rules_lex {
            match l.lex {
                Some(lex) => Some(lex),
                None => match crate::lexmode::LexRules::replayed(l.state.content(), l.state.seed(), &l.journal, l.state.tick()) {
                    Ok(lex) => Some(lex),
                    Err(e) => {
                        self.say(ToastKind::Info, Said::new("toast.lex_off_save").text("error", e.to_string()));
                        None
                    }
                },
            }
        } else {
            None
        };
        if let Some(lex) = &mut self.lex {
            lex.check(&l.state);
        }
        self.state = l.state;
        if self.selected.is_some_and(|i| usize::from(i) >= self.state.content().stones.len()) {
            self.selected = Some(0);
        }
        self.journal = l.journal;
        self.autoplay = l.autoplay;
        self.paused = l.paused;
        // A load's pause is the save's: a screen open meanwhile no longer resumes it.
        self.modal_paused = false;
        self.speed = l.speed;
        self.pres_ticks = l.pres_ticks;
        self.now = self.pres_ticks as f32 / TICK_HZ as f32;
        self.events.clear();
        self.pending.clear();
        self.inspect = None;
        self.radial_cell = None;
        self.confirm = None;
        self.hover_key = None;
        self.skip_narrator();
        apply_theme(world, &self.state.content().theme);
        self.sfx.set_music_set(&self.state.content().theme.music_set);
        self.sfx.reset();
        for screen in ["victory", "defeat", "radial", "confirm"] {
            self.hud.show(screen, false);
        }
        match self.outcome() {
            Outcome::Won => self.hud.show("victory", true),
            Outcome::Lost => self.hud.show("defeat", true),
            Outcome::Running => {}
        }
        let mut scene = match Scene::adopt(world, agent, &self.state) {
            Ok(s) => s,
            Err(why) => {
                eprintln!("sepulcra: the loaded world's scene couldn't be adopted ({why}); rebuilding it");
                Scene::build(world, agent, &self.state)
            }
        };
        scene.set_reduced_motion(self.reduced_motion);
        scene.set_pace(world, self.pace());
        scene.sync(world, &self.state, &[], self.now);
        scene.animate(world, 1.0, self.now);
        self.controls.sync_for_map(&self.state.content().map, &scene.geo);
        self.scene = Some(scene);
        // A Lex run that disagrees with the reference (as saved, or found at the load's check)
        // stops the game, and says so: the dialog only shows on a change otherwise.
        if self.lex.as_ref().is_some_and(|l| l.desync.is_some()) {
            self.confirm = Some(Confirm::Desync);
            self.hud.show("pause", false);
            self.hud.show("confirm", true);
        }
    }

    /// A request for the engine (served after the frame, a game tool or the tick).
    pub(crate) fn request(&mut self, req: GameRequest) {
        self.requests.push(req);
    }

    /// The saves screen: opened from the pause menu; asks for the list of saves.
    pub(crate) fn open_saves(&mut self) {
        // In place of the pause menu (its title would show through), which Back brings back.
        self.hud.show("pause", false);
        self.hud.show("saves", true);
        self.request(GameRequest::List);
    }

    /// Back from the saves screen: to the pause menu.
    pub(crate) fn close_saves(&mut self) {
        self.hud.show("saves", false);
        if self.paused && self.state.outcome() == Outcome::Running {
            self.hud.show("pause", true);
        }
    }

    /// A slot's name on disk.
    pub(crate) fn slot_name(slot: Slot) -> String {
        match slot {
            Slot::Player(n) => format!("{PLAYER_PREFIX}{n}"),
            Slot::Auto(n) => format!("{AUTO_PREFIX}{n}"),
        }
    }

    /// What the save's label says (shown in the load screen).
    fn save_label(&self) -> String {
        let s = &self.state;
        format!("Wave {}/{}, {}/{} tombstones", s.wave(), s.waves_total(), s.tombstones().max(0), s.content().rules.tombstones)
    }

    /// Saves to a slot (the engine writes it in the background; a toast says how it went).
    pub(crate) fn save_to(&mut self, slot: Slot) {
        self.saves_status = Some(Said::new("saves.saving"));
        let label = match slot {
            Slot::Auto(_) => format!("Autosave, {}", self.save_label()),
            Slot::Player(_) => self.save_label(),
        };
        self.request(GameRequest::Save { slot: Self::slot_name(slot), label: Some(label) });
    }

    pub(crate) fn load_from(&mut self, slot: Slot) {
        self.saves_status = Some(Said::new("saves.loading"));
        self.request(GameRequest::Load { slot: Self::slot_name(slot) });
    }

    /// Starting a wave: the rotating autosave, when it's on.
    pub(crate) fn autosave(&mut self, wave: u16) {
        if self.autosave_on {
            self.save_to(Slot::Auto(if wave % 2 == 1 { 1 } else { 2 }));
        }
    }

    /// The saves screen's buttons (`slot` from the action's `:N`): saving over a used slot,
    /// loading (the run in play is lost) and deleting ask first.
    pub(crate) fn saves_action(&mut self, action: &str, arg: u8) {
        let used = |list: &[SlotInfo], slot: Slot| list.iter().any(|s| s.slot == slot);
        match action {
            "save_slot" if (1..=PLAYER_SLOTS).contains(&arg) => {
                if used(&self.slots, Slot::Player(arg)) {
                    self.ask(Confirm::Overwrite(arg));
                } else {
                    self.save_to(Slot::Player(arg));
                }
            }
            "load_slot" if (1..=PLAYER_SLOTS).contains(&arg) && used(&self.slots, Slot::Player(arg)) => self.ask(Confirm::Load(Slot::Player(arg))),
            "load_auto" if (1..=AUTO_SLOTS).contains(&arg) && used(&self.slots, Slot::Auto(arg)) => self.ask(Confirm::Load(Slot::Auto(arg))),
            "delete_slot" if (1..=PLAYER_SLOTS).contains(&arg) && used(&self.slots, Slot::Player(arg)) => self.ask(Confirm::Delete(arg)),
            _ => {}
        }
    }

    fn ask(&mut self, c: Confirm) {
        self.confirm = Some(c);
        self.hud.show("confirm", true);
    }

    /// A confirmed save-screen question.
    pub(crate) fn confirmed(&mut self, c: Confirm) {
        match c {
            Confirm::Overwrite(n) => self.save_to(Slot::Player(n)),
            Confirm::Load(slot) => self.load_from(slot),
            Confirm::Delete(n) => self.request(GameRequest::Delete { slot: Self::slot_name(Slot::Player(n)) }),
            Confirm::Restart | Confirm::Desync => {}
        }
    }

    /// The confirm dialog's words for a save-screen question.
    pub(crate) fn confirm_text(&self, c: Confirm) -> Option<(Said, Said)> {
        let what = |slot: Slot| self.slots.iter().find(|s| s.slot == slot).map_or_else(|| Said::new("saves.this_save"), |s| s.title.clone());
        Some(match c {
            Confirm::Overwrite(n) => (Said::new("confirm.overwrite.title").int("n", n), Said::new("confirm.overwrite.body").said("what", what(Slot::Player(n)))),
            Confirm::Load(slot) => (Said::new("confirm.load.title"), Said::new("confirm.load.body").said("what", what(slot))),
            Confirm::Delete(n) => (Said::new("confirm.delete.title").int("n", n), Said::new("confirm.delete.body").said("what", what(Slot::Player(n)))),
            Confirm::Restart | Confirm::Desync => return None,
        })
    }

    /// The saves screen's state (every frame while it's open; cheap).
    pub(crate) fn fill_saves(&mut self) {
        let s = &mut self.hud.state;
        if let Some(t) = &self.saves_status {
            put(s, "saves_status", t);
        } else {
            s.remove("saves_status");
        }
        let rows = (1..=PLAYER_SLOTS).map(|n| ("slot", Slot::Player(n))).chain((1..=AUTO_SLOTS).map(|n| ("auto", Slot::Auto(n))));
        for (prefix, slot) in rows {
            let n = match slot {
                Slot::Player(n) | Slot::Auto(n) => n,
            };
            let info = self.slots.iter().find(|i| i.slot == slot);
            s.set_msg(&format!("{prefix}{n}_name"), if prefix == "slot" { "saves.slot_name" } else { "saves.autosave_name" }).set_int("n", i64::from(n));
            match info {
                Some(i) => put(s, &format!("{prefix}{n}_title"), &i.title),
                None => {
                    s.set_msg(&format!("{prefix}{n}_title"), "saves.empty");
                }
            }
            match info.and_then(|i| i.detail.as_ref()) {
                Some(d) => put(s, &format!("{prefix}{n}_detail"), d),
                None => {
                    s.set_str(&format!("{prefix}{n}_detail"), "");
                }
            }
            s.set_bool(&format!("{prefix}{n}_used"), info.is_some());
        }
    }

    /// How a request went, for the player.
    pub(crate) fn request_result(&mut self, world: &mut GameWorld<'_>, req: &GameRequest, result: Result<Json, Json>) {
        if let (GameRequest::List, Ok(list)) = (req, &result) {
            self.slots = slots_of(list);
            return;
        }
        self.saves_status = None;
        let autosave = matches!(req, GameRequest::Save { slot, .. } if slot.starts_with(AUTO_PREFIX));
        let error = |e: &Json| e.get("message").and_then(Json::as_str).unwrap_or("unknown error").chars().take(160).collect::<String>();
        let info = ToastKind::Info;
        let (kind, msg) = match (req, &result) {
            (GameRequest::Save { .. }, Ok(_)) if autosave => (info, Said::new("toast.autosaved")),
            (GameRequest::Save { .. }, Ok(_)) => (info, Said::new("toast.game_saved")),
            (GameRequest::Load { .. }, Ok(_)) => (info, Said::new("toast.game_loaded").int("wave", self.state.wave()).int("waves", self.state.waves_total())),
            (GameRequest::Delete { .. }, Ok(_)) => (info, Said::new("toast.save_deleted")),
            (GameRequest::Load { .. }, Err(e)) if e.get("error").and_then(Json::as_str) == Some("not_found") => (info, Said::new("toast.save_gone")),
            (GameRequest::Save { .. }, Err(e)) if autosave => (info, Said::new("toast.autosave_skipped").text("error", error(e))),
            (GameRequest::Save { .. }, Err(e)) => (info, Said::new("toast.save_failed").text("error", error(e))),
            (GameRequest::Load { .. }, Err(e)) if e.get("error").and_then(Json::as_str) == Some("playtest_running") => (ToastKind::Warn, Said::new("toast.load_in_playtest")),
            (GameRequest::Load { .. }, Err(e)) => (info, Said::new("toast.load_failed").text("error", error(e))),
            (GameRequest::Delete { .. }, Err(e)) => (info, Said::new("toast.delete_failed").text("error", error(e))),
            (GameRequest::List, _) => return,
        };
        let failed = result.is_err();
        self.say(kind, msg);
        if !autosave || failed {
            self.sfx.ui(if failed { "ui_error" } else { "ui_click" }, self.now);
        }
        // The list changed: ask again (the screen shows it when it's open).
        if !failed && !matches!(req, GameRequest::Load { .. }) {
            self.request(GameRequest::List);
        }
        if !failed && matches!(req, GameRequest::Load { .. }) {
            self.hud.show("saves", false);
            if self.state.outcome() == Outcome::Running {
                // Loaded from the menu: paused under it, so the player looks before it runs.
                self.set_paused(world, true);
                self.hud.show("pause", true);
            }
            self.request(GameRequest::List);
        }
    }
}

/// The game's slots in a `save_list` answer, with what the load screen says about each.
fn slots_of(list: &Json) -> Vec<SlotInfo> {
    let mut out = Vec::new();
    for s in list.get("saves").and_then(Json::as_array).unwrap_or_default() {
        let Some(name) = s.get("name").and_then(Json::as_str) else { continue };
        let slot = match (name.strip_prefix(PLAYER_PREFIX), name.strip_prefix(AUTO_PREFIX)) {
            (Some(n), _) => n.parse().ok().filter(|n| (1..=PLAYER_SLOTS).contains(n)).map(Slot::Player),
            (_, Some(n)) => n.parse().ok().filter(|n| (1..=AUTO_SLOTS).contains(n)).map(Slot::Auto),
            _ => None,
        };
        let Some(slot) = slot else { continue };
        if s.get("unreadable").is_some() {
            out.push(SlotInfo { slot, title: Said::new("saves.damaged"), detail: Some(Said::new("saves.damaged_detail")) });
            continue;
        }
        let title = match s.get("label").and_then(Json::as_str) {
            Some(label) => {
                let label = label.strip_prefix("Autosave, ").unwrap_or(label);
                // The game's own labels are shown in the player's language; others as written.
                parse_label(label).unwrap_or_else(|| Said::new("common.text").text("text", label.chars().take(40).collect::<String>()))
            }
            None => Said::new("saves.a_saved_run"),
        };
        let played = s.get("tick").and_then(Json::as_u64).unwrap_or(0) / u64::from(TICK_HZ);
        let when = s.get("created_unix_s").and_then(Json::as_u64).map(date_said).unwrap_or_else(|| Said::new("common.text").text("text", ""));
        out.push(SlotInfo { slot, title, detail: Some(Said::new("saves.played").int("played", played.min(i64::MAX as u64) as i64).said("when", when)) });
    }
    out
}

/// The game's own save label ("Wave 3/10, 9/10 tombstones", [`SepulcraGame::save_label`]) as a
/// message, or `None` for any other label.
fn parse_label(label: &str) -> Option<Said> {
    let rest = label.strip_prefix("Wave ")?;
    let (waves, rest) = rest.split_once(", ")?;
    let (w, n) = waves.split_once('/')?;
    let tomb = rest.strip_suffix(" tombstones")?;
    let (t, m) = tomb.split_once('/')?;
    let num = |s: &str| s.parse::<i64>().ok().filter(|v| (0..1_000_000).contains(v));
    Some(Said::new("saves.label").int("wave", num(w)?).int("waves", num(n)?).int("tombstones", num(t)?).int("max", num(m)?))
}

/// When a save was made, as a message ("17 Oct 2026 20:03 UTC" in English).
pub(crate) fn date_said(unix: u64) -> Said {
    let (d, m, y, hh, mm) = civil(unix);
    Said::new("saves.date").int("day", d).key("month", format!("month.{m}")).int("year", y).text("clock", format!("{hh:02}:{mm:02}"))
}

#[cfg(test)]
/// `unix seconds` as "18 Oct 2026, 06:30 UTC" (no time zone database: UTC says so).
pub(crate) fn date_utc(unix: u64) -> String {
    let (d, m, y, hh, mm) = civil(unix);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y} {hh:02}:{mm:02} UTC", MONTHS[(m - 1) as usize])
}

/// Day, month (1..12), year, hour and minute of `unix` seconds, UTC.
fn civil(unix: u64) -> (i64, i64, i64, u64, u64) {
    let days = (unix / 86_400) as i64;
    let secs = unix % 86_400;
    // Civil from days (Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (d, m, y, secs / 3600, secs % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_slots_read_right() {
        assert_eq!(date_utc(0), "1 Jan 1970 00:00 UTC");
        assert_eq!(date_utc(1_792_267_431), "17 Oct 2026 20:03 UTC");
        let list = Json::parse(
            r#"{"saves": [
                {"name": "sepulcra_slot_2", "label": "Wave 3/10, 9/10 tombstones", "tick": 5430, "created_unix_s": 1792267431},
                {"name": "sepulcra_autosave_1", "label": "Autosave, Wave 1/10, 10/10 tombstones", "tick": 900, "created_unix_s": 0},
                {"name": "sepulcra_slot_9", "tick": 1},
                {"name": "someone_elses", "tick": 1},
                {"name": "sepulcra_slot_3", "unreadable": {"error": "checksum"}}
            ]}"#,
        )
        .unwrap();
        let slots = slots_of(&list);
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0].slot, Slot::Player(2));
        let l = crate::l10n::L10n::load(None, None);
        assert_eq!(l.text(slots[0].detail.as_ref().unwrap()), "3:01 played, 17 Oct 2026 20:03 UTC");
        assert_eq!(slots[1].slot, Slot::Auto(1));
        assert_eq!(l.text(&slots[1].title), "Wave 1/10, 10/10 tombstones");
        assert_eq!(slots[1].title.key, "saves.label", "the game's labels are shown in the player's language");
        assert_eq!(l.text(&slots[2].title), "Damaged save");
    }
}
