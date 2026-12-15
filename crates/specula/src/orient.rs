//! **Where everything is**, told to an agent without being asked (docs/design/ORIENTATION.md).
//!
//! One function, [`text`], makes the orientation from the engine's state ([`Facts`]): where the
//! tools are, where the shape library is and what it holds, whether a project is open and how
//! many files of each kind it holds, its notes, and what to read first. Every place that shows
//! it calls that function: the MCP handshake's `instructions`, `agent_hello`'s answer, the tool
//! catalogue's first answer, the shell's `specula list`, `tools`, `open` and `new`, and the
//! pointing lines of a new project's notes ([`library_line`], [`catalog_line`]).
//!
//! **The engine's words only.** An agent takes this text as the engine speaking, so nothing a
//! project controls is in it as words: not its folder's name, not a file's or a folder's name,
//! not a module's name, not a line of any file. A project is "open" or not, with its counts by
//! kind; the engine's own fixed paths (`notes/brief.md`, `game.json`) are named because the
//! engine fixes them. A project's names and words are given only by `project_catalog`, under
//! fields that say they are the project's (docs/design/SECURITY.md, "A project's words").
//!
//! **Bounded and cheap.** It is at most [`MAX_BYTES`] bytes whatever the project holds. The
//! facts are a dozen counts: made once when the store's files move ([`Facts::of_files`], on the
//! engine thread, a walk of the store's entries in memory), kept as one shared, immutable
//! snapshot with a version number ([`Shared`]); a session remembers only the version it was last
//! told. No call's work grows with the project's files or with the number of sessions.
//!
//! **Told once when it changes.** The next answer to a session whose version is behind carries
//! one line saying what changed and the one call that shows it ([`Shared::annotate`]), within the
//! answer's ceiling, and no more until it changes again.

use crate::project::FileKind;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The orientation's ceiling, in bytes.
pub const MAX_BYTES: usize = 1536;
/// The most characters of the line that says what changed.
pub const MAX_CHANGE: usize = 300;
/// The most sessions whose last told version is kept (the protocol keeps fewer sessions open).
pub const MAX_SESSIONS: usize = 1024;
/// The most snapshots kept to say what changed since a session's version (an older version is
/// told that things changed, and where to look, without the counts).
pub const RECENT: usize = 16;
/// The first words of the orientation: how a shell finds it in the handshake's instructions.
pub const HEADER: &str = "Where things are (the engine says this again, once, when it changes):";
/// The key an answer carries the line that says what changed under.
pub const CHANGED_KEY: &str = "orientation_changed";
/// The folder of a project's own effects, below the assets root (as the store keeps it).
pub const EFFECTS: &str = "assets/effects/";

/// What a project file is called in the orientation and the project's catalogue, or `None` for
/// files that are not a project's assets (notes and the game file are told on lines of their
/// own; module sources and data by their module; taste and style state are private).
///
/// A file in the project's effect folder ([`EFFECTS`]) is an effect whatever kind the store
/// gives it; any other kind without a label here is not listed.
pub fn kind_label(path: &str, k: FileKind) -> Option<&'static str> {
    if matches!(k, FileKind::Taste | FileKind::StyleData | FileKind::StyleNotes | FileKind::Note | FileKind::Game | FileKind::Rust) {
        return None;
    }
    if path.starts_with(EFFECTS) {
        return Some("effects");
    }
    Some(match k {
        FileKind::Recipe => "recipes",
        FileKind::Glb | FileKind::Gltf => "models",
        FileKind::Png => "images",
        FileKind::Sound | FileKind::Wav | FileKind::Ogg | FileKind::VoicePack => "sounds",
        FileKind::Music | FileKind::MusicSet => "music",
        FileKind::UiScreen | FileKind::UiTheme => "interface",
        FileKind::Strings => "strings",
        FileKind::Timeline => "timelines",
        FileKind::AnimSet => "animations",
        FileKind::Shader => "shaders",
        FileKind::Style | FileKind::StyleRules => "styles",
        FileKind::Story | FileKind::Reputation | FileKind::Rpg => "stories",
        // (A module, a game's rule set, is listed once, by its Cargo.toml: its sources and data
        // are its parts.)
        FileKind::Cargo => "modules",
        // (A module's data and any kind added later: no label until it is given one here.)
        _ => return None,
    })
}

/// The labels in the order the orientation and the catalogue give them.
pub const LABELS: [&str; 14] = ["recipes", "models", "images", "sounds", "music", "interface", "strings", "timelines", "animations", "effects", "shaders", "styles", "stories", "modules"];

