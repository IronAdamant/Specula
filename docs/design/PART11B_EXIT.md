# Part 11b's exit verification & historical baseline showcase (2026-12-16)

Verification record and public historical showcase for ROADMAP M6 Part 11b,
"Anatomical polish, base silhouettes, hair/fur, and dynamic expressions"
([ANATOMY_HAIR_EXPRESSIONS.md](ANATOMY_HAIR_EXPRESSIONS.md)), developed on `m6-part11-11b` (`854f52d1`), verified via 3 cold `sight-skeptic` visual inspection passes on real RTX 4090 Vulkan renders (`vulkan_validation_enabled: true`, `0` validation errors, `0` warnings) and 2 independent Adversarial Review rounds (`rustc 1.100.0`).

> **Historical framing (owner ruling, 2026-12-16):** The renders below are archived intentionally as Specula's honest **Part 11b mathematical baseline** — proving that parametric mesh topology, 41-bone skeletons, ANSUR II / B1 / creature calipers, `sight_nodes` one-source measurement, separated `+35°` creature jaws, landmark-anchored `pilus` hair/fur with `.spesh` Marschner shading, deterministic wind physics, and dynamic 41-bone FACS truth/deception/temperament expressions all work together from one zero-dependency Rust source. Visual skin, hair, and animal fur are **not yet photorealistic**; upgrading visual craft and wiring the seven owner-approved long-term foundations below is tracked as **M6 Part 11c** ahead of Part 12.

---

## A. Historical Baseline Visual Showcase (9 RTX 4090 Vulkan Sheets)

Full-size PNG originals are preserved locally in gitignored `gallery-full/`; 960 px historical thumbnails live in [docs/gallery/README.md](../gallery/README.md) (`2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline` and `2026-12-16-m6-part11b-creatures-jaws-expressions-baseline`).

### 1. Human Base Bodies (Male/Female P50/P5/P95 & Anime Morph — Lit + Clay)
![01 Human base bodies lit and clay](../gallery/2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline/01-01-human-bodies-lit-and-clay.jpg)

### 2. Visible 41-Bone Skeleton, 54 Facial Landmarks & ANSUR II Calipers (`sight_nodes`)
![02 Human bodies nodes skeleton and calipers](../gallery/2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline/02-02-human-bodies-nodes-skeleton-calipers.jpg)

### 3. Close-Up Faces, 41-Bone Face Rig Overlay, Sculpted Ear & Opposed-Thumb Hand
![03 Human faces ears and hands closeup](../gallery/2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline/03-03-human-faces-ears-hands-closeup.jpg)

### 4. Landmark-Anchored `pilus` Hairstyles & `.spesh` Marschner Anisotropic Hair Shader
![04 Hairstyles and hair shader](../gallery/2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline/04-04-hairstyles-and-hair-shader.jpg)

### 5. Deterministic Hair Wind Physics (`SecondaryChainSolver`) & 2D `sprite_bake` Parity
![05 Hair wind and 2D sprite bake](../gallery/2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline/05-05-hair-wind-and-2d-sprite-bake.jpg)

### 6. Six Species-Agnostic Creatures (`BodyPlanData`) & Visible `sight_nodes` Overlays
![06 Creatures silhouettes and nodes](../gallery/2026-12-16-m6-part11b-creatures-jaws-expressions-baseline/01-06-creatures-silhouettes-and-nodes.jpg)

### 7. Separated Upper/Lower Creature Lip Rings & Closed Oral Pockets Open `+35°`
![07 Creature open jaws 35deg closeup](../gallery/2026-12-16-m6-part11b-creatures-jaws-expressions-baseline/02-07-creature-open-jaws-35deg-closeup.jpg)

### 8. 41-Bone FACS Emotions, Duchenne vs. Polite Smile & `< 0.5 s` Deceptive Micro-Expression Leaks
![08 Expressions truth and deception sheet](../gallery/2026-12-16-m6-part11b-creatures-jaws-expressions-baseline/03-08-expressions-truth-deception-sheet.jpg)

### 9. Expressiveness Temperament Spectrum (`stoic` -> `theatrical`) & Hip-Clear Biped Walk
![09 Temperament spectrum and walk](../gallery/2026-12-16-m6-part11b-creatures-jaws-expressions-baseline/04-09-temperament-spectrum-and-walk.jpg)

---

## B. Quantitative Human & Creature Anatomy Verification (Pass 7, Commit `854f52d1`)

### Human 41-Bone Rigged Figures (`homo_body` / `homo_head` / `manus`)

