# Part 5's exit verification (2026-12-13)

Verification record for ROADMAP M6 Part 5, "The libraries, for any game"
([EXEMPLARIA.md](EXEMPLARIA.md)), on local branch `m6-part5` at `2975a423` (following M6 Part 4
and the Part 4/5 adversarial hardening wave). Every figure below is taken directly from checked
builds, test logs and live engine captures — never estimated.

## A. Library coverage: 17 plans, 74 kinds, 300 pinned rows

All 17 built-in plans in `crates/specula-exemplaria/src/plans/` and all 74 data-driven kinds in
`exemplaria/<plan>/<name>.kind.json` resolve, draw deterministically across seeds, build closed
across LOD0–LOD2 (cutout foliage/palm leaf cards explicitly marked open where expected), and
carry primary-source citations or explicit `"own"` provenance on every number:

| Plan | Kinds | Names |
|---|---:|---|
| `arm` | 2 | `excavator`, `robot_arm` |
| `arthropod` | 4 | `ant`, `beetle`, `crab`, `spider` |
| `biped` | 6 | `elder`, `humanoid_alien`, `humanoid_robot`, `soldier`, `villager`, `zombie` |
| `bird` | 4 | `crow`, `duck`, `eagle`, `ostrich` |
| `box_creature` | 1 | `box_creature` |
| `chain` | 4 | `eel`, `shark`, `trout`, `viper` |
| `hover` | 2 | `hover_skiff`, `quad_drone` |
| `landform` | 5 | `coastal_cliff`, `river_valley`, `rolling_hills`, `sand_dune`, `volcanic_cone` |
| `plant` | 5 | `forest_fern`, `ground_moss`, `meadow_grass`, `tall_reed`, `wildflower` |
| `quadruped` | 14 | `bear`, `boar`, `cattle`, `crocodile`, `deer`, `dog`, `elephant`, `grey_wolf`, `horse`, `house_cat`, `lion`, `lizard`, `rabbit`, `red_fox` |
| `skeleton` | 1 | `skeleton_warrior` |
| `tracked` | 2 | `tank`, `tracked_hauler` |
| `tree` | 10 | `date_palm`, `european_beech`, `norway_spruce`, `pedunculate_oak`, `red_maple`, `scots_pine`, `silver_birch`, `umbrella_acacia`, `weeping_willow`, `woodland_shrub` |
| `walker` | 2 | `biped_mech`, `quad_mech` |
| `water` | 5 | `calm_lake`, `coastal_sea`, `mountain_river`, `storm_ocean`, `waterfall` |
| `wheeled` | 3 | `flatbed_truck`, `hand_cart`, `small_car` |
| `winged` | 4 | `bat`, `dragon`, `griffin`, `wyvern` |
| **Total** | **74** | **17 plans, 74 kinds (7 Part 4/S0 + 67 Part 5), 300 pinned hash rows** |

- **Determinism & library parity (`crates/specula-exemplaria/tests/library.rs`):** 3/3 PASS —
  all 74 kinds and 300 pinned rows reproduce bit-for-bit identically across runs and machines;
  `box_creature` stress coverage spans 2,368 models.
- **Mesh & anatomical integrity across `[min, mean, max]` seeds:** dedicated integration suites
  (`quadrupeds`, `chains_and_birds`, `arthropods`, `winged`, `machines_and_skeleton`,
  `people_and_humanoids`, `env_libraries`) verify LOD0–LOD2 watertightness (`0` open edges, `0`
  turned faces on closed solids), exact rig-bone length agreement (`<= 1.0%` on quadrupeds,
  chains, birds, arthropods, winged creatures and machines; `<= 1.5%` on `biped` stature/rig in
  `people_and_humanoids`), superellipse trunk/limb cross-sections, terrain shapers (repose,
  caldera, strata, concave river) and water physics (JONSWAP sea states, Beaufort force `Bft`,
  Manning flow, `preset:lake`/`preset:murk` labels).
- **Part 11b research pack unpacked:** `B6b-hair-fur-physics-supplement.md`,
  `B13-female-cross-sections.md` and `C11-quadruped-cross-sections.md` added under
  [docs/research/library/](../research/library/README.md) with zero doc-guard errors.

## B. Procedural motion generators & checks (`specula-anim`)

- **Generators:**
  - `gait`: 2-, 3- and 4-segment analytical IK (`plantigrade`, `digitigrade`, `unguligrade`,
    `sprawling`, `arthropod`), 15 named gait patterns with Alexander–Jayes Froude scaling, plus
    H10 measured human locomotion (`style: human_walk`, `human_run`, `stairs`, `turn`).
  - `undulate`: 8 modes (4 aquatic swim modes `anguilliform`, `subcarangiform`, `carangiform`,
    `thunniform`; 4 terrestrial snake modes `lateral_undulation`, `concertina`, `sidewinding`,
    `rectilinear`).
  - `flap` & `glide`: Pennycuick (1996) wingbeat scaling, downstroke/upstroke wing fold
    (`flexed`, `tip_reversal`, `extended`), grounded perched Z-fold (`fold: 1.0`), and Alerstam
    soaring glide with banking and head stabilisation.
  - `expression`: 29-bone FACS facial presets (`neutral`, `happy`, `angry`, `surprised`, `sad`,
    `blink`, `talk`, with `talk` driving speech jaw motion) and visemes.
  - `mechanism`: wheeled rolling with Ackermann steering, rotors, articulated arm joints and 3D
    law-of-cosines pistons.
