# Specula Post-M6 Feature Requests, Mathematical Roadmap & Subtraction Audit

Status: **Agent Engineering Proposal (Post-Rebuild Notes)**

This document captures first-principles mathematical upgrades, Sight ("optic nerve + proprioception") expansions, and architectural removals/simplifications proposed from direct AI-agent experience building, measuring, and debugging models inside Specula's zero-dependency Rust workspace.

---

## 1. Core Mathematical & Sight Upgrades (Top 6 High-ROI Requests)

### 1.1 Forward-Mode Analytic Sensitivity Jacobians (`Dual<f64>`) for 1-Shot `sight_fit`
- **Current limitation:** [sight_fit_engine.rs](../../crates/specula/src/sight_fit_engine.rs) and `ParamSweep` estimate parameter sensitivities via finite differences, requiring $N$ downstream mesh rebuilds per gradient step and offering no direct warning when two verification gates oppose one another.
- **Proposed math:** Add a deterministic `Dual<f64> { val: f64, dot: f64 }` forward-mode automatic differentiation number (~200 LOC) to [specula-core](../../crates/specula-core/src/lib.rs) `dmath`.
- **Payoff:**
  - Evaluates exact analytic partial derivatives $J_{i,k} = \partial (\text{SightMetric}_i) / \partial (\text{RecipeParam}_k)$ in a single forward pass.
  - Enables 1-to-2-step damped Gauss-Newton fitting instead of 20+ finite-difference rebuilds.
  - Exposes coupled/conflicting gates automatically whenever $\cos(\nabla g_a, \nabla g_b) < -0.8$.

### 1.2 Intrinsic Harmonic Surface Coordinates Instead of Cartesian `[x, y, z]` Region Boxes
- **Current limitation:** Attachments (facial hair, eyebrows, garments, oral/ocular borders) frequently select or weight vertices using Cartesian coordinate thresholds relative to landmarks (for example `y > stomion_y - 0.004`), which drift across extreme body builds, ages, creature scales, or poses.
- **Proposed math:** Solve sparse cotangent Laplace-Beltrami harmonic charts ($\Delta_S u = 0$, $\Delta_S v = 0$ between anatomical boundary loops) and heat-method geodesic distance fields from orifices (mouth, orbits, ear canals, nail beds) once on the canonical Stage 1/2 topology in [specula-model](../../crates/specula-model/src/lib.rs).
- **Payoff:** Hair, beards, armor, garments, scars, tattoos, and VFX emitters bind to **intrinsic anatomical surface coordinates** `(chart, u, v)` that remain 100% invariant across petite, giant, child, elder, or stylized proportions.

### 1.3 Center-of-Rotation Dual-Quaternion Skinning (DQS + CoR)
- **Current limitation:** Linear Blend Skinning (LBS) suffers from mathematical volume collapse ($\cos(\theta / 2)$ candy-wrapper pinching) under $> 90^\circ$ wrist pronation, deep knee/hip squats, and overhead shoulder arcs, requiring bespoke pose-space corrective blendshapes per joint.
- **Proposed math:** Precompute optimal per-vertex Centers of Rotation (`CoR`, Vaillant-style skinning weight similarity projection, ~250 LOC pure Rust) in [specula-anim](../../crates/specula-anim/src/lib.rs) and evaluate rigid unit dual quaternions + CoR translation in [mesh_vert.spesh](../../crates/specula-gpu/shaders/mesh_vert.spesh).
- **Payoff:** Automatic volume preservation at high-flexion joints across every human and creature rig without authoring dozens of per-archetype PSD morphs.

### 1.4 4D Temporal Sight ("Proprioception" Over Motion Clips)
- **Current limitation:** [specula-sight](../../crates/specula-sight/src/lib.rs) audits static rest or single-frame posed meshes with high precision, whereas major game-feel defects appear *across time* (foot skate, IK knee popping, cloth/hair temporal shimmer, abrupt viseme co-articulation jumps).
- **Proposed math:** Add an `audit_motion_clip` pass emitting a `< 300`-token temporal scorecard over an $M$-frame trajectory:
  - Stance-phase foot contact slip speed ($\|\dot{p}_{\text{contact}}\|$ in $\text{mm/s}$ during grounded intervals).
  - Joint angular jerk spikes ($\|d^3 \theta / dt^3\|$).
  - XPBD secondary-motion kinetic energy monotonicity / resting jitter floor.
  - Frame-to-frame screen-space normal and silhouette flicker rate.

