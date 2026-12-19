//! Project files: the text files a game is made of (model recipes, UI screens and themes, sound
//! recipes, style files, module sources), mirrored into a versioned store so they get what world
//! entities have: claims, versions, the journal, undo, the change feed and attribution. Design:
//! docs/design/PROJECT_DATA.md.
//!
//! - **The store** is held by the [`crate::world::World`] (`World::files`), keyed by project
//!   path (`assets/ui/hud.json`). Every change is a [`crate::world::Change::File`] at the
//!   journal path `/project/<path>` carrying the whole text before and after (shared `Arc<str>`),
//!   so the journal undoes and replays it exactly. Files are not world state: the world hash and
//!   world files leave them out.
//! - **Mounts** map a name to a folder: `assets` (the engine's assets root) and
//!   `modules/<name>` (a module crate). Only files of known kinds ([`FileKind`]) are mirrored.
//! - **The disk** ([`Disk`]): the engine writes mounted files atomically after each commit and
//!   notices edits made outside it (a watcher thread stats them once a second); those are
//!   imported as journaled changes by [`DISK_AGENT`].
//! - **Binary files** (PNG images, glTF/GLB models, WAV audio; [`FileKind::is_binary`]) are held
//!   as small pointer texts naming their bytes in the content store ([`crate::blobs`]): the
//!   journal, conflict help and undo work on the pointer, and the disk sync writes the bytes.

use crate::world::{validate_name, WorldError};
use specula_core::hash::StableHasher;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// The journal and claim root of project files: `/project/<path>`.
pub const ROOT: &str = "project";
/// Journal ids of file changes: this bit plus a hash of the path (entity ids never get this high;
/// cameras use the bit below).
pub const FILE_ID_BASE: u64 = 1 << 63;
/// The writer of changes found on disk (edits made outside the engine); no agent may take it.
pub const DISK_AGENT: &str = "disk";
/// The assets mount's name.
pub const ASSETS: &str = "assets";
/// Module mounts are `modules/<crate name>`.
pub const MODULES: &str = "modules";
/// The project-root mount (an engine opened on a project): its name is empty, so its files are
/// named as they lie in the project folder: `game.json`, and `notes/<id>.md`
/// (docs/design/FIRST_HOUR.md, slices 3 and 6).
pub const ROOT_MOUNT: &str = "";
/// The folder of a project's notes, and its game file.
pub const NOTES: &str = "notes";
pub const GAME_FILE: &str = "game.json";
/// Largest file mirrored or written (UTF-8 text).
pub const MAX_FILE_BYTES: usize = 1 << 20;
/// Files in the store, and their text in all.
pub const MAX_FILES: usize = 4096;
pub const MAX_STORE_BYTES: usize = 32 << 20;
/// Taste state's own budget (galleries, suggestions, boards, onboarding), apart from the above:
/// 512 galleries and their boards fit; filling it never stops a project_write.
pub const MAX_TASTE_FILES: usize = 1024;
pub const MAX_TASTE_BYTES: usize = 64 << 20;
/// Module crates mounted at once.
pub const MAX_MODULE_MOUNTS: usize = 16;
/// Scans go at most this many folders deep and look at most this many directory entries per
/// mount. A path holds at most [`MAX_SEGMENTS`] names, so the walk goes past what can be mirrored
/// only to count what is there ([`Unmirrored::TooDeep`]).
const SCAN_DEPTH: usize = 24;
/// The most names a project path holds (its mount's name included).
pub const MAX_SEGMENTS: usize = 16;
/// Why a write into a module folder waits while that module is built (retried like any failed
/// write, so it lands once the build has loaded).
const BUILDING: &str = "module_building: this module is being built; the file is written when the build ends (the sources a build checks are the ones it compiles)";
pub const SCAN_ENTRIES: usize = 20_000;
/// Folders scans never enter (build output, the engine's own output).
const SKIP_DIRS: [&str; 7] = ["target", "worlds", "saves", "captures", "node_modules", "specula-modules", "perf"];
/// How often the watcher stats the mirrored files, and looks for new ones.
const WATCH_EVERY: Duration = Duration::from_secs(1);
const RESCAN_EVERY: u32 = 5;
/// Disk conflicts remembered for `project_list`.
const MAX_CONFLICTS: usize = 32;

/// What a file is, which decides how it is validated and what reloads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileKind {
    Recipe,
    Style,
    StyleRules,
    UiScreen,
    UiTheme,
    Sound,
    /// `*.json` under `music/`: a music piece (pattern sequencer, `specula_audio::music`).
    Music,
    AnimSet,
    Rust,
    Cargo,
    Json,
    /// `*.json` under `taste/` at the assets root: galleries, suggestions, boards, onboarding
    /// (docs/design/GALLERIES.md). Reserved data: only the taste tools and the window write it
    /// (`Rule::Taste`); private by default (raw picks and notes).
    Taste,
    /// `*.json` under `style/` at the assets root: approved priors (tracked, not private).
    StyleData,
    /// `*.md` under `style/`: the style configurator's notes, once approved.
    StyleNotes,
    /// `*.json` in a folder named `timelines`: timelines, sequencer tracks and camera rails
    /// (docs/design/TIMELINE.md).
    Timeline,
    /// `*.json` in a folder named `strings`: string tables, one per locale
    /// (docs/design/LOCALISATION.md).
    Strings,
    /// `<id>.md` in a project's `notes` folder: what the project remembers (`specula_memoria`;
    /// the `memory_*` tools read and write them, and a person any editor).
    Note,
    /// `game.json` at a project's root: the game file (`specula_ludus::GameFile`), which the
    /// project shell follows while the engine runs.
    Game,
    /// `*.sheet.json` directly in a folder named `sprites`: a baked sprite sheet's frame data
    /// (`sprite_bake`; read and checked by [`crate::sprite_bake::sheet::SheetData::parse`]).
    /// Any other JSON there (a hand-made sheet's own) is not mirrored, as before the kind.
    SpriteSheet,
    /// `elements.json` at a project's root: what Elementa's fire, cold and wetness know of the
    /// project's things (`specula_elementa::Config`; docs/design/EFFECTUS.md).
    Elements,
    /// Binary files (see [`FileKind::is_binary`]).
    Png,
    Glb,
    Gltf,
    Wav,
    /// Ogg Vorbis audio (music, long sounds), streamed by the engine's audio service.
    Ogg,
    /// `*.json` under `effects/` at the assets root: a project's own effect, an entry of the
    /// library of effects with its numbers or a whole Scintilla effect (docs/design/EFFECTUS.md;
    /// `crate::effectus`).
    Effectus,
    /// `*.json` in a folder named `story`: storyline tree (`specula_fabula::Story`;
    /// docs/design/GAME_SYSTEMS.md).
    Story,
    /// `reputation.json` at the assets root: factions, NPCs, tiers and 1-hop spillover
    /// (`specula_fabula::Reputation`; docs/design/GAME_SYSTEMS.md).
    Reputation,
    /// `rpg.json` at the assets root: genre-agnostic attributes, XP curve, derived-stat AST,
    /// perks and equipment bonuses (`specula_fabula::Rpg`; docs/design/GAME_SYSTEMS.md).
    Rpg,
    /// `*.json` in a folder named `music_sets`: mood-mapped music sets with crossfade, loop and
    /// duck rules (docs/design/GAME_SYSTEMS.md).
    MusicSet,
    /// `voices/<pack>/pack.json` under the assets root: voice-pack manifest mapping line keys
    /// to `.ogg`/`.wav` audio files (`specula_fabula::VoicePack`; docs/design/GAME_SYSTEMS.md).
    VoicePack,
    /// `shaders/<name>.spesh` under the assets root: custom `.spesh` shader source
    /// (`specula_shader`; `shader_check` / `shader_reload`).
    Shader,
    /// `characters/<id>.dna.json` under the assets root: project-level Character DNA lock
    /// (`specula.character_dna.v1`; `specula_studio::dna`).
    CharacterDna,
    /// Exported interchange artifacts and sidecars under `models/exports/` (`.obj`, `.mtl`,
    /// `.stl`, `.usda`, `.bin`, `.png`, `*.manifest.json`): mirrored as binary content-store
    /// blobs so `asset_export_ir` commits primary + sidecars + manifest atomically under
    /// `write_policy::Rule::Project`.
    Export,
}

impl FileKind {
    pub const ALL: [FileKind; 34] = [
        FileKind::Recipe,
        FileKind::Style,
        FileKind::StyleRules,
        FileKind::UiScreen,
        FileKind::UiTheme,
        FileKind::Sound,
        FileKind::Music,
        FileKind::AnimSet,
        FileKind::Rust,
        FileKind::Cargo,
        FileKind::Json,
        FileKind::Taste,
        FileKind::StyleData,
        FileKind::StyleNotes,
        FileKind::Timeline,
        FileKind::Strings,
        FileKind::Note,
        FileKind::Game,
        FileKind::SpriteSheet,
        FileKind::Elements,
        FileKind::Png,
        FileKind::Glb,
        FileKind::Gltf,
        FileKind::Wav,
        FileKind::Ogg,
        FileKind::Effectus,
        FileKind::Story,
        FileKind::Reputation,
        FileKind::Rpg,
        FileKind::MusicSet,
        FileKind::VoicePack,
        FileKind::Shader,
        FileKind::CharacterDna,
        FileKind::Export,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FileKind::Recipe => "recipe",
            FileKind::Style => "style",
            FileKind::StyleRules => "style_rules",
            FileKind::UiScreen => "ui_screen",
            FileKind::UiTheme => "ui_theme",
            FileKind::Sound => "sound",
            FileKind::Music => "music",
            FileKind::AnimSet => "anim_set",
            FileKind::Rust => "rust",
            FileKind::Cargo => "cargo",
            FileKind::Json => "json",
            FileKind::Taste => "taste",
            FileKind::StyleData => "style_data",
            FileKind::StyleNotes => "style_notes",
            FileKind::Timeline => "timeline",
            FileKind::Strings => "strings",
            FileKind::Note => "note",
            FileKind::Game => "game",
            FileKind::SpriteSheet => "sprite_sheet",
            FileKind::Elements => "elements",
            FileKind::Png => "png",
            FileKind::Glb => "glb",
            FileKind::Gltf => "gltf",
            FileKind::Wav => "wav",
            FileKind::Ogg => "ogg",
            FileKind::Effectus => "effectus",
            FileKind::Story => "story",
            FileKind::Reputation => "reputation",
            FileKind::Rpg => "rpg",
            FileKind::MusicSet => "music_set",
            FileKind::VoicePack => "voice_pack",
            FileKind::Shader => "shader",
            FileKind::CharacterDna => "character_dna",
            FileKind::Export => "export",
        }
    }

    pub fn parse(s: &str) -> Option<FileKind> {
        FileKind::ALL.into_iter().find(|k| k.name() == s)
    }

    /// JSON text: patched by JSON path, diffed by path.
    pub fn is_json(self) -> bool {
        !matches!(self, FileKind::StyleRules | FileKind::Rust | FileKind::Cargo | FileKind::StyleNotes | FileKind::Note | FileKind::Shader) && !self.is_binary()
    }

    /// Bytes, not text: the store holds a pointer into the content store ([`crate::blobs`]);
    /// written with project_upload, read with project_read's `bytes`.
    pub fn is_binary(self) -> bool {
        matches!(self, FileKind::Png | FileKind::Glb | FileKind::Gltf | FileKind::Wav | FileKind::Ogg | FileKind::Export)
    }

    /// A module crate's file: validated by building it (`logic_build`).
    pub fn is_module(self) -> bool {
        matches!(self, FileKind::Rust | FileKind::Cargo | FileKind::Json)
    }
}

/// One file in the store.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectFile {
    pub kind: FileKind,
    pub text: Arc<str>,
    /// [`text_hash`] of `text`.
    pub hash: u64,
    /// 1 when created or first imported, +1 per change (undo included).
    pub version: u64,
    pub modified_by: Arc<str>,
    /// Engine-verified authority of the writer that produced this version (`ROADMAP.md:1621-1622`).
    pub modified_authority: crate::authority::WriterAuthority,
}

impl ProjectFile {
    pub fn new(kind: FileKind, text: Arc<str>, version: u64, by: Arc<str>) -> ProjectFile {
        Self::with_authority(kind, text, version, by, crate::authority::WriterAuthority::Unverified)
    }

    pub fn with_authority(kind: FileKind, text: Arc<str>, version: u64, by: Arc<str>, authority: crate::authority::WriterAuthority) -> ProjectFile {
        ProjectFile { kind, hash: text_hash(&text), text, version, modified_by: by, modified_authority: authority }
    }

    /// [`ProjectFile::with_authority`] with the text's hash as its read worked it out
    /// ([`Stamp::hash`] is [`text_hash`] of the very text read): a mount's landing hashes nothing
    /// again on the engine thread.
    fn read(kind: FileKind, text: Arc<str>, stamp: &Stamp, version: u64, by: Arc<str>, authority: crate::authority::WriterAuthority) -> ProjectFile {
        debug_assert_eq!(stamp.hash, text_hash(&text), "a read's stamp holds its text's hash");
        ProjectFile { kind, hash: stamp.hash, text, version, modified_by: by, modified_authority: authority }
    }
}

/// The content hash files are compared by (store against disk, versions in conflict help).
pub fn text_hash(text: &str) -> u64 {
    let mut h = StableHasher::with_seed(0x7072_6f6a_6563_7400);
    h.write_str(text);
    h.finish()
}

/// Whether a journal path is taste state (`/project/assets/taste/...`): galleries, picks,
/// suggestions, boards and onboarding, written only through the taste tools and the window
/// (`Rule::Taste`, docs/design/GALLERIES.md). Approved results live elsewhere. Compared folded
/// (`assets/Taste/` is the same folder on Windows and macOS: taste review 2), and the folder
/// itself counts (a claim on it).
pub fn is_taste_state(journal: &str) -> bool {
    let f = fold_case(journal);
    f.starts_with("/PROJECT/ASSETS/TASTE/") || f == "/PROJECT/ASSETS/TASTE"
}

/// `/project/<path>`.
pub fn journal_path(path: &str) -> String {
    format!("/{ROOT}/{path}")
}

/// The project path of a journal path (`None` for anything outside `/project/`).
pub fn project_path_of(journal: &str) -> Option<&str> {
    journal.strip_prefix("/project/").filter(|p| !p.is_empty())
}

/// The journal id of a file change (see [`FILE_ID_BASE`]).
pub fn file_id(path: &str) -> u64 {
    FILE_ID_BASE | (specula_core::hash::hash_str(path) >> 1)
}

/// `/project` or anything below it.
pub fn under_root(path: &str) -> bool {
    path == "/project" || path.starts_with("/project/")
}

/// Binary bytes the store's current files may name in all (each at most
/// [`crate::blobs::MAX_BLOB_BYTES`]).
pub const MAX_BINARY_STORE_BYTES: u64 = 1 << 30;

/// The bytes a binary file's pointer names (0 for text files).
pub fn binary_bytes(f: &ProjectFile) -> u64 {
    if f.kind.is_binary() {
        crate::blobs::parse_pointer(&f.text).map_or(0, |(_, b)| b)
    } else {
        0
    }
}

/// Refuses putting a binary file of `bytes` at `path` when the store's binary files would pass
/// [`MAX_BINARY_STORE_BYTES`].
pub fn room_for_binary(files: &BTreeMap<String, ProjectFile>, path: &str, bytes: u64) -> Result<(), WorldError> {
    if bytes > crate::blobs::MAX_BLOB_BYTES {
        return Err(bad("too_large", format!("{path} would be {bytes} bytes; binary project files are at most {}", crate::blobs::MAX_BLOB_BYTES), path).with("bytes", bytes).with("limit", crate::blobs::MAX_BLOB_BYTES));
    }
    let total: u64 = files.iter().filter(|(p, _)| p.as_str() != path).map(|(_, f)| binary_bytes(f)).sum::<u64>() + bytes;
    if total > MAX_BINARY_STORE_BYTES {
        return Err(bad("store_full", format!("the project's binary files would hold {total} bytes; at most {MAX_BINARY_STORE_BYTES}: delete some first"), path).with("limit", MAX_BINARY_STORE_BYTES));
    }
    Ok(())
}

/// Folders binary files of each kind are mirrored in (any folder on the way counts:
/// `assets/textures/stone/wall.png`). Binary files elsewhere are left alone, so a working folder
/// full of screenshots is never copied into the content store.
pub const PNG_FOLDERS: [&str; 5] = ["textures", "images", "references", "icons", "sprites"];
pub const MODEL_FOLDERS: [&str; 1] = ["models"];
pub const WAV_FOLDERS: [&str; 4] = ["audio", "sounds", "music", "voices"];

fn binary_kind(folders: &[&str], ext: Option<&str>) -> Option<FileKind> {
    let within = |names: &[&str]| folders.iter().any(|f| names.contains(f));
    match ext? {
        "png" if within(&PNG_FOLDERS) => Some(FileKind::Png),
        "glb" if within(&MODEL_FOLDERS) => Some(FileKind::Glb),
        "gltf" if within(&MODEL_FOLDERS) => Some(FileKind::Gltf),
        "wav" if within(&WAV_FOLDERS) => Some(FileKind::Wav),
        "ogg" if within(&WAV_FOLDERS) => Some(FileKind::Ogg),
        _ => None,
    }
}

/// The kinds a project cannot work without: its game file, its modules' files (a game cannot
/// run without its rules: a module's `Cargo.toml`, its data and its sources), its notes, its
/// style files (the models' `style.json`, the studio's `style.toml`, the approved `style/`
/// folder), its interface theme, its strings and its screens. They are **the project's own**: a
/// full store never drops one of them for a recipe (docs/design/ORIENTATION.md, "A full
/// store"). Everything else of the project's pool (recipes, sounds, images) fills the room they
/// leave.
pub fn is_own(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::Game
            | FileKind::Cargo
            | FileKind::Rust
            | FileKind::Json
            | FileKind::Note
            | FileKind::Style
            | FileKind::StyleRules
            | FileKind::StyleData
            | FileKind::StyleNotes
            | FileKind::CharacterDna
            | FileKind::UiTheme
            | FileKind::Strings
            | FileKind::UiScreen
    )
}

/// The order a mount takes files in: the project's own kinds first ([`is_own`]: the game file,
/// then its modules' files, the style, the theme, the strings, the screens, the style folder,
/// and the notes last of them, as the most numerous), then everything else; by path within a
/// rank. A mount of a folder past the store's limits keeps the same files whatever the disk's
/// listing order or the paths sort like, at every start.
pub fn rank(kind: FileKind) -> u8 {
    match kind {
        FileKind::Game => 0,
        FileKind::Cargo | FileKind::Json | FileKind::Rust => 1,
        FileKind::Style | FileKind::StyleRules => 2,
        FileKind::UiTheme => 3,
        FileKind::Strings => 4,
        FileKind::UiScreen => 5,
        FileKind::StyleData | FileKind::StyleNotes | FileKind::CharacterDna => 6,
        FileKind::Note => 7,
        _ => 8,
    }
}

/// Files of the store kept for the project's own kinds ([`is_own`]): other files never take the
/// last of these places, so a note, a game file or a screen made while the store is full of
/// recipes still comes in (by a write, or from the disk through the watcher). Why a share kept
/// and not only an order: a mount's order keeps the project's own files at a start, but a store
/// filled by recipes afterwards would refuse the next note. Why this many: a new project has
/// about twenty such files, a project's memory holds at most 1,024 notes
/// (`specula_memoria::MAX_NOTES`), and a quarter of that is room for years of notes while
/// recipes keep 94% of the store; past it, the project's own files still take any place free.
pub const KEPT_FILES: usize = 256;
/// Bytes of text kept the same way (a note is at most 16 KiB: 256 of them).
pub const KEPT_BYTES: usize = 4 << 20;

/// The limits of the project's pool of the store (taste state has its own: [`MAX_TASTE_FILES`]).
/// One value in the engine ([`Limits::STORE`]); tests make smaller ones to fill a store with a
/// few files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub files: usize,
    pub bytes: usize,
    /// The share kept for the project's own kinds ([`KEPT_FILES`], [`KEPT_BYTES`]).
    pub kept_files: usize,
    pub kept_bytes: usize,
}

impl Limits {
    pub const STORE: Limits = Limits { files: MAX_FILES, bytes: MAX_STORE_BYTES, kept_files: KEPT_FILES, kept_bytes: KEPT_BYTES };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::STORE
    }
}

/// Refuses putting `bytes` of text of `kind` at `path` when the file or the store would pass its
/// limits ([`MAX_FILE_BYTES`], [`MAX_FILES`], [`MAX_STORE_BYTES`], and the share kept for the
/// project's own kinds: [`KEPT_FILES`]).
pub fn room_for(files: &BTreeMap<String, ProjectFile>, path: &str, kind: FileKind, bytes: usize) -> Result<(), WorldError> {
    Room::of(files).take(files, path, kind, bytes, 0)
}

/// The store's room as a batch of files comes in (an import, a mount): [`room_for`] and
/// [`room_for_binary`] for each file, against the store **and the batch's files before it**, so
/// a mount of a folder holding more than the store's limits mirrors what fits and no more. Made
/// once a batch from the store; each file then costs a lookup.
///
/// In the project's pool, the project's own kinds ([`is_own`]) may take any place free; other
/// files never take the share kept for them ([`Limits::kept_files`], [`Limits::kept_bytes`]):
/// others + max(own, kept) stays within the limits.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    /// `[project, taste]`: files and bytes of text.
    files: [usize; 2],
    bytes: [usize; 2],
    /// Of the project's pool: the files and bytes of its own kinds.
    own_files: usize,
    own_bytes: usize,
    binary: u64,
    limits: Limits,
}

impl Room {
    pub fn of(files: &BTreeMap<String, ProjectFile>) -> Room {
        Room::with(files, Limits::STORE)
    }

    pub fn with(files: &BTreeMap<String, ProjectFile>, limits: Limits) -> Room {
        let mut r = Room { files: [0; 2], bytes: [0; 2], own_files: 0, own_bytes: 0, binary: 0, limits };
        for (p, f) in files {
            let i = usize::from(is_taste_state(&journal_path(p)));
            r.files[i] += 1;
            r.bytes[i] += f.text.len();
            if i == 0 && is_own(f.kind) {
                r.own_files += 1;
                r.own_bytes += f.text.len();
            }
            r.binary += binary_bytes(f);
        }
        r
    }

    /// Takes room for `path` to hold `text` of `kind` (in place of what `files` holds there now),
    /// or refuses as [`room_for`] and [`room_for_binary`] do. Binary files count among the
    /// files, as a write's do.
    pub fn admit(&mut self, files: &BTreeMap<String, ProjectFile>, path: &str, kind: FileKind, text: &str) -> Result<(), WorldError> {
        let blob = if kind.is_binary() { crate::blobs::parse_pointer(text).map_or(0, |(_, b)| b) } else { 0 };
        self.take(files, path, kind, text.len(), blob)
    }

