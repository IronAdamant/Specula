# Part 5's exit verification (2026-12-13, review-hardened on `m6-part6`)

Verification record for ROADMAP M6 Part 5, "The libraries, for any game"
([EXEMPLARIA.md](EXEMPLARIA.md)), originally merged and pushed to `origin/main` at `841b5c05` and
review-hardened on local branch `m6-part6` through `737a1f45` (closing every Part 5 external review
finding `N4`–`N11`, Stage Q/P/F/H2 & `§11` closures, all 5 Bucket A cold-agent UX items, and
Adversarial Review Rounds 1 & 2 findings `M5`, `M7`, `L1`, `L2`, `L4`, `R2-M2`).
Every figure below is taken directly from checked builds, test logs and live engine captures —
never estimated.

## A. Library coverage: 17 plans, 78 kinds, 315 pinned rows

All 17 built-in plans in `crates/specula-exemplaria/src/plans/` and all **78** data-driven kinds in
`exemplaria/<plan>/<name>.kind.json` resolve, draw deterministically across seeds, build closed
across LOD0–LOD2 (cutout foliage/palm leaf cards explicitly marked open where expected), and carry
primary-source citations or explicit `"own"` provenance on every number:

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
| `quadruped` | 18 | `bear`, `boar`, `cattle`, `crocodile`, `deer`, `dog`, `elephant`, `grey_wolf`, `horse`, `house_cat`, `leopard`, `lion`, `lizard`, `pig`, `rabbit`, `rat`, `red_fox`, `tiger` |
| `skeleton` | 1 | `skeleton_warrior` |
| `tracked` | 2 | `tank`, `tracked_hauler` |
| `tree` | 10 | `date_palm`, `european_beech`, `norway_spruce`, `pedunculate_oak`, `red_maple`, `scots_pine`, `silver_birch`, `umbrella_acacia`, `weeping_willow`, `woodland_shrub` |
| `walker` | 2 | `biped_mech`, `quad_mech` |
| `water` | 5 | `calm_lake`, `coastal_sea`, `mountain_river`, `storm_ocean`, `waterfall` |
| `wheeled` | 3 | `flatbed_truck`, `hand_cart`, `small_car` |
| `winged` | 4 | `bat`, `dragon`, `griffin`, `wyvern` |
| **Total** | **78** | **17 plans, 78 kinds (7 Part 4/S0 + 67 initial Part 5 + 4 Stage Q `tiger`/`leopard`/`pig`/`rat`), 315 pinned hash rows** |

- **Determinism, library parity & §11.6 spread (`crates/specula-exemplaria/tests/library.rs`):** 4/4 PASS —
  all 78 kinds and **315 pinned rows** (`7` `box_creature` + `77 × 4`) reproduce bit-for-bit identically
  across runs and machines; `every_library_kind_1000_seed_spread_converges_within_10_pct` (**§11.6**)
  verifies deterministic 1,000-seed drawn size & trait means/SDs converge within 10% of nominal
  truncated-normal expectations across all 78 kinds.
- **Self-consistency vs. measured primary-skeleton anatomy (`N5`, `N7`, `N8`):**
  - *Rig-vs-kind self-consistency:* across `[min, mean, max]` seeds, integration suites verify
    built bone lengths match each kind's own drawn recipe targets (`<= 1.0%` on quadrupeds, chains,
    birds, arthropods, winged creatures and machines; `<= 1.5%` on `biped` stature/rig), LOD0–LOD2
    watertightness (`0` open edges, `0` turned faces on closed solids), and real superellipse
    trunk/limb cross-sections.
  - *Measured primary-anatomy tests (`N7`):* dedicated regression assertions verify built rig
    proportions directly against filed primary skeleton measurements in
    [docs/research/library/](../research/library/README.md) (`C1`, `C7`, `C11`) for `grey_wolf`
    (fore/hind unified on Samuels 2013 `C1 §1.13a` with explicit `own` paw-pad add-on, `N8`),
    `lion`, `tiger`, `leopard`, `bear`, `house_cat`, `horse`, `dog`, `rat`, and `spider`
    (switched from jumping-spider values to filed tarantula *Eupalaestrus weijenberghi* shares
    `0.276 / 0.330 / 0.394` citing `C7 1.15–1.17`, `N5`).
