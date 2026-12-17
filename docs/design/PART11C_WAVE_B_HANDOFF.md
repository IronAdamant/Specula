# M6 Part 11c (Wave B) — Handoff to Next Agent

> **Held since 2026-12-16 (note added 2026-12-17).** The owner put a mend of the models, faces and
> bodies before Wave B: "this needs to be fixed before we can move to wave B". Read
> [HANDOFF.md](../../HANDOFF.md), "Right now", first. Nothing below starts until that mend is accepted.

**Date:** 2026-12-16  
**Branch:** `m6-part11c` (branched off `main` at `0bb22c37c7a547eb7a4fd40404c9c0b01a91df4f`)  
**Wave A Final Code Commit:** `daa62ee4ceccb8acbd0df7c8f26c627bd6c0c361`  
**Status:** **Wave A COMPLETE, visually verified (`sight-skeptic` Pass 3 `GO`, `0` P0s), adversarially reviewed, and archived in `docs/gallery/`. Wave B NOT STARTED — paused cleanly on owner request.**

---

## 1. Read First & Branch Safety

Before editing any file, read:
1. [AGENTS.md](../../AGENTS.md) (all 16 hard rules, especially zero third-party crates, Rust-only tooling, F2 determinism lints, `write_policy`, `authority::access`, `toolscope.rs`, `disk_guard`, `engine_thread_guard`, and no session/share links in commits).
2. [HANDOFF.md](../../HANDOFF.md) (keep strictly `< 60 KB`; rotate superseded day blocks verbatim into `HANDOFF_HISTORY.md`).
3. [REALISM_SIGHT_HANDLES.md](REALISM_SIGHT_HANDLES.md) (locked Wave A spec — already implemented).
4. [LIVING_CHARACTERS_FOUNDATIONS.md](LIVING_CHARACTERS_FOUNDATIONS.md) (locked Wave B spec — **your implementation blueprint**).

> **Branch safety rule:** Do **not** reset, amend, force-push, or squash existing Wave A commits (`c46a5d0e`..`daa62ee4` + this checkpoint commit). Build Wave B strictly on top of the current `m6-part11c` `HEAD` (or in disjoint git worktrees branched from `m6-part11c` `HEAD` and merged back into `m6-part11c`). Never merge into `main` or push to `origin` until the owner explicitly approves after full `examen gate --all`.

---

## 2. Locked Owner Rulings (2026-12-16 — All 7 Confirmed as Option A)

Do not re-open these decisions; all 7 were explicitly confirmed by the owner:

| # | Area | Locked Decision (Option A) | Status |
|---|---|---|---|
| 1 | Articulated Hand Rig (Pillar 7 prereq) | Full **15 bones/hand** (`+30` bones -> **71 total** with `expressions_full`), opt-in via `hands: true`; existing 19/29/41 rigs preserved bit-for-bit. | **Done (Wave A)** |
| 2 | Hybrid Surface Detail (Pillar 3) | `surface_tier: "auto" \| "parts" \| "atlas"` (`auto` -> `512²` procedural atlas on discrete GPUs like RTX 4090, `256²` `parts` on iGPU/virtual; explicit `atlas` `512²`/`1024²` always available, content-hashed). | **Done (Wave A)** |
| 3 | Fine Facial Knobs (Pillar 2) | Expose all **36** fine `facies::Face::table()` knobs alongside the 14 macro shorthands on `homo_body` and `homo_head`, generated from single-source `specula_model::knobs` with round-trip `driven_by` tests. | **Done (Wave A)** |
| 4 | Under-Garment Skin Masking (Pillar 5) | Post-LOD anatomical zone-partitioned body `Part`s + runtime `Entity.hidden_zones: u32` (1–2 ring hem/collar inset margin) + shared host bone-palette drawing (`Entity.skin_host`), preserving `open_edges == 0` and enabling instant runtime outfit swapping. | **Zone tags done (Wave A); runtime + `vestis` in Wave B** |
| 5 | Look Ledger (Pillar 4) | Launch-only `--look-ledger DIR` (namespaced `<DIR>/<project_slug>/`), default gitignored `<project>/.specula/look_ledger`, auto-save on `studio_sheet`/`studio_check`/`studio_stage` & gallery picks (SHA-256 deduped, `ledger: "off"` opt-out), `2048 MiB` cap refusing writes with `ledger_purge` suggestion (`dry_run: true`, `keep_pinned: true`). | **Wave B** |
| 6 | Character DNA & Style Envelope (Pillar 6) | `FileKind::CharacterDna` (`assets/characters/<id>.dna.json`, ANSUR II `17..=58` + explicit `child`/`teen`/`elder` proportion curves, `exemplar_take` `create_dna`), optional `[envelope]` in `style.toml` (Oklab chroma + HSV saturation, CPU+GPU silhouette sharpness, anatomy/roughness/metallic/render-tier, default `None`). | **Wave B** |
| 7 | Two-Wave Delivery | Wave A -> visual showcase & review (**done**) -> Wave B -> visual showcase, cold `sight-skeptic`, 2 Adversarial Review rounds, full `examen gate --all` -> merge/push sign-off. | **Paused between Wave A & Wave B** |

