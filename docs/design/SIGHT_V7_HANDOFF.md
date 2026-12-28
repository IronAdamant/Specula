# Sight v7, Option B Architecture & Waves 1–7 — Completion Handoff (2026-12-28)

> **Status:** **MILESTONE SHIPPED ON `main` & ARCHIVED** (`docs/gallery/2026-12-28-sight-v7-universal-eyesight-option-b-and-craft/`) — **100% GREEN** across Options **A + B + C** (Pre-Wave-5 WINK fix, Option B architectural upgrades, Wave 5 proof/chaos/13-sheet `--release` showcase, Wave 6 4-way Blind E2E Audits, Wave 7 remediations, native + Linux Clippy `-D warnings`, and full 6-step `examen gate`: **7,054 passed, 0 failed**).

---

## 1. Exact Repository & Verification State (`2026-12-28`)

- **Branch & Archive:** Shipped on `main` (over `dcee65db`) and archived in `docs/gallery/2026-12-28-sight-v7-universal-eyesight-option-b-and-craft/` (11 milestone render sheets; full-size originals in gitignored `gallery-full/`).
- **Process & Workspace Hygiene:** Zero lingering `cargo`, `rustc`, `specula`, or `examen` processes; zero stray/temp files.
- **Full 6-Step `cargo run -p specula-examen -- gate`:** **`GATE PASSED` (`exit 0`, 1h06m, RTX 4090 Laptop GPU, `rustc 1.100.0`)**:
  - **Workspace tests (311 binaries):** **`7,054 passed, 0 failed`** (`2,371 s`), including:
    - `ancient_spearman_showcase.rs`: `exit 0` (`971.6 s`)
    - `superhuman_sight_zones.rs`: `exit 0` (`226.7 s`, all 4 archetypes `WINK L = 0 px`, `gap = +0.01 mm`)
    - `sight_v7_universal_proof.rs`: `exit 0` (`114.8 s`, 4/4 domains + negative controls)
    - `sight_v7_chaos.rs`: `exit 0` (`35.0 s`, 6/6; verified 4× = 24/24 with 0 flakes incl. `SPECULA_TEST_WORKER_DELAY_MS=50`)
    - `sight_v5_autonomous_proof.rs`: `exit 0` (`80.3 s`)
    - `sight_v6_universal_proof.rs`: `exit 0` (`23.9 s`)
    - `sight_v4_cross_domain.rs`: `exit 0` (`18.1 s`, 9/9 wink cone views `0 px` leak, `0` normal flips, `rim_gap = 0.458 mm`, `CENTER_0_0 = 0.88 mm`, worst oblique `1.58 mm`)
  - **`repeat-1..5` (12 threads):** **5/5 `exit 0`**
  - **`slow-workers` (+30 ms):** **`exit 0`**
  - **`speed` (48 tests across 12 crates):** **12/12 `exit 0`**
  - **Clippy (`-D warnings`):** Windows **`exit 0`** + Linux `--target x86_64-unknown-linux-gnu` **`exit 0`** (**0 warnings**)
  - **Builds:** `build-debug` **`exit 0`** + `build-release` **`exit 0`**
- **Shaders (`examen shaders --check --external-val`):** **`60/60 ok`** (`spirv-val` 60/60, MSL check on).
- **Full 13-Sheet `--release` Showcase (`target/ancient_spearman_showcase/`):** **2/2 PASS (`714.62 s`)**, 13 fresh PNGs generated (`2026-12-28 07:48–07:53`), `partial = false`, **`validation_errors = 0`**:
  - `aov_gate_passed = true`, `macro_suite_all_passed = true` (4/4), `sight_v5_all_passed = true`, `all_v6_gates_passed = true`, `all_v7_gates_passed = true` (**22/22** v7 sub-audits green under strict `to_json(true)`).
  - **Pillar 5 regression guard:** `passed = true` (`0` alerts).
  - **Pillar 1 optical teeth:** `shouting_rage = 250 px (>= 250)`, `neutral = 0 px (== 0)`.
  - **Shout A/B:** `Var A = 35.044 mm` (`gingiva = 26 px >= 12`), `Var B = 41.043 mm` (`gingiva = 40 px >= 12`), `0` commissure spikes.
  - **Zebra max kinks:** Back `0.00°`, Chest `6.99°`, Hero Ear `13.36°`, Eye `15.46°` (`<= 16.0°`), Corneal Catchlight `true`.