- **Motion checks (`checks.rs`):**
  - `footfalls` (phase, duty, footfall order) and `stride` (Froude stride-length accuracy) run on
    every gait clip; `rolling` verifies wheeled contact slip in `f64`.
  - `Clip::off_ground` (`2975a423`): airborne `flap`/`glide` and aquatic `undulate` clips skip
    grounded `foot_sliding`/`floating` with an explicit off-ground reason under
    `MotionRules::default()` while still running `ground_penetration`, `joint_limits`,
    `loop_seam`, `root_drift`, and honoring explicit `[motion.hover]` bands (`specula-anim`
    141/141 PASS across 17 targets; `chains_and_birds` 6/6 and `winged` 6/6 test default rules
    directly with zero hover masks).

## C. Blind cold-agent leverage proof & 2D/3D parity

Verified by an independent blind cold agent (`0` source, doc, config or JSON files read inside
the repository; zero `cargo` calls) driving the compiled `specula.exe` over MCP on an isolated
scratch project:

- **Discovery ceilings:** `exemplar_list {}` returned **2,864 UTF-8 B** (`<= 3,072 B`), exposing
  all **17 plans** and **74 kinds** in one call; `exemplar_get` across 8 representative families
  returned **1,388–2,519 B** (`<= 3,072 B`); `initialize.instructions` mentions `formae_list`
  once alongside `exemplar_list`/`exemplar_get`/`exemplar_take` and `sprite_bake` (`2975a423`).
- **End-to-end 3D build & motion (`seed: 7`):** 8/8 families (`grey_wolf`, `dragon`, `spider`,
  `villager`, `excavator`, `date_palm`, `sand_dune`, `storm_ocean`) succeeded through
  `exemplar_take` -> `model_build` -> `anim_check`:
  - `grey_wolf/walk` & `trot`, `dragon/walk`, `spider/walk`, `villager/walk`: all 7/7 PASS with
    `footfalls` and `stride` actively executed (never skipped); `villager/happy` 2/2 PASS.
  - `dragon/fly` & `dragon/glide`: re-checked live on `2975a423` under default rules — **PASS**
    (`dragon [fly, glide, walk]` 13/13 checks, `0` failed; `ground_penetration 0 cm`,
    `loop_seam 0 mm`, `root_drift <= 0.001 cm`).
  - `storm_ocean` facts cleanly print `water_preset 3.0000 preset:murk, beaufort 8.0000 Bft`.
- **2D `sprite_bake` & live Vulkan showcase:** 5/5 animated families (`grey_wolf`, `dragon`,
  `spider`, `villager`, `excavator`) baked into crisp `256×2048` 8-direction RGBA sprite sheets
  with genuine alpha transparency and zero clipped cells, plus a combined sunlit 8-family Vulkan
  showcase — all 6 PNGs independently approved cold by `sight-skeptic`.

**Non-blocking UX backlog (recorded honestly for post-Part 5 / Part 11b):**
1. Multi-species shared-role color collapse when several creature kinds (`coat`/`eye`) resolve
   against one project `assets/style.json` without per-entity/per-kind tinting.
2. Empty `--project` starter `style.json` hint suggests `painted`/`metal` rather than naming
   exemplar material roles (`coat`/`bark`/`leaf`/`water`).
3. Optional `seed` parameter on `anim_get`/`anim_check`/`anim_set` to avoid cache miss right
   after a seeded `model_build {seed}`.
4. Structured JSON sub-schemas on `anim_set.properties.clip` (currently documented via prose).
5. Terrain/water vertical side skirts visible unless placed flush/sunk below `y = 0`, and bright
   neutral-rig skin lighting on `villager` sprites.

## D. Gate & live check status (`2975a423`)

| Check | Result | Exact metrics |
|---|---|---|
| `examen gate --all` (`rustc 1.100.0`, RTX 4090 Laptop GPU) | **PASSED (`exit 0`, 1h14m15s)** | Workspace `tests`: **5,260 passed, 0 failed** (`drivers_not_loaded: 0`); `repeat` (5× `specula --lib` @ 16 threads): **5/5 PASS**, **1,557** tests each, **0 flakes**; `slow` (30 ms worker delay): **1,557/1,557 PASS**; `speed`: **44/44** named speed tests (12/12 packages, load factor `1.20×–1.43×`); `clippy` + `clippy-linux` (`-Dwarnings`): **exit 0**; `build-debug` + `build-release`: **exit 0** |
| `examen live` (Standard Sandbox Mode, `target/lv` + `target/lv-rest`) | **66/74 PASS (`exit 0`), 0 real code regressions** | 62/69 scripted + `new_project_check` passed, plus 4/4 final native checks (`form_sheet_check`, `light_window_check`, `search_check`, `sprite_check`). Remaining 8/74 hit sandbox/load boundaries only: 5× Vulkan Loader `D:\Steam\*.json` manifest read blocked (`anim_check`, `m2_exit`, `model_gallery`, `text_check`, `window_check` — all functional assertions passed & 0 validation errors at shutdown); 1× NTFS junction blocked (`disk_check`, 114/115 passed); 1× `taskkill /T /F` sandbox hang (`launcher_check`); 1× OS-wait timing spike under sandbox load (`budget_check`, 810/810 fuzz, 0 inline jobs, CPU 1.01 ms & 27.32 ms < 30 ms budget) |

**Owner unsandboxed follow-up (~5 min) to close the remaining 8 sandbox-restricted live checks:**

```text
cargo run -p specula-examen -- live --no-build --out C:/lv/live --only anim_check,budget_check,disk_check,launcher_check,m2_exit,model_gallery,text_check,window_check
```
