//! The journal: an append-only, agent-attributed, tick-stamped record of every world change.
//!
//! Every change to the world — an agent's spawn, set, delete, batch or environment edit, an undo,
//! and whatever the hosted game does — becomes one [`Entry`]: who made it (`by`, plus `via` when
//! an agent asked the game to act), the simulation tick it was applied at, and the exact
//! [`Change`]s the world recorded. Entries are numbered by `seq`, a total order that never goes
//! back (not even across `world_load`), so it doubles as the change-feed cursor.
//!
//! - **Replay (F2).** Each change carries the entity's whole state afterwards (exact bits), and
//!   each entry the id counter, so applying the entries in order to the journal's *base* (the
//!   empty world, or the world as loaded) rebuilds the live world: [`replay`] reproduces
//!   [`World::state_hash`] exactly. That is the journal-replay test in CI.
//! - **Undo.** Agents' changes also carry the state before, so [`Journal::undo`] can put it back
//!   surgically: by default the caller's own most recent changes, refused when a later change by
//!   someone else touched the same entities (unless forced). A batch undoes as a unit. Undo is
//!   itself journaled, and undoing an undo redoes it.
//! - **Bounded (F1/F3).** Entries live in memory in two rings, capped by entries and by bytes:
//!   agents' (48 MiB) and the hosted game's (16 MiB), so a busy game never pushes agents' history
//!   and undo out. The oldest entries are evicted first. Once anything has been evicted the
//!   journal can no longer replay from its base (`replayable: false`), and changes that old can't
//!   be undone. There is no spill to disk yet: world files are the durable record, and M3's input
//!   journal (commands plus seeds, replayed through a deterministic game) is the long-run replay
//!   log — with a busy game, state-based replay covers a short window only.
//! - **Game updates are cheap (F3).** The game's changes are recorded *after-only* (replayable,
//!   not undoable) and coalesced per tick: one entry per tick with at most one change per entity.
//!   The game's newest change to each entity is remembered past eviction, so undo still refuses
//!   to overwrite it.

use crate::world::{Change, Entity, Recording, World, WorldError};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// Journals made in this process (each one's epoch differs).
static JOURNALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// This run's identity (wall clock and process id at first use): not simulation state, only what
/// keeps one run's journal ids from being taken for another's.
pub(crate) fn run_nonce() -> u64 {
    static NONCE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *NONCE.get_or_init(|| {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        specula_core::hash::hash_bytes(&[nanos.to_le_bytes(), u64::from(std::process::id()).to_le_bytes()].concat())
    })
}

/// Vets each change a command made, against the world as it was right after that change (the
/// engine checks claims there); an error rolls the whole command back.
pub type Check<'a> = dyn FnMut(&World, &Change) -> Result<(), WorldError> + 'a;

/// Agents' entries kept in memory, and their approximate memory.
pub const MAX_ENTRIES: usize = 65_536;
pub const MAX_BYTES: usize = 48 << 20;
/// The hosted game's entries (one per tick or frame) kept, and their approximate memory.
pub const MAX_GAME_ENTRIES: usize = 65_536;
pub const MAX_GAME_BYTES: usize = 16 << 20;
/// Project file text the journal holds (before and after of every kept file change), apart from
/// the rings' budgets: past it the oldest entries' texts are dropped (they can't be undone any
/// more), so file edits can never push world history or the replay base out.
pub const MAX_FILE_TEXT_BYTES: usize = 64 << 20;
/// Binary content the kept file changes may name (before and after; their bytes live in the
/// content store, see `blobs`): past it the oldest binary changes are dropped like old texts
/// (`too_old` on undo), so the content store never has to keep more history than this.
pub const MAX_FILE_BLOB_BYTES: u64 = 1 << 30;
/// Entries one world_undo call may undo.
pub const MAX_UNDO: usize = 100;
/// Entries a history call examines before handing back a cursor (bounds its cost).
const MAX_SCAN: usize = 50_000;
/// Changes listed per entry in a detailed history item.
const DETAIL_CHANGES: usize = 50;
/// Responses stop adding items past this many bytes and hand back a cursor.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// Who makes a change: an agent name and the protocol session it came from (`None` for the
/// hosted game and in-process callers). Names are unique among live sessions, but a name can be
/// taken again after its session ends: undo ownership and claims go by both, so a later session
/// with the same name adopts nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writer<'a> {
    pub name: &'a str,
    pub session: Option<&'a str>,
    /// The agent whose call made this writer act (an agent driving the window's human through
    /// `editor_input`): journaled as the entry's `via`, never as its author. Claims and undo
    /// ownership go by `name` and `session` alone.
    pub via: Option<&'a str>,
}

impl<'a> Writer<'a> {
    pub fn new(name: &'a str, session: Option<&'a str>) -> Writer<'a> {
        Writer { name, session, via: None }
    }

    /// This writer, acting because `via` asked.
    pub fn via(mut self, via: Option<&'a str>) -> Writer<'a> {
        self.via = via;
        self
    }
}

impl<'a> From<&'a str> for Writer<'a> {
    fn from(name: &'a str) -> Writer<'a> {
        Writer { name, session: None, via: None }
    }
}

/// Interned names past which unreferenced ones are dropped.
const NAMES_PRUNE_AT: usize = 1024;

/// What kind of action an entry records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Spawn,
    Set,
    Delete,
    Batch,
    Env,
    Undo,
    /// The hosted game's `start`.
    GameStart,
    /// One simulation tick of the hosted game (coalesced).
    GameTick,
    /// The game's per-frame presentation update (coalesced).
    GameFrame,
    /// A game tool (`play_*`) an agent called; `via` names the agent.
    GameTool,
    /// An agent's `camera_set` / `camera_delete` (see [`crate::cameras`]).
    Camera,
    /// One fixed tick of the physics simulation moving bodies (coalesced, like a game tick).
    Physics,
    /// Project files written, patched or deleted (`project_*`), or imported from disk (by
    /// `disk`): see [`crate::project`].
    File,
    /// A game module was loaded, reloaded, unloaded or disabled ([`ModuleEvent`]): code is part
    /// of a run's input (DETERMINISM.md rule 8). No world changes; a record, not undoable.
    Module,
    /// One fixed tick of navigation moving agents (coalesced, like physics; see [`crate::nav`]).
    Nav,
    /// The input monitor froze a session, paused the swarm, or someone cleared or allowed
    /// (docs/design/SECURITY.md): a record, no world changes, not undoable.
    Security,
}

impl Kind {
    pub const ALL: [Kind; 16] = [
        Kind::Spawn,
        Kind::Set,
        Kind::Delete,
        Kind::Batch,
        Kind::Env,
        Kind::Undo,
        Kind::GameStart,
        Kind::GameTick,
        Kind::GameFrame,
        Kind::GameTool,
        Kind::Camera,
        Kind::Physics,
        Kind::File,
        Kind::Module,
        Kind::Nav,
        Kind::Security,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Spawn => "spawn",
            Kind::Set => "set",
            Kind::Delete => "delete",
            Kind::Batch => "batch",
            Kind::Env => "env",
            Kind::Undo => "undo",
            Kind::GameStart => "game_start",
            Kind::GameTick => "game_tick",
            Kind::GameFrame => "game_frame",
            Kind::GameTool => "game_tool",
            Kind::Camera => "camera",
            Kind::Physics => "physics",
            Kind::File => "file",
            Kind::Module => "module",
            Kind::Nav => "nav",
            Kind::Security => "security",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }

    pub fn is_game(self) -> bool {
        matches!(self, Kind::GameStart | Kind::GameTick | Kind::GameFrame | Kind::GameTool | Kind::Physics | Kind::Nav)
    }
}

/// A game module's code changing (journal kind [`Kind::Module`]): which module, what happened, at
/// which tick, and the build (a hash of the library's bytes). Replays compare these: a run
/// recorded with one build is expected to match only with that build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleEvent {
    /// The clock's tick when it happened: the module's first (or last) tick is this one.
    pub tick: u64,
    pub module: String,
    /// `load`, `reload`, `unload` or `disabled` (a panic or a runaway stopped it).
    pub event: &'static str,
    /// The module's load count (1 for its first load).
    pub generation: u64,
    pub build_hash: u64,
    /// For a reload: the build it replaced.
    pub previous_build: Option<u64>,
}

impl ModuleEvent {
    /// Whether the module runs after this event.
    pub fn running(&self) -> bool {
        matches!(self.event, "load" | "reload")
    }

    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("tick", Json::from(self.tick)),
            ("module", Json::from(self.module.as_str())),
            ("event", Json::from(self.event)),
            ("generation", Json::from(self.generation)),
            ("build_hash", Json::from(hex(self.build_hash))),
        ];
        if let Some(p) = self.previous_build {
            f.push(("previous_build", Json::from(hex(p))));
        }
        Json::obj(f)
    }
}

/// One journaled action.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Journal id: 1, 2, 3… in the order changes were applied; never reused.
    pub seq: u64,
    /// The simulation tick it was applied at ([`crate::game::Clock::tick`]).
    pub tick: u64,
    /// The agent (or the game) that made the change.
    pub by: Arc<str>,
    /// For game entries caused by an agent's game tool call: that agent.
    pub via: Option<Arc<str>>,
    /// The protocol session of `by` (`None` for the game and in-process callers).
    pub session: Option<Arc<str>>,
    pub kind: Kind,
    /// In the order they happened (coalesced per entity for game entries).
    pub changes: Vec<Change>,
    /// The world's id counter afterwards (replay restores it: failed spawns use no ids, but
    /// deleted ids are never handed out again).
    pub next_id: u64,
    /// For undo entries: the entries undone.
    pub undoes: Vec<u64>,
    /// The undo entry that undid this one (cleared again if that undo is itself undone).
    pub undone_by: Option<u64>,
    /// For [`Kind::Module`] entries: what happened to which module's code.
    pub module: Option<Box<ModuleEvent>>,
    /// For [`Kind::Security`] entries: what the input monitor halted, cleared or allowed.
    pub security: Option<Box<Json>>,
    /// The agent call that made it (`trace_call`; 0: none, e.g. the simulation's own writers).
    /// Observability only: never hashed, replayed or saved.
    pub call: u64,
    /// Entity ids touched (0 = the environment), sorted.
    ids: Vec<u64>,
    bytes: usize,
}

impl Entry {
    /// Whether the entry touched entity `id` (0 = the environment).
    pub fn touches(&self, id: u64) -> bool {
        self.ids.binary_search(&id).is_ok()
    }

    /// Entity ids touched (0 = the environment), sorted.
    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    /// Whether `w` made this entry (same name and session).
    pub fn is_by(&self, w: Writer) -> bool {
        &*self.by == w.name && self.session.as_deref() == w.session
    }

    /// Whether this entry changed taste state ([`crate::project::is_taste_state`]).
    pub fn touches_taste(&self) -> bool {
        self.changes.iter().any(|c| matches!(c, Change::File { path, .. } if crate::project::is_taste_state(path)))
    }

    /// Whether every change kept its previous state (game updates don't; module events are
    /// records of code, not world changes).
    pub fn undoable(&self) -> bool {
        !matches!(self.kind, Kind::Module | Kind::Security)
            && self.changes.iter().all(|c| !matches!(c, Change::Set { before: None, .. } | Change::Pose { .. }))
    }

    fn matches_path(&self, prefix: &str) -> bool {
        self.changes.iter().any(|c| change_under(c, prefix))
    }

    /// Whether a change of it is at or under `prefix` (where it was, or where it moved).
    pub fn touches_path(&self, prefix: &str) -> bool {
        self.matches_path(prefix)
    }

    /// A compact summary; `detail` adds up to 50 changes.
    pub fn to_json(&self, detail: bool, path_prefix: Option<&str>) -> Json {
        let mut f = vec![
            ("id", Json::from(self.seq)),
            ("tick", Json::from(self.tick)),
            ("by", Json::from(&*self.by)),
            ("kind", Json::from(self.kind.name())),
            ("changes", Json::from(self.changes.len())),
        ];
        if let Some(via) = &self.via {
            f.push(("via", Json::from(&**via)));
        }
        if let Some(m) = &self.module {
            f.push(("module", m.to_json()));
        }
        if let Some(s) = &self.security {
            f.push(("security", (**s).clone()));
        }
        if detail && self.call != 0 {
            f.push(("call", Json::from(self.call)));
        }
        let relevant = |c: &&Change| path_prefix.is_none_or(|p| change_under(c, p));
        if detail {
            let items: Vec<Json> = self.changes.iter().filter(relevant).take(DETAIL_CHANGES).map(change_json).collect();
            let shown = items.len();
            f.push(("items", Json::Arr(items)));
            let total = self.changes.iter().filter(relevant).count();
            if total > shown {
                f.push(("items_omitted", Json::from(total - shown)));
            }
        } else {
            let mut paths: Vec<&str> = Vec::new();
            for c in self.changes.iter().filter(relevant) {
                if paths.len() == 3 {
                    break;
                }
                if !paths.contains(&c.path()) {
                    paths.push(c.path());
                }
            }
            f.push(("paths", Json::arr(paths.into_iter().map(Json::from))));
        }
        if !self.undoes.is_empty() {
            f.push(("undoes", Json::arr(self.undoes.iter().map(|s| Json::from(*s)))));
        }
        if let Some(u) = self.undone_by {
            f.push(("undone_by", Json::from(u)));
        }
        if !self.undoable() {
            f.push(("undoable", Json::from(false)));
        }
        Json::obj(f)
    }
}