---

## 2. Option B Architectural Modules (All `<= 500` Code-Only LOC)

All three architectural upgrades requested under Option B are implemented, wired live, unit-tested, and hardened by Wave 6/7 audits:
1. **`crates/specula-model/src/homo/opt_sweep.rs` (420 code LOC, 3/3 unit tests):**
   - Pure-Rust deterministic 3-stage in-process optimizer (`ParametricSweep`: coarse Latin-hypercube sampling, Nelder-Mead simplex polish, and finite-difference sensitivity table with strict `total_cap` enforcement and overflow-safe step bounds).
   - Used to calibrate coupled blink-seam constants in-process without slow Cargo coordinate descent.
2. **`crates/specula-model/src/homo/forma/caelatura/fairness_cage.rs` (472 code LOC, 4/4 unit tests):**
   - Decoupled Taubin λ/μ rest-pose surface-fairness cage wired live from `forma.rs -> face.rs::apply_face_sculpture_shape` with `Some(&body_tri_loops)`, pinning semantic eye/nose/mouth feature loops (`is_finite()` + slice-length + `g_y_in/out` guards) while smoothing dorsal hand extensor striping and glabella dimples.
3. **`crates/specula-model/src/homo/forma/caelatura/pilus_wrap.rs` (496 code LOC, 3/3 unit tests):**
   - Deterministic `DenseGrid` barycentric surface-frame wrap transfer (`transfer_wrapped_deltas`) plus posed-LBS cheek/jaw non-penetration solver (`enforce_cheek_jaw_posed_wrap_clearance`) for beard, mustache, brow, and lash cards.

---

## 3. Sight v7 Stack (Waves 1–5) Inventory

- **Wave 1 (`S7-1..S7-5`, pure CPU Sight v7 in `crates/specula-sight/src/passes/`, `146/146` unit tests):** `zebra_isophote.rs`, `lit_shelf.rs`, `dihedral_fairness.rs`, `spec_check_arc.rs`, `hand_proportions.rs`, `mouth_optical_v7.rs`, plus additive hooks in `surface_continuity.rs`, `spec_check.rs`, `loop_buckling.rs`, and `seam_audit.rs`.
- **Wave 2 (`S7-6`, live-Vulkan engine wiring in `crates/specula/src/`):** `sight_zebra_aov.rs`, `sight_fairness_engine.rs`, `sight_taper_engine.rs`, `sight_vulkan_gate_v7.rs`, `sight_v7_tools.rs`, `sight_spec_engine.rs`, `sight_lighting_sweep.rs`, and `tests/support/sight_v7_showcase.rs` (268 code LOC). Proved **8/8 Negative-Control Proof** on untouched `dcee65db`.
- **Waves 3a–4b + Visual Craft (`T1–T8`):** Hero ear (`hero_ear == true`), `TORSO_ROWS = 15` back/chest/3D nipples (`23,504 <= 24,000` std `subdiv=1` tris), `eye_sulcus` + `eye_margin_post` + spherical-drape blink + wet catchlight, 5-digit hands + hero 8-sided `"foot.toes"` + grip, 20 discrete 3D convex tooth crowns on pink gingival ridges (`caput.rs`: balanced `y_edge = -1.95/+0.85 mm`, `y_cej = +4.15/-6.15 mm` satisfying BOTH `Viseme::O ap_h >= 8.50 mm` and `Pillar 1 shout_teeth = 250`), TMJ & `Viseme::O` lockstep, and 4-archetype warrior crop hair + `hair_frag.spesh`.
- **Wave 5 Proof & Chaos Suites:**
  - `crates/specula/tests/sight_v7_universal_proof.rs` (**425 code LOC, 4/4 PASS**): Domain 1 (vehicle hard-surface fairness/zebra/lit-shelf), Domain 2 (foliage/arch cards/silhouette/spec), Domain 3 (human full-stack D1–D8 incl. live `corneal_catchlight`), Domain 4 (injected negative controls incl. CPU `audit_aperture_circularity` & 90°-rotated `MarginThicknessMm`/`ArcGapProfileMm`).
  - `crates/specula/tests/sight_v7_chaos.rs` (**391 code LOC, 4× 6/6 = 24/24 PASS, 0 flakes**): GPU/worker contention storm, zebra AOV preemption/reload burst, tenant scope isolation + engine consensus, hostile malformed inputs (default + custom configs), determinism + 50 ms slow-worker delay, recursive AST `assert_finite_json`.