    /// [`Room::admit`] by sizes: `text` bytes of text (a binary file's pointer) and `blob` bytes
    /// of a binary file's content. A mount asks it with a file's length from its directory entry
    /// before reading the file.
    pub fn take(&mut self, files: &BTreeMap<String, ProjectFile>, path: &str, kind: FileKind, text: usize, blob: u64) -> Result<(), WorldError> {
        if text > MAX_FILE_BYTES {
            return Err(bad("too_large", format!("{path} would be {text} bytes; project files are at most {MAX_FILE_BYTES}"), path).with("bytes", text).with("limit", MAX_FILE_BYTES));
        }
        if blob > crate::blobs::MAX_BLOB_BYTES {
            return Err(bad("too_large", format!("{path} would be {blob} bytes; binary project files are at most {}", crate::blobs::MAX_BLOB_BYTES), path).with("bytes", blob).with("limit", crate::blobs::MAX_BLOB_BYTES));
        }
        let old = files.get(path);
        let i = usize::from(is_taste_state(&journal_path(path)));
        // Taste state has a budget of its own (taste review 2: galleries filled the shared store
        // and broke everyone's project_write); each pool counts only its own files.
        let l = self.limits;
        let (max_files, max_bytes, what) = if i == 1 { (MAX_TASTE_FILES, MAX_TASTE_BYTES, "taste state (galleries: gallery_delete)") } else { (l.files, l.bytes, "the project store") };
        if old.is_none() && self.files[i] >= max_files {
            return Err(bad("store_full", format!("{what} holds {max_files} files, its limit; delete some first"), path).with("limit", max_files));
        }
        let old_len = old.map_or(0, |f| f.text.len());
        let bytes = self.bytes[i] - old_len + text;
        if bytes > max_bytes {
            return Err(bad("store_full", format!("{what} would hold {bytes} bytes of text; at most {max_bytes}"), path).with("limit", max_bytes));
        }
        let was_own = old.is_some_and(|f| is_own(f.kind));
        let own = i == 0 && is_own(kind);
        let (own_files, own_bytes) = (self.own_files - usize::from(was_own) + usize::from(own), self.own_bytes - if was_own { old_len } else { 0 } + if own { text } else { 0 });
        if i == 0 && !own {
            // (Others never take the share kept for the project's own kinds; a rewrite that does
            // not grow is never refused for it, whatever the store held before the share.)
            let others = |files: usize, bytes: usize, own_f: usize, own_b: usize| (files - own_f, bytes - own_b);
            let (of, ob) = others(self.files[0] + usize::from(old.is_none()), bytes, own_files, own_bytes);
            let (_, ob_before) = others(self.files[0], self.bytes[0], self.own_files, self.own_bytes);
            let kept = |n: usize, k: usize| n.max(k);
            if old.is_none() && of + kept(own_files, l.kept_files) > l.files {
                return Err(bad("store_full", format!("{what} keeps its last {} places for the project's own files (game file, modules, notes, style, theme, strings, screens): delete some files first", l.kept_files), path).with("limit", l.files - l.kept_files));
            }
            if ob > ob_before && ob + kept(own_bytes, l.kept_bytes) > l.bytes {
                return Err(bad("store_full", format!("{what} keeps {} MiB of text for the project's own files (game file, modules, notes, style, theme, strings, screens): delete some files first", l.kept_bytes >> 20), path).with("limit", l.bytes - l.kept_bytes));
            }
        }
        let binary = self.binary - old.map_or(0, binary_bytes) + blob;
        if binary > MAX_BINARY_STORE_BYTES {
            return Err(bad("store_full", format!("the project's binary files would hold {binary} bytes; at most {MAX_BINARY_STORE_BYTES}: delete some first"), path).with("limit", MAX_BINARY_STORE_BYTES));
        }
        if old.is_none() {
            self.files[i] += 1;
        }
        self.bytes[i] = bytes;
        if i == 0 {
            (self.own_files, self.own_bytes) = (own_files, own_bytes);
        }
        self.binary = binary;
        Ok(())
    }

    /// Gives back the room of the file `files` holds at `path` (it is removed in this batch).
    pub fn release(&mut self, files: &BTreeMap<String, ProjectFile>, path: &str) {
        if let Some(f) = files.get(path) {
            let i = usize::from(is_taste_state(&journal_path(path)));
            self.files[i] -= 1;
            self.bytes[i] -= f.text.len();
            if i == 0 && is_own(f.kind) {
                self.own_files -= 1;
                self.own_bytes -= f.text.len();
            }
            self.binary -= binary_bytes(f);
        }
    }

    /// [`Room::take`], and when the store is full for a file of the project's own kinds new to
    /// it, the places of the lowest-ranked own files `held` that rank below it ([`rank`]: the
    /// notes first, the last by path among them; never the game file), one at a time until it
    /// fits: **among the project's own files the higher rank wins a full share**. The paths it
    /// displaced (none when it fits as it is), for the caller to take out of the store and count;
    /// when it does not fit even so, nothing is displaced.
    pub fn take_or_displace(&mut self, files: &BTreeMap<String, ProjectFile>, path: &str, kind: FileKind, text: usize, blob: u64, held: &mut Displace) -> Result<Vec<String>, WorldError> {
        let e = match self.take(files, path, kind, text, blob) {
            Ok(()) => return Ok(Vec::new()),
            Err(e) => e,
        };
        if e.code != "store_full" || !is_own(kind) || files.contains_key(path) || is_taste_state(&journal_path(path)) {
            return Err(e);
        }
        let (mut trial, mut gone) = (*self, Vec::new());
        while let Some((r, victim)) = held.lowest.last().cloned() {
            if r <= rank(kind) {
                break;
            }
            held.lowest.pop();
            trial.release(files, &victim);
            gone.push((r, victim));
            if trial.take(files, path, kind, text, blob).is_ok() {
                *self = trial;
                return Ok(gone.into_iter().map(|(_, p)| p).collect());
            }
        }
        // (It does not fit even so: the files stay, and may be displaced by another.)
        held.lowest.extend(gone.into_iter().rev());
        Err(e)
    }
}

/// The project's own files a store holds that a higher-ranked one arriving into a full share may
/// displace ([`Room::take_or_displace`]): every own file but the game file whose text the disk
/// holds as the store does (one whose write is pending is never displaced: its text would be
/// lost), in the order a start takes them ([`rank`], then the path), so the last is displaced
/// first.
#[derive(Default)]
pub struct Displace {
    lowest: Vec<(u8, String)>,
}

impl Displace {
    pub fn of(files: &BTreeMap<String, ProjectFile>, on_disk: impl Fn(&str, &ProjectFile) -> bool) -> Displace {
        let mut lowest: Vec<(u8, String)> = files.iter().filter(|(p, f)| is_own(f.kind) && f.kind != FileKind::Game && !is_taste_state(&journal_path(p)) && on_disk(p, f)).map(|(p, f)| (rank(f.kind), p.clone())).collect();
        lowest.sort();
        Displace { lowest }
    }
}

fn bad(code: &'static str, message: impl Into<String>, path: &str) -> WorldError {
    WorldError::new(code, message).with("path", path)
}

/// Names Windows reserves (with any extension): never valid file names.
fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| {
        let mut c = n.chars();
        matches!((c.next(), c.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
    });
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT")
}

/// Unconditional character DNA identifier check matching `specula_studio::dna::valid_id`
/// (1..=64 ASCII chars, starting with a lowercase letter, using `a-z`, `0-9`, `_`, `-`, and
/// rejecting Windows reserved DOS device stems) so `specula` builds cleanly without `feature = "editor"`.
fn valid_dna_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase()
        || !bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return false;
    }
    !device_name(id)
}

/// `name` folded for case-insensitive comparison the way Windows compares file names (Unicode
/// simple uppercase): `Ä` and `ä` are one file there.
pub fn fold_case(name: &str) -> String {
    name.chars().flat_map(char::to_uppercase).collect()
}

/// Checks a project path (`assets/ui/hud.json`): `/`-separated names valid as entity names and
/// as file names on every platform (no `\ : * ? " < > |`, no leading `.`, no trailing `.` or
/// space, no device names), at most 16 segments.
pub fn check_path(path: &str) -> Result<(), WorldError> {
    if path.is_empty() || path.starts_with('/') || path.ends_with('/') {
        return Err(bad("invalid_path", "project paths are relative, like \"assets/ui/hud.json\" (project_list shows them)", path));
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > MAX_SEGMENTS {
        return Err(bad("invalid_path", format!("project paths are at most {MAX_SEGMENTS} segments deep"), path));
    }
    for s in &segments {
        validate_name(s).map_err(|e| bad("invalid_path", format!("{path}: {}", e.message), path))?;
        let why = if s.starts_with('.') {
            Some("names starting with '.' are hidden files, never mirrored")
        } else if s.ends_with('.') || s.ends_with(' ') {
            Some("names may not end with '.' or a space")
        } else if s.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
            Some("names may not contain \\ : * ? \" < > |")
        } else if device_name(s) {
            Some("that name is reserved by Windows")
        } else {
            None
        };
        if let Some(why) = why {
            return Err(bad("invalid_path", format!("{path}: {why}"), path));
        }
    }
    Ok(())
}

/// Which mount a file belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountKind {
    Assets,
    Module,
    /// A project's own folder ([`ROOT_MOUNT`]): its game file and its notes, and nothing else
    /// (assets and modules have mounts of their own).
    Root,
}

/// A folder mirrored under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    /// `assets` or `modules/<name>`.
    pub name: String,
    pub root: PathBuf,
    pub kind: MountKind,
}

/// The most folders a recipe lies in below the `models` or `recipes` folder it belongs to, that
/// folder counted: `models/x.json` is at depth 1, `models/props/x.json` at 2, and depth
/// [`RECIPE_DEPTH`] is the deepest the store mirrors (the old walk of the disk went as deep).
pub const RECIPE_DEPTH: usize = 8;

/// The kind of the file at `rel` (`/`-separated, inside a mount), or `None` when files there
/// aren't mirrored.
///
/// In the assets mount a `.json` file directly in a folder named `ui`, `sounds`, `music`,
/// `music_sets`, `story`, `anims`, `timelines` or `strings` is of that folder's kind, wherever
/// that folder is (`reputation.json` and `rpg.json` at the assets root are `Reputation` and
/// `Rpg`, and `voices/<pack>/pack.json` is `VoicePack`); any other `.json` below a folder named
/// Suffix of baked sprite-sheet frame-data JSON files mirrored under `sprites/` (`sprite_bake`).
/// Kept in `project` (not gated behind `feature = "agent"`) so `project::kind_for` and
/// `sprite_bake::FRAMES_SUFFIX` always share one single source of truth.
pub const SPRITE_SHEET_SUFFIX: &str = ".sheet.json";

/// `models` or `recipes` is a recipe, down to [`RECIPE_DEPTH`] folders (the nearest such folder
/// counts; `models/exports`, where `model_export` writes, holds no recipes).
pub fn kind_for(mount: MountKind, rel: &str) -> Option<FileKind> {
    kind_at(mount, rel, RECIPE_DEPTH)
}

/// [`kind_for`] for a file the store does not mirror because it lies too deep: the kind it
/// would have at any depth (for the counts of what is not listed, [`Unmirrored::TooDeep`]).
pub fn kind_at_any_depth(mount: MountKind, rel: &str) -> Option<FileKind> {
    kind_at(mount, rel, usize::MAX)
}

/// The depth of a file below the nearest of `folders` named `models` or `recipes`, that folder
/// counted, and whether it lies in `model_export`'s folder for exports (`models/exports`).
fn recipe_depth(folders: &[&str]) -> Option<(usize, bool)> {
    let i = folders.iter().rposition(|f| matches!(*f, "recipes" | "models"))?;
    Some((folders.len() - i, folders[i] == "models" && folders.get(i + 1) == Some(&"exports")))
}

fn kind_at(mount: MountKind, rel: &str, recipe_depth_max: usize) -> Option<FileKind> {
    let segments: Vec<&str> = rel.split('/').collect();
    let name = *segments.last()?;
    let parent = segments.len().checked_sub(2).map(|i| segments[i]);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match mount {
        MountKind::Assets => {
            if name == "style.json" {
                return Some(FileKind::Style);
            }
            if name == "style.toml" {
                return Some(FileKind::StyleRules);
            }
            if segments.len() == 1 && name == "reputation.json" {
                return Some(FileKind::Reputation);
            }
            if segments.len() == 1 && name == "rpg.json" {
                return Some(FileKind::Rpg);
            }
            if segments.len() == 3 && segments[0] == "voices" && name == "pack.json" {
                return Some(FileKind::VoicePack);
            }
            // The taste folder at the assets root (galleries, picks, boards, onboarding: private),
            // and the style folder (what the human approved from them: tracked).
            if segments.len() >= 2 && segments[0] == "taste" {
                return (ext.as_deref() == Some("json")).then_some(FileKind::Taste);
            }
            if segments.len() == 2 && segments[0] == "style" {
                return match ext.as_deref() {
                    Some("json") => Some(FileKind::StyleData),
                    Some("md") => Some(FileKind::StyleNotes),
                    _ => None,
                };
            }
            if segments.len() == 2 && segments[0] == "characters" {
                return name
                    .strip_suffix(".dna.json")
                    .is_some_and(valid_dna_id)
                    .then_some(FileKind::CharacterDna);
            }
            if segments.len() == 2 && segments[0] == "shaders" && ext.as_deref() == Some("spesh") {
                let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or("");
                let ok = !stem.is_empty()
                    && name.len() <= 64
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
                return ok.then_some(FileKind::Shader);
            }
            if recipe_depth(&segments[..segments.len() - 1]).is_some_and(|(_, is_exports)| is_exports) {
                let lower_name = name.to_ascii_lowercase();
                let is_export_artifact = matches!(
                    ext.as_deref(),
                    Some("gltf" | "obj" | "mtl" | "stl" | "usda" | "bin" | "png")
                ) || lower_name.ends_with(".manifest.json");
                if is_export_artifact {
                    return Some(FileKind::Export);
                }
            }
            if let Some(k) = binary_kind(&segments[..segments.len() - 1], ext.as_deref()) {
                return Some(k);
            }
            if ext.as_deref() != Some("json") {
                return None;
            }
            match parent? {
                "ui" if name == "theme.json" => Some(FileKind::UiTheme),
                "ui" => Some(FileKind::UiScreen),
                "sounds" => Some(FileKind::Sound),
                "music" => Some(FileKind::Music),
                "music_sets" => Some(FileKind::MusicSet),
                "story" => Some(FileKind::Story),
                "anims" => Some(FileKind::AnimSet),
                "timelines" => Some(FileKind::Timeline),
                "strings" => Some(FileKind::Strings),
                // A baked sheet's frame data only (`sprite_bake`): any other JSON in a sprites
                // folder (a hand-made sheet's own) is the project's to keep as it is, unread.
                "sprites" if name.ends_with(SPRITE_SHEET_SUFFIX) => Some(FileKind::SpriteSheet),
                // A project's own effects, flat at the assets root (`effects/<name>.json`).
                "effects" if segments.len() == 2 => Some(FileKind::Effectus),
                // A new project keeps its models in `models/` (scaffold.rs, notes/models.md) and
                // Sepulcra in `recipes/`: the model library reads either, at any depth, so both
                // are mirrored, in their subfolders too.
                _ => match recipe_depth(&segments[..segments.len() - 1]) {
                    Some((depth, false)) if depth <= recipe_depth_max => Some(FileKind::Recipe),
                    _ => None,
                },
            }
        }
        MountKind::Module => match (segments.len(), segments[0], ext.as_deref()) {
            (1, "Cargo.toml", _) => Some(FileKind::Cargo),
            (1, _, Some("json")) => Some(FileKind::Json),
            (n, "src", Some("rs")) if n >= 2 => Some(FileKind::Rust),
            _ => None,
        },
        // The game file, and notes named by their ids (`notes/gate-lives.md`), flat.
        MountKind::Root => match segments.as_slice() {
            [GAME_FILE] => Some(FileKind::Game),
            [crate::elementa::FILE] => Some(FileKind::Elements),
            #[cfg(feature = "agent")]
            [NOTES, file] => file.strip_suffix(".md").is_some_and(specula_memoria::id_ok).then_some(FileKind::Note),
            _ => None,
        },
    }
}

impl Mount {
    /// Where `rel` lives on disk.
    pub fn disk_path(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for s in rel.split('/') {
            p.push(s);
        }
        p
    }

    /// The project path of `rel` (the root mount's files are named as they lie).
    pub fn path_of(&self, rel: &str) -> String {
        if self.name.is_empty() {
            rel.to_owned()
        } else {
            format!("{}/{rel}", self.name)
        }
    }

    /// The path inside this mount that the project path `path` names, if it is this mount's.
    /// The root mount holds only the paths it mirrors (its game file, `elements.json` and its notes): any
    /// other path is some other mount's, or nobody's.
    pub fn rel_of<'p>(&self, path: &'p str) -> Option<&'p str> {
        if self.name.is_empty() {
            return kind_for(self.kind, path).map(|_| path);
        }
        path.strip_prefix(&self.name).and_then(|r| r.strip_prefix('/')).filter(|r| !r.is_empty())
    }
}

/// Why a file of a kind the store mirrors is not in the store. Each is counted by the kind it
/// would be listed as, and said by the orientation and the catalogue in the engine's own fixed
/// words with numbers only ([`Unmirrored::says`]): never by the file's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unmirrored {
    /// The store held its limit of files or of text when the file was found ([`MAX_FILES`],
    /// [`MAX_STORE_BYTES`], [`MAX_BINARY_STORE_BYTES`], with [`KEPT_FILES`] kept for the
    /// project's own kinds): mirrored when it next changes on disk with room in the store. A
    /// start fills the store in the same order ([`rank`], then the path), so the same files are
    /// left out again until some are deleted.
    PastLimit,
    /// Its name, or a folder's on its path, is not Unicode text (no path can name it).
    NameNotText,
    /// Its path holds a name some system refuses ([`check_path`]).
    NameNotAllowed,
    /// It lies deeper than the store mirrors ([`RECIPE_DEPTH`] folders below a `models` or
    /// `recipes` folder, 16 names a path).
    TooDeep,
    /// Its bytes cannot be mirrored: not UTF-8 text, or the disk would not give them.
    Unreadable,
    /// A name on its path is longer than a name may be ([`crate::world::MAX_NAME_CHARS`]
    /// characters).
    NameTooLong,
    /// It is larger than a file is mirrored: more than [`MAX_FILE_BYTES`] of text, or a binary
    /// file past [`crate::blobs::MAX_BLOB_BYTES`].
    TooLarge,
}

impl Unmirrored {
    pub const ALL: [Unmirrored; 7] = [Unmirrored::PastLimit, Unmirrored::NameNotText, Unmirrored::NameNotAllowed, Unmirrored::TooDeep, Unmirrored::Unreadable, Unmirrored::NameTooLong, Unmirrored::TooLarge];

    /// Its key in an answer.
    pub fn key(self) -> &'static str {
        match self {
            Unmirrored::PastLimit => "past_the_store_limits",
            Unmirrored::NameNotText => "name_not_text",
            Unmirrored::NameNotAllowed => "name_not_allowed",
            Unmirrored::TooDeep => "too_deep",
            Unmirrored::Unreadable => "unreadable",
            Unmirrored::NameTooLong => "name_too_long",
            Unmirrored::TooLarge => "too_large",
        }
    }

    /// What it means, in the engine's words.
    pub fn says(self) -> String {
        match self {
            Unmirrored::PastLimit => format!("the store held its limit ({MAX_FILES} files, {} MiB of text) when the file was found ({KEPT_FILES} places and {} MiB kept for the project's own files: game file, modules, notes, style, theme, strings, screens): it is mirrored when it next changes on disk with room; a start fills the store in the same order (the project's own files first, then by path), so it stays out until files are deleted; a project_read of it takes it in when the store has room", MAX_STORE_BYTES >> 20, KEPT_BYTES >> 20),
            Unmirrored::NameNotText => "a name on its path is not Unicode text: rename it on disk".to_owned(),
            Unmirrored::NameNotAllowed => "a name on its path is one some system refuses (\\ : * ? \" < > |, a leading dot, a trailing dot or space, a device name): rename it on disk".to_owned(),
            Unmirrored::TooDeep => format!("deeper than the store mirrors ({RECIPE_DEPTH} folders below a models or recipes folder, that folder counted; 16 names a path)"),
            Unmirrored::Unreadable => "its bytes cannot be mirrored: they are not UTF-8 text, or the disk would not give them".to_owned(),
            Unmirrored::TooLarge => format!("larger than a file is mirrored ({} MiB of text, {} MiB for an image, a model or a sound)", MAX_FILE_BYTES >> 20, crate::blobs::MAX_BLOB_BYTES >> 20),
            Unmirrored::NameTooLong => format!("a name on its path is longer than {} characters: rename it on disk", crate::world::MAX_NAME_CHARS),
        }
    }
}

/// Files not in the store, by the label they would be listed under
/// ([`crate::orient::left_out_label`]) and why.
pub type Tally = BTreeMap<(&'static str, Unmirrored), usize>;

/// A file's size and modification time.
pub type Meta = (u64, Option<SystemTime>);

/// A mount's files found on disk.
#[derive(Debug, Default)]
pub struct Scanned {
    /// `(rel path, kind, size and time)`, in path order. The size and time are the directory
    /// entry's: nothing is opened to list a file.
    pub files: Vec<(String, FileKind, Meta)>,
    /// `(rel path, why)`: files of a known kind that weren't mirrored (too big, not UTF-8, bad name).
    pub skipped: Vec<(String, String)>,
    /// The entry budget ran out: some folders weren't looked at.
    pub truncated: bool,
    /// Files of a listed kind the walk found and the store cannot mirror, whatever reads them
    /// (a name that is not text or not allowed, a path too deep).
    pub unlisted: Tally,
    /// The project's own folders ([`own_places`]) that held more than [`OWN_FOLDER_ENTRIES`]
    /// entries, by the label of what they hold (`notes`, `interface`, `strings`, `style folder`,
    /// `module files`): the rest of such a folder was not looked at.
    pub capped: Vec<&'static str>,
    /// Looks by name at the mount's own places (`own_places`: a file asked of the disk, a folder
    /// looked at before it is listed): one a place, at most [`MAX_OWN_PLACES`], whatever the
    /// folders hold.
    pub looks: usize,
}

/// The most own places a mount has (the assets': `style.json`, `style.toml`, `ui/`, `strings/`,
/// `style/`): the bound on a mount's looks by name ([`Scanned::looks`]).
pub const MAX_OWN_PLACES: usize = 5;

/// Entries listed of each of a mount's own folders ([`own_places`]): their own count, apart
/// from the walk's [`SCAN_ENTRIES`]. Why this many: a project's memory reads at most 1,024 notes
/// (`specula_memoria::MAX_NOTES`), a new project has seven screens and one string table, and a
/// module four files (the repository's example modules: two to four files, 10 to 54 KB); twice
/// the notes a memory reads is room for a folder that also holds other files. Past it the
/// folder is said to hold more than was looked at ([`Scanned::capped`]), never "none".
pub const OWN_FOLDER_ENTRIES: usize = 2048;

/// A place of a mount the project's own files live in, looked up by its name before any other
/// folder is listed and outside the walk's budget.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// A file, asked of the disk by its name.
    File(&'static str),
    /// A folder's own entries (`""`: the mount's own folder), at most [`OWN_FOLDER_ENTRIES`] of
    /// them; its subfolders are left to the walk (in the assets) or not mirrored.
    Flat(&'static str, &'static str),
    /// A folder and everything below it, at most [`OWN_FOLDER_ENTRIES`] entries in all.
    Tree(&'static str, &'static str),
}

/// Where a mount's own files live: the game file, `elements.json` and the notes of a project's
/// folder (the root mount is never walked: a file of its own not named here never reaches the
/// store at the start); the style files, the interface, the strings and the approved style
/// folder at the assets root; a module's manifest, its data and its sources. Every other file of
/// the assets is found by the walk, with its budget. (A screen in a `ui` folder deeper down is
/// the walk's to find.)
fn own_places(kind: MountKind) -> &'static [Place] {
    match kind {
        MountKind::Root => &[Place::File(GAME_FILE), Place::File(crate::elementa::FILE), Place::Flat(NOTES, "notes")],
        MountKind::Assets => &[Place::File("style.json"), Place::File("style.toml"), Place::Flat("ui", "interface"), Place::Flat("strings", "strings"), Place::Flat("style", "style folder")],
        MountKind::Module => &[Place::File("Cargo.toml"), Place::Flat("", "module files"), Place::Tree("src", "module files")],
    }
}

/// A folder to list: its path on disk, its path inside the mount, its depth, and whether a name
/// on its path is not text.
type Folder = (PathBuf, String, usize, bool);