/// Whether a change happened at or below `prefix` (`/` matches everything).
fn change_under(c: &Change, prefix: &str) -> bool {
    let prev = match c {
        Change::Set { prev_path: Some(p), .. } => Some(p.as_str()),
        _ => None,
    };
    path_under(c.path(), prefix) || prev.is_some_and(|p| path_under(p, prefix))
}

/// `path` is `prefix` or below it.
pub fn path_under(path: &str, prefix: &str) -> bool {
    prefix == "/" || (path.starts_with(prefix) && matches!(path.as_bytes().get(prefix.len()), None | Some(b'/')))
}

/// One change as a compact feed item.
fn change_json(c: &Change) -> Json {
    let mut f = vec![("op", Json::from(c.op())), ("id", Json::from(c.id())), ("path", Json::from(c.path()))];
    if let Change::Set { prev_path: Some(p), .. } = c {
        f.push(("from", Json::from(p.as_str())));
    }
    if let Some(v) = c.version() {
        f.push(("version", Json::from(v)));
    }
    Json::obj(f)
}

/// Filters for [`Journal::history`]; every given filter must match.
#[derive(Clone, Debug, Default)]
pub struct HistoryQuery {
    pub agent: Option<String>,
    pub path_prefix: Option<String>,
    pub entity: Option<u64>,
    pub tick_from: Option<u64>,
    pub tick_to: Option<u64>,
    pub kinds: Vec<Kind>,
    /// Only entries older than this journal id (paging, newest first).
    pub before: Option<u64>,
    pub limit: usize,
    pub detail: bool,
}

/// A position in the change feed: entries before `seq` are consumed, and the first `index`
/// changes of entry `seq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub seq: u64,
    pub index: usize,
}

impl Cursor {
    /// `"N"` (everything up to journal id N consumed; `"0"` = from the start) or `"N:I"` (the
    /// first I changes of entry N consumed).
    pub fn parse(s: &str) -> Option<Cursor> {
        match s.split_once(':') {
            None => s.parse::<u64>().ok().and_then(|n| n.checked_add(1)).map(|seq| Cursor { seq, index: 0 }),
            Some((a, b)) => Some(Cursor { seq: a.parse().ok()?, index: b.parse().ok()? }),
        }
    }

    pub fn token(self) -> String {
        if self.index == 0 {
            (self.seq - 1).to_string()
        } else {
            format!("{}:{}", self.seq, self.index)
        }
    }
}

/// [`Journal::changes`]' filters.
#[derive(Clone, Debug)]
pub struct ChangesQuery {
    pub since: Cursor,
    pub limit: usize,
    pub path_prefix: Option<String>,
    /// Include the hosted game's changes.
    pub game: bool,
}

/// What [`Journal::undo`] should undo.
#[derive(Clone, Debug, Default)]
pub struct UndoRequest {
    /// Specific journal ids; `None` = the caller's own most recent `count` undoable entries.
    pub ids: Option<Vec<u64>>,
    pub count: usize,
    /// Undo even when someone else changed the same entities later, or the entries aren't yours.
    pub force: bool,
}

/// What an undo did.
#[derive(Clone, Debug)]
pub struct Undone {
    /// The undo's own journal entry.
    pub seq: u64,
    /// Entries undone, newest first.
    pub undone: Vec<u64>,
    pub changes: usize,
}

/// Entries of one class (agents' or the game's), oldest first, bounded.
struct Ring {
    entries: VecDeque<Entry>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
    /// Entries evicted since the base.
    evicted: u64,
    /// The newest id lost from this ring (evicted, or dropped by a rebase); 0 = none.
    lost_upto: u64,
    /// The newest tick of an evicted entry (`None`: nothing evicted since the base).
    evicted_tick: Option<u64>,
}

impl Ring {
    fn new(max_entries: usize, max_bytes: usize) -> Ring {
        Ring { entries: VecDeque::new(), bytes: 0, max_entries: max_entries.max(1), max_bytes, evicted: 0, lost_upto: 0, evicted_tick: None }
    }

    fn push(&mut self, entry: Entry) {
        self.bytes += entry.bytes;
        self.entries.push_back(entry);
        while self.entries.len() > 1 && (self.entries.len() > self.max_entries || self.bytes > self.max_bytes) {
            let old = self.entries.pop_front().expect("more than one entry");
            self.bytes -= old.bytes;
            self.evicted += 1;
            self.lost_upto = old.seq;
            self.evicted_tick = Some(self.evicted_tick.map_or(old.tick, |t| t.max(old.tick)));
        }
    }

    fn get(&self, seq: u64) -> Option<&Entry> {
        self.entries.binary_search_by_key(&seq, |e| e.seq).ok().map(|i| &self.entries[i])
    }

    fn get_mut(&mut self, seq: u64) -> Option<&mut Entry> {
        let i = self.entries.binary_search_by_key(&seq, |e| e.seq).ok()?;
        self.entries.get_mut(i)
    }

    /// Entries with ids at or after `seq`, oldest first.
    fn from(&self, seq: u64) -> std::collections::vec_deque::Iter<'_, Entry> {
        let i = self.entries.partition_point(|e| e.seq < seq);
        self.entries.range(i..)
    }

    /// Entries with ids at or before `seq`, newest first.
    fn upto_rev(&self, seq: u64) -> std::iter::Rev<std::collections::vec_deque::Iter<'_, Entry>> {
        let i = self.entries.partition_point(|e| e.seq <= seq);
        self.entries.range(..i).rev()
    }
}

/// Two id-ordered entry streams as one (ascending, or descending with `newest_first`).
fn merged<'a>(
    a: impl Iterator<Item = &'a Entry>,
    b: impl Iterator<Item = &'a Entry>,
    newest_first: bool,
) -> impl Iterator<Item = &'a Entry> {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    std::iter::from_fn(move || {
        let take_a = match (a.peek(), b.peek()) {
            (Some(x), Some(y)) => (x.seq < y.seq) != newest_first,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => return None,
        };
        if take_a {
            a.next()
        } else {
            b.next()
        }
    })
}

/// The newest game change to an entity (kept after the entry itself is evicted, so undo still
/// sees the conflict).
#[derive(Clone, Debug)]
struct GameTouch {
    seq: u64,
    tick: u64,
    by: Arc<str>,
    path: String,
}

/// See the module docs.
///
/// Agents' entries and the game's live in separate rings with their own bounds, so a busy game
/// (hundreds of updates every tick) never pushes agents' history — and their undo — out.
pub struct Journal {
    agents: Ring,
    game: Ring,
    /// Entity id → the game's newest change to it.
    game_touch: BTreeMap<u64, GameTouch>,
    /// The next entry's id.
    next_seq: u64,
    /// The world's id counter as last seen: rejected commands use up ids without an entry, and
    /// ids are never handed out twice, so replay ends at this counter.
    next_id_seen: u64,
    /// The world the entries apply to, and its hash.
    base: World,
    base_hash: u64,
    /// Entries holding file text, oldest first, with its bytes (see [`MAX_FILE_TEXT_BYTES`]).
    file_texts: VecDeque<(u64, usize)>,
    file_bytes: usize,
    file_budget: usize,
    /// Entries naming binary content, oldest first, with its bytes (see [`MAX_FILE_BLOB_BYTES`]).
    file_blobs: VecDeque<(u64, u64)>,
    blob_bytes: u64,
    blob_budget: u64,
    /// What the base is: `"empty"` or `"world:<name>"`.
    base_label: String,
    /// Which numbering `seq`s belong to (see [`Journal::epoch`]).
    epoch: String,
    /// This journal's instance in this run, and how often it was rebased.
    instance: u64,
    rebases: u64,
    names: BTreeSet<Arc<str>>,
    /// Prune unreferenced names once there are this many.
    names_prune_at: usize,
}

impl Default for Journal {
    fn default() -> Self {
        Journal::new(&World::default(), "empty")
    }
}

impl Journal {
    /// A journal of changes made to `base` from now on.
    pub fn new(base: &World, label: &str) -> Journal {
        let mut j = Journal::with_limits(base, label, MAX_ENTRIES, MAX_BYTES);
        j.game = Ring::new(MAX_GAME_ENTRIES, MAX_GAME_BYTES);
        j
    }

    /// Like [`Journal::new`], with the same bounds for both rings.
    pub fn with_limits(base: &World, label: &str, max_entries: usize, max_bytes: usize) -> Journal {
        let mut j = Journal {
            agents: Ring::new(max_entries, max_bytes),
            game: Ring::new(max_entries, max_bytes),
            game_touch: BTreeMap::new(),
            next_seq: 1,
            next_id_seen: 0,
            base: World::default(),
            base_hash: 0,
            file_texts: VecDeque::new(),
            file_bytes: 0,
            file_budget: MAX_FILE_TEXT_BYTES,
            file_blobs: VecDeque::new(),
            blob_bytes: 0,
            blob_budget: MAX_FILE_BLOB_BYTES,
            base_label: String::new(),
            epoch: String::new(),
            instance: JOURNALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            rebases: 0,
            names: BTreeSet::new(),
            names_prune_at: NAMES_PRUNE_AT,
        };
        j.rebase(base, label);
        j
    }

    /// Starts over from `base` (after `world_load`): entries are dropped, ids keep counting, so
    /// older feed cursors are reported as a gap.
    pub fn rebase(&mut self, base: &World, label: &str) {
        let last = self.last_seq();
        for ring in [&mut self.agents, &mut self.game] {
            *ring = Ring { lost_upto: last, ..Ring::new(ring.max_entries, ring.max_bytes) };
        }
        self.game_touch.clear();
        self.names.clear();
        self.file_texts.clear();
        self.file_bytes = 0;
        self.file_blobs.clear();
        self.blob_bytes = 0;
        let mut copy = base.clone();
        copy.set_recording(Recording::Off);
        copy.take_changes();
        // The base only replays recorded states; it never restores (nothing older than it can
        // be undone), so it keeps no removed entities' versions.
        copy.retain_retired(|_| false);
        // Replays only rebuild state; they never draw, so they never build models.
        copy.set_model_source(None);
        self.base_hash = copy.state_hash();
        self.next_id_seen = copy.next_id();
        self.base = copy;
        self.base_label = label.to_owned();
        self.rebases += 1;
        self.epoch = format!("{:016x}.{}.{}", run_nonce(), self.instance, self.rebases);
    }

    /// The journal's epoch: which numbering its `seq`s belong to. Ids keep counting across a
    /// rebase but the entries before it are gone, and a new run (or journal) counts from 1 again,
    /// so a `seq` saved anywhere (a review submission's entries) means these entries only while
    /// the epoch is unchanged: a different epoch names other entries, or none (REVIEW.md).
    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// Every entity id an entry still in the journal touches (what an undo could restore; not
    /// project files).
    pub fn ids_in_ring(&self) -> BTreeSet<u64> {
        let mut ids = BTreeSet::new();
        for ring in [&self.agents, &self.game] {
            for e in &ring.entries {
                // Entities only: the environment (0) and project files (ids from FILE_ID_BASE) never
                // leave a removed version behind.
                ids.extend(e.ids.iter().copied().filter(|id| *id != 0 && *id < crate::project::FILE_ID_BASE));
            }
        }
        ids
    }

    fn intern(&mut self, name: &str) -> Arc<str> {
        if let Some(a) = self.names.get(name) {
            return Arc::clone(a);
        }
        if self.names.len() >= self.names_prune_at {
            // Names (and session ids) no entry refers to any more.
            self.names.retain(|a| Arc::strong_count(a) > 1);
            self.names_prune_at = (self.names.len() * 2).max(NAMES_PRUNE_AT);
        }
        let a: Arc<str> = Arc::from(name);
        self.names.insert(Arc::clone(&a));
        a
    }

