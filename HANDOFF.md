# Handoff: read this first

Notes from Claude (Fable 5.2 since 2026-11-12) to whoever picks up Specula next, most likely a new
Claude conversation with no memory of the earlier ones. This page is **current state and what's
next** only. Last updated **2026-12-11**.

**The full record is [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md)**, in two parts: this page as it
stood on 2026-11-21 (the owner's words by date, how M3 to M5 ran, the measured baselines), and its
current-state sections as they stood on 2026-12-09 (every lane, review round, merge and gate of
M6 part 4 from 2026-11-21 on, and the comparison against a plain build); what this page drops
since then is added at its end, by date. It is not loaded into a
session; open the part you need, by date. Older history is in [CHANGELOG.md](CHANGELOG.md). The
page is cut when it grows, because it is read in full at the start of every session: at 228 KB on
2026-11-21 and at 151 KB on 2026-12-09. **Keep it under about 60 KB: when a new day's state is
written, the day before goes to the history file, word for word.**

## Right now (2026-12-11: paused at the owner's word; the next batch follows "Next, in order")

### 2026-12-12 — Gemini 4 Neon handback (M6 Part 4, libraries & plans-as-data complete)

**What changed & why (local branch `m6-first-hour`, 14 reviewed merges + 4 integration commits from `3816961f` to `195e4e52`):**
Every Part 4 library, mesh instrument, parametric human stage and plans-as-data milestone in [docs/design/PART4_EXIT.md](docs/design/PART4_EXIT.md) (18/18 rows) was finished, independently code- and image-reviewed, and merged onto local branch `m6-first-hour`:
- **Libraries & mesh instruments (Waves 1A–1B & 4):** `elementa` (`7249bcbb`: `--run` `mount_error` surfacing, headless pump-order docs, `elements.json` delete `ClaimsCheck`), `inversa` (`b1b244f7`: `rev-inversa/1` text/seed fixes), `tegmen` (`8bc47530`: cube-scale fault cap, list ceilings, `cover()` + rounding tests), `arbor` (`eea2523f`: closed 60 m max limits, thin/oversized pole refusals, 3 tree species), `formae5` (`7f7b862a`: girth-handle normal fix & `formae_get` 11-char short-answer bound), `machina` (`5f84a79b`: wheeled rolling fixes, `anim_check` keys, 3 vehicles), `effectus` (`b786a246`: fixed `MAX_CONSTANTS_CURSOR = 1024`, Heskestad flame-height scaling removing the `r = 1.0 m` dip, work-counted F2 `pictura` stop, active WCAG 2.3.1 `Governor`/`EffectGovernor`, governed `lightning` & `arc` with `streak` core), and `margo` (`a2038b29`: `MAX_FIRST_VERTS = 16_384`, high-frequency sawtooth guard, 5 soft-raised 2.5D shapes).
- **Parametric human & LODs (Waves 2A–3B & 4B):** `caput` head (`565769d6`: 54 landmarks `<= 1.70 mm`, eyelid hood, jaw +25° `35.0 mm` oral cavity, 0 open edges / 0 turned faces), `homo_rig` & `bend` (`0e5f93a2`: 19-bone rig, fused volume/angle/spatial-grid bend checks, `FieldNormals`, walk/idle/reach), full `homo::forma` body (`2fadda1b`: watertight male/female/anime on identical topology, 5 fingers + thumb, 5 toes, corpus dimensions within `±4.14%`, 0 turned faces across rest & 5 bent poses), QEM `lod.rs` & short-room fix (`d7bcacc4`: resolved all 48 short-waist bodies across the 4,476-body grid, LOD0-only `FieldNormals` for `homo`), and `homo_body` tool wiring (`ad01316e`: 1-call `formae_get` -> `model_build` reachability for Row 13).
- **Plans as data (Wave 4A):** `1f110823` added the lossless JSON plan codec and species-agnostic body generator (`plans_as_data`: 100% byte-for-byte parity for `typical_male`, `typical_female` and `anime_morph`; pure-JSON `exemplaria/plans/wolf.plan.json` and numbers-only `red_fox`, 21-bone rig, watertight, 0 turned faces across rest/walk/trot/jaw-open).
- **Integration & gate fixes:** `b431e136` (recognize `exemplaria/plans/*.plan.json` in `specula-exemplaria` library guard); `b475233f` (sync 4 `hand_cart` hash pins for `arbor`'s `exponent == 0.0` absolute-unit rule); `91a6f826` (resolved all 13 Wave 5 full-gate findings, including two real engine defects: `vfx.rs` missing `!near_view` cull when a distant effect's texture is still loading, and `lod.rs` `extreme_v` thin-axis collapse clamp `(self.tol * 0.9).min(0.25 * extent)`, plus `FieldNormals::all_lods`, `mount_hold_guard` `effectus.rs` `AfterStart` entries, `print_guard` cleanups, `scaffold.rs` note sizes, `streaming_gpu` budget, LOD hash pins and [docs/design/FABRICA.md](docs/design/FABRICA.md) unheld-table sync); `195e4e52` (aligned `scripts/gi_check.py` single-GPU `adapter_default` check and 4 `scripts/vfx_check.py` fixtures with `neon-effectus`'s WCAG 2.3.1 flash scorer & `rule_flashing` — zero `.rs` edits so `91a6f826`'s full gate pass holds).

**What was verified & how:**
- **Full workspace gate (`examen gate --all` on `91a6f826`, `rustc 1.100.0`, RTX 4090 Laptop GPU, exit `0`, 1h29m47s):** `tests` **5,190 passed / 0 failed**; `repeat-1..5` (16 threads) **5/5 exit 0, 0 flakes**; `slow-workers` (30 ms delay) **exit 0**; `speed` **44/44** speed-budget tests across 12 crates **exit 0** (load factor `1.35×–1.72×`); `clippy` + `clippy-linux` **exit 0 (0 warnings)**; `build-debug` + `build-release` **exit 0**.
- **Full GPU/desktop live checks (`examen live`, 74/74 PASS, 0 Vulkan validation errors):** full run passed **71/74** (1h10m11s); solo re-run of `size_prewarm_check` passed **exit 0 (10 s)** (initial 12.87 ms vs 10 ms read-budget stall was transient machine load, 0 heap stalls); clean-checkout `--only vfx_check,gi_check` on `195e4e52` passed **2/2 exit 0** (`gi_check` 67 s `ok=True`; `vfx_check` 104 s `VFX CHECK PASSED`, 0 validation errors across all 14 Vulkan sessions, calm Sepulcra `over: false`).
- **Blind Row 13 live proof:** a cold agent with `0` source/doc files read completed `12` MCP calls against `specula` (`formae_list` -> `formae_get {name:"homo_body"}` -> `model_build` realistic `1.76 m` & resized anime `1.88 m` -> `anim_set` -> `anim_check` **8/8 PASS**, `foot_sliding 0.06 cm/s` -> live Vulkan `sight_frame`).
- **Cold visual & code audit:** independent `reviewer` + `sight-skeptic` signed off on all 14 merges, all 4 integration commits, the 3 pre-session commits (`8a12dc39`, `828a6165`, `48cdc945`), and **25+ rendered PNGs** inspected cold (3 trees, 3 vehicles, 5 Margo 2.5D shapes, 6 effect filmstrips, 10 human head/rig/body/anime/live sheets, 3 wolf & red fox sheets). Document guards (`cargo test -p specula-examen --test docs_links --test line_endings --test private_paths` and `--lib` with `-Dwarnings`) exit `0`.

**What was NOT verified, named limits & deferred items:**
- **Pushed to `origin/main` (2026-12-12, owner word):** fast-forwarded `main` to `7ac4a04a` and pushed (`3816961f..7ac4a04a`), followed by adding **Part 11b** in [docs/ROADMAP.md](docs/ROADMAP.md) (anatomical polish, base silhouettes for humans & creatures, plus parametric hair/fur and deterministic hair mechanics near the end of M6 before Part 12).
- **Form/realism polish scheduled in Part 11b (owner word, 2026-12-12):** minor base-style visual notes (mild cheek/zygoma crease, central ear convexity, lower-pelvis crease, straight rest thumb, wolf continuous-wall jaw slit rather than split lips, tall anime `smooth_angle: 30°` jaw/shoulder shading, 10–12% bare top tips on spruce/birch, coarse 8-px `pictura` preview dotted lightning side-leaders) are non-blocking for Part 4 and tracked in **M6 Part 11b** ([docs/ROADMAP.md](docs/ROADMAP.md)) alongside parametric hair/fur and hair mechanics.
- **Single-GPU host limit:** this laptop exposes only the discrete RTX 4090 (no active Intel iGPU), so `gi_check --adapter integrated` validated discrete fallback (`adapter_default: "high"`); re-verify iGPU tier-low default on a dual-GPU, macOS or Linux host.
- **Long-running `#[ignore]` tests not re-run:** `the_skin_widths_over_review_4s_grid` (~1.7 h release), `measure_l0`, and `doc_table` writers were not re-run.
- **Minor cold-agent UX notes:** an empty `--project` could emit a clearer `style.json` hint on first build, and `anim_set` docs could spell out `gait.stride` expectations explicitly.
- **Untouched local state:** all pre-existing scratch folders, caches and worktrees were left untouched.

**Where things stand & next step:**
`main` is pushed and clean through Part 4 exit (`7ac4a04a` + the Part 11b roadmap update). Next: start **M6 Part 5** (with **Part 11b** scheduled near the end of M6 for human/creature anatomical polish, base silhouettes, and parametric hair & hair mechanics).

- **If you are another agent taking this over** (the owner, 2026-12-11: "I may have a different
  AI agent looking at this and taking over, then handing you back the details via their own
  handoffs"): AGENTS.md holds the rules and this page the state; `main` as pushed on 2026-12-11
  is the working line. **On the remote as branches since 2026-12-11, not merged, and not to be
  merged without a review's word:** the twelve lanes of the last wave (each named below with its
  commit; the five older lanes are on the development laptop only). **Not in the repository:**
  the agents' reports and briefs (`C:/lv/lanes/`, scratch on that machine) and the lead's own
  notes (the owner's harness there). The state below is written to stand without them, and a
  lane's next job starts from its branch. **The line as pushed has not passed the full gate**
  ("Where the line is"): run `cargo run -p specula-examen -- gate` before building on it, and
  treat a failure as a finding. **Hand back** in a dated section of your own at the top of
  "Right now" (or in a file it names): what you changed and why, what you verified and how
  (commands, exit codes, counts), what you did not verify, what you left and where; leave the
  sections of others as they stand.
- **Paused on 2026-12-11 at 09:27, at the owner's word** ("We're now at 90%. Please allow all
  sub agents to finish up all their tasks and do not spin off new ones. Set up the handovers for
  next batch for next week"): the week's usage is nearly spent. No agent is started until the
  owner says resume; those then running finished their own jobs. Two started minutes before the
  word were stopped with nothing lost (the F2 text writer and the fire's measurer: their briefs
  are kept, below). At a resume: the owner watches the usage meter and advises; the lead does
  not ask for readings, and no agent is shown a count of what it has left. What limits a wave is
  the machine's memory (a commit limit of about 35.6 GB): **at most two engine-crate builds at
  once** (three took the free memory to 0.5 GB on 2026-12-11), and every brief has its agent
  read the free memory before a cargo command; one builder a worktree; the gate one at a time on
  the working line.
  **Where each lane stands and its next job** (each report is in the scratch folder named, under
    `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state of
    07:40 is at the end of the history file; the lead's decisions are Libellus notes of
    2026-12-11):
  - *merged, not gated, review fixes not re-reviewed:* the eight merges named under "Where the
    line is"; the skin's labels at each joint, 2c-2 (`8a12dc39`; the lead's own mend of the
    answer's one unbounded number, `828a6165`, is not reviewed); the mesh at a node, 8a.2
    (`48cdc945`: fourteen seeds each fail a named test; 0.77 s a call on the median man; the fix
    round's text changes are not reviewed as text). The model crate's tests over both merges:
    832 passed, 20 ignored, clippy and the document guards exit 0. Owed on the merged: a quiet
    measurement of the speed budget of `b835addb`; the cost of the skin's widths read alone (8.5
    times the build); from 8a.2's review, in no lane: the hit's rounding bounded or grazing hits
    refused, a work cap on `mesh_at` (its ceiling is about 8.6 minutes a call), a cap on a ray
    asked no distance;
  - *the lead's own jobs, no agent needed:* the full gate on `m6-una` (`cargo run -p
    specula-examen -- gate`, alone); the skin's whole grid, about 1.7 h in release, alone
    (`cargo test --release -p specula-model --test homo_bodies -- --ignored
    the_skin_widths_over_review_4s_grid --nocapture`, then its `pins: Some(..)` into
    `JUNCTURA_GRID_PINS`); the documents of the unbuilt ignored tests;
  - *the person, next:* 2b and the binding's text (it settles whether a width shaped by another
    part's join, flagged by `joined_least_outside_in_window`, may be used); then the rig;
  - *mesh instruments (NERVUS 8a):* **8a.2** is merged; what it located on the median man: the
    mesh stands 4.8 mm off under the skull (it bridges the crease to the neck) and differs by
    0.4 mm left against right at mirrored points; 99 asked points lie outside, the features
    having no surface. **8a.4, turned faces by class** (`m6-inversa-classis`, `C:/sl-prox`,
    `4fcb9d5a`): with five readings, of 418 turned faces 360 thin, 17 sliver, 13 other split, 28
    unclassed; reviewed "merge after these fixes" (`rev-inversa/1`): no false thin in about
    92,000 judgements of thick bodies; **V8's blind spot is its direction, not the count of
    readings**: of the 58 not thin, 50 show two crossings within a cell along the face's own
    normal, and the 28 unclassed are mostly features one to two cells thick, creases and rims;
    the slab's three faces are rim faces (decided: named so, not "slivers"); the vertex sentence
    is false by the text's own figures; three of ten seeds pass every test. Next: a finisher
    (the two text majors, three tests, the owed rows: a line along the face's normal as its own
    count, a bracket search, what kind of thin), then merge. **8a.3, the cover** (`m6-tegmen`,
    `D:/sl-brow`, `145724f0`): built; reviewed "merge after these fixes" (`rev-tegmen/1`): Lemma
    C, the clean bound, the fault's lower reading and D′ are sound as coded (re-derived, and
    probed under a rotation with a non-uniform scale). **The cost, measured on the median man:**
    10.4 million readings at 5 mm, 103 million at 2 mm, 852 million at 1 mm, against a ceiling
    of 50 million and the text's estimate of 7.5 million at 2 mm; the work is the unsettled band
    where the mesh stands at about T (53% of the readings; faults are 2%), since with a 15.9 mm
    cell much of the head and thighs lies 1.5 to 2.5 mm off. **Decided: no whole-person cover
    and no higher ceiling; 8a.5 and 8a.6 read covers by part** (a head 37 million, a hand 2.4, a
    foot 3.6: each under the ceiling) at a T chosen from 8a.1's distances; two cuts as text (the
    bracket along the direction to the nearest mesh point; the bisection stopped once decided:
    about 35 to 40% together); the cost paragraph of part 1 (b) corrected to these figures.
    Next: a finisher on the review's two majors (a fault is placed at its bracketed point, the
    bracket capped at the cube's scale: 73% of faults were on points outside their cube; the
    lists get a ceiling) and its minors (four rounding terms held by no test; `cover()` held by
    no test that runs), then merge. Then 8a.5, 8a.6, 8a.2b (V3 at the nearest vertices). **The
    mesher's first mend, as text:** the cell size planned from the thicknesses the nodes carry,
    read along the surface's normal as well as the slope (360 of 418 turned faces are thin
    forms), with the two located faults;
  - *effects as numbers* (`m6-fx-numeri`, `C:/sl-fxnum`): item E is built (`ce8c3792`, `fxe/1`:
    `effectus_get {name, constants, cursor}` pages an entry's constants, fire 189 rows in two
    pages; five seeds fail; the engine's tool-list tests and guards exit 0), not reviewed;
    decided for its fix round: the cursor's limit is a fixed constant, not the largest entry's
    count of the day. Next: its review. Item L, the drawn flame's height (`m6-fx-flamma`,
    `C:/sl-fxnum2`, `d152a77d`, titled WIP: clippy passes on it): the text reviewed twice, its
    last round not re-reviewed; **L-1 measured** (`fxl/4/TABLE.md`): the default fire's flame is
    0.280 m (0.333 m at half the floor, 0.216 m at double), no stop tripped, eleven seeds each
    fail; **the ratio to the size law dips to 0.48 at radius 1.0 m** (1.01, 0.98, 0.48, 0.65,
    0.89, 1.06 at 0.4 to 5 m: a fire of radius 1 m draws no taller than one of 0.4 m; the
    bonfire 0.65). Decided: item S is a mend of the sheets' height, text first. Next: a short
    text fix of the seven choices L-1 found open (test 2 (i) cannot be built as written),
    reviewed with L-1's code; L-2 (the three constants), L-3, L-4, one coder each; item S; the
    join into `m6-fx-numeri`; item C;
  - *the flash watch:* K1 stands, the kinds pooled. Measured (`fxw/5`): no set passes the
    check's coarse canvas and fails a fine one (about 1,650 run pairs), so **the coarse canvas
    stays**; the sparks' 16 failing seeds are the widening of a thin particle at full light:
    **decided: a widened particle's coverage is scaled by its true area over its widened area**
    (none of three alternatives passed any of 229 runs the fine canvas fails). **The fire's
    failures follow radius times size** (r·s to 0.16 passes, from 0.24 fails, on both canvases;
    the light changes no verdict; the analytic rule passes every cell), while the bonfire, large
    by its own arguments, passes: so F1's narrowing and the lead's radius floor are both on the
    wrong variable, and the floor is withdrawn. Next: the measurer's brief `fxw/6/BRIEF.jsonl`
    (the fire by radius alone; the same fire two ways with the failing emitter named; the share
    against the viewing distance and the least safe distance: the check sees every effect from 3
    m); then one text round (FW, F1) and its review, then FW-a's code. **Both lightning entries
    stay refused until the flash governor exists and a line's drawn width follows its live
    length;**
  - *the flash check's cost (F2), direction changed on 2026-12-11:* five rounds on a closer
    estimate ended with nothing to build (it cannot be proved never under; its revision refused
    the default smoke and charged one smoke 312 times its work), and its review (`rev-fxf2/1`)
    showed the check has its own stop but that two defects keep the stop from guarding: the
    call's budget is spent by the estimate and never by the work done (`effectus_compose.rs`,
    `caller_flash`), and the work leaves out texels visited and not shaded (near-invisible
    quads: 2.8% of the ceiling in 206 s). **Decided: the stop guards; no effect is refused
    before drawing for an estimate; the work counts every texel visited; a call is charged by
    the work done.** Next: the writer's brief `fxf2/6/BRIEF.jsonl` (`C:/sl-scin`, at
    `a9a63c01`), its review, then two coders;
  - *machines* (`m6-machina`, `C:/sl-mach`, `b2fca298`): items 1, 2, 3 and 5 of "The rolling
    check's limit" are built (the check reads each chain in f64: the rows that failed, r 100 m
    and r 400 m, now read 0.056 and 0.135 cm/s against limits of 1.9 and 4.6; 20 of 22 seeds
    fail a test: the term halved and an unreachable branch survive); next: item 6 (D2), item 7
    (D4), one coder each, then item 4 (the engine's `anim_check`, the lead's full gate), item 8
    (texts), then one re-check of the whole (`machina/15/REPORT.md` lists what it must cover:
    the Froude test's bound 2.9 is a pin of its measurement; the phased roll reads 3.07 where
    the review read 4.72);
  - *Elementa in the engine* (`m6-elementa-engine`, `C:/sl-elem6`, `443dfae0`): the start
    mount's joined row 1 is finished (`elem6/13`): **no start mount brought a project's
    `elements.json` into the store** (the first coder was right, the text's premise wrong);
    mended with its test, WORKERS.md corrected in one sentence (not re-reviewed); the six open
    questions each have a test; forty seeds each fail a test; the engine's library 1,496 passed,
    the guards and clippy exit 0. Next: a review of the row by a model that wrote none of it
    (its doubts: WORKERS.md section 3's watcher row is wrong about the headless order; `--run`'s
    refusal lines drop the mount's own error), then the merge decision;
  - *trees* (`m6-arbor`, `C:/sl-tree`, `edbf9a1a`): re-checked (`rev-arbor/2`): **do not
    merge**. Every finding of the first review is closed and the bend is fixed (no open tree in
    2,334 builds); one new blocker: **trees 150 to 200 m tall on a thin trunk come out open**
    from numbers inside every range (at that height an f32 steps by 15 µm, points of two tubes
    round to one place and the exact weld joins them; `rev-arbor/2/bad_recipes.txt`); five of
    eleven seeds pass every test (the bend rule's tip band, taper and margin; the probes' work
    charge). Decided: text first, the least separation of two tubes' points derived against the
    f32 step at the tree's extent, a tree whose numbers fail it refused by name, the two recipes
    pinned; the height range was not to be cut (changed since: "Next, in order", step 5). Then a finisher on the minors. Pictures of the
    three kinds in the engine, read by a sight-skeptic, before anyone is told they look right;
  - *the shape library* (`m6-formae5`, `C:/sl-f4b`, `7212343d`): `formae_get`'s short answer is
    staged (`f18`); **its guarantee does not hold for numbers that print long** (every number
    nudged by a billionth: the mug, the cup and the double cup reach the refusal), and
    `base_ratio` on the rounded jar is read by the build at rounding level, so "not used" is
    false for it. Decided: the guarantee is stated with its condition (the characters a number
    may print in, measured) and the test says what it covers; the jar's mend is at its cause
    (the handle's foot normal at the girth taken exactly), its pins moved on purpose. Next: a
    finisher, then a re-review of the stage-5 fix round;
  - *not started:* `m6-margo`. *Surveys:* `survey/1`, `survey/2`, `survey/3`.
- **Where the line is.** Pushed on 2026-12-11 at the owner's word, twice ("Git commit then
  push"), **not gated in full**: `origin/main` is the commit that holds this line unless `git
  log origin/main..` shows more. The working line is `m6-una` (worktree `C:/sf-una`); the main
  checkout's `m6-first-hour` is fast-forwarded to it after every commit there (it cannot check
  out `m6-una` itself). The last full gate passed on `7be43bf4` (4,513 tests), and the sized
  gate on `c3bf896f`. Since then the line carries `64887d10`, a research file's correction
  (`157e121c`), ten code merges (`b9165cf0`, `7556a1c1`, `7d569476`, `212fe366`, `b835addb`,
  `72bdc1e0`, `4e8f5759`, `ae085653`, `8a12dc39`, `48cdc945`) and this page's commits. Each
  merge had its touched crates' tests, clippy and the document guards run (the last two
  together: the model crate 832 passed), and before the push the whole workspace was checked to
  build (`cargo check --workspace --all-targets`); **the full gate is owed and is the first job
  of a resume, run alone** (a speed budget, `inclusio`'s, fails beside other compiles and passes
  alone). The live checks were last run whole on 2026-11-21 (71 of 72), and in part since.
- **The direction, in the owner's words** (each by date in the history file).
  - *What is being built:* the libraries and the rest of part 4 ("do not push into part 5. I want
    libraries set up", 2026-11-27); "maths as focus for all of this. Generator on generator,
    libraries and all that" (2026-12-06). The measuring against a plain build ended on 2026-11-24
    (about two to three times a plain build on jobs of that size, cheaper on one:
    [LEVERAGE.md](docs/design/LEVERAGE.md)).
  - *The mesher is reopened, on a condition* (2026-12-10, evening: "Feel free to also work on
    mesh again, so long as you have nodes and numbers in place"; then: "Proceed. The point is
    both animation skeleton and nodes need to be one with the mesh, as well as with each other,
    and using numbers to easily generate models and then animate them"). It was parked from
    2026-12-05 (that bullet is in the history file). The lead's reading: mesh work starts from
    faults the instruments locate and size, as text first; the skin's binding and the rig are
    the same line of work. The survey: `C:/lv/lanes/survey/2/REPORT.md`. On 2026-12-11, told
    the mesh is tied to the nodes for measuring only: "I'll wait and see. Because mesh should
    be tied to nodes and maths and bound to skeleton as well." The lead's plan, said to the
    owner and not yet text: the mesher's cell size planned from the thicknesses the nodes
    carry (thin forms are 292 of 418 turned faces), a derivation reviewed before any code.
  - *Effects as numbers* (2026-12-10: "Good to see it in code but also. I'd like you to use
    numbers as well so you have something to generate them in the near future as well for any
    games, not just for me but for other people too"). Each effect is a named thing with a
    table of named numbers (unit, range, default, source), reached by name as the shapes are
    (the lead's reading, confirmed by the owner; the physical values are worked out and
    labelled). Part of `m6-fx`'s rounds. A survey: `C:/lv/lanes/survey/3/REPORT.md`.
    Lightning, the same day: "a temporary line would be linked between a caster and a
    character, or from the sky to the ground ... the appearance would be random during it's
    lifetime"; "from a lightning gun to strike at targets, or ... from sky to ground, or ... 2
    wizards battling each other"; it "doesn't need to be shown striking in the same place,
    maybe in general direction" (the lead's reading: where it lands is a number, 0 for always
    on its target).
  - *The process, from the skeleton* (2026-12-10: "start from skeleton then have mesh around
    it, then have shapes linked, and so you can easily animate each models. We're not just
    making this repeatable, but also easily generatable"; shapes linked: detail and attached
    forms hung on the skeleton's nodes, confirmed).
  - *The mesh tied to the numbers* (2026-12-06: "link the mesh with the numbers and make sure
    they're accurate and in one"): named nodes carry the numbers, a style is a change of numbers
    at the same nodes, and it is an instrument that changes nothing about how a mesh is made. The
    rule every agent follows is the Relatum note `m6/part4/mesh-tied-to-field-2`.
  - *Features at the nodes* (2026-12-07): eyes, nose, mouth, fingers, toes, "All linked to
    original nodes and numbers"; creatures later, by the same system. One baseline human form; a
    population is a named set of numbers at the same nodes. A number with no measurement uses
    the filed sources, scaled and labelled; a non-commercial source is a comparison, never a
    number's source (the lead's default, not overturned). What nobody measured is worked out and
    labelled the engine's own.
  - *The look of the base* (2026-12-11: "I was not expecting anything completely realistic ...
    Just close enough is good enough ... What we need is just a base style that can be easily be
    morphed. Anime, artistic, later realistic, or any other style can then be easily applied to
    it"): the baseline is a plain figure that reads cleanly as human; realism is a later style
    at the same nodes. Part 4's exit test is [PART4_EXIT.md](docs/design/PART4_EXIT.md), taken
    as it stands the same day: eighteen rows, none met yet, six partly.
  - *How:* a derivation is written and reviewed as text before it is coded ("We shouldn't be
    patch"; "Maths is the key here", 2026-12-05). Say at the time when a path is stalling and
    propose the change (2026-12-06).
- **Where the person stands** (all in `specula-model` unless said; the design texts are
  [FABRICA.md](docs/design/FABRICA.md), [NERVUS.md](docs/design/NERVUS.md) and
  [DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md) section 7).
  - *On the main line, gated:* the body's one field (`caro`: sections with a front, a back and a
    place; a group of parts with its own join width, 7.16); a person from a measured body
    (`homo`; the pelvis and thighs derived; what is out is a public table, `OUT_AT_THE_LIMITS`
    and `Homo::unheld`, each row held by a test); the instruments (`specula-core` `numerus`, a
    reading with unit, source and bound; `nervus`: the skeleton and the outline as numbers,
    `ambitus` reading the outline from the field as certified intervals, `cujus` saying whose
    surface a point is on, `vinculum` placing named nodes on the true surface, `planum` a plan's
    data, `caput` the head-height gauge); interval enclosures (`intervallum`, `inclusio`,
    `potentia`: instruments only, 41 to 48 microseconds a culled reading against a target of
    20); the skin's weight rule (`cutis`); the nodes view (`sight_nodes`, with labels).
  - *Features, as numbers-only nodes:* the face (`homo/facies.rs`: 54 nodes, each number with its
    source and range; its anchor, FABRICA section 11 L1 to L7; the brow's own rule, BR7; the lips in depth, M1 to M3, with
    the chin's forward reading reported and never attached, merged on 2026-12-11), the hand
    (`homo/manus.rs`: 29 nodes, the fingers' lengths corrected, depths at nine joints) and the
    foot (`homo/pes.rs`: 13 nodes): 491 nodes a person.
  - *Written and not built* (FABRICA section 11, its last parts): the chin left as it is (C1 to
    C5); a label for a range that is reported and never attached (owed in `nervus::vinculum`:
    P18 shows as "unresolved" until then).
  - *Known wrong, and left:* the body is not showable as a human figure (the pictures of
    2026-12-06: half a head, a slab for a trunk, mittens for hands; it is what the generator
    asks for, not the mesh's fault); a person has no rig (the skin is not bound: the join's
    width is read at each joint, 2c-1, and labelled, 2c-2, both merged; the whole grid owed;
    no binding); the mesher is unchanged (the nodes measure the mesh and do not yet drive it);
    the woman's anchor is the men's proportions on her head; 48 of 4,476 bodies have the
    waist too close to the crotch; two people in one recipe are refused at default levels of
    detail (owed: a budget planned across a recipe's parts).
- **Next, in order** (the lead's order of 2026-12-11, at the owner's word: "Recommend the
  ordering now please", then "I'll trust you to sort out the ordering". Why: the assessment of
  the session, in the history file: 189 agent runs gave ten merges, six instruments and four
  sets of feature numbers, none of which changes how a person looks or binds the skin, and
  nobody looked at a picture. The order of 2026-12-04 it replaces is in the history file):
  0. Close what is open: the full gate, alone; the skin's whole grid; then the four lanes one
    round from merging (8a.4's finisher, 8a.3's finisher, the start mount's review, item E's
    review).
  1. One person end to end, as the body stands: the binding's text (2b) written and reviewed,
    the rig taken from the skeleton, the skin bound by the weight rule (`cutis`), one walk
    played in the engine; the captures read by a sight-skeptic with the numbers beside them. The
    body is still a slab: the step loads the whole chain once, and a join width that cannot be
    used is a finding of it, not a failure.
    With it, as text first (agreed with the owner, 2026-12-11: maths is necessary, and this is
    what makes it say more): the measures of a bend, each joint through its range (a part's
    volume kept, no face through another, the sharpest fold, the stretch of faces), a
    comparison with the reference models as numbers, and the rule that a fault a viewer finds
    and the numbers missed becomes a measure. The bend's measures decide step 2: mend the grid
    mesher, or build the mesh on the skeleton's rings with the field giving the shape.
    Beside it, as a second lane (the owner, 2026-12-11: "eyes, nose, ears, cheeks, mouth, lips,
    chins, jaw. Bald for now. Proper proportions. Enough to look right ... with skeleton, skin,
    mesh and animation to work in one go"): the head and neck alone at their own grid, end to
    end: a skull for the cap, the features given a surface at their 54 nodes (the shapes between
    nodes are the engine's own, labelled so, and compared with the reference heads as numbers),
    bound to the neck and the jaw, a nod, a turn and an opened mouth, pictures at each round. It
    is where thin forms are hardest for the grid mesher, so it tests step 2's question first.
  2. The mesher's first mend, from the nodes: the cell size planned from the thicknesses the
    nodes carry, as reviewed text first, aimed at the faults that show when the body bends.
    8a.5, 8a.6 and 8a.2b are built only as this step needs them.
  3. The person's form: the trunk, the head and the remaining slices (the skull, the upper arm
    under the acromion, the ankle, sex in the outline, the fit to the measured body), then the
    hands and the face as shapes linked at their nodes; a picture at every slice; each change
    bound again by rule.
  4. Plans as data (generators within generators, FABRICA.md), from the person's plan and a
    second written by hand.
  5. Beside all of it, at most two lanes closing libraries: the shape library's stage 5; effects
    as numbers (items E, L, S, C); the trees and the machines, each with its range first cut to
    what a game reaches and refused by name beyond (a derivation only for a fault that remains
    inside it).
- **Held until a step needs it:** the flash check's cost (F2) and the fire's rule (both
  lightning entries stay refused, so nothing unsafe is shown); further instruments (the extremum
  instrument, the enclosure's cost round); the remaining feature numbers (section 11's items
  (d), (e) and (g), the split of `homo_unheld`'s head row, the nodes view's small round) until
  step 3 gives them a surface; soft edges; the nerve's attention (N5) and change and motion
  (N4), still before part 5.
- **Owed a review by a model that did not write it** (the lead's own work, or a fix round checked
  only from exit codes): the grid counts and B12's reading in FABRICA section 11; the fix rounds
  of the lips' text, the chin's text, the anchor's text (after review 20) and the two texts of
  review 18; the head gauge's fix round (`nervus::caput`); the fingers' depths (reviewed by the
  lead by hand); FABRICA section 12's reading of B11; the corrector's own parts of "Features at
  the nodes"; in 7.16, Lemma 5, the band formula, (e) 5 and the restated ratio, and the wedge
  check of (h); the enclosure's inward walk (held by no test) and 7.13's selector (no seeded
  fault). Older, from the table of 2026-11-21 in the history file and not known closed: the
  by-hand work of 2026-11-21 and 22, `roundness`'s small mends, the fifth rounds of faceting and
  of the light report, the silhouette measure's seventh version.
  **Until a reviewer says merge:** give no style a `max_facet_deg`; do not give `roundness` to a
  shape that is thin along one axis; no preset asks for a shape language.
- **Owed, and in no lane:** the second hardening slice (the minors of the review of 2026-12-04;
  Sepulcra's `tools.rs` disk work on the engine thread; `specula tune --settings DIR` writes
  kept values as `find` did; a broken `vision.json` at start should say to restart); turned
  faces as an instrument on the number record; `mesh.area`'s bound (loose by about 77 times);
  the atlas in `specula-corpus`; levels of detail 1 and 2 fold (`lod.rs`); `asset_streams` at a
  19,990-recipe start (16.8 s); 81 scripts still to port (part 2).
- **With the owner, beside the list at the end of this page:** the numbers the exit test leaves
  as "stated" (theirs to set or to leave to the lead: [PART4_EXIT.md](docs/design/PART4_EXIT.md));
  whether the hand's rest pose
  should be the survey's spread hand, not 6 degrees; research file B10 on public `main`
  reproduces rows of two non-commercial papers (trim them or not, and who); Gemini as an
  independent reviewer (being assessed; nothing is set up). **With the research side:** request
  18 (Kennedy's tragion heights, a women's sellion) is not answered; the thumb's angle
  (request 5) and the fingers' girths (request 6) stay unresolved until it answers.
- **Branches not merged, each in a worktree of its own** (state and reviews by lane in the
  history file; none is touched without the owner's order of work reaching it): `m6-ora`
  (`C:/sl-ora`: never reviewed, its numbers older than the turned-face mends) and
  `m6-probatio` (`C:/sl-prob`: its default cutting refuted by its own review 4), neither to
  merge as it stands; `m6-formae5`
  (`C:/sl-f4b`, review "do not merge"); `m6-elementa-engine` (`C:/sl-elem6`, "do not merge");
  `m6-fx` (`C:/sl-fx`), with `m6-effectus-look` (`C:/sl-fxlook`) and `m6-scintilla2`
  (`C:/sl-scin`) joined into it; `m6-arbor` (`C:/sl-tree`); `m6-margo` (`C:/sl-edge`);
  `m6-machina` (`C:/sl-mach`); `m6-body` (`C:/sl-body`, rejected by the lead, overtaken by
  `caro`); `x-facies-three` (`C:/sl-certa`, an experiment, never merged).

## How agents are run (kept from 2026-11-24 to 2026-12-09)

The rules every agent follows are Relatum notes, cited in a brief by id and never pasted:
`m6/part4/lanes-2026-11-24/rules` and `m6/part4/economy`. The roles are agent definitions in
`.claude/agents/`, each with its model and effort: `lane-builder`, `lane-finisher`,
`lane-reviewer`, `sight-skeptic`, `perf-auditor`. What the lead keeps to:

- **Text first.** A derivation is written into its design document and reviewed as text; a coder
  works from the reviewed text. A text placed on paper first was coded to a thousandth of a
  millimetre; code from loose text was not.
- **One build item for one coder.** Every slice that paired a derivation with code, or a merge
  with a build, overran. A finisher with an exact list does the pins, the texts and the batch.
- **A lane merges only on "merge" from a model that wrote none of it**, and a reviewer's seeded
  faults count for more than its reading (seeds that passed every test: five of five, seven of
  nine). A fix round checked only from exit codes is said to be so, here, until it is reviewed.
- **The lead reruns a batch a builder did not, and reads exit codes.** After a merge of two lanes,
  the touched crates' tests run before the gate. When `homo/facies.rs` changes, the batch runs
  the ignored grid test (`cargo test -p specula-model --test homo_bodies -- --ignored
  the_face_emits_over_review_4s_grid`). A new engine tool goes in a kit (`toolkits.rs`).
- **One builder in a worktree at a time**, a reviewer included. Look at `git status` there before
  the next agent starts: an agent that stopped mid-work leaves the tree changed.
- **Limits are kept from outside the agent.** No brief states a count of tokens used or left.
  The lead sizes a job to end at well under half an agent's context, watches the counts in the
  notifications, and sends a hand-back order (commit what passes, set aside the rest as a commit
  marked "WIP, not passing:", write the handoff note, report) when an agent passes the lead's
  mark. An agent "waiting on its own work" for forty minutes is stuck: look at its scratch
  folder and message it.
- **A report is in the agent's last message as well as its file:** the harness can refuse a
  subagent's write, and two agents stopped with no report at all.
- **Pictures go to a model that did not take them, with the form as numbers beside them.** A
  picture alone misreported a fact four times in one day; against a reference, numbers found
  10 of 12 faults and pictures 5 to 7.
- **Before saying nothing is running, list the machine's processes.** `taskkill /PID` did not end
  a headless engine; `specula stop --settings DIR` did. Subagents have left waiting loops and
  file followers alive for days.
- **Since 2026-12-11** (the lead's, told to the owner with the assessment; the agents'
  definitions and the Relatum rules are still to be brought in line): at most four lanes open,
  and none opened because a worktree is free; a range reaches what a game reaches and refuses
  beyond, by name; the full rounds are for mathematics, determinism and safety, lighter ones for
  tables and tool pages, and a reviewer may say "merge with named limits", a limit being only
  behaviour past what a game reaches, never an untested path inside it (the owner: "Go ahead
  with your suggestion"; on ranges: "You decide"); a picture at the
  first build of anything visible, read by a sight-skeptic; the full gate every three merges;
  agent runs per merge reported each wave; an agent starts a long run in the background and ends
  its turn, with no wait loops (a reviewer made 35, and the owner saw them).

## Where M6 stands

ROADMAP M6 has the fourteen parts and their order; nothing in it may be cut and no date presses.

- **Parts 1 and 3: done** (pushed with the first five passes at the first hour). Verifying faster (the gate and the live checks' runner in
  Rust, the sizing, the pin); the engine paying from the first hour (a project gets its SDK, a
  game is a file, `specula new`, `run`, `check`, memory). Six measured passes took the cost of
  building through the engine from 6.8, 4.0 and 2.2 times a plain build (small, medium, change)
  to 1.61, 1.22 and 1.47 (LEVERAGE.md).
- **Part 2** (a script is ported to Rust before it is changed, never edited): 81 scripts are
  left in `scripts/`.
- **Part 4, form within an agent's reach: in progress, paused as above.** The person, its
  instruments and its features are under "Right now"; what was built before them:
  - The body as numbers (`specula-corpus`, [docs/design/CORPUS.md](docs/design/CORPUS.md)):
    built and reviewed.
  - The figure's surface ([docs/design/FIGURE.md](docs/design/FIGURE.md)): built, measured
    against its body, rigged, reviewed; **it does not look right yet** (a trunk like a column,
    tubes for legs, a seam at the neck, a walk that is a lunge). Measure before looking, and look
    before saying. The owner wants a skeleton with every figure, so that a character is a change
    and not a rebuild.
  - The form views (`clay`, `normals`, `curvature`, `stripes`) and the form checks
    ([docs/design/FORM.md](docs/design/FORM.md)): built and reviewed to "merge". Look at any form
    in clay and curvature before saying what it is like.
  - Shape language from the recipe: reviewed to "merge". The rest is under "Owed a review" above.
  - The light report ([docs/design/LIGHT.md](docs/design/LIGHT.md)): the engine has no quality
    preset for a machine it has never seen; it measures, and whoever builds the game decides.
  - The engine's own proofs of the sculpt's mathematics
    ([docs/design/DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md)): found sound by a second
    reviewer.
  - The shape library (`specula-formae`, [docs/design/FORMAE.md](docs/design/FORMAE.md)): 65
    plane figures, 82 solids and 12 curves by name, in 2D, 2.5D and 3D; `formae_list` and
    `formae_get`; a recipe takes a form by name. It raises a figure only until an inset first
    closes an edge.
- **The research behind parts 4 and 5** is in
  [docs/research/library/](docs/research/library/README.md), with a second checker's report on
  each file; a number is still checked against its source as it is typed in. The reference
  pictures are in a public repository of their own,
  [specula-imagines](https://github.com/IronAdamant/specula-imagines); Specula links to it and
  never depends on it.

## The owner's standing decisions (their words are in the history file, by date)

- **Scope and time:** no deadline, nothing cut ("I need this done right, not rushed"). M6 is the
  proto-1.0, released under a 0.x number for **Windows and macOS** together; Linux follows. The
  shader language comes before macOS; the Mac is last, Apple Silicon only, and is the work of a
  separate instance on the Mac. The crates and the announcement go with the first release; an
  adversarial review comes before any marketing.
- **Rust only, zero dependencies** (AGENTS rules 1 and 16). No new Python, shell or PowerShell.
- **Who builds:** the lead (Fable) leads, monitors and does what needs its class of model;
  subagents, as many as the work needs (2026-11-24), are Opus or Sonnet with a fitting effort
  and never Fable, used leanly (2026-11-27). How many run at once is the owner's word, given
  with each resume ("How agents are run" above).
- **A failure nobody can explain is investigated before the work goes on** (by a fresh agent, or
  by hand when none is allowed). When a number does not move after a fix, read the runs
  request by request. Verify use, not only correctness: do a job cold by hand before paying to
  measure it.
- **Permissions:** a permission refused to Claude is surfaced to the owner and never worked
  around. A subagent that was refused something and asks the lead to do it is refused. Removals
  of old data happen with the owner at the machine.
- **Recordings:** live runs worth showing are recorded, of the engine's window only, failures
  kept; nothing is published before the release discussion. Every asset's making is captured as
  it first comes out, looked at in the engine, mended, and captured again with its numbers.
- **Reference pictures:** whoever places a delivery looks at every picture first. No unclothed
  picture of anyone under 18 or who cannot be shown to be an adult; unclothed adults are kept
  apart; Muybridge's plates are held against his 1887 catalogue of models. Deleting a
  repository is the owner's to run.
- **The libraries** (part 5 and on): models, terrain, assets, water, grass, people with faces and
  hair, all by code, as base templates an agent starts from by name. The shape library must be
  found cheaply by an agent and its forms become sculpt primitives; a project's own recipes get
  a catalogue; the engine tells an agent where everything is, unasked.
- **The order a person or a creature is made in** (2026-11-28; [docs/design/FABRICA.md](docs/design/FABRICA.md)):
  numbers, then the skeleton (which is the rig), then one base surface round it, then detail sculpted on
  at named places, then one mesh; a resize is a change of numbers. The `body` stage is built with a
  person as its first test, and the figure's mends are made there. Noted and not designed: a plan as
  data ("procedurally generated generator"), drawn out of three plans written by hand first.
- **For M6 and noted, not designed:** a storyline tree, reputation, an RPG set-up, captions,
  quests, music, all optional data; speech only as the project really has it; Sepulcra ships
  with its three maps, and its balance stays risky; remote agents get no native code, window
  input or module source unless a token names them; light is vendor-neutral, never dependent on
  ray-tracing hardware.
- **Kept for the release discussion:** the raw recordings of 2026-11-12. The eval numbers are
  public as they are.

## On this machine

- `D:/Coding Projects/Specula`: the main checkout, branch `m6-first-hour`, kept level with
  `m6-una` by a fast-forward. Claude Code is opened here, so the agents' definitions and the
  instruction files it loads are this checkout's.
- `C:/sf-una`: the working line's worktree (`m6-una`): commits, merges and the gate happen here.
- Since 2026-12-10: thirteen old `target` folders on C: were removed at the owner's word (C:
  342 GB free then), so new lanes are on C: again and build into
  `C:/tg/<lane>`. The day's worktrees are named under "Right now". `C:/sf-una/target` alone is
  149 GB; removing it is the owner's to say. On 2026-12-11, at the owner's word, the four lanes'
  build folders on D: were removed (`D:/tg/elem`, `mach`, `arbor`, `f5`: D: went from 70 to 208 GB
  free; C: 309 GB free): those lanes rebuild at their next run, into `C:/tg/<lane>`. The owner is
  considering a drive of its own for this work, perhaps external.
- `C:/sl-homo` (`m6-homo`): the person's lane, level with the working line. The unmerged lanes'
  worktrees are listed under "Right now".
- Merged and removable when the owner is at the machine: `C:/sf-formae` (`m6-formae`),
  `C:/sl-nerv2`, `C:/sl-nerv3`, `C:/sl-trace`, and nine `worktree-agent-*` branches (43 more
  such branches are not merged and have not been looked at).
  `C:/sf-base`: the engine without the library (the comparison's `none` arm). `C:/sp-audit`: the
  audit worktree of M5.
- `C:/lv/`: scratch, not tracked. `C:/lv/lanes/<lane>/<n>/` holds each agent's handoff and logs,
  `C:/lv/lanes/rev-<lane>/<n>/` each review, `C:/lv/pics/<n>/` the pictures and their checks,
  `C:/lv/lanes/QUEUE.md` the lead's queue of 2026-11-28 (stale). `C:/lev-props*`: the
  comparison's runs.
- Working files that are not tracked: `.swarmwork/m6/part4/` (briefs, review reports,
  `blind/FINDINGS.md`, `STUMBLES.md`, `FIXES.md`). Pictures: `gallery-full/part4/`.
  Since 2026-11-27 `.swarmnotes/` holds Relatum notes only (the owner's notes tool lints every
  file in it): the lanes' rules and decisions (`m6/part4/lanes-2026-11-24/`), the token rule
  (`m6/part4/economy`) and M5's handoff notes. Everything else that used to sit there (briefs,
  review reports, the comparison runs' folders) is in `.swarmwork/`, at the same paths.
- **A build can fail here for memory, with words about something else** ("crate `specula`
  required to be available in rlib format", missing methods, internal compiler errors). The
  cause is one line: "The paging file is too small" (os error 1455; the page file is 4.7 GB).
  `CARGO_BUILD_JOBS=6`, or fewer programs open, and it builds.
- The comparison's harness takes ports 7681 to 7699 (7680 is held by a Windows service).

## Where things are

- **How work runs:** as **lanes**: one subagent per crate/area in a git worktree, each attacked by a
  `lane-reviewer` before merge (`.claude/agents/`), and visual claims checked by `sight-skeptic`
  ("How agents are run" above). Check `git log` and the roadmap ticks for where things stand.
- **The owner's agent tools** are one MCP server, `mem-harness` (AGENTS.md, "Agent tools"): its
  brief at the start of a session gives the Libellus board (what is waiting), the open questions
  and the Relatum rules. The board's project "Next, in order (HANDOFF 2026-12-09)" mirrors the
  order above; this page is the record, the board the working list.
- **Lessons:** reviews keep finding real bugs (determinism leaks, unbounded work, device loss, stale caches), so
  keep the rounds; after round 3-4 the integrator verifies narrow final fixes. Measure with the game running, not
  only static worlds (the first draw cache was slower in play). Several sessions share the GPU and ports 7460-7499;
  stop engines by PID only. Usage limits interrupt lanes: resume each with SendMessage.
- **Game docs:** [DESIGN.md](games/sepulcra/DESIGN.md) (sim rules, numbers), [STYLE.md](games/sepulcra/STYLE.md)
  (Claude's style bible draft), in-game test plan [TESTPLAN.md](games/sepulcra/TESTPLAN.md). Capture:
  `docs/fidelity/sepulcra_slice_hud.png`. How the game was chosen: [docs/GAME_SELECTION.md](docs/GAME_SELECTION.md).
- **Measuring:** `python scripts/perf_baseline.py` (see [perf/README.md](perf/README.md)); the `perf_frame` tool
  in a running engine; `cargo run --release -p specula-gpu --example bench`; Sepulcra's headless sweep
  (`cargo run -p sepulcra --example headless --release -- --layout all --sweep 1000`); `scripts/swarm_drill.py`
  for agent throughput.
- **Scripts keep their hands off the machine's human** (owner, 2026-11-13: "I can see the agent moving my
  cursor around while I'm reading"). A script never moves the mouse pointer, presses keys or buttons for the
  person, or takes the keyboard from the window they are in: it posts messages to the engine's own window
  and uses the protocol; a pointer over the engine's window is handled by moving that window
  (`specula_mcp.clear_of_pointer`); script-started engines open with `--no-activate`.
  `crates/specula/tests/script_settings_guard.rs` holds it.
- **Recordings show the engine's window only.** `scripts/window_recorder.py` records one window as an
  animated PNG (it asks Windows for that window's contents, so the desktop and other programs can't be in the
  picture); `python scripts/eddraw_check.py --record` uses it. Never record the screen.
- **Visual history (owner, 2026-10-18, "for historical review"):** [docs/gallery](docs/gallery/README.md). After
  every live run (tests, playtests, assets, animation, physics, navigation), add 2-6 representative captures with
  `python scripts/gallery.py add ...` (`gallery.py subjects` lists the subjects; `dupes` and `drop` keep it lean). Thumbnails
  are tracked; full-size originals go to the main checkout's gitignored `gallery-full/`.
- **The plan with checkboxes:** [docs/ROADMAP.md](docs/ROADMAP.md).
- **Decisions and architecture:** [docs/ENGINE_PLAN.md](docs/ENGINE_PLAN.md).
- **Hard rules:** [AGENTS.md](AGENTS.md).
- **Open owner decisions:** the one list is [below](#open-owner-decisions).
- **Design research:** [docs/design/](docs/design/) (determinism, physics, animation, procedural modelling, UI).
- **Engine survey:** [docs/research/ENGINE_SURVEY.md](docs/research/ENGINE_SURVEY.md) compares Unreal, Unity and
  Godot with Specula, lists the gaps (now in the roadmap, marked ➕), covers Unreal's stutter problems, and explains
  where Specula can actually win.
- **Rust at scale:** [docs/research/RUST_AT_SCALE.md](docs/research/RUST_AT_SCALE.md) covers how compile times,
  unsafe code and the language's strictness become strengths (Rust track in the roadmap). Measured on 2026-10-13:
  clean build 8.2 s, incremental 1.2–2 s.

## The vision, in the owner's words

> "AI agents are meant to work through this engine, building multiple parts of a world/game in the real time."
>
> "I'd like to enable myself, as well as smaller studios to compete with entire larger companies via AI agent swarms."
>
> "The swarm track is the primary. This is meant to allow games to be iterated rapidly via AI agent swarms."
>
> "For devs that just want AI agents such as yourself and your swarm to complete entire game... This is it."
>
> "I'd like it to make it easier to make games that are actually optimised to run on lower platforms, as too many games
> are made through Unreal Engine and it's caused a lot of efficiency issues."
>
> "The reason you're working on this project is because unlike earlier generations, you have taste baked in and that's
> valuable to this project."
>
> "Figure out how we can bring this engine to full production stage as soon as possible."
>
> "What they got were tacked on, and I think this will be difficult, even with AI agents to convert it from original
> human tools that have a lot of issues in them, so getting there a-fresh from the slate is the key here. And Rust is
> fundamentally as efficient as C++ and safer even for games to be made that way."
>
> "Nothing is left out. I accept how long it will take it to push to live production."

Specula is a **zero-dependency, agent-native game engine and editor in Rust**. Agents are the primary users, and the
human editor is built on the same protocol they use. The owner (GitHub **IronAdamant**) is building an original game on
it with Claude, starting now.

In practice that means six **foundations** that apply to every change from M1 onwards (details in ROADMAP.md):
- **F1 Swarm-first.** The swarm track is the primary track.
- **F2 Determinism.**
- **F3 Low-end performance.** The Intel iGPU is the reference device.
- **F4 Physics and animation designed in** from the start.
- **F5 Humans optional, never locked out.** Devs can click, point, draw and drag in a Rust editor UI if they want to,
  but agents must be able to build the whole game without it.
- **F6 Portable by design.** Mobile comes after v1.0 (the owner isn't familiar with it yet), but nothing may assume a
  desktop, x86 or a keyboard, so the port stays cheap.

## What works today

- **Run it:** `cargo run -p specula` opens a window and serves MCP at `http://127.0.0.1:7471/mcp`; Claude Code opened
  in this folder connects through `.mcp.json`. With no argument the window shows the **start screen** (the
  projects worked on, the last one first); from a shell, `specula projects`, `open --last`, `new NAME`, `list`,
  `tools`, `call TOOL '{json}'` and `stop` do the same and find a running engine
  ([docs/design/LAUNCH.md](docs/design/LAUNCH.md)). Sepulcra: `cargo run -p sepulcra-app --release -- --port 7486 --
  --seed 7` (see its TESTPLAN.md).
- **Flags:** `--port N`, `--headless`, `--adapter discrete|integrated|<index>`, `--size WxH`, `--captures DIR`,
  `--worlds DIR`, `--world NAME` (autosaves to `worlds/NAME/`), `--cache DIR`, `--assets DIR`, `--style FILE`,
  `--perf FILE`, `--settings DIR|off` (a hosted game's player settings: per user with a window, none headless;
  scripts pass `off`), `--paused` (start with the clock stopped, for replays), `--response-format concise|detailed`,
  `--tools-default core|all` (agents list 6 core tools unless they ask; `.mcp.json` and the scripts ask for all),
  `--owner NAME` / `--lead NAME` / `--reviewer NAME` (operator grants: roles are never self-declared),
  `--trace DIR`, `--trace-file on|off`, `--strict-budget` (an engine-thread stall fails the run), `--terrain on|off`,
  `--no-activate` (the window opens behind the others without taking the keyboard from the window you are in:
  the scripts pass it), `--project DIR` (the engine starts in that folder, as a project), `--run` (a project's
  modules are loaded at start, as an owner or a granted lead last built them; `--run-as-is`: whatever is on
  disk now), `--script FILE` (a headless run by a script, then the engine ends: `specula run` writes the file
  and reads the answer), `--launcher` (the start screen, as with no argument), and `-- GAME ARGS` for a hosted game. Agent
  names are plain ASCII.
- **Answers are concise by default** on the heavy tools; pass `response_format: "detailed"` (per call, or once in
  `agent_hello`) for everything. Repo scripts use `scripts/specula_mcp.py` or `specula_mcp.detailed()`.
- **Tools:** `specula tools` from a shell, or `tools_catalog` in a running engine, lists them by family with
  a line each; every tool's schema is in `tools/list`. (The list by family that stood here is in the
  history file.)
- **Rendering:** Vulkan render graph, PBR-lite and stylised materials, directional and point lights, shadow maps,
  post (tone mapping, FXAA, LUTs), sky, glass, instancing, culling, LODs, GPU skinning, 2D sprites, tilemaps and
  vector shapes, a UI overlay. Reversed Z.
- **Simulation:** fixed-tick clock, seeded RNG streams, deterministic maths (`dmath`), ordered containers, a
  journal-replay test that reproduces `world_hash` in CI.
- **Game-side crates:** `specula-anim` (A1-A3: clips, graphs, IK, motion generators and checks), `specula-audio`
  (WASAPI, procedural 3D audio, Ogg/Vorbis, streamed music), `specula-input` (keyboard, mouse, XInput gamepads),
  `specula-text` (fonts, GPU text, editing), `specula-ui`, `specula-lingua` (string tables, plural rules),
  `specula-tempus` (timelines and camera rails), `specula-model` (procedural modelling), `specula-gltf` (import
  and export).
- **Size:** about 396k lines of Rust (2026-11-14): 370k in 27 engine crates and 26k in 8 game crates (Sepulcra's
  rules and app, the Ambulo example module and five gameplay modules); 3,049 tests in the gate (2026-11-16). **Zero
  third-party crates.** The Rust toolchain's own linker; Vulkan, XInput and AVRT are loaded at runtime.

**What it can't do yet:**
- **Pay for itself at small sizes.** A medium game (menus, settings, two languages, waves) built through the
  engine costs about a quarter more tokens than the same game built without it by the same model, with the
  same checks passed; a change to an existing game about a half more; a one-screen game about three fifths
  more (1.22, 1.47 and 1.61 times, measured 2026-11-17 after six passes at the first hour; the measurement
  before, the first without a fault of the builders' shell that had flattered the engine, was 1.28, 1.25
  and 1.85, and the plain builds alone move by a sixth between two measurements; it was 4.0, 2.2 and 6.8
  the day before). What is left is the first meeting: the guide and the sample read before a line is written, which
  these sizes do not pay back ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md)). M6's work, still.