---

## 3. Wave A Completed State & Verification Receipts

### 3.1 Implemented in Wave A (`c46a5d0e` .. `daa62ee4`)
- **GPU & `.spesh` Shaders (`specula-gpu`, `specula-shader`, `crates/specula/src/models.rs`):**
  - Zero-extra-sampler Skin SSS wrap + specular dual-lobe + NaN-guarded `skin_light` + ORM AO (`mr.r`) in `mesh_frag.spesh` (`60/60` compiled `.spv` in sync).
  - Alpha-tested layered strand hair/fur card shading in `hair_frag.spesh` with baked `card_ao` (`mr.r`), roughness scaling (`preset.roughness / 0.37` so matte black Afro stays dark), and smooth crown-meridian `t_crown` anime angel-ring band.
  - Non-tiling UV atlases and hair strand cards bound with `ClampToEdge` (no wrap-edge floating dashes); `PartMaterial::specular` wired to `textured_look`.
  - Adapter-tier `SurfaceTier` dispatch (`auto` -> `atlas` on discrete GPU, `parts` on iGPU/virtual).
- **Procedural Anatomical UV-Atlas Baker & Hair/Fur Cards (`specula-model`):**
  - `atlas_bake.rs` + `atlas_bake/layers.rs`: deterministic CPU UV-atlas baking for human skin/subsurface/pores/freckles/blush/iris-sclera/ORM AO and creature fur/feather/scale coats.
  - Deferred post-ops/post-paint baking (`PendingAtlas` + `bake_pending_atlases` in `recipe.rs`) with pre-bake work & `MAX_MODEL_GPU_BYTES` budgets, content-hashed material keys, host `part.ops` anchor transform, `include` `pilus_chains` merging, topology-change `tri_uvs` invalidation, and `skin_opted_out` opt-out.
  - `homo/forma.rs`: V-flipped `map_head_uv` preventing neck-collar UV overwrite; `nervus/planum_data.rs`: disjoint UV bands per creature branch/cap/digit (zero wingtip/limb UV bleed).
  - `pilus.rs` + `texgraph.rs`: layered alpha-tested strand hair cards + creature fur fringe cards (`coat_fringe`), skipped `pilus` chains folded cleanly back to host bones.
- **Shared Wave B Foundations Already Landed in `specula-model` & `specula-anim`:**
  - `ModelLandmark` table & `AnatomyFacts` persisted on `ModelExtras` (ready for Pillar 5 garments, Pillar 6 DNA/envelope, Pillar 7 Gaze/Grip/Mount).
  - Anatomical zone tags on `homo/forma.rs` and `nervus/planum_data.rs` (ready for Pillar 5 post-LOD zone `Part` partitioning and `hidden_zones`).
  - Full 71-bone articulated hand rig (`15` bones/hand: `thumb_1..3`, `index/middle/ring/pinky_1..3`, opt-in `hands: true`; 19/29/41 bit-for-bit preserved) + `manus` skinning.
  - Single-source `specula_model::knobs` exposing all 36 `facies::Face::table()` fine knobs + 14 macro shorthands on `homo_body` and `homo_head`.
