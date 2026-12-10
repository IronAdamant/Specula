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

Status: written 2026-12-10 from the lead's decision; first review (`C:/lv/lanes/rev-elemtx/1/REPORT.md`):
three majors; fixed on the lead's decisions of 2026-12-11; not re-reviewed; nothing built. Line
numbers are of `m6-elementa-engine` at `9cf71d0d` (files under `crates/specula/src/` unless named).

The fix round, finding by finding. 1: the sentence about a check "at the moment of taking" is gone
(no such check exists); Elementa follows the file once at the release, and every write the fire
rule could judge waits for the release (section 6, "What waits for the start"), with the engine
thread's own writes before it listed with what judges each (section 6). 2: the waits of a step, a
play and a playtest's start are in item 1. 3: an agent's `save_read` waits as a call; only the
hosted game's forced `Load` is deferred, and it is finished by the release (section 5). 4: the
release's order is one list (section 1), and the loops are reordered so that the held calls run
before the next tick. 5: the hold carries no job; it is set before the begin. 6: `Failed` is set in
one place. 7: the script asks again on every held call, with a constant of its own. 8, 9, 13: the
tests named. 10: the window's title says it. 11: the guard's section is corrected. 12: a
`world_load` waits while `Reading`. The six questions are answered by the lead (below).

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
runs Elementa from the journal, and a re-run does not land at the same tick. The write policy's
fire rule judges a write by the config Elementa last shared (`swarm.fire`, `write_policy.rs`
510-513; `elementa_share_config`, `elementa.rs` 2803-2808), which before the first tick is the
built-in one (`Host::config`, 1232-1237): a write before tick 1 is judged without the file, one
after by it, and which of the two a write is, is the worker's timing too. `timeline.rs` 901-913
says the same of a hosted game's timelines, and `tests/mount_hold_guard.rs` classes that place
`Kept`.