- **Tell a story for a game.** A storyline tree, reputation, an RPG set-up, captions with voices and music
  packs are M6's, noted on 2026-11-16 and not designed. (Win and loss conditions, a score, and notes kept with a
  project were built in M6 part 3.) Round and human form still costs an agent far more than boxes do (the five
  form items, also M6's).
- **Give a module-built game more than the basics of an interface.** A project with a game file has screens,
  strings by language, saved settings, a title, pause, an outcome and a score without an executable of its own
  (the project shell). Not yet: key rebinding screens, colour-vision themes, captions, and conditions that read
  the world (a condition reads what the modules keep, the settings and the run).
- Sepulcra uses physics only for its shamblers' ragdoll deaths (gameplay is still rules, not physics). It runs on its
  Rust rules by default (`--rules lex` plays it from Lex). Modules can't load off Windows yet (no `dlopen`), and a
  module stuck in a loop that makes no requests can't be preempted.
- **Windows only** at runtime: other platforms compile but report "unsupported" (Vulkan loading isn't implemented
  off Windows yet). CI has no GPU, so rendering is checked by hand with `scripts/window_check.py`.
- **Localhost only:** no per-agent auth tokens yet, so the server must never bind beyond loopback.
- **The window's own auto camera** (no camera set) still fits every object, so one far-away object shrinks it; `sight_frame` leaves outliers out and names them.

## How the owner likes to work

- **Subagents:** they asked for subagents on milestone builds, with **adversarial review before advancing** a
  milestone. They want nothing left open.
- **Pushing:** push only when asked. They usually say "push please".
- **Honesty:** they value directness and corrections. When they believed Bevy was "the first editor that works with
  Rust", a gentle correction was welcome: Bevy is code-first, and Fyrox and Godot-rs exist.
- **Their own builds:** they asked for things built by us rather than borrowed ("full control"), for example their own
  linker. The agreed compromise: the toolchain linker plus raw-dylib already removes third parties, so the custom
  linker is parked as a long-term option.
- **Naming:** Latin-style names.
- **Test steps:** in-game test plans as `- [ ]` checklists (they use Obsidian).
- **Other work:** Fallout 4 mods in `D:\Coding Projects\AgentCreationKit`. A peer Claude session there once committed
  work by mistake, so check `git log` before committing.

## On the development laptop: what never to do

These held all through M5 and were written down nowhere in the repository until 2026-11-16.

- **Push only when the owner asks**, and only what that go-ahead named. A plain push of `main`; never a
  forced one.
- **Never run `rustup update` or change the default toolchain.** It is the owner's (1.99.1 when this was
  written). The repository's `rust-toolchain.toml` pins its own version (1.100.0), which rustup installs
  beside the default and uses in this checkout only.