    /// Records `changes` as one entry by `by`; returns its id.
    pub fn append<'w>(
        &mut self,
        tick: u64,
        by: impl Into<Writer<'w>>,
        via: Option<&str>,
        kind: Kind,
        changes: Vec<Change>,
        next_id: u64,
    ) -> u64 {
        let w: Writer = by.into();
        self.note_next_id(next_id);
        let seq = self.next_seq;
        self.next_seq += 1;
        let mut ids: Vec<u64> = changes.iter().map(Change::id).collect();
        ids.sort_unstable();
        ids.dedup();
        let bytes = std::mem::size_of::<Entry>() + ids.len() * 8 + changes.iter().map(Change::approx_bytes).sum::<usize>();
        let file_bytes: usize = changes.iter().map(Change::file_text_bytes).sum();
        let blob_bytes: u64 = changes.iter().map(Change::file_blob_bytes).sum();
        let by = self.intern(w.name);
        let session = w.session.map(|s| self.intern(s));
        for c in &changes {
            match c {
                // Gone entities need no conflict memory (an undo that brings one back conflicts
                // with the delete itself): keeps the map bounded by live entities.
                Change::Delete { .. } => {
                    self.game_touch.remove(&c.id());
                }
                _ if kind.is_game() => {
                    let touch = GameTouch { seq, tick, by: Arc::clone(&by), path: c.path().to_owned() };
                    self.game_touch.insert(c.id(), touch);
                }
                _ => {}
            }
        }
        let entry = Entry {
            seq,
            tick,
            by,
            via: via.or(w.via).map(|v| self.intern(v)),
            session,
            kind,
            changes,
            next_id,
            undoes: Vec::new(),
            undone_by: None,
            module: None,
            security: None,
            call: specula_core::trace::Ctx::current().call,
            ids,
            bytes,
        };
        crate::trace_sink::note_journal(entry.call, seq);
        if kind.is_game() {
            self.game.push(entry);
        } else {
            self.agents.push(entry);
        }
        // Entries the rings dropped hold no text any more: their pairs go (so the list is bounded
        // by the rings, however small the texts).
        while let Some(&(old, b)) = self.file_texts.front() {
            if self.get(old).is_some() {
                break;
            }
            self.file_texts.pop_front();
            self.file_bytes -= b;
        }
        while let Some(&(old, b)) = self.file_blobs.front() {
            if self.get(old).is_some_and(|e| e.changes.iter().any(|c| c.file_blob_bytes() > 0)) {
                break;
            }
            self.file_blobs.pop_front();
            self.blob_bytes -= b;
        }
        if blob_bytes > 0 {
            self.file_blobs.push_back((seq, blob_bytes));
            self.blob_bytes += blob_bytes;
            while self.blob_bytes > self.blob_budget {
                let Some((old, b)) = self.file_blobs.pop_front() else { break };
                self.blob_bytes -= b;
                if let Some(e) = self.get_mut(old) {
                    e.changes.iter_mut().for_each(Change::drop_file_text);
                }
            }
        }
        if file_bytes > 0 {
            self.file_texts.push_back((seq, file_bytes));
            self.file_bytes += file_bytes;
            while self.file_bytes > self.file_budget {
                let Some((old, b)) = self.file_texts.pop_front() else { break };
                self.file_bytes -= b;
                if let Some(e) = self.get_mut(old) {
                    e.changes.iter_mut().for_each(Change::drop_file_text);
                }
            }
        }
        seq
    }

    /// File text held now, and its budget (see [`MAX_FILE_TEXT_BYTES`]).
    pub fn file_text(&self) -> (usize, usize) {
        (self.file_bytes, self.file_budget)
    }

    /// Entries holding file text (bounded by the rings).
    pub fn file_text_entries(&self) -> usize {
        self.file_texts.len()
    }

    /// Binary content kept file changes name, and its budget (see [`MAX_FILE_BLOB_BYTES`]).
    pub fn file_blobs(&self) -> (u64, u64) {
        (self.blob_bytes, self.blob_budget)
    }

    /// Every binary file pointer a kept file change holds (what undo and `project_read
    /// {version}` may still need from the content store), bounded by the entries holding them.
    pub fn blob_pointers(&self) -> Vec<Arc<str>> {
        let mut out = Vec::new();
        for (seq, _) in &self.file_blobs {
            let Some(e) = self.get(*seq) else { continue };
            for c in &e.changes {
                if let Change::File { before, after, kept: true, .. } = c {
                    out.extend([before, after].into_iter().flatten().filter(|f| f.kind.is_binary()).map(|f| Arc::clone(&f.text)));
                }
            }
        }
        out
    }

    #[cfg(test)]
    pub(crate) fn set_blob_budget(&mut self, bytes: u64) {
        self.blob_budget = bytes;
    }

    #[cfg(test)]
    pub(crate) fn set_file_budget(&mut self, bytes: usize) {
        self.file_budget = bytes;
    }

    /// Records a game's changes, coalesced to one change per entity (see [`coalesce`]); nothing
    /// is recorded when they cancel out and leave the id counter alone. Returns the entry's id.
    pub fn append_game(
        &mut self,
        tick: u64,
        game: &str,
        via: Option<&str>,
        kind: Kind,
        changes: Vec<Change>,
        next_id: u64,
    ) -> Option<u64> {
        if changes.is_empty() {
            return None;
        }
        let changes = coalesce(changes);
        self.append_snapshot(tick, game, via, kind, changes, next_id)
    }

    /// Records a game's changes that are already one per entity (a
    /// [`Recording::Snapshot`] take); nothing when there are none and the id counter didn't move.
    pub fn append_snapshot(
        &mut self,
        tick: u64,
        game: &str,
        via: Option<&str>,
        kind: Kind,
        changes: Vec<Change>,
        next_id: u64,
    ) -> Option<u64> {
        if changes.is_empty() && self.next_id_seen >= next_id {
            return None;
        }
        Some(self.append(tick, game, via, kind, changes, next_id))
    }

    /// Records a module event ([`Kind::Module`]) by `by` (the agent that loaded or unloaded it, or
    /// the module itself when it was disabled), with `via` the agent whose call caused it. Kept
    /// with agents' entries, so a busy game never pushes them out. Returns the entry's id.
    pub fn append_module<'w>(&mut self, by: impl Into<Writer<'w>>, via: Option<&str>, event: ModuleEvent, next_id: u64) -> u64 {
        let tick = event.tick;
        let seq = self.append(tick, by, via, Kind::Module, Vec::new(), next_id);
        let extra = std::mem::size_of::<ModuleEvent>() + event.module.len();
        if let Some(e) = self.agents.get_mut(seq) {
            e.bytes += extra;
            e.module = Some(Box::new(event));
            self.agents.bytes += extra;
        }
        seq
    }

    /// Records what the input monitor did ([`Kind::Security`]) as `by`: no world changes, kept
    /// with agents' entries. `record` is a small object (bounded by the caller). Returns its id.
    pub fn append_security<'w>(&mut self, tick: u64, by: impl Into<Writer<'w>>, record: Json, next_id: u64) -> u64 {
        let seq = self.append(tick, by, None, Kind::Security, Vec::new(), next_id);
        let extra = std::mem::size_of::<Json>() + record.to_string().len();
        if let Some(e) = self.agents.get_mut(seq) {
            e.bytes += extra;
            e.security = Some(Box::new(record));
            self.agents.bytes += extra;
        }
        seq
    }

    pub fn get(&self, seq: u64) -> Option<&Entry> {
        self.agents.get(seq).or_else(|| self.game.get(seq))
    }

    fn get_mut(&mut self, seq: u64) -> Option<&mut Entry> {
        match self.agents.get_mut(seq) {
            Some(e) => Some(e),
            None => self.game.get_mut(seq),
        }
    }

    /// Every entry kept, oldest first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> + '_ {
        merged(self.agents.entries.iter(), self.game.entries.iter(), false)
    }

    pub fn len(&self) -> usize {
        self.agents.entries.len() + self.game.entries.len()
    }

    /// Entries with ids after `seq`, oldest first; the hosted game's only with `game`.
    pub fn entries_after(&self, seq: u64, game: bool) -> impl Iterator<Item = &Entry> + '_ {
        let game = self.game.from(seq.saturating_add(1)).take(if game { usize::MAX } else { 0 });
        merged(self.agents.from(seq.saturating_add(1)), game, false)
    }

    /// Entries with ids up to `seq`, newest first; the hosted game's only with `game` (the
    /// editor's journal timeline pages back from the newest).
    pub fn entries_upto_rev(&self, seq: u64, game: bool) -> impl Iterator<Item = &Entry> + '_ {
        let g = self.game.upto_rev(seq).take(if game { usize::MAX } else { 0 });
        merged(self.agents.upto_rev(seq), g, true)
    }

    /// Entries that touched entity `id`, newest first, examining at most `scan` entries.
    pub fn touching(&self, id: u64, scan: usize) -> impl Iterator<Item = &Entry> + '_ {
        merged(self.agents.upto_rev(u64::MAX), self.game.upto_rev(u64::MAX), true).take(scan).filter(move |e| e.touches(id))
    }

    /// The first trace tick whose incoming changes are all still kept: a trace tick `T` holds the
    /// entries stamped `T - 1`, so it is the newest tick of any evicted entry (in either ring)
    /// plus 2. 0 while nothing was evicted. A tick partly evicted is never reported complete.
    pub fn complete_from_tick(&self) -> u64 {
        [&self.agents, &self.game].into_iter().filter_map(|r| r.evicted_tick.map(|t| t + 2)).max().unwrap_or(0)
    }

    /// The world the entries apply to (empty, or the world as loaded).
    pub fn base(&self) -> &World {
        &self.base
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The id the next entry appended will have.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The newest entry's id (0 before the first).
    pub fn last_seq(&self) -> u64 {
        self.next_seq - 1
    }

    /// The oldest entry kept.
    fn oldest_kept(&self) -> Option<u64> {
        self.entries().next().map(|e| e.seq)
    }

    /// Whether every entry since the base is still here, so [`Journal::replay`] can rebuild the
    /// world from the base.
    pub fn replayable(&self) -> bool {
        self.agents.evicted == 0 && self.game.evicted == 0
    }

    pub fn base_hash(&self) -> u64 {
        self.base_hash
    }

    /// The world rebuilt by applying every entry to the base (`None` once entries were evicted).
    pub fn replay(&self) -> Option<World> {
        self.replayable().then(|| {
            let mut w = replay(self.base.clone(), self.entries());
            w.replay_next_id(self.next_id_seen);
            w
        })
    }

    /// A replay done a few entries at a time ([`Journal::replay_step`]): the base world now, and
    /// the entries up to the newest now (`None` once entries were evicted). The trace's idle
    /// spot-check runs it so no single step holds the engine thread (docs/design/TRACE.md).
    pub fn replay_begin(&self) -> Option<ReplayRun> {
        self.replayable().then(|| {
            let mut world = self.base.clone();
            world.set_recording(Recording::Off);
            ReplayRun { world, done: 0, change: 0, target: self.last_seq(), next_id: self.next_id_seen, instance: self.instance, rebases: self.rebases }
        })
    }

    /// Where a replay begun later must stop to give the state now: the newest entry and the id
    /// counter (`world_hash {verify}` takes it at its call and begins when a replay slot is free).
    pub fn replay_point(&self) -> (u64, u64) {
        (self.last_seq(), self.next_id_seen)
    }

    /// [`Journal::replay_begin`] towards an earlier [`Journal::replay_point`].
    pub fn replay_begin_at(&self, (target, next_id): (u64, u64)) -> Option<ReplayRun> {
        self.replayable().then(|| {
            let mut world = self.base.clone();
            world.set_recording(Recording::Off);
            ReplayRun { world, done: 0, change: 0, target, next_id, instance: self.instance, rebases: self.rebases }
        })
    }

    /// Entities in the journal's base world (what [`Journal::replay_begin`] copies in one go).
    pub fn base_entities(&self) -> usize {
        self.base.len()
    }

    /// Applies up to `max` more changes of `run` (an entry with many changes, a 1,000-spawn
    /// batch, is split across steps; an entry with none counts as one): `Ok(true)` once it
    /// reached its target (the world is then the journal's state when the run began), `Err` when
    /// the journal it started from is gone (rebased, or entries it needs were evicted).
    pub fn replay_step(&self, run: &mut ReplayRun, max: usize) -> Result<bool, &'static str> {
        if run.instance != self.instance || run.rebases != self.rebases {
            return Err("the journal was rebased");
        }
        if !self.replayable() {
            return Err("entries were evicted");
        }
        let mut budget = max.max(1);
        while budget > 0 {
            let Some(e) = self.entries_after(run.done, true).next().filter(|e| e.seq <= run.target) else {
                run.world.replay_next_id(run.next_id);
                return Ok(true);
            };
            let rest = e.changes.get(run.change..).unwrap_or_default();
            let take = rest.len().min(budget);
            for c in &rest[..take] {
                run.world.apply_after(c, &e.by);
            }
            budget = budget.saturating_sub(take.max(1));
            run.change += take;
            if run.change >= e.changes.len() {
                run.world.replay_next_id(e.next_id);
                run.done = e.seq;
                run.change = 0;
            }
        }
        let more = self.entries_after(run.done, true).next().is_some_and(|e| e.seq <= run.target);
        if !more {
            run.world.replay_next_id(run.next_id);
        }
        Ok(!more)
    }

    /// Notes the world's id counter after something that used ids without an entry (a rejected
    /// command): replay must end past them too.
    pub fn note_next_id(&mut self, next_id: u64) {
        self.next_id_seen = self.next_id_seen.max(next_id);
    }

    /// The highest next id noted (tests).
    #[cfg(test)]
    pub(crate) fn next_id_noted(&self) -> u64 {
        self.next_id_seen
    }

    /// Sizes and bounds, for engine_info and world_hash.
    pub fn stats_json(&self) -> Json {
        Json::obj([
            ("first_id", Json::from(self.oldest_kept())),
            ("last_id", Json::from(self.last_seq())),
            ("agent_entries", Json::from(self.agents.entries.len())),
            ("game_entries", Json::from(self.game.entries.len())),
            ("approx_bytes", Json::from(self.agents.bytes + self.game.bytes)),
            ("evicted", Json::from(self.agents.evicted + self.game.evicted)),
            ("replayable", Json::from(self.replayable())),
            ("base", Json::from(self.base_label.as_str())),
            ("base_hash", Json::from(hex(self.base_hash))),
        ])
    }

    /// Entries matching `q`, newest first, one page at a time.
    pub fn history(&self, q: &HistoryQuery) -> Json {
        let mut items = Vec::new();
        let (mut bytes, mut scanned, mut next, mut more) = (0, 0, None, false);
        let newest = q.before.map_or(u64::MAX, |b| b.saturating_sub(1));
        let only_game = !q.kinds.is_empty() && q.kinds.iter().all(|k| k.is_game());
        let no_game = !q.kinds.is_empty() && q.kinds.iter().all(|k| !k.is_game());
        let agents = self.agents.upto_rev(newest).take(if only_game { 0 } else { usize::MAX });
        let game = self.game.upto_rev(newest).take(if no_game { 0 } else { usize::MAX });
        let mut last = None;
        for e in merged(agents, game, true) {
            if scanned == MAX_SCAN {
                // Stop examining; resume from here next time.
                more = true;
                next = last;
                break;
            }
            scanned += 1;
            last = Some(e.seq);
            let matches = q.agent.as_deref().is_none_or(|a| &*e.by == a || e.via.as_deref() == Some(a))
                && q.entity.is_none_or(|id| e.touches(id))
                && q.tick_from.is_none_or(|t| e.tick >= t)
                && q.tick_to.is_none_or(|t| e.tick <= t)
                && (q.kinds.is_empty() || q.kinds.contains(&e.kind))
                && q.path_prefix.as_deref().is_none_or(|p| e.matches_path(p));
            if !matches {
                continue;
            }
            let shown = items.last().and_then(|i: &Json| i.get("id")).and_then(Json::as_u64);
            if items.len() == q.limit {
                more = true;
                next = shown;
                break;
            }
            let item = e.to_json(q.detail, q.path_prefix.as_deref());
            let size = item.to_string().len();
            if !items.is_empty() && bytes + size > MAX_RESPONSE_BYTES {
                more = true;
                next = shown;
                break;
            }
            bytes += size;
            items.push(item);
        }
        Json::obj([
            ("entries", Json::Arr(items)),
            ("next_cursor", Json::from(if more { next } else { None })),
            ("oldest_kept", Json::from(self.oldest_kept())),
            ("evicted", Json::from(self.agents.evicted + self.game.evicted)),
        ])
    }

    /// Changes after `q.since`, oldest first, flattened (one item per change), with the cursor to
    /// pass next time. When changes after the cursor were dropped (journal bounds, or a
    /// world_load) the answer says `gap: true`: re-read the world (world_query) and carry on.
    pub fn changes(&self, q: &ChangesQuery) -> Json {
        Json::parse(&self.changes_text(q)).expect("valid JSON")
    }

    /// [`Journal::changes`] as compact JSON text, written directly: agents poll the feed often,
    /// so each item is serialized once.
    pub fn changes_text(&self, q: &ChangesQuery) -> String {
        let mut at = q.since;
        let gap = at.seq <= self.agents.lost_upto || (q.game && at.seq <= self.game.lost_upto);
        if at.seq > self.next_seq {
            at = Cursor { seq: self.next_seq, index: 0 };
        }
        let mut out = String::from("{\"changes\":[");
        let mut count = 0;
        let mut more = false;
        let game = self.game.from(at.seq).take(if q.game { usize::MAX } else { 0 });
        'outer: for e in merged(self.agents.from(at.seq), game, false) {
            if e.seq > at.seq {
                at = Cursor { seq: e.seq, index: 0 };
            }
            // The entry's shared fields, written once.
            let tail = format!(",\"seq\":{},\"tick\":{},\"by\":{}}}", e.seq, e.tick, Json::from(&*e.by));
            while let Some(c) = e.changes.get(at.index) {
                if count == q.limit {
                    more = true;
                    break 'outer;
                }
                if q.path_prefix.as_deref().is_none_or(|p| change_under(c, p)) {
                    let item = change_json(c).to_string();
                    if count > 0 && out.len() + item.len() + tail.len() > MAX_RESPONSE_BYTES {
                        more = true;
                        break 'outer;
                    }
                    if count > 0 {
                        out.push(',');
                    }
                    out.push_str(&item[..item.len() - 1]); // without its closing brace
                    out.push_str(&tail);
                    count += 1;
                }
                at.index += 1;
            }
            at = Cursor { seq: e.seq + 1, index: 0 };
        }
        if !more {
            at = Cursor { seq: self.next_seq.max(at.seq), index: 0 };
        }
        out.push_str(&format!(
            "],\"next\":{},\"more\":{more},\"gap\":{gap},\"last_id\":{}}}",
            Json::from(at.token()),
            self.last_seq()
        ));
        out
    }

    /// Undoes entries (see [`UndoRequest`]) on `world`, newest first and all or nothing; the
    /// undo is journaled as one entry by `by` at `tick`. `check` vets the resulting changes
    /// before they are kept (the engine checks claims there); an error rolls everything back.
    ///
    /// `world` must have no changes pending.
    pub fn undo<'w>(
        &mut self,
        world: &mut World,
        tick: u64,
        by: impl Into<Writer<'w>>,
        req: &UndoRequest,
        check: Option<&mut Check>,
    ) -> Result<Undone, WorldError> {
        let by: Writer = by.into();
        let authority = crate::authority::of_writer_name(by.name)
            .map(crate::authority::WriterAuthority::from_authority)
            .unwrap_or(crate::authority::WriterAuthority::Unverified);
        self.undo_with_authority(world, tick, by, authority, req, check)
    }

    /// [`Journal::undo`] carrying the undoer's engine-verified [`crate::authority::WriterAuthority`]
    /// onto any restored [`crate::project::ProjectFile`].
    pub fn undo_with_authority<'w>(
        &mut self,
        world: &mut World,
        tick: u64,
        by: impl Into<Writer<'w>>,
        authority: crate::authority::WriterAuthority,
        req: &UndoRequest,
        check: Option<&mut Check>,
    ) -> Result<Undone, WorldError> {
        let by: Writer = by.into();
        let targets = self.select(by, req)?;
        if !req.force {
            self.check_conflicts(world, by, &targets)?;
        } else {
            // Force never reaches past later changes to taste state (undoing your own gallery's
            // creation must not erase the owner's picks made since).
            let taste: Vec<u64> = targets.iter().copied().filter(|&s| self.get(s).is_some_and(Entry::touches_taste)).collect();
            self.check_conflicts(world, by, &taste)?;
        }
        let mark = world.mark();
        let previous = world.recording();
        world.set_recording(Recording::Full);
        let mut result = Ok(());
        let mut restored_refs: Vec<(u64, String, u64)> = Vec::new();
        for &seq in &targets {
            let entry = self.get(seq).expect("selected above");
            if let Err(e) = undo_entry(world, entry, by.name, authority, req.force, &mut restored_refs) {
                result = Err(e.with("entry", seq));
                break;
            }
        }
        // Validate cross-entity refs (`skin_host`, `parent_socket`, `interactions`) ONCE after all
        // restored/modified entities are back in the world so subtree/batch deletes where a
        // referencing entity sorts before its target (e.g. `/scene/armor` -> `/scene/hero`)
        // undo cleanly, while genuinely dangling refs or live cycles still roll back atomically.
        if result.is_ok() {
            for (id, path, seq) in &restored_refs {
                if let Some(e) = world.get(*id) {
                    if let Err(err) = world.check_entity_refs_of(e) {
                        result = Err(err.with("restoring", path.as_str()).with("entry", *seq));
                        break;
                    }
                }
            }
        }
        match (&result, check) {
            // Step by step: an undo of several changes must not hide what an earlier one did.
            (Ok(()), Some(check)) => result = world.recheck_steps(mark, check),
            (Ok(()), None) => {}
            (Err(_), _) => world.rollback_to(mark),
        }
        if let Err(e) = result {
            world.set_recording(previous);
            self.note_next_id(world.next_id());
            return Err(e);
        }
        world.set_recording(previous);
        let changes = world.take_changes();
        let count = changes.len();
        // Mark the targets first: appending may evict old entries.
        let seq = self.next_seq;
        for &t in &targets {
            let redone = self.get(t).map(|e| e.undoes.clone()).unwrap_or_default();
            if let Some(e) = self.get_mut(t) {
                e.undone_by = Some(seq);
            }
            // Undoing an undo redoes what it undid.
            for r in redone {
                if let Some(e) = self.get_mut(r) {
                    e.undone_by = None;
                }
            }
        }
        let appended = self.append(tick, by, None, Kind::Undo, changes, world.next_id());
        debug_assert_eq!(appended, seq);
        if let Some(e) = self.get_mut(seq) {
            e.undoes = targets.clone();
        }
        Ok(Undone { seq, undone: targets, changes: count })
    }

    /// The entries an undo request names, newest first.
    fn select(&self, by: Writer, req: &UndoRequest) -> Result<Vec<u64>, WorldError> {
        let mut targets = Vec::new();
        match &req.ids {
            Some(ids) => {
                for &seq in ids {
                    let Some(e) = self.get(seq) else {
                        let err = if seq > self.last_seq() || seq == 0 {
                            WorldError::new("not_found", format!("there is no journal entry {seq}"))
                        } else {
                            WorldError::new(
                                "too_old",
                                format!("journal entry {seq} is no longer kept (the journal keeps the newest entries only)"),
                            )
                        };
                        return Err(err.with("entry", seq).with("oldest_kept", Json::from(self.oldest_kept())));
                    };
                    // Cameras are personal views and belong to agent names (not sessions): their
                    // owner undoes them, from any session; nobody else, not even by force.
                    let mut owners = e.changes.iter().filter_map(|c| match c {
                        Change::Camera { owner, .. } => Some(owner.as_str()),
                        _ => None,
                    });
                    let cameras = e.changes.iter().any(|c| matches!(c, Change::Camera { .. }));
                    if let Some(other) = owners.find(|o| *o != by.name) {
                        return Err(WorldError::new(
                            "not_yours",
                            format!("journal entry {seq} changed {other}'s cameras; only they change their cameras"),
                        )
                        .with("entry", seq)
                        .with("by", &*e.by));
                    }
                    // Taste state (the human's picks) belongs to whoever made each entry: nobody
                    // else undoes it, not even by force (taste review 2: a forced world_undo
                    // erased the owner's pick).
                    if !e.is_by(by) && e.touches_taste() {
                        return Err(WorldError::new(
                            "not_yours",
                            format!("journal entry {seq} changed taste state (the human's picks); only its maker undoes it, never by force"),
                        )
                        .with("entry", seq)
                        .with("by", &*e.by));
                    }
                    if !e.is_by(by) && !req.force && !cameras {
                        let who = if &*e.by == by.name {
                            format!("{} in another session", e.by)
                        } else {
                            e.by.to_string()
                        };
                        return Err(WorldError::new(
                            "not_yours",
                            format!("journal entry {seq} was made by {who}; pass force: true to undo someone else's change"),
                        )
                        .with("entry", seq)
                        .with("by", &*e.by));
                    }
                    if let Some(u) = e.undone_by {
                        return Err(WorldError::new("already_undone", format!("journal entry {seq} was already undone by entry {u}"))
                            .with("entry", seq)
                            .with("undone_by", u));
                    }
                    if e.kind == Kind::Module {
                        return Err(WorldError::new(
                            "not_undoable",
                            format!(
                                "journal entry {seq} records module code (a load, reload, unload or disable), not a world change: \
                                 load the build you want with logic_reload or logic_build instead"
                            ),
                        )
                        .with("entry", seq));
                    }
                    if !e.undoable() {
                        return Err(WorldError::new(
                            "not_undoable",
                            format!("journal entry {seq} ({}) kept no previous state: game updates are replay-only", e.kind.name()),
                        )
                        .with("entry", seq));
                    }
                    if !targets.contains(&seq) {
                        targets.push(seq);
                    }
                }
                targets.sort_unstable_by(|a, b| b.cmp(a));
            }
            None => {
                targets = self
                    .agents
                    .entries
                    .iter()
                    .rev()
                    // Camera changes are undone by id only: "undo my last change" means the world.
                    .filter(|e| e.is_by(by) && e.undone_by.is_none() && !matches!(e.kind, Kind::Undo | Kind::Camera) && e.undoable())
                    .take(req.count)
                    .map(|e| e.seq)
                    .collect();
            }
        }
        if targets.is_empty() {
            return Err(WorldError::new(
                "nothing_to_undo",
                format!("{} has no undoable changes in the journal from this session", by.name),
            )
            .with("agent", by.name));
        }
        Ok(targets)
    }

    /// Refuses when someone else (another agent, or the game) changed what an entry touched
    /// after it, or something now below an entity it spawned.
    fn check_conflicts(&self, world: &World, by: Writer, targets: &[u64]) -> Result<(), WorldError> {
        let conflict = |seq: u64, id: u64, path: &str, later: u64, later_by: &str, later_tick: u64| {
            WorldError::new(
                "undo_conflict",
                format!(
                    "{later_by} changed {} later (journal entry {later}, tick {later_tick}); undoing entry {seq} would \
                     overwrite it. Pass force: true to undo anyway",
                    if id == 0 { "the environment" } else { path },
                ),
            )
            .with("entry", seq)
            .with("entity", id)
            .with("path", path)
            .with("later_entry", later)
            .with("later_by", later_by)
            .with("later_tick", later_tick)
        };
        for &seq in targets {
            let e = self.get(seq).expect("selected");
            let mut ids: BTreeSet<u64> = e.ids.iter().copied().collect();
            for c in &e.changes {
                if let Change::Spawn { after, .. } = c {
                    ids.extend(world.subtree_children_first(after.id));
                }
            }
            for &id in &ids {
                if let Some(g) = self.game_touch.get(&id).filter(|g| g.seq > seq && !(by.session.is_none() && &*g.by == by.name)) {
                    let mut err = conflict(seq, id, &g.path, g.seq, &g.by, g.tick);
                    if &*g.by == crate::nav::AGENT || &*g.by == crate::physics::AGENT {
                        err = err.with(
                            "hint",
                            format!("{} moves it every tick, so this stays refused: force: true undoes the entry and puts the entity back where it was then", g.by),
                        );
                    }
                    return Err(err);
                }
            }
            for later in self.agents.from(seq + 1) {
                if later.is_by(by) || targets.contains(&later.seq) {
                    continue;
                }
                let hit = if later.ids.len() < ids.len() {
                    later.ids.iter().find(|id| ids.contains(id)).copied()
                } else {
                    ids.iter().find(|id| later.touches(**id)).copied()
                };
                if let Some(id) = hit {
                    let path = later.changes.iter().find(|c| c.id() == id).map_or("", |c| c.path());
                    return Err(conflict(seq, id, path, later.seq, &later.by, later.tick));
                }
            }
        }
        Ok(())
    }
}

