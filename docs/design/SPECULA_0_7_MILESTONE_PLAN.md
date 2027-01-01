# Specula `0.7` Milestone Master Plan — Mesh-Surface Constraint Solvers, Causal Multi-Modal Sight, Generative Mathematics & Agent-Native Launch

**Date:** 2027-01-02 · **Starting Baseline:** `main` @ `145f8e0a` · **Target Milestone:** `Specula 0.7`
**Project Manager, Architect & Monitor:** Gemini Carbon (High)
**Execution Fleet:** Gemini Neon (`XHigh` / `High` / `Medium`) & Gemini Helium (`XHigh` / `High` / `Medium` / `Low`) — **Zero Claude models**

---

## 1. Mission & Definition of `0.7`

Specula `0.6` established a 55-crate, zero-dependency, pure-Rust game engine with procedural human/creature/prop generation, `.spesh` shaders, Vulkan 1.3 rendering, `.spak` shipping, sandboxed mods, and 38 Sight passes — yet exposed fragile open-loop millimeter offset tables (`5` remaining non-GPU test failures + `7` live-Vulkan showcase craft failures), duplicated vector/skinning plumbing, static-only visual inspection, and multi-turn diagnostic friction.

**Specula `0.7` closes every open failure and elevates the engine into a mathematically invariant, multi-modal, agent-native platform:**
1. **Zero Open-Loop Offset Tables:** Every grip, oral/lip boundary, perioral hair/beard curtain, and garment collider closes its constraint loop directly against the **actual posed 3D mesh surface** (`StaticTriBvh` + `SurfaceAnchor` + Gauss-Seidel contact projection + localized cavity-barrier weights + `QBS + CoR`).
2. **Causal, 4D Temporal & Multi-Modal Sight ("Eyes, Optic Nerve, Proprioception, Ears & Touch"):** Sight consolidates 38 versioned passes into a single-source `L0 -> L1 -> L2` token-budgeted funnel with 1-call causal vertex/pixel provenance (`sight_why`), CPU-vs-Vulkan parity (`sight_parity`), multi-pose feasibility envelopes, 4D motion-clip auditing (`audit_motion_clip`), and deterministic Audio/Physics/VFX scorecards.
3. **Unified Generative Mathematics, Shading, Acoustics & 60 Hz Live Sculpting:** Medial-axis $C^2$ convolution skeletons, 4 composable `SE(3)` organ operators across all animal/creature `specula-exemplaria` plans, zero-extra-pass Penner curvature pre-integrated skin SSS, geometry-driven modal impact acoustics, and `< 16 ms` (`60 Hz`) sub-stage dirty-bitmask sculpting.
4. **Extreme Modularity & Open-Source Product Guardrails:** Legacy monoliths decomposed to `<= 500` code-only LOC, hard engine-vs-user-project directory isolation in `write_policy`, Two-Track non-tech/tech launch UX, blind 2-role 2D/2.5D/3D handoff proof, and a **100% green `cargo run -p specula-examen -- gate --all`** on RTX 4090 Vulkan hardware.

---

## 2. Carbon Project Manager Governance & Helium/Neon Fleet Allocation

### 2.1 Role Separation
- **Gemini Carbon (High) — Project Manager, Mathematical Specifier, Monitor & Gate Integrator:**
  - Authors exact mathematical derivations and `#L<start>-L<end>` file-scoped briefs before spawning any worker.
  - Audits every worker diff (especially `tests/` files) before integration to guarantee **zero gate-gaming**, **zero ROI shifting**, **zero threshold relaxation**, and strict compliance with [AGENTS.md](../../AGENTS.md) (`zero_dep`, `#![forbid(unsafe_code)]`, `specula_core::dmath`, `write_policy`, `authority`, off-thread workers, `trace_event!`, LF line endings, `<= 500` code-only LOC).
  - Monitors active workers on a reactive schedule, enforcing the **3-Strike Oscillation Circuit-Breaker** and **45-Minute Churn Limit** (`coupled-tuning-and-swarm-guardrails`).
  - Owns the integrated `main` working tree and runs milestone `examen gate` sign-offs.
- **Worker Fleet Selection Matrix (Discretionary Calibration by Carbon PM):**

| Model & Effort Tier | Assigned Responsibilities |
|---|---|
| **`Gemini Neon (XHigh)`** | Deep coupled mathematical kernels & solvers: `StaticTriBvh`, `Dual<f64>`, Localized Cavity-Barrier Weights, Scale/Reflection-Exact CoR Skinning (`QBS + CoR`), Closed-Loop Multi-Prop Hand/Opposed-Thumb Solver, Medial-Axis $C^2$ Convolution Skeletons, Geometry-Driven Modal Acoustics. |
| **`Gemini Neon (High)`** | Complex anatomical/optical/shader subsystems & **Independent Cold Adversarial Reviews (`sight-skeptic` / `lane-reviewer`)**: `SurfaceAnchor` multi-pose beard & cloth drape, oral cavity interior bound & `35°` jaw topology, pinna concha pocket & bony nasal bridge, 4-seed crown whorls, Penner curvature SSS `.spesh`, `sight_why` causal backtrace, 4D Temporal Sight, Universal Organ Operators. *(Never reviews its own code.)* |
| **`Gemini Neon (Medium)`** | Structured engine/MCP/UX & multi-modal integrations: `L0 -> L1 -> L2` Sight funnel consolidation, `sight_parity`, Multi-Pose Feasibility Envelope, Audio/Physics/VFX Scorecards, 60 Hz Sub-Stage Dirty Bitmasks, Engine-vs-User-Project Isolation Guard, Two-Track Launch UX, Blind Handoff Inspector/Repairer roles. |
| **`Gemini Helium (XHigh)` / `Gemini Helium (High)`** | High-throughput modular splits & test-pinned rollouts: `<= 500` LOC decomposition of legacy monoliths (`models.rs`, `lib.rs`, `facs_morphs.rs`, `pilus.rs`, `vestis.rs`, `tools.rs`), `SkinInfluence8` & typed `SemanticTag` migrations, rolling out the 4 Organ Operators across the animal/creature `specula-exemplaria` plans, BVH/parallel audit wiring. |
| **`Gemini Helium (Medium)` / `Gemini Helium (Low)`** | Fast read-only scouts, Git/branch/worktree hygiene, LOC/LF/`print_guard` verification scans, warm `StageCache` gate plumbing, fast CPU test-batch runners, and handoff telemetry aggregation. |

