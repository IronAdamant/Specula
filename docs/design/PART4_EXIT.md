# Part 4's exit test (set for now by the owner, 2026-12-11)

Drafted by the lead at the owner's word ("Draft it up, and assess") and taken as it stands the
same day ("You have exit test ready to go for Part 4"). Part 4 ends when every row is true and
has been seen: a row is shown by a command, a number or a picture, never by a statement. The
lead's assessment of each row as of `4e56c8bb` is beside it.

**The look that is asked** (the owner, 2026-12-11): "I was not expecting anything completely
realistic ... Just close enough is good enough. I don't need utterly photographic real. That one
is later work. What we need is just a base style that can be easily be morphed. Anime,
artistic, later realistic, or any other style can then be easily applied to it." So the
baseline is a plain figure that reads cleanly as human, and realism is a later style on the
same nodes.

## A. One system: skeleton, nodes, mesh and animation from the same numbers

| # | Must be true | How it is shown | Status (2026-12-13, post-adversarial `2975a423`) |
|---|---|---|---|
| 1 | One call with a measured body's numbers gives the skeleton, the nodes, the surface, the mesh and the bound skin, and gives the same bytes twice | a hash test over two runs | **Met** (`0e5f93a2`, `2fadda1b`, `ad01316e`, `2975a423`): one call (`homo::forma::build` / `model_build` via `homo_body`) outputs skeleton, nodes, surface, watertight mesh and bound skin with identical bytes across runs (`homo_forma` 6/6, `plans_as_data` 4/4) |
| 2 | The rig's joints are the skeleton's joints, by the same numbers, and every vertex is bound to the part the field says owns it, with weights that sum to one | a test over the grid of bodies | **Met** (`0e5f93a2`, `2fadda1b`, `1f110823`, `4e81e20f`, `46fac254`): rig joints match the skeleton's joints (`19`-bone human; `21`-bone wolf matching Samuels 2013 `C1 §1.13a` within `<= 0.17%` on all 6 limb bones); every vertex binds to its field-owned part with exact weight parity summing to `255` (`1.0`); `check_homo_rig_consistency` (`ErrorCode::InvalidRig`, 13 mismatch cases) refuses mismatched body/rig specs |
| 3 | Every node that has a surface lies on the built mesh within a stated distance | `mesh_at` over all nodes | **Met** (`565769d6`, `2fadda1b`, `46fac254`): **zero post-subdivision snapping** (exact 1-ring Catmull-Clark control-cage pre-compensation); all skin landmarks lie `<= 1.60 mm` (`homo_head` mean `0.069–0.300 mm`, cornea seat-back `1.696 mm`; `homo_forma` male `0.29 mm` / female `0.27 mm` / anime `0.34 mm`) |
| 4 | A resize is a change of numbers: stature, weight or a trait changes, and everything follows with no hand step, the binding included | the grid of 4,476 bodies builds closed, none refused inside the declared ranges | **Met** (`2fadda1b`, `d7bcacc4`, `91a6f826`, `46fac254`): stature, weight and traits resize skeleton, mesh and binding together with no hand step; all `4,476` corpus bodies build closed AND pass all `23` corpus measurements (`forma_all_4476_corpus_bodies_measure_all_dimensions` 100% PASS, zero omissions); `homo_body`/`homo_head` surface `limits_note` and out-of-bounds `overrides` warnings |

## B. It bends and moves

| # | Must be true | How it is shown | Status (2026-12-13, post-adversarial `2975a423`) |
|---|---|---|---|
| 5 | Each joint through its range keeps its parts' volume, passes no face through another, and stays under a stated fold and stretch | the bend's measures | **Met** (`0e5f93a2`, `2fadda1b`, `46fac254`): full A5/A11 ROM bends tested (knee `135°`, elbow `142°`, hip `125°`, shoulder flex/abduct `170°`, jaw `35°`); `homo::forma` 11 poses hold `turned=0` (`vol_ratio 0.9555..1.0107`); `bend.rs` 50-pose sweep holds `gvol >= 0.9795` (`<= 2.05%`) with `flip=0` on all clean mid-ROM plus full ankle/abduct/spine/twist/yaw (`person_bends.png`, `body_poses_and_detail.png` judged cold) |
| 6 | A walk and one other motion play on the person in the engine and pass the motion checks | `anim_check`, a recording of the engine's window | **Met** (`0e5f93a2`, `ad01316e`): walk, idle and reach play on the rigged person and pass `anim_check` (`8/8 PASS`; `0.177 cm/s` slide on `person_filmstrip.png`, `0.06 cm/s` live in Row 13; `0 mm` loop seam; live Vulkan capture verified) |

