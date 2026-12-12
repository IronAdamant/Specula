#![forbid(unsafe_code)]
//! Two compact, zero-dependency procedural starter music sets (`fantasy_acoustic` and
//! `synth_scifi`) using `specula-audio`'s existing pattern sequencer
//! (docs/design/GAME_SYSTEMS.md §6.2).
//!
//! Each set provides a valid `specula.music_set.v1` manifest plus five compact `music/*.json`
//! pieces (`title`, `explore`, `combat`, `victory`, `defeat`) calibrated near `-24.0 LUFS` and
//! `<= -1.0 dBTP` true peak with zero binary assets.

use crate::error::Result;
use crate::music_set::{audit_music_set, MusicAuditReport, MusicSet};
use crate::providers::{DefaultMusicSetProvider, MemoryAssets};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Built-in starter music set identifiers.
pub const STARTER_SET_IDS: &[&str] = &["fantasy_acoustic", "synth_scifi"];

/// A self-contained procedural starter music set (manifest JSON + pattern piece JSON strings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StarterMusicSet {
    pub id: &'static str,
    pub manifest_json: String,
    /// Relative `assets/` paths (`"music/*.json"`) mapped to `specula-audio` music piece JSON.
    pub cues: BTreeMap<String, String>,
}

impl StarterMusicSet {
    /// Parses the set's `specula.music_set.v1` manifest.
    pub fn parse(&self) -> Result<MusicSet> {
        MusicSet::parse(&self.manifest_json)
    }

    /// Loads all cue pieces into an in-memory [`MemoryAssets`] store.
    pub fn assets(&self) -> MemoryAssets {
        MemoryAssets::from_text_map(self.cues.clone())
    }

    /// Builds a [`DefaultMusicSetProvider`] backed by this starter set's cue pieces.
    pub fn provider(&self) -> DefaultMusicSetProvider {
        DefaultMusicSetProvider::new(Arc::new(self.assets()))
    }

    /// Parses and runs an offline BS.1770 loudness & true-peak audit over every cue in this set.
    pub fn audit(&self, max_audit_s: f64) -> Result<MusicAuditReport> {
        let set = self.parse()?;
        let provider = self.provider();
        audit_music_set(&set, &provider, max_audit_s)
    }
}

/// Looks up one of the built-in procedural starter sets by id (`fantasy_acoustic` or `synth_scifi`).
pub fn starter_set(id: &str) -> Option<StarterMusicSet> {
    match id {
        "fantasy_acoustic" => Some(fantasy_acoustic()),
        "synth_scifi" => Some(synth_scifi()),
        _ => None,
    }
}

// Shared compact sound recipes for `fantasy_acoustic` (well under 5% of `music::Cost` budget).
const FANTASY_HARP: &str = r#"{"sound":1,"name":"harp","seed":101,"duration":1.4,"channels":1,"layers":[{"name":"pluck","source":{"wave":"triangle","freq":293.66},"env":{"attack":0.005,"decay":1.15,"sustain":0.05,"release":0.2},"filters":[{"type":"lowpass","cutoff":2100,"q":0.7}]}]}"#;
const FANTASY_FLUTE: &str = r#"{"sound":1,"name":"flute","seed":102,"duration":1.8,"channels":1,"layers":[{"name":"tone","source":{"wave":"sine","freq":440.0},"vibrato":{"rate":4.8,"depth":0.14,"delay":0.18},"env":{"attack":0.10,"decay":0.35,"sustain":0.78,"release":0.22},"filters":[{"type":"lowpass","cutoff":2400,"q":0.7}]},{"name":"air","gain_db":-22,"source":{"wave":"noise","color":"pink"},"env":{"attack":0.08,"decay":0.3,"sustain":0.5,"release":0.2},"filters":[{"type":"bandpass","cutoff":1600,"q":1.2}]}]}"#;
const FANTASY_DRUM: &str = r#"{"sound":1,"name":"frame_drum","seed":103,"duration":0.35,"channels":1,"layers":[{"name":"skin","source":{"wave":"sine","freq":{"points":[[0,138],[0.14,64]],"curve":"exp"}},"env":{"attack":0.004,"decay":0.24,"sustain":0.0,"release":0.05}},{"name":"tap","gain_db":-14,"source":{"wave":"noise","color":"pink"},"env":{"attack":0.002,"decay":0.07,"sustain":0.0,"release":0.02},"filters":[{"type":"lowpass","cutoff":1200,"q":0.7}]}]}"#;

