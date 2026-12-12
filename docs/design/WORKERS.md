# Workers and step jobs: keeping the engine thread free

Status: built 2026-10-30 (the bounds lane). Code: `crates/specula/src/workers.rs` (the worker pool and
`Engine::offload`), `crates/specula/src/steps.rs` (`Engine::step_job`). Guard:
`crates/specula/tests/engine_thread_guard.rs`. Measured by the strict-budget harness
(`scripts/budget_check.py`).

## Why

One engine thread owns the world, the GPU and the journal. Agents' calls are served between the
window's presents (`schedule.rs`), and the tracing lane times every call against its class budget
(`engine.stall`, which also says how long the thread itself ran, `cpu_ms`: well under `ms`, it waited
rather than worked, and `lock_ms` says how much of that was for the model library's lock, which the
build workers share; 4 ms for reads and edits, 30 ms for renders, disk work, big batches; see
`trace_sink::Budgets`). A root-cause investigation (2026-10-29) found that the budgets were being
broken by the same mistake over and over (recurring bug class C):

| Instance | Measured | What held the engine thread |
|---|---|---|
| `lease_release {delete: true}` | 8.5 s for 20k files | deleting a scratch folder |
| `anim_check` with 256 copies of a clip | 1.2 s | every check in one call |
| `anim_filmstrip` | 322 ms | every tile rendered, read back and encoded in one call |
| `sight_frame` / `sight_orbit` / `sight_compare` at 2048² | 290 ms | the PNG encode |
| an explicit `world_save` at 20k entities | 310 ms | serialising and writing the world |
| `world_hash {verify: true}` | 150 ms | replaying the whole journal |
| project mirroring | per file | `fsync` of each written file |

The root causes:

1. The scheduler gates when a call *starts*; nothing bounds a call once it runs.
2. There was no standard way to move work off the thread: fourteen hand-rolled threads, each with
   its own answer path, slot counting and failure handling (or none).
3. A blocking operation looks like an ordinary function call, so nothing stops the next one.

## The rule

> Engine-thread code never touches the disk, encodes an image, deletes a folder or loops over
> unbounded work. It snapshots what it needs and hands the rest to a worker (`offload`), or splits
> work that needs the engine (the GPU, the world) into budgeted steps (`step_job`).

The guard test makes the rule mechanical (below); the strict-budget harness proves it at the
largest arguments every schema allows.

## `Engine::offload`: one-shot work off the thread

```rust
let job = Offload::agent(JobKind::CaptureEncode, owner, &session.id).lane(Lane::Any);
self.offload(job, move |cancel| encode_and_write(sheet, path), |engine, result| {
    // On the engine thread, once the work is done (or failed, or was cancelled).
    let _ = reply.send(answer_from(result));
})?;
```

- **work** (`FnOnce(&Cancel) -> R + Send`) runs on a worker thread. It may not touch the engine:
  it owns what it was given (pixels, a write plan, paths). It may poll `cancel.is_set()` in loops.
- **then** (`FnOnce(&mut Engine, Result<R, Failed>)`) runs on the engine thread when the result
  is back (`Engine::pump_workers`, once per loop pass in both loops). It must be cheap: it applies
  a result (stamps, the saved-world cache) and answers. It is timed like any engine-thread work
  (`engine_work_done`, zone `worker_then`).
- **The answer** goes through `jobs::Reply` (the only way to make an answer channel): `then`
  usually owns the reply and sends it; a job that needs no engine follow-up answers from the worker
  (`offload_answer`). Either way every deferred answer has one owner and one sender.

### Bounded slots

- Two worker threads (`WORKERS`), started on first use and named `specula-worker-N`. The
  reference machine (Intel iGPU laptop) has four cores: the engine thread, the window thread and
  the protocol's connection threads need the rest.
- Agent jobs: at most `MAX_AGENT_JOBS` (64: one per agent of a 64-agent swarm, each waiting for its
  answer) queued or running, at most `MAX_PER_OWNER` (4) per agent (by identity key, which a resume
  keeps), and at most `MAX_PENDING_BYTES` (1 GiB) of pixels held between them. Past any of these,
  `offload` refuses with `job_busy` (naming whose jobs fill the queue, `retry_after_s`), and the
  caller answers with it *before* doing any expensive engine-thread work (a capture checks
  `workers_room` before it renders).