**The decision: hold the clock until the start mount has landed.** The alternative offered by
slice 9's builder was to skip `follow_file` while the mount is busy, record in Elementa's hashed
state the tick it began, and accept that re-runs differ. It is rejected: the owner's rule of
2026-11-12 (AGENTS.md, "The gate": "No result may depend on when a worker thread runs. The engine
thread has the result or does the work itself") is about results, and the tick at which fire
begins, the state it reaches and the hash it records would be results of the worker's timing.
Recording the tick makes the difference visible but does not remove it. Holding the clock makes
tick 1 the first tick in every run, and the project's store is in place before it, whatever the
worker took. Holding the clock alone does not hold the writes: what waits besides the clock is in
section 6.

#### 1. What "holds its clock" is

- **Which clock:** the fixed-tick simulation clock only. No tick runs: no game tick, module tick,
  Lex run, timeline step, navigation, physics or Elementa (all inside the tick loop,
  `lib.rs` 1885-1973). Frames, the window, the game's interface and the calls that section 6
  does not hold go on.
- **A state of its own, on the `Engine`, never the clock's `paused`.** `--paused` sets
  `Clock::paused` once the game has started (`lib.rs` 1014-1016). That flag is also moved by
  `time_control` (3665-3671), the hosted game's own wish (`set_game_clock`, 2115-2125), a
  playtest (`playtest_engine.rs` 746-756), a script (`lib.rs` 999, 2090-2092) and the input
  monitor's swarm pause (`inputguard_engine.rs` 172, 185). A paused clock still runs queued steps
  (`game.rs` 780-784), and the `Clock` is replaced whole for a hosted game after the mount has
  begun (`lib.rs` 840). The hold is therefore a field of the engine, `start_hold:
  Option<StartHold>`, with `StartHold::Reading { since, landed }` and `StartHold::Failed { since,
  error }` (section 3). Nothing that sets `paused` touches it. A person's or an agent's
  `time_control resume` during the hold changes `paused` and runs no tick. The release does not
  touch `paused`: an engine started `--paused` is still paused after the landing.
- **It carries no job** (review finding 5). Who reads the job's id: the `held` of `time_control`'s
  answer and the `clock.held` trace (section 6), and a held call's `mount_landing` answer, which
  already takes it from the slot (`project_engine.rs` 513). All of them take it from
  `self.project.mounting.slot` while it is busy, so the hold need not know it, and can be set
  before the job exists.
- **`landed`** is `false` until the mount's files are imported, and `true` while the release
  waits only for the hosted game's forced `Load` begun while reading (section 5). It exists so
  that the one place that records a failure (section 3) cannot take a landed mount for a failed
  one.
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
  Without the move of `last_advance`, the first advance after a hold of 10 s would run
  `Clock::advance`'s cap of 8 ticks (`game.rs` 714-716, 788-790), not one.
- **Where it is set:** in `project_mount_start`, before `project_mount_begin` (`project_engine.rs`
  1582), as `Reading { since: now, landed: false }`. Before the begin, because the mount can land
  inside the begin: with no worker thread, `offload` runs the work and its continuation inline
  (`workers.rs` 474-480), and the whole landing, the release included, then happens inside
  `project_mount_start`; a hold set after the begin would be set after its own release and never
  end. No tick can come before it: `Engine::new` makes the clock at tick 0, `run_with` begins the
  mount (`lib.rs` 837) before `start_game` (1012) and before the loop (1028-1031), and every call
  that could step the clock waits at the start gate until `starting.done()` (1028), `--run`'s
  builds and `--script`'s run included (872, 917).
- **The release** is one function, `start_release`, on the engine thread. It runs when the start's
  mount has landed and no hosted game's `Load` begun while `Reading` is still reading (section 5):
  from `project_mount_land` (1307-1355) for the start's ask (`ask.start.is_some()`), or, when such
  a load was still reading at the landing, from `poll_saves` when its read returns (`save_tools.rs`
  1149). Its steps, in this order, with no tick between any two of them (ticks run only in
  `advance_clock`, which none of them calls):
  1. **The import** (`project_mount_land`, 1324-1332: `take_end`, `project_import_as`, and the
     clean world's `saved_revision` and `saved_seq` brought up to the landing). It is before the
     release proper. For the start's ask, `project_mount_land` then takes the job from the slot
     and answers it (1351-1352, so the slot is free for step 7), and calls `start_release` in
     place of `project_mount_after` (1354) when nothing waits for a game's `Load`; otherwise it
     sets `landed: true` and returns.
  2. **The hold ends**: `start_hold = None`, `last_advance` set to now, `clock.released`.
  3. **Elementa follows the file once**: `Host::follow_now(world, hz)`, which calls `follow_file`
     (`elementa.rs` 1242), then `elementa_share_config` (2803). From here `swarm.fire` is the
     file's config, so every held write (step 5) is judged by it, and tick 1's `follow_file` finds
     the file seen (1244) and starts nothing again.
  4. **The deferred `Load` of the hosted game finishes** (section 5), if one was kept: `finish_load`
     (`save_tools.rs` 1005), its answer delivered to the game (`deliver`, 1176) and
     `serve_game_requests`. Its `restore` (1042) reads the landed store and shares its config
     (1043), after step 3.
  5. **Nothing else is deferred to the release.** Section 6's list shows why: every write the
     engine thread makes for itself before the release is judged by no config a worker chose, and
     every call that could be is held as a call.
  6. **The held calls run**, in arrival order, from the store hold's queue. Not from inside the
     release: the release runs inside a worker's continuation (`pump_workers`, `workers.rs`
     531) or inside `project_landing_pump`, and neither has the `Server` a held call is handled
     with (`pump_store_held(server)`, `project_engine.rs` 500-502; `handle`, `lib.rs` 3296). So
     both loops are reordered, so that `pump_store_held` runs after `pump_workers` and before the
     next `advance_clock`:
     - window loop: `self.pump_store_held(server)` moves from 3013 to just after
       `self.pump_workers(Some(server))` (3018), before `schedule.frame_pump` (3020). Between it
       and `advance_clock` (3030) nothing ticks: `pump_playtests` (3026) runs only playtests
       already begun, and a held playtest's start has just run, after the release.
     - headless loop: `self.pump_store_held(server)` moves from 3276 to just after
       `self.pump_workers(Some(server))` (3281). The next tick is the next pass's
       `advance_clock` (3260).
     A release from `project_landing_pump` (window 3012, headless 3275) or from `poll_saves`
     (3010, 3273) comes before `pump_workers` in the same pass, so the held calls run in that pass
     too. A held step therefore runs its ticks from tick 0, and a held write is judged by the
     file, on a running clock as on a paused one.
  7. **`project_mount_after`** (1381-1394): the orientation, the engine thread's own deferred
     project calls, a sync asked for meanwhile, the hosted game's kept timeline requests
     (1389-1393). When the release waited for a game's `Load`, `project_mount_land` does not call
     `project_mount_after` at the landing; `start_release` calls it last.

  Steps 6 and 7 change places in the code as written: step 7 runs inside the release, step 6 in
  the loop after it. Neither runs a tick, so the order of the two decides nothing about ticks; it
  decides what a held call sees of step 7's work: a kept timeline of the game's is already
  started when a held agent's call runs, as it would be had the mount taken no time (the game asks
  at its start, before any agent's call can be handled).

#### 2. Every way an engine starts

Every engine started by `run_with` has a start mount: the assets root is always mounted (`lib.rs`
837, `project_engine.rs` 1571), and a project's root is mounted beside it. **Every start mount
holds the clock** (Q1), not only a project's.

| How it starts | Start mount | Clock held | Released |
|---|---|---|---|
| `--project DIR` with a window | assets and root (`elements.json`, `game.json`, notes) | yes | at the landing |
| the same, `--headless` | the same | yes | at the landing |
| `--run`, `--run-as-is` | the same | yes | at the landing. The modules are built by `run_modules` once the loop runs (`lib.rs` 866-874); the build's gate is a call that does not wait (section 6), and the library's load (`LogicCall::Load`) is held while `Reading`, so a build that ends during the hold loads right after the release, before tick 1. One that ends after the release loads at a tick the build's time sets, as today: a served engine's run is not reproduced, a script's is |
| `--script FILE`; `specula run FOLDER --ticks N`; `specula check` | the same (`run` starts `--project F --script`: `launch_run.rs` 1186; `check` plays each run as `run` does: `run_checks.rs` 4) | yes; the script's clock is paused besides (`lib.rs` 999), and stays so | at the landing. The script builds its modules first (`script_run.rs` 994-997), their loads held as above, then plays (1020). A play sent during the hold is held (section 6) and runs from game tick 0 after the landing, so the run's tick 0 is the game's tick 0 and the count of N starts after the landing |
| a hosted game (`sepulcra-app`, `run_game`) | assets only: Sepulcra has no project marker, so `project` is `None` (`lib.rs` 626, `launch_engine.rs` 163-168) and no `elements.json` can come | yes | at the landing. Its intro's request, made at its start, is still kept and served by the release (`timeline.rs` 914-935; section 5) |
| the start screen (`--launcher`, or no argument) | the working folder as assets (`lib.rs` 686) | yes: an empty world, nothing ticks of note | at the landing. A project handed over restarts the executable on it (`launch_engine.rs` 205-207), whose own start mount holds it |
| an engine with no project and no game | assets only | yes | at the landing |
| `--world NAME` | as above | yes | the world is loaded before the mount begins (`lib.rs` 779-816 before 837), so the mount never reads again for it. Its navmeshes hold the clock as well (`lib.rs` 1870-1881): the clock runs when both are done |
| a save restored at start | there is no flag that restores a save at start. A save can come during the hold from `save_read` (held, section 6) or from the hosted game's `Load` request (`shell.rs` 843, `save_tools.rs` 1302; deferred, section 5) | yes | the agent's after the release; the game's by the release |

The project-less rows cost a hold of an assets folder's read. Sepulcra's is 113 files. They gain
that a game's timeline asked for at its start begins at the same tick in every run.

#### 3. A start mount that fails or never lands

- **What can fail.** A folder that is missing is not a failure: `--project` refuses a missing
  project before any engine exists (`lib.rs` 625), and a missing assets folder or subfolder is
  listed as empty (`project.rs` 1001-1003). An unreadable file lands as a file that could not be
  mirrored (the read's `Err`, `project.rs` 1253-1267: `project_list` shows it held). The
  mount lands, and a re-run reads the same unreadable file, so it is no failure of the
  mount. An unreadable `elements.json` leaves Elementa on its built-in config, as today.
  The start's job ends without landing when the worker's job fails (`Failed::Panicked`,
  `project_engine.rs` 1187-1192), the read refuses (`Worked::Refused`, 1196-1201), the read is
  stopped (1203-1208; only `project_mount_stop` at shutdown stops the start's, and the start's
  job cannot be cancelled by anyone: 248, 1360-1362), or the slot no longer holds the job (1181-1184,
  1251-1255: only after a stop). The arm at 1163-1169, a refused offload, cannot end the start's:
  the start's read is `Offload::engine` (1156), and `offload` asks a job's room only when it has an
  owner (`workers.rs` 471-473; "never refused", 193). Every one of these arms ends in
  `project_mount_after`.
- **`Failed` is set in one place** (review finding 6): `project_mount_after`, when `start_hold` is
  `Reading { landed: false, .. }` and the slot is free. A landing never reaches it so: the release
  (section 1) has ended the hold before `project_mount_after` runs, and while the release waits
  for a game's `Load`, `landed` is `true`. A later arm that ends the job without landing reaches
  the same place, so no arm is listed. The `error` is the job's answer, which today goes to a
  dropped receiver (`_nobody`, 1580) and is lost: the start keeps the receiver, and
  `project_mount_after` reads it with `try_recv`: every arm that answers the job answers it before
  calling `project_mount_after` (1165-1168, 1188-1191, 1197-1200, 1204-1207); the two that find
  the slot no longer holding the job (1181-1184, 1251-1255) leave nothing to read, and the
  `error` is then "the start's mount ended without an answer" with the arm's place.
- **Chosen: the engine does not tick, and says why** (Q3). Released instead, ticks would run on a
  store without the project's files. A script would print a run that is not the project's, and a
  person's game would run without its `elements.json` and notes. The world can still be looked at
  and saved; the writes and calls of section 6 are refused while `Failed`. The remedy, a restart,
  is the same either way, since nothing mounts the start's folders again. What each caller is
  told:
  - Every call section 6 holds is refused `start_mount_failed` (not retryable) with the job's
    `error` and the message "the project's folders could not be mounted at the start, so its
    simulation does not run: restart the engine"; the calls still queued when the hold becomes
    `Failed` are answered so by `project_mount_after`, in order. A playtest's start gets the
    same answer.
  - `time_control` (every op) answers with `"held": {"why": "start_mount_failed", "error": ...}`.
  - A script's run ends with that refusal as its answer (`script_run.rs` 448-455 passes a tool's
    error through as the run's refusal, code and all).
  - A `save_read` is refused so; the hosted game's `Load` is answered so to the game (section 5).
  - A person: section 6, "What a person sees".
  - The trace: `clock.held_failed` (Error) with the error and `held_ms`.
- **What bounds it.** The engine never releases the hold by time: a release on a timer would make
  tick 1's store depend on the disk's speed, which is the fault. The work is bounded by the
  store's limits: the walk stops at 20,000 entries (`project.rs` 67, 69), the reads at the
  store's room, and the landing takes at most three times found/`LANDING_SLICE` passes plus two
  (a slice a pass, the take begun again at most twice: `project_engine.rs` 196, 1275-1300).
  **The read is never begun again during the hold** (review finding 12): a read starts again only
  when the world was replaced while it ran (`project_mount_again`, 1212-1215, 1256-1259,
  1230-1238), and every replacement an agent can ask for waits while `Reading` (`world_load`,
  `save_read`: section 6), and the game's `Load` is finished only by the release (section 5). So
  the hold is one read and one landing, not a read for each load an agent sends. Held, not
  bounded by a count of loads, because a count would still let each load start the read again and
  would leave the hold's length to the agents' calls. The one replacement left is a writer's bug
  that the write policy recovers from (`check_world_replaced`, `lib.rs` 1718-1724, after every
  request: 3857): a defence, not a path, and it begins the read again once. A game's `Load` begun
  while `Reading` adds its save's read to the hold (section 5): one read of one file, by the save
  reader, bounded by the world's shape limits (`save_tools.rs` 931-939). Only a disk that never
  answers keeps it reading. It is never silent:
  - `clock.held` (Info) when it is set;
  - `clock.still_held` (Warn) once, when it has lasted `APPLY_DEADLINE` (25 s, `tools.rs` 98),
    with the mount's job and the files looked at;
  - `time_control`, the orientation (`orient.set_mounting`, 1584) and the window's title say it;
  - every held call is answered within its deadline (`mount_landing`, retryable, 500-517).
  A person stops the engine as always (Ctrl+C, `specula stop`), and the shutdown stops the
  mount (`project_mount_stop`, 1137-1146).

#### 4. Mounts that are not the start's

An agent's `project_mount` mounts one module, and any mount while the engine runs is live. These
are not held: the world is live, and holding a swarm's clock for one agent's module would stop
every other agent's run. (An agent's `project_mount` sent during the start's hold is itself held
until the release: section 6.)

- **Elementa is safe.** A module mount's files are named `modules/<crate>/...` (`project_tools.rs`
  762) and are only its `Cargo.toml`, top-level `.json` and `src/**.rs` (`project.rs` 709-714),
  so it never writes `elements.json`. A landing displaces only the project's own kinds
  (`Displace::of`, `project.rs` 552; `is_own`, 325), and `elements.json` (`FileKind::Elements`)
  is not one, so a module mount never removes it. The file Elementa reads is the same before and
  after any later mount.
