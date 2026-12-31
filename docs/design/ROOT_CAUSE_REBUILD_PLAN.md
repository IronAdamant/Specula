# Specula Root-Cause Architectural Rebuild & Remediation Plan

**Status:** Master Engineering & First-Principles Mathematical Plan (**DO NOT EXECUTE YET** — awaiting architectural sign-off).  
**Date:** 2026-12-30  
**Companion Forensic Ledger:** [discovery.md](discovery.md) (`37` root-cause findings `DISC-A1..A8`, `DISC-B1..B8`, `DISC-C1..C6`, `DISC-D1..D6`, `DISC-E1..E5`, `DISC-F1..F8`).  
**Governing Rules:** [AGENTS.md](../../AGENTS.md) (`zero_dep`, `#![forbid(unsafe_code)]` outside FFI, WASM portability F6, `engine_thread_guard`, `disk_guard`, `clock_guard`, `write_policy`, Rust-only tooling), [HANDOFF.md](../../HANDOFF.md) ("Text first" mathematical specification, independent review with seeded faults, `<= 4` active lanes), and extreme modularity (`<= 500` code-only LOC per new or rebuilt module, max 3-strike circuit breaker on coupled constants).

---

## 0. Guiding Design Principles (Ending the Patch-and-Mask Cycle)

Every recurring regression surfaced in [discovery.md](discovery.md) came from violating one of six invariants. Every wave in this plan enforces all six as hard architectural laws:

1. **Sensors & Assertions Become Honest First (Red Before Green):** All 25+ masked gate wrappers, `superseded_legacy_diagnostics` diversions, `SPECULA_ENFORCE_PHASE_GATES` opt-outs, `R^T` SE(3) un-rotation cheats, and watered-down chaos AU vectors are un-masked **before** any mesh or solver code is touched. Every sensor ROI is projected from 3D anatomical landmarks or `ProvenanceTableIR` loops — never 2D pixel bounding boxes plus integer pixel margins.
2. **True Scale & Single-Source CPU/GPU Rig Parity Before Any Geometry Tuning:** `BuiltBody.head_landmarks` (`face_scale = 1.000`) is handed directly into Stage 4a/4b (ending the `+12.2%` `"head.face.vertex"` scale inflation), and one canonical hybrid evaluator (`specula-anim::facial::hybrid_eval`) drives both Vulkan GPU uploads and `specula-sight` CPU pose snapshots (ending double-applied 41-bone + 79-morph snapshots, `"tongue"` jaw-hijacking, and the 3 conflicting jaw-angle formulas) **before** any facial sculpt or morph solver is calibrated.
3. **Topological Provenance Over Spatial Guessing:** Mesh generators already know which vertex belongs to which digit ring, tarsal loop, lip ring, or neck row. Skinning weights, loop masks, and `SightScorecard` part lookups read deterministic topological provenance (`VertexProvenance` / `ProvenanceTableIR`), never 3D Euclidean Voronoi balls or merged material names.
4. **Surface-Closed-Loop Solvers Over Empirical Offset Tables:** Hand grip flexion bisects directly against rest-measured phalanx volar flesh radii and the target prop's local cross-section SDF (`14–45 mm`, tapered, oval, curved). Secondary cloth colliders and apron widths are fitted directly from the generated host body mesh cross-sections at build time. Stage-4b perioral hair/beard wrap projects cards outside a 3D posed oral-aperture clearance frustum.
5. **Physiological Biomechanics Over Contradictory Constraints:** Closed-loop sphincter contraction (`Viseme::O`) uses camera-invariant 3D trumpet geometry with **anisotropic circumferential relaxation + inner mucosal roll-out** (never `-0.130 * dz` camera-ray parallax hacks or fake `align_radial_nrm` vertex normals). Mutually exclusive sphincter and dilator FACS AUs pass through smooth antagonist simplex normalization. Primary eyelid blink rotates around the spherical eyeball center on bones rather than chording straight through the cornea.
6. **Extreme Modularity (`<= 500` Code LOC) & Bounded Pagefile Memory:** Every new or rebuilt module is single-purpose and strictly `<= 500` code-only LOC. Cross-process `.scache` persistence uses atomic write-temp-sync-rename, full transitive crate fingerprints, and a process-cooperative thread semaphore bounded safely within the 4.7 GB Windows pagefile.

---

## 1. Dependency Architecture & Wave Execution Order

```mermaid
flowchart TD
    W0["Wave 0: Infrastructure, Atomic StageDiskCache, Pagefile Thread Pool, Transitive Hash & Hygiene (DISC-F1..F4, F6, F7)"]
    W1["Wave 1: 3D-Projected/Dimensionless/SE(3) Sight Sensors, Skeleton-Aware model_fit & Full Gate Un-Masking (DISC-D1..D6, E1..E5)"]
    W2["Wave 2: Direct HeadLandmarks Handoff (s = 1.0) & Single-Source CPU/GPU Hybrid Facial Rig Parity (DISC-A1, A6, A7)"]
    W3["Wave 3: Base Mesh Anatomy — Sex/Age/Adipose Face & Teardrop Bust, Topological Skinning, 6-Ring C2 Ear, Oral & Quadruped Sockets (DISC-B1..B8)"]
    W4["Wave 4: Anisotropic Trumpet Viseme::O, AU Antagonist Simplex, Spherical Blink, PBD Dental Barrier & Continuous Perioral Beard/Hair (DISC-A2..A5, A8, C5, C6)"]
    W5["Wave 5: Surface-Closed-Loop SDF Hand Grip IK (14-45 mm), Mesh-Fitted Cloth Drape, Garment Trim Ribbons & Grazing Dark-Skin Shader (DISC-C1..C4, F5)"]
    W6["Wave 6: Touched Monolith Decomposition (<= 500 Code LOC), Seeded-Fault Reviews, Un-Watered Hot/Cold/Chaos E2E & Full examen gate --all (DISC-F8)"]

    W0 --> W1
    W1 --> W2
    W2 --> W3
    W3 --> W4
    W3 --> W5
    W4 --> W6
    W5 --> W6
```

> [!IMPORTANT]
> Waves 0 -> 1 -> 2 -> 3 are strictly sequential prerequisites because Wave 1 establishes honest sensors, Wave 2 removes the `+12.2%` `face_scale` distortion and double-applied CPU bones, and Wave 3 locks rest-pose base mesh topology and vertex provenance. Once Wave 3 locks base mesh topology, **Wave 4 (Facial Expressions + Perioral Hair/Beard)** and **Wave 5 (Hand Grip IK + Cloth Drape + Garments + Grazing Skin Shader)** touch disjoint crates/modules and can execute in parallel isolated worktrees (`<= 4` active workers total).

---

## 2. Complete 37-Issue Traceability Matrix (`DISC-A1` – `DISC-F8`)

