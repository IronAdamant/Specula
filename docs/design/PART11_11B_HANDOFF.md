# M6 Part 11 & Part 11b — Session Handoff & Execution Brief

**Prepared:** 2026-12-16
**Target:** Fresh agent instance starting **M6 Part 11** (`specula-gpu` inner renderer interface) + **M6 Part 11b** (anatomical body & creature fixes, silhouettes, surface micro-detail, parametric hair/fur & deterministic mechanics, and **dynamic non-static emotional / truth-vs-deception / expressiveness facial & body animation**) together in one cohesive push.

---

## 1. Repository State & Machine Baseline

- **Branch & Remote:** `main` == `origin/main` at `1861220a` (clean working tree; local/remote `m6-part10` and `m6-fast-gate` branches already merged and deleted).
- **Workspace:** **52** zero-dependency crates, Rust pinned to **`1.100.0`** (`rust-toolchain.toml`, with `wasm32-unknown-unknown` target pinned).
- **Hardware on this laptop:** RTX 4090 Laptop GPU (no Intel iGPU present — `intel_igpu_verified: false` must be recorded honestly; keep structural guards and explicit iGPU triangle/draw/CPU budgets). Vulkan SDK at `C:\VulkanSDK\1.4.363.0` (`Bin\spirv-val.exe`).
- **Fast Gate Baseline (`1861220a`):** single-shot `cargo run -p specula-examen -- gate --all` passes **5,819/5,819** tests (`exit 0`, `70.9 min` cold / `~41–44 min` warm), `repeat-1..5` (`0` flakes), `slow-workers`, `speed` (`47/47`, `63 s`), `clippy` + `clippy-linux` (`0` warnings), debug + release. `tools/examen/src/parallel.rs` caps concurrent test threads at **16** for thermal/RAM stability (`779e89c9`) — do not raise this cap.
- **Hard Rules ([AGENTS.md](../../AGENTS.md)):**
  1. **Zero third-party crates** (`Cargo.lock` workspace packages only; clean-room first-principles Rust; research docs supply facts only, never copied code or datasets).
  2. **Rust-only tooling** (Rule 16 — no new `.py`, `.sh`, `.ps1`; new checks go in `tools/examen`).
  3. **Determinism (F2, Rule 10):** `specula-model`, `specula-exemplaria`, `specula-anim`, `specula-physics`, `specula-shader` are `SIMULATION` crates with identical `clippy.toml` (`BTreeMap`/`BTreeSet`, `specula_core::dmath`, no `HashMap`/wall-clock/threads). Run `cargo clean -p <crate>` if any `clippy.toml` changes.
  4. **No session/share links in commit messages** (Rule 11); **no local absolute paths or CRLF in tracked docs** (enforced by `specula-examen` doc guards).
  5. **Non-tech visual bar:** Real users judge models visually, not by passing geometry tests alone. Every visible change requires real Vulkan PNG captures inspected cold by `sight-skeptic` alongside quantitative numbers.

---

## 2. Approved Scope & Rulings (2026-12-16 — Locked, Do Not Re-Ask)

All four architectural recommendations from the Part 11 / 11b investigation AND the owner's additional expression-animation requirement are **approved and locked**:

1. **Combined Delivery:** Execute **Part 11** and **Part 11b** together on a feature branch (e.g. `m6-part11-11b`) via disjoint parallel lanes (max 4 lanes open at once per [HANDOFF.md](../../HANDOFF.md)), followed by cold `sight-skeptic` visual audits, **2 independent Adversarial Review rounds** (fix after Round 1, re-audit Round 2, fix), and full `cargo run -p specula-examen -- gate --all` before requesting owner merge/push sign-off.
2. **Part 11 (`specula-gpu` Inner Interface):**
   - Refactor inside `crates/specula-gpu` around a clean **`RenderBackend` trait** + **`backend/vulkan/`** split while keeping the single public `Gpu` facade ([lib.rs](../../crates/specula-gpu/src/lib.rs)) unchanged for downstream crates.
   - Share the backend-agnostic `PixelFormat`, pure-CPU `RenderGraph` IR & hazard validator, and CPU frame planner across all backends.
   - Add a cross-OS **`backend/null`** (recording/contract test backend) compiled on Windows, Linux, and macOS so CI and Part 13 test the full `Gpu -> RenderGraph -> RenderBackend` contract with no physical GPU.
   - Write **`docs/design/RENDER_BACKEND.md`** locking the trait boundary, `RenderGraph` IR, and Part 13 Metal / MSL 3.x ABI mapping (building directly on Part 10's locked MSL 3.x contract in [SHADER_LANGUAGE.md](SHADER_LANGUAGE.md)).
3. **Part 11b Base Bodies & Creatures (Direct Upgrade — No Hidden Flag):**
   - **Fix the bodies directly** by upgrading the default `homo_body`, `homo_head`, `homo/manus`, and `BodyPlanData` / creature silhouettes rather than gating polish behind an opt-in flag.
   - Preserve **100%** of Part 4/5 contracts: 4,476-body ANSUR II corpus measurement tolerances, 0 self-intersections / 0 flipped triangles across functional-ROM bends, watertight manifolds (`0` open edges, `0` turned faces), existing rig bone names (new bones are strictly additive/optional), exact ground contact (`y = 0`), gait checks (`footfalls`, `stride`, H10), JSON plan-as-data parity, and realistic/anime/stylised morphs.
   - Intentionally re-pin affected exemplar specimen hashes in [crates/specula-exemplaria/tests/library.rs](../../crates/specula-exemplaria/tests/library.rs) with explicit commit notes (matching Part 6's `p6-fix-fauna` precedent).
4. **Hair & Fur Shading (Leveraging Part 10 `.spesh`):**
   - Pair landmark-anchored parametric hair/fur cards, ribbons, and tapered volumes with a dedicated built-in **`.spesh` anisotropic Marschner/Chiang-inspired hair & fur shading path** (grounded in [B6b-hair-fur-physics-supplement.md](../research/library/B6b-hair-fur-physics-supplement.md) §3: shifted specular lobe, melanin absorption/sheen, crisp alpha-tested/dithered strand cards), compiled to both **SPIR-V 1.6** and **MSL 3.x** via `specula-shader` + `examen shaders`, staying strictly within iGPU budgets and falling back cleanly on LOD2+.
5. **Creature Polish Scope (32+ Kinds Across Shared Engine):**
   - Upgrade the species-agnostic `BodyPlanData` engine ([planum_data.rs](../../crates/specula-model/src/nervus/planum_data.rs)) with true **separated upper/lower jaw lip rings + closed inner oral pocket**, cross-section muscle/contour sculpting ([C11-quadruped-cross-sections.md](../research/library/C11-quadruped-cross-sections.md)), clean deterministic UVs/tangents, procedural micro-detail presets, and parametric fur/mane/tuft anchors.
   - Apply species-tuned silhouette and anatomy polish across **quadrupeds (`18` kinds)**, **humanoids/bipeds (`6` kinds)**, **winged creatures (`4` kinds)**, and **birds (`4` kinds)**.
6. **Dynamic Non-Static Human Expressions, Emotions, Truth/Deception Cues & Expressiveness Spectrum (Owner Expansion, 2026-12-16):**
   - Models must NOT be emotionally static. Build a complete, living, data-driven FACS expression and behavioral animation layer (see §5 below) covering full emotional range (`smiles`, `skepticism`, `anger`, `contempt`, `disgust`, `fear`, `sad`, `surprised`, `suspicious`, `smirk`, `nervous`, `amused`, compounds), **truthful vs. deceptive behavioral tells** (genuine Duchenne vs. non-Duchenne masked smiles, leaked `< 0.5 s` micro-expressions, asymmetric timing, gaze aversion/over-fixation, blink-rate suppression/flurry, subtle lip-press/jaw-tension/micro-head-shake), and an **expressiveness temperament spectrum** ranging from near-static poker-faced (`stoic`/`deadpan`) through `reserved` and `natural` up to richly `animated`/`theatrical` human expression and head/body punctuation.

---

## 3. Part 11 Codebase Findings (`crates/specula-gpu/`)

Total today: **`27,828` LOC across 31 `.rs` files**. Downstream crates ONLY touch `Gpu` in [lib.rs](../../crates/specula-gpu/src/lib.rs) (~60 methods wrapping `gpu::GpuInner`).

| Coupling Tier | LOC | Files | Notes |
|---|---|---|---|
| **0% Vulkan (already portable)** | 4,567 | `atlas.rs` (364), `batch.rs` (523), `material.rs` (354), `shader_abi_tests.rs` (455), `terrain.rs` (863), `tilemap.rs` (310), `vector.rs` (1,698) | Ready to share verbatim. |
| **Thin Vulkan glue (`7–26` `Vk*` refs)** | 6,472 | `gi.rs` (739), `glyphs.rs` (176), `stats.rs` (309), `overlay.rs` (244), `water.rs` (238), `ssao.rs` (164), `loader.rs` (79), `effects.rs` (553), `sprite.rs` (1,007), `timing.rs` (189), `lib.rs` (1,878), `shadow.rs` (787), `post.rs` (438), `heap.rs` (626) | Mostly `VkFormat`, `VkExtent2D`, or thin upload wrappers; decouple via `PixelFormat` + `Extent2D` + backend buffer/image handles. |
| **Vulkan-specific (`74–1,001` `Vk*` refs)** | 16,789 | `vk.rs` (1,742), `device.rs` (1,102), `instance.rs` (452), `swapchain.rs` (635), `descriptors.rs` (286), `stream.rs` (780), `idbuffer.rs` (1,852), `graph.rs` (2,002), `gpu.rs` (2,294), `render.rs` (4,769) | Split `graph.rs` (pure IR + validator vs Vulkan barrier emitter) and `render.rs` (~1.5k CPU frame planner vs ~3.2k `Pipelines` + command recording); move Vulkan code into `backend/vulkan/`. |

**Key Design Anchors for `docs/design/RENDER_BACKEND.md`:**
- `RenderGraph` keeps its exact bounded semantics (`MAX_GRAPH_PASSES = 64`, `MAX_GRAPH_RESOURCES = 64`, `MAX_GRAPH_USES = 256`, `Res`, `Load`, `Access`, `GraphError`, zero-alloc warm frame reuse) using backend-neutral `PixelFormat` and `SyncAccess` enums; Vulkan translates compiled barriers to `vkCmdPipelineBarrier2` and Metal (Part 13) translates pass boundaries to `MTLRenderPassDescriptor` + `MTLFence`/hazard tracking.
- `FrameData`, `DrawRecord`, `build_records`, `FrameScratch`, `FrameShape`, `ContentHint`, `check_frame`, `prepare_frame`, and `declare_frame` move into shared backend-agnostic modules (`frame_plan.rs` / `graph.rs`).
- `RenderBackend` trait exposes the exact lifecycle needed by `Gpu`: device/adapter/system_info, mesh/texture upload & streaming retirements, offscreen targets + async readback + ID buffer coverage, window attach/resize/present, pipeline variant prebuild + custom `.spesh` hot-reload (`ShaderTarget::Spirv` / `ShaderTarget::Msl`), and frame execution.
- `SystemInfo::gpu_backend` and `SystemInfo::shader_target` come dynamically from the active `RenderBackend` (no hardcoded `"vulkan"` / `"spirv-1.6"` in `lib.rs`).
- **Regression bar:** Zero performance or pixel regression on RTX 4090 (all `specula-gpu` tests, `shader_parity` 12/12 scenes, `shader_runtime` 9/9, `shader_sync`, `0` Vulkan validation messages) AND new `backend/null` contract tests passing on Windows and Linux CI (`cargo test --workspace`).

---

## 4. Part 11b Codebase Findings — Bodies, Creatures, Micro-Detail & Hair/Fur

All research data is **already verified and filed** in `docs/research/library/`:
- Bodies & female cross-sections: [B13-female-cross-sections.md](../research/library/B13-female-cross-sections.md), [A13-trunk-sections.md](../research/library/A13-trunk-sections.md), [A14-muscle-thickness.md](../research/library/A14-muscle-thickness.md), [A16-muscle-attachments.md](../research/library/A16-muscle-attachments.md), [R9-A2-muscle-and-fat-shapes.md](../research/library/R9-A2-muscle-and-fat-shapes.md), [R9-A3-surface-at-a-joint.md](../research/library/R9-A3-surface-at-a-joint.md).
- Head, face, hands, ears: [B1-face-measurements.md](../research/library/B1-face-measurements.md), [B9-face-teeth-eye-ear-dimensions.md](../research/library/B9-face-teeth-eye-ear-dimensions.md), [B10-measured-landmarks-hands-feet-trunk.md](../research/library/B10-measured-landmarks-hands-feet-trunk.md), [R9-B1-face-from-measurements.md](../research/library/R9-B1-face-from-measurements.md), [R9-B2-hand-and-nails.md](../research/library/R9-B2-hand-and-nails.md), [R9-B3-ear-as-shape.md](../research/library/R9-B3-ear-as-shape.md).
- Creatures: [C11-quadruped-cross-sections.md](../research/library/C11-quadruped-cross-sections.md), [C1-mammal-proportions.md](../research/library/C1-mammal-proportions.md), [C3-birds.md](../research/library/C3-birds.md), [C8-coat-patterns.md](../research/library/C8-coat-patterns.md).
- Hair & fur: [B6-hair.md](../research/library/B6-hair.md), [B6b-hair-fur-physics-supplement.md](../research/library/B6b-hair-fur-physics-supplement.md), [B7-skin-eye-hair-colour.md](../research/library/B7-skin-eye-hair-colour.md).

### Exact Observed Defects to Fix

1. **Human Bodies ([homo/forma.rs](../../crates/specula-model/src/homo/forma.rs), [homo/manus.rs](../../crates/specula-model/src/homo/manus.rs)):**
   - *Torso & bust:* Currently uses symmetric `superellipse_pt` rings (`TORSO_ROWS = 12`, `COLS = 11`) with crude scalar `bust_amp`/`glute_amp` tweaks. Replace with anatomically contoured torso cross-sections grounded in `B13` (Huang 2017 standing breast anthropometry: SN-N `21.6 cm`, BBW `14.3 cm`, N-IMF `7.5 cm`, BP `10.2 cm`; Wang 2023 MRI inframammary fold at 4th–6th rib level; Marquardt 2025 CT trunk fat by vertebral level T5/T8/T10/L3; Hassler 2021 thigh cross-sections), realistic sternum/pectoral groove, tapered lower ribcage/waist/iliac crest/gluteal fold, clavicle + deltoid cap + scapula shoulder transitions, and quadriceps/hamstring/gastrocnemius limb taper. Hold all 24 corpus measurements across the 4,476-body grid AND keep functional-ROM bends at `0` self-intersections / `0` flipped triangles.
   - *Rest hands:* `manus.rs` / `forma.rs` sets the thumb straight in the palm plane; rotate/sculpt into an anatomically relaxed opposed rest-thumb pose with natural thenar eminence, palmar arch, and clean interdigital webbing (preserving Greiner 1991 link lengths and digit breadths).
   - *Biped walk arm carry (carried from Part 6 handoff):* Fix the ~35–40° A-pose arm abduction carry during biped `walk` in `specula-anim` / `plans/biped.rs` so arms hang and swing naturally at the sides.
2. **Human Head & Face ([homo/caput.rs](../../crates/specula-model/src/homo/caput.rs)):**
   - Currently an 11×17 half-grid where close-ups reveal blocky eye sockets, flat nasal alae/philtrum, simple ear silhouette, and coarse lip/jaw planes.
   - Sculpt cleaner eyelid folds with orbital clearance (zero eyeball poke-through during blink, squint, or wide-eye), defined nasal bridge/tip/alae/nostril recess, philtrum + Cupid's bow + rolled vermilion lips + closed oral cavity, detailed ear helix/antihelix/concha/tragus/lobe (`R9-B3`), cheekbone/zygomatic arch, and smooth mandibular/chin transitions across realistic, anime, and stylised morphs with zero `smooth_angle` creases or turned faces.
3. **Creatures — Separated Upper/Lower Jaw Oral Pocket & Musculature ([planum_data.rs](../../crates/specula-model/src/nervus/planum_data.rs), `crates/specula-exemplaria/src/plans/`):**
   - **Critical existing bug at `planum_data.rs:1778–1789`:** Creature mouths do NOT separate upper and lower lips — they merely pinch `c == split_col` inward on a single continuous tube wall and blend `jaw` weights below it, so opening a creature's mouth stretches one quad strip across the open jaw like taffy.
   - **Fix:** Replace with a true species-agnostic **separated upper lip ring + lower lip ring folding inward into a closed inner oral pocket** (the same manifold technique `caput.rs` uses on humans) so any creature with `mouth` (`wolf`, `lion`, `tiger`, `bear`, `horse`, `crocodile`, `dragon`, `wyvern`, `griffin`, etc.) opens its jaw cleanly with zero wall stretching and zero open edges.
   - **Silhouette & anatomy polish (`C11`):** Add optional cross-section muscle/contour profile fields to `BodyPlanData` (e.g. dorsal spine/withers crest, deep thoracic keel, feline heavy haunch `19.8%` vs fore `15.1%` from Hudson 2011, equine gluteus medius / biceps femoris croup from Payne 2005, canid greyhound shoulder/thigh taper from Williams 2008), refined muzzles/noses, hollowed/shaped pinnae, distinct paw pads/toes/claws/hooves, and natural tapered tails across `quadruped.rs` (18), `biped.rs` (6), `winged.rs` (4), and `bird.rs` (4).
4. **Surface & Material Micro-Detail ([texgraph.rs](../../crates/specula-model/src/texgraph.rs), `style.rs`):**
   - Generate deterministic, seam-clean UVs and MikkTSpace-style/analytic tangent frames on `homo_body`, `homo_head`, and `body_plan` meshes.
   - Add deterministic procedural organic micro-detail presets (`skin`, `fur`, `scales`, `feathers`, `chitin`, `horn_claw`) built on existing `TexGraph` ops (pore/follicle/strand/scale height → normal map, subtle melanin/mottling color variation, roughness modulation, crease AO), controlled by `style.json` with bounded work & texture memory.
5. **Parametric Hair & Fur (`specula-model::pilus` + `.spesh` Hair/Fur Shader):**
   - Build a landmark-anchored deterministic hair & fur generator driven purely by numbers (`style`, `length`, `curl` Loussouarn I–VIII from `B6`/`B6b`, `part`, `whorl` CW/CCW, `density`, `volume`, `melanin`/`pheomelanin` color from `B6b` Chiang/pbrt ranges, `seed`):
     - **Human:** scalp hairstyles (short crop, bob, shoulder-length, long layered, ponytail, bun, curly/coily, anime/stylised chunks), beards/mustaches/stubble (jaw/chin/upper-lip landmarks), directional eyebrows (`B6` Rajput 2021 flow), and upper/lower eyelash strips.
     - **Creatures:** layered manes (lion full mane, horse dorsal crest mane), cheek ruffs, dorsal/shoulder fur tufts, and tail plumes/tufts replacing the inflated `"claw"` neck ring in `quadruped.rs:976`.
   - Enforce explicit **LOD collapse budgets** (card/ribbon count scales cleanly down per LOD while holding silhouette), full **2D `sprite_bake` parity**, and realistic/anime/stylised style morphs.
   - Add a dedicated built-in **`.spesh` hair/fur surface shader** (Marschner/Chiang-inspired shifted anisotropic specular + melanin absorption/backscatter sheen + crisp alpha-tested/dithered strand cards) compiled to SPIR-V 1.6 + MSL 3.x via `examen shaders` (`spirv-val` clean, RaptorLake guards passing).
6. **Deterministic Hair & Fur Mechanics (F2 / F3 — `specula-anim` + `crates/specula`):**
   - Implement a deterministic (`SIMULATION`, zero `HashMap`/wall-clock, `dmath`) Verlet/spring secondary-motion solver (`specula-anim::secondary` / extended `chain`) driven by:
     - parent-bone linear acceleration & head/neck angular velocity,
     - gravity & material stiffness/damping grounded in `B6b` (dry `3.85 GPa` vs wet `1.7 GPa` stiffness ratios, hair-on-hair damping/friction `0.12–0.25`),
     - world wind (`effects_wind`) with deterministic spatial gusting,
     - **head, neck, shoulder, and torso capsule colliders** preventing hair locks, ponytails, capes/manes, and tails from clipping through the body or skull.
   - Output posed hair-chain bone transforms into the **existing GPU skinning stream** (zero new GPU compute pass required; works identically on Vulkan and Part 13 Metal, stays within low-end iGPU CPU/GPU budgets verified via `perf_frame`).

---

## 5. Dynamic Human Expressions, Emotions, Truth/Deception & Temperament Animation (Owner Requirement)

**Existing Baseline:**
- [homo/forma.rs](../../crates/specula-model/src/homo/forma.rs) already supports `expressions: true` adding 10 optional facial bones (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`, `mouth_l/r`, `eye_l/r`) on top of the 19-bone rig (`jaw` = bone 18), for 29 bones total.
- [crates/specula-anim/src/gen/expression.rs](../../crates/specula-anim/src/gen/expression.rs) currently only implements 7 basic symmetric presets (`neutral`, `happy`, `angry`, `surprised`, `sad`, `blink`, `talk`) with uniform envelopes, zero asymmetry, zero deception/truth cues, and zero temperament/expressiveness spectrum.
- Verified research is already in the repo: [B3-facs-expressions.md](../research/library/B3-facs-expressions.md) (30 FACS Action Units, Clark 2020 & CK+ basic emotion rules, Du & Martinez 2015 17 compound expressions, Schutte 2023 mm displacements, da Cruz 2004 & Kwon 2023 brow movement & 86.7% natural asymmetry, Schmidt 2009 deliberate vs. spontaneous onset timing, Yan 2013 `< 500 ms` micro-expressions), [B4-visemes.md](../research/library/B4-visemes.md), and [B5-eyes.md](../research/library/B5-eyes.md).

**Target Architecture (Deterministic F2, Backward-Compatible):**
1. **Richer Expressive Facial Articulation (Additive, Backward-Compatible):**
   - Keep `expressions: false` = 19 bones and `expressions: true` compatible with existing 29-bone clips, while refining skin weights on the polished `caput` mesh and optionally expanding expressive facial bones (still well inside `MAX_BONES`) where needed so nuanced FACS AUs read unmistakably up close: e.g., **inner vs. outer brow** (`brow_in_l/r`, `brow_out_l/r` for AU1 vs AU2 vs AU4 furrow vs unilateral skepticism!), **upper & lower eyelids** (AU5 wide-eye, AU7 lid-tighten/squint, AU45 blink, AU46 wink), **nose/upper-lip** (AU9 disgust scrunch, AU10 sneer), **lip corners + upper/lower lip + chin** (AU12 smile, AU14 unilateral smirk/contempt, AU15 frown, AU17 chin-raise/doubt, AU23/24 tense lip press), plus **eyeballs** (`eye_l/r`) and **head/neck micro-punctuation** (`head`, `neck`). Graceful fallback when a rig has fewer facial bones.
2. **Full Emotional & Compound FACS Repertoire (Symmetric + Asymmetric):**
   - Basic & social emotions: `neutral`, `happy` (genuine **Duchenne** AU6+AU12), `polite_smile` (non-Duchenne AU12-only), `smirk` (unilateral AU12+AU14), `skeptical` (unilateral brow raise AU2 + contralateral AU4 + AU7 squint + subtle head tilt + lip press/side-pull), `contempt` (unilateral AU14 dimpler + slight upper-lip lift), `angry` (AU4+5/7+23/24+17), `disgust` (AU9+10+17), `fear` (AU1+2+4+5+20+25), `sad` (AU1+4+15+41), `surprised` (AU1+2+5+26), `suspicious` (AU4+7+23/24 + gaze scan), `amused`, `nervous`, `focused`, `blink`, `wink`, `talk`.
   - Compound & blended expressions (`B3` Table 3 — e.g. `happily_surprised`, `sadly_angry`, `fearfully_surprised`, `angrily_disgusted`, or arbitrary weighted AU/emotion mixes) with smooth asymmetric onset/apex/offset curves and natural left/right slight phase & amplitude asymmetry (`Kwon 2023`: 86.7% asymmetric in real humans).
3. **Truthfulness vs. Deception Behavioral Cues (Data-Driven Delivery Modifiers):**
   - Expose explicit, composable delivery parameters (`veracity` / `delivery`: `sincere` | `guarded` | `deceptive`, plus optional `concealed_emotion` + `tell_intensity: 0.0..=1.0`, `seed`):
     - **`sincere` (truthful):** synchronized Duchenne eye/cheek involvement (AU6+12), spontaneous timing (`~0.60 s` smile / `~0.74 s` brow onset, Schmidt 2009), steady natural eye contact with relaxed blink cadence (`B5`), coherent head nods aligned with speech beats.
     - **`deceptive` (lying / concealing):** deterministic, tunable subtle behavioral tells grounded in `B3`/`B5`:
       - *Masked / non-Duchenne smile:* faster deliberate lip pull (`~0.54 s`, AU12) lacking AU6 orbicularis oculi engagement and dropping off more abruptly.
       - *Leaked micro-expressions (Yan 2013, `B3` Table 5):* brief `< 0.50 s` (`0.08–0.24 s` onset, `0.25–0.42 s` total) flashes of `concealed_emotion` (e.g., `fear`, `nervous`, `contempt`, `smirk` duping-delight, `angry`) breaking through a `neutral` or `polite_smile` mask at deterministic seeded moments.
       - *Gaze & blink tells:* subtle brief oblique gaze aversion (`eye_l`/`eye_r` saccade) or overly rigid stare, temporary blink suppression followed by a short post-statement double-blink recovery (`AU45`).
       - *Micro-tension & incongruence:* subtle lip compression (AU23/24), unilateral corner tension (AU14), slight jaw clench/chin raise (AU17), or subtle discordant micro-head-shake/stiff neck.
     - **`guarded`:** restrained facial amplitude, delayed reactions, tighter lip tension, slower careful gaze shifts (useful for characters hiding feelings without actively lying).
4. **Expressiveness / Temperament Spectrum (Static/Stoic → Highly Animated):**
   - Every character or clip supports an explicit `expressiveness` scale (`0.0..=1.5`) and named presets:
     - `static` / `stoic` (`0.0–0.25`): deadpan/poker-faced (minimal macro movement; tiny blinks & subtle eye shifts only).
     - `reserved` (`0.40–0.60`): subtle controlled micro-expressions, low head motion.
     - `natural` (`0.85–1.05`): living non-static human baseline — automatic micro-life (natural asymmetric blinks, micro-saccades, soft breathing, gentle head micro-sway, organic expression transitions).
     - `animated` / `theatrical` (`1.20–1.50`): expressive brows/cheeks/mouth, active head nods & tilts synchronized with speech emphasis (`talk` / `lip_flap`), lively gaze tracking, and upper-body/shoulder punctuation.
5. **Runtime & Dialogue Integration:**
   - Support both baked deterministic animation clips (`specula-anim` `expression` generator & `anim_set` JSON) AND a lightweight deterministic runtime facial-expression / micro-life / speech-sync controller (`specula-anim` + `crates/specula` wiring, connecting cleanly to Part 6's `caption.lip_flap` / dialogue mood metadata without breaking any existing `world_hash` or replay!).

---

## 6. Recommended Execution Plan (4 Disjoint Lanes)

1. **Phase 0 — Branch & Design Texts First ("Text first" rule):**
   - Branch `m6-part11-11b` from `main` (`1861220a`).
   - Author concise, exact specs: `docs/design/RENDER_BACKEND.md` (Part 11) and `docs/design/ANATOMY_HAIR_EXPRESSIONS.md` (Part 11b).
2. **Phase 1 — Parallel Build (4 Disjoint Lanes via `/teamwork`):**
   - **Lane A (`specula-gpu` + `specula-shader` — Part 11 + Hair Shader):** `RenderBackend` trait, pure-CPU `RenderGraph` IR + frame planner, `backend/vulkan/`, cross-OS `backend/null` contract test suite, dynamic `SystemInfo`, plus built-in `.spesh` anisotropic hair/fur surface shader + `examen shaders` sync & RTX 4090 parity.
   - **Lane B (`specula-model` Human — Part 11b Bodies, Heads, Hands, Micro-Detail & Expression Rig):** `homo/forma.rs` (B13 torso/bust/limb musculature), `homo/caput.rs` (refined close-up head/face/ears/eyelids + zero eyeball poke-through), `homo/manus.rs` (relaxed opposed rest-thumb), deterministic UVs/tangents + `texgraph` organic micro-detail presets, enhanced optional facial expression rig/weights, 4,476-body corpus & 0-ix bend tests.
   - **Lane C (`specula-model` Creatures & Hair + `specula-exemplaria` — Part 11b):** `planum_data.rs` true separated upper/lower jaw lip rings + closed oral pocket + C11 musculature contours + UVs/tangents, species polish across `quadruped` (18), `biped` (6), `winged` (4), `bird` (4) + re-pinned hashes in `library.rs`, and `specula-model::pilus` landmark-anchored parametric hair/beard/brow/lash/mane/tuft generator + 2D `sprite_bake` + LOD collapse budgets.
   - **Lane D (`specula-anim` + `crates/specula` — Part 11b Expressions, Deception/Temperament & Hair Mechanics):** Rich FACS emotional/compound/asymmetric expression generator + truth/deception micro-expression/gaze/blink tells + expressiveness spectrum (`stoic`..`theatrical`) + living non-static idle/speech layering + biped walk arm-carry fix + deterministic Verlet/spring hair/fur secondary-motion solver (`effects_wind` + head/neck/shoulder capsule collision), wired into `crates/specula` runtime & MCP tools + `perf_frame` budget proof.
3. **Phase 2 — Visual `sight-skeptic` Capture Suite (Mandatory!):**
   - Capture & inspect real RTX 4090 Vulkan renders cold via `sight-skeptic`:
     - Male & female human turnarounds (realistic + anime + stylised), close-ups of torso/shoulders, hands (relaxed thumb), and face/ears.
     - Parametric hairstyles, beards, brows/lashes (straight, wavy, curly/coily, ponytail, anime) at LOD0/LOD1/LOD2 + 2D sprite sheet.
     - Expression filmstrips: genuine Duchenne smile vs. polite/deceptive masked smile, leaked micro-expression frames, skepticism, anger, disgust, fear, contempt, plus `stoic` vs. `natural` vs. `animated` side-by-side comparison.
     - Creatures: wolf, lion (new layered mane!), horse, tiger, bear, eagle, dragon — including **open-mouth close-ups** proving zero wall stretching.
     - Hair/fur wind & head-turn motion filmstrip proving smooth secondary motion with zero skull/shoulder clipping and iGPU budget compliance.
4. **Phase 3 — 2 Independent Adversarial Review Rounds + Final Full Gate:**
   - Round 1 (fresh Reviewer + Challenger) → fix all findings → Round 2 (fresh Reviewer + Challenger) → fix all findings.
   - Run single-shot `cargo run -p specula-examen -- gate --all` + relevant `examen live` checks (`anim_check`, `model_gallery`, `sprite_check`, `toolscope_check`, etc.).
   - Write `docs/design/PART11_EXIT.md` and `docs/design/PART11B_EXIT.md`, update `docs/ROADMAP.md` and `HANDOFF.md`, and report to the owner for merge/push approval.