| Figure | Bones Inside | Bad Weights | Landmark Mean / Max Err | Symmetry Err | Orbital Clearance (Rest + FACS/Blink) | Heads in Stature | WHR / SHR | Opposed Thumb (Volar / Pronation) | ANSUR II / B1 Face |
|---|---|---|---|---|---|---|---|---|---|
| `male_p50_41b` | **40/40** | **0** | `0.26 mm` / `1.92 mm` | `0.00 mm` | `1.00 mm` (`>= 0.8`) | `7.66` | `0.927` / `1.506` | `31.86°` / `28.25°` | **24/24** / **19/19** |
| `female_p50_41b` | **40/40** | **0** | `0.26 mm` / `1.92 mm` | `0.00 mm` | `0.98 mm` (`>= 0.8`) | `7.57` | `0.843` / `1.302` | `31.93°` / `28.28°` | **24/24** / **19/19** |
| `female_anime_41b` | **40/40** | **0** | `0.38 mm` / `1.96 mm` | `0.00 mm` | `1.29 mm` (`>= 0.8`) | `6.03` | `0.849` / `1.386` | `32.35°` / `27.72°` | Stylised morph lockstep PASS |

- **4,476-body corpus sweep (`homo_forma` 8/8 PASS):** all 24 reconciled ANSUR II dimensions hold within `±10.0%` across all 4,476 corpus bodies (male & female extremes); `anime/deep_rom_combo` volume ratio = `0.9304` (`0.93..=1.07`).
- **Joint bends & self-intersections (`specula-anim --test bend` 5/5 PASS):** **`0` rest-pose self-intersections** and `0` flipped triangles on both male and female `forma` bodies; male `44/44` and female `42/44` functional ROM sub-steps pass strict `BendLimits::default()`, and all extreme deep-ROM sweeps stay within LBS ceilings.
- **`sight_nodes` one-source proof (`9/9` showcase views + `nodes_view::` 51/51 PASS):** every rendered dot, skeleton link, and caliper overlay matches its JSON pixel coordinates (`differ == 0`, `lines_differ == 0`), including `live_pose: true` posed skeletons and calipers.

### Species-Agnostic Creature `BodyPlanData` Silhouettes & Separated `+35°` Jaws

| Species | Bones Inside | Nodes / Skeleton Links | Withers / Trunk Length | Waist Tuck Ratio | Ground Min Y | Jaw Open (`+35°`) Max Edge Stretch | Jaw Aperture |
|---|---|---|---|---|---|---|---|
| `grey_wolf` | **20/20** | `66` / `21` | `0.622 m` / `0.638 m` | `0.614` | `-1.25 mm` | **`1.24×`** (`<= 1.6×`) | `97.3 mm` |
| `lion` | **20/20** | `66` / `21` | `0.989 m` / `1.049 m` | `0.665` | `-1.50 mm` | **`1.18×`** | `106.4 mm` |
| `horse` | **20/20** | `66` / `21` | `1.602 m` / `1.379 m` | `0.630` | `+0.05 mm` | **`1.21×`** | `269.8 mm` |
| `bear` | **20/20** | `66` / `21` | `1.038 m` / `1.228 m` | `0.718` | `-1.42 mm` | **`1.18×`** | `137.0 mm` |
| `eagle` | **23/23** | `67` / `24` | `0.528 m` / `0.393 m` | `0.723` | `-0.96 mm` | **`1.19×`** | `51.8 mm` |
| `dragon` | **32/32** | `91` / `33` | `2.285 m` / `2.985 m` | `0.605` | `-4.62 mm` | **`1.15×`** | `382.6 mm` |

- Upgraded across all **32+ exemplar kinds** (18 quadrupeds, 6 bipeds, 4 winged, 4 birds) with `C11` musculature contours, true separated upper/lower lip rings folding into closed watertight oral pockets (`open_edge_count() == 0`), deterministic UVs/tangents, and re-pinned hashes in `crates/specula-exemplaria/tests/library.rs`.

---

## C. Parametric Hair/Fur (`pilus`), `.spesh` Hair Shader, Micro-Detail & Wind Mechanics

