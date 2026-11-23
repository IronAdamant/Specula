//! **Where everything is**, told to an agent without being asked (docs/design/ORIENTATION.md).
//!
//! One function, [`text`], makes the orientation from the engine's state ([`Facts`]): where the
//! tools are, where the shape library is and what it holds, where the project's own assets are
//! and what they hold, where its notes are, and what to read first. Every place that shows it
//! calls that function: the MCP handshake's `instructions`, `agent_hello`'s answer, the tool
//! catalogue's first answer, the shell's `specula list`, `tools`, `open` and `new`, and the
//! pointing lines of a new project's notes ([`library_line`], [`catalog_line`]).
//!
//! **Bounded.** It is at most [`MAX_BYTES`] bytes whatever the project holds: a kind's folders
//! are named while they fit and counted past that, and every name that comes from the project
//! (its folder's name, its folders' names) is cut to [`MAX_NAME`] characters of a plain set
//! (letters, digits, `_ - . /` and space); nothing else of a project's files is in it.
//!
//! **Told once when it changes.** [`Shared`] keeps the facts each session was last told; the
//! next answer to a session whose facts moved carries one line saying what changed and the one
//! call that shows it ([`Shared::annotate`]), within the answer's ceiling, and no more until it
//! changes again.

use crate::project::FileKind;
use specula_core::Json;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The orientation's ceiling, in bytes.
pub const MAX_BYTES: usize = 1536;
/// The most characters of a name from the project (its folder, a folder of its assets).
pub const MAX_NAME: usize = 40;
/// The most folders named for one kind before the rest are counted.
pub const MAX_FOLDERS: usize = 3;
/// The most characters of the line that says what changed.
pub const MAX_CHANGE: usize = 300;
/// The most sessions whose last told facts are kept (the protocol keeps fewer sessions open).
pub const MAX_SESSIONS: usize = 1024;
/// The first words of the orientation: how a shell finds it in the handshake's instructions.
pub const HEADER: &str = "Where things are (the engine says this again, once, when it changes):";
/// The key an answer carries the line that says what changed under.
pub const CHANGED_KEY: &str = "orientation_changed";

/// What a kind of project file is called in the orientation and the project's catalogue, or
/// `None` for files that are not a project's assets (notes and the game file are told on lines
/// of their own; module sources by the game file; taste state is private).
pub fn kind_label(k: FileKind) -> Option<&'static str> {
    Some(match k {
        FileKind::Recipe => "recipes",
        FileKind::Glb | FileKind::Gltf => "models",
        FileKind::Png => "images",
        FileKind::Sound | FileKind::Wav | FileKind::Ogg => "sounds",
        FileKind::Music => "music",
        FileKind::UiScreen | FileKind::UiTheme => "interface",
        FileKind::Strings => "strings",
        FileKind::Timeline => "timelines",
        FileKind::AnimSet => "animations",
        FileKind::Style | FileKind::StyleRules => "styles",
        // (A module is listed once, by its Cargo.toml: its sources and data are its parts.)
        FileKind::Cargo => "modules",
        FileKind::Rust | FileKind::Json | FileKind::Taste | FileKind::StyleData | FileKind::StyleNotes | FileKind::Note | FileKind::Game => return None,
    })
}

/// The labels in the order the orientation and the catalogue give them.
pub const LABELS: [&str; 11] = ["recipes", "models", "images", "sounds", "music", "interface", "strings", "timelines", "animations", "styles", "modules"];

/// A listed file's folder and name: a module's `Cargo.toml` is named by its module's folder
/// and listed in the folder above it; any other file by its stem, in its own folder.
pub fn entry_name(path: &str, kind: FileKind) -> (&str, &str) {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    if kind == FileKind::Cargo {
        return dir.rsplit_once('/').unwrap_or(("", dir));
    }
    (dir, file.rsplit_once('.').map_or(file, |(s, _)| s))
}

/// A name from the project as the orientation may show it: at most [`MAX_NAME`] characters of
/// letters, digits, `_ - . /` and space (anything else becomes `?`).
pub fn plain(name: &str) -> String {
    let mut out: String = name.chars().take(MAX_NAME).map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ' ') { c } else { '?' }).collect();
    if name.chars().count() > MAX_NAME {
        out.push_str("...");
    }
    out
}

/// What the orientation is made from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The project's folder name ([`plain`]), or `None`: no project is open.
    pub project: Option<String>,
    /// Each kind's folders (the file's parent path, [`plain`]) and their counts.
    pub assets: BTreeMap<&'static str, BTreeMap<String, usize>>,
    /// The project's notes: how many, and whether `notes/brief.md` and `notes/how.md` are there.
    pub notes: usize,
    pub brief: bool,
    pub how: bool,
    /// The game file is there, with the module folders it names (at most four, [`plain`]).
    pub game: Option<Vec<String>>,
}