- **Never delete** `target/m4-exit-approved/` and `target/m3-exit/` (the exit evidence the owner
  approved), `gallery-full/` (the gallery's full-size originals, and the raw recordings of 2026-11-12
  the owner has yet to decide on), or `.specula-cache/`. A `cargo clean` in the main checkout takes the
  first two with it: build into another folder with `CARGO_TARGET_DIR` instead of cleaning.
- **Nothing private in a tracked file or a commit message:** the owner's Windows user name, e-mail
  address, home folder paths and where their diary is kept. The repository is public.
  `tools/examen/tests/private_paths.rs` holds part of this; read a commit before it is pushed. No
  session or share links (AGENTS rule 11).
- **Hands off the person at the machine:** never move their pointer, press keys for them, take the
  keyboard's focus, raise a window over theirs or touch their clipboard. Never record or capture the
  screen: the engine's own window only.
- **An engine you start for a probe** gets `--settings DIR` or `--settings off`, and with a window
  `--no-activate`. Never start the executable with no arguments in a probe: that is the start screen,
  with the person's own list of projects, and that list never goes into a tool's answer, a capture or a
  trace.
- **Loopback only.** Never bind `0.0.0.0`, even to try a port.
- **Stop engines by their process id** (or `specula stop --settings DIR`), never by name: other sessions
  run engines too, on ports 7460 to 7499 and 7471. Take a range of your own (the live checks start at
  7720).