### 1.5 Universal Composable Organ Operators Across All 17 Creature Plans
- **Current limitation:** Humans (`specula-model::homo`) and `quadruped` ([quadruped_sockets.rs](../../crates/specula-exemplaria/src/plans/quadruped_sockets.rs)) feature true socketed dentition, spherical eyelids, and contact digits, while the remaining 16 plans in [specula-exemplaria](../../crates/specula-exemplaria/src/lib.rs) still rely on simpler continuous envelope extrusions.
- **Proposed math:** Extract four reusable `< 350`-LOC anatomical organ operators parameterized by local SE(3) attachment frames:
  1. **Socketed Hinged Jaw & Gum-Seated Dentition Arch**
  2. **Spherical Eyeball + Isometric Spherical Shutter Eyelids**
  3. **Articulated Digit / Claw / Talon / Hoof Pad + Closed-Loop Contact IK**
  4. **Overlapping Shingled Pelt / Feather / Scale Curtain**

### 1.6 Multi-Modal "Ears & Touch" Scorecards + Hard `examen` Structural Gates
- **Audio ("Ears"):** `< 400`-token deterministic scorecard for procedural SFX (integrated LUFS, crest factor, DC offset, phase/click discontinuity count, low-mid mud ratio, harshness band energy).
- **Physics ("Touch"):** Resting penetration depth, restitution energy drift, constraint solver residual jitter, and center-of-mass support polygon margin.
- **VFX:** Alpha overdraw multiplier, HDR luminance clipping fraction, and foreground-vs-background silhouette readability.
- **Hard CI invariants in [tools/examen](../../tools/examen/src/main.rs):**
  - Enforce `<= 500` code-only LOC on every new module so empirical patch-stacks cannot accumulate.
  - Enforce randomized SE(3) rotation + uniform scale invariance property tests on every Sight pass.

---

## 2. Additional High-Leverage Mathematics to Add Next

### 2.1 Bounded Biharmonic / Heat-Diffusion Bone Skinning ($\Delta_S^2 w_j = 0$)
- **Why:** Hand-authored `smoothstep` bone-weight bands leak across anatomical cavities (for example jaw weights bleeding onto the throat wall, or thumb weights bleeding onto the palm).
- **Math:** Solve sparse positive-definite cotangent biharmonic diffusion with Dirichlet bone handles and topological cavity barriers once at Stage 2. Produces smooth $C^1$, non-negative, partition-of-unity weights ($\sum_j w_j = 1$) for arbitrary human and creature skeletons with zero manual distance thresholds.

### 2.2 Medial-Axis Convolution Skeletons Bridging `specula-sdf` and `specula-model`
- **Why:** Explicit cross-section lofting (`specula-model`) and implicit distance fields (`specula-sdf`) currently operate as separate pipelines.
- **Math:** Represent creature/prop trunks and limbs via **Medial-Axis Skeletal Graphs** (swept spheres/cones with $C^2$ convolution blending). A single medial graph simultaneously yields: (1) an exact analytical SDF bound, (2) a clean quad-dominant retopologized surface mesh, and (3) the canonical animation rig hierarchy.

### 2.3 Curvature-Driven Pre-Integrated Subsurface Scattering (Penner Skin LUT)
- **Why:** Standard Lambert/PBR diffuse shading makes thin or high-curvature organic features (earlobes, nostrils, lips, knuckles) look chalky or blown out under harsh key/rim lights.
- **Math:** Bake local mean surface curvature $\kappa = \|\nabla_S \mathbf{n}\|$ (in $\text{mm}^{-1}$) into a single channel during parallel `atlas_bake`, and evaluate an analytical dipole diffusion wrap parameterized by $\kappa \cdot (\mathbf{n} \cdot \mathbf{l})$ in `mesh_frag.spesh` (~35 lines of shader math, zero extra render passes).

### 2.4 Geometry-Driven Modal Acoustics (`AssetIR` Mesh -> Eigenfrequency SFX)
- **Why:** Specula already knows every generated weapon, prop, or structure's exact 3D volume, wall thickness, and material density/Young's modulus (`steel`, `oak`, `bone`, `stone`).
- **Math:** Estimate the lowest 8–16 Euler-Bernoulli / Kirchhoff-Love modal frequencies $\omega_k$ and internal damping ratios $\zeta_k$ directly from `AssetIR` inertia tensors and material constants so collision SFX automatically ring, clank, or thud according to true object geometry.

### 2.5 Fine-Grained Stage-DAG Dirty Bitmasks for `< 16 ms` Live Interactive Sculpting
- **Why:** Disk/memory `StageCache` accelerates full stage skips, while fine-grained slider edits in an interactive Studio UI benefit from sub-stage delta updates.
- **Math:** Track a deterministic `u64` parameter-group dirty mask (`Craniofacial`, `BodyProportion`, `Pilus`, `Vestis`, `Albedo`, `FACS`) so tweaking brow ridge projection or hair curl updates only the affected 2,000 vertices in `< 16 ms` (`60 Hz`).