// Shared compact sound recipes for `synth_scifi`.
const SCIFI_PAD: &str = r#"{"sound":1,"name":"synth_pad","seed":201,"duration":3.2,"channels":1,"layers":[{"name":"warm_saw","source":{"wave":"saw","freq":220.0,"unison":{"voices":2,"cents":8}},"env":{"attack":0.16,"decay":0.4,"sustain":0.82,"release":0.28},"filters":[{"type":"lowpass","cutoff":950,"q":0.75}]}]}"#;
const SCIFI_ARP: &str = r#"{"sound":1,"name":"pulse_arp","seed":202,"duration":0.45,"channels":1,"layers":[{"name":"pulse","source":{"wave":"square","freq":440.0,"duty":0.35},"env":{"attack":0.005,"decay":0.32,"sustain":0.0,"release":0.06},"filters":[{"type":"lowpass","cutoff":2200,"q":0.8}]}]}"#;
const SCIFI_BASS: &str = r#"{"sound":1,"name":"sub_bass","seed":203,"duration":0.9,"channels":1,"layers":[{"name":"sub","source":{"wave":"triangle","freq":110.0},"env":{"attack":0.01,"decay":0.35,"sustain":0.55,"release":0.14},"filters":[{"type":"lowpass","cutoff":520,"q":0.7}]}]}"#;
const SCIFI_PERC: &str = r#"{"sound":1,"name":"synth_perc","seed":204,"duration":0.22,"channels":1,"layers":[{"name":"kick","source":{"wave":"sine","freq":{"points":[[0,115],[0.09,48]],"curve":"exp"}},"env":{"attack":0.003,"decay":0.16,"sustain":0.0,"release":0.03}},{"name":"tick","gain_db":-12,"source":{"wave":"noise","color":"white"},"env":{"attack":0.002,"decay":0.05,"sustain":0.0,"release":0.02},"filters":[{"type":"bandpass","cutoff":3000,"q":1.2}]}]}"#;

fn fantasy_piece(name: &str, tempo: u32, bars: u32, patterns: &str, tracks: &str) -> String {
    format!(
        r#"{{"music":1,"name":"{name}","tempo":{tempo},"beats_per_bar":4,"steps_per_beat":4,"bars":{bars},"loudness":-24,"instruments":{{"harp":{{"sound":{FANTASY_HARP},"root":"D4","gain_db":-2,"release":0.22}},"flute":{{"sound":{FANTASY_FLUTE},"root":"A4","gain_db":-4,"release":0.25}},"drum":{{"sound":{FANTASY_DRUM},"root":"C3","gain_db":-4,"release":0.08}}}},"patterns":{{{patterns}}},"tracks":[{tracks}]}}"#
    )
}

fn scifi_piece(name: &str, tempo: u32, bars: u32, patterns: &str, tracks: &str) -> String {
    format!(
        r#"{{"music":1,"name":"{name}","tempo":{tempo},"beats_per_bar":4,"steps_per_beat":4,"bars":{bars},"loudness":-24,"instruments":{{"pad":{{"sound":{SCIFI_PAD},"root":"A3","gain_db":-4,"release":0.28}},"arp":{{"sound":{SCIFI_ARP},"root":"A4","gain_db":-5,"release":0.08}},"bass":{{"sound":{SCIFI_BASS},"root":"A2","gain_db":-2,"release":0.14}},"perc":{{"sound":{SCIFI_PERC},"root":"C3","gain_db":-4,"release":0.06}}}},"patterns":{{{patterns}}},"tracks":[{tracks}]}}"#
    )
}