- **A probe that writes into assets works on a copy** of them in a scratch folder.
- **Leave the owner's other repositories alone** (their seven agent tools and the rest beside this
  folder): read them, never change them.
- **Never a bare `git stash`:** the stash is shared by every worktree and session. Set work aside with a
  commit on a branch.

## Gotchas that cost time

- **The gate's speed step failed for the machine's load** (four gates, 2026-11-23 to 28, none for the code:
  one test read 220 ms quiet and 1,254 ms beside ten builds). It now scales the budgets by a reference
  workload's time against this checkout's best (`<target>/gate/speed-reference.txt`). Its line says the
  factor. Past 8 it fails as too loaded. Deleting that file makes the next run the new best.
- **`RUSTFLAGS`:** an environment `RUSTFLAGS` *replaces* the config's flags. Use
  `RUSTFLAGS="-Dwarnings -C link-self-contained=yes"`.
- **One crate per DLL:** on windows-gnu, two crates importing the same DLL via raw-dylib → the second one's imports
  silently vanish.
- **Linker on PATH:** the LLVM-MinGW gcc first on PATH lacks libgcc (the bundled linker avoids it). In Git Bash, `link`
  is coreutils, not MSVC.
- **Shaders:** compile with `--target-env=vulkan1.3`, or you'll chase phantom shader mismatches. The SDK is at
  `C:\VulkanSDK\1.4.363.0`, and `VULKAN_SDK` isn't in the shell environment.
