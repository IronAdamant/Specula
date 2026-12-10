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

Status: written 2026-12-10 from the lead's decision; not reviewed; nothing built. Line numbers
are of `m6-elementa-engine` at `9cf71d0d` (files under `crates/specula/src/` unless named).

**The fault.** Elementa follows the project's `elements.json` from the store (`elementa.rs`
1242-1284, `follow_file`, called first in every tick: 1559), and only the start's mount brings
that file into the store (the root mount maps it: `project.rs` 716-721; the mount is begun in
`run_with`, `lib.rs` 837, `project_engine.rs` 1568-1585). The mount reads the disk on a worker
and is taken in on the engine thread, a slice a pass, when the worker's answer is pumped
(`project_engine.rs` 1178-1226 and 1248-1303). Meanwhile the clock runs: the headless loop runs
`advance_clock` after every request (`lib.rs` 3260), before that pass's `project_landing_pump`
(3275), and the window's loop runs it every frame (3030). So the tick at which Elementa first sees
the file is a worker's timing: a fire lit at tick 0 burns under the built-in materials until the
file lands, then Elementa starts again from the world (`elementa.restarted`, 1261-1268). No replay
runs Elementa from the journal, and a re-run does not land at the same tick. `timeline.rs`
901-913 says the same of a hosted game's timelines, and `tests/mount_hold_guard.rs` classes that
place `Kept`.