/// Starter music set 1: `fantasy_acoustic` (plucked harp, airy woodwind flute, warm frame drum).
pub fn fantasy_acoustic() -> StarterMusicSet {
    let manifest_json = r#"{
  "format": "specula.music_set.v1",
  "id": "fantasy_acoustic",
  "name": "Fantasy Acoustic",
  "about": "Warm plucked strings, airy woodwind flute and soft frame percussion.",
  "default_mood": "explore",
  "crossfade_s": 1.5,
  "target_lufs": -24.0,
  "lufs_tolerance_lu": 2.0,
  "peak_ceiling_dbtp": -1.0,
  "ducks": [
    { "source": "voice", "target": "music", "depth_db": 12.0, "threshold_db": -40.0, "attack_s": 0.04, "release_s": 0.35 },
    { "source": "sfx", "target": "music", "depth_db": 4.0, "threshold_db": -30.0, "attack_s": 0.02, "release_s": 0.25 }
  ],
  "moods": {
    "title":   { "source": "music/fantasy_title.json",   "looping": true },
    "explore": { "source": "music/fantasy_explore.json", "looping": true },
    "combat":  { "source": "music/fantasy_combat.json",  "looping": true, "crossfade_s": 0.6 },
    "victory": { "source": "music/fantasy_victory.json", "looping": false, "next_mood": "explore" },
    "defeat":  { "source": "music/fantasy_defeat.json",  "looping": false, "next_mood": "title" }
  }
}"#
    .to_owned();

    let mut cues = BTreeMap::new();
    cues.insert(
        "music/fantasy_title.json".into(),
        fantasy_piece(
            "fantasy_title",
            92,
            4,
            r#""harp_a":{"bars":2,"notes":[[0,"D3",4,0.85],[4,"A3",4,0.75],[8,"F4",4,0.8],[12,"A3",4,0.7],[16,"C3",4,0.85],[20,"G3",4,0.75],[24,"E4",4,0.8],[28,"G3",4,0.7]]},"harp_b":{"bars":2,"notes":[[0,"A#2",4,0.85],[4,"F3",4,0.75],[8,"D4",4,0.8],[12,"F3",4,0.7],[16,"A2",4,0.85],[20,"E3",4,0.75],[24,"C#4",4,0.8],[28,"E3",4,0.7]]},"flute_a":{"bars":2,"notes":[[0,"A4",8,0.75],[8,"F4",4,0.7],[12,"G4",4,0.75],[16,"E4",12,0.8],[28,"G4",4,0.7]]},"flute_b":{"bars":2,"notes":[[0,"F4",8,0.78],[8,"D4",8,0.72],[16,"E4",8,0.76],[24,"A4",8,0.8]]}"#,
            r#"{"instrument":"harp","pan":-0.25,"sequence":["harp_a","harp_b"]},{"instrument":"flute","pan":0.2,"sequence":["flute_a","flute_b"]}"#,
        ),
    );
    cues.insert(
        "music/fantasy_explore.json".into(),
        fantasy_piece(
            "fantasy_explore",
            104,
            4,
            r#""harp_a":{"bars":2,"notes":[[0,"D3",4,0.8],[4,"A3",4,0.7],[8,"D4",4,0.75],[12,"F4",4,0.7],[16,"G3",4,0.8],[20,"B3",4,0.7],[24,"D4",4,0.75],[28,"B3",4,0.68]]},"harp_b":{"bars":2,"notes":[[0,"C3",4,0.8],[4,"G3",4,0.7],[8,"C4",4,0.75],[12,"E4",4,0.7],[16,"A3",4,0.8],[20,"E3",4,0.7],[24,"A3",4,0.75],[28,"G3",4,0.68]]},"flute_e":{"bars":2,"notes":[[0,"A4",6,0.72],[6,"B4",2,0.68],[8,"C5",6,0.75],[14,"A4",2,0.68],[16,"G4",8,0.72],[24,"F4",4,0.7],[28,"E4",4,0.68]]},"drum_e":{"bars":1,"notes":[[0,"C3",2,0.7],[6,"G3",2,0.45],[8,"C3",2,0.6],[12,"G3",2,0.5]]}"#,
            r#"{"instrument":"harp","pan":-0.2,"sequence":["harp_a","harp_b"]},{"instrument":"flute","pan":0.22,"sequence":["flute_e","flute_e"]},{"instrument":"drum","gain_db":-3,"sequence":["drum_e","drum_e","drum_e","drum_e"]}"#,
        ),
    );
    cues.insert(
        "music/fantasy_combat.json".into(),
        fantasy_piece(
            "fantasy_combat",
            132,
            4,
            r#""harp_c":{"bars":2,"notes":[[0,"D3",2,0.9],[2,"A3",2,0.7],[4,"D4",2,0.85],[6,"F4",2,0.75],[8,"D3",2,0.9],[10,"A3",2,0.7],[12,"E4",2,0.85],[14,"C4",2,0.75],[16,"C3",2,0.9],[18,"G3",2,0.7],[20,"C4",2,0.85],[22,"E4",2,0.75],[24,"A2",2,0.9],[26,"E3",2,0.75],[28,"A3",2,0.85],[30,"C#4",2,0.8]]},"flute_c":{"bars":2,"notes":[[0,"D5",4,0.85],[4,"F5",4,0.82],[8,"E5",4,0.8],[12,"D5",4,0.78],[16,"C5",4,0.82],[20,"A4",4,0.78],[24,"A4",4,0.8],[28,"C#5",4,0.85]]},"drum_c":{"bars":1,"notes":[[0,"C3",2,0.95],[3,"G3",1,0.55],[4,"C3",2,0.8],[6,"G3",2,0.65],[8,"C3",2,0.95],[10,"G3",2,0.6],[12,"C3",2,0.85],[14,"G3",2,0.7]]}"#,
            r#"{"instrument":"harp","pan":-0.25,"sequence":["harp_c","harp_c"]},{"instrument":"flute","pan":0.2,"sequence":["flute_c","flute_c"]},{"instrument":"drum","sequence":["drum_c","drum_c","drum_c","drum_c"]}"#,
        ),
    );
    cues.insert(
        "music/fantasy_victory.json".into(),
        fantasy_piece(
            "fantasy_victory",
            112,
            2,
            r#""harp_v":{"bars":2,"notes":[[0,"D3",4,0.85],[4,"F#3",4,0.8],[8,"A3",4,0.85],[12,"D4",4,0.85],[16,"D3",12,0.9],[16,"A3",12,0.8],[16,"F#4",12,0.85]]},"flute_v":{"bars":2,"notes":[[0,"D4",4,0.8],[4,"F#4",4,0.82],[8,"A4",4,0.85],[12,"C#5",4,0.85],[16,"D5",12,0.9]]}"#,
            r#"{"instrument":"harp","pan":-0.2,"sequence":["harp_v"]},{"instrument":"flute","pan":0.2,"sequence":["flute_v"]}"#,
        ),
    );
    cues.insert(
        "music/fantasy_defeat.json".into(),
        fantasy_piece(
            "fantasy_defeat",
            76,
            2,
            r#""harp_d":{"bars":2,"notes":[[0,"D4",4,0.8],[4,"C4",4,0.75],[8,"A#3",4,0.72],[12,"A3",4,0.7],[16,"D3",12,0.8],[16,"A3",12,0.65]]},"flute_d":{"bars":2,"notes":[[0,"F4",8,0.75],[8,"E4",8,0.72],[16,"D4",12,0.78]]}"#,
            r#"{"instrument":"harp","pan":-0.2,"sequence":["harp_d"]},{"instrument":"flute","pan":0.2,"sequence":["flute_d"]}"#,
        ),
    );

    StarterMusicSet { id: "fantasy_acoustic", manifest_json, cues }
}