/// Lists one folder's entries, at most `*left` of them (each counts one): its files of a known
/// kind go into `out` (what cannot be mirrored is counted there), its subfolders come back,
/// last name first. `skip`: names at the mount's own folder already looked up by name. The
/// `bool`: every entry was listed.
fn list_folder(mount: &Mount, (dir, rel, depth, lossy_dir): &Folder, left: &mut usize, skip: &[&str], out: &mut Scanned) -> (Vec<Folder>, bool) {
    let (depth, lossy_dir) = (*depth, *lossy_dir);
    let mut sub = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return (sub, true) };
    let mut whole = true;
    let mut names: Vec<(String, bool, std::ffi::OsString, std::fs::FileType, Option<Meta>)> = Vec::new();
    for entry in entries.flatten() {
        if *left == 0 {
            whole = false;
            break;
        }
        *left -= 1;
        let Ok(ft) = entry.file_type() else { continue };
        let os = entry.file_name();
        let (name, lossy) = match os.to_str() {
            Some(n) => (n.to_owned(), false),
            None => (os.to_string_lossy().into_owned(), true),
        };
        // (A regular file's size and time as its directory entry gives them: on Windows the
        // listing carries them, so nothing more is asked of the disk.)
        let meta = entry.metadata().ok().map(|m| (m.len(), m.modified().ok()));
        names.push((name, lossy, os, ft, meta));
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, lossy, os, ft, meta) in names.into_iter().rev() {
        if name.starts_with('.') || ft.is_symlink() || (depth == 0 && skip.contains(&name.as_str())) {
            continue;
        }
        let lossy = lossy || lossy_dir;
        let child_rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if ft.is_dir() {
            if depth + 1 < SCAN_DEPTH && !SKIP_DIRS.contains(&name.as_str()) {
                sub.push((dir.join(&os), child_rel, depth + 1, lossy));
            }
        } else if ft.is_file() {
            take_file(mount, child_rel, lossy, meta, out);
        }
    }
    (sub, whole)
}

/// A file found at `rel`: listed in `out` when the store can mirror it, else counted by why.
fn take_file(mount: &Mount, rel: String, lossy: bool, meta: Option<Meta>, out: &mut Scanned) {
    if lossy {
        if let Some(kind) = kind_at_any_depth(mount.kind, &rel) {
            tally(&mut out.unlisted, mount, &rel, kind, Unmirrored::NameNotText);
        }
        return;
    }
    let Some(kind) = kind_for(mount.kind, &rel) else {
        if let Some(kind) = kind_at_any_depth(mount.kind, &rel) {
            tally(&mut out.unlisted, mount, &rel, kind, Unmirrored::TooDeep);
        }
        return;
    };
    let path = mount.path_of(&rel);
    if let Err(e) = check_path(&path) {
        let why = if path.split('/').count() > MAX_SEGMENTS {
            Unmirrored::TooDeep
        } else if path.split('/').any(|s| s.chars().count() > crate::world::MAX_NAME_CHARS) {
            Unmirrored::NameTooLong
        } else {
            Unmirrored::NameNotAllowed
        };
        tally(&mut out.unlisted, mount, &rel, kind, why);
        out.skipped.push((rel, e.message));
        return;
    }
    // (A file gone between its listing and now has no size: it is listed with none, and read,
    // or not, as it is then.)
    out.files.push((rel, kind, meta.unwrap_or((0, None))));
}

#[cfg(feature = "agent")]
fn tally(t: &mut Tally, mount: &Mount, rel: &str, kind: FileKind, why: Unmirrored) {
    if let Some(label) = crate::orient::left_out_label(&mount.path_of(rel), kind) {
        *t.entry((label, why)).or_default() += 1;
    }
}

#[cfg(not(feature = "agent"))]
fn tally(_t: &mut Tally, _mount: &Mount, _rel: &str, _kind: FileKind, _why: Unmirrored) {}

/// Lists the files of known kinds under `mount` (see the module docs for what is skipped), and
/// counts those of a listed kind it cannot mirror ([`Scanned::unlisted`]).
pub fn scan(mount: &Mount) -> Scanned {
    scan_within(mount, SCAN_ENTRIES)
}

/// [`scan`] within `budget` entries.
///
/// **The project's own files are looked up where they live, never found by the walk**
/// ([`own_places`]): the game file and the style files by their names, the notes, the
/// interface, the strings, the style folder and a module's files by their own folders, each
/// within [`OWN_FOLDER_ENTRIES`] entries of its own ([`Scanned::capped`] says which held more),
/// before any other folder is listed. So no number of other files, at a project's root or in
/// any folder of its assets, stands between the engine and its game file. Only then are the
/// assets' other folders walked, within `budget` entries in all ([`Scanned::truncated`] when it
/// ran out), folders of recipes (`models`, `recipes`) after every other folder. A project's own
/// folder and a module's are never walked: nothing else in them is mirrored.
pub fn scan_within(mount: &Mount, budget: usize) -> Scanned {
    let mut out = Scanned::default();
    let mut skip: Vec<&str> = Vec::new();
    let mut later: Vec<Folder> = Vec::new();
    for place in own_places(mount.kind) {
        out.looks += 1;
        match *place {
            Place::File(name) => {
                skip.push(name);
                let disk = mount.root.join(name);
                if let Some(meta) = stat(&disk) {
                    take_file(mount, name.to_owned(), false, Some(meta), &mut out);
                }
            }
            Place::Flat(name, label) | Place::Tree(name, label) => {
                skip.push(name);
                let dir = if name.is_empty() { mount.root.clone() } else { mount.root.join(name) };
                // (A linked folder is not followed, as the walk follows none. A folder that is
                // not there, or a file in its place, is found by listing it: the listing's own
                // answer, nothing asked first.)
                if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
                    continue;
                }
                let tree = matches!(place, Place::Tree(..));
                let mut left = OWN_FOLDER_ENTRIES;
                let mut folders = vec![(dir, name.to_owned(), usize::from(!name.is_empty()), false)];
                let mut whole = true;
                while let Some(folder) = folders.pop() {
                    let (sub, all) = list_folder(mount, &folder, &mut left, &skip, &mut out);
                    whole &= all;
                    if !all {
                        break;
                    }
                    if tree {
                        folders.extend(sub);
                    } else if mount.kind == MountKind::Assets && !name.is_empty() {
                        later.extend(sub);
                    }
                }
                if !whole && !out.capped.contains(&label) {
                    out.capped.push(label);
                }
            }
        }
    }
    if mount.kind == MountKind::Assets {
        let mut budget = budget;
        let mut deferred: Vec<Folder> = Vec::new();
        // (A folder whose name is not text is walked by its name made text, to count what is in
        // it: nothing below it can be named, so nothing below it is mirrored. An own folder's
        // subfolders are walked first, as they were listed.)
        let mut stack: Vec<Folder> = vec![(mount.root.clone(), String::new(), 0, false)];
        stack.extend(later.into_iter().rev());
        while let Some(folder) = stack.pop().or_else(|| deferred.pop()) {
            let (sub, all) = list_folder(mount, &folder, &mut budget, &skip, &mut out);
            out.truncated |= !all;
            for f in sub {
                let name = f.1.rsplit('/').next().unwrap_or("");
                if matches!(name, "models" | "recipes") { deferred.push(f) } else { stack.push(f) }
            }
        }
    }
    out.files.sort();
    out
}

/// How close to now a file's modification time may be and still not be trusted alone to tell
/// one write from a second write of identical byte length (see `models::FRESH` and
/// `docs/design/WORKERS.md`). While fresh (`< 2 s` old), the file is read and compared by hash.
const FRESH: Duration = Duration::from_secs(2);

fn now() -> SystemTime {
    #[cfg(test)]
    if let Some(now) = NOW.get() {
        return now;
    }
    SystemTime::now()
}

fn old_enough(time: SystemTime, before: SystemTime, after: SystemTime) -> bool {
    before.duration_since(time).is_ok_and(|d| d > FRESH) || time.duration_since(after).is_ok_and(|d| d > FRESH)
}

#[cfg(test)]
thread_local! {
    /// Tests: clock override for `old_enough`, so tests exercise fresh vs settled mtimes with
    /// zero sleeps.
    static NOW: std::cell::Cell<Option<SystemTime>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
type IoHook = Arc<dyn Fn(&Path) + Send + Sync>;
#[cfg(test)]
static IO_HOOKS: Mutex<Vec<(PathBuf, IoHook)>> = Mutex::new(Vec::new());

#[cfg(test)]
fn io_hook(path: &Path) {
    let hooks: Vec<IoHook> = IO_HOOKS.lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|(r, _)| path.starts_with(r)).map(|(_, f)| Arc::clone(f)).collect();
    for f in hooks {
        f(path);
    }
}

/// Tests only: observes every `stat` / `read_bytes` under `root` on whichever thread runs it.
#[cfg(test)]
pub(crate) fn watch_disk_io(root: &Path, hook: impl Fn(&Path) + Send + Sync + 'static) -> IoWatch {
    IO_HOOKS.lock().unwrap_or_else(|p| p.into_inner()).push((root.to_owned(), Arc::new(hook)));
    IoWatch(root.to_owned())
}

#[cfg(test)]
pub(crate) struct IoWatch(PathBuf);

#[cfg(test)]
impl Drop for IoWatch {
    fn drop(&mut self) {
        IO_HOOKS.lock().unwrap_or_else(|p| p.into_inner()).retain(|(r, _)| *r != self.0);
    }
}

/// What the engine last saw of a file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    pub mtime: Option<SystemTime>,
    /// [`text_hash`] of the text.
    pub hash: u64,
}

impl Stamp {
    fn same_file(&self, meta: (u64, Option<SystemTime>)) -> bool {
        (self.len, self.mtime) == meta
    }

    /// Whether `meta` matches this stamp and its mtime is older than [`FRESH`] (`settled`), so
    /// two same-size writes within one OS clock tick cannot share it and content reading can be
    /// skipped. A `hash == 0` sentinel (written by [`Disk::back_up_and_release`] for a backed-up
    /// unreadable file about to be overwritten) is trusted at once while `(len, mtime)` matches.
    fn trusted_same(&self, meta: (u64, Option<SystemTime>), settled: bool) -> bool {
        self.same_file(meta) && (self.hash == 0 || (settled && self.mtime.is_some()))
    }
}

/// Size and modification time of a regular file (links and folders are `None`).
fn stat(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    #[cfg(test)]
    io_hook(path);
    let m = std::fs::symlink_metadata(path).ok()?;
    m.file_type().is_file().then(|| (m.len(), m.modified().ok()))
}

/// [`stat`] together with whether the modification time is older than [`FRESH`] (`settled`).
fn stat_checked(path: &Path) -> Option<(Meta, bool)> {
    let before = now();
    let meta = stat(path)?;
    let after = now();
    let settled = meta.1.is_some_and(|t| old_enough(t, before, after));
    Some((meta, settled))
}

/// Reads a mirrored file: at most [`MAX_FILE_BYTES`], UTF-8 (a byte-order mark is kept: it is
/// the file's).
pub fn read_text(path: &Path) -> Result<(Arc<str>, Stamp), String> {
    read_text_counted(path).0
}

/// A file's bytes, with its size and time as asked before the read.
type FileBytes = (Vec<u8>, u64, Option<SystemTime>);

/// A regular file's bytes, at most `max` (one byte past it is read, to tell a file past the
/// limit, whatever the file grew to since its size was asked), with the size and time asked
/// before the read; and the bytes read, whatever came of it.
fn read_bytes(path: &Path, max: u64, what: &str) -> (Result<FileBytes, String>, u64) {
    let Some((len, mtime)) = stat(path) else { return (Err("not a regular file".to_owned()), 0) };
    if len > max {
        return (Err(format!("{len} bytes; {what} are mirrored up to {max}")), 0);
    }
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return (Err(e.to_string()), 0),
    };
    let mut bytes = Vec::with_capacity(len as usize);
    let r = std::io::Read::read_to_end(&mut std::io::Read::take(file, max + 1), &mut bytes);
    let read = bytes.len() as u64;
    if let Err(e) = r {
        return (Err(e.to_string()), read);
    }
    if read > max {
        return (Err(format!("{read} bytes; {what} are mirrored up to {max}")), read);
    }
    (Ok((bytes, len, mtime)), read)
}

/// [`read_text`], and the bytes it read (what a mount counts: [`Disk::bytes_read`]).
fn read_text_counted(path: &Path) -> (Result<(Arc<str>, Stamp), String>, u64) {
    let (got, read) = read_bytes(path, MAX_FILE_BYTES as u64, "files of text");
    let made = got.and_then(|(bytes, len, mtime)| {
        let text = String::from_utf8(bytes).map_err(|e| format!("not UTF-8 text (byte {})", e.utf8_error().valid_up_to()))?;
        let hash = text_hash(&text);
        // The time read after the content: a write landing in between shows as a changed stamp
        // later.
        let (len2, mtime2) = stat(path).unwrap_or((len, mtime));
        let stamp = if (len2, mtime2) == (text.len() as u64, mtime) { Stamp { len: len2, mtime, hash } } else { Stamp { len: text.len() as u64, mtime: None, hash } };
        Ok((Arc::from(text), stamp))
    });
    (made, read)
}

/// Reads a binary file: at most [`crate::blobs::MAX_BLOB_BYTES`]; its bytes go into the content
/// store (`store`; `None` only computes the pointer) and the pointer text comes back.
pub fn read_blob(path: &Path, store: Option<&crate::blobs::ContentStore>) -> Result<(Arc<str>, Stamp), String> {
    read_blob_counted(path, store).0
}

/// [`read_blob`], and the bytes it read.
fn read_blob_counted(path: &Path, store: Option<&crate::blobs::ContentStore>) -> (Result<(Arc<str>, Stamp), String>, u64) {
    let (got, read) = read_bytes(path, crate::blobs::MAX_BLOB_BYTES, "binary files");
    let made = got.and_then(|(bytes, len, mtime)| {
        let id = match store {
            Some(s) => s.put(&bytes).map_err(|e| format!("not stored in the content store: {e}"))?,
            None => crate::blobs::BlobId::of(&bytes),
        };
        let text = crate::blobs::pointer(id, bytes.len() as u64);
        let hash = text_hash(&text);
        let (len2, mtime2) = stat(path).unwrap_or((len, mtime));
        let stamp = if (len2, mtime2) == (bytes.len() as u64, mtime) { Stamp { len: len2, mtime, hash } } else { Stamp { len: bytes.len() as u64, mtime: None, hash } };
        Ok((Arc::from(text), stamp))
    });
    (made, read)
}

/// Reads a mirrored file of `kind`: text ([`read_text`]) or binary ([`read_blob`]).
pub fn read_entry(path: &Path, kind: FileKind, store: Option<&crate::blobs::ContentStore>) -> Result<(Arc<str>, Stamp), String> {
    read_entry_counted(path, kind, store).0
}

/// [`read_entry`], and the bytes it read from the disk, whatever came of it.
fn read_entry_counted(path: &Path, kind: FileKind, store: Option<&crate::blobs::ContentStore>) -> (Result<(Arc<str>, Stamp), String>, u64) {
    if kind.is_binary() {
        read_blob_counted(path, store)
    } else {
        let (read, n) = read_text_counted(path);
        let Ok(read) = read else { return (read, n) };
        // A timeline is parsed where it is read (the watcher's or the scan's thread), so the
        // engine thread never parses one to play or list it (docs/design/TIMELINE.md).
        if kind == FileKind::Timeline {
            crate::timeline::warm(&read.0, read.1.hash);
        }
        // So is an effect file (the engine thread finds it parsed: `crate::effectus`).
        if kind == FileKind::Effectus {
            crate::effectus::warm(&read.0, read.1.hash);
        }
        (Ok(read), n)
    }
}

/// A file a mount found: `(rank, project path, which mount, path inside it, kind, size and
/// time)`, in the order a mount takes them ([`rank`], then the path).
pub type Found = (u8, String, usize, String, FileKind, Meta);

/// One mount's walk, as [`Disk::take_mounted`] keeps it: files of a known kind not mirrored,
/// whether the walk was cut short, what it counted that the store cannot mirror, and its own
/// folders past their caps ([`Scanned`]).
#[derive(Debug, Default)]
pub struct Walk {
    pub skipped: Vec<(String, String)>,
    pub truncated: bool,
    pub unlisted: Tally,
    pub capped: Vec<&'static str>,
}

/// What a mount's disk work found and read, as plain data ([`read_mounts`], on a worker): what
/// [`Disk::take_mounted`] takes in on the engine thread. No world, no store.
#[derive(Debug, Default)]
pub struct MountRead {
    /// Every file found, in the order a mount takes them.
    pub found: Vec<Found>,
    /// Each mount's walk, in the order of the mounts.
    pub walks: Vec<Walk>,
    /// What each file read held, or why it could not be mirrored, by project path.
    pub reads: BTreeMap<String, Result<(Arc<str>, Stamp), String>>,
    /// Bytes asked of the disk, of text and of binary files ([`Disk::bytes_read`]).
    pub bytes_read: [u64; 2],
    /// Looks by name at the mounts' own places ([`Scanned::looks`]).
    pub looks: usize,
    /// The work was told to stop before every file it had room for was read.
    pub cancelled: bool,
}

/// A mount's read being taken in on the engine thread, a slice of its files at a time
/// ([`Disk::take_begin`], [`Disk::take_some`], [`Disk::take_end`]): a read of any size is taken in
/// without holding the engine thread past a slice.
pub struct Taking {
    read: MountRead,
    /// The next of `read.found` to look at.
    next: usize,
    room: Room,
    held: Displace,
    displaced: BTreeSet<String>,
    files: Vec<(String, FileKind, Arc<str>, Stamp)>,
    /// What the walks did not mirror, found while taking (the walk's index, the path, why).
    skipped: Vec<(usize, String, String)>,
    /// Files refused while taking, in the order they were looked at: counted
    /// ([`Disk::refuse`]) only by [`Disk::take_end`], so a take dropped partway (a mount stopped,
    /// cancelled or read again) or begun again leaves no refusal of a file that never landed.
    refused: Vec<(String, FileKind, Unmirrored, FoundAs)>,
}

/// A file's size and time as a walk found it.
type FoundAs = (u64, Option<SystemTime>);

impl Taking {
    /// How many of the files found have been looked at, and how many were found.
    pub fn progress(&self) -> (usize, usize) {
        (self.next, self.read.found.len())
    }
}

/// A mount's disk work, which touches nothing of the engine's: each mount's folders listed
/// ([`scan`]) and its files read in the order a mount takes them, **as many as the store's
/// limits have room for** (`limits`, the share kept included, against an empty store: a store's
/// other files only leave less room, so nothing the engine then takes is missing, and a folder
/// of any size costs at most the limits read). A binary file's bytes go into the content store
/// (`content`). `stop`: asked before each file; true ends the reading (`cancelled`). What the
/// disk held while it was read is what the reads returned.
pub fn read_mounts(mounts: &[Mount], limits: Limits, content: Option<&crate::blobs::ContentStore>, stop: &dyn Fn() -> bool) -> MountRead {
    let mut out = MountRead::default();
    for (i, mount) in mounts.iter().enumerate() {
        let walked = scan(mount);
        out.found.extend(walked.files.iter().map(|(rel, kind, meta)| (rank(*kind), mount.path_of(rel), i, rel.clone(), *kind, *meta)));
        out.looks += walked.looks;
        out.walks.push(Walk { skipped: walked.skipped, truncated: walked.truncated, unlisted: walked.unlisted, capped: walked.capped });
    }
    out.found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let none = BTreeMap::new();
    let mut room = Room::with(&none, limits);
    for (_, path, i, rel, kind, meta) in &out.found {
        if stop() {
            out.cancelled = true;
            break;
        }
        let before = room;
        let (text, blob) = if kind.is_binary() { (0, meta.0) } else { (meta.0 as usize, 0) };
        if room.take(&none, path, *kind, text, blob).is_err() {
            continue;
        }
        let (got, n) = read_entry_counted(&mounts[*i].disk_path(rel), *kind, content);
        out.bytes_read[usize::from(kind.is_binary())] += n;
        match &got {
            Ok((t, stamp)) => {
                let now = if kind.is_binary() { (0, stamp.len) } else { (t.len(), 0) };
                if now != (text, blob) {
                    room = before;
                    if room.take(&none, path, *kind, now.0, now.1).is_err() {
                        room = before;
                    }
                }
            }
            Err(_) => room = before,
        }
        out.reads.insert(path.clone(), got);
    }
    out
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `text` to `path` atomically: a hidden temporary file in the same folder, flushed, then
/// renamed over the target (folders inside the mount root are created; links are refused).
/// Returns the stamp of what is there afterwards and what it holds (someone may have written in
/// the same moment: the caller compares hashes).
pub fn write_atomic(root: &Path, path: &Path, text: &str) -> Result<(Stamp, Option<Arc<str>>), String> {
    write_entry(root, path, FileKind::Json, text, None)
}

/// [`write_atomic`] for a file of `kind`: a binary file's bytes come from the content store
/// (its text is the pointer), and are checked against it when read back.
pub fn write_entry(root: &Path, path: &Path, kind: FileKind, text: &str, store: Option<&crate::blobs::ContentStore>) -> Result<(Stamp, Option<Arc<str>>), String> {
    use std::io::Write;
    let bytes: std::borrow::Cow<[u8]> = if kind.is_binary() {
        let (id, _) = crate::blobs::parse_pointer(text).ok_or("not a binary file's pointer")?;
        let store = store.ok_or("no content store")?;
        std::borrow::Cow::Owned(store.get(id).map_err(|e| format!("its content isn't in the content store ({e})"))?)
    } else {
        std::borrow::Cow::Borrowed(text.as_bytes())
    };
    let parent = path.parent().ok_or("no parent folder")?;
    check_inside(root, parent)?;
    // Through the disk budget: below the floor the write waits (pending, retried) instead.
    let old = crate::disk::file_len(path).unwrap_or(0);
    crate::disk::book().admit(crate::disk::Category::Project, (bytes.len() as u64).saturating_sub(old), crate::disk::Need::Agent).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("can't create {}: {e}", parent.display()))?;
    check_inside(root, parent)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("bad file name")?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.specula-tmp-{}-{n}", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    // Read back and compared byte for byte (never only by hash: hashes can be made to collide).
    // Only someone else's bytes (a race) go into the content store.
    let Some((len, mtime)) = stat(path) else { return Err("written, but can't be read back: not a regular file".into()) };
    let now = std::fs::read(path).map_err(|e| format!("written, but can't be read back: {e}"))?;
    if now == *bytes {
        let stamp = if stat(path) == Some((len, mtime)) { Stamp { len, mtime, hash: text_hash(text) } } else { Stamp { len, mtime: None, hash: text_hash(text) } };
        return Ok((stamp, None));
    }
    match read_entry(path, kind, store) {
        Ok((theirs, stamp)) => Ok((stamp, Some(theirs))),
        Err(e) => Err(format!("written, but can't be read back: {e}")),
    }
}

/// Refuses folders that leave `root` through a link (each existing folder from `root` down to
/// `dir` must be a real folder).
pub fn check_inside(root: &Path, dir: &Path) -> Result<(), String> {
    let rel = dir.strip_prefix(root).map_err(|_| format!("{} is outside the mount", dir.display()))?;
    let mut at = root.to_path_buf();
    for c in rel.components() {
        at.push(c);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => return Err(format!("{} is a link; the engine doesn't write through links", at.display())),
            Ok(m) if !m.is_dir() => return Err(format!("{} is a file, not a folder", at.display())),
            Ok(_) => {}
            Err(_) => break, // the rest doesn't exist yet
        }
    }
    Ok(())
}

