//! The engine side of the project tools (see `project_tools` for their arguments and
//! docs/design/PROJECT_DATA.md): snapshots, commits through the swarm's claims and journal, the
//! disk kept equal to the store, imports of edits made outside the engine, and hot reload.

use crate::journal::Writer;
use crate::project::{self, Event, FileKind, Mount, MountKind, ProjectFile, DISK_AGENT};
use crate::project_tools::{Committed, FixesCommitted, ModuleText, ProjectCall, Snap};
use crate::world::{Change, WorldError};
use crate::Engine;
use specula_core::Json;
use specula_protocol::ToolOutput;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Journal entries examined for an earlier version.
const SCAN: usize = 50_000;
/// Failed disk writes are retried this often.
const RETRY_EVERY: Duration = Duration::from_secs(1);
/// project_list stops adding files past this many bytes.
const LIST_BYTES: usize = 64 * 1024;

/// A project call that reads the disk, held while a sync writes on its worker: run in order when
/// it ends, so the engine's view of the disk (stamps, pending writes, held files) only ever moves
/// between whole syncs, as when syncs ran on this thread.
pub(crate) struct Deferred {
    call: ProjectCall,
    name: String,
    key: Option<String>,
    by: String,
    /// The tool call it belongs to: its commit is charged there when it runs, never to the
    /// request that happens to run it (a mount waiting for the sync).
    tool_call: u64,
}

/// After the next sync: a call's file (`Some(path)`) disk state and what was reloaded.
pub(crate) type SyncWaiter = (Option<String>, SyncThen);

/// What runs when the sync it waits for ends: with its file's disk state and what was reloaded.
pub(crate) type SyncThen = Box<dyn FnOnce(&mut Engine, Json, Vec<&'static str>)>;

/// A commit's answer, now (refused, changed) or once the disk has its file.
enum CommitStep {
    Now(Committed),
    /// Committed as journal entry `seq`: the answer is made when the sync ends (`backup`: where a
    /// replaced unreadable file's bytes went).
    Synced { seq: Option<u64>, backup: Option<String> },
}

/// Whether a project call reads or writes the disk (so waits for a sync in progress).
fn waits_for_sync(call: &ProjectCall) -> bool {
    matches!(call, ProjectCall::RefreshPlan { .. } | ProjectCall::Snapshot { .. } | ProjectCall::Commit { .. } | ProjectCall::ModuleTexts { .. } | ProjectCall::CommitFixes { .. } | ProjectCall::Mount { .. } | ProjectCall::CommitFiles { .. })
}

/// Whether a project call reads the store or its mounts (so waits for a mount in progress: at a
/// start, the store is not the project's until its mount has landed). A second mount is refused
/// instead (`job_busy`), and a cancel is answered at once.
fn waits_for_mount(call: &ProjectCall) -> bool {
    matches!(call, ProjectCall::List { .. } | ProjectCall::RefreshPlan { .. } | ProjectCall::Snapshot { .. } | ProjectCall::Commit { .. } | ProjectCall::FixGate { .. } | ProjectCall::ModuleTexts { .. } | ProjectCall::CommitFixes { .. } | ProjectCall::OfKind { .. } | ProjectCall::Catalog { .. } | ProjectCall::CommitFiles { .. })
}

/// Whether a call reads or writes the project's store, with or without a [`ProjectCall`], so is
/// held while a mount reads the disk and handled once it lands ([`Engine::store_hold`]): the
/// project calls that wait for a mount, the taste tools (they write galleries, picks, boards and
/// what they apply straight into the store), the model calls (they read recipes from the disk,
/// not the store, and are held all the same: an agent's `model_build` after its held
/// `project_write` must build what that write wrote, never the disk as it was before it; kept on
/// purpose, review 5's fix round), the timeline tools (they read timelines from
/// the store), `task_post` with a rail (it reads its timeline's length), `world_undo` (an undo
/// of a file entry writes the store, and a remount's landing would write the disk's text over
/// it: review 6, finding 1) and `review_decide` (a rejection with `revert` is an undo).
pub(crate) fn waits_for_store(command: &crate::tools::Command) -> bool {
    store_use(command) == StoreUse::Held
}

/// What a command does to the project's store while a mount reads the disk and lands: the
/// table in docs/design/WORKERS.md, "What a mount holds". Every command is named in
/// [`store_use`] with no catch-all arm, so a new one does not compile until it is decided
/// (`tests/mount_hold_guard.rs` holds the match and counts the call sites of the store's accessors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoreUse {
    /// Reads or writes the store: held until the mount has landed ([`Engine::store_hold`]).
    Held,
    /// Replaces the live world. The store is not the world's: it is handed to the next world
    /// (`World::take_files`, `adopt_files`), and a mount whose read or landing spans the
    /// replacement reads the disk again (`world_generation`, [`Engine::project_landing_pump`]).
    ReadAgain,
    /// Reads and writes no project file. A tool of this kind that needs the store (the module
    /// host's `logic_build`, the l10n and memory tools, `model_export`'s commit) sends a project
    /// call of its own, which is held as one.
    None,
}

/// How `command` meets the store (see [`StoreUse`]).
pub(crate) fn store_use(command: &crate::tools::Command) -> StoreUse {
    use crate::tools::Command as C;
    use StoreUse::{Held, None, ReadAgain};
    match command {
        C::Project(call) => {
            if waits_for_mount(call) {
                Held
            } else {
                None
            }
        }
        C::Taste(_) | C::ModelBuild(_) | C::ModelExport(..) | C::ModelReload | C::Timeline(_) | C::Undo(_) => Held,
        C::Swarm(crate::swarm_tools::SwarmCall::TaskPost(spec, _)) if spec.parts.iter().any(|p| matches!(p.kind, crate::ask::PartKind::Rail { .. })) => Held,
        C::Review(crate::review_tools::ReviewCall::Decide { .. } | crate::review_tools::ReviewCall::DecidePrep { .. }) => Held,
        // elementa_info names the store's elements.json (`Elementa::info_json`).
        C::Elementa(crate::elementa_tools::ElementaCall::Info { .. }) => Held,
        // anim_check and ragdoll_info(checks: true) read style.toml via Engine::motion_rules.
        C::Anim(crate::anim_tools::AnimCall::Check { .. })
        | C::Physics(crate::physics_tools::PhysicsCall::Ragdoll(crate::ragdoll_tools::RagdollCall::Info { checks: true, .. })) => Held,
        // Shader listing, shader check (snapshots `World::files` for `use` imports), and non-reset reload read project `assets/shaders/*.spesh`.
        C::Shader(crate::shader_tools::ShaderCall::List { .. })
        | C::Shader(crate::shader_tools::ShaderCall::Check { .. }) => Held,
        C::Shader(crate::shader_tools::ShaderCall::Reload { reset: false, .. }) => Held,
        C::Shader(_) => None,
        C::Load { .. } | C::SaveGame(crate::save_tools::SaveCall::Read { .. }) => ReadAgain,
        C::Swarm(_)
        | C::Review(_)
        | C::SaveGame(_)
        | C::Spawn(_)
        | C::Set(..)
        | C::Delete(..)
        | C::Query(_)
        | C::Batch(_)
        | C::Save { .. }
        | C::Hello { .. }
        | C::Frame(_)
        | C::Env(_)
        | C::View(_)
        | C::Info
        | C::GameState
        | C::GameAct { .. }
        | C::Perf { .. }
        | C::PerfZones(_)
        | C::PerfMemory { .. }
        | C::PerfCapture(_)
        | C::PerfLight(_)
        | C::Time(_)
        | C::Game { .. }
        | C::History(_)
        | C::Changes(_)
        | C::Hash { .. }
        | C::ClaimTake(_)
        | C::ClaimRenew { .. }
        | C::ClaimRelease { .. }
        | C::ClaimShare { .. }
        | C::ClaimList { .. }
        | C::SpriteBake(_)
        | C::Sight(_)
        | C::TileGet { .. }
        | C::TextEdit(_)
        | C::TextGet { .. }
        | C::Logic(_)
        | C::ScopeLookup { .. }
        | C::Physics(_)
        | C::Nav(_)
        | C::Place(_)
        | C::Stream(_)
        | C::Terrain(_)
        | C::Ui(_)
        | C::Playtest(_)
        | C::Lex(_)
        | C::LexLive(_)
        | C::Anim(_)
        | C::StudioRender(_)
        | C::StudioDone(_)
        | C::Vfx(_)
        | C::Gi(_)
        | C::Editor(_)
        | C::DiskGate
        | C::ReviewRoots
        | C::EvidenceRefused(_)
        | C::Security(_)
        | C::SightLab(_)
        // A prediction reads Elementa's own copy, never the store; a cancel reads nothing.
        | C::Elementa(crate::elementa_tools::ElementaCall::Check(_) | crate::elementa_tools::ElementaCall::Cancel { .. }) => None,
    }
}

/// The answer to a call held for a mount whose time ran out before it landed (review 6,
/// finding 4): `mount_landing`, retryable, with the mount's job while it still runs, as a write
/// refused for the same reason is answered (rule 5: an agent decides from the code, not a text).
pub(crate) fn mount_held_too_long(job: Option<u64>) -> ToolOutput {
    let mut j = Json::obj([
        ("error", Json::from("mount_landing")),
        ("message", Json::from("the project's folders were still being mounted when this call's time ran out: it was not applied; try again once the mount has landed")),
        ("retry", Json::Bool(true)),
    ]);
    if let Some(id) = job {
        j.set("job", Json::from(id));
    }
    ToolOutput::error(j.to_string())
}

/// Files of a mount's read looked at in one pass of its landing ([`Engine::project_landing_pump`]).
/// Measured on 2026-12-05 (release, this laptop): a start of 19,990 recipes looked at 20,005
/// files in 42.5 ms, about 2.1 us a file, most of it the refusals of what the store has no room
/// for; 4,096 a pass is about 9 ms, inside the disk class's 30 ms with the import and commit of
/// the last pass (a store of at most 4,096 files: 15 ms measured with 3,855).
pub(crate) const LANDING_SLICE: usize = 4096;

/// A mount being taken in, a slice at a time, from its read's return to its landing.
pub(crate) struct Landing {
    id: u64,
    generation: u64,
    ask: MountAsk,
    mounts: Vec<Mount>,
    workspace: bool,
    /// The store's files revision the take is against.
    rev: u64,
    taking: project::Taking,
    /// How many times the store changed between two slices and the take began again.
    again: u8,
}

/// What a mount is for, kept from its start to its landing (and to a second read, when the
/// world was replaced meanwhile).
#[derive(Clone)]
struct MountAsk {
    /// The folders, as asked (a start's roots are made canonical on the worker).
    mounts: Vec<Mount>,
    /// `project_mount`'s module: the checks its folder needs, made on the worker.
    module: Option<ModuleAsk>,
    /// The start's: when it began, and the world's revision then if it was clean (it stays so).
    start: Option<(Instant, Option<u64>)>,
    /// An agent's mount: its owner and session (whose end cancels it), and its tool call.
    agent: Option<(crate::jobs::JobOwner, String, u64)>,
}

/// A module's folder checks, made where its disk is read (the worker).
#[derive(Clone)]
struct ModuleAsk {
    dir: PathBuf,
    /// The other mounts (not the project's root), which it may not lie inside or hold.
    others: Vec<Mount>,
    /// The module mounts were at their limit when it was asked (and its name was not one).
    full: bool,
    /// Its name is mounted already, from this other folder.
    taken: Option<PathBuf>,
}

/// What a mount's worker gives back: plain data, nothing of the engine's.
enum Worked {
    /// A module's folder that is not a module, or overlaps another mount: the answer.
    Refused(ToolOutput),
    /// The mounts (roots as mounted), what was read, and whether the module belongs to the
    /// engine's own Cargo workspace.
    Read { mounts: Vec<Mount>, read: project::MountRead, workspace: bool },
}

/// The engine's own name for the start's mount, in a `job_busy` refusal.
const START_MOUNT_OWNER: &str = "engine";

/// A module's folder checked as `project_mount` asks (on the worker: each check reads the
/// disk): not the engine's own folder, no build script, a module's manifest, no overlap with
/// another mount. `Ok`: whether it belongs to the engine's own Cargo workspace.
fn module_check(ask: &ModuleAsk, name: &str) -> Result<bool, ToolOutput> {
    let dir = &ask.dir;
    // Only real modules: a cdylib depending on specula-sdk alone, never the engine's own crates.
    let refuse = |code: &str, message: String| ToolOutput::error(Json::obj([("error", Json::from(code)), ("message", Json::from(message))]).to_string());
    let cwd = std::env::current_dir().map(|d| specula_logic::fix::canonical(&d)).unwrap_or_default();
    if specula_logic::fix::canonical(dir) == cwd {
        return Err(refuse("not_a_module", "the engine's working directory is the project itself, not a module crate".into()));
    }
    if dir.join("build.rs").exists() {
        return Err(refuse("build_script", format!("{} has a build.rs: modules may not run code at build time", dir.display())));
    }
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
    let problems = crate::project_kinds::check_module_manifest_at(dir, "Cargo.toml", &manifest);
    if !problems.is_empty() {
        return Err(ToolOutput::error(
            Json::obj([
                ("error", Json::from("not_a_module")),
                ("message", Json::from(format!("{} isn't a module crate (a cdylib depending only on specula-sdk); nothing was mounted", dir.display()))),
                ("problems", Json::arr(problems.iter().take(20).map(crate::project_kinds::Problem::to_json))),
            ])
            .to_string(),
        ));
    }
    // One disk file, one project path: a mount may not lie inside another, or hold one.
    let canon = specula_logic::fix::canonical(dir);
    if let Some(m) = ask.others.iter().find(|m| m.name != name && {
        let r = specula_logic::fix::canonical(&m.root);
        canon.starts_with(&r) || r.starts_with(&canon)
    }) {
        return Err(refuse("mount_overlap", format!("{} overlaps the mount {} ({}): one file would have two project paths (and two sets of claims)", dir.display(), m.name, m.root.display())));
    }
    // Then what the engine's own state says, in the order a mount always refused them: the
    // limit, then a name another folder has (a copy of a mounted module inside another mount is
    // an overlap first: scripts/project_check.py).
    if ask.full {
        return Err(refuse("mount_limit", format!("at most {} module crates are mounted at once", project::MAX_MODULE_MOUNTS)));
    }
    if let Some(other) = &ask.taken {
        return Err(refuse("mount_taken", format!("{name} is already mounted from {}", other.display())));
    }
    // A module inside the engine's own Cargo workspace: its edits reach every workspace build.
    Ok(specula_logic::build::workspace_root(dir) == cwd)
}

/// Tests only: what the start's read does instead of reading (`SPECULA_TEST_START_READ`, read
/// once by the first start mount; inert when unset). With any value, the loop's `start_pass`
/// runs no release pump until a call waits at the gate or a minute has passed (`lib.rs`,
/// `start_hook_lets_go`), and then `held` and `late` ask for the engine's stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StartRead {
    /// The read panics.
    Panic,
    /// It waits until its stop flag is set and reads nothing.
    Held,
    /// As `Held`, then 15 s more (past the shutdown's drain of 10 s).
    Late,
}

static START_READ: std::sync::OnceLock<Option<StartRead>> = std::sync::OnceLock::new();

/// The test hook, as the first start mount read it (`None` before it, and when unset).
pub(crate) fn start_read() -> Option<StartRead> {
    START_READ.get().copied().flatten()
}

/// A mount's whole disk work, on its worker: the module's checks, the roots made canonical (a
/// start's), the folders listed and the files read within the store's limits. It is given the
/// folders and the limits, and sees neither the world nor the store.
fn mount_work(ask: &MountAsk, limits: project::Limits, content: Option<&crate::blobs::ContentStore>, stop: &dyn Fn() -> bool) -> Worked {
    // Tests only (`SPECULA_TEST_START_READ`, tests/start_fail.rs): the start's read panics, or
    // waits for its stop and reads nothing (`late`: then 15 s more, past the shutdown's drain).
    if let (Some(test), Some(_)) = (start_read(), ask.start) {
        if test == StartRead::Panic {
            panic!("the start's read panicked on purpose (SPECULA_TEST_START_READ=panic: tests only)");
        }
        while !stop() {
            std::thread::sleep(Duration::from_millis(5));
        }
        if test == StartRead::Late {
            std::thread::sleep(Duration::from_secs(15));
        }
        let read = project::MountRead { cancelled: true, ..Default::default() };
        return Worked::Read { mounts: ask.mounts.clone(), read, workspace: false };
    }
    let mut workspace = false;
    if let Some(m) = &ask.module {
        match module_check(m, &ask.mounts[0].name) {
            Ok(w) => workspace = w,
            Err(out) => return Worked::Refused(out),
        }
    }
    let mounts: Vec<Mount> = if ask.start.is_some() { ask.mounts.iter().map(|m| Mount { root: specula_logic::fix::canonical(&m.root), ..m.clone() }).collect() } else { ask.mounts.clone() };
    let read = project::read_mounts(&mounts, limits, content, stop);
    // (Said with counts only, on the worker's thread: what the disk work listed and read.)
    specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "project.mount_read", mounts = mounts.len() as u64, found = read.found.len() as u64, read = read.reads.len() as u64, text_bytes_read = read.bytes_read[0], binary_bytes_read = read.bytes_read[1], cancelled = read.cancelled);
    Worked::Read { mounts, read, workspace }
}

/// The text `path` had at `version`, and the changes after it (newest first), from the journal
/// (or the world it started from).
fn at_version(journal: &crate::journal::Journal, path: &str, version: u64) -> (Option<Arc<str>>, Vec<Json>) {
    let id = project::file_id(path);
    let mut later = Vec::new();
    for e in journal.touching(id, SCAN) {
        for c in e.changes.iter().rev().filter(|c| c.id() == id) {
            let Change::File { before, after, kept, .. } = c else { continue };
            // A change whose text was dropped (the journal's file-text budget) has no text to give.
            if let Some(a) = after.as_deref().filter(|a| a.version == version) {
                return (kept.then(|| Arc::clone(&a.text)), later);
            }
            if after.as_deref().is_none_or(|a| a.version > version) && later.len() < 8 {
                let mut f = vec![("journal", Json::from(e.seq)), ("by", Json::from(&*e.by)), ("tick", Json::from(e.tick)), ("op", Json::from(c.op()))];
                if let Some(a) = after.as_deref() {
                    f.push(("version", Json::from(a.version)));
                }
                if let Some(v) = &e.via {
                    f.push(("via", Json::from(&**v)));
                }
                later.push(Json::obj(f));
            }
            if let Some(b) = before.as_deref().filter(|b| b.version == version) {
                return (kept.then(|| Arc::clone(&b.text)), later);
            }
            if before.as_deref().is_some_and(|b| b.version < version) {
                return (None, later);
            }
        }
    }
    let base = journal.base().files().get(path).filter(|f| f.version == version).map(|f| Arc::clone(&f.text));
    (base, later)
}

/// What a project's notes hold together, whoever writes one and however (`memory_note`,
/// `project_write`): a note is replaced by one note at most, a note never replaces one that
/// replaced it, and a project has one brief. Held where a note is committed, against the notes
/// as they are then. `memory_note` checks the same on its own thread first, to say more; two
/// calls at once both passed that and wrote a ring, and both notes dropped out of every list
/// (review R1 of M6 part 3: 4 of 21 tries).
///
/// **It sees the notes as their reader does** (`specula_memoria::Notes::read`): the texts
/// that are notes and no others (`specula_memoria::front` answers exactly for those), the
/// first `MAX_NOTES` of them by id, and the replacements that are followed
/// (`specula_memoria::follow`). So what it accepts the reader does not then report: a write
/// is refused when it would leave a line unfollowed that was followed before, or a second
/// brief standing. (Review R4: it took its view from every file that began like a note, in
/// path order; a thousand drafts filled that view, and it accepted a ring and a second brief.)
/// Each file's first lines are read: a filter over the store's files, which are bounded.
///
/// **This is the refusal at the write, not what keeps the notes whole.** An undo puts a file
/// back as it was and an edit on disk is imported as it is: neither is refused here, and each
/// can leave what this refuses. What holds whatever the files say is the reader: a
/// replacement that would close a ring is not followed, so no note is hidden, and
/// `memory_list` says what it found (`problems`). A note of a ring that is there already can
/// still be written, and taking its line out ends the ring.
fn note_guard(files: &std::collections::BTreeMap<String, ProjectFile>, path: &str, text: &str) -> Result<(), WorldError> {
    use specula_memoria::Kind;
    let id_of = |p: &str| p.strip_prefix("notes/").and_then(|p| p.strip_suffix(".md")).map(str::to_owned);
    let Some(id) = id_of(path) else { return Ok(()) };
    // (A text that is not a note takes no place among the notes: there is nothing to hold.)
    let Some((kind, supersedes)) = specula_memoria::front(&id, text) else { return Ok(()) };
    // Every other note: (id, kind, what its file says it replaces).
    let others: Vec<(String, Kind, Option<String>)> = files
        .iter()
        .filter(|(p, f)| f.kind == FileKind::Note && p.as_str() != path)
        .filter_map(|(p, f)| {
            let other = id_of(p)?;
            let (kind, supersedes) = specula_memoria::front(&other, &f.text)?;
            Some((other, kind, supersedes))
        })
        .collect();
    // The notes that are read with this one as `this` (`None`: it is not there, or no note).
    type Place<'n> = (&'n str, Kind, Option<&'n str>);
    fn read<'n>(others: &'n [(String, Kind, Option<String>)], id: &'n str, this: Option<(Kind, Option<&'n str>)>) -> Vec<Place<'n>> {
        let mut all: Vec<Place<'n>> = others.iter().map(|(i, k, s)| (i.as_str(), *k, s.as_deref())).collect();
        all.extend(this.map(|(k, s)| (id, k, s)));
        all.sort_by_key(|(note, _, _)| *note);
        all.truncate(specula_memoria::MAX_NOTES);
        all
    }
    let was = files.get(path).filter(|f| f.kind == FileKind::Note).and_then(|f| specula_memoria::front(&id, &f.text));
    let (before, after) = (read(&others, &id, was.as_ref().map(|(k, s)| (*k, s.as_deref()))), read(&others, &id, Some((kind, supersedes.as_deref()))));
    if !after.iter().any(|(note, _, _)| *note == id) {
        // Past the notes that are read: it takes no place (the reader says how many are not read).
        return Ok(());
    }
    let lines = |notes: &[(&str, Kind, Option<&str>)]| specula_memoria::follow(notes.iter().map(|(note, _, s)| (*note, *s)));
    let (_, rings_before) = lines(&before);
    let (follows, rings) = lines(&after);
    let refuse = |code: &'static str, message: String| Err(WorldError::new(code, format!("{message}; nothing was written")).with("path", path));
    if let Some(old) = &supersedes {
        if let Some((by, _, _)) = after.iter().find(|(note, _, s)| *note != id && *s == Some(old.as_str())) {
            return refuse("already_superseded", format!("{old} was already replaced by {by}: supersede that one, or rewrite it in place")).map_err(|e: WorldError| e.with("by", *by));
        }
        // Never a ring: no line is left unfollowed that was followed before.
        if rings.iter().any(|ring| !rings_before.contains(ring)) {
            return refuse("bad_supersedes", format!("{old} already replaces {id}, directly or through other notes: a note cannot replace the note that replaced it"));
        }
    }
    if kind == Kind::Brief {
        // The briefs that stand with this note written: the ones no followed line replaces.
        let replaced: std::collections::BTreeSet<&str> = follows.values().map(String::as_str).collect();
        if let Some((other, _, _)) = after.iter().find(|(note, k, _)| *note != id && *k == Kind::Brief && !replaced.contains(note)) {
            return refuse("brief_exists", format!("the project has a brief, {other}: rewrite it in place or replace it (supersedes)")).map_err(|e: WorldError| e.with("id", *other));
        }
    }
    Ok(())
}

/// One file's new text from its current one (`None`: it doesn't exist yet), for
/// [`Engine::project_put_all`] and caller-thread [`validate_batch`].
pub(crate) type PutEdit<'a> = Box<dyn FnOnce(Option<&str>) -> Result<String, WorldError> + 'a>;

/// One file in a pre-validated multi-file commit ([`Engine::project_commit_batch`]): its path,
/// the `(version, hash)` base it was validated against, and its new `(kind, text)` (`None` when
/// the edit left the text unchanged, which still checks `base` and answers `unchanged: true`).
#[derive(Clone, Debug)]
pub struct PreparedPut {
    pub path: String,
    pub base: (u64, u64),
    pub file: Option<(FileKind, Arc<str>)>,
}

/// Runs edits and `project_kinds::validate` (including theme-vs-every-screen checks) on the
/// **caller's connection thread** against snapshots taken by [`Engine::project_batch_snapshot`],
/// producing a pre-validated batch for [`Engine::project_commit_batch`].
pub(crate) fn validate_batch(paths: &[String], snaps: &[Snap], edits: Vec<PutEdit<'_>>) -> Result<Vec<PreparedPut>, WorldError> {
    let mut out = Vec::with_capacity(paths.len());
    for ((path, snap), edit) in paths.iter().zip(snaps).zip(edits) {
        if let Some(e) = &snap.error {
            return Err(e.clone());
        }
        let Some(kind) = snap.kind else {
            return Err(WorldError::new("not_mirrored", format!("{path} isn't a kind of file the project mirrors")).with("path", path.as_str()));
        };
        let old = snap.current.as_ref().map(|f| Arc::clone(&f.text));
        let base = snap.current.as_ref().map_or((0, 0), |f| (f.version, f.hash));
        let text = edit(old.as_deref())?;
        if old.as_deref() == Some(text.as_str()) {
            out.push(PreparedPut { path: path.clone(), base, file: None });
            continue;
        }
        let problems = crate::project_kinds::validate(path, kind, &text, old.as_deref(), &snap.context);
        if let Some(p) = problems.iter().find(|p| p.is_error()) {
            return Err(WorldError::new("invalid_file", format!("{path}: {} ({}); nothing was changed", p.message, p.code)).with("path", path.as_str()).with("problem", p.to_json()));
        }
        out.push(PreparedPut { path: path.clone(), base, file: Some((kind, Arc::from(text))) });
    }
    Ok(out)
}

/// [`Engine::project_put_all`]'s checks of a batch's paths before anything is read: no two fold
/// to one name (`duplicate_path`, `case_clash`), and under `Rule::TasteResult` taste state only
/// at `records` (`reserved`).
fn check_batch(paths: &[&str], rule: crate::write_policy::Rule, records: &[&str]) -> Result<(), WorldError> {
    for (i, path) in paths.iter().enumerate() {
        let folded = project::fold_case(path);
        if let Some(other) = paths[..i].iter().find(|p| project::fold_case(p) == folded) {
            let code = if other == path { "duplicate_path" } else { "case_clash" };
            return Err(WorldError::new(code, format!("{path} and {other} are the same file (on Windows and macOS) in one commit; nothing was changed")).with("path", *path).with("existing", *other));
        }
        if rule.taste_records_only() && project::is_taste_state(&project::journal_path(path)) && !records.contains(path) {
            return Err(WorldError::new("reserved", format!("{path} is taste state: a taste result writes it only as the decision's own record; nothing was changed")).with("path", *path));
        }
    }
    Ok(())
}

/// A project commit's writes: the file, then (`also`) the entity change that goes with it, in
/// one journal entry: both are checked against claims, and one undo takes both back.
pub(crate) fn file_commit(wd: &mut dyn crate::write_policy::WorldWrite, path: &str, file: Option<ProjectFile>, also: Option<crate::project_tools::Also>, by: &str) -> Result<(), WorldError> {
    wd.put_file(path, file, false);
    if let Some(a) = also {
        let (key, change) = *a;
        wd.update(&key, change, by)?;
    }
    Ok(())
}