- **Python:** `-I` ignores `PYTHONIOENCODING`, so keep script output ASCII. Scripts that launch the engine must set its
  working directory or pass `--captures`.
- **Live check:** CI has no GPU. After GPU or window changes, run `python scripts/window_check.py` and **open the PNGs**.
- **MCP tool names:** no dots, because Claude Code rejects them.
- **Disk:** drive D: is nearly full; lane worktrees each grew 8-15 GB of `target/`. Build into C: with
  `CARGO_TARGET_DIR` (lanes use one folder each), and delete a merged worktree's `target/`.
- **An executable keeps the folder it was built from.** A game finds its assets there. A target folder moved
  to another worktree still holds the old worktree's executables until they are built again: M5's final audit
  ran 17 checks into failures on such a build (no recipes, no timelines, no grass) before it built its own.
  The live checks' runner (`examen live`) builds first; do the same before any live check in a new worktree.
- **Two style files, two jobs.** `style.json` is what models are built under (materials and palette for
  recipes): the nearest one from a recipe's folder up to the assets root, or the file `--style` names. A
  recipe's `model_build` is refused until there is one, and a new project has none yet (ROADMAP M6).
  `style.toml` is the studio's measurable rules (budgets, scale, palette distance, naming, motion
  thresholds) that `style_check`, `studio_check` and the galleries read. Sepulcra has both in
  `games/sepulcra/assets/`. Writing one where the other is wanted gives an error about a file that
  looks present.