/// Puts back the state before each of `entry`'s changes, newest change first.
fn undo_entry(
    world: &mut World,
    entry: &Entry,
    by: &str,
    authority: crate::authority::WriterAuthority,
    force: bool,
    restored_refs: &mut Vec<(u64, String, u64)>,
) -> Result<(), WorldError> {
    let by: Arc<str> = Arc::from(by);
    // A restored entity is a new version of whatever is there now, and of anything it was
    // before it was deleted (a version never names two states: caches key on them).
    let restore = |world: &World, before: &Entity| -> Entity {
        let mut e = before.clone();
        e.version = world.version_floor(e.id).max(before.version) + 1;
        e.modified_by = Arc::clone(&by);
        e
    };
    for change in entry.changes.iter().rev() {
        match change {
            Change::Spawn { after, path } => {
                if world.get(after.id).is_none() {
                    continue; // already gone
                }
                // Transient children (the hosted game's presentation) don't count: they go with it.
                if world.has_persistent_children(after.id) && !force {
                    return Err(WorldError::new(
                        "has_children",
                        format!("{path} has children added since; undo those first, or pass force: true to remove them too"),
                    )
                    .with("path", path.as_str())
                    .with("id", after.id));
                }
                let ids = world.subtree_children_first(after.id);
                let removed_set: std::collections::BTreeSet<u64> = ids.iter().copied().collect();
                world.clear_inbound_refs(&removed_set, Some(&by), false);
                for id in ids {
                    world.remove_raw(id);
                }
            }
            Change::Set { before: Some(before), path, .. } => {
                if world.get(before.id).is_none() && !force {
                    return Err(WorldError::new(
                        "gone",
                        format!("{path} was deleted since; pass force: true to bring back its earlier state"),
                    )
                    .with("path", path.as_str())
                    .with("id", before.id));
                }
                let e = restore(world, before);
                let id = e.id;
                world.check_put(&e)?;
                world.put_raw(e);
                restored_refs.push((id, path.clone(), entry.seq));
            }
            Change::Set { before: None, .. } | Change::Pose { .. } => {
                return Err(WorldError::new("not_undoable", "this entry kept no previous state"));
            }
            Change::Delete { before, path } => {
                if world.get(before.id).is_some() {
                    continue; // already back
                }
                let e = restore(world, before);
                let id = e.id;
                world.check_put(&e).map_err(|err| err.with("restoring", path.as_str()))?;
                world.put_raw(e);
                restored_refs.push((id, path.clone(), entry.seq));
            }
            Change::Env { before, .. } => world.replace_env(**before),
            Change::Camera { owner, name, before, .. } => {
                // A restored camera is a new version of whatever is there now, within the limits.
                let current = world.cameras().get(owner).and_then(|c| c.get(name)).map_or(0, |c| c.version);
                let restored = before.as_deref().map(|b| crate::cameras::NamedCamera { version: current.max(b.version) + 1, ..b.clone() });
                world.restore_camera(owner, name, restored)?;
            }
            Change::File { path, kept: false, .. } => {
                return Err(WorldError::new(
                    "too_old",
                    format!("{path}: this change's text is no longer kept (project file text has its own journal budget; the oldest goes first): project_write the text you want instead"),
                )
                .with("path", path.as_str()));
            }
            Change::File { path, before, import, .. } => {
                let p = crate::project::project_path_of(path).unwrap_or(path);
                if *import && before.is_none() {
                    return Err(WorldError::new(
                        "not_undoable",
                        format!("{p} was imported from disk (made outside the engine, or mounted); undoing that would delete a file nobody made here: project_delete removes it on purpose"),
                    )
                    .with("path", path.as_str()));
                }
                // A restored file is a new version of whatever is (or was) there, within the store's limits.
                let current = world.file_version_floor(p);
                let restored = before.as_deref().map(|b| crate::project::ProjectFile { version: current.max(b.version) + 1, modified_by: Arc::clone(&by), modified_authority: authority, ..b.clone() });
                if let Some(f) = &restored {
                    crate::project::room_for(world.files(), p, f.kind, f.text.len())?;
                }
                world.put_file_raw(p, restored, false);
            }
        }
    }
    Ok(())
}

