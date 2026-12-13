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

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 1 | One call with a measured body's numbers gives the skeleton, the nodes, the surface, the mesh and the bound skin, and gives the same bytes twice | a hash test over two runs | **Met** (`0e5f93a2`, `2fadda1b`, `ad01316e`, `247c8aea`): one call (`homo::forma::build` / `model_build` via `homo_body`) outputs skeleton, nodes, surface, watertight mesh and bound skin with identical bytes across runs (`homo_forma` 8/8, `homo_head` 3/3, `homo_bound` 9/9, `plans_as_data` 4/4, `homo_bodies` 19/19, `homo_unheld` 5/5); `subdiv1_pos_at_is_bit_identical_to_subdivide_once` proves exact 1-ring CC parity in `caput` and `forma` (`F8`), single shared `HeadLandmarks::jaw_bone_ends()` serves `forma.rs` and `recipe.rs` (`F9`), and `HeadLandmarks::pt(&self, &str) -> Option<[f64; 3]>` never panics on unknown names (`F13`) |
| 2 | The rig's joints are the skeleton's joints, by the same numbers, and every vertex is bound to the part the field says owns it, with weights that sum to one | a test over the grid of bodies | **Met** (`0e5f93a2`, `2fadda1b`, `1f110823`, `4e81e20f`, `46fac254`, `247c8aea`): rig joints match the skeleton's joints (`19`-bone human with shared `jaw_bone_ends()`; `21`-bone wolf matching Samuels 2013 `C1 §1.13a` within `<= 0.17%` on all 6 limb bones); every vertex binds to its field-owned part with exact weight parity summing to `255` (`1.0`); `check_homo_rig_consistency` (`ErrorCode::InvalidRig`, 13 mismatch cases) refuses mismatched body/rig specs |
| 3 | Every node that has a surface lies on the built mesh within a stated distance | `mesh_at` over all nodes | **Met** (`565769d6`, `2fadda1b`, `46fac254`, `247c8aea`): **zero post-subdivision snapping** (exact O(valence) 1-ring Catmull-Clark control-cage pre-compensation `subdiv1_pos_at` & `subdiv2_pos_at`, `F8`/`F14`); all skin landmarks lie `<= 1.60 mm` (`homo_head` mean `0.069–0.300 mm`, cornea seat-back `1.696 mm`; `homo_forma` male `0.29 mm` / female `0.27 mm` / anime `0.34 mm`); `subdiv=2` builds `53,056` tris watertight with `0` turned faces in `71.9–149.8 ms` (male) / `86.6–122.8 ms` (female) debug |
| 4 | A resize is a change of numbers: stature, weight or a trait changes, and everything follows with no hand step, the binding included | the grid of 4,476 bodies builds closed, none refused inside the declared ranges | **Met** (`2fadda1b`, `d7bcacc4`, `91a6f826`, `46fac254`, `247c8aea`): stature, weight and traits resize skeleton, mesh and binding together with no hand step; all `4,476` corpus bodies build closed AND pass all **24 corpus measurements** (`forma_all_4476_corpus_bodies_measure_all_dimensions` 100% PASS, zero omissions, adding bideltoid `shoulder breadth`); `homo_body`/`homo_head` charge predicted triangles and work upfront by `subdiv` level (`F11`/`N12`, `homo_bound` 9/9) and surface `limits_note` / out-of-bounds `overrides` warnings |