- **Sight, Semantic Map Zoom, Proximus Anomalies & `driven_by` Handles (`specula-model::nervus`, `crates/specula/src/nodes_view/`):**
  - Unified `sight_nodes` on `nervus::inspect`, Semantic Map Zoom levels `L0..L3` + region table, pure-CPU `nervus::anomalies` (eye occlusion, organic sharp-crease, limb clearance, silhouette checks) + `auto_closeups`, and round-trip-tested `driven_by` knob hints.

### 3.2 Wave A Verification Receipts (Verified on `daa62ee4`, `rustc 1.100.0`, RTX 4090 Laptop GPU)
- `cargo run -p specula-examen -- shaders --check --external-val`: **60/60 ok, external-val 60/60**.
- `cargo clippy -p specula-model -p specula-gpu -p specula-exemplaria -p specula --all-targets -- -Dwarnings`: **0 warnings**.
- `cargo test -p specula-model -p specula-gpu -p specula-exemplaria --lib`: **765/765 passed** (plus `atlas_bake` 3/3, `style` 8/8, `forma` 4/4, `nodes_view` 53/53).
- `cargo test -p specula --test part11c_wave_a_captures -- --nocapture --test-threads=1`: **2/2 passed** (`validation: true`, `vulkan_validation_errors: 0`, `frames_captured: 31`, RTX 4090 Laptop GPU).
- **Cold `sight-skeptic` Pass 3:** **`GO` (`0` P0 blockers)** across all 5 Wave A showcase sheets.
- **Adversarial Code Review (Wave A):** all 4 P0, 11 P1, and 6 P2 findings fixed and committed in `daa62ee4`.
- **Archived Historical Showcase:** [docs/gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/entry.json](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/entry.json) (5 sheets in [docs/gallery/README.md](../gallery/README.md); full-resolution PNGs + `WAVE_A_SUMMARY.json` in gitignored `gallery-full/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/`).

### 3.3 Honest Visual P1/P2 Polish Backlog & Limits (Non-Blocking, Fix Opportunistically or in Wave B Polish)
- **P1s noted by cold `sight-skeptic` Pass 3:**
  1. Female Bob & Long Blonde front hair locks partially occlude one eye; Male `ShortCrop` crown reads slightly shingled; macro eyelashes slightly sparse.
  2. Anime SDF cheekbone hollows cast slightly gaunt cheek shadows and upper-left cel band breaks slightly across steep locks.
  3. Wolf `coat_fringe` reads subtle (a few pale neck flecks + tail-tip dot).
  4. `auto_closeups` quarter-scale oblique eyes sub-tile crowds labels and crown anomaly sub-tile has low-contrast red text.
- **P2s:** base SDF human pelvis/groin cut & tubular calves; slight palm-web crease & thumb-base fold on 71-bone hand; spindly quadruped legs / flat eagle wing slabs; Sheet 05 clay-vs-color styling mismatch between Tiles 1–2 and 3–4.
- **Hardware limit:** `intel_igpu_verified: false` (no Intel iGPU present on this RTX 4090 laptop; structural RaptorLake shader guards hold across all `60/60` shaders).

---

## 4. Wave B Execution Plan (4 Disjoint Lanes -> Cross-Lane Integration)

Follow [LIVING_CHARACTERS_FOUNDATIONS.md](LIVING_CHARACTERS_FOUNDATIONS.md) strictly. Keep at most **4 parallel lanes**, each in its own worktree off `m6-part11c` `HEAD`. To eliminate merge conflicts across shared engine registration files (`crates/specula/src/world.rs`, `authority.rs`, `toolscope.rs`, `toolkits.rs`, `write_policy.rs`, `models.rs`, `lib.rs`), build the pure crate cores + standalone `crates/specula/src/<module>.rs` handlers inside the 4 lanes, and perform minimal shared-file registration wiring cleanly during cross-lane integration (or assign exact non-overlapping insertion points):