/// A multi-file project commit's writes ([`ProjectCall::CommitFiles`]: `sprite_bake`'s atlas and
/// its frame data): every file in one journal entry, each checked against claims as one commit's
/// file is, so a claim on any of them refuses them all and one undo takes them all back.
pub(crate) fn files_commit(wd: &mut dyn crate::write_policy::WorldWrite, files: Vec<(String, Option<ProjectFile>)>) -> Result<(), WorldError> {
    for (path, file) in files {
        wd.put_file(&path, file, false);
    }
    Ok(())
}

impl Engine {
    /// Holds `request` while a mount reads the disk, when it reads or writes the store
    /// ([`waits_for_store`]); also while calls held before it wait to be handled again, so they
    /// keep their order. `Some`: handle it now.
    pub(crate) fn store_hold(&mut self, request: crate::tools::Request) -> Option<crate::tools::Request> {
        if !waits_for_store(&request.command) {
            return Some(request);
        }
        if self.store_releasing {
            // (Handled again: held once more, at the front, only if a mount began meanwhile.)
            if self.project.mounting.slot.is_busy() {
                self.store_held.push_front(request);
                return None;
            }
            return Some(request);
        }
        if self.project.mounting.slot.is_busy() || !self.store_held.is_empty() {
            self.store_held.push_back(request);
            return None;
        }
        Some(request)
    }

    /// The next held call to handle, once no mount is reading.
    pub(crate) fn store_release(&mut self) -> Option<crate::tools::Request> {
        if self.project.mounting.slot.is_busy() {
            return None;
        }
        self.store_held.pop_front()
    }

    /// Handles the calls held for a mount, in order, once it has landed (each inside its own
    /// call's trace, timed against its class's budget as any request is).
    pub(crate) fn pump_store_held(&mut self, server: &specula_protocol::Server) {
        self.pump_store_held_with(|e, request| e.handle(request, server));
    }

