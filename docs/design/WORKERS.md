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

Status: written 2026-12-10; two reviews (`C:/lv/lanes/rev-elemtx/1/REPORT.md`, `2/REPORT.md`);
rewritten on the start gate on the lead's decision of 2026-12-11; the gate as a queue added on the
lead's decision of 2026-12-11; not reviewed; nothing built. Line numbers are of `9cf71d0d`, whose
sources this branch carries unchanged (files under `crates/specula/src/` unless named).

**What was dropped, and why.** The two texts before this one let calls into the engine while the
start's read ran and held the ones that mattered: a function `waits_for_start` naming the commands
that wait and the ones that are free, waiting calls queued behind a marked one, `pump_store_held`
moved after `pump_workers` in both loops, a script that asked again on `mount_landing` until a
`HOLD_WAIT` of its own, and a `held` field in `time_control`'s answers. Each round the list grew,
and each review found another order a worker's timing still decided: a held `project_mount` let
ticks run ahead of the calls queued behind it; free saves, cameras, notes and reads overtook held
writes; calls held by the store were told to retry a mount that had failed (second review,
findings 1 to 3). All of it is gone. The engine already has one place where every call waits for
its start, the start gate: it now stays closed until the start's mount is in.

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

**The decision.** The owner's rule (AGENTS.md, "The gate": "No result may depend on when a worker
thread runs. The engine thread has the result or does the work itself"). Recording the tick at
which the file landed, the alternative slice 9's builder offered, makes the difference visible
and does not remove it. So: **the start gate stays closed until the start mount's release, and
the simulation clock is held until then.** No call reaches the engine before the release: no
write, claim, save, camera, query, step or module load, from an agent, the script or `--run`'s
loader. The loop runs meanwhile (frames, the window, the workers' pumps, the hosted game's frames)
and ticks nothing. At the release, in one list with no tick between, the files are in the store,
Elementa follows them, the game's deferred load is finished, its kept timelines are served, and
then the gate opens. It lets the waiting calls go one at a time, in the order they reached it
(section 1a). A start mount that fails fails the gate.

#### 1. The gate today, and where it opens now