- **A file's time says less than it seems.** It moves in steps of the clock (1 to 16 ms on Linux and
  Windows, a second on some file systems), and a copy carries the copying's time on Linux and its
  source's on Windows. A cache or a test that tells two writes apart by time alone works on one system
  and fails now and then on the other. The model library waits until a time is two seconds old before it
  compares with it; tests give files their times (`models::tests::set_time`) and hold the clock still
  (`NOW`) where "fresh" and "old" matter.
- **On Windows a module's build folder can be too deep to link.** rustc hands the linker a long list of
  arguments in a file inside the build (`<cache>/modules/<name>-<hash>/debug/build/<package>/<hash>/out/
  rustcXXXXXX/linker-arguments`), and the Rust toolchain's linker opens a path of at most 259 characters. One
  past that it reads none of its arguments and fails with words about something else (`liblto_plugin.dll not
  found`). For a module named `ambulo` that is a project folder deeper than about 150 characters: rare for a
  person's project, common for an agent's scratch folder. The engine names it (`logic_build` answers
  `build_path_too_long` with the file, its length and the limit); `--cache DIR` in a shorter folder, or a
  shallower project, builds. M5's last audit met it as one failed check out of 70, in an output folder
  one character deeper than the audit before it; the runner (`examen live`) refuses an `--out` that deep
  before it starts. Give an audit a short folder.