impl Facts {
    /// The facts of a store's files: `(path, kind)` of each, the project's folder name (`None`:
    /// no project open) and the game file's text when there is one. Reads nothing else.
    pub fn of_files<'a>(project: Option<&str>, files: impl IntoIterator<Item = (&'a str, FileKind)>, game: Option<&str>) -> Facts {
        let mut f = Facts { project: project.map(plain), ..Facts::default() };
        for (path, kind) in files {
            match kind {
                FileKind::Note => {
                    f.notes += 1;
                    f.brief |= path == "notes/brief.md";
                    f.how |= path == "notes/how.md";
                }
                k => {
                    if let Some(label) = kind_label(k) {
                        let folder = entry_name(path, k).0;
                        *f.assets.entry(label).or_default().entry(plain(folder)).or_default() += 1;
                    }
                }
            }
        }
        f.game = game.map(|text| {
            let modules = Json::parse(text).ok().and_then(|j| j.get("modules").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).take(4).map(plain).collect()));
            modules.unwrap_or_default()
        });
        f
    }

    /// The facts of a project folder as the engine would mirror it (its `assets` folder and its
    /// own folder's game file and notes), read from the disk: for a shell's command that has no
    /// engine to ask (`specula new`). Writes nothing.
    pub fn of_folder(folder: &std::path::Path) -> Facts {
        use crate::project::{scan, Mount, MountKind};
        let assets = scan(&Mount { name: crate::project::ASSETS.into(), root: folder.join(crate::project::ASSETS), kind: MountKind::Assets });
        let root = scan(&Mount { name: crate::project::ROOT_MOUNT.into(), root: folder.to_path_buf(), kind: MountKind::Root });
        let mut files: Vec<(String, FileKind)> = assets.files.into_iter().map(|(p, k)| (format!("{}/{p}", crate::project::ASSETS), k)).collect();
        files.extend(root.files);
        // (The model folder's recipes, which the store does not mirror: as the catalogue finds them.)
        files.extend(crate::catalog::walk_models(&folder.join(crate::project::ASSETS)).files.into_iter().map(|(p, k, _)| (p, k)));
        let game = files.iter().any(|(p, k)| *k == FileKind::Game && p == crate::project::GAME_FILE).then(|| std::fs::read_to_string(folder.join(crate::project::GAME_FILE)).unwrap_or_default());
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
        Facts::of_files(name.as_deref(), files.iter().map(|(p, k)| (p.as_str(), *k)), game.as_deref())
    }

    /// How many files of one label.
    pub fn count(&self, label: &str) -> usize {
        self.assets.get(label).map_or(0, |f| f.values().sum())
    }
}