/// What the watcher found on disk.
#[derive(Clone, Debug)]
pub enum Event {
    /// A mirrored file (or a new file of a known kind) whose text differs from what was synced.
    Changed { path: String, kind: FileKind, text: Arc<str>, stamp: Stamp },
    /// A mirrored file that is gone.
    Removed { path: String },
    /// A mirrored file changed on disk into something that can't be mirrored (not UTF-8, or
    /// larger than [`MAX_FILE_BYTES`]): it is held (never overwritten) until it is fixed on disk or
    /// an agent replaces it on purpose (its bytes are backed up first).
    Unreadable { path: String, len: u64, mtime: Option<SystemTime>, why: String },
    /// What a rescan of a mount (`mount`: its name) counted that the store cannot mirror
    /// ([`Scanned::unlisted`]), and whether it was cut short: kept by [`Disk::drain`].
    Unlisted { mount: String, tally: Tally, truncated: bool, capped: Vec<&'static str> },
    /// A file new on disk, of a listed kind, whose bytes cannot be mirrored: counted by
    /// [`Disk::drain`] until it is removed or mirrored.
    Unmirrored { path: String, kind: FileKind, len: u64, mtime: Option<SystemTime> },
}

impl Event {
    pub fn path(&self) -> &str {
        match self {
            Event::Changed { path, .. } | Event::Removed { path } | Event::Unreadable { path, .. } | Event::Unmirrored { path, .. } => path,
            Event::Unlisted { mount, .. } => mount,
        }
    }
}

fn tally_less(t: &mut Tally, key: (&'static str, Unmirrored)) {
    if let Some(n) = t.get_mut(&key) {
        *n -= 1;
        if *n == 0 {
            t.remove(&key);
        }
    }
}

/// The most files kept as refused one by one ([`Disk::refused`]); past it a refusal is not
/// counted (the store's limit is a few thousand files, so this is reached only by a project of
/// tens of thousands).
pub const MAX_REFUSED: usize = 1 << 16;

/// What the watcher and the main thread share.
#[derive(Default)]
struct Shared {
    mounts: Mutex<Vec<Mount>>,
    /// Project path → what the engine last synced (wrote, read or imported).
    stamps: Mutex<BTreeMap<String, Stamp>>,
    stop: AtomicBool,
    /// Where binary files' bytes live (see [`crate::blobs`]).
    content: std::sync::OnceLock<Arc<crate::blobs::ContentStore>>,
    /// Files the engine found and did not take in, with their size and time then: the watcher
    /// reports one again only when it changed on disk (thousands past the store's limits would
    /// otherwise come back as one import of thousands at its first walk).
    refused: Mutex<BTreeMap<String, (u64, Option<SystemTime>)>>,
}

/// A disk change the engine found while writing (someone wrote the same file at the same time),
/// or a write that failed: what `project_list` reports.
#[derive(Clone, Debug, PartialEq)]
pub struct DiskNote {
    pub path: String,
    pub message: String,
}

/// One path a sync looks at: where it is on disk, and what the store has (`None`: deleted).
pub struct SyncItem {
    path: String,
    at: Option<(Mount, String)>,
    file: Option<(FileKind, Arc<str>, u64)>,
}

/// A sync planned on the engine thread ([`Disk::sync_plan`]), run anywhere ([`SyncPlan::execute`]:
/// the disk work, with the temporary file's `fsync`), applied on the engine thread
/// ([`Disk::sync_apply`]). Stamps are written as each file is written (the watcher must never see
/// the engine's own write as an outside edit), through the shared state.
pub struct SyncPlan {
    items: Vec<SyncItem>,
    revision: u64,
    shared: Arc<Shared>,
}

/// What a sync found and did at one path.
#[derive(Debug)]
pub enum Outcome {
    /// The path isn't mounted any more (forgotten).
    NotMounted,
    /// Touched on disk with the same text (its new time is stamped).
    Touched,
    /// The disk was put back to the store's text: nothing to write, nothing held.
    Restored,
    /// Someone changed the file since it was last synced: their text, to import.
    Raced(Arc<str>, Stamp),
    /// The store deleted it and the disk no longer has it.
    Gone,
    /// It changed on disk into something that can't be mirrored: held.
    Unreadable { len: u64, mtime: Option<SystemTime>, why: String },
    /// Written (or deleted) as the store has it.
    Written,
    /// Written, but someone wrote it in the same moment: theirs, to import.
    WriteRaced(Arc<str>, Stamp),
    /// The write or delete failed (retried later).
    Failed(String),
}

/// What [`SyncPlan::execute`] brings back.
pub struct SyncDone {
    revision: u64,
    outcomes: Vec<(String, Outcome)>,
    /// Paths found readable again (no longer held).
    readable: Vec<String>,
}

impl SyncDone {
    /// The paths it wrote or deleted.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.outcomes.iter().map(|(p, _)| p.as_str())
    }
}

impl SyncPlan {
    /// Paths it will look at.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The disk work: for each path, what changed on disk since it was last synced (theirs
    /// comes in, nothing is lost), else the write or delete.
    pub fn execute(self) -> SyncDone {
        let shared = &self.shared;
        let content = shared.content.get().map(|c| &**c);
        let stamp = |path: &str, s: Stamp| {
            shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).insert(path.to_owned(), s);
        };
        let unstamp = |path: &str| {
            shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).remove(path);
        };
        let mut outcomes = Vec::with_capacity(self.items.len());
        let mut readable = Vec::new();
        for item in self.items {
            let SyncItem { path, at, file } = item;
            let Some((mount, rel)) = at else {
                unstamp(&path);
                outcomes.push((path, Outcome::NotMounted));
                continue;
            };
            let disk = mount.disk_path(&rel);
            // What changed on disk since it was last synced (Disk::refresh's rule: fresh mtimes
            // `< FRESH` are read and compared by hash so same-tick same-size overwrites show up).
            let known = shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).get(&path).copied();
            let event = match (kind_for(mount.kind, &rel), stat_checked(&disk), known) {
                (None, _, _) | (_, None, None) => None,
                (Some(_), None, Some(_)) => Some(Event::Removed { path: path.clone() }),
                (Some(_), Some((meta, settled)), Some(s)) if s.trusted_same(meta, settled) => None,
                (Some(kind), Some((meta, _)), _) => match read_entry(&disk, kind, content) {
                    Ok((text, st)) if Some(st.hash) != known.map(|s| s.hash) => Some(Event::Changed { path: path.clone(), kind, text, stamp: st }),
                    Ok((_, st)) => {
                        // Touched (or fresh with identical content): remember the time; readable again.
                        readable.push(path.clone());
                        stamp(&path, st);
                        None
                    }
                    Err(why) => Some(Event::Unreadable { path: path.clone(), len: meta.0, mtime: meta.1, why }),
                },
            };
            if let Some(event) = event {
                let o = match event {
                    Event::Changed { text, stamp: st, .. } => {
                        if file.as_ref().is_some_and(|(_, _, hash)| *hash == st.hash) {
                            stamp(&path, st);
                            Outcome::Restored
                        } else {
                            Outcome::Raced(text, st)
                        }
                    }
                    Event::Removed { .. } if file.is_none() => {
                        unstamp(&path);
                        Outcome::Gone
                    }
                    // Write it back (the store has it).
                    Event::Removed { .. } => Outcome::Touched,
                    Event::Unreadable { len, mtime, why, .. } => Outcome::Unreadable { len, mtime, why },
                    // (A sync makes only the three above.)
                    Event::Unlisted { .. } | Event::Unmirrored { .. } => Outcome::Touched,
                };
                if !matches!(o, Outcome::Touched) {
                    outcomes.push((path, o));
                    continue;
                }
            }
            // A module folder being built is left alone until its build has loaded (the write
            // is retried): the sources a build digests are the sources it compiles.
            #[cfg(feature = "agent")]
            if specula_logic::build::building(&disk) {
                outcomes.push((path, Outcome::Failed(BUILDING.into())));
                continue;
            }
            let o = match &file {
                Some((kind, text, _)) => match write_entry(&mount.root, &disk, *kind, text, content) {
                    Ok((st, None)) => {
                        stamp(&path, st);
                        Outcome::Written
                    }
                    Ok((st, Some(theirs))) => Outcome::WriteRaced(theirs, st),
                    Err(e) => Outcome::Failed(e),
                },
                None => match disk.parent().map_or(Ok(()), |d| check_inside(&mount.root, d)).map_err(std::io::Error::other).and_then(|()| std::fs::remove_file(&disk)) {
                    Ok(()) => {
                        unstamp(&path);
                        Outcome::Written
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        unstamp(&path);
                        Outcome::Written
                    }
                    Err(e) => Outcome::Failed(e.to_string()),
                },
            };
            outcomes.push((path, o));
        }
        SyncDone { revision: self.revision, outcomes, readable }
    }
}

/// What a sync did.
#[derive(Debug, Default)]
pub struct Synced {
    /// Files written or deleted (project paths): what changed for hot reload.
    pub changed: Vec<String>,
    /// Files whose write failed, with the error (retried later).
    pub failed: Vec<(String, String)>,
    /// Files someone else wrote meanwhile: `(path, their text, stamp)`, to import.
    pub raced: Vec<(String, Arc<str>, Stamp)>,
}

/// The engine's side of the disk: mounts, what was last synced, the watcher thread and the
/// writes that failed.
#[derive(Default)]
pub struct Disk {
    shared: Arc<Shared>,
    events: Option<Receiver<Event>>,
    watcher: Option<std::thread::JoinHandle<()>>,
    /// The world's files revision last synced.
    pub synced_revision: u64,
    /// Project path → the error of its last failed write (retried after every commit and once a
    /// second).
    pub pending: BTreeMap<String, String>,
    /// Recent disk conflicts (newest last).
    pub conflicts: VecDeque<DiskNote>,
    /// Per mount: files of a known kind not mirrored, and whether its scan was cut short.
    pub skipped: BTreeMap<String, (Vec<(String, String)>, bool)>,
    /// Files changed on disk into something that can't be mirrored: path -> (size, time, why).
    /// Never overwritten while held (see [`Event::Unreadable`]).
    pub held: BTreeMap<String, (u64, Option<SystemTime>, String)>,
    /// Per mount: what its last walk counted that the store cannot mirror ([`Scanned::unlisted`]).
    pub unlisted: BTreeMap<String, Tally>,
    /// Per mount: its own folders that held more entries than are looked at ([`Scanned::capped`]).
    pub capped: BTreeMap<String, Vec<&'static str>>,
    /// Files found on disk and not taken into the store, one by one (at most [`MAX_REFUSED`]):
    /// path -> (label, why). A file leaves when it is mirrored or removed from the disk.
    pub refused: BTreeMap<String, (&'static str, Unmirrored)>,
    /// Moves whenever [`Disk::unlisted`] or [`Disk::refused`] does.
    pub unlisted_rev: u64,
    /// [`Disk::refused`] counted by label and why, kept as it moves.
    refused_tally: Tally,
    /// The store's limits a mount and an import hold ([`Limits::STORE`]; tests make smaller).
    pub limits: Limits,
    /// Bytes the mounts asked of the disk, of text and of binary files (what a test holds against
    /// the store's limits: a mount stops reading when the room is used).
    pub bytes_read: [u64; 2],
    /// Looks by name at the mounts' own places ([`Scanned::looks`]): what a test holds against
    /// [`MAX_OWN_PLACES`] a mount.
    pub own_looks: usize,
    /// The project paths agents' claims cover, as the engine last told them (`""`: a claim on
    /// the whole world): a file under one is never displaced from the store ([`Disk::displaceable`]).
    pub claimed: Vec<String>,
    /// A watcher run by hand ([`Disk::watch_by_hand`], [`Disk::watch_now`]): tests run its rounds
    /// one at a time, with no thread and no clock.
    by_hand: Option<(Sender<Event>, WatchState)>,
    /// A mount in progress, whose disk work runs on a worker (`project_engine`): one at a time.
    #[cfg(feature = "agent")]
    pub mounting: MountJob,
}

/// A mount in progress (`project_mount`, or a start's): its job, whose owner a second mount is
/// told of (`job_busy`) and who alone may cancel it, and the reads still on a worker (a
/// cancelled mount's may be): while any is, no sync starts. While the job runs, the project
/// calls that read the store wait for it.
#[cfg(feature = "agent")]
pub struct MountJob {
    pub slot: crate::jobs::Slot<Mounting>,
    pub reads: usize,
}

#[cfg(feature = "agent")]
impl Default for MountJob {
    fn default() -> MountJob {
        MountJob { slot: crate::jobs::Slot::new(crate::jobs::Kind::ProjectMount), reads: 0 }
    }
}

/// A mount job's own state.
#[cfg(feature = "agent")]
pub struct Mounting {
    /// Set by its owner's cancel: the worker stops reading, and what it read is dropped.
    pub stop: Arc<AtomicBool>,
}

/// One path scheduled for an off-engine-thread disk refresh ([`Disk::refresh_plan`]).
struct RefreshItem {
    path: String,
    disk: PathBuf,
    kind: FileKind,
    known: Option<Stamp>,
    held: bool,
}

/// Pure in-memory plan of mounted paths to stat/read off the engine thread ([`Disk::refresh_plan`]).
/// Execute on the caller's thread via [`RefreshPlan::execute`], then apply on the engine thread
/// via `Engine::project_refresh_apply` (which calls [`Disk::refresh_apply`]).
#[derive(Default)]
pub struct RefreshPlan {
    items: Vec<RefreshItem>,
    content: Option<Arc<crate::blobs::ContentStore>>,
}

impl RefreshPlan {
    /// Whether there are no mounted paths to inspect on disk.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Runs stat, read and fresh-mtime (`< 2 s`) content-hash comparison on the caller's thread.
    pub fn execute(&self) -> RefreshDone {
        let mut items = Vec::new();
        for item in &self.items {
            match (stat_checked(&item.disk), item.known) {
                (None, Some(_)) => {
                    items.push((item.path.clone(), item.known, RefreshOutcome::Event(Event::Removed { path: item.path.clone() })));
                }
                (None, None) => {}
                (Some((meta, settled)), Some(s)) if s.trusted_same(meta, settled) => {}
                (Some((meta, _)), _) => match read_entry(&item.disk, item.kind, self.content.as_deref()) {
                    Ok((text, stamp)) if Some(stamp.hash) != item.known.map(|s| s.hash) => {
                        items.push((item.path.clone(), item.known, RefreshOutcome::Event(Event::Changed { path: item.path.clone(), kind: item.kind, text, stamp })));
                    }
                    Ok((_, stamp)) => {
                        if item.held || item.known != Some(stamp) {
                            items.push((item.path.clone(), item.known, RefreshOutcome::Touched(stamp)));
                        }
                    }
                    Err(why) => {
                        items.push((item.path.clone(), item.known, RefreshOutcome::Event(Event::Unreadable { path: item.path.clone(), len: meta.0, mtime: meta.1, why })));
                    }
                },
            }
        }
        RefreshDone { items }
    }
}

enum RefreshOutcome {
    Event(Event),
    Touched(Stamp),
}

/// Result of [`RefreshPlan::execute`], ready for [`Disk::refresh_apply`] on the engine thread.
#[derive(Default)]
pub struct RefreshDone {
    items: Vec<(String, Option<Stamp>, RefreshOutcome)>,
}

impl std::fmt::Debug for RefreshDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshDone").field("items", &self.items.len()).finish()
    }
}

impl RefreshDone {
    /// Whether any file changed, became unreadable, was removed or had its stamp/held state move.
    pub fn has_changes(&self) -> bool {
        !self.items.is_empty()
    }

    /// Combines another refresh result into this one (e.g. multiple submissions in one call).
    pub fn extend(&mut self, other: RefreshDone) {
        self.items.extend(other.items);
    }
}

/// What the watcher last reported for a path: its `(len, mtime)` and, when readable, its hash.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Sent {
    meta: Meta,
    hash: Option<u64>,
}

/// What the watcher remembers from one round to the next.
#[derive(Default)]
struct WatchState {
    /// Path → what was reported of it last.
    sent: BTreeMap<String, Sent>,
    /// What was last told of each mount's files the store cannot mirror.
    told: BTreeMap<String, (Tally, bool, Vec<&'static str>)>,
}

/// What [`Disk::import`] makes of what the disk holds, for the engine to commit (one journal
/// entry by `disk`) and then stamp.
#[derive(Default)]
pub struct Imported {
    /// `(path, the file or None to delete, whether it is an import)`.
    pub puts: Vec<(String, Option<ProjectFile>, bool)>,
    pub stamps: Vec<(String, Option<Stamp>)>,
}

impl Drop for Disk {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.watcher.take() {
            let _ = h.join();
        }
    }
}

impl Disk {
    /// The content store binary files read into and write from (set once, before mounting).
    pub fn set_content(&self, store: Arc<crate::blobs::ContentStore>) {
        let _ = self.shared.content.set(store);
    }

    pub fn content(&self) -> Option<&Arc<crate::blobs::ContentStore>> {
        self.shared.content.get()
    }