    /// [`Engine::pump_store_held`], each call handed back to `run` (the engine's dispatch; a
    /// test's own, to begin a mount as a call is handed back).
    fn pump_store_held_with(&mut self, mut run: impl FnMut(&mut Engine, crate::tools::Request)) {
        // A held call whose time ran out while the mount read is answered now, unapplied (its
        // caller is about to give up), not when the mount lands.
        let now = Instant::now();
        if self.store_held.iter().any(|r| now > r.deadline) {
            let (late, keep): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.store_held).into_iter().partition(|r| now > r.deadline);
            self.store_held = keep;
            let job = self.project.mounting.slot.get().map(|j| j.id);
            for r in late {
                let _ = r.reply.send(mount_held_too_long(job));
            }
        }
        while let Some(request) = self.store_release() {
            let ctx = request.trace;
            let class = crate::call_class(&request.command);
            let _c = ctx.enter();
            let started = Instant::now();
            self.store_releasing = true;
            run(self, request);
            self.store_releasing = false;
            self.engine_work_done(ctx.call, Some(class), "request", started.elapsed());
        }
    }

    /// Refuses a write to the store made on the engine thread while a mount reads the disk
    /// (`mount_landing`, retryable): every agent's call is held instead ([`Engine::store_hold`]);
    /// this is for a caller that is not an agent's call, which never sees a store that is not
    /// yet the project's, nor a false "not mirrored".
    fn store_mounting(&self, path: &str) -> Result<(), WorldError> {
        match self.project.mounting.slot.get() {
            Some(job) => Err(WorldError::new("mount_landing", format!("the project's folders are being mounted (job {}); {path} was not changed: try again once it has landed", job.id)).with("path", path).with("job", job.id).with("retry", true)),
            None => Ok(()),
        }
    }

    /// Answers a project call on the main thread.
    pub(crate) fn project_call(&mut self, call: ProjectCall, w: Writer, by: &str) -> ToolOutput {
        // (Held in order while a sync writes, or while a mount's worker reads the disk: run when
        // it ends, each answered through its own reply.)
        if (self.project_syncing && waits_for_sync(&call)) || (self.project.mounting.slot.is_busy() && waits_for_mount(&call)) {
            self.project_deferred.push_back(Deferred { call, name: w.name.to_owned(), key: w.session.map(str::to_owned), by: by.to_owned(), tool_call: self.dispatch_call });
            return ToolOutput::text("{}");
        }
        match call {
            ProjectCall::List { prefix, kind, after, limit, reply } => {
                let _ = reply.send(ToolOutput::text(self.project_list(prefix.as_deref(), kind, after.as_deref(), limit).to_string()));
                ToolOutput::text("{}")
            }
            ProjectCall::RefreshPlan { mut paths, module_dir, reply } => {
                if let Some(dir) = module_dir {
                    if let Some((_, _, mod_paths)) = self.project_module_paths(&dir) {
                        paths.extend(mod_paths);
                    }
                }
                let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                let _ = reply.send(self.project.refresh_plan(&refs));
                ToolOutput::text("{}")
            }
            ProjectCall::Snapshot { path, version, context, refresh, reply } => {
                let skip_refresh = refresh.is_some();
                if let Some(done) = refresh {
                    self.project_refresh_apply(done);
                }
                let mut snap = self.project_snapshot_with(&path, version, context, skip_refresh);
                snap.claimed = self.swarm.claims.check_path(&project::journal_path(&path), w, Instant::now(), "writing it").err();
                let _ = reply.send(snap);
                ToolOutput::text("{}")
            }
            ProjectCall::Commit { path, base, file, replace_unreadable, also, refresh, reply } => {
                let skip_refresh = refresh.is_some();
                if let Some(done) = refresh {
                    self.project_refresh_apply(done);
                }
                // An elements.json that would let fire newly take or alter things under another
                // agent's claim is refused, unless a lead or the owner writes it (the lead,
                // 2026-11-25 and 2026-11-28). The check reads in the steps of a step job (rule
                // 15: 138 ms on the engine thread at 100,000 tagged things, review 2 of stage 6),
                // and the write is made by its last step, against the world as it is then.
                if path == crate::elementa::FILE {
                    let lead = self.swarm.authority_of_key(w.session.unwrap_or(w.name)) >= crate::authority::Authority::Lead;
                    let text = file.as_ref().map(|(_, t)| t.as_ref());
                    let check = if lead { None } else { crate::elementa::ClaimsCheck::start(&self.elementa, &self.world, self.world_generation, &self.swarm.claims, w, Instant::now(), text) };
                    if let Some(check) = check {
                        let job = ElementsCommit::new(self, check, ElementsWrite { path, base, file, replace_unreadable, also, skip_refresh, name: w.name.to_owned(), session: w.session.map(str::to_owned), by: by.to_owned() }, reply);
                        self.start_elements_commit(job, w);
                        return ToolOutput::text("{}");
                    }
                }
                self.project_commit_answer(path, base, file, replace_unreadable, also, skip_refresh, w, by, reply);
                ToolOutput::text("{}")
            }
            ProjectCall::Mount { dir, name, cancel, session, reply } => {
                if cancel {
                    self.project_mount_cancel(w, &session, &reply);
                } else if let Err(e) = self.swarm.claims.check_subtree(&project::journal_path(&name), w, Instant::now(), "project_mount") {
                    // Its files are imported under /project/<name> as `disk` (claims exempt: a
                    // human's edit can't be refused), so the agent asking is checked there first:
                    // a (re)mount can't overwrite files another agent claimed.
                    reply.refuse(&e);
                } else if let Some(job) = self.project_mount(dir, name, w, session, reply) {
                    // (The mount's job, for a caller whose wait ends before the mount does.)
                    return ToolOutput::text(Json::obj([("job", Json::from(job))]).to_string());
                }
                ToolOutput::text("{}")
            }
            ProjectCall::FixGate { dir } => self.project_fix_gate(&dir, w),
            ProjectCall::ModuleTexts { dir, refresh, reply } => {
                let texts = self.project_module_texts(&dir, refresh);
                let _ = reply.send(texts);
                ToolOutput::text("{}")
            }
            ProjectCall::OfKind { kind, max, reply } => {
                // The store, as it is now (the watcher imports outside edits within a second):
                // a filter over at most MAX_FILES entries, sharing the texts.
                let files = self.project_files_of_kind(kind, max);
                let _ = reply.send(files);
                ToolOutput::text("{}")
            }
            ProjectCall::Catalog { reply } => {
                // The store's mirror brought up to date by the files changed since (this
                // caller's own writes among them), then lent: a pointer to the shared entries,
                // the counts, and the model library for the caller's thread to ask about the
                // rows it shows. No walk of the store, no copy, no library lock and no disk here
                // (the project catalogue: docs/design/ORIENTATION.md, "Bounds").
                self.orient_refresh();
                let now = self.orient.now();
                let store = crate::catalog::Store { open: now.facts.project, files: self.orient.files(), unlisted: now.facts.unlisted.clone(), cut_short: now.facts.cut_short, capped: now.facts.capped.clone() };
                let _ = reply.send((store, Arc::clone(&self.library)));
                ToolOutput::text("{}")
            }
            ProjectCall::Owner { reply } => {
                // The identity key alone: a name given (or changed) by agent_hello later keeps them.
                let _ = reply.send(w.session.unwrap_or(w.name).to_owned());
                ToolOutput::text("{}")
            }
            ProjectCall::CommitFiles { files, reply } => {
                match self.project_commit_files(files, w, by) {
                    Err(c) => {
                        let _ = reply.send(c);
                    }
                    // Answered once every file is on disk (written on a worker), each file's
                    // disk state its own: a write still pending or held is said for that file.
                    Ok((seq, paths)) => self.project_sync_then(None, move |e, _, reloaded| {
                        let files = paths.iter().map(|p| {
                            let f = e.world.files().get(p);
                            let disk = if let Some(why) = e.project.pending.get(p) {
                                Json::obj([("pending", Json::from(why.as_str())), ("note", Json::from("the change is committed and journaled; the engine retries the write every second (project_list shows it)"))])
                            } else if e.project.held.contains_key(p) {
                                Json::obj([("held", Json::from("the file on disk can't be mirrored; the change is in the journal"))])
                            } else {
                                Json::from("written")
                            };
                            Json::obj([
                                ("path", Json::from(p.as_str())),
                                ("version", Json::from(f.map(|f| f.version))),
                                ("bytes", Json::from(f.map_or(0, |f| if f.kind.is_binary() { project::binary_bytes(f) } else { f.text.len() as u64 }))),
                                ("disk", disk),
                            ])
                        });
                        let j = Json::obj([("files", Json::arr(files)), ("journal", Json::from(seq)), ("reloaded", Json::arr(reloaded.into_iter().map(Json::from)))]);
                        let _ = reply.send(Committed::Done(j));
                    }),
                }
                ToolOutput::text("{}")
            }
            ProjectCall::CommitFixes { files, refresh, reply } => {
                let (mut done, written) = self.project_commit_fixes(files, refresh, w, by);
                match written {
                    None => {
                        let _ = reply.send(done);
                    }
                    // A fix that didn't reach the disk stops the rounds: the next build would
                    // compile the old text.
                    Some(paths) => self.project_sync_then(None, move |e, _, _| {
                        done.stop = paths.iter().any(|p| e.project.pending.contains_key(p) || e.project.held.contains_key(p));
                        done.committed = paths;
                        let _ = reply.send(done);
                    }),
                }
                ToolOutput::text("{}")
            }
        }
    }

    /// Snapshots up to `max` project files of `kind` from `World::files` without extra `.files()` sites.
    pub(crate) fn project_files_of_kind(&self, kind: FileKind, max: usize) -> Vec<crate::project_tools::KindFile> {
        self.world
            .files()
            .iter()
            .filter(|(_, f)| f.kind == kind)
            .take(max)
            .map(|(p, f)| (p.clone(), f.version, Arc::clone(&f.text), Arc::clone(&f.modified_by), f.modified_authority))
            .collect()
    }

    /// Applies disk checks completed on the caller's thread ([`project::RefreshPlan::execute`])
    /// into the store without touching the disk on the engine thread.
    pub(crate) fn project_refresh_apply(&mut self, done: project::RefreshDone) {
        let events = self.project.refresh_apply(done);
        if !events.is_empty() {
            self.project_import_as(events, false);
        }
    }

    fn project_snapshot(&mut self, path: &str, version: Option<u64>, context: bool) -> Snap {
        self.project_snapshot_with(path, version, context, false)
    }

    fn project_snapshot_with(&mut self, path: &str, version: Option<u64>, context: bool, skip_refresh: bool) -> Snap {
        if let Err(e) = project::check_path(path) {
            return Snap { error: Some(e), ..Snap::default() };
        }
        // Another spelling of a file the store has is that file on Windows: never a second entry
        // (looking it up on disk would find, and import, the other file).
        if let Some(e) = self.project_case_clash(path) {
            return Snap { error: Some(e), ..Snap::default() };
        }
        // Fresh from disk: caller-thread paths refresh off-thread via `RefreshPlan::execute`
        // (`skip_refresh = true`); direct engine callers fall back to `refresh`, except while a
        // background `ProjectSync` is in flight (`self.project_syncing`), where `SyncPlan::execute`
        // already owns disk-race detection (`Raced` / `WriteRaced`) and a concurrent `refresh`
        // could observe our own pending write between `write_entry` and `stamp`.
        if !skip_refresh && !self.project_syncing {
            if let Some(ev) = self.project.refresh(path) {
                self.project_import(vec![ev]);
            }
        }
        let located = self.project.locate(path);
        let kind = located.as_ref().and_then(|(m, rel)| project::kind_for(m.kind, rel));
        let current = self.world.files().get(path).cloned();
        let module_dir = located.filter(|(m, _)| m.kind == MountKind::Module).map(|(m, _)| m.root);
        let (at, later) = match (version, &current) {
            (Some(v), Some(c)) if v == c.version => (Some(Arc::clone(&c.text)), Vec::new()),
            (Some(v), _) => at_version(self.swarm.journal(), path, v),
            (None, _) => (None, Vec::new()),
        };
        let kind = current.as_ref().map(|f| f.kind).or(kind);
        let ctx = match (context, kind) {
            (true, Some(k)) => {
                let over = self.project_style_override();
                crate::project_kinds::context(path, k, self.world.files(), over.as_ref())
            }
            _ => Vec::new(),
        };
        let held = self.project.held.contains_key(path);
        Snap { kind, module_dir, current, at_version: at, later, context: ctx, error: None, held, claimed: None }
    }

    /// A project write made and answered on `reply`: at once, or once the file is on disk.
    #[allow(clippy::too_many_arguments, reason = "a commit's own fields, whose it is, and its answer")]
    fn project_commit_answer(&mut self, path: String, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, also: Option<crate::project_tools::Also>, skip_refresh: bool, w: Writer, by: &str, reply: crate::jobs::Reply<Committed>) {
        match self.project_commit_with(&path, base, file, replace_unreadable, also, skip_refresh, w, by, crate::write_policy::Rule::Project) {
            CommitStep::Now(done) => {
                let _ = reply.send(done);
            }
            // Answered once the file is on disk (written on a worker).
            CommitStep::Synced { seq, backup } => self.project_sync_then(Some(&path.clone()), move |e, disk, reloaded| {
                let version = e.world.files().get(&path).map(|f| f.version);
                let mut j = vec![("path", Json::from(path.as_str())), ("version", Json::from(version)), ("journal", Json::from(seq))];
                if let Some(f) = e.world.files().get(&path) {
                    j.push(("bytes", Json::from(if f.kind.is_binary() { project::binary_bytes(f) } else { f.text.len() as u64 })));
                } else {
                    j.push(("deleted", Json::Bool(true)));
                }
                j.push(("disk", disk));
                if let Some(b) = backup {
                    j.push(("backup", Json::from(b)));
                }
                j.push(("reloaded", Json::arr(reloaded.into_iter().map(Json::from))));
                let _ = reply.send(Committed::Done(Json::obj(j)));
            }),
        }
    }

    /// Starts the step job of an `elements.json` write whose claims check must read
    /// ([`ElementsCommit`]): a small check answers in its call.
    fn start_elements_commit(&mut self, mut job: ElementsCommit, w: Writer) {
        if !job.enter(self, w) {
            return;
        }
        let (reply, rx) = crate::jobs::channel();
        job.rx = Some(rx);
        // Dropped when the caller's protocol session closes; a write replayed after a sync (no
        // call being dispatched) is the engine's own and runs to its end. Its time ends a second
        // before the caller stops waiting, so that no write is made for a caller already gone.
        let (session, call) = match &self.dispatch_session {
            Some(s) => (s.clone(), self.dispatch_call),
            None => (w.session.unwrap_or(w.name).to_owned(), 0),
        };
        let start = crate::steps::StepStart {
            owner: crate::jobs::JobOwner::of(w),
            session,
            call,
            reply,
            deadline: Instant::now() + crate::project_tools::DEFERRED_WAIT.saturating_sub(Duration::from_secs(1)),
            class: crate::schedule::Class::Big,
        };
        self.step_job(start, Box::new(job));
    }

    /// One file's commit under `rule` for synchronous engine-thread callers (`project_put`,
    /// `project_remove`) that already refreshed immediately before in `project_snapshot`.
    /// Passes `skip_refresh = true` so a second refresh inside the same `&mut Engine` call cannot
    /// race an in-flight background `ProjectSync`.
    #[allow(clippy::too_many_arguments)]
    fn project_commit(&mut self, path: &str, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, also: Option<crate::project_tools::Also>, w: Writer, by: &str, rule: crate::write_policy::Rule) -> CommitStep {
        self.project_commit_with(path, base, file, replace_unreadable, also, true, w, by, rule)
    }

    #[allow(clippy::too_many_arguments)]
    fn project_commit_with(&mut self, path: &str, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, also: Option<crate::project_tools::Also>, skip_refresh: bool, w: Writer, by: &str, rule: crate::write_policy::Rule) -> CommitStep {
        match self.project_commit_now(path, base, file, replace_unreadable, also, skip_refresh, w, by, rule) {
            Ok((seq, backup)) => CommitStep::Synced { seq, backup },
            Err(c) => CommitStep::Now(c),
        }
    }

    /// The commit itself: `Ok((journal entry, backup))`, or why not.
    #[allow(clippy::too_many_arguments)]
    fn project_commit_now(&mut self, path: &str, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, also: Option<crate::project_tools::Also>, skip_refresh: bool, w: Writer, by: &str, rule: crate::write_policy::Rule) -> Result<(Option<u64>, Option<String>), Committed> {
        let authority = crate::authority::WriterAuthority::of_writer(&self.swarm, w);
        let (new, backup) = self.project_prepare_with(path, base, file, replace_unreadable, by, authority, skip_refresh)?;
        let tick = self.clock.tick();
        match self.world.commit(&mut self.swarm, tick, w, crate::journal::Kind::File, rule, |wd| file_commit(wd, path, new, also, by)) {
            Err(e) => Err(Committed::Refused(e)),
            Ok((_, seq)) => Ok((seq, backup)),
        }
    }

    /// Several files in one journal entry ([`ProjectCall::CommitFiles`]): each is checked as one
    /// commit checks its file (its base, its mount and kind, the store's room, the disk's
    /// budget), then all are written under the project rule, or none is.
    fn project_commit_files(&mut self, files: Vec<crate::project_tools::FileWrite>, w: Writer, by: &str) -> Result<(Option<u64>, Vec<String>), Committed> {
        // Two spellings of one file in one commit (one file on Windows and macOS): refused, as
        // a batch of the taste tools' is.
        check_batch(&files.iter().map(|(p, _, _)| p.as_str()).collect::<Vec<_>>(), crate::write_policy::Rule::Project, &[]).map_err(Committed::Refused)?;
        let authority = crate::authority::WriterAuthority::of_writer(&self.swarm, w);
        let mut puts = Vec::with_capacity(files.len());
        for (path, base, file) in files {
            let (new, _) = self.project_prepare(&path, base, Some(file), false, by, authority)?;
            puts.push((path, new));
        }
        // Each file was checked against the store as it is; together they must fit too (the
        // store's file count and bytes, the binary store's, and the disk's budget for all).
        if puts.len() > 1 {
            let mut view = self.world.files().clone();
            let mut disk_bytes = 0u64;
            for (p, f) in puts.iter().filter_map(|(p, f)| f.as_ref().map(|f| (p, f))) {
                project::room_for(&view, p, f.kind, f.text.len()).map_err(Committed::Refused)?;
                let bytes = if f.kind.is_binary() { project::binary_bytes(f) } else { f.text.len() as u64 };
                if f.kind.is_binary() {
                    project::room_for_binary(&view, p, bytes).map_err(Committed::Refused)?;
                }
                disk_bytes += bytes;
                view.insert(p.clone(), f.clone());
            }
            crate::disk::book().admit(crate::disk::Category::Project, disk_bytes, crate::disk::Need::Agent).map_err(|e| Committed::Refused(e.to_world()))?;
        }
        let paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).collect();
        let tick = self.clock.tick();
        match self.world.commit(&mut self.swarm, tick, w, crate::journal::Kind::File, crate::write_policy::Rule::Project, |wd| files_commit(wd, puts)) {
            Err(e) => Err(Committed::Refused(e)),
            Ok((_, seq)) => Ok((seq, paths)),
        }
    }

    /// Everything a project commit checks before it commits: the file `path` becomes (`None`:
    /// deleted) and where a replaced unreadable file's bytes went, or why not.
    fn project_prepare(&mut self, path: &str, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, by: &str, authority: crate::authority::WriterAuthority) -> Result<(Option<ProjectFile>, Option<String>), Committed> {
        self.project_prepare_with(path, base, file, replace_unreadable, by, authority, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn project_prepare_with(&mut self, path: &str, base: (u64, u64), file: Option<(FileKind, Arc<str>)>, replace_unreadable: bool, by: &str, authority: crate::authority::WriterAuthority, skip_refresh: bool) -> Result<(Option<ProjectFile>, Option<String>), Committed> {
        // Validate path unconditionally for every commit path (including `ProjectCall::CommitFiles`,
        // which does not go through `project_snapshot_with`), blocking Windows reserved DOS device
        // names (`con`/`nul`/`aux`/`prn`/`com1..9`/`lpt1..9`) and invalid segments before write.
        project::check_path(path).map_err(Committed::Refused)?;
        if let Some(e) = self.project_case_clash(path) {
            return Err(Committed::Refused(e));
        }
        if !skip_refresh && !self.project_syncing {
            if let Some(ev) = self.project.refresh(path) {
                self.project_import(vec![ev]);
            }
        }
        let cur = self.world.files().get(path);
        if (cur.map_or(0, |f| f.version), cur.map_or(0, |f| f.hash)) != base {
            return Err(Committed::Changed);
        }
        let Some((mount, rel)) = self.project.locate(path) else {
            return Err(Committed::Refused(WorldError::new("not_mirrored", format!("{path} isn't in a mount (project_list shows them)")).with("path", path)));
        };
        let Some(kind) = project::kind_for(mount.kind, &rel) else {
            return Err(Committed::Refused(WorldError::new("not_mirrored", format!("{path} isn't a kind of file the project mirrors")).with("path", path)));
        };
        // Never into a linked folder: the write could only fail, after the commit.
        if let Some(dir) = mount.disk_path(&rel).parent() {
            if let Err(e) = project::check_inside(&mount.root, dir) {
                return Err(Committed::Refused(WorldError::new("linked_folder", format!("{path}: {e}; nothing was changed (write somewhere that isn't behind a link)")).with("path", path)));
            }
        }
        // A note's place among the notes is held here, at the commit, against the notes as
        // they are now: a check made on a caller's snapshot let two writes at once pass it.
        if let (FileKind::Note, Some((_, text))) = (kind, &file) {
            if let Err(e) = note_guard(self.world.files(), path, text) {
                return Err(Committed::Refused(e));
            }
        }
        // The disk holds something that can't be mirrored: never overwritten unless asked to.
        let mut backup = None;
        if let Some((_, _, why)) = self.project.held.get(path).cloned() {
            if !replace_unreadable {
                return Err(Committed::Refused(
                    WorldError::new("disk_unreadable", format!("{path} was changed on disk into something that can't be mirrored ({why}); nothing was changed. Fix it on disk (it is imported then), or pass replace_unreadable: true to replace it (its bytes are backed up first)"))
                        .with("path", path)
                        .with("why", why.as_str()),
                ));
            }
            match self.project.back_up_and_release(path) {
                Ok(b) => backup = Some(b.display().to_string()),
                Err(e) => return Err(Committed::Refused(WorldError::new("backup_failed", format!("{path} couldn't be backed up before replacing it: {e}; nothing was changed")).with("path", path))),
            }
        }
        let new = match file {
            Some((_, text)) => {
                if let Err(e) = project::room_for(self.world.files(), path, kind, text.len()) {
                    return Err(Committed::Refused(e));
                }
                // Binary files: their bytes must be in the content store, within the store's bound.
                let disk_bytes = if kind.is_binary() {
                    let Some((id, bytes)) = crate::blobs::parse_pointer(&text) else {
                        return Err(Committed::Refused(WorldError::new("not_a_pointer", format!("{path} is a binary file: write it with project_upload")).with("path", path)));
                    };
                    if !self.content.as_ref().is_some_and(|c| c.has(id)) {
                        return Err(Committed::Refused(WorldError::new("not_kept", format!("{path}: its content {} isn't in the content store; upload it again", id.hex())).with("path", path)));
                    }
                    if let Err(e) = project::room_for_binary(self.world.files(), path, bytes) {
                        return Err(Committed::Refused(e));
                    }
                    bytes
                } else {
                    text.len() as u64
                };
                // Through the disk budget: refused below the free-space floor before anything changes.
                if let Err(e) = crate::disk::book().admit(crate::disk::Category::Project, disk_bytes, crate::disk::Need::Agent) {
                    return Err(Committed::Refused(e.to_world()));
                }
                if cur.is_none() {
                    // One file on Windows (which folds case in Unicode): refuse a second spelling
                    // everywhere, so projects stay portable.
                    let folded = project::fold_case(path);
                    if let Some(other) = self.world.files().keys().find(|p| project::fold_case(p) == folded) {
                        return Err(Committed::Refused(WorldError::new("case_clash", format!("{other} exists; {path} differs only in case, which is the same file on Windows")).with("path", path).with("existing", other.as_str())));
                    }
                }
                // Versions never repeat at a path, even across a delete (no ABA for expect_version).
                Some(ProjectFile::with_authority(kind, text, self.world.file_version_floor(path).max(base.0) + 1, Arc::from(by), authority))
            }
            None if cur.is_none() => return Err(Committed::Refused(WorldError::new("not_found", format!("there is no project file {path}")).with("path", path))),
            None => None,
        };
        Ok((new, backup))
    }

    /// Snapshots target files and their validation contexts (`project_kinds::context`: e.g. every
    /// UI screen for a theme) without running edits or `project_kinds::validate` on the engine
    /// thread. Run [`validate_batch`] on the caller's thread, then commit atomically via
    /// [`Engine::project_commit_batch`].
    pub(crate) fn project_batch_snapshot(&mut self, paths: &[String], refresh: Option<project::RefreshDone>, skip_refresh: bool, rule: crate::write_policy::Rule, records: &[&str]) -> Result<Vec<Snap>, WorldError> {
        if let Some(p) = paths.first() {
            self.store_mounting(p)?;
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        check_batch(&refs, rule, records)?;
        let no_disk = skip_refresh || refresh.is_some();
        if let Some(done) = refresh {
            self.project_refresh_apply(done);
        }
        let mut snaps = Vec::with_capacity(paths.len());
        for path in paths {
            let snap = self.project_snapshot_with(path, None, true, no_disk);
            if let Some(e) = snap.error {
                return Err(e);
            }
            if snap.kind.is_none() {
                return Err(WorldError::new("not_mirrored", format!("{path} isn't a kind of file the project mirrors")).with("path", path.as_str()));
            }
            snaps.push(snap);
        }
        Ok(snaps)
    }

    /// Verifies that every `(path, (version, hash))` base still matches the live store (returning
    /// `busy` if any changed in between). Used before recording a review decision so a stale
    /// pre-validated taste batch fails cleanly before marking the submission decided.
    pub(crate) fn project_bases_match(&self, bases: &[(String, (u64, u64))]) -> Result<(), WorldError> {
        for (path, base) in bases {
            let cur = self.world.files().get(path);
            if (cur.map_or(0, |f| f.version), cur.map_or(0, |f| f.hash)) != *base {
                return Err(WorldError::new("busy", format!("{path} changed while it was being written; nothing was changed (try again)")).with("path", path.as_str()).with("stale_base", true));
            }
        }
        Ok(())
    }

    /// Commits a caller-thread pre-validated batch (`Vec<PreparedPut>`) atomically in **one**
    /// `World::commit` under `rule`: zero disk refresh, zero edits and zero
    /// `project_kinds::validate` on the engine thread. Returns `busy` if any file's
    /// `(version, hash)` base changed since snapshot, while preserving `check_batch`, case-clash
    /// checks, `records` confinement, room/disk checks and `unchanged` semantics.
    pub(crate) fn project_commit_batch(&mut self, batch: Vec<PreparedPut>, w: Writer, by: &str, rule: crate::write_policy::Rule, records: &[&str]) -> Result<Vec<Json>, WorldError> {
        if let Some(first) = batch.first() {
            self.store_mounting(&first.path)?;
        }
        let refs: Vec<&str> = batch.iter().map(|p| p.path.as_str()).collect();
        check_batch(&refs, rule, records)?;
        let authority = crate::authority::WriterAuthority::of_writer(&self.swarm, w);
        let mut files: Vec<(String, Option<ProjectFile>)> = Vec::with_capacity(batch.len());
        let mut answers: Vec<Option<Json>> = Vec::with_capacity(batch.len());
        for PreparedPut { path, base, file } in batch {
            match file {
                None => {
                    if let Some(e) = self.project_case_clash(&path) {
                        return Err(e);
                    }
                    let cur = self.world.files().get(&path);
                    if (cur.map_or(0, |f| f.version), cur.map_or(0, |f| f.hash)) != base {
                        return Err(WorldError::new("busy", format!("{path} changed while it was being written; nothing was changed (try again)")).with("path", path.as_str()).with("stale_base", true));
                    }
                    answers.push(Some(Json::obj([("path", Json::from(path.as_str())), ("version", Json::from(cur.map(|f| f.version))), ("unchanged", Json::Bool(true))])));
                }
                Some((kind, text)) => {
                    let new = match self.project_prepare_with(&path, base, Some((kind, text)), false, by, authority, true) {
                        Ok((new, _)) => new,
                        Err(Committed::Refused(e)) => return Err(e),
                        Err(Committed::Changed | Committed::Done(_)) => {
                            return Err(WorldError::new("busy", format!("{path} changed while it was being written; nothing was changed (try again)")).with("path", path.as_str()).with("stale_base", true))
                        }
                    };
                    answers.push(None);
                    files.push((path, new));
                }
            }
        }
        if files.len() > 1 {
            let mut view = self.world.files().clone();
            let mut disk_bytes = 0u64;
            for (p, f) in files.iter().filter_map(|(p, f)| f.as_ref().map(|f| (p, f))) {
                project::room_for(&view, p, f.kind, f.text.len())?;
                let bytes = if f.kind.is_binary() { project::binary_bytes(f) } else { f.text.len() as u64 };
                if f.kind.is_binary() {
                    project::room_for_binary(&view, p, bytes)?;
                }
                disk_bytes += bytes;
                view.insert(p.clone(), f.clone());
            }
            crate::disk::book().admit(crate::disk::Category::Project, disk_bytes, crate::disk::Need::Agent).map_err(|e| e.to_world())?;
        }
        if !files.is_empty() {
            let tick = self.clock.tick();
            let paths: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
            let seq = self
                .world
                .commit(&mut self.swarm, tick, w, crate::journal::Kind::File, rule, |wd| files_commit(wd, files))?
                .1;
            self.project_sync_then(None, |_, _, _| {});
            let mut written = paths.into_iter();
            for a in answers.iter_mut().filter(|a| a.is_none()) {
                let path = written.next().unwrap_or_default();
                let version = self.world.files().get(&path).map(|f| f.version);
                *a = Some(Json::obj([("path", Json::from(path.as_str())), ("version", Json::from(version)), ("journal", Json::from(seq)), ("disk", Json::from("syncing"))]));
            }
        }
        Ok(answers.into_iter().flatten().collect())
    }

    /// Several project files written as `w` in **one** commit under `rule` (one tool call, one
    /// commit, AGENTS rule 14: a taste decision and the results it writes, or a gallery with the
    /// configurator state that names it). Each `(path, edit)` is validated as
    /// [`Engine::project_put`] validates one; a file whose text doesn't change is left out (its
    /// answer says `unchanged`). All or nothing: any refusal writes none of them. The answers come
    /// in the order asked.
    ///
    /// Two paths of one batch that fold to the same name (`a.json`, `A.json`: one file on Windows)
    /// are refused with `case_clash`. Under `Rule::TasteResult` taste state may be written only at
    /// `records`, the paths the caller names as the decision's record (that gallery,
    /// suggestions.json, onboarding.json); any other taste-state path is refused `reserved` (the
    /// M4 final review: an apply target spelled `taſte/...` reached taste state).
    pub(crate) fn project_put_all(&mut self, puts: Vec<(String, PutEdit<'_>)>, w: Writer, by: &str, rule: crate::write_policy::Rule, records: &[&str]) -> Result<Vec<Json>, WorldError> {
        let (paths, edits): (Vec<String>, Vec<PutEdit<'_>>) = puts.into_iter().unzip();
        let snaps = self.project_batch_snapshot(&paths, None, self.project_syncing, rule, records)?;
        let batch = validate_batch(&paths, &snaps, edits)?;
        self.project_commit_batch(batch, w, by, rule, records)
    }

    /// Writes project file `path` as `w` from its current text (`None`: it doesn't exist yet),
    /// validated by kind like an agent's write, then committed through the write policy
    /// (`Rule::Project`: claim-checked, journaled, undoable) and synced to disk. The taste tools'
    /// files (galleries, picks, boards, onboarding) and what their approvals edit (style.toml, a
    /// theme) go through here (docs/design/GALLERIES.md).
    pub(crate) fn project_put(&mut self, path: &str, edit: impl FnOnce(Option<&str>) -> Result<String, WorldError>, w: Writer, by: &str, rule: crate::write_policy::Rule) -> Result<Json, WorldError> {
        self.store_mounting(path)?;
        let snap = self.project_snapshot(path, None, true);
        if let Some(e) = snap.error {
            return Err(e);
        }
        let Some(kind) = snap.kind else {
            return Err(WorldError::new("not_mirrored", format!("{path} isn't a kind of file the project mirrors")).with("path", path));
        };
        let old = snap.current.as_ref().map(|f| Arc::clone(&f.text));
        let text = edit(old.as_deref())?;
        if old.as_deref() == Some(text.as_str()) {
            return Ok(Json::obj([("path", Json::from(path)), ("version", Json::from(snap.current.as_ref().map(|f| f.version))), ("unchanged", Json::Bool(true))]));
        }
        let problems = crate::project_kinds::validate(path, kind, &text, old.as_deref(), &snap.context);
        if let Some(p) = problems.iter().find(|p| p.is_error()) {
            return Err(WorldError::new("invalid_file", format!("{path}: {} ({}); nothing was changed", p.message, p.code)).with("path", path).with("problem", p.to_json()));
        }
        let base = snap.current.as_ref().map_or((0, 0), |f| (f.version, f.hash));
        // The caller names its rule: the taste savers (galleries, suggestions, boards,
        // onboarding) pass `Rule::Taste`, writers of results `Rule::Project`. Never derived from
        // the path (taste review 2: gallery_apply into a taste file got the taste rule).
        let step = self.project_commit(path, base, Some((kind, Arc::from(text))), false, None, w, by, rule);
        self.project_step_now(path, step, "written")
    }

    /// Deletes project file `path` as `w` under the caller's `rule` (claims, journal and undo as
    /// any write; `gallery_delete` deletes taste state so).
    pub(crate) fn project_remove(&mut self, path: &str, w: Writer, by: &str, rule: crate::write_policy::Rule) -> Result<Json, WorldError> {
        self.store_mounting(path)?;
        let snap = self.project_snapshot(path, None, true);
        if let Some(e) = snap.error {
            return Err(e);
        }
        let Some(current) = snap.current.as_ref() else {
            return Err(WorldError::new("not_found", format!("{path} doesn't exist")).with("path", path));
        };
        let step = self.project_commit(path, (current.version, current.hash), None, false, None, w, by, rule);
        self.project_step_now(path, step, "deleted")
    }

    /// A commit's answer for engine-thread callers (the taste tools): at once, with the journal
    /// entry and version; the disk follows on the project lane (`disk: syncing`), as for any
    /// project write, so the engine thread never waits for a file.
    fn project_step_now(&mut self, path: &str, step: CommitStep, what: &str) -> Result<Json, WorldError> {
        match step {
            CommitStep::Now(Committed::Done(j)) => Ok(j),
            CommitStep::Now(Committed::Refused(e)) => Err(e),
            CommitStep::Now(Committed::Changed) => Err(WorldError::new("busy", format!("{path} changed while it was being {what}; nothing was changed (try again)")).with("path", path)),
            CommitStep::Synced { seq, .. } => {
                self.project_sync_then(Some(path), |_, _, _| {});
                let version = self.world.files().get(path).map(|f| f.version);
                Ok(Json::obj([("path", Json::from(path)), ("version", Json::from(version)), ("journal", Json::from(seq)), ("disk", Json::from("syncing"))]))
            }
        }
    }

    /// The mounts, the disk's state and one page of files.
    fn project_list(&self, prefix: Option<&str>, kind: Option<FileKind>, after: Option<&str>, limit: usize) -> Json {
        let files = self.world.files();
        let mounts: Vec<Json> = self
            .project
            .mounts()
            .iter()
            .map(|m| {
                // (The project-root mount has no prefix: its files are the ones it mirrors.)
                let n = if m.name.is_empty() { files.keys().filter(|p| m.rel_of(p).is_some()).count() } else { files.range(format!("{}/", m.name)..).take_while(|(p, _)| p.starts_with(&format!("{}/", m.name))).count() };
                let mut f = vec![("name", Json::from(m.name.as_str())), ("folder", Json::from(m.root.display().to_string())), ("files", Json::from(n))];
                if m.kind == MountKind::Root {
                    f.push(("holds", Json::from("the project's own files, named as they lie: game.json (the game file), elements.json (what Elementa knows of the project's things) and notes/<id>.md (what the project remembers: the memory_* tools)")));
                }
                if let Some((skipped, truncated)) = self.project.skipped.get(&m.name) {
                    if !skipped.is_empty() {
                        f.push(("skipped", Json::arr(skipped.iter().take(10).map(|(p, why)| Json::obj([("path", Json::from(p.as_str())), ("why", Json::from(why.as_str()))])))));
                    }
                    if *truncated {
                        f.push(("scan_truncated", Json::Bool(true)));
                    }
                }
                Json::obj(f)
            })
            .collect();
        let mut out = vec![("mounts", Json::Arr(mounts))];
        if !self.project.pending.is_empty() {
            out.push(("disk_pending", Json::arr(self.project.pending.iter().take(20).map(|(p, e)| Json::obj([("path", Json::from(p.as_str())), ("error", Json::from(e.as_str()))])))));
        }
        if !self.project.held.is_empty() {
            out.push(("disk_unreadable", Json::arr(self.project.held.iter().take(20).map(|(p, (_, _, why))| Json::obj([("path", Json::from(p.as_str())), ("why", Json::from(why.as_str()))])))));
        }
        if !self.project.conflicts.is_empty() {
            out.push(("disk_conflicts", Json::arr(self.project.conflicts.iter().rev().take(10).map(|c| Json::obj([("path", Json::from(c.path.as_str())), ("message", Json::from(c.message.as_str()))])))));
        }
        let mut page = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        let start = after.map_or(std::ops::Bound::Unbounded, |a| std::ops::Bound::Excluded(a.to_owned()));
        let matching = files.range::<String, _>((start, std::ops::Bound::Unbounded)).filter(|(p, f)| prefix.is_none_or(|x| p.starts_with(x)) && kind.is_none_or(|k| f.kind == k));
        let total = files.iter().filter(|(p, f)| prefix.is_none_or(|x| p.starts_with(x)) && kind.is_none_or(|k| f.kind == k)).count();
        for (p, f) in matching {
            if page.len() == limit || bytes > LIST_BYTES {
                next = page.last().and_then(|j: &Json| j.get("path")).and_then(Json::as_str).map(str::to_owned);
                break;
            }
            let size = if f.kind.is_binary() { project::binary_bytes(f) } else { f.text.len() as u64 };
            let mut item = vec![("path", Json::from(p.as_str())), ("kind", Json::from(f.kind.name())), ("version", Json::from(f.version)), ("bytes", Json::from(size)), ("by", Json::from(&*f.modified_by))];
            if self.project.pending.contains_key(p) {
                item.push(("disk", Json::from("pending")));
            }
            let j = Json::obj(item);
            bytes += j.to_string().len();
            page.push(j);
        }
        out.push(("total", Json::from(total)));
        out.push(("files", Json::Arr(page)));
        if let Some(n) = next {
            out.push(("next_cursor", Json::from(n)));
        }
        Json::obj(out)
    }

    /// `project_mount`: a mount already running is refused here (`job_busy`, naming whose); the
    /// module's folder is checked (its own checks, an overlap, then the mount limit and a name
    /// taken by another folder, in that order), listed and read on a worker ([`mount_work`]), and taken into
    /// the store when it is back ([`Engine::project_mount_landed`]), which answers `reply`.
    fn project_mount(&mut self, dir: PathBuf, name: String, w: Writer, session: String, reply: crate::jobs::Reply) -> Option<u64> {
        if self.project.mounting.slot.is_busy() {
            reply.refuse(&self.project.mounting.slot.busy());
            return None;
        }
        // (The limit and a name taken are facts of the engine's own state, taken here; they are
        // refused on the worker, after the folder's own checks, in the order a mount has always
        // refused them: `module_check`.)
        let mounts = self.project.mounts();
        let full = !mounts.iter().any(|m| m.name == name) && self.project.module_mounts() >= project::MAX_MODULE_MOUNTS;
        let taken = mounts.iter().find(|m| m.name == name && m.root != dir).map(|m| m.root.clone());
        // (The project-root mount holds every module's folder and mirrors none of its files.)
        let others = mounts.into_iter().filter(|m| m.kind != MountKind::Root).collect();
        let owner = crate::jobs::JobOwner::of(w);
        let ask = MountAsk { mounts: vec![Mount { name, root: dir.clone(), kind: MountKind::Module }], module: Some(ModuleAsk { dir, others, full, taken }), start: None, agent: Some((owner.clone(), session, self.dispatch_call)) };
        self.project_mount_begin(owner, reply, ask)
    }

    /// Starts a mount's job (its owner, its one answer) and its read on the project lane.
    fn project_mount_begin(&mut self, owner: crate::jobs::JobOwner, reply: crate::jobs::Reply, ask: MountAsk) -> Option<u64> {
        let stop = Arc::new(AtomicBool::new(false));
        let Ok(job) = self.project.mounting.slot.start(owner, reply, || Ok(()), || project::Mounting { stop: Arc::clone(&stop) }, || ToolOutput::text("{}")) else { return None };
        let id = job.id;
        self.project_mount_read(id, stop, ask);
        Some(id)
    }

    /// The shutdown's first steps (`run_with`): a mount in progress stops first, so that the
    /// drain does not wait out a long read and a read that comes back during it lands nothing;
    /// then the writes and answers the workers owe complete, for `limit` at most.
    pub(crate) fn shutdown_workers(&mut self, limit: Duration) {
        self.project_mount_stop();
        self.workers_drain(limit);
    }

    /// At shutdown: a mount in progress stops. Its worker is told to stop reading (the engine
    /// does not wait out a long read, and nothing of it lands), and its caller is answered.
    pub(crate) fn project_mount_stop(&mut self) {
        // (A landing in slices lands nothing more.)
        if self.project_landing.take().is_some() {
            self.project.mounting.reads -= 1;
        }
        if let Some(job) = self.project.mounting.slot.take() {
            job.state.stop.store(true, Ordering::Relaxed);
            job.answer(ToolOutput::error(Json::obj([("error", Json::from("shutting_down")), ("message", Json::from("the engine is shutting down; the mount was stopped and nothing was mounted"))]).to_string()));
        }
    }

    /// Offloads job `id`'s disk work ([`mount_work`]) on the project lane, after any sync's
    /// writes and before the next (no sync starts while it reads). Its result is taken in by
    /// [`Engine::project_mount_landed`]; a refusal of the worker pool answers the job now.
    fn project_mount_read(&mut self, id: u64, stop: Arc<AtomicBool>, ask: MountAsk) {
        let (limits, content) = (self.project.limits, self.project.content().cloned());
        let generation = self.world_generation;
        let job = match &ask.agent {
            Some((owner, session, call)) => crate::workers::Offload::agent(crate::workers::JobKind::ProjectMount, owner.clone(), session, *call),
            None => crate::workers::Offload::engine(crate::workers::JobKind::ProjectMount),
        }
        .lane(crate::workers::Lane::Project)
        .class(crate::schedule::Class::Disk);
        let kept = ask.clone();
        self.project.mounting.reads += 1;
        let work = move |cancel: &crate::workers::Cancel| mount_work(&ask, limits, content.as_deref(), &|| stop.load(Ordering::Relaxed) || cancel.is_set());
        if let Err(e) = self.offload(job, work, move |e: &mut Engine, r| e.project_mount_landed(id, generation, kept, r)) {
            self.project.mounting.reads -= 1;
            if let Some(j) = self.project.mounting.slot.take() {
                j.reply().refuse(&e);
            }
            self.project_mount_after();
        }
    }

    /// A mount's worker is back. Job `id` no longer running (its owner cancelled it): dropped,
    /// nothing written. The world replaced since the read began (`generation`: a load): the
    /// disk is read again once the loaded world's files are on it, so that what the disk held
    /// before the load never lands in the world that replaced it. Otherwise its files are
    /// taken into the store as one `disk` entry, through the store's checks and the write
    /// policy ([`Engine::project_import_as`]), and the job answered.
    fn project_mount_landed(&mut self, id: u64, generation: u64, ask: MountAsk, r: Result<Worked, crate::workers::Failed>) {
        let _z = specula_core::profile::zone("project.mount_landed");
        self.project.mounting.reads -= 1;
        if self.project.mounting.slot.get().is_none_or(|j| j.id != id) {
            self.project_mount_after();
            return;
        }
        let worked = match r {
            Ok(w) => w,
            Err(f) => {
                if let Some(j) = self.project.mounting.slot.take() {
                    j.answer(f.to_output(crate::workers::JobKind::ProjectMount));
                }
                self.project_mount_after();
                return;
            }
        };
        let (mounts, read, workspace) = match worked {
            Worked::Refused(out) => {
                if let Some(j) = self.project.mounting.slot.take() {
                    j.answer(out);
                }
                self.project_mount_after();
                return;
            }
            Worked::Read { read, .. } if read.cancelled => {
                if let Some(j) = self.project.mounting.slot.take() {
                    j.answer(crate::workers::Failed::Cancelled.to_output(crate::workers::JobKind::ProjectMount));
                }
                self.project_mount_after();
                return;
            }
            Worked::Read { mounts, read, workspace } => (mounts, read, workspace),
        };
        if generation != self.world_generation {
            self.project_mount_again(id, ask);
            return;
        }
        // Taken in a slice at a time ([`LANDING_SLICE`] files looked at a pass): the first now,
        // the rest in the passes after ([`Engine::project_landing_pump`]). Until it has landed
        // the mount's job is running: calls to the store stay held, and no sync starts.
        // (Against the claims as they are now: a claimed file is never planned to be displaced,
        // so the take's refusals and the import's agree: review 6, finding 6.)
        self.project_tell_claimed();
        let taking = self.project.take_begin(read, self.world.files());
        self.project.mounting.reads += 1;
        self.project_landing = Some(Landing { id, generation, ask, mounts, workspace, rev: self.world.files_revision(), taking, again: 0 });
        self.project_landing_pump();
    }

    /// The world was replaced while mount `id` read the disk: the disk is read again once the
    /// replacing world's files are written.
    fn project_mount_again(&mut self, id: u64, ask: MountAsk) {
        specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "project.mount_again", why = "the world was replaced while the mount read the disk");
        let stop = self.project.mounting.slot.get().map(|j| Arc::clone(&j.state.stop)).unwrap_or_default();
        self.project_sync_then(None, move |e, _, _| {
            if e.project.mounting.slot.get().is_some_and(|j| j.id == id) {
                e.project_mount_read(id, stop, ask);
            }
        });
    }

    /// Takes in the next slice of a landing mount's read, once a pass (both loops call it), and
    /// lands it when every file has been looked at. A slice looks at [`LANDING_SLICE`] files at
    /// most, so a read of any size holds the engine thread a slice at a time. Between two
    /// slices: a mount cancelled or stopped lands nothing; a world replaced is read again; a
    /// store changed is taken again from its first file (twice; after that the take goes on a
    /// slice a pass against the store as it is, so that a store that changed at every pass could
    /// not keep a mount from landing). The store does not change while a mount lands: that branch
    /// is a defence (`a_landing_cannot_see_the_store_change`).
    pub(crate) fn project_landing_pump(&mut self) {
        let Some(mut l) = self.project_landing.take() else { return };
        let _z = specula_core::profile::zone("project.landing");
        if self.project.mounting.slot.get().is_none_or(|j| j.id != l.id) {
            self.project.mounting.reads -= 1;
            self.project_mount_after();
            return;
        }
        if l.generation != self.world_generation {
            self.project.mounting.reads -= 1;
            self.project_mount_again(l.id, l.ask);
            return;
        }
        let slice = self.landing_slice;
        // Claims are not held while a mount lands: one taken between two slices changes which
        // files the take may displace, so it is taken again as for a store that changed, and the
        // take's refusals and the import's agree (review 6, finding 6).
        let claims_moved = self.project_tell_claimed();
        let store_moved = self.world.files_revision() != l.rev;
        if store_moved || claims_moved {
            // Nothing that changes the store runs while a mount lands (every path is held,
            // refused or reads again: docs/design/WORKERS.md, "What a mount holds"), so a store
            // that moved is a defence, not a path. Twice the take begins again; after that it
            // goes on, still a slice a pass, against the store and claims as they are, and the
            // import's own checks of the store's limits decide what lands (review 6, finding 5:
            // the rest in one pass held the engine thread about 57 ms on a start of 19,990
            // recipes).
            if l.again < 2 {
                let why = if store_moved { "the store changed between two slices of a mount's landing" } else { "the claims changed between two slices of a mount's landing" };
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "project.landing_again", why = why, again = u64::from(l.again));
                self.project.take_again(&mut l.taking, self.world.files());
                l.again += 1;
            } else {
                specula_core::trace_event!(&crate::trace_sink::ENGINE, Warn, "project.landing_on", why = "the store changed between two slices of a mount's landing again: taken on as it is", again = u64::from(l.again));
            }
            l.rev = self.world.files_revision();
        }
        let (from, found) = l.taking.progress();
        if from < found {
            let done = {
                let _z = specula_core::profile::zone("project.take_mounted");
                self.project.take_some(&mut l.taking, self.world.files(), slice)
            };
            // (The landing itself, the import and the commit of up to the store's 4,096 files,
            // goes in a pass of its own after a pass that looked at half a slice or more: the
            // two together are more than a pass may hold. Measured 2026-12-05, release: 26.3 ms
            // for a last slice of 3,621 files and the landing of 3,855 together.)
            let looked = l.taking.progress().0 - from;
            if !done || looked >= self.landing_slice / 2 {
                self.project_landing = Some(l);
                return;
            }
        }
        self.project.mounting.reads -= 1;
        self.project_mount_land(l);
    }

    /// A mount whose every file has been looked at lands: its files are imported as one `disk`
    /// entry, and its caller is answered.
    fn project_mount_land(&mut self, l: Landing) {
        let Landing { ask, mounts, workspace, taking, .. } = l;
        // An agent's (re)mount writes its files over what is under its name, as `disk` (claims
        // exempt): another agent's claim taken there while the folder was read refuses it now,
        // when the files would be written, as at the call.
        if let (Some((owner, _, _)), Some(m)) = (&ask.agent, mounts.first()) {
            if let Err(e) = self.swarm.claims.check_subtree(&project::journal_path(&m.name), Writer::new(&owner.name, Some(&owner.key)), Instant::now(), "project_mount") {
                if let Some(j) = self.project.mounting.slot.take() {
                    j.reply().refuse(&e);
                }
                self.project_mount_after();
                return;
            }
        }
        let clean = ask.start.and_then(|(_, rev)| rev).filter(|r| *r == self.world.revision());
        let names: Vec<String> = mounts.iter().map(|m| m.name.clone()).collect();
        self.project_tell_claimed();
        let found = self.project.take_end(mounts, taking);
        let events = found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect();
        let n = self.project_import_as(events, false).len();
        if clean.is_some() {
            // Mounting moves the world's revision, but nothing a world file holds has changed: a
            // world that was clean before the mount stays clean (no false "unsaved changes").
            self.saved_revision = self.world.revision();
            self.saved_seq = self.swarm.journal().last_seq();
        }
        let out = if let Some((began, _)) = ask.start {
            // (Said with counts only: what the mounts read and how long they took, from the
            // start to the landing, for whoever measures a large project's start.)
            let left_out: usize = self.project.unlisted_tally().values().sum();
            specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "project.mounted", files = self.world.files().len() as u64, left_out = left_out as u64, text_bytes_read = self.project.bytes_read[0], binary_bytes_read = self.project.bytes_read[1], ms = began.elapsed().as_secs_f64() * 1000.0);
            if n > 0 {
                eprintln!("specula: {n} project files mirrored (project_list)");
            }
            ToolOutput::text(Json::obj([("mounted", Json::from(n))]).to_string())
        } else {
            let name = &names[0];
            let files = self.world.files().range(format!("{name}/")..).take_while(|(p, _)| p.starts_with(&format!("{name}/"))).count();
            let mut j = Json::obj([("mount", Json::from(name.as_str())), ("files", Json::from(files)), ("imported", Json::from(n))]);
            if workspace {
                j.set("warning", Json::from("workspace_member: this module belongs to the engine's own Cargo workspace, so an edit that doesn't compile breaks the whole workspace's cargo build and cargo test, not just this module (manifests and paths are still checked on every commit)"));
            }
            ToolOutput::text(j.to_string())
        };
        if let Some(j) = self.project.mounting.slot.take() {
            j.answer(out);
        }
        // The start's landing only marks itself landed: the rest (Elementa following the file,
        // what waited for the mount, the gate) is the release's, from the loop's next pass
        // (docs/design/WORKERS.md, "The start mount lands before tick 1", section 2).
        if ask.start.is_some() {
            if let Some(crate::StartHold::Reading { landed, .. }) = self.start_hold.as_mut() {
                *landed = true;
                return;
            }
        }
        self.project_mount_after();
    }

    /// `project_mount {cancel: true}`: the caller's mount in progress stops (only its owner may
    /// cancel it: `not_job_owner` names whose it is; the start's is the engine's). Its caller is
    /// answered `cancelled` now; its worker stops reading, and what it read is dropped.
    fn project_mount_cancel(&mut self, w: Writer, session: &str, reply: &crate::jobs::Reply) {
        let authority = crate::authority::authority(&self.swarm, session);
        match self.project.mounting.slot.cancel(&crate::jobs::JobOwner::of(w), authority, false) {
            Err(e) => {
                reply.refuse(&e);
            }
            Ok(None) => {
                let _ = reply.send(ToolOutput::text(Json::obj([("cancelled", Json::Null), ("note", Json::from("no mount was running"))]).to_string()));
            }
            Ok(Some(job)) => {
                job.state.stop.store(true, Ordering::Relaxed);
                let id = job.id;
                job.answer(ToolOutput::error(Json::obj([("error", Json::from("cancelled")), ("message", Json::from("the mount was cancelled by its owner; nothing was mounted"))]).to_string()));
                let _ = reply.send(ToolOutput::text(Json::obj([("cancelled", Json::from(id))]).to_string()));
                self.project_mount_after();
            }
        }
    }

    /// After a mount ends (landed, refused or cancelled): the orientation brought up to date,
    /// the calls held for it run in order, and a sync asked for meanwhile starts.
    fn project_mount_after(&mut self) {
        // The start's mount ended without landing (its worker panicked, its read was refused,
        // it was stopped): the hold fails, with the job's answer (section 4). Never after
        // `start_end`, which takes the hold.
        if matches!(self.start_hold, Some(crate::StartHold::Reading { landed: false, .. })) && !self.project.mounting.slot.is_busy() {
            self.start_failed();
        }
        self.orient.set_mounting(false);
        self.orient_refresh();
        self.project_run_deferred();
        if !self.project_waiters.is_empty() {
            self.project_sync_start();
        }
        self.project_after_request();
        // The hosted game's timeline requests kept while the mount ran are served now, before
        // its next tick (review 6, finding 2).
        if !self.project.mounting.slot.is_busy() {
            self.serve_game_timelines();
        }
    }

    /// `case_clash` when the store has `path` under another spelling (Unicode case folding).
    fn project_case_clash(&self, path: &str) -> Option<WorldError> {
        if self.world.files().contains_key(path) {
            return None;
        }
        let folded = project::fold_case(path);
        let other = self.world.files().keys().find(|p| project::fold_case(p) == folded)?;
        Some(WorldError::new("case_clash", format!("{other} exists; {path} differs only in case, which is the same file on Windows: use {other}")).with("path", path).with("existing", other.as_str()))
    }

    /// The engine's `--style FILE` text, which governs every recipe when given.
    fn project_style_override(&self) -> Option<Arc<str>> {
        let path = self.library.lock().style_override()?.to_path_buf();
        project::read_text(&path).ok().map(|(t, _)| t)
    }

    /// The mount of a module folder, if it is mounted.
    fn project_module_mount(&self, dir: &std::path::Path) -> Option<Mount> {
        let dir = specula_logic::fix::canonical(dir);
        self.project.mounts().into_iter().find(|m| m.kind == MountKind::Module && specula_logic::fix::canonical(&m.root) == dir)
    }

    /// A mounted module's mount, path prefix (`<name>/`) and all mirrored store paths under it.
    fn project_module_paths(&self, dir: &std::path::Path) -> Option<(Mount, String, Vec<String>)> {
        let m = self.project_module_mount(dir)?;
        let prefix = format!("{}/", m.name);
        let paths: Vec<String> = self.world.files().range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)).map(|(p, _)| p.clone()).collect();
        Some((m, prefix, paths))
    }

    /// `logic_build {fix: true}` on a mounted module: refused while another agent holds a claim
    /// on any of its files (the fixes would write them).
    fn project_fix_gate(&mut self, dir: &std::path::Path, w: Writer) -> ToolOutput {
        let Some(m) = self.project_module_mount(dir) else { return ToolOutput::text("{}") };
        match self.swarm.claims.check_subtree(&project::journal_path(&m.name), w, std::time::Instant::now(), "apply fixes to") {
            Ok(()) => ToolOutput::text(Json::obj([("mount", Json::from(m.name.as_str()))]).to_string()),
            Err(e) => ToolOutput::error(e.to_json().to_string()),
        }
    }

    /// A mounted module's files as the store holds them (outside edits imported first): what a
    /// fix build compiles, so its fixes are worked out against exactly these texts.
    ///
    /// Refused (`disk_out_of_sync`, naming the files) while any of them is held, has a write
    /// pending, or isn't on disk as the store has it: Cargo compiles the disk, and fixes worked
    /// out against other text would cut into it.
    fn project_module_texts(&mut self, dir: &std::path::Path, refresh: Option<project::RefreshDone>) -> Result<Vec<ModuleText>, Json> {
        let Some((m, prefix, paths)) = self.project_module_paths(dir) else { return Ok(Vec::new()) };
        if let Some(done) = refresh {
            self.project_refresh_apply(done);
        } else {
            let events: Vec<Event> = paths.iter().filter_map(|p| self.project.refresh(p)).collect();
            if !events.is_empty() {
                self.project_import(events);
            }
        }
        let out_of_sync: Vec<Json> = self
            .world
            .files()
            .range(prefix.clone()..)
            .take_while(|(p, _)| p.starts_with(&prefix))
            .filter_map(|(p, f)| {
                let why = if let Some((_, _, why)) = self.project.held.get(p) {
                    format!("held: the disk holds something that can't be mirrored ({why})")
                } else if let Some(e) = self.project.pending.get(p) {
                    format!("its last write hasn't reached the disk ({e})")
                } else if self.project.stamp_of(p).map(|s| s.hash) != Some(f.hash) {
                    "the disk doesn't hold the store's text".to_owned()
                } else {
                    return None;
                };
                Some(Json::obj([("path", Json::from(p.as_str())), ("why", Json::from(why))]))
            })
            .collect();
        if !out_of_sync.is_empty() {
            return Err(Json::obj([
                ("error", Json::from("disk_out_of_sync")),
                ("message", Json::from(format!("{} of the module's files aren't on disk as the store has them, and Cargo compiles the disk: fix them first (project_list shows held and pending files); nothing was built or fixed", out_of_sync.len()))),
                ("files", Json::Arr(out_of_sync)),
            ]));
        }
        Ok(self.world
            .files()
            .range(prefix.clone()..)
            .take_while(|(p, _)| p.starts_with(&prefix))
            .map(|(p, f)| ModuleText { disk: specula_logic::fix::canonical(&m.disk_path(&p[prefix.len()..])), path: p.clone(), version: f.version, hash: f.hash, text: Arc::clone(&f.text) })
            .collect())
    }

    /// `logic_build {fix: true}`'s fixes for a mounted module, committed as the caller's change
    /// (claims checked, journaled, undoable) and then written to disk by the engine: never by the
    /// fixer, so nothing is imported as `disk`. A file changed since the build read it (another
    /// agent's edit, a human's) keeps its text: its fixes are skipped and reported, since their
    /// offsets belong to the old text.
    /// The fixes committed now; `Some(paths)` when they were (the caller answers once the disk has
    /// them).
    fn project_commit_fixes(&mut self, files: Vec<(String, u64, u64, String)>, refresh: Option<project::RefreshDone>, w: Writer, by: &str) -> (FixesCommitted, Option<Vec<String>>) {
        let skip_refresh = refresh.is_some();
        if let Some(done) = refresh {
            self.project_refresh_apply(done);
        }
        let mut out = FixesCommitted::default();
        let mut puts = Vec::new();
        for (path, version, hash, text) in files {
            if !skip_refresh {
                if let Some(ev) = self.project.refresh(&path) {
                    self.project_import(vec![ev]);
                }
            }
            // The disk must still hold exactly the text the fixes were planned from.
            let on_disk = !self.project.held.contains_key(&path) && !self.project.pending.contains_key(&path) && self.project.stamp_of(&path).map(|s| s.hash) == Some(hash);
            match self.world.files().get(&path) {
                Some(_) if !on_disk => out.skipped.push((path, "the disk doesn't hold the text the build compiled (held, pending, or changed)".into())),
                Some(f) if (f.version, f.hash) == (version, hash) => {
                    if text.len() > project::MAX_FILE_BYTES {
                        out.skipped.push((path, "the fixed file would pass 1 MiB".into()));
                        continue;
                    }
                    let authority = crate::authority::WriterAuthority::of_writer(&self.swarm, w);
                    let next = ProjectFile::with_authority(f.kind, Arc::from(text), self.world.file_version_floor(&path) + 1, Arc::from(by), authority);
                    puts.push((path, next));
                }
                Some(f) => out.skipped.push((path, format!("changed during the build (now version {} by {}): its fixes belong to the old text", f.version, f.modified_by))),
                None => out.skipped.push((path, "deleted during the build".into())),
            }
        }
        if puts.is_empty() {
            return (out, None);
        }
        let paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).collect();
        let tick = self.clock.tick();
        match self.world.commit(&mut self.swarm, tick, w, crate::journal::Kind::File, crate::write_policy::Rule::Project, |wd| {
            for (p, f) in puts {
                wd.put_file(&p, Some(f), false);
            }
            Ok(())
        }) {
            Ok((_, seq)) => {
                out.journal = seq;
                return (out, Some(paths));
            }
            Err(e) => out.error = Some(e.to_json()),
        }
        (out, None)
    }

    /// The orientation's facts and the catalogue's entries (docs/design/ORIENTATION.md), brought
    /// up to date when the store's files, its mounts or what is not in the store moved since:
    /// the store's mirror looks at **the files that changed** (the journal names them; the whole
    /// store is compared only when it cannot: `catalog::mirror`), keeping its counts as it goes,
    /// and what is not in the store is summed again only when it moved (a few dozen counts and
    /// the files refused one by one). Set as one shared snapshot, with the entries' one shared
    /// copy ([`crate::orient::Shared::set_with`]). No text read and no disk.
    pub(crate) fn orient_refresh(&mut self) {
        let _zone = specula_core::profile::zone("orient_refresh");
        let rev = self.world.files_revision();
        let update = {
            let _z = specula_core::profile::zone("orient.mirror");
            self.catalog_mirror.update(self.world.files(), rev, self.swarm.journal())
        };
        if let crate::catalog::mirror::Update::Whole(entries) = update {
            // (Said: the one case that looks at every entry of the store, after a change the
            // journal does not hold, such as a world loaded, or the first look.)
            specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "orient.mirror_whole", entries = entries as u64);
        }
        let (mounts, open) = self.project.mount_shape();
        let key = (rev, mounts, self.project.unlisted_rev, open);
        if self.orient_seen == Some(key) {
            return;
        }
        self.orient_seen = Some(key);
        let ticket = self.orient.ticket();
        if self.orient_unlisted.as_ref().is_none_or(|(r, _)| *r != self.project.unlisted_rev) {
            self.orient_unlisted = Some((self.project.unlisted_rev, self.project.unlisted_tally()));
        }
        let mut facts = self.catalog_mirror.facts(open);
        facts.unlisted = self.orient_unlisted.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
        facts.cut_short = self.project.walk_cut_short();
        facts.capped = self.project.caps_reached();
        self.orient.set_with(ticket, facts, self.catalog_mirror.files().clone());
    }

    /// At start: the assets root becomes the `assets` mount, and for an engine opened on a
    /// project its own folder the root mount (docs/design/FIRST_HOUR.md, slices 3 and 6), which
    /// mirrors the game file (`game.json`), Elementa's `elements.json` and the notes
    /// (`notes/<id>.md`) and nothing else (none need exist yet: the first write makes it; a
    /// project whose assets root is the project itself still has one path a file: the assets
    /// mount mirrors none of the three).
    /// Both are mounted at once, so a store past its limits keeps the project's own files of
    /// either folder before any recipe; their files are the store's first entry.
    pub(crate) fn project_mount_start(&mut self, assets: PathBuf, project: Option<&std::path::Path>) {
        self.swarm.reserve(DISK_AGENT);
        // (The roots are made canonical by the worker: that asks the disk.)
        let mut mounts = vec![Mount { name: project::ASSETS.into(), root: assets, kind: MountKind::Assets }];
        if let Some(p) = project {
            mounts.push(Mount { name: project::ROOT_MOUNT.into(), root: p.to_path_buf(), kind: MountKind::Root });
        }
        // The start's mount is the engine's (nobody's to cancel); it has no caller to answer.
        // Until it lands, the project calls that read the store wait for it (`waits_for_mount`):
        // nothing is served from a store that is not yet the project's, and the window and
        // every other tool go on meanwhile.
        let clean = (!self.dirty()).then(|| self.world.revision());
        // The gate stays closed and the clock held until the release (docs/design/WORKERS.md,
        // "The start mount lands before tick 1"): set before the begin, which lands the mount
        // inside itself when there is no worker thread. The job's answer is kept: a mount that
        // ends without landing fails the hold with it.
        START_READ.get_or_init(|| match std::env::var("SPECULA_TEST_START_READ").as_deref() {
            Ok("panic") => Some(StartRead::Panic),
            Ok("held") => Some(StartRead::Held),
            Ok("late") => Some(StartRead::Late),
            _ => None,
        });
        self.start_hold = Some(crate::StartHold::Reading { since: Instant::now(), landed: false });
        let (reply, answer) = crate::jobs::channel();
        self.start_answer = Some(answer);
        let ask = MountAsk { mounts, module: None, start: Some((Instant::now(), clean)), agent: None };
        if self.project_mount_begin(crate::jobs::JobOwner::engine(START_MOUNT_OWNER), reply, ask).is_none() {
            // (A busy slot, never at the start: its refusal is the job's answer.)
            self.start_failed();
        }
        // (Said to agent_hello, which does not wait for it: review 6, finding 8.)
        self.orient.set_mounting(self.project.mounting.slot.is_busy());
    }

    /// The start's mount ended without landing: the hold is `Failed`, with the start job's
    /// answer (read once), told by the loop's next release pump (section 4).
    fn start_failed(&mut self) {
        let since = match &self.start_hold {
            Some(crate::StartHold::Reading { since, .. }) => *since,
            _ => return,
        };
        let answered = self.start_answer.take().and_then(|rx| rx.try_recv().ok());
        let error = answered
            .and_then(|out| out.content.into_iter().find_map(|c| match c {
                specula_protocol::Content::Text(t) => Some(t),
                specula_protocol::Content::Image { .. } => None,
            }))
            .unwrap_or_else(|| "the start's mount ended without an answer".to_owned());
        // (Bounded: it goes into every refusal's answer.)
        let error = crate::bounds::echo(&error);
        self.start_hold = Some(crate::StartHold::Failed { since, error });
    }

    /// The release's steps on this side (section 2): the hold ends (step 2), Elementa follows
    /// the landed `elements.json` once (step 3), what waited for the mount runs (step 5), and
    /// the gate opens (step 6), with no tick between them: none of them calls `advance_clock`.
    /// Step 1, the import, was the landing's; step 4, the hosted game's deferred load, is build
    /// row 3's.
    pub(crate) fn start_release(&mut self) {
        let Some(crate::StartHold::Reading { since, landed: true }) = self.start_hold else { return };
        // 2. The hold ends; the time held never becomes ticks.
        self.start_hold = None;
        self.start_answer = None;
        self.last_advance = Instant::now();
        specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "clock.released", held_ms = since.elapsed().as_secs_f64() * 1e3);
        // 3. Elementa follows the file once, at the game's hz; from here the write policy's fire
        // rule judges by the file's config.
        let hz = self.clock.hz();
        self.elementa.follow_now(&self.world, hz);
        self.elementa_share_config();
        // 5. The orientation, the engine's deferred project calls, a sync asked for meanwhile,
        // the hosted game's kept timeline requests.
        self.project_mount_after();
        // 6. The gate opens and wakes every waiting call.
        if let Some(gate) = self.start_gate.take() {
            gate.open();
        }
    }

    /// Waits for the mount in progress to land, then runs the loop's pass that releases the
    /// start (tests: they read the store a start mounted).
    #[cfg(test)]
    pub(crate) fn project_mount_landed_now(&mut self) {
        let until = Instant::now() + Duration::from_secs(60);
        while self.project.mounting.slot.is_busy() && Instant::now() < until {
            self.project_landing_pump();
            self.workers_wait_one(Duration::from_millis(50));
        }
        assert!(!self.project.mounting.slot.is_busy(), "the mount landed within a minute");
        self.start_pass();
    }

    /// The mount in progress's job (tests).
    #[cfg(test)]
    pub(crate) fn project_mount_id(&self) -> Option<u64> {
        self.project.mounting.slot.get().map(|j| j.id)
    }

    /// Job `id`'s worker answer `failed`, delivered through `project_mount_landed` as its
    /// worker's continuation delivers it (tests: the read itself is left unpumped).
    #[cfg(test)]
    pub(crate) fn project_mount_answered(&mut self, id: u64, failed: crate::workers::Failed) {
        let ask = MountAsk { mounts: Vec::new(), module: None, start: Some((Instant::now(), None)), agent: None };
        let generation = self.world_generation;
        self.project_mount_landed(id, generation, ask, Err(failed));
    }

    /// Imports what the disk holds (edits made outside the engine, mounts, races found while
    /// writing) as one journal entry by `disk`. Returns the paths whose text changed.
    #[cfg(test)]
    pub(crate) fn project_import_for_test(&mut self, events: Vec<Event>) {
        self.project_import_as(events, false);
    }

    fn project_import(&mut self, events: Vec<Event>) -> Vec<String> {
        self.project_import_as(events, true)
    }

    /// Tells the disk which project paths agents' live claims cover, so that a file one of them
    /// claimed is never displaced from the store to make room ([`project::Disk::claimed`]). The
    /// claims are bounded; this looks at each once. Whether what it tells changed.
    fn project_tell_claimed(&mut self) -> bool {
        let now = Instant::now();
        let root = project::journal_path("");
        let claimed: Vec<String> = self
            .swarm
            .claims
            .live(now)
            .filter_map(|c| match &c.scope {
                crate::claims::Scope::Path(p) if p == "/" || *p == root[..root.len() - 1] => Some(String::new()),
                crate::claims::Scope::Path(p) => p.strip_prefix(root.as_str()).map(|r| r.trim_end_matches('/').to_owned()),
                crate::claims::Scope::Region { .. } => None,
            })
            .collect();
        let changed = self.project.claimed != claimed;
        self.project.claimed = claimed;
        changed
    }

    /// [`Engine::project_import`]; `ask_disk: false` for a mount's files, imported as its
    /// worker's reads returned them ([`project::Disk::import_with`]: nothing asked of the disk
    /// here).
    fn project_import_as(&mut self, events: Vec<Event>, ask_disk: bool) -> Vec<String> {
        self.project_tell_claimed();
        // (What fits the store's room, the project's own files first; the rest refused and
        // counted: project::Disk::import.)
        let world = &self.world;
        let project::Imported { puts, stamps } = {
            let _z = specula_core::profile::zone("project.import");
            self.project.import_with(world.files(), |p| world.file_version_floor(p), events, ask_disk)
        };
        let tick = self.clock.tick();
        let changed: Vec<String> = puts.iter().map(|(p, _, _)| p.clone()).collect();
        if !puts.is_empty() {
            let _z = specula_core::profile::zone("project.commit");
            let result = self.world.disk(&mut self.swarm, tick, |wd| {
                for (p, f, import) in puts {
                    wd.put_file(&p, f, import);
                }
                Ok(())
            });
            if let Err(e) = result {
                eprintln!("specula: project files not imported: {e}");
                return Vec::new();
            }
        }
        let _z = specula_core::profile::zone("project.stamps");
        for (p, s) in stamps {
            self.project.pending.remove(&p);
            match s {
                Some(s) => self.project.stamp(&p, s),
                None => self.project.forget(&p),
            }
        }
        changed
    }

    /// Runs `then` with `path`'s disk state (`"written"`, `{pending: error}`, `{conflict: ...}`) and
    /// what was reloaded, once a sync that started after now has ended (it starts now unless one
    /// is writing; then right after it).
    fn project_sync_then(&mut self, path: Option<&str>, then: impl FnOnce(&mut Engine, Json, Vec<&'static str>) + 'static) {
        self.project_waiters.push((path.map(str::to_owned), Box::new(then)));
        self.project_sync_start();
    }

    /// Starts a sync of the disk with the store: planned here, written on the project lane
    /// (temporary file, `fsync`, rename, read-back: one `fsync` per file held the engine thread
    /// before, class C), applied when it returns. One at a time: a sync asked for meanwhile
    /// starts when it ends.
    fn project_sync_start(&mut self) {
        // (Not while a mount reads the disk: the sync starts when its read is back.)
        if self.project_syncing || self.project.mounting.reads > 0 {
            return;
        }
        self.project_retry = Instant::now();
        let plan = self.project.sync_plan(self.world.files(), self.world.files_revision());
        let waiters = std::mem::take(&mut self.project_waiters);
        if plan.is_empty() {
            // Nothing to write: nothing touches the disk.
            let done = plan.execute();
            self.project_synced(done, waiters);
            return;
        }
        self.project_syncing = true;
        let job = crate::workers::Offload::engine(crate::workers::JobKind::ProjectSync).lane(crate::workers::Lane::Project).class(crate::schedule::Class::Edit);
        let then = move |e: &mut Engine, r: Result<project::SyncDone, crate::workers::Failed>| {
            e.project_syncing = false;
            match r {
                Ok(done) => e.project_synced(done, waiters),
                Err(f) => {
                    specula_core::trace_event!(&crate::trace_sink::ENGINE, Error, "project.sync_failed", error = format!("{f:?}"));
                    let state = Json::obj([("pending", Json::from(format!("the write failed on its worker ({f:?})"))), ("note", Json::from("the change is committed and journaled; the engine retries the write every second"))]);
                    for (_, k) in waiters {
                        k(e, state.clone(), Vec::new());
                    }
                }
            }
            // Calls that waited for the disk go now, in order (one may start the next sync); calls
            // that asked for a sync while this one wrote get theirs at once.
            e.project_run_deferred();
            if !e.project_waiters.is_empty() {
                e.project_sync_start();
            }
            e.project_after_request();
        };
        let _ = self.offload(job, move |_| plan.execute(), then);
    }

    /// Runs `then` once the disk holds what the store holds now (a sync that starts after now has
    /// ended): an undo or a load answers after its files are written.
    pub(crate) fn project_sync_after(&mut self, then: impl FnOnce(&mut Engine) + 'static) {
        self.project_sync_then(None, move |e, _, _| then(e));
    }

    /// Runs the calls held while a sync wrote or a mount read, in order, until one starts
    /// another sync or mount.
    fn project_run_deferred(&mut self) {
        let _z = specula_core::profile::zone("project.deferred");
        while !self.project_syncing && !self.project.mounting.slot.is_busy() {
            let Some(d) = self.project_deferred.pop_front() else { return };
            // Their answers go through their own reply channels; their commits count toward
            // their own calls.
            let Deferred { call, name, key, by, tool_call } = d;
            self.run_charged(tool_call, &name, |e| {
                let w = Writer::new(&name, key.as_deref());
                let _ = e.project_call(call, w, &by);
            });
        }
    }

    /// A sync ended: what it found applied, races imported, what changed hot-reloaded, and the
    /// calls waiting for it answered with their file's state.
    fn project_synced(&mut self, done: project::SyncDone, waiters: Vec<SyncWaiter>) {
        let _z = specula_core::profile::zone("project.synced");
        let synced = {
            let _z = specula_core::profile::zone("project.sync_apply");
            self.project.sync_apply(done)
        };
        let mut changed = synced.changed;
        let state_of = |p: &str| -> Json {
            if let Some((_, e)) = synced.failed.iter().find(|(q, _)| q == p) {
                return Json::obj([("pending", Json::from(e.as_str())), ("note", Json::from("the change is committed and journaled; the engine retries the write every second (project_list shows it)"))]);
            }
            if synced.raced.iter().any(|(q, _, _)| q == p) {
                return Json::obj([("conflict", Json::from("someone wrote the file on disk at the same moment: their text was kept and imported as a newer version; yours is in the journal"))]);
            }
            Json::from("written")
        };
        let states: Vec<(Json, SyncThen)> = waiters.into_iter().map(|(p, k)| (p.as_deref().map_or(Json::from("written"), state_of), k)).collect();
        for (p, e) in &synced.failed {
            eprintln!("specula: project file {p} not written: {e}");
        }
        if !synced.raced.is_empty() {
            let events = synced
                .raced
                .into_iter()
                .map(|(p, text, stamp)| {
                    let kind = self.world.files().get(&p).map(|f| f.kind).or_else(|| self.project.locate(&p).and_then(|(m, rel)| project::kind_for(m.kind, &rel))).unwrap_or(FileKind::Json);
                    self.project.note_conflict(&p, "edited on disk while the engine wrote it: the disk's text was kept, the engine's is in the journal".into());
                    Event::Changed { path: p, kind, text, stamp }
                })
                .collect();
            changed.extend(self.project_import(events));
        }
        let reloaded = {
            let _z = specula_core::profile::zone("project.reload");
            self.project_reload(&changed)
        };
        let _w = specula_core::profile::zone("project.waiters");
        for (state, k) in states {
            k(self, state, reloaded.clone());
        }
    }

    /// Reloads what uses `changed` files: model recipes, styles and anim sets in the engine's
    /// library (now), everything under `assets/` in the hosted game ([`crate::game::Game::assets_changed`]).
    fn project_reload(&mut self, changed: &[String]) -> Vec<&'static str> {
        let mut done = Vec::new();
        if changed.is_empty() {
            return done;
        }
        let assets: Vec<String> = changed.iter().filter_map(|p| p.strip_prefix("assets/")).map(str::to_owned).collect();
        if assets.iter().any(|r| matches!(project::kind_for(MountKind::Assets, r), Some(FileKind::Recipe | FileKind::Style | FileKind::AnimSet | FileKind::Glb | FileKind::Gltf | FileKind::Png))) {
            // The texts reach the model library now; its disk scan runs on a worker.
            self.assets_written(changed);
            done.push("models");
        }
        let _g = specula_core::profile::zone("project.game_assets");
        if !assets.is_empty() && self.game_call(crate::sim_writes::GameCall::AssetsChanged(&assets)) {
            done.push("game");
        }
        // The interface's files: the hosted game is lent their texts as the store holds them,
        // all of them (every screen, the theme, every string table: a filter over the store,
        // which holds a bounded number of files; the texts are shared, not copied), so that it
        // reads nothing from the disk on this thread. Which of them it takes, and what it says
        // when there are too many, is the game's (the shell: by name, as from the disk).
        if assets.iter().any(|p| p.starts_with("ui/") || p.starts_with("strings/")) && self.game.is_some() {
            let texts: Vec<(String, Arc<str>)> = self
                .world
                .files()
                .iter()
                .filter(|(_, f)| matches!(f.kind, FileKind::UiScreen | FileKind::UiTheme | FileKind::Strings))
                .filter_map(|(p, f)| p.strip_prefix("assets/").filter(|rel| rel.starts_with("ui/") || rel.starts_with("strings/")).map(|rel| (rel.to_owned(), Arc::clone(&f.text))))
                .collect();
            self.game_call(crate::sim_writes::GameCall::AssetTexts(&texts));
        }
        // The game file: the hosted game follows it while it runs (the text is the store's:
        // nothing is read from the disk here). A deleted game file leaves the game as it was.
        if changed.iter().any(|p| p == project::GAME_FILE) {
            if let Some(text) = self.world.files().get(project::GAME_FILE).map(|f| Arc::clone(&f.text)) {
                if self.game_call(crate::sim_writes::GameCall::GameFile(&text)) && !done.contains(&"game") {
                    done.push("game");
                }
            }
        }
        done
    }

    /// Once per loop: edits the watcher found on disk come in, failed writes are retried, and a
    /// store changed by anything (undo, a load) reaches the disk.
    pub(crate) fn project_pump(&mut self) {
        self.orient_refresh();
        // While a sync writes, edits found on disk wait (they are compared with what it wrote);
        // so they do while a mount reads, and are compared with what it read. While the start's
        // hold is there they wait in the watcher's channel (in `run_windowed`, `project_pump` runs
        // before `start_pass`, so queued outside edits import on the next pass after `serve_frame`;
        // in `run_headless`, `project_pump` runs after `start_pass` in the release pass itself,
        // before the next pass's `recv_timeout`: docs/design/WORKERS.md, "The start mount lands
        // before tick 1", section 3, consistent with section 8's non-ordering of outside edits);
        // once it failed, the store holds nothing of the folders to compare them with.
        if self.project_syncing || self.project.mounting.reads > 0 || self.start_hold.is_some() {
            return;
        }
        let events = self.project.drain();
        if !events.is_empty() {
            let changed = self.project_import(events);
            self.project_reload(&changed);
        }
        self.project_after_request();
    }

    /// After a command: if the store changed (undo, a world load), the disk follows. Failed
    /// writes wait [`RETRY_EVERY`] between tries.
    pub(crate) fn project_after_request(&mut self) {
        if self.project_syncing || self.project.mounting.reads > 0 || self.world.files_revision() == self.project.synced_revision {
            return;
        }
        if !self.project.pending.is_empty() && self.project_retry.elapsed() < RETRY_EVERY {
            return;
        }
        self.project_sync_start();
    }
}