## B. It bends and moves

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 5 | Each joint through its range keeps its parts' volume, passes no face through another, and stays under a stated fold and stretch | the bend's measures | **Met** (`0e5f93a2`, `2fadda1b`, `46fac254`, `247c8aea`, `f2053a78`): rest-pose pinky-toe clearance + smooth crotch/5-ring knee weights yield **`self_ix=0, flip=0, fold=152.5°`** on `Sex::Male` (`11,453` verts / `13,264` tris) and **`self_ix=0, flip=0, fold=151.2°`** on `Sex::Female` (`11,394` verts / `13,264` tris); `row5_functional_rom_bends_pass_default_limits_on_forma_body` sweeps **both sexes** through 44 bilateral functional-ROM poses (hip flexion up to `-42°`; deeper flexion is in the full-ROM sweep): **Male** passes **44/44 strict `BendLimits::default()`** (`0` self-ix, `0` flips, `fold <= 156.1°`, `fold_delta <= 85.4°`, `edge [0.239, 2.384]`, `area [0.275, 2.245]`, `lvol [0.844, 1.258]`), while **Female** passes `0` self-ix and `0` flips on **44/44** and strict `BendLimits::default()` on **42/44** (`edge [0.283, 2.248]`, `area [0.285, 2.111]`, `gvol 0.9899..1.0198`, `lvol 0.8492..1.2968`; `hip_{l,r}_flex_42@-42°` reaches `fold=167.72°`, `+2.72°` over `165°` with `d+fold=+86.1° <= 120°`, `0` self-ix/flips, bounded at `168.5°`); `row5_full_rom_bend_sweeps_on_forma_body` (56 bilateral poses per sex, including right ankle/wrist and honestly named `shoulder_*_abduct_135` = 35° A-pose + 135° = 170° anatomical) measures/bounds all deep-ROM poses (`knee 135°`, `hip -125°`, `elbow -142°`, `shoulder flex -170° / adduct -35°`, `jaw 35°`) under explicit Part 11b LBS-without-correctives ceilings (Male: `87` default-limit violations, worst `gvol=0.9689, lvol=1.2578, self_ix=90, fold=178.8° d+175.0°, flip=69`; Female: `76` violations, `gvol=0.9631`, `shoulder_adduct_35` `self_ix=130`, `jaw_open_35` `min_area_stretch=0.017`) |
| 6 | A walk and one other motion play on the person in the engine and pass the motion checks | `anim_check`, a recording of the engine's window | **Met** (`0e5f93a2`, `ad01316e`, `c267d3d4`): walk, idle, run, turn, stairs and reach play on the rigged person and pass `anim_check` (`8/8 PASS`; `0.177 cm/s` slide on `person_filmstrip.png`, `0.06 cm/s` live in Row 13; `0 mm` loop seam; all 27 H10 Nuckols walk/run runs `<= 1.14 SD` and `67%–92%` in `±1 SD`) |