    pub fn mounts(&self) -> Vec<Mount> {
        self.shared.mounts.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The mount holding `path`, and the path inside it.
    pub fn locate(&self, path: &str) -> Option<(Mount, String)> {
        let mounts = self.shared.mounts.lock().unwrap_or_else(|p| p.into_inner());
        mounts.iter().find_map(|m| m.rel_of(path).map(|r| (m.clone(), r.to_owned())))
    }

    /// The own files of `store` a higher-ranked own file may displace ([`Displace`]): those the
    /// disk holds as the store does (stamped with the same text, no write pending) and no agent
    /// has claimed ([`Disk::claimed`]).
    fn displaceable(&self, store: &BTreeMap<String, ProjectFile>) -> Displace {
        let stamps = self.shared.stamps.lock().unwrap_or_else(|p| p.into_inner());
        // (A file an agent has claimed stays: the next lowest is displaced instead, and what
        // was refused for want of room is counted and said like anything left out.)
        let claimed = |p: &str| self.claimed.iter().any(|c| c.is_empty() || p == c || p.strip_prefix(c.as_str()).is_some_and(|r| r.starts_with('/')));
        Displace::of(store, |p, f| stamps.get(p).is_some_and(|s| s.hash == f.hash) && !self.pending.contains_key(p) && !claimed(p))
    }

    /// Adds a mount and reads its files: `(project path, kind, text, stamp)` for the caller to
    /// import (and then [`Disk::stamp`]). Starts the watcher with the first mount. `store`: what
    /// the store holds now; a mount reads only what it has room for ([`Disk::mount_all`]).
    ///
    /// Both halves on the calling thread: for tests only. The engine mounts on a worker
    /// ([`read_mounts`] there, [`Disk::take_mounted`] on the engine thread).
    #[cfg(test)]
    pub fn mount(&mut self, mount: Mount, store: &BTreeMap<String, ProjectFile>) -> Vec<(String, FileKind, Arc<str>, Stamp)> {
        self.mount_all(vec![mount], store)
    }

    /// Adds several mounts at once (a start: the assets and the project's own folder) and reads
    /// their files **in one order across them**: the project's own kinds first ([`rank`]: the
    /// game file, the style, the theme, the strings, the screens, the style folder, the notes),
    /// then the rest, by path within a rank. A file is read only when the store has room for its
    /// size as its directory entry gives it ([`Room::take`], with the share kept for the
    /// project's own kinds), so a mount stops reading when the room is used, in files and in
    /// bytes: a folder of any size costs at most the store's limits read. A file too large to be
    /// mirrored is counted without being read; every file left out is counted by kind and why.
    ///
    /// Both halves on the calling thread: for tests only. The engine mounts on a worker
    /// ([`read_mounts`] there, [`Disk::take_mounted`] on the engine thread).
    #[cfg(test)]
    pub fn mount_all(&mut self, mounts: Vec<Mount>, store: &BTreeMap<String, ProjectFile>) -> Vec<(String, FileKind, Arc<str>, Stamp)> {
        let read = read_mounts(&mounts, self.limits, self.content().map(|c| &**c), &|| false);
        self.take_mounted(mounts, read, store)
    }

    /// What [`read_mounts`] read (on a worker), taken in on the engine's side: the same order
    /// and the same room as [`Disk::mount_all`], against the store as it is now. A file the
    /// store has room for that the worker did not read (it had no room against the limits
    /// alone, which a store's other files only make smaller) is refused for room; what was read
    /// and is not taken is dropped. Nothing here touches the disk: what a file holds is what its
    /// read returned. Registers the mounts and starts the watcher.
    pub fn take_mounted(&mut self, mounts: Vec<Mount>, read: MountRead, store: &BTreeMap<String, ProjectFile>) -> Vec<(String, FileKind, Arc<str>, Stamp)> {
        let mut t = self.take_begin(read, store);
        self.take_some(&mut t, store, usize::MAX);
        self.take_end(mounts, t)
    }

    /// [`Disk::take_mounted`] in slices ([`Disk::take_some`], then [`Disk::take_end`]), begun
    /// against the store as it is now.
    pub fn take_begin(&mut self, read: MountRead, store: &BTreeMap<String, ProjectFile>) -> Taking {
        // (An own file arriving into a full share takes the place of a lower-ranked one: the
        // import displaces the same ones, from the same store, in the same order.)
        Taking { read, next: 0, room: Room::with(store, self.limits), held: self.displaceable(store), displaced: BTreeSet::new(), files: Vec::new(), skipped: Vec::new(), refused: Vec::new() }
    }

    /// Takes the read over again from its first file, against the store as it is now (the store
    /// changed between two slices, so what was taken was taken against another store). A file
    /// refused meanwhile is refused again, or admitted by the import, as any file is.
    pub fn take_again(&mut self, t: &mut Taking, store: &BTreeMap<String, ProjectFile>) {
        let read = std::mem::take(&mut t.read);
        *t = self.take_begin(read, store);
    }

    /// Takes in up to `n` more of the files the read found, in its order; true once every one
    /// has been looked at (then [`Disk::take_end`]).
    pub fn take_some(&mut self, t: &mut Taking, store: &BTreeMap<String, ProjectFile>, n: usize) -> bool {
        let end = t.read.found.len().min(t.next.saturating_add(n));
        let mut room = t.room;
        for k in t.next..end {
            let (_, path, i, rel, kind, meta) = &t.read.found[k];
            let (i, kind, meta) = (*i, *kind, *meta);
            let before = room;
            let (text_len_taken, blob) = if kind.is_binary() { (0, meta.0) } else { (meta.0 as usize, 0) };
            if t.displaced.contains(path) {
                t.refused.push((path.clone(), kind, Unmirrored::PastLimit, meta));
                continue;
            }
            // (`before`, from here: the room without this file, the places it displaced given up.)
            let before = match room.take_or_displace(store, path, kind, text_len_taken, blob, &mut t.held) {
                Ok(gone) => {
                    let mut base = before;
                    for g in &gone {
                        base.release(store, g);
                    }
                    t.displaced.extend(gone);
                    base
                }
                Err(e) => {
                    let why = if e.code == "too_large" { Unmirrored::TooLarge } else { Unmirrored::PastLimit };
                    if why == Unmirrored::TooLarge {
                        t.skipped.push((i, rel.clone(), e.message));
                    }
                    t.refused.push((path.clone(), kind, why, meta));
                    continue;
                }
            };
            // (What was read was counted by the read, whatever came of it: a file that grew
            // since it was listed is read up to one byte past a file's limit, and then takes the
            // room of what it holds. The read is kept whole until the end: a take made again
            // reads it again.)
            let Some(got) = t.read.reads.get(path) else {
                // (Not read: no room for it against the limits, so none in this store either,
                // unless what came before it took less than it said.)
                room = before;
                t.refused.push((path.clone(), kind, Unmirrored::PastLimit, meta));
                continue;
            };
            match got {
                Ok((text, stamp)) => {
                    let (now_text, now_blob) = if kind.is_binary() { (0, stamp.len) } else { (text.len(), 0) };
                    if (now_text, now_blob) != (text_len_taken, blob) {
                        room = before;
                        if let Err(e) = room.take(store, path, kind, now_text, now_blob) {
                            room = before;
                            let why = if e.code == "too_large" { Unmirrored::TooLarge } else { Unmirrored::PastLimit };
                            t.refused.push((path.clone(), kind, why, meta));
                            continue;
                        }
                    }
                    t.files.push((path.clone(), kind, Arc::clone(text), *stamp));
                }
                Err(e) => {
                    // (Its room is given back; what was read of it stays counted as read.)
                    room = before;
                    let why = if e.contains("are mirrored up to") { Unmirrored::TooLarge } else { Unmirrored::Unreadable };
                    t.refused.push((path.clone(), kind, why, meta));
                    t.skipped.push((i, rel.clone(), e.clone()));
                }
            }
        }
        t.room = room;
        t.next = end;
        end == t.read.found.len()
    }

    /// The end of a take ([`Disk::take_some`] has looked at every file): what was read is
    /// counted, the files refused are counted as refused, the mounts are registered, the watcher
    /// starts, and the files taken are given back for the import.
    pub fn take_end(&mut self, mounts: Vec<Mount>, t: Taking) -> Vec<(String, FileKind, Arc<str>, Stamp)> {
        let Taking { read, files, skipped: more, refused, .. } = t;
        for (path, kind, why, meta) in refused {
            self.refuse(&path, kind, why, Some(meta));
        }
        let MountRead { walks, bytes_read, looks, .. } = read;
        let mut walks: Vec<_> = walks.into_iter().map(|w| (w.skipped, w.truncated, w.unlisted, w.capped)).collect();
        for (i, rel, why) in more {
            walks[i].0.push((rel, why));
        }
        self.own_looks += looks;
        self.bytes_read[0] += bytes_read[0];
        self.bytes_read[1] += bytes_read[1];
        for (mount, (mut skipped, truncated, unlisted, capped)) in mounts.into_iter().zip(walks) {
            skipped.sort();
            self.skipped.insert(mount.name.clone(), (skipped, truncated));
            if self.capped.get(&mount.name).map_or(!capped.is_empty(), |c| *c != capped) {
                self.capped.insert(mount.name.clone(), capped);
                self.unlisted_rev += 1;
            }
            if self.unlisted.get(&mount.name) != Some(&unlisted) {
                self.unlisted.insert(mount.name.clone(), unlisted);
                self.unlisted_rev += 1;
            }
            let mut held = self.shared.mounts.lock().unwrap_or_else(|p| p.into_inner());
            held.retain(|m| m.name != mount.name);
            held.push(mount);
        }
        self.start_watcher();
        files
    }

    /// What the disk holds (`events`: edits made outside the engine, a mount's files, races
    /// found while writing) made into the store's changes, against what the store holds
    /// (`store`) and its limits: a file the store has no room for is refused and counted
    /// ([`Disk::refuse`]); one removed gives its room back first, and the rest are taken in the
    /// mount's order ([`rank`], then the path), so a batch past the limits keeps the project's
    /// own files. `floor`: the version a path's next file takes after.
    pub fn import(&mut self, store: &BTreeMap<String, ProjectFile>, floor: impl Fn(&str) -> u64, events: Vec<Event>) -> Imported {
        self.import_with(store, floor, events, true)
    }

    /// [`Disk::import`]; `ask_disk`: whether each event is first held against the disk as it is
    /// now ([`Disk::still_current`], a look at each file). A mount's files were read on its
    /// worker a moment before and are imported as those reads returned (`false`): the engine
    /// thread asks nothing of the disk for them, and a later change on disk comes in through
    /// the watcher, as any edit does.
    pub fn import_with(&mut self, store: &BTreeMap<String, ProjectFile>, floor: impl Fn(&str) -> u64, events: Vec<Event>, ask_disk: bool) -> Imported {
        // The last word per path.
        let mut by_path: BTreeMap<String, Event> = BTreeMap::new();
        for ev in events {
            by_path.insert(ev.path().to_owned(), ev);
        }
        let mut order: Vec<(u8, String, Event)> = by_path.into_iter().map(|(p, ev)| (if let Event::Changed { kind, .. } = &ev { 1 + rank(*kind) } else { 0 }, p, ev)).collect();
        order.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut out = Imported::default();
        // The store's room, against the store and every file of this batch before it (a mount
        // of a folder past the store's limits mirrors what fits and counts the rest:
        // Unmirrored::PastLimit).
        let mut room = Room::with(store, self.limits);
        // (An own file arriving into a full share takes the place of the lowest-ranked own file
        // held: `Room::take_or_displace`. What it displaced leaves the store, stays on disk, and
        // is counted as left out for room.)
        let mut held = self.displaceable(store);
        let mut displaced: BTreeSet<String> = BTreeSet::new();
        let mut refused = 0usize;
        for (_, path, ev) in order {
            if ask_disk && !self.still_current(&ev) {
                continue;
            }
            let cur = store.get(&path);
            match ev {
                Event::Changed { kind, stamp, .. } if displaced.contains(&path) => {
                    self.refuse(&path, kind, Unmirrored::PastLimit, Some((stamp.len, stamp.mtime)));
                }
                Event::Changed { kind, text, stamp, .. } => {
                    if cur.is_some_and(|f| f.hash == stamp.hash) {
                        // Readable again, and what the store holds: nothing is held any more.
                        self.held.remove(&path);
                        self.pending.remove(&path);
                        self.stamp(&path, stamp);
                        continue;
                    }
                    let blob = if kind.is_binary() { crate::blobs::parse_pointer(&text).map_or(0, |(_, b)| b) } else { 0 };
                    match room.take_or_displace(store, &path, kind, text.len(), blob, &mut held) {
                        Ok(gone) => {
                            for g in gone {
                                let (k, was) = (store.get(&g).map_or(FileKind::Note, |f| f.kind), self.stamp_of(&g));
                                out.puts.push((g.clone(), None, false));
                                out.stamps.push((g.clone(), None));
                                self.refuse(&g, k, Unmirrored::PastLimit, was.map(|s| (s.len, s.mtime)));
                                displaced.insert(g);
                            }
                        }
                        Err(e) => {
                            // (Said once a file, for the first few of a batch: a mount past the
                            // limits refuses thousands, and they are counted where the orientation
                            // reads.)
                            refused += 1;
                            if refused <= 8 {
                                self.note_conflict(&path, format!("changed on disk but not mirrored: {}", e.message));
                            }
                            let why = if e.code == "too_large" { Unmirrored::TooLarge } else { Unmirrored::PastLimit };
                            self.refuse(&path, kind, why, Some((stamp.len, stamp.mtime)));
                            continue;
                        }
                    }
                    self.admitted(&path);
                    if self.pending.contains_key(&path) {
                        let v = cur.map_or(0, |f| f.version);
                        self.note_conflict(&path, format!("edited on disk while the engine's version {v} wasn't written yet: the disk's text was kept, and version {v} is in the journal (project_read with version, or world_undo)"));
                    }
                    self.held.remove(&path);
                    let version = floor(&path) + 1;
                    // (A mount's files were hashed where they were read, on its worker.)
                    let file = if ask_disk {
                        ProjectFile::with_authority(kind, text, version, Arc::from(DISK_AGENT), crate::authority::WriterAuthority::Disk)
                    } else {
                        ProjectFile::read(kind, text, &stamp, version, Arc::from(DISK_AGENT), crate::authority::WriterAuthority::Disk)
                    };
                    out.puts.push((path.clone(), Some(file), cur.is_none()));
                    out.stamps.push((path, Some(stamp)));
                }
                Event::Removed { .. } => {
                    self.held.remove(&path);
                    self.admitted(&path);
                    room.release(store, &path);
                    if cur.is_some() {
                        out.puts.push((path.clone(), None, false));
                    }
                    out.stamps.push((path, None));
                }
                Event::Unreadable { len, mtime, why, .. } => {
                    let fresh = self.held.get(&path).is_none_or(|h| (h.0, h.1) != (len, mtime));
                    if fresh {
                        self.note_conflict(&path, format!("changed on disk into something that can't be mirrored ({why}): held, never overwritten; fix it on disk or replace it with replace_unreadable: true"));
                    }
                    self.held.insert(path, (len, mtime, why));
                }
                // (Counts, which `Disk::drain` keeps: `still_current` never passes them.)
                Event::Unlisted { .. } | Event::Unmirrored { .. } => {}
            }
        }
        out
    }

    /// How many mounts there are, and whether one is a project's own folder (a project is open):
    /// one look under the lock, nothing copied.
    pub fn mount_shape(&self) -> (usize, bool) {
        let mounts = self.shared.mounts.lock().unwrap_or_else(|p| p.into_inner());
        (mounts.len(), mounts.iter().any(|m| m.kind == MountKind::Root))
    }

    pub fn module_mounts(&self) -> usize {
        self.shared.mounts.lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|m| m.kind == MountKind::Module).count()
    }

    /// The watcher is run by hand from now on: no thread, no clock; [`Disk::watch_now`] runs one
    /// round (a test's). Before the first mount.
    pub fn watch_by_hand(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.by_hand = Some((tx, WatchState::default()));
        self.events = Some(rx);
    }

    /// One round of a watcher run by hand, with the walk for new and removed files that the
    /// thread makes every [`RESCAN_EVERY`] rounds; what it found is then [`Disk::drain`]'s.
    pub fn watch_now(&mut self) {
        if let Some((tx, st)) = &mut self.by_hand {
            watch_round(&self.shared, tx, st, true);
        }
    }

    fn start_watcher(&mut self) {
        if self.watcher.is_some() || self.by_hand.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let shared = Arc::clone(&self.shared);
        match std::thread::Builder::new().name("specula-project-watch".into()).spawn(move || watch(&shared, &tx)) {
            Ok(h) => {
                self.watcher = Some(h);
                self.events = Some(rx);
            }
            Err(e) => eprintln!("specula: project files won't notice edits made outside the engine: {e}"),
        }
    }

    /// Records what the disk holds for `path` now (after a write, a read or an import).
    pub fn stamp(&self, path: &str, stamp: Stamp) {
        self.shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).insert(path.to_owned(), stamp);
    }

    pub fn stamp_of(&self, path: &str) -> Option<Stamp> {
        self.shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).get(path).copied()
    }

    /// Forgets `path` (it left the store and the disk).
    pub fn forget(&self, path: &str) {
        self.unstamp(path);
    }

    fn unstamp(&self, path: &str) {
        self.shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).remove(path);
    }

    /// What the watcher found since the last call (never blocks). What it counted of the files
    /// the store cannot mirror ([`Event::Unlisted`], [`Event::Unmirrored`]) is kept here, not
    /// returned.
    pub fn drain(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.events.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        let mut out = Vec::with_capacity(events.len());
        for ev in events {
            match ev {
                Event::Unlisted { mount, tally, truncated, capped } => {
                    if let Some(s) = self.skipped.get_mut(&mount) {
                        if s.1 != truncated {
                            s.1 = truncated;
                            self.unlisted_rev += 1;
                        }
                    }
                    if self.capped.get(&mount).map_or(!capped.is_empty(), |c| *c != capped) {
                        self.capped.insert(mount.clone(), capped);
                        self.unlisted_rev += 1;
                    }
                    if self.unlisted.get(&mount) != Some(&tally) {
                        self.unlisted.insert(mount, tally);
                        self.unlisted_rev += 1;
                    }
                }
                Event::Unmirrored { path, kind, len, mtime } => {
                    let max = if kind.is_binary() { crate::blobs::MAX_BLOB_BYTES } else { MAX_FILE_BYTES as u64 };
                    let why = if len > max { Unmirrored::TooLarge } else { Unmirrored::Unreadable };
                    self.refuse(&path, kind, why, Some((len, mtime)));
                }
                other => out.push(other),
            }
        }
        out
    }

    /// `path` (of `kind`) was found on disk and not taken into the store, for `why`: counted by
    /// its label until it is mirrored or removed ([`Disk::admitted`]). `meta`: its size and time
    /// as found, so the watcher reports it again only once it changes on disk.
    #[cfg(feature = "agent")]
    pub fn refuse(&mut self, path: &str, kind: FileKind, why: Unmirrored, meta: Option<(u64, Option<SystemTime>)>) {
        if let Some(m) = meta {
            self.shared.refused.lock().unwrap_or_else(|p| p.into_inner()).insert(path.to_owned(), m);
        }
        let Some(label) = crate::orient::left_out_label(path, kind) else { return };
        let was = self.refused.get(path).copied();
        if was == Some((label, why)) || (self.refused.len() >= MAX_REFUSED && was.is_none()) {
            return;
        }
        if let Some(old) = was {
            tally_less(&mut self.refused_tally, old);
        }
        self.refused.insert(path.to_owned(), (label, why));
        *self.refused_tally.entry((label, why)).or_default() += 1;
        self.unlisted_rev += 1;
    }

    #[cfg(not(feature = "agent"))]
    pub fn refuse(&mut self, path: &str, _kind: FileKind, _why: Unmirrored, meta: Option<(u64, Option<SystemTime>)>) {
        if let Some(m) = meta {
            self.shared.refused.lock().unwrap_or_else(|p| p.into_inner()).insert(path.to_owned(), m);
        }
    }

    /// `path` is in the store now, or gone from the disk: no longer counted as refused.
    pub fn admitted(&mut self, path: &str) {
        self.shared.refused.lock().unwrap_or_else(|p| p.into_inner()).remove(path);
        if let Some(old) = self.refused.remove(path) {
            tally_less(&mut self.refused_tally, old);
            self.unlisted_rev += 1;
        }
    }

    /// Every file of a listed kind the store does not hold, by label and why: what each mount's
    /// last walk counted and what was refused one by one (counted as they come and go). A few
    /// dozen entries, whatever the project holds.
    pub fn unlisted_tally(&self) -> Tally {
        let mut t: Tally = self.refused_tally.clone();
        for m in self.unlisted.values() {
            for (k, n) in m {
                *t.entry(*k).or_default() += n;
            }
        }
        t
    }

    /// Whether a walk of a mount was cut short by its entry budget (some folders not looked at).
    pub fn walk_cut_short(&self) -> bool {
        self.skipped.values().any(|(_, t)| *t)
    }

    /// The labels of the project's own folders that held more entries than are looked at
    /// ([`OWN_FOLDER_ENTRIES`]), of every mount.
    pub fn caps_reached(&self) -> BTreeSet<&'static str> {
        self.capped.values().flatten().copied().collect()
    }

    /// Pure in-memory mount & stamp lookup for `paths` (zero disk I/O): run
    /// [`RefreshPlan::execute`] on the caller's thread, then apply with [`Disk::refresh_apply`]
    /// (or `Engine::project_refresh_apply`).
    pub fn refresh_plan(&self, paths: &[&str]) -> RefreshPlan {
        let mut items = Vec::with_capacity(paths.len());
        let mut seen = BTreeSet::new();
        for &path in paths {
            if !seen.insert(path) {
                continue;
            }
            let Some((mount, rel)) = self.locate(path) else { continue };
            let Some(kind) = kind_for(mount.kind, &rel) else { continue };
            items.push(RefreshItem {
                path: path.to_owned(),
                disk: mount.disk_path(&rel),
                kind,
                known: self.stamp_of(path),
                held: self.held.contains_key(path),
            });
        }
        RefreshPlan { items, content: self.content().cloned() }
    }

    /// Applies [`RefreshPlan::execute`] on the engine thread (zero disk I/O): updates stamps and
    /// releases `held` for touched-same-text files whose stamp still matches what was planned, and
    /// returns changed/removed/unreadable events for import.
    pub fn refresh_apply(&mut self, done: RefreshDone) -> Vec<Event> {
        let mut events = Vec::new();
        for (path, planned, outcome) in done.items {
            if self.stamp_of(&path) != planned {
                continue;
            }
            match outcome {
                RefreshOutcome::Event(ev) => events.push(ev),
                RefreshOutcome::Touched(stamp) => {
                    self.held.remove(&path);
                    self.stamp(&path, stamp);
                }
            }
        }
        events
    }

    /// What changed on disk at `path` since it was last synced, as the event to import (`None`:
    /// nothing, or `path` isn't mounted). Runs plan + execute + apply together (for tests and
    /// direct engine-side fallbacks); caller-thread tools use [`Disk::refresh_plan`] +
    /// [`RefreshPlan::execute`] off the engine thread.
    pub fn refresh(&mut self, path: &str) -> Option<Event> {
        let done = self.refresh_plan(&[path]).execute();
        self.refresh_apply(done).into_iter().next()
    }

    /// Whether `event` still describes the disk (a newer write may have overtaken it).
    pub fn still_current(&self, event: &Event) -> bool {
        let Some((mount, rel)) = self.locate(event.path()) else {
            return false;
        };
        let now = stat(&mount.disk_path(&rel));
        match event {
            Event::Changed { stamp, .. } => now.is_some_and(|m| stamp.same_file(m) || stamp.mtime.is_none()),
            Event::Removed { .. } => now.is_none(),
            Event::Unreadable { len, mtime, .. } => now == Some((*len, *mtime)),
            // (Counts, kept by `drain`: never imported.)
            Event::Unlisted { .. } | Event::Unmirrored { .. } => false,
        }
    }

    /// Makes the disk hold what `files` holds for every mounted path: writes files whose text
    /// isn't what was last synced (atomically), deletes files the store no longer has. A file
    /// changed on disk since it was last synced is never overwritten or deleted: it comes back
    /// in `raced`, to import (the human's edit wins; the store's version stays in the journal).
    ///
    /// All at once, on this thread: [`Disk::sync_plan`], [`SyncPlan::execute`] (the disk work,
    /// which the engine runs on a worker) and [`Disk::sync_apply`].
    pub fn sync(&mut self, files: &BTreeMap<String, ProjectFile>, revision: u64) -> Synced {
        let plan = self.sync_plan(files, revision);
        let done = plan.execute();
        self.sync_apply(done)
    }

    /// What a sync must look at (no disk access: stamps and mounts are in memory): files whose
    /// text isn't what was last synced, and files the store no longer has.
    pub fn sync_plan(&self, files: &BTreeMap<String, ProjectFile>, revision: u64) -> SyncPlan {
        let stamps = self.shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut items: Vec<SyncItem> = Vec::new();
        for (path, f) in files {
            if stamps.get(path).map(|s| s.hash) != Some(f.hash) {
                items.push(SyncItem { path: path.clone(), at: self.locate(path), file: Some((f.kind, Arc::clone(&f.text), f.hash)) });
            }
        }
        for path in stamps.keys() {
            if !files.contains_key(path) {
                items.push(SyncItem { path: path.clone(), at: self.locate(path), file: None });
            }
        }
        SyncPlan { items, revision, shared: Arc::clone(&self.shared) }
    }

    /// Applies what a sync found and did (see [`Outcome`]): pending writes, held files and what
    /// changed, raced or failed.
    pub fn sync_apply(&mut self, done: SyncDone) -> Synced {
        let mut out = Synced::default();
        for (path, o) in done.outcomes {
            match o {
                Outcome::NotMounted | Outcome::Touched => {}
                Outcome::Restored => {
                    self.held.remove(&path);
                    self.pending.remove(&path);
                }
                Outcome::Raced(text, stamp) => out.raced.push((path, text, stamp)),
                Outcome::Gone => {
                    self.pending.remove(&path);
                    out.changed.push(path);
                }
                Outcome::Unreadable { len, mtime, why } => {
                    let e = format!("disk_unreadable: the file on disk changed and can't be mirrored ({why}); it was not overwritten. Fix it on disk, or replace it with replace_unreadable: true (its bytes are backed up first)");
                    self.held.insert(path.clone(), (len, mtime, why));
                    self.pending.insert(path.clone(), e.clone());
                    out.failed.push((path, e));
                }
                Outcome::Written => {
                    self.pending.remove(&path);
                    out.changed.push(path);
                }
                Outcome::WriteRaced(theirs, stamp) => {
                    self.pending.remove(&path);
                    out.raced.push((path, theirs, stamp));
                }
                Outcome::Failed(e) => {
                    self.pending.insert(path.clone(), e.clone());
                    out.failed.push((path, e));
                }
            }
        }
        // Touched files are readable again (refresh's own rule).
        for p in done.readable {
            self.held.remove(&p);
        }
        if out.failed.is_empty() && out.raced.is_empty() {
            self.synced_revision = done.revision;
        }
        out
    }

    /// Copies the bytes on disk at `path` (a held, unreadable file) next to it as a hidden backup
    /// (never mirrored), and lets the next write replace the file. Returns the backup's path.
    pub fn back_up_and_release(&mut self, path: &str) -> Result<PathBuf, String> {
        let (mount, rel) = self.locate(path).ok_or("not mounted")?;
        let disk = mount.disk_path(&rel);
        let parent = disk.parent().ok_or("no folder")?;
        check_inside(&mount.root, parent)?;
        let name = disk.file_name().and_then(|n| n.to_str()).ok_or("bad name")?;
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let backup = parent.join(format!(".{name}.specula-backup-{}-{n}", std::process::id()));
        crate::disk::book().copy(crate::disk::Category::Project, "backup", &disk, &backup, crate::disk::Need::Agent).map_err(|e| format!("can't back up {}: {e}", disk.display()))?;
        let meta = stat(&disk).ok_or("gone")?;
        // What is there now counts as synced (hash 0 never matches a text), so the write proceeds.
        self.stamp(path, Stamp { len: meta.0, mtime: meta.1, hash: 0 });
        self.held.remove(path);
        self.pending.remove(path);
        Ok(backup)
    }

    /// Remembers a disk conflict for `project_list`.
    pub fn note_conflict(&mut self, path: &str, message: String) {
        if self.conflicts.len() == MAX_CONFLICTS {
            self.conflicts.pop_front();
        }
        self.conflicts.push_back(DiskNote { path: path.to_owned(), message });
    }
}

/// The watcher thread: stats every mirrored file once a second, looks for new files every few
/// seconds, and reports text that differs from what was synced (each change once).
fn watch(shared: &Shared, tx: &Sender<Event>) {
    let mut st = WatchState::default();
    let mut round = 0u32;
    while !shared.stop.load(Ordering::Relaxed) {
        std::thread::sleep(WATCH_EVERY);
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        round += 1;
        if !watch_round(shared, tx, &mut st, round.is_multiple_of(RESCAN_EVERY)) {
            return;
        }
    }
}