#[cfg(test)]
mod notes_tests {
    use crate::project::FileKind;
    use crate::project_kinds::validate;

    /// What the notes hold together is held at the commit, against the notes as they are then
    /// (review R1 of M6 part 3: two `memory_note` calls at once each passed the check made on
    /// its own snapshot, wrote a ring, and both notes dropped out of every list).
    #[test]
    fn a_notes_place_among_the_notes_is_held_at_the_commit() {
        use crate::project::ProjectFile;
        use std::sync::Arc;
        let note = |kind: &str, supersedes: Option<&str>| format!("---\ntitle: A note\nkind: {kind}\n{}---\ntext\n", supersedes.map(|s| format!("supersedes: {s}\n")).unwrap_or_default());
        let mut files = std::collections::BTreeMap::new();
        let put = |files: &mut std::collections::BTreeMap<String, ProjectFile>, id: &str, text: String| {
            files.insert(format!("notes/{id}.md"), ProjectFile::new(FileKind::Note, Arc::from(text), 1, Arc::from("ann")));
        };
        put(&mut files, "p", note("fact", None));
        put(&mut files, "q", note("fact", None));
        put(&mut files, "brief", note("brief", None));
        let code = |files: &std::collections::BTreeMap<String, ProjectFile>, id: &str, text: &str| super::note_guard(files, &format!("notes/{id}.md"), text).err().map(|e| e.code);
        // The two writes of the race, one after the other as the engine commits them: the first
        // is taken, and the second, which would close the ring, is refused.
        assert_eq!(code(&files, "p", &note("fact", Some("q"))), None);
        put(&mut files, "p", note("fact", Some("q")));
        assert_eq!(code(&files, "q", &note("fact", Some("p"))), Some("bad_supersedes"));
        // A longer ring, through a third note.
        put(&mut files, "r", note("fact", Some("p")));
        assert_eq!(code(&files, "q", &note("fact", Some("r"))), Some("bad_supersedes"));
        // One replacement a note: q is replaced by p already.
        assert_eq!(code(&files, "s", &note("fact", Some("q"))), Some("already_superseded"));
        // Rewriting the note that replaces it is not a second replacement.
        assert_eq!(code(&files, "p", &note("decision", Some("q"))), None);
        // One brief: a second is refused; replacing the brief, or rewriting it, is not one.
        assert_eq!(code(&files, "pitch", &note("brief", None)), Some("brief_exists"));
        assert_eq!(code(&files, "pitch", &note("brief", Some("brief"))), None);
        assert_eq!(code(&files, "brief", &note("brief", None)), None);
        put(&mut files, "pitch", note("brief", Some("brief")));
        assert_eq!(code(&files, "third", &note("brief", None)), Some("brief_exists"), "the brief that stands now is pitch");
        assert_eq!(code(&files, "third", &note("brief", Some("pitch"))), None);
        // A ring that is in the files already (an undo or an edit on disk put it there) does
        // not lock its notes: either can be written again as it is, and taking a line out of
        // either ends it. Only a write that would leave one more line unfollowed is refused.
        let mut ringed = std::collections::BTreeMap::new();
        put(&mut ringed, "p", note("fact", Some("q")));
        put(&mut ringed, "q", note("fact", Some("p")));
        put(&mut ringed, "o", note("fact", None));
        assert_eq!(code(&ringed, "p", &note("decision", Some("q"))), None);
        assert_eq!(code(&ringed, "q", &note("decision", Some("p"))), None);
        assert_eq!(code(&ringed, "q", &note("fact", None)), None);
        assert_eq!(code(&ringed, "p", &note("fact", None)), None);
        assert_eq!(code(&ringed, "o", &note("fact", Some("o2"))), None);
        put(&mut ringed, "o2", note("fact", Some("o")));
        assert_eq!(code(&ringed, "o", &note("fact", Some("o2"))), Some("bad_supersedes"), "a second ring is still refused");
        // A brief in a ring that is there already still stands (its line is the one followed):
        // a second brief is refused, though a raw line says the first was replaced.
        let mut brief_ring = std::collections::BTreeMap::new();
        put(&mut brief_ring, "b1", note("brief", Some("x")));
        put(&mut brief_ring, "x", note("fact", Some("b1")));
        assert_eq!(code(&brief_ring, "pitch", &note("brief", None)), Some("brief_exists"));
        // Files that only begin like notes fill no part of the view, however many (review R4:
        // a thousand of them, with ids that sort first, and the check let a ring and a second
        // brief through).
        let mut crowded = std::collections::BTreeMap::new();
        for i in 0..specula_memoria::MAX_NOTES + 6 {
            put(&mut crowded, &format!("{i:04}"), "---\nkind: fact\n---\ndraft\n".to_owned());
        }
        put(&mut crowded, "brief", note("brief", None));
        put(&mut crowded, "p", note("fact", None));
        put(&mut crowded, "q", note("fact", Some("p")));
        assert_eq!(code(&crowded, "p", &note("fact", Some("q"))), Some("bad_supersedes"));
        assert_eq!(code(&crowded, "pitch", &note("brief", None)), Some("brief_exists"));
        assert_eq!(code(&crowded, "r", &note("fact", Some("p"))), Some("already_superseded"));
        assert_eq!(code(&crowded, "r", &note("fact", Some("q"))), None);
        // A text that is not a note yet (a stored draft) takes no place, and holds nobody up.
        assert_eq!(code(&files, "draft", "no front matter yet"), None);
        put(&mut files, "draft", "no front matter yet".to_owned());
        assert_eq!(code(&files, "t", &note("fact", Some("draft"))), None);
    }