| ID | Summary of Root Cause | Disposition | Target Wave & Lane | Primary Module(s) (`<= 500` Code LOC Target) |
|---|---|---|---|---|
| `DISC-A1` | `"head.face.vertex"` typo inflates `face_scale` by `+12.2%` (`1.1233`) | `CORRECT` | Wave 2 (Lane 2A) | `recipe.rs`, `facs_morphs.rs`, `landmarks.rs` |
| `DISC-A2` | `corr_viseme_o.rs` (`2,989` LOC) planar `l/l0>=0.50` contradiction + `-0.130*dz` ray + fake normals | `REBUILD` | Wave 4 (Lane 4A) | `elastic_face/viseme_trumpet.rs` (**new**, replaces `corr_viseme_o.rs`), `elastic_audit.rs` |
| `DISC-A3` | Stage-4b mustache card pitched into `Viseme::O` bore (`build = -0.25` `solidity = 0.8877`) | `REBUILD` | Wave 4 (Lane 4C) | `caelatura/pilus_oral_cone.rs` (**new**), `pilus_wrap.rs`, `barba.rs` |
| `DISC-A4` | Zero antagonist AU inhibition + `/ 0.612` `1.95x` midline-crossing explosion | `REBUILD` | Wave 4 (Lane 4B) | `specula-anim/src/facial/antagonist.rs` (**new**), `blendshape.rs` |
| `DISC-A5` | 4-way `pbd.rs` dental barrier gap (`"pucker"` `1.25 mm` tooth clip) | `CORRECT` | Wave 4 (Lane 4B) | `elastic_face/dental_barrier.rs` (**new** split from `pbd.rs`) |
| `DISC-A6` | Split 41-bone vs 79-morph rig, CPU double-deform, `"tongue"` hijack, double gaze, 3 jaw formulas | `CORRECT` | Wave 2 (Lane 2B) | `specula-anim/src/facial/hybrid_eval.rs` (**new**), `facial_deform.rs`, `geom.rs`, `interact.rs` |
| `DISC-A7` | 5 CPU/GPU skinning & normal divergences (`CustomCorrective`, `Eight`, `det(M)`, `v_normal`, `u8` sum) | `CORRECT` | Wave 2 (Lane 2B) | `hybrid_eval.rs`, `geom.rs`, `sight_measure.rs`, `mesh_vert.spesh` |
| `DISC-A8` | Linear-morph eyelid blink chords straight through spherical cornea at `t = 0.5` | `REBUILD` | Wave 4 (Lane 4B) | `hybrid_eval.rs`, `elastic_face/eyelid_arc.rs` (**new**) |
| `DISC-B1` | Duplicate `rete.rs` + sex-blind `face.rs` + shrinking `fairness_cage` -> forehead V-craters & lip split | `REBUILD` | Wave 3 (Lane 3A) | `caelatura/craniofacial_relief.rs` (**new**, replaces `face.rs`), `rete.rs`, `fairness_cage.rs` |
| `DISC-B2` | `46%–68% BONE_JAW` on anterior larynx (`R_THROAT`) shreds exposed throats in shouts | `CORRECT` | Wave 3 (Lane 3C) | `caput/rete.rs`, `caelatura/topo_skin.rs`, `facs_morphs.rs` |
| `DISC-B3` | Conical 1-col polar breasts, `half_body.rs:1223` `m_k` leak, fat/age-blind `muscle.rs` | `REBUILD` | Wave 3 (Lane 3B) | `caelatura/mammary.rs` (**new**), `half_body.rs`, `muscle.rs` |
| `DISC-B4` | Euclidean Voronoi ball/segment re-skinning overwrites finger/eyelid/lip ring ownership | `REBUILD` | Wave 3 (Lane 3C) | `caelatura/topo_skin.rs` (**new**), `arm_hand.rs`, `rete.rs`, `forma.rs` |
| `DISC-B5` | 5-way incompatible control-cage fork between `head_detail: true` and `false` | `REBUILD` | Wave 3 (Lane 3C) | `homo/tier_lod.rs` (**new**), `rete.rs`, `half_body.rs`, `arm_hand.rs`, `leg_foot.rs` |
| `DISC-B6` | `13,428`-tri 14-ring hero ear (`15.3%` of body!) breaks `Topo-Flow` (19 poles) & `Curvature` (`336 m^-1`) | `REBUILD` | Wave 3 (Lane 3D) | `caput/pinna.rs` (**new**), `rete.rs`, `facies_detail.rs` |
| `DISC-B7` | Detached floating pink lingual gum triangles, Chiclet teeth & flat bright oral back wall | `CORRECT` | Wave 3 (Lane 3D) | `homo/caput.rs`, `caput/oral_cavity.rs` (**new** split) |
| `DISC-B8` | Hardcoded world-coord creature teeth/claws/eyelids on `quadruped` (`kaelen_creature.png`) | `REBUILD` | Wave 3 (Lane 3D) | `specula-exemplaria/src/plans/quadruped.rs`, `e2e_diverse_recipes.rs` |
| `DISC-C1` | `interact.rs` grip overfit to `35 mm`, bone-line pen telemetry, mid-palm pin, inverted `24 mm` MCP cap | `REBUILD` | Wave 5 (Lane 5A) | `homo/hand_envelope.rs` (**new**), `specula-anim/src/grip_solver.rs` (**new**), `interact.rs` |
| `DISC-C2` | `SecondaryChainSolver` femur-length capsules (`l*0.284`), `±182 mm` width, sitting/abduction clip | `REBUILD` | Wave 5 (Lane 5B) | `homo/cloth_colliders.rs` (**new**), `specula-anim/src/secondary.rs` |
| `DISC-C3` | `vestis.rs` `Robe`/`Tunic` emit zero chains & `skirt_front`/`skirt_back` do not exist | `CORRECT` | Wave 5 (Lane 5B) | `vestis/skirt_chains.rs` (**new**), `vestis.rs`, `secondary.rs` |
| `DISC-C4` | Saw-tooth Gouraud vertex-color trims, jagged sleeveless axilla cutouts & fixed metric offsets | `CORRECT` | Wave 5 (Lane 5B) | `vestis/trim_ribbon.rs` (**new**), `vestis.rs` |
| `DISC-C5` | Sub-pixel stipple upper eyelashes under macro Pass-1 hard `core_cut` alpha discard | `CORRECT` | Wave 4 (Lane 4C) | `hair_frag.spesh` (+ `.spv`), `pilus.rs` |
| `DISC-C6` | Disjoint `w_jaw = 0.42` Voronoi beard split (`1,118 px` tear slits), staircase cheek cards & comb hairline | `REBUILD` | Wave 4 (Lane 4C) | `pilus/perioral_curtain.rs` (**new**), `pilus/hairline_shingle.rs` (**new**), `barba.rs`, `massa.rs` |
| `DISC-D1` | 13 screen-space gates derive ROIs from 2D pixel bboxes + magic margins & `64 px` kernel jumps | `REBUILD` | Wave 1 (Lane 1A) | `specula-sight/src/roi_3d.rs` (**new**), `sight_vulkan_gate*.rs`, `zebra_isophote.rs`, `lit_shelf.rs` |
| `DISC-D2` | World `+X/+Y/+Z` hardcoding & unscaled adult-male `mm` bounds break SE(3) & stature invariance | `CORRECT` | Wave 1 (Lane 1A) | `specula-sight/src/anatomical_frame.rs` (**new**), `anatomy_gates.rs`, `relief_floor.rs`, `foot_proportions.rs`, `craft_v3_*.rs` |
| `DISC-D3` | `run_model_fit` passes `None` for skeleton, silently disabling limb relief & `bone:*` rules | `CORRECT` | Wave 1 (Lane 1B) | `sight_fit_engine.rs`, `scorecard.rs` |
| `DISC-D4` | `SightScorecard` part-vs-material mismatch (`1000 mm` sentinel), parent-local sockets & weak floor check | `CORRECT` | Wave 1 (Lane 1B) | `scorecard.rs`, `param_sweep.rs`, `AssetIR::from_specula_model` |
| `DISC-D5` | `sight_compact.rs` queries nonexistent `"measured"` (`delta: 0.0`) & ignores `lit_shelf_passed` | `CORRECT` | Wave 1 (Lane 1B) | `sight_compact.rs` |
| `DISC-D6` | `camera_focus.bone` sweeps in attached `1.80 m` spears, garments & long hair | `CORRECT` | Wave 1 (Lane 1B) | `sight_focus.rs` |
| `DISC-E1` | Outer `"passed": true` stamped over inner `passed == false` in v5/v6 Vulkan & lighting sweep gates | `UNMASK` | Wave 1 (Lane 1C) | `sight_vulkan_gate.rs`, `sight_vulkan_gate_v6.rs`, `sight_lighting_sweep.rs` |
| `DISC-E2` | 3 compounding spike exemptions in `audit_commissure_white_spikes` (`mouth_optical_v7.rs`) | `UNMASK` | Wave 1 (Lane 1C) | `mouth_optical_v7.rs` |
| `DISC-E3` | 13 live failures diverted to `superseded_legacy_diagnostics` + dead `"pbr_audit"` + `!child_failed` drop | `UNMASK` | Wave 1 (Lane 1C) | `ancient_spearman_showcase.rs`, `sight_v7_showcase.rs` |
| `DISC-E4` | 8 failing phase audits hidden behind unset `SPECULA_ENFORCE_PHASE_GATES` in `superhuman_sight_zones` | `UNMASK` | Wave 1 (Lane 1C) | `superhuman_sight_zones.rs` |
| `DISC-E5` | Neutered chaos AUs, unasserted subgates, `R^T` un-rotated SE(3) cheat, prop-less grip & red `hot_e2e_1` | `UNMASK` | Wave 1 (Lane 1C) | `e2e_chaos_stress.rs`, `e2e_diverse_models.rs`, `e2e_diverse_recipes.rs`, `facs56_viseme_grip.rs` |
| `DISC-F1` | Active `engine_thread_guard` panic on `crates/specula/src/stage_disk_cache.rs` | `CORRECT` | Wave 0 (Lane 0A) | `stage_disk_cache.rs`, `engine_thread_guard.rs` |
| `DISC-F2` | Non-atomic `book().write` truncation race & permanent `dst.exists()` `.scache` corruption freeze | `CORRECT` | Wave 0 (Lane 0A) | `stage_disk_cache.rs`, `stage_cache.rs` |
| `DISC-F3` | `4.7 GB` pagefile OOM multiplication (`parallel.rs` × `128 MB` `StageCache` × nested `thread::scope`) | `CORRECT` | Wave 0 (Lane 0B) | `specula-model/src/build_pool.rs` (**new**), `stage_cache.rs`, `parallel.rs` |
| `DISC-F4` | `build.rs` misses `specula-corpus`/`formae`/`core` & subdirs; `hash_stage4a_key` omits scalar landmarks | `CORRECT` | Wave 0 (Lane 0A) | `crates/specula-model/build.rs`, `stage_cache.rs` |
| `DISC-F5` | `mesh_frag.spesh` unattenuated `(1 - N·V)^5` grazing sebum/IBL blowout on dark skin (`82°` rim) | `CORRECT` | Wave 5 (Lane 5C) | `mesh_frag.spesh` (+ `.spv`) |
| `DISC-F6` | MCP `25 s`/`30 s` cutoffs vs `61.5 s` cold builds, orphaned `model_fit` workers & `model_schema` gaps | `CORRECT` | Wave 0 (Lane 0C) | `tools.rs`, `sight_fit_engine.rs`, `recipe/schema.rs` |
| `DISC-F7` | Bare `< 10.0 s` flaky assert, 3 `file:///D:/` doc links, `massa.rs` CRLF & WASM-unsafe `thread::scope` | `CORRECT` | Wave 0 (Lane 0C) | `sight_model_fit.rs`, `docs_links.rs`, `docs/design/*.md`, `massa.rs`, `build_pool.rs` |
| `DISC-F8` | Oversized newly split untracked files (`774–2,734` code LOC) & touched monolith bloat | `REBUILD` | Wave 6 (All Lanes) | Split touched/new files strictly `<= 500` code-only LOC |

---

## 3. Detailed Wave-by-Wave Mathematical & Engineering Specifications

---