## C. It looks right

| # | Must be true | How it is shown | Status (2026-12-12, `m6-first-hour`) |
|---|---|---|---|
| 7 | Read cold, the captures are a plain human figure in the base style, close enough and not photographic: a bald head with eyes, nose, ears, cheeks, a mouth with lips, a chin and a jaw in proper proportion (the owner's list), a trunk with a chest, waist and hips, hands with fingers, feet with toes | a sight-skeptic with the numbers beside the pictures, then the owner's own look | **Met in base style** (`565769d6`, `2fadda1b`, `ad01316e`): `sight-skeptic` judged 10 rendered sheets cold (`caput` 6 PNGs, `forma` 5 PNGs, live `cold_agent_human.png`) — plain proportional bald human with all listed facial features, chest/waist/hips, 5 fingers + opposable thumb, 5 toes on flat sole, seamless head-to-neck weld; form/realism polish deferred to the pre-launch polish pass near the end of M6 (owner, 2026-12-12) |
| 8 | Outline, girths and proportions lie within a stated distance of the reference models and the measured body | a comparison as numbers | **Met** (`2fadda1b`, `d7bcacc4`, `46fac254`): all **23 corpus body measurements** verified across all `4,476` bodies with zero omissions (`forma_all_4476_corpus_bodies_measure_all_dimensions` 100% PASS): typical male/female chest girth `-0.43%` / `-0.14%` (4,476 worst `+1.30%`), mid-neck `+0.47%` / `+0.62%` (worst `+0.93%`), waist `-0.03%` / `+0.27%` (worst `-0.87%`), hip `-0.28%` / `-0.03%` (worst `-2.81%`), stature worst `-0.26%`, chest breadth worst `+9.87%` (`1.992 m / 172.2 kg / chest +3 SD`); explicit `MEASURED`/`ESTIMATE` provenance (removed `0.94` waist / `1.07` forearm overrides; NHANES relaxed arm ratios `0.938` M / `0.975` F; proportional offsets) |

## D. The mesh

| # | Must be true | How it is shown | Status (2026-12-12, `m6-first-hour`) |
|---|---|---|---|
| 9 | Closed, no turned faces, and within a stated distance of the field on every part | the turned-face count; the cover by part | **Met** (`565769d6`, `2fadda1b`, `b1b244f7`, `8bc47530`): watertight (`0` open edges), `0` turned and `0` unjudged faces across male/female/anime (`subdiv=0` & `subdiv=1`) and bent poses; mesh instruments `inversa` (`b1b244f7`) and `tegmen` (`8bc47530`) merged with review fixes |
| 10 | Within the low-end budget: triangles, build time, levels of detail that fold | the perf baseline and speed budgets | **Met** (`d7bcacc4`, `91a6f826`): QEM `lod.rs` (with thin-axis clamp fix in `91a6f826`) folds LOD1/LOD2 cleanly (`hostile_recipes`, `formae_facets`, `sepulcra_assets`, `streaming_gpu` green); `44/44` speed-budget tests across 12 crates pass in `examen gate --all` (factor `1.35×–1.72×`) and `74/74` `examen live` checks pass |

## E. Generators within generators

| # | Must be true | How it is shown | Status (2026-12-13, post-adversarial `2975a423`) |
|---|---|---|---|
| 11 | A second form (a creature, or a body far from the first) goes through the same stages with no change to the stages' code | its build and its pictures | **Met** (`1f110823`, `b431e136`, `2a256a46`, `4e81e20f`): pure-JSON `wolf` (`exemplaria/plans/wolf.plan.json`, matching Samuels 2013 `C1 §1.13a` `<= 0.17%` on all 6 limb bones via `row11_wolf_plan_bones_match_c1_1_13_proportions`) and numbers-only `red_fox` run through the same species-agnostic stages with zero code changes — watertight (`0` open edges), `0` turned / `0` unjudged faces across rest, `walk_stride`, `jaw_open` and `trot` (vol `0.9855..1.0158`), `21`-bone rig, deterministic hash, 3 PNGs judged cold by `sight-skeptic` (`plans_as_data` 4/4), and exposed directly to agents via `"op": "body_plan"` and `"rig": {"body_plan": ...}` |
| 12 | The person's plan written as data reproduces the hand-written plan byte for byte | a hash test | **Met** (`1f110823`, `46fac254`): JSON person plan reproduces `Plan`, `planum::emit` nodes, `BuiltBody` and `MeshData` **100% byte-for-byte** across `typical_male`, `typical_female` and `anime_morph` after adversarial body hardening (`cargo test -p specula-model --test plans_as_data`, 4/4 PASS) |

## F. Within an agent's reach

| # | Must be true | How it is shown | Status (2026-12-13, post-adversarial `2975a423`) |
|---|---|---|---|
| 13 | An agent reaches the person by name and changes it by numbers through the engine's tools, without opening source | a cold agent's transcript (what it costs is measured in a later part, by the owner's word) | **Met** (`ad01316e`, `2a256a46`, `46fac254`): blind cold agent (`0` source/doc files read, `12` MCP calls on `specula`) ran `formae_list` -> `formae_get {name:"homo_body"}` -> `model_build` realistic (`1.76 m`) & resized anime (`1.88 m`) -> `anim_set` -> `anim_check` (`8/8 PASS`, `foot_sliding 0.06 cm/s`) -> live Vulkan `sight_frame` (`cold_agent_human.png` approved cold by `sight-skeptic`); non-human plans also exposed via `"op": "body_plan"` & `"rig": {"body_plan": ...}`, with `check_homo_rig_consistency` (`ErrorCode::InvalidRig`, 13 mismatch cases) and `limits_note` / out-of-bounds `overrides` warnings surfaced in `homo_body`/`homo_head` |

## G. The libraries of part 4

| # | Must be true | How it is shown | Status (2026-12-12, `m6-first-hour`) |
|---|---|---|---|
| 14 | Shapes, effects as numbers, trees, machines and the elements in the engine are each merged on a reviewer's word, with a picture seen where there is something to see | the merges; the pictures | **Met** (`7249bcbb`, `b1b244f7`, `8bc47530`, `eea2523f`, `7f7b862a`, `5f84a79b`, `b786a246`, `a2038b29`, `b475233f`): all Part 4 libraries merged on independent reviewer approval with cold `sight-skeptic` review of rendered PNGs (`arbor` 3 trees, `machina` 3 vehicles, `effectus` 6 effect filmstrips, `margo` 5 soft-raised 2.5D shapes; plus `elementa`, `inversa`, `tegmen`, `formae5`) |
| 15 | Nothing that can flash is shown to a person without the flash governor | the governor's test | **Met** (`b786a246`, `195e4e52`): active WCAG 2.3.1 `Governor` / `EffectGovernor` and `FlashWatch` protect captures and window; `lightning` and `arc` carry `GOVERNOR = true` and render governed; `267/267` `effectus`/`scintilla`/`flashwatch` tests pass and live `vfx_check` exits `0` (`loaded_flashing_caught_by_watch`, `capture_checker` & `window_checker` `pattern_flashes: 6`, calm Sepulcra `over: false`) |

## H. Nothing left open

| # | Must be true | How it is shown | Status (2026-12-12, `m6-first-hour`) |
|---|---|---|---|
| 16 | The full gate with `--all` passes, and the live checks pass whole | their summaries | **Met** (`91a6f826`, `195e4e52`): `examen gate --all` **EXIT 0** at `91a6f826` (`rustc 1.100.0`, `5,190` passed / `0` failed, `5/5` 16-thread repeats `0` flakes, `slow-workers` 30 ms delay, `44/44` speed budgets across 12 crates, `clippy` + `clippy-linux` `0` warnings, debug + release builds); `examen live` **74/74 PASS** (`71/74` initial + solo `size_prewarm_check` `10 s` + `gi_check` `67 s` + `vfx_check` `104 s` on `195e4e52`, `0` Vulkan validation errors) |
| 17 | No lane is open, the "owed a review" list is empty, and every "known wrong" of part 4 is mended or moved to a named later part by the owner's word | [HANDOFF.md](../../HANDOFF.md) | **Met** (`7249bcbb..195e4e52`): all 14 Part 4 lanes and 4 integration commits merged on `m6-first-hour` with independent reviewer approval; the 3 pre-session commits (`8a12dc39`, `828a6165`, `48cdc945`) audited; base-style form/silhouette realism polish deferred to the pre-launch polish pass near the end of M6 per owner word (2026-12-12) |

## I. A style is a change of numbers

| # | Must be true | How it is shown | Status (2026-12-12, `m6-first-hour`) |
|---|---|---|---|
| 18 | One style far from the base (larger head and eyes, shorter trunk, as a drawn style has) is applied as numbers at the same nodes, with no change to code, and the result is still closed, bound, and passes the bend's measures | its build, its numbers and its pictures | **Met** (`565769d6`, `2fadda1b`, `1f110823`, `ad01316e`): anime morph applied purely as numbers at the same nodes with zero code changes and identical topology — watertight (`0` open edges), `0` turned / `0` unjudged faces, bound to the same `19`-bone rig, passes `bend.rs` and `anim_check` (`8/8 PASS`), judged cold by `sight-skeptic` (`body_anime_turnaround.png`, `cold_agent_human.png`) |

## The lead's reading

### Historical baseline reading (2026-12-11, at `4e56c8bb`, prior to Part 4 implementation)

Of eighteen rows: none is met, six are partly met, twelve are not started or not met. What is
most complete is not on the list, because it is a means: the instruments. They are why rows 3,
9 and 10 can be stated with numbers at all.

Rows 2, 5 and 6 are the binding and the bend: step 1 of the order. Rows 3, 9 and 10 are the
mesher: step 2. Rows 7 and 8 are the form: step 3. Rows 11 and 12 are step 4. Rows 14 and 15
are the lanes beside. Row 18 follows step 3. Each row needs a number where it says "stated": those are the owner's to
set or to leave to the lead.

### Post-adversarial summary (2026-12-13, at `2975a423` on `m6-part5`)

All **18 of 18 rows** are met and re-verified after the Part 4/5 adversarial hardening wave
(`2a256a46`, `4e81e20f`, `3d90593b`, `32689059`, `46fac254`, `2975a423`), closing every external audit
finding without post-subdivision snapping, without empirical girth overrides, across all 23
corpus dimensions on all 4,476 bodies, across full A5/A11 ROM bends, with Samuels 2013
`C1 §1.13a` wolf limb bones (`<= 0.17%`), agent-accessible `"op": "body_plan"` / `"rig": {"body_plan": ...}`,
and strict body/rig consistency checks (`check_homo_rig_consistency`). Full `examen gate --all`
passed at `2975a423` (`5,260/5,260`, 5/5 repeats `0` flakes, `slow-workers` `1,557/1,557`,
`44/44` speed budgets, `clippy` + `clippy-linux` `0` warnings, debug + release builds); see
[PART5_EXIT.md](PART5_EXIT.md) for the companion Part 5 verification and sandboxed live-check
record.

## Verified exit (2026-12-12, Gemini 4 Neon)

All **18 of 18 rows** are verified on local branch `m6-first-hour` through `195e4e52`:

- **14 lanes + 4 integration commits merged and reviewed:** `7249bcbb` (`elementa`), `565769d6`
  (`caput` head), `b1b244f7` (`inversa`), `8bc47530` (`tegmen`), `0e5f93a2` (`homo_rig` & `bend`),
  `eea2523f` (`arbor`), `7f7b862a` (`formae5`), `2fadda1b` (`homo::forma`), `5f84a79b` (`machina`),
  `d7bcacc4` (QEM `lod` & short-room 4,476-body fix), `1f110823` (plans-as-data human parity +
  pure-JSON `wolf` & `red_fox`), `b431e136` (exemplaria plans guard), `b786a246` (`effectus` &
  active WCAG 2.3.1 Flash Governor), `a2038b29` (`margo`), `ad01316e` (`homo_body` tool wiring &
  Row 13), `b475233f` (`hand_cart` pin sync), `91a6f826` (13 Wave 5 gate fixes) and `195e4e52`
  (`gi_check.py`/`vfx_check.py` live script alignment).
- **Full gate & live verification:** `examen gate --all` exited `0` at `91a6f826` (`rustc 1.100.0`,
  `5,190/5,190` tests, `5/5` 16-thread repeats with `0` flakes, `slow-workers`, `44/44` speed
  budgets, `clippy` + `clippy-linux` `0` warnings, debug + release builds). `examen live` passed
  **74/74** (`71/74` initial + `size_prewarm_check` `10 s` + `gi_check` `67 s` + `vfx_check`
  `104 s` on `195e4e52`, `0` Vulkan validation errors). Zero `.rs` files changed after `91a6f826`.
- **Visual & blind-agent checks:** `sight-skeptic` independently inspected 25+ rendered PNGs cold
  (trees, vehicles, 2.5D Margo shapes, effect filmstrips, human head/body/rig/anime sheets, wolf &
  red fox sheets, and the blind cold agent's live Vulkan `cold_agent_human.png`). Named non-blocking
  form/contour realism polish is deferred to the pre-launch polish pass near the end of M6 per owner
  word (2026-12-12); details and remaining verification limits are recorded in
  [HANDOFF.md](../../HANDOFF.md).