/// The label of a file the store does not hold (`project::Unmirrored`), in the counts of what is
/// left out: [`kind_label`], and for the kinds told on lines of their own or by their module,
/// a label of the counts alone (the game file, the notes, the approved style folder, a
/// module's sources and data), so that every kind left out is counted. Taste state is not
/// (its own pool, private).
pub fn left_out_label(path: &str, k: FileKind) -> Option<&'static str> {
    kind_label(path, k).or(match k {
        FileKind::Game => Some("game file"),
        FileKind::Note => Some("notes"),
        FileKind::StyleData | FileKind::StyleNotes => Some("style folder"),
        FileKind::Rust | FileKind::Json => Some("module files"),
        _ => None,
    })
}

/// The labels of what is left out, in the order they are said: [`LABELS`], then the rest of
/// [`left_out_label`]'s.
pub const LEFT_OUT_LABELS: [&str; 18] = [
    "recipes", "models", "images", "sounds", "music", "interface", "strings", "timelines", "animations", "effects", "shaders", "styles", "stories", "modules", "game file", "notes", "style folder", "module files",
];

/// A listed file's folder and name: a module's `Cargo.toml` is named by its module's folder
/// and listed in the folder above it; any other file by its stem, in its own folder.
pub fn entry_name(path: &str, kind: FileKind) -> (&str, &str) {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    if kind == FileKind::Cargo {
        return dir.rsplit_once('/').unwrap_or(("", dir));
    }
    (dir, file.rsplit_once('.').map_or(file, |(s, _)| s))
}

/// What the orientation is made from: counts and the engine's own facts, no names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// A project is open (its root folder is mounted).
    pub project: bool,
    /// How many files of each label.
    pub assets: BTreeMap<&'static str, usize>,
    /// The project's notes: how many, and whether `notes/brief.md` and `notes/how.md` are there.
    pub notes: usize,
    pub brief: bool,
    pub how: bool,
    /// `game.json` is at the project's root.
    pub game: bool,
    /// Files of a listed kind found on disk that the store does not hold, by label and why
    /// (counts only: `project::Unmirrored`).
    pub unlisted: crate::project::Tally,
    /// A walk of the disk stopped at its entry budget: there may be more than counted.
    pub cut_short: bool,
    /// The project's own folders that held more entries than are looked at, by the label of what
    /// they hold (`project::Scanned::capped`): there may be more of those than counted.
    pub capped: std::collections::BTreeSet<&'static str>,
}