- **`specula-model::pilus` (`creature_jaws_and_pilus` 4/4 PASS):** 19 landmark-anchored presets across human hairstyles (`short_crop`, `bob`, `shoulder_layered`, `long_wavy`, `ponytail`, `bun`, `curly_coily`, `anime_chunks`), facial hair (`beard`, `mustache`, `stubble`), directional `brows`, `lashes`, and creature coats (`lion_mane`, `horse_mane`, `cheek_ruff`, `dorsal_tuft`, `tail_plume`, `fur_tuft`), parameterized by Loussouarn curl classes I–VIII, Chiang/pbrt melanin/pheomelanin, whorl direction, explicit LOD0–LOD2 collapse budgets, and `2D sprite_bake` parity.
- **Built-in `.spesh` Marschner anisotropic hair/fur shader (`hair_frag.spesh`):** dual-lobe shifted specular sheen + anime cel halo + NaN-safe `pow` guards, compiled to SPIR-V 1.6 (`hair.frag.spv` / `hair_tex.frag.spv`) and MSL 3.x (`60/60` `spirv-val` clean), wired identically across direct and streamed model uploads (`streaming.rs` -> `models::apply_hair_material`).
- **Organic micro-detail & post-LOD `TAG_ORAL` partitioning:** deterministic `TexGraph` presets (`skin`, `fur`, `scales`, `feathers`, `chitin`, `horn_claw`) + MikkTSpace-aligned tangents (`compute_tangents`). Explicit `TAG_ORAL` propagation through `caput.rs` and `forma.rs` splits inner oral geometry **post-LOD** inside `recipe.rs::assemble_counted`, keeping closed shells watertight (`open_edge_count() == 0`) across LOD0–LOD3 and working cleanly across all Fitzpatrick I–VI skin tones (covered by `#3c2016` regression test).
- **Deterministic hair/fur mechanics (`specula-anim::secondary`, F2/F3):** `SIMULATION`-clean Verlet/spring chain solver with `B6b` dry/wet stiffness ratios, `effects_wind` gusts, head/neck/shoulder/torso capsule collision (`0` penetrations under gale wind + rapid turn), `MAX_ITERS = 16`, `MAX_COLLIDERS = 64`, implicit drag, NaN/Inf sanitization, and CPU speed-budget verification feeding existing GPU skinning bone matrices.

---

## D. Dynamic 41-Bone FACS Expressions, Truth/Deception Tells & Temperament Spectrum

- **Backward-compatible facial rig tiers:** `19` bones (`expressions: false`), `29` bones (`expressions: true`), and `41` bones (`expressions_full: true`, adding `brow_in_l/r`, `brow_out_l/r`, `eyelid_lo_l/r`, `nose_l/r`, `lip_up`, `lip_lo`, `chin`, `tongue` with smooth C2 quartic weights).
- **Rich FACS & compound repertoire (`specula-anim::facial`):** symmetric/asymmetric basic and compound emotions (`neutral`, `happy` Duchenne AU6+12, `polite_smile` AU12-only, `smirk`, `skeptical`, `contempt`, `angry`, `disgust`, `fear`, `sad`, `surprised`, `suspicious`, `nervous`, `amused`, `focused`, `blink`, `wink`, `talk`, plus compound mixes) with natural Kwon 2023 asymmetry.
- **Truth vs. deception delivery (`veracity: sincere | guarded | deceptive`) & expressiveness spectrum (`stoic`..`theatrical`):** deterministic Yan 2013 `< 0.50 s` leaked micro-expressions of `concealed_emotion`, Schmidt 2009 spontaneous vs. deliberate onset timing, gaze aversion/over-fixation, blink suppression/flurry, living micro-life, lip-flap speech layering, and live MCP `anim_expression` with **zero `world_hash` drift** (presentation-only).
- **Biped walk arm carry fix:** removed the ~35–40° A-pose arm abduction carry during biped `walk` so arms swing naturally beside the hips with clear daylight.

---

## E. Cold `sight-skeptic` Audits & 2 Independent Adversarial Review Rounds

- **Cold `sight-skeptic` visual inspection (`3` passes):**
  - Pass 1 (`178b97d7`) & Pass 2 (`435326e2`) caught and closed: 30° face faceting (`smooth_angle` default `75°` on organic ops), eyeball skin-texture bleed (`__specula_eyes` split), buried lion eye & googly animal sclera, horizontal groin shelf crease, horse mane draping side, and eyebrow/nose definition.
  - Pass 3 (`3f22464e`) verdict on all 70 panels across all 9 sheets: **`PASS WITH MINOR NOTES` (`0` P0s)**.