    /// A project's notes folder is mirrored as `notes/<id>.md` (docs/design/FIRST_HOUR.md,
    /// slice 6): the notes a person left there are in the store at start, a file that is not
    /// named as a note is left alone, and the folder need not exist.
    #[test]
    fn a_projects_notes_are_project_files() {
        let root = std::env::temp_dir().join(format!("specula-notes-mount-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("notes").join("old")).unwrap();
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let brief = "---\ntitle: Hold the gate against ten waves\nkind: brief\n---\nA one-screen defence game.\n";
        std::fs::write(root.join("notes").join("brief.md"), brief).unwrap();
        std::fs::write(root.join("notes").join("half-written.md"), "no front matter yet").unwrap();
        std::fs::write(root.join("notes").join("Read Me.md"), "not named as a note").unwrap();
        std::fs::write(root.join("notes").join("old").join("brief.md"), brief).unwrap();
        std::fs::write(root.join("notes").join("list.txt"), "x").unwrap();
        // The project's other files are not the root mount's: a game file below the root, a
        // module's sources, a build folder.
        let game = r#"{"format": "specula.game.v1", "title": "Hold the gate"}"#;
        std::fs::write(root.join("game.json"), game).unwrap();
        std::fs::create_dir_all(root.join("modules").join("gate").join("src")).unwrap();
        std::fs::write(root.join("modules").join("gate").join("game.json"), game).unwrap();
        std::fs::create_dir_all(root.join("target").join("notes")).unwrap();
        std::fs::write(root.join("target").join("notes").join("brief.md"), brief).unwrap();
        let Some(mut e) = crate::workers::charge_tests::engine_at(&root.join("assets")) else { return };
        e.project_mount_start(root.join("assets"), Some(&root));
        e.project_mount_landed_now();
        let own: Vec<(&str, FileKind)> = e.world.files().iter().map(|(p, f)| (p.as_str(), f.kind)).collect();
        assert_eq!(
            own,
            [("game.json", FileKind::Game), ("notes/brief.md", FileKind::Note), ("notes/half-written.md", FileKind::Note)],
            "the game file, and notes by id, flat; a half-written one is there for the memory tools to name"
        );
        assert_eq!(&*e.world.files()["notes/brief.md"].text, brief);
        // Each is found again by its path, and a path the root mount does not mirror is nobody's.
        assert_eq!(e.project.locate("game.json").map(|(m, rel)| (m.kind, rel)), Some((crate::project::MountKind::Root, "game.json".to_owned())));
        assert_eq!(e.project.locate("notes/brief.md").map(|(m, rel)| (m.kind, rel)), Some((crate::project::MountKind::Root, "notes/brief.md".to_owned())));
        assert!(e.project.locate("modules/gate/game.json").is_none() && e.project.locate("readme.md").is_none());
        // The game file is checked as one: a wrong key is said by name, with what to write.
        assert!(validate("game.json", FileKind::Game, game, None, &[]).is_empty());
        let wrong = validate("game.json", FileKind::Game, r#"{"format": "specula.game.v1", "tick_rate": 60}"#, None, &[]);
        assert_eq!(wrong.iter().map(|p| (p.at.as_str(), p.is_error())).collect::<Vec<_>>(), [("tick_rate", true)]);
        assert!(wrong[0].message.contains("tick_hz"), "{}", wrong[0].message);
        // A note is checked as a note; a write that is not one is refused unless a draft is asked for.
        assert!(validate("notes/brief.md", FileKind::Note, brief, None, &[]).is_empty());
        let problems = validate("notes/half-written.md", FileKind::Note, "no front matter yet", None, &[]);
        assert_eq!(problems.iter().map(|p| (p.code.as_str(), p.is_error())).collect::<Vec<_>>(), [("no_front_matter", true)]);
        assert!(!crate::project_kinds::never_allowed(FileKind::Note, "no_front_matter"), "a person's draft may be stored");
        assert!(crate::project_kinds::never_allowed(FileKind::Game, "unknown_key"), "a game file that is not one would stop the next start: never stored");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// An `elements.json` write waiting for its claims check: what it writes and whose it is.
pub(crate) struct ElementsWrite {
    path: String,
    base: (u64, u64),
    file: Option<(FileKind, Arc<str>)>,
    replace_unreadable: bool,
    also: Option<crate::project_tools::Also>,
    skip_refresh: bool,
    name: String,
    session: Option<String>,
    by: String,
}

/// The claims check of an `elements.json` write ran past this many fresh starts (claims taken
/// or released, the world replaced, Elementa's file changed, more changes than the world's
/// record holds): refused `stale`, to be called again.
const MAX_CHECK_RESTARTS: u32 = 3;

/// An `elements.json` write by an agent below a lead while others hold claims (rule 15; the lead,
/// 2026-11-28): the claims check ([`crate::elementa::ClaimsCheck`]) reads
/// [`crate::elementa::CLAIM_READS_PER_STEP`] things a step, and what changed in the world since
/// the last step is decided again, so its last step decides the world as it is and makes the
/// write in that same step (one commit, or none). When the claims, the world's generation or
/// Elementa's file change, or more changed than the world's record says, it starts again; past
/// [`MAX_CHECK_RESTARTS`] it is refused `stale`. The answer goes on the write's own channel;
/// a job dropped unanswered (the step jobs full, the session closed, its time out, the engine
/// stopping) answers it with why.
pub(crate) struct ElementsCommit {
    check: Option<crate::elementa::ClaimsCheck>,
    write: Option<ElementsWrite>,
    reply: Option<crate::jobs::Reply<Committed>>,
    /// Its job in the engine's `elements_check` slot (the slot's job id), and the flag it sets
    /// when it goes, so that the slot lets a gone check's place go.
    token: u64,
    gone: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The step job's own answer channel: what the steps refuse with is read from it on drop.
    rx: Option<std::sync::mpsc::Receiver<ToolOutput>>,
    key: (u64, u64, Option<u64>, u64),
    epoch: u64,
    restarts: u32,
    now: Instant,
}

impl ElementsCommit {
    fn new(e: &Engine, check: crate::elementa::ClaimsCheck, write: ElementsWrite, reply: crate::jobs::Reply<Committed>) -> ElementsCommit {
        ElementsCommit {
            check: Some(check),
            write: Some(write),
            reply: Some(reply),
            token: 0,
            gone: std::sync::Arc::default(),
            rx: None,
            key: e.elementa.claims_key(e.world_generation, &e.swarm.claims),
            epoch: e.world.draw_epoch(),
            restarts: 0,
            now: Instant::now(),
        }
    }

    fn answer(&mut self, e: &mut Engine, c: Committed) -> crate::steps::Step {
        self.leave(e);
        if let Some(r) = self.reply.take() {
            let _ = r.send(c);
        }
        crate::steps::Step::Done(ToolOutput::text("{}"))
    }

    /// Takes its place in the engine's slot, one at a time (AGENTS rule 14): another agent's
    /// check running refuses this write `job_busy`, naming its owner (the slot answers the caller);
    /// the owner's own newer write replaces its older one (answered `replaced`). `false`: refused.
    fn enter(&mut self, e: &mut Engine, w: Writer) -> bool {
        if e.elements_check.get().is_some_and(|j| j.state.load(std::sync::atomic::Ordering::Acquire)) {
            // (Its step job has gone, and answered its caller.)
            e.elements_check.take();
        }
        let Some(answer) = self.reply.clone() else { return false };
        let gone = std::sync::Arc::clone(&self.gone);
        let replaced = || Committed::Refused(WorldError::new("replaced", "a newer elements.json write of yours replaced this one while its claims check read; nothing was written").with("retry", false));
        match e.elements_check.start(crate::jobs::JobOwner::of(w), answer, || Ok(()), || gone, replaced) {
            Ok(slot) => {
                self.token = slot.id;
                true
            }
            Err(_) => {
                self.reply = None;
                false
            }
        }
    }

    /// Gives up its place in the engine's slot (answered by this job, never by the slot).
    fn leave(&self, e: &mut Engine) {
        if e.elements_check.get().is_some_and(|j| j.id == self.token) {
            e.elements_check.take();
        }
    }

    /// Whether it still holds the slot: a cancel by its owner (or a lead's forced one) or a newer
    /// write of the owner's took it, and answered the caller.
    fn holds(&self, e: &Engine) -> bool {
        e.elements_check.get().is_some_and(|j| j.id == self.token)
    }
}

impl crate::steps::StepJob for ElementsCommit {
    fn kind(&self) -> &'static str {
        "elements_claims_check"
    }

    fn step(&mut self, e: &mut Engine, _: &crate::jobs::Reply) -> crate::steps::Step {
        if !self.holds(e) {
            // Cancelled or replaced: whoever took its place answered the caller.
            self.reply = None;
            return crate::steps::Step::Done(ToolOutput::text("{}"));
        }
        let key = e.elementa.claims_key(e.world_generation, &e.swarm.claims);
        let mut again = key != self.key;
        if !again {
            match e.world.draw_changes_since(self.epoch) {
                Some(ids) => {
                    let ids: Vec<u64> = ids.collect();
                    if let Some(c) = self.check.as_mut() {
                        if ids.iter().any(|id| c.rests_on(*id)) {
                            again = true;
                        } else {
                            for id in ids {
                                c.decide(&e.world, id);
                            }
                        }
                    }
                }
                None => again = true,
            }
        }
        if again {
            self.restarts += 1;
            if self.restarts > MAX_CHECK_RESTARTS {
                let err = WorldError::new(
                    "stale",
                    format!("the claims or the world changed while this elements.json's claims check read it, {MAX_CHECK_RESTARTS} times; nothing was written: call again"),
                )
                .with("retry_after_s", 1)
                .with("retry", true);
                return self.answer(e, Committed::Refused(err));
            }
            let Some(w) = self.write.as_ref() else { return self.answer(e, Committed::Refused(WorldError::new("internal", "no write waits"))) };
            let text = w.file.as_ref().map(|(_, t)| t.as_ref());
            self.now = Instant::now();
            self.check = crate::elementa::ClaimsCheck::start(&e.elementa, &e.world, e.world_generation, &e.swarm.claims, Writer::new(&w.name, w.session.as_deref()), self.now, text);
            self.key = key;
        }
        self.epoch = e.world.draw_epoch();
        if let Some(c) = self.check.as_mut() {
            if !c.read(&e.elementa, &e.world, crate::elementa::CLAIM_READS_PER_STEP) {
                return crate::steps::Step::More;
            }
            if let Err(err) = c.verdict(&e.world, &e.swarm.claims, self.now) {
                return self.answer(e, Committed::Refused(err));
            }
        }
        self.leave(e);
        let (Some(w), Some(reply)) = (self.write.take(), self.reply.take()) else { return crate::steps::Step::Done(ToolOutput::text("{}")) };
        e.project_commit_answer(w.path, w.base, w.file, w.replace_unreadable, w.also, w.skip_refresh, Writer::new(&w.name, w.session.as_deref()), &w.by, reply);
        crate::steps::Step::Done(ToolOutput::text("{}"))
    }
}

impl Drop for ElementsCommit {
    fn drop(&mut self) {
        self.gone.store(true, std::sync::atomic::Ordering::Release);
        let Some(reply) = self.reply.take() else { return };
        // Unanswered: the steps refused it or dropped it, and said why on the job's channel.
        let said = self.rx.as_ref().and_then(|rx| rx.try_recv().ok());
        let text = said.and_then(|o| o.content.into_iter().find_map(|c| match c {
            specula_protocol::Content::Text(t) => Some(t),
            _ => None,
        }));
        let j = text.and_then(|t| Json::parse(&t).ok());
        let code = match j.as_ref().and_then(|j| j.get("error")).and_then(Json::as_str) {
            Some("job_busy") => "job_busy",
            Some("session_closed") => "session_closed",
            Some("timed_out") => "timed_out",
            _ => "not_checked",
        };
        let message = j.as_ref().and_then(|j| j.get("message")).and_then(Json::as_str).map_or_else(|| "the claims check of this elements.json did not finish (the engine is stopping, or it was cancelled)".to_owned(), str::to_owned);
        let _ = reply.send(Committed::Refused(WorldError::new(code, format!("{message}; nothing was written")).with("retry", true).with("retry_after_s", 1)));
    }
}

#[cfg(test)]
mod batch_tests {
    use super::check_batch;
    use crate::write_policy::Rule;

    /// The M4 final review: one batch could create two paths differing only in case (one file
    /// on Windows), and a taste result could write taste state beyond its own record (an apply
    /// target spelled with a long s).
    #[test]
    fn a_batch_is_refused_its_case_clashes_and_foreign_taste_state() {
        let code = |paths: &[&str], rule, records: &[&str]| check_batch(paths, rule, records).err().map(|e| e.code);
        assert_eq!(code(&["assets/ui/a.json", "assets/ui/A.json"], Rule::Taste, &[]), Some("case_clash"));
        assert_eq!(code(&["assets/ui/a.json", "assets/ui/a.json"], Rule::Taste, &[]), Some("duplicate_path"));
        assert_eq!(code(&["assets/style.toml", "assets/taste/galleries/g.json"], Rule::TasteResult, &["assets/taste/galleries/g.json"]), None);
        assert_eq!(code(&["assets/style.toml", "assets/taste/galleries/other.json"], Rule::TasteResult, &["assets/taste/galleries/g.json"]), Some("reserved"));
        assert_eq!(code(&["assets/ta\u{17f}te/galleries/x.json", "assets/taste/galleries/g.json"], Rule::TasteResult, &["assets/taste/galleries/g.json"]), Some("reserved"));
        assert_eq!(code(&["assets/taste/galleries/g.json", "assets/taste/onboarding.json"], Rule::Taste, &[]), None, "the taste rule's own batches");
    }
}

#[cfg(test)]
mod tests {
    use crate::claims::{ClaimSpec, Scope};
    use crate::journal::{Kind, UndoRequest, Writer};
    use crate::project::{FileKind, ProjectFile};
    use crate::swarm::Swarm;
    use crate::world::{Recording, Shape, SpawnSpec, World};
    use specula_protocol::SessionInfo;
    use std::sync::Arc;

    fn session(id: &str) -> SessionInfo {
        SessionInfo { id: id.into(), client_name: "t".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() }
    }

    fn file(text: &str, version: u64, by: &str) -> Option<ProjectFile> {
        Some(ProjectFile::new(FileKind::Recipe, Arc::from(text), version, Arc::from(by)))
    }

    #[test]
    fn files_share_claims_journal_undo_and_replay() {
        let (s1, s2) = (session("aaaaaa11"), session("bbbbbb22"));
        let live = vec![s1.clone(), s2.clone()];
        let mut sw = Swarm::default();
        let mut w = World::default();
        w.set_recording(Recording::Full);
        sw.hello(&s1, "ann".into(), "builder".into(), None, &live).unwrap();
        sw.hello(&s2, "bob".into(), "builder".into(), None, &live).unwrap();
        let (k1, k2) = (sw.key(&s1), sw.key(&s2));
        let (ann, bob) = (Writer::new("ann", Some(&k1)), Writer::new("bob", Some(&k2)));
        let p = "assets/recipes/t.json";
        // An import (the start-up mount) can't be undone into a delete.
        sw.commit_disk(&mut w, 0, |wd| {
            wd.put_file_raw(p, file("{\"v\": 0}", 1, "disk"), true);
            Ok(())
        })
        .unwrap();
        let imported = sw.journal().entries().last().unwrap().seq;
        let undo_import = sw.undo(&mut w, 0, ann, &UndoRequest { ids: Some(vec![imported]), count: 1, force: true });
        assert_eq!(undo_import.unwrap_err().code, "not_undoable");
        // Ann writes v2, bob v3; history is attributed per file.
        sw.commit_project(&mut w, 1, ann, |wd| {
            wd.put_file_raw(p, file("{\"v\": 1}", 2, "ann"), false);
            Ok(())
        })
        .unwrap();
        sw.commit_project(&mut w, 2, bob, |wd| {
            wd.put_file_raw(p, file("{\"v\": 2}", 3, "bob"), false);
            Ok(())
        })
        .unwrap();
        let last = sw.journal().entries().last().unwrap();
        assert_eq!((last.kind, &*last.by, last.changes[0].op(), last.changes[0].path()), (Kind::File, "bob", "file_write", "/project/assets/recipes/t.json"));
        // Ann's undo would overwrite bob's later change: refused without force.
        assert_eq!(sw.undo(&mut w, 3, ann, &UndoRequest { ids: None, count: 1, force: false }).unwrap_err().code, "undo_conflict");
        // Bob undoes his: back to ann's text, as a new version.
        let u = sw.undo(&mut w, 3, bob, &UndoRequest { ids: None, count: 1, force: false }).unwrap();
        assert_eq!(u.changes, 1);
        let f = &w.files()[p];
        assert_eq!((&*f.text, f.version, &*f.modified_by), ("{\"v\": 1}", 4, "bob"));
        // A path claim on the folder blocks the other agent, not the owner.
        sw.take_claim(&w, &s2, ClaimSpec { scope: Scope::path("/project/assets/recipes").unwrap(), lease: std::time::Duration::from_secs(60), note: String::new() }).unwrap();
        let refused = sw.commit_project(&mut w, 4, ann, |wd| {
            wd.put_file_raw(p, file("{\"v\": 9}", 5, "ann"), false);
            Ok(())
        });
        assert_eq!(refused.unwrap_err().code, "claimed");
        assert_eq!(&*w.files()[p].text, "{\"v\": 1}", "nothing changed");
        sw.commit_project(&mut w, 4, bob, |wd| {
            wd.put_file_raw(p, file("{\"v\": 5}", 5, "bob"), false);
            Ok(())
        })
        .unwrap();
        // ...but a world load isn't blocked by claims on files (they stay).
        assert!(sw.check_replace_world(ann).is_ok());
        // Nothing but the project tools writes files, and no entity lives in /project.
        let spawn = sw.commit(&mut w, 5, ann, Kind::Spawn, |wd| {
            let mut s = SpawnSpec::new(Shape::Cube);
            s.name = Some("project".into());
            wd.spawn(s, "ann").map(|_| ())
        });
        assert_eq!(spawn.unwrap_err().code, "reserved");
        let sneak = sw.commit(&mut w, 5, ann, Kind::Set, |wd| {
            wd.put_file_raw("assets/recipes/x.json", file("{}", 1, "ann"), false);
            Ok(())
        });
        assert_eq!(sneak.unwrap_err().code, "reserved");
        // Deleting, then undoing the delete, restores it.
        sw.commit_project(&mut w, 6, bob, |wd| {
            wd.put_file_raw(p, None, false);
            Ok(())
        })
        .unwrap();
        assert!(!w.files().contains_key(p));
        sw.undo(&mut w, 7, bob, &UndoRequest { ids: None, count: 1, force: false }).unwrap();
        assert_eq!(&*w.files()[p].text, "{\"v\": 5}");
        // The journal replays the files byte for byte (F2: replays reproduce project data).
        let replayed = sw.journal().replay().unwrap();
        assert_eq!(replayed.files(), w.files());
        assert_eq!(replayed.state_hash(), w.state_hash(), "files aren't world state: the hash is the world's");
    }

    /// Review finding: one agent writing a 980 KB file 28 times evicted everyone's history
    /// (world_undo found nothing, world_hash verify said replayable: false). File text now has
    /// its own budget: past it the oldest file texts go, and nothing else.
    #[test]
    fn file_text_never_evicts_world_history() {
        let (s1, s2) = (session("aaaaaa11"), session("bbbbbb22"));
        let live = vec![s1.clone(), s2.clone()];
        let mut sw = Swarm::default();
        let mut w = World::default();
        w.set_recording(Recording::Full);
        sw.hello(&s1, "ann".into(), "builder".into(), None, &live).unwrap();
        sw.hello(&s2, "bob".into(), "builder".into(), None, &live).unwrap();
        let (k1, k2) = (sw.key(&s1), sw.key(&s2));
        let (ann, bob) = (Writer::new("ann", Some(&k1)), Writer::new("bob", Some(&k2)));
        sw.journal_for_test().set_file_budget(8 << 20);
        sw.commit(&mut w, 0, bob, Kind::Spawn, |wd| wd.spawn(SpawnSpec::new(Shape::Cube), "bob").map(|_| ())).unwrap();
        let p = "assets/anims/big.json";
        let mut first = None;
        for i in 0..28u64 {
            let text = format!("[{i}{}]", ",0".repeat(490_000));
            let (_, seq) = sw
                .commit_project(&mut w, 1 + i, ann, |wd| {
                    let v = wd.file_version_floor(p) + 1;
                    wd.put_file_raw(p, Some(ProjectFile::new(FileKind::AnimSet, Arc::from(text), v, Arc::from("ann"))), false);
                    Ok(())
                })
                .unwrap();
            first = first.or(seq);
        }
        let (held, budget) = sw.journal().file_text();
        assert!(held <= budget, "{held} > {budget}");
        assert!(sw.journal().replayable(), "the world's replay base is untouched");
        assert_eq!(sw.journal().replay().unwrap().state_hash(), w.state_hash());
        // Bob's change is still his to undo.
        sw.undo(&mut w, 40, bob, &UndoRequest { ids: None, count: 1, force: false }).unwrap();
        assert_eq!(w.len(), 0);
        // Ann's oldest write lost its text: it can't be undone, and says why.
        let e = sw.undo(&mut w, 41, ann, &UndoRequest { ids: Some(vec![first.unwrap()]), count: 1, force: true }).unwrap_err();
        assert_eq!(e.code, "too_old");
        // Her newest still can.
        sw.undo(&mut w, 42, ann, &UndoRequest { ids: None, count: 1, force: false }).unwrap();
        assert!(w.files()[p].text.starts_with("[26,"));
    }

    /// Review finding: a file deleted and made again restarted at version 1, so an
    /// `expect_version` read from the old file matched the new one (ABA).
    #[test]
    fn versions_never_repeat_at_a_path() {
        let mut w = World::default();
        let p = "assets/sounds/aba.json";
        for v in 1..=3 {
            w.put_file_raw(p, file("{}", v, "ann"), false);
        }
        w.put_file_raw(p, None, false);
        assert_eq!(w.file_version_floor(p), 3, "the deleted file's last version is remembered");
        assert_eq!(w.file_version_floor("assets/sounds/other.json"), 0);
        w.put_file_raw(p, file("{}", w.file_version_floor(p) + 1, "ann"), false);
        assert_eq!(w.files()[p].version, 4);
        // Replays and world loads carry the floor.
        let mut next = World::default();
        let rev = w.files_revision();
        w.put_file_raw(p, None, false);
        next.adopt_files(w.take_files(), rev);
        assert_eq!(next.file_version_floor(p), 4);
    }

    /// Review round 2: a version whose text the budget dropped was read back as "" (and used as
    /// an empty conflict base). It is "not kept" now.
    #[test]
    fn dropped_texts_are_not_kept_versions() {
        let s1 = session("aaaaaa11");
        let mut sw = Swarm::default();
        let mut w = World::default();
        w.set_recording(Recording::Full);
        sw.hello(&s1, "ann".into(), "builder".into(), None, std::slice::from_ref(&s1)).unwrap();
        let k1 = sw.key(&s1);
        let ann = Writer::new("ann", Some(&k1));
        sw.journal_for_test().set_file_budget(3_000);
        let p = "assets/sounds/s.json";
        for v in 1..=4u64 {
            let text = format!("{{\"v\": {v}, \"pad\": \"{}\"}}", "x".repeat(1_000));
            sw.commit_project(&mut w, v, ann, |wd| {
                wd.put_file_raw(p, file(&text, v, "ann"), false);
                Ok(())
            })
            .unwrap();
        }
        let (old, later) = super::at_version(sw.journal(), p, 1);
        assert!(old.is_none(), "version 1's text was dropped: not kept, never \"\"");
        assert!(!later.is_empty(), "the later changes are still listed");
        assert!(super::at_version(sw.journal(), p, 3).0.is_some_and(|t| t.contains("\"v\": 3")));
    }

    /// Review round 2: the list of entries holding file text had no bound tied to the rings.
    #[test]
    fn file_text_entries_follow_the_rings() {
        let mut j = crate::journal::Journal::with_limits(&World::default(), "t", 50, 1 << 30);
        let mut w = World::default();
        w.set_recording(Recording::Full);
        for v in 1..=2_000u64 {
            crate::journal::commit(&mut w, &mut j, v, "ann", Kind::File, None, |wd| {
                wd.put_file_raw("assets/sounds/s.json", file("{}", v, "ann"), false);
                Ok(())
            })
            .unwrap();
        }
        assert!(j.file_text_entries() <= 50, "{}", j.file_text_entries());
    }

    /// Review round 2: tombstone eviction took the lexicographically first path, not the oldest.
    #[test]
    fn the_oldest_tombstone_goes_first() {
        let mut w = World::default();
        let made = |w: &mut World, p: &str, v: u64| {
            w.put_file_raw(p, file("{}", v, "ann"), false);
            w.put_file_raw(p, None, false);
        };
        made(&mut w, "assets/zzz_first.json", 7);
        for i in 0..crate::world::MAX_FILE_TOMBSTONES {
            made(&mut w, &format!("assets/a{i:05}.json"), 2);
        }
        assert_eq!(w.file_version_floor("assets/a00000.json"), 7, "the oldest (zzz_first, v7) went and raised the floor");
        assert_eq!(w.file_version_floor("assets/zzz_first.json"), 7);
        made(&mut w, "assets/b.json", 9);
        assert_eq!(w.file_version_floor("assets/a00001.json"), 7, "a00000 went next (v2): the floor stays 7");
    }

    /// Binary files: the journal holds pointers, never bytes; their history has its own budget
    /// (past it the oldest binary changes can't be undone, and the content store may let their
    /// bytes go: `blob_pointers` stops naming them); undo puts the earlier pointer back.
    #[test]
    fn binary_history_has_its_own_budget() {
        use crate::blobs::{parse_pointer, pointer, BlobId};
        let s1 = session("aaaaaa11");
        let mut sw = Swarm::default();
        let mut w = World::default();
        w.set_recording(Recording::Full);
        sw.hello(&s1, "ann".into(), "builder".into(), None, std::slice::from_ref(&s1)).unwrap();
        let k1 = sw.key(&s1);
        let ann = Writer::new("ann", Some(&k1));
        sw.journal_for_test().set_blob_budget(3 << 20);
        let p = "assets/textures/t.png";
        let mut seqs = Vec::new();
        for v in 1..=4u64 {
            let text = pointer(BlobId(v, v, 0), 1 << 20);
            let (_, seq) = sw
                .commit_project(&mut w, v, ann, |wd| {
                    wd.put_file_raw(p, Some(ProjectFile::new(FileKind::Png, Arc::from(text), v, Arc::from("ann"))), false);
                    Ok(())
                })
                .unwrap();
            seqs.push(seq.unwrap());
        }
        let (held, budget) = sw.journal().file_blobs();
        assert!(held <= budget, "{held} > {budget}");
        assert!(sw.journal().file_text().0 < 4096, "the journal holds pointers, not bytes");
        let named: Vec<BlobId> = sw.journal().blob_pointers().iter().filter_map(|t| parse_pointer(t)).map(|(id, _)| id).collect();
        assert!(!named.contains(&BlobId(1, 1, 0)), "the oldest content is no longer needed: {named:?}");
        let e = sw.undo(&mut w, 9, ann, &UndoRequest { ids: Some(vec![seqs[0]]), count: 1, force: true }).unwrap_err();
        assert_eq!(e.code, "too_old");
        sw.undo(&mut w, 10, ann, &UndoRequest { ids: None, count: 1, force: false }).unwrap();
        assert_eq!(parse_pointer(&w.files()[p].text).map(|(id, _)| id), Some(BlobId(3, 3, 0)), "undo restores the earlier content");
        assert_eq!(sw.journal().replay().unwrap().files(), w.files(), "replays reproduce the pointers");
    }

    /// Review finding: `logic_build {fix: true}` wrote a mounted module's sources past other
    /// agents' claims on single files.
    #[test]
    fn subtree_checks_see_claims_below() {
        let (s1, s2) = (session("aaaaaa11"), session("bbbbbb22"));
        let live = vec![s1.clone(), s2.clone()];
        let mut sw = Swarm::default();
        let w = World::default();
        sw.hello(&s1, "ann".into(), "builder".into(), None, &live).unwrap();
        sw.hello(&s2, "bob".into(), "builder".into(), None, &live).unwrap();
        let k1 = sw.key(&s1);
        let ann = Writer::new("ann", Some(&k1));
        sw.take_claim(&w, &s2, ClaimSpec { scope: Scope::path("/project/modules/ambulo/src/lib.rs").unwrap(), lease: std::time::Duration::from_secs(60), note: String::new() }).unwrap();
        let now = std::time::Instant::now();
        assert!(sw.claims.check_path("/project/modules/ambulo", ann, now, "fix").is_ok(), "nothing covers the folder itself");
        assert_eq!(sw.claims.check_subtree("/project/modules/ambulo", ann, now, "fix").unwrap_err().code, "claimed");
        assert!(sw.claims.check_subtree("/project/modules/other", ann, now, "fix").is_ok());
    }
}

#[cfg(test)]
mod elements_commit_tests {
    //! M6 of stage 6's second review: an `elements.json` write by an agent below a lead, while
    //! another holds a claim, is checked in the steps of a step job (each step reads its slice),
    //! decided against the world as it is when the write is applied, started again when the
    //! claims change and refused `stale` past its restarts; a lead's write is never held.
    use super::*;
    use crate::journal::{self, Kind};
    use crate::steps::{Step, StepJob};
    use crate::world::{EntityKey, Shape, SpawnSpec, UpdateSpec};
    use specula_core::math::Vec3;

    fn spawn(e: &mut Engine, w: Writer, specs: Vec<SpawnSpec>) {
        let by = w.name.to_owned();
        e.world
            .commit(&mut e.swarm, 0, w, Kind::Spawn, crate::write_policy::Rule::World, |wd| {
                for s in specs {
                    wd.spawn(s, &by)?;
                }
                Ok(())
            })
            .unwrap();
    }

    fn thing(name: &str, parent: Option<&str>, at: Vec3, tags: &[&str], shape: Shape) -> SpawnSpec {
        let mut s = SpawnSpec::new(shape);
        s.name = Some(name.into());
        s.parent = parent.map(|p| EntityKey::Path(p.into()));
        s.position = at;
        s.scale = Vec3::new(0.8, 0.8, 0.8);
        s.tags = tags.iter().map(|t| (*t).to_owned()).collect();
        s
    }

    fn claim(e: &mut Engine, path: &str) {
        let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path(path).unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
        e.swarm.claims.take(&e.world, "bob", "bob", spec, Instant::now()).unwrap();
    }

    /// Bob's oak under his claim on `/bobs` and 9,000 trees of nobody's, all tagged `tree`, read
    /// by Elementa under a file that maps nothing.
    fn world() -> Option<Engine> {
        let mut e = crate::workers::charge_tests::engine()?;
        e.clock.set_paused(true);
        let t = Writer::new("t", Some("t"));
        let file = ProjectFile::new(FileKind::Elements, r#"{"elements": 1}"#.into(), 1, "t".into());
        e.world.commit(&mut e.swarm, 0, t, journal::Kind::File, crate::write_policy::Rule::Project, |wd| {
            wd.put_file(crate::elementa::FILE, Some(file), false);
            Ok(())
        })
        .unwrap();
        let bob = Writer::new("bob", Some("bob"));
        spawn(&mut e, bob, vec![thing("bobs", None, Vec3::ZERO, &[], Shape::Group), thing("oak", Some("/bobs"), Vec3::new(1.0, 0.4, 0.0), &["tree"], Shape::Cube)]);
        let trees = (0..9_000).map(|i| thing(&format!("t{i}"), None, Vec3::new((i % 100) as f32 * 1.5, 0.4, 10.0 + (i / 100) as f32 * 1.5), &["tree"], Shape::Cube)).collect();
        spawn(&mut e, t, trees);
        for _ in 0..40 {
            e.clock.step(1);
            e.advance_clock();
        }
        assert!(e.elementa.walking(&e.world, e.world_generation).is_none(), "the walk is over");
        claim(&mut e, "/bobs");
        Some(e)
    }

    const FILE_TEXT: &str = r#"{"elements": 1, "tags": {"tree": "wood"}}"#;

    /// Mallory's write as a job, stepped by hand: its answer channel.
    fn job(e: &mut Engine) -> (ElementsCommit, std::sync::mpsc::Receiver<Committed>) {
        job_of(e, Writer::new("mallory", Some("mallory")))
    }

    fn job_of(e: &mut Engine, mallory: Writer) -> (ElementsCommit, std::sync::mpsc::Receiver<Committed>) {
        let check = crate::elementa::ClaimsCheck::start(&e.elementa, &e.world, e.world_generation, &e.swarm.claims, mallory, Instant::now(), Some(FILE_TEXT)).expect("bob's claim stops mallory");
        let base = e.world.files().get(crate::elementa::FILE).map_or((0, 0), |f| (f.version, f.hash));
        let write = ElementsWrite { path: crate::elementa::FILE.into(), base, file: Some((FileKind::Elements, Arc::from(FILE_TEXT))), replace_unreadable: false, also: None, name: "mallory".into(), session: Some("mallory".into()), by: "mallory".into(), skip_refresh: false };
        let write = ElementsWrite { name: mallory.name.into(), session: mallory.session.map(str::to_owned), by: mallory.name.into(), ..write };
        let (tx, rx) = crate::jobs::channel();
        let mut job = ElementsCommit::new(e, check, write, tx);
        job.enter(e, mallory);
        (job, rx)
    }

    fn run(e: &mut Engine, job: &mut ElementsCommit) -> usize {
        let (reply, _rx) = crate::jobs::channel();
        let mut steps = 0;
        loop {
            steps += 1;
            assert!(steps < 1_000, "the job ends");
            if let Step::Done(_) = job.step(e, &reply) {
                return steps;
            }
        }
    }

    fn code(c: &Committed) -> Option<&'static str> {
        match c {
            Committed::Refused(e) => Some(e.code),
            _ => None,
        }
    }

    #[test]
    fn an_elements_write_is_checked_in_steps_against_the_world_as_it_is_when_written() {
        let Some(mut e) = world() else { return };
        let (reply, _rx) = crate::jobs::channel();
        // Refused, in several steps.
        let (mut j, rx) = job(&mut e);
        assert!(matches!(j.step(&mut e, &reply), Step::More), "9,001 tagged things are more than a step");
        let steps = run(&mut e, &mut j);
        let c = rx.try_recv().expect("answered");
        assert_eq!(code(&c), Some("claimed"), "{steps} steps");
        assert!(steps >= 3, "{steps} steps");
        // Bob untags his oak between two steps: the write is checked against the world as it is.
        let (mut j, rx) = job(&mut e);
        assert!(matches!(j.step(&mut e, &reply), Step::More));
        let oak = e.world.find_path("/bobs/oak").unwrap();
        let bob = Writer::new("bob", Some("bob"));
        e.world.commit(&mut e.swarm, 0, bob, Kind::Set, crate::write_policy::Rule::World, |wd| wd.update(&EntityKey::Id(oak), UpdateSpec { tags: Some(Default::default()), ..UpdateSpec::default() }, "bob").map(|_| ())).unwrap();
        run(&mut e, &mut j);
        let c = rx.try_recv().expect("answered");
        assert_ne!(code(&c), Some("claimed"), "the oak carries no tree when the write is made");
        assert_eq!(j.restarts, 0, "a change of an entity is decided again, not started again");
        // The claims change between steps: it starts again, and past its restarts is stale.
        let (mut j, rx) = job(&mut e);
        assert!(matches!(j.step(&mut e, &reply), Step::More));
        for i in 0..=MAX_CHECK_RESTARTS {
            claim(&mut e, &format!("/t{i}"));
            let _ = j.step(&mut e, &reply);
        }
        let c = rx.try_recv().expect("answered");
        assert_eq!(code(&c), Some("stale"));
        // Dropped unanswered (the step jobs full, the session closed): answered with why.
        let (j, rx) = job(&mut e);
        drop(j);
        assert_eq!(code(&rx.try_recv().expect("answered")), Some("not_checked"));
    }

    /// AGENTS rule 14: the claims check of an elements.json write is a job with an owner. Another
    /// agent's write while it runs is refused `job_busy`, naming the owner; only the owner may
    /// cancel it (`elementa_check {"cancel": true}`): a third agent naming it is refused
    /// `not_job_owner` and one cancelling its own touches it not; the owner's cancel answers the
    /// write `cancelled`, and the job ends at its next step having written nothing.
    #[test]
    fn the_claims_check_of_an_elements_write_is_a_job_its_owner_alone_cancels() {
        let Some(mut e) = world() else { return };
        let (reply, _r) = crate::jobs::channel();
        let (mut j, rx) = job(&mut e);
        assert!(matches!(j.step(&mut e, &reply), Step::More));
        let (_k, rx2) = job_of(&mut e, Writer::new("eve", Some("eve")));
        match rx2.try_recv() {
            Ok(Committed::Refused(err)) => assert_eq!((err.code, err.detail("owner").and_then(Json::as_str)), ("job_busy", Some("mallory")), "{}", err.message),
            _ => panic!("eve's write is refused while mallory's check runs"),
        }
        let session = |id: &str| specula_protocol::SessionInfo { id: id.into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        let said = |o: &ToolOutput| o.content.iter().find_map(|c| match c {
            specula_protocol::Content::Text(t) => Some(t.clone()),
            _ => None,
        });
        let cancel = |agent: Option<&str>| crate::elementa_tools::ElementaCall::Cancel { agent: agent.map(str::to_owned), force: false };
        let out = e.elementa_call(cancel(Some("mallory")), Writer::new("bob", Some("bob")), &session("bob"));
        assert!(out.is_error && said(&out).is_some_and(|t| t.contains("not_job_owner")), "{:?}", said(&out));
        let out = e.elementa_call(cancel(None), Writer::new("bob", Some("bob")), &session("bob"));
        assert!(said(&out).is_some_and(|t| t.contains("\"cancelled_writes\":0")), "{:?}", said(&out));
        assert!(rx.try_recv().is_err(), "mallory's check runs on");
        let out = e.elementa_call(cancel(None), Writer::new("mallory", Some("mallory")), &session("mallory"));
        assert!(said(&out).is_some_and(|t| t.contains("\"cancelled_writes\":1")), "{:?}", said(&out));
        assert_eq!(code(&rx.try_recv().expect("answered")), Some("cancelled"));
        assert!(matches!(j.step(&mut e, &reply), Step::Done(_)), "it ends at its next step");
        assert_eq!(e.world.files().get(crate::elementa::FILE).map(|f| f.text.to_string()), Some(r#"{"elements": 1}"#.to_owned()), "nothing was written");
        // The slot is free again: eve's next write is checked.
        let (mut k, rx3) = job_of(&mut e, Writer::new("eve", Some("eve")));
        assert!(rx3.try_recv().is_err(), "eve's check runs");
        run(&mut e, &mut k);
        assert_eq!(code(&rx3.try_recv().expect("answered")), Some("claimed"));
    }

    /// Through the commit call: mallory's write is queued and refused, a lead's is never held
    /// by the check.
    #[test]
    fn a_leads_elements_write_is_not_held_and_another_agents_is_answered_from_its_steps() {
        let Some(mut e) = world() else { return };
        // Bob tags a new tree under his claim, so the refusal stands.
        let bob = Writer::new("bob", Some("bob"));
        spawn(&mut e, bob, vec![thing("elm", Some("/bobs"), Vec3::new(2.0, 0.4, 0.0), &["tree"], Shape::Cube)]);
        let commit = |e: &mut Engine, w: Writer| {
            let base = e.world.files().get(crate::elementa::FILE).map_or((0, 0), |f| (f.version, f.hash));
            let (tx, rx) = crate::jobs::channel();
            let call = ProjectCall::Commit { path: crate::elementa::FILE.into(), base, file: Some((FileKind::Elements, Arc::from(FILE_TEXT))), replace_unreadable: false, also: None, refresh: None, reply: tx };
            e.project_call(call, w, w.name);
            rx
        };
        let mallory = Writer::new("mallory", Some("mallory"));
        // As a dispatched call of mallory's open session: the job is that session's (it was once
        // keyed by mallory's identity, and the step queue dropped it as a closed session's).
        e.dispatch_session = Some("mallory-s1".into());
        e.dispatch_call = 7;
        let rx = commit(&mut e, mallory);
        e.dispatch_session = None;
        e.dispatch_call = 0;
        let alive: std::collections::BTreeSet<String> = ["mallory-s1".to_owned()].into_iter().collect();
        let give_up = Instant::now() + Duration::from_secs(120);
        let c = loop {
            if let Ok(c) = rx.try_recv() {
                break c;
            }
            assert!(Instant::now() < give_up, "answered");
            e.drop_closed_steps(&alive);
            e.step_pass();
        };
        match &c {
            Committed::Refused(err) => assert_eq!((err.code, err.detail("count").and_then(Json::as_u64)), ("claimed", Some(2)), "{}", err.message),
            _ => panic!("mallory's write is refused"),
        }
        // A region claim of bob's over his oak too: a lead's write is not checked against it either.
        let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::region(Vec3::new(-5.0, -1.0, -5.0), Vec3::new(5.0, 5.0, 5.0)).unwrap(), lease: crate::claims::DEFAULT_LEASE, note: String::new() };
        e.swarm.claims.take(&e.world, "bob", "bob", spec, Instant::now()).unwrap();
        e.swarm.grants.grant("lea", crate::authority::Authority::Lead).unwrap();
        let s = specula_protocol::SessionInfo { id: "lea001".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        e.swarm.hello(&s, "lea".into(), crate::authority::ROLE_LEAD.into(), None, std::slice::from_ref(&s)).unwrap();
        let queued = e.steps_queued();
        let rx = commit(&mut e, Writer::new("lea", Some("lea001")));
        assert_eq!(e.steps_queued(), queued, "a lead's write starts no check");
        let c = rx.try_recv();
        assert!(!matches!(&c, Ok(Committed::Refused(err)) if err.code == "claimed"), "a lead may write it");
    }

    /// Deleting `elements.json` (`project_delete`, `file: None`) reverts Elementa to
    /// `Config::default()`, where `wood` is burnable and `burnt: Gone`: a non-lead agent's delete
    /// goes through `ClaimsCheck` like a write (including on restart when claims change mid-check)
    /// and is refused `claimed` when it would newly let fire destroy another agent's claimed entity.
    #[test]
    fn deleting_elements_json_is_checked_against_claims_like_a_write() {
        let Some(mut e) = crate::workers::charge_tests::engine() else { return };
        e.clock.set_paused(true);
        let t = Writer::new("t", Some("t"));
        let kept = r#"{"elements": 1, "materials": {"wood": {"burnt": "kept"}}}"#;
        let file = ProjectFile::new(FileKind::Elements, kept.into(), 1, "t".into());
        e.world
            .commit(&mut e.swarm, 0, t, journal::Kind::File, crate::write_policy::Rule::Project, |wd| {
                wd.put_file(crate::elementa::FILE, Some(file), false);
                Ok(())
            })
            .unwrap();
        let bob = Writer::new("bob", Some("bob"));
        let mut oak = thing("oak", Some("/bobs"), Vec3::new(1.0, 0.4, 0.0), &[], Shape::Cube);
        oak.props = Json::obj([(crate::elementa::PROP, Json::from("wood"))]);
        spawn(&mut e, bob, vec![thing("bobs", None, Vec3::ZERO, &[], Shape::Group), oak]);
        let logs = (0..2_500)
            .map(|i| {
                let mut s = thing(&format!("w{i}"), None, Vec3::new((i % 50) as f32 * 1.5, 0.4, 10.0 + (i / 50) as f32 * 1.5), &[], Shape::Cube);
                s.props = Json::obj([(crate::elementa::PROP, Json::from("wood"))]);
                s
            })
            .collect();
        spawn(&mut e, t, logs);
        for _ in 0..40 {
            e.clock.step(1);
            e.advance_clock();
        }
        assert!(e.elementa.walking(&e.world, e.world_generation).is_none(), "the walk is over");
        claim(&mut e, "/bobs");
        let delete = |e: &mut Engine, w: Writer| {
            let base = e.world.files().get(crate::elementa::FILE).map_or((0, 0), |f| (f.version, f.hash));
            let (tx, rx) = crate::jobs::channel();
            let call = ProjectCall::Commit { path: crate::elementa::FILE.into(), base, file: None, replace_unreadable: false, also: None, refresh: None, reply: tx };
            e.project_call(call, w, w.name);
            rx
        };
        // Non-lead delete through `project_call`: checked by `ClaimsCheck` and refused `claimed`.
        let mallory = Writer::new("mallory", Some("mallory"));
        e.dispatch_session = Some("mallory-s1".into());
        e.dispatch_call = 9;
        let rx = delete(&mut e, mallory);
        e.dispatch_session = None;
        e.dispatch_call = 0;
        let alive: std::collections::BTreeSet<String> = ["mallory-s1".to_owned()].into_iter().collect();
        let give_up = Instant::now() + Duration::from_secs(120);
        let c = loop {
            if let Ok(c) = rx.try_recv() {
                break c;
            }
            assert!(Instant::now() < give_up, "answered");
            e.drop_closed_steps(&alive);
            e.step_pass();
        };
        match &c {
            Committed::Refused(err) => {
                assert_eq!(err.code, "claimed", "{}", err.message);
                assert_eq!(err.detail("entity_path").and_then(Json::as_str), Some("/bobs/oak"), "{}", err.message);
            }
            _ => panic!("mallory's delete must be refused"),
        }
        assert!(e.world.files().contains_key(crate::elementa::FILE), "elements.json was not deleted");
        // Restart path on delete: a claim change mid-check restarts with `None` (Config::default())
        // and still refuses `claimed`.
        let check = crate::elementa::ClaimsCheck::start(&e.elementa, &e.world, e.world_generation, &e.swarm.claims, mallory, Instant::now(), None).expect("bob's claim stops mallory's delete");
        let base = e.world.files().get(crate::elementa::FILE).map_or((0, 0), |f| (f.version, f.hash));
        let write = ElementsWrite { path: crate::elementa::FILE.into(), base, file: None, replace_unreadable: false, also: None, name: "mallory".into(), session: Some("mallory".into()), by: "mallory".into(), skip_refresh: false };
        let (tx, rx) = crate::jobs::channel();
        let mut job = ElementsCommit::new(&e, check, write, tx);
        job.enter(&mut e, mallory);
        let (reply, _r) = crate::jobs::channel();
        assert!(matches!(job.step(&mut e, &reply), Step::More), "2,501 wood things span more than one step");
        claim(&mut e, "/w0");
        run(&mut e, &mut job);
        assert_eq!(job.restarts, 1, "claim change restarted the delete check");
        assert_eq!(code(&rx.try_recv().expect("answered")), Some("claimed"), "restarted delete check still refuses");
        assert!(e.world.files().contains_key(crate::elementa::FILE), "elements.json still present after restarted refusal");
        // A lead may still delete elements.json without being held by the check.
        e.swarm.grants.grant("lea", crate::authority::Authority::Lead).unwrap();
        let s = specula_protocol::SessionInfo { id: "lea001".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        e.swarm.hello(&s, "lea".into(), crate::authority::ROLE_LEAD.into(), None, std::slice::from_ref(&s)).unwrap();
        let queued = e.steps_queued();
        let rx = delete(&mut e, Writer::new("lea", Some("lea001")));
        assert_eq!(e.steps_queued(), queued, "a lead's delete starts no check");
        let c = rx.try_recv();
        assert!(!matches!(&c, Ok(Committed::Refused(err)) if err.code == "claimed"), "a lead may delete elements.json");
    }
}

/// A mount's disk work runs on a worker and its result lands on the engine thread
/// (docs/design/WORKERS.md, "What moved"): each test holds the project lane with jobs of its own,
/// so it knows when the mount's work runs, and changes the folder between the steps to show
/// which step read it. Every answer is waited for through the tool's own reply, while the
/// engine thread takes what its workers finished (never a sleep). They skip without Vulkan.
#[cfg(test)]
mod mount_tests {
    use crate::journal::Writer;
    use crate::project_tools::ProjectCall;
    use crate::workers::{JobKind, Lane, Offload};
    use crate::Engine;
    use specula_core::Json;
    use specula_protocol::ToolOutput;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    const NAME: &str = "modules/probe";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("specula-mount-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let f = root.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }

    /// A module crate's folder (a cdylib depending on specula-sdk alone) with one source.
    fn module(root: &Path) -> PathBuf {
        let dir = root.join("probe");
        let sdk = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../specula-sdk").display().to_string().replace('\\', "/");
        put(&dir, "Cargo.toml", &format!("[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nspecula-sdk = {{ path = \"{sdk}\" }}\n"));
        put(&dir, "src/lib.rs", "// A\n");
        dir
    }

    fn engine(name: &str) -> Option<(Engine, PathBuf)> {
        let root = scratch(name);
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let e = crate::workers::charge_tests::engine_at(&root.join("assets"))?;
        Some((e, root))
    }

    /// Holds the project lane until the returned sender is sent to (or dropped); the receiver
    /// says when the hold began (everything offloaded on the lane before it has run).
    fn hold(e: &mut Engine) -> (Sender<()>, Receiver<()>) {
        let (go, wait) = channel::<()>();
        let (began, began_rx) = channel::<()>();
        e.offload(Offload::engine(JobKind::ProjectSync).lane(Lane::Project), move |_| {
            let _ = began.send(());
            let _ = wait.recv();
        }, |_, _| {})
        .expect("an engine job is never refused");
        (go, began_rx)
    }

    fn began(rx: &Receiver<()>) {
        rx.recv_timeout(Duration::from_secs(60)).expect("the lane's job began");
    }

    /// `project_mount` as agent `who` (its session and identity key are its name).
    fn mount(e: &mut Engine, dir: &Path, who: &str, cancel: bool) -> Receiver<ToolOutput> {
        let (reply, answer) = crate::jobs::channel();
        let out = e.project_call(ProjectCall::Mount { dir: dir.to_path_buf(), name: NAME.into(), cancel, session: who.into(), reply }, Writer::new(who, Some(who)), who);
        assert!(!out.is_error, "{out:?}");
        answer
    }

    /// `project_mount` as `who`, and its answer.
    fn asked(e: &mut Engine, dir: &Path, who: &str, cancel: bool) -> ToolOutput {
        let rx = mount(e, dir, who, cancel);
        answer(e, &rx)
    }

    /// The reply, once the engine thread has taken in what its workers finished.
    fn answer<T>(e: &mut Engine, rx: &Receiver<T>) -> T {
        for _ in 0..2400 {
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            e.workers_wait_one(Duration::from_millis(50));
        }
        panic!("no answer within two minutes");
    }

    fn json(out: &ToolOutput) -> Json {
        let text = out.content.iter().find_map(|c| match c {
            specula_protocol::Content::Text(t) => Some(t.clone()),
            _ => None,
        });
        Json::parse(&text.unwrap_or_default()).unwrap_or(Json::Null)
    }

    fn text_of(e: &Engine, path: &str) -> Option<String> {
        e.world.files().get(path).map(|f| f.text.to_string())
    }

    /// **The engine thread does no disk work in a mount.** The folder holds its later files only
    /// after the call's engine-thread part has returned, and is removed after the worker's read
    /// and before the engine takes it in: the answer and the store hold what the folder held in
    /// between, so the folder was read by the worker alone, and the landing read nothing.
    #[test]
    fn a_mounts_disk_work_is_its_workers_and_the_landing_reads_nothing() {
        let Some((mut e, root)) = engine("worker") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        let rx = mount(&mut e, &dir, "ann", false);
        assert!(rx.try_recv().is_err(), "answered once its files are in the store");
        put(&dir, "src/lib.rs", "// B\n");
        put(&dir, "src/late.rs", "// late\n");
        // (A second hold, behind the mount's work on the serial lane: when it begins, the read
        // is over.)
        let (go2, read) = hold(&mut e);
        drop(go);
        began(&read);
        std::fs::remove_dir_all(&dir).unwrap();
        drop(go2);
        let out = answer(&mut e, &rx);
        assert!(!out.is_error, "{out:?}");
        let j = json(&out);
        assert_eq!((j.get("files").and_then(Json::as_u64), j.get("imported").and_then(Json::as_u64)), (Some(3), Some(3)), "{j}");
        assert_eq!(text_of(&e, "modules/probe/src/lib.rs").as_deref(), Some("// B\n"));
        assert_eq!(text_of(&e, "modules/probe/src/late.rs").as_deref(), Some("// late\n"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **One mount at a time:** a second mount while one runs is refused `job_busy` naming the
    /// owner (its owner's own second one too); the first is answered as usual.
    #[test]
    fn a_second_mount_while_one_runs_is_busy_naming_its_owner() {
        let Some((mut e, root)) = engine("busy") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        let first = mount(&mut e, &dir, "ann", false);
        for who in ["bob", "ann"] {
            let out = asked(&mut e, &dir, who, false);
            let j = json(&out);
            assert!(out.is_error, "{who}: {j}");
            assert_eq!((j.get("error").and_then(Json::as_str), j.get("owner").and_then(Json::as_str), j.get("kind").and_then(Json::as_str)), (Some("job_busy"), Some("ann"), Some("project_mount")), "{who}: {j}");
        }
        drop(go);
        let out = answer(&mut e, &first);
        assert!(!out.is_error, "{out:?}");
        assert_eq!(json(&out).get("mount").and_then(Json::as_str), Some(NAME));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **Only its owner cancels a mount:** another agent's cancel is refused naming the owner;
    /// the owner's is answered, its mount is answered `cancelled`, and what its worker read is
    /// dropped (nothing of the module reaches the store, and it is not mounted). A mount after
    /// it runs as usual.
    #[test]
    fn only_its_owner_cancels_a_mount_and_nothing_of_it_lands() {
        let Some((mut e, root)) = engine("cancel") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        let first = mount(&mut e, &dir, "ann", false);
        let refused = asked(&mut e, &dir, "bob", true);
        let j = json(&refused);
        assert!(refused.is_error && j.get("error").and_then(Json::as_str) == Some("not_job_owner") && j.get("owner").and_then(Json::as_str) == Some("ann"), "{j}");
        let done = asked(&mut e, &dir, "ann", true);
        assert!(!done.is_error && json(&done).get("cancelled").and_then(Json::as_u64).is_some(), "{done:?}");
        let out = answer(&mut e, &first);
        assert_eq!(json(&out).get("error").and_then(Json::as_str), Some("cancelled"), "{out:?}");
        drop(go);
        // (The cancelled read still ends, on its lane; its result is dropped when it lands.)
        let (go2, after) = hold(&mut e);
        began(&after);
        drop(go2);
        for _ in 0..1200 {
            if e.project.mounting.reads == 0 {
                break;
            }
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert_eq!(e.project.mounting.reads, 0);
        assert!(e.world.files().keys().all(|p| !p.starts_with("modules/")), "nothing of the cancelled mount: {:?}", e.world.files().keys().collect::<Vec<_>>());
        assert!(e.project.mounts().iter().all(|m| m.name != NAME));
        let again = asked(&mut e, &dir, "bob", false);
        assert!(!again.is_error && json(&again).get("files").and_then(Json::as_u64) == Some(2), "{again:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A world replaced while a mount reads** (a load): what the disk held before is never
    /// taken into the world that replaced it: the disk is read again, after the loaded world's
    /// files are written, and that read lands. The folder is changed between the two reads, and
    /// the store holds the second.
    #[test]
    fn a_world_replaced_while_a_mount_reads_is_read_again() {
        let Some((mut e, root)) = engine("replaced") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        let rx = mount(&mut e, &dir, "ann", false);
        let may = crate::write_policy::may_replace(&e.swarm, Writer::from("startup"), &e.playtests).unwrap();
        let _ = e.replace_world(may, crate::world::World::default(), "replaced");
        let (go2, first_read) = hold(&mut e);
        drop(go);
        began(&first_read);
        put(&dir, "src/lib.rs", "// after the load\n");
        drop(go2);
        let out = answer(&mut e, &rx);
        assert!(!out.is_error, "{out:?}");
        assert_eq!(text_of(&e, "modules/probe/src/lib.rs").as_deref(), Some("// after the load\n"), "the second read landed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **The store is read after a start's mount has landed:** a `project_read` and a
    /// `project_list` sent while the start's mount reads are held, and answered with the
    /// project's files once it lands; a module mount meanwhile is refused naming the engine.
    #[test]
    fn calls_that_read_the_store_wait_for_the_starts_mount() {
        let Some((mut e, root)) = engine("start") else { return };
        put(&root, "game.json", "{\"format\": \"specula.game.v1\", \"title\": \"Probe\"}");
        put(&root, "assets/ui/hud.json", "{}");
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        let (snap_tx, snap) = channel();
        let w = Writer::new("ann", Some("ann"));
        let _ = e.project_call(ProjectCall::Snapshot { path: "game.json".into(), version: None, context: false, refresh: None, reply: snap_tx }, w, "ann");
        let (list_tx, list) = crate::jobs::channel();
        let _ = e.project_call(ProjectCall::List { prefix: None, kind: None, after: None, limit: 50, reply: list_tx }, w, "ann");
        let busy = asked(&mut e, &module(&root.join("m")), "ann", false);
        assert_eq!(json(&busy).get("owner").and_then(Json::as_str), Some(super::START_MOUNT_OWNER), "{busy:?}");
        assert!(snap.try_recv().is_err() && list.try_recv().is_err(), "held while the start's mount reads");
        drop(go);
        // (The held calls run at the start's release, which the loop's next pass runs: docs/
        // design/WORKERS.md, "The start mount lands before tick 1". Landed and not yet released,
        // they are still held.)
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while !matches!(e.start_hold, Some(crate::StartHold::Reading { landed: true, .. })) {
            assert!(std::time::Instant::now() < until, "the start's mount landed within a minute: {:?}", e.start_hold);
            e.project_landing_pump();
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert!(snap.try_recv().is_err() && list.try_recv().is_err(), "held until the release, not answered at the landing");
        e.project_mount_landed_now();
        let s = answer(&mut e, &snap);
        assert!(s.current.as_ref().is_some_and(|f| f.text.contains("Probe")), "the game file, read after the mount landed");
        let l = json(&answer(&mut e, &list));
        assert_eq!(l.get("total").and_then(Json::as_u64), Some(2), "{l}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A mount inside another is refused as an overlap, before its name is said to be taken**
    /// (review 5 of the catalogue lane, finding 2; `scripts/project_check.py`, part D): a copy of
    /// a mounted module inside the assets root, mounted under the mounted module's name, answers
    /// `mount_overlap`, as a mount always answered it, not `mount_taken`.
    #[test]
    fn a_mount_inside_another_is_an_overlap_before_its_name_is_taken() {
        let Some((mut e, root)) = engine("overlap") else { return };
        put(&root, "assets/ui/hud.json", "{}");
        e.project_mount_start(root.join("assets"), None);
        e.project_mount_landed_now();
        let dir = module(&root);
        let first = asked(&mut e, &dir, "ann", false);
        assert!(!first.is_error, "{first:?}");
        let inner = module(&root.join("assets"));
        let out = asked(&mut e, &inner, "ann", false);
        let j = json(&out);
        assert!(out.is_error, "{j}");
        assert_eq!(j.get("error").and_then(Json::as_str), Some("mount_overlap"), "{j}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The order of `module_check`'s refusals (no engine): a folder's own checks, then an
    /// overlap, then the mount limit, then a name another folder has.
    #[test]
    fn module_checks_refuse_in_the_order_a_mount_always_did() {
        let root = scratch("order");
        let assets = root.join("assets");
        let dir = module(&assets);
        let code = |ask: &super::ModuleAsk| match super::module_check(ask, NAME) {
            Ok(_) => "ok".to_owned(),
            Err(out) => json(&out).get("error").and_then(Json::as_str).unwrap_or_default().to_owned(),
        };
        let others = vec![crate::project::Mount { name: crate::project::ASSETS.into(), root: assets.clone(), kind: crate::project::MountKind::Assets }];
        let taken = Some(root.join("elsewhere"));
        assert_eq!(code(&super::ModuleAsk { dir: dir.clone(), others: others.clone(), full: true, taken: taken.clone() }), "mount_overlap");
        assert_eq!(code(&super::ModuleAsk { dir: dir.clone(), others: Vec::new(), full: true, taken: taken.clone() }), "mount_limit");
        assert_eq!(code(&super::ModuleAsk { dir: dir.clone(), others: Vec::new(), full: false, taken }), "mount_taken");
        assert_eq!(code(&super::ModuleAsk { dir: dir.clone(), others: Vec::new(), full: false, taken: None }), "ok");
        put(&dir, "build.rs", "fn main() {}\n");
        assert_eq!(code(&super::ModuleAsk { dir, others, full: true, taken: Some(root.join("elsewhere")) }), "build_script", "a folder's own checks come first");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A write to the store made on the engine thread while the start's mount reads is
    /// refused as retryable, never as `not_mirrored`, and its edit is not given a store that is
    /// not yet the project's** (review 5 of the catalogue lane, finding 1: before, the taste
    /// tools' `project_put_all` answered `not_mirrored` and its edit was given no old text while
    /// the disk held the file). After the landing the same write sees the disk's text.
    #[test]
    fn a_direct_store_write_during_the_starts_mount_is_refused_retryable() {
        let Some((mut e, root)) = engine("direct") else { return };
        let path = "assets/ui/hud.json";
        put(&root, path, "{\"from\": \"disk\"}");
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Option<String>>::new()));
        let put_all = |e: &mut Engine, seen: &std::rc::Rc<std::cell::RefCell<Vec<Option<String>>>>| {
            let s = std::rc::Rc::clone(seen);
            let edit: super::PutEdit<'_> = Box::new(move |old: Option<&str>| {
                s.borrow_mut().push(old.map(str::to_owned));
                Ok("{\"from\": \"agent\"}".to_owned())
            });
            e.project_put_all(vec![(path.to_owned(), edit)], Writer::new("ann", Some("ann")), "ann", crate::write_policy::Rule::Project, &[])
        };
        let during = put_all(&mut e, &seen).map(|_| ()).map_err(|x| x.code);
        assert_eq!(during, Err("mount_landing"));
        assert!(seen.borrow().is_empty(), "the edit is not given a store that is not yet the project's");
        let one = e.project_put(path, |_| Ok("{}".into()), Writer::new("ann", Some("ann")), "ann", crate::write_policy::Rule::Project).map_err(|x| x.code);
        assert_eq!(one.map(|_| ()), Err("mount_landing"));
        drop(go);
        e.project_mount_landed_now();
        assert!(put_all(&mut e, &seen).is_ok());
        assert_eq!(seen.borrow().as_slice(), [Some("{\"from\": \"disk\"}".to_owned())], "after the landing the edit sees the disk's text");
        assert_eq!(text_of(&e, path).as_deref(), Some("{\"from\": \"agent\"}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **An outside edit is imported once the start's hold is cleared, and not before**
    /// (docs/design/WORKERS.md, "The start mount lands before tick 1", section 3 and build row
    /// 1-B). The watcher (run by hand) sees an edit while the hold is there: `project_pump` takes
    /// nothing, for `Reading` and for `Failed`; the first pump after the hold is cleared imports
    /// it, with no new round of the watcher (what it saw during the hold was kept, not dropped).
    /// The test sets and clears the hold itself (the release is row 1-A's).
    #[test]
    fn an_outside_edit_is_imported_once_the_hold_is_cleared() {
        let Some((mut e, root)) = engine("outside") else { return };
        let path = "assets/ui/hud.json";
        put(&root, path, "{\"v\": 1}");
        e.project.watch_by_hand();
        e.project_mount_start(root.join("assets"), None);
        e.project_mount_landed_now();
        assert_eq!(text_of(&e, path).as_deref(), Some("{\"v\": 1}"), "the start's mount landed");
        let since = std::time::Instant::now();
        e.start_hold = Some(crate::StartHold::Reading { since, landed: true });
        // (A longer text: the watcher tells the edit by its length, whatever the clock's step.)
        put(&root, path, "{\"v\": 22222}");
        e.project.watch_now();
        e.project_pump();
        assert_eq!(text_of(&e, path).as_deref(), Some("{\"v\": 1}"), "nothing is taken while the start's mount reads");
        e.start_hold = Some(crate::StartHold::Failed { since, error: "probe".into() });
        e.project_pump();
        assert_eq!(text_of(&e, path).as_deref(), Some("{\"v\": 1}"), "nor after it failed");
        e.start_hold = None;
        e.project_pump();
        assert_eq!(text_of(&e, path).as_deref(), Some("{\"v\": 22222}"), "the edit the watcher saw during the hold is imported after it");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An agent's call to the store (a taste tool, `model_build`, a timeline, a project call)
    /// made while the start's mount reads is held, not answered; once it lands the held calls
    /// come back in the order they came, and a later call to the store waits behind them. A
    /// world edit is never held.
    #[test]
    fn calls_to_the_store_are_held_in_order_until_the_mount_lands() {
        let Some((mut e, root)) = engine("held") else { return };
        put(&root, "assets/ui/hud.json", "{}");
        let request = |command: crate::tools::Command| {
            let (reply, rx) = crate::jobs::channel();
            let session = specula_protocol::SessionInfo { id: "ann".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            (crate::tools::Request { session, call: 0, command, reply, deadline, trace: specula_core::trace::Ctx::current(), via: None }, rx)
        };
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        let spec = crate::world::ModelSpec::new("recipes/a.json");
        let (taste, taste_rx) = request(crate::tools::Command::Taste(crate::taste::TasteCall::BoardPut { board: "b".into(), text: "{}".into() }));
        let (build, build_rx) = request(crate::tools::Command::ModelBuild(spec));
        let (reload, _r) = request(crate::tools::Command::ModelReload);
        assert!(e.store_hold(taste).is_none() && e.store_hold(build).is_none() && e.store_hold(reload).is_none());
        let (gate, _g) = request(crate::tools::Command::DiskGate);
        assert!(e.store_hold(gate).is_some(), "a call that does not touch the store goes on");
        assert!(e.store_release().is_none(), "nothing is handed back while the mount reads");
        assert!(taste_rx.try_recv().is_err() && build_rx.try_recv().is_err());
        drop(go);
        e.project_mount_landed_now();
        // A call to the store after the landing still waits behind the ones held before it.
        let (late, _l) = request(crate::tools::Command::ModelReload);
        assert!(e.store_hold(late).is_none());
        let order: Vec<&str> = std::iter::from_fn(|| e.store_release()).map(|r| match r.command {
            crate::tools::Command::Taste(_) => "taste",
            crate::tools::Command::ModelBuild(_) => "build",
            crate::tools::Command::ModelReload => "reload",
            _ => "other",
        }).collect();
        assert_eq!(order, ["taste", "build", "reload", "reload"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A remount's claims are checked when its files would be written** (review 5 of the
    /// catalogue lane, finding 6): a claim another agent takes under the module's name while the
    /// folder is read refuses the landing with `claimed`.
    #[test]
    fn a_claim_taken_while_a_remount_reads_refuses_its_landing() {
        let Some((mut e, root)) = engine("remount-claim") else { return };
        let dir = module(&root);
        assert!(!asked(&mut e, &dir, "ann", false).is_error);
        let (go, held) = hold(&mut e);
        began(&held);
        let rx = mount(&mut e, &dir, "ann", false);
        let spec = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/project/modules/probe/src/lib.rs").unwrap(), lease: Duration::from_secs(60), note: String::new() };
        e.swarm.claims.take(&e.world, "bob", "bob", spec, std::time::Instant::now()).expect("bob's claim");
        drop(go);
        let out = answer(&mut e, &rx);
        let j = json(&out);
        assert!(out.is_error, "{j}");
        assert_eq!(j.get("error").and_then(Json::as_str), Some("claimed"), "{j}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A mount's read is taken in a slice a pass** (review 5 of the catalogue lane, finding 3:
    /// a start of 19,990 recipes held the engine thread 126 ms in one piece): no pass looks at
    /// more than the slice's files, nothing of the mount is in the store until its last slice,
    /// the calls to the store stay held until then, and every file lands. A store changed
    /// between two slices begins the take again (twice; then the take goes on a slice a pass,
    /// against the store as it is: review 6, finding 5).
    #[test]
    fn a_landing_takes_a_slice_a_pass_and_begins_again_when_the_store_changes() {
        let Some((mut e, root)) = engine("slices") else { return };
        for i in 0..9 {
            put(&root, &format!("assets/ui/s{i}.json"), "{}");
        }
        e.landing_slice = 2;
        e.project_mount_start(root.join("assets"), None);
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project_landing.is_none() && e.project.mounting.slot.is_busy() && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        let progress = |e: &Engine| e.project_landing.as_ref().map(|l| l.taking.progress());
        assert_eq!(progress(&e), Some((2, 9)), "the read's return took its first slice only");
        let found = |e: &Engine| e.world.files().keys().filter(|p| p.starts_with("assets/ui/s")).count();
        let (reply, _rx) = crate::jobs::channel();
        let session = specula_protocol::SessionInfo { id: "ann".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        let reload = crate::tools::Request { session, call: 0, command: crate::tools::Command::ModelReload, reply, deadline: std::time::Instant::now() + Duration::from_secs(60), trace: specula_core::trace::Ctx::current(), via: None };
        assert!(e.store_hold(reload).is_none(), "a call to the store is held while the mount lands");
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((4, 9)));
        assert_eq!(found(&e), 0, "nothing of the mount is in the store before its last slice");
        // The store changes between two slices: the take begins again from its first file.
        let change = |e: &mut Engine, n: usize| {
            let tick = e.clock.tick();
            let f = crate::project::ProjectFile::new(crate::project::FileKind::Recipe, std::sync::Arc::from("{}"), 1, std::sync::Arc::from("t"));
            e.world
                .disk(&mut e.swarm, tick, |wd| {
                    wd.put_file(&format!("assets/models/z{n}.json"), Some(f), true);
                    Ok(())
                })
                .unwrap();
        };
        change(&mut e, 0);
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((2, 9)), "taken again from the first file");
        change(&mut e, 1);
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((2, 9)));
        assert!(e.store_release().is_none(), "nothing is handed back before the landing");
        // The third time the take goes on from where it was, still a slice a pass, and lands.
        change(&mut e, 2);
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((4, 9)), "not taken again, and not the rest in one pass");
        for _ in 0..8 {
            if e.project_landing.is_none() {
                break;
            }
            let before = progress(&e).map_or(0, |p| p.0);
            e.project_landing_pump();
            if let Some((now, _)) = progress(&e) {
                assert!(now - before <= 2, "a slice a pass: {before} to {now}");
            }
        }
        assert!(e.project_landing.is_none() && !e.project.mounting.slot.is_busy(), "landed");
        assert_eq!(found(&e), 9, "every file landed");
        assert_eq!(e.project.mounting.reads, 0);
        assert!(e.store_release().is_some(), "the held call is handed back after the landing");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A landing is planned against the claims as they are** (review 6, finding 6): the disk
    /// is told the live claims before the take begins, and a claim taken between two slices
    /// begins the take again, as a store that changed does, so the take's refusals and the
    /// import's are made against the same claims.
    #[test]
    fn a_claim_taken_between_two_slices_begins_the_take_again() {
        let Some((mut e, root)) = engine("r6-claims") else { return };
        for i in 0..9 {
            put(&root, &format!("assets/ui/s{i}.json"), "{}");
        }
        e.landing_slice = 2;
        let early = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/project/assets/ui/s1.json").unwrap(), lease: Duration::from_secs(60), note: String::new() };
        e.swarm.claims.take(&e.world, "bob", "bob", early, std::time::Instant::now()).expect("bob's claim");
        e.project_mount_start(root.join("assets"), None);
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project_landing.is_none() && e.project.mounting.slot.is_busy() && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert_eq!(e.project.claimed, ["assets/ui/s1.json"], "told before the take began");
        let progress = |e: &Engine| e.project_landing.as_ref().map(|l| l.taking.progress());
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((4, 9)), "nothing changed: the take goes on");
        let later = crate::claims::ClaimSpec { scope: crate::claims::Scope::path("/project/assets/ui/s7.json").unwrap(), lease: Duration::from_secs(60), note: String::new() };
        e.swarm.claims.take(&e.world, "cat", "cat", later, std::time::Instant::now()).expect("cat's claim");
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((2, 9)), "a claim taken between two slices begins the take again");
        e.project_mount_landed_now();
        assert_eq!(e.world.files().keys().filter(|p| p.starts_with("assets/ui/s")).count(), 9, "every file landed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The landing's import and commit go in a pass of their own after a pass that looked at
    /// half a slice or more (the two together are more than a pass may hold).
    #[test]
    fn a_landing_after_a_large_last_slice_goes_in_a_pass_of_its_own() {
        let Some((mut e, root)) = engine("last-slice") else { return };
        for i in 0..6 {
            put(&root, &format!("assets/ui/s{i}.json"), "{}");
        }
        e.landing_slice = 4;
        e.project_mount_start(root.join("assets"), None);
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project_landing.is_none() && e.project.mounting.slot.is_busy() && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        let progress = |e: &Engine| e.project_landing.as_ref().map(|l| l.taking.progress());
        assert_eq!(progress(&e), Some((4, 6)));
        e.project_landing_pump();
        assert_eq!(progress(&e), Some((6, 6)), "every file looked at, the landing waits for the next pass");
        assert!(e.project.mounting.slot.is_busy());
        e.project_landing_pump();
        assert!(e.project_landing.is_none() && !e.project.mounting.slot.is_busy(), "landed in a pass of its own");
        assert_eq!(e.world.files().keys().filter(|p| p.starts_with("assets/ui/s")).count(), 6);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A mount in progress is stopped at shutdown** (review 5 of the catalogue lane, finding
    /// 7): its caller is answered `shutting_down` at once, its worker is told to stop reading,
    /// and nothing of it lands when the read comes back. The call that starts a mount names its
    /// job (what a caller whose wait ends first is told is still running).
    #[test]
    fn a_mount_in_progress_is_stopped_at_shutdown_and_nothing_of_it_lands() {
        let Some((mut e, root)) = engine("shutdown") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        let (reply, rx) = crate::jobs::channel();
        let started = e.project_call(ProjectCall::Mount { dir: dir.clone(), name: NAME.into(), cancel: false, session: "ann".into(), reply }, Writer::new("ann", Some("ann")), "ann");
        let job = json(&started).get("job").and_then(Json::as_u64);
        assert!(job.is_some(), "the call names the mount's job: {started:?}");
        let stop = std::sync::Arc::clone(&e.project.mounting.slot.get().expect("the mount runs").state.stop);
        e.project_mount_stop();
        assert!(stop.load(std::sync::atomic::Ordering::Relaxed), "the worker is told to stop reading");
        assert!(!e.project.mounting.slot.is_busy());
        let out = rx.try_recv().expect("its caller is answered at once");
        assert_eq!(json(&out).get("error").and_then(Json::as_str), Some("shutting_down"), "{out:?}");
        drop(go);
        // (The read comes back to an engine that no longer waits for it.)
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project.mounting.reads > 0 && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert_eq!(e.project.mounting.reads, 0, "the read came back");
        assert!(e.world.files().keys().all(|p| !p.starts_with("modules/")), "nothing of the stopped mount landed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A landing stopped partway counts no refusal** (the files its slices refused never
    /// landed, and the mount was never registered: an agent reading what is left out of the
    /// store would be told of files of no mount). The same read landed whole counts them.
    #[test]
    fn a_landing_stopped_partway_counts_no_refusal() {
        let Some((mut e, root)) = engine("refused-dropped") else { return };
        for i in 0..9 {
            put(&root, &format!("assets/ui/s{i}.json"), "{}");
        }
        let before = e.project.unlisted_tally();
        // Room for one more file: the first slice takes one and refuses the rest it looks at.
        e.project.limits = crate::project::Limits { files: e.world.files().len() + 1, bytes: crate::project::Limits::STORE.bytes, kept_files: 0, kept_bytes: 0 };
        e.landing_slice = 4;
        e.project_mount_start(root.join("assets"), None);
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project_landing.is_none() && e.project.mounting.slot.is_busy() && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert_eq!(e.project_landing.as_ref().map(|l| l.taking.progress()), Some((4, 9)), "one slice looked at");
        e.project_mount_stop();
        assert!(e.project_landing.is_none() && !e.project.mounting.slot.is_busy());
        assert_eq!(e.project.unlisted_tally(), before, "a stopped landing leaves nothing counted as refused");
        // The control: the same read landed whole counts the files it refused.
        e.landing_slice = crate::project::Limits::STORE.files;
        e.project_mount_start(root.join("assets"), None);
        e.project_mount_landed_now();
        let refused: usize = e.project.unlisted_tally().values().sum::<usize>() - before.values().sum::<usize>();
        assert_eq!(refused, 8, "a landed read counts the files it refused: {:?}", e.project.unlisted_tally());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **The shutdown stops a mount before the workers drain** (what `run_with` calls): a mount
    /// whose read is running or back is answered `shutting_down`, and the drain, which takes in
    /// whatever the workers return, lands nothing of it. Drained first, the read would land
    /// during the drain and its caller be answered as mounted. (Whenever the worker runs: a
    /// read back before the stop is dropped by the stop as one still running is.)
    #[test]
    fn shutdown_stops_a_mount_before_the_workers_drain() {
        let Some((mut e, root)) = engine("shutdown-order") else { return };
        let dir = module(&root);
        let rx = mount(&mut e, &dir, "ann", false);
        e.shutdown_workers(Duration::from_secs(60));
        assert!(!e.workers.busy(), "the drain ended with every job answered");
        let out = rx.try_recv().expect("its caller is answered by the shutdown");
        assert_eq!(json(&out).get("error").and_then(Json::as_str), Some("shutting_down"), "{out:?}");
        assert_eq!(e.project.mounting.reads, 0, "the read came back during the drain");
        assert!(e.world.files().keys().all(|p| !p.starts_with("modules/")), "nothing of the stopped mount landed during the drain");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A loopback server with no tools, for [`Engine::handle`] and [`Engine::pump_store_held`]
    /// (port 0: the system's choice; dropped at the test's end).
    struct NoTools;
    impl specula_protocol::ToolHandler for NoTools {
        fn tools(&self) -> Vec<specula_protocol::ToolDef> {
            Vec::new()
        }
        fn call(&self, _: &specula_protocol::SessionInfo, _: &str, _: &Json) -> ToolOutput {
            ToolOutput::error("no tools")
        }
    }

    fn server() -> specula_protocol::Server {
        let config = specula_protocol::ServerConfig { bind: "127.0.0.1:0".into(), server_name: "mount-tests".into(), server_version: "0".into(), instructions: None, authenticator: None, ..Default::default() };
        specula_protocol::Server::start(config, std::sync::Arc::new(NoTools)).expect("a loopback server")
    }

    /// An agent's call as the engine receives it, from session `who`, and where its answer goes.
    fn request(command: crate::tools::Command, who: &str, within: Duration) -> (crate::tools::Request, Receiver<ToolOutput>) {
        let (reply, rx) = crate::jobs::channel();
        let session = specula_protocol::SessionInfo { id: who.into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        (crate::tools::Request { session, call: 0, command, reply, deadline: std::time::Instant::now() + within, trace: specula_core::trace::Ctx::current(), via: None }, rx)
    }

    /// Runs the engine thread's project work until the store is on disk.
    fn synced(e: &mut Engine) {
        for _ in 0..400 {
            e.project_after_request();
            if !e.project_syncing && e.world.files_revision() == e.project.synced_revision {
                return;
            }
            e.workers_wait_one(Duration::from_millis(50));
        }
        panic!("the store reached the disk within twenty seconds");
    }

    fn undo(count: usize) -> crate::tools::Command {
        crate::tools::Command::Undo(crate::journal::UndoRequest { ids: None, count, force: false })
    }

    /// **An agent's `world_undo` made while its remount reads the folder is held, and stands**
    /// (review 6 of the catalogue lane, finding 1, the reviewer's probe through the engine's own
    /// dispatch): before, the undo ran at once and the landing wrote the disk's text over it,
    /// while the journal still held the undo. Now it is answered only after the landing, the
    /// undo is applied to the store as landed, and both the store and the disk hold it.
    #[test]
    fn an_undo_during_a_remount_is_held_and_stands() {
        let Some((mut e, root)) = engine("r6-undo") else { return };
        let server = server();
        let dir = module(&root);
        assert!(!asked(&mut e, &dir, "ann", false).is_error);
        let path = format!("{NAME}/src/lib.rs");
        // ann, as her session names her and keys her (an undo is the caller's own).
        let session = specula_protocol::SessionInfo { id: "ann".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() };
        let (name, key) = (e.swarm.agent_name(&session), e.swarm.key(&session));
        e.project_put(&path, |_| Ok("// B\n".into()), Writer::new(&name, Some(&key)), &name, crate::write_policy::Rule::Project).expect("ann's write");
        synced(&mut e);
        assert_eq!(std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(), "// B\n", "the write reached the disk");
        let (go, held) = hold(&mut e);
        began(&held);
        let rx = mount(&mut e, &dir, "ann", false);
        let (u, undone) = request(undo(1), "ann", Duration::from_secs(60));
        e.handle(u, &server);
        assert!(undone.try_recv().is_err(), "the undo is held while the mount reads");
        assert_eq!(text_of(&e, &path).as_deref(), Some("// B\n"), "and has not run");
        drop(go);
        let out = answer(&mut e, &rx);
        assert!(!out.is_error, "{out:?}");
        assert!(undone.try_recv().is_err(), "the mount is answered first");
        e.pump_store_held(&server);
        // (An undo of a file is answered once the disk has it.)
        synced(&mut e);
        let u = undone.try_recv().expect("the undo is answered once the mount has landed and the disk has it");
        assert!(!u.is_error, "{u:?}");
        let disk = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(text_of(&e, &path).as_deref(), Some("// A\n"), "the undo stands in the store");
        assert_eq!(disk, "// A\n", "and on disk");
    }

    /// **Nothing changes the store while a mount lands** (review 6, finding 5): between two
    /// slices of a landing, every kind of writer of the store is held (an agent's project
    /// write, an undo, a review decision, a taste tool) or refused retryable (the engine
    /// thread's own writes), so the store's revision does not move from the first slice to the
    /// last, and the take never begins again. A command that touches no project file goes on.
    #[test]
    fn a_landing_cannot_see_the_store_change() {
        use crate::tools::Command;
        let Some((mut e, root)) = engine("r6-still") else { return };
        let server = server();
        for i in 0..9 {
            put(&root, &format!("assets/ui/s{i}.json"), "{}");
        }
        e.landing_slice = 2;
        e.project_mount_start(root.join("assets"), None);
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while e.project_landing.is_none() && e.project.mounting.slot.is_busy() && std::time::Instant::now() < until {
            e.workers_wait_one(Duration::from_millis(50));
        }
        assert!(e.project_landing.is_some(), "the landing began");
        let rev = e.world.files_revision();
        let decide = Command::Review(crate::review_tools::ReviewCall::Decide { which: None, verdict: None, note: "no".into(), revert: true, decisions: Vec::new(), promote: false, force: false, prepared_taste: Default::default() });
        let file = ProjectCall::List { prefix: None, kind: None, after: None, limit: 10, reply: crate::jobs::channel().0 };
        let taste = Command::Taste(crate::taste::TasteCall::BoardPut { board: "b".into(), text: "{}".into() });
        let mut answers = Vec::new();
        for command in [undo(3), decide, Command::Project(file), taste] {
            let (r, rx) = request(command, "ann", Duration::from_secs(60));
            e.handle(r, &server);
            answers.push(rx);
            e.project_landing_pump();
        }
        let refused = e.project_put("assets/ui/s0.json", |_| Ok("{\"x\": 1}".into()), Writer::new("ann", Some("ann")), "ann", crate::write_policy::Rule::Project).map(|_| ()).map_err(|x| x.code);
        assert_eq!(refused, Err("mount_landing"));
        assert_eq!(e.world.files_revision(), rev, "the store did not move under the landing");
        assert!(answers.iter().all(|rx| rx.try_recv().is_err()), "every writer of the store is held");
        let (info, info_rx) = request(Command::Info, "ann", Duration::from_secs(60));
        e.handle(info, &server);
        assert!(info_rx.try_recv().is_ok(), "a command that touches no project file goes on");
        while e.project_landing.is_some() {
            assert_eq!(e.world.files_revision(), rev, "nor at any later slice");
            e.project_landing_pump();
        }
        assert_eq!(e.store_held.len(), 4, "the four still held");
        e.pump_store_held(&server);
        assert!(e.store_held.is_empty(), "every held call was handed back");
        assert!(answers[..3].iter().all(|rx| rx.try_recv().is_ok()), "the undo, the decision and the project call are answered once it landed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A hosted game that asks for its timelines (its intro, by default) the first time its
    /// requests are served, and says what it was told of each, by file name.
    struct AsksIntro {
        asks: Vec<crate::game::TimelineRequest>,
        told: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }
    const INTRO: &str = "assets/timelines/r6intro.json";
    const OTHER: &str = "assets/timelines/r6other.json";
    fn play(path: &str) -> crate::game::TimelineRequest {
        crate::game::TimelineRequest::Play { path: path.into(), window: false, skippable: true, restore: true }
    }
    impl crate::game::Game for AsksIntro {
        fn name(&self) -> &str {
            "asks"
        }
        fn timeline_requests(&mut self, out: &mut Vec<crate::game::TimelineRequest>) {
            out.append(&mut self.asks);
        }
        fn timeline_event(&mut self, _: &mut crate::game::Ctx, e: &crate::game::TimelineEvent) {
            let what = match &e.what {
                crate::game::TimelineWhat::Started => "started".to_owned(),
                crate::game::TimelineWhat::Ended { how, error: Some(why) } => format!("ended {how}: {why}"),
                crate::game::TimelineWhat::Ended { how, .. } => format!("ended {how}"),
                _ => return,
            };
            let name = e.path.rsplit('/').next().unwrap_or(&e.path).trim_end_matches(".json");
            self.told.lock().unwrap().push(format!("{name} {what}"));
        }
    }

    /// What the game is told of the timelines it asks for (`asks`), asked for while the start's
    /// mount reads (`during`) or after it has landed, and whether the intro plays. Asked during
    /// the mount, nothing serves them but the landing itself: the test calls no serve after it.
    fn timelines_told(name: &str, during: bool, asks: Vec<crate::game::TimelineRequest>) -> Option<(Vec<String>, bool)> {
        let (mut e, root) = engine(name)?;
        let timeline = r#"{"schema": "specula.timeline.v1", "duration": 5, "tracks": [{"kind": "events", "events": [{"t": 1, "name": "r6probe"}]}]}"#;
        put(&root, INTRO, timeline);
        put(&root, OTHER, timeline);
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        e.game = Some(Box::new(AsksIntro { asks, told: std::sync::Arc::clone(&told) }));
        e.game_name = "asks".into();
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        if during {
            e.serve_game_timelines();
            assert!(told.lock().unwrap().is_empty(), "nothing is said of it while the mount reads: {:?}", told.lock().unwrap());
            assert!(e.timeline.playing.is_empty(), "and it does not play from a store that is not yet the project's");
        }
        drop(go);
        e.project_mount_landed_now();
        if !during {
            e.serve_game_timelines();
        }
        let playing = e.timeline.playing.iter().any(|p| p.path == INTRO);
        let out = told.lock().unwrap().clone();
        let _ = std::fs::remove_dir_all(&root);
        Some((out, playing))
    }

    /// **A hosted game's timeline asked for during the start's mount plays once it lands, as
    /// one asked for after** (review 6 of the catalogue lane, finding 2, the reviewer's probe
    /// through the game's own requests: before, it was refused `not_found`, "there are: none",
    /// or played, by when the worker ran). The game is told the same either way, and the
    /// landing itself serves it, before the game's next tick (review 7, finding 1, seed S-A1).
    #[test]
    fn a_games_timeline_asked_during_the_starts_mount_plays_once_it_lands() {
        let Some((during, playing)) = timelines_told("r6-tl", true, vec![play(INTRO)]) else { return };
        let Some((after, playing_after)) = timelines_told("r6-tl-after", false, vec![play(INTRO)]) else { return };
        assert!(playing, "the landing played the intro, with no serve after it: {during:?}");
        assert!(playing_after, "the intro plays when asked for after the mount");
        assert!(!during.iter().any(|t| t.contains("ended refused")), "never refused: {during:?}");
        assert_eq!(during, after, "the game is told the same whether its intro was asked for during the mount or after");
    }

    /// **The requests kept during a mount are served in the order the game made them** (review
    /// 7, finding 1, seed S-A2): a Play then a Stop of one timeline is told `started` then
    /// `ended stopped` (served the other way, the intro would play after the game was told it
    /// stopped), and two Plays start in the order asked.
    #[test]
    fn a_games_timeline_requests_kept_during_a_mount_are_served_in_order() {
        let stop = crate::game::TimelineRequest::Stop { path: INTRO.into() };
        let Some((told, playing)) = timelines_told("r7-order", true, vec![play(INTRO), stop]) else { return };
        assert_eq!(told, ["r6intro started", "r6intro ended stopped"], "a Play then a Stop, told in that order");
        assert!(!playing, "the intro the game stopped does not play");
        let Some((told, _)) = timelines_told("r7-order2", true, vec![play(INTRO), play(OTHER)]) else { return };
        let started: Vec<&String> = told.iter().filter(|t| t.ends_with(" started")).collect();
        assert_eq!(started, ["r6intro started", "r6other started"], "two Plays start in the order asked: {told:?}");
    }

    /// **With no mount running, a game's requests past the kept bound are refused for what is
    /// true then** (review 7, finding 6: the refusal said they waited for the project's mount).
    #[test]
    fn a_game_past_the_kept_bound_with_no_mount_is_refused_for_what_is_true() {
        let Some((mut e, root)) = engine("r7-many") else { return };
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let asks = (0..70).map(|_| play("assets/timelines/r7none.json")).collect();
        e.game = Some(Box::new(AsksIntro { asks, told: std::sync::Arc::clone(&told) }));
        e.game_name = "asks".into();
        assert!(!e.project.mounting.slot.is_busy(), "no mount runs");
        e.serve_game_timelines();
        let told = told.lock().unwrap().clone();
        let _ = std::fs::remove_dir_all(&root);
        let past: Vec<&String> = told.iter().filter(|t| t.contains("more than 64 timeline requests")).collect();
        assert_eq!(past.len(), 6, "the six past the bound are refused at once: {told:?}");
        assert!(past.iter().all(|t| t.contains("waiting to be served") && !t.contains("mount")), "{past:?}");
    }

    /// **A held call whose time ran out is answered `mount_landing`, retryable, unapplied**
    /// (review 6, findings 3 and 4: the release's deadline branch had no test, and answered
    /// plain text). The calls still in time run, in order, and the release ends unset.
    #[test]
    fn a_held_call_past_its_time_is_refused_retryable_and_the_rest_run_in_order() {
        let Some((mut e, root)) = engine("r6-late") else { return };
        let server = server();
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        let (first, first_rx) = request(crate::tools::Command::ModelReload, "ann", Duration::from_secs(60));
        let (late, late_rx) = request(crate::tools::Command::ModelReload, "ann", Duration::from_secs(60));
        let (last, last_rx) = request(crate::tools::Command::ModelReload, "ann", Duration::from_secs(60));
        let late = crate::tools::Request { deadline: std::time::Instant::now() - Duration::from_millis(1), ..late };
        for r in [first, late, last] {
            assert!(e.store_hold(r).is_none());
        }
        let job = e.project.mounting.slot.get().map(|j| j.id).expect("the start's mount runs");
        drop(go);
        e.project_mount_landed_now();
        e.pump_store_held(&server);
        let out = late_rx.try_recv().expect("the late call is answered");
        let j = json(&out);
        assert!(out.is_error, "{j}");
        assert_eq!(j.get("error").and_then(Json::as_str), Some("mount_landing"), "{j}");
        assert_eq!(j.get("retry").and_then(Json::as_bool), Some(true), "{j}");
        assert!(j.get("message").and_then(Json::as_str).is_some_and(|m| m.contains("not applied")), "{j}");
        assert!(super::mount_held_too_long(Some(job)).content.iter().any(|c| matches!(c, specula_protocol::Content::Text(t) if t.contains(&format!("\"job\":{job}")))), "it names the mount's job while it runs");
        assert!(first_rx.try_recv().is_ok() && last_rx.try_recv().is_ok(), "the calls in time ran");
        assert!(!e.store_releasing && e.store_held.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A call handed back as a mount begins is held again at the front** (review 6, findings
    /// 3 and 7, seed S1): the order of the calls held for a mount is kept across a second
    /// mount that begins while the first one's calls are handed back, and the release ends.
    #[test]
    fn a_call_handed_back_as_a_mount_begins_is_held_again_first() {
        let Some((mut e, root)) = engine("r6-rehold") else { return };
        let dir = module(&root);
        let (go, held) = hold(&mut e);
        began(&held);
        e.project_mount_start(root.join("assets"), Some(&root));
        let taste = crate::tools::Command::Taste(crate::taste::TasteCall::BoardPut { board: "b".into(), text: "{}".into() });
        for c in [crate::tools::Command::ModelReload, crate::tools::Command::ModelBuild(crate::world::ModelSpec::new("recipes/b.json")), taste] {
            let (r, _rx) = request(c, "ann", Duration::from_secs(60));
            assert!(e.store_hold(r).is_none());
        }
        drop(go);
        e.project_mount_landed_now();
        // The first call handed back begins a mount (as a call's own dispatch might) before it
        // is looked at: it is held again, first, and nothing else is handed back.
        let (go, held) = hold(&mut e);
        began(&held);
        let mut ran = Vec::new();
        let mut once = Some(dir.clone());
        e.pump_store_held_with(|e, r| {
            if let Some(d) = once.take() {
                let _rx = mount(e, &d, "ann", false);
            }
            if let Some(r) = e.store_hold(r) {
                ran.push(r);
            }
        });
        assert!(ran.is_empty(), "nothing runs while the new mount reads");
        assert!(!e.store_releasing, "the release ended");
        let order: Vec<&str> = e.store_held.iter().map(|r| match r.command {
            crate::tools::Command::ModelReload => "reload",
            crate::tools::Command::ModelBuild(_) => "build",
            crate::tools::Command::Taste(_) => "taste",
            _ => "other",
        }).collect();
        assert_eq!(order, ["reload", "build", "taste"], "held again in the order they came");
        drop(go);
        e.project_mount_landed_now();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A module's folder that holds another mount is an overlap** (review 6, finding 7, seed
    /// S3: only the other half, a folder inside another mount, was tested).
    #[test]
    fn a_module_folder_that_holds_another_mount_is_an_overlap() {
        let root = scratch("holds");
        let dir = module(&root);
        let inner = crate::project::Mount { name: "modules/inner".into(), root: dir.join("src"), kind: crate::project::MountKind::Module };
        let ask = super::ModuleAsk { dir, others: vec![inner], full: false, taken: None };
        let out = super::module_check(&ask, NAME).expect_err("a folder holding another mount is refused");
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(json(&out).get("error").and_then(Json::as_str), Some("mount_overlap"));
    }

    /// Every command's place in the table (no catch-all: a new command fails to compile in
    /// [`super::store_use`]); here, the ones review 6 found unheld, and the ones that are not.
    #[test]
    fn the_commands_that_touch_the_store_are_held() {
        use super::{store_use, StoreUse};
        use crate::tools::Command;
        assert_eq!(store_use(&undo(1)), StoreUse::Held);
        let decide = Command::Review(crate::review_tools::ReviewCall::Decide { which: None, verdict: None, note: String::new(), revert: false, decisions: Vec::new(), promote: false, force: false, prepared_taste: Default::default() });
        assert_eq!(store_use(&decide), StoreUse::Held);
        assert_eq!(store_use(&Command::Load { name: "w".into(), force: false }), StoreUse::ReadAgain);
        assert_eq!(store_use(&Command::Info), StoreUse::None);
        assert_eq!(store_use(&Command::DiskGate), StoreUse::None);
        // Review 7, finding 2, seed S-B: a task with a rail reads its timeline from the store.
        let task = |parts: &str| {
            let args = Json::parse(&format!(r#"{{"title": "t", "parts": [{parts}]}}"#)).unwrap();
            let call = crate::swarm_tools::parse("task_post", &args).expect("a swarm tool").expect("a task");
            Command::Swarm(call)
        };
        assert_eq!(store_use(&task(r#"{"kind": "rail", "timeline": "assets/timelines/intro.json", "from_s": 0, "to_s": 1}"#)), StoreUse::Held, "a task with a rail");
        assert_eq!(store_use(&task(r#"{"kind": "area", "center": [0, 0, 0], "radius": 1}"#)), StoreUse::None, "a task without one");
        assert_eq!(store_use(&task("")), StoreUse::None, "a task with no parts");
        let timeline = Command::Timeline(crate::timeline_tools::TimelineCall::Stop { path: "assets/timelines/intro.json".into(), force: false });
        assert_eq!(store_use(&timeline), StoreUse::Held, "a timeline command");
        let taste = Command::Taste(crate::taste::TasteCall::BoardPut { board: "b".into(), text: "{}".into() });
        assert_eq!(store_use(&taste), StoreUse::Held, "a taste command");
        let read = Command::SaveGame(crate::save_tools::SaveCall::Read { name: "s".into(), force: false, inspect: false });
        assert_eq!(store_use(&read), StoreUse::ReadAgain, "a save's read replaces the world");
    }

    /// Follow-up #4 (ROADMAP.md:903): `project_read`, `project_write`, `project_patch`,
    /// `project_delete`, `project_module_texts` and `project_commit_fixes` plan their refresh on
    /// the engine thread (zero disk IO), execute stat + read + fresh-mtime content hash on the
    /// caller's thread, and apply the result on the engine thread with zero engine-thread disk IO.
    #[test]
    fn project_tools_and_module_fixes_refresh_off_engine_thread() {
        use crate::project::{self, Event, Mount, MountKind};
        use std::sync::atomic::Ordering;
        use std::time::Instant;
        let Some((mut e, root)) = engine("refresh_off_thread") else { return };
        let assets = root.join("assets");
        let note_file = root.join("notes/plan.md");
        put(&root, "notes/plan.md", "---\nkind: brief\ntitle: AAAA\n---\nbody1\n");
        let mod_dir = module(&root);
        e.project.watch_by_hand();
        let mounts = vec![
            Mount { name: crate::project::ASSETS.into(), root: assets.clone(), kind: MountKind::Assets },
            Mount { name: crate::project::ROOT_MOUNT.into(), root: root.clone(), kind: MountKind::Root },
            Mount { name: format!("{}/{NAME}", crate::project::MODULES), root: mod_dir.clone(), kind: MountKind::Module },
        ];
        let found = e.project.mount_all(mounts, e.world.files());
        let evs = found.into_iter().map(|(path, kind, text, stamp)| Event::Changed { path, kind, text, stamp }).collect();
        e.project_import_as(evs, false);

        let session = specula_protocol::SessionInfo { id: "caller01".into(), client_name: "test".into(), client_version: "1".into(), protocol_version: "1".into(), auth: Default::default() };
        e.swarm.hello(&session, "caller".into(), "builder".into(), None, std::slice::from_ref(&session)).unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<crate::tools::Request>();
        let tools = std::sync::Arc::new(crate::tools::Tools::new(tx, Vec::new()));

        let engine_tid = std::thread::current().id();
        let engine_io = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let caller_io = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (eio, cio) = (std::sync::Arc::clone(&engine_io), std::sync::Arc::clone(&caller_io));
        let _watch = project::watch_disk_io(&root, move |_| {
            if std::thread::current().id() == engine_tid {
                eio.fetch_add(1, Ordering::Relaxed);
            } else {
                cio.fetch_add(1, Ordering::Relaxed);
            }
        });

        let run_tool = |e: &mut Engine, name: &'static str, args: Json| -> ToolOutput {
            let (t, s) = (std::sync::Arc::clone(&tools), session.clone());
            let handle = std::thread::spawn(move || specula_protocol::ToolHandler::call(&*t, &s, name, &args));
            let give_up = Instant::now() + Duration::from_secs(60);
            while !handle.is_finished() {
                if let Ok(req) = rx.recv_timeout(Duration::from_millis(2)) {
                    let by = e.swarm.agent_name(&req.session);
                    let key = e.swarm.key(&req.session);
                    let out = match req.command {
                        crate::tools::Command::Project(call) => e.project_call(call, Writer::new(&by, Some(&key)), &by),
                        _ => panic!("unexpected command"),
                    };
                    let _ = req.reply.send(out);
                }
                e.pump_workers(None);
                assert!(Instant::now() < give_up, "{name} timed out");
            }
            handle.join().unwrap()
        };

        // Outside same-size same-tick overwrite on disk before `project_read`: seen immediately with
        // ZERO engine-thread disk IO!
        let fixed_mtime = std::fs::symlink_metadata(&note_file).unwrap().modified().unwrap();
        let updated_disk = "---\nkind: brief\ntitle: BBBB\n---\nbody2\n";
        std::fs::write(&note_file, updated_disk).unwrap();
        std::fs::File::options().write(true).open(&note_file).unwrap().set_modified(fixed_mtime).unwrap();

        let read = run_tool(&mut e, "project_read", Json::parse(r#"{"path":"notes/plan.md"}"#).unwrap());
        assert!(!read.is_error, "{read:?}");
        assert!(format!("{read:?}").contains("BBBB"), "external edit must be imported off-thread: {read:?}");
        assert_eq!(engine_io.load(Ordering::Relaxed), 0, "project_read touched disk on engine thread");
        assert!(caller_io.load(Ordering::Relaxed) > 0, "project_read must refresh on caller thread");

        let write = run_tool(&mut e, "project_write", Json::parse(r#"{"path":"notes/plan.md","text":"---\nkind: brief\ntitle: CCCC\n---\nbody3\n"}"#).unwrap());
        assert!(!write.is_error, "{write:?}");
        let patch = run_tool(&mut e, "project_patch", Json::parse(r#"{"path":"notes/plan.md","ops":[{"find":"body3","replace":"body4"}]}"#).unwrap());
        assert!(!patch.is_error, "{patch:?}");
        let del = run_tool(&mut e, "project_delete", Json::parse(r#"{"path":"notes/plan.md"}"#).unwrap());
        assert!(!del.is_error, "{del:?}");
        assert_eq!(engine_io.load(Ordering::Relaxed), 0, "project_write/patch/delete touched disk on engine thread");

        // ModuleTexts & CommitFixes with off-thread RefreshPlan/execute: zero engine-thread disk IO!
        let lib_rs = mod_dir.join("src/lib.rs");
        let mod_mtime = std::fs::symlink_metadata(&lib_rs).unwrap().modified().unwrap();
        let old_src = std::fs::read_to_string(&lib_rs).unwrap();
        let new_src = format!("{old_src} ");
        std::fs::write(&lib_rs, &new_src).unwrap();
        std::fs::File::options().write(true).open(&lib_rs).unwrap().set_modified(mod_mtime).unwrap();

        let w = Writer::new("caller", Some("caller01"));
        let (ptx, prx) = channel();
        let _ = e.project_call(ProjectCall::RefreshPlan { paths: Vec::new(), module_dir: Some(mod_dir.clone()), reply: ptx }, w, "caller");
        let plan = prx.recv().unwrap();
        let done = std::thread::spawn(move || plan.execute()).join().unwrap();
        let (mtx, mrx) = channel();
        let _ = e.project_call(ProjectCall::ModuleTexts { dir: mod_dir.clone(), refresh: Some(done), reply: mtx }, w, "caller");
        let texts = mrx.recv().unwrap().expect("module texts");
        let entry = texts.iter().find(|t| t.path.ends_with("src/lib.rs")).expect("lib.rs");
        assert_eq!(&*entry.text, new_src.as_str(), "ModuleTexts imported off-thread refresh");

        let (ptx, prx) = channel();
        let _ = e.project_call(ProjectCall::RefreshPlan { paths: vec![entry.path.clone()], module_dir: None, reply: ptx }, w, "caller");
        let plan = prx.recv().unwrap();
        let done = std::thread::spawn(move || plan.execute()).join().unwrap();
        let (ftx, frx) = channel();
        let _ = e.project_call(ProjectCall::CommitFixes { files: vec![(entry.path.clone(), entry.version, entry.hash, format!("{new_src}\n"))], refresh: Some(done), reply: ftx }, w, "caller");
        let give_up = Instant::now() + Duration::from_secs(60);
        let committed = loop {
            if let Ok(c) = frx.try_recv() {
                break c;
            }
            e.pump_workers(None);
            assert!(Instant::now() < give_up, "CommitFixes timed out");
        };
        assert_eq!(committed.committed, vec![entry.path.clone()]);
        assert_eq!(engine_io.load(Ordering::Relaxed), 0, "ModuleTexts/CommitFixes touched disk on engine thread");
        drop(e);
        let _ = std::fs::remove_dir_all(&root);
    }
}