**The decision: hold the clock until the start mount has landed.** The alternative offered by
slice 9's builder was to skip `follow_file` while the mount is busy, record in Elementa's hashed
state the tick it began, and accept that re-runs differ. It is rejected: the owner's rule of
2026-11-12 (AGENTS.md, "The gate": "No result may depend on when a worker thread runs. The engine
thread has the result or does the work itself") is about results, and the tick at which fire
begins, the state it reaches and the hash it records would be results of the worker's timing.
Recording the tick makes the difference visible but does not remove it. Holding the clock makes
tick 1 the first tick in every run, and the project's store is in place before it, whatever the
worker took.

#### 1. What "holds its clock" is

- **Which clock:** the fixed-tick simulation clock only. No tick runs: no game tick, module tick,
  Lex run, timeline step, navigation, physics or Elementa (all inside the tick loop,
  `lib.rs` 1885-1973). Frames, the window, the game's interface and every tool call go on.
- **A state of its own, on the `Engine`, never the clock's `paused`.** `--paused` sets
  `Clock::paused` once the game has started (`lib.rs` 1014-1016). That flag is also moved by
  `time_control` (3665-3671), the hosted game's own wish (`set_game_clock`, 2115-2125), a
  playtest (`playtest_engine.rs` 746-756), a script (`lib.rs` 999, 2090-2092) and the input
  monitor's swarm pause (`inputguard_engine.rs` 172, 185). A paused clock still runs queued steps
  (`game.rs` 780-784), and the `Clock` is replaced whole for a hosted game after the mount has
  begun (`lib.rs` 840). The hold is therefore a field of the engine, `start_hold:
  Option<StartHold>`, with `StartHold::Reading { since, job }` and `StartHold::Failed { since,
  error }` (section 3). Nothing that sets `paused` touches it. A person's or an agent's
  `time_control resume` during the hold changes `paused` and runs no tick. The release does not
  touch `paused`: an engine started `--paused` is still paused after the landing.
- **The mechanism is the navigation load's**, which already holds the clock in a state of its
  own (`lib.rs` 1870-1881: while `nav.loading()`, `last_advance` is moved to now and the advance
  returns before `clock.advance`, so held time never becomes ticks). The start hold is one more
  check in `advance_clock_ticks`, after the navigation block (so that a loaded world's navmeshes
  go on building in slices while the mount reads) and before `self.clock.advance` (1882): while
  `start_hold` is `Some`, `last_advance` is set to now and the function returns. Queued steps
  stay queued. Every tick in the engine passes through that one place: `advance_clock` is its
  only caller (1858), and `advance_clock`'s callers are the two loops (3030, 3260), a
  `time_control` step (3676), a script's play (2095) and a playtest's `run_ticks`
  (`playtest_engine.rs` 765). `Clock::finish_tick` is called nowhere else (`lib.rs` 1955).
- **Where it is set:** in `project_mount_start`, before `project_mount_begin` (`project_engine.rs`
  1582). It is set before the begin because a begin whose read cannot be offloaded ends the job
  inside the same call (1163-1169). No tick can come before it: `Engine::new` makes the clock at
  tick 0, `run_with` begins the mount (`lib.rs` 837) before `start_game` (1012) and before the
  loop (1028-1031), and every call that could step the clock waits at the start gate until
  `starting.done()` (1028), `--run`'s builds and `--script`'s run included (872, 917).
- **Where it is released:** in `project_mount_land` (1307-1355), for the start's ask
  (`ask.start.is_some()`), after `project_import_as` has committed the files (1326) and before
  `project_mount_after` (1354). This is on the engine thread, in the pass that lands the mount,
  with no tick between: ticks run only in `advance_clock`. The held calls are handled by
  `pump_store_held` in the same pass (3013, 3276). The kept timeline requests are served by
  `project_mount_after` (1389-1393). The first tick runs after both.

#### 2. Every way an engine starts

Every engine started by `run_with` has a start mount: the assets root is always mounted (`lib.rs`
837, `project_engine.rs` 1571), and a project's root is mounted beside it. **Every start mount
holds the clock** (open question Q1 below), not only a project's.

| How it starts | Start mount | Clock held | Released |
|---|---|---|---|
| `--project DIR` with a window | assets and root (`elements.json`, `game.json`, notes) | yes | at the landing |
| the same, `--headless` | the same | yes | at the landing |
| `--run`, `--run-as-is` | the same | yes | at the landing. The modules are built and loaded by `run_modules` once the loop runs (`lib.rs` 866-874); a load is a call and is not held. Whether they load before or after tick 1 is the build's timing, as today: a served engine's run is not reproduced, a script's is |
| `--script FILE`; `specula run FOLDER --ticks N`; `specula check` | the same (`run` starts `--project F --script`: `launch_run.rs` 1186; `check` plays each run as `run` does: `run_checks.rs` 4) | yes; the script's clock is paused besides (`lib.rs` 999), and stays so | at the landing. The script's ticks are its `time_control` plays (`script_run.rs` 861-904). A play sent during the hold is held (section 6) and runs from game tick 0 after the landing, so the run's tick 0 is the game's tick 0 and the count of N starts after the landing. The script sees nothing different but a later first answer |
| a hosted game (`sepulcra-app`, `run_game`) | assets only: Sepulcra has no project marker, so `project` is `None` (`lib.rs` 626, `launch_engine.rs` 163-168) and no `elements.json` can come | yes | at the landing. Its intro's request, made at its start, is still kept and served by the landing (`timeline.rs` 914-935; section 5) |
| the start screen (`--launcher`, or no argument) | the working folder as assets (`lib.rs` 686) | yes: an empty world, nothing ticks of note | at the landing. A project handed over restarts the executable on it (`launch_engine.rs` 205-207), whose own start mount holds it |
| an engine with no project and no game | assets only | yes | at the landing |
| `--world NAME` | as above | yes | the world is loaded before the mount begins (`lib.rs` 779-816 before 837), so the mount never reads again for it. Its navmeshes hold the clock as well (`lib.rs` 1870-1881): the clock runs when both are done |
| a save restored at start | there is no flag that restores a save at start. A save can come during the hold from `save_read` or from the hosted game's `Load` request (`shell.rs` 843, `save_tools.rs` 1302) | yes | the load finishes after the landing (section 5) |

The project-less rows cost a hold of an assets folder's read. Sepulcra's is 113 files. They gain
that a game's timeline asked for at its start begins at the same tick in every run.

#### 3. A start mount that fails or never lands

- **What can fail.** A folder that is missing is not a failure: `--project` refuses a missing
  project before any engine exists (`lib.rs` 625), and a missing assets folder or subfolder is
  listed as empty (`project.rs` 1001-1003). An unreadable file lands as a file that could not be
  mirrored (the read's `Err`, `project.rs` 1253-1267: `project_list` shows it held). The
  mount lands, and a re-run reads the same unreadable file, so it is no failure of the
  mount. An unreadable `elements.json` leaves Elementa on its built-in config, as today.
  The start's job itself ends without landing only if the worker's job fails
  (`Failed::Panicked`, `project_engine.rs` 1187-1192), the pool refuses the offload (1163-1169),
  or the read is stopped (1203-1208; only `project_mount_stop` at shutdown stops the start's, and
  the start's job cannot be cancelled by anyone: 248, 1360-1362).
- **Chosen: the engine does not tick, and says why.** The hold becomes `Failed { error }`, with
  the answer the job was given (today that answer goes to a dropped receiver, `_nobody`, 1580,
  and is lost). Released instead, ticks would run on a store without the project's files. A
  script would print a run that is not the project's, and a person's game would run without its
  `elements.json` and notes. An engine that will not tick loses nothing: the world can still be
  edited, looked at and saved. The remedy, a restart, is the same either way, since nothing
  mounts the start's folders again. What each caller is told:
  - `time_control` (every op) answers with `"held": {"why": "start_mount_failed", "error": ...}`;
    a step or a play is refused `start_mount_failed` (not retryable) with the same `error` and
    the message "the project's folders could not be mounted at the start, so its simulation
    does not run: restart the engine". A playtest's start gets the same answer.
  - A script's run ends with that refusal as its answer (`script_run.rs` 448-455 passes a tool's
    error through as the run's refusal, code and all).
  - The trace: `clock.held_failed` (Error) with the error and `held_ms`.
- **What bounds it.** The engine never releases the hold by time: a release on a timer would make
  tick 1's store depend on the disk's speed, which is the fault. The work is bounded by the
  store's limits: the walk stops at 20,000 entries, the reads at the store's room, and the
  landing takes at most three times found/`LANDING_SLICE` passes plus two (a slice a pass, the
  take begun again at most twice: `project_engine.rs` 196, 1275-1300). Only a disk that never
  answers keeps it reading. It is never silent:
  - `clock.held` (Info) when it is set;
  - `clock.still_held` (Warn) once, when it has lasted `APPLY_DEADLINE` (25 s, `tools.rs` 98),
    with the mount's job and the files looked at;
  - `time_control` and the orientation say it (`orient.set_mounting`, 1584);
  - every held call is answered within its deadline (`mount_landing`, retryable, 500-517).
  A person stops the engine as always (Ctrl+C, `specula stop`), and the shutdown stops the
  mount (`project_mount_stop`, 1137-1146).

#### 4. Mounts that are not the start's

An agent's `project_mount` mounts one module, and any mount while the engine runs is live. These
are not held: the world is live, and holding a swarm's clock for one agent's module would stop
every other agent's run.

- **Elementa is safe.** A module mount's files are named `modules/<crate>/...` (`project_tools.rs`
  762) and are only its `Cargo.toml`, top-level `.json` and `src/**.rs` (`project.rs` 709-714),
  so it never writes `elements.json`. A landing displaces only the project's own kinds
  (`Displace::of`, `project.rs` 552; `is_own`, 325), and `elements.json` (`FileKind::Elements`)
  is not one, so a module mount never removes it. The file Elementa reads is the same before and
  after any later mount. The re-read after a world replaced (`project_mount_again`, 1230-1238)
  is the same job: at the start it is still held.
- **Timelines are not, today.** A module mount cannot bring or displace a timeline either
  (`FileKind::Timeline` is not an own kind). But a hosted game's timeline requests are kept while
  *any* mount is busy (`timeline.rs` 927, 933) and served when it lands, while the world ticks.
  So a cutscene asked for during an agent's module mount begins at a tick set by the worker's
  timing. The keep guards nothing there. Q4 proposes keeping only while the start's mount is
  busy.
- Not a mount: an outside edit of `elements.json` is imported by the watcher as a `disk` entry at
  the tick it is taken (`project_engine.rs` 1637). That is an input recorded in the journal with
  its tick, as an agent's write is, and this section does not change it.

#### 5. The places the guard already classes

- `timeline.rs`, `Kept`, **stays, with its reason changed.** The start's hold removes the ticks
  between a request and the landing, but the requests are still made then: a hosted game asks for
  its intro at its start (`start_game`, `lib.rs` 1012, runs while the mount reads) and its frames
  run during the hold. Served then, `timeline_load` would read a store that is not yet the
  project's (`not_found`, or the store as it was). So the keep is still needed. Its row reads:
  `Kept("timeline_load: an agent's timeline tools are held; a hosted game's requests made during
  the start's hold are kept and served by the landing, before tick 1")`. The caveat in
  `timeline.rs` 908-912 and in the table above ("one that does not sees its cutscene begin
  later") no longer holds for the start. It holds for a module mount until Q4 is decided.
- `elementa.rs`, its four reads. The guard gives one class to a file:
  - `follow_file`, two reads (1243, 1247): reached only from `Host::tick` (1559), that is only
    inside a tick. No tick runs while the start's mount is busy, and no later mount changes the
    file (section 4). None of the guard's classes says that, so the guard gains
    `Ticked(&str)`: "read only inside a tick; no tick runs while the start's mount reads and
    lands (the clock's hold), and no other mount can change what it reads".
  - `restore`, one read (2010): reached only from `finish_load` (`save_tools.rs` 1042), which
    `save_read` and the game's `Load` reach. These are `ReadAgain` in `store_use` (113): a load
    hands the store to the next world. During the start's hold the save's read on its worker may
    finish before or after the mount lands. Restored against a store without `elements.json`,
    the save's simulation is started again at the first tick when the file then differs from the
    save's config (`follow_file`, 1259-1268). Restored after the landing, the save's config runs
    until the file changes (2015-2023). That is a worker's timing again. So **a load whose read
    returns while the start's hold is `Reading` is finished after the landing**: the prepared
    save is kept on the engine side (one load at a time already: `save_read_busy`, 881), and
    `finish_load` runs when the hold is released, before tick 1 (Q6). Then the read is held in
    effect.
  - `info_json`, one read (2056): reached only from `elementa_info`, which `store_use` holds
    (`project_engine.rs` 112).
  - The row: `Place { file: "elementa.rs", counts: &[(".files()", 4)], class:
    Ticked("follow_file (2): read only inside a tick, and no tick runs while the start's mount
    reads and lands; no other mount writes or displaces elements.json; restore (1): reached
    only from finish_load, which waits for the start's landing; info_json (1): elementa_info is
    held (store_use)") }`.
- `store_use`'s table is unchanged: whether a command waits for the start is a second question,
  asked only while the hold is `Reading` (section 6).

#### 6. What a caller sees while held

- **World writes** (`world_spawn`, `world_set`, `world_delete`, `world_batch`) are `None` in
  `store_use` (`project_engine.rs` 116-121) and are applied at once, journaled at tick 0. During a
  mount the write policy refuses only writes to the store made on the engine thread
  (`store_mounting`, 534-539: `mount_landing`, retryable); entity writes are untouched. A write is
  an outside input whose tick the journal records. The fire rule of the write policy judges by
  the config of Elementa's last tick (`elementa_share_config`, `elementa.rs` 2800-2808), which
  before tick 1 is the built-in one, whatever the mount did: deterministic (see Q5).
- **`sight_frame`** and the other sight tools render the world as it is at tick 0.
- **`time_control`:** `info` answers at once. `pause`, `resume` and `scale` are applied to the
  clock's own state at once. Every answer carries `"held": {"why": "start_mount", "job": ID,
  "ms": ...}` while `Reading` (`clock_json`, `lib.rs` 2461-2468). A **`step` or a `play` is held**
  in arrival order with the store's held calls (`store_hold`, `project_engine.rs` 471-488, which
  asks a second function, `waits_for_start`, while the hold is `Reading`). It is answered after
  the landing with its ticks run from tick 0, or `mount_landing` (retryable) past its deadline.
  It is held, not refused as navigation refuses (`loading`, `lib.rs` 3650): a refusal would end a
  script's run (`ticks_lost`, `script_run.rs` 891-899) where waiting costs it nothing, and the
  navigation's bounded wait does the work on the engine thread, which a disk read must not.
  A script asks again on `mount_landing` with `retry`, until its `START_WAIT` (120 s,
  `script_run.rs` 48) since the run began, then ends with that refusal (Q2).
- **A playtest's start is held the same way.** A playtest begun during the hold would advance 0
  ticks and stop "the clock didn't advance" (`playtest_engine.rs` 584-588).
- **The game:** `game_state` and `game_act` answer at once (a press may move the game's own wish
  for the clock; no tick runs). Its timeline requests are kept (section 5).
- **The trace:** `clock.held {why, job}` when it is set; `clock.released {held_ms, ticks: 0}`
  when it lands; `clock.held_failed` and `clock.still_held` (section 3). All are
  `trace_event!` on `ENGINE`, never prints (rule 15).
- **The start screen's hand-over** is unchanged: the handed project starts a new process, with
  its own hold (section 2).

#### 7. Determinism and the gate

What the tests assert (properties, never times):

- *The first tick sees the project's store:* a project with an `elements.json` and a lit thing,
  steps queued before the landing. After tick 1, Elementa has read the file (its `file` is the
  store's hash, `restarts` is 0, `config` names the file).
- *Elementa's state after N ticks does not depend on the worker:* the run above against its twin
  whose mount was landed first (`project_mount_landed_now`, `project_engine.rs` 1589): the same
  `elementa.hash()` and `world_hash` at tick N. The steps are queued and `advance_clock` is
  called before any worker answer is pumped, so the fault shows in every run, not only a slow
  one. The gate's slow-worker run (`SPECULA_TEST_WORKER_DELAY_MS`, `workers.rs` 317-325;
  `tools/examen/src/gate.rs` 362-363) runs it again with every worker late.
- *The hold is not `paused`:* a `--paused` engine is paused after the landing, and a `resume`
  during the hold runs no tick.

Pins across a start: none was found to move. The engine's tests that begin a start mount
(`project_engine.rs`: 1958, 2932, 2957, 3004, 3043, 3102, 3169, 3196, 3256, 3267, 3387, 3465,
3539, 3572) run no tick before landing. Elementa's engine tests (`elementa/tests/`) begin no start
mount. Sepulcra's determinism tests drive the game directly (`games/sepulcra-app/tests/
determinism.rs`). No replay or recording file is committed. `LATE_PARTS` (`playtest.rs` 64) is
about which checkpoint parts an old replay has, not ticks, and is untouched. The live checks that
play `specula run --ticks N` (`tools/examen/src/native.rs`) pin states after N script ticks. A
script's plays come after its module builds, so their first tick was very likely after the
landing already. Rerunning them after the hold is built is what shows it (not run for this text).

#### 8. Cost

- **No figure exists for Sepulcra.** Its assets are 113 files. The one measured start mount
  (`project.mounted`'s `ms`, `ORIENTATION.md` 479-482, release build) read 3,855 files: 10.7 s and
  9.3 s at a first start on a cold disk, 1.9 s and 2.2 s at a second. On that project the clock
  is held that long. What measures it: the `held_ms` of `clock.released` (and `project.mounted`'s
  `ms`) over three warm starts of `sepulcra-app --headless`, release build, and of a `specula new`
  project. Measured once the hold is built (M1 below).
- **Nothing blocking moves onto the engine thread** (rule 15). The hold is a check of a field in
  `advance_clock_ticks`. The read stays the worker's (`mount_work`, `project_engine.rs` 300-313),
  the landing stays in slices (1248-1303), and the held calls are handled as the store's are.
  The engine thread never waits for the worker: it goes on serving frames and calls.

#### Build list

One item for one coder, in this order. Each test names its seeded fault, which must make it fail
once and be put back.

1. **The hold.** `start_hold` and `StartHold` on `Engine` (`lib.rs`), set in `project_mount_start`,
   checked in `advance_clock_ticks` after the navigation block, released in `project_mount_land`
   for the start's ask; `Failed` recorded by each arm that ends the start's job without landing
   (1163-1169, 1187-1192, 1203-1208); the trace events of section 6. A row for the new field in
   `tests/wholesale_guard.rs` (it holds no ids). Tests, in `project_engine.rs`'s tests:
   - `the_first_tick_reads_the_starts_elements_file`. Seed: delete the hold's `return` in
     `advance_clock_ticks`.
   - `elementa_after_n_ticks_is_the_same_however_late_the_mount_landed`. Seed: the same.
   - `a_paused_engine_stays_paused_and_a_resume_ticks_nothing_until_the_landing`. Seeds: the
     release calls `clock.set_paused(false)`; the hold is kept as `Clock::paused`.
   - `a_failed_start_mount_holds_the_clock_and_says_why` (the start's job answered with
     `Err(Failed::Panicked)` through `project_mount_landed`). Seed: release the hold on failure.
2. **The callers' answers.** `waits_for_start` (`Time(Step | Play)`, a playtest's start) asked by
   `store_hold` while `Reading`. `start_mount_failed` for those while `Failed`. `held` in
   `clock_json`. `script_run`'s play asking again on `mount_landing` within `START_WAIT`. Tests:
   - `a_step_during_the_hold_is_answered_after_the_landing_with_its_ticks`. Seed: leave `Step`
     out of `waits_for_start`.
   - `a_playtest_begun_during_the_hold_runs_from_the_landing`. Seed: leave the playtest out.
   - In `script_run.rs`, a pure test of the retry decision. Seed: no retry.
   - The test of item 1 on failure, extended to a step's answer. Seed: answer the step
     `mount_landing` instead.
3. **Elementa's load and the guard's rows.** `finish_load` waits for the landing while the hold is
   `Reading` (`save_tools.rs`). `Class::Ticked` and the `elementa.rs` row in `mount_hold_guard.rs`,
   and the `timeline.rs` row's new reason. The table under "What a mount holds" gains the rows of
   sections 5 and 6. Tests:
   - `a_save_loaded_during_the_hold_restores_against_the_landed_file` (no `differs` note, no
     restart at tick 1). Seed: finish the load at once.
   - `every_path_to_the_store_is_classified` (existing). Seed: drop the `elementa.rs` row.
4. **(Q4, the lead's to take or leave) The timelines' keep at the start only.** `timeline.rs` 927
   and 933 ask the hold, not `slot.is_busy()`. Test
   `a_game_timeline_asked_during_a_module_mount_starts_before_the_next_tick`. Seed: put
   `is_busy()` back.
5. **The documents.** This section's status; the table above; EFFECTUS.md's paragraph on the
   config (1041-1050) gains one line, "the start's file is in the store before tick 1 (WORKERS.md,
   'The start mount lands before tick 1')"; `time_control`'s `held` where its answers are
   described.
- **M1 (a measurement, not code):** section 8's figures, after item 1.

#### Open questions for the lead

- **Q1. Every start mount holds, or only a project's?** Chosen: every one. A project-less start
  (a hosted game, the start screen) has no `elements.json`, but its game's timeline requests at
  start have the same fault, and one rule is simpler to hold than two. The cost is the read of
  an assets folder at every start.
- **Q2. Does a script wait past 25 s?** Chosen: it asks again on `mount_landing` until its
  `START_WAIT` of 120 s. A large project's first start measured 10.7 s. A project whose read is
  slower than 120 s ends its run with `mount_landing` rather than run without its files.
- **Q3. A failed start mount: refuse to tick, or release with the failure said?** Chosen: refuse
  (section 3). For a person, the other answer is defensible: a world that runs without its
  project's files is still a world to edit. But a run on a store that is not the project's is
  what this section exists to stop, and the restart is the remedy either way.
- **Q4. The timelines' keep during a module mount** (section 4). Chosen: keep only while the
  start's mount is busy. The keep guards nothing during a module mount and costs a cutscene's
  start tick. It is item 4, separate, because it changes a path the guard did not ask about.
- **Q5. The fire rule before tick 1** judges writes by the built-in config, even after the
  landing, until tick 1 has followed the file. Chosen: leave it. It is deterministic, and fire's
  own check at the moment of taking (effectus-decisions, M1 of the third review) holds whatever
  judged the write. The alternative is Elementa following the file once at the release, before
  tick 1: also deterministic, a smaller window, and one more place that reads the store.
- **Q6. A load during the hold: deferred `finish_load`, or `save_read` held as a call?** Chosen:
  the deferral. Holding the call covers `save_read` but not the hosted game's `Load` request,
  which is not a tool call. One place, `finish_load`, covers both.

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