- **Today.** `run_with` makes the gate closed (`lib.rs` 860) and gives it to the tool handler
  (892), to `--run`'s loader (872) and to `--script`'s run (917). `Tools::call` waits there
  first, on its connection's thread, before the input monitor's gate and before anything is sent
  to the engine (`tools.rs` 680; `await_start`, 504-517); the loader and the script wait there
  before their first call (`run_modules.rs` 101, `script_run.rs` 990). Each waits at most its
  `START_WAIT` of 120 s (`startgate.rs` 31, `run_modules.rs` 45, `script_run.rs` 48); a call's own
  deadline starts only once it has passed. `starting.done()` opens it as the loop begins
  (`lib.rs` 1028; `startgate.rs` 126-128); `Starting` dropped any other way fails it (131-136),
  and it is declared after `server` so that it drops first (`lib.rs` 905-911): the server joins
  its connection threads when it drops, and those are the waiters. The wait at 958-966 ("a call
  waiting at the start gate, or after a minute") is a test hook only: with
  `SPECULA_TEST_FAIL_START` set, the start waits until a call is at the gate (`waiting()`) and
  then fails, so that `tests/start_fail.rs` sees a waiting call refused. Nothing in the engine's
  own start waits for a call.
- **Now.** `starting.done()` at 1028 goes. The engine keeps the gate (`start_gate:
  Option<Arc<StartGate>>`, set at 860; `None` for an engine a test makes without one), and the
  release opens it (section 2, step 6), and the calls that waited go on in their order of arrival
  (section 1a). `starting` stays a local where it is declared. Right after
  the loop returns, before the shutdown's drain (1047, ten seconds at most), the gate is failed
  if it is still closed (a stop during the read): the waiting calls are told at once
  (`engine_start_failed`, "it is stopping"), and the server's drop does not wait for them.
- **Nothing in a start needs a call served before the mount lands.** Each, as it is:
  - The instance file and the project list are written by `launch_engine::announce` before the
    gate is passed (`lib.rs` 923-955). `specula list` lists the engine while it reads (the
    instance file and the system's listener table: `launch_instances.rs` 223-228), and `specula
    open` and `new` return once it is listed (`launch_run.rs` 660-668).
  - `specula stop` and the start screen's hand-over are files that a thread of the engine's own
    looks for (`launch_engine.rs` 263-296): neither is a call.
  - The protocol's `initialize` and `tools/list` are answered by the server, not through
    `Tools::call`: `specula tools` lists, and the instructions carry the orientation, which says
    that the store is mounting (`orient.set_mounting`, `project_engine.rs` 1584); `specula open`
    reads them so (`launch_run.rs` 367-372).
  - A readiness check that looks for the port (the scripts' `poll`, `scripts/specula_mcp.py`
    63-67 and 298; `Cx::start`, `tools/examen/src/native.rs` 265-275) needs only the listener.
    Its first call (`agent_hello`, `engine_info`, `game_state`) waits at the gate. Each client
    waits longer than the gate's 120 s: the scripts 180 s (`specula_mcp.py` 202), `specula call`
    300 s (`CALL_WAIT`, `launch_run.rs` 30), the live checks 300 s (`native.rs` 79). So a read
    that runs past 120 s is answered `engine_starting` by the gate; no client times out first.

#### 1a. The gate keeps the order of arrival (the lead's decision, 2026-12-11)

**Why.** `StartGate::wait` wakes every waiter at once (`notify_all` in `settle`, `startgate.rs`
66-74; the wait, 93-110). Two calls from two connections, sent 4 s apart during a read of 8 s, are
let go together and reach the engine's channel in the order the operating system runs their
threads; during a read of 3 s the first is let go before the second is sent, and they arrive in
their own order. The read's length, a worker's timing, would decide an order. So the gate becomes
a queue.

- **The type.** `StartGate` keeps `open: AtomicBool` (read first, without the lock), the `Condvar`,
  and under its `Mutex` a `Queue` in place of `(State, usize)`:
  - `state: State` (`Closed`, `Open`, `Failed`; `MountFailed(String)` from row 1b, section 4);
  - `next: u64`: the ticket the next call that finds the gate closed takes;
  - `serving: u64`: the ticket whose turn it is;
  - `given_up: BTreeSet<u64>`: tickets whose waiters gave up, skipped when their turn comes;
  - `waiting: usize`: calls holding a ticket that have not gone (passed, refused or given up),
    which `waiting()` reads as today;
  - (tests only) `turns_waited: u64`: how many times a waiter woke with the gate open and found
    it was not its turn.
- **A call that finds the gate closed takes a ticket**: `next`, under the lock, and `next` moves
  on. It is its place in the order of arrival at the gate.
- **It goes when the gate is open and its ticket is `serving`.** `wait` then returns `Passed`, a
  guard holding the gate (`Arc<StartGate>`, so `wait` takes `self: &Arc<StartGate>`) and the
  ticket. A call that takes the fast path gets a `Passed` that holds nothing.
- **It hands on only when dropped.** `Passed`'s drop calls `hand_on(ticket)`: under the lock, if
  `serving` is that ticket, `serving` moves on, past every ticket in `given_up`. When `serving`
  reaches `next` with the gate open, `open` is stored `true`. Then `notify_all`. A second
  `hand_on` of a ticket finds `serving` past it and does nothing. The caller drops the guard
  right after its call is queued in the engine's channel, so the next waiter's call is queued
  after it.
- **The fast path is set only when the gate is open and no ticket is outstanding** (`serving ==
  next`). `open()` stores it only then; otherwise the last hand-on stores it. A call that arrives
  while the queue still drains finds `open` false, takes a ticket and goes after every waiter: it
  does not overtake one. Once drained, a call costs one atomic load, as today.
- **A waiter that gives up** at its limit (120 s from its arrival at the gate, as today: the wait
  for its turn counts) puts its ticket in `given_up` and is refused `Slow`. When its turn comes,
  `open()` or the hand-on before it skips it. The gate cannot see a connection that ends while its
  call waits (the thread waits in the gate, not on the socket): that waiter keeps its place and
  goes in its turn, as a call whose client left goes on today.
- **A failed gate refuses every waiter at once** (`fail`, and `fail_mount` from row 1b), whatever
  its ticket: a refusal reaches nothing, so it needs no order.

**Where each caller hands on.** The guard is dropped at the call's first message into the
engine's channel, or as soon as it is known there will be none before work of the call's own:

- **`Tools::call`** (`tools.rs` 669-703; the wait in `await_start`, 504-517, which returns the
  `Passed` or the refusal). The guard goes into a thread-local slot of `tools.rs` (`PASSING`), and
  a local of `Tools::call` empties the slot when the call returns or unwinds (handlers run under
  `catch_unwind`, `specula-protocol`'s `mcp.rs` 409, so the thread outlives a panic and the slot
  would otherwise keep the place). It is dropped:
  - in `Tools::send` (611-635) and `Tools::post` (588-591), right after `to_engine.send` and before
    the answer is awaited: a command parsed for the engine (`call_engine`'s last route, 944-954),
    a game tool's `Command::Game`, and the `ReviewRoots` that `evidence::prepare` sends first for
    `review_submit` and `critique_add` (`evidence.rs` 291);
  - at the entry of every route answered on the caller's thread (`call_engine` 842-944: the logic
    tools, which hold `to_engine` themselves, `merge_suggest`, `ui_check {locale}`, and the
    `CallerThread` routes from Lex to the exemplars). What such a call later sends comes after
    work of its own (a build of minutes, a balance sweep), whose length orders it against later
    calls exactly as on an open gate; holding the queue for that work would make the next
    waiter's wait depend on it;
  - when `Tools::call` returns without a send: the input monitor's refusal (680-686), an argument
    the bounds or a parser refuse, a call beyond the session's scope, the `tools_*` tools
    answered in `toolscope_tools::call` (178-215).
- **`--run`'s loader** (`run_modules.rs` 101): `if gate.wait(START_WAIT).is_err()` drops the
  `Passed` at the end of the condition, so it hands on at once. Its first message to the engine
  comes after a module's build on its own thread (`build_expecting`), as on an open gate. It must
  stay so: a guard kept across the builds would hold every waiter for them.
- **The script** (`script_run.rs` 990): the same condition, the same drop. It must stay so: the
  run's calls go through `Tools::call` (`script_run.rs` 521, 533, 999), which passes the same
  gate; a script that kept its guard would wait behind its own ticket. Each of its calls takes
  its own place and hands on as any call does.

**What it guarantees.** Calls reach the engine's channel in the order their threads reached the
gate, whatever the read's length: a call that waited goes before any call that arrived after it,
whether the gate opened before that call was sent or after. A call answered on its own thread is
let go in its turn; what it later sends is ordered by its own work, as on an open gate. It does
not order two calls that reach the gate at the same instant from two connections: which takes
the lock first is the callers' race, as in any engine, not a worker's. One connection's calls
keep their order as today (section 8).

#### 2. The hold and the release

- **The hold** is a field of the engine, never the clock's `paused`: `start_hold:
  Option<StartHold>`, either `Reading { since, landed }` or `Failed { since, error }`. `paused` is
  moved by `time_control`, the game's wish (`set_game_clock`, 2115-2125), playtests, scripts
  (999) and the input monitor, and `--paused` sets it (1014-1016). Nothing that sets `paused`
  touches the hold. The release does not touch `paused`, so an engine started `--paused` is still
  paused after it.
- **Set** in `project_mount_start` (`project_engine.rs` 1568), before `project_mount_begin`
  (1582), as `Reading { since: now, landed: false }`. The begin returns `None` only when the slot
  is busy (1121), which it never is at the start; should it, the hold is set `Failed` there with
  that reason (second review, finding 12).
- **The clock**: one check in `advance_clock_ticks` (`lib.rs` 1862). It comes after the
  navigation block (1870-1881), so that a `--world`'s navmeshes go on building, and before
  `clock.advance` (1882). While `start_hold` is `Some`, the function returns. The check does not
  move `last_advance`: the release does (step 2), and so a test can seed the release's reset
  (finding 5). Every tick passes there: `advance_clock` is its only caller (1858), and
  `Clock::finish_tick` is called nowhere else on an engine (1955; the one other call is a unit
  test of the clock, `game.rs` 943).
- **The landing only marks itself landed.** For the start's ask, `project_mount_land`
  (1307-1355) imports the files (1324-1331), answers the start's job (1351-1352) and sets `landed:
  true`. It does not call `project_mount_after` (1354): the release does that. Each failing arm
  ends in `project_mount_after` as it does today, which sets `Failed` (section 4). With no worker
  thread (`workers.no_threads`: `offload` then runs the work and its continuation inline,
  `workers.rs` 474-479), the landing happens inside the begin at `lib.rs` 837. That is before the
  game's clock is made (840) and before `engine.game` is set (1006). Since the landing only marks
  itself landed, nothing of the release runs there (finding 10).
- **The release runs from one place**: `start_release_pump`, called in each loop's pass just
  before its `advance_clock` (window 3030, headless 3260), in the inline case and the worker case
  alike. The test helper `project_mount_landed_now` (1589) calls it last. The pump releases when
  `start_hold` is `Reading { landed: true, .. }` and no hosted game's `Load` is still reading
  (section 3). Its list runs on the engine thread with no tick between its steps, because ticks
  run only in `advance_clock` and none of the steps calls it:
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
  6. The gate opens (`StartGate::open`), and the calls that waited go on one at a time, each
     when the one before it has queued its call in the engine's channel (section 1a).

  The calls the gate lets through are taken by the loop's next `serve_frame` (window) or `recv`
  (headless). The next advance in the same pass finds next to no time elapsed (step 2). On a
  running clock, the tick at which a waiting call is applied is then wall-clock time, as for any
  call on a running clock. Either way it is applied against the landed store and the file's
  config, however long the read took.

#### 3. Every path into the engine that does not pass the gate

| Path | Writes before the release? | Why no result depends on the read's timing |
|---|---|---|
| The hosted game's `start` (`start_game`, `lib.rs` 1012; `Exempt::GameStart`) | yes, once | It runs before the loop, before any call, in every run. It is judged by nothing. |
| The hosted game's frames (`Exempt::Game`, `sim_writes.rs` 59-80) | yes | Exempt from claims and the fire rule. A game reads its assets from the disk (`mount_hold_guard.rs`, `game.rs` row). Frames come at wall-clock time before the release as after it, as between any two ticks today. With the window's input cleared (below), a frame acts on no press. |
| The hosted game's requests | `Load`: no. Timelines: no. `Save`, `List`, `Delete`: files only | `Load` is deferred to the release (step 4; poll_saves leaves a `Dest::Game` load unfinished while the hold is `Some`). Timeline requests are kept while `Reading` and served by the release (step 5; `timeline.rs` 914-935). Save, list and delete (`save_tools.rs` 1301, 1303 and 1304, in `poll_saves`' loop over the game's requests, 1298-1322) read or write the world's save files, and the landing changes nothing a world file holds (a clean world stays clean: `project_engine.rs` 1327-1331). |
| The window's input: the editor's edits (`editor_pump`, `editor_engine.rs` 1687-1722, which handles them on the engine thread; its draw tools on a thread of their own, 1562-1625; neither passes the gate), text typing, the review and gallery screens, modules' and live Lex's window input, the game's presses | would. A person's edit and an agent's waiting write to one thing land in one order after a slow read and in the other after a fast one | **The lead's decision of 2026-12-11**, for that reason: otherwise a person's edit and an agent's waiting write would land in an order set by the read's length. **While `Reading`, the frame clears the window's input after the start screen has read it** (`game_frame`, `lib.rs` 2163-2174: the security toast and the start screen read first, so a start screen works and hands a project over during its own read). The frame then feeds the modules idle input and gates the game's pads as under a screen. The game is not told of a modal change. A press during the read does nothing, and the title says why (section 4). Once `Failed`, the input flows again: no call will ever be let in, so nothing can be ordered against it. |
| The watcher (outside edits) | would import a `disk` entry | `project_pump` (`project_engine.rs` 1826-1839) takes nothing while `start_hold` is `Some` (today it waits only while a read runs, 1830); once `Failed`, the store holds nothing of the folders to compare an edit with. An edit made during the read is imported after the release, at the pass it is taken, as any outside edit is. |
| Workers' continuations | the start's landing (`disk`, exempt: it is the landing itself); the asset library's scan (`asset_scan.rs` 51-71), which can write `Exempt::AnimReload` (`lib.rs` 2565-2567) | **No scan begins while `Reading`** (`poll_assets_async` returns after the upkeep). An anim set changed during the read is seen by the first scan after the release (second review, finding 11). Model builds that land (`pump_builds`) refresh draw state (`refresh_model_handles`, `world.rs` 2639) and journal nothing. The effects' warm-up parses and writes nothing. The save reader serves the game's `Load` (above). |
| `--run`'s loader, the script | no | Each waits at the gate before its first call. |
| The gallery worker (`taste.connect`, `lib.rs` 862) | no | It sends only the renders a taste call asked for. |
| `Engine::handle` called directly | tests only | In production, `handle` is reached through `handle_traced` (`trace_engine.rs` 284-296), from the loops' channel and the editor. A test that begins a start mount and calls `handle` before the landing meets the store hold as today, and no tick. |
| Autosave (`autosave_if_due`) | world files | It writes the world as it is, on its own wall-clock interval, and the landing changes nothing a world file holds. |

The other pumps of a pass have nothing to do before the release. No claim can exist, because no
claim call has run. Captures, playtests, studio renders and step jobs are asked for only by calls.

#### 4. A start mount that fails

- **What can fail.** A missing folder or an unreadable file is not a failure: the files land, as
  empty or as held (`project.rs` 1001-1003, 1253-1267). The start's job ends without landing when
  its worker panics (`project_engine.rs` 1187-1192), when the read refuses (1196-1201), when it is
  stopped (1203-1208, which happens only at shutdown), or when the slot no longer holds it
  (1181-1184 and 1251-1255, only after a stop). A refused offload (1163-1169) cannot end it,
  because the start's read is `Offload::engine` and is never refused (`workers.rs` 192-193, 470-472).
- **`Failed` is set in one place**: `project_mount_after`, when the hold is `Reading { landed:
  false, .. }` and the slot is free. A landing never reaches it so. The `error` is the job's
  answer. Today that answer goes to a dropped receiver (`_nobody`, 1580); the start now keeps the
  receiver and reads it with `try_recv`. Every failing arm answers the job before it calls
  `project_mount_after`. The two arms that find the slot empty leave no answer, and the error is
  then "the start's mount ended without an answer".
- **The release pump tells it, once**, from the same one place:
  - **The gate.** `StartGate::fail_mount(error)` puts the gate in a state of its own. Every
    waiting call, and every later one, is refused `start_mount_failed` with the error,
    `retry: false`, and the words "the project's folders could not be read at the start, so its
    simulation does not run: restart the engine". `Refused` gains `MountFailed(String)` and loses
    `Copy`, and `refusal` (`startgate.rs` 139) answers it. An open gate is never failed (`settle`,
    66-74), and a failed one is never opened. The waiters are refused whatever their tickets
    (section 1a): a refusal needs no order.
  - **The script.** Its run ends with that refusal. `script_run.rs` 990 maps the gate's refusals
    (`engine_starting`, `start_mount_failed`, with their words) where it now says `no_engine`. The
    script then writes its answer and asks for the stop, as after every run (1403-1409).
  - **`--run`'s loader** reports each module not loaded, with the reason (`run_modules.rs` 101,
    into `run_reports`).
  - **The hosted game.** The words go into `run_reports`, which `game_sees` hands to `Game::told`
    (`lib.rs` 2152-2158). The project shell shows them in its problems line and as a toast
    (`shell.rs` 1340-1343). A game `Load` that was kept, or one asked for later, is answered
    `start_mount_failed` (`deliver`, `Dest::Game`), and its prepared save is dropped.
  - **The trace**: `clock.held_failed` (Error), with the error and `held_ms`.
- **What the engine then does.** The hold stays `Failed`. Nothing ticks, and no call is let in.
  - **Headless with no script: it ends.** The loop's condition (`lib.rs` 3209) also reads a flag
    the pump sets. With a script, the loop does not end on its own: the script's thread asks for
    the stop after it has written its answer, so the answer cannot be lost to the exit.
  - **With a window it stays open** (a served engine, a hosted game, the start screen), so that a
    person can read why: the title, and a hosted game's problems line. It ticks nothing and lets
    no call in. Its window's input works again (the editor, the game's own menus).
    It ends when it is closed or stopped (`specula stop`, Ctrl+C). A start screen still hands a
    project over: the project opens in a new process, which does its own read.
  - **The exit.** The loop itself returns `Ok`, so `result` stays `Ok`: no crash report is written
    (`write_crash` runs only on the loop's `Err`, `lib.rs` 1035-1041), and a start screen's chosen
    project is still started again (`respawn`, which runs only on `result.is_ok()`, 1100-1104).
    The failure is returned last, where `run_with` now returns `result` (1109): `Err` with the
    error when the hold ended `Failed`, after the respawn and in place of the `--strict-budget`
    error (1105-1108). The build row changes that end of `run_with` and nothing else of the exit.
    What each caller of `run_with` does with it (it has two: `run`, `lib.rs` 518-520, and
    `run_game`, 523-525):
    - **`specula`** (`main.rs` 9-14), and so a served engine, `--headless`, the start screen and a
      `--script` run: prints "specula: {error}" to standard error and exits 1, as a failed start
      does today. The words go only to standard error: a person at the window has read them in
      the title (above) before closing it.
    - **A hosted game's `main`**: `sepulcra-app` (`games/sepulcra-app/src/main.rs` 9-14, through
      `sepulcra_app::run`, its `lib.rs` 46-52) prints "sepulcra: {error}" and exits 1;
      `crates/specula/examples/model_stress.rs` 150-155 prints "model_stress: {error}" and exits
      1. Neither needs a change.
    - **`specula run`** (`run_in`, `launch_run.rs` 1104) reads the engine's answer file and not
      its exit code (1287-1321): the script's answer `start_mount_failed` makes the command exit 1
      with that error. Only when no answer was written does it say `no_answer` with the engine's
      last words. **`specula check`** gives that run's line `ok: false` with the error
      (1037-1056: the error at 1055).
    - **`specula open` and `new`** return once the engine is listed (`launch_run.rs` 660-668),
      which is before its read ends: they report an engine serving, and its first call is
      refused `start_mount_failed`.

    No caller needs to change; the build row touches `run_with`'s end only.
- **Not ended by time.** A release on a timer would make tick 1's store depend on the disk, which
  is the fault itself. The read is bounded by the store's limits: the walk stops at 20,000 entries
  (`project.rs` 67, 69), and the landing takes at most three times found/`LANDING_SLICE` passes,
  plus two (`project_engine.rs` 196, 1275-1300). The read begins again only when the world is
  replaced while it runs (`project_mount_again`, 1230-1238). Nothing replaces the world before the
  release, since no call is let in and the game's `Load` is finished by the release itself, so the
  hold is one read and one landing. A caller's wait is bounded by the gate's own 120 s
  (`engine_starting`, `retry: true`).
- **A person at the window.** While `Reading`, the title begins "Reading the project's files".
  While `Failed`, it begins "The project's files could not be read at the start: {error}; restart
  the engine". The words come from a function of the hold, beside `security_title`
  (`inputguard_engine.rs` 350), and go first in the title, as that one's do (`lib.rs` 3037-3052).
  They give no count of files: nothing counts them while the worker reads (finding 8).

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

An agent's `project_mount` mounts one module while the world is live, and holds nothing: holding
a swarm's clock for one agent's module would stop every other agent's run. Its calls are held by
the store as today (`store_use`, `store_hold`, `pump_store_held`, unchanged). The start's read
never meets that hold, because no call reaches the engine before its landing.

- **Elementa is safe.** A module mount's files are `modules/<crate>/...`, and only its
  `Cargo.toml`, top-level `.json` files and `src/**.rs` (`project_tools.rs` 762, `project.rs`
  709-714). A landing displaces only the project's own kinds (`project.rs` 552, `is_own` 325), and
  `elements.json` is not one of them. So no later mount writes or removes the file Elementa reads.
- **Timelines are not, today** (Q4). A hosted game's requests are kept while *any* mount is busy
  (`timeline.rs` 927, 933), while the world ticks, so a cutscene asked for during a module mount
  begins at a tick set by the worker. Build row 4 keeps them only while the start's hold is
  `Reading`.
- An outside edit of `elements.json` is imported by the watcher as a `disk` entry at the tick it
  is taken (`project_engine.rs` 1637): an input, recorded with its tick. This text does not change
  it.

#### 7. The guard's rows

`tests/mount_hold_guard.rs` 57-74 has a row for `timeline.rs` and none for `elementa.rs`, whose
four `.files()` sites are therefore counted and listed nowhere:
`every_path_to_the_store_is_classified` fails on this branch today (second review, finding 4).
The guard counts call sites per file and reads no class; a class's words are for the reader, so
each path is named in them.

- `elementa.rs`, a new class `AfterStart(&str)`: "read only after the start's files are in the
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

#### 8. What a caller sees, and what goes

- **A call sent before the release** waits at the gate, with no deadline running. It is answered
  after the release, against the landed store and the file's config. Past 120 s it is answered
  `engine_starting` (`retry: true`) with nothing applied; after a failed read, `start_mount_failed`.
  There is no `held` field and no `mount_landing` answer at the start: no call is answered during
  the hold.
- **The order of waiting calls: what the gate orders.** Calls reach the engine's channel in the
  order their threads reached the gate, whatever the read's length (section 1a). Two callers who
  send 4 s apart are queued first then second after a read of 8 s (both
  waited; the second goes when the first has queued its call) and after a read of 3 s (the first
  is let go before the second is sent; the second, arriving while the first has not yet queued
  its call, takes a ticket behind it). Today the first case lets both go together
  (`notify_all`, `startgate.rs` 73) and their order is the operating system's; the queue removes
  that. No call sees the read's content before it has landed, and none is judged by a config the
  read's timing chose.
- **What it does not order.** Two calls that reach the gate at the same instant from two
  connections: which takes the gate's lock first is the callers' race, not a worker's, and no
  engine orders it. What a call answered on its own thread (a build, a balance sweep, the project
  tools' patching) sends later: it is let go in its turn and hands on at once, and its later
  messages are ordered by its own work, as on an open gate (section 1a).
- **One connection's calls keep their order**, as today: its requests are handled one at a time
  on its own thread (`specula-protocol`'s `server.rs` 185-187, 344-397), so its second call
  reaches the gate only after its first has been answered.
- **What goes, from the earlier texts:** `waits_for_start` and its two lists; the queue behind a
  marked call; the move of `pump_store_held` after `pump_workers`; the release run from
  `poll_saves` or inside a worker's continuation; `HOLD_WAIT` and the script's asking again (the
  script waits at the gate, which covers the start's work and the read with one 120 s); `run_modules`'
  30 s on a held load (`RELOAD_TIMEOUT`, `logic/tools.rs` 255, 1040; second review, finding 7),
  which no longer meets the start's read, since its first call waits at the gate; the `held` field
  of `time_control` and `clock.still_held`; the waits of a step, a play and a playtest's start
  inside the engine.

#### 9. Tests

Each test is driven as the start-mount tests are (`project_engine.rs`'s tests). A caller that
waits does so on a thread of its own through a `Tools` holding the gate, as `tools.rs` 3712-3760
does. Each test asserts a property, never a time. In each row of the build list, every seed must
fail its test once and then be put back.

- *A call sent before the landing is answered after the release.* `time_control {step 3}` on a
  paused clock, sent before the landing, is not seen by the engine until the release (the
  engine's channel stays empty while the caller waits). It is then answered `ran: 3` from tick 0.
- *A write let through at the release is judged by the file.* With the fixture's
  `elements.json` `{"elements": 1, "tags": {"timber": "wood"}}` and a paused clock, Bob's
  `claim_take /house/door` is sent before the landing and answered after the release. Then
  Alice's `world_set /house tags: ["timber"]` is refused `claimed`.
- *Elementa after N ticks is the same however late the mount landed.* The same fixture, with a
  thing tagged `timber` touching a thing lit by its `element` prop. Steps are queued and
  `advance_clock` is called before any worker answer is pumped, against a twin whose mount landed
  first. Both runs give the same `elementa.hash()` and `world_hash` at tick N. Under the file the
  timber burns; under the built-in config it is not a node. The fault therefore shows in every
  run, and the gate's slow-worker run (`SPECULA_TEST_WORKER_DELAY_MS`, `workers.rs` 317-325) runs
  the test again with every worker late.
- *Held time does not become ticks.* With the clock running, `last_advance` is pushed back 10 s
  during the hold. After the release and one `advance_clock`, at most one tick has run (without
  the reset, `Clock::advance` runs its cap of 8: `game.rs` 714-716, 788-790).
- *A paused engine is still paused after the release.*
- *A mount that lands inside its begin is released by the loop.* With no worker thread, after
  `project_mount_start` the hold is `Reading { landed: true }` and the gate is still closed.
  Elementa follows at the game's hz only at the pump.
- *A failed start mount refuses every call `start_mount_failed`.* The start's job is answered
  `Err(Failed::Panicked)` through `project_mount_landed`. A caller that was waiting is refused at
  once with the error, a later caller is refused at once, no tick has run, and a headless engine's
  stop flag is set.
- In `startgate.rs`, *a failed mount refuses waiting and later calls with its error, and an open
  gate is never failed.*
- *The live checks.* `new_project_check` (`native.rs` 382-384: a step after the start has
  `ran > 0`), and the checks that play `specula run --ticks N` and pin its states. They are run on
  the line after row 1b; they are not seeded here.

**The queue's tests (row 1a).** The wrong order is made to appear in every run of a seed, not by
luck: the first waiter's thread is held after its wait returns and before it queues its call,
and the test lets it go only on an event that happens under one of the two codes and never under
the other. Each test asserts the order of what was queued, never a time.

- *Two waiters are queued in their order of arrival after a long read* (`startgate.rs`). Thread A
  waits; when `waiting()` reads 1, thread B waits; when it reads 2, the gate opens. A's `Passed`
  returns and A blocks on a channel the test holds. The test lets A go when B has pushed its
  mark to a shared list, or when `turns_waited` has moved (B woke with the gate open and found it
  was not its turn). Then A pushes and drops its `Passed`. Asserted: the list is A, B. *Seed:*
  `notify_all` with no tickets (`wait` returns as soon as the gate is open). B then never waits
  for a turn, so the only event is B's push, made while A is held: the list is B, A in every run.
- *A call that arrives while the queue drains goes after the waiters* (the short read, the same
  test's second case). A waits; the gate opens; A's `Passed` returns and A is held as above; only
  then does B call `wait`. With the fix B finds `open` false, takes a ticket and `turns_waited`
  moves. *Seed:* the fast path set at the release (`open()` stores `open` true whatever is
  outstanding). B returns at once and pushes while A is held: B, A in every run.
- *A waiter that gave up does not block the next* (`startgate.rs`). A waits with a limit of 1 ms
  and is refused `Slow`, its thread joined; B then waits with a limit of 5 s; when `waiting()`
  reads 1 the gate opens. Asserted: B passes. *Seed:* the skip removed from `open()` and
  `hand_on`. `serving` then stays on A's ticket and B is refused `Slow` at its own limit, in every
  run (nothing else moves `serving`).
- *A dropped `Passed` hands on* (`startgate.rs`): A and B wait, the gate opens, A's `Passed` is
  dropped in the statement that receives it (as the loader and the script drop theirs), and B,
  with a limit of 5 s, passes. *Seed:* the drop does nothing. B is refused `Slow` at its limit, in
  every run. This is what the loader and the script rely on (section 1a); the `specula run`
  live checks hold the script after row 1a, unseeded.
- *Through `Tools::call`, the hand-on comes after the send* (`tools.rs`, beside 3712-3760, with
  the same stub engine that records each request's session). Two sessions on two threads, A's
  call held by a test hook of `Tools` (`#[cfg(test)]`, called between the gate and the routing,
  blocking for A's session only), released on B's request reaching the stub or `turns_waited`
  moving, as above. Asserted: the stub saw A, then B, for the long read (both waiting when the
  gate opens) and the short one (B sent after the release, while A is held). *Seed:* the
  `Passed` dropped in `await_start`, before the send: B is queued while A is held, B, A in every
  run. A second case: A's call refused before any send (an unknown argument), then B's: B is
  answered (seed: the local of `Tools::call` that empties the slot removed; B is refused
  `engine_starting` at its 120 s).
- *Unchanged:* the three tests of `startgate.rs` that exist today (`an_open_gate_holds_nobody...`,
  `opening_lets_every_waiting_call_through`, `a_start_that_fails_releases_every_waiting_call_at_once`)
  hold what they hold today; the one change is in form, since `wait`'s `Ok` is now a `Passed`
  (their comparisons with `Ok(())` become `is_ok()`). `tests/start_fail.rs` does not change: it
  reads `waiting()`, which still counts
  the calls at the gate, and a failed gate refuses every waiter at once, whatever its ticket. In
  `tools.rs` 3712-3760, the direct call of `await_start` (3750) now gets a `Result` and is read as
  one.

The order of two calls that reach the gate at the same instant is not tested: the gate does not
order it (section 8). Pins
across a start: none was found to move. The fourteen tests that begin a start mount
(`project_engine.rs` 1958, 2932, 2957, 3004, 3043, 3102, 3169, 3196, 3256, 3267, 3387, 3465,
3539, 3572) run no tick before the landing (first review), and they now reach the release through
`project_mount_landed_now`. Elementa's engine tests begin no start mount, and no replay file is
committed.

#### 10. Cost

- **A small project** (Sepulcra's 113 asset files; a `specula new` project's few dozen). When its
  read ends during the engine's own start, its landing is one pass (fewer than `LANDING_SLICE/2`
  files: `project_engine.rs` 1295-1302) and the release follows in that pass. A call then waits
  about one pass longer than today. The engine's own start is seconds long, and 20 to 40 s with the
  validation layer (`ORIENTATION.md` 488-489).
- **The one measured large project** (3,855 files: `project.mounted`'s `ms`, `ORIENTATION.md`
  479-482, release build) took 10.7 s and 9.3 s at a first start on a cold disk, and 1.9 s and
  2.2 s at a second. That time runs from the begin to the landing. A call waits that long, less
  the start-up it overlaps.
- **Tokens.** A waiting call costs none. Today a project call sent during a start's read is
  answered `mount_landing`, to be tried again; that answer is no longer given at the start. The
  first-hour figures (`LEVERAGE.md`) were measured on small `specula new` projects, which are of
  the first kind: none should move by more than a pass. M1 measures them.
- **Nothing blocking moves onto the engine thread** (rule 15). The waits are on connection
  threads. The release does today's work at another moment: the parse of `elements.json` that
  tick 1 does today, `finish_load`, and `project_mount_after`. The read stays the worker's
  (`mount_work`, `project_engine.rs` 300-313), and the landing stays in slices.
- **The queue** (section 1a). Once it has drained, a call costs one atomic load, as today. While it
  drains, each waiter waits for the one before it to queue its call: a parse and a channel send,
  or nothing at all for a call answered on its own thread, which hands on at its route's entry.
  The longest any waiter is held this way is the work a call does between the gate and its first
  send (`call_engine`'s argument handling; `ReviewRoots` is sent before any evidence is copied).
- **M1** (a measurement, not code), after row 1b: `clock.released`'s `held_ms`, and the first
  call's wait from the shell, over three warm starts each of `sepulcra-app --headless` and a
  `specula new` project, release build.

#### Build list

One item for one coder, in this order. Each test names its seeded fault, which must make it fail
once and be put back. "The line" is the branch after the row is merged and gated.

Row 1 is split in two. Held to the release, it already touched six files and two guards with
ten tests; the queue adds a type, a thread-local slot through `Tools`, and five tests with
hooks of their own. The queue is correct and testable on its own while the gate still opens as
the loop begins: today the calls that wait for the engine's start are let go together, and the
same tests show their order. So **1a** is the gate as a queue, and **1b** the gate held to the
release, built on it.

1a. **The gate as a queue** (section 1a).
   - *Files:* `startgate.rs`: `Queue` (`next`, `serving`, `given_up`, `waiting`; `turns_waited`
     for tests), `Passed` and its drop, `hand_on`, `wait` on `&Arc<StartGate>` returning
     `Passed`, `open()` storing the fast path only with no ticket outstanding, the skip, the
     module's documentation. `tools.rs`: `await_start` returning `Result<Passed, ToolOutput>`;
     the slot `PASSING` filled in `Tools::call` and emptied by a local of it on return or unwind,
     in `send` and `post` after `to_engine.send`, and at the entry of each route answered on the
     caller's thread in `call_engine`; the test hook between the gate and the routing.
     `run_modules.rs` 101 and `script_run.rs` 990: unchanged (each drops its `Passed` in the
     condition), with a comment that says why it must stay so; `script_run`'s `run` takes the
     gate as `&Arc<StartGate>`.
   - *Tests and seeds:* the five of section 9's "The queue's tests", each with its seed there;
     the three tests of `startgate.rs` and the one of `tools.rs` 3712-3760 in their new form;
     `tests/start_fail.rs` as it is.
   - *Waits for:* nothing.
   - *The line after it:* calls that wait for the engine's start reach its channel in the order
     they reached the gate; a call after the queue drained costs one atomic load; the gate still
     opens as the loop begins (`starting.done()`, `lib.rs` 1028); the `specula run` checks pass.
1b. **The gate held to the release.**
   - *Files:* `startgate.rs`: `fail_mount`, `Refused::MountFailed`, the refusal. `lib.rs`:
     `start_hold`, `StartHold`, the engine's gate; the check in `advance_clock_ticks`;
     `start_release_pump` before `advance_clock` in both loops; `starting.done()` removed and
     the gate failed after the loop; the headless stop flag; `run_with`'s `Err` on `Failed`,
     returned last (after the respawn: section 4).
     `project_engine.rs`: the hold set before the begin, and `Failed` on `None`; the start's
     receiver kept; the landing that marks itself; `Failed` in `project_mount_after`; the
     release's steps 2, 3, 5 and 6; `project_mount_landed_now` calling the pump. `elementa.rs`:
     `Host::follow_now`. `script_run.rs` 990 and `run_modules.rs` 101: the gate's refusals
     mapped. `tests/mount_hold_guard.rs`: `Class::AfterStart` and the `elementa.rs` row (its
     `restore` clause as before row 3). `tests/wholesale_guard.rs`: a row for the new field (it
     holds no ids).
   - *Tests and seeds:* a call before the landing is answered after the release (seed: the gate
     opened when the loop begins, as today: the step is answered `ran: 0`); a write let through
     at the release is judged by the file (seed: step 3 dropped); Elementa the same however late
     (seed: the hold's `return` deleted); held time (seed: step 2's `last_advance = now`
     dropped); still paused (seed: the release calls `clock.set_paused(false)`); landed inside
     the begin (seed: the landing runs the release itself); a failed mount refuses (seeds: the
     pump opens the gate on `Failed`; the stop flag not set); the gate's own test (seed:
     `fail_mount` settles `Open`); `every_path_to_the_store_is_classified` (seeds: the row
     dropped; a fifth `.files()` added in `elementa.rs`); a script's mapped refusal (a pure test;
     seed: `no_engine` put back).
   - *Waits for:* row 1a.
   - *The line after it:* no call reaches the engine before the release, and no tick runs; the
     guard passes; a failed read fails the gate, a headless engine ends, and a script's run says
     `start_mount_failed`; the calls that waited for the read reach the channel in their order of
     arrival, however long it took; `new_project_check` and the `specula run` checks pass. Not
     yet: the
     window's input, the watcher and the asset scan before the release (row 2); the game's `Load`,
     still finished by `poll_saves` as today, a worker race this row neither makes nor removes;
     the title and `Game::told` (row 3).
2. **Nothing else writes before the release.**
   - *Files:* `lib.rs` (`game_frame`: the input cleared after the start screen while `Reading`,
     the modules idle, the pads gated); `project_engine.rs` (`project_pump`); `asset_scan.rs`
     (`poll_assets_async`).
   - *Tests and seeds:* the window's input reaches only the start screen while reading (the
     clearing is a method of its own that the test calls; seed: it clears nothing); an outside
     edit during the read is imported after the release (seed: `project_pump`'s check dropped); no
     asset scan begins while reading (seed: the check dropped).
   - *Waits for:* row 1b. *The line after it:* the table of section 3 holds for every path in it.
3. **The hosted game at the start.**
   - *Files:* `save_tools.rs` (`poll_saves` leaves a `Dest::Game` load unfinished while the hold
     is `Some`; its finish as step 4; `start_mount_failed` to the game while `Failed`); the pump
     waits for a game load still reading; `lib.rs` (the title's words; the failure into
     `run_reports`); `tests/mount_hold_guard.rs` (the `restore` clause).
   - *Tests and seeds:* a game load during the hold restores against the landed file, in two
     cases (first review, finding 8): the save's config equal to the file's (no `differs` note),
     and not equal (the note, and `restarts` 0 after tick 1). Seed: finish the load at once in
     `poll_saves` (the second case then has `restarts` 1). A game load still reading at the
     landing holds the release until it returns (seed: release whatever the load does). The title
     says reading or failed (a pure function of the hold; seed: it returns `None`). A failed start
     is told to the game (a test game that records `told`; seed: nothing pushed into
     `run_reports`).
   - *Waits for:* row 1b. *The line after it:* no save is restored against a store without the
     project's files; a person at the window is told why nothing moves.
4. **(Q4) The timelines' keep at the start only.** `timeline.rs` 927 and 933 ask whether the
   start's hold is `Reading`, not `slot.is_busy()`. Once `Failed`, they are served (nothing more
   will land). Test: a game timeline asked for during a module mount starts before the next tick.
   Seed: put `is_busy()` back. *Waits for:* row 1b. *The line after it:* a module mount no longer
   delays a game's cutscene.
5. **The documents.** The table under "What a mount holds" says that the start's read holds every
   call at the gate. EFFECTUS.md's paragraph on the config (1041-1050) gains: "the start's file
   is in the store before tick 1, and Elementa follows it before any call is let in (WORKERS.md,
   'The start mount lands before tick 1')". `timeline.rs` 901-913's caveat is rewritten. This
   section's status is updated. *Waits for:* rows 1a to 4. *The line after it:* the texts say what
   the code does.
- **M1**, after row 1b (section 10).

#### Questions, as answered by the lead (2026-12-11)

- **Q1. Every start mount holds, or only a project's?** Every one. A project-less start has no
  `elements.json`, but its game's timeline requests at the start have the same fault, and one rule
  is simpler to hold than two. The cost is the read of an assets folder at every start, which in a
  large working folder stops at 20,000 entries (`project.rs` 67, 69).
- **Q2. Does a script wait past 25 s?** No retry is needed: the script waits at the gate like any
  call, before its first call, for up to 120 s that cover the engine's start and the read
  (`script_run.rs` 990). A read slower than that ends the run with `engine_starting`, and the run
  never plays without the project's files.
- **Q3. A failed start mount?** It fails the start. The gate is failed with `start_mount_failed`,
  and every waiting call and every later one is refused at once. A headless engine ends. An engine
  with a window keeps it, ticks nothing, says why in its title (and in a hosted game, in its
  problems line), and ends when it is closed (section 4).
- **Q4. The timelines' keep during a module mount?** Kept only while the start reads (build
  row 4).
- **Q5. The fire rule before tick 1.** Elementa follows the file at the release (step 3), and no
  call is judged before it, because none is let in.
- **Q6. A load during the hold.** The game's forced `Load` is deferred to the release (step 4). An
  agent's `save_read` waits at the gate like any call.
- **Q7. Do calls of different connections keep their order across the read?** Yes: the gate is a
  queue (section 1a, build row 1a). Woken all at once, their order would be set by the read's
  length.
- **Q8. A person's presses while the project is read?** They do nothing, and the title says the
  project is being read (section 3, the window's input), so that a person's edit and an agent's
  waiting write never land in an order set by the read's length.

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