/// One round of the watcher: every mirrored file stat'ed, and with `walk` every mount walked
/// for new files and for refused ones gone. `false` when the engine stopped listening.
fn watch_round(shared: &Shared, tx: &Sender<Event>, st: &mut WatchState, walk: bool) -> bool {
    let WatchState { sent, told } = st;
    {
        let mounts = shared.mounts.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let stamps = shared.stamps.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let refused = shared.refused.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut check = |path: String, kind: FileKind, disk: PathBuf, stamp: Option<Stamp>| -> bool {
            let max_bytes = if kind.is_binary() { crate::blobs::MAX_BLOB_BYTES } else { MAX_FILE_BYTES as u64 };
            match (stat_checked(&disk), stamp) {
                (None, Some(_)) => {
                    if sent.get(&path).map(|x| x.meta) != Some((u64::MAX, None)) {
                        sent.insert(path.clone(), Sent { meta: (u64::MAX, None), hash: None });
                        return tx.send(Event::Removed { path }).is_ok();
                    }
                }
                (Some((m, settled)), s) => {
                    if s.is_some_and(|s| s.trusted_same(m, settled)) {
                        return true;
                    }
                    if settled && sent.get(&path).is_some_and(|x| x.meta == m) {
                        return true;
                    }
                    if s.is_none() && refused.get(&path) == Some(&m) && (settled || m.0 > max_bytes) {
                        return true;
                    }
                    match read_entry(&disk, kind, shared.content.get().map(|c| &**c)) {
                        Ok((text, st)) => {
                            let was_unreadable = sent.get(&path).is_some_and(|x| x.hash.is_none());
                            // When we only read because `mtime` is fresh (`< 2 s`), skip unchanged bytes.
                            if s.is_some_and(|s| s.same_file(m) && s.hash == st.hash) && !was_unreadable {
                                return true;
                            }
                            let now_sent = Sent { meta: m, hash: Some(st.hash) };
                            if sent.get(&path) == Some(&now_sent) {
                                return true;
                            }
                            sent.insert(path.clone(), now_sent);
                            // Same text as synced with a moved mtime still goes in: the engine stamps
                            // the new time, and a file held as unreadable is released once readable again.
                            return tx.send(Event::Changed { path, kind, text, stamp: st }).is_ok();
                        }
                        Err(why) => {
                            let now_sent = Sent { meta: m, hash: None };
                            if sent.get(&path) == Some(&now_sent) {
                                return true;
                            }
                            sent.insert(path.clone(), now_sent);
                            if s.is_some() {
                                return tx.send(Event::Unreadable { path, len: m.0, mtime: m.1, why }).is_ok();
                            }
                            return tx.send(Event::Unmirrored { path, kind, len: m.0, mtime: m.1 }).is_ok();
                        }
                    }
                }
                _ => {}
            }
            true
        };
        for m in &mounts {
            // (The root mount's few paths have no prefix of their own: every stamp is asked.)
            let from = if m.name.is_empty() { String::new() } else { format!("{}/", m.name) };
            for (path, stamp) in stamps.range(from..) {
                let Some(rel) = m.rel_of(path) else {
                    if m.name.is_empty() {
                        continue;
                    }
                    break;
                };
                let Some(kind) = kind_for(m.kind, rel) else { continue };
                seen.insert(path.clone());
                if !check(path.clone(), kind, m.disk_path(rel), Some(*stamp)) {
                    return false;
                }
            }
        }
        if walk {
            // (What a walk finds on disk, for the files reported once and never taken in: one
            // gone from the disk is said removed, so it is no longer counted as refused.)
            let mut found: BTreeSet<String> = BTreeSet::new();
            let mut whole = true;
            for m in &mounts {
                let walked = scan(m);
                whole &= !walked.truncated && walked.capped.is_empty();
                let tally = (walked.unlisted, walked.truncated, walked.capped);
                if told.get(&m.name) != Some(&tally) {
                    told.insert(m.name.clone(), tally.clone());
                    if tx.send(Event::Unlisted { mount: m.name.clone(), tally: tally.0, truncated: tally.1, capped: tally.2 }).is_err() {
                        return false;
                    }
                }
                for (rel, kind, _) in walked.files {
                    let path = m.path_of(&rel);
                    found.insert(path.clone());
                    if !seen.contains(&path) && !stamps.contains_key(&path) && !check(path, kind, m.disk_path(&rel), None) {
                        return false;
                    }
                }
            }
            if whole {
                let mut gone: Vec<String> = sent.iter().filter(|(p, x)| x.meta.0 != u64::MAX && !stamps.contains_key(*p) && !found.contains(*p)).map(|(p, _)| p.clone()).collect();
                gone.extend(refused.keys().filter(|p| !stamps.contains_key(*p) && !found.contains(*p) && !sent.contains_key(*p)).cloned());
                for path in gone {
                    sent.remove(&path);
                    if tx.send(Event::Removed { path }).is_err() {
                        return false;
                    }
                }
            }
        }
        // Forget what was reported once the main thread caught up.
        sent.retain(|p, x| {
            let caught_up = stamps.get(p).is_some_and(|s| s.same_file(x.meta) && x.hash.is_some_and(|h| s.hash == h));
            !caught_up && (x.meta.0 != u64::MAX || stamps.contains_key(p))
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_place() {
        let a = MountKind::Assets;
        assert_eq!(kind_for(a, "recipes/tombstone.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "games/x/assets/recipes/t.json"), Some(FileKind::Recipe));
        // A new project's models (scaffold.rs) are recipes too, kinds of the sample assets among
        // them; a model file beside them is still a model, and their exports are not recipes.
        assert_eq!(kind_for(a, "models/gear.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "models/box_creature.kind.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "models/wraith.glb"), Some(FileKind::Glb));
        assert_eq!(kind_for(a, "models/exports/x.json"), None);
        assert_eq!(kind_for(a, "ui/hud.json"), Some(FileKind::UiScreen));
        assert_eq!(kind_for(a, "ui/theme.json"), Some(FileKind::UiTheme));
        assert_eq!(kind_for(a, "sounds/ui_click.json"), Some(FileKind::Sound));
        assert_eq!(kind_for(a, "anims/wraith.json"), Some(FileKind::AnimSet));
        assert_eq!(kind_for(a, "timelines/intro.json"), Some(FileKind::Timeline));
        assert_eq!(kind_for(a, "effects/boom.json"), Some(FileKind::Effectus));
        assert_eq!(kind_for(a, "fx/effects/boom.json"), None, "a project's effects are at the assets root");
        assert_eq!(kind_for(a, "strings/de.json"), Some(FileKind::Strings));
        assert_eq!(kind_for(a, "timelines/notes.txt"), None);
        assert_eq!(kind_for(a, "style.json"), Some(FileKind::Style));
        assert_eq!(kind_for(a, "x/style.toml"), Some(FileKind::StyleRules));
        assert_eq!(kind_for(a, "recipes/readme.md"), None);
        assert_eq!(kind_for(a, "textures/stone/wall.png"), Some(FileKind::Png));
        assert_eq!(kind_for(a, "models/wraith.glb"), Some(FileKind::Glb));
        assert_eq!(kind_for(a, "models/wraith.gltf"), Some(FileKind::Gltf));
        assert_eq!(kind_for(a, "sounds/bell.wav"), Some(FileKind::Wav));
        assert_eq!(kind_for(a, "music/map1.json"), Some(FileKind::Music));
        assert_eq!(kind_for(a, "music/theme.ogg"), Some(FileKind::Ogg));
        assert_eq!(kind_for(a, "audio/rain.ogg"), Some(FileKind::Ogg));
        assert_eq!(kind_for(a, "voices/en_studio/line01.ogg"), Some(FileKind::Ogg));
        assert_eq!(kind_for(a, "voices/en_studio/line01.wav"), Some(FileKind::Wav));
        assert_eq!(kind_for(a, "voices/en_studio/pack.json"), Some(FileKind::VoicePack));
        assert_eq!(kind_for(a, "voices/pack.json"), None);
        assert_eq!(kind_for(a, "voices/en_studio/other.json"), None);
        assert_eq!(kind_for(a, "story/main.json"), Some(FileKind::Story));
        assert_eq!(kind_for(a, "story/notes.txt"), None);
        assert_eq!(kind_for(a, "reputation.json"), Some(FileKind::Reputation));
        assert_eq!(kind_for(a, "models/reputation.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "rpg.json"), Some(FileKind::Rpg));
        assert_eq!(kind_for(a, "recipes/rpg.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "music_sets/default.json"), Some(FileKind::MusicSet));
        assert_eq!(kind_for(a, "characters/elena_v1.dna.json"), Some(FileKind::CharacterDna));
        assert_eq!(kind_for(a, "characters/BadId.dna.json"), None);
        assert_eq!(kind_for(a, "characters/con.dna.json"), None);
        assert_eq!(kind_for(a, "characters/nul.dna.json"), None);
        assert_eq!(kind_for(a, "characters/com1.dna.json"), None);
        assert_eq!(kind_for(a, "characters/lpt9.dna.json"), None);
        assert_eq!(kind_for(a, "characters/sub/elena.dna.json"), None);
        assert_eq!(kind_for(a, "characters/elena.json"), None);
        // Exported interchange artifacts under models/exports/ are mirrored as FileKind::Export
        // (binary content-store blobs), while arbitrary plain JSON there stays unmirrored.
        for export_rel in [
            "models/exports/box.gltf",
            "models/exports/box.obj",
            "models/exports/box.mtl",
            "models/exports/box.stl",
            "models/exports/box.usda",
            "models/exports/box.bin",
            "models/exports/box.png",
            "models/exports/box.manifest.json",
            "models/exports/box.MANIFEST.JSON",
            "models/exports/sub/box.bin",
        ] {
            assert_eq!(kind_for(a, export_rel), Some(FileKind::Export), "{export_rel}");
        }
        assert_eq!(FileKind::parse("export"), Some(FileKind::Export));
        assert!(FileKind::Export.is_binary() && !FileKind::Export.is_json());
        for (name, expected) in [
            ("story", FileKind::Story),
            ("reputation", FileKind::Reputation),
            ("rpg", FileKind::Rpg),
            ("music_set", FileKind::MusicSet),
            ("voice_pack", FileKind::VoicePack),
            ("character_dna", FileKind::CharacterDna),
        ] {
            assert_eq!(FileKind::parse(name), Some(expected));
            assert!(expected.is_json());
            assert!(!expected.is_binary());
        }
        assert_eq!(kind_for(a, "docs/clip.ogg"), None, "audio files only in their folders");
        assert_eq!(kind_for(a, "docs/gallery/shot.png"), None, "binary files only in their folders");
        assert_eq!(kind_for(a, "luts/grade.png"), None);
        assert_eq!(kind_for(a, "data/waves.json"), None);
        assert_eq!(kind_for(a, "taste/galleries/moon.json"), Some(FileKind::Taste));
        assert_eq!(kind_for(a, "taste/style_notes.md"), None, "notes are approved results: style/");
        assert_eq!(kind_for(a, "style/notes.md"), Some(FileKind::StyleNotes));
        assert_eq!(kind_for(a, "style/priors.json"), Some(FileKind::StyleData));
        assert_eq!(kind_for(a, "taste/boards/moonlit/a.png"), None, "board images are on disk, not in the store");
        // Recipes below a models or recipes folder, to RECIPE_DEPTH folders, that folder counted
        // (the nearest counts); model_export's folder holds none; a folder of another kind keeps
        // its kind inside a models folder.
        for top in ["models", "recipes", "props/models"] {
            let at = |depth: usize| format!("{top}/{}x.json", (1..depth).map(|i| format!("d{i}/")).collect::<String>());
            assert_eq!(kind_for(a, &at(1)), Some(FileKind::Recipe), "{}", at(1));
            assert_eq!(kind_for(a, &at(2)), Some(FileKind::Recipe), "{}", at(2));
            assert_eq!(kind_for(a, &at(RECIPE_DEPTH)), Some(FileKind::Recipe), "{}", at(RECIPE_DEPTH));
            assert_eq!(kind_for(a, &at(RECIPE_DEPTH + 1)), None, "{}", at(RECIPE_DEPTH + 1));
            assert_eq!(kind_at_any_depth(a, &at(RECIPE_DEPTH + 1)), Some(FileKind::Recipe), "counted as too deep");
        }
        assert_eq!(kind_for(a, "models/a/b/c/d/e/f/g/x.json").map(|_| ()), Some(()), "eight folders, models among them");
        assert_eq!(kind_for(a, "recipes/taste/x.json"), Some(FileKind::Recipe), "a subfolder of recipes");
        assert_eq!(kind_for(a, "models/props/x.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "models/gear.json"), Some(FileKind::Recipe));
        assert_eq!(kind_for(a, "models/exports/x.json"), None, "model_export's folder");
        assert_eq!(kind_for(a, "models/exports/sub/x.json"), None);
        assert_eq!(kind_for(a, "models/exports/crate.glb"), Some(FileKind::Glb));
        assert_eq!(kind_for(a, "models/ui/hud.json"), Some(FileKind::UiScreen), "a ui folder is a ui folder anywhere");
        assert_eq!(kind_for(a, "models/props/style.json"), Some(FileKind::Style));
        assert_eq!(kind_for(a, "props/x.json"), None);
        let m = MountKind::Module;
        assert_eq!(kind_for(m, "Cargo.toml"), Some(FileKind::Cargo));
        assert_eq!(kind_for(m, "actions.json"), Some(FileKind::Json));
        assert_eq!(kind_for(m, "src/lib.rs"), Some(FileKind::Rust));
        assert_eq!(kind_for(m, "src/a/b.rs"), Some(FileKind::Rust));
        assert_eq!(kind_for(m, "lib.rs"), None);
        assert_eq!(kind_for(m, "target/x.json"), None);
        let r = MountKind::Root;
        assert_eq!(kind_for(r, "game.json"), Some(FileKind::Game));
        assert_eq!(kind_for(r, "notes/gate-lives.md"), Some(FileKind::Note));
        assert_eq!(kind_for(r, "notes/Gate Lives.md"), None, "a note's file is named by its id");
        assert_eq!(kind_for(r, "notes/old/gate-lives.md"), None, "notes are flat");
        assert_eq!(kind_for(r, "notes/gate-lives.txt"), None);
        assert_eq!(kind_for(r, "gate-lives.md"), None);
        assert_eq!(kind_for(r, "checks/game.json"), None, "the game file is at the root");
        assert_eq!(kind_for(r, "assets/ui/hud.json"), None, "assets have their own mount");
        assert_eq!(kind_for(a, "notes/gate-lives.md"), None, "a notes folder under assets is not the project's memory");
        assert_eq!(kind_for(a, "game.json"), None);
        // The root mount's files are named as they lie, and it holds no other path.
        let root = Mount { name: ROOT_MOUNT.into(), root: PathBuf::from("p"), kind: r };
        let assets = Mount { name: ASSETS.into(), root: PathBuf::from("p/assets"), kind: a };
        assert_eq!((root.path_of("game.json"), root.rel_of("game.json"), root.rel_of("notes/a.md")), ("game.json".to_owned(), Some("game.json"), Some("notes/a.md")));
        assert_eq!((root.rel_of("assets/ui/hud.json"), root.rel_of("notes"), root.rel_of("nowhere/x.json")), (None, None, None));
        assert_eq!((assets.path_of("ui/hud.json"), assets.rel_of("assets/ui/hud.json"), assets.rel_of("assets"), assets.rel_of("game.json")), ("assets/ui/hud.json".to_owned(), Some("ui/hud.json"), None, None));
    }

    /// Taste review 2: galleries shared the project store's budget, so any agent could fill it
    /// and break everyone's project_write. Each pool counts only its own files.
    #[test]
    fn taste_state_has_a_budget_of_its_own() {
        let mut files = BTreeMap::new();
        for i in 0..MAX_TASTE_FILES {
            files.insert(format!("assets/taste/galleries/g{i}.json"), ProjectFile::new(FileKind::Taste, Arc::from("{}"), 1, Arc::from("t")));
        }
        assert_eq!(room_for(&files, "assets/taste/galleries/one_more.json", FileKind::Taste, 2).unwrap_err().code, "store_full", "taste state is full");
        assert!(room_for(&files, "assets/ui/hud.json", FileKind::UiScreen, 2).is_ok(), "the project's own files still have room");
        assert!(room_for(&files, "assets/taste/galleries/g0.json", FileKind::Taste, 4).is_ok(), "rewriting one is fine");
    }

    #[test]
    fn device_names_and_case_folding() {
        for bad in ["assets/recipes/COM\u{b9}.json", "assets/recipes/conin$.json", "assets/recipes/CONOUT$.json", "assets/recipes/lpt0.json", "assets/aux"] {
            assert!(check_path(bad).is_err(), "{bad:?} names a device");
        }
        assert!(check_path("assets/recipes/COM10.json").is_ok() && check_path("assets/recipes/console.json").is_ok());
        assert_eq!(fold_case("assets/\u{c4}/t.json"), fold_case("assets/\u{e4}/t.json"));
        assert_ne!(fold_case("a"), fold_case("b"));
    }

    #[test]
    fn paths_are_checked() {
        assert!(check_path("assets/ui/hud.json").is_ok());
        for bad in ["", "/assets/x.json", "assets/", "assets//x.json", "assets/.x.json", "assets/x.json.", "assets/a:b.json", "assets/con.json", "assets/../x.json", "assets\\x.json"] {
            assert!(check_path(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(project_path_of("/project/assets/x.json"), Some("assets/x.json"));
        assert_eq!(project_path_of("/projects/x"), None);
        assert!(file_id("a") >= FILE_ID_BASE && file_id("a") != file_id("b"));
        assert!(file_id("a") > crate::world::CAMERA_ID_BASE | (u64::MAX >> 2));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("specula-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scans_known_kinds_and_skips_the_rest() {
        let root = scratch("scan");
        for (p, t) in [("recipes/a.json", "{}"), ("recipes/.a.json.specula-tmp-1-0", "{}"), ("ui/hud.json", "{}"), ("ui/theme.json", "{}"), ("notes.txt", "x"), ("target/recipes/b.json", "{}"), ("style.json", "{}")] {
            let f = root.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        }
        std::fs::write(root.join("recipes/big.json"), "x".repeat(MAX_FILE_BYTES + 1)).unwrap();
        let mut disk = Disk::default();
        let files = disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        let paths: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(paths, ["assets/style.json", "assets/ui/theme.json", "assets/ui/hud.json", "assets/recipes/a.json"], "the project's own kinds first");
        assert_eq!(disk.skipped[ASSETS].0.len(), 1, "the big recipe is listed as skipped");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A walk counts what it cannot mirror**: recipes in subfolders are mirrored to their depth,
    /// one deeper is counted as too deep, a name some system refuses and (on Windows) a name that
    /// is not text are counted, by the kind they would be listed as; nothing of them is mirrored.
    #[test]
    fn scans_mirror_nested_recipes_and_count_what_they_cannot() {
        let root = scratch("scan-count");
        let deep = |n: usize| format!("models/{}x.json", (1..n).map(|i| format!("d{i}/")).collect::<String>());
        for p in ["models/a.json".to_owned(), "models/props/b.json".into(), deep(RECIPE_DEPTH), deep(RECIPE_DEPTH + 1), "models/props/ lead.json".into(), "ui/ lead.json".into()] {
            let f = root.join(&p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "{}").unwrap();
        }
        #[cfg(windows)]
        let not_text = {
            use std::os::windows::ffi::OsStringExt;
            let mut name: Vec<u16> = "sur".encode_utf16().collect();
            name.push(0xD800);
            name.extend(".json".encode_utf16());
            std::fs::write(root.join("models").join(std::ffi::OsString::from_wide(&name)), "{}").is_ok()
        };
        #[cfg(not(windows))]
        let not_text = false;
        let m = Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets };
        let s = scan(&m);
        let paths: Vec<&str> = s.files.iter().map(|(p, _, _)| p.as_str()).collect();
        assert_eq!(paths, ["models/a.json".to_owned(), deep(RECIPE_DEPTH), "models/props/b.json".into()].iter().map(String::as_str).collect::<Vec<_>>());
        let mut want = Tally::new();
        want.insert(("recipes", Unmirrored::TooDeep), 1);
        want.insert(("recipes", Unmirrored::NameNotAllowed), 1);
        want.insert(("interface", Unmirrored::NameNotAllowed), 1);
        if not_text {
            want.insert(("recipes", Unmirrored::NameNotText), 1);
        }
        assert_eq!(s.unlisted, want);
        // The disk keeps them, and the files refused one by one beside them.
        let mut disk = Disk::default();
        let found = disk.mount(m, &BTreeMap::new());
        assert_eq!(found.len(), 3);
        disk.refuse("assets/models/c.json", FileKind::Recipe, Unmirrored::PastLimit, None);
        disk.refuse("assets/taste/x.json", FileKind::Taste, Unmirrored::PastLimit, None);
        let mut all = want.clone();
        all.insert(("recipes", Unmirrored::PastLimit), 1);
        assert_eq!(disk.unlisted_tally(), all, "taste state is not a listed kind");
        let rev = disk.unlisted_rev;
        disk.admitted("assets/models/c.json");
        assert!(disk.unlisted_rev > rev && disk.unlisted_tally() == want);
        // A mount with room for one file reads one: the rest are counted past the store's limits,
        // with their size and time, so the watcher does not report them again unchanged.
        let mut small = Disk::default();
        small.limits = Limits { files: 1, bytes: MAX_STORE_BYTES, kept_files: 0, kept_bytes: 0 };
        let found = small.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        assert_eq!(found.len(), 1);
        let mut past = want.clone();
        past.insert(("recipes", Unmirrored::PastLimit), 2);
        assert_eq!(small.unlisted_tally(), past);
        assert_eq!(small.shared.refused.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A batch takes room against the batch before it**: a mount of more files than the store
    /// holds mirrors the first in path order, and a file removed in the batch gives its room back.
    #[test]
    fn room_counts_a_batch() {
        let mut files = BTreeMap::new();
        files.insert("assets/models/old.json".to_owned(), ProjectFile::new(FileKind::Recipe, Arc::from("{}"), 1, Arc::from("t")));
        let mut room = Room::of(&files);
        let mut taken = 0;
        for i in 0..MAX_FILES + 10 {
            if room.admit(&files, &format!("assets/models/n{i:05}.json"), FileKind::Recipe, "{}").is_ok() {
                taken += 1;
            }
        }
        assert_eq!(taken, MAX_FILES - KEPT_FILES - 1, "the old file holds one place, and the share kept for the project's own files is not taken");
        for i in 0..KEPT_FILES {
            assert!(room.admit(&files, &format!("notes/n{i:03}.md"), FileKind::Note, "x").is_ok(), "the project's own files take the share kept");
        }
        assert_eq!(room.admit(&files, "notes/one_more.md", FileKind::Note, "x").unwrap_err().code, "store_full", "and no more than the store holds");
        room.release(&files, "assets/models/old.json");
        assert!(room.admit(&files, "notes/one_more.md", FileKind::Note, "x").is_ok(), "any place free is the project's own files'");
        let mut room = Room::of(&files);
        for i in 0..MAX_FILES - KEPT_FILES - 1 {
            room.admit(&files, &format!("assets/models/n{i:05}.json"), FileKind::Recipe, "{}").unwrap();
        }
        assert!(room.admit(&files, "assets/models/old.json", FileKind::Recipe, "{\"a\": 1}").is_ok(), "rewriting one takes no place");
        room.release(&files, "assets/models/old.json");
        assert!(room.admit(&files, "assets/models/z.json", FileKind::Recipe, "{}").is_ok(), "a removed file's place is free");
        assert_eq!(room.admit(&files, "assets/models/zz.json", FileKind::Recipe, "{}").unwrap_err().code, "store_full");
        assert!(room.admit(&files, "assets/taste/g.json", FileKind::Taste, "{}").is_ok(), "taste state has its own room");
    }

    /// A new project keeps its models in `assets/models/` (scaffold.rs): they are mirrored as
    /// recipes, kinds of the sample assets among them, as `recipes/` is; a model file there stays
    /// a model; hundreds of them are read within the scan's bounds and the store's limits hold
    /// what is imported (`room_for`, as for any folder); Sepulcra's assets mirror as before
    /// (it has no `models` folder, so nothing of it moves).
    #[test]
    fn a_projects_models_folder_is_mirrored_as_recipes() {
        let root = scratch("models");
        std::fs::create_dir_all(root.join("models/exports")).unwrap();
        std::fs::write(root.join("models/gear.json"), "{}").unwrap();
        std::fs::write(root.join("models/box_creature.kind.json"), "{}").unwrap();
        std::fs::write(root.join("models/exports/gear.json"), "{}").unwrap();
        // (Run once with 2,000 and with 4,106 files, both held; 250 here, since each file written
        // costs this machine tens of milliseconds.)
        const MANY: usize = 250;
        for i in 0..MANY {
            std::fs::write(root.join(format!("models/m{i:05}.json")), "{}").unwrap();
        }
        let mut disk = Disk::default();
        let files = disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        let get = |p: &str| files.iter().find(|f| f.0 == p).map(|f| f.1);
        assert_eq!(get("assets/models/gear.json"), Some(FileKind::Recipe));
        assert_eq!(get("assets/models/box_creature.kind.json"), Some(FileKind::Recipe));
        assert_eq!(get("assets/models/exports/gear.json"), None, "exports are not recipes");
        assert_eq!(files.len(), MANY + 2, "every model is read (the scan's bound is {SCAN_ENTRIES} entries)");
        // What is imported is held to the store's limit, as any folder's files are (a store
        // already near it here).
        let mut store: BTreeMap<String, ProjectFile> = (0..MAX_FILES - 100).map(|i| (format!("assets/ui/s{i:05}.json"), ProjectFile::new(FileKind::UiScreen, Arc::from("{}"), 1, Arc::from("disk")))).collect();
        for (p, k, t, _) in files {
            if room_for(&store, &p, k, t.len()).is_ok() {
                store.insert(p, ProjectFile::new(k, t, 1, Arc::from("disk")));
            }
        }
        assert_eq!(store.len(), MAX_FILES);
        let _ = std::fs::remove_dir_all(&root);
        // Sepulcra's assets: no models folder, so the same files mirror as before this change.
        let sepulcra = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets");
        assert!(!sepulcra.join("models").exists(), "Sepulcra has no assets/models: this test's claim about it needs looking at again");
    }

    /// Review R2 of m5-gmods: an agent swapped a module's sources through project_write while
    /// the lead's approved build ran, and put them back before the build's second digest. A
    /// folder held for a build is left alone: the write waits and lands when the build ends.
    #[test]
    fn writes_into_a_module_folder_wait_while_it_is_built() {
        let root = scratch("building");
        std::fs::create_dir_all(root.join("sounds")).unwrap();
        std::fs::write(root.join("sounds/s.json"), "{\"a\": 1}").unwrap();
        std::fs::write(root.join("sounds/gone.json"), "{\"g\": 1}").unwrap();
        let mut disk = Disk::default();
        let mut files = BTreeMap::new();
        for (p, k, t, s) in disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new()) {
            disk.stamp(&p, s);
            files.insert(p, ProjectFile::new(k, t, 1, Arc::from("disk")));
        }
        let path = "assets/sounds/s.json";
        let held = specula_logic::build::hold(&root);
        files.insert(path.into(), ProjectFile::new(FileKind::Sound, Arc::from("{\"evil\": 2}"), 2, Arc::from("mallory")));
        files.remove("assets/sounds/gone.json");
        let done = disk.sync(&files, 2);
        assert_eq!(done.failed.len(), 2, "the write and the delete both wait: {done:?}");
        assert!(done.failed.iter().all(|(_, e)| e.starts_with("module_building")), "{done:?}");
        assert!(done.changed.is_empty());
        assert_eq!(std::fs::read_to_string(root.join("sounds/s.json")).unwrap(), "{\"a\": 1}", "the disk is as the build read it");
        assert!(root.join("sounds/gone.json").exists());
        drop(held);
        let done = disk.sync(&files, 3);
        assert!(done.failed.is_empty(), "{done:?}");
        assert_eq!(std::fs::read_to_string(root.join("sounds/s.json")).unwrap(), "{\"evil\": 2}", "written once the build ended");
        assert!(!root.join("sounds/gone.json").exists());
    }

    /// Review finding: an outside edit that isn't UTF-8 (or is over 1 MiB) was never imported and the
    /// next write overwrote it. It is held now: reported, never overwritten, backed up on purpose.
    #[test]
    fn unreadable_outside_edits_are_held_not_overwritten() {
        let root = scratch("held");
        std::fs::create_dir_all(root.join("sounds")).unwrap();
        std::fs::write(root.join("sounds/s.json"), "{\"a\": 1}").unwrap();
        let mut disk = Disk::default();
        let mut files = BTreeMap::new();
        for (p, k, t, s) in disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new()) {
            disk.stamp(&p, s);
            files.insert(p, ProjectFile::new(k, t, 1, Arc::from("disk")));
        }
        let path = "assets/sounds/s.json";
        for (i, human) in [b"{\"caf\xe9\": 1}".to_vec(), vec![b' '; MAX_FILE_BYTES + 1]].into_iter().enumerate() {
            std::thread::sleep(Duration::from_millis(20));
            std::fs::write(root.join("sounds/s.json"), &human).unwrap();
            let ev = disk.refresh(path).expect("the change is seen");
            assert!(matches!(&ev, Event::Unreadable { .. }), "{ev:?}");
            assert!(disk.still_current(&ev));
            // An agent's newer text waits: the human's bytes stay.
            files.insert(path.into(), ProjectFile::new(FileKind::Sound, Arc::from("{\"b\": 2}"), 2 + i as u64, Arc::from("ann")));
            let done = disk.sync(&files, 2);
            assert_eq!(done.failed.len(), 1, "held");
            assert!(disk.held.contains_key(path) && disk.pending[path].starts_with("disk_unreadable"));
            assert_eq!(std::fs::read(root.join("sounds/s.json")).unwrap(), human, "never overwritten");
        }
        // Replacing it on purpose backs the bytes up first.
        let backup = disk.back_up_and_release(path).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap().len(), MAX_FILE_BYTES + 1);
        assert!(backup.file_name().unwrap().to_string_lossy().starts_with('.'), "hidden: never mirrored");
        assert_eq!(disk.sync(&files, 3).changed, vec![path.to_owned()]);
        assert_eq!(std::fs::read_to_string(root.join("sounds/s.json")).unwrap(), "{\"b\": 2}");
        // Review round 2: a held file is released when the disk is put back to the store's text.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("sounds/s.json"), b"{\"caf\xe9\": 1}").unwrap();
        let Some(Event::Unreadable { len, mtime, why, .. }) = disk.refresh(path) else { panic!("held again") };
        disk.held.insert(path.into(), (len, mtime, why)); // what the engine's import does
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("sounds/s.json"), "{\"b\": 2}").unwrap();
        assert!(disk.refresh(path).is_none(), "the store's own text: nothing to import");
        assert!(!disk.held.contains_key(path), "released");
        // The same through a sync that finds the disk already holding the store's newer text.
        files.insert(path.into(), ProjectFile::new(FileKind::Sound, Arc::from("{\"c\": 3}"), 9, Arc::from("ann")));
        disk.held.insert(path.into(), (0, None, "x".into()));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("sounds/s.json"), "{\"c\": 3}").unwrap();
        let done = disk.sync(&files, 6);
        assert!(done.failed.is_empty() && !disk.held.contains_key(path) && !disk.pending.contains_key(path), "{done:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review finding: writes into a linked folder were committed, then pending forever; deletes
    /// didn't check links at all.
    #[cfg(windows)]
    #[test]
    fn linked_folders_are_refused() {
        let root = scratch("links");
        let outside = scratch("links-outside");
        std::fs::create_dir_all(root.join("recipes")).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("jx")).arg(&outside).output();
        if !made.is_ok_and(|o| o.status.success()) {
            eprintln!("skipped: can't make a junction here");
            return;
        }
        assert!(check_inside(&root, &root.join("jx").join("recipes")).is_err());
        assert!(check_inside(&root, &root.join("recipes")).is_ok());
        assert!(check_inside(&root, &root.join("new").join("deeper")).is_ok(), "folders yet to be made are fine");
        // A delete through the link is refused like a write.
        std::fs::write(outside.join("t.json"), "{}").unwrap();
        let mut disk = Disk::default();
        disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        std::fs::create_dir_all(outside.join("recipes")).unwrap();
        std::fs::write(outside.join("recipes/t.json"), "{}").unwrap();
        let (len, mtime) = stat(&outside.join("recipes/t.json")).unwrap();
        disk.stamp("assets/jx/recipes/t.json", Stamp { len, mtime, hash: text_hash("{}") });
        let done = disk.sync(&BTreeMap::new(), 1);
        assert!(outside.join("recipes/t.json").exists(), "not deleted through the link: {done:?}");
        assert_eq!(done.failed.len(), 1, "{done:?}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn sync_writes_atomically_deletes_and_never_overwrites_an_outside_edit() {
        let root = scratch("sync");
        std::fs::create_dir_all(root.join("ui")).unwrap();
        std::fs::write(root.join("ui/hud.json"), "{\"a\": 1}").unwrap();
        let mut disk = Disk::default();
        let found = disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        let mut files = BTreeMap::new();
        for (p, k, t, s) in found {
            disk.stamp(&p, s);
            files.insert(p, ProjectFile::new(k, t, 1, Arc::from("disk")));
        }
        assert!(disk.sync(&files, 1).changed.is_empty(), "nothing to do");
        // A new version and a new file are written; the folder is made.
        files.insert("assets/ui/hud.json".into(), ProjectFile::new(FileKind::UiScreen, Arc::from("{\"a\": 2}"), 2, Arc::from("ann")));
        files.insert("assets/sounds/s.json".into(), ProjectFile::new(FileKind::Sound, Arc::from("{}"), 1, Arc::from("ann")));
        let done = disk.sync(&files, 2);
        assert_eq!(done.changed.len(), 2);
        assert_eq!(std::fs::read_to_string(root.join("ui/hud.json")).unwrap(), "{\"a\": 2}");
        assert!(std::fs::read_dir(root.join("ui")).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')), "no temporary file left");
        // Someone edits the file outside: the next write doesn't overwrite it, it comes back to import.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("ui/hud.json"), "{\"a\": 99, \"human\": true}").unwrap();
        files.insert("assets/ui/hud.json".into(), ProjectFile::new(FileKind::UiScreen, Arc::from("{\"a\": 3}"), 3, Arc::from("ann")));
        let done = disk.sync(&files, 3);
        assert_eq!(done.raced.len(), 1);
        assert_eq!(&*done.raced[0].1, "{\"a\": 99, \"human\": true}");
        assert_eq!(std::fs::read_to_string(root.join("ui/hud.json")).unwrap(), "{\"a\": 99, \"human\": true}");
        // Deleting from the store deletes on disk.
        files.remove("assets/sounds/s.json");
        let done = disk.sync(&files, 4);
        assert!(done.changed.contains(&"assets/sounds/s.json".to_owned()));
        assert!(!root.join("sounds/s.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A project folder: `game.json` and notes at its root, the assets below `assets/`.
    fn project_folder(name: &str) -> (PathBuf, Vec<Mount>) {
        let dir = scratch(name);
        let mounts = vec![Mount { name: ASSETS.into(), root: dir.join(ASSETS), kind: MountKind::Assets }, Mount { name: ROOT_MOUNT.into(), root: dir.clone(), kind: MountKind::Root }];
        (dir, mounts)
    }

    fn put(dir: &Path, rel: &str, text: &str) {
        let f = dir.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }

    /// The project's own files of a new project (`specula new`'s kinds): what a full store keeps.
    const OWN: [&str; 8] = ["game.json", "notes/brief.md", "notes/how.md", "assets/style.json", "assets/style.toml", "assets/ui/theme.json", "assets/strings/en.json", "assets/ui/title.json"];

    /// What a disk and a store hold, by the label of what is left out: (in the store, left out).
    fn by_label(disk: &Disk, store: &BTreeMap<String, ProjectFile>) -> BTreeMap<&'static str, (usize, usize)> {
        let mut out: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
        for (p, f) in store {
            if let Some(l) = crate::orient::left_out_label(p, f.kind) {
                out.entry(l).or_default().0 += 1;
            }
        }
        for ((l, _), n) in disk.unlisted_tally() {
            out.entry(l).or_default().1 += n;
        }
        out
    }

    /// Mounts `mounts` at once into an empty store, as the engine's start does, imported.
    fn start(disk: &mut Disk, mounts: Vec<Mount>) -> BTreeMap<String, ProjectFile> {
        let mut store = BTreeMap::new();
        let events = disk.mount_all(mounts, &store).into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect();
        let imp = disk.import(&store, |_| 0, events);
        apply(disk, &mut store, imp);
        store
    }

    fn apply(disk: &mut Disk, store: &mut BTreeMap<String, ProjectFile>, imp: Imported) {
        for (p, f, _) in imp.puts {
            match f {
                Some(f) => store.insert(p, f),
                None => store.remove(&p),
            };
        }
        for (p, s) in imp.stamps {
            match s {
                Some(s) => disk.stamp(&p, s),
                None => disk.forget(&p),
            }
        }
    }

    /// One round of the watcher by hand, imported.
    fn watch_and_import(disk: &mut Disk, store: &mut BTreeMap<String, ProjectFile>) {
        disk.watch_now();
        let events = disk.drain();
        let imp = disk.import(store, |_| 0, events);
        apply(disk, store, imp);
    }

    /// **A full store never drops what a project cannot work without** (review 3, finding 1):
    /// with more recipes than the store holds, under `models/` (which sorts before `strings/`,
    /// `style.json` and `ui/`) and the game file and notes in the root mount, every file of the
    /// project's own kinds is taken, recipes fill the room left but the share kept, every file
    /// left out is counted by kind, and a restart takes the same files. A note made on disk
    /// while the store is full of recipes still comes in; a recipe is counted.
    #[test]
    fn a_full_store_keeps_the_projects_own_files_first() {
        let (dir, mounts) = project_folder("own-first");
        for p in OWN {
            put(&dir, p, "{}");
        }
        for i in 0..40 {
            put(&dir, &format!("assets/models/r{i:03}.json"), "{}");
        }
        let limits = Limits { files: 24, bytes: MAX_STORE_BYTES, kept_files: 10, kept_bytes: 1 << 20 };
        let mut disk = Disk::default();
        disk.limits = limits;
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts.clone());
        for p in OWN {
            assert!(store.contains_key(p), "{p} is in the store: {:?}", store.keys().collect::<Vec<_>>());
        }
        // (Recipes take what the share kept leaves: 24 places less the 10 kept.)
        let counts = by_label(&disk, &store);
        assert_eq!(counts["recipes"], (14, 26), "{counts:?}");
        assert_eq!(counts["notes"], (2, 0), "no note is left out: {counts:?}");
        // A restart takes the same files, and counts the same.
        let mut again = Disk::default();
        again.limits = limits;
        again.watch_by_hand();
        let restarted = start(&mut again, mounts.clone());
        assert_eq!(restarted.keys().collect::<Vec<_>>(), store.keys().collect::<Vec<_>>());
        assert_eq!(again.unlisted_tally(), disk.unlisted_tally());
        // A note made on disk while the store is full of recipes still comes in (the share kept),
        // and a recipe does not: it is counted.
        put(&dir, "notes/later.md", "x");
        put(&dir, "assets/models/zz_late.json", "{}");
        watch_and_import(&mut disk, &mut store);
        assert!(store.contains_key("notes/later.md") && !store.contains_key("assets/models/zz_late.json"), "{:?}", store.keys().collect::<Vec<_>>());
        assert_eq!(by_label(&disk, &store)["recipes"], (14, 27), "the late recipe is counted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The project's own files alone past the limit** (4,100 notes in a store of 4,096, made
    /// small): the store takes the game file and the style first, then notes up to the limit;
    /// every note left out is counted as notes past the store's limits, and said so.
    #[test]
    fn the_projects_own_files_past_the_limit_are_counted() {
        let (dir, mounts) = project_folder("own-past");
        for p in OWN {
            put(&dir, p, "{}");
        }
        for i in 0..20 {
            put(&dir, &format!("notes/n{i:03}.md"), "x");
        }
        put(&dir, "assets/models/r.json", "{}");
        let mut disk = Disk::default();
        disk.limits = Limits { files: 12, bytes: MAX_STORE_BYTES, kept_files: 4, kept_bytes: 1 << 20 };
        disk.watch_by_hand();
        let store = start(&mut disk, mounts);
        assert_eq!(store.len(), 12);
        for p in ["game.json", "assets/style.json", "assets/style.toml", "assets/ui/theme.json", "assets/strings/en.json", "assets/ui/title.json"] {
            assert!(store.contains_key(p), "{p}");
        }
        let notes_in = store.values().filter(|f| f.kind == FileKind::Note).count();
        assert_eq!(notes_in, 6);
        let mut want = Tally::new();
        want.insert(("notes", Unmirrored::PastLimit), 22 - notes_in);
        want.insert(("recipes", Unmirrored::PastLimit), 1);
        assert_eq!(disk.unlisted_tally(), want);
        let mut facts = crate::orient::Facts::of_files(true, store.iter().map(|(p, f)| (p.as_str(), f.kind)));
        facts.unlisted = disk.unlisted_tally();
        let text = crate::orient::text(&facts, "");
        assert!(text.contains("Notes: notes/brief.md and notes/how.md and 4 more in notes/; 16 more on disk are not in the store") && text.contains("1 recipes, 16 notes"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A take in slices admits what one pass admits** (review 6 of the catalogue lane, finding
    /// 7, seed S2): each slice goes on from the room the slices before it left.
    #[test]
    fn a_take_in_slices_admits_what_one_pass_admits() {
        // Review 6 of the catalogue lane, finding 7, seed S2: each slice must go on from the room
        // the slices before it left, not from the room at the take's start. The worker reads
        // against the limits alone (four files); the store already holds two other files, so it
        // has room for two of them, taken one a slice or all at once.
        let (dir, mounts) = project_folder("slices-room");
        for i in 0..4 {
            put(&dir, &format!("assets/models/r{i}.json"), "{}");
        }
        let limits = Limits { files: 4, bytes: MAX_STORE_BYTES, kept_files: 0, kept_bytes: 0 };
        let mut store = BTreeMap::new();
        for p in ["assets/other/a.json", "assets/other/b.json"] {
            store.insert(p.to_owned(), ProjectFile::new(FileKind::Recipe, Arc::from("{}"), 1, Arc::from("t")));
        }
        let taken = |n: usize| {
            let mut disk = Disk::default();
            disk.limits = limits;
            disk.watch_by_hand();
            let read = read_mounts(&mounts, limits, None, &|| false);
            assert_eq!(read.reads.len(), 4, "the read is against the limits alone");
            let mut t = disk.take_begin(read, &store);
            let mut passes = 0;
            while !disk.take_some(&mut t, &store, n) {
                passes += 1;
            }
            (disk.take_end(mounts.clone(), t).len(), passes)
        };
        let (whole, _) = taken(usize::MAX);
        let (sliced, passes) = taken(1);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(passes >= 3, "taken a file a slice ({passes} passes before the last)");
        assert_eq!(whole, 2, "room for two");
        assert_eq!(sliced, whole, "the slices admit what one pass admits");
    }

    /// **A mount is bounded in bytes read as well as in files** (review 3, finding 2): files whose
    /// sizes sum far past the store's text are read only while the room lasts, and a file too
    /// large to be mirrored is counted without being read.
    #[test]
    fn a_mount_reads_no_more_bytes_than_the_store_has_room_for() {
        let (dir, mounts) = project_folder("bytes");
        let chunk = "x".repeat(100 << 10);
        for i in 0..40 {
            put(&dir, &format!("assets/models/r{i:03}.json"), &chunk);
        }
        put(&dir, "assets/models/huge.json", &"y".repeat(MAX_FILE_BYTES + 1));
        let limits = Limits { files: MAX_FILES, bytes: 1 << 20, kept_files: 4, kept_bytes: 256 << 10 };
        let mut disk = Disk::default();
        disk.limits = limits;
        disk.watch_by_hand();
        let store = start(&mut disk, mounts);
        // (The bound: the store's text less the share kept, since only recipes are here: 4 MiB of
        // recipes and a file past a mirrored file's limit on disk, at most 768 KiB read.)
        assert!(disk.bytes_read[0] <= (limits.bytes - limits.kept_bytes) as u64, "{} bytes read", disk.bytes_read[0]);
        let taken = store.len();
        assert_eq!(taken, (limits.bytes - limits.kept_bytes) / chunk.len());
        let mut want = Tally::new();
        want.insert(("recipes", Unmirrored::PastLimit), 40 - taken);
        want.insert(("recipes", Unmirrored::TooLarge), 1);
        assert_eq!(disk.unlisted_tally(), want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The watcher at the limit, and refused files** (review 3, finding 4): a seeded sequence
    /// of adds, deletes, renames and edits of recipes and notes in a store at its limit, each
    /// seen by the watcher and imported; afterwards every kind's files in the store and left out
    /// add up to what a fresh mount of the same folder counts and to the disk, every file of the
    /// project's own kinds is in the store, and a refused file deleted from the disk is no
    /// longer counted.
    #[test]
    fn the_watcher_at_the_limit_counts_as_a_fresh_mount_does() {
        let (dir, mounts) = project_folder("churn");
        for p in OWN {
            put(&dir, p, "{}");
        }
        for i in 0..60 {
            put(&dir, &format!("assets/models/r{i:03}.json"), "{}");
        }
        // (The share kept holds every file of the project's own kinds the churn makes: past it they
        // compete with what the store holds, counted: the_projects_own_files_past_the_limit_are_counted.)
        let limits = Limits { files: 48, bytes: MAX_STORE_BYTES, kept_files: 32, kept_bytes: 1 << 20 };
        let mut disk = Disk::default();
        disk.limits = limits;
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts.clone());
        let mut seed = 0x5eed_u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % n as u64) as usize
        };
        let list = |sub: &str| -> Vec<PathBuf> {
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join(sub)).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
            v.sort();
            v
        };
        for round in 0..300 {
            let (recipes, notes) = (list("assets/models"), list("notes"));
            match next(7) {
                0 | 1 => put(&dir, &format!("assets/models/new{round:04}.json"), "{}"),
                2 => std::fs::remove_file(&recipes[next(recipes.len())]).unwrap(),
                3 => std::fs::rename(&recipes[next(recipes.len())], dir.join(format!("assets/models/moved{round:04}.json"))).unwrap(),
                4 => std::fs::write(&recipes[next(recipes.len())], format!("{{\"round\": {round}}}")).unwrap(),
                5 => put(&dir, &format!("notes/c{round:04}.md"), "x"),
                _ => {
                    let n = &notes[next(notes.len())];
                    if !matches!(n.file_stem().and_then(|s| s.to_str()), Some("brief" | "how")) {
                        std::fs::remove_file(n).unwrap();
                    }
                }
            }
            watch_and_import(&mut disk, &mut store);
        }
        let mut fresh = Disk::default();
        fresh.limits = limits;
        fresh.watch_by_hand();
        let fresh_store = start(&mut fresh, mounts.clone());
        let (live, anew) = (by_label(&disk, &store), by_label(&fresh, &fresh_store));
        let total = |m: &BTreeMap<&'static str, (usize, usize)>| m.iter().map(|(l, (a, b))| (*l, a + b)).collect::<BTreeMap<_, _>>();
        assert_eq!(total(&live), total(&anew), "live {live:?}, fresh {anew:?}");
        assert_eq!(total(&live)["recipes"], list("assets/models").len());
        assert!(live["notes"].1 == 0 && anew["notes"].1 == 0, "no note is left out: {live:?}");
        for (p, f) in &fresh_store {
            if is_own(f.kind) {
                assert!(store.contains_key(p), "{p} is in the live store too");
            }
        }
        assert!(store.len() <= limits.files && live["recipes"].1 > 0, "at the limit: {live:?}");
        // A refused file deleted from the disk is no longer counted.
        let before = disk.unlisted_tally()[&("recipes", Unmirrored::PastLimit)];
        let gone = disk.refused.keys().next().cloned().unwrap();
        std::fs::remove_file(dir.join(&gone)).unwrap();
        watch_and_import(&mut disk, &mut store);
        assert_eq!(disk.unlisted_tally().get(&("recipes", Unmirrored::PastLimit)).copied().unwrap_or(0), before - 1, "{gone} deleted is not counted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A name longer than a name may be is counted as that** (review 3, finding 5).
    #[test]
    fn a_name_too_long_is_counted_as_too_long() {
        let root = scratch("long-name");
        put(&root, &format!("models/{}.json", "n".repeat(crate::world::MAX_NAME_CHARS + 1)), "{}");
        let s = scan(&Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets });
        let mut want = Tally::new();
        want.insert(("recipes", Unmirrored::NameTooLong), 1);
        assert_eq!(s.unlisted, want);
        assert!(Unmirrored::NameTooLong.says().contains("longer than 128 characters"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A walk cut short by its budget has seen the project's own files** (found measuring
    /// 19,990 recipes: the walk spent its 20,000 entries in `models/` and two screens of `ui/`
    /// were neither mirrored nor counted): folders of recipes are walked last.
    #[test]
    fn a_walk_cut_short_has_seen_the_projects_own_files() {
        let root = scratch("cut-walk");
        for i in 0..60 {
            put(&root, &format!("models/r{i:03}.json"), "{}");
        }
        for p in ["ui/hud.json", "ui/title.json", "ui/theme.json", "strings/en.json", "style/notes.md", "style.json"] {
            put(&root, p, "{}");
        }
        let s = scan_within(&Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, 30);
        assert!(s.truncated);
        let kinds: Vec<FileKind> = s.files.iter().map(|(_, k, _)| *k).collect();
        for k in [FileKind::UiScreen, FileKind::UiTheme, FileKind::Strings, FileKind::StyleNotes, FileKind::Style] {
            assert!(kinds.contains(&k), "{k:?} seen: {:?}", s.files.iter().map(|f| &f.0).collect::<Vec<_>>());
        }
        assert_eq!(s.files.iter().filter(|(_, k, _)| *k == FileKind::UiScreen).count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A project's own files are looked up where they live** (review 4, finding 1: 20,001
    /// files at a project's root and 20,001 in `assets/audio/` left the store one file and the
    /// orientation said "Game file: none"): with a walk's budget smaller than the other files at
    /// the project's root, in `assets/audio/` and in a folder that sorts before every own folder,
    /// the game file, every note, the style files, every screen, the strings and the style
    /// folder are found; only the assets' walk is cut short, and the project's own folder is
    /// never walked.
    #[test]
    fn own_files_are_looked_up_whatever_else_the_folders_hold() {
        let (dir, mounts) = project_folder("own-places");
        for p in OWN {
            put(&dir, p, "{}");
        }
        for p in ["notes/n1.md", "assets/ui/hud.json", "assets/style/look.md", "assets/ui/deeper/x.txt"] {
            put(&dir, p, "{}");
        }
        for i in 0..40 {
            for folder in ["", "assets/audio/", "assets/0junk/", "assets/", "notes/"] {
                put(&dir, &format!("{folder}a{i:03}.txt"), "");
            }
        }
        let (assets, root) = (scan_within(&mounts[0], 30), scan_within(&mounts[1], 30));
        let mut seen: Vec<String> = assets.files.iter().map(|(p, ..)| format!("assets/{p}")).chain(root.files.iter().map(|(p, ..)| p.clone())).collect();
        seen.sort();
        for p in OWN.iter().chain(&["notes/n1.md", "assets/ui/hud.json", "assets/style/look.md"]) {
            assert!(seen.iter().any(|s| s == p), "{p} found: {seen:?}");
        }
        assert!(assets.truncated && !root.truncated, "only the assets' walk is cut: {} {}", assets.truncated, root.truncated);
        assert!(assets.capped.is_empty() && root.capped.is_empty());
        // Through a start: every own file is in the store.
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let store = start(&mut disk, mounts);
        for p in OWN.iter().chain(&["notes/n1.md", "assets/ui/hud.json", "assets/style/look.md"]) {
            assert!(store.contains_key(*p), "{p} is in the store");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **An own folder with more entries than its cap is counted and said, never "none"**: a
    /// notes folder of more than [`OWN_FOLDER_ENTRIES`] entries is said to hold more than was
    /// looked at, by the scan and by the orientation of the folder.
    #[test]
    fn an_own_folder_past_its_cap_is_said_never_none() {
        let (dir, mounts) = project_folder("own-cap");
        put(&dir, "game.json", "{}");
        for i in 0..OWN_FOLDER_ENTRIES + 50 {
            put(&dir, &format!("notes/a{i:05}.txt"), "");
        }
        put(&dir, "notes/zz.md", "x");
        let root = scan(&mounts[1]);
        assert_eq!(root.capped, vec!["notes"]);
        assert!(root.files.iter().any(|(p, ..)| p == "game.json"));
        let facts = crate::orient::Facts::of_folder(&dir);
        assert!(facts.capped.contains("notes"), "{facts:?}");
        let text = crate::orient::text(&facts, "");
        let notes = text.lines().find(|l| l.starts_with("Notes:")).unwrap_or_default();
        assert!(!notes.contains("none yet") && notes.contains("were not looked at"), "{notes}");
        assert!(text.contains("notes/ held more than 2048 entries"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A module's files are the project's own** (review 4, finding 2): a module mounted into a
    /// store that holds all the recipes it may (every place but the share kept: 3,840) is read
    /// whole, not refused.
    #[test]
    fn a_module_mounted_into_a_store_full_of_recipes_is_read() {
        let mut store: BTreeMap<String, ProjectFile> = BTreeMap::new();
        for i in 0..MAX_FILES - KEPT_FILES {
            store.insert(format!("assets/models/r{i:05}.json"), ProjectFile::new(FileKind::Recipe, Arc::from("{}"), 1, Arc::from("t")));
        }
        assert!(Room::of(&store).take(&store, "assets/models/one_more.json", FileKind::Recipe, 2, 0).is_err(), "the recipes fill every place but the share kept");
        let dir = scratch("module-own");
        for p in ["Cargo.toml", "actions.json", "src/lib.rs", "src/rules/mod.rs"] {
            put(&dir, p, "x");
        }
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let found = disk.mount(Mount { name: "modules/ambulo".into(), root: dir.clone(), kind: MountKind::Module }, &store);
        let mut paths: Vec<String> = found.iter().map(|(p, ..)| p.clone()).collect();
        paths.sort();
        assert_eq!(paths, ["modules/ambulo/Cargo.toml", "modules/ambulo/actions.json", "modules/ambulo/src/lib.rs", "modules/ambulo/src/rules/mod.rs"]);
        assert!(disk.unlisted_tally().is_empty(), "nothing refused: {:?}", disk.unlisted_tally());
        let imp = disk.import(&store, |_| 0, found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect());
        assert_eq!(imp.puts.len(), 4, "the import takes them too");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A mount counts the bytes it read, whatever came of them** (`Disk::bytes_read`): two files
    /// read whole, one read and then refused as not UTF-8 (its bytes were read all the same),
    /// and one too large, refused by its listed size before it is opened (nothing read).
    #[test]
    fn a_mount_counts_the_bytes_it_read() {
        let root = scratch("bytes-read");
        put(&root, "models/a.json", &"a".repeat(10));
        put(&root, "models/b.json", &"b".repeat(20));
        std::fs::write(root.join("models/c.json"), [0xff, 0xfe, 0x00, 0x41, 0x42]).unwrap();
        put(&root, "models/d.json", &"d".repeat(MAX_FILE_BYTES + 1));
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let found = disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        assert_eq!(found.len(), 2);
        assert_eq!(disk.bytes_read, [35, 0], "10 + 20 read and taken, 5 read and refused, none of the file too large");
        assert_eq!(disk.unlisted_tally().values().sum::<usize>(), 2, "{:?}", disk.unlisted_tally());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A mount looks at its own places a bounded number of times** (the look by name at the game
    /// file and at each own folder runs with the rest of the mount's scan, on the engine thread):
    /// one look a place, at most [`MAX_OWN_PLACES`] a mount, the same for an empty project and
    /// for one whose own folders and root hold hundreds of entries.
    #[test]
    fn a_mount_looks_at_its_own_places_a_bounded_number_of_times() {
        let looks = |name: &str, fill: bool| {
            let (dir, mounts) = project_folder(name);
            if fill {
                put(&dir, "game.json", "{}");
                for i in 0..200 {
                    put(&dir, &format!("notes/n{i:03}.md"), "x");
                    put(&dir, &format!("assets/ui/s{i:03}.json"), "{}");
                    put(&dir, &format!("clutter/c{i:03}.txt"), "");
                }
            }
            let module = dir.join("modules/m");
            put(&module, "Cargo.toml", "x");
            let mut disk = Disk::default();
            disk.watch_by_hand();
            disk.mount_all(mounts, &BTreeMap::new());
            let at_start = disk.own_looks;
            disk.mount(Mount { name: "modules/m".into(), root: module, kind: MountKind::Module }, &BTreeMap::new());
            let _ = std::fs::remove_dir_all(&dir);
            (at_start, disk.own_looks - at_start)
        };
        for fill in [false, true] {
            let (start, module) = looks(&format!("own-looks-{fill}"), fill);
            assert!(start <= 2 * MAX_OWN_PLACES && module <= MAX_OWN_PLACES, "{start} {module}");
            assert_eq!((start, module), (8, 3), "one look a place: root 3, assets 5, module 3");
        }
    }

    /// **On Windows a name is matched without regard to case** (PROJECT_DATA.md, "Case"):
    /// `GAME.JSON` at a project's root is its game file, mirrored as `game.json`. (Elsewhere names
    /// are matched as written: the test is compiled for Windows only.)
    #[cfg(windows)]
    #[test]
    fn game_json_in_capitals_is_the_game_file_on_windows() {
        let (dir, mounts) = project_folder("game-capitals");
        put(&dir, "GAME.JSON", "{}");
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let found = disk.mount_all(mounts, &BTreeMap::new());
        let games: Vec<(&str, FileKind)> = found.iter().map(|(p, k, ..)| (p.as_str(), *k)).filter(|(_, k)| *k == FileKind::Game).collect();
        assert_eq!(games, [(GAME_FILE, FileKind::Game)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A walk takes the recipe folders last** (review 5 of the catalogue lane, finding 4: with
    /// the deferral taken out no test failed): with a budget the recipes alone would use up, the
    /// animations and the sounds beside them, in folders sorting before and after, are found,
    /// and the walk says it was cut short.
    #[test]
    fn a_walk_takes_the_recipe_folders_last() {
        let root = scratch("walk-order");
        for i in 0..50 {
            put(&root, &format!("models/r{i:03}.json"), "{}");
        }
        put(&root, "anims/walk.json", "{}");
        put(&root, "sounds/hit.json", "{}");
        let s = scan_within(&Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, 50);
        let paths: Vec<&str> = s.files.iter().map(|(p, _, _)| p.as_str()).collect();
        assert!(paths.contains(&"anims/walk.json") && paths.contains(&"sounds/hit.json"), "{paths:?}");
        assert!(s.truncated, "the recipes were not all walked");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A mount counts the bytes it read, not the bytes it listed** (review 5, finding 4): a
    /// file listed empty that grows before its read is counted at what was read.
    #[test]
    fn a_mount_counts_the_bytes_read_of_a_file_that_grew() {
        let root = scratch("grew");
        put(&root, "ui/hud.json", "");
        let m = Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets };
        let grown = std::cell::Cell::new(false);
        let hud = root.join("ui/hud.json");
        // (Asked before each file is read: the file grows after its listing, before its read.)
        let stop = || {
            if !grown.replace(true) {
                std::fs::write(&hud, "{\"grown\": true}").unwrap();
            }
            false
        };
        let read = read_mounts(&[m], Limits::STORE, None, &stop);
        assert_eq!(read.bytes_read[0], "{\"grown\": true}".len() as u64);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **Displacement never takes a file an agent has claimed** (review 5 of the catalogue lane,
    /// finding 5): with the last note claimed (and a claim on a folder of two more), a module
    /// mounted into a share full of notes displaces the next lowest notes instead; the claimed
    /// ones stay in the store.
    #[test]
    fn displacement_never_takes_a_claimed_file() {
        let m = scratch("displace-claimed-module");
        put(&m, "Cargo.toml", "x");
        for i in 0..3 {
            put(&m, &format!("src/m{i:02}.rs"), "x");
        }
        let recipe = || ProjectFile::new(FileKind::Recipe, Arc::from("{}"), 1, Arc::from("t"));
        let (dir, mounts) = project_folder("displace-claimed");
        put(&dir, "game.json", "{}");
        for i in 0..300 {
            put(&dir, &format!("notes/n{i:03}.md"), "x");
        }
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts);
        for i in 0..MAX_FILES - 301 {
            store.insert(format!("assets/models/r{i:05}.json"), recipe());
        }
        disk.claimed = vec!["notes/n299.md".to_owned(), "notes/n297.md".to_owned()];
        let found = disk.mount(Mount { name: "modules/ambulo".into(), root: m.clone(), kind: MountKind::Module }, &store);
        assert_eq!(found.len(), 4);
        let imp = disk.import(&store, |_| 0, found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect());
        apply(&mut disk, &mut store, imp);
        assert_eq!(store.keys().filter(|p| p.starts_with("modules/ambulo/")).count(), 4);
        for kept in ["notes/n299.md", "notes/n297.md"] {
            assert!(store.contains_key(kept), "{kept} is claimed and stays");
        }
        let gone: Vec<&str> = ["notes/n298.md", "notes/n296.md", "notes/n295.md", "notes/n294.md"].into();
        assert!(gone.iter().all(|p| !store.contains_key(*p)), "the next lowest notes go: {:?}", store.keys().filter(|p| p.starts_with("notes/n29")).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&m);
    }

    /// **Among a project's own files, the higher rank wins a full share** (the lead, after the
    /// fifth builder): 300 notes take the share and more, recipes fill the rest of the store,
    /// and a module mounted afterwards (as `project_mount` does, after a start) is read whole:
    /// each of its files takes the place of the last note by path, the notes it displaced leave
    /// the store and stay on disk, and they are counted as left out for room, which the
    /// orientation says. In a smaller store, a module with more files than there are notes
    /// displaces every note and never the game file: the rest of it is refused.
    #[test]
    fn a_module_mounted_into_a_share_full_of_notes_displaces_the_last_notes() {
        let module = |name: &str, n: usize| {
            let dir = scratch(name);
            put(&dir, "Cargo.toml", "x");
            for i in 0..n - 1 {
                put(&dir, &format!("src/m{i:02}.rs"), "x");
            }
            dir
        };
        let recipe = || ProjectFile::new(FileKind::Recipe, Arc::from("{}"), 1, Arc::from("t"));
        let (dir, mounts) = project_folder("displace-notes");
        put(&dir, "game.json", "{}");
        for i in 0..300 {
            put(&dir, &format!("notes/n{i:03}.md"), "x");
        }
        let mut disk = Disk::default();
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts);
        assert_eq!(store.len(), 301);
        for i in 0..MAX_FILES - 301 {
            store.insert(format!("assets/models/r{i:05}.json"), recipe());
        }
        assert!(Room::of(&store).take(&store, "notes/one_more.md", FileKind::Note, 1, 0).is_err(), "the store is full");
        let m = module("displace-module", 4);
        let found = disk.mount(Mount { name: "modules/ambulo".into(), root: m.clone(), kind: MountKind::Module }, &store);
        assert_eq!(found.len(), 4, "the module's files are read: {:?}", found.iter().map(|f| &f.0).collect::<Vec<_>>());
        let imp = disk.import(&store, |_| 0, found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect());
        apply(&mut disk, &mut store, imp);
        assert_eq!(store.len(), MAX_FILES);
        assert!(store.keys().filter(|p| p.starts_with("modules/ambulo/")).count() == 4 && store.contains_key(GAME_FILE), "{:?}", store.keys().filter(|p| !p.starts_with("assets/")).collect::<Vec<_>>());
        let gone: Vec<String> = (296..300).map(|i| format!("notes/n{i:03}.md")).collect();
        assert!(gone.iter().all(|p| !store.contains_key(p) && dir.join(p).is_file() && disk.stamp_of(p).is_none()), "the last four notes leave the store and stay on disk");
        assert_eq!(disk.unlisted_tally().get(&("notes", Unmirrored::PastLimit)).copied(), Some(4));
        let mut f = crate::orient::Facts::of_files(true, store.iter().map(|(p, f)| (p.as_str(), f.kind)));
        f.unlisted = disk.unlisted_tally();
        let t = crate::orient::text(&f, "");
        assert!(t.contains("Notes: 296 notes in notes/; 4 more on disk are not in the store (the store is full)"), "{t}");
        // (The watcher does not bring them back: they are counted, not sent again.)
        watch_and_import(&mut disk, &mut store);
        assert!(gone.iter().all(|p| !store.contains_key(p)) && store.keys().filter(|p| p.starts_with("modules/ambulo/")).count() == 4);
        // A module larger than the notes: every note displaced, the game file never.
        let (small_dir, mounts) = project_folder("displace-game");
        put(&small_dir, "game.json", "{}");
        for i in 0..3 {
            put(&small_dir, &format!("notes/n{i}.md"), "x");
        }
        let mut disk = Disk::default();
        disk.limits = Limits { files: 12, bytes: MAX_STORE_BYTES, kept_files: 4, kept_bytes: 1 << 20 };
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts);
        for i in 0..8 {
            store.insert(format!("assets/models/r{i}.json"), recipe());
        }
        let big = module("displace-big", 5);
        let found = disk.mount(Mount { name: "modules/big".into(), root: big.clone(), kind: MountKind::Module }, &store);
        assert_eq!(found.len(), 3, "three places to take, from the three notes");
        let imp = disk.import(&store, |_| 0, found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect());
        apply(&mut disk, &mut store, imp);
        assert!(store.contains_key(GAME_FILE) && !store.keys().any(|p| p.starts_with("notes/")) && store.len() == 12, "{:?}", store.keys().collect::<Vec<_>>());
        assert_eq!(disk.unlisted_tally().get(&("notes", Unmirrored::PastLimit)).copied(), Some(3));
        assert_eq!(disk.unlisted_tally().get(&("module files", Unmirrored::PastLimit)).copied(), Some(2), "{:?}", disk.unlisted_tally());
        for d in [dir, m, small_dir, big] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// **A rename at the limit keeps the new name** (review 4, finding 5 S3): in a store at its
    /// limit, a note renamed on disk is one batch of a removal and a change; the removal gives
    /// its room back first, so the new name is in the store and the old one is gone.
    #[test]
    fn a_rename_at_the_limit_keeps_the_new_name() {
        let (dir, mounts) = project_folder("rename-limit");
        put(&dir, "game.json", "{}");
        for i in 0..7 {
            put(&dir, &format!("notes/n{i}.md"), "x");
        }
        let mut disk = Disk::default();
        disk.limits = Limits { files: 8, bytes: MAX_STORE_BYTES, kept_files: 4, kept_bytes: 1 << 20 };
        disk.watch_by_hand();
        let mut store = start(&mut disk, mounts);
        assert_eq!(store.len(), 8, "at the limit");
        std::fs::rename(dir.join("notes/n3.md"), dir.join("notes/renamed.md")).unwrap();
        watch_and_import(&mut disk, &mut store);
        assert!(store.contains_key("notes/renamed.md") && !store.contains_key("notes/n3.md"), "{:?}", store.keys().collect::<Vec<_>>());
        assert!(disk.unlisted_tally().is_empty(), "{:?}", disk.unlisted_tally());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Follow-up #3 (ROADMAP.md:890) & #4 (ROADMAP.md:903): two same-size overwrites within one
    /// OS clock tick (identical length and identical mtime while `< 2 s` fresh) are detected
    /// immediately by both the watcher (`watch_now`) and the split `refresh_plan` / `execute` /
    /// `refresh_apply` pipeline — with zero `thread::sleep`, and zero disk I/O during
    /// `refresh_plan` and `refresh_apply`.
    #[test]
    fn same_tick_same_size_overwrite_detected_by_watcher_and_refresh() {
        let root = scratch("same_tick_same_size");
        let file = root.join("ui/hud.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let v1 = r#"{"title":"aaaa"}"#;
        let v2 = r#"{"title":"bbbb"}"#;
        let v3 = r#"{"title":"cccc"}"#;
        assert_eq!(v1.len(), v2.len());
        assert_eq!(v2.len(), v3.len());
        std::fs::write(&file, v1).unwrap();
        let fixed_mtime = std::fs::symlink_metadata(&file).unwrap().modified().unwrap();

        let mut disk = Disk::default();
        disk.watch_by_hand();
        let found = disk.mount(Mount { name: ASSETS.into(), root: root.clone(), kind: MountKind::Assets }, &BTreeMap::new());
        let mut store = BTreeMap::new();
        let imp = disk.import(&store, |_| 0, found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect());
        apply(&mut disk, &mut store, imp);
        let path = "assets/ui/hud.json";
        assert_eq!(&*store[path].text, v1);

        // 1. Overwrite with identical byte length and exact same mtime -> watcher detects it immediately.
        std::fs::write(&file, v2).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(fixed_mtime).unwrap();
        disk.watch_now();
        let evs = disk.drain();
        assert_eq!(evs.len(), 1, "watcher must detect same-tick same-size overwrite immediately");
        match &evs[0] {
            Event::Changed { text, .. } => assert_eq!(&**text, v2),
            other => panic!("expected Changed, got {other:?}"),
        }
        let imp = disk.import(&store, |p| store.get(p).map_or(0, |f| f.version), evs);
        apply(&mut disk, &mut store, imp);
        assert_eq!(&*store[path].text, v2);

        // Unchanged fresh file emits zero spurious watcher events.
        disk.watch_now();
        assert!(disk.drain().is_empty(), "unchanged fresh file must not emit spurious events");

        // 2. Overwrite again with identical byte length and exact same mtime -> split refresh detects it,
        //    with ZERO disk I/O in `refresh_plan` and `refresh_apply` (all I/O happens in `execute`).
        std::fs::write(&file, v3).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(fixed_mtime).unwrap();
        let io_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits = Arc::clone(&io_hits);
        let _watch = watch_disk_io(&root, move |_| {
            hits.fetch_add(1, Ordering::Relaxed);
        });
        let plan = disk.refresh_plan(&[path]);
        assert_eq!(io_hits.load(Ordering::Relaxed), 0, "refresh_plan must perform zero disk I/O");
        let done = plan.execute();
        assert!(io_hits.load(Ordering::Relaxed) > 0, "RefreshPlan::execute performs the disk I/O");
        assert!(done.has_changes(), "RefreshPlan::execute must detect same-tick same-size overwrite");
        io_hits.store(0, Ordering::Relaxed);
        let events = disk.refresh_apply(done);
        assert_eq!(io_hits.load(Ordering::Relaxed), 0, "refresh_apply must perform zero disk I/O");
        assert_eq!(events.len(), 1);
        match &events[0] {
            Event::Changed { text, .. } => assert_eq!(&**text, v3),
            other => panic!("expected Changed, got {other:?}"),
        }
        let imp = disk.import_with(&store, |p| store.get(p).map_or(0, |f| f.version), events, false);
        apply(&mut disk, &mut store, imp);
        assert_eq!(&*store[path].text, v3);

        // 3. Stale `RefreshDone` is ignored if the stamp moved between `refresh_plan` and `refresh_apply`.
        let stale_plan = disk.refresh_plan(&[path]);
        std::fs::write(&file, v1).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(fixed_mtime).unwrap();
        let stale_done = stale_plan.execute();
        // Simulate another commit advancing the stored stamp before `refresh_apply` runs.
        disk.stamp(path, Stamp { len: v2.len() as u64, mtime: Some(fixed_mtime), hash: text_hash(v2) });
        assert!(disk.refresh_apply(stale_done).is_empty(), "stale RefreshDone must be ignored when stamp moved");

        // 4. Once mtime is >= 2 s old and unchanged, fast (len, mtime) skips content reads.
        struct ResetNow;
        impl Drop for ResetNow {
            fn drop(&mut self) {
                NOW.set(None);
            }
        }
        let _reset = ResetNow;
        disk.stamp(path, Stamp { len: v1.len() as u64, mtime: Some(fixed_mtime), hash: text_hash(v1) });
        NOW.set(Some(fixed_mtime + Duration::from_secs(10)));
        let settled_done = disk.refresh_plan(&[path]).execute();
        assert!(!settled_done.has_changes(), "settled unchanged file needs no import");
        disk.watch_now();
        assert!(disk.drain().is_empty(), "settled unchanged file emits no watcher event");
        let _ = std::fs::remove_dir_all(&root);
    }
}