#[cfg(test)]
thread_local! {
    /// Store entries [`Facts::of_files`] looked at on this thread (the tests count work).
    pub(crate) static VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Facts {
    /// The facts of a store's files, `(path, kind)` of each; `project`: a project is open.
    /// Reads no text and no disk.
    pub fn of_files<'a>(project: bool, files: impl IntoIterator<Item = (&'a str, FileKind)>) -> Facts {
        let mut f = Facts { project, ..Facts::default() };
        for (path, kind) in files {
            #[cfg(test)]
            VISITED.with(|v| v.set(v.get() + 1));
            f.count_file(path, kind, true);
        }
        f
    }

    /// The counts with one file of the store more (`add`) or less: what [`Facts::of_files`]
    /// counts, one file at a time (the store's mirror keeps them so: `catalog::mirror`).
    pub fn count_file(&mut self, path: &str, kind: FileKind, add: bool) {
        match kind {
            FileKind::Note => {
                if add {
                    self.notes += 1;
                } else {
                    self.notes = self.notes.saturating_sub(1);
                }
                if path == "notes/brief.md" {
                    self.brief = add;
                }
                if path == "notes/how.md" {
                    self.how = add;
                }
            }
            FileKind::Game => {
                if path == crate::project::GAME_FILE {
                    self.game = add;
                }
            }
            k => {
                if let Some(label) = kind_label(path, k) {
                    let n = self.assets.entry(label).or_default();
                    if add {
                        *n += 1;
                    } else {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            self.assets.remove(label);
                        }
                    }
                }
            }
        }
    }

    /// The facts of a project folder as the engine would mirror it (its `assets` folder and its
    /// own folder's game file and notes), from a listing of the disk (`project::scan`): for a
    /// shell's command that has no engine to ask (`specula new`). Reads no file's text; writes
    /// nothing. As the engine mirrors a mount ([`crate::project::Disk::mount_all`]), files are
    /// taken in its order (the project's own kinds first, then by path) while the store has
    /// room for their sizes as the directory gives them, and the rest are counted as past its
    /// limits or too large; what the walk could not mirror is counted too. (A file that is not
    /// UTF-8 is counted as the store's here: no text is read.)
    pub fn of_folder(folder: &std::path::Path) -> Facts {
        use crate::project::{rank, scan, Mount, MountKind, Room, Unmirrored};
        let assets_mount = Mount { name: crate::project::ASSETS.into(), root: folder.join(crate::project::ASSETS), kind: MountKind::Assets };
        let assets = scan(&assets_mount);
        let root = scan(&Mount { name: crate::project::ROOT_MOUNT.into(), root: folder.to_path_buf(), kind: MountKind::Root });
        let mut files: Vec<(String, FileKind, crate::project::Meta)> = assets.files.into_iter().map(|(p, k, m)| (format!("{}/{p}", crate::project::ASSETS), k, m)).collect();
        files.extend(root.files);
        files.sort_by(|a, b| (rank(a.1), &a.0).cmp(&(rank(b.1), &b.0)));
        let mut f = Facts { project: true, cut_short: assets.truncated || root.truncated, capped: assets.capped.iter().chain(&root.capped).copied().collect(), ..Facts::default() };
        let none = std::collections::BTreeMap::new();
        let mut room = Room::of(&none);
        for (p, k, (len, _)) in &files {
            let (text, blob) = if k.is_binary() { (0, *len) } else { (*len as usize, 0) };
            match room.take(&none, p, *k, text, blob) {
                Ok(()) => f.count_file(p, *k, true),
                Err(e) => {
                    if let Some(label) = left_out_label(p, *k) {
                        let why = if e.code == "too_large" { Unmirrored::TooLarge } else { Unmirrored::PastLimit };
                        *f.unlisted.entry((label, why)).or_default() += 1;
                    }
                }
            }
        }
        for (k, n) in assets.unlisted.into_iter().chain(root.unlisted) {
            *f.unlisted.entry(k).or_default() += n;
        }
        f
    }

    /// Files of a listed kind not in the store, of all kinds and reasons.
    pub fn unlisted_total(&self) -> usize {
        self.unlisted.values().sum()
    }

    /// How many files of one label ([`left_out_label`]) are not in the store, for any reason.
    pub fn left_out(&self, label: &str) -> usize {
        self.unlisted.iter().filter(|((l, _), _)| *l == label).map(|(_, n)| n).sum()
    }

    /// How many files of one label.
    pub fn count(&self, label: &str) -> usize {
        self.assets.get(label).copied().unwrap_or(0)
    }
}

/// The built-in libraries' line (also the pointing line of a new project's notes).
pub fn library_line() -> String {
    let count = |k: specula_formae::Kind| specula_formae::forms().iter().filter(|f| f.kind == k).count();
    format!(
        "Libraries: {} plane figures, {} curves, {} solids and the measured human figure (specula call formae_list '{{}}'; formae_get NAME); {} sample assets across {} plans (exemplar_list, exemplar_get, exemplar_take).",
        count(specula_formae::Kind::Plane),
        count(specula_formae::Kind::Curve),
        count(specula_formae::Kind::Solid),
        specula_exemplaria::library::ENTRIES.len(),
        specula_exemplaria::plans::PLANS.len()
    )
}

/// The project catalogue's line (also the pointing line of a new project's brief).
pub fn catalog_line() -> String {
    "What is here to reuse: `specula call project_catalog '{}'`.".to_owned()
}

/// The tools' line.
fn tools_line() -> String {
    format!(
        "Tools: your list may show only {}; tools_catalog lists every tool by family, tools_activate adds them (from a shell: specula tools).",
        crate::toolscope::CORE.join(", ")
    )
}

fn kits_line(named: bool) -> String {
    if named {
        format!("Tools by job: tools_catalog {{kit: NAME}} gives a job's few tools in order, NAME one of {}.", crate::toolkits::kit_names())
    } else {
        format!("Tools by job: tools_catalog {{kits: true}} lists the {} kits.", crate::toolkits::KITS.len())
    }
}

/// The assets line: each kind's count.
fn assets_line(f: &Facts) -> Option<String> {
    let parts: Vec<String> = LABELS.iter().filter_map(|label| f.assets.get(label).map(|n| format!("{n} {label}"))).collect();
    if parts.is_empty() {
        return None;
    }
    let whose = if f.project { "Its assets" } else { "Assets open (no project)" };
    Some(format!("{whose}: {}; project_catalog lists them by folder and name, each with one line of what it is and the snippet that reuses it.", parts.join(", ")))
}