### Wave 0 — Infrastructure, Crash-Safe `StageDiskCache`, Pagefile Budget & Workspace Hygiene (`DISC-F1..F4, F6, F7`)

#### 0.1 Crash-Safe Cross-Process `StageDiskCache` & `engine_thread_guard` Compliance (`DISC-F1, F2, F4`)
- **Off-Engine-Thread Contract ([stage_disk_cache.rs](../../crates/specula/src/stage_disk_cache.rs), [engine_thread_guard.rs](../../crates/specula/tests/engine_thread_guard.rs)):**
  - `BookStageDiskStore::{load_blob, save_blob}` runs exclusively inside offloaded `recipe::build` worker threads (`Engine::offload` / background build pool) or one-time process startup (`attach_engine_stage_disk_cache` before the engine loop enters).
  - Add an explicit runtime thread-role assertion (`debug_assert!(!crate::workers::on_engine_thread())`) inside `load_blob` and `save_blob`, and register `stage_disk_cache.rs` with exact counts and architectural justification in `engine_thread_guard.rs::ALLOWED` so `cargo test -p specula --test engine_thread_guard` passes `100%`.
- **Atomic Write-Temp-Sync-Rename & Self-Healing Reads (`DISC-F2`):**
  - Replace `disk::book().write(...)` in `save_blob` with `disk::book().write_atomic(Category::Cache, "stage_cache", &dst, encoded_blob, Need::Agent)` (using per-PID + monotonic counter unique temp suffix `.tmp.<pid>.<seq>` before atomic `fs::rename`), eliminating Windows `CREATE_ALWAYS` truncation races across concurrent `examen` binaries.
  - On `load_blob`: verify `DISK_MAGIC` (`SPCLSTG1`), `DISK_FORMAT_VERSION`, exact payload length, and 64-bit `StableHasher` payload checksum (already in the 36-byte header). If validation fails (e.g., interrupted power loss or stale torn file), delete/quarantine the corrupt `.scache` file and return `None` so the next `save_blob` overwrites it cleanly instead of being blocked forever by `if dst.exists() { return; }` (change guard to `if dst.metadata().is_ok_and(|m| m.len() >= DISK_HEADER_BYTES as u64) { return; }`).
  - Prune sibling `<old_fingerprint>` subdirectories inside `stage-cache/` on startup (keeping at most the active `MODEL_SOURCE_FINGERPRINT` + 1 most recent sibling) so `Category::Cache` never accumulates orphaned gigabytes or triggers false `disk_warning`s.
- **Full Transitive Source Fingerprint & Complete `HeadLandmarks` Hash (`DISC-F4`):**
  - Update [crates/specula-model/build.rs](../../crates/specula-model/build.rs) to walk and hash all `.rs` files (and emit `cargo:rerun-if-changed=` on **every directory and file**) across:
    1. `crates/specula-model/src`
    2. `crates/specula-corpus/src`
    3. `crates/specula-formae/src`
    4. `crates/specula-core/src/{math.rs, dmath.rs, hash.rs}`
  - Update `hash_stage4a_key` in [stage_cache.rs](../../crates/specula-model/src/recipe/stage_cache.rs) to hash all 16 scalar `HeadLandmarks` fields (`eye_radius`, `ear_top_y`, `ear_bot_y`, `ear_front_z`, `ear_back_z`, `ear_attach_x`, `vertex`, `neck_bottom_y`, etc.) alongside `lm.points` and `lm.face_scale`.

#### 0.2 Pagefile-Safe Cooperative Build Thread Pool & Intermediate Stage Eviction (`DISC-F3, F7`)
- **New Module:** `crates/specula-model/src/build_pool.rs` (`<= 180` code LOC, `#![forbid(unsafe_code)]`).
- **Design:**
  - Provides `pub fn parallel_map_indexed<T, R, F>(items: &[T], f: F) -> Vec<R>` where `F: Fn(usize, &T) -> R + Sync`:
    - Under `#[cfg(target_arch = "wasm32")]`: runs sequentially in deterministic index order `0..items.len()` (satisfying `AGENTS.md` Rule 10 F6 portability with zero `std::thread` calls).
    - Under `#[cfg(not(target_arch = "wasm32"))]`: acquires worker tokens from a process-wide atomic budget `GLOBAL_BUILD_THREAD_BUDGET` initialized from `SPECULA_BUILD_THREADS` (defaulting to `min(available_parallelism(), 6)` standalone, and set to `2` by `tools/examen/src/parallel.rs` whenever multiple test binaries run concurrently). If nested `parallel_map_indexed` calls occur when `0` tokens remain, the caller executes inline on its own thread — guaranteeing **zero nested `O(N * M)` thread explosion** (`<= 24` total build threads system-wide instead of `220+`) while preserving bit-exact index-ordered output collection!
  - Replace all 6 raw `std::thread::scope` sites in `elastic_face.rs`, `elastic_face/wave3.rs`, `facs_morphs.rs`, and `atlas_bake.rs` with `build_pool::parallel_map_indexed`.
  - **Intermediate Cage Eviction in `StageCache`:** Once `StageId::RigSkinWeights` (`Stage 3`) is inserted for a character, automatically evict the matching `Stage 1` (`BaseCageSubdiv`) and `Stage 2` (`SculptMuscleFairness`) intermediate cage payloads unless `SPECULA_KEEP_INTERMEDIATE_STAGES=1` (e.g. during active `caelatura` parameter sweeps), cutting steady-state per-process `StageCache` RAM from `~110 MB` to `~42 MB`.

#### 0.3 MCP Job Cancellation, `model_schema` Completeness & Repo Guard Hygiene (`DISC-F6, F7`)
- **Cancellable `model_fit` & Async `jobs::Reply` Integration ([sight_fit_engine.rs](../../crates/specula/src/sight_fit_engine.rs), [tools.rs](../../crates/specula/src/tools.rs)):**
  - Thread `work::CancelGuard` / `Arc<AtomicBool>` into `ModelFitInput` so every `ParametricSweep` iteration checks cancellation before starting a build; if an MCP caller disconnects or cancels via `jobs`, the worker exits within `< 1` build step instead of running 48 orphaned builds.
  - Route `sight_measure mode="model_fit"` through `jobs::Reply` deferred job tickets whenever elapsed > `20 s` (matching `sight_lab_job.rs`) so cold multi-part fits never fail with spurious `"engine too busy"`.
- **`model_schema` Completeness ([schema.rs](../../crates/specula-model/src/recipe/schema.rs)):**
  - Add `{"of": "rig"}` (explicitly documenting `rig.homo` fields `sex`, `stature`, `build`, `age`, `traits` and warning that omitting `build`/`traits` when `homo_body` sets them desynchronizes joint centers from the mesh!) and `{"of": "textures"}`, plus explicit metre/degree/ratio units and `[min, max]` ranges on `pilus` and `garment`.
- **Clock Guard, Line Endings & Portable Doc Links (`DISC-F7`):**
  - Replace bare `assert!(elapsed < 10.0)` in [sight_model_fit.rs](../../crates/specula/tests/sight_model_fit.rs) (`L253`) with `assert!(took < specula_core::speed_budget(Duration::from_millis(2500)))`.
  - Normalize CRLF bytes in [massa.rs](../../crates/specula-model/src/pilus/massa.rs) to LF.
  - Convert the 3 `file:///D:/Coding%20Projects/Specula/...` links in `SIGHT_NEXT_AGENT_CRAFT_PLAN.md` and `MODEL_ANATOMY_OVERHAUL_PLAN.md` to repo-relative links, and add an explicit `assert!(!target.starts_with("file://"))` check in [docs_links.rs](../../tools/examen/tests/docs_links.rs) so absolute local machine links can never slip into tracked docs again.

---

### Wave 1 — 3D-Projected, SE(3) & Dimensionless Sight Sensors + Full Gate Un-Masking (`DISC-D1..D6, E1..E5`)

#### 1.1 3D Landmark & Loop-Provenance Screen-Space ROI Projection (`DISC-D1`)
- **New Module:** `crates/specula-sight/src/roi_3d.rs` (`<= 340` code LOC).
- **Mathematical Model:**
  - Given camera `ViewProj` matrix $P \in \mathbb{R}^{4 \times 4}$, viewport $(W, H)$, and either 3D landmark points $\{L_i\} \subset \mathbb{R}^3$ or `ProvenanceTableIR` vertex ranges (`loop::face.lip_outer`, `loop::face.eye_socket`, `loop::face.ear_root`, `loop::face.brow`, `loop::face.nasolabial`), project world/posed points $p_i$ to normalized screen pixels:
    $$q_i = P \begin{bmatrix} p_i \\ 1 \end{bmatrix}, \quad u_i = \frac{W}{2}\left(1 + \frac{q_{i,x}}{q_{i,w}}\right), \quad v_i = \frac{H}{2}\left(1 + \frac{q_{i,y}}{q_{i,w}}\right) \quad (q_{i,w} > 0.05)$$
  - Anatomical padding is applied in **3D metres prior to projection** (e.g., $\pm 0.08 \cdot H_{\text{head}}$ lateral cheek offset from 3D `cheilion_l/r`, bounded strictly below `alar_base.y - 0.015 \cdot H_{\text{head}}`), **never** as integer multiples of 2D mouth pixel bbox width (`3/2 * ow`). Thus a `2 px` mouth width change shifts the cheek ROI by **`0.0 px`** and can never wander onto the vertical nasal-ala wall!
  - **Continuous Angular Filter Bandwidth in [zebra_isophote.rs](../../crates/specula-sight/src/passes/zebra_isophote.rs):** Replace `if minor_axis < 64 { (1.0, 2) } else { (1.5, 3) }` with a smooth continuous Gaussian width $\sigma_{\text{px}} = \text{clamp}(0.022 \cdot d_{\text{minor}}, 1.0, 1.55)$ evaluated over a fixed $r = \lceil 2.5 \sigma_{\text{px}} \rceil$ normalized kernel — eliminating the `1 px` `5x5 -> 7x7` step cliff.
  - **Normalized Masked Support in [lit_shelf.rs](../../crates/specula-sight/src/passes/lit_shelf.rs):** Replace the unbroken `±35 px` same-`draw_id` scanline requirement with normalized masked convolution $G_M(x) = \frac{\sum_{k=-R}^{R} w_k M(x+k) I(x+k)}{\sum_{k=-R}^{R} w_k M(x+k)}$ accepted whenever valid support fraction $\ge 0.65$, preventing `71 -> 69 px` probe drop-outs.