### 2.2 Mandatory Guardrails Embedded in Every Worker Brief
0. **Concurrency & Linker Memory Cap (Owner Ruling 2027-01-02):** Cap concurrent compiling Helium/Neon builder subagents at **3–4 parallel isolated workers** with `CARGO_BUILD_JOBS=4` (scaling higher only for non-compiling read-only scouts/reviewers) so Windows GNU linking never hits the 4.7 GB paging-file ceiling.
1. **No Test/ROI/Threshold Tampering:** Workers may not weaken any assertion, widen/shift any camera ROI, add `exempt_crease_loops`, or hide any submesh. If a test measurement itself is defective, the worker must stop and prove it to Carbon PM with a healthy control and a seeded negative control.
2. **3-Strike Circuit-Breaker:** Maximum 3 tweak-compile iterations on any coupled constant. On strike 3, stop immediately and report an in-process sensitivity table (`param delta -> Gate A / Gate B / Gate C`) to Carbon PM.
3. **CPU-First & In-Process Multi-Pose Pre-Filter:** Never run `--release` inside tuning loops. Any solver touching multi-pose or multi-diameter constraints must pass a simultaneous `< 20 s` pure-CPU multi-case test before invoking Vulkan.
4. **File, Code & Documentation Discipline (Owner Ruling 2027-01-02):**
   - Specula's repo-native documentation layout (`AGENTS.md`, `HANDOFF.md`, `HANDOFF_HISTORY.md`, `CHANGELOG.md`, `docs/ROADMAP.md`, `docs/design/*.md`) is authoritative for this engine repository so `tools/examen` document guards remain 100% intact.
   - Every new or split `.rs` file must be `<= 500` code-only LOC (excluding blank lines and comments via `engine_thread_guard.rs`'s `code_only()` + `non_test_code()` lexer), single-purpose, descriptively named, UTF-8 LF (`0` `\r` bytes), free of unresolved `TODO`s, and explained from first principles. Every worker touching `SIMULATION` crates (`specula-model`, `specula-anim`, `specula-formae`, `specula-exemplaria`, `specula-sight`, `specula-physics`) must use `specula_core::dmath` + `BTreeMap`/`BTreeSet` exclusively (zero stdlib float transcendentals, zero `HashMap`/`HashSet`) and run `cargo clippy -p <crate> --all-targets -- -D warnings` inside its inner loop.
5. **Git Commit & Push Cadence (Owner Ruling 2027-01-02):**
   - Commit locally on `main` at the end of **every verified wave** (clean rollback checkpoints and `examen` commit boundaries).
   - Push to `origin/main` at **major phase completions**: Wave 0 (branch cleanup + plan baseline), Wave 7 (Checkpoint Gate #1 green), Wave 10 (Phase 3 Sight complete), Wave 13 (Phase 4 generative math/acoustics/60 Hz complete), and Wave 16 (final `0.7` `examen gate --all` green).

---

## 3. Master Dependency Architecture (6 Phases / 16 Waves)

```mermaid
flowchart TD
    P0["Phase 0 (Wave 0): Git Branch Cleanup, Warm Gate Cache & RTX 4090 Baseline"]
    P1["Phase 1 (Waves 1-3): Math & Subtraction Foundations (B1-B4, C1, Harmonic UV, SkinInfluence8, SemanticTag, Topo Weights, QBS+CoR)"]
    P2["Phase 2 (Waves 4-7): Mesh-Surface Constraint Solvers (Grip, Oral/Jaw/Lips, Beard/Cloth, Ear/Nose/Crown) -> Gate #1 GREEN"]
    P3["Phase 3 (Waves 8-10): Causal, 4D Temporal & Multi-Modal Sight (A1-A4, sight_why, sight_parity, L0-L2 Funnel, Motion, Audio/Physics/VFX)"]
    P4["Phase 4 (Waves 11-13): 0.7 Generative Math, Shading, Acoustics & 60Hz Sculpting (Medial-Axis, Creature Organ Plans, Penner SSS, Modal SFX, Dirty Bitmasks)"]
    P5["Phase 5 (Waves 14-16): <=500 LOC Monolith Splits (C3), Isolation Guard & Two-Track UX, Blind 2-Role Handoff & Final 0.7 Gate --all"]

    P0 --> P1 --> P2 --> P3 --> P4 --> P5
```

---

## 4. Detailed Phase & Wave Execution Specification

---

### PHASE 0 — Repository Hygiene, Branch Elimination, Warm Gate Cache & RTX 4090 Baseline

#### Wave 0 — Git Cleanup, `C2` Warm Gate `StageCache` & Hardware Baseline Snapshot
- **Assigned Fleet:** `Gemini Helium (Medium)` (hygiene + baseline runner), reviewed by **Carbon PM**.
- **Tasks:**
  1. **Nested Clone Removal:** Verify the accidental nested checkout `<repo-root>/Specula/` has `0` unique changes (`b6d31193`) and remove it so workspace file walkers never traverse a nested checkout.
  2. **Preserve Historical Design Context (`private_paths`, `docs_links` & `line_endings` Clean):** Scrub machine-local absolute paths (`<repo-root>` instead of local drive paths), home-directory paths, unhyphenated `App-Data` tokens, raw session UUIDs, and `\r` bytes across `docs/design/Specula_Refinement_Handoff.md` and `docs/design/SPECULA_0_7_MILESTONE_PLAN.md`, verify `cargo test -p specula-examen --test private_paths --test docs_links --test line_endings`, then track and commit both on `main`.
  3. **GitHub & Local Branch Pruning (Owner Ruling 2027-01-02 — Outright Deletion, Only `main` on `origin`):**
     - Delete all **14 merged/superseded non-`main` remote branches on `origin`** outright (no archive tags needed, including the 3 Dec-11 draft VFX branches): `cursor/specula-refinement-7cf1`, `m6-part11c`, `m6-arbor`, `m6-elementa-engine`, `m6-formae5`, `m6-fx`, `m6-fx-numeri`, `m6-inversa-classis`, `m6-machina`, `m6-tegmen`, `m6-fx-flamma`, `m6-effectus-look`, `m6-fx-t23`, `m6-scintilla2`.
     - Remove all **10 stale local `swarm-*` worktrees and branches** listed by `git worktree list` and run `git worktree prune`. (Retain local `wip/pre-carbon-rebuild-snapshot` until Wave 7 Gate #1 passes, then delete.)
  4. **Optimization `C2` — Cross-Process Warm `StageCache` with `TallyReplay` Fidelity (`disk_guard` Compliant):**
     - Bump `DISK_FORMAT_VERSION` (`1 -> 2`) in `crates/specula-model/src/recipe/stage_cache/disk_blob.rs:10` and serialize/deserialize `TallyReplay` (`work_spent`, `work_path`, `predicted_triangles`, `notes`, `stats`, `made_counts`, `round_used`) in `stage_cache_codec.rs` (`encode_stage_payload` / `decode_stage_payload`) so cross-process disk hits replay identical work units and stats (`cold.extras == warm.extras`, keeping `MAX_BUILD_WORK` in `hostile_limits` strictly enforced).
     - Keep **zero `std::fs` inside `crates/specula-model/src/`** (preserving `disk_guard.rs:344-348`): harden existing `BookStageDiskStore::save_blob` in `crates/specula/src/stage_disk_cache.rs` (`disk::book().write_atomic`) to short-circuit if immutable content-addressed `blob_path(&key).is_file()` already exists (treating Windows `PermissionDenied` / `AlreadyExists` when destination exists as a benign race win), and attach a **test-only** `StageDiskStore` helper inside `tests/` (which `disk_guard.rs` skips) for `specula-model` / `specula-sight` integration binaries reading `SPECULA_STAGE_CACHE_DIR` (keeping `crates/specula-model/tests/stage_cache.rs` isolated on its own temp directory).
  5. **RTX 4090 Baseline Receipt:**
     - Run the 5 non-GPU reproducers (`facs56_viseme_grip`, `map4_dogfood_e2e`, `bend::row5_full_rom`, `sight_v4_cross_domain::domain3_spearman`, `caput::wave3_pinna`) plus live Vulkan suites (`specula-gpu --test hair`, `sight_v4..v6`, `ancient_spearman_showcase`) and record exact baseline numbers in `target/gate/baseline_0_7.json`.
- **Exit Gate:** GitHub `origin` has **only `main`**; `git status -sb` clean; `C2` warm cache verified bit-identical (`cold_hash == warm_hash`); baseline telemetry recorded.

---

### PHASE 1 — Core Mathematical, Skinning & Subtraction Foundations (`B1–B4`, `C1`, `§1.2`, `§1.3`, `§2.1`, `§3.1`, `§3.2`, `§3.4`)

#### Wave 1 — Canonical Geometry Kernel, `StaticTriBvh`, `Dual<f64>` & Parallel BVH Audit Acceleration (`B1`, `B4-Dual`, `C1`, `§3.2`)
- **Assigned Fleet:** `Gemini Neon (XHigh)` (kernel + `Dual<f64>` + `StaticTriBvh`), `Gemini Helium (High)` (`C1` BVH audit wiring + duplicate math deletion), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Canonical Geometry & `StaticTriBvh` (`B1` + Subtraction `§3.2`, `crates/specula-core/src/geom_bvh.rs`, `<= 420` LOC):**
     - Promote one deterministic `f32`/`f64` surface-query kernel (`Aabb3`, `closest_point_on_triangle`, `seg_to_seg_dist`, `StaticTriBvh` with SAH median split, exact closest-point, signed pseudo-normal distance, raycast, and capsule/segment-vs-mesh queries using `specula_core::dmath`).
     - Delete ~1,500 LOC of duplicated local vector/triangle-distance helpers across `specula-model`, `specula-anim`, `specula-sight`, and `specula-exemplaria`.
  2. **Forward-Mode Automatic Differentiation (`B4-Dual` / `§1.1`, `crates/specula-core/src/dual.rs`, `<= 220` LOC):**
     - Implement deterministic `Dual64 { val: f64, dot: f64 }` supporting `+`, `-`, `*`, `/`, `sqrt`, `sin_cos`, `atan2`, `exp`, `ln`, `smoothstep`, and `clamp` via `dmath`.
     - Wire analytic Jacobian evaluation $J_{i,k} = \partial g_i / \partial \theta_k$ and damped Gauss-Newton step + **opposing-gate detector** ($\cos(\nabla g_a, \nabla g_b) < -0.8$) into `crates/specula-sight/src/param_sweep.rs` and `crates/specula/src/sight_fit_engine.rs`.
  3. **BVH + Parallel Slice Audit Acceleration (`C1`):**
     - Back `contact_graph`, `bend` self-intersection detection, `dihedral_fairness`, and `seam_cone` with `StaticTriBvh` and deterministic `build_pool` index-ordered parallel slices.
- **Exit Gate:** `specula-core` unit tests prove bit-exact determinism and exact derivative parity against central differences ($< 10^{-7}$); `e2e_chaos_stress`, `e2e_diverse_models`, and `contact_graph` runtime reduced by `>= 3–5×` with bit-identical reports.

#### Wave 2 — `SurfaceAnchor`, Intrinsic Harmonic Surface Coordinates, `SkinInfluence8` & Typed `SemanticTag` (`B2`, `§1.2`, `§3.1`, `§3.4`)
- **Assigned Fleet:** `Gemini Neon (XHigh)` (`§1.2` harmonic charts + `B2` `SurfaceAnchor`), `Gemini Helium (XHigh)` (`SkinInfluence8` + `SemanticTag` workspace migration), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **First-Class Barycentric Surface Attachment (`B2`, `crates/specula-model/src/surface_anchor.rs`, `<= 320` LOC):**
     - Define `SurfaceAnchor { tri_idx: u32, bary: [f32; 3], normal_offset_m: f32, tangent_rot_rad: f32 }` evaluating posed position, orthonormal surface frame `(T, B, N)`, and exact barycentrically interpolated bone weights from any host mesh at rest or in pose.
  2. **Intrinsic Harmonic Surface Coordinates (`§1.2`, `crates/specula-model/src/homo/harmonic_chart.rs`, `<= 450` LOC):**
     - Solve sparse cotangent Laplace-Beltrami harmonic charts ($\Delta_S u = 0, \Delta_S v = 0$) and heat-method geodesic distance fields from canonical anatomical boundary loops (stomion, orbital fissures, otobasion ear root, hairline/nape, waist/pelvis, nail beds) once on Stage 1/2 topology via deterministic conjugate-gradient (`dmath`).
     - Expose intrinsic `(chart_id, u, v, d_geodesic)` lookup -> `SurfaceAnchor` so attachments remain 100% invariant across P5–P95, child/elder, creature, and stylized proportions (closing Gaps 2 & 4 in [BASE_MODEL_MUTATION_INVARIANCE_GAPS.md](BASE_MODEL_MUTATION_INVARIANCE_GAPS.md)).
  3. **Canonical 8-Bone Skin Storage & Runtime Palette Folding (`§3.1` Subtraction):**
     - Replace dual `[u8; 4]` + optional `weights8` sidecar across `MeshData`, `AssetIR`, CPU skinners, glTF bridge, and GPU skinning upload with one canonical `SkinInfluence8` (`joints: [u16; 8], weights: [u16; 8]` normalized to `65535`, canonically sorted by `(weight DESC, joint_id ASC)` so slot `0` is always lead joint $k_0$, `u16::MAX` unused sentinel in `frame_plan.rs:401` & `backend/vulkan/gpu.rs:2339`, `VK_FORMAT_R16G16B16A16_UINT = 95` & `VK_FORMAT_R16G16B16A16_UNORM = 91` in `backend/vulkan/vk.rs`).
     - **Preserve Full 41-Bone `MeshData` Weights:** Keep all 41 facial bone weights intact in `MeshData` (so `forma::tests:109`, `homo_head.rs:289`, `LOD1..LOD3` skeletal expression clips, and skeletal glTF exports stay 100% intact). Evaluate `CoR` weight-similarity over folded `(head, jaw, tongue, eye_l/r, eyelid_*)` equivalence classes, fold the **runtime joint palette** via `fold_soft_facial_joint_matrices` (`crates/specula-anim/src/facial/hybrid_eval.rs:147`) whenever `LOD0` blendshapes are active, and delete `remap_facial_skin_to_head` from `crates/specula/src/facial_deform.rs:326-330` so static and morphed `LOD0` share identical `Binding-1` `SkinVertex` streams.
  4. **Typed `SemanticTag` & Explicit `HandMeshTier` (`§3.4` Subtraction):**
     - Replace fragile substring matching (`material.contains("teeth")`, `name.contains("eye")`, and `grip_solver.rs:136`'s `r_volar[2][1] < 0.82 * base_r[2]` heuristic) with compact `#[repr(u16)] pub enum SemanticTag` (`Skin`, `Cornea`, `Sclera`, `Iris`, `EyelidUpper`, `EyelidLower`, `LipVermilion`, `OralMucosa`, `GingivaUpper`, `GingivaLower`, `TeethUpper`, `TeethLower`, `Tongue`, `Pinna`, `NasalDorsum`, `ScalpHair`, `FacialHair`, `BrowLash`, `Nail`, `Garment`, `Armor`, `PropGrip`) on `Part`, `SubmeshIR`, and `ProvenanceEntry`, plus explicit `HandMeshTier::{Standard, Hero}` metadata.
- **Exit Gate:** Zero string-contains semantic fallbacks on internal submeshes; `GingivaLower` and `Tongue` cleanly separated by tag while preserving legacy custom-material compatibility; all `specula-model`, `specula-asset-ir`, `specula-gltf`, and `specula-gpu` skinning tests green.

#### Wave 3 — Domain-Localized Box-Constrained Cavity-Barrier Skinning & Scale/Reflection-Exact `QBS + CoR` Skinning (`B3`, `§2.1`, `§1.3`)
- **Assigned Fleet:** `Gemini Neon (XHigh)` (math & shader skinning), `Gemini Helium (High)` (exemplaria hash re-pin & ROM regression sweep), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Domain-Localized, Box-Constrained Cavity-Barrier Skinning (`B3` + `§2.1`, `crates/specula-model/src/homo/biharmonic_skin.rs`, `<= 480` LOC):**
     - Compute bone weights on **local joint neighborhoods (1k–6k vertices/joint)** of the mesh connectivity graph via box-constrained ($0 \le w_j \le 1$), Partition-of-Unity projected screened-Poisson / harmonic diffusion using positive-clamped / intrinsic-Delaunay cotangent weights, explicit topological slit barriers across the oral fissure/pouch, palpebral fissure/fornix, and inter-digital finger webs, and **hard Dirichlet $w_{\text{jaw}} = 0$ pinned at `hyoid_y`** (keeping `caput.rs:2630, 2955` neck motion strictly `0.00 mm < 0.05 mm` while avoiding unconstrained $\Delta_S^2$ negative-weight ringing and $\kappa \sim 10^9$ build cost).
     - Fix `crates/specula-model/src/homo/caput/oral_cavity.rs:314–345` (`!hero_oral` `close_oral_cap`) so posterior oral cap vertices interpolate `jaw`/`head` weights smoothly with `m_cav` instead of snapping `100%` `jaw` directly to `100%` `head` (resolving the root cause of `bend::row5_full_rom`'s `208/206` flipped triangles at `+35°` jaw open).
  2. **Scale- & Reflection-Exact Center-of-Rotation Skinning (`QBS + CoR`) & Target-Engine-Aware Exporters (`§1.3`, Owner Ruling 2027-01-02):**
     - Precompute optimal per-vertex Centers of Rotation $\mathbf{p}_i^*$ (Le & Hodgins 2016 weight-similarity projection over adjacent triangles; defaulting $\mathbf{p}_i^* = \mathbf{v}_i^{\text{rest}}$ on 1-bone or synthetic/imported meshes so $(\mathbf{v}_i - \mathbf{p}_i^*) = \mathbf{0}$ degenerates **bit-identically** to LBS).
     - Decompose each bone's `Affine` $M_k = [A_k \mid \mathbf{t}_k]$ **once per bone on CPU** into proper rotation $R_k \in SO(3)$ ($\mathbf{q}_k$, $\det = +1$) and stretch/reflection $S_k = R_k^T A_k$ (preserving uniform scale `2×` volume `8.0`, negative reflection $\det(S_k) < 0$ triangle inversion in `bend.rs:208–240`, and `breathe_scale`), hemisphere-aligned to slot-`0` lead influence $k_0$ with antipodal guard `q_i = if dot(q_sum, q_sum) > 1e-12 { normalize(q_sum) } else { q_0 }` and local linear Jacobian $J_i = R(\mathbf{q}_i)\!\left(\sum_{k=0}^{7} w_{i,k} S_k\right)$:
       $$\mathbf{v}_i' = J_i(\mathbf{v}_i - \mathbf{p}_i^*) + \sum_{k=0}^{7} w_{i,k}(A_k \mathbf{p}_i^* + \mathbf{t}_k), \quad \mathbf{n}_i' = \mathrm{normalize}\!\left(\mathrm{cof}(M_{\text{draw}} J_i)\mathbf{n}_i\right), \quad \mathbf{t}_i' = (M_{\text{draw}} J_i)\mathbf{t}_i$$
     - **Vulkan Binding-1 & 64-Bit BDA `Bones` Runtime Array ABI:** Place static `SkinVertex` (`44 B`: `joints_lo`, `weights_lo`, `joints_hi`, `weights_hi`, `cor_pos`; updating all 3 `size_of::<SkinVertex>()` asserts in `frame_plan.rs:212`, `backend/vulkan/record.rs:39`, `backend/vulkan/gpu.rs:2276`) at **vertex locations `3, 4, 7, 8, 9`** (preserving `5, 6` for `SurfaceVertex` `in_uv`/`in_tangent`; `10 <= 16` Vulkan minimum; zero change to 28-byte Binding-0 `morph_eval.spesh` SSBO) across `crates/specula-gpu/src/backend/vulkan/pipelines.rs`, `mesh_vert.spesh` (shared by `Hair`), `shadow_vert.spesh`, `ids_vert.spesh`, and `crates/specula-shader/src/custom.rs:94`. Expand `Bones` (64-bit `PhysicalStorageBuffer` BDA array in `FrameUpload`) to explicit 16-byte-padded `GpuBone` (`128 B`: `affine_cols: [[f32; 4]; 4]`, `rot_q: [f32; 4]`, `stretch_cols: [[f32; 4]; 3]` avoiding `std430` `mat3` 48-vs-36 B stride mismatch; `bone_units() = 8` 16-byte `RECORD_SIZE` units/bone) across `FrameDesc::bones`, `Skeleton::write_gpu_matrices`, `gpu_skinning.rs`, `backend/null.rs`, `specula-shader/src/msl.rs`, and `shader_abi_tests.rs`.
     - **Split Target-Engine Exporter Profiles (`specula-gltf` / `specula-interchange` / MCP export tools):** Keep all `.glb` geometry strictly glTF-2.0 right-handed (`+Y` up, `+Z` forward, $\det > 0$, OpenGL `+Y` normal map so Unreal Interchange / Unity glTFast never double-flip handedness) and specialize profiles (`specula_native`, `godot`, `unreal`, `unity`, `blender`, `generic_gltf`) via bone/skeleton naming (`Humanoid`, `UE5 Mannequin`, `SkeletonProfileHumanoid`), terminal `*_end` leaf nodes (`blender`), `4`- vs `8`-bone LBS clamping (`unity` vs `godot`/`unreal`), auto-baked twist helper joints (`forearm`, `upperarm`, `thigh`), collision prefixes (`UCX_*`, `-colonly`), and `SPECULA_skinning_cor` extras (plus optional DirectX `G = 1 - G` sidecar textures only when raw texture extraction is requested).
     - **Agent Export Prompt Rule:** Document in MCP export schemas, `toolkits.rs`, and `agent_hello` that when a user asks to export an asset without naming a target engine, the AI agent **must ask the user which target engine they are exporting for** before invoking export.
- **Exit Gate:** `examen shaders --check --external-val` `60/60` green; CPU and Vulkan GPU posed vertices agree within `<= 0.02 mm`; `bend::relief_percentile_bodies`, `bend::row5_functional_rom`, and `bend::part11c_71` pass with `0` rest self-intersections and `0` flips.

---

### PHASE 2 — Mesh-Surface Constraint Solvers & 100% Gate Closure (All 5 CPU + 7 Vulkan Showcase Failures -> `0` Failures)

#### Wave 4 — Closed-Loop Mesh-Surface Hand & Opposed-Thumb Contact Solver (`B4-Contact`)
- **Fixes:** CPU #1 (`facs56_viseme_grip` `14..35 mm`), CPU #2 (`map4_dogfood_e2e` Sentinel hilt), Showcase `c6_spear_grip_contact` (`35 mm` per-bone contact), and `v5_wrist_grip`.
- **Assigned Fleet:** `Gemini Neon (XHigh)` (solver rebuild), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **True Posed-Surface Hand Envelope Refreshed Post-Stage-4a in `ModelExtras::landmarks` (`crates/specula-model/src/homo/hand_envelope.rs`, `recipe/landmarks.rs` & `recipe.rs`):**
     - Raise `MAX_MODEL_LANDMARKS` from `384` to `512` (`landmarks.rs:39`, preventing alphabetical `BTreeMap` truncation of `"head.*"` landmarks) and refresh `hand_{l,r}.*` volar pad radii, dorsal clearances, and multi-point palmar seat stations **in place after Stage 4a** directly from the **grip-morphed `LOD0` skin mesh** (`handGripPadL/R` + `thumbOpposeWebL/R` applied when blendshapes exist; rest mesh on `Standard` hands). Because `InteractActor` (`facs56_viseme_grip.rs:731`, `map4_dogfood_e2e.rs:344`) receives `skeleton` + `landmarks` (and no `&MeshData`), landmark-carried surface stations deliver exact mesh-surface contact to `grip_solver` with **zero test-file edits**, falling back cleanly to analytical bone-radius envelopes on synthetic meshless rigs (`make_eye_and_hand_rig`, `facs56_viseme_grip.rs:582`), plus an optional `solve_with_bvh` entry point for full-world prop meshes.
     - Remove `landmarks.rs` vs `grip_solver.rs` double-counted `mcp_pad_thick` offset and delete `0.42 * base_r[0]`, `k_vol`, `lift_base`, and `s_base` magic tables.
  2. **Gauss-Seidel Palmar Seating, Monotone Phalanx Surface Bisection & 2-Segment Opposed Thumb (`crates/specula-anim/src/grip_solver.rs`, split `<= 450` LOC/file):**
     - **Palmar seating:** Project `hand_{l,r}` wrist transform in 3–5 Gauss-Seidel steps against the measured palmar surface stations (and `StaticTriBvh` when prop mesh is supplied) so posed `bone:hand` + distal MCP palm surface kisses `phi_prop` at `0.15..0.35 mm` (`bone:hand_r` contact `>= 20%` on 35 mm spear, `min_signed <= 1.2 mm`, `0.0 mm` pen).
     - **4-finger curl:** Bisect each phalanx angle monotonically against measured volar pad stations (`0.05..0.35 mm` clearance) while enforcing **strict** anatomical ulnar-to-radial curl cascade (`pinky > ring > middle > index`, `>= 1e-3 rad` step matching `facs56_viseme_grip.rs:845, 947`) and dorsal MCP knuckle prominence.
     - **Opposed-hemisphere thumb (`dot < -0.22` hard constraint):** Search `(cmc_swing, cmc_twist)` strictly within the opposed hemisphere (`dot(thumb_radial, finger_radial) < -0.22`) and solve `(mcp_flex, ip_flex)` jointly minimizing **both** `thumb_2` proximal pad and `thumb_3` distal pad posed skin signed distance to `phi_prop` subject to `phi_prop(posed_thumb_skin) >= -0.0002 m` and dorsal index/middle collision clearance.
- **Exit Gate (Simultaneous Multi-Character CPU + Vulkan Proof):**
  - `homo_grip_test` (`14, 24, 28, 32, 35 mm`): `dot < -0.22`, `thumb_wrap_mm <= 4.0`, actual posed skin penetration `<= 0.50 mm` on **all 5 diameters** (`4.69 / 8.44 mm` pen -> `<= 0.35 mm`).
  - `map4_dogfood_e2e` (`dread_cavalier` mount+rein pinch & `oathbreaker_sentinel` runeblade grip): `100%` green.
  - `e2e_diverse_models` (`artemis` 24 mm, `borin` 32 mm, `spearman` 35 mm) + `ancient_spearman_showcase` (`c6_spear_grip_contact` all 5 bones `index_2_r, middle_2_r, ring_2_r, thumb_2_r, hand_r` & `v5_wrist_grip < 4.50`): `100%` green.

#### Wave 5 — Oral Cavity Interior Surface Bound, `35°` Jaw Opening & Closed-Lip Seal
- **Fixes:** CPU #3 (`bend::row5_full_rom` `35°` jaw flips), CPU #4 (`sight_v4_cross_domain::domain3_spearman` 6 closed-rest pixels), Showcase `macro_mouth_rest_seal` (`48 px` leak), and `d6` shout spikes (`macro_shout`, `VAR A`, `VAR B`).
- **Assigned Fleet:** `Gemini Neon (High)` (oral/lip surface bounds), cold review by `Gemini Neon (High)` (independent reviewer instance).
- **Tasks:**
  1. **Two-Part Interior Mandible/Maxilla BVH Envelope Clamp (`crates/specula-model/src/homo/caput.rs` `build_teeth` & `caput/oral_cavity.rs`):**
     - Query `StaticTriBvh` of the subdivided exterior `TAG_FACE` mentolabial/facial skin and clamp **both** `caput::build_teeth`'s `__specula_teeth_arch` lower/upper gingival skirt (`y_gum_end`, partitioned into `__specula_mouth_tongue`) **and** `oral_cavity.rs` (`TAG_ORAL`) mucosa/gingival base vertices strictly `>= 1.6 mm` inside the exterior skin surface (eliminating the `6 px` closed-rest chin poke in `domain3_spearman` without altering incisal/cervical tooth crown geometry).
     - Smooth anterior tooth shoulder bevel continuity so open-mouth rasterization produces `0` detached `<= 6 px` corner islands across `macro_shout`, `VAR A`, and `VAR B` simultaneously.
  2. **Pure-LBS `+35°` Jaw-Open Flip Verification (`crates/specula-anim/tests/bend.rs`):**
     - Verify Wave 3's `!hero_oral` `close_oral_cap` jaw/head interpolation + cavity-barrier submental weight gradient drops `row5_full_rom` `+35°` jaw-open flipped triangles on both Male and Female from `208 / 206` down to `<= 20` (well below ceiling `70`, target `0`), while preserving `caput.rs:2955` neck pin (`0.00 mm` below `hyoid_y`) and `superhuman_sight_zones` 10-expression facial strain (`flipped_tri_count == 0`).
  3. **Closed-Lip Rest Coaptation & Material Seal (`caput` `m_open`/`m_roll` & `atlas_bake/layers.rs`):**
     - Trace the exact 48 pixels triggering `audit_mouth_teeth_macro` at closed rest (`m_open`/`m_roll` stomion coaptation slit vs `dark_run` / desaturated specular glare / high-chroma red clause) and resolve at the exact surface/material source (`rest_lip_cavity_leak_px == 0`).
- **Exit Gate:** `bend::row5_full_rom` green; `sight_v4_cross_domain::domain3_spearman` `rest_tg == 0` & `shout_tg > 0` & 9-view wink `0 px` leak; in-process multi-shout check (`rest_seal == 0`, `macro_shout == 0`, `VAR A == 0`, `VAR B == 0`) green.

#### Wave 6 — `SurfaceAnchor` Multi-Pose Perioral Beard Wrap & Host-Projected Cloth Drape
- **Fixes:** Showcase `c2_mouth_beard` (`shout`, `surprise`, `viseme_aa`, `viseme_oo` tears & speckles) and `c8_loincloth_pelvis_contact`.
- **Assigned Fleet:** `Gemini Neon (High)` (`pilus` surface-anchored curtain + `vestis` surface drape), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Barycentric `SurfaceAnchor` Stage-4b FACS Wrap for Perioral & Cheek-Border Ribbons (`crates/specula-model/src/pilus/perioral_curtain.rs`, `barba.rs` & `homo/forma/caelatura/pilus_wrap.rs`):**
     - Emit persistent per-vertex `SurfaceAnchor`s (via Wave 2's harmonic perioral `(u, v)` coordinates) on every modiolus, sublabial seal, mustache seal, oblique cheek-border ribbon, brow, and lash `BuiltPart` during `build_parts` so stations inherit exact underlying facial triangle skin weights and posed surface normals (`1.6..2.0 mm` normal offset).
     - **Replace** Stage-4b's heuristic `DenseGrid` closest-point binding in `pilus_wrap.rs` / `build_attachment_facs_deltas` (`recipe.rs:2218`, wrapping all 73 Stage-4a FACS shapes into `BlendshapeLibrary` without duplicating or `2×` double-displacing existing deltas) with exact evaluation of those stored `SurfaceAnchor`s (including root-to-tip frame rotation/attenuation) so CPU morph and GPU `morph_eval.spesh` deform beard/mustache/brow/lash cards 1:1 with `shout`, `surprise`, `viseme_aa`, and `viseme_oo`.
     - Enforce continuous overlapping opaque-core (`CARD_COL0`) shingling across sublabial-to-chin transition and clean oblique Pass-2 border feathering, verified simultaneously in-process across `{neutral, shout, surprise, viseme_aa, viseme_oo}` (`tear_slit_px == 0`, `edge_speckle_px <= 4 <= 6`, `aperture_intrusion_px == 0`).
  2. **BVH Host-Surface Seating & Pure-LBS Waist Band for Rear Loincloth (`crates/specula-model/src/vestis.rs` & `crates/specula-anim/src/secondary/colliders.rs`):**
     - Seat upper rear loincloth vertices (`u in [0.0, 0.25]`) directly onto `StaticTriBvh(pelvis_glute_skin) + 4.2..6.5 mm` sash ease with **`100%` barycentric pelvis/glute LBS (`dyn_w = 0.0` for `u <= 0.25`)** so `FabricPreset::Linen`'s `9 mm` secondary `CapsuleCollider` margin never balloons the upper rear pelvis at rest, transitioning smoothly into dynamic XPBD free-hanging sprint-clear lower pleats (`u > 0.30`).
- **Exit Gate:** `pilus_look` `4/4` green; `c2_mouth_beard` green across all 4 posed streams; `c8_loincloth_pelvis_contact` (`contact >= 55% >= 50%`, `mean_gap <= 10.0 <= 12.0 mm`, `pen == 0.0 mm`) AND `superhuman_sight_zones` `V3-6` sprint thigh penetration (`0.00 mm`) green simultaneously.

#### Wave 7 — Pinna Concha Surface Pocket, Flip-Safe Bony Nasal Bridge, 4-Seed Crown Whorls & Checkpoint `examen gate` #1
- **Fixes:** CPU #5 (`caput::wave3_pinna`), Showcase `d1_ear_zebra`, `c4_ear_silhouette`, `c1_nose_bridge_stripe`, and `c9_crown_seed_divergence` (on **100% original unedited ROIs**).
- **Assigned Fleet:** `Gemini Neon (High)` (pinna + bony bridge + crown whorl), cold visual audit by `Gemini Neon (High)` (`sight-skeptic`), gate integration by **Carbon PM**.
- **Tasks:**
  1. **Pinna Concha Bowl Floor, Volume-Preserving Post-Subdiv Taubin Fairing & Helix-Scapha Curvature (`crates/specula-model/src/homo/caput/pinna.rs`):**
     - Recess `x_concha_base` (`pinna.rs:135`) into the mastoid conchal pocket (replacing the shallow `side_x + ear_seat + 1.6 mm` clamp with a true medial-wall thickness floor `lat_x >= med_wall_x + 2.2 mm` so zero posterior perforation occurs), **and** fix `fair_subdivided_hero_pinna` (`pinna.rs:448–451`, where `mu_x = 0.72 < 1.0` currently causes ~45% net Laplacian concha-depth shrinkage) to restore volume-preserving Taubin `mu_x >= 1.05` / pinned `cap_fillet` floor while fairing the outer helix-to-scapha transition.
     - Verify `wave3_pinna` Male & Female `concha >= 6.0 * fs`, `d1_ear_zebra` (`p99 <= 8.0°`, `kink_area <= 3.0%` on original `[150, 106, 56, 120]` ROI), and `c4_ear_silhouette` (`0` sharp corners on original `sx0 + 18` ROI).
  2. **Analytic Parabolic Bony Nasal Dorsum Dome (`crates/specula-model/src/homo/forma/caelatura/craniofacial_relief.rs`):**
     - Widen the analytic upper bony nasal dorsum cross-section (`y >= tip[1] + 0.015 * s`) to a smooth $C^2$ parabolic dome (`half_width >= 4.5 mm * fs`) **during Stage-1/2 relief sculpt before Stage-4a `facs_morphs`** (avoiding post-sculpt vertical Laplacian quad shrinkage that triggers AU9 `noseWrinkler` compression flips), verified by a hard 10-expression `flipped_tri_count == 0` unit test (`c1.centered_bridge <= 0.38 <= 0.42`).
  3. **4-Seed Crown Whorl Geometry Divergence (`crates/specula-model/src/pilus/corona.rs` / `massa.rs`):**
     - Drive crown whorl origin offset, `CW`/`CCW` swirl chirality, and radial lock loft arch from the hair seed so seeds `(17, 42, 103, 289)` diverge by `>= 13.5°` normal angle and `>= 0.035` silhouette divergence on both `c9` cameras while keeping `d8_hair_planks` `100%` green.
  4. **Checkpoint Gate #1 (Stabilization Sign-Off):**
     - Run full 13-sheet `--release` `ancient_spearman_showcase` (`2/2` `100%` green, `0` subgate failures, `0` Vulkan validation errors), run cold visual PNG audit across all 13 sheets + diverse/chaos sheets, commit cleanly, and pass full **`cargo run -p specula-examen -- gate`** (`0` failures across all ~320 binaries) + live `.spak` export/strings-patch/save-reload verification.

---

### PHASE 3 — Causal, 4D Temporal & Multi-Modal Sight (`A1–A4`, `§1.4`, `§1.6`, `§3.5`)

#### Wave 8 — `sight_why` Causal Vertex/Pixel Backtrace & `sight_parity` CPU-vs-Vulkan Guard (`A1`, `A4`)
- **Assigned Fleet:** `Gemini Neon (High)` (`sight_why` provenance trace + `sight_parity`), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Causal Vertex/Pixel Backtrace (`A1`, `crates/specula-sight/src/causal_trace.rs` & MCP `sight_measure`, `<= 420` LOC):**
     - Nest `mode="why"` arguments (`vertex_id`, `pixel_xy`, `stream`) inside `sight_measure`'s existing `"opts"` object (`0` new top-level tools or top-level properties, keeping `sight_token_bench.rs`'s `defs.len() == 9`, `props <= 14`, `total_props <= 90` cap 100% green). Given any `(entity, vertex_id)` or `(stream/capture, pixel_xy)`, return a `< 250`-token structured causal breakdown:
       1. **Generator origin:** `(stage_name, op_name, SemanticTag, loop_tag, chart_uv)`,
       2. **Active morph contributors:** top `<= 6` non-zero shapes sorted by `|delta_mm|` (`shape_name, weight, delta_xyz_mm`),
       3. **Active skinning contributors:** bone influences (`bone_name, weight, joint_rot_deg, induced_disp_mm` + `CoR` offset).
     - Reconstruct fine per-vertex `(loop_tag, chart_uv)` provenance lazily on an `Engine::offload` worker (`PartMeshBvh`) only when `mode="why"` is invoked (`0 B` runtime `Model` memory overhead and `0` engine-thread stalls).
  2. **CPU-vs-Vulkan Parity Self-Check (`A4`, `crates/specula/src/sight_parity.rs`, `<= 320` LOC):**
     - Compare CPU `AssetIR` posed raster (`(entity_id, submesh_idx + 1)` part IDs matching `hair_coverage` + `hair_core_cutoff(cutoff)` on `Material::Hair`, plus linear depth) against live Vulkan `idbuffer` (`draw_index + 1` per `DrawItem`) + `sight_probe::unproject_reversed_z` linear depth on the active camera, asserting `>= 99.2%` pixel draw-part ID agreement and `<= 0.15 mm` median depth delta (catching any future shader/CPU morph, skinning, or alpha-cutoff drift automatically).
- **Exit Gate:** Seeded fault drill proves `sight_why` pinpoints the exact offending morph, bone, and generator ring in 1 tool call; `sight_parity` passes across opaque skin, alpha hair cards, and posed expressions.

#### Wave 9 — Unified Physical-Domain Sight Modules, `L0 -> L1 -> L2` Cost Funnel & Multi-Pose Feasibility Envelope (`A2`, `A3`, `§3.5`)
- **Assigned Fleet:** `Gemini Neon (Medium)` (funnel + envelope), `Gemini Helium (High)` (consolidating `v3..v7` module sprawl into `<= 500` LOC domain modules), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Domain Module Consolidation (`A2` + Subtraction `§3.5`):**
     - Consolidate the 38 version-suffixed Sight passes (`craft_v3_*`, `mouth_optical_v7`, etc.) into single-source physical domain modules (`passes::oral`, `passes::pinna`, `passes::ocular`, `passes::hand`, `passes::hair`, `passes::drape`, `passes::silhouette`, `passes::isophote`, `passes::elasticity`, `passes::contact`, `passes::temporal`), each `<= 500` code-only LOC, preserving thin `pub use` Rust module/symbol re-exports in `crates/specula-sight/src/lib.rs` & `passes/mod.rs` alongside MCP string preset aliases so all existing `specula` callers and protected integration tests compile with zero edits while eliminating duplicate conflicting ear/mouth formulas.
  2. **3-Tier Token-Budgeted Sight Funnel (`L0 -> L1 -> L2`):**
     - `L0` (`< 250` tokens, `< 5 ms` pure-CPU 3D invariants & BVH clearances) -> `L1` (`< 500` tokens, `< 25 ms` auto-framed ASCII/ID/zebra scalar ROI summary) -> `L2` (targeted ROI PNG / Vulkan AOV strip only when needed).
  3. **Multi-Pose Feasibility Envelope (`A3`, `crates/specula-sight/src/feasibility.rs`, `<= 300` LOC):**
     - Evaluate coupled rest + extreme pose gates together in one call and output explicit feasible intervals `[min_offset_mm, max_offset_mm]` (or `INFEASIBLE_COUPLED_GATES` with exact conflicting gate pair and `Dual64` gradient cosine $\cos \theta < -0.8$).
- **Exit Gate:** `sight_token_bench` verifies `L0 <= 250` tokens & `L1 <= 500` tokens; single-source ear/mouth/hand sensors agree 1:1 across unit, showcase, and live MCP tools.

#### Wave 10 — 4D Temporal Sight & Multi-Modal "Ears & Touch" Scorecards (`§1.4`, `§1.6`)
- **Assigned Fleet:** `Gemini Neon (High)` (`§1.4` 4D Temporal Sight), `Gemini Neon (Medium)` (`§1.6` Audio, Physics & VFX Scorecards), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **4D Temporal Sight (`§1.4`, `crates/specula-sight/src/passes/temporal_clip.rs`, `<= 440` LOC):**
     - `audit_motion_clip` evaluating an $M$-frame animation clip (`idle`, `walk`, `run`, `viseme_sequence`, `cloth_settle`) and emitting a `< 300`-token temporal scorecard:
       - Stance-phase foot-contact slip speed ($\|\dot{p}_{\text{contact}}\|$ in $\text{mm/s}$ while within ground contact threshold),
       - Joint angular jerk spikes ($\|d^3\theta / dt^3\|$, catching 1-frame IK knee/elbow pops),
       - XPBD secondary-chain kinetic-energy decay monotonicity & resting jitter floor,
       - Frame-to-frame screen-space normal & silhouette flicker rate.
  2. **Multi-Modal "Ears & Touch" Scorecards (`§1.6`):**
     - **Audio ("Ears", `crates/specula-audio/src/scorecard.rs`, `<= 360` LOC):** Deterministic `< 400`-token SFX/synth scorecard (using `specula_core::dmath` & `BTreeMap` strictly even though `specula-audio` is in `NOT_SIMULATION`) measuring integrated LUFS, transient crest factor, DC offset, click/pop phase discontinuity count, low-mid mud ratio (`200–500 Hz`), and harshness band energy (`2.5–6 kHz`), exposed via `audio_check` / Sight scorecard.
     - **Physics ("Touch", `crates/specula-physics/src/scorecard.rs`, `<= 340` LOC):** Resting penetration depth (mm), bounce restitution energy drift, constraint solver residual jitter, and center-of-mass support-polygon balance margin.
     - **VFX (`crates/specula-scintilla/src/scorecard.rs` + `crates/specula-sight/src/passes/vfx_readability.rs`, `<= 320` LOC each):** Keep analytical emitter/particle overdraw multiplier and HDR energy bounds in `specula-scintilla` (`specula-core`-only DAG), and evaluate rendered framebuffer HDR clipping fraction + foreground-vs-background character silhouette readability in `specula-sight` / `specula`.
- **Exit Gate:** Positive & seeded-fault negative control tests pass for all 4 new scorecards (planted foot-skate, IK pop, audio DC/click clip, physics energy-gain bounce, and 12× overdraw particle burst all caught deterministically).

---

### PHASE 4 — `0.7` Generative Mathematics, Shading, Modal Acoustics & 60 Hz Live Sculpting (`§1.5`, `§2.2–2.5`)

#### Wave 11 — Medial-Axis $C^2$ Convolution Skeletons & Universal Organ Operators Across Animal/Creature `specula-exemplaria` Plans (`§2.2`, `§1.5`)
- **Assigned Fleet:** `Gemini Neon (XHigh)` (`§2.2` Medial-Axis kernel + `§1.5` 4 Organ Operators + `BodyPlanData` JSON schema), `Gemini Helium (XHigh)` (declarative JSON rollout across animal/creature `specula-exemplaria` plans), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Medial-Axis Convolution Skeletons (`§2.2`, `crates/specula-model/src/medial_axis.rs`, `<= 460` LOC):**
     - Represent trunks, limbs, and organic props as a `MedialGraph` of skeletal segments with radius profiles blended via smooth $C^2$ polynomial convolution.
     - From **one** `MedialGraph` definition, deterministically emit: **(a) exact analytical SDF** (for physics, grip, and cloth collision), **(b) clean quad-dominant surface mesh**, and **(c) canonical `Rig` bone hierarchy** (zero mesh-vs-collider drift).
  2. **Four Reusable `SE(3)` Composable Organ Operators & Declarative `BodyPlanData` Schema (`§1.5`, `crates/specula-model/src/organs/` & `nervus/planum_data.rs`, 4 files `<= 350` LOC each):**
     - `jaw_dentition.rs`: Socketed hinged jaw + gum/beak-seated tooth/fang/beak arch (`+35°` clean separation),
     - `ocular_shutter.rs`: Spherical eyeball + cornea dome + isometric spherical-shutter upper/lower eyelids (blink/gaze ready),
     - `contact_digit.rs`: Articulated digit / claw / talon / hoof pad + closed-loop ground/grip contact IK envelope,
     - `shingled_pelt.rs`: Overlapping `SurfaceAnchor`-bound fur / feather / scale / mane shingle curtain.
     - Expose `MedialGraph` and all 4 Organ Operators as declarative JSON recipe constructs in `BodyPlanData` (`planum_data.rs`, wired into `predict_triangles` and `StageCache` hashing) with typed JSON builder emitters on `BodyPlanBuilder` in `crates/specula-exemplaria/src/write.rs` (preserving `specula-exemplaria`'s strict `specula-core` + `specula-corpus`-only dependency DAG).
  3. **Rollout Across Animal/Creature `specula-exemplaria` Plans (Owner Ruling 2027-01-02):**
     - Apply the 4 Organ Operators via `BodyPlanBuilder` across the **animal/creature plans** in `crates/specula-exemplaria/src/plans/` (`quadruped`, `bird`, `water`, `arthropod`, `biped`, `winged`, plus applicable organic creature specimens — full organs at `LOD0`, simplified silhouettes at `LOD2/3`), scaling organ base-cage density inversely with `plan.subdiv` so subdivided multi-organ creatures stay strictly below `MAX_PART_TRIANGLES = 81,920`, while leaving the non-animal flora/terrain/vehicle/mechanism plans (`tree`, `plant`, `landform`, `wheeled`, `tracked`, `arm`, `hover`, `walker`, `meadow_grass <= 6` tris) untouched.
     - Re-pin affected `specula-exemplaria` specimen hashes once after proving multi-seed cross-run determinism and `clippy -D warnings` `SIMULATION` lint cleanliness.
- **Exit Gate:** All animal/creature `specula-exemplaria` plans pass primary anatomy, jaw articulation, ocular blink/gaze clearance, and grounded digit contact; **all 17** `specula-exemplaria` plans pass structural validity, triangle-budget, multi-seed determinism, and `sight_invariance` (`SE(3)` + uniform scale) suites.

#### Wave 12 — Curvature-Driven Pre-Integrated Skin SSS & Geometry-Driven Modal Acoustics (`§2.3`, `§2.4`)
- **Assigned Fleet:** `Gemini Neon (High)` (`§2.3` Penner curvature SSS in `atlas_bake` + `mesh_frag.spesh`), `Gemini Neon (XHigh)` (`§2.4` `AssetIR` modal acoustics -> `specula-audio`), cold visual & audio review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Curvature-Driven Pre-Integrated Subsurface Scattering (`§2.3`):**
     - Upgrade Specula's existing `EXT_SKIN_SSS` (`SkinTerms` / `skin_light` in `crates/specula-gpu/shaders/mesh_frag.spesh`): bake view-independent intrinsic mean surface curvature $\kappa = \|\nabla_S \mathbf{n}\|$ ($\text{mm}^{-1}$, via `dmath`) into **`mr_slot.a`** (`Rgba8Unorm` alpha channel) during parallel `atlas_bake`, gated by free **bit 7 (`EXT_BAKED_CURVATURE = 128u`) of `DrawRecord.ext.w`** (`frame_plan.rs:178`, pinned in `shader_abi_tests.rs`) so non-atlas textures (`mr.a = 255`) and untextured `#[cfg(not(TEXTURED))]` (`SurfaceTier::Parts` iGPU draws) cleanly retain screen-space fallback without SSS blowout; force `mr.a = 255` on external glTF ORM PNG export (`crates/specula-gltf/src/export.rs:306, 315`) while preserving `mr.a` on `specula_native` for `model_export_check` round-trip parity.
     - Upgrade `skin_light` in `mesh_frag.spesh` to an energy-normalized 3-channel RGB Penner diffusion wrap ($w_R > w_G > w_B$ folding `sk.scatter` once so $\kappa \to 0$ preserves exact Lambertian albedo at $N\cdot L = 1$ with zero double-tinting, ~35 lines, **zero extra render passes**) and recompile `.spv` via `examen shaders`.
  2. **Geometry-Driven Modal Acoustics (`§2.4`, `crates/specula-audio/src/modal_acoustics.rs`, `<= 420` LOC):**
     - Keep `specula-audio` depending **only** on `specula-core` (+ `specula-sys` on Windows so standalone `specula-player` stays `agent`-free): accept raw mesh slices `(&[[f32; 3]], &[u32])` + material physical constants `(density_kg_m3, youngs_modulus_gpa, loss_factor)` (`steel`, `bronze`, `iron`, `oak`, `ash`, `bone`, `stone`, `clay`, `glass`) and compute 3D volume, cross-sectional thickness distribution, and principal inertia tensor eigenvalues strictly via `specula_core::dmath` (bridged from `AssetIR` inside `crates/specula`).
     - Derive the lowest 8–16 Euler-Bernoulli / Kirchhoff-Love modal eigenfrequencies $\omega_k$, mode gains, and damping ratios $\zeta_k$ to drive deterministic modal impact SFX synthesis (`audio_modal_impact` / collision SFX), verified automatically through Wave 10's Audio "Ears" scorecard (thin bronze blade rings higher and longer than thick oak shield; hollow clay clinks distinctly from solid stone).
- **Exit Gate:** `examen shaders --check --external-val` `60/60` green; RTX 4090 skin/ear/lip captures pass `specular_craft` + cold `sight-skeptic` visual check with natural warm terminator scatter and zero plastic blowout; modal impact SFX passes Audio scorecard across 6 distinct geometry/material pairs.

#### Wave 13 — 60 Hz Sub-Stage Dirty Bitmasks for `< 16 ms` Live Interactive Sculpting (`§2.5`)
- **Assigned Fleet:** `Gemini Neon (Medium)` (dirty-mask DAG + delta evaluator), `Gemini Helium (High)` (benchmark & equivalence tests), cold review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Two-Phase `60 Hz` Interactive Sculpt (`< 16 ms`) + Debounced Off-Thread Worker Settle (`crates/specula-model/src/recipe/dirty_mask.rs`, `<= 380` LOC):**
     - Track a deterministic `u64` dirty mask across orthogonal recipe parameter families (`Craniofacial`, `BodyProportion`, `HandDetail`, `PilusHair`, `PilusBeard`, `Vestis`, `AlbedoOrm`, `FacsTargets`).
     - **Active drag (`60 Hz`, `< 16 ms`):** Because full Catmull-Clark subdivision + ~100 Taubin fairing steps + `BTreeMap` vertex dedup + 73 Stage-4a FACS solves + 2048² Stage-6 `atlas_bake` cost `400–1,500 ms`, freeze mesh topology, UVs, Stage-4a morph deltas, and Stage-6 skin textures during active slider drag; evaluate a precomputed cage-to-final-VBO sparse gather/subdivision stencil on the dirty vertex region and stream the 28-byte Binding-0 `Vertex` position/normal delta via a non-blocking `Uploads`-ring `queue_vertex_subrange` copy in `crates/specula-gpu` (patching `MorphSource.base_buffer` via `VK_BUFFER_USAGE_TRANSFER_DST_BIT` and re-dispatching `dispatch_morph` with a transfer-to-compute barrier whenever `EntityFacialGpu` is active on the entity) in **`< 16 ms`**.
     - **Drag release (`150 ms` debounce):** Offload the dirty downstream Stage 4a / Stage 5 (`SurfaceAnchor`) / Stage 6 rebuild asynchronously onto `Engine::offload` model-build workers (`0` engine-thread stalls under `engine_thread_guard.rs`).
  2. **Bit-Exact Settled Full-Rebuild Equivalence Law:**
     - Prove via randomized property tests that 20 sequential incremental dirty-mask edits + settle produce a final `Model` and hash **bit-for-bit identical** (`xor_hash == 0`) to a cold full build from the final recipe JSON.
- **Exit Gate:** Incremental single-knob edit latency `< 16 ms` (held by `specula_core::speed_budget`) and `xor_hash == 0` against cold build across 32 randomized edit chains.

---

### PHASE 5 — Extreme Modularity (`C3`), Product Isolation & Launch UX (`§4`), Blind Handoff Proof & Final `0.7` Gate

#### Wave 14 — Decomposition of Legacy Monoliths to `<= 500` Code-Only LOC & Hard `examen` Structural Gates (`C3`, `§1.6-CI`, `§3.3`)
- **Assigned Fleet:** `Gemini Helium (XHigh)` & `Gemini Helium (High)` (sharded across disjoint crate clusters in isolated worktrees), supervised and merged by **Carbon PM**.
- **Tasks:**
  1. **Scoped `<= 500` Code-Only LOC Decomposition (`§3.3` / `C3`, Owner Ruling 2027-01-02):**
     - Split **all `> 500` code-only LOC files across the 8 active `0.7` crates** (`crates/specula`, `crates/specula-model`, `crates/specula-anim`, `crates/specula-sight`, `crates/specula-audio`, `crates/specula-physics`, `crates/specula-scintilla`, and `tools/examen`) into cohesive, single-purpose, descriptively named modules strictly **`<= 500` code-only LOC** (moving heavy inline multi-character tests to `tests/`), co-migrating exact partitioned file-owner entries and counts across **all 5 static guards** (`write_policy_guard.rs`, `disk_guard.rs`, `engine_thread_guard.rs`, `print_guard.rs`, and `authority_guard.rs`, plus `remote_hygiene.rs`, with sum-of-allowances `<=` baseline and zero directory wildcards).
  2. **Hard Ratcheted LOC Gate & Invariance CI Gates in `tools/examen` (`§1.6-CI`):**
     - Add `tools/examen/tests/code_loc_guard.rs` walking only Cargo workspace member directories (skipping `target/`, `.git/`, and untracked scratch dirs) and reusing `engine_thread_guard.rs`'s exact `code_only()` + `non_test_code()` lexer to enforce:
       - `0` `\r` bytes (strict LF) across all workspace `.rs` files,
       - `<= 500` code-only LOC across every `.rs` file in the 8 active `0.7` crates and on **every new or modified file workspace-wide**,
       - Machine-generated data tables (`crates/specula-corpus` ANSUR tables) explicitly exempted by generator header,
       - Strict downward-only ratchet on untouched legacy files in the remaining crates (frozen at current LOC so they can never grow by 1 line and must split `<= 500` LOC whenever touched).
     - Extend `sight_invariance` in `examen` to enforce randomized 3-axis `SO(3)` rotation + uniform scale (`0.5× .. 2.5×`) invariance across every 3D Sight geometric pass.
- **Exit Gate:** `code_loc_guard` `100%` green; incremental `cargo check -p specula-model` and `cargo check -p specula` turnaround cut by `>= 3×`; zero behavioral or hash drift.

#### Wave 15 — Open-Source Engine-vs-User-Project Isolation Guard & Two-Track Agent-Native Launch UX (`§4`)
- **Assigned Fleet:** `Gemini Neon (Medium)` (`write_policy` isolation guard + Two-Track launch banner/UI), cold security/authority review by `Gemini Neon (High)`.
- **Tasks:**
  1. **Mandatory Fork-Proof Engine Isolation & Persistent System `projects_root` (`§4.1`, Owner Ruling 2027-01-02, `crates/specula/src/project_isolation.rs`, `<= 340` LOC):**
     - **Fork-Proof Structural Engine Root Detection (Scoped So `examen live` & `sepulcra-app` Stay 100% Green):** Detect any Specula engine or renamed fork tree structurally (presence of workspace signature `crates/specula-core` + `crates/specula` in `Cargo.toml`, `.specula-engine-root` marker, or the installed `specula` binary directory — never relying on folder name `"Specula"`). Scope the guard to **user-project creation, initialization, and project-write opening** (`specula new`, `launch_engine::open` / `specula.project.json`, Start Screen project picker, and MCP project creation): refuse creating or opening user game projects inside, under, or as an ancestor of the engine/fork root unless `--engine-dev` is explicitly passed or the path sits under `<engine-root>/target/*`, `CARGO_TARGET_DIR`, or `<engine-root>/games/*` (built-in SDK sample games), leaving `--settings off`, `--script`, `examen live`, and `run_game` (`sepulcra-app`) completely unimpeded.
     - **Persistent Per-System Master `projects_root` Registry (`launcher_check` & `disk::book()` Compatible):** Extend `ProjectList` (`projects.json` in `user_settings::per_user_base()` — Windows per-user roaming application-data `Specula/projects.json`, macOS `~/Library/Application Support/Specula/projects.json`, Linux `$XDG_CONFIG_HOME/specula/projects.json` or `~/.config/specula/projects.json`, plus `SPECULA_PROJECTS_ROOT` / `--projects-root` override for stateless containers/CI) with an optional `projects_root: Option<PathBuf>`, persisted atomically via `launch_store::Store` and `crate::disk::book()` (`Category::Settings`) with `launch_store::acquire_lock`, omitting `"projects_root"` from `ProjectList::to_text()` and `Cli::Projects` whenever `projects_root.is_none()` so `launcher_check`'s strict `["projects", "count"]` whitelist stays green.
     - **New-System Onboarding, Authority & Privacy Boundary (Desktop, Cursor/VS Code & Headless VMs):**
       - Preserving `launch_list.rs`'s privacy invariant (never expose host folder lists or OS usernames over MCP tools; scrub remote responses via `scrub_json` per `remote_path_guard.rs`), `agent_hello` surfaces only boolean `"projects_root_configured": false` + `"setup_required": "designate_projects_root"`, instructing the connected AI agent **to ask the user where their master game-projects folder lives (or ask them to designate a new location)**, then persist it via `workspace_set_root` (registered with `Some(Access::Owner)` in `authority.rs`, `NOT_IN_A_KIT` in `toolkits.rs` respecting `MAX_KIT_TOOLS = 6`, and `toolscope::BRIEFS`, with zero raw role-string literals per `authority_guard.rs`) or CLI `specula projects --set-root <DIR>` so all game projects live cleanly under `<projects_root>/<GameName>/`.
       - **Cursor / VS Code / WSL / Cloud VM Handling:** Never block headless/SSH/VM/container sessions on a native GUI folder dialog; warn if a designated root sits on ephemeral `/tmp` RAM storage; keep MCP loopback-bound by default (working seamlessly with Cursor/VS Code SSH & WSL localhost port forwarding while requiring Part 9 TLS + bearer tokens for non-loopback remote binds).
  2. **Two-Track Agent-Native Launch UX & Per-Project User-Rule Bootstrap (`§4.2`, Owner Ruling 2027-01-02, `crates/specula/src/scaffold.rs` & `specula-ui`, `<= 380` LOC):**
     - **Non-Technical Track (`.exe` double-click, Preserving `CONSOLE` Subsystem & `launcher_check` Focus):** Keep `specula.exe` (`crates/specula/src/main.rs`) as a Windows `CONSOLE` (`CUI`) binary so double-clicking `specula.exe` (`argv.is_empty()`) opens **both** the attached console emitting a plain-English agent-connection banner via `trace_event!` (`Info`, routed through `trace_sink.rs`'s existing `print_guard.rs` budget with `0` new `println!` allowances) **and** the live Vulkan Start Screen / viewport (defaulting non-blockingly to `<HOME>/Specula Projects` when `projects_root.is_none()` so initial `Enter` focus stays on `"New project"` for `launcher_check`, with `"Change projects folder..."` as a secondary action, plain-English intent sliders, and live Sight status badges).
     - **Technical Track (CLI / Headless / MCP):** Zero-friction terminal & headless MCP launch (`specula --project <EXTERNAL_DIR>`) with instant copy-paste MCP connection config.
     - **External Project Bootstrap & User-Rule Onboarding (`scaffold.rs` -> `AGENTS.md` + `.mcp.json`):** Emit pre-wired `.mcp.json` and starter `AGENTS.md` through `crates/specula/src/scaffold.rs` (`disk::book().write(Category::Project, "new", ...)`, zero `{{` placeholders, without perturbing `specula_logic::digest::root_config_digest` for pre-approved module startup) in every newly initialized external game project (`<projects_root>/<GameName>/`), so the starter `AGENTS.md` **(a)** reminds agents never to place proprietary game assets inside the Specula engine/fork directory, **(b)** documents target-engine export options, and **(c)** instructs the AI agent on first session to **ask the human creator what project rules they want to establish** (modularity/LOC limits, doc/wiki layout, art & gameplay conventions, commit cadence) and record them in that project's `AGENTS.md`.
- **Exit Gate:** `write_policy_guard`, `authority`, and `project_isolation` unit/integration tests prove attempts to write user assets inside the engine root are cleanly refused with actionable structured errors while external projects and `--engine-dev` fixtures work seamlessly.

#### Wave 16 — Astra's Blind 2-Role Handoff Experiment (2D, Raised 2.5D & 3D) + Final `0.7` Full `examen gate --all`
- **Assigned Fleet:**
  - *Round 1 & Round 2 Role-Swapped Execution:* Builder (`Gemini Helium (High)`) -> Cold Inspector/Repairer (`Gemini Neon (Medium)`, zero shared chat history, using `L0 -> L1 -> sight_why -> L2` + `write_policy`) -> Independent Cold Visual & Numeric Reviewer (`Gemini Neon (High)`).
  - *Final Sign-Off & Report:* **Gemini Carbon (High) PM**.
- **Tasks:**
  1. **Blind Multi-Role Handoff Proof (2 Rounds with Swapped Roles, External Disposable Project):**
     - Plant reversible defects across **2D** (misaligned sprite/shape2d pivot), **raised 2.5D** (extruded terrace/platform height & off-mesh link mismatch), and **3D in motion** (socketed prop grip/attachment clipping only mid-animation + audio/physics anomaly), alongside an **untouched healthy control** and an **intentional non-standard artistic style choice**.
     - Cold Inspector/Repairer diagnoses via `L0/L1` numbers/ASCII + `sight_why` first (requesting `L2` small ROI captures only where needed), repairs strictly via `write_policy`, and replays.
     - Record full telemetry in `docs/design/SPECULA_0_7_EXIT.md` (verified clean against `private_paths`, `docs_links`, and `line_endings`): defects caught/missed, false alarms (`0` edits to intentional style control), tool calls, response bytes, wall-clock vs. render cost, frame/trace IDs, and before/after `world_hash`.
  2. **Final `0.7` Hardware & Release Sign-Off:**
     - Re-render and cold-audit all 13 `--release` `ancient_spearman_showcase` sheets + diverse human/creature/organ-operator sheets + Penner SSS & modal acoustics proofs.
     - Execute exported `.spak` + strings-only delta patch + save/reload live drill.
     - Run **`cargo run -p specula-examen -- gate --all`** on RTX 4090 Vulkan hardware to **`0` failures, `0` warnings, `0` flakes, `0` Vulkan validation errors**, confirm `0` lingering background processes, and present the concise `0.7` completion report.

---

## 5. Adversarial Plan Review Ledger

### Round 1 — Hot Carbon Adversarial Review (`Gemini Carbon (High)`, 17 Findings Resolved)
- **P0-1 (`Wave 3` `QBS + CoR` Math & Scale/Reflection Parity):** Replaced conflated "DQS + CoR" wording with Le & Hodgins (2016) `QBS + CoR` using CPU per-bone polar decomposition $M_k = [R_k S_k \mid \mathbf{t}_k]$ + lead-bone hemisphere alignment + $\mathbf{p}_i^* = \mathbf{v}_i^{\text{rest}}$ 1-bone fallback so `bend.rs` `2×` scale (`volume == 8.0`), negative reflection ($\det < 0$), and `breathe_scale` pass bit-identically.
- **P0-2 (`Waves 2–3` Vulkan Binding-1 Locations `3,4,7,8,9`, `VkFormat` 91/95, `128 B/bone` UBO & Stage-4a Facial Weight Remap):** Avoided `SurfaceVertex` (`in_uv`, `in_tangent`) collision at locations `5, 6`; preserved 28-byte Binding-0 `morph_eval.spesh` SSBO; co-updated `custom.rs:94`; and moved `remap_facial_skin_to_head` into Stage 4a before `CoR` precomputation so CPU and GPU share identical 8-slot weights.
- **P0-3 (`Wave 0` `C2` `StageCache` `TallyReplay` Serialization & Windows Content-Addressed Race Safety):** Bumped `STAGE_BLOB_MAGIC` in `stage_cache_codec.rs` to serialize `TallyReplay` (`cold.extras == warm.extras`, preserving `MAX_BUILD_WORK`), wired `SPECULA_STAGE_CACHE_DIR` in `specula-model`, and short-circuited `save_blob` when `target_path.is_file()` already exists on Windows.
- **P0-4 (`Wave 4` `InteractActor` Landmark-Carried Surface Stations & Strict Curl Cascade):** Emitted measured volar pad & palmar seat stations into `ModelExtras::landmarks` so meshless `InteractActor` callers get exact surface stations with zero test edits (plus analytical fallback for `make_eye_and_hand_rig` and strict `pnk > rng > mid > idx` inequality).
- **P0-5 (`Waves 3 & 5` `!hero_oral` `close_oral_cap` Root Cause & Localized Box-Constrained Skin Diffusion):** Fixed `oral_cavity.rs:314–345` `100% head` cap behind `100% jaw` `m_cav`, and replaced unconstrained global $\Delta_S^2 w_j = 0$ with local (1k–6k vert) box-constrained ($0 \le w_j \le 1$) Partition-of-Unity screened-Poisson diffusion with hard Dirichlet $w_{\text{jaw}} = 0$ at `hyoid_y` (`caput.rs:2955`).
- **P0-6 (`Wave 6` Stage-5 FACS `MorphDelta` Transfer to `SurfaceAnchor` Beard Ribbons):** Added barycentric Stage-4a FACS `MorphDelta` transfer into `BlendshapeLibrary` for facial `pilus` parts so beard/mustache cards deform 1:1 with `shout`, `surprise`, `viseme_aa`, and `viseme_oo` on CPU and `morph_eval.spesh`.
- **P0-7 (`Wave 0` `private_paths.rs` Clean Tracked Design Docs):** Scrubbed machine-local drive paths, home paths, unhyphenated `App-Data` tokens, and raw UUIDs from tracked `.md` files.
- **P1-1 (`Wave 13` Two-Phase `< 16 ms` Stencil Sculpt + `150 ms` Debounced Off-Thread Settle):** Separated active `60 Hz` cage-to-VBO stencil streaming (`< 16 ms`) from debounced `Engine::offload` Stage 4a/5/6 settle (`xor_hash == 0`).
- **P1-2 (`Wave 12` `mr_slot.a` + `EXT_BAKED_CURVATURE = 128u` Flag + Energy-Normalized Penner Wrap):** Gated baked $\kappa$ in `mr_slot.a` with `DrawRecord.ext.w` bit 7 (`128u`), preserved `!TEXTURED` fallback, forced `mr.a = 255` on glTF export, and energy-normalized 3-channel RGB scatter widths.
- **P1-3 (`Wave 7` `fair_subdivided_hero_pinna` `mu_x = 0.72` Concha Shrinkage):** Restored volume-preserving Taubin `mu_x >= 1.05` / pinned concha floor alongside `pinna.rs:135`.
- **P1-4 (`Wave 15` Scoped Project Isolation & Preserved `CONSOLE` Subsystem):** Scoped engine-root refusal to user-project create/open (exempting `--engine-dev`, `target/*`, `games/*`, `--script`, `run_game`) and kept `specula.exe` as `CONSOLE` (`CUI`).
- **P1-5 (`Wave 14` Co-Migrated 5 Static Guards & Shared `code_only` Lexer):** Required co-migrating `write_policy_guard`, `disk_guard`, `engine_thread_guard`, `print_guard`, and `authority_guard` with sum-of-allowances `<=` baseline.
- **P1-6 (`Wave 11` `SIMULATION` `clippy.toml` & Subdiv-Scaled Organ Triangle Budgets):** Enforced `dmath` + `BTreeMap` + `clippy -D warnings` inner loops and inverse-`subdiv` organ cage density under `MAX_PART_TRIANGLES = 81,920`.
- **P2-1..P2-4 (`Wave 5` `build_teeth` gingival skirt + lip coaptation; `Wave 6` `dyn_w = 0.0` upper loincloth LBS sash band; `Wave 7` pre-AU9 analytic parabolic nasal bridge dome; `Wave 3` strictly right-handed glTF 2.0 `.glb` profiles preventing Unreal/Unity double-flip):** All folded into Waves 3, 5, 6, and 7.

### Round 2 — Cold Carbon Adversarial Review (`Gemini Carbon (High)`, 16 Findings Resolved)
- **P0-1 (`Wave 0` `disk_guard.rs` Zero-FS Rule in `specula-model` & Existing `BookStageDiskStore`):** Caught that `disk_guard.rs:344-348` bans all `std::fs` inside `crates/specula-model/src/` while `BookStageDiskStore` already exists in `crates/specula/src/stage_disk_cache.rs`. Amended Wave 0 to bump `DISK_FORMAT_VERSION` (`1 -> 2`) in `stage_cache/disk_blob.rs:10`, serialize `TallyReplay` in `stage_cache_codec.rs`, harden `BookStageDiskStore::save_blob`, and place the integration-test disk store helper strictly inside `tests/`.
- **P0-2 (`Wave 2` Preserving Full 41-Bone `MeshData` Weights & Folding Runtime Palette Instead):** Caught that folding soft facial bones inside `MeshData` breaks `forma::tests:109`, `homo_head.rs:289`, and `LOD1..LOD3` skeletal expressions. Amended Wave 2 to retain all 41 facial weights in `MeshData`, precompute `CoR` over folded `(head, jaw, tongue, eye, eyelid)` classes, fold the runtime joint palette via `fold_soft_facial_joint_matrices` when `LOD0` morphs are active, and delete `remap_facial_skin_to_head` from `facial_deform.rs`.
- **P0-3 (`Wave 11` `specula-exemplaria` Crate DAG / Declarative JSON Boundary & Animal-Only Organ Gates):** Caught that `specula-exemplaria` depends only on `specula-core` + `specula-corpus` and emits JSON via `BodyPlanBuilder`. Exposed `MedialGraph` and the 4 Organ Operators via `BodyPlanData` (`planum_data.rs`) + `BodyPlanBuilder` (`write.rs`) and scoped organ articulation gates strictly to animal/creature plans while all 17 plans pass structural/determinism/`SE(3)` suites.
- **P0-4 (`Wave 3` 64-Bit BDA `Bones` Array, `std430` `GpuBone` `128 B` Padding, Normal/Tangent Jacobian $J_i$ & Antipodal `NaN` Guard):** Specified explicit 16-byte-padded `GpuBone` (`bone_units() = 8`), local linear Jacobian $J_i$ for normals/tangents, canonical `(weight DESC, joint_id ASC)` slot-`0` sort with `dot(q_sum, q_sum) > 1e-12` fallback, and all 3 `size_of::<SkinVertex>()` asserts + both skin stream validators.
- **P0-5 (`Wave 15` `launcher_check` Start-Screen Focus, `Cli::Projects` Key Whitelist & `print_guard.rs` Zero-Allowance):** Preserved `<HOME>/Specula Projects` non-blocking Start Screen default (`Enter` stays on `"New project"`), omitted `"projects_root"` when `None` in `ProjectList::to_text()` / `Cli::Projects`, and routed the startup console banner through `trace_event!` (`trace_sink.rs`).
- **P0-6 (`Wave 8` `sight_parity` Per-Draw `idbuffer` Domain):** Matched Vulkan `idbuffer` `draw_index + 1` against CPU `AssetIR` `(entity_id, submesh_idx + 1)` part IDs (with `hair_core_cutoff`) + `sight_probe::unproject_reversed_z` depth rather than incompatible per-triangle `SemanticTag`s.
- **P1-1 (`Wave 4` Post-Stage-4a `hand_envelope` Refresh & `MAX_MODEL_LANDMARKS` `384 -> 512`):** Prevented pre-Stage-4a missing grip morphs and alphabetical `BTreeMap` truncation of `"head.*"` landmarks.
- **P1-2 (`Wave 6` Replacing Stage-4b `pilus_wrap.rs` `DenseGrid` With `SurfaceAnchor`):** Replaced existing Stage-4b `build_attachment_facs_deltas` (`73` Stage-4a shapes) in place rather than appending duplicate `MorphDelta`s (`2×` displacement bug).
- **P1-3 (`Wave 13` `Uploads`-Ring `queue_vertex_subrange` & `MorphSource.base_buffer` Patch):** Added non-blocking GPU vertex sub-range copy + `MorphSource.base_buffer` transfer-to-compute re-dispatch when `EntityFacialGpu` is active.
- **P1-4 (`Waves 10 & 12` `specula-audio` & `specula-scintilla` `specula-core`-Only Crate DAG):** Passed raw mesh slices + `dmath` into `specula-audio/src/modal_acoustics.rs` (keeping `specula-player` `agent`-free) and split analytical particle bounds (`specula-scintilla`) from rendered HDR/silhouette checks (`specula-sight`/`specula`).
- **P1-5 (`Wave 9` Preserving 160+ `specula-sight` Public Rust Re-Exports):** Kept thin `pub use` re-exports in `specula-sight/src/lib.rs` and `passes/mod.rs` so protected tests compile untouched.
- **P1-6 (`Wave 8` `sight_token_bench.rs` Schema Cap & Lazy Worker Provenance):** Nested `mode="why"` under `sight_measure`'s existing `"opts"` (`defs.len() == 9, props <= 14, total_props <= 90`) with lazy `Engine::offload` provenance reconstruction (`0 B` gameplay overhead).
- **P1-7 (`Wave 15` 5 Static Security & `scaffold.rs` Guards):** Registered `workspace_set_root` (`Access::Owner`, `NOT_IN_A_KIT`, `toolscope::BRIEFS`, `scrub_json`), exempted `CARGO_TARGET_DIR`, and routed starter `AGENTS.md` + `.mcp.json` through `scaffold.rs` (`disk::book()`, preserving `root_config_digest`).
- **P2-1..P2-3 (`Wave 12` `export.rs:306, 315` `mr.a` external-vs-`specula_native` round-trip & `shader_abi_tests.rs`; `Wave 0/14/16` `docs_links` + `line_endings` + Cargo-member-only `code_loc_guard.rs` walk; `Wave 3` exact `backend/vulkan/pipelines.rs` paths):** All folded in.
