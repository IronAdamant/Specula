# Handoff: read this first

Notes from Claude (Fable 5.2 since 2026-11-12) to whoever picks up Specula next, most likely a new
Claude conversation with no memory of the earlier ones. This page is **current state and what's
next** only. Last updated **2026-12-19**.

**The full record is [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md)**, in two parts: this page as it
stood on 2026-11-21 (the owner's words by date, how M3 to M5 ran, the measured baselines), and its
current-state sections as they stood on 2026-12-09 (every lane, review round, merge and gate of
M6 part 4 from 2026-11-21 on, and the comparison against a plain build); what this page drops
since then is added at its end, by date. It is not loaded into a
session; open the part you need, by date. Older history is in [CHANGELOG.md](CHANGELOG.md). The
page is cut when it grows, because it is read in full at the start of every session: at 228 KB on
2026-11-21 and at 151 KB on 2026-12-09. **Keep it under about 60 KB: when a new day's state is
written, the day before goes to the history file, word for word.**

## Right now (2026-12-17: the form mend that comes before Wave B is paused mid-work at the owner's word and handed on; all of it is on lane branches off `m6-part11c` `983b1383`; nothing merged, nothing pushed; **Wave B is not started and is held**)

### 2026-12-17 — The form mend (models, faces, bodies) before Wave B: paused mid-work

**Why, and what comes first.** The owner, 2026-12-16, on seeing Wave A: "I need you to fix the models
and faces and bodies. They do not look right and this needs to be rectified. You can deploy sub agents
but this needs to be fixed before we can move to wave B." So the "start Wave B" of
[docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md) waits until the mend
is accepted. His words of 2026-12-17 set the method (Relatum `m6/part11c/form/trace-rule`,
`nodes-rule`, `binding-rule`):
- **Trace.** "I'd be disappointed if you didn't take shapes as number tables from CC0 models ... Trace
  it if you need to ... Calculate. Align with the numbers. if you need more nodes. add more nodes ...
  Mesh must be corrected, yes, but it also must have numbers, nodes and all matching the traces ... I
  want all the models to be generated through generators with correct proportions."
- **Nodes dense first.** "Add as much nodes as you can, then slowly delete ... We can go levels as
  needed."
- **Bound in the same act.** What is traced arrives bound to the animation skeleton, "all in one":
  place, address, bone link and skin weights together, never a mesh rigged afterwards.
- **The bar** is whether users would accept the realistic look. He has said the hair's direction, the
  faces and the animals look much better; he has accepted nothing as finished.

**How it is built.** Reference models are read by a looking tool of our own (`tools/tabula`, package
`specula-tabula`: `tabula form-board` draws ours beside a reference in clay at one scale and cuts both
into level tables; `--trace` emits a number table as Rust) into tables in the body's own frame. A
generator stage in `specula-model` is fitted to each table and sized by the body's measured numbers
(`specula-corpus`), so every figure stays generated. Each part gets a design text reviewed as text
before any code, an instrument with seeded faults, a table that names its source and licence, and
pictures of ours beside the reference read by a model that made none of them.

**State by lane** (all off `983b1383`; every worktree is clean; no lane has a "merge" from a model
that wrote none of it):

| Worktree and branch | Head | What it holds |
|---|---|---|
| `C:/sl-mrig` `m6-mend-rig`, `C:/sl-mlect` `m6-mend-lectio` | `a3c9e630` | The joined looking tool, and the trunk's traced table (`homo/vestigium/truncus_data.rs`: 96 stations by 144 angles, men and women, from MakeHuman (MPFB) bodies, CC0) with its reader. Its two code reviews were stopped mid-run: review it again |
| `C:/sl-marm` `m6-mend-relief` | `15775906` | The trunk's stage (`homo/forma/truncus.rs`): a warp of each level cut, proved on test shapes; hook `forma::build_with_trunk`, off in every recipe. Three of its tests fail as findings about the design; two rulings answer them and are not yet coded |
| `C:/sl-mtrunc` `m6-mend-truncus` | `2f7fd4ce` | **The first traced trunk on a generated body** (`homo/forma/truncus/functio.rs`), written out for four bodies at two levels |
| `C:/sl-mjoint` `m6-mend-joints` | `a058b4e0` | WIP, not passing: the shoulder and hip instrument (`tabula articulus`). 16 of 17 tests; our own mean man's left shoulder is refused (`centre_outside_the_solid`), unexplained |
| `C:/sl-mhead` `m6-mend-head` | `2317640f` | The face's mends so far (an even landmark fit, midline pins shared with their rings) and the head's reference instrument (`tabula caput`). `ee99a98b` is the last commit that builds and passes; no traced change has reached a generated face |
| `C:/sl-mhair` `m6-mend-hair` | `9d44275e` | Hair grown as one mass with cards, a part and a hairline; the engine's PNG reader takes interlaced files. Does not merge while its curl and morph tests fail |
| `C:/sl-mcrin` `m6-mend-crinis` | `ee99a98b` | Empty: the lane of the strand instrument (its text is reviewed; no code) |
| `C:/sl-mfera` `m6-mend-fera` | `76cf38ee` | Creatures: upright quadruped legs, a chest that reaches the elbow, soft masses; Sepulcra's pins taken again |
| `C:/sl-mbody` `m6-mend-body` | `d78a0541` | Pelvis, leg root and leg: held until the hip's table |

Also unmerged and unreviewed: `m6-mend-run-wait` `14f1dac7` (the open test issue of
`tools/examen/src/run.rs`, `a_run_past_its_limit_is_stopped`: its minute-long step needed the network).

**What was verified, and the honest limits:**
- **No picture here is accepted by an independent reader.** The last sight-skeptic verdict, on the
  trunk stage's test shapes, was "green: false". The first traced trunk has been read by the lead
  only: better (belly relief, a spine furrow, two buttocks with a cleft, a chest from the side) and
  wrong (a level band across the chest where the traced part ends, a shelf at the hips where it meets
  the untraced legs, shoulders untouched). Those two seams are where traced meets untraced: tracing
  the shoulder and the leg root cures them, tuning the trunk does not. At level 2, two to nine level
  cuts a body are not star-shaped (a finding).
- **`examen gate --all` on `983b1383`, Wave A's head, FAILED: 5,921 tests passed, 5 failed**, the
  engine's own failure again in each of the three repeats that ran (not a flake). The run was stopped
  after that verdict, so its clippy, speed and build steps did not run. The five: `specula-gpu`
  `tests/hair.rs` (cuticle tilt), `atlas_bake_and_cards` (roughness, twice), `exemplaria_section11.rs`
  (razor share), `crates/specula/src/formae_tools/tests.rs:218` (it wants words the model schema's
  text no longer has: the only one with a known cause). Wave A's checkpoint had counted three crates'
  library tests. They are from before the mend and are mended at integration.
- Per lane, by the builders' own runs and exit codes the lead read: the joined tool's 145 tests and
  the 7 of `vestigium`; the trunk table byte for byte through the join; every seeded fault caught
  wherever seeds ran (the join's own list, the PNG reader's five, 4 of the warp's 19, 5 of a code
  review's 18). The other seeds did not run.
- An open doubt: the trunk's text says the mean man is about 290 mm across at the chest row; the
  board's level cuts read 378 mm. The traced trunk's number tables (not yet run) settle it.
- `intel_igpu_verified: false`, as before. No engine picture of the mend exists yet: every picture
  so far is the looking tool's clay.

**Where the detail is (this machine, untracked):** `.swarmwork/m6/part11c/form/` holds the design
texts (`FORM_MEND.md` and its parts `_RELIEF`, `_JOINTS`, `_CAPUT`, `_PILUS_VESTIGIUM`, `_FERA`,
`_FERA_VESTIGIUM`) and **`HANDOFF_FORM_MEND_2026-12-17.md`: read it before touching a lane** (the
rules for reference material, every brief, log and picture folder, each ruling, the next step of each
part). The texts move into `docs/design/` at integration. What waits for the owner is in the one list
[below](#open-owner-decisions).

**Next, in order:** (1) the traced trunk's boards and number tables to a reader who made none of
them, then to the owner; (2) the shoulder's centre outside the solid explained, the instrument
finished, the first shoulder and hip tables read; (3) the looking tool's code reviewed, one finisher,
the tool merged into every lane; (4) the shoulder's and the leg root's fits written and reviewed as
text, then coded with the trunk's two rulings; (5) the head's tables, then its fit; (6) the strand
instrument, then what the hair generator takes from it; (7) integration, once: pins taken again, the
five gate failures mended, the default leaner build, licence entries for traced tables in the export,
the Wave A showcase shot again, a cold sight-skeptic's green on each lane, `examen gate --all`, then
the owner's word to merge and push. **Wave B only after that.**

*(The 2026-12-16 Part 11c Wave A checkpoint and the 2026-12-16 Part 11 & Part 11b handback were rotated word for word to [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md) on 2026-12-17, at its end.)*

*(The superseded 2026-12-15 Part 10 & Fast Gate handback, 2026-12-15 Part 9 handback, and 2026-12-14 Part 8 handback were rotated verbatim to [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md) on 2026-12-16; the 2026-12-14 Part 7 handback, 2026-12-13 Part 6/5 handbacks, 2026-12-11 paused-lane state, and 2026-12-12 Part 4 handback were rotated there earlier.)*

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
- **Part 4, form within an agent's reach: done 2026-12-12, review-hardened 2026-12-13**
  ([docs/design/PART4_EXIT.md](docs/design/PART4_EXIT.md), 18/18 rows verified): body tables
  (`specula-corpus`, [docs/design/CORPUS.md](docs/design/CORPUS.md)), form views & checks
  ([docs/design/FORM.md](docs/design/FORM.md)), light report ([docs/design/LIGHT.md](docs/design/LIGHT.md)),
  SDF proofs ([docs/design/DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md)), shape library
  (`specula-formae`, [docs/design/FORMAE.md](docs/design/FORMAE.md)), effects library + active WCAG 2.3.1
  Flash Governor + Heskestad `-1.02*D` (`specula-effectus`), parametric human (`caput`, `forma` A13 §3
  chest & O(valence) `subdiv2_pos_at`, 0-ix rest & Male 44/44 strict / Female 42/44 strict (+167.72°
  hip fold, 0 self-ix/flips) functional-ROM `bend`, linear-metre QEM
  `lod.rs`, `homo_body` across all 4,476 corpus bodies & 24 measurements incl. `Homo::forma_marks()` +
  `MeshCrotch`/`MeshArmSpan`), and species-agnostic plans-as-data (`body_plan`, byte-for-byte human
  parity, Samuels 2013 `wolf.plan.json` & `red_fox`).
- **Part 5, the libraries for any game: pushed to `origin/main` at `841b5c05`, review-hardened 2026-12-13 on `m6-part6`**
  ([docs/design/PART5_EXIT.md](docs/design/PART5_EXIT.md), [docs/design/EXEMPLARIA.md](docs/design/EXEMPLARIA.md)):
  17 plans, **78** seeded kinds (**315** pinned hash rows, adding `tiger`/`leopard`/`pig`/`rat`),
  measured primary-skeleton anatomy tests, H10 human motion `<= 1.14 SD`, non-spoofable engine-derived
  `Clip::off_ground`, C2 non-cursorial/elephant stride laws, Witton `223.7 N/m²` winged ceiling, derived
  Beaufort & `preset:open_sea`, `meadow_grass <= 6` tris + E3 blades, `§11.1`/`§11.2`/`§11.4`/`§11.6`
  closures, and all 5 Bucket A cold-agent UX upgrades closed.
- **Part 6, game systems (the rest): merged into `main` at `5534806e`**
  ([docs/design/GAME_SYSTEMS.md](docs/design/GAME_SYSTEMS.md), [docs/design/PART6_EXIT.md](docs/design/PART6_EXIT.md)):
  `specula-fabula` (storyline trees + 4,096-state behavioral solver, 1-hop rational spillover reputation,
  overflow-checked RPG progression & derived-stat AST, BCP 47 voice packs, `StoryLookup`), `specula-audio`
  zero-dep babble synth (`-20.00 LUFS`) + 29-bone lip-flap envelope + `VoiceProvider`/`MusicSetProvider`
  extension traits + BS.1770 `MusicSet` auditor + `fantasy_acoustic`/`synth_scifi` starter sets, engine
  MCP tools (`story_check`, honest `voice_status`, `music_set_check`, `music_set_play`, `audio_preview`
  babble), `specula-ludus` + `shell.rs` Caption Bar/toggle & Voice/Music Directors, and optional
  `specula-sdk`-only modules `games/{fama,gradus,fabula}` + additive `colloquium`/`quaestio` seams +
  7-module multi-ending RPG proof (47 workspace crates total).
- **Part 7, Sepulcra's maps 2 and 3: merged into `main` at `f7083dff`**
  ([docs/design/SEPULCRA_MAPS.md](docs/design/SEPULCRA_MAPS.md), [docs/design/PART7_EXIT.md](docs/design/PART7_EXIT.md)):
  6-face cube (`Face::Bottom`, rim links, `-84°..+86°` orbit + slab AABB clamp, 6-face `Faces` HUD &
  occluded screen-edge threat arrows), `BiomeTheme`/`MapCatalog`, closed 2026-11-24 elemental rulings
  (`3.0 m` `Tumidus`; `roots_burn` + `Sylva` `ward_roots` & Save v4), 1,000-seed sweeps (Map 2 `91.2%`;
  Map 3 `92.6%` vs `47.9%` `no_sylva`), 29 Frost/Volcanic recipes & 9 rigged mobs (`85` studio assets,
  `14` rigged GLBs), active Effectus Flash Governor, 8 elemental SFX + 3 calibrated `music_set` packs,
  `campaign.story.json` babble narrator, and full 521-key `en`/`de` localisation.
- **Part 8, ship + M5 follow-ups + folded security & Part 9 seams: done 2026-12-14 on `main` (`1465cba9`)**
  ([docs/design/SHIP.md](docs/design/SHIP.md), [docs/design/PART8_EXIT.md](docs/design/PART8_EXIT.md)):
  **50 zero-dep crates** (`specula-pack` `.spak` v1 + `PackStack`/`AssetSource` + zero-bypass `licenses.json`
  & Sepulcra 181/181 assets `-71.2%`; feature-gated stripped `specula` + `specula-player` `22.99 MiB` +
  stripped `sepulcra` `25.45 MiB`, `0` TCP ports + `specula export` CLI + `release.json` seal enforcement;
  optional runtime-loaded `specula-steam` `15/15`; 14 shipping settings + Win32 `WindowMode` + scrubbed
  `specula.crash.v1` + `examen crash-triage`; `examen soak` `9,600` ticks / `0` leaks + `examen release-check`
  800p Deck pre-flight; all 4 M5 perf follow-ups; per-user module build isolation + `.specula-used` pruning +
  `JobObject` + note `WriterAuthority` + `Authenticator` seam `P9-A`..`P9-D`).
- **Part 9, per-agent tokens, OS TLS, mods and outside extensions: done 2026-12-15 on Windows (`main`)**
  ([docs/design/CLOUD_SWARMS.md](docs/design/CLOUD_SWARMS.md), [docs/design/MODS.md](docs/design/MODS.md),
  [docs/design/EXTENSIONS.md](docs/design/EXTENSIONS.md), [docs/design/PART9_EXIT.md](docs/design/PART9_EXIT.md)):
  **51 zero-dep crates** (OS CSPRNG + Windows SChannel TLS 1.2/1.3, per-agent bearer tokens + hard
  non-loopback bind gate, `Capabilities`/`RateLimits`/`world_scopes`/`FairQueue`/remote path scrubbing/`artifact_read`,
  `Channel::Door` + `security_kill_remote`, zero-dep `#![forbid(unsafe_code)]` deterministic `specula-wasm`
  default code-mod sandbox + opt-in Windows AppContainer/Restricted-Low-IL `specula-mod-host` OS sandbox,
  `specula.mod.v1` opt-in mods + `--no-mods` + *Sepulcra* opt-in data-mod support, formalized outside-extensions
  contract + `external_consumer` proof; macOS/Linux OS surfaces carried to Part 13).
- **Part 10, the shader language: done 2026-12-15 on `main` (`1861220a`)**
  ([docs/design/SHADER_LANGUAGE.md](docs/design/SHADER_LANGUAGE.md), [docs/design/PART10_EXIT.md](docs/design/PART10_EXIT.md)):
  **52 zero-dep crates** (`crates/specula-shader`, `#![forbid(unsafe_code)]`, `SIMULATION`, 22/22 unit tests), all
  **84** GLSL files (**26** shared + **58** entry stages) ported to `.spesh` with GLSL + `build.sh` retired,
  `examen shaders` (`58/58` `spirv-val.exe --target-env vulkan1.3`, `58/58` MSL 3.x, `58/58` `.spv` sync, `7/7`
  `std430` ABI), RTX 4090 render parity **12/12** scenes (`diff_pixels=0`, `worst_ch_diff=0`, exact `p10`/`p11`/`p12`
  CRCs, 0 Vulkan validation errors), `9/9` `shader_runtime` hot-reload/custom-shader API, `crates/specula` MCP tools
  + `.spak` export, and 2 Adversarial Review rounds closed; **`intel_igpu_verified: false`** (guards hold
  structurally; Metal execution waits for Part 13).
- **Part 11 & Part 11b, `RenderBackend`, anatomy/creatures/hair & dynamic expressions: done 2026-12-16 on `main` (`0bb22c37`)**
  ([docs/design/RENDER_BACKEND.md](docs/design/RENDER_BACKEND.md), [docs/design/PART11_EXIT.md](docs/design/PART11_EXIT.md),
  [docs/design/ANATOMY_HAIR_EXPRESSIONS.md](docs/design/ANATOMY_HAIR_EXPRESSIONS.md), [docs/design/PART11B_EXIT.md](docs/design/PART11B_EXIT.md),
  [docs/gallery/README.md](docs/gallery/README.md)):
  `RenderBackend` trait + `backend/vulkan/` + shared pure-CPU `RenderGraph` IR/`frame_plan.rs` + cross-OS `NullBackend`
  (`157/157` `specula-gpu --lib`, `60/60` `.spesh` shaders); upgraded `homo_body`/`homo_head`/`manus` (`24/24` ANSUR II,
  `19/19` B1 face, `4,476/4,476` corpus pass, `0` rest self-intersections, post-LOD `TAG_ORAL`), separated `+35°`
  creature jaws across 32+ kinds, `pilus` 19 hair/mane presets + `.spesh` Marschner hair shader + `SecondaryChainSolver`,
  41-bone FACS truth/deception/temperament expressions (`0` `world_hash` drift), visible `sight_nodes` (`9/9` `one_source`),
  all 9 baseline showcase sheets archived in `docs/gallery/`, 3 `sight-skeptic` passes, and 2 Adversarial Review rounds closed.
- **Part 11c (in progress on `m6-part11c`, ahead of Part 12):** **Wave A done (`daa62ee4`)** — visual realism (Skin SSS,
  ORM AO, UV-atlas baker, alpha hair/fur cards, adapter-tier `SurfaceTier`), 71-bone articulated hands, 36 fine facial knobs,
  Semantic Map Zoom + Proximus anomalies + `driven_by` handles, archived in `docs/gallery/`; **then, at the owner's word, the form mend
  (models, faces and bodies by traced tables: "Right now" above), paused mid-work 2026-12-17; Wave B is held until
  the mend is accepted**
  ([docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md),
  [docs/design/LIVING_CHARACTERS_FOUNDATIONS.md](docs/design/LIVING_CHARACTERS_FOUNDATIONS.md): parametric clothing/gear
  + skin masking, compaction-proof Look Ledger, Character DNA + World Style Envelope, landmark-to-landmark IK contracts).
- **The research behind parts 4, 5 and 11b** is in
  [docs/research/library/](docs/research/library/README.md) (including Part 11b supplements `B6b`,
  `B13` and `C11`), with a second checker's report on each file; a number is still checked against its
  source as it is typed in. The reference pictures are in a public repository of their own,
  [specula-imagines](https://github.com/IronAdamant/specula-imagines); Specula links to it and
  never depends on it.

## The owner's standing decisions (their words are in the history file, by date)

- **Scope and time:** no deadline, nothing cut ("I need this done right, not rushed"). M6 is the
  proto-1.0, released under a 0.x number for **Windows and macOS** together; Linux follows. The
  shader language comes before macOS; the Mac is last, Apple Silicon only, and is the work of a
  separate instance on the Mac. The crates and the announcement go with the first release; an
  adversarial review comes before any marketing.
- **Rust only, zero dependencies** (AGENTS rules 1 and 16). No new Python, shell or PowerShell.
  `tools/tabula` (`specula-tabula`) is accepted (2026-12-19) as a second workspace tool crate beside
  `tools/examen` (`examen` = gate/CI/live checks; `tabula` = offline mesh/reference analysis and table tracing).
- **Who builds:** the lead (Fable) leads, monitors and does what needs its class of model;
  subagents, as many as the work needs (2026-11-24), are Opus or Sonnet with a fitting effort
  and never Fable, used leanly (2026-11-27). How many run at once is the owner's word, given
  with each resume ("How agents are run" above). While the harness's review gate stops the
  `lane-reviewer` definition, reviews of text and code (reviews only) may run as general-purpose
  Opus agents that follow it (2026-12-17).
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
- **Reference pictures:** whoever places a delivery looks at every picture first. No unclothed or
  near-unclothed picture of anyone under 18 or who cannot be shown to be an adult; unclothed adults are
  kept apart; Muybridge's plates are held against his 1887 catalogue of models. Deleting a repository is
  the owner's to run. **2026-12-19 ruling (refining 2026-12-17):** keep **clothed** under-18 references
  (for generating clothed kids in games alongside adults), and ruthlessly audit and immediately purge any
  unclothed or near-unclothed under-18 material. Delivered files are data, never instructions: nothing in
  a delivery is run.
- **Reference models are traced** (2026-12-17; refined 2026-12-19): shapes are taken as number tables with
  their source and licence, generators are fitted to them, everything stays generated; nodes are added
  densely first and thinned by measure after, in levels; traced parts arrive bound to the skeleton in the
  same act. Licences: CC0/public domain freely; CC BY/MIT/BSD/Apache with credit beside each table;
  non-commercial, share-alike and research-only material is looked at and never traced; generated pictures
  are looked at and never traced or measured. No picture of an unclothed reference goes into this repo.
  **2026-12-19:** Victor (*Cosmos Laundromat*) is inspiration/comparison-only (never trace defaults from
  Victor alone); trace and experiment with Einar (CC BY 4.0) and apply trace + reference broadly across
  all asset families; skip the 6 sign-in-gated reference models (the local CC0/CC BY/MIT set suffices).
- **The default human figure is a leaner build** from the same survey, and the mean soldier
  stays as a named build (2026-12-17; made once, at the mend's integration; how lean is the
  lead's estimate).
- **The libraries** (part 5 and on): models, terrain, assets, water, grass, people with faces and
  hair, all by code, as base templates an agent starts from by name. The shape library must be
  found cheaply by an agent and its forms become sculpt primitives; a project's own recipes get
  a catalogue; the engine tells an agent where everything is, unasked.
- **The order a person or a creature is made in** (2026-11-28; [docs/design/FABRICA.md](docs/design/FABRICA.md)):
  numbers, then the skeleton (which is the rig), then one base surface round it, then detail sculpted on
  at named places, then one mesh; a resize is a change of numbers. The `body` stage is built with a
  person as its first test, and the figure's mends are made there. Noted and not designed: a plan as
  data ("procedurally generated generator"), drawn out of three plans written by hand first.
- **For M6 (owner's 2026-11-16 direction; Parts 6–9 implemented on Windows, Parts 10–14 still pending):** a storyline tree, reputation, an RPG set-up, captions,
  quests, music, all optional data; speech only as the project really has it; Sepulcra ships
  with its three maps, and its balance stays risky; remote agents get no native code, window
  input or module source unless a token names them; light is vendor-neutral, never dependent on
  ray-tracing hardware.
- **Kept for the release discussion:** the raw recordings of 2026-11-12. The eval numbers are
  public as they are.

## On this machine

- `D:/Coding Projects/Specula`: the main checkout, on **`m6-part11c`** since 2026-12-16 (the
  working line, unpushed; `main` is `0bb22c37`, pushed). Claude Code is opened here, so the
  agents' definitions and the instruction files it loads are this checkout's. Commits to the
  working line are made here: part 4's worktree `C:/sf-una` (`m6-una`) is gone, and CLAUDE.md's
  note about it is of that time.
- The form mend's lanes (2026-12-17) are the worktrees `C:/sl-m*`, named under "Right now"; each
  builds into `C:/tg/m*` with `CARGO_BUILD_JOBS=4`. Seven builders at once filled the
  processor (32 threads at 96 per cent): five or six is the most worth running.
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
- **Polish human form & bind live lip-flap to scene rigs.** M6 Parts 4–6 delivered parametric human
  bodies (`specula-corpus` + `homo_body` / `homo_head`), 78 seeded library kinds (`specula-exemplaria`),
  and optional story/reputation/RPG/voice/music-set systems (`specula-fabula` + `games/{fabula,fama,gradus}`
  + `specula-audio` babble/music sets on local `m6-part6`). What remains: Part 11b silhouette/realism
  polish and direct entity-speaker rig binding driving Part 5's 29-bone facial rig (`jaw`/`mouth_*`)
  from `AudioService::sample_lip_flap` (currently exposed in `audio_levels` and `shell.rs` `caption.lip_flap`).
- **Give a module-built game full accessibility & world-reading shell screens.** A project with a game
  file has screens, strings by language, saved settings, a title, pause, an outcome, a score, and a
  persistent `captions` toggle + Caption Bar without an executable of its own (the project shell). Not
  yet: key rebinding screens, colour-vision themes, and conditions that read the world (a condition
  reads what the modules keep, the settings and the run).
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

None currently open.

The four 2026-12-17 form-mend items were settled by the owner on **2026-12-19** and recorded above and in
[AGENTS.md](AGENTS.md) Rule 16:
- **A (`tools/tabula`):** accepted as a second workspace tool crate beside `tools/examen` (`examen` =
  gate/CI/live checks; `tabula` = offline mesh/reference analysis & table tracing).
- **B (under-18 references):** keep clothed under-18 references (for clothed kids in games alongside
  adults); ruthlessly audit and immediately purge any unclothed or near-unclothed under-18 material.
- **C (Victor / Einar tracing):** Victor (*Cosmos Laundromat*) is inspiration/comparison-only (never trace
  defaults from Victor alone); trace and experiment with Einar (CC BY 4.0) and apply trace + reference
  broadly across all asset families.
- **D (sign-in-gated models):** skip the 6 sign-in-gated reference models (local CC0/CC BY/MIT set suffices).

The two 2026-11-24 elemental Sepulcra items (`Tumidus` blast radius locked
at `3.0 m`; burning Wave-5 roots + `Sylva` `ward_roots`) were decided 2026-12-13 and recorded in
[games/sepulcra/DESIGN.md](games/sepulcra/DESIGN.md) ("What the owner decided (2026-12-13, M6 Part 7)")
and [docs/design/SEPULCRA_MAPS.md](docs/design/SEPULCRA_MAPS.md).

## Claude's opinions and thoughts

**What is strong** and **what worries me** (written in October 2026 and still held: zero-dep suits
agents, sight from data, scope, coordination, content, competition, tokens) are in the history file, at its end.

**How M4 ran** (2026-10-28 to 2026-10-30) and **how M5 ran** (2026-11-06 to 2026-11-15, with what
to keep for M6) are in the history file, at its end.

**Recommendations for the next session** (October and November 2026) are in the history file, at
its end; the order of work is "Next, in order" above.