- **Timelines are not, today.** A module mount cannot bring or displace a timeline either
  (`FileKind::Timeline` is not an own kind). But a hosted game's timeline requests are kept while
  *any* mount is busy (`timeline.rs` 927, 933) and served when it lands, while the world ticks.
  So a cutscene asked for during an agent's module mount begins at a tick set by the worker's
  timing. The keep guards nothing there. Q4: keep only while the start's hold is on.
- Not a mount: an outside edit of `elements.json` is imported by the watcher as a `disk` entry at
  the tick it is taken (`project_engine.rs` 1637). That is an input recorded in the journal with
  its tick, as an agent's write is, and this section does not change it.

#### 5. The places the guard classes, and the game's load

The guard (`tests/mount_hold_guard.rs` 57-74) has a row for `timeline.rs` and **none for
`elementa.rs`**: its `.files()` reads are counted and listed nowhere, so
`every_path_to_the_store_is_classified` fails on this branch today (slice 9's report says the
same). The guard counts call sites per file and reads no class: a class's name and reason are for
the reader (`every_path_to_the_store_is_classified`, 322-347, asks only that the reason is not
empty).

- `timeline.rs`, `Kept`, **stays, with its reason changed.** The start's hold removes the ticks
  between a request and the landing, but the requests are still made then: a hosted game asks for
  its intro at its start (`start_game`, `lib.rs` 1012, runs while the mount reads) and its frames
  run during the hold. Served then, `timeline_load` would read a store that is not yet the
  project's (`not_found`, or the store as it was). So the keep is still needed. Its row reads:
  `Kept("timeline_load: an agent's timeline tools are held; a hosted game's requests made during
  the start's hold are kept and served by the release, before tick 1")`. The caveat in
  `timeline.rs` 908-912 and in the table above ("one that does not sees its cutscene begin
  later") no longer holds for the start. It holds for a module mount until item 4 is built.
- `elementa.rs`: **four call sites of `.files()`, pinned exactly**, each reached by these paths:
  - `follow_file`, two sites (1243, 1247), reached from `Host::tick` (1559), only inside a tick
    (no tick runs while the hold is on), and from the release's step 3 (`Host::follow_now`, after
    the import). No later mount writes or displaces the file (section 4).
  - `restore`, one site (2010), reached only from `finish_load` (`save_tools.rs` 1042), which
    an agent's `save_read` reaches only after the release (it waits while `Reading`) and the
    hosted game's `Load` only after the release or from it (below).
  - `info_json`, one site (2056), reached only from `elementa_info`, which `store_use` holds for
    every mount (`project_engine.rs` 112).
  The weakest of these is the release's own order: no path reads before the start's files are
  imported, and the reads outside a tick and outside `store_use` are made by, or after, the
  release. The class says that, and is new: `AfterStart(&str)`, "read only after the start's
  mount has landed: inside a tick, from the release after the import, or from a call that waits
  for the release; no later mount writes or displaces the file read". The row:
  `Place { file: "elementa.rs", counts: &[(".files()", 4)], class: AfterStart("follow_file (2):
  inside a tick, and from start_release after the import (Host::follow_now); restore (1): from
  finish_load, which save_read reaches after the release and the game's Load from it or after it;
  info_json (1): elementa_info is held (store_use); no module mount writes or displaces
  elements.json") }`. **A fifth site fails the count** until its path is written into the reason.
  A new caller of `follow_file`, `restore` or `info_json` raises no count (the guard follows no
  call, as its header says): it is caught only by reading the reason above, which is why each
  path is named in it.