/// Starter music set 2: `synth_scifi` (analog saw pads, pulse arpeggio, sub bass, synth percussion).
pub fn synth_scifi() -> StarterMusicSet {
    let manifest_json = r#"{
  "format": "specula.music_set.v1",
  "id": "synth_scifi",
  "name": "Synth Sci-Fi",
  "about": "Analog saw pads, pulse arpeggios, tight sub bass and crisp synth percussion.",
  "default_mood": "explore",
  "crossfade_s": 1.5,
  "target_lufs": -24.0,
  "lufs_tolerance_lu": 2.0,
  "peak_ceiling_dbtp": -1.0,
  "ducks": [
    { "source": "voice", "target": "music", "depth_db": 12.0, "threshold_db": -40.0, "attack_s": 0.04, "release_s": 0.35 },
    { "source": "sfx", "target": "music", "depth_db": 4.0, "threshold_db": -30.0, "attack_s": 0.02, "release_s": 0.25 }
  ],
  "moods": {
    "title":   { "source": "music/scifi_title.json",   "looping": true },
    "explore": { "source": "music/scifi_explore.json", "looping": true },
    "combat":  { "source": "music/scifi_combat.json",  "looping": true, "crossfade_s": 0.5 },
    "victory": { "source": "music/scifi_victory.json", "looping": false, "next_mood": "explore" },
    "defeat":  { "source": "music/scifi_defeat.json",  "looping": false, "next_mood": "title" }
  }
}"#
    .to_owned();

    let mut cues = BTreeMap::new();
    cues.insert(
        "music/scifi_title.json".into(),
        scifi_piece(
            "scifi_title",
            96,
            4,
            r#""pad_t":{"bars":2,"notes":[[0,"A3",14,0.75],[0,"E4",14,0.65],[16,"F3",14,0.75],[16,"C4",14,0.65]]},"pad_t2":{"bars":2,"notes":[[0,"G3",14,0.75],[0,"D4",14,0.65],[16,"E3",14,0.75],[16,"B3",14,0.65]]},"bass_t":{"bars":2,"notes":[[0,"A2",8,0.85],[8,"A2",8,0.75],[16,"F2",8,0.85],[24,"G2",8,0.8]]},"arp_t":{"bars":1,"notes":[[0,"A4",2,0.65],[4,"E5",2,0.6],[8,"C5",2,0.65],[12,"E5",2,0.58]]}"#,
            r#"{"instrument":"pad","pan":-0.15,"sequence":["pad_t","pad_t2"]},{"instrument":"bass","sequence":["bass_t","bass_t"]},{"instrument":"arp","pan":0.25,"sequence":["arp_t","arp_t","arp_t","arp_t"]}"#,
        ),
    );
    cues.insert(
        "music/scifi_explore.json".into(),
        scifi_piece(
            "scifi_explore",
            108,
            4,
            r#""pad_e":{"bars":2,"notes":[[0,"A3",14,0.72],[0,"C4",14,0.62],[16,"G3",14,0.72],[16,"B3",14,0.62]]},"bass_e":{"bars":2,"notes":[[0,"A2",4,0.85],[6,"A2",2,0.7],[8,"C3",4,0.8],[12,"E2",4,0.78],[16,"G2",4,0.85],[22,"G2",2,0.7],[24,"E2",4,0.8],[28,"G2",4,0.75]]},"arp_e":{"bars":1,"notes":[[0,"A4",2,0.7],[2,"C5",2,0.65],[4,"E5",2,0.7],[6,"C5",2,0.62],[8,"G4",2,0.68],[10,"B4",2,0.64],[12,"D5",2,0.7],[14,"B4",2,0.62]]},"perc_e":{"bars":1,"notes":[[0,"C3",2,0.7],[4,"G3",1,0.45],[8,"C3",2,0.65],[12,"G3",1,0.5]]}"#,
            r#"{"instrument":"pad","pan":-0.2,"sequence":["pad_e","pad_e"]},{"instrument":"bass","sequence":["bass_e","bass_e"]},{"instrument":"arp","pan":0.2,"sequence":["arp_e","arp_e","arp_e","arp_e"]},{"instrument":"perc","gain_db":-3,"sequence":["perc_e","perc_e","perc_e","perc_e"]}"#,
        ),
    );
    cues.insert(
        "music/scifi_combat.json".into(),
        scifi_piece(
            "scifi_combat",
            136,
            4,
            r#""bass_c":{"bars":2,"notes":[[0,"A2",2,0.9],[2,"A2",2,0.75],[4,"C3",2,0.85],[6,"A2",2,0.75],[8,"A2",2,0.9],[10,"G2",2,0.8],[12,"E2",2,0.88],[14,"G2",2,0.8],[16,"F2",2,0.9],[18,"F2",2,0.75],[20,"G2",2,0.85],[22,"F2",2,0.75],[24,"E2",2,0.92],[26,"E2",2,0.78],[28,"G2",2,0.85],[30,"G#2",2,0.85]]},"arp_c":{"bars":1,"notes":[[0,"A4",2,0.8],[2,"E5",2,0.75],[4,"A5",2,0.82],[6,"E5",2,0.72],[8,"G4",2,0.78],[10,"D5",2,0.74],[12,"G5",2,0.8],[14,"E5",2,0.74]]},"perc_c":{"bars":1,"notes":[[0,"C3",2,0.95],[2,"C4",1,0.5],[4,"G3",2,0.8],[6,"C4",1,0.55],[8,"C3",2,0.95],[10,"C4",1,0.5],[12,"G3",2,0.85],[14,"C4",1,0.6]]}"#,
            r#"{"instrument":"bass","sequence":["bass_c","bass_c"]},{"instrument":"arp","pan":0.2,"sequence":["arp_c","arp_c","arp_c","arp_c"]},{"instrument":"perc","sequence":["perc_c","perc_c","perc_c","perc_c"]}"#,
        ),
    );
    cues.insert(
        "music/scifi_victory.json".into(),
        scifi_piece(
            "scifi_victory",
            118,
            2,
            r#""pad_v":{"bars":2,"notes":[[0,"A3",8,0.75],[8,"C#4",8,0.78],[16,"A3",12,0.85],[16,"E4",12,0.8]]},"bass_v":{"bars":2,"notes":[[0,"A2",4,0.82],[4,"C#3",4,0.82],[8,"E3",4,0.85],[12,"G#2",4,0.82],[16,"A2",12,0.9]]},"arp_v":{"bars":2,"notes":[[0,"A4",2,0.78],[4,"C#5",2,0.8],[8,"E5",2,0.82],[12,"A5",4,0.88],[16,"A5",12,0.85]]}"#,
            r#"{"instrument":"pad","pan":-0.18,"sequence":["pad_v"]},{"instrument":"bass","sequence":["bass_v"]},{"instrument":"arp","pan":0.22,"sequence":["arp_v"]}"#,
        ),
    );
    cues.insert(
        "music/scifi_defeat.json".into(),
        scifi_piece(
            "scifi_defeat",
            78,
            2,
            r#""pad_d":{"bars":2,"notes":[[0,"A3",8,0.78],[8,"F3",8,0.74],[16,"E3",12,0.75]]},"bass_d":{"bars":2,"notes":[[0,"A2",4,0.82],[4,"G2",4,0.78],[8,"F2",8,0.78],[16,"E2",12,0.8]]},"arp_d":{"bars":2,"notes":[[0,"C5",4,0.7],[4,"B4",4,0.68],[8,"A4",4,0.66],[12,"G4",4,0.64],[16,"E4",10,0.68]]}"#,
            r#"{"instrument":"pad","pan":-0.18,"sequence":["pad_d"]},{"instrument":"bass","sequence":["bass_d"]},{"instrument":"arp","pan":0.2,"sequence":["arp_d"]}"#,
        ),
    );

    StarterMusicSet { id: "synth_scifi", manifest_json, cues }
}