/// The files of a listed kind the store does not hold: how many of each kind, then why, all on
/// one line (a few words a reason, each counted once), in the engine's own words with numbers
/// only. The notes and the game file have lines of their own as well.
fn unlisted_line(f: &Facts) -> Option<String> {
    use crate::project::Unmirrored;
    if f.unlisted.is_empty() && !f.cut_short && f.capped.is_empty() {
        return None;
    }
    let mut by_label: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_why: BTreeMap<&str, usize> = BTreeMap::new();
    for ((label, why), n) in &f.unlisted {
        *by_label.entry(label).or_default() += n;
        let said = match why {
            Unmirrored::PastLimit => "past its limits",
            Unmirrored::NameNotText | Unmirrored::NameNotAllowed | Unmirrored::NameTooLong => "a name it cannot hold",
            Unmirrored::TooDeep => "too deep",
            Unmirrored::Unreadable => "not UTF-8 text",
            Unmirrored::TooLarge => "too large",
        };
        *by_why.entry(said).or_default() += n;
    }
    let kinds: Vec<String> = LEFT_OUT_LABELS.iter().filter_map(|l| by_label.get(l).map(|n| format!("{n} {l}"))).collect();
    let whys: Vec<String> = by_why.iter().map(|(w, n)| format!("{n} {w}")).collect();
    // (What was not looked at is said, never "none": only what the engine saw is counted.)
    let mut line = if kinds.is_empty() { "Not in the store: none of the files seen".to_owned() } else { format!("Not in the store: {} ({})", kinds.join(", "), whys.join(", ")) };
    if f.cut_short {
        line.push_str(&format!("; a walk of the disk stopped at {} entries, so there may be more", crate::project::SCAN_ENTRIES));
    }
    if let Some(folders) = capped_folders(f) {
        line.push_str(&format!("; {folders} held more than {} entries, the rest not looked at", crate::project::OWN_FOLDER_ENTRIES));
    }
    line.push_str("; project_catalog {} says each kind and why.");
    Some(line)
}

/// The folders of the project's own files that held more entries than are looked at, by their
/// fixed places (`notes/`, `assets/ui/`, ...): `None` when none did.
fn capped_folders(f: &Facts) -> Option<String> {
    let places: Vec<&str> = f
        .capped
        .iter()
        .map(|l| match *l {
            "notes" => "notes/",
            "interface" => "assets/ui/",
            "strings" => "assets/strings/",
            "style folder" => "assets/style/",
            _ => "a module's folder",
        })
        .collect();
    (!places.is_empty()).then(|| places.join(", "))
}

/// Why the files of one label ([`left_out_label`]) are not in the store, in words, for the
/// lines of the project's own kinds (the game file, the notes): each reason the tally holds,
/// with its count when there are several. A file of the project's own kinds takes any place
/// free, so one left out for room means the store is full.
fn reasons(f: &Facts, label: &str) -> String {
    use crate::project::Unmirrored;
    // (A few words a reason; reasons said alike are counted once, together.)
    let mut whys: Vec<(&str, usize)> = Vec::new();
    for ((_, w), n) in f.unlisted.iter().filter(|((l, _), _)| *l == label) {
        let said = match w {
            Unmirrored::PastLimit => "the store is full",
            Unmirrored::TooLarge => "too large: over 1 MiB",
            Unmirrored::Unreadable => "not UTF-8 text",
            Unmirrored::TooDeep => "too deep",
            Unmirrored::NameNotText | Unmirrored::NameNotAllowed | Unmirrored::NameTooLong => "a name it cannot hold",
        };
        match whys.iter_mut().find(|(s, _)| *s == said) {
            Some((_, m)) => *m += n,
            None => whys.push((said, *n)),
        }
    }
    let several = whys.len() > 1;
    whys.iter().map(|(said, n)| if several { format!("{n} {said}") } else { (*said).to_owned() }).collect::<Vec<_>>().join("; ")
}

/// What brings a file of `label` left out into the store: room (a deletion), or a mend on disk.
fn until(f: &Facts, label: &str) -> &'static str {
    let for_room = f.unlisted.iter().any(|((l, w), _)| *l == label && *w == crate::project::Unmirrored::PastLimit);
    let other = f.unlisted.iter().any(|((l, w), _)| *l == label && *w != crate::project::Unmirrored::PastLimit);
    match (for_room, other) {
        (true, false) => "until the store has room",
        (false, _) => "until they are mended on disk",
        (true, true) => "until the store has room or they are mended on disk",
    }
}