/// Folds a game's changes to at most one per entity, in the order each entity was first
/// touched: spawn + sets → one spawn of the final state; sets → one set (first `before`, last
/// `after`); anything + delete → one delete (a spawn + delete leaves nothing); environment edits
/// → one. Replaying the result gives the same world as replaying the originals.
pub fn coalesce(changes: Vec<Change>) -> Vec<Change> {
    if changes.len() < 2 {
        return changes;
    }
    // id → slot in `out` (ordered map: no hash iteration order anywhere).
    let mut slot: BTreeMap<u64, usize> = BTreeMap::new();
    let mut out: Vec<Option<Change>> = Vec::with_capacity(changes.len());
    for c in changes {
        let id = c.id();
        let Some(&i) = slot.get(&id) else {
            slot.insert(id, out.len());
            out.push(Some(c));
            continue;
        };
        let prev = out[i].take();
        out[i] = match (prev, c) {
            (None, c) => Some(c),
            (Some(Change::Spawn { .. }), Change::Set { path, after, .. }) => Some(Change::Spawn { path, after }),
            (Some(Change::Spawn { .. }), Change::Delete { .. }) => None,
            (Some(Change::Set { before, prev_path, .. }), Change::Set { path, prev_path: p2, after, .. }) => {
                let prev_path = prev_path.or(p2).filter(|p| *p != path);
                Some(Change::Set { path, prev_path, before, after })
            }
            (Some(Change::Set { before: Some(before), .. }), Change::Delete { path, .. }) => {
                Some(Change::Delete { path, before })
            }
            (Some(Change::Set { .. }), d @ Change::Delete { .. }) => Some(d),
            (Some(Change::Env { before, .. }), Change::Env { after, .. }) => Some(Change::Env { before, after }),
            // A pose on top of a full state is that state with the pose.
            (Some(Change::Spawn { mut after, .. }), Change::Pose { path, pose }) => {
                pose.apply_to(&mut after);
                Some(Change::Spawn { path, after })
            }
            (Some(Change::Set { before, prev_path, mut after, .. }), Change::Pose { path, pose }) => {
                pose.apply_to(&mut after);
                Some(Change::Set { path, prev_path, before, after })
            }
            // Anything after a delete (an id coming back) or other unusual sequences: keep the
            // latest state, which is what replay needs.
            (Some(_), c) => Some(c),
        };
    }
    out.into_iter().flatten().collect()
}

/// `base` with every entry's changes applied in order: their states afterwards and the id
/// counter. Applying an engine's journal to its base reproduces its world exactly.
pub fn replay<'a>(mut base: World, entries: impl IntoIterator<Item = &'a Entry>) -> World {
    base.set_recording(Recording::Off);
    for e in entries {
        for c in &e.changes {
            base.apply_after(c, &e.by);
        }
        base.replay_next_id(e.next_id);
    }
    base
}

/// A replay in progress ([`Journal::replay_begin`]).
pub struct ReplayRun {
    world: World,
    /// The last entry applied whole, the next change of the one after it, and the newest entry
    /// it replays to.
    done: u64,
    change: usize,
    target: u64,
    next_id: u64,
    instance: u64,
    rebases: u64,
}

impl ReplayRun {
    /// The replayed world (complete once [`Journal::replay_step`] said so).
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Entries applied so far, and the entry it replays to.
    pub fn progress(&self) -> (u64, u64) {
        (self.done, self.target)
    }

    /// The replayed world, once [`Journal::replay_step`] said done.
    pub fn into_world(self) -> World {
        self.world
    }
}

pub fn hex(h: u64) -> String {
    format!("{h:016x}")
}

/// Applies an agent's command to `world` with `check` vetting what it changed, then journals it.
/// On a failed command or check nothing changes (the world is rolled back). Returns the
/// command's result and the journal id (`None` when nothing changed).
pub fn commit<'w, T>(
    world: &mut World,
    journal: &mut Journal,
    tick: u64,
    by: impl Into<Writer<'w>>,
    kind: Kind,
    check: Option<&mut Check>,
    command: impl FnOnce(&mut World) -> Result<T, WorldError>,
) -> Result<(T, Option<u64>), WorldError> {
    let mark = world.mark();
    // Agents never create or change transient entities (the hosted game's presentation): those
    // changes would leave no trace in history, feed or undo.
    let out = command(world).and_then(|v| match transient_write(world, mark) {
        Some(e) => Err(e),
        None => Ok(v),
    });
    let out = match out {
        // Each change against the world as it was at that step: a later op can hide what an
        // earlier one did (a rename then a delete, two moves).
        Ok(v) => match check {
            Some(check) => world.recheck_steps(mark, check).map(|()| v),
            None => Ok(v),
        },
        Err(e) => {
            // Commands change nothing when they fail (batches roll themselves back); this is a
            // safety net.
            world.rollback_to(mark);
            Err(e)
        }
    };
    let out = out.inspect_err(|_| journal.note_next_id(world.next_id()))?;
    let changes = world.take_changes();
    let seq = (!changes.is_empty()).then(|| journal.append(tick, by, None, kind, changes, world.next_id()));
    Ok((out, seq))
}

