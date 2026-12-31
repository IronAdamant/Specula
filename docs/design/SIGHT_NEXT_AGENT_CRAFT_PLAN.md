# Sight Next & Agent-First 3D Craft Architecture — Hardened Master Plan (v2)

**Status:** Adversarially reviewed & hardened design plan (**NOT YET EXECUTED** — awaiting owner review & phase selection).  
**Date:** 2026-12-28 (following Sight v7 + Option B milestone `5c78e9b9` / gallery `781e03b1`).  
**Companion Plan:** [MODEL_ANATOMY_OVERHAUL_PLAN.md](MODEL_ANATOMY_OVERHAUL_PLAN.md) (8-domain anatomical overhaul of the human model, interlocked 1:1 with Sight Next's anti-Goodhart gates below).  
**Primary Goal:** Make Specula’s eyesight, procedural modeling stack, and MCP inspection loop dramatically **cheaper (fewer schema, JSON, and vision tokens + fewer wall-clock seconds)**, **impossible to Goodhart into smooth mannequins**, and **genuinely reliable at driving good-looking models** — while strictly preserving Specula’s hard invariants (zero third-party crates, `#![forbid(unsafe_code)]`, `dmath`/`BTreeMap` determinism, `<= 500` code LOC per new file, Windows 4.7 GB page-file safety, iGPU-first performance).

---

## 0. Adversarial Review Ledger (Caught & Fixed Before Writing Code)

An adversarial code-level audit of v1 (`SIGHT_NEXT_AGENT_CRAFT_PLAN.md` draft 1) against `crates/specula-sight/`, `crates/specula/src/sight_*.rs`, `crates/specula-model/src/{recipe.rs,homo/opt_sweep.rs,homo/forma.rs,homo/forma/caelatura/*,homo/pes.rs}`, `tools/examen/src/leverage.rs`, and gallery renders `01`–`11` uncovered **4 P0 blockers, 3 P1 traps, and 5 P2 over-engineering items**. Every single one has been resolved in this v2 specification:

| ID | Severity | Flaw Caught in Draft v1 | Resolution in v2 (This Document) |
|---|---|---|---|
| **AR-1** | **P0** | **Sight v7 actively Goodharted the model:** Sight v7 passed 22/22 green on all 8 owner-spotted visual defects — and its one-sided smoothness ceilings (`zebra_isophote <= 16°`, `lit_shelf <= 0.22`) *directly caused* the muscular body regression (`muscle.rs` cut 60–92% + `+22.3 mm` barrel sternum fill) and erased eyelid folds (`d3_eye_zebra`). Draft v1 wired `model_fit` (`opt_sweep`) to those same one-sided gates, which would automate balloonification! | **Replaced Workstream 5** with **8 Two-Sided Anti-Goodhart Form & Craft Gates** (intentional-crease exemptions + muscular relief floors, forehead/cranial `zebra` + thirds, eyelid supratarsal concavity + 3D cornea dome, 3D intra-oral depth + tongue/palate shading, ear morphology + lobule hang + concha depth, hand cross-section ovalness + knuckle modulation, foot anatomy + arch + toe cascade, volumetric hair silhouette/curve + two-sided `specular_craft`). |
| **AR-2** | **P0** | **`stage_cache.rs` contradicted the real `recipe.rs` DAG, broke `MAX_BUILD_WORK` / `Model::hash` determinism, and risked Windows OOM:** In `recipe.rs:1717-1769, 2081-2087`, `build_facs_morphs_and_library_for_model` runs *after* `assemble_counted` indexing into merged `lods[0]`, giving naive Stage 4 caching **0% hit rate** on hair/beard/garment edits! Skipping stages without replaying `Tally` broke determinism & work limits; unbounded 6-stage LRU with 1024px atlases risked exceeding Windows' 4.7 GB page file. | Refactor FACS into **Stage 4a (body-local cached rest deltas)** + **Stage 4b (fast post-assembly vertex-offset + `pilus_wrap` transfer)**; key on **full transitive inputs** (`Style`, `dna`, `library`, `seed`, `vars`, `coarse`, `edits`, `tally.caps`); replay exact `Tally` work/notes/stats for **bit-identical** cold vs warm builds; enforce strict **`<= 128 MB` byte-budgeted LRU** without double-buffering `Engine::library` textures. |
| **AR-3** | **P0** | **`model_fit` (`opt_sweep`) was non-deterministic and mathematically starved:** A 30 s wall-clock cutoff broke Specula determinism; 8D Nelder-Mead in `max_evals = 80` left only 28 post-simplex evals; discrete integer gates (`leak_px`, `normal_flips`) gave zero-gradient plateaus; `ParamSpec.name` / `ConstraintGate.name` were `&'static str` (incompatible with dynamic recipe paths). | **Delete wall-clock cutoff** (strict deterministic `max_evals` + `max_work_units` only); cap at **`<= 4` continuous smooth knobs** per solve; require **two-sided form-preservation gates + L2 artist regularization (`secondary_cost`)**; smooth discrete counts into continuous signed distances (`rim_gap_mm`); change `opt_sweep.rs` names to `Cow<'static, str>`. |
| **AR-4** | **P0** | **Hidden token traps could *increase* net token burn:** The 9 Sight lab tools *already* have **170+ flat properties** (`sight_measure` = 51, `sight_stream` = 42 + 20 presets = **1,500–2,500 schema tokens re-paid EVERY turn**); inline `Content::Image` base64 PNGs (`765–1,600+` tokens/call) weren't suppressed in `triage`/`compact`; `768×768` `diff_card` crossed the 512px 4-tile VLM cliff; 14-field `SightHotspot` blew its `< 1.5 KB` cap and hallucinated `suggested_knob`. | Default **`include_image: false`** in `triage`/`compact` (always write PNG to disk -> **70–85% real vision-token cut**); break flat God-Tool schemas via nested `opts` + lean **`kit:inspect_asset` (`<= 6` tools)** in `toolkits.rs`; slim `SightHotspot` to **`<= 180 B`** (cut prose `delta_meaning` & speculative `suggested_knob`); **cut `768×768` `diff_card`** and upgrade existing `sight_stream action="diff"` to a **single-tile `512×512` 2×2** card (`tile_size: 256`, `only_changed_metrics: true`). |
| **AR-5** | **P1** | **Naive SO(3) test matrix broke on anisotropic passes AND hit 3 real invariance bugs in `specula-sight`:** `lit_shelf`, `contact_graph`, `zebra_isophote`, `hairline_veil`, and `camera_framing` are gravity/light-covariant, not strictly SO(3)-invariant; `123.4 m` translation hits the `f32` ULP cliff vs `0.01 mm` grid welding; 3 real bugs exist in `seam_cone_geom.rs` (world AABB), quantized grid welding (`0.01 mm` cells), and hardcoded world L/R splits. | Fix all **3 real invariance bugs** first (`seam_cone_geom.rs` OBB, topology-ID / `f64` distance clustering, frame-relative L/R split & orbit basis), then stratify `sight_invariance.rs` into **Tier A (Strict SE(3) + Scale, `±10 m`)** and **Tier B (Scene-Covariant: co-rotate lights, cameras & ground)**. |
| **AR-6** | **P1** | **4 of 5 draft aesthetic sensors were brittle false-positive factories:** `silhouette_craft` (70/20/10 rejects straight props/pines), `value_notan` (conflates lighting/dark armor with sculpt quality), `material_craft` (rejects monochrome marble/steel), 2D `form_harmony` (foreshortening breaks $r(\theta)$ and misses 3D lip roll). Also CPU-only `SightScorecard` had GPU-AOV blind spots. | **Cut** those 4 brittle heuristics; keep & harden **`specular_craft.rs` as two-sided** (vetoes grazing plastic flare AND dead Play-Doh hair/skin) alongside the 7 structural/optical anti-Goodhart gates; add an optional Tier-2 lightweight single-zone GPU verification hook alongside CPU `SightScorecard`. |
| **AR-7** | **P2** | **Over-engineering & misattributed benchmark:** `lenses.rs` façade added indirection without removing 20 presets; `semantic_registry.rs` duplicated `semantic_optical.rs`; Phase 5 universal ops/6-family kits were premature before fixing the human proof; `examen leverage` measures game builds, not MCP asset-craft tokens. | **Cut `lenses.rs`** (use a 1-page decision table + lean `kit:inspect_asset` + deprecate redundant presets); **merge semantic masks directly into `semantic_optical.rs`** (~80 LOC); **defer** multi-family universal ops/starter kits until human hero proof passes; add a dedicated **3-task cold MCP asset-craft token benchmark** measuring schema + text + vision tokens + turns + wall-clock seconds. |

---

## 1. Diagnosis: Why Agents Burn Tokens AND Why Sight v7 Missed 8 Glaring Visual Defects

Post-mortem across Sight v7 (`5c78e9b9`, 7,054 tests) and owner visual review of `docs/gallery/2026-12-28-sight-v7-universal-eyesight-option-b-and-craft/` reveals **five distinct failure modes** (separating **MCP asset-authoring token waste** from **engine-level sensor blind spots**):

| # | Failure Mode | Verified Code / Gallery Evidence | Impact |
|---|---|---|---|
| **F1** | **One-sided smoothness gates actively Goodharted anatomy** | `zebra_isophote` (`<= 16°`) + `lit_shelf` (`<= 0.22`) imposed smoothness ceilings with **zero anatomical relief floor** and **zero intentional-crease mask**. Result: Wave 3/4 slashed `muscle.rs` 60–92%, inflated a `+22.3 mm` central sternum barrel dome, filled the spinal furrow `+6.4 mm`, flattened the ear into a bean, and erased the supratarsal eyelid fold (`d3_eye_zebra` penalized a real crease!). | **Severe visual regression** hidden behind `22/22 PASS`. |
| **F2** | **8 structural & optical blind spots** | `zebra_curvature` never checks `face.forehead` (missed Cage 1 boundary ridge at `fairness_cage.rs:285-289`); `d3_corneal_catchlight` passed on **1 single pixel**; `d6/d7` passed a flat 2D black mouth void; `d1_ear` had zero lobule/aspect/concha check; `d4_hand` passed a hexagonal finger prism; **ZERO foot audits** exist across all 22 v7 sub-audits (`homo/pes.rs:35-44` still stand-ins); `d8_hair_planks` had `min_cross_section_curve_deg: None` and excluded `__pilus_mass_`, while `audit_multi_angle_silhouette_3d` excluded `__pilus_cards_`. | All 8 owner critiques shipped **100% green**. |
| **F3** | **Schema + Vision-Image Token Tax** | 9 Sight lab tools carry **~170+ flat JSON schema properties** (`sight_measure` = 51, `sight_stream` = 42 + 20 presets = **1,500–2,500 tokens re-sent on EVERY LLM turn**), are omitted from `kit:make_asset`, and emit inline base64 `Content::Image` PNGs (`765–1,600+` tokens/call) even when `passed == true`. | **60–80% of MCP inspection token burn.** |
| **F4** | **Diagnostic poverty & frame/space bugs** | `seam_cone` reports aggregate `cone_leak(7px)`, `border_depth_step(2.53mm)`, `normal_flips(2)` without 3D coords, signed direction, or vertex IDs; `seam_cone_geom.rs:134-142` uses world AABB (rotational inflation up to $\sqrt{3}\times$); `0.01 mm` grid welding splits UV seams under shift/rotation; `sight_fairness_engine.rs:226` splits L/R on world `p[0] > mid_x`. | Wasted debug turns & sign/axis false alarms. |
| **F5** | **Monolithic rebuilds (zero stage caching)** | `recipe.rs` rebuilds base body + 73 FACS morphs + atlases from scratch on every hair/beard/garment/material tweak because FACS runs post-assembly into merged `lods[0]` vertex indices (`recipe.rs:2082`). | 45–60 s per tweak instead of `< 2 s`. |

### Measurable North-Star Targets
1. **Honest MCP Token Economy:** **>= 65% reduction in total MCP tokens** (measured separately across **schema tokens**, **text/JSON tokens**, and **vision/image tokens**) on a fixed 3-task cold asset-craft benchmark (Human Hero, Creature, Hard-Surface Prop).
2. **Zero Active Goodharting:** Every anatomical/optical domain governed by **two-sided bounds** (smoothness ceiling *paired with* relief/depth/morphology floor + intentional-crease masks). All 8 current gallery defects (`781e03b1`) MUST **fail hard** as negative controls before any model fix begins!
3. **Zero Temp Debug Prints:** Compact responses (`<= 1.2 KB`, `include_image: false` default) localize **>= 95%** of geometric failures to exact 3D coordinates, signed deltas, and vertex/edge/loop IDs on turn 1.
4. **Bit-Identical Incremental Cache:** Hair/beard/garment/material tweaks rebuild in **`< 2 s`** with **`<= 128 MB` total cache RAM** and **100% bit-identical `Model::hash` & `Tally` accounting** cold vs warm.
5. **Deterministic Bounded Solving:** `model_fit` converges on `<= 4` smooth coupled parameters in `< 10 s` on CPU with **zero wall-clock nondeterminism** and **zero Goodhart collapse**.

---

## 2. Workstream 1 — Token-First Tool Surgery, 3D Localization & Frame/Invariance Hardening

**Objective:** Slash per-turn schema + image token burn immediately, eliminate diagnostic blindness, and fix all 3 real invariance bugs in `specula-sight`.

### 2.1 Token-First MCP Schema & Payload Surgery (`crates/specula/src/{toolkits.rs,sight_lab_tools.rs,sight_lab_engine.rs}`)
1. **Default `include_image: false` in `"triage"` and `"compact"` modes (70–85% vision-token cut):**
   - Add `response_mode: "triage" | "compact" | "full"` (default `"compact"`) and `include_image: bool` (defaults to `false` for `"triage"`/`"compact"`, `true` for `"full"`) across `sight_aov`, `sight_seam_cone`, `sight_contour`, `sight_lod_diff`, `sight_measure`, and `sight_stream`.
   - Every raster pass **always** saves its PNG deterministically to disk and returns `"image_path": "..."` in JSON, but **omits inline `Content::Image` base64 payloads** unless the agent explicitly asks (`include_image: true` or `response_mode: "full"`). Agents inspect numbers for ~150 tokens instead of burning 1,200+ vision tokens on every passing or routine check!
2. **Break the 51-Property God-Tool Schema Tax:**
   - Do **NOT** keep piling flat top-level keys onto `sight_measure` (51 props) and `sight_stream` (42 props + 20 presets).
   - Add a dedicated lean toolkit **`kit:inspect_asset` (`<= 6` tools)** in `crates/specula/src/toolkits.rs` and include the 2 leanest inspection entrypoints directly in `kit:make_asset` (eliminating `tools_catalog`/`tools_activate` round-trips).
   - Move mode-specific optional flags inside a single structured `"opts": { ... }` object (keeping top-level properties `<= 12` per tool while remaining backward-compatible via legacy alias parsing in `sight_lab_engine.rs`), and deprecate redundant overlapping presets (`stripe_audit`, `silhouette_smoothness`) rather than wrapping them in a new façade.
   - Replace the proposed `lenses.rs` façade with a **1-page decision table** embedded in `orient` / toolkit docs mapping `(symptom -> exact CPU vs GPU tool + preset)`.
3. **Single-Tile `512×512` Visual Diff Strip (Upgrading Existing `sight_stream action="diff"`):**
   - **Cut redundant `sight_diff_card` at `768×768`** (which hits the 4-tile VLM cliff!).
   - Upgrade existing `sight_stream action="diff"` (`sight_diff_engine.rs`) with:
     - `layout: "grid_2x2"` + `tile_size: 256` -> single **`512×512` PNG = exactly 1 VLM tile** (Top-Left: Before PBR; Top-Right: After PBR; Bottom-Left: Hotspot + Diff Overlay; Bottom-Right: Zebra or Specular/ORM AOV),
     - `only_changed_metrics: true` (`< 800 B` JSON table of changed gates only),
     - `include_image: false` default (agent loads the single 512×512 tile on demand, or requests a tight landmark-framed `512×512` single-view zoom for micro eyelid/teeth inspection!).

### 2.2 Lean `SightHotspot` (`<= 180 bytes` each; `crates/specula-sight/src/diagnostic.rs`, `<= 280` LOC)
Drop verbose prose (`delta_meaning`) and hallucination-prone `suggested_knob`; use crisp compact keys so `triage` fits **`< 350 B`** (top 1 hotspot) and `compact` fits **`< 1.2 KB`** (top 3 hotspots):
```rust
pub struct SightHotspot {
    pub gate: String,                    // e.g. "cone_leak", "seam_step", "normal_flip", "relief_low"
    pub delta: f32,                      // signed violation: positive = exceeds max / protrudes B over A
    pub unit: &'static str,              // "mm" | "deg" | "px" | "pct" | "ratio"
    pub pos: [f32; 3],                   // exact 3D world locus (rounded 1e-4 m in JSON)
    pub px: Option<[u32; 2]>,            // tile pixel if rasterized
    pub view: Option<String>,            // e.g. "Y-15_P0"
    pub part: String,                    // submesh / part name
    pub loop_tag: Option<String>,        // provenance loop e.g. "face.eyelid_lower"
    pub verts: Vec<u32>,                 // up to 3 vertex IDs (edge endpoints or tri verts)
}
```
Every response envelope carries `"space": "rest" | "posed" | "world"` (and `"sel_space"` when filter != eval space).

### 2.3 Per-Pass Localization Upgrades & Landmark Framing
- **`seam_cone.rs` / `seam_cone_geom.rs`:**
  - Emit compact `basis: { n, t, b, yaw_pos, pitch_pos }` unit vectors so no agent ever flips `-15°` medial vs lateral.
  - Populate top `K` `SightHotspot`s for: (a) **leaks** (worst pixel + 3D hit + nearest `occluder_a`/`occluder_b` vert IDs + 3D gap), (b) **signed border depth steps** (`depth_a - depth_b` mm, explicitly separated into `seam_band_step_mm` inside `zone_box`/seam loops vs background `tile_step_mm`), (c) **normal flips** (exact welded `(u, v)` verts + `dot(n0, n1)` + midpoint), and (d) **worst 3 rim stations**.
- **`craft_v3_*.rs`, `spec_check*.rs`, `hand_proportions.rs`, `mouth_optical_v7.rs`, `contact_graph.rs`, `elastic_audit.rs`:** Populate `SightHotspot` directly (cap `K = 1` in `triage`, `K = 3` in `compact`, `K = 16` in `full`).
- **`camera_framing.rs` (`frame_landmark_camera`):** Frame any perspective/ortho camera tightly from named landmarks, `tri_loop`, or bone chain with `(azimuth_deg, elevation_deg, fill_fraction, min_px_per_mm)`, using a gimbal-safe local basis (fallback `up` when view approaches ±Y). Expose `camera_focus` inside `opts` and migrate brittle hardcoded test cameras (`sight_v5_autonomous_proof`'s rest-wrist `y=0.96`).

### 2.4 Fix 3 Real Invariance Bugs First, Then Add Stratified `sight_invariance.rs` (`<= 420` LOC)
**Mandatory bug fixes BEFORE writing the test suite:**
1. **OBB extents in `seam_cone_geom.rs:134-142`:** Replace world-space AABB (`lo = vmin, hi = vmax`) with **OBB extents projected onto `(tangent, bitangent, normal)`** so oblique rotations never inflate camera distance or `leak_px` by up to $\sqrt{3}\times$.
2. **Replace `0.01 mm` quantized grid welding (`dihedral_fairness.rs:344`, `spec_check_arc.rs:297`, `seam_cone_geom.rs:475`):** Use **topology-aware UV-seam matching + `f64` single-linkage distance clustering (`eps = 1e-5 m`)** (centroid-shifted before hashing) so coincident vertices never split across grid cell boundaries under translation or rotation!
3. **Frame-relative symmetry & orbit axes (`dihedral_fairness.rs:255`, `sight_fairness_engine.rs:226`, `hand_proportions.rs:195`, `contact_graph.rs:285`):** Compute L/R splits and turntable orbits in the mesh's local frame (or explicitly passed basis) rather than hardcoded world `p[0] > mid_x`; flip `cfg.side` automatically on X-mirror tests; remove order-sensitive `.step_by(stride)` sampling.

**Stratified Invariance Suite (`crates/specula-sight/tests/sight_invariance.rs`):**
- **Tier A — Strict SE(3) + Uniform Scale + Mirror + Hostile Fail-Closed** (pure geometric passes: `dihedral_fairness`, `spec_check_arc`, `hand_proportions`, `seam_cone`, `taper_profile`, `loop_buckling`, `elastic_audit`):
  - Oblique SO(3) rotations `(37°, -23°, 61°)` + 90° axes, `±10 m` translation (avoiding `f32` ULP loss at `> 100 m`), `0.5× / 2.0×` scale equivariance (`<= 1e-3` relative error), X-mirror + winding flip, plus hostile NaN/Inf/empty/zero-area fail-closed checks.
- **Tier B — Scene-Covariant Invariance** (gravity/lighting/view-oriented passes: `contact_graph`, `lit_shelf`, `zebra_isophote`, `camera_framing`, `mouth_optical_v7`, `specular_craft`):
  - Co-rotate mesh + `ground_plane` + `sun_dir`/lights + camera frame together -> verify metric agreement within discrete rasterization budget (`<= 2%` or `<= 1 px`).

---

## 3. Workstream 2 — Single-Source Semantic Masks & 8 Anti-Goodhart Form/Craft Gates

**Objective:** Close EVERY blind spot exposed by gallery `01`–`11` and permanently end one-sided smoothness Goodharting. **Every gate below MUST first be verified to FAIL on the current `781e03b1` Spearman renders/mesh as a negative control before model edits begin!**

### 3.1 Single-Source Semantic Classification (`crates/specula-sight/src/passes/semantic_optical.rs`, +80 LOC)
Do **not** create a separate `semantic_registry.rs`. Extend `SemanticClass` directly inside `semantic_optical.rs` to cover all classes (`Skin`, `Eye`, `Cornea`, `Teeth`, `Gingiva`, `Tongue`, `OralCavity`, `HairCard`, `HairMass`, `Beard`, `Brow`, `Lash`, `Garment`, `Prop`, `HardSurface`) plus the Pass-2 translucent fringe mask rule. Refactor `sight_vulkan_gate.rs:437-450`, `sight_vulkan_gate_v7.rs:334-346`, and `mouth_optical_v7.rs:25` to call this single classifier (zero mask parity drift).

### 3.2 Intentional-Crease Exemption Registry + Two-Sided Muscular Relief Floor (`crates/specula-sight/src/passes/relief_floor.rs`, `<= 360` LOC)
**Directly kills the `muscle.rs` Goodharting trap!**
1. **Intentional-Crease Masking:** `zebra_isophote`, `dihedral_fairness`, and `lit_shelf` accept an explicit `exempt_crease_loops: &[&str]` list (`face.eyelid_crease`, `body.sternal_valley`, `body.spinal_furrow`, `body.pec_sulcus`, `body.deltopectoral`, `body.ear_concha_rim`) whose vertices/pixels are **exempt from smoothness upper bounds** and instead audited by dedicated smooth-crease continuity checks (smooth *along* the crease arc, crisp *across* it!).
2. **Muscular & Sculpted Relief Floor (Two-Sided Bound):**
   - For any anatomical mesh with `muscle >= 0.35`, measure signed normal-plane relief depth against a local geodesic low-pass envelope (`R = 45 mm` torso / `25 mm` limb):
     - **Sternal cleft & pectoral projection:** `pec_belly_proj_mm >= 4.5` AND `sternal_cleft_depth_mm >= 1.8` (immediately fails a `+22.3 mm` central sternum barrel dome!).
     - **Inferior pectoral sulcus:** `pec_sulcus_depth_mm >= 1.5` (fails deleted lower pec shelf).
     - **Thoracic/lumbar spinal furrow:** `spinal_furrow_depth_mm >= 3.0` (`z_spine < z_erectors - 3.0 mm` — immediately fails `+6.4 mm` positive spine fill!).
     - **Deltoid / upper-arm vs forearm balance:** `biceps_coronal_width_mm >= 0.92 * forearm_max_width_mm` AND `elbow_to_biceps_girth_ratio >= 0.78` (immediately fails the skinny-upper-arm / Popeye-forearm inversion!).
     - **Lower-limb articulation:** `quad_rectus_relief_mm >= 3.0` AND `gastroc_bilobe_cleft_mm >= 1.5`.

### 3.3 The 7 Domain-Specific Anti-Goodhart Sight Gates (Closing All Remaining Owner Critiques)
Each implemented as concise, composable rules extending `spec_check` / `mouth_optical_v7` / `hand_proportions` / `dihedral_fairness` or compact dedicated passes (`<= 350` code LOC each):

| Gate | Target File | Exact Two-Sided Criteria (Fails Current `781e03b1`, Passes Anatomical Target) |
|---|---|---|
| **G1. Forehead, Cranium & Brow Fury** | `spec_check` + `sight_v7_showcase` + `zebra_isophote` | (a) Run `zebra_curvature` + `dihedral_fairness` on **`face.forehead`** (catches Cage 1 `g_y_hi` ridges!). (b) Classical facial thirds: `trichion_above_glabella / facial_height ∈ [0.27, 0.34]` (fails alien tall forehead). (c) Male supraorbital projection: `brow_overhang_over_cornea_mm ∈ [+1.8, +5.5]` (fails current `-0.84 mm`). (d) Rest brow gap `∈ [13.0, 17.5] mm` & vertical brow band `>= 6.5 mm`. (e) **Fury AU4 check** (on `SHOUTING RAGE`): medial brow drop `>= 7.5 mm`, brow V-tilt angle `∈ [14°, 24°]`, medial knit `>= 3.0 mm/side`, forward corrugator overhang `dz >= +1.5 mm`, plus twin glabellar "11" normal-map/geometry contrast (`>= 2` distinct dark valleys separated by `9–14 mm`). |
| **G2. Eyelid Fold & 3D Corneal Dome** | `spec_check` + `mouth_optical_v7.rs` | (a) **Supratarsal crease concavity:** along the curved upper eyelid arc (`4–9 mm` above upper lash), radial depth relative to chord(`eye_tarsal`, `eye_fold`) MUST recess inward `>= 1.1 mm` (fails current `+0.6 mm` inverted flat dome!). (b) **Pretarsal convex globe wrap:** `eye_tarsal` curvature wraps eyeball with `<= 0.85 mm` gap & distinct lower orbicularis roll `>= 0.7 mm`. (c) **3D Corneal Dome:** anterior eyeball apex protrudes `+0.6..+1.3 mm` beyond scleral sphere (`R_sclera ∈ [12.0, 12.7] mm`). (d) **Replace 1-px catchlight loophole:** require coherent corneal specular highlight cluster (`>= 6 px` with `spec >= 0.35`, compact aspect ratio, centered on visible cornea). |
| **G3. 3D Intra-Oral Depth, Tongue & Throat** | `mouth_optical_v7.rs` (extend) | Inside the open-mouth aperture (`SHOUTING RAGE` / `jawOpen >= 0.7`): (a) **3D depth span** from upper incisors to posterior pharyngeal wall **`>= 40 mm`** (and teeth-to-palate/tongue span `>= 18 mm`). (b) **Visible sculpted tongue:** `tongue_px / open_mouth_px >= 0.22` (fails current `9.1%`!), `tongue_mean_luma ∈ [55, 165]` with visible wet specular & normal variance (`std(N) >= 0.14`). (c) **Non-flat shaded oral/throat interior:** kill the flat pitch-black billboard (`p10..p90` depth-graded luma spread `>= 22`, palatal arch + uvula + faucial wall pixels visible with `mean_luma >= 38`, wet mucosa roughness `<= 0.28`). (d) **Taut wide-shout lip wrap:** `expr_lip_flare_over_teeth_mm <= 7.5 mm` (fails current `21.87 mm`!). |
| **G4. Ear Morphology & Hanging Lobule** | `spec_check` (`ear_spec`) | (a) Aspect ratio `ear_height / ear_width ∈ [1.65, 2.05]` (`height ∈ [59, 67] mm`, `width ∈ [31, 38] mm` — fails round pebble!). (b) **Free hanging earlobe:** `lobule_hang_below_otobasion_mm >= 8.0 mm`, `lobule_height_below_intertragic_mm ∈ [13.0, 19.0] mm`, lateral cheek clearance `>= 3.5 mm` (fails current `0.45 mm` glued lobule!). (c) **Pinna relief:** `concha_depth_mm >= 6.0 mm` medial to antihelix, `scapha_depth_mm >= 2.5 mm`, `tragus_proj_mm >= 2.8 mm`. (d) Apply `ear_fairness` to the **retroauricular attachment seam** (`ear_r0`) while exempting the intentional anatomical helix/antihelix/concha ridges! |
| **G5. Hand Cross-Section, Knuckles & Pole Grip** | `hand_proportions.rs` + `dihedral_fairness.rs` + `hand_audit.rs` | (a) **Finger cross-section circularity/ovalness:** across proximal/middle shafts, `perimeter^2 / (4*pi*area) <= 1.18` AND radial Fourier `H4 / H0 <= 0.06` (fails boxy/square `root4` prisms!). (b) **MCP knuckle dome modulation:** dorsal knuckle crest vertices stand `+2.0..+4.5 mm` proud of adjacent inter-knuckle valleys (fails current `0.88 mm` flat shelf!). (c) **Rest & grip web gaps:** rest `web_pair_gaps_mm ∈ [1.5, 4.0] mm` (fails `7.6–8.7 mm` fork gaps!); gripped `web_pair_gaps_mm <= 2.0 mm` (tight touching parallel wall!). (d) **Thumb opposition & wrist biomechanics:** gripped wrist extension `∈ [+12°, +24°]` (fails inverted `-9°` flexion!), thumb base depth ratio `>= 0.72` (fails `23.6×11.7 mm` pancake!), pinky total curl `>= index_curl` (fails `93°` dangling pinky!), thumb distal pad locks cleanly over dorsal index/middle envelope (`clearance ∈ [-0.3, +2.0] mm`, NOT wedged between index & middle tips!). (e) Run `dihedral_fairness` on hand wrist/thenar/web-1 seams. |
| **G6. Foot Anatomy & Toe Cascade** | `crates/specula-sight/src/passes/foot_proportions.rs` (`<= 340` LOC) | (a) **Medial longitudinal arch:** navicular arch clearance `∈ [12.0, 23.0] mm` while lateral midfoot border sits `<= 3.0 mm` off ground (fails flat `3.2 mm` duck paddle!). (b) **True free toe lengths (Alabi 2016):** `toe_free_len / FL`: Hallux `∈ [0.15, 0.21]`, Toe 2 `∈ [0.11, 0.16]`, Toe 5 `∈ [0.06, 0.11]` (fails current `2.5×` chicken-claw Toe 5!). (c) **Tight kissing inter-toe gaps:** `<= 2.2 mm` (fails current `5.5–8.7 mm` gaps!). (d) **Ground seating & cascade:** monotonic medial-to-lateral toe length/width cascade, distal toe pulp `y_bot <= 1.2 mm` (fails `+2.1 mm` hovering claws!), zero toenail width overhang (`nail_w <= 0.85 * toe_tip_w`), and smooth dorsal transition (`ball_to_web_slope <= 38°`, fails `23.5 mm` vertical cliff!). |
| **G7. Volumetric Hair & Two-Sided `specular_craft.rs`** | `dihedral_fairness.rs` + `crates/specula-sight/src/passes/specular_craft.rs` (`<= 340` LOC) | (a) **Volumetric hair geometry:** split `d8_hair_planks` into **root-anchor float `<= 2.5 mm`** vs **multi-tier tip/flyaway loft `>= 6.0 mm` (p90) up to `16.0 mm`**; **enable `mean_cross_section_curve_deg <= 160°`** (fails dead-flat `179.99°` strips!); audit **combined** `__pilus_mass_ + __pilus_cards_` silhouette strand breakup (fails bathing-cap dome!). (b) **Two-Sided `specular_craft.rs` (Live-Vulkan AOV):** consumes `specular`, `orm`, `normals`, and `SemanticClass` under key + grazing lights: **Upper ceiling** vetoes glossy plastic slabs on fibrous classes (catches Audit 3 cheek-beard grazing flare `spec_luma > 0.65` & plastic skin); **Lower floor** vetoes dead matte Play-Doh mud on hair (`hair_aniso_ribbon_contrast >= 0.08`, `hair_roughness_median <= 0.50`) and chalky Lambertian clay skin (`skin_roughness_median <= 0.78`, `skin_spec_p95 >= 0.08` — fails current `0.98` chalk skin!). |

---

## 4. Workstream 3 — Bit-Identical Stage-Hashed Cache (`stage_cache.rs`) & Deterministic `model_fit`

**Objective:** Turn 45–60 s asset tweaks into `< 2 s` turns and enable deterministic 2–10 s closed-loop numerical fitting without OOM, determinism drift, or Goodharting.

### 4.1 Prerequisite DAG Refactor + 6-Stage Byte-Budgeted Cache (`crates/specula-model/src/recipe/stage_cache.rs`, `<= 420` LOC)
**Prerequisite Refactor in `recipe.rs` & `facs_morphs.rs` (Fixes P0-2):**
- Split `build_facs_morphs_and_library_for_model` (`recipe.rs:2082`) into:
  - **Stage 4a (`build_body_facs_rest_deltas`):** Computes all 73 elastic PBD morph deltas in **body-local vertex indices** strictly from `BuiltBody` + `expressions_full`. **Zero dependence on hair, beard, garments, props, or materials!**
  - **Stage 4b (`remap_and_wrap_facs_to_assembled`):** Fast (`~15–40 ms`) post-assembly pass that adds the body's `lod0` vertex offset to cached Stage-4a deltas and executes `pilus_wrap::transfer_wrapped_deltas` + `enforce_cheek_jaw_posed_wrap_clearance` on current beard/brow/lash attachments.

**6 Deterministic Content-Hashed Stages:**
1. `Stage 1 (Base Cage & Subdiv)` -> keyed on full transitive body params + `dna` + `seed` + `vars` + `coarse` + `edits` + `tally.caps`.
2. `Stage 2 (Sculpt, Muscle & Fairness Cage)` -> keyed on Stage 1 hash + `muscle` + `head_detail` + fairness/sculpt params.
3. `Stage 3 (Rig & Body Skin Weights)` -> keyed on Stage 2 hash + rig config.
4. `Stage 4a (Body-Local FACS Deltas)` -> keyed on Stage 3 hash + `expressions_full` (**100% cache hit** on ANY hair, beard, garment, prop, or material change!).
5. `Stage 5 (Attachments & Stage 4b Wrap)` -> keyed per attachment part on host mesh hash + attachment params + `Style` subset.
6. `Stage 6 (Procedural Atlases & Wrinkle Maps)` -> keyed on UV/landmark mesh hash + `Style` material subset + `atlas_size` (skipped completely in Tier 0/1 geometry checks!).

**Hard Invariants Enforced by `stage_cache.rs`:**
- **Exact `Tally` Replay:** Each cached entry stores `{ payload, work_spent, notes, made_counts, round_used }`. On a cache hit, `stage_cache` replays those exact increments into the live `Tally` so `MAX_BUILD_WORK` is NEVER bypassed by hostile recipes and `Model::hash`, `Model::notes`, and `extras` are **100% bit-identical** cold vs warm!
- **Strict Byte-Budgeted Memory Cap (`<= 128 MB` total):** Track exact heap bytes per entry with deterministic LRU eviction. Do **NOT** cache uncompressed 1024px RGBA atlases that are already owned by `Engine::library` (`models.rs`); store compact procedural recipe-baked deltas or keep Stage 6 budget `<= 48 MB`. Safe under 12-thread `examen gate` on Windows' 4.7 GB page file.
- **Crash-Safe Optional Disk Cache (`--cache`):** Atomic write-to-temp + rename, version + content-hash header verification, and process-isolated test directories.

### 4.2 Composable `SightScorecard` & Hardened Deterministic `model_fit` (`crates/specula-sight/src/scorecard.rs`, `<= 400` LOC; `crates/specula/src/sight_fit_engine.rs`, `<= 320` LOC)
1. **Refactor `opt_sweep.rs` (`<= 30` LOC delta):** Change `ParamSpec.name` and `ConstraintGate.name` from `&'static str` to `Cow<'static, str>` so dynamic recipe knob pointers work cleanly.
2. **Strict Determinism (Fixes P0-3):**
   - **ZERO wall-clock timers/cutoffs.** Bound strictly by `max_evals` (default `48`, hard cap `80`) and `max_work_units`. Identical inputs produce bit-identical `best_params` and `ready_to_apply_patch` across any machine load or `examen` `slow-workers`.
3. **Mathematical Convergence & Anti-Goodharting:**
   - **Cap at `<= 4` continuous smooth knobs per solve** (in 4D, Stage-1 coordinate search + 5-vertex Nelder-Mead converges reliably within `48–64` evals!).
   - **Smooth continuous objectives only:** Map discrete counters to continuous signed distances (e.g., `rim_gap_mm` instead of integer `leak_px`, `min_dihedral_margin_deg` instead of integer `normal_flips`) so Stage-3 finite-difference sensitivities never report false `0.0` plateaus.
   - **Mandatory two-sided form preservation + L2 artist regularization:** `model_fit` refuses to run on a one-sided smoothness-only gate list; every `ScorecardProfile` bundles paired relief/proportion floors AND adds `secondary_cost = lambda_reg * sum(((p_i - p0_i) / span_i)^2)` so the solver takes the **minimal nudge** from artist intent rather than distorting anatomy!
4. **Tiered Fast-Check Pyramid (Bridging CPU `SightScorecard` & GPU AOVs):**

| Tier | Latency | Engine Path | Runs What |
|---|---|---|---|
| **Tier 0** | `< 200 ms` | CPU, Stage 1–2 only | Base cage proportions, relief floors, manifoldness, poly budget |
| **Tier 1** | `1–10 s` | CPU, cached Stage 1–4a | `SightScorecard`, deterministic `model_fit` (`<= 4` knobs), `seam_cone`, pose elasticity, hand/foot proportions |
| **Tier 2** | `3–12 s` | GPU single-zone (1 camera) | Landmark-framed `sight_stream action="diff"` (`512×512` 2×2, `include_image: false` default) + two-sided `specular_craft` + `zebra_curvature` + `mouth_optical_v7` |
| **Tier 3** | `2–6 min` | Full GPU `--release` | Full multi-sheet showcase + 4-seed divergence + `examen gate` (sign-off only!) |

---

## 5. Workstream 4 — Honest Cold MCP Asset-Craft Token Benchmark

Before Phase 1 edits begin, add a lightweight benchmark harness (`crates/specula/tests/sight_token_bench.rs`, `<= 280` LOC, separate from `examen leverage`'s game-arm suite) that records exact before/after telemetry across **3 fixed cold MCP tasks** (Human Hero Head/Body, Creature, Hard-Surface Prop):
- **Schema tokens** per turn (bytes of active tool schemas × turn count)
- **Text/JSON response tokens** (total tool response text bytes)
- **Vision/image tokens** (inline `Content::Image` count + VLM tile count at 512px tiling)
- **Tool call count, validation retries, wall-clock seconds, and Pass/Fail across all 8 Anti-Goodhart visual-craft gates**

Every phase below must prove measurable net savings on this benchmark — zero hand-waving!

---

## 6. Phased Execution Roadmap & Interlock With Model Overhaul

**Deferred (Explicitly Cut From This Plan):** Universal `fair` / `wrap_to_host` recipe ops, 6-family parametric starter kits, and `elastic_face.rs` decomposition are deferred to a separate post-proof milestone *after* Sight Next + the 8-domain Human Model Overhaul pass owner visual sign-off.

| Phase | Scope | Key Files | Exit Proof |
|---|---|---|---|
| **Phase S1: Token Surgery, Localization & Invariance** | `include_image: false` default, `response_mode: triage\|compact\|full`, nested `opts` + `kit:inspect_asset`, lean `<= 180 B` `SightHotspot`, `seam_cone` localization + OBB fix, topology/`f64` welding fix, frame-relative L/R split, stratified `sight_invariance.rs` (Tier A + Tier B), `frame_landmark_camera`, `512×512` 2×2 `sight_stream diff`, baseline token benchmark. | `specula-sight`: `diagnostic.rs`, `seam_cone_geom.rs`, `dihedral_fairness.rs`, `spec_check_arc.rs`, `camera_framing.rs`, `tests/sight_invariance.rs`; `specula`: `toolkits.rs`, `sight_lab_tools.rs`, `sight_lab_engine.rs`, `sight_diff_engine.rs`, `tests/sight_token_bench.rs` | `compact` JSON `< 1.2 KB`; vision tokens cut `>= 70%`; schema tokens cut `>= 40%`; Tier A + Tier B invariance 100% green. |
| **Phase S2: Anti-Goodhart Gates & Semantic Unification** *(REQUIRED BEFORE MODEL OVERHAUL!)* | Merge semantic masks into `semantic_optical.rs`; add `relief_floor.rs` + intentional-crease exemptions; add Gates **G1–G7** (forehead/fury, eyelid/cornea, 3D oral/tongue, ear/lobule, hand cross-section/knuckle/grip, `foot_proportions.rs`, volumetric hair + two-sided `specular_craft.rs`). | `specula-sight/src/passes/`: `semantic_optical.rs`, `relief_floor.rs`, `foot_proportions.rs`, `specular_craft.rs`, `mouth_optical_v7.rs`, `hand_proportions.rs`, `dihedral_fairness.rs`; `specula/tests/support/sight_v7_showcase.rs` | **Negative-control proof:** ALL 8 defects in current `781e03b1` Spearman FAIL their corresponding gates G1–G7 + `relief_floor` deterministically! |
| **Phase S3: Stage-Hashed Cache & Deterministic `model_fit`** | Split FACS into Stage 4a (body-local) + Stage 4b (fast post-assembly offset/`pilus_wrap`); implement `<= 128 MB` byte-budgeted `stage_cache.rs` with transitive keys & `Tally` replay; implement `SightScorecard` + deterministic `<= 4`-knob `model_fit` (`Cow<'static, str>` in `opt_sweep.rs`). | `specula-model`: `recipe/stage_cache.rs`, `recipe.rs`, `homo/facs_morphs.rs`, `homo/opt_sweep.rs`; `specula-sight`: `scorecard.rs`; `specula`: `sight_fit_engine.rs` | Cold vs warm `Model::hash` & `Tally` 100% bit-identical; hair/material tweak `< 2 s`; `MAX_BUILD_WORK` hostile tests pass; `model_fit` deterministic across `slow-workers` with zero Goodharting. |
| **Phase S4: Live Proof via Model Overhaul + Benchmark Sign-Off** | Execute [MODEL_ANATOMY_OVERHAUL_PLAN.md](MODEL_ANATOMY_OVERHAUL_PLAN.md) using Sight Next Phases S1–S3, re-run `sight_token_bench.rs` and full `examen gate`. | Cross-workspace validation + gallery proof | All 8 owner defects visually & numerically resolved; `>= 65%` verified MCP token reduction; full `examen gate` green. |

---

## 7. Non-Negotiable Execution Guardrails

1. **Zero new third-party crates** (`Cargo.lock` workspace-only), `#![forbid(unsafe_code)]` in `specula-sight` and pure-math `specula-model` modules, `dmath`/`BTreeMap` bit-identical determinism.
2. **Strict modularity:** Every new `.rs` file `<= 500` code-only LOC.
3. **Negative-control-first discipline:** Every new gate in Phase S2 MUST fail on the current `781e03b1` asset before any model fix is written.
4. **CPU-first fast inner loops:** Never run `--release` builds during inner tuning; max 3 manual tweak-compile cycles before switching to an in-process sweep or structural fix.
5. **Memory safety on Windows:** Keep total `stage_cache` heap strictly `<= 128 MB`; verify `examen gate` completes cleanly under peak concurrency without page-file pressure.