- **Physics & environment hardening (`N9`, `N10`, Stage P):**
  - `winged.rs` (`N9`): `C4_MAX_WING_LOADING` aligned to Witton 2008 (`223.7 N/m²`); silent
    `min_lift_area * 0.85` inflation removed in favour of explicit `outside_plan` refusal on
    overloaded nominal kinds and `wing_loading_over_c4_ceiling` facts on extreme seeded corners.
  - `water.rs` (`N10`): Beaufort force derived directly from drawn wind speed
    `B = (U10 / 0.836)^(2/3)` (removing independent `beaufort` input), and `storm_ocean` preset
    label corrected from `preset:murk` to **`preset:open_sea`**.
  - `meadow_grass` (Stage P): tightened tuft triangle count to **`<= 6` triangles**
    (`levels.near: 6`), with `E3` plant blade-size verification in `tests/env_libraries.rs`.
- **§11 verification closures (`crates/specula/tests/exemplaria_section11.rs`, `people_and_humanoids.rs` & `homo_forma.rs`):**
  - **§11.1 Volume × density mass check (mean seed `None`):** computes closed-mesh signed volume ×
    outer-envelope bulk density across all **39 animal kinds** at library mean (`seed = None`),
    comparing against drawn `weight_kg`/`mass_kg` (`biped`, `bird`, `winged`) or tabulated adult
    reference masses in `animal_mass_spec` (`quadruped`, `chain`, `arthropod`): `1030 kg/m³`
    fleshed vertebrates (`biped` `0.81–1.04×` vs `0.75–1.35×` band; `quadruped` `0.42–1.58×` and
    `chain` `0.67–1.28×` vs `0.35–2.00×` band), `1050 kg/m³` arthropods (`1.10–1.98×` vs
    `0.50–2.50×`), `825 kg/m³` flightless `ostrich` (`0.98×`), `220 kg/m³` outer-envelope bulk
    density for feathered/membrane flight meshes (`1.01–1.49×` vs `0.50–2.00×`), and `85 kg/m³`
    C4 §5 hyper-pneumatic fantasy winged (`0.81–1.23×` vs `0.50–2.00×`).
  - **§11.2 `FORM.md` checks & §11.5 ceilings (78/78, mean seed `None`):** `specula_studio::form::measure`
    verified across all **78 kinds** at library mean (`seed = None`; multi-seed draw convergence
    across 1,000 seeds is checked in `§11.6`, keeping `exemplaria_section11` fast at ~8 s): `0`
    unread, `78/78` shaded, `0` tangled and `loose_count == Some(0)` on all non-foliage plans
    (foliage `tree`/`plant` intentionally emit crossed/billboard leaf cards and frond tufts), and
    on all 39 organic creature kinds `open_m == 0`, max `razor_share = 0.380 <= 0.45`, max
    `seam_m / size = 1.081 <= 1.20` (machines, env, `skeleton`, and `humanoid_robot` intentionally
    carry sharp bevels, multi-piece assemblies, or open water/terrain boundaries). All 78 kinds
    pass `<= 64` bones, `<= 4` material roles, triangle budgets and `MAX_BUILD_WORK`.
  - **§11.4 / Stage F (`people_and_humanoids.rs` & `homo_forma.rs`):** `people_and_humanoids.rs`
    checks `[smallest, mean, largest]` extreme seeds on `villager`, `soldier` and `elder` across
    **18** `homo::measure` marks (`hanging = None`, skipping the 6 naked torso/head/neck caliper
    marks; `assert!(checked >= 15)`), while full **24-mark** `homo::measure` verification (including
    `Gauge::Hanging`, `Gauge::MeshCrotch`, `Gauge::MeshArmSpan` across all 4,476 corpus bodies) is
    proved in `crates/specula-model/tests/homo_forma.rs`.
  - **Honest scope notes for §11.3 & §11.5:** **§11.3** visual review used representative
    multi-family contact sheets and blind cold-agent Vulkan/sprite captures rather than 78 individual
    `studio_sheet` PNGs; **§11.5** asset ceilings are enforced on all 78 kinds and live Vulkan
    renders verified on RTX 4090, while a 20-specimen `perf_frame` check on an Intel iGPU awaits a
    dual-GPU / Linux / macOS host (this laptop exposes discrete RTX 4090 only).
- **Part 11b research pack unpacked:** `B6b-hair-fur-physics-supplement.md`,
  `B13-female-cross-sections.md` and `C11-quadruped-cross-sections.md` added under
  [docs/research/library/](../research/library/README.md) with zero doc-guard errors.

## B. Procedural motion generators & checks (`specula-anim`)