/// The orientation of `f`, at most [`MAX_BYTES`] bytes, one fact a line, **what an agent needs
/// most first**: where to begin reading, the game file and the notes come before any line of
/// counts or tools, so that a cut, were one ever needed, takes the least needed lines from the
/// end, whole. `said`: the project's brief and how-to, given beside it: the shape library's
/// line, which a new project's brief carries word for word ([`library_line`]), is left out when
/// `said` holds it whole; no other line is ever left out for what `said` holds (the project's
/// words never take an engine line away).
pub fn text(f: &Facts, said: &str) -> String {
    for kits in [true, false] {
        let (first, rest) = lines(f, said, kits);
        let t = first.iter().chain(&rest).cloned().collect::<Vec<_>>().join("\n");
        if t.len() <= MAX_BYTES {
            return t;
        }
    }
    // (Only with every reason of every kind left out and every own folder past its cap: the
    // last lines go, whole, never the first ones.)
    let (first, rest) = lines(f, said, false);
    fit(&first, rest)
}

/// `first` and as many of `rest` as fit [`MAX_BYTES`], the last ones left out whole; whatever
/// was left out is said in a last line kept within the ceiling (review 5 of the catalogue lane:
/// a cut said nothing).
fn fit(first: &[String], mut rest: Vec<String>) -> String {
    let mut cut = 0usize;
    loop {
        let mut all: Vec<&str> = first.iter().chain(&rest).map(String::as_str).collect();
        let said = cut_line(cut);
        if cut > 0 {
            all.push(&said);
        }
        let t = all.join("
");
        if t.len() <= MAX_BYTES {
            return t;
        }
        if rest.pop().is_none() {
            // (Unreachable by construction: the first lines are a few hundred bytes. Cut at a
            // character, never past the ceiling.)
            let mut end = MAX_BYTES;
            while !t.is_char_boundary(end) {
                end -= 1;
            }
            return t[..end].to_owned();
        }
        cut += 1;
    }
}

/// The orientation's last line when it was cut at its ceiling: how many lines were left out.
fn cut_line(n: usize) -> String {
    format!("({n} more line{} left out at the orientation's ceiling of {MAX_BYTES} bytes: project_catalog and project_list say the rest)", if n == 1 { "" } else { "s" })
}

/// The lines of the orientation: those an agent most needs (the header, the project, where to
/// begin reading, the game file, the notes), then the rest in the order they may be left out
/// from the end (what is not in the store, the assets, the tools, the kits, the shape library).
fn lines(f: &Facts, said: &str, kits: bool) -> (Vec<String>, Vec<String>) {
    let library = library_line();
    // (The one line the engine leaves out of what it says beside the brief, by what it is, not
    // by comparing every line with the project's text: the brief's copy is word for word.)
    let library = (!said.contains(library.as_str())).then_some(library);
    let mut first: Vec<String> = vec![HEADER.to_owned()];
    first.push(if f.project {
        // (Said the same by an engine that has it open and by `specula new` before one does;
        // never its folder's name: that is the project's word, not the engine's.)
        "Project: one is open; this engine serves it.".to_owned()
    } else {
        "No project is open: specula new NAME makes one that builds and plays; specula open NAME opens one; this engine then serves it.".to_owned()
    });
    if f.project {
        first.push(if f.brief || f.how {
            "Read first: notes/brief.md, then notes/how.md (it names the rest).".to_owned()
        } else {
            "Read first: project_catalog {} (what is here), exemplar_list {} (sample assets) and formae_list {} (named shapes).".to_owned()
        });
        // (A kind on disk and left out of the store is said so, never "none": its count is in
        // the line of what is not in the store.)
        // (The game file is asked of the disk by its name and the notes folder listed by itself,
        // before any walk: a walk cut short never hides them. Only the notes folder's own cap
        // can, and then the line says how much was looked at.)
        let (notes_out, game_out) = (f.left_out("notes"), f.left_out("game file"));
        first.push(if f.game {
            "Game file: game.json; its rules are the modules it names (game_state shows how a run stands; specula run . plays it with no window).".to_owned()
        } else if game_out > 0 {
            format!("Game file: game.json is on disk and not in the store ({}): the engine does not run it {}.", reasons(f, "game file"), if until(f, "game file") == "until the store has room" { "until the store has room" } else { "until it is mended on disk" })
        } else {
            "Game file: none (game.json at the project's root makes it a game the engine runs: notes/how.md of a new project says how).".to_owned()
        });
        let notes_capped = f.capped.contains("notes");
        let more_unseen = if notes_capped { format!("; notes/ holds more than {} entries and the rest were not looked at, so there may be more", crate::project::OWN_FOLDER_ENTRIES) } else { String::new() };
        first.push(match (f.notes, f.brief, f.how) {
            (0, ..) if notes_out > 0 => format!("Notes: {notes_out} on disk are not in the store ({}); the memory_* tools do not reach them {}{more_unseen}.", reasons(f, "notes"), until(f, "notes")),
            (0, ..) if notes_capped => format!("Notes: none among the first {} entries of notes/; it holds more, which were not looked at.", crate::project::OWN_FOLDER_ENTRIES),
            (0, ..) => "Notes: none yet (nothing is written into a project unasked); memory_note {kind: \"brief\", title, text} keeps what the game is, for every agent after you.".to_owned(),
            (n, brief, how) => {
                let named: Vec<&str> = [(brief, "notes/brief.md"), (how, "notes/how.md")].into_iter().filter(|(h, _)| *h).map(|(_, p)| p).collect();
                let rest = n - named.len();
                let named = if named.is_empty() { format!("{n} notes") } else { format!("{}{}", named.join(" and "), if rest > 0 { format!(" and {rest} more") } else { String::new() }) };
                if notes_out > 0 {
                    format!("Notes: {named} in notes/; {notes_out} more on disk are not in the store ({}){more_unseen} (agent_hello gives the brief and the how-to; memory_list lists those it holds).", reasons(f, "notes"))
                } else {
                    format!("Notes: {named} in notes/{more_unseen} (agent_hello gives the brief and the how-to; memory_list lists them all).")
                }
            }
        });
    } else {
        first.push("Read first: tools_catalog {kits: true} (the tools by job), then the libraries below.".to_owned());
    }
    let mut rest: Vec<String> = Vec::new();
    rest.extend(unlisted_line(f));
    rest.extend(assets_line(f));
    rest.push(tools_line());
    rest.push(kits_line(kits));
    rest.extend(library);
    (first, rest)
}

/// The orientation at the start of a handshake's `instructions` (they begin with [`HEADER`]
/// and it ends at the first empty line), for a shell that read them.
pub fn from_instructions(instructions: &str) -> Option<&str> {
    instructions.starts_with(HEADER).then(|| instructions.split("\n\n").next().unwrap_or(instructions))
}

/// What a session is told when its version is older than every snapshot kept.
pub const CHANGED_LONG_AGO: &str = "the project's files changed: tools_catalog {} shows where everything is now.";

/// What changed from `old` to `new`, every kind that moved, and the calls that show them:
/// `None` when nothing did. Counts and the engine's own words only, within [`MAX_CHANGE`]
/// (past it, as many kinds as fit and how many more).
pub fn change(old: &Facts, new: &Facts) -> Option<String> {
    if old == new {
        return None;
    }
    if old.project != new.project {
        return Some(format!("{}: tools_catalog {{}} shows where everything is now.", if new.project { "a project is open" } else { "no project is open" }));
    }
    let mut what: Vec<String> = Vec::new();
    let mut calls: Vec<&str> = Vec::new();
    for label in LABELS {
        let (a, b) = (old.count(label), new.count(label));
        if a != b {
            what.push(format!("{label} {a} -> {b}"));
        }
    }
    let (ua, ub) = (old.unlisted_total(), new.unlisted_total());
    if ua != ub || old.cut_short != new.cut_short {
        what.push(format!("not in the store {ua} -> {ub}"));
    }
    if old.assets != new.assets || old.unlisted != new.unlisted || old.cut_short != new.cut_short {
        calls.push("project_catalog {} shows them");
    }
    if (old.notes, old.brief, old.how) != (new.notes, new.brief, new.how) {
        what.push(format!("notes {} -> {}", old.notes, new.notes));
        calls.push("memory_list {} shows them");
    }
    if old.game != new.game {
        what.push(if new.game { "the game file is there".to_owned() } else { "the game file is gone".to_owned() });
        calls.push("game_state {} shows how a run stands");
    }
    if what.is_empty() {
        // (The counts are equal and something else moved: the reasons files are not listed.)
        what.push("why files are not in the store".to_owned());
    }
    let tail = format!(": {}.", calls.join("; "));
    let mut line = format!("{}{tail}", what.join("; "));
    let mut shown = what.len();
    while line.len() > MAX_CHANGE && shown > 1 {
        shown -= 1;
        line = format!("{} and {} more kinds{tail}", what[..shown].join("; "), what.len() - shown);
    }
    if line.len() > MAX_CHANGE {
        line = format!("{} kinds changed{tail}", what.len());
    }
    Some(line)
}

/// One state of the facts, shared by every session that reads it, never changed.
#[derive(Debug)]
pub struct Snapshot {
    /// Moves by one each time the facts differ from the snapshot before.
    pub version: u64,
    pub facts: Facts,
    /// `text(&facts, "")`, made once.
    pub plain: String,
}

/// The store as the catalogue reads it, with the ticket of the refresh that made it.
struct Lent {
    order: u64,
    files: crate::catalog::mirror::Files,
}

struct Snaps {
    /// The ticket of the refresh that set the newest facts ([`Shared::ticket`]).
    order: u64,
    /// The last [`RECENT`] snapshots, oldest first; the last is now. Never empty.
    kept: VecDeque<Arc<Snapshot>>,
}

/// The facts now, and the version each session was last told: shared by the engine thread
/// (which sets the facts when the project's files change) and the protocol threads (which
/// tell). Every lock is held for a constant amount of work: a pointer cloned or pushed, a
/// comparison of a dozen counts, or a lookup in the map of at most [`MAX_SESSIONS`] sessions.
pub struct Shared {
    tickets: AtomicU64,
    snaps: Mutex<Snaps>,
    told: Mutex<BTreeMap<String, u64>>,
    /// The store's entries as of the newest refresh (one shared copy: `catalog::mirror`).
    lent: Mutex<Lent>,
    /// The start's mount of the project's folders is still reading or landing: until it has
    /// landed the store is not yet the project's ([`Shared::mounting`]).
    mounting: AtomicBool,
}

impl Default for Shared {
    fn default() -> Shared {
        let facts = Facts::default();
        let first = Arc::new(Snapshot { version: 0, plain: text(&facts, ""), facts });
        Shared {
            tickets: AtomicU64::new(0),
            snaps: Mutex::new(Snaps { order: 0, kept: VecDeque::from([first]) }),
            told: Mutex::new(BTreeMap::new()),
            lent: Mutex::new(Lent { order: 0, files: crate::catalog::mirror::Files::default() }),
            mounting: AtomicBool::new(false),
        }
    }
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    /// Whether the start's mount is still reading or landing (set on the engine thread, read by
    /// `agent_hello` on its caller's: review 6 of the catalogue lane, finding 8).
    pub fn mounting(&self) -> bool {
        self.mounting.load(Ordering::Acquire)
    }

    pub(crate) fn set_mounting(&self, on: bool) {
        self.mounting.store(on, Ordering::Release);
    }

    /// A refresh's place in line: taken (on the engine thread) before its facts are made, and
    /// given back with them to [`Shared::set`], so facts made later never lose to facts made
    /// earlier, wherever each was made.
    pub fn ticket(&self) -> u64 {
        self.tickets.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The facts as of now.
    pub fn now(&self) -> Arc<Snapshot> {
        Arc::clone(locked(&self.snaps).kept.back().expect("never empty"))
    }

    /// The facts made by the refresh holding `ticket`. Kept unless a later ticket's facts are
    /// already set; a new version only when they differ from the newest. Answers whether they
    /// were kept.
    pub fn set(&self, ticket: u64, facts: Facts) -> bool {
        let plain = text(&facts, "");
        let mut s = locked(&self.snaps);
        if ticket <= s.order {
            return false;
        }
        s.order = ticket;
        let back = s.kept.back().expect("never empty");
        if back.facts == facts {
            return true;
        }
        let version = back.version + 1;
        s.kept.push_back(Arc::new(Snapshot { version, facts, plain }));
        if s.kept.len() > RECENT {
            s.kept.pop_front();
        }
        true
    }

    /// [`Shared::set`] with the store's entries made by the same refresh: kept with the same
    /// rule (a later ticket's entries are never replaced by an earlier one's).
    pub fn set_with(&self, ticket: u64, facts: Facts, files: crate::catalog::mirror::Files) -> bool {
        {
            let mut lent = locked(&self.lent);
            if ticket > lent.order {
                *lent = Lent { order: ticket, files };
            }
        }
        self.set(ticket, facts)
    }

    /// The store's entries as of the newest refresh: one pointer, shared.
    pub fn files(&self) -> crate::catalog::mirror::Files {
        locked(&self.lent).files.clone()
    }

    /// The facts of a version still kept.
    fn kept(&self, version: u64) -> Option<Arc<Snapshot>> {
        locked(&self.snaps).kept.iter().find(|s| s.version == version).cloned()
    }

    fn remember(&self, session: &str, version: u64) {
        let mut told = locked(&self.told);
        if told.len() >= MAX_SESSIONS && !told.contains_key(session) {
            // (Sessions end through `forget`; this only bounds a map a client never closes.)
            told.pop_first();
        }
        told.insert(session.to_owned(), version);
    }

    /// The orientation now, told to `session` (so its next answers say only what changes
    /// after). `said`: what is given beside it ([`text`]).
    pub fn tell(&self, session: &str, said: &str) -> String {
        let now = self.now();
        self.remember(session, now.version);
        if said.is_empty() {
            now.plain.clone()
        } else {
            text(&now.facts, said)
        }
    }

    /// A session ended.
    pub fn forget(&self, session: &str) {
        locked(&self.told).remove(session);
    }

    /// How many sessions are remembered.
    pub fn sessions(&self) -> usize {
        locked(&self.told).len()
    }

    /// The line `session` is owed and the version it brings it to, if its version is behind
    /// (`None` for a session never told anything: its first contact gave it the orientation,
    /// or will).
    fn owed(&self, session: &str) -> Option<(String, u64)> {
        let was = *locked(&self.told).get(session)?;
        let now = self.now();
        if was == now.version {
            return None;
        }
        let line = match self.kept(was) {
            Some(old) => change(&old.facts, &now.facts)?,
            None => CHANGED_LONG_AGO.to_owned(),
        };
        Some((line, now.version))
    }

    /// `out` with the line `session` is owed under [`CHANGED_KEY`], when it is owed one and the
    /// answer is a JSON object that has room for it under `ceiling` bytes; the session is then
    /// told. Otherwise `out` as it is (and the line waits for an answer with room). The answer's
    /// own text is kept byte for byte (the line is written in before its closing brace, never by
    /// serialising the answer again, which would round an integer past 2^53).
    pub fn annotate(&self, session: &str, mut out: specula_protocol::ToolOutput, ceiling: usize) -> specula_protocol::ToolOutput {
        if out.is_error {
            return out;
        }
        let Some((line, version)) = self.owed(session) else { return out };
        let Some(i) = out.content.iter().position(|c| matches!(c, specula_protocol::Content::Text(_))) else { return out };
        let specula_protocol::Content::Text(t) = &out.content[i] else { return out };
        let Some(with) = with_line(t, &line) else { return out };
        let before = std::mem::replace(&mut out.content[i], specula_protocol::Content::Text(with));
        // (Within the answer's ceiling as the one choke point counts it, or not at all.)
        if crate::bounds::text_bytes(&out) > ceiling {
            out.content[i] = before;
            return out;
        }
        self.remember(session, version);
        out
    }
}

/// `answer` (a JSON object's text) with `"orientation_changed": line` as its last member, or
/// `None` when it is not one object or already has that member.
fn with_line(answer: &str, line: &str) -> Option<String> {
    let parsed = specula_core::Json::parse(answer).ok()?;
    if parsed.as_object().is_none() || parsed.get(CHANGED_KEY).is_some() {
        return None;
    }
    let body = answer.trim_end();
    let body = body.strip_suffix('}')?;
    let empty = body.trim().strip_prefix('{').is_some_and(|rest| rest.trim().is_empty());
    let member = format!("{}:{}", specula_core::Json::from(CHANGED_KEY), specula_core::Json::from(line));
    Some(format!("{body}{}{member}}}", if empty { "" } else { "," }))
}

/// The orientation `agent_hello` answers with beside the project's memory (`memory`: what
/// [`crate::memory_tools::brief`] gives), without the lines the brief's and the how-to's texts
/// already carry. The session is told.
pub fn hello(shared: &Shared, session: &str, memory: Option<&specula_core::Json>) -> String {
    let said: String = ["brief", "how"].iter().filter_map(|k| memory?.get(k)?.get("text")?.as_str()).collect::<Vec<_>>().join("\n");
    shared.tell(session, &said)
}

#[cfg(test)]
mod tests;