/// The shape library's line (also the pointing line of a new project's notes).
pub fn library_line() -> String {
    let count = |k: specula_formae::Kind| specula_formae::forms().iter().filter(|f| f.kind == k).count();
    format!(
        "Shape library: {} plane figures, {} curves, {} solids and the measured human figure, by name: formae_list names them all (from a shell: specula call formae_list '{{}}'); formae_get NAME gives one to paste.",
        count(specula_formae::Kind::Plane),
        count(specula_formae::Kind::Curve),
        count(specula_formae::Kind::Solid)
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

/// The assets line: each kind's count and folders. `folders`: name them (while
/// [`MAX_FOLDERS`] fit), else counts alone.
fn assets_line(f: &Facts, folders: bool) -> Option<String> {
    let parts: Vec<String> = LABELS
        .iter()
        .filter_map(|label| {
            let by = f.assets.get(label)?;
            let n: usize = by.values().sum();
            if !folders {
                return Some(format!("{n} {label}"));
            }
            let mut named: Vec<String> = by.iter().take(MAX_FOLDERS).map(|(d, c)| format!("{} {c}", if d.is_empty() { "." } else { d })).collect();
            if by.len() > MAX_FOLDERS {
                named.push(format!("+{} folders", by.len() - MAX_FOLDERS));
            }
            Some(format!("{n} {label} ({})", named.join(", ")))
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    let whose = if f.project.is_some() { "Its assets" } else { "Assets open (no project)" };
    Some(format!("{whose}: {}; project_catalog lists them, each with one line of what it is and the snippet that reuses it.", parts.join(", ")))
}

/// The orientation of `f`, at most [`MAX_BYTES`] bytes, one fact a line. A line whose text is
/// already in `said` (the project's brief and how-to, given beside it) is left out, so nothing
/// is said twice.
pub fn text(f: &Facts, said: &str) -> String {
    for (folders, kits) in [(true, true), (false, true), (false, false)] {
        let t = lines(f, said, folders, kits);
        if t.len() <= MAX_BYTES {
            return t;
        }
    }
    // (Unreachable by construction: the shortest form is a few hundred bytes. Cut at a
    // character, never past the ceiling.)
    let t = lines(f, said, false, false);
    let mut end = MAX_BYTES;
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].to_owned()
}

fn lines(f: &Facts, said: &str, folders: bool, kits: bool) -> String {
    let mut out: Vec<String> = vec![HEADER.to_owned(), tools_line(), kits_line(kits), library_line()];
    match &f.project {
        None => out.push("No project is open: specula new NAME makes one that builds and plays; specula open NAME opens one; this engine then serves it.".to_owned()),
        // (Said the same by an engine that has it open and by `specula new` before one does.)
        Some(name) => out.push(format!("Project: {name} (its folder's name).")),
    }
    if let Some(a) = assets_line(f, folders) {
        out.push(a);
    }
    if f.project.is_some() {
        out.push(match (f.notes, f.brief, f.how) {
            (0, ..) => "Notes: none yet (nothing is written into a project unasked); memory_note {kind: \"brief\", title, text} keeps what the game is, for every agent after you.".to_owned(),
            (n, brief, how) => {
                let named: Vec<&str> = [(brief, "notes/brief.md"), (how, "notes/how.md")].into_iter().filter(|(h, _)| *h).map(|(_, p)| p).collect();
                let rest = n - named.len();
                let named = if named.is_empty() { String::new() } else { format!("{}{}", named.join(" and "), if rest > 0 { format!(" and {rest} more") } else { String::new() }) };
                let named = if named.is_empty() { format!("{n} notes") } else { named };
                format!("Notes: {named} in notes/ (agent_hello gives the brief and the how-to; memory_list lists them all).")
            }
        });
        out.push(match &f.game {
            None => "Game file: none (game.json at the project's root makes it a game the engine runs: notes/how.md of a new project says how).".to_owned(),
            Some(m) if m.is_empty() => "Game file: game.json (game_state shows how a run stands).".to_owned(),
            Some(m) => format!("Game file: game.json, its rules in {} (game_state shows how a run stands; specula run . plays it with no window).", m.iter().map(|d| if d.starts_with("modules/") { d.clone() } else { format!("modules/{d}") }).collect::<Vec<_>>().join(", ")),
        });
        out.push(if f.brief || f.how {
            "Read first: notes/brief.md, then notes/how.md (it names the rest).".to_owned()
        } else {
            "Read first: project_catalog {} (what is here), then formae_list {} (what can be named).".to_owned()
        });
    } else {
        out.push("Read first: formae_list {} (what can be named), then tools_catalog {kits: true} (the tools by job).".to_owned());
    }
    out.retain(|l| l == HEADER || !said.contains(l.as_str()));
    out.join("\n")
}

/// The orientation at the start of a handshake's `instructions` (they begin with [`HEADER`]
/// and it ends at the first empty line), for a shell that read them.
pub fn from_instructions(instructions: &str) -> Option<&str> {
    instructions.starts_with(HEADER).then(|| instructions.split("\n\n").next().unwrap_or(instructions))
}

/// What changed from `old` to `new`, and the one call that shows it: `None` when nothing did.
pub fn change(old: &Facts, new: &Facts) -> Option<String> {
    if old == new {
        return None;
    }
    let mut what: Vec<String> = Vec::new();
    let call;
    if old.project != new.project {
        what.push(match &new.project {
            Some(p) => format!("project {p} is open"),
            None => "no project is open".to_owned(),
        });
        call = "tools_catalog {} shows where everything is now";
    } else if old.assets != new.assets {
        for label in LABELS {
            let (a, b) = (old.count(label), new.count(label));
            if a != b {
                what.push(format!("{label} {a} -> {b}"));
            } else if old.assets.get(label) != new.assets.get(label) {
                what.push(format!("{label} moved between folders"));
            }
        }
        call = "project_catalog {} shows them";
    } else if (old.notes, old.brief, old.how) != (new.notes, new.brief, new.how) {
        what.push(format!("notes {} -> {}", old.notes, new.notes));
        call = "memory_list {} shows them";
    } else {
        what.push(if new.game.is_some() { "the game file changed".to_owned() } else { "the game file is gone".to_owned() });
        call = "game_state {} shows how a run stands";
    }
    let mut line = format!("{}: {call}.", what.join("; "));
    if line.len() > MAX_CHANGE {
        line = format!("{} things changed: {call}.", what.len());
    }
    Some(line)
}

/// The facts now, and what each session was last told: shared by the engine thread (which
/// sets the facts when the project's files change) and the protocol threads (which tell).
#[derive(Default)]
pub struct Shared {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What the store holds (set by the engine thread).
    facts: Facts,
    /// The assets mount's folder, whose model folder a caller's thread walks.
    root: Option<std::path::PathBuf>,
    /// The model recipes the last walk of `root` found (paths).
    walked: Vec<String>,
    told: BTreeMap<String, Facts>,
}

impl State {
    /// The store's facts with the walked recipes counted in.
    fn now(&self) -> Facts {
        let mut f = self.facts.clone();
        for path in &self.walked {
            *f.assets.entry("recipes").or_default().entry(plain(entry_name(path, FileKind::Recipe).0)).or_default() += 1;
        }
        f
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The facts now (the store's, and the model folder as last walked).
    pub fn facts(&self) -> Facts {
        self.lock().now()
    }

    /// Sets the store's facts and the assets folder (the engine thread, when the store's files
    /// or mounts moved). Reads no disk.
    pub fn set(&self, facts: Facts) {
        self.lock().facts = facts;
    }

    /// The assets folder whose model folder is walked (the engine thread; `None`: none).
    pub fn set_root(&self, root: Option<std::path::PathBuf>) {
        let mut st = self.lock();
        if st.root != root {
            st.walked.clear();
            st.root = root;
        }
    }

    /// What a walk of `root`'s model folder found (a caller's thread: the catalogue's, or a
    /// handshake's); kept when `root` is still the assets folder.
    pub fn walked(&self, root: Option<std::path::PathBuf>, paths: Vec<String>) {
        let mut st = self.lock();
        if st.root == root {
            st.walked = paths;
        }
    }

    /// Walks the model folder again, on the calling thread (never the engine's).
    fn walk(&self) {
        let root = self.lock().root.clone();
        if let Some(r) = &root {
            let found = crate::catalog::walk_models(r).files.into_iter().map(|(p, ..)| p).collect();
            self.walked(root, found);
        }
    }

    /// The orientation now, told to `session` (so its next answers say only what changes
    /// after). `said`: what is given beside it ([`text`]). The model folder is walked first,
    /// on the calling thread.
    pub fn tell(&self, session: &str, said: &str) -> String {
        self.walk();
        let mut st = self.lock();
        let facts = st.now();
        if st.told.len() >= MAX_SESSIONS && !st.told.contains_key(session) {
            // (Sessions end through `forget`; this only bounds a store a client never closes.)
            st.told.pop_first();
        }
        st.told.insert(session.to_owned(), facts.clone());
        drop(st);
        text(&facts, said)
    }

    /// A session ended.
    pub fn forget(&self, session: &str) {
        self.lock().told.remove(session);
    }

    /// The line `session` is owed, if its facts moved since it was last told (`None` for a
    /// session never told anything: its first contact gave it the orientation, or will).
    fn owed(&self, session: &str) -> Option<(String, Facts)> {
        let st = self.lock();
        let old = st.told.get(session)?;
        let now = st.now();
        change(old, &now).map(|l| (l, now))
    }

    /// `out` with the line `session` is owed under [`CHANGED_KEY`], when it is owed one and the
    /// answer is a JSON object that has room for it under `ceiling` bytes; the session is then
    /// told. Otherwise `out` as it is (and the line waits for an answer with room).
    pub fn annotate(&self, session: &str, mut out: specula_protocol::ToolOutput, ceiling: usize) -> specula_protocol::ToolOutput {
        if out.is_error {
            return out;
        }
        let Some((line, facts)) = self.owed(session) else { return out };
        let Some((i, t)) = out.content.iter().enumerate().find_map(|(i, c)| match c {
            specula_protocol::Content::Text(t) => Some((i, t)),
            specula_protocol::Content::Image { .. } => None,
        }) else {
            return out;
        };
        let Ok(mut j) = Json::parse(t) else { return out };
        if j.as_object().is_none() {
            return out;
        }
        j.set(CHANGED_KEY, Json::from(line));
        let before = std::mem::replace(&mut out.content[i], specula_protocol::Content::Text(j.to_string()));
        // (Within the answer's ceiling as the one choke point counts it, or not at all.)
        if crate::bounds::text_bytes(&out) > ceiling {
            out.content[i] = before;
            return out;
        }
        self.lock().told.insert(session.to_owned(), facts);
        out
    }
}

/// The orientation `agent_hello` answers with beside the project's memory (`memory`: what
/// [`crate::memory_tools::brief`] gives), without the lines the brief's and the how-to's texts
/// already carry. The session is told.
pub fn hello(shared: &Shared, session: &str, memory: Option<&Json>) -> String {
    let said: String = ["brief", "how"].iter().filter_map(|k| memory?.get(k)?.get("text")?.as_str()).collect::<Vec<_>>().join("\n");
    shared.tell(session, &said)
}

#[cfg(test)]
#[path = "orient/tests.rs"]
mod tests;