---

## 3. Subtraction Audit — What Should Be Removed or Consolidated

1. **Eliminate Dual 4-Bone + 8-Bone Skinning Storage (`joints`/`weights` vs. `weights8`):**
   - Carrying a primary 4-influence `[u8; 4]` array alongside an optional `weights8` sidecar creates silent parity hazards whenever a pass updates one and forgets the other.
   - **Remove:** Collapse onto a single canonical 8-influence `SkinInfluence8` representation across `MeshData`, `AssetIR`, CPU deformers, and GPU skinning buffers.

2. **Delete Duplicated Vector / Matrix / Triangle-Distance Helpers Across Crates:**
   - Small `add3`, `sub3`, `cross3`, `unit3`, `smoothstep`, `Affine3`, and `closest_pt_tri` helpers are currently re-written independently across `specula-model`, `specula-sight`, `specula-anim`, and `specula-exemplaria`.
   - **Remove:** Promote one canonical deterministic `f32`/`f64` geometry kernel (`Vec3`, `Mat3`, `Isometry3`, `Aabb`, `StaticBvh`) into `specula-core` and delete ~1,500 LOC of duplicated local helpers.

3. **Decompose Remaining Legacy Giant Files (`facs_morphs.rs` ~7.2k LOC, `pilus.rs` ~7.1k LOC, `sdf.rs`, `models.rs`):**
   - New Wave 0–6 modules follow `<= 500` code-only LOC, while a few pre-existing files still bundle orchestration, geometry kernels, and 2,000+ LOC of inline integration tests in one compilation unit.
   - **Remove/Split:** Move inline heavy multi-character tests to `tests/` and split legacy monoliths into `< 500`-LOC single-purpose modules to cut incremental `specula-model` compile times from ~27s down to `< 8s`.

4. **Replace String-Substring Semantic Matching with Typed `AnatomicalTag` IDs:**
   - Several legacy passes infer anatomy via substring heuristics (`material.contains("teeth")`, `name.contains("eye")`, or string prefixes `"loop::..."` / `"part::..."`). A user-authored material named `"ivory_fang"` or `"obsidian_iris"` can silently bypass string matching.
   - **Remove:** Replace string-contains classification with a compact `#[repr(u16)] enum SemanticTag` stored directly on `SubmeshIR` and `ProvenanceEntry`.

5. **Consolidate Version-Numbered Sight Modules (`v3`, `v4`, `v6`, `v7` Naming Sprawl):**
   - Sight carries historical version suffixes (`craft_v3_*`, `v4_cross_domain`, `mouth_optical_v7`).
   - **Remove:** Consolidate onto one canonical invariant-named module per physical domain (`passes::oral`, `passes::silhouette`, `passes::isophote`, `passes::elasticity`, `passes::contact`, `passes::temporal`), retiring superseded wrappers so `sight_help` and MCP schemas stay compact and unambiguous for agents.

---

## 4. Product, Open-Source Isolation & Launch UX Alignment (Post-M6)

1. **Open-Source Realistic Base First + Strict User-Project Isolation Guardrail:**
   - **Base-first philosophy:** Specula is open-source; the core engine focuses strictly on **anatomically and physically accurate realistic base models** so the maintainer or community users can cleanly mutate them into arbitrary art styles downstream.
   - **Mandatory Engine-vs-Project Directory Guard (`WRITE_POLICY` / Startup Check):** Specula must actively warn and block users/agents from placing proprietary game project assets inside the Specula engine installation/source tree (`specula` install root vs. external user project workspace). Engine startup, `specula init`, MCP session creation, and the UI should enforce an explicit external project directory and display a clear reminder so proprietary user assets can never accidentally mix into Specula's open-source engine libraries or git working tree.

2. **Agent-Native Launch UX (Two-Track Terminal + Live Viewport):**
   - Specula is explicitly an **agent-operated product**, with manual UI editing kept optional for exploration rather than the primary authoring path:
     - **Non-Technical Users:** Double-click `specula.exe` -> opens the live viewport alongside an attached/guided terminal banner with plain-English onboarding (*"Connect your AI agent — Agy, Claude, Grok, etc. — to this Specula session to build your world and assets"*), plain-English intent sliders/explanations, and live visual feedback as the agent builds and Sight verifies in real time.
     - **Technical Users:** Launch directly from any terminal or MCP client and instruct their coding agent to drive Specula headlessly or interactively.
     - **Manual UI Exploration:** Available for browsing features, inspecting Sight overlays, or making manual tweaks without gating the core agent-driven workflow.