- **Generators:**
  - `gait`: 2-, 3- and 4-segment analytical IK (`plantigrade`, `digitigrade`, `unguligrade`,
    `sprawling`, `arthropod`), 15 named gait patterns with Alexander–Jayes cursorial
    (`1.9 * Fr^0.40`), C2 `NonCursorial` (`2.7 * Fr^0.28`, `bear`/`rat`), and Hutchinson 2006
    `Elephant` (`2.0 * Fr^0.175`) stride laws (`N11`), plus H10 Nuckols 2020 human locomotion
    (`style: human_walk`, `human_run`, `stairs`, `turn`).
  - **H10 Nuckols 2020 spread fidelity (`N4`):** all 27 kind × seed (`[min, mean, max]`) × gait
    runs pass **`mean |z| <= 1.25 SD`** (actual worst **`1.14 SD`**, down from `3.2–4.5 SD`) and
    **`>= 65%` within `±1 SD`** (actual **`67%–92%`**) across hip, knee and ankle (`villager` mean
    walk `0.87 / 1.07 / 0.75 SD`, run `0.70 / 0.42 / 0.95 SD`; `soldier` walk `1.03 / 1.10 / 0.84`,
    run `0.82 / 0.40 / 0.97`; `elder` walk `0.63 / 0.94 / 0.62`; `humanoid_robot` walk
    `0.91 / 1.03 / 0.95`, run `0.71 / 0.43 / 1.04`; `humanoid_alien` walk `0.64 / 0.87 / 0.51`,
    run `0.61 / 0.34 / 0.78`).
  - `undulate`: 8 modes (4 aquatic swim modes; 4 terrestrial snake modes).
  - `flap` & `glide`: Pennycuick (1996) wingbeat scaling, downstroke/upstroke wing fold, grounded
    perched Z-fold, and Alerstam soaring glide with banking and head stabilisation.
  - `expression`: 29-bone FACS facial presets (`neutral`, `happy`, `angry`, `surprised`, `sad`,
    `blink`, `talk`, with `talk` driving speech jaw motion) and visemes.
  - `mechanism`: wheeled rolling with Ackermann steering, rotors, articulated arm joints and 3D
    law-of-cosines pistons.
- **Motion checks, bend sweeps & `Clip::off_ground` integrity (`N2`, `N6`, `M7`, `L4`):**
  - `footfalls`, `stride`, and `rolling` run on every gait/wheeled clip (`specula-anim` **145/145**
    `#[test]` items).
  - `crates/specula-anim/tests/bend.rs` sweeps **both `Sex::Male` and `Sex::Female`** through rest
    pose (`0` self-ix, `0` flips; fold `152.5°` M / `151.2°` F), 44 functional-ROM poses (`44/44`
    strict `BendLimits::default()` on Male; `0` self-ix / `0` flips on `44/44` and `42/44` strict
    defaults on Female, with `hip_{l,r}_flex_42@-42°` at `fold=167.72° <= 168.5°`), and 56 full-ROM
    poses (`87` default-limit violations Male / `76` Female under documented Part 11b LBS ceilings).
  - `Clip::off_ground` is strictly **engine-derived** — set ONLY by airborne `flap` (strictly when
    `!is_grounded`, fixing `!is_grounded || tuck_legs`), `glide`, and aquatic `undulate`, and
    propagated by `chain`. `Clip::from_json` rejects `"off_ground"` (`UnknownName`) and `Clip::to_json`
    omits it so hand-keyed or gait clips can never spoof off-ground to bypass `foot_sliding`/`floating`
    (verified in `tests/undulate_flap.rs` and live in the Part 6 blind cold-agent run).

## C. Cold-agent UX upgrades (all 5 Bucket A items CLOSED) & 2D/3D parity

All 5 Part 5 cold-agent UX backlog items were closed in `871cb6ac` (merged at `e6365303`), hardened in
Adversarial Round 1B (`f2053a78`, merged at `66c1ee94`), and verified by a second independent blind
cold agent (`0` repo files read, driving compiled `specula.exe` over MCP on RTX 4090):