### Lane B1 — `garments-secondary` (Pillar 5: Parametric Clothing, Gear, Skin Masking & Live Secondary Motion)
- **Primary crates/files:**
  - `crates/specula-model/src/vestis.rs` (new; wired into `recipe.rs` `"op": "garment"` + post-LOD zone `Part` partitioning using Wave A's `zone_bit: Option<u8>` on `mesh::Part`).
  - `crates/specula-anim/src/secondary.rs` (`MAX_SECONDARY_BONES = 64`, cloth/leather stiffness presets `linen`/`heavy_wool`/`leather`/`cape`, `SecondaryAnchor::TwoPoint` catenary/PBD rein solver).
  - `crates/specula/src/models.rs` (or helper module for integration): `GpuPart.zone_bit`, `Entity.hidden_zones: u32` + `Entity.skin_host: Option<u64>` shared bone-palette drawing, live deterministic `SecondaryChainSolver` presentation pass (`N = 24` fixed `dt = 1/60 s` pre-roll on random-access jumps, `0` `world_hash` drift).
- **Must prove:**
  - Human presets (`tunic`, `shirt`, `jacket`, `trousers`, `boots`, `gloves` on 71-bone hands, bridged `robe_skirt`, rigid `cuirass`/`pauldron`/`belt`/`cloak`) fit P5/P50/P95/anime with `open_edge_count() == 0`, valid `bend.rs` volume, and zero skin poke-through under masked zones.
  - Creature equestrian/utility gear (`saddle` emitting `saddle.seat`, `saddle.pommel`, `saddle.stirrup_l`, `saddle.stirrup_r`; `bridle` emitting `bridle.bit_l/r`, `bridle.rein_l/r`; `collar`/`saddlebag`) fits across horse & quadruped seeds.

### Lane B2 — `look-ledger` (Pillar 4: Compaction-Proof Auto-Saved Look Ledger & Mathematical Slot Mixing)
- **Primary crates/files:**
  - `crates/specula-gustus/src/ledger.rs` (new, `#![forbid(unsafe_code)]`, `SIMULATION`-clean: `BTreeMap` + `dmath` only): `LookSlots` (`body`, `head`, `hair`, `expression`, `palette`, forward-compatible `garments`/`props`), `extract_slots`/`apply_slots` (keeping `rig.homo`/`rig.body_plan`/`pilus` synchronized), `mix_looks` (`graft` + normalized convex `blend` in Oklab for colours, L2-clamped corpus traits `< 2.5`, BMI-clamped weight, DNA lock guard), and `slot.<slot>.<field>` target in `specula-gustus::space::Target`.
  - `crates/specula/src/disk.rs`: `Category::LookLedger` (`look_ledger_mb` default `2048 MiB`, never silently auto-pruned, returns structured `Limit` error suggesting `ledger_purge`) + crash-safe `disk::book().write_atomic(...)`.
  - `crates/specula/src/ledger.rs` (new): `--look-ledger DIR` (`<DIR>/<project_slug>/`, default gitignored `<project>/.specula/look_ledger`), OS SHA-256 deduplication (`specula_sys::digest::sha256`), `scrub_roots` & `ratelimit::is_disk_write_call`, caller/worker-thread-only I/O, auto-save hooks in `studio.rs::encode_and_save` and `taste.rs::taste_decide` (`ledger: "off"` opt-out), compact `<= 600`-char `look_ledger` summary in `agent_hello`, and MCP tools `ledger_list`, `ledger_get`, `ledger_pin`, `ledger_mix` (`write_policy::Rule::Project`), `ledger_purge` (Lead/Owner-gated, `dry_run: true`, `keep_pinned: true`).
- **Must prove:** `disk_guard`, `engine_thread_guard`, `remote_path_guard`, `write_policy_guard`, `authority::access`, `toolscope`, crash-safe atomic writes, deterministic Oklab/convex mixing, and DNA lock refusal without `unlock_dna: true`.

### Lane B3 — `dna-envelope` (Pillar 6: Project-Level Character DNA & World Style Envelope)
- **Primary crates/files:**
  - `crates/specula-studio/src/dna.rs` (new): `CharacterDna` (`specula.character_dna.v1`, `canonical_bytes()` with `dmath`, ANSUR II `17..=58` + explicit `child`/`teen`/`elder` proportion curves, `dna_identity_hash`, `dna_body_proportions`, `dna_face_proportions`, `dna_pigment`).
  - `crates/specula-studio/src/rules.rs`, `facts.rs`, `critique.rs`, `records.rs`: optional `[envelope]` + `[[envelope.override]]` (`heads_in_stature`, `eye_to_head_ratio`, `eye_height_ratio`, `roughness`, `metallic`, Oklab `chroma` + HSV `saturation`, CPU `form.rs` + GPU `shape.rs` `silhouette_sharpness`, `render_tier`, `allow`), extended `MaterialFact`, `CheckInputs` DNA digest, all findings registered in `critique::PASSES`, and `EnvelopeRules::default()` = `0` active checks.
  - `crates/specula/src/project_kinds.rs` + `exemplar` tool handler: `FileKind::CharacterDna` (`assets/characters/<id>.dna.json`), `[envelope]` validation on `project_write`, optional `"dna": "<id>"` on recipes, `exemplar_take` `create_dna` option, OS SHA-256 `identity_hash`.
- **Must prove:** `every_sepulcra_recipe_keeps_the_style_rules`, `every_check_has_a_pass`, DNA drift detection + `CheckInputs` receipt invalidation, and child/teen/elder + ANSUR II curve invariants.

### Lane B4 — `ik-interactions` (Pillar 7: Landmark-to-Landmark IK Interaction Contracts)
- **Primary crates/files:**
  - `crates/specula-anim/src/interact.rs` (new, `SIMULATION`-clean: `BTreeMap`/`BTreeSet` + `dmath` only): `SocketBind`, `InteractionContract` (`Gaze`, `Grip`, `Mount`, capped at `MAX_ENTITY_INTERACTIONS = 8`), Kahn's topological sort breaking ties by ascending `Entity::id` + 2-pass deterministic mutual-gaze convergence, unified post-pose order (`GraphPlayer -> Mount -> Grip (oriented 2-bone arm + 15-bone opposed-thumb wrap) -> FacialController -> Unified Gaze (chest/neck/head world-up + per-eye vergence ±25°/±18° + eyelid follow) -> SecondaryChainSolver`), extended `IkReport` in `play.rs`.
  - `crates/specula-anim/src/checks.rs` + `crates/specula/src/anim_tools.rs`: `anim_check { entity, interactions: true, sample_hz, duration_s }` off the engine thread reporting `gaze_angle_deg` (`<= 1.5°`), `gaze_miss_mm`, `eyelid_clearance_mm` (`>= 0.8 mm`), `"out_of_cone"`, `grip_contact_mm` (`<= 4.0 mm`), `grip_thumb_wrap_mm` (`<= 4.0 mm`), `grip_penetration_mm` (`<= 2.0 mm`), `mount_seat_mm` (`<= 6.0 mm`), `mount_stirrup_l/r_mm` (`<= 8.0 mm`), `mount_rein_l/r_mm` (`<= 8.0 mm`).
  - `crates/specula/src/world.rs` + `write_policy.rs` + `anim_tools.rs`: optional `Entity.parent_socket` & `Entity.interactions` (hashed in `Entity::hash_into` only when `Some`/non-empty for 100% backward-compatible `world_hash`, serialized in `.specsave`), `anim_interact` & `anim_interact_clear` MCP tools (`write_policy::Rule::World`, `authority::access`, `toolscope.rs`, `toolkits.rs`).
- **Must prove:** `0` `world_hash` drift when unused, bit-identical mutual-gaze convergence across thread counts, all mm/deg tolerances passing on P5 & P95 riders on different horse seeds, opposed-thumb wrap on 71-bone hands, and simultaneous FACS deception tells + mutual eye contact.

---

## 5. Wave B Integration, Visual Review, Adversarial Review & Exit Protocol

After merging Lanes B1–B4 into `m6-part11c` and verifying cross-lane tests + clippy:
1. **RTX 4090 Wave B Visual Showcase (`crates/specula/tests/part11c_wave_b_captures`):**
   Capture with Vulkan validation enabled (`validation: true`, `0` errors):
   - Parametric clothing/armor on P5/P50/P95/anime humans (walk & bend with zero skin poke-through + runtime outfit swap + live wind-blown hair & cloak),
   - Horse with parametric `saddle` + `bridle` + 2-endpoint `reins` + **P5 and P95** human riders seated cleanly with feet in stirrups and hands gripping reins across gait frames,
   - Two characters in mutual eye contact playing truthful/deceptive expressions while one grips a sword/cup with full 15-bone opposed-thumb wrap,
   - Look Ledger slot-mixed before/after sheet (`body A + head B + hair C + palette D`).
2. **Cold `sight-skeptic` Visual Inspection:** give the rendered sheets + numeric `anim_check`/`studio_check` facts to a fresh reviewer that did not author the code; fix every P0 and re-capture until `GO`.
3. **Two Independent Adversarial Review Rounds:** run Round 1 (code + determinism + security/write-policy/disk-guard + math/anatomy), fix every P0/P1 finding and commit; run Round 2 with fresh eyes, fix every finding and commit.
4. **Archive Wave B Showcase & Write Exit Docs:**
   - Archive Wave B showcase sheets via `python scripts/gallery.py add ...` + `python scripts/gallery.py check`.
   - Write `docs/design/PART11C_EXIT.md`, update [docs/ROADMAP.md](../ROADMAP.md), and rotate [HANDOFF.md](../../HANDOFF.md) (staying strictly `< 60 KB`).
5. **Final Gate (`commit, then gate`):**
   - Run `cargo run -p specula-examen -- shaders --check --external-val` (if any `.spesh` changed).
   - Run single-shot **`cargo run -p specula-examen -- gate --all`** + relevant `examen live` checks (`anim_check`, `model_gallery`, `toolscope_check`, `form_sheet_check`, `studio_check`).
   - Report exact receipts and **stop for owner sign-off** before merging `m6-part11c` into `main` or pushing to `origin`.

---

## 6. Hard Rules & Machine Gotchas (Windows / RTX 4090)

- **Zero third-party crates** (`Cargo.lock` workspace packages only; `zero_dep.rs` enforces it).
- **Rust-only tooling** (`AGENTS.md` Rule 16): no new Python/PowerShell/shell scripts. (Existing `scripts/gallery.py` is already in repo and used for gallery archiving.)
- **Pinned Rust (`rust-toolchain.toml` = `1.100.0`):** never pass `+toolchain` or override `RUSTUP_TOOLCHAIN`.
- **F2 determinism lints:** simulation crates (`specula-model`, `specula-anim`, `specula-gustus`, `specula-studio`, etc. — check `crates/specula/tests/determinism_lints.rs`) forbid `HashMap`/`HashSet`, platform float trig/rounding (use `specula_core::dmath`), wall-clock time, and threads. After any `clippy.toml` change, run `cargo clean -p <crate>` first.
- **Parallel build hygiene:** set `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=2` when running parallel worktree builds to avoid thermal/RAM spikes.
- **Vulkan SDK path:** `C:\VulkanSDK\1.4.363.0\Bin\spirv-val.exe` (`VULKAN_SDK` may not be set in shell).
- **No session or share links in commit messages** (`AGENTS.md` Rule 11; CI `commit-messages` rejects them).
- **Honesty:** never claim Intel iGPU verification on this RTX 4090 laptop (`intel_igpu_verified: false`).