- **The hosted game's `Load` (review finding 3).** The game asks for a load with no call: a
  request taken by `serve_game_requests` (`save_tools.rs` 1302, `start_load` with `force` and
  `Dest::Game`), whose read runs on the save reader and is finished by `poll_saves` (1149-1159).
  Finished while `Reading`, its `restore` would read a store without `elements.json` and its
  config would follow the file only at the first tick (`follow_file` 1259-1268); finished after,
  against the file (`restore` 2010-2023). Left to `poll_saves` after the landing it would not be
  before tick 1 either: the headless pass runs `advance_clock` (`lib.rs` 3260) before
  `poll_saves` (3273). So:
  - **While `Reading`**, `poll_saves` leaves a game's load (`Dest::Game`) unfinished when its read
    has returned: the `Loading` stays in `save_load`, the prepared save with it (one load at a
    time already: `start_load` 926, `save_read_busy` 881).
  - **The release finishes it** (section 1, step 4), after the import and Elementa's follow,
    before `project_mount_after`. When its read has not returned at the landing, the release
    waits for it (`landed: true`) and runs from `poll_saves` when it does: then the clock has not
    run between the request and the load, whatever the read took. The reader is the engine's own
    worker thread; the engine thread never waits for it.
  - **While `Failed`**, a game's load kept unfinished, and one asked for later, is answered to the
    game `start_mount_failed` (`deliver`, `Dest::Game`, 1184), not retried (`retry_delay`, 1317,
    retries only refusals of a moment), and its prepared save is dropped.
  - **An agent's `save_read`** is not deferred: it waits as a call while `Reading` (section 6),
    so its `start_load` runs after the release, its `revision` is the landed world's (946), and
    `finish_load`'s check against it (991-993) sees no change the landing made. Deferred instead,
    a load begun before the landing would have been refused `unsaved_changes` (the landing moves
    the world's revision, and only `saved_revision` and `saved_seq` are brought up to it:
    `project_engine.rs` 1321-1331). While `Failed` it is refused `start_mount_failed`. Its
    `inspect` form reads a file and replaces nothing (`save_tools.rs` 695-723) and does not wait.
- `store_use`'s table is unchanged: whether a command waits for the start is a second question,
  asked only while the hold is on (section 6).

#### 6. What a caller sees while held