- **Adversarial Review Round 1 (`009d2a6b` + `f4e7e0f6`, committed `2b239a90`):** fixed streamed `Material::Hair` routing, `pilus.rs` MikkTSpace `+U` tangent alignment + `hair_frag.spesh` NaN guards, `part_has_real_uvs` slice clamping, `AnimFrame::facial`/`lip_flaps` pruning on `world_replaced`, `planum_data.rs` edge-case guards, `secondary.rs` NaN/drag/iteration bounds, continuous `temperament_gains`, `nodes_view` live-pose calipers/skeleton + AABB slab rejection, and non-vacuous Vulkan validation checks in `part11b_captures`.
- **Adversarial Review Round 2 (`0742f7ce` + `447dc8ef`, committed `854f52d1`):** replaced pre-LOD RGB oral heuristic with explicit post-LOD `TAG_ORAL` partitioning (fixing Fitzpatrick V–VI dark skin & LOD1–3 watertightness), fixed `AnalyticSkin::bind` unused-bone/root fallback, fixed `pilus.rs` pole tangents & `ground_shift`, clamped `parent_inertia` & `f64` wrap in `secondary.rs`, sanitized `NaN`/`1e308` in `facial.rs`, preserved `rig_skels` across VRAM eviction in `models.rs`, fixed `streaming.rs`/`capture.rs` scaled unknown-bounds & skeleton tails, fixed `eye_seat_back` (`1.92 mm <= 2.0 mm` with `>= 0.98 mm` orbital clearance), balanced `forma.rs` posterior `buttock depth` (`4,476/4,476` PASS) with `anime/deep_rom_combo` (`0.9304`), and resolved ear `ear_r1` vs concha clearance (`0` rest-pose self-intersections in `bend` 5/5).

---

## F. Honest Limits & Owner-Approved `M6 Part 11c` Long-Term Foundation Pillars (Ahead of Part 12)

- **Honest limits:**
  - `intel_igpu_verified: false` (no Intel iGPU on this RTX 4090 laptop; structural RaptorLake shader guards and explicit triangle/CPU budgets hold).
  - Skin, hair, and creature coat visuals in the Part 11b baseline above are clean parametric foundations, not yet photorealistic.
- **Full workspace gate & live checks (`26368226`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `1h 5m 36s`)**: `tests` **5,874/5,874** (`271` binaries, `0` failed), `repeat-1..5` **5/5** (`0` flakes), `slow-workers` **PASS**, `speed` **48/48** across all 12 crates (`58 s`), `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` **PASS**; `examen live` (`anim_check`, `model_gallery`, `sprite_check`, `toolscope_check`, `form_sheet_check`) **5/5 PASS**.
- **Seven owner-approved foundation pillars locked on 2026-12-16 for `M6 Part 11c` (prior to Part 12):**
  1. **Semantic Map Zoom (`Macro -> Region -> Micro`) + Numeric Anomaly Triggers:** lightweight visibility/silhouette/geometry detectors (eyeball occlusion %, sharp organic crease %, minimum arm-to-hip clearance) automatically trigger clean scoped close-ups instead of crowding full-body frames.
  2. **Schema-Derived `driven_by` Handles on Nodes & Calipers:** generate editable recipe/morph/plan knob hints directly from schema definitions (verified by round-trip mutation tests so hints never drift) so any AI agent maps vague human visual feedback directly to the exact numeric parameter.
  3. **Hybrid Two-Tier Surface Detail (`parts` + Opt-In Procedural `atlas` Baking):** keep fast, low-VRAM sub-part splitting (`__specula_eyes`, `__specula_oral`, etc.) as the Intel iGPU tier while adding opt-in content-hashed procedural albedo/normal/roughness UV-atlas baking for discrete GPUs (pores + freckles + blush + scars + stripes + photoreal hair/fur cards).
  4. **Compaction-Proof Auto-Saved Look Ledger with Mathematical Slot Mixing:** auto-save every look-development iteration as paired `.json` data + `.png` renders on configurable/external storage (with purge controls) supporting mix-and-match slots (`body`, `head`, `hair`, `expression`, `palette`) across `/compact` cycles and sessions.
  5. **Math-Driven Parametric Clothing, Armor, Saddles & Gear:** landmark-anchored, surface-offset, weight-transferred garment/gear recipes (reusing `pilus` + `SecondaryChainSolver` drape) with automatic under-garment skin triangle masking so one parametric outfit adapts mathematically across every human morph or creature seed with zero skin poke-through.
  6. **Project-Level Character DNA & World Style Envelope:** lock a named character's canonical body/face proportions across outfits, ages, and expressions while giving `studio_check` hard numeric style guardrails (head-to-body ratio, eye-size band, roughness/saturation range, silhouette sharpness) for both games and film pipelines.
  7. **Landmark-to-Landmark Interaction Contracts (Gaze, Grip & Mounting):** express multi-actor eye contact, prop hand grips (opposed thumb wrap), and rider-on-mount seating as declarative anchor-to-anchor math solved via IK and verified in millimetres by `anim_check`, adapting automatically to any height, morph, or creature seed.