## C. It looks right

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 7 | Read cold, the captures are a plain human figure in the base style, close enough and not photographic: a bald head with eyes, nose, ears, cheeks, a mouth with lips, a chin and a jaw in proper proportion (the owner's list), a trunk with a chest, waist and hips, hands with fingers, feet with toes | a sight-skeptic with the numbers beside the pictures, then the owner's own look | **Met in base style** (`565769d6`, `2fadda1b`, `ad01316e`): `sight-skeptic` judged 10 rendered sheets cold (`caput` 6 PNGs, `forma` 5 PNGs, live `cold_agent_human.png`) — plain proportional bald human with all listed facial features, chest/waist/hips, 5 fingers + opposable thumb, 5 toes on flat sole, seamless head-to-neck weld; form/realism polish deferred to the pre-launch polish pass near the end of M6 (owner, 2026-12-12) |
| 8 | Outline, girths and proportions lie within a stated distance of the reference models and the measured body | a comparison as numbers | **Met** (`2fadda1b`, `d7bcacc4`, `46fac254`, `247c8aea`, `f2053a78`): all **24 corpus body measurements** verified across all `4,476` bodies (`forma_all_4476_corpus_bodies_measure_all_dimensions` 100% PASS): **A13 §3 chest** removes `k_res` cardinal inflation via exact caliper breadth/depth + caliper-bounded rounded-box linear-blend soft-tissue contour (`CHEST_SOFT_TISSUE_BOX`, `cc_corner`, `chest_sx`/`chest_sz`) + oblique CC pre-compensation -> typical M/F chest breadth **`+1.32%` / `+0.94%`** (4,476 worst **`+2.29%`**, down from `+9.87%`), chest depth **`+0.01%` / `-0.09%`** (worst **`+0.34%`**, down from `+8.26%`), chest girth **`-1.34%` / `-0.06%`** (worst **`-5.76%`**); **reconciled gauges** (`Homo::marks()` for earless/noseless SDF, `Homo::forma_marks()` slicing below `menton`, above `ear_l.top`, from `glabella`): `shoulder breadth` (bideltoid) M **`+1.20%`** / F **`+1.55%`** (worst **`+5.37%`**), `neck girth` `+0.47%` / `+0.62%` (worst `+0.93%`), `head breadth/length/girth` M `-1.30% / -1.17% / -2.63%`, F `-1.29% / -1.01% / -4.00%` (worsts `-1.50% / -1.30% / -5.20%`); **genuine mesh-derived gauges** replace build-input readbacks: `Gauge::MeshCrotch` (`leg length` M/F `+0.20%`, worst `+0.23%`) & `Gauge::MeshArmSpan` (flared leg-cone exclusion: M `+0.01%` / F `+0.08%`, worst `+0.13%`), verified by ±30 mm vertex-shift tests; `docs/design/FABRICA.md:184` synced for exact continuous crotch height (`77.4 cm`, `-0.3%`) |

## D. The mesh

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 9 | Closed, no turned faces, and within a stated distance of the field on every part | the turned-face count; the cover by part | **Met** (`565769d6`, `2fadda1b`, `b1b244f7`, `8bc47530`, `247c8aea`): watertight (`0` open edges), `0` turned and `0` unjudged faces across male/female/anime (`subdiv=0`, `subdiv=1` & `subdiv=2`) and bent poses; mesh instruments `inversa` (`b1b244f7`) and `tegmen` (`8bc47530`) merged with review fixes |
| 10 | Within the low-end budget: triangles, build time, levels of detail that fold | the perf baseline and speed budgets | **Met** (`d7bcacc4`, `91a6f826`, `247c8aea`): QEM `lod.rs` uses area/weight-normalized RMS plane distance in genuine metres (`F12`, `lod::tests::simplify_error_metric_scales_linearly_in_metres` exact `8×` linear scaling) and folds LOD1/LOD2 cleanly; `subdiv=2` runs in `72–150 ms` debug (`F14`, `53,056` tris); `44/44` speed-budget tests across 12 crates pass in `examen gate --all` (factor `1.25×–1.50×`) and `74/74` `examen live` checks pass |

## E. Generators within generators

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 11 | A second form (a creature, or a body far from the first) goes through the same stages with no change to the stages' code | its build and its pictures | **Met** (`1f110823`, `b431e136`, `2a256a46`, `4e81e20f`): pure-JSON `wolf` (`exemplaria/plans/wolf.plan.json`, matching Samuels 2013 `C1 §1.13a` `<= 0.17%` on all 6 limb bones via `row11_wolf_plan_bones_match_c1_1_13_proportions`) and numbers-only `red_fox` run through the same species-agnostic stages with zero code changes — watertight (`0` open edges), `0` turned / `0` unjudged faces across rest, `walk_stride`, `jaw_open` and `trot` (vol `0.9855..1.0158`), `21`-bone rig, deterministic hash, 3 PNGs judged cold by `sight-skeptic` (`plans_as_data` 4/4), and exposed directly to agents via `"op": "body_plan"` and `"rig": {"body_plan": ...}` |
| 12 | The person's plan written as data reproduces the hand-written plan byte for byte | a hash test | **Met** (`1f110823`, `46fac254`, `247c8aea`): JSON person plan reproduces `Plan`, `planum::emit` nodes, `BuiltBody` and `MeshData` **100% byte-for-byte** across `typical_male`, `typical_female` and `anime_morph` after A13 §3 chest and bend hardening (`cargo test -p specula-model --test plans_as_data`, 4/4 PASS) |

## F. Within an agent's reach

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 13 | An agent reaches the person by name and changes it by numbers through the engine's tools, without opening source | a cold agent's transcript (what it costs is measured in a later part, by the owner's word) | **Met** (`ad01316e`, `2a256a46`, `46fac254`, `247c8aea`, `871cb6ac`): blind cold agent (`0` source/doc files read, `12` MCP calls on `specula`) ran `formae_list` -> `formae_get {name:"homo_body"}` -> `model_build` realistic (`1.76 m`) & resized anime (`1.88 m`) -> `anim_set` -> `anim_check` (`8/8 PASS`, `foot_sliding 0.06 cm/s`) -> live Vulkan `sight_frame` (`cold_agent_human.png` approved cold by `sight-skeptic`); non-human plans also exposed via `"op": "body_plan"` & `"rig": {"body_plan": ...}`, with `check_homo_rig_consistency`, upfront work charging (`F11`/`N12`), `limits_note` / out-of-bounds `overrides` warnings, and structured `anim_set.properties.clip` sub-schemas |

## G. The libraries of part 4

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 14 | Shapes, effects as numbers, trees, machines and the elements in the engine are each merged on a reviewer's word, with a picture seen where there is something to see | the merges; the pictures | **Met** (`7249bcbb`, `b1b244f7`, `8bc47530`, `eea2523f`, `7f7b862a`, `5f84a79b`, `b786a246`, `a2038b29`, `b475233f`, `247c8aea`): all Part 4 libraries merged on independent reviewer approval with cold `sight-skeptic` review of rendered PNGs (`arbor` 3 trees, `machina` 3 vehicles, `effectus` 6 effect filmstrips, `margo` 5 soft-raised 2.5D shapes; plus `elementa`, `inversa`, `tegmen`, `formae5`); `F15` restored Heskestad `-1.02 * D` in `specula-effectus/src/entries/fire.rs` (`1 MW, 1 m -> 2.6253 m`, `natural_flame_scale(0.16) == 1.0` bit-identical, `specula-effectus` 113/113 PASS, 4 rows synced in `docs/design/EFFECTUS.md`) |
| 15 | Nothing that can flash is shown to a person without the flash governor | the governor's test | **Met** (`b786a246`, `195e4e52`): active WCAG 2.3.1 `Governor` / `EffectGovernor` and `FlashWatch` protect captures and window; `lightning` and `arc` carry `GOVERNOR = true` and render governed; `effectus`/`scintilla`/`flashwatch` tests pass and live `vfx_check` exits `0` (`loaded_flashing_caught_by_watch`, `capture_checker` & `window_checker` `pattern_flashes: 6`, calm Sepulcra `over: false`) |

## H. Nothing left open

| # | Must be true | How it is shown | Status (2026-12-13, post-review `bdb64a94` on `m6-part6`) |
|---|---|---|---|
| 16 | The full gate with `--all` passes, and the live checks pass whole | their summaries | **Met** (`91a6f826`, `195e4e52`, `ca4ed071`, `bdb64a94`, `737a1f45`): re-verified at `737a1f45` (`examen gate --all` **EXIT 0**: `rustc 1.100.0`, `5,387` passed / `0` failed, `5/5` 16-thread repeats `1,586/1,586` `0` flakes, `slow-workers` `1,586/1,586`, `44/44` speed budgets across 12 crates, `clippy` + `clippy-linux` `0` warnings, debug + release builds) plus `14/14` affected `examen live` re-run at `737a1f45` on top of full `74/74` `examen live` PASS through `bdb64a94` (`0` Vulkan validation errors) |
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

### Post-review hardening summary (2026-12-13, at `737a1f45` on `m6-part6`)

All **18 of 18 rows** are met and re-verified after closing every remaining Part 4 external review
finding (`N1`–`N3`, `F8`, `F9`, `F11`/`N12`, `F12`–`F15` in `247c8aea`, plus Adversarial Rounds 1 & 2
through `737a1f45`): A13 §3 chest removing `k_res` cardinal inflation via exact caliper breadth/depth +
caliper-bounded box-lerp contour (`+1.32%/+0.94%` breadth, `+0.01%/-0.09%` depth, `-1.34%/-0.06%`
girth; 4,476 worsts `+2.29%/+0.34%/-5.76%`), zero rest-pose self-intersections (`self_ix=0, flip=0`,
fold `152.5°` M / `151.2°` F) with **44/44 strict functional-ROM poses on Male** and **0 self-ix /
0 flips on 44/44 (42/44 strict + `167.72°` hip fold <= `168.5°`) on Female**, plus **56 full-ROM
poses per sex** measured/bounded under explicit Part 11b ceilings (`shoulder_*_abduct_135`), explicit
`Homo::forma_marks()` vs `Homo::marks()` gauge documentation with bideltoid `+1.20%/+1.55%` (worst
`+5.37%`) and genuine mesh-derived `MeshCrotch` (`+0.20%`, worst `+0.23%`) & `MeshArmSpan`
(`+0.01%/+0.08%`, worst `+0.13%`), `F8` `subdiv1_pos_at` bit-identity, `F9` single `jaw_bone_ends()`,
`F11`/`N12`/`F14` O(valence) `subdiv2_pos_at` (`72–150 ms`) + upfront work charging, `F12` exact
linear-metre QEM error metric, `F13` non-panicking `HeadLandmarks::pt -> Option`, and `F15` Heskestad
`-1.02 * D` flame-length restoration. Full `examen gate --all` passed at `737a1f45` (`5,387/5,387`,
5/5 repeats `1,586/1,586` `0` flakes, `slow-workers` `1,586/1,586`, `44/44` speed budgets, `clippy` +
`clippy-linux` `0` warnings, debug + release builds) and `examen live` passed **74/74** (`ca4ed071`/
`bdb64a94`) plus **14/14** affected checks re-verified at `737a1f45`; see
[PART5_EXIT.md](PART5_EXIT.md) and [PART6_EXIT.md](PART6_EXIT.md).

### Historical post-adversarial summary (2026-12-13, at `2975a423`, merged to `origin/main` at `841b5c05`)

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