**What waits for the start** (review finding 1, the lead's decision of 2026-12-11). The fire rule
runs in three entry points of the write policy and nowhere else: `commit` (every agent's tool
write, whatever its `Rule`: `write_policy.rs` 639, 662-668), `undo` (705-707) and `game_commit`
(733-734), which a game tool (`game_tool`, 760-764), a module's hook or input (the module host's
agent commit, 824) and a live Lex command (`lex_live.rs` 590) reach. It looks only at an entity's
`Change::Set` (`elementa.rs` 2313), and only when another agent's claim could stop the writer
(`claims.could_block`: 643, 669, 708, 539) and the writer is below a lead (`fire_rule_for`,
510-513). So holding `world_spawn`, `world_set`, `world_batch` and `world_delete` alone is **not
enough**: `Set` steps the fire rule reads are written by `physics_set` (`physics_tools.rs` 734),
the joint tools (`joint_tools.rs` 401), `ragdoll` (`ragdoll_tools.rs` 227), `world_place`
(`locus.rs` 1055), the anim tools (`anim_tools.rs` 885), the nav tools (`nav_tools.rs` 691, 811,
879, 1048), the effect tools (`vfx_tools.rs` 439), the GI tools (`gi_tools.rs` 390, 467),
`text_edit` (`text_world.rs` 1555), the Lex tools (`lex_tools.rs` 430), live Lex (`lex_live.rs`
590, 1012), a game's tools and `ui_act` on the game (`lib.rs` 3459, `game_tool`), and a module's
hook and input (`LogicCall::Hook`, `Input`). And it is **more than enough** for two of the four:
`world_spawn` and `world_delete` write no `Set` the fire rule reads. They are held all the same,
for order: a `world_delete` let through while an earlier `world_set` of the same thing waits would
turn the set's answer into `not_found` in one run and not in another. A claim taken while a write
waits would refuse the write after the release when, landed first, the write came before the claim,
so the claim calls wait too.

The narrowest rule that leaves no write judged by a worker's timing is therefore: **while the
hold is `Reading`, every call that can write the live world through `commit`, `undo` or
`game_commit`, every change of claims, every replacement of the world and every step of the clock
waits in arrival order and is handled after the release; while `Failed`, each is refused
`start_mount_failed`.** It is one function, `waits_for_start(command)`, a match with no catch-all
(as `store_use`; `tests/mount_hold_guard.rs` 350-362 gains the same check for it), asked by
`store_hold` (`project_engine.rs` 471-488) only while `start_hold` is `Some`. The reading of
2026-12-11, by command (`tools.rs` 204-329):

- **Waits:** `Spawn`, `Set`, `Delete`, `Batch` (`lib.rs` 3462-3503); `Physics(_)`, `Nav(_)`,
  `Place(_)`, `Anim(_)`, `Vfx(_)`, `Gi(_)`, `TextEdit(_)`, `Lex(_)`, `LexLive(_)` (each family's
  calls that write; the coder names the reading ones as free, call by call); `Game { .. }` and
  `Ui(UiCall::Act(_))` (the game's tools, `game_tool`); `Logic(Load | Unload | Input | Hook)`;
  `ClaimTake`, `ClaimRenew`, `ClaimRelease`, `ClaimShare`; `Load { .. }` and `SaveGame(Read {
  inspect: false, .. })`; `Time(Step(_) | Play(_))`; `Playtest(Run { .. })`;
  `Project(ProjectCall::Mount { .. })` (a module mount begun during the hold would begin a second
  job on the slot the start's holds). `Undo`, `Review(Decide)`, `Timeline(_)`, `Taste(_)` and the
  project calls are held already by `store_use`.
- **Free** (answered at once; they write nothing the fire rule reads, or nothing at all):
  `Query`, `Hello`, `Info`, `Frame`, `View`, `Sight(_)` (a camera's write is no entity's `Set`),
  `Env` (its change is the environment's), `GameState`, `GameAct` (the game's own write, exempt
  from claims and the fire rule: `sim_writes.rs` 59-61), `Time(Info | Pause | Resume | Scale)`,
  `Logic(Gate | Origin | Status)` (a build begins at once and its load waits), `Editor(_)` (its
  input is the owner's alone, `editor_engine.rs` 2478, and the fire rule does not judge an owner),
  `SaveGame(Read { inspect: true, .. })`, `Save`, `ClaimList`, the history, perf, hash and swarm
  calls, and every other command `store_use` names `None` that reaches none of the three entry
  points.
- **Order kept.** A call held by the start is marked; while a marked call is queued, a
  `waits_for_start` command joins the queue behind it even after the release (`store_hold`'s
  `!self.store_held.is_empty()` test, extended to it), so that a held call that begins a mount and
  makes the rest wait again (`store_releasing`, 475-481) is not overtaken by a later write.
  `store_release` (491-496) gives nothing while `start_hold` is `Some`.

**What the engine thread writes before the release, and what judges it.** Read from the write
policy's callers (`every_write_path_holds_the_policy`'s rows, `write_policy/tests.rs` 914-1012)
and `run_with`:

| Write before the release | Entry point | What judges it | Why no worker's timing decides it |
|---|---|---|---|
| A hosted game's `start` (`start_game`, `lib.rs` 1012; `sim_writes.rs` 83-86) | `exempt`, `Exempt::GameStart` | nothing: exempt from claims and the fire rule | made once, before the loop, before any call; no config is read |
| The game's frames, overlays and `game_act` during the hold (`sim_writes.rs` 59-80) | `exempt`, `Exempt::Game` | nothing | exempt; a frame's write comes at a frame, which is wall-clock time with or without a mount |
| `--world NAME`'s load (`lib.rs` 779-816) | `replace` (`may_replace`, 793) | no claims exist at start; no config | before the mount begins (837) |
| The mount's import (`project_import_as`, `project_engine.rs` 1641-1646) | `disk` (`write_policy.rs` 693-696) | nothing: a disk import is exempt from claims and the fire rule | it is the landing itself, at tick 0 |
| A watcher's import of an outside edit | `disk` | nothing | the watcher waits while a mount reads (section "Ordering" above) |
| A module's load under `--run` or `--run-as-is` (`run_modules.rs` 118, `LogicCall::Load`) | `game_commit` (the module's start, as `RUN_OPERATOR`) | would be none: `RUN_OPERATOR` is an owner (`swarm.rs` 289-296), so `fire_rule_for` gives `None` | held while `Reading` all the same (above): a build that ends during the hold loads right after the release, before tick 1, never at tick 0 before held writes that came first |
| A script's first commands (`script_run.rs` 987-1020: `logic_build`, `logic_status`, `ui_act`, inputs, plays) | as the run's operator, an owner | none for its writes | its loads, inputs and plays wait as above; its `logic_build` gates and builds at once |
| A timeline's writes (`timeline.rs` 680, 787, 1034) | `commit`, `Rule::Timeline` | the file's config | a game's timeline is served by the release (step 7), after step 3; an agent's timeline tools are held by `store_use`; timeline steps run only in ticks |
| Ticks' writes (modules, live Lex, physics, navigation, Elementa) | exempt or the tick's sessions | Elementa's own config | no tick runs before the release |

**Nothing the engine thread writes for itself before the release needs deferring.** The one
candidate was a module loaded before or after the landing by its build's timing; its load is a
call, and it waits while `Reading` with the other module calls, which defers it to the release
without a second mechanism. A build that ends after the release loads at a tick its build's time
sets, on a served engine, as it does today; a script's run is reproduced because the script loads
its modules before its first play.

- **The four world writes' answers** (`world_spawn`, `world_set`, `world_delete`,
  `world_batch`), like every waiting call: after the release, with the journal's tick 0 and the
  file's config, or `mount_landing` (retryable) past the call's deadline, as the store's held calls
  are (`pump_store_held_with`, 506-517); `start_mount_failed` while `Failed`.