- A playtest's own steps (call 0) never count against agents' slots: one playtest runs at a time and
  holds the clock while it waits (review of 998af3d: a flood of agents' calls failed a playtest).
- Engine jobs (writes the engine owes: project mirroring, the trash, world files, replay and perf
  files, drops) are never refused and never run inline: an inline 20,000-file delete is the stall
  this pool exists to prevent (review of 998af3d). Their sources are bounded instead: one world
  write, one project sync and one trash emptying at a time (the trash is one job however many
  folders are released), a replay or a perf capture at a time. Work runs inline only when no
  worker thread could be started.

### Lanes

Writes to the same place must not overlap. A job names a `Lane`: `Any` (encodes), or a serial lane
(`Lane::World` for world files, `Lane::Project` for project mirroring, `Lane::Trash` for deletes):
jobs of one serial lane run one at a time, in the order they were offloaded; other lanes and `Any`
jobs run beside them.

### Cancel, drop and failure

- **Session end**: `pump_workers` checks the live sessions about four times a second; an agent
  job whose session closed is cancelled. A queued one never starts (`then` gets
  `Err(Failed::Cancelled)`); a running one sees `cancel.is_set()` and may stop early.
- **Drop guard**: `then` owns its reply. If the engine shuts down with jobs pending, they are
  drained first (`Engine::workers_drain`, up to 10 s: writes the engine owes complete); anything
  still pending is dropped, and dropping a reply answers its caller "shutting down" (the reply
  channel closes). A pending job is never silently lost.
- **Panics**: the work runs under `catch_unwind`; a panic becomes `Err(Failed::Panicked(message))`
  and `then` answers `worker_failed`. The worker thread survives.
- **No thread**: if the pool can't start a thread, work runs inline (it still completes).

### What the trace sees

Each job carries its call's trace context (`trace::Ctx`): the worker enters it, so events the work
raises follow the call (`trace_call`), and `then` is timed against the call's class.

## `Engine::step_job`: work that needs the engine, in slices

Some work can't leave the thread: it renders on the GPU, reads the world or the journal. It runs as
a `StepJob`:

```rust
trait StepJob {
    fn kind(&self) -> JobKind;
    /// One slice: at most about a millisecond or one GPU render and readback.
    fn step(&mut self, engine: &mut Engine, reply: &Reply) -> Step; // More, Done(answer), Handed
}
```

- Started by `Engine::step_job(start, job)`: its first slices run at once, for up to 2 ms, so a
  small job answers in its call and is never refused; one that must queue is refused (`job_busy`)
  past `MAX_STEP_JOBS` (64) agents' jobs or `MAX_STEPS_PER_OWNER` (4) per agent. A playtest's
  steps always queue. Journal replays (`world_hash {verify}`) also take one of `MAX_REPLAYS` (2)
  slots (each holds a copy of the journal's base world); the rest wait their turn cheaply, and
  replay towards the journal as it was at their call.
- Pumped once per loop pass (`pump_steps`), round-robin over jobs, within a credit like the
  studio's: earned at a share of wall time (`WINDOW_SHARE` 0.25 with a window, `HEADLESS_SHARE`
  0.8 headless), spent by each step's measured time. In debt nothing runs, so a slow step on a
  busy iGPU is followed by frames without step work.
- A step returns `Step::Done(answer)`, `Step::More`, `Step::Wait` (nothing to do until a worker's job
  returns: the job goes to the back, the jobs behind it get their slices, and the pass ends once every
  queued job has waited; the filmstrips' motion checks, and a render still on the GPU), or
  `Step::Handed` (it offloaded its finish,
  an encode, with a clone of the reply).
- **A job with a render on the GPU** (`perf_light`, `timeline_preview`) says so
  (`StepJob::on_gpu`) and answers `Step::Wait` while the render is in flight, never `Step::More`
  (which asked to be stepped again at once and spun on the fence for the whole credit). With a
  window, a pass is once a frame, which landed one render a frame (light review 4: a report took
  3.7 times as long at 20 frames a second); so while any queued job has a render on the GPU the
  window's serve wait also *pulses* (`Schedule::serve_with`): it runs `pump_steps` about every
  millisecond, between calls, in whole-millisecond waits (no busy wait), and not at all when no
  job has a render on the GPU (or has just landed one and has more to do). A pulse starts only
  when what a landing costs (the last landing's cost, kept apart from a look's and not forgotten
  with time) fits before the frame's deadline, and none runs before a landing of the queued jobs
  has been timed by the frame's own pump. When the window pulsed, the frame's own pump leaves
  those jobs alone (`Schedule::frame_pump`): a render that lands after the window's last pulse is
  landed at the next window's start, not in the frame's time. The credit is the same: a pulse
  earns what the time since the last pump earns. Headless, the loop already goes round at once
  while a step job is queued.
- Past its caller's deadline a job answers `timed_out`; when its session closes it is dropped
  (answered `session_closed`).

This generalises what the studio's renders and `vfx_preview` already did (a frame per step within
a render credit). The studio keeps its own queue (its renders answer the studio's caller-thread
waits, not a tool reply), and `vfx_preview`'s sheet encode now goes to the pool instead of its own
thread.

## What moved (C1-C7)

| | Before | Now |
|---|---|---|
| C1 `lease_release {delete}` | `remove_tree_inside` on the engine thread | the folder is **renamed** in place to `.<name>.trash.<pid>.<n>` (one rename in the same folder, never through a link; a shared trash folder made renames wait behind the delete), then the whole trash is emptied by one coalesced job on `Lane::Trash` through `disk::remove_tree_inside` and accounted in `disk::book`; leftovers from a crash are swept at start |
| C2 `anim_check` | every check in one call | a step job: one subject (clip, state or transition) per step; duplicate clips are refused by the schema (`uniqueItems`) |
| C3 `anim_filmstrip` | every tile, readback and the encode in one call | a step job: a row's poses and checks per step, one tile render per step, the sheet's encode and writes offloaded |
| C4 `sight_frame`, `sight_orbit`, `sight_compare` | PNG encode, base64 and file writes inline | render and readback stay (they wait on the GPU, see below); encode, base64 and the PNG and packet writes are offloaded; the answer is sent from the worker |
| C5 explicit `world_save` | `persist::save_for_agent` inline (and a blocking wait for an autosave in flight) | the engine plans (takes the changed subtrees, as the autosave always did), the write runs on `Lane::World`, `then` updates the saved-world cache and answers; an autosave in flight is waited for by queueing behind it on the same lane, never by blocking |
| C6 `world_hash {verify}` | a full journal replay inline | a step job like the trace's replay spot-check: the replay a few entries per step, then the replayed world hashed in steps |
| C7 project mirroring | `write_entry` (temporary file, `fsync`, rename, read-back) on the engine thread | the sync is planned on the engine thread (`Disk::sync_plan`: which paths, which texts), written on `Lane::Project` (`SyncPlan::execute`, which stamps each file as it writes it, so the watcher never mistakes the engine's write for an outside edit), and applied when it returns (`Disk::sync_apply`: pending writes, held files, races imported, hot reload); `project_write` and `project_patch` answer once their file is on disk, as before |

### Ordering: project calls wait for a sync or a mount in progress

When syncs ran on the engine thread, the engine's view of the disk (stamps, pending writes, held files) only
changed between whole syncs. To keep that, the project calls that read or write the disk (`Snapshot`, `Commit`,
`ModuleTexts`, `CommitFixes`) are held in order while a sync writes (`project_deferred`) and run when it ends;
edits the watcher found wait in its channel the same way, and so does a `project_mount`. Otherwise a commit's `refresh` could read a file the worker had just renamed into place but
not yet stamped, and import the engine's own older text as an outside edit.

A mount (`project_mount`, and the start's) lists and reads its folders on a worker on `Lane::Project`
(`project_engine::mount_work`, given the folders and the store's limits only) and is taken in when it is back
(`Disk::take_begin`, then `take_some` once a pass, at most `LANDING_SLICE` files looked at in a pass, then `take_end` and one `disk` entry through the write policy: a start of 19,990 recipes held the engine thread 126 ms in one piece; the store cannot change between two passes (the table below), and claims taken between two passes begin the take again, twice at most; after that the take goes on, a slice a pass, and the import's own checks decide). While it runs, every agent's call that
reads or writes the store is held in arrival order (`Engine::store_hold`, `waits_for_store`: the project calls, the
taste tools, the model calls, the timeline tools, `task_post` with a rail, `world_undo`, `review_decide`) and handled once it has landed
(`pump_store_held`), so no answer depends on when the worker ran; a held call is answered as any call is: within
its deadline, or, when the deadline passes while the mount still reads, unapplied with
`{"error": "mount_landing", "retry": true, "job": ID}` (an early call's deadline starts when the loop starts, so
this happens only to a mount that lands more than 25 s after it).

**What a mount holds** (review 6 of the catalogue lane; `project_engine::store_use` names every command with no
catch-all, and `tests/mount_hold_guard.rs` counts, file by file, the call sites of the store's accessors in the
engine's code, `world_undo` included, with each file's class: a new site fails until it is classified, and so does
a new use of the store's field in `world.rs`. The guard counts text and does not follow calls: a new function in a
listed file that reaches the store through an existing reader there, called from a command `store_use` does not
hold, raises no count, and is caught only by reading the table below):

| Path | Class |
|---|---|
| Project calls that read the store (`waits_for_mount`: list, read, commit, fixes, of-kind, catalogue, commit-files), the taste tools, `model_build` / `model_export` / `model_reload`, the timeline tools, `task_post` with a rail, `world_undo`, `review_decide` | held in order until it lands (`store_held`) |
| The same project calls made on the engine thread (`sprite_bake`'s commit, through `project_call`) | held until it lands (`project_deferred`) |
| Tools that need the store from their caller's thread (`logic_build`'s fixes, the memory and l10n tools, `model_export`'s commit, the catalogue) | send project calls, held as above |
| The engine thread's own writes (`project_put`, `project_put_all`, `project_remove`: the taste tools' applies) | refused `mount_landing`, retryable |
| A hosted game's timeline requests (`Game::timeline_requests`) | kept in order, served when it lands; the world ticks meanwhile, so only a game that holds its run from the request (as Sepulcra's intro does) sees the ticks it would see had the mount taken no time; one that does not sees its cutscene begin later |
| `world_load`, `save_read` | the store is handed to the next world; a mount spanning it reads the disk again |
| The disk sync, the watcher's edits | wait: no sync starts, the watcher's events stay in its channel |
| The landing itself, the write policy, the journal (undo and replay of file entries), the world's accessors | the store's own machinery |
| A replay (`world_hash` verify, desync), a test world | not the live store |
| `disk_pump`'s store size | a figure for the disk budget; reaches no answer |
| Every other command (world edits, sight, physics, claims, ...) | touches no project file |
 `model_build` reads its recipe from the disk, not the store, and is held all the same: an agent's
`project_write` then `model_build` must build what the write wrote. A write the engine makes for itself while a
mount reads is refused `mount_landing` (retryable), never answered from a store that is not yet the project's. No
sync starts and the watcher's edits wait; a second mount is refused `job_busy` naming the owner, and the owner
alone cancels it; at shutdown a mount in progress is stopped and answered `shutting_down`. A world replaced
meanwhile is never given the read: the disk is read again after the replacing world's files are written.

Autosaves and explicit saves share `Lane::World`; an explicit save asked for while one is writing waits in a
short queue (4), and `world_load` writes the waiting saves first.

### The start mount lands before tick 1

Status: written 2026-12-10; three reviews (`C:/lv/lanes/rev-elemtx/1`, `2`, `3`); rewritten on the
start gate on 2026-12-11; a queue at the gate was added and taken out again the same day (review 3,
finding 1; the lead's decision); review 3's named fixes made by a finisher; a short re-check
(`C:/lv/lanes/rev-elemtx/4`): build after its named fixes, made by a finisher and read from the
diff by the lead; nothing built. Line numbers are of `9cf71d0d`, whose sources this branch
carries unchanged (files under `crates/specula/src/` unless named).

The two texts before this one let calls in while the start's read ran and held the ones that
mattered, by lists that grew each round and still left orders to a worker's timing (second review,
findings 1 to 3); none of that is kept.

**The fault.** Elementa follows the project's `elements.json` from the store (`elementa.rs`
1242-1284, `follow_file`, first in every tick: 1559), and only the start's mount brings that file
into the store (the root mount maps it: `project.rs` 716-721; begun in `run_with`, `lib.rs` 837,
`project_engine.rs` 1568-1585). The mount reads the disk on a worker and is taken in on the engine
thread, a slice a pass (`project_engine.rs` 1178-1226, 1248-1303), while the clock runs (`lib.rs`
3030, 3260). So the tick at which Elementa first sees the file is a worker's timing: a fire lit at
tick 0 burns under the built-in materials until the file lands, then Elementa starts again from
the world (`elementa.restarted`, 1261-1268). The write policy's fire rule judges a write by the
config Elementa last shared (`swarm.fire`, `write_policy.rs` 510-513; `elementa.rs` 2803-2808),
the built-in one before the first tick (1232-1237): which of the two judges a write is the
worker's timing too. A hosted game's timelines have the same fault (`timeline.rs` 901-913).
*(A correction made with build row 1, not re-reviewed:* until that row the root mount's own
places were its game file and notes only, and the root mount is never walked (`project.rs`
`own_places`, `scan_within`), so the file reached the store only by a tool's write
(`project_engine.rs` `ProjectCall::Commit`, about line 603) or the watcher's import
(`project_pump`'s `project_import`, about line 1968); row 1 adds `elements.json` to the root
mount's own places, and the test *the start's mount brings a project's `elements.json` into the
store* holds it.)

**The decision.** The owner's rule (AGENTS.md, "The gate": "No result may depend on when a worker
thread runs. The engine thread has the result or does the work itself"). Recording the tick at
which the file landed, the alternative slice 9's builder offered, makes the difference visible
and does not remove it. So: **the start gate stays closed until the start mount's release, and
the simulation clock is held until then.** No call reaches the engine before the release: no
write, claim, save, camera, query, step or module load, from an agent, the script or `--run`'s
loader. The loop runs meanwhile (frames, the window, the workers' pumps, the hosted game's frames)
and ticks nothing. At the release, in one list with no tick between, the files are in the store,
Elementa follows them, the game's deferred load is finished, its kept timelines are served, and
then the gate opens and wakes every waiting call, as it does today when it opens (section 8). A
start mount that fails fails the gate.

#### 1. The gate today, and where it opens now

- **Today.** `run_with` makes the gate closed (`lib.rs` 860) and gives it to the tool handler
  (892), to `--run`'s loader (872) and to `--script`'s run (917). `Tools::call` waits there
  first, on its connection's thread, before the input monitor's gate and before anything is sent
  to the engine (`tools.rs` 680; `await_start`, 504-517); the loader and the script wait there
  before their first call (`run_modules.rs` 101, `script_run.rs` 990). Each waits at most 120 s
  (`START_WAIT`: `startgate.rs` 31, `run_modules.rs` 45, `script_run.rs` 48). `starting.done()`
  opens it as the loop begins (`lib.rs` 1028) and wakes every waiter at once (`notify_all` in
  `settle`, `startgate.rs` 66-74); `Starting` dropped any other way fails it (131-136), and drops
  before `server` (`lib.rs` 905-911), whose drop joins the waiting connection threads. The wait at
  958-966 is a test hook (`SPECULA_TEST_FAIL_START`, for `tests/start_fail.rs`).
- **Now.** `starting.done()` at 1028 goes. The engine keeps the gate (`start_gate:
  Option<Arc<StartGate>>`, set at 860; `None` for an engine a test makes without one), and the
  release opens it (section 2, step 6). `StartGate` keeps its `notify_all`, and `StartGate::wait`
  and `Tools::await_start` keep their signatures; `startgate.rs` gains only the failed mount
  (section 4). `starting` stays a local where it is declared, named `_starting` (build row 1).
  When the loop returns, the gate is failed if it is still closed (section 4, "The end of the loop").
- **Nothing in a start needs a call served before the mount lands.** The instance file and the
  project list are written before the gate (`lib.rs` 923-955), so `specula list` lists the engine
  while it reads (`launch_instances.rs` 223-228) and `specula open` and `new` return
  (`launch_run.rs` 660-668). `specula stop` and the start screen's hand-over are files a thread of
  the engine's own looks for (`launch_engine.rs` 263-296). `initialize` and `tools/list` are the
  server's, not `Tools::call`'s; their orientation says the store is mounting (`project_engine.rs`
  1584; `launch_run.rs` 367-372). A readiness check needs only the listener
  (`scripts/specula_mcp.py` 63-67 and 298; `tools/examen/src/native.rs` 265-275), and its first
  call waits at the gate. Every client waits longer than the gate's 120 s (the scripts 180 s,
  `specula_mcp.py` 202; `specula call` 300 s, `launch_run.rs` 30; the live checks 300 s,
  `native.rs` 79), so a read past 120 s is answered `engine_starting` before any client gives up.
- **The orientation's note depends on when a session opened** (accepted; review 3, finding 13).
  `initialize`'s instructions tell a session the orientation as it is (`tools.rs` 728-730,
  `orient.tell`), which during the read says the store is mounting; that session's first answer
  after the release then carries the note that the orientation moved (`orient.annotate`, 698). A
  session opened after a short read was told the mounted store and gets no note. The note is
  words about where things are, inside the answer's ceiling: no world result, no tool's own answer
  and no journal entry depends on it.

#### 2. The hold and the release

- **The hold** is a field of the engine, never the clock's `paused` (which `time_control`, the
  game, playtests, scripts, the input monitor and `--paused` move: `lib.rs` 2115-2125, 999,
  1014-1016): `start_hold: Option<StartHold>`, `Reading { since, landed }` or `Failed { since,
  error }`. Neither touches the other, so an engine started `--paused` is still paused after it.
- **Set** in `project_mount_start` (`project_engine.rs` 1568), before `project_mount_begin`
  (1582), as `Reading { since: now, landed: false }`; should the begin return `None` (a busy slot,
  1121, never at the start), `Failed` with that reason (second review, finding 12).
- **The clock**: one check in `advance_clock_ticks` (`lib.rs` 1862), after the navigation block
  (1870-1881, so a `--world`'s navmeshes go on building) and before `clock.advance` (1882): while
  `start_hold` is `Some`, it returns, leaving `last_advance` to the release (step 2). Every tick
  passes there (`advance_clock`, its only caller, 1858; `finish_tick` at 1955, elsewhere only in a
  unit test of the clock, `game.rs` 943).
- **The landing only marks itself landed.** For the start's ask, `project_mount_land`
  (1307-1355) imports the files (1324-1331), answers the start's job (1351-1352) and sets `landed:
  true`, leaving `project_mount_after` (1354) to the release; each failing arm ends in it as
  today, which sets `Failed` (section 4). With no worker thread (`workers.rs` 474-479) the landing
  happens inside the begin at `lib.rs` 837, before the game's clock (840) and `engine.game` (1006)
  exist, and nothing of the release runs there.
- **The release runs from one pass function**, `Engine::start_pass(&mut self) -> bool`, called in
  each loop's pass just before its `advance_clock` (window 3030, headless 3260), in the inline case
  and the worker case alike. It reads whether the hold is `Some` (`Reading` or `Failed`), runs
  `start_release_pump`, and returns what it read before the pump: `true` holds the window's input
  for the rest of the pass (section 3), so the pass that releases still holds it (review 3, finding
  5), and so does every pass after a failed read (re-check 4, finding 8). The test helper
  `project_mount_landed_now` (1589) calls `start_pass` last. That both loops call it, and where, is
  held by a source-order guard (section 7). The pump releases when `start_hold` is
  `Reading { landed: true, .. }` and no hosted game's `Load` is still reading (row 3). Its list runs
  on the engine thread with no tick between its steps, because ticks run only in `advance_clock`
  and none of the steps calls it:
  1. *(Done at the landing.)* The import: `take_end`, `project_import_as`, and a clean world's
     `saved_revision` and `saved_seq` brought up to it (`project_engine.rs` 1324-1331).
  2. The hold ends: `start_hold = None`, `last_advance = now`, and the trace `clock.released
     {held_ms}`.
  3. Elementa follows the file once. `Host::follow_now(world, hz)` calls `follow_file`
     (`elementa.rs` 1242) at the game's hz (its clock exists by now), then `elementa_share_config`
     (2803). From here `swarm.fire` is the file's config. Tick 1's `follow_file` finds the file
     already seen (1244) and starts nothing again.
  4. The hosted game's deferred `Load`, if one was kept, is finished: `finish_load`
     (`save_tools.rs` 1005), its answer sent to the game (`deliver`, 1176), and
     `serve_game_requests` (1274). Its `restore` (`elementa.rs` 1981, 2010) reads the landed file,
     after step 3.
  5. `project_mount_after` (`project_engine.rs` 1381-1394) runs: the orientation, the engine's
     own deferred project calls, a sync asked for meanwhile, and the hosted game's kept timeline
     requests (1389-1393). It comes after the load, so that a cutscene starts on the world the
     game loaded.
  6. The gate opens (`StartGate::open`), which wakes every waiting call.

  The calls let through are taken by the next `serve_frame` (window) or `recv` (headless); the
  advance in the release's pass finds next to no time elapsed (step 2). Each is applied against
  the landed store and the file's config, at a tick wall-clock time sets on a running clock, as
  for any call.

#### 3. Every path into the engine that does not pass the gate

| Path | Writes before the release? | Why no result depends on the read's timing |
|---|---|---|
| The hosted game's `start` (`start_game`, `lib.rs` 1012; `Exempt::GameStart`) | yes, once | It runs before the loop, before any call, in every run. It is judged by nothing. |
| The hosted game's frames (`Exempt::Game`, `sim_writes.rs` 59-80) | yes | Exempt from claims and the fire rule. A game reads its assets from the disk (`mount_hold_guard.rs`, `game.rs` row). Frames come at wall-clock time before the release as after it, as between any two ticks today. With the window's input held (below), a frame acts on no press. |
| The hosted game's requests | `Load`: no. Timelines: no. `Save`, `List`, `Delete`: files only | `Load` is deferred to the release (step 4; `poll_saves` leaves a `Dest::Game` load unfinished while the hold is `Some`). Timeline requests are kept while `Reading` and served by the release (step 5; `timeline.rs` 914-935). Save, list and delete (`save_tools.rs` 1301, 1303 and 1304, in `poll_saves`' loop over the game's requests, 1298-1322) read or write the world's save files, and the landing changes nothing a world file holds (a clean world stays clean: `project_engine.rs` 1327-1331). |
| The window's input: the editor's edits (`editor_pump`, `editor_engine.rs` 1687-1722, on the engine thread; its draw tools on a thread of their own, 1562-1625, which reach `terrain_tools::call` at 1605; neither passes the gate), text typing, the review and gallery screens, modules' and live Lex's window input, the game's presses | would | **The lead's decision of 2026-12-11.** Otherwise a person's edit would be judged by the built-in config during the read, and land before or after an agent's waiting write as the read's length decides. **In every pass whose `start_pass` returned `true`, the frame clears the window's input after the start screen has read it** (`game_frame`, `lib.rs` 2163-2174: the security toast and the start screen read first, so a start screen works and hands a project over during its own read), feeds the modules idle input and gates the game's pads as under a screen; the game is not told of a modal change. That includes the release's own pass: there `game_frame` and `editor_pump` (3034-3036) run after the release, while the waiting calls are taken only at the next pass's `serve_frame` (2990). Running the release before `serve_frame` instead was not chosen: the woken threads send after the gate opens, so the `serve_frame` right after it would find most of them not yet sent, and a press would still act first. So no press made during the read acts, whatever its length. A press made after the release is not ordered against the calls that waited: it can act before one whose woken thread has not yet sent (`startgate.rs` 73), as section 8 says. The title says why nothing moves (row 3). **Once `Failed`, the input stays cleared** (the lead's decision, re-check 4, finding 8): the editor's commands (`handle_traced`, `editor_engine.rs` 1712-1721) and draw tools (1605) pass no gate, so a window that stays only to say why the start failed takes no press into the world, exactly as during the read (the start screen first, then the clearing). |
| The watcher (outside edits) | would import a `disk` entry | `project_pump` (`project_engine.rs` 1955-1972) takes nothing while `start_hold` is `Some`; once `Failed`, the store holds nothing of the folders to compare an edit with. An edit made during the read is imported after the release: in `run_windowed`, `project_pump` runs before `start_pass` (`serve_frame` 3141, `project_pump` 3162, `start_pass` 3182), so queued outside edits import on the next pass after `serve_frame`; in `run_headless`, `project_pump` runs after `start_pass` in the release pass itself (`recv_timeout` 3400, `start_pass` 3415, `project_pump` 3430), before the next pass's `recv_timeout`. Either way, its order against an agent's waiting write is not kept (section 8). |
| Workers' continuations | the start's landing (`disk`, exempt: it is the landing itself); the asset library's scan (`asset_scan.rs` 51-71), which can write `Exempt::AnimReload` (`lib.rs` 2565-2567) | **No scan begins while the hold is there, `Reading` or `Failed`** (`poll_assets_async` returns after the upkeep), as the watcher holds: a failed start's world never ticks and nothing should write into it (the lead's decision, 2026-12-11, not re-reviewed; this text said "while `Reading`"). An anim set changed during the read is seen by the first scan after the release (second review, finding 11). Model builds that land (`pump_builds`) refresh draw state (`refresh_model_handles`, `world.rs` 2639) and journal nothing. The effects' warm-up parses and writes nothing. The save reader serves the game's `Load` (above). |
| `--run`'s loader, the script | no | Each waits at the gate before its first call. |
| The gallery worker (`taste.connect`, `lib.rs` 862) | no | It sends only the renders a taste call asked for. |
| `Engine::handle` called directly | tests only | In production, `handle` is reached through `handle_traced` (`trace_engine.rs` 284-296), from the loops' channel and the editor. A test that begins a start mount and calls `handle` before the landing meets the store hold as today, and no tick. |
| Autosave (`autosave_if_due`) | world files | It writes the world as it is, on its own wall-clock interval, and the landing changes nothing a world file holds. |

The other pumps have nothing to do before the release: claims, captures, playtests, studio
renders and step jobs come only from calls.

#### 4. A start mount that fails

- **What can fail.** A missing folder or an unreadable file lands as empty or as held
  (`project.rs` 1001-1003, 1253-1267). The start's job ends without landing when its worker panics
  (`project_engine.rs` 1187-1192), the read refuses (1196-1201), it is stopped (1203-1208, only at
  shutdown), or the slot no longer holds it (1181-1184, 1251-1255, only after a stop); the start's
  read is `Offload::engine`, never refused (`workers.rs` 192-193, 470-472).
- **`Failed` is set in two places, never after `start_end`** (re-check 4, finding 5): in
  `project_mount_start` when the begin returns `None` (section 2), and while the loop runs in
  `project_mount_after`, when the hold is `Reading { landed: false, .. }` and the slot is free. The
  `error` is the job's answer, which today goes to a dropped receiver (`_nobody`, 1580): the start
  keeps it (`start_answer`, read with `try_recv`); where no answer was left, "the start's mount
  ended without an answer". After the loop the hold is gone (below), so the drain sets nothing.
- **The release pump tells it, once**, from the same one place:
  - **The gate.** `StartGate::fail_mount(error)`: every waiting and later call is refused
    `start_mount_failed` with the error, `retry: false`, and "the project's folders could not be
    read at the start, so its simulation does not run: restart the engine". `Refused` gains
    `MountFailed(String)` and loses `Copy`; `refusal` (`startgate.rs` 139) answers it. An open
    gate is never failed (`settle`, 66-74), and a failed one is never opened.
  - **The script**: `script_run.rs` 990 maps the gate's refusals (`engine_starting`,
    `start_mount_failed`) where it now says `no_engine`, then writes its answer and asks for the
    stop as after every run (1403-1409). **`--run`'s loader** reports each module not loaded, with
    the reason (`run_modules.rs` 101, into `run_reports`).
  - **The hosted game**: the words go into `run_reports`, which `game_sees` hands to `Game::told`
    (`lib.rs` 2152-2158; the shell's problems line and toast, `shell.rs` 1340-1343). A game `Load`,
    kept or later, is answered `start_mount_failed` (`deliver`, `Dest::Game`).
  - **The trace**: `clock.held_failed` (Error), with the error and `held_ms`.
- **What the engine then does.** The hold stays `Failed`; nothing ticks and no call is let in.
  Headless with no script, it ends: the loop's condition (`lib.rs` 3209) also reads `start_stop`,
  which the pump sets, **never with a script** (re-check 4, finding 4): the script's thread, never
  joined (`script_run.rs` 1401-1409), asks for the stop after its answer, and `main` ends in
  `process::exit(1)` (`main.rs` 9-12), so a stop set by the pump could lose the answer. With a
  window it stays open, so that a person can read why; its input stays cleared (section 3), and
  it ends when closed or stopped. A start screen still hands a project over to a new process.
- **The end of the loop** (review 3, finding 3). Right after the loop returns (`lib.rs` 1029-1032),
  before `frame_stall_named` (1034) and `shutdown_workers` (1047), `run_with` calls
  `engine.start_end() -> Option<String>`: it takes the hold (`start_hold.take()`), returns its
  error if it was `Failed`, and fails the gate if it is still closed, so that waiting calls are
  told at once (`engine_start_failed`, "it is stopping") and the server's drop does not wait out
  their 120 s. A stop during the read (Ctrl+C, `specula stop`, the window closed, the start screen
  handing over) returns the loop `Ok` with the hold `Reading`, so `start_end` gives `None`. Then
  `shutdown_workers` stops the mount (`project_mount_stop`, `project_engine.rs` 1137-1146: the
  slot taken, the job answered `shutting_down`); a worker back within the drain (`workers_drain`,
  `workers.rs` 619-627, runs `pump_workers`) finds the slot empty (1181-1183) and calls
  `project_mount_after`, which finds no hold and sets nothing. The run exits 0 either way, and a
  start screen that handed over starts the project.
- **The exit** (review 3, finding 14). The loop returns `Ok` after a failed start mount, so no
  crash report is written (`lib.rs` 1035-1041) and a start screen's chosen project is still
  started (`respawn`, 1100-1104). The end of `run_with` (1100-1109) becomes `run_end`, a pure
  function, which gives `Err` with every message that applies, in this order, joined by "; ":
  (1) the loop's error, when `result` is `Err` (no respawn then, as today); (2) "the project's
  folders could not be read at the start, so its simulation did not run: {error}"; (3) "the
  chosen project was not started: {error}", when the respawn fails (its `?` at 1102 goes, so it
  no longer returns before the rest); (4) the `--strict-budget` error (1105-1108), as worded
  today, only when `result` is `Ok` (1106), as today. The respawn, a side effect, stays in
  `run_with` (on `Ok`, 1100) and its outcome is passed in (re-check 4, finding 6). The callers of
  `run_with` (`run`, `lib.rs` 518-520; `run_game`, 523-525), unchanged:

  | Caller | On `Err` |
  |---|---|
  | `specula` (`main.rs` 9-14): served, `--headless`, the start screen, `--script` | "specula: {error}" on standard error, exit 1 |
  | a hosted game's `main` (`sepulcra-app` `main.rs` 9-14 through its `lib.rs` 46-52; `examples/model_stress.rs` 150-155) | "{name}: {error}", exit 1 |
  | `specula run` and `check` read the script's answer, not the exit code (`launch_run.rs` 1104, 1287-1321, 1037-1056); `open` and `new` return once the engine is listed (660-668) | the answer's `start_mount_failed`; a first call refused so |
- **Not ended by time:** a release on a timer would make tick 1's store depend on the disk, the
  fault itself. The read is bounded by the store's limits (20,000 entries, `project.rs` 67, 69; the
  landing in at most three times found/`LANDING_SLICE` passes plus two, `project_engine.rs` 196,
  1275-1300), and begins again only when the world is replaced (`project_mount_again`, 1230-1238),
  which nothing does before the release. A caller's wait is bounded by the gate's 120 s.
- **A person at the window.** The title begins "Reading the project's files" while `Reading`, and
  "The project's files could not be read at the start: {error}; restart the engine" once
  `Failed`: a function of the hold beside `security_title` (`inputguard_engine.rs` 350), first in
  the title as that one is (`lib.rs` 3037-3052). No count of files: nothing counts them meanwhile.

#### 5. Every way an engine starts

Every engine `run_with` starts has a start mount: the assets root always (`project_engine.rs`
1571), and a project's root beside it. So every start holds (Q1).

| How it starts | What the read holds back |
|---|---|
| `--project DIR`, with a window or `--headless`; `--run`, `--run-as-is` | Every call. `--run`'s builds begin after the release, so its loads come at ticks its builds' times set, as today on a served engine. |
| `--script FILE`: `specula run FOLDER --ticks N` (`launch_run.rs` 1186) and `specula check`, which plays each run its checks file lists through the same `run_in` (`launch_run.rs` 964-1034, 1104) | The run's builds, status calls and plays all come after the release. Its clock is paused as well (`lib.rs` 999), so the run's tick 0 is the game's tick 0. |
| A hosted game (`sepulcra-app`: no project unless its working directory holds a project's marker, `lib.rs` 624-627 and `launch_engine.rs` 163-168, `of_working_directory`; else the assets only) | Every call. Its start (1012) and its frames run during the read. Its intro's timeline request is kept and served by the release, and a `Load` is deferred to it. |
| The start screen (the working folder as assets, `lib.rs` 686) | Calls only. The screen itself takes input during the read. |
| `--world NAME` | The world is loaded before the read begins (779-816, before 837), so the read never begins again for it. Its navmeshes hold the clock too (1870-1881). |

There is no flag that restores a save at the start.

#### 6. Mounts that are not the start's

An agent's `project_mount` mounts one module while the world is live and holds no clock (it would
stop every other agent's run); its calls are held by the store as today (`store_use`,
`store_hold`, `pump_store_held`), which the start's read never meets. **Elementa is safe:** a
module mount's files are `modules/<crate>/...` (`project_tools.rs` 762, `project.rs` 709-714), and
a landing displaces only the project's own kinds (`project.rs` 552, `is_own` 325), of which
`elements.json` is not one. **Timelines are not, today** (Q4): a hosted game's requests are kept
while *any* mount is busy (`timeline.rs` 927, 933), so a cutscene asked for during a module mount
begins at a tick the worker sets; row 2 keeps them only while the start's hold is `Reading`. An
outside edit of `elements.json` is imported by the watcher at the tick it is taken
(`project_engine.rs` 1637), an input recorded with its tick, which this text does not change.

#### 7. The guards' rows

- `tests/mount_hold_guard.rs` 57-74 has no row for `elementa.rs`'s four `.files()` sites, so
  `every_path_to_the_store_is_classified` fails on this branch today (second review, finding 4).
  It counts call sites and reads no class, so a class's words name each path for the reader.
  `elementa.rs` gets a new class `AfterStart(&str)`: "read only after the start's files are in the
  store". The row is `Place { file: "elementa.rs", counts: &[(".files()", 4)], class:
  AfterStart("follow_file (2: 1243, 1247): inside a tick, and from the release's step 3, after
  the import; restore (1: 2010): from finish_load, which an agent's save_read reaches only after
  the release (it waits at the gate) and a hosted game's Load from the release (step 4) or after
  it; info_json (1: 2056): elementa_info is a call, which waits at the gate and is held by
  store_use for later mounts; no module mount writes or displaces elements.json") }`. Until build
  row 3, the `restore` clause says instead: "a hosted game's Load is finished by poll_saves when
  its read returns". A fifth site fails the count. A new caller of the three functions raises no
  count (the guard follows no call), which is why the reason names every path.
- `timeline.rs`, `Kept`, with its reason changed to: "timeline_load: an agent's timeline tools
  are calls and are held by store_use; a hosted game's requests made while the start reads are
  kept and served by the release, before tick 1".
- `tests/wholesale_guard.rs` holds every `Engine` field to one answer (review 3, finding 10). Four
  rows, each `NoIds`: `start_hold` ("the start's hold: a time, a flag and an error"),
  `start_gate` ("the start gate, opened or failed once"), `start_answer` ("the start mount's
  answer, read once"), `start_stop` ("a flag: a headless engine whose start mount failed ends").
  The seam carries `start_hold`'s row, 1-A the other three (none missing, none twice: 230-237).
- **A source-order guard, `tests/start_pass_guard.rs`** (review 3, finding 12; review 2, finding
  6). The pass function lets a test hold what `start_pass` does; the loops' bodies are inline, and
  only a reading of the source shows they call it. The guard reads `src/lib.rs`: in `fn
  run_windowed` and `fn run_headless`, `self.start_pass()` occurs once, before
  `self.advance_clock()`; in `run_windowed` its value is given to `game_frame`; in `fn
  game_frame`, `self.hold_window_input(` comes after `self.launch_frame(` and before
  `self.review_frame(`.

#### 8. What a caller sees, and what is not ordered

- **A call sent before the release** waits at the gate, with no deadline running, and is answered
  after the release; past 120 s, `engine_starting` (`retry: true`) with nothing applied; after a
  failed read, `start_mount_failed`. No call is answered during the hold.
- **What this text guarantees, and all it needs to:** on a paused or scripted clock, for a given
  order of calls reaching the engine, the engine's answers and the world do not depend on the
  read's length; on a running clock a released call meets the tick the wall clock gives, as any
  call does (section 2; re-check 4, finding 3). No call is answered against a store without the
  project's files, nothing is judged by the built-in elements config when the project has its own,
  and tick 1 runs from the landed state.
- **Why the gate is not made a queue** (the lead's decision of 2026-12-11, which reverses the
  lead's own decision of an hour before). A queue that hands on at a route's entry orders only a
  call's first message; to order whole calls, the waiting calls would have to be drained one whole
  call at a time, with a named list of routes excepted for their unbounded work, a third list that
  would grow as the two before it did (review 3, finding 1). And the order in which calls from
  different connections reach the engine has never been the engine's to guarantee: it is the
  order of the engine's input, not a result in the sense of "No result may depend on when a worker
  thread runs". Agents order their work through claims, versions and the journal, never by arrival
  time. With the queue went review 3's findings 1, 2, 6, 7, 8 and 9.
- **What is not ordered, as today**, with the read's length in place of the start's:
  - Calls of different connections waiting at the gate are woken together (`notify_all`,
    `startgate.rs` 73) and reach the engine's channel in the order the operating system runs their
    threads. Today two agents that send a second apart to a starting engine are released together
    too: the gate opens when the loop begins, after a start whose length varies with the machine.
    The read's length changes how long the gate stays closed, not what it promises.
  - Beside them: an outside edit made during the read, a press made after the release (section 3).
  - `--run`'s loader and the script against agents' calls: each waits at the gate, is woken with
    the others, and sends its first message after work of its own (a module's build; the script's
    first `logic_build` or `logic_status`, `script_run.rs` 995 and 999).
- **One connection's calls keep their order**, as today: its requests are handled one at a time
  on its own thread (`specula-protocol`'s `server.rs` 185-187, 344-397), so its second call
  reaches the gate only after its first has been answered.

#### 9. Tests

Driven as `project_engine.rs`'s start-mount tests are; a waiting caller on a thread of its own
through a `Tools` holding the gate (`tools.rs` 3712-3760). Each asserts a property, never a time;
every seed must fail its test once and be put back.

- *A call sent before the landing is answered after the release.* `time_control {step 3}` on a
  paused clock, sent before the landing, leaves the engine's channel empty until the release, and
  is answered `ran: 3` from tick 0. Seed: the gate opened as the loop begins (`ran: 0`).
- *A write let through at the release is judged by the file.* With the fixture's `elements.json`
  `{"elements": 1, "tags": {"timber": "wood"}}` and a paused clock, Bob's `claim_take
  /house/door`, sent before the landing, is answered after the release; then Alice's `world_set
  /house tags: ["timber"]` is refused `claimed`. Seed: step 3 dropped.
- *Elementa after N ticks is the same however late the mount landed.* The same fixture, a thing
  tagged `timber` touching a lit one; steps queued and `advance_clock` called before any worker
  answer is pumped, against a twin whose mount landed first: the same `elementa.hash()` and
  `world_hash` at tick N (under the built-in config the timber is not a node, so the fault shows in
  every run; the gate's slow-worker run repeats it). Seed: the hold's `return` deleted.
- *Held time does not become ticks*, the clock running (paused, its seed passes: `game.rs` 780-784).
  `last_advance` pushed back 10 s during the hold; after the release and one `advance_clock`, at
  most one tick (else the cap of 8, 714-716, 788-790). Seed: step 2's `last_advance = now` dropped.
- *A paused engine is still paused after the release.* Seed: the release unpauses.
- *A mount that lands inside its begin is released by the loop.* With no worker thread, after
  `project_mount_start` the hold is `Reading { landed: true }`, the gate closed; Elementa follows
  only at `start_pass`. Seed: the landing runs the release.
- *The release's pass still holds the input* (finding 5). With the hold `Reading { landed: true }`,
  `start_pass()` returns `true` and the gate is open after it. Seed: `start_pass` returns whether
  the hold is `Reading` after the pump (`false`).
- *A failed start mount refuses every call `start_mount_failed`.* The start's job is answered
  `Err(Failed::Panicked)` through `project_mount_landed`. A caller that was waiting is refused at
  once with the error, a later caller at once, no tick has run, `start_stop` is set, `start_pass()`
  returns `true` (on the joined branch, a press then reaches neither game nor editor); under
  `script_clock`, `start_stop` stays unset. Seeds: the pump opens the gate on `Failed`; the flag not
  set; set under a script (`specula run` says `no_answer`); the clearing only while `Reading`.
- In `startgate.rs`, *a failed mount refuses waiting and later calls with its error, and an open
  gate is never failed.* Seed: `fail_mount` settles `Open`.
- *A stop during the read is not a failed start* (`project_engine.rs`, finding 3). With the hold
  `Reading { landed: false }`, `start_end()` returns `None`; then `shutdown_workers`, and the start
  job's worker answer is delivered through `project_mount_landed` as the drain's continuation
  would deliver it (the slot already empty); a second case delivers no answer at all. Asserted in
  both: the hold is `None` and nothing set `Failed`. Seed: `start_end` reads the hold without
  taking it, and `run_with` reads it again after the drain (`Failed` set from the drain's
  continuation): the first case fails.
- *The ending's messages are joined* (`run_end`, a unit test of `lib.rs`, finding 14): the four
  parts in their order, and each alone. Seeds: a failed respawn returns before the rest (the
  mount's error lost); the strict-budget error replaces the mount's.
- *A script's mapped refusal* (a pure test of `script_run.rs`). Seed: `no_engine` put back.
- `every_path_to_the_store_is_classified`. Seeds: the row dropped; a fifth `.files()` in
  `elementa.rs`. `tests/wholesale_guard.rs`: a seed drops one of the four rows.
- 1-B's three, each setting and clearing `start_hold` itself (the pump is 1-A's): *while reading,
  the window's input reaches only the start screen* (`hold_window_input`, called by the test; seed:
  it clears nothing), *an outside edit is imported once the hold is cleared* (seed: the check in
  `project_pump` dropped), and *no asset scan begins while it is set* (seed: the check dropped).
- `tests/start_pass_guard.rs`. Seeds: the call removed from `run_headless`; moved after
  `advance_clock` in `run_windowed`; the clearing moved before `launch_frame`.
- **`tests/start_fail.rs`, three cases of the process** (findings 3 and 12): `run_with`'s `Err` is
  read here, by the exit code, the only place it can be; its words are held by `run_end`'s test. A
  test hook beside `SPECULA_TEST_FAIL_START`, inert when unset: `SPECULA_TEST_START_READ`, read
  once in `project_mount_start`, kept with the hold, and used by `mount_work` for the start's ask
  only. `panic`: the read panics. `held`: it waits until its stop flag is set and reads nothing
  (back within the drain). `late`: as `held`, then 15 s more (past the drain's 10 s). **With any
  value, `panic` included**, `start_pass` runs no release pump (no release, no failure told) until
  a call waits at the gate or a minute has passed, as the existing hook does (`lib.rs` 958-967), so
  `panic` cannot race the engine's exit; then `held` and `late` ask for the stop
  (`interrupt::request`; re-check 4, findings 1 and 7). Headless, on a fixture project, one call sent:
  - `held`, `late`: the call is answered `engine_start_failed` and the process exits 0 within
    60 s. Seeds: the gate not failed at the loop's end (the server's drop waits out the call's
    120 s); `Failed` set from the drain's continuation (`held` exits 1).
  - `panic`: the call is refused `start_mount_failed`; exit 1, the last line beginning "specula:
    the project's folders could not be read at the start". Seed: `run_with` returns `result`.
  A closed window and a hand-over end the loop `Ok` as these stops do; `start_end` reads the hold
  whatever ended it, so the unit test above holds them too.
- *Unchanged:* the three tests of `startgate.rs`, the one of `tools.rs` 3712-3760, and the case
  `tests/start_fail.rs` has today. The live checks (`new_project_check`, `native.rs` 382-384; the
  `specula run --ticks N` checks) run on the line after row 1, unseeded.

Pins across a start: none was found to move. Of the fourteen tests that begin a start mount
(`project_engine.rs` 1958, 2932, 2957, 3004, 3043, 3102, 3169, 3196, 3256, 3267, 3387, 3465, 3539,
3572), none runs a tick before the landing (first review); ten reach the release through
`project_mount_landed_now`, and four (3102, 3169, 3196, 3387) land through `project_landing_pump`
and never reach it, which their asserts do not need (3152 reads `store_release` after the
landing). Elementa's engine tests begin no start mount, and no replay file is committed.

#### 10. Cost

- **A small project** (Sepulcra's 113 asset files; a `specula new` project's few dozen) lands in
  one pass (`project_engine.rs` 1295-1302), usually within the engine's own start (seconds; 20 to
  40 s with the validation layer, `ORIENTATION.md` 488-489), and the release follows in that pass:
  a call waits about one pass longer than today.
- **The one measured large project** (3,855 files, `ORIENTATION.md` 479-482, release build): 10.7 s
  and 9.3 s from the begin to the landing on a cold disk, 1.9 s and 2.2 s warm. A call waits that
  long, less the start-up it overlaps.
- **Tokens.** A waiting call costs none, and the `mount_landing` answer to be tried again is no
  longer given at the start. The first-hour figures (`LEVERAGE.md`) are of small projects and
  should not move by more than a pass; M1 measures them.
- **Nothing blocking moves onto the engine thread** (rule 15): the waits are on connection threads;
  the release does today's work (the parse of `elements.json`, `finish_load`,
  `project_mount_after`) at another moment; the read stays the worker's (`mount_work`,
  `project_engine.rs` 300-313) and the landing stays in slices.

#### Build list

One item for one coder, in this order, except row 1 (below). Each test names its seeded fault
(section 9), which must make it fail once and be put back. "The line" is the branch after the row
is merged and gated.

1. **The gate held to the release, with the window's input, the watcher and the asset scan**
   (review 3, finding 4: the gate held while the input flows would let a person's edit be judged
   by the built-in config during the read, and ordered by the read against an agent's waiting
   write). Too large for one coder (nine files, three guards, about twenty tests), it is cut in
   two, **built by two coders and merged as one**:
   - **The seam**, 1-A's first commit, which 1-B branches from: `StartHold`, the `start_hold` field
     (never set yet) and its `wholesale_guard` row, `start_pass` (whether the hold is `Some`) called
     in both loops before `advance_clock`, and `game_frame` taking it as `_held` (unused until 1-B).
   - **1-A, the gate and the clock.** *Files:* `startgate.rs` (`fail_mount`,
     `Refused::MountFailed`, the refusal). `lib.rs` (the fields `start_hold`, `start_gate`,
     `start_answer`, `start_stop`; the check in `advance_clock_ticks`; `start_release_pump`;
     `starting.done()` removed and the binding named `_starting`, never `let _ =`, which drops it
     at once: `Starting`'s `Drop` fails the gate (`startgate.rs` 131-135) and every call is
     refused `engine_start_failed`; `start_end` after the loop; `start_stop` in the headless
     loop's condition; `run_end`; the test hook's wait for a caller and its stop request).
     `project_engine.rs` (the hold set before the begin, and `Failed` on `None`; the receiver
     kept; the landing that marks itself; `Failed` in `project_mount_after` while the hold is
     there; the release's steps 2, 3, 5 and 6; `project_mount_landed_now` calling `start_pass`;
     `SPECULA_TEST_START_READ` read once, used in `mount_work`). `elementa.rs` (`Host::follow_now`).
     `script_run.rs` 990 and `run_modules.rs` 101 (the gate's refusals mapped).
     `tests/mount_hold_guard.rs` (`Class::AfterStart`, the `elementa.rs` row with its `restore`
     clause as before row 3), `tests/wholesale_guard.rs` (the other three rows),
     `tests/start_fail.rs` (the three cases). *Tests:* section 9 from "a call sent before the
     landing" to the guards, and `start_fail.rs`'s cases.
   - **1-B, what writes without a call.** *Files:* `lib.rs` (`game_frame`'s body:
     `hold_window_input` after the start screen when `start_pass` said so, the modules idle, the
     pads gated); `project_engine.rs` (`project_pump` only); `asset_scan.rs` (`poll_assets_async`);
     `tests/start_pass_guard.rs`. *Tests:* the window's input, the outside edit, the asset scan
     (each sets and clears `start_hold` itself: the pump is 1-A's), the source-order guard.
   - *How they land:* each branch passes its own tests; the lead merges 1-B into 1-A, runs the
     touched crates' tests, and the joined branch is reviewed and merged as one, never either
     alone. *Waits for:* nothing.
   - *The line after it:* no call reaches the engine before the release and no tick runs; nothing
     writes the world before it but the hosted game's start and frames; no press made during the
     read, or after a failed one, acts; the guards pass; a failed read fails the gate, a headless
     engine ends with exit 1 and the mount's error, a script's run says `start_mount_failed`; a
     stop during the read exits 0; `new_project_check` and the `specula run` checks pass. Not
     yet: the game's `Load`, still finished by `poll_saves` (a worker race this row neither makes
     nor removes), the title and
     `Game::told` (row 3: until then presses during the read do nothing and nothing says why);
     timelines kept while any mount is busy (row 2).
2. **(Q4) The timelines' keep at the start only.** `timeline.rs` 927 and 933 ask whether the
   start's hold is `Reading`, not `slot.is_busy()`. Once `Failed`, they are served (nothing more
   will land). Test: a game timeline asked for during a module mount starts before the next tick.
   Seed: put `is_busy()` back. *Waits for:* row 1 (the hold). *The line after it:* a module mount
   no longer delays a game's cutscene; at the start, a game's timeline requests are kept while the
   start reads and served by the release's step 5.
3. **The hosted game at the start.**
   - *Files:* `save_tools.rs` (`poll_saves` leaves a `Dest::Game` load unfinished while the hold
     is `Some`; its finish as step 4; `start_mount_failed` to the game while `Failed`, and its
     prepared save dropped); the pump waits for a game load still reading; `lib.rs` (the title's
     words; the failure into `run_reports`); `tests/mount_hold_guard.rs` (the `restore` clause).
   - *Tests and seeds:* a game load during the hold restores against the landed file (first
     review, finding 8), with the save's config equal to the file's (no `differs` note) and not
     (the note, `restarts` 0 after tick 1; seed: the load finished at once in `poll_saves`, which
     gives `restarts` 1); a game load still reading at the landing holds the release (seed: release
     whatever the load does); the title (a pure function of the hold; seed: `None`); a failed start
     told to a test game that records `told` (seed: nothing pushed into `run_reports`).
   - *Waits for:* rows 1 and 2: its pump holds the release while a game `Load` reads with the slot
     already free, so the timelines must by then be kept on `Reading`, or kept requests would be
     served before steps 4 and 5 (review 3, finding 11). *The line after it:* no save is restored
     against a store without the project's files; a person at the window is told why nothing moves.
4. **The documents.** The table under "What a mount holds" says that the start's read holds every
   call at the gate, with section 8's limits: the guarantee holds on a paused or scripted clock,
   and an outside edit made during the read, or a press made after the release, is not ordered
   against the calls that waited. EFFECTUS.md's paragraph on the config (1041-1050) gains: "the
   start's file is in the store before tick 1, and Elementa follows it before any call is let in
   (WORKERS.md, 'The start mount lands before tick 1')". `timeline.rs` 901-913's caveat is
   rewritten; this section's status is updated. *Waits for:* rows 1 to 3. *The line after it:*
   the texts say what the code does.
- **M1** (a measurement, not code), after row 1: `clock.released`'s `held_ms`, and the first
  call's wait from the shell, over three warm starts each of `sepulcra-app --headless` and a
  `specula new` project, release build.

#### Questions, as answered by the lead (2026-12-11)

- **Q1. Every start mount holds, or only a project's?** Every one: a project-less start's game
  timelines have the same fault, and one rule is simpler to hold than two. The cost is an assets
  folder's read at every start, at most 20,000 entries (`project.rs` 67, 69).
- **Q4. The timelines' keep during a module mount?** Kept only while the start reads (row 2).

### What stays on the engine thread, and why

- **A capture's preparation and submit** (draw list, subjects' projections, the GPU's own
  per-draw records): they read the world and own the Vulkan queue. Since the stalls lane the
  render itself is not waited for (below, "The capture flight").
- **A world save's final step and a project sync's plan**: they read the world, which only the
  engine thread may. The save's copies are taken in slices (below).
- **Loading** (`world_load`, `save_read`'s apply): a load replaces the world. Its read and parse
  run on a worker (`save_tools`; `world_load.rs` since M5 gpuwork, below); the replacement itself
  (`Live::replace`: the journal's base copy, the old world dropped) stays: about 25-40 ms at 5,000
  entities.
- **The bounds overlay's two renders**: a capture with `overlays: ["bounds"]` and the ID buffer
  renders, counts, paints the boxes from the counts and renders again, waiting for the GPU
  (a debug view, not a hot path).

## The capture flight (stalls lane, 2026-10-30)

Code: `crates/specula/src/capture/flight.rs`, `Gpu::render_async` / `Gpu::settle_offscreen`
(`crates/specula-gpu/src/gpu.rs`).

- **Submit, don't wait.** A capture's view is prepared on the engine thread
  (`Engine::render_view_submit`) and submitted with `Gpu::render_async`: its own command buffer
  and fence, the readback copy recorded in the same submission. The call returns; the engine
  serves other agents and presents the window while the GPU renders. Everything the packet says
  about the world (warnings, streaming notes, terrain and water kinds, GI, the camera) is taken
  here, when the frame is drawn.
- **One view in flight.** Later captures wait in the capture queue in the order they came
  (at most 64, then `job_busy`). An orbit's views go back to back (its next view goes to the
  front of the queue), so one orbit at a time holds a sheet; the sheet is made when its first
  view lands and is charged to the workers' byte cap (`Workers::hold`) until its encode job holds
  it. A call still waiting past its deadline is answered and dropped; one whose owner has no room
  left on the workers waits (rendering it would end in a refusal) while later ones go. The packet
  warns when the world changed between an orbit's views.
- **A pass's share.** Each loop pass gives captures a share of the engine thread (6 ms with a
  window, 16 ms headless): it waits for the view in flight a bounded time
  (`Gpu::settle_offscreen_within`: at most 3 ms windowed, 12 ms headless; longer renders land on a
  later pass, polled), reads its ID counts and pixels, lands it (the packet, the encode on a
  worker) and submits the next view at once, and again while the share lasts. Each step is timed
  against the render budget on its own. Headless, the system timer is held at 1 ms while captures
  are busy (and a second after), so the loop's 1 ms waits end on time. A compare's diff, heat
  panel and sheet are made on the worker. In a world of more than 4,096 entities a capture
  starts on the next pass, not inside the call that worked out its views (the views are kept
  while the world is unchanged): the two together took 35-55 ms at 20,000 entities. Headless,
  the subject cache's rebuild uses the rest of the pass's share (not 3 ms), and the capture
  starts in the same pass once it is done. A new size's target is made in a pass of its own and
  that pass's captures end there. Its render graph's images (depth, HDR, the bloom chain, SSAO,
  the ID buffers) are then made ahead, a 4 ms slice a pass (at least one image), by
  `Gpu::prewarm_target`: a prepare-only call that declares the frame with the world's environment
  and the latest frame's content (`ContentHint`: shadow casters, overlay, 2D, effects, water,
  blended), creates only the transients the pool lacks, and binds, retires and waits for nothing
  (no pipelines, no shadow-map rebind: what sank the earlier warm-up frame, a 300 ms window frame in
  `stall_load.py`). The view renders on the pass after the last slice, and its own prepare finds
  every image (`gpu.prepare_graph` 25 ms at 2048 x 2048 before, 0.01 ms after;
  `scripts/size_prewarm_check.py`, Intel iGPU: 17 slices for 7 new sizes, the worst 8.3 ms; on a release build with the iGPU loaded by other engines one large image's allocation took 45-56 ms in its slice: the driver's `vkAllocateMemory`, still off the render's submit; allocating on a worker is the follow-up). A
  frame whose content the prediction missed makes the missing images itself, as before.
- **Why not synchronous headless.** Main rendered and read back synchronously inside the call,
  which is the fastest for small captures but holds the engine thread for the whole GPU frame:
  250-500 ms for a 2048 x 2048 capture of 20,000 entities, past every budget. The bounded waits
  give small captures their synchronous throughput (the GPU is done within the wait) and keep big
  ones within budget, with one code path for both modes. Measured, release builds on the Intel
  iGPU (`scripts/capture_drill.py thru`, 4 agents, 10 s, 100 cubes, 320x180): headless 142
  `sight_frame`/s (main 120), median 29 ms (main 36), 12-view orbit 0.03 s (main 0.05);
  windowed 113/s (main 88), median 37 ms (main 51), orbit 0.04 s (main 0.06). 60 concurrent
  700 px orbits: 60 of 60 succeed, heap peak 50 MB (main 60 of 60, 49 MB).
- **The flash watch's feed** (every second pixel of the capture into its view's history) runs on
  the worker that holds the pixels (the encode job; for orbit tiles, sight_query and filmstrip
  tiles a small job of its own). Its place in the view's order is taken when the capture lands
  (`FlashWatch::feed_for`): the view's state travels with the feed and is handed to the next
  capture of the view (which waits for it on its worker, never on the engine thread); a feed
  dropped unrun hands the state on unchanged. Packets carry the same `flash` report as before.
- **Exclusive use.** Any other offscreen render (filmstrip tiles, effect previews, the studio,
  `render_view` for entity filmstrips) lands the flight first (`land_capture_flight`, which may
  wait): they share the ID buffers and the cached targets. At the GPU level every other offscreen
  use settles a pending render first; the window's frames never do (they share nothing a pending
  render uses, and retired resources are freed by queue order). A mesh or texture destroyed while
  a render is in flight (a `world_delete` during a capture) is retired in queue order instead of
  freed at once (the review of 4c3e6c2 found the use-after-free, then a lost device;
  `crates/specula-gpu/tests/async_render.rs` keeps it).
- **The subject cache.** Every persistent entity's subject data (`sight::SubjectBase`: name,
  path, shape, colour, position, corners) is kept from the world's change record
  (`World::draw_changes_since`), patched with what changed (a renamed entity's subtree has its
  paths read again); a capture only projects. Past the change record (more than 1,024 changes:
  bodies moving every tick) it is patched from the entities' draw stamps (`Entity::draw_stamp`,
  the draw epoch of each entity's latest change, `World::draw_stamps_reach`): one walk of the
  stamps finds what changed, so the cache never falls behind (the review's churn probe: every
  capture answered `engine_busy` after 30 s). After a new world, a change to every entity or
  changes to more than half the entities, it is rebuilt a slice (3 ms) per pass while captures
  wait; the rebuild then patches what changed meanwhile from the stamps, so it always finishes
  (one overtaken by a change to every entity ends in one synchronous read). Subjects are data until the
  packet is made (`Subject::full`, on the worker); the ID buffer's results are a `Visibility`
  per subject. Captures are byte-identical to before (PNGs and packets, the bounds overlay
  included; `same.py`-style comparison in the lane report).

## The stalls lane's other fixes

| | Before | Now |
|---|---|---|
| `world_query` / `world_list` | a walk of every entity with a path string each, then every item made and measured | the total counted over the entities without paths; the page walked from just after its cursor (subtrees before it skipped unvisited), paths made for its items only; pages of 64 items or more listed on a worker. Since the fix round, a tag or creator filter reads only its index's entities (`World::tagged`, `made_by`, kept by link, unlink and update): a filter nobody passes costs nothing, and up to 2,048 candidates are ordered by path without a walk; a scoped query (`path_prefix`) counts by walking its subtree alone (a count over every entity was 19-22 ms at 100k for a 6-entity scope) |
| `vfx_get` | the built-in effects parsed by the first caller (25-85 ms in a dev build) | parsed on a worker at start |
| `world_save` plan | every changed top-level subtree copied in the call | copied in 2 ms slices a loop pass (`persist::Planner`), finished with the world as it is then (copies whose subtree changed since are taken again); loose entities unchanged since the previous save reuse their records (autosaves too). Since the fix round the top level is scanned in slices too (kind and stamp of each top-level entity, stale copies copied again in the slices): after the scan each step catches up with the top-level entities whose subtrees changed since it began (`World::top_changes_since`, a stamp-ordered log kept with the subtree stamps: O(changes)), oldest first, a slice at a time, and `finish` reads only what changed since the last step (a body moving every tick: one entity; review of 07f3276 measured 56-122 ms when it read the whole top level); a save being planned is flushed before `save_read` or `world_load` replaces the world, and a plan whose world was replaced anyway answers `world_replaced` and writes nothing; the loose section's items are made in those slices too, and the previous save's cache is freed on a worker (dropping 100,000 records held the engine thread 85-95 ms, on main too). `big_save.py` at 100,000 entities: no stall under `--strict-budget` (main: 85-127 ms); the first save takes 4.3 s of wall time in 2 ms slices (main 1.0 s in one stall) |
| `desync_trace` gather | every journal change marked in the call | a step job, 200 changes a step (`desync::Gather`), entities evicted meanwhile marked by `entities_from` |
| `anim_check` | a step job (one state's three cycles 30-80 ms a step) | on a worker (the checks read only the job's own data) |
| `lease_take` (scratch), `lease_renew` | folder and marker made on the engine thread (up to 40 ms on a busy disk) | made on a worker; the call answers once they exist (a failure gives the lease back) |

### What the stalls lane left (`budget_check.py`, 20,000 cubes, Intel iGPU, dev build)

Before: `sight_frame` 427 ms, `sight_orbit` 2.6 s, `sight_compare` 480 ms, `desync_trace` 380 ms,
`anim_filmstrip` 57 ms a step, `world_save` 37 ms, `world_query` 15 ms, `lease_take` 39 ms. After,
each over its budget at most once or twice a run, and within about twice it:

| Stall | Engine-thread time | Why it is left |
|---|---|---|
| a capture's first render at a new size | 36-67 ms (2048x2048) | fixed in M5: the images are made ahead, a slice a pass (`Gpu::prewarm_target`, `size_prewarm_check.py`) |
| `anim_filmstrip` tile | 34 ms | a tile renders and reads back synchronously (it shares the offscreen targets with captures); an async tile needs the GPU's one pending slot shared with the capture flight |
| `sight_compare` diff at 2048x2048 | 35 ms | its submit (the draw list and subjects of 20,000 entities, the GPU's per-draw records) |
| `world_query` / `world_list` with a filter | 4.3-4.5 ms (read budget 4) | the total is a count over every entity; an index per common filter (tags, creator, shape) would make it O(matches) |

### What the fix round left (2026-10-30, same harness)

The filmstrip tile, `world_query` / `world_list` and the compare diff no longer stall. What is
left is one view's preparation at 20,000 entities, now a step of its own (never part of the
call that asked): the draw list (5-7 ms), the subjects' projection (6-8 ms), the GPU's frame
preparation and submit (4-6 ms) and the packet's facts (2-3 ms), 20-30 ms on a quiet iGPU laptop
and 32-56 ms, now and then, with other sessions building. It is O(entities) per view; the next
step is a draw cache for captures (the window has one) and the subjects projected on a worker.
`budget_check.py`'s `KNOWN` lists those tools with their measured peaks (dev build: 36-55 ms).

Runs vary with machine load. One release run passed `budget_check.py` with no stall at all
(without `--known-ok`); three of the review's release runs (of 07f3276) stalled on these three
tools, peaking at 55 ms (`sight_orbit`) and 70 ms (`sight_compare`). So the per-view preparation
is a known stall on release builds too, and `KNOWN` holds the peaks seen with about 40% headroom
(`sight_frame` 80, `sight_compare` 100, `sight_orbit` 80 ms). **The milestone audit runs
`budget_check.py --known-ok`**; a known tool past its maximum, or any other stall, still fails.
`lease_release {delete}` (40-95 ms on main and here: renaming a folder of 20,000 files and
canonicalising its path) now moves the folders into the trash on a worker and answers from there.

## Recipe writes and studio sheets in the window (M5 render follow-ups, 2026-11-06)

The M4 exit proof's builder load (4 builders writing, checking and staging 33 recipes, then a contact sheet) still
raised frame-budget incidents in Sepulcra's window on the iGPU. `scripts/recipe_stall_check.py` reproduces it (the
same load, smaller) and reads every `engine.stall` and `frame.over_budget` of the run. Before: 51 `project_write`
stalls (`worker_then`, 4-66 ms, growing with the recipe folder), 37 window frame stalls (up to 154 ms) and 3
`frame.over_budget`. The causes, each found from zones (`perf_capture` over the writes):

- **The model library's poll on the engine thread.** Each project write forced `Library::poll`: a `stat` of every
  cached recipe file, reads of changed ones, and a re-key of **every** recipe in the folder (each parsed again),
  under the library's lock. Now a poll is `scan_plan` (no disk) / `ScanPlan::run` (a worker, `JobKind::AssetScan`) /
  `apply_scan` (`asset_scan.rs`); a project write puts its text (or its deletion, or a style) into the cache at once
  (`note_written`) and re-keys only the written recipe and those including it (`RecipeInfo::includes`); a scan
  planned before a note, or before a newer applied scan, is dropped (it read an older disk). `model_reload` keeps
  the synchronous poll (it answers with the result).
  **What a scan compares.** A file's time, once that time is more than two seconds old (`models::FRESH`,
  `stamp_of`: the time is taken before the file is read, with the clock read on both sides). File times move
  in steps of the clock, so a file written again within the step it was read in keeps its time; a text read
  sooner than that after its file's time has no time in the cache, every scan reads it again (on the worker;
  `model_reload`'s own poll where it runs) and compares what it says, and a file that says the same changes
  nothing. So a second write within a tick of the first is seen, at the cost of two or three more reads of a
  file just written. Not seen, as before: a writer that puts a file's old time back; and on a share whose
  server stamps the writes with a clock more than two seconds ahead of this machine's, two writes in one of
  its ticks. (A file renamed into a folder whose time did not move is found by a request for it, not by a scan.)
- **Model uploads waiting for the GPU.** A rebuilt model landing uploaded synchronously (`upload_mesh_with`, a fence
  wait per mesh) and freed the old build with `destroy_mesh` (waits for frames in flight). Now uploads are queued
  (`queue_mesh`, `queue_texture_levels`) and frees retired (`retire_*`), and a window frame uploads for at most 3 ms
  (`GpuModels::upload_slice`, windowed engines only), the rest on the next frames.
- **Studio renders waiting for the GPU.** Each studio render rendered and read back synchronously. Now one is in
  flight at a time (`render_async`), landed by a later pump with a poll; a new size's target is prewarmed first; with
  a window its GPU time is charged against the studio's 25% share too. Captures and studio renders give way to each
  other at most three passes (`TURN_PASSES`), then land the other's render and go.

Two more causes the zones showed on the way: re-resolving every model entity (with a draw-cache reset) after
each write, 18 ms (now only the entities of the handles re-keyed, `Reload::handles`, plus the entities left
unresolved, each distinct spec once, when files changed: they have no handle a re-key could name, and a written or
fixed recipe must bring them back), and scans re-keying a whole folder when one file changed (now only the changed
recipes and their includers). Review R1 then found the re-key itself at 12 ms on the engine thread under the load
(parsing recipes and reading their anim sets): the engine's library re-keys in 2 ms slices (`REKEY_SLICE`, at least
one recipe a call), the rest on the next loop passes (`Library::rekey_more`), the handles left keeping their last
build meanwhile; `model_reload`'s synchronous poll is never sliced.

After, the same script on release builds, the iGPU shared with six other lanes' builds and engines (runs vary a
lot with that load): `project_write` stalls went from 51 (worst 66 ms) to 0-6 a run, almost all 4-10 ms (one of
21 ms and one of 33 ms seen); `frame.over_budget` from 53 to 0 in the last three runs. What is left are window
frames over 30 ms when the GPU is saturated: the queued upload path waiting for a command buffer or staging slot
(`gpu.stage`/`vk.begin_cb`, up to 47 ms), texture and image allocation (`gpu.create_image`, `gpu.make_image`:
45-61 ms for one large image on a loaded iGPU, also the worst prewarm slice), and Sepulcra's HUD waiting for a fence
(`game_overlay/vk.wait_fence`, up to 32 ms). The next step is allocating images on a worker thread (Vulkan allows it)
and a non-waiting staging slot policy.

## GPU memory, view preparation and loads off the engine thread (M5 gpuwork, 2026-11-07)

What the render follow-ups left (above) was allocation, not drawing:

- **The image heap** (`specula-gpu/src/heap.rs`). Every image (graph transients, textures,
  targets, the window's depth, GI volumes) is placed in device-local blocks of 64 MB that a worker
  thread (`specula-image-heap`) allocates ahead: after each placement the heap keeps a free range
  of 40 MB per memory type (a 2048 x 2048 RGBA16F image), and empty blocks are freed there too.
  The engine thread allocates only when an image must be placed now and nothing holds it (bigger
  than a block, or a burst past the room ahead): counted as `sync_blocks` (perf_frame
  `memory.image_heap`, with `grown_ahead`, `growth_waits`, `deferred`, `freed_ahead`,
  `buffers_ahead`), and their room is the `reserve` memory kind. A capture's prewarm slice never
  allocates: with no room it defers (a growth sized for the image starts) and the next slice places
  it. Drivers that require an image's own allocation still get one.
- **Buffers made ahead.** A target's readback (16 MB at 2048 x 2048, host-visible) and sight's ID
  readback and sets for a new size get their memory on the same worker
  (`Device::create_buffer_ahead`); the prewarm polls them, the render adopts them.
- **Uploads never wait for a slot**: six batch slots (three before), and a window frame's model
  uploads stop for the frame when every slot is in flight. `update_texture` (a HUD's glyph atlas
  growing) is queued in the upload batch instead of a staging allocation and a fence wait.
- **Captures' draw list** comes from a cache of their own (`DrawCache::for_captures`: one without
  and one with the `ui` layer, LODs chosen afresh as before), patched with what changed instead of
  a walk of every entity per view; `tests/draw_cache_fuzz.rs` holds it equal to the walk.
- **Subjects projected on a worker.** A view's subject bases are taken on the engine thread
  (`sight::subject_set`: the cache's bases in the frame, 2D cards as drawn); their projection runs
  on a worker (`JobKind::SubjectProject`) while the GPU renders. **Whoever gets there first
  projects:** the worker if it picked the job up before the view settled, else the view itself, at
  once (`captures.late_projections` counts those); a worker in the middle of it is waited for (at
  most 20 ms, under the render budget: the work the view would otherwise repeat; it was 250 ms, which a
  worker switched out on a busy machine could use up). A view never waits passes for a worker:
  it used to wait up to three, which made an orbit's pass count depend on the pool's timing
  (review R1). Views that paint overlays project at once (the overlays need the boxes).
- **world_load** (`world_load.rs`) checks the write policy, force and unsaved changes, then reads
  and parses the world, writes the outgoing board and reads the new one on a worker in the world
  files' lane; its continuation checks again (agents may have written meanwhile) and replaces the
  world. A load waits while the world's folder is being written (until its request's deadline);
  a second load meanwhile is refused with `job_busy`, naming the loader, and `retry`. At 5,000
  cubes the engine thread went from 112-250 ms to about 42 ms (the replacement).
- **A load is a world write.** From the moment a load is accepted until it has answered, a
  `world_save` is refused (`job_busy`, the loader as `owner`, `retry`), and the autosave and the
  board's autosave skip their turn. Before this (review R1, the blocker) a save that arrived
  while the load read was written after it and named the loaded world after the one it
  replaced, so the next save wrote the new world over the old one's folder; and an autosave in
  that window saved the changes `force` discards. As a backstop for every path, a save's or an
  autosave's result that comes back to a different world (`world_generation`) marks nothing.
- **The image heap has two threads.** Askers' own allocations (a target's readback, which its
  first render may wait for on the engine thread) go to one; speculative 64 MB block growth to
  the other. On one thread the readback queued behind the growth: 45-178 ms on a loaded iGPU
  (review R1).

`scripts/size_prewarm_check.py` and `scripts/recipe_stall_check.py` read the image heap's
counters and fail when a block was allocated on the engine thread during their load.

## The guard

`tests/engine_thread_guard.rs` scans the engine crate's non-test code (the shared lexer of the
write-policy and disk guards: comments, literals and test items blanked) for blocking calls in
engine-thread modules: `fs::` calls, `sync_all`, `remove_dir_all`, PNG encodes, `read_rgba8`,
`thread::Builder` / `thread::spawn`, and since the review of 998af3d disk work through the engine's
own helpers (`disk::book()` writes, appends, copies and folders, `remove_tree_inside`,
`remove_file_inside`, `persist` reads and writes) and file-system stats (`.exists()`,
`.metadata()`, `.is_file()`, `.is_dir()`, `.canonicalize()`, `.read_dir()`). Imports that would hide
`fs` calls (`use std::fs as x`, `use std::fs::{..}`, `use std::{fs, ..}`) are refused everywhere.
Moved to workers in that review: `desync_trace`'s render and write, a playtest's replay file, and
`perf_capture`'s files. Each file may make only the calls its allow-list entry
counts, with the reason (a worker-side module, a caller-thread tool, start-up, a bounded small
read); a new one anywhere else fails, as does a count that grows. Moving a call to a worker
lowers the count, and the test then asks for the lower number, so the list only shrinks.

## The strict-budget harness

`scripts/budget_check.py` starts a headless engine with `--strict-budget`, builds a large world
(20k entities, a 20k-file scratch lease, a long journal), then calls every tool twice: with
schema-maximal fuzz (the largest string and array each property allows: the bounds must refuse or
bound it cheaply), and the heavy tools with their largest *valid* arguments (2048² captures, the
largest orbits and filmstrips, 256 distinct clips, a 1000-op batch, a 20k-entity save, a verify
over the whole journal, a 20k-file delete). It reads `trace_incidents` and fails on any
`engine.stall`, and the engine's exit status (a strict run fails at shutdown when a stall
happened). The integrator runs it at milestone audits.

### What it found (2026-10-30, Intel iGPU, a dev-profile build, 20,000 cubes)

The C1-C6 instances no longer stall: `lease_release {delete}` of 20,000 files answers in 32-47 ms of
wall time with nothing on the engine thread past budget, `world_hash {verify}` runs in about 100
one-millisecond steps, the explicit `world_save` no longer blocks on an autosave. What the harness still
reports, each a finding for a later lane (none is a regression; each was there before, hidden behind
the bigger stalls):

| Stall | Engine-thread time | Why |
|---|---|---|
| `sight_frame`, `sight_compare` at 20k entities | 250-500 ms | the subject list (`sight::subjects`, about 90 ms for 20k entities), the render's fence wait and the readback: O(entities) per capture, at any image size (256x256 costs nearly as much) |
| `sight_orbit` (12 views) | 2.5-4 s | 12 such renders in one call: an orbit should become a step job (a view per step), once a view itself fits a budget |
| `world_query` / `world_list` at 20k | 11-40 ms (read budget 4 ms) | filters scan every entity |
| `vfx_get` after big world changes | 35-45 ms | the effect library's rescan of every entity |
| `world_save` plan at 20k loose entities | 36-49 ms (disk budget 30 ms) | the plan copies every changed top-level entity |
| `anim_check` / `anim_filmstrip` single steps | 30-60 ms | one state check (3 cycles) or one tile on a loaded iGPU: the smallest slice `specula-anim` offers |
| `desync_trace` of 600 ticks at 20k entities | 230-270 ms | gathering the ticks from the journal (its 3-12 MB file is rendered and written on a worker since the review of 998af3d) |

`budget_check.py` marks these KNOWN and any other stall NEW (with its zone); `--known-ok` passes a run
whose only stalls are known ones, which is how the milestone audit runs it until the follow-up lane
lands.

### Window frames under heavy calls (`scripts/stall_load.py`)

Sepulcra windowed on the Intel iGPU (1280x720, seed 7), one agent looping the heavy tools (2048x2048
`sight_frame`, a 12-view orbit, the largest filmstrip, `anim_check`, `world_save`, `world_hash
{verify}`, `lease_release {delete}` of 20,000 files, `project_write`), a poller reading the window's
frame pacing every second; release builds of main (d679814) and this lane, alternating; no builds or
other engines running (the usual desktop apps open):

| Run | Worst window frame | Median of per-second p95 |
|---|---|---|
| main, 1 | 4,407 ms | 8.9 ms |
| bounds, 1 | 170 ms | 9.0 ms |
| main, 2 | 6,378 ms | 9.2 ms |
| bounds, 2 | 188 ms | 9.2 ms |

The multi-second frames were the scratch delete; what is left (150-190 ms) is the orbit and the
2048x2048 capture's render and readback (above). The cost: an `anim_filmstrip` of 128 tiles now takes
about 6 s of wall time with a window (its steps get a quarter of the engine thread) instead of 0.4 s
in one stall.