1. **Multi-species / biome variant colors (CLOSED):** `Style` supports scoped role fallback
   (`"{scope}.{role}"` -> `"{role}"`, e.g. `bear.coat` vs `coat`), and `exemplar_take` adds
   optional `colors` (max 32, validated against plan roles and `#rrggbb`/style presets) plus
   `use_kind_colors: bool` (default `false`, preserving default parity; `Kind::over` tracks
   `use_kind_colors_explicit` so child kinds can explicitly override a base kind's `true` back to
   `false`, `L1`). Round 1B (`M5`) and Round 2 (`R2-M2`, `737a1f45`) also wired `color_override`
   into terrain `splat` layers across all 10 `landform`/`water` kinds, `waterfall`'s cascade
   gradient, `tree` leafage texgraphs (`needles`, `fronds`, `broad_leaves`), and all 5 `plant`
   texgraphs (100% byte-identical when omitted, keeping all 315 default pins untouched; verified by
   vertex-color & baked `TextureSet.base_color` RGB pixel shifts in `tests/env_libraries.rs`, 9/9
   PASS). Live cold-agent render `p6_cold_variants.png` proved 10 color-distinct
   variants in one project (`arctic_wolf` `#eceff2`, `black_wolf` `#1d1f24`, `snow_bear` `#f0f2f5`,
   `crimson_dragon`, `brown_spider`, `tiger`, `leopard`, `pig`, `rat`, `villager`; distinct build
   hashes `54cc0c31a5148f76` vs `b5cd982379846e72`).
2. **Empty-project starter `style.json` hint (CLOSED):** `MINIMAL_STYLE_HINT` (~782 B, inside
   `MAX_ERROR_MESSAGE` and surviving `tidy_error`) maps all 21 exemplar plan roles + common prop
   roles; blind cold agent pasted it verbatim from `style_not_found` and built `grey_wolf`,
   `dragon`, `spider`, `villager`, `tiger`, `leopard`, `pig` and `rat` on the **first try** (`0`
   `role_unresolved`).
3. **Optional `seed` on `anim_get`, `anim_check`, `anim_set`, `anim_filmstrip` (CLOSED):**
   `model_build {recipe, seed: 7}` followed immediately by `anim_check {recipe, seed: 7}` or
   `anim_filmstrip {recipe, seed: 7}` (`L1`) hits the cached seed-7 build directly with zero
   spurious `model_building` cache-miss (verified in unit tests and live blind cold-agent run).
4. **Structured JSON sub-schemas on `anim_set.properties.clip` (CLOSED):** replaced untyped object
   + 5.4 KB prose blob with typed `clip_schema()` covering keyed clips and all 17 generator kinds
   (including `stride_law`, `hip_height`, `legs[].{coxa,duty,z,ankle_y,foot_posture}`, and
   `wobble[].scale` added in Round 1B `L1`).
5. **Terrain/water skirts & neutral sprite-bake rig (CLOSED):** `Landform` and `Water` emit
   `skirt_depth`/`placement_y_offset` facts and support optional default-preserved `skirt`
   (`"slab" | "thin" | "none"`, including `mountain_river` flushing `base` & `placement_y_offset` to
   `0.0` under `"none"` in Round 1B `L2`); `sprite_bake::job::neutral_rig()` tuned (`key_intensity: 1.32`,
   `ambient_intensity: 0.40`), verified cold on `sprite_villager_8dir_p6.png` (`768×1024`, 8×6 walk
   cells, clean alpha and uniform lighting across all 8 angles; minor non-blocking polish note:
   `walk` arms retain ~35–40° A-pose abduction for future biped gait refinement).
- **Discovery ceiling with 78 kinds:** `exemplar_list {}` returned **2,886 UTF-8 B** (`3,066 B`
  HTTP, `<= 3,072 B`), exposing all **17 plans** and **78 kinds** in one call.

## D. Gate & live check status (`737a1f45`)

| Check | Result | Exact metrics |
|---|---|---|
| `examen gate --all` (`737a1f45`, `rustc 1.100.0`, RTX 4090 Laptop GPU) | **PASSED (`exit 0`, 2h14m27s)** | Workspace `tests`: **5,387 passed, 0 failed** (`drivers_not_loaded: 0`); `repeat` (5× `specula --lib` @ 16 threads): **5/5 PASS**, **1,586** tests each, **0 flakes**; `slow` (30 ms worker delay): **1,586/1,586 PASS**; `speed`: **44/44** named speed tests (12/12 packages, load factor `1.36×–1.56×`); `clippy` + `clippy-linux` (`-Dwarnings`): **exit 0**; `build-debug` + `build-release`: **exit 0** |
| `examen live` (`ca4ed071`/`bdb64a94` 74/74 + `737a1f45` `C:/lv/p6-live-final` 14/14 affected) | **74/74 full + 14/14 final affected PASS (`exit 0`)** | Full unsandboxed RTX 4090 desktop run (`74/74`) plus final `737a1f45` re-run (`12m12s`) of `a11y_check`, `anim_check`, `audio_check`, `determinism_check`, `foliage_check`, `gmods_check`, `grass_check`, `model_gallery`, `project_check`, `save_check`, `toolscope_check`, `ui_check`, `new_project_check`, and `sprite_check` (`0` failures) |