/// The first change since `mark` that writes a transient entity on purpose: spawning or changing
/// one, or deleting one directly. (Deleting a saved entity removes the transient entities the game
/// hung under it; that is allowed.)
fn transient_write(world: &World, mark: crate::world::Mark) -> Option<WorldError> {
    let start = world.mark_changes(mark);
    let refuse = |path: &str, what: &str| {
        Some(
            WorldError::new(
                "transient_entity",
                format!(
                    "{path} is transient: presentation the hosted game owns and redraws from its own state; agents \
                     can't {what} it (change the game's state through its play_* tools instead)"
                ),
            )
            .with("path", path),
        )
    };
    for c in &world.pending_changes()[start..] {
        match c {
            Change::Spawn { after, path } if after.transient => return refuse(path, "create"),
            Change::Set { after, path, .. } if after.transient => return refuse(path, "change"),
            Change::Delete { before, path } if before.transient => {
                let swept = before.parent.is_some_and(|p| world.get(p).is_none());
                if !swept {
                    return refuse(path, "delete");
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{EntityKey, EnvPatch, Op, Shape, SpawnSpec, UpdateSpec};
    use specula_core::math::Vec3;

    fn no_check(_: &World, _: &Change) -> Result<(), WorldError> {
        Ok(())
    }

    fn live() -> (World, Journal) {
        let mut w = World::default();
        w.set_recording(Recording::Full);
        (w, Journal::default())
    }

    fn spec(path: &str) -> SpawnSpec {
        let mut s = SpawnSpec::new(Shape::Cube);
        let (parent, name) = path.rsplit_once('/').unwrap();
        s.name = Some(name.into());
        s.parent = (!parent.is_empty()).then(|| EntityKey::Path(parent.into()));
        s
    }

    fn spawn(w: &mut World, j: &mut Journal, by: &str, path: &str) -> u64 {
        commit(w, j, 0, by, Kind::Spawn, Some(&mut no_check), |w| w.spawn(spec(path), by).map(|e| e.id)).unwrap().0
    }

    fn set(w: &mut World, j: &mut Journal, by: &str, path: &str, change: UpdateSpec) -> Option<u64> {
        commit(w, j, 0, by, Kind::Set, Some(&mut no_check), |w| w.update(&EntityKey::Path(path.into()), change, by).map(|_| ()))
            .unwrap()
            .1
    }

    fn moved(x: f32) -> UpdateSpec {
        UpdateSpec { position: Some(Vec3::new(x, 0.0, 0.0)), ..Default::default() }
    }

    fn undo(w: &mut World, j: &mut Journal, by: &str, req: UndoRequest) -> Result<Undone, WorldError> {
        j.undo(w, 0, by, &req, Some(&mut no_check))
    }

    fn last(n: usize) -> UndoRequest {
        UndoRequest { ids: None, count: n, force: false }
    }

    fn batch(w: &mut World, j: &mut Journal, by: &str, ops: Vec<Op>) -> Result<Option<u64>, WorldError> {
        commit(w, j, 1, by, Kind::Batch, Some(&mut no_check), |w| w.apply_batch(ops, by).map_err(|(_, e)| e)).map(|(_, s)| s)
    }

    /// A tiny deterministic generator for the scripted scenarios.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    /// A world with an animation, saved and loaded on another engine clock: the journal's
    /// replay from the loaded base reproduces a crossfade set after the load, and undo restores
    /// the animation exactly (world time, not the clock, is what starts are in).
    #[test]
    fn replay_and_undo_across_a_load_keep_animations() {
        use crate::world::{AnimSpec, ModelSpec};
        let mut w = World::default();
        let id = w.spawn(SpawnSpec::model(ModelSpec::new("recipes/shambler.json")), "ann").unwrap().id;
        w.set_clock_s(6.0);
        w.update(&EntityKey::Id(id), UpdateSpec { anim: Some(Some(AnimSpec::new("walk"))), ..Default::default() }, "ann").unwrap();
        w.set_clock_s(6.5);
        let files = crate::persist::render(&w);
        let read = |f: &str| files.iter().find(|(n, _)| n == f).map(|(_, t)| t.clone()).ok_or_else(|| crate::persist::PersistError::new("not_found", f));
        let (mut loaded, _) = crate::persist::load_with(read).unwrap();
        loaded.adopt_clock(0.5);
        assert_eq!(loaded.state_hash(), w.state_hash());
        loaded.set_recording(Recording::Full);
        let mut j = Journal::default();
        j.rebase(&loaded, "world:t");
        let before = loaded.state_hash();
        let mut fade = AnimSpec::new("attack");
        fade.crossfade = 0.3;
        let path = loaded.path_of(id);
        set(&mut loaded, &mut j, "ann", &path, UpdateSpec { anim: Some(Some(fade)), ..Default::default() });
        let a = loaded.get(id).unwrap().anim.clone().unwrap();
        assert_eq!((a.start, a.from.as_ref().and_then(|f| f.start)), (Some(6.5), Some(6.0)), "on world time");
        assert_eq!(j.replay().unwrap().state_hash(), loaded.state_hash(), "replay from the loaded base");
        undo(&mut loaded, &mut j, "ann", last(1)).unwrap();
        assert_eq!(loaded.state_hash(), before, "undo restores the animation exactly");
    }

    #[test]
    fn replay_reproduces_every_kind_of_change() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/d1");
        spawn(&mut w, &mut j, "ann", "/d1/a");
        spawn(&mut w, &mut j, "bob", "/d2");
        set(&mut w, &mut j, "bob", "/d1/a", UpdateSpec { name: Some("b".into()), ..moved(3.0) });
        let reparent = UpdateSpec { parent: Some(Some(EntityKey::Path("/d2".into()))), ..Default::default() };
        set(&mut w, &mut j, "bob", "/d1/b", reparent);
        let ops = vec![Op::Spawn(spec("/d3")), Op::Spawn(spec("/d3/x")), Op::Set(EntityKey::Path("/d3/x".into()), moved(1.0))];
        batch(&mut w, &mut j, "carl", ops).unwrap();
        // A failing batch leaves no trace in the world or the journal.
        let bad = vec![Op::Spawn(spec("/d4")), Op::Delete(EntityKey::Path("/nope".into()), None)];
        assert!(batch(&mut w, &mut j, "carl", bad).is_err());
        let env = EnvPatch { exposure: Some(2.0), ..Default::default() };
        commit(&mut w, &mut j, 2, "ann", Kind::Env, Some(&mut no_check), |w| w.set_env(&env)).unwrap();
        let del = |w: &mut World| w.delete(&EntityKey::Path("/d3".into()), None).map(|_| ());
        commit(&mut w, &mut j, 2, "ann", Kind::Delete, Some(&mut no_check), del).unwrap();
        undo(&mut w, &mut j, "ann", last(1)).unwrap(); // the delete comes back
        assert!(w.find_path("/d3/x").is_ok());
        let replayed = j.replay().unwrap();
        assert_eq!(replayed.state_hash(), w.state_hash());
        assert_eq!(replayed.len(), w.len());
        assert_eq!(replayed.next_id(), w.next_id());
        assert_eq!(replayed.find_path("/d2/b"), w.find_path("/d2/b"));
    }

    /// Transient entities (game presentation) never reach the journal, whoever writes them, and
    /// replay still reproduces the persistent world's hash.
    #[test]
    fn transient_changes_are_never_journaled() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/enemies");
        let transient = |path: &str| SpawnSpec { transient: true, ..spec(path) };
        // The game (in process, outside agents' commits) spawns and moves its presentation.
        w.set_recording(Recording::Snapshot);
        let id = w.spawn(transient("/enemies/e1"), "game").unwrap().id;
        w.set_recording(Recording::Full);
        assert_eq!(j.append_snapshot(0, "game", None, Kind::GameTick, w.take_changes(), w.next_id()), None);
        for tick in 1..50 {
            w.set_recording(Recording::Snapshot);
            w.update(&EntityKey::Id(id), moved(tick as f32), "game").unwrap();
            w.spawn(transient(&format!("/enemies/fx{tick}")), "game").unwrap();
            w.set_recording(Recording::Full);
            assert_eq!(j.append_snapshot(tick, "game", None, Kind::GameTick, w.take_changes(), w.next_id()), None);
        }
        assert_eq!(j.len(), 1, "no entry at all for the game's presentation");
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
        // Agents can't create, change or delete it (it would leave no trace); nothing changes.
        let before = (w.len(), w.revision());
        let s = transient("/enemies/e2");
        let e = commit(&mut w, &mut j, 0, "ann", Kind::Spawn, Some(&mut no_check), |w| w.spawn(s, "ann").map(|_| ())).unwrap_err();
        assert_eq!(e.code, "transient_entity");
        let under = spec("/enemies/e1/hat"); // inherits transient from its parent
        assert_eq!(commit(&mut w, &mut j, 0, "ann", Kind::Spawn, None, |w| w.spawn(under, "ann").map(|_| ())).unwrap_err().code, "transient_entity");
        let mv = |w: &mut World| w.update(&EntityKey::Id(id), moved(9.0), "ann").map(|_| ());
        assert_eq!(commit(&mut w, &mut j, 0, "ann", Kind::Set, None, mv).unwrap_err().code, "transient_entity");
        let del = |w: &mut World| w.delete(&EntityKey::Id(id), None).map(|_| ());
        assert_eq!(commit(&mut w, &mut j, 0, "ann", Kind::Delete, None, del).unwrap_err().code, "transient_entity");
        assert_eq!((w.len(), w.get(id).unwrap().position.x), (before.0, 49.0));
        // Undoing ann's spawn of /enemies removes the game's presentation under it (it doesn't
        // count as "children added since"), and deleting a saved parent sweeps it too.
        undo(&mut w, &mut j, "ann", last(1)).unwrap();
        assert!(w.find_path("/enemies").is_err() && w.get(id).is_none() && w.transient_len() == 0);
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
        spawn(&mut w, &mut j, "ann", "/camp");
        w.spawn(transient("/camp/fire"), "game").unwrap();
        w.take_changes();
        let del = |w: &mut World| w.delete(&EntityKey::Path("/camp".into()), None).map(|_| ());
        let (_, seq) = commit(&mut w, &mut j, 0, "ann", Kind::Delete, None, del).unwrap();
        assert_eq!(j.get(seq.unwrap()).unwrap().changes.len(), 1, "only the saved entity is journaled");
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
    }

    #[test]
    fn coalesced_game_ticks_replay_like_the_originals() {
        // Random game-style edits: spawns, moves, renames (including swaps), reparents, deletes.
        let mut rng = Lcg(7);
        let (mut w, mut j) = live();
        let mut plain = World::default();
        for tick in 0..80u64 {
            w.set_recording(Recording::Snapshot);
            for _ in 0..rng.next(12) {
                let ids: Vec<u64> = w.entities().map(|e| e.id).collect();
                let pick = |rng: &mut Lcg| ids[rng.next(ids.len() as u64) as usize];
                match (rng.next(8), ids.is_empty()) {
                    (0..=2, _) | (_, true) => {
                        let mut s = SpawnSpec::new(Shape::Cube);
                        if !ids.is_empty() && rng.next(2) == 0 {
                            s.parent = Some(EntityKey::Id(pick(&mut rng)));
                        }
                        let _ = w.spawn(s, "game");
                    }
                    (3 | 4, _) => {
                        let _ = w.update(&EntityKey::Id(pick(&mut rng)), moved(rng.next(100) as f32), "game");
                    }
                    (5, _) => {
                        let name = Some(format!("n{}", rng.next(4)));
                        let _ = w.update(&EntityKey::Id(pick(&mut rng)), UpdateSpec { name, ..Default::default() }, "game");
                    }
                    (6, _) => {
                        let parent = if rng.next(3) == 0 { None } else { Some(EntityKey::Id(pick(&mut rng))) };
                        let change = UpdateSpec { parent: Some(parent), ..Default::default() };
                        let _ = w.update(&EntityKey::Id(pick(&mut rng)), change, "game");
                    }
                    _ => {
                        let _ = w.delete(&EntityKey::Id(pick(&mut rng)), None);
                    }
                }
            }
            let changes = w.take_changes();
            // The uncoalesced changes, replayed one by one, as a reference.
            let mut one = Journal::default();
            one.append(tick, "game", None, Kind::GameTick, changes.clone(), w.next_id());
            plain = replay(plain, one.entries());
            j.append_game(tick, "game", None, Kind::GameTick, changes, w.next_id());
            assert_eq!(plain.state_hash(), w.state_hash(), "tick {tick}: uncoalesced");
            assert_eq!(j.replay().unwrap().state_hash(), w.state_hash(), "tick {tick}: coalesced");
        }
        assert!(w.len() > 5, "the scenario built something ({} entities)", w.len());
        assert!(j.entries().all(|e| e.changes.len() == e.ids().len()), "one change per entity per tick");
        assert!(j.entries().all(|e| !e.undoable() || e.changes.iter().all(|c| !matches!(c, Change::Set { .. }))));
    }

    #[test]
    fn undo_is_own_newest_first_and_journaled() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/a");
        set(&mut w, &mut j, "ann", "/a", moved(1.0));
        spawn(&mut w, &mut j, "bob", "/b");
        set(&mut w, &mut j, "ann", "/a", moved(2.0));
        let u = undo(&mut w, &mut j, "ann", last(1)).unwrap();
        assert_eq!(u.undone, [4]);
        let a = w.get(w.find_path("/a").unwrap()).unwrap();
        assert_eq!((a.position.x, a.version), (1.0, 4), "restored state, newer version");
        assert_eq!(&*a.modified_by, "ann");
        // The next undo goes further back, skipping the undo itself and bob's entry.
        let u2 = undo(&mut w, &mut j, "ann", last(1)).unwrap();
        assert_eq!(u2.undone, [2]);
        assert_eq!(w.get(w.find_path("/a").unwrap()).unwrap().position.x, 0.0);
        // Undoing the undo redoes it.
        let redo = undo(&mut w, &mut j, "ann", UndoRequest { ids: Some(vec![u2.seq]), ..last(1) }).unwrap();
        assert_eq!(w.get(w.find_path("/a").unwrap()).unwrap().position.x, 1.0);
        assert_eq!(j.get(2).unwrap().undone_by, None, "redone");
        assert_eq!(j.get(redo.seq).unwrap().kind, Kind::Undo);
        let named = |ids: Vec<u64>| UndoRequest { ids: Some(ids), ..last(1) };
        assert_eq!(undo(&mut w, &mut j, "ann", named(vec![3])).unwrap_err().code, "not_yours");
        assert_eq!(undo(&mut w, &mut j, "ann", named(vec![99])).unwrap_err().code, "not_found");
        assert_eq!(undo(&mut w, &mut j, "ann", named(vec![u.seq - 1])).unwrap_err().code, "already_undone");
        assert_eq!(undo(&mut w, &mut j, "nobody", last(1)).unwrap_err().code, "nothing_to_undo");
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
    }

    /// Owner decision (2026-10-15): cameras are journaled like world changes (kind `camera`), so
    /// other agents see them in the feed and undo puts them back; they never touch the hash, so
    /// replay stays exact.
    #[test]
    fn camera_changes_are_journaled_undoable_and_hash_free() {
        use crate::cameras::CameraSpec;
        use specula_core::math::Vec3;
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "bob", "/a");
        let hash = w.state_hash();
        let cam = |x: f32| CameraSpec { name: "overview".into(), eye: Some(Vec3::new(x, 5.0, 5.0)), target: Some(Vec3::ZERO), fov_y_deg: 50.0, follow: None, ortho: None };
        let set = |w: &mut World, j: &mut Journal, x: f32| {
            commit(w, j, 2, "ann", Kind::Camera, Some(&mut no_check), |w| w.set_camera("ann", cam(x), true).map(|c| c.version)).unwrap()
        };
        let (v1, s1) = set(&mut w, &mut j, 1.0);
        let (v2, s2) = set(&mut w, &mut j, 2.0);
        assert_eq!((v1, v2), (1, 2));
        assert_eq!(w.state_hash(), hash, "cameras are not world state");
        let entry = j.get(s1.unwrap()).unwrap();
        assert_eq!((entry.kind, entry.changes[0].op(), entry.changes[0].path()), (Kind::Camera, "camera_set", "@camera/ann/overview"));
        // The feed shows them to everyone.
        let feed = j.changes(&ChangesQuery { since: Cursor { seq: 1, index: 0 }, limit: 10, path_prefix: None, game: false });
        assert!(feed.to_string().contains("@camera/ann/overview"), "{feed}");
        // "Undo my last change" means the world: camera changes are undone by id only.
        assert_eq!(undo(&mut w, &mut j, "ann", last(1)).unwrap_err().code, "nothing_to_undo");
        let ids = |s: Option<u64>| UndoRequest { ids: Some(vec![s.unwrap()]), ..last(1) };
        // Cameras are personal: nobody else undoes them, not even by force.
        let forced = UndoRequest { force: true, ..ids(s2) };
        assert_eq!(undo(&mut w, &mut j, "bob", forced).unwrap_err().code, "not_yours");
        // Undo puts the previous camera back as a newer version (like entities), then removes it.
        undo(&mut w, &mut j, "ann", ids(s2)).unwrap();
        assert_eq!(w.cameras()["ann"]["overview"].spec.eye, Some(Vec3::new(1.0, 5.0, 5.0)));
        assert_eq!(w.cameras()["ann"]["overview"].version, 3, "max(current 2, before 1) + 1");
        undo(&mut w, &mut j, "ann", ids(s1)).unwrap();
        assert!(w.cameras().is_empty(), "the first camera_set undone: no camera");
        assert_eq!(w.state_hash(), hash);
        // Delete is journaled too, and replay rebuilds the world (cameras included) exactly.
        set(&mut w, &mut j, 3.0);
        commit(&mut w, &mut j, 3, "ann", Kind::Camera, Some(&mut no_check), |w| w.delete_cameras("ann", None)).unwrap();
        set(&mut w, &mut j, 4.0);
        let replayed = j.replay().unwrap();
        assert_eq!(replayed.state_hash(), w.state_hash());
        assert_eq!(replayed.cameras(), w.cameras());
        // A failed camera command rolls back like any command.
        let failed = commit(&mut w, &mut j, 4, "ann", Kind::Camera, Some(&mut no_check), |w| w.delete_cameras("ann", Some("nope")));
        assert_eq!(failed.unwrap_err().code, "camera_not_found");
        assert_eq!(w.cameras()["ann"]["overview"].spec.eye, Some(Vec3::new(4.0, 5.0, 5.0)));
    }

    /// Reviewer finding (round 7): undo restored cameras past the limits (32 cameras, delete
    /// one, set another, undo the delete: 33), which then made the saved world unloadable.
    #[test]
    fn camera_undo_stays_within_the_limits() {
        use crate::cameras::{CameraSpec, MAX_CAMERAS_PER_AGENT};
        use specula_core::math::Vec3;
        let (mut w, mut j) = live();
        let cam = |n: &str| CameraSpec { name: n.into(), eye: Some(Vec3::new(1.0, 5.0, 5.0)), target: Some(Vec3::ZERO), fov_y_deg: 50.0, follow: None, ortho: None };
        for i in 0..MAX_CAMERAS_PER_AGENT {
            commit(&mut w, &mut j, 1, "ann", Kind::Camera, Some(&mut no_check), |w| w.set_camera("ann", cam(&format!("c{i}")), true).map(|_| ())).unwrap();
        }
        let (_, del) = commit(&mut w, &mut j, 2, "ann", Kind::Camera, Some(&mut no_check), |w| w.delete_cameras("ann", Some("c0"))).unwrap();
        commit(&mut w, &mut j, 3, "ann", Kind::Camera, Some(&mut no_check), |w| w.set_camera("ann", cam("c32"), true).map(|_| ())).unwrap();
        let req = UndoRequest { ids: Some(vec![del.unwrap()]), ..last(1) };
        let e = undo(&mut w, &mut j, "ann", req).unwrap_err();
        assert_eq!(e.code, "camera_limit", "{e:?}");
        assert_eq!(w.cameras()["ann"].len(), MAX_CAMERAS_PER_AGENT, "nothing changed");
        assert!(!w.cameras()["ann"].contains_key("c0"));
        // Round 8: cameras belong to names, so ann reconnecting (another session) undoes her own.
        let first = Writer::new("ann", Some("session-1"));
        let (_, set) = commit(&mut w, &mut j, 4, first, Kind::Camera, Some(&mut no_check), |w| w.delete_cameras("ann", Some("c5"))).unwrap();
        let again = Writer::new("ann", Some("session-2"));
        let req = UndoRequest { ids: Some(vec![set.unwrap()]), ..last(1) };
        j.undo(&mut w, 5, again, &req, Some(&mut no_check)).unwrap();
        assert!(w.cameras()["ann"].contains_key("c5"), "ann's camera is back");
    }

    #[test]
    fn undo_refuses_over_someone_elses_later_change_unless_forced() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/a");
        set(&mut w, &mut j, "ann", "/a", moved(1.0));
        set(&mut w, &mut j, "bob", "/a", moved(5.0));
        let err = undo(&mut w, &mut j, "ann", last(1)).unwrap_err();
        assert_eq!((err.code, err.detail("later_by")), ("undo_conflict", Some(&Json::from("bob"))));
        assert_eq!(w.get(1).unwrap().position.x, 5.0, "nothing changed");
        undo(&mut w, &mut j, "ann", UndoRequest { force: true, ..last(1) }).unwrap();
        assert_eq!(w.get(1).unwrap().position.x, 0.0);
        // Children someone else added under my spawn are a conflict too.
        spawn(&mut w, &mut j, "ann", "/p");
        spawn(&mut w, &mut j, "bob", "/p/kid");
        let err = undo(&mut w, &mut j, "ann", last(1)).unwrap_err();
        assert_eq!(err.code, "undo_conflict");
        undo(&mut w, &mut j, "ann", UndoRequest { force: true, ..last(1) }).unwrap();
        assert!(w.find_path("/p").is_err() && w.find_path("/p/kid").is_err(), "forced: the subtree goes");
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
    }

    #[test]
    fn a_batch_undoes_as_a_unit_and_failures_roll_back() {
        let (mut w, mut j) = live();
        let ops = vec![Op::Spawn(spec("/g")), Op::Spawn(spec("/g/a")), Op::Spawn(spec("/g/b"))];
        batch(&mut w, &mut j, "ann", ops).unwrap();
        let del = |w: &mut World| w.delete(&EntityKey::Path("/g".into()), None).map(|_| ());
        commit(&mut w, &mut j, 0, "ann", Kind::Delete, Some(&mut no_check), del).unwrap();
        // Something else takes the name /g meanwhile: bringing the deleted /g back must fail cleanly.
        spawn(&mut w, &mut j, "ann", "/g");
        let before = w.state_hash();
        let err = undo(&mut w, &mut j, "ann", UndoRequest { ids: Some(vec![2]), ..last(1) }).unwrap_err();
        assert_eq!(err.code, "name_taken");
        assert_eq!(w.state_hash(), before, "rolled back");
        assert!(w.pending_changes().is_empty());
        undo(&mut w, &mut j, "ann", last(1)).unwrap(); // the new /g
        undo(&mut w, &mut j, "ann", last(1)).unwrap(); // the delete: the whole subtree is back
        assert_eq!(w.len(), 3);
        undo(&mut w, &mut j, "ann", last(1)).unwrap(); // the batch: all three go
        assert!(w.is_empty());
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
    }

    #[test]
    fn a_rejecting_check_rolls_the_command_back() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/a");
        let shape = |w: &World| w.entities().map(|e| (e.id, e.version, w.path_of(e.id), e.position.x)).collect::<Vec<_>>();
        let before = (shape(&w), w.revision(), w.next_id());
        let mut refuse = |_: &World, _: &Change| Err(WorldError::new("claimed", "no"));
        let ops = vec![
            Op::Spawn(spec("/b")),
            Op::Set(EntityKey::Path("/a".into()), moved(1.0)),
            Op::Delete(EntityKey::Path("/a".into()), None),
        ];
        let err = commit(&mut w, &mut j, 0, "bob", Kind::Batch, Some(&mut refuse), |w| w.apply_batch(ops, "bob").map_err(|(_, e)| e));
        assert_eq!(err.unwrap_err().code, "claimed");
        assert_eq!(shape(&w), before.0);
        assert!(w.revision() > before.1, "the revision only moves forward (cached hashes must see the rollback)");
        assert!(w.next_id() >= before.2, "ids are never handed out twice");
        assert_eq!(w.get(1).unwrap().version, 1);
        assert_eq!(w.find_path("/a"), Ok(1));
        assert_eq!(j.len(), 1, "nothing journaled");
    }

    #[test]
    fn the_ring_is_bounded_and_says_so() {
        let mut w = World::default();
        w.set_recording(Recording::Full);
        let mut j = Journal::with_limits(&w, "empty", 4, usize::MAX);
        for i in 0..6 {
            spawn(&mut w, &mut j, "ann", &format!("/e{i}"));
        }
        assert_eq!((j.len(), j.last_seq(), j.replayable()), (4, 6, false));
        assert!(j.replay().is_none());
        let err = undo(&mut w, &mut j, "ann", UndoRequest { ids: Some(vec![1]), ..last(1) }).unwrap_err();
        assert_eq!(err.code, "too_old");
        let feed = j.changes(&ChangesQuery { since: Cursor::parse("0").unwrap(), limit: 10, path_prefix: None, game: true });
        assert_eq!(feed.get("gap"), Some(&Json::from(true)));
        assert_eq!(feed.get("changes").unwrap().as_array().unwrap().len(), 4);
        let mut j = Journal::with_limits(&w, "empty", 1000, 1);
        spawn(&mut w, &mut j, "ann", "/x");
        assert_eq!(j.len(), 1, "the newest entry is always kept");
    }

    #[test]
    fn undo_after_navigation_moved_the_entity_says_force_puts_it_back() {
        let (mut w, _) = live();
        let mut j = Journal::with_limits(&w, "empty", 1000, usize::MAX);
        spawn(&mut w, &mut j, "ann", "/a");
        set(&mut w, &mut j, "ann", "/a", moved(1.0));
        w.set_recording(Recording::Snapshot);
        w.update(&EntityKey::Path("/a".into()), moved(2.0), crate::nav::AGENT).unwrap();
        w.set_recording(Recording::Full);
        let changes = w.take_changes();
        j.append_game(1, crate::nav::AGENT, None, Kind::Nav, changes, w.next_id());
        let err = undo(&mut w, &mut j, "ann", last(1)).unwrap_err();
        assert_eq!((err.code, err.detail("later_by")), ("undo_conflict", Some(&Json::from("nav"))));
        assert!(err.detail("hint").and_then(Json::as_str).is_some_and(|h| h.contains("force: true")));
        undo(&mut w, &mut j, "ann", UndoRequest { force: true, ..last(1) }).unwrap();
        assert_eq!(w.get(w.find_path("/a").unwrap()).unwrap().position.x, 0.0);
    }

    #[test]
    fn a_busy_game_never_pushes_agents_history_out() {
        let (mut w, _) = live();
        let mut j = Journal::with_limits(&w, "empty", 8, usize::MAX);
        spawn(&mut w, &mut j, "ann", "/a");
        set(&mut w, &mut j, "ann", "/a", moved(1.0));
        for t in 0..50 {
            w.set_recording(Recording::Snapshot);
            w.update(&EntityKey::Path("/a".into()), moved(t as f32), "game").unwrap();
            w.set_recording(Recording::Full);
            let changes = w.take_changes();
            j.append_game(t, "game", None, Kind::GameTick, changes, w.next_id());
        }
        assert_eq!(j.get(1).map(|e| e.kind), Some(Kind::Spawn), "agents' entries stay");
        assert!(!j.replayable(), "game entries were evicted");
        // The game's evicted change still blocks an unforced undo.
        let err = undo(&mut w, &mut j, "ann", last(1)).unwrap_err();
        assert_eq!((err.code, err.detail("later_by")), ("undo_conflict", Some(&Json::from("game"))));
        // History can skip the game; the feed reports the game's gap only to those following it.
        let h = j.history(&HistoryQuery { limit: 10, kinds: vec![Kind::Spawn, Kind::Set], ..Default::default() });
        assert_eq!(h.get("entries").unwrap().as_array().unwrap().len(), 2);
        let feed = |game| j.changes(&ChangesQuery { since: Cursor::parse("0").unwrap(), limit: 100, path_prefix: None, game });
        assert_eq!(feed(false).get("gap"), Some(&Json::from(false)));
        assert_eq!(feed(false).get("changes").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(feed(true).get("gap"), Some(&Json::from(true)));
        assert_eq!(feed(false).get("next"), Some(&Json::from(j.last_seq().to_string())));
        // A load starts over: cursors from before it see a gap.
        let mut rebased = j;
        let epoch = rebased.epoch().to_owned();
        rebased.rebase(&w, "world:test");
        assert_eq!(rebased.len(), 0);
        // M4 audit: seqs saved before the load name nothing now, so the epoch moves on; another
        // journal (a restart) has its own.
        assert!(!epoch.is_empty() && rebased.epoch() != epoch);
        assert!(Journal::new(&w, "empty").epoch() != rebased.epoch() && Journal::new(&w, "empty").epoch() != epoch);
        let after = rebased.changes(&ChangesQuery { since: Cursor::parse("2").unwrap(), limit: 10, path_prefix: None, game: false });
        assert_eq!(after.get("gap"), Some(&Json::from(true)));
        assert_eq!(rebased.replay().unwrap().state_hash(), w.state_hash(), "replays from the loaded base");
    }

    #[test]
    fn change_feed_pages_inside_entries() {
        let (mut w, mut j) = live();
        let ops: Vec<Op> = (0..5).map(|i| Op::Spawn(spec(&format!("/b{i}")))).collect();
        batch(&mut w, &mut j, "ann", ops).unwrap();
        spawn(&mut w, &mut j, "bob", "/c");
        let q = |since: &str| ChangesQuery { since: Cursor::parse(since).unwrap(), limit: 2, path_prefix: None, game: true };
        let p1 = j.changes(&q("0"));
        assert_eq!(p1.get("next"), Some(&Json::from("1:2")));
        assert_eq!(p1.get("more"), Some(&Json::from(true)));
        assert_eq!(p1.get("gap"), Some(&Json::from(false)));
        let item = &p1.get("changes").unwrap().as_array().unwrap()[0];
        assert_eq!(item.to_string(), r#"{"op":"spawn","id":1,"path":"/b0","version":1,"seq":1,"tick":1,"by":"ann"}"#);
        let mut seen = 2;
        let mut next = "1:2".to_string();
        loop {
            let page = j.changes(&q(&next));
            seen += page.get("changes").unwrap().as_array().unwrap().len();
            next = page.get("next").unwrap().as_str().unwrap().to_owned();
            if page.get("more") != Some(&Json::from(true)) {
                break;
            }
        }
        assert_eq!((seen, next.as_str()), (6, "2"));
        let quiet = j.changes(&q("2"));
        assert_eq!((quiet.get("changes").unwrap().as_array().unwrap().len(), quiet.get("next")), (0, Some(&Json::from("2"))));
        let only = j.changes(&ChangesQuery { path_prefix: Some("/c".into()), ..q("0") });
        assert_eq!(only.get("changes").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(Cursor::parse("x"), None);
    }

    #[test]
    fn history_filters_and_pages_newest_first() {
        let (mut w, mut j) = live();
        for i in 0..5 {
            spawn(&mut w, &mut j, if i % 2 == 0 { "ann" } else { "bob" }, &format!("/e{i}"));
        }
        set(&mut w, &mut j, "bob", "/e0", moved(1.0));
        let ids = |h: &Json| -> Vec<u64> {
            h.get("entries").unwrap().as_array().unwrap().iter().map(|e| e.get("id").unwrap().as_u64().unwrap()).collect()
        };
        let q = |limit: usize| HistoryQuery { limit, ..Default::default() };
        let all = j.history(&q(4));
        assert_eq!(ids(&all), [6, 5, 4, 3]);
        assert_eq!(all.get("next_cursor"), Some(&Json::from(3)));
        assert_eq!(ids(&j.history(&HistoryQuery { before: Some(3), ..q(4) })), [2, 1]);
        assert_eq!(ids(&j.history(&HistoryQuery { agent: Some("ann".into()), ..q(9) })), [5, 3, 1]);
        assert_eq!(ids(&j.history(&HistoryQuery { entity: Some(1), ..q(9) })), [6, 1]);
        assert_eq!(ids(&j.history(&HistoryQuery { path_prefix: Some("/e0".into()), ..q(9) })), [6, 1]);
        assert_eq!(ids(&j.history(&HistoryQuery { kinds: vec![Kind::Set], ..q(9) })), [6]);
        assert_eq!(j.history(&q(9)).get("next_cursor"), Some(&Json::Null));
        let detail = j.history(&HistoryQuery { detail: true, ..q(1) });
        let item = &detail.get("entries").unwrap().as_array().unwrap()[0];
        assert_eq!(item.get("items").unwrap().to_string(), r#"[{"op":"set","id":1,"path":"/e0","version":2}]"#);
    }

    /// Module events are journaled with their build, found by kind, kept out of "undo my last
    /// change", refused by id, and leave replay unchanged.
    #[test]
    fn module_events_are_journaled_records_not_undoable_changes() {
        let (mut w, mut j) = live();
        spawn(&mut w, &mut j, "ann", "/a");
        let ev = ModuleEvent { tick: 7, module: "ambulo".into(), event: "reload", generation: 2, build_hash: 0xbeef, previous_build: Some(0xcafe) };
        let seq = j.append_module(Writer::new("ann", Some("s1")), None, ev, w.next_id());
        let h = j.history(&HistoryQuery { kinds: vec![Kind::Module], limit: 9, ..Default::default() });
        let e = &h.get("entries").unwrap().as_array().unwrap()[0];
        assert_eq!((e.get("id"), e.get("tick"), e.get("kind")), (Some(&Json::from(seq)), Some(&Json::from(7)), Some(&Json::from("module"))));
        let m = e.get("module").unwrap();
        assert_eq!(m.get("build_hash").and_then(Json::as_str), Some("000000000000beef"));
        assert_eq!(m.get("previous_build").and_then(Json::as_str), Some("000000000000cafe"));
        assert_eq!(e.get("undoable"), Some(&Json::from(false)));
        let err = j.undo(&mut w, 8, "ann", &UndoRequest { ids: Some(vec![seq]), count: 1, force: true }, None).unwrap_err();
        assert_eq!(err.code, "not_undoable");
        // "Undo my last change" skips it and undoes the spawn.
        let undone = j.undo(&mut w, 8, Writer::new("ann", None), &UndoRequest { count: 1, ..Default::default() }, None).unwrap();
        assert_eq!(undone.undone, vec![1]);
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());
    }

    #[test]
    fn undo_enforces_entity_ref_invariants_on_spawn_set_and_delete() {
        let (mut w, mut j) = live();
        // 1. Spawn A (seq 1), Spawn B (seq 2), Set B.skin_host = A (seq 3).
        let seq_a = spawn(&mut w, &mut j, "ann", "/host_a");
        let _seq_b = spawn(&mut w, &mut j, "ann", "/garment_b");
        let a_id = w.find_path("/host_a").unwrap();
        let b_id = w.find_path("/garment_b").unwrap();
        let seq_bind = commit(&mut w, &mut j, 3, "ann", Kind::Set, None, |w| {
            w.update(
                &EntityKey::Id(b_id),
                UpdateSpec {
                    skin_host: Some(Some(a_id)),
                    parent_socket: Some(Some(crate::world::SocketBind {
                        target_entity: a_id,
                        landmark: "hand.grip_r".into(),
                        offset_pos: [0.0; 3],
                        offset_rot_deg: [0.0; 3],
                    })),
                    ..Default::default()
                },
                "ann",
            )
            .map(|_| ())
        })
        .unwrap()
        .1
        .unwrap();

        // Undo seq 1 (Change::Spawn of A) while B still references A: must clear B's inbound refs
        // instead of leaving dangling IDs!
        let u1 = j
            .undo(&mut w, 4, Writer::new("ann", None), &UndoRequest { ids: Some(vec![seq_a]), count: 1, force: true }, None)
            .unwrap();
        assert_eq!(u1.undone, vec![seq_a]);
        assert!(w.get(a_id).is_none());
        assert_eq!(w.get(b_id).unwrap().skin_host, None);
        assert_eq!(w.get(b_id).unwrap().parent_socket, None);
        assert_eq!(&*w.get(b_id).unwrap().modified_by, "ann");
        w.validate_all_entity_refs().unwrap();
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());

        // 2. Undoing Change::Set that would restore a dangling target ID is rejected by check_put.
        let seq_clear = commit(&mut w, &mut j, 5, "ann", Kind::Set, None, |w| {
            w.update(&EntityKey::Id(b_id), UpdateSpec { position: Some(Vec3::new(1.0, 0.0, 0.0)), ..Default::default() }, "ann").map(|_| ())
        })
        .unwrap()
        .1
        .unwrap();
        let _ = seq_clear;
        // Undo seq_bind (which puts back B before bind -> None) is valid, but undo of u1's Clear?
        // Actually test live cycle rejection on undo of Change::Set:
        let _ = spawn(&mut w, &mut j, "ann", "/c1");
        let _ = spawn(&mut w, &mut j, "ann", "/c2");
        let c1 = w.find_path("/c1").unwrap();
        let c2 = w.find_path("/c2").unwrap();
        // Set c1.skin_host = c2
        let _ = commit(&mut w, &mut j, 6, "ann", Kind::Set, None, |w| {
            w.update(&EntityKey::Id(c1), UpdateSpec { skin_host: Some(Some(c2)), ..Default::default() }, "ann").map(|_| ())
        })
        .unwrap();
        // Clear c1.skin_host = None (seq_clear_c1)
        let seq_clear_c1 = commit(&mut w, &mut j, 7, "ann", Kind::Set, None, |w| {
            w.update(&EntityKey::Id(c1), UpdateSpec { skin_host: Some(None), ..Default::default() }, "ann").map(|_| ())
        })
        .unwrap()
        .1
        .unwrap();
        // Now set c2.skin_host = c1
        let _ = commit(&mut w, &mut j, 8, "ann", Kind::Set, None, |w| {
            w.update(&EntityKey::Id(c2), UpdateSpec { skin_host: Some(Some(c1)), ..Default::default() }, "ann").map(|_| ())
        })
        .unwrap();
        // Undoing seq_clear_c1 would restore c1.skin_host = c2 while c2.skin_host = c1 -> cycle!
        let err = j
            .undo(&mut w, 9, Writer::new("ann", None), &UndoRequest { ids: Some(vec![seq_clear_c1]), count: 1, force: true }, None)
            .unwrap_err();
        assert_eq!(err.code, "cycle", "undoing Set into a live skin_host cycle must fail: {err:?}");
        let _ = seq_bind;
        w.validate_all_entity_refs().unwrap();
    }

    #[test]
    fn undo_subtree_delete_restores_referencing_sibling_sorting_before_target() {
        let mut w = World::default();
        w.set_recording(Recording::Full);
        let mut j = Journal::new(&w, "test");
        let _ = commit(&mut w, &mut j, 1, "ann", Kind::Spawn, None, |w| {
            let mut scene = SpawnSpec::new(Shape::Group);
            scene.name = Some("scene".into());
            w.spawn(scene, "ann").map(|_| ())
        })
        .unwrap();
        let scene_id = w.find_path("/scene").unwrap();
        let _ = commit(&mut w, &mut j, 2, "ann", Kind::Spawn, None, |w| {
            let mut hero = SpawnSpec::new(Shape::Cube);
            hero.name = Some("hero".into());
            hero.parent = Some(EntityKey::Id(scene_id));
            w.spawn(hero, "ann").map(|_| ())
        })
        .unwrap();
        let hero_id = w.find_path("/scene/hero").unwrap();
        let _ = commit(&mut w, &mut j, 3, "ann", Kind::Spawn, None, |w| {
            let mut armor = SpawnSpec::new(Shape::Cube);
            armor.name = Some("armor".into());
            armor.parent = Some(EntityKey::Id(scene_id));
            armor.skin_host = Some(hero_id);
            w.spawn(armor, "ann").map(|_| ())
        })
        .unwrap();
        let armor_id = w.find_path("/scene/armor").unwrap();

        // Deleting `/scene` records `[Delete(/scene/hero), Delete(/scene/armor), Delete(/scene)]`
        // because `"armor" < "hero"`. Undoing in reverse restores `/scene`, then `/scene/armor`
        // before `/scene/hero` — deferred ref validation after the loop must let it succeed cleanly!
        let del_seq = commit(&mut w, &mut j, 4, "ann", Kind::Delete, None, |w| {
            w.delete_by(&EntityKey::Path("/scene".into()), None, "ann").map(|_| ())
        })
        .unwrap()
        .1
        .unwrap();
        assert!(w.get(scene_id).is_none() && w.get(hero_id).is_none() && w.get(armor_id).is_none());

        let undone = j
            .undo(&mut w, 5, Writer::new("ann", None), &UndoRequest { ids: Some(vec![del_seq]), count: 1, force: false }, None)
            .expect("subtree delete undo must succeed when armor sorts before hero");
        assert_eq!(undone.undone, vec![del_seq]);
        assert!(w.get(scene_id).is_some());
        assert!(w.get(hero_id).is_some());
        assert_eq!(w.get(armor_id).expect("armor restored").skin_host, Some(hero_id));
        w.validate_all_entity_refs().unwrap();
        assert_eq!(j.replay().unwrap().state_hash(), w.state_hash());

        // Also verify dangling ref on single-entity delete undo is still atomically rejected & rolled back.
        let del_armor_seq = commit(&mut w, &mut j, 6, "ann", Kind::Delete, None, |w| {
            w.delete_by(&EntityKey::Id(armor_id), None, "ann").map(|_| ())
        })
        .unwrap()
        .1
        .unwrap();
        let _ = commit(&mut w, &mut j, 7, "ann", Kind::Delete, None, |w| {
            w.delete_by(&EntityKey::Id(hero_id), None, "ann").map(|_| ())
        })
        .unwrap();
        let hash_before = w.state_hash();
        let err = j
            .undo(&mut w, 8, Writer::new("ann", None), &UndoRequest { ids: Some(vec![del_armor_seq]), count: 1, force: true }, None)
            .unwrap_err();
        assert_eq!(err.code, "not_found", "dangling skin_host on delete undo must still be refused: {err:?}");
        assert!(w.get(armor_id).is_none(), "failed undo must roll back restored armor");
        assert_eq!(w.state_hash(), hash_before);
    }
}