- **A newer Rust is a change, so the version is pinned** (`rust-toolchain.toml`, 1.100.0 since 2026-11-16;
  AGENTS rule 16). Why: the push that ended M5 passed the gate here on 1.99.1 and failed CI on 1.100.0,
  released six days before: its Cargo lays the target folder out differently (`build/<package>/<hash>/out/`
  where `deps/` was), the module build service looked for a module's dep-info in the old place, and every
  module build was refused. The engine reads both layouts now. CI used to install whatever stable was
  newest; it now installs the pinned version, and a weekly job tries the newest and blocks nothing.
- **The declared minimum Rust changes what clippy asks for.** Clippy leaves out a suggestion that needs a
  newer Rust than `rust-version` declares. Moving that from 1.85 to the pinned 1.100.0 switched two lints
  on at 153 places (`is_multiple_of`; `as_chunks` for `chunks_exact` with a constant size), in code nobody
  had touched: 134 fixed by `cargo clippy --fix`, 21 by hand. Expect the same at every move of the pin.
- **Text files are LF in every checkout** (`.gitattributes`, held by `crates/specula/tests/line_endings.rs`).
  Before it, a file written on this machine kept its LF until git next touched it and was CRLF in every fresh
  checkout: a guard that matched a line with its `\n` passed the gate in the lane's tree and failed in a
  fresh one. A checkout made before 2026-11-15 keeps its CRLF files until git rewrites them; tests must pass
  with either. A script that edits a tracked source and puts it back handles bytes: Python writes text as
  CRLF here, and `trace_check.py` handed `games/ambulo/src/lib.rs` back changed while its own comparison,
  made as text, passed. The runner now fails a check that leaves the checkout changed (git's status
  after each one).