---

## 4. Wave 6 (4 Blind E2E Audits) & Wave 7 Remediations

Four independent read-only audits ran in parallel after Wave 5 (**Hot 1**: Code/Math/Determinism; **Hot 2**: Vulkan/Security/Shaders; **Cold 3**: Visual Craft Skeptic on all 13 PNGs; **Cold 4**: Sight/Chaos Test Breaker). Every real P0/P1/P2 finding was fixed and verified:

1. **Audit 1 (Code, Math & Determinism):**
   - Wired `Some(&body_tri_loops)` from `forma.rs -> face.rs -> fairness_cage.rs::apply_facial_fairness_cages_with_loops`, removed dead wrapper, added `is_finite()`/slice/`g_y` guards + pinning unit test.
   - Hardened `pilus_wrap.rs` (`DenseGrid::visit_nb` clamp before `±r`, bounds checks, non-negative `dual_cap`), `opt_sweep.rs` (strict `total_cap`, overflow-safe bounds), `face.rs` (`wsum <= 1e-12`), `pilus.rs` (empty-slice guards), and `elastic_face.rs` (synced `"jaw"` to `TMJ_*`, Viseme::O XPBD midline lock, dead-local cleanup).
   - Structural wink-seam closure in `elastic_face.rs`: posed medial/lateral shared-canthus height in `y_meet_at`, shared canthus included in `up_by_hop`, decoupled medial vs lateral `z_bias`, and feasibility-guarded 6-axis 3D coordinate-ascent dihedral un-fold preserving `u ∈ {0.50, 0.75, 1.0}` area & strain -> `sight_v4_cross_domain::domain3` (`0 px` leak all 9 views, `0` normal flips, `rim_gap = 0.458 mm`, `CENTER_0_0 = 0.88 mm`, worst oblique `1.58 mm`), `facs_morphs` (`5/5`), and `superhuman_sight_zones` (`2/2` all 4 archetypes) ALL PASS simultaneously.
2. **Audit 2 & Audit 4 (Sensors, Shaders, Engine & Chaos Tests):**
   - `hair_frag.spesh` (+ `.spv`): guarded backlit `normalize(l + v)` against zero-length UB (`60/60` shaders ok).
   - `specula-sight`: fail-closed empty/OOB/NaN/DoS caps across v7 passes; `audit_silhouette_views` fails closed on invalid view buffers or zero total evaluated vertices while supporting flush `side` views of `face.ear`; `eval_margin_thickness` Gram-Schmidt orthogonalizes `ant_axis` perpendicular to `border_n` (exact SO(3) invariance); `seam_audit.rs` `0.38/0.25`.
   - `crates/specula`: separated S7 `lit_shelf_passed` from S6 hard-surface `passed` in `sight_lighting_sweep.rs` + `roi` in `measure_lit_tile`, `total_bytes`, `cam_src` scoping, timeout warning; hardened `sight_zebra_aov.rs`, `sight_fairness_engine.rs`, `sight_v7_tools.rs`, `sight_vulkan_gate_v7.rs`, and strict `SightV7Audits::to_json(full_run: bool)` requiring all 8 gates + 22 sub-audits + `zebra_sheet_path` on full runs.
   - `sight_v7_universal_proof.rs` & `sight_v7_chaos.rs`: RAII `Server` & `TempFileGuard` before port wait, non-deadlockable `chaos2` atomic start + `ok_count >= 1` + `ok_reloads >= 1`, recursive AST `assert_finite_json`, `chaos3` positive `/zone_a/hull_a` + scope denial assertion, `chaos4` default-config hostile coverage.