- **`sight_frame`** and the other sight tools render the world as it is at tick 0.
- **`time_control`:** `info` answers at once. `pause`, `resume` and `scale` are applied to the
  clock's own state at once. Every answer carries `"held": {"why": "start_mount", "job": ID,
  "ms": ...}` while `Reading` (`clock_json`, `lib.rs` 2461-2468; the job from the slot while it is
  busy, absent while the release waits for a game's load). A **`step` or a `play` waits**, and is
  answered after the release with its ticks run from tick 0, or `mount_landing` (retryable) past
  its deadline. It waits, not refused as navigation refuses (`loading`, `lib.rs` 3650): a refusal
  would end a script's run (`ticks_lost`, `script_run.rs` 891-899) or, on a clock the game holds,
  count N ticks as passed with none run (889), where waiting costs it nothing; and the
  navigation's bounded wait does the work on the engine thread, which a disk read must not.
- **The script asks again** (Q2, review finding 7). Every call the run sends to the engine (its
  plays, `quit_asked`'s `Play(0)` at `script_run.rs` 849, its inputs and presses, its loads
  through `logic_build`) is asked again when the answer is `mount_landing` with `retry: true`, in
  one place (the run's sending of a call), until `HOLD_WAIT` since the run began, then the run
  ends with that refusal. `HOLD_WAIT` is 120 s, a constant of its own: `START_WAIT` (48) is the
  wait for the engine's loop to begin, a different thing that happens to have the same value now.
  120 s is ten times the slowest start read measured (10.7 s cold, 3,855 files: section 8) and
  still ends a run on a disk that does not answer inside two minutes. The loads `run_modules`
  sends are not asked again: a load held past its 30 s (`logic/tools.rs` 255, 1040) is said as
  not loaded (`run.module`, the game's problems line), as a module's project calls held by any
  mount are today.
- **A playtest's start waits the same way.** A playtest begun during the hold would advance 0
  ticks and stop "the clock didn't advance" (`playtest_engine.rs` 584-588).
- **The game:** `game_state` and `game_act` answer at once (a press may move the game's own wish
  for the clock; no tick runs). Its timeline requests are kept (section 5).
- **The trace:** `clock.held {why, job}` when it is set (the job from the slot after the begin);
  `clock.released {held_ms, ticks: 0}` at the release; `clock.held_failed` and `clock.still_held`
  (section 3). All are `trace_event!` on `ENGINE`, never prints (rule 15).
- **What a person sees** (review finding 10, F5). The channel the engine already uses to tell a
  person at its window what holds it is the window's title: the loop composes it every frame and
  puts the input monitor's incident before the rest (`lib.rs` 3037-3055, `security_title`,
  `inputguard_engine.rs` 350-361). While `Reading` the title begins "Reading the project's files
  ({n} looked at)"; while `Failed`, "The project could not be mounted: {error}; restart the
  engine". A hosted game is also told the failure through `Game::told`, the channel by which
  `--run`'s modules that did not load reach a person (`lib.rs` 2152-2158), which the project
  shell shows in its problems line and a toast (`shell.rs` 1340-1343). A headless engine has no
  window: its person is a script's caller, who gets the refusal (section 3).
- **The start screen's hand-over** is unchanged: the handed project starts a new process, with
  its own hold (section 2).

#### 7. Determinism and the gate

What the tests assert (properties, never times):

- *The first tick sees the project's store:* a project with an `elements.json` and a lit thing,
  steps queued before the landing. After tick 1, Elementa has read the file (its `file` is the
  store's hash, `restarts` is 0, `config` names the file).
- *Elementa's state after N ticks does not depend on the worker:* the run above against its twin
  whose mount was landed first (`project_mount_landed_now`, `project_engine.rs` 1589): the same
  `elementa.hash()` and `world_hash` at tick N. The fixture's `elements.json` must differ from
  the built-in config in a way a tick shows (review finding 9; the fixture at
  `project_engine.rs` 2525, `{"elements": 1}`, maps nothing): `{"elements": 1, "tags": {"timber":
  "wood"}}`, with a thing tagged `timber` touching a thing lit by its `element` prop. Under the
  file the timber thing is one of Elementa's nodes and burns by tick N; under the built-in config
  it is not a node. The steps are queued and `advance_clock` is called before any worker answer
  is pumped, so the fault shows in every run, not only a slow one. The gate's slow-worker run
  (`SPECULA_TEST_WORKER_DELAY_MS`, `workers.rs` 317-325; `tools/examen/src/gate.rs` 362-363)
  runs it again with every worker late.
- *A held write is judged by the file:* finding 1's scenario. Bob's `claim_take` of `/house/door`
  and then Alice's `world_set /house tags: ["timber"]`, both sent during the hold, are answered
  after the release in that order, and Alice's is refused `claimed` under the fixture above.
- *The hold is not `paused`:* a `--paused` engine is paused after the landing, and a `resume`
  during the hold runs no tick.
- *Held time does not become ticks* (review finding 13): with the clock running, `last_advance`
  pushed back 10 s while the hold is on, then the release and one `advance_clock`: at most one
  tick ran.

Pins across a start: none was found to move. The engine's tests that begin a start mount
(`project_engine.rs`: 1958, 2932, 2957, 3004, 3043, 3102, 3169, 3196, 3256, 3267, 3387, 3465,
3539, 3572) run no tick before landing. Elementa's engine tests (`elementa/tests/`) begin no start
mount. Sepulcra's determinism tests drive the game directly (`games/sepulcra-app/tests/
determinism.rs`). No replay or recording file is committed. `LATE_PARTS` (`playtest.rs` 64) is
about which checkpoint parts an old replay has, not ticks, and is untouched. The live checks that
play `specula run --ticks N` (`tools/examen/src/native.rs`) pin states after N script ticks. A
script's plays come after its module builds, so their first tick was very likely after the
landing already. Rerunning them after the hold is built is what shows it (not run for this text).

**Checked for this round, by reading (the review had not):**

- *The checks in `scripts/` that step time right after a start.* 35 scripts call `time_control`.
  Their client waits 180 s for an answer (`scripts/specula_mcp.py` 202), longer than a held
  call's 25 s, so a held step is answered or refused `mount_landing` before the client gives up.
  The tick tests found compare ticks with ticks read in the same run (`nav_check.py` 370,
  `save_check.py` 299-409, `timeline_check.py` 289-357, `inputguard_check.py` 269, `a11y_check.py`
  225, `trace_check.py` 396); none assumes that a tick ran before the mount landed. Not run.
- *Sepulcra's checks of the tick its intro began.* None found: the app's tests drive the game
  without an engine (`games/sepulcra-app/tests/shell.rs` 215-222 checks only that the intro
  follows the title), and no script reads the intro's tick.
- *The editor's and the gallery's ways into `Command::Playtest`.* None: the command is made only
  by parsing a tool call (`tools.rs` 1017) and handled only by the dispatch after `store_hold`
  (`lib.rs` 3312, 3337-3339, `playtest_call` at `playtest_engine.rs` 857 has no other caller).
- *`project_sync_then` during a re-read.* With the replacements held, no re-read happens during
  the hold but the writer's-bug defence (section 3). Where one does, `project_mount_again`
  (1230-1238) waits for a sync with `project_sync_then` (1666-1669); a sync that fails still calls
  its waiters (1695-1700), so the read is begun again and the hold does not stay on for a failed
  write.
- *`Clock::advance`'s cap on catch-up.* At most 8 ticks an advance at scale 1, and the time
  beyond it is dropped (`game.rs` 714-716, 785-791); a paused clock runs at most 512 queued steps
  an advance (717-718, 780-783). So time not moved on by the hold would become 8 ticks, not a
  hold's worth: the count test's seed shows that.

#### 8. Cost

- **No figure exists for Sepulcra.** Its assets are 113 files. The one measured start mount
  (`project.mounted`'s `ms`, `ORIENTATION.md` 479-482, release build) read 3,855 files: 10.7 s and
  9.3 s at a first start on a cold disk, 1.9 s and 2.2 s at a second. On that project the clock
  is held that long, and the writes, claims, loads and steps of section 6 wait that long. What
  measures it: the `held_ms` of `clock.released` (and `project.mounted`'s `ms`) over three warm
  starts of `sepulcra-app --headless`, release build, and of a `specula new` project. Measured
  once the hold is built (M1 below).
- **Nothing blocking moves onto the engine thread** (rule 15). The hold is a check of a field in
  `advance_clock_ticks` and in `store_hold`. The read stays the worker's (`mount_work`,
  `project_engine.rs` 300-313), the landing stays in slices (1248-1303), and the held calls are
  handled as the store's are. The engine thread never waits for the worker or the save reader:
  it goes on serving frames and the calls that do not wait.

#### Build list

One item for one coder, in this order. Each test names its seeded fault, which must make it fail
once and be put back. "The line" is the branch after the item is merged and gated.

1. **The hold, what waits for it, and the release.**
   - *Files:* `lib.rs` (`start_hold`, `StartHold`; the check in `advance_clock_ticks`; the two
     loops' reorder of `pump_store_held`); `project_engine.rs` (set in `project_mount_start`
     before the begin, the start's receiver kept; `start_release` with steps 1 to 3, 6 and 7 of
     section 1; `Failed` in `project_mount_after`; `waits_for_start` and the changes to
     `store_hold` and `store_release`; `start_mount_failed` for waiting calls while `Failed`, with
     the code, the `error` and a one-line message); `elementa.rs` (`Host::follow_now`, calling
     `follow_file`); `tests/wholesale_guard.rs` (a row for the new field: it holds no ids);
     `tests/mount_hold_guard.rs` (no catch-all in `waits_for_start`).
   - *Tests* (in `project_engine.rs`'s tests):
     - `the_first_tick_reads_the_starts_elements_file`. Seed: delete the hold's `return` in
       `advance_clock_ticks`.
     - `elementa_after_n_ticks_is_the_same_however_late_the_mount_landed` (the `timber` fixture).
       Seed: the same.
     - `a_write_sent_during_the_hold_is_judged_by_the_file` (finding 1's scenario). Seed: leave
       `Set` out of `waits_for_start`.
     - `a_paused_engine_stays_paused_and_a_resume_ticks_nothing_until_the_landing`. Seeds: the
       release calls `clock.set_paused(false)`; the hold is kept as `Clock::paused`.
     - `held_time_does_not_become_ticks`. Seed: drop `last_advance = now` from the hold's return.
     - `a_step_during_the_hold_is_answered_after_the_landing_with_its_ticks` (with the clock
       running, in the headless loop's order: the release from `pump_workers`, the held step's
       tick count from tick 0). Seeds: leave `Step` out of `waits_for_start`; put
       `pump_store_held` back before `pump_workers`.
     - `a_playtest_begun_during_the_hold_runs_from_the_landing`. Seed: leave the playtest out.
     - `a_failed_start_mount_holds_the_clock_and_refuses_what_waits` (the start's job answered
       `Err(Failed::Panicked)` through `project_mount_landed`; a step sent before and one after).
       Seeds: release the hold on failure; answer the waiting step `mount_landing` instead.
     - `every_command_is_classified_without_a_catch_all`, extended to `waits_for_start`. Seed: a
       `_ =>` arm.
   - *Waits for:* nothing.
   - *The line after it:* no tick before the release; every waiting caller is answered after the
     release, `mount_landing` past its deadline or `start_mount_failed`; nobody hangs. A script
     whose start reads longer than 25 s ends with `mount_landing` (said, not silent, and not
     `ticks_lost`); the live check at `native.rs` 382-384 gets `ran > 0`. Not yet: the script's
     asking again, the `held` field, the person's title, the game's `Load` (it is finished by
     `poll_saves` as today, a worker's race this item neither makes nor removes), and the guard's
     `elementa.rs` row, whose absence fails `every_path_to_the_store_is_classified` before this
     item as after it.
2. **What callers and a person are told.**
   - *Files:* `script_run.rs` (`HOLD_WAIT`; asking again in the run's one sending place);
     `lib.rs` (`held` in `clock_json`; the title's words; `Game::told` on `Failed`);
     `project_engine.rs` (the full messages of `start_mount_failed`; `clock.still_held`).
   - *Tests:*
     - In `script_run.rs`, a pure test of the retry decision (`mount_landing` with `retry` within
       `HOLD_WAIT`: again; past it, or without `retry`: the run ends). Seed: no retry.
     - In `script_run.rs`, `quit_asked`'s `Play(0)` asked again. Seed: `quit_asked` sends without
       the retry.
     - `time_control_says_it_is_held` (`held.why` is `start_mount` while `Reading`,
       `start_mount_failed` with the `error` while `Failed`). Seed: leave `held` out of
       `clock_json`.
     - `the_window_title_says_the_start_is_reading_or_failed` (a pure function of the hold that
       the title composes, as `security_title` is; its words asserted) and
       `a_failed_start_is_told_to_the_game` (a test game that records `told`). Seeds: the title
       function returns `None`; `Game::told` not called.
   - *Waits for:* item 1.
   - *The line after it:* a script waits out a long start; every caller and the person at the
     window are told why nothing moves.
3. **The hosted game's `Load`, and the guard's rows.**
   - *Files:* `save_tools.rs` (`poll_saves` leaves a game's load unfinished while `Reading`; its
     finish as `start_release`'s step 4; `landed: true` and the release from `poll_saves`;
     `start_mount_failed` to the game while `Failed`); `project_engine.rs` (`project_mount_land`
     calls `project_mount_after` only through `start_release` for the start);
     `tests/mount_hold_guard.rs` (`Class::AfterStart`, the `elementa.rs` row, the `timeline.rs`
     row's new reason).
   - *Tests:*
     - `a_game_load_during_the_hold_restores_against_the_landed_file`, two cases (review finding
       8): the save's config equal to the file's (no `differs` note), and the save's config not
       the file's (the note, and `restarts` still 0 after tick 1; it would be 1 had the restore
       read a store without the file, `follow_file` 1259-1268). Seed: finish the load at once in
       `poll_saves` (the second case then has `restarts` 1).
     - `a_game_load_still_reading_at_the_landing_holds_the_clock_until_it_returns`. Seed: release
       at the landing whatever the game's load does.
     - `every_path_to_the_store_is_classified` (existing). Seeds: drop the `elementa.rs` row;
       add a fifth `.files()` in `elementa.rs`.
   - *Waits for:* item 1.
   - *The line after it:* the guard passes; no load of a save is finished against a store
     without the project's files.
4. **(Q4) The timelines' keep at the start only.** `timeline.rs` 927 and 933 ask the start's
   hold, not `slot.is_busy()`; while `Failed` they are served (nothing more will land). Test
   `a_game_timeline_asked_during_a_module_mount_starts_before_the_next_tick`. Seed: put
   `is_busy()` back. *Waits for:* item 1. *The line after it:* a module mount no longer delays a
   game's cutscene.
5. **The documents.** The table under "What a mount holds" gains the rows of sections 5 and 6;
   EFFECTUS.md's paragraph on the config (1041-1050) gains one line, "the start's file is in the
   store before tick 1, and Elementa follows it before any write is judged (WORKERS.md, 'The start
   mount lands before tick 1')"; `time_control`'s `held` where its answers are described; this
   section's status. *Waits for:* items 1 to 3. *The line after it:* the texts say what the code
   does.
- **M1 (a measurement, not code):** section 8's figures, after item 1.

#### Questions, as answered by the lead (2026-12-11)

- **Q1. Every start mount holds, or only a project's?** Every one. A project-less start (a hosted
  game, the start screen) has no `elements.json`, but its game's timeline requests at start have
  the same fault, and one rule is simpler to hold than two. The cost is the read of an assets
  folder at every start; a start in a large working folder holds for its walk, which stops at
  20,000 entries (`project.rs` 67, 69).
- **Q2. Does a script wait past 25 s?** Yes: it asks again on `mount_landing` until `HOLD_WAIT`
  (120 s) since the run began, for every call it sends, `quit_asked`'s `Play(0)` included
  (section 6). A large project's first start measured 10.7 s. A project whose read is slower than
  120 s ends its run with `mount_landing` rather than run without its files.
- **Q3. A failed start mount: refuse to tick, or release with the failure said?** Refuse (section
  3), with `Failed` set in one place, and the person at the window told by the title and, in a
  hosted game, by its problems line (section 6).
- **Q4. The timelines' keep during a module mount** (section 4). Keep only while the start's hold
  is on. It is item 4, separate, because it changes a path the guard did not ask about.
- **Q5. The fire rule before tick 1.** Elementa follows the file once at the release, on the engine
  thread, before any held call runs (section 1, step 3), and the guard counts that path (section
  5). No write is judged by a config a worker's timing chose: the calls that can write through the
  fire rule's entry points, and the claim changes they are judged against, wait while `Reading`
  and are refused while `Failed` (section 6).
- **Q6. A load during the hold.** An agent's `save_read` waits as a call while `Reading`, so it
  begins after the release. Only the hosted game's forced `Load`, which is not a call, is
  deferred: finished by the release, after the import and Elementa's follow and before
  `project_mount_after`, never left to `poll_saves` after the landing (section 5).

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