- **Python on Windows reads text in the system's code page.** Every script names `encoding="utf-8"`, for
  files and for processes read as text (`script_settings_guard.rs` holds it).
- **Python's connect with a timeout, on Windows, often takes 10 to 26 ms** (a connect takes 0.1 ms). Through
  `urllib.request.urlopen(req, timeout=...)`, a connection a call, about one call in seven waited, and a
  check that timed a call read it as the engine's. Scripts reach an engine through `specula_mcp`'s `urlopen`,
  `connect` and `Connection`, which set the timeout after the connect (the same guard). When a call looks
  slow from a script, read the engine's own record of it first (`trace_call`): it said 0.1 ms.
- **Firewall:** never bind `0.0.0.0`, even to test a port: Windows asks about every new binary that listens beyond
  loopback (leases read the OS listener table instead).

## Open owner decisions

This is the **one list** of decisions waiting for the owner (other docs link here instead of keeping their own;
`tools/examen/tests/docs_links.rs` checks it isn't duplicated). Remove an item once it's decided and record the
answer where it applies. What was decided is recorded by date in [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md).
Not decisions of this kind, and also with the owner: the seven items of
[docs/M5_CHECKLIST.md](docs/M5_CHECKLIST.md) that keep a part for them (none has failed), the raw
recordings of 2026-11-12 (kept, for the release discussion), an Apple Developer account (theirs to talk
through with the instance on the Mac), and a Steamworks app ID (later).

Open (2026-11-24), from the elemental stones of Sepulcra (lane `m6-turres`;
[games/sepulcra/DESIGN.md](games/sepulcra/DESIGN.md), "Elemental stones"):

- **The exploding dead's blast: how far?** 3 m as built (the wall it hits and any other within
  3 m: in a lane two walls thick both go; a wall across the neighbouring lane does not), or wide
  enough to reach the next lane's walls (about 4 to 5 m on map 1: the owner's first words were
  "destroys the walls that's placed other lane"). One number in `enemies.json`; it stays 3 m
  until answered.
- **Fire on the roots of nature** (the player's own slow, from wave 5): do the dead catch fire from
  rooted cells, and do the roots burn? As built: no (a fire there would burn the player's own
  stone's work).

Both decide numbers for the elemental stones' stage 2 (the stones on the shipped map), whose list
of work is in DESIGN.md, "Elemental stones": the data and the economy; the balance swept before and
after with `tests/balance.rs`, `tests/replay.rs` and "Balance so far" moved on purpose; players'
old saves, recordings and pinned replays refused by content hash (planned: an old save refused by
name, with a new run offered); `--rules lex` refused for elemental content until the elements are
ported to Lex; the HUD's placeholder strings, charge meter and gamepad picks for nine stones; the
flash governor before lightning is shown to a person; the engine's tests that read Sepulcra's
assets; the grass budget.

## Claude's opinions and thoughts

**What is strong** and **what worries me** (written in October 2026 and still held: zero-dep suits
agents, sight from data, scope, coordination, content, competition, tokens) are in the history file, at its end.

**How M4 ran** (2026-10-28 to 2026-10-30) and **how M5 ran** (2026-11-06 to 2026-11-15, with what
to keep for M6) are in the history file, at its end.

**Recommendations for the next session** (October and November 2026) are in the history file, at
its end; the order of work is "Next, in order" above.