#### 1.2 SE(3)-Invariant `AnatomicalFrame` & Dimensionless Proportional Gates (`DISC-D2`)
- **New Module:** `crates/specula-sight/src/anatomical_frame.rs` (`<= 280` code LOC).
- **SE(3) Frame Construction:**
  - Derives an orthonormal right-handed frame $(\hat{e}_{\text{right}}, \hat{e}_{\text{up}}, \hat{e}_{\text{fwd}})$ + origin $O$ directly from `SkeletonIR` joints or 3D landmarks:
    - **Whole Body / Torso:** $\hat{e}_{\text{up}} = \text{unit}(p_{\text{neck}} - p_{\text{pelvis}})$, $\hat{e}_{\text{right}} = \text{unit}((p_{\text{hip\_l}} - p_{\text{hip\_r}})_\perp)$ (watching Specula's $+X$/$-X$ side convention), $\hat{e}_{\text{fwd}} = \hat{e}_{\text{right}} \times \hat{e}_{\text{up}}$.
    - **Head / Oral / Hair:** $\hat{e}_{\text{up}} = \text{unit}(p_{\text{vertex}} - p_{\text{menton}})$, $\hat{e}_{\text{right}} = \text{unit}(p_{\text{ear\_l}} - p_{\text{ear\_r}})_\perp$, $\hat{e}_{\text{fwd}} = \hat{e}_{\text{right}} \times \hat{e}_{\text{up}}$.
    - **Foot (`foot_l` / `foot_r`):** $\hat{e}_{\text{up}}$ from ankle-to-shin axis projected orthogonal to plantar contact plane (3 lowest-eigenvalue / convex-hull plantar support points of heel + ball!), $\hat{e}_{\text{fwd}} = \text{unit}(p_{\text{ball}} - p_{\text{heel}})_\perp$.
    - **Hand (`hand_l` / `hand_r`):** Derived from `wrist`, `index_mcp`, `pinky_mcp` joint triangle.
  - Every CPU gate (`G1`, `G2`, `G4`, `compute_hair_silhouette_breakup`, `relief_floor`, `foot_proportions`, `hand_proportions`, `measure_oral_3d_geometry`, `spec_check`, `craft_v3_*`) transforms vertices into $(\hat{e}_{\text{right}}, \hat{e}_{\text{up}}, \hat{e}_{\text{fwd}})$ before measuring — achieving **exact `< 1e-5` SE(3) rotation + translation invariance** under arbitrary yaw/pitch/roll without test-side `R^T` un-rotation!
- **Dimensionless Scale Normalization:**
  - Replace all hardcoded adult-male `mm` intervals with dimensionless landmark ratios:
    - Ear height: $H_{\text{ear}} / H_{\text{head}} \in [0.245, 0.305]$ (replaces fixed `59..67 mm`)
    - Eyeball radius: $R_{\text{eye}} / H_{\text{head}} \in [0.048, 0.058]$ (replaces `11.5..12.7 mm`)
    - Oral pharyngeal depth: $D_{\text{oral}} / D_{\text{head}} \ge 0.32$ (replaces fixed `40 mm`)
    - Medial foot arch height: $H_{\text{arch}} / L_{\text{foot}} \in [0.048, 0.088]$ (replaces `12..23 mm`)
    - Hand cylinder/relief scales: normalized by $L_{\text{palm}}$ (`wrist -> middle_mcp`)
    - Torso muscle relief floors: normalized by chest depth $D_{\text{chest}}$ and modulated by `(sex, build, muscle)` so female and stocky builds are audited against anatomically appropriate dimorphic envelopes (deleting all per-character threshold overrides in [e2e_diverse_recipes.rs](../../crates/specula/tests/support/e2e_diverse_recipes.rs) `L45-68`!)
    - Hair loft / silhouette breakup: decoupled by hair length family (`short_crop` vs `medium` vs `long_layered`) normalized by $H_{\text{head}}$, so long flowing hair (`Lyra`) is never forced onto `short_crop`!

#### 1.3 `model_fit` Skeleton Handoff, Provenance-Aware `SightScorecard`, `sight_compact` & `camera_focus` (`DISC-D3..D6`)
1. **[sight_fit_engine.rs](../../crates/specula/src/sight_fit_engine.rs) (`L145`, `DISC-D3`):** Convert `let skel = model.rig.as_ref().map(specula_anim::Skeleton::from_rig);` and pass `skel.as_ref()` into `AssetIR::from_specula_model(&model, skel.as_ref())`.
2. **Part Provenance &Loud Error Semantics in [scorecard.rs](../../crates/specula-sight/src/scorecard.rs) (`DISC-D4`):**
   - Record `HandleKind::DrivenBy(format!("part::{part_name}"))` into `AssetIR.provenance` for every assembled recipe part during `AssetIR::from_specula_model`.
   - `SightScorecard` resolves `part_a`/`part_b` against `ir.provenance` `part::<name>` vertex/triangle ranges first, falling back to `SubmeshIR.name`. Unknown part names emit an explicit failing gate `unknown_part:<name>` (`passed: false`, human- and agent-readable message) instead of silent `1000.0 mm` numbers.
   - Replace raw `s.position` (`L362`) with `resolve_socket_world(ir, s).0`, populate `part_bone_verts`, evaluate `min_contact_pct` and `max_support_tilt_deg`, and strengthen `validate_two_sided` + `param_sweep.rs` so every tuned dimension requires opposing upper and lower constraint bounds plus mandatory `lambda_reg > 0`.
3. **[sight_compact.rs](../../crates/specula/src/sight_compact.rs) (`L197, 297, 334`, `DISC-D5`):** Read `r.get("error").or_else(|| r.get("actual")).or_else(|| r.get("measured"))` so `spec_check` deltas are non-zero, and include `lit_shelf_passed == false` and `geo_continuity.passed == false` in `infer_passed` and `first_failure_text`.
4. **[sight_focus.rs](../../crates/specula/src/sight_focus.rs) (`L219-236`, `DISC-D6`):** Exclude non-body provenance ranges (`part::spear*`, `part::weapon*`, `garment*`, `__pilus*`) when computing anatomical `bone:` camera framing unless the focused bone exclusively owns that attachment.

#### 1.4 Full Un-Masking of All 25+ Muted Gates & Neutered E2E Harnesses (`DISC-E1..E5`)
1. **Remove Outer `"passed": true` Overrides (`DISC-E1`):** In `sight_vulkan_gate.rs` (`run_organic_surface_preset`, `run_viseme_oo`, `run_wrist_grip`), `sight_vulkan_gate_v6.rs` (`enrich_chin_beard`, `enrich_viseme_oo`), and `sight_lighting_sweep.rs` (`evaluate_sweep_matrix`), propagate **every** inner sub-pass failure (`max_ridge_jump`, `translucent_fringe`, `aperture_tears`, `perioral_tears`, `lit_shelf_failures`, `geo_continuity.failures`, `forbidden_angle_band_deg`) directly into top-level `res.failures` and `res.passed`.
2. **Close `audit_commissure_white_spikes` Loopholes (`DISC-E2`):** In `mouth_optical_v7.rs:146-198`, replace the blind `2 px` erosion + un-sized `3x3` `adj_teeth` exemption with 8-connected bright-component labeling: exempt genuine smooth incisor crowns inside `teeth_ids`, while failing any non-tooth bright rim shelf `>= 4` connected pixels or any isolated bright tooth/gap spike (`aspect > 3.5` or area `<= 6 px` detached from main dental arch).
3. **Eliminate `superseded_legacy_diagnostics` Masking (`DISC-E3`):** In `ancient_spearman_showcase.rs:3594-3735` and `sight_v7_showcase.rs:132-248`, fix `if !child_failed` so parent failures (`normal_map_delta_stripe`, `edge_speckle_px`) are **never** dropped, fix `c5_ok` to inspect real `front_key["lit_shelf_passed"]` and `front_key["geo_continuity"]["passed"]`, and re-promote all 13 diverted audits (upgraded to Wave 1.1's 3D-projected ROIs, and keeping Sheet 2B hair seed diversity evaluated at the **actual Sheet 2B camera**!) as hard test assertions.
4. **Enforce All Phase Gates in [superhuman_sight_zones.rs](../../crates/specula/tests/superhuman_sight_zones.rs) (`DISC-E4`):** Remove the `SPECULA_ENFORCE_PHASE_GATES` env bypass so `Topo-Flow`, `Curvature`, `Envelope` (`pucker`), and all 5 grip diameters (`14, 24, 28, 32, 35 mm`) assert `passed == true` on every run.
5. **Restore True Adversarial Chaos & Prop-Aware Grip E2E (`DISC-E5`):**
   - In [e2e_chaos_stress.rs](../../crates/specula/tests/e2e_chaos_stress.rs): restore `h::LYRA_EXPR_AUS` (conflicting sphincter + dilator + jaw + blink AUs) and `shoulder_layered` hair (`h::lyra_recipe()`), assert `vk_rel.passed` and `assert!(subgate_failures.is_empty())`, assert `specular_craft_multi` + `oral_depth_and_tongue`, **delete the `R^T * (p - trans)` vertex un-rotation cheat (`L116-123`)**, and test scale invariance (`0.25x..3.0x`) without hand-scaling config thresholds!
   - In [e2e_diverse_models.rs](../../crates/specula/tests/e2e_diverse_models.rs) and `facs56_viseme_grip.rs`: include the target prop mesh in posed `AssetIR` and run full skin-to-prop clearance/contact audits (`GripSkinAudit`).

---

### Wave 2 — True Landmark Scale (`s = 1.0`) & Single-Source CPU/GPU Hybrid Rig Parity (`DISC-A1, A6, A7`)

#### 2.1 Direct `BuiltBody.head_landmarks` Handoff (`DISC-A1`)
- Carry `Option<HeadLandmarks>` directly on `body_capture` in [recipe.rs](../../crates/specula-model/src/recipe.rs) (`L2147`) from `BuiltBody.head_landmarks` (`face_scale = 1.000`, `vertex.y - menton.y = 0.2315 m` on 1.80 m male) into `hash_stage4a_key`, `build_body_facs_rest_deltas`, and `remap_and_wrap_facs_to_assembled`.
- In [facs_morphs.rs](../../crates/specula-model/src/homo/forma/caelatura/facs_morphs.rs) (`L82`), update `extract_head_landmarks` (used only when no `BuiltBody` struct is present) to query `"head.vertex"` first (`lm_pt("head.vertex").or_else(|| lm_pt("head.face.vertex"))`), and derive `eye_radius`, `neck_bottom_y`, and `ear_*` from actual exported landmarks rather than hardcoded constants.
- Audit all `* s` (`* lm.face_scale`) multipliers across `facs_morphs.rs` so constants intentionally calibrated in true anatomical millimetres remain exact at `s = 1.000`.

#### 2.2 Canonical Single-Source Hybrid Facial & Skinning Evaluator (`DISC-A6, A7`)
- **New Module:** `crates/specula-anim/src/facial/hybrid_eval.rs` (`<= 320` code LOC).
- **Single Contract Shared Across `specula` (GPU) and `specula-sight` (CPU):**
  1. **Unified Bone Classification:**
     - **Articulated Primary Facial Bones (NEVER folded onto `head`/`jaw`, even when 79 morphs are active):** `"head"`, `"jaw"`, `"tongue"`, `"eye_l"`, `"eye_r"`, `"eyelid_upper_l"`, `"eyelid_upper_r"`, `"eyelid_lower_l"`, `"eyelid_lower_r"`.
     - **17 Pure-Skin Soft Facial Bones (folded onto `"head"` or `"jaw"` ONLY on submeshes driven by the 79-target `BlendshapeLibrary`, while remaining active on unmorphed rigid/card follower submeshes if any):** brow, cheek, nose, lip-corner/roll, and chin soft helper bones.
     - Removing `"tongue"` from `JAW_SOFT_FACIAL_BONES` ([facial_deform.rs](../../crates/specula/src/facial_deform.rs) `L124`) immediately restores dynamic tongue elevation on merged and unmerged meshes!
     - Removing `"eyelid_*"` from folded soft bones enables Wave 4.2's spherical-bone primary blink without linear-chord corneal clipping!
  2. **Identical CPU & GPU Pose Snapshot Skinning:**
     - `specula-sight/src/geom.rs::skin_mesh_live` calls `hybrid_eval::effective_joint_matrices(...)` before LBS skinning so CPU pose snapshots apply the **exact same** morph + bone composition as Vulkan `mesh_vert.spesh` (eliminating the double-applied 41-bone + 79-morph bug in `ancient_spearman_showcase.rs:3389`). Delete unused `FacialController::evaluate_hybrid`.
  3. **One Canonical Jaw-Angle Law & Single Eyelid Gaze Owner:**
     - `au_jaw_deg(au)` (`0.0..=28.8°`) is the sole jaw rotation formula everywhere (`FacialController` delegates to `au_jaw_deg`), and normalized `jawOpen = (jaw_deg / 28.8).clamp(0.0, 1.0)` replaces `/ 24.0` (`1.20` `+20%` overdrive) in `facial_deform.rs:212` and `models.rs:6060`.
     - `interact.rs::solve_gaze` (`L3601`) is the sole owner of gaze-driven vertical eyelid pitch (`0.52 * pitch_rad`); `FacialController::evaluate` (`L1406`) applies only AU6/AU7/AU5 lid squeeze/widen offsets (eliminating `2x` double eyelid pitch).
  4. **Bit-Consistent Corrective & Normal Skinning Math (`DISC-A7`):**
     - `FacialGpuSource::eval_weights` calls `CorrectiveTarget::eval_weight` (`(∏ v_k)^(1/k)` geometric mean for `CustomCorrective`).
     - `skin_mesh_live` (`specula-sight/src/geom.rs`) handles both `SkinWeightsIR::Four` and `SkinWeightsIR::Eight`, normalizes `u8` weight sums (`w_k / sum_w`), and skins vertex normals + tangents using the signed cofactor matrix $\tilde{N} = \text{normalize}\big(\text{sign}(\det M) \cdot \text{cof}(M) \, n\big)$ (fixing `sight_measure.rs:186`'s 180° mirrored normal flip).
     - [mesh_vert.spesh](../../crates/specula-gpu/shaders/mesh_vert.spesh) (`L67-77`) normalizes `skinned_nrm` after matrix blending and Gram-Schmidt re-orthogonalizes `v_tangent.xyz` against `v_normal`.

---

### Wave 3 — Base Human Mesh, Sex/Age/Adipose Anatomy, Topological Skinning & C2 Pinna Ear (`DISC-B1..B8`)

#### 3.1 Rebuild 2A: Single-Source Sex/Age/Adipose-Aware Craniofacial Sculpting (`DISC-B1`)
- **Delete Duplicate Stacking:** Remove overlapping brow/cheek/masseter/buccal/lip-dip sculpts between [rete.rs](../../crates/specula-model/src/homo/caput/rete.rs) (`L1173-1334`) and sex-blind [face.rs](../../crates/specula-model/src/homo/forma/caelatura/face.rs) (`L435-690`).
  - `rete.rs` generates the clean C2 anthropometric base surface interpolating the 54 measured `HeadLandmarks` with nonzero smooth sagittal glabella-to-frontal dome continuity across `x = 0`.
  - **New Module:** `crates/specula-model/src/homo/forma/caelatura/craniofacial_relief.rs` (`<= 420` code LOC, replacing `face.rs` sculpt stack), taking `CraniofacialParams { sex: Sex, age_years: f32, build: f32, muscle: f32 }` + `&HeadLandmarks`:
    - **Supraorbital & Frontal Continuity (Zero V-Crater):** Continuous midline-bridging super-Gaussian frontal arch:
      $$\Delta z_{\text{brow}}(x, y) = A_{\text{brow}}(\text{sex}, \text{muscle}) \cdot \exp\!\left(-\frac{(y - y_{\text{brow}}(|x|))^2}{2\sigma_y^2}\right) \cdot \left[0.55 + 0.45 \sin^2\!\left(\frac{\pi |x|}{2 x_{\text{pk}}}\right)\right] \cdot W_{\text{lat}}(|x|)$$
      where $A_{\text{brow}}(\text{Male}) = 4.2\text{ mm}$, $A_{\text{brow}}(\text{Female}) = 0.9\text{ mm}$, maintaining positive convex sagittal curvature across $x = 0$ on every archetype (`Valkor`, `Lyra`, `Artemis`, `Borin`, `Spearman`) without requiring manual `facies` overrides!
    - **Subcutaneous Malar/Buccal Balance:** Buccal hollow depth scales inversely with subcutaneous cheek adiposity $f_{\text{fat}}(\text{build}, \text{sex}) = \text{clamp}(0.55 + 0.45 \cdot \text{build} + 0.18 \cdot \mathbf{1}_{\text{Female}}, 0.15, 1.0)$, preventing sunken cadaverous cheeks on narrow female jaws (`Lyra`).
    - **Dimorphic Mandible & Chin:** Gonial flare and mental tubercle squareness scale by $d_{\text{male}}(\text{sex}) \in \{1.0\text{ M}, 0.20\text{ F}\}$.
    - **Smooth Continuous Lower-Lip Cushion:** Replace `lo_mid_dip` (`sigma_x = 2.8 mm`, `-0.7 mm` sharp V-cut) with a wide C2 vermilion fullness profile ($\sigma_x = 0.32 \cdot W_{\text{mouth}}$, subtle $\le 0.12\text{ mm}$ broad median saddle only) — completely eliminating the vertical lower-lip split!
  - **Volume-Preserving [fairness_cage.rs](../../crates/specula-model/src/homo/forma/caelatura/fairness_cage.rs) (`L297`):** Change net-shrinking `(lambda = 0.42, mu = -0.14)` to exact volume-preserving Taubin `(lambda = 0.36, mu = -0.376)` ($1/\lambda + 1/\mu \approx -0.12$, zero low-frequency shrinkage) with a smooth $C^2$ vertical feather across the forehead instead of a hard `glab.y + 36 mm` cutoff.

#### 3.2 Rebuild 2B: Teardrop Female Mammary Patch & Dimorphic/Adipose Body Relief (`DISC-B3`)
- **Fix Male V-Taper Leak ([half_body.rs](../../crates/specula-model/src/homo/forma/half_body.rs) `L1223`):** Pass `muscle: m_male` (not `m_k`) into `shape_shoulder_girdle`.
- **New Module:** `crates/specula-model/src/homo/forma/caelatura/mammary.rs` (`<= 310` code LOC).
  - Decouples female bust shaping from `truncus`'s single-valued horizontal polar slices $r(\theta, y)$: operates post-subdivision on the refined 3D anterior thoracic quad grid (`17x14` base -> `~8 mm` refined quads) using an anatomical gravity-draped teardrop surface displacement $\Delta \mathbf{p}(u, v) = h(u, v)\,\hat{n}_{\text{rib}} + d_{\text{pt}}(u, v)\,\hat{e}_y$:
    - Asymmetric vertical profile: gentle concave-to-convex upper-pole ramp from the 2nd–3rd rib ($v \in [0, 0.58]$), peak projection near $v_{\text{apex}} = 0.64$, rounded fuller lower-lateral pole ($v \in [0.64, 0.94]$), and a crisp $C^2$ inframammary fold (IMF) tuck at $v = 1.0$ with downward gravity drape $d_{\text{pt}} < 0$ (producing a natural teardrop silhouette rather than a horizontal radial cone) and natural sternum cleavage valley ($|x| \le 16\text{ mm}$ pinned to ribcage periosteum).
- **Adipose & Age Modulation in [muscle.rs](../../crates/specula-model/src/homo/forma/caelatura/muscle.rs):**
  - Multiply superficial muscle sulcus sharpness (linea alba, semilunaris, serratus, inter-deltoid clefts, arm/leg intermuscular grooves) by $S_{\text{def}}(\text{sex}, \text{build}, \text{age}) = d_{\text{sex}} \cdot \text{smoothstep}(0.95, -0.35, \text{build}) \cdot \text{age\_tone}(\text{age})$ while scaling smooth subcutaneous limb/trunk girth from `build` — giving `Artemis` athletic feminine definition and `Borin` (`build = +0.85, age = 52`) powerful thick-set blacksmith mass without shrink-wrapped bodybuilder striations.

#### 3.3 Rebuild 2C: Topological Provenance Skinning, Hyoid Throat Boundary & Unified Tiering (`DISC-B2, B4, B5`)
- **New Module:** `crates/specula-model/src/homo/forma/caelatura/topo_skin.rs` (`<= 440` code LOC).
  - Carries `VertexTopoTag { domain: TopoDomain, chain: u8, ring: u16, s_axial: f32, u_circ: f32 }` directly through Catmull-Clark subdivision and quad refinement (child edge/face vertices interpolate `s_axial` cleanly within the same `chain`, and cross-chain weld seams blend strictly between parent & child bone chains!).
  - **Hands & Digits (`DISC-B4`):** Finger tube `chain = 0..4` (`thumb..pinky`) binds **exclusively** to that digit's metacarpal/MCP/PIP/DIP joints via smooth $C^2$ Hermite weights along `s_axial` — zero 3D Voronoi distance queries, zero cross-finger bone hijacking at any finger breadth, and proper sex-specific `2D:4D` index ratio (`0.975` Male, `1.000` Female) in `hand_digit_layout`.
  - **Orbital Fornix & Eyelids (`DISC-B4`):** `eye_sac` and `eyelid_upper/lower` rings bind strictly by topological ring index from tarsal margin (`w_lid = 1.0`) to orbital rim (`w_lid = 0.0`, `w_head = 1.0`), immune to eyeball radius changes.
  - **Hyoid Throat Skinning Boundary (`DISC-B2`, [rete.rs](../../crates/specula-model/src/homo/caput/rete.rs) `L2020-2042`):**
    - Restrict `BONE_JAW` strictly to the mandibular body and submental floor **above the hyoid plane** ($y \ge y_{\text{hyoid}}$, tapering $w_{\text{jaw}}: 0.55 \to 0.0$ across the submental-to-hyoid transition ring).
    - Anterior trachea, thyroid cartilage, and mid/lower neck (`R_THROAT`) get **`w_jaw = 0.00`** (`BONE_NECK` + `BONE_HEAD` cervical chain only), and `build_neck_platysma_morph` recomputes exact analytical posed vertex normal deltas (`dnrm`) — completely curing the shredded vertical throat canyon in wide shouts!
- **Unified Hero / Standard Tier Parameterization (`DISC-B5`, `homo/tier_lod.rs` `<= 320` code LOC):**
  - Eliminate the 5 divergent `!head_detail` control-cage forks: generate one canonical parametric cage layout and derive `head_detail: false` by omitting the post-CC `head_refined_quad_mesh` local densification pass (and using 1 subdivision level instead of 2 on extremities), keeping landmarks, UVs, sockets, and `VertexTopoTag` skinning **100% unified** across tiers.

#### 3.4 Rebuild 2D: Clean `6`-Ring C2 Anatomical Pinna Ear (`~2,400` Tris), Oral Polish & Quadruped Sockets (`DISC-B6, B7, B8`)
- **New Module:** `crates/specula-model/src/homo/caput/pinna.rs` (`<= 430` code LOC, replacing `1,400+` LOC 14-ring ear in `rete.rs`).
  - **Topology (`~1,200` tris/ear = `~2,400` tris total, saving `~11,000` tris!):** Clean 6-ring all-quad concentric-C loop architecture (`r0` mastoid/cheek root -> `r1` posterior pinna bowl -> `r2` rolled helix rim -> `r3` scapha trough -> `r4` Y-crura antihelix + antitragus + free teardrop earlobe -> `r5` tragus + intertragic U-notch + recessed concha/meatus), spliced into the temporal skull aperture via a 1:1 valence-4 quad bridge (**`0` valence-6 skin poles**, skull-to-ear edge ratio `<= 1.62x`, peak principal curvature `<= 185 m^-1` -> turning `Topo-Flow`, `Curvature`, and `d1_ear_zebra <= 14°` genuinely GREEN and restoring the `81,920` body triangle ceiling!).
  - Fine concha-cymba / triangular-fossa micro-concavity is baked cleanly into tangent-space normal + cavity AO in `atlas_bake/facies_detail.rs`.
- **Oral Gingiva, Dental Embrasures & Pharyngeal Falloff (`DISC-B7`, `caput/oral_cavity.rs` `<= 380` code LOC):**
  - Tuck and weld the upper palatal-gingival margin strictly behind the maxillary dental necks (`z <= z_lingual_neck - 0.8 mm`, outward lingual normals) so **zero pink triangles float behind upper teeth**;
  - Carve `0.45 mm` interproximal dental embrasure grooves + subtle cervical-to-incisal color/roughness gradient (`0.14` enamel gloss, warm cervical dentin root);
  - Restore smooth inverse-square pharyngeal depth darkening from bright wet anterior tongue/hard palate (`luma ~ 72`) down into a deep shaded oropharynx (`luma ~ 24` behind faucial pillars/uvula) so open mouths show true 3D throat depth instead of a flat pink wall.
- **Parametric Quadruped Dental, Eyelid & Claw Sockets (`DISC-B8`, [quadruped.rs](../../crates/specula-exemplaria/src/plans/quadruped.rs)):**
  - Emit parametric parabolic maxillary/mandibular dental arch sockets (`socket:jaw_upper_canine_l/r`, `incisor_row`, `carnassial_l/r` oriented along local alveolar normals and parented to `head`/`jaw`), upper/lower orbital lid rims around eyeball sockets, and distal phalanx claw sockets (`paw_*_claw_1..4`) inside `quadruped.rs`, updating `kaelen_recipe` to attach teeth and claws parametrically via sockets rather than hardcoded world `[x, y, z]` coordinates.

---

### Wave 4 — First-Principles Facial Expression Solvers & Continuous Perioral Hair/Beard (`DISC-A2..A5, A8, C5, C6`)

#### 4.1 Rebuild 3A: Camera-Invariant Anisotropic Trumpet `Viseme::O` Solver (`DISC-A2`)
- **New Module:** `crates/specula-model/src/homo/forma/caelatura/elastic_face/viseme_trumpet.rs` (`<= 360` code LOC — **deletes and replaces all `2,989` LOC of `corr_viseme_o.rs`!**).
- **First-Principles Mathematical Formulation:**
  - Parameterize every lip vertex $i$ by its rest topological loop coordinates $(u_i, v_i)$ where $u_i \in [-\pi, \pi)$ is arc-angle around the oral sphincter and $v_i \in [0, 1]$ is radial mucosal-to-cutaneous station ($v = 0$: inner wet mucosal fold; $v = 0.35$: wet-dry vermilion contact margin; $v = 0.70$: white roll / vermilion border; $v = 1.0$: perioral skin blend ring).
  - Under `Viseme::O` (`jawOpen` $j_0 = 0.32$, sphincter contraction $\kappa = 0.86$), map $(u_i, v_i)$ onto a smooth 3D camera-invariant elliptical trumpet surface centered at the jaw-posed stomion centroid $\mathbf{c}_O$:
    $$\begin{aligned}
    a(v) &= a_{\text{bore}} + (a_{\text{outer}} - a_{\text{bore}})\,v^{1.15}, \qquad b(v) = b_{\text{bore}} + (b_{\text{outer}} - b_{\text{bore}})\,v^{1.10} \\
    z(u, v) &= z_{\text{base}}(u, v) + \Delta z_{\text{protrude}} \cdot \exp\!\left(-\frac{(v - 0.38)^2}{2 \cdot 0.34^2}\right) \cdot (0.88 + 0.12 \cos 2u)
    \end{aligned}$$
    with $a_{\text{bore}} = 0.024 \cdot H_{\text{head}}$ ($\approx 5.6\text{ mm}$ semi-major = $11.2\text{ mm}$ wide), $b_{\text{bore}} = 0.021 \cdot H_{\text{head}}$ ($\approx 4.9\text{ mm}$ semi-minor = $9.8\text{ mm}$ tall, true aspect $1.14 \implies \text{circularity} \ge 0.84$), and $\Delta z_{\text{protrude}} = 0.032 \cdot H_{\text{head}}$ ($\approx +7.4\text{ mm}$ forward trumpet eversion) + inner mucosal cuff roll-in ($v < 0.35$ curves smoothly $-Z$ toward the dental arch, sealing teeth from **every** 3D viewing elevation $[-30^\circ, +30^\circ]$ with **zero `-0.130 * dz` camera-ray hack!**).
  - **Anisotropic Physiological Membrane Metric ([elastic_audit.rs](../../crates/specula-sight/src/passes/elastic_audit.rs)):**
    - Decompose each lip triangle edge $\mathbf{e}_0 = \mathbf{e}_{0,\parallel} + \mathbf{e}_{0,\perp}$ along the local loop tangent $\hat{t}_u$ and radial meridian $\hat{t}_v$.
    - Enforce sphincter-physiological bounds on `loop::face.lip_*`: circumferential compression $l_\parallel / l_{0,\parallel} \in [0.24, 1.45]$, radial cuff thickness $l_\perp / l_{0,\perp} \in [0.80, 1.55]$, and area/volume conservation $A / A_0 \ge 0.28$ with zero triangle flips (`normal_dot > 0.35`), while non-sphincter facial skin keeps strict isotropic $l / l_0 \ge 0.50$.
  - **True Geometric Normals Only:** Recompute posed vertex normals directly from the smooth posed trumpet triangles (`dnrm = n_posed - n_rest`, **zero `align_radial_nrm` normal faking!**).

#### 4.2 Rebuild 3B: Antagonist FACS Simplex, Complete PBD Dental Barrier & Spherical-Bone Blink (`DISC-A4, A5, A8`)
1. **Physiological Antagonist Simplex (`specula-anim/src/facial/antagonist.rs`, `<= 220` code LOC, `DISC-A4`):**
   - Partition perioral activation into Sphincter Demand $S = \max(w_{\text{pucker}}, w_{\text{funnel}})$ and Radial Dilator Demand $D = \max(w_{\text{smile}}, w_{\text{stretch}}, 0.7 w_{\text{upperRaise}}, 0.7 w_{\text{lowerDepress}})$.
   - Whenever $S + D > 1.0$, project $(S, D)$ smoothly onto the physiological muscle-force simplex:
     $$(\tilde{S}, \tilde{D}) = \frac{(S, D)}{S + D} \cdot \big(1.0 - 0.15 \min(S, D)\big)$$
     scaling constituent sphincter and dilator targets proportionally, and bounding the `Viseme::O` coupled corrective weight strictly to $w_{\text{corr\_O}} = \sqrt{\tilde{w}_{\text{funnel}} \cdot \tilde{w}_{\text{pucker}}} \in [0, 1]$ (deleting `/ 0.612` and `/ 0.445` residual amplification so **no combination of chaos AUs can ever push lips across `x = 0`!**).
2. **Complete PBD Dental Barrier (`elastic_face/dental_barrier.rs`, `<= 280` code LOC, `DISC-A5`):**
   - Include all labial & buccal tooth faces down to `dot(tn, arch_outward) >= 0.08` (covering lateral incisors, canines, and premolars); project `has_oral` commissure vertices along smooth outward arch normals; run the dental SDF barrier on **every** PBD iteration including the final relaxation sweeps; and advance mandibular teeth by `+0.1375 * jawForward` during `pucker`/`funnel` baking (`dental_clip == 0.00 mm`).
3. **Spherical-Bone Eyelid Blink + Normalized Canthus Corrective (`elastic_face/eyelid_arc.rs`, `<= 310` code LOC, `DISC-A8`):**
   - Primary blink rotates `eyelid_upper_l/r` (`+34°`) and `eyelid_lower_l/r` (`-7°`) around exact `HeadLandmarks.eye_center_l/r` on spherical trajectories concentric with `eye_radius + lid_thickness` (guaranteed `>= 0.55 mm` corneal clearance at every intermediate $t \in [0, 1]$!).
   - Lightweight corrective morph `corr_blink_seam_l/r` (parameterized strictly in normalized fissure coordinates $\tau_x \in [0, 1]$ from medial to lateral canthus, zero raw `mm` constants) brings upper and lower wet lid margins into exact `0 px` kiss closure across the full `±15° yaw / ±10° pitch` seam-cone sweep.

#### 4.3 Rebuild 3C: Continuous Perioral Beard Curtain, Stage-4b Oral-Bore Clearance, Shingled Hairline & Lashes (`DISC-A3, C5, C6`)
1. **Stage-4b 3D Oral-Aperture Clearance Frustum (`caelatura/pilus_oral_cone.rs`, `<= 260` code LOC, `DISC-A3`):**
   - For every morph target (and coupled `Viseme::O` / `shout` evaluation in `pilus_wrap.rs`), construct the posed 3D inner-lip aperture polygon $\Gamma_{\text{oral}} = \{ \mathbf{p}_k^{\text{posed}} : k \in \text{loop::face.lip\_vermilion\_inner} \}$ and outward oral-bore cone axis $\hat{a}_{\text{oral}}$.
   - Project any mustache or beard card vertex lying below the upper vermilion peak and inside the expanded lumen cone ($r_\perp(\mathbf{p}) < r_{\Gamma}(\theta) + 1.5\text{ mm}$) radially outward/upward onto the outer cutaneous lip slope while preserving card arc-length — guaranteeing **`0 px` mustache intrusion into `oral_all`** across `build = -0.25` (`HOMO_V7_RECIPE`), `-0.10`, and `+0.85`!
2. **Continuous Jaw-Interpolated Perioral Beard Curtain & Feathered Cheek Border (`pilus/perioral_curtain.rs`, `<= 420` code LOC, `DISC-C6`):**
   - Replace independent rigid 2-segment Voronoi-split (`w_jaw < 0.42` vs `>= 0.42`) lateral mustache/modiolus cards with a continuous 5-segment perioral beard curtain whose vertices inherit smooth barycentric `(w_head, w_jaw)` skin weights (`0.0 -> 0.25 -> 0.50 -> 0.75 -> 1.0`) and smooth morph deltas across the commissure — reducing `1,118 px` shout tear slits and `118 px` `Viseme::O` slits to **`0 px`**!
   - Taper upper cheek-beard row heights along the `28°` malar-to-commissure curve and multiply card UV edge alpha by a smooth oblique distance-to-border feather (`smoothstep(0.0, 3.5 mm, d_cheek_line)`), eliminating `borin_sheet.png`'s rectangular staircase.
3. **Shingled Overlapping Frontal Hairline (`pilus/hairline_shingle.rs`, `<= 360` code LOC, `DISC-C6`):**
   - Anchor primary Tier-1 hairline roots strictly at `HeadLandmarks.trichion` (`trichion_third_ratio ∈ [0.30, 0.34]`, restoring `G1` across all human models!) with 65% lateral card overlap (shingling) + irregular micro-vellus transition cards (`4–7 mm`) over a baked soft follicle-stipple transition in `facies_detail.rs` — eliminating parallel barcode comb teeth (`|||||||`) and bald root gaps.
4. **Macro Eyelash Coverage Anti-Stippling ([hair_frag.spesh](../../crates/specula-gpu/shaders/hair_frag.spesh), `DISC-C5`):**
   - Broaden strand alpha gradient by screen-space UV derivative `w_aa = max(fwidth(v_uv.x) * 1.35, 0.04)` before smooth-thresholding `core_cut`, keeping sub-2px upper eyelash tapers continuous and crisp at macro distances.

---

### Wave 5 — Surface-Closed-Loop Hand Grip IK, Mesh-Fitted Cloth Drape, Garments & Dark-Skin Shader (`DISC-C1..C4, F5`)

#### 5.1 Rebuild 4A: Surface-Closed-Loop Multi-Prop SDF Hand Grip Solver (`DISC-C1`)
- **Build-Time Mesh Envelope (`homo/hand_envelope.rs`, `<= 240` code LOC):**
  - At `homo_body` build time, sample the actual generated hand mesh around each of the 15 finger phalanges and 5 metacarpal palmar heads to record `HandSurfaceEnvelope` (`r_volar[5][3]`, `r_dorsal[5][3]`, `r_lateral[5][3]`, `palmar_pad_thickness[5]`, all in metres) onto `Rig` -> `Skeleton`.
- **Closed-Loop SDF Grip Solver (`crates/specula-anim/src/grip_solver.rs`, `<= 460` code LOC):**
  - **Prop SDF Generalization:** Extend `InteractionContract::Grip` to support `GripSection { Cylinder { r }, TaperedHaft { r0, r1, len }, EllipticalHilt { rx, rz }, CurvedRiser { r, curvature } }` supplying an exact local signed distance $\phi_{\text{prop}}(\mathbf{p})$ and surface normal $\nabla \phi_{\text{prop}}(\mathbf{p})$.
  - **Radius-Adaptive Distal Palmar Seating:** Seat the prop axis between `hand.palm` and `hand.grip` (distal palmar crease) via $t_{\text{seat}} = \text{smoothstep}(0.022, 0.007, r_{\text{eff}} / L_{\text{palm}} \cdot 0.095)$ so thin `14–24 mm` shafts seat naturally against the distal MCP pads while thick `35–42 mm` hafts seat deeper in the oblique palmar trough, with true dorsal wrist extension (`+14°..+18°`, fixing the inverted palmar-flexion sign) and smooth ulnar deviation (`-12°`).
  - **Sequential Volar-Surface SDF Bisection (All Diameters `14–45 mm`):**
    - Delete the backwards `t0_hi` MCP ceiling (`75.5°` on `24 mm`!) and all `thick_spear_t` (`35 mm`-only) weight hacks.
    - Apply CMC IV–V palmar cupping (`+8°` ring, `+15°` pinky metacarpal arch) and zero residual abduction splay so digits 2–5 curl along parallel-convergent planes perpendicular to the shaft axis (**zero corkscrew pinky**, natural anatomical pinky-tightest curl cascade!).
    - For each digit $d \in \{2..5\}$ and joint $j \in \{\text{MCP}, \text{PIP}, \text{DIP}\}$ (proximal to distal), bisect flexion angle $\theta_{d,j} \in [0, \theta_{j,\max}]$ (`MCP 98°`, `PIP 108°`, `DIP 80°`) in 10 deterministic iterations until minimum volar surface clearance $\min_{s \in [0.25, 0.85]} \big(\phi_{\text{prop}}(\mathbf{b}_{d,j}(s, \theta)) - r_{\text{volar}, d, j}(s)\big) = \epsilon_{\text{kiss}}$ ($\epsilon_{\text{kiss}} = 0.25\text{ mm}$) — followed by opposed thumb pronation (`58°–68°`) bisecting against either the exposed shaft surface (large diameters) or the dorsal middle/proximal phalanx envelope of index/middle (`r_dorsal`, small `14–24 mm` diameters, preventing thumb-into-finger self-intersection!).
  - **Honest Skin-Surface `GripTelemetry`:** Report exact `skin_penetration_mm = max(0, -(phi_prop - r_volar))` and per-phalanx skin contact fraction (`phi_prop - r_volar <= 2.0 mm`), turning **all 5 grip diameters (`14, 24, 28, 32, 35 mm`)** genuinely GREEN (`>= 75%` contact, `<= 0.3 mm` skin pen)!

#### 5.2 Rebuild 4B: Mesh-Fitted Cloth Colliders, Lap/Abduction Projection & Split-Seam Garment Trims (`DISC-C2..C4`)
1. **Build-Time Mesh-Fitted Body Colliders (`homo/cloth_colliders.rs`, `<= 290` code LOC, `DISC-C2`):**
   - Measure actual generated `BuiltBody` radial cross-sections along pelvis, glutes, `thigh_l/r` (3 tapered capsule segments per thigh), and `shin_l/r`, storing `FittedBodyColliders` on `Rig` -> `Skeleton`, and store exact per-chain lateral panel half-width `strip_hw_m` directly on `SecondaryChain` (deleting `l * 0.284` femur-length guessing and hardcoded `strip_hw = 0.112`!).
2. **Pose-General `SecondaryChainSolver` ([secondary.rs](../../crates/specula-anim/src/secondary.rs), `DISC-C2, C3`):**
   - Separate signed forward hip flexion $f_{\text{fwd}} = \max(0, \hat{d}_{\text{thigh}} \cdot \hat{f}_{\text{hips}})$, rear stride extension $f_{\text{rear}} = \max(0, -\hat{d}_{\text{thigh}} \cdot \hat{f}_{\text{hips}})$, and lateral abduction $f_{\text{abd}} = |\hat{d}_{\text{thigh}} \cdot \hat{r}_{\text{hips}}|$.
   - For seated / deep-crouched / high-knee poses ($f_{\text{fwd}} > 0.55$), project front apron/skirt chain nodes along the **anterior-superior thigh lap normal** $\hat{n}_{\text{lap}} = \text{unit}(\hat{u}_{\text{world}} + 0.35 \hat{f}_{\text{hips}})$ *and* evaluate capsule push **after** inextensible link-length constraint projection (2 PBD outer iterations), so cloth rests cleanly on top of horizontal thighs instead of being dragged downward through them!
   - Emit 4–6 dynamic `SecondaryChain`s (`skirt_front`, `skirt_back`, `skirt_lat_l`, `skirt_lat_r`) for `Robe` and long-skirt `Tunic` garments in `vestis/skirt_chains.rs` (`<= 280` code LOC, `DISC-C3`).
3. **Split-Seam Garment Trim Ribbons & Planarized Axilla Loops (`vestis/trim_ribbon.rs`, `<= 320` code LOC, `DISC-C4`):**
   - Extrude/inset a dedicated `10–14 mm` quad trim strip with duplicated hard-color/UV seam vertices along neckline, hem, and sleeve borders (100% crisp anti-aliased trim edges, zero Gouraud diagonal saw-tooth triangles on `Artemis`/`Borin`!), apply 4-iteration boundary-curve tangential smoothing around sleeveless `Tunic` armholes, and normalize waist/crotch/sash offsets by landmark segment lengths.

#### 5.3 Grazing Microsurface Horizon Occlusion on Dark Skin (`DISC-F5`)
- In [mesh_frag.spesh](../../crates/specula-gpu/shaders/mesh_frag.spesh) (`L577-597`), attenuate grazing Schlick Fresnel on skin (`subsurface > 0.01`) by roughness-dependent microfacet horizon/cavity masking:
  $$F_{\text{skin}}(N \cdot V, r) = F_0 + (\max(F_0, F_{\max}(r)) - F_0)(1 - N \cdot V)^5, \qquad F_{\max}(r) = \text{mix}(1.0, 0.18, \text{clamp}(r, 0.0, 1.0)^{1.35})$$
  plus a soft shoulder compression $S / (1.0 + 0.35 S)$ on the directional mirror IBL fill when `rough > 0.45`, and recompile SPIR-V via `cargo run -p specula-examen -- shaders` (`60/60` SPIR-V + MSL validation) — eliminating chalky/orange `82°` grazing blowouts on deep melanin skin (`valkor_chaos.png`) while keeping warm specular form roll across midtones.

---

### Wave 6 — Modularity Enforcement (`<= 500` Code LOC), Seeded-Fault Audits & Full Un-Watered E2E + `examen gate --all` (`DISC-F8`)

1. **Modularity & LOC Audit (`DISC-F8`):**
   - Verify every new/rebuilt module (`18` modules listed in §2) and all 5 untracked split files (`pbd.rs` decomposed into `pbd_core.rs`, `dental_barrier.rs`, `eyelid_arc.rs`, `viseme_trumpet.rs`; `half_body.rs`, `arm_hand.rs`, `leg_foot.rs` decomposed by anatomical sub-stage) contain **`<= 500` code-only LOC** with single clear responsibility and descriptive names.
2. **Swarm Circuit-Breaker & Speed Protocol:**
   - Compile test binaries once per wave (`cargo test --no-run`), run fast pure-CPU invariant suites (`homo_bodies`, `superhuman_sight_zones`, `sight_model_fit`, `engine_thread_guard`, `docs_links`) first, use `ParametricSweep` (`opt_sweep.rs`) in-process for any coupled numeric constant (strict 3-strike circuit breaker against manual tweak-compile loops!), and compile `--release` only at wave sign-off.
3. **Independent Seeded-Fault Review & Cold Visual Skeptic Sign-Off:**
   - Every wave undergoes independent read-only reviewer verification with seeded faults (`probatio` / manual fault injection confirming un-masked sensors turn RED when broken) + cold visual inspection of fresh PNG sheets paired side-by-side with numeric JSON telemetry.
4. **Final Sign-Off Verification Suite (Zero Muted/Superseded Gates):**
   - `cargo run -p specula-examen -- shaders --check --external-val` (`60/60 ok`)
   - `cargo test -p specula --test superhuman_sight_zones` (all phase gates strictly enforced: `Topo-Flow`, `Curvature`, `pucker` `0.00 mm` dental clip, all 5 grips `14..35 mm`, across male/female/stocky/petite archetypes)
   - `cargo test --release -p specula --test ancient_spearman_showcase` (`0` failures, `0` superseded/diverted errors, all 13 PNG sheets visually verified)
   - **2 Hot + 2 Cold E2E** (`e2e_diverse_models`: Spearman, Artemis, Borin, Kaelen quadruped with socketed teeth/lids/claws, real prop-cylinder grip audits, zero per-character threshold fudge factors)
   - **2 Un-Watered Chaos Stress E2E** (`e2e_chaos_stress`: Valkor & Lyra with **true conflicting `LYRA_EXPR_AUS`**, `shoulder_layered` hair, **true rotated SE(3) meshes without `R^T` un-rotation**, `0.25x..3.0x` scale invariance, `82°` grazing rim, `subgate_failures.is_empty()` strictly asserted)
   - Full 6-step `cargo run -p specula-examen -- gate --all` (`exit 0`, zero flakes across 5× repeat + slow-workers + speed budgets + Windows/Linux clippy `-Dwarnings` + debug/release builds).