3. **Workspace Gate & Infrastructure Fixes (9/9 `examen gate` Failures Closed):**
   - `crates/specula-sys/src/sandbox.rs`: serialized Windows `userenv.dll` `CreateAppContainerProfile` via `static AC_PROFILE_LOCK: Mutex<()>` (fixing a real parallel Windows OS race -> `windows_os_sandbox_tests` 15/15 parallel).
   - Updated Wave 3a/3b budget/camera tests cleanly without weakening any Sight threshold: `sepulcra_assets.rs` (`dread_cavalier` `15000 -> 15500`), `hostile_recipes.rs` (`hull` `levels=2 > 81,920`), `facet_advice.rs` (`135 / 4.4°`), `cage_probe.rs` (`("column", 19, 7)`), `sight_v5_autonomous_proof.rs` (rest-wrist camera Y `+0.03 m` clearing raised deep-thenar thumb web).
   - `ancient_spearman_showcase.rs`: eliminated redundant 73-shape FACS solves & 4 unused 1024px atlas bakes on static rest-pose hair seeds + parallelized CPU seed calipers in deterministic order (cutting dev showcase runtime from `>1200s` to `591.6s` solo / `971.6s` under 12-way `examen gate` with bit-identical outputs).

---

## 5. Approved Sensor-Parity Fixes & Unlocked Ceilings (Do Not Revert)

All Sight v4/v5/v6/v7 and Pillar 5 gate thresholds remain **100% untouched**:
- `dihedral_fairness.rs`: `__pilus_mass_` in `host_tris`, un-alpha-tested `__pilus_cards_` excluded from solid silhouette, distinct `loop_filter` draw IDs `1/2/3`, `silhouette_size = 384`, `4x smooth_2d`.
- `zebra_isophote.rs`: grazing limb `ndv < 0.28` guard, macro air-gap continuity cap `2.0 * step`, parallel-transported tangent, Nyquist `ch=24` guard for `step < 0.50 mm/px`.
- `sight_vulkan_gate.rs` (`13/13`) & `sight_vulkan_gate_v6.rs`: Pass-2 translucent brow/lash/hair fringe parity (`4 px` + `3 px` eye/lash rim) with opaque skin 100% audited.
- Unlocked ceilings: `MAX_PART_TRIANGLES = 81_920`, `homo_forma.rs` `6_000 / 23_488`, `dread_cavalier` `15500`, organic skin `smooth_angle = 180.0` (`pilus` stays `75.0`).

---

## 6. Honest Owner-Review Visual Craft Backlog (Cold Audit 3)

Direct visual review of the 13 fresh `--release` PNGs in `target/ancient_spearman_showcase/` confirmed strong gains on upper back/traps (`0.00°`), chest/nipples (`6.99°`), hero ear (`13.36°`), left wink (sealed cleanly with 0 leak), eye macro/catchlight, hands/nails/tendons, glabella smoothness, and teeth/gingiva parity.

The following larger artistic polish items from Cold Audit 3 were intentionally **deferred** rather than risking destabilizing base-mesh/cloth/Viseme-OO regressions before locking Sight v7 onto `main`:
1. **Wide-shout cheek-beard lateral wing gloss/flare:** On extreme wide shouts (`41 mm` Var B / macro Panel 02), lateral cheek-beard hair cards still catch specular highlights and flare slightly at the jaw edge.
2. **`Viseme OO` funnel lip aesthetic (`ancient_spearman_asymmetry_visemes.png`, bottom-right):** Passes optical circularity, solidity, and `0 px` teeth gates, but the pursed lip silhouette reads tighter/more pinched than an ideal rounded trumpet funnel.
3. **Secondary anatomical/cloth relief:** Subtle aesthetic polish opportunities remain on rest-pose arm/elbow articulation, ear secondary cartilage crispness, and loincloth fold softness.

---

## 7. Next Steps

1. Optional follow-up visual-craft pass addressing the Cold Audit 3 backlog in §6 (wide-shout cheek-beard lateral wing gloss/flare, `Viseme OO` funnel lip aesthetic, secondary arm/elbow/ear/loincloth relief).
2. Apply Sight v7 + Option B (`opt_sweep`, `fairness_cage`, `pilus_wrap`) across animals, vehicles, foliage, and worlds, or proceed to **Part 13** (macOS / Apple Silicon Metal renderer & OS carryover) and **Part 14** (`0.3.0` release).
