# Part 11c's exit verification & visual showcase (2026-12-19)

Verification record and visual showcase for ROADMAP M6 Part 11c,
"Visual realism & 7 long-term agent/character foundations"
([LIVING_CHARACTERS_FOUNDATIONS.md](LIVING_CHARACTERS_FOUNDATIONS.md),
[PART11C_WAVE_B_HANDOFF.md](PART11C_WAVE_B_HANDOFF.md)), developed on `m6-part11c`
across **Wave A** (surface realism, 71-bone hands, 36 fine knobs, semantic zoom, anomaly triggers, `driven_by`),
the owner-ordered **Form Mend** (human trunk/silhouette, quadruped form, `pilus` solid-`massa` hair, and `tools/tabula`),
and **Wave B** (Lanes B1–B4 + cross-lane engine wiring), verified on real **NVIDIA GeForce RTX 4090 Laptop GPU**
Vulkan renders with `vulkan_validation_enabled: true` and **`0` Vulkan validation errors** (`rustc 1.100.0`).

> **Scope & honesty note:** Part 11c builds directly on the archived Part 11b mathematical baseline
> ([PART11B_EXIT.md](PART11B_EXIT.md)). All discrete-GPU visual captures and Vulkan validation audits ran on an
> RTX 4090 Laptop GPU; **`intel_igpu_verified: false`** (no Intel iGPU on this machine; structural RaptorLake
> `.spesh` shader guards, adapter-tier `SurfaceTier::Auto` fallback to lightweight `parts` on integrated GPUs,
> and explicit triangle/CPU budgets hold).

---

## A. Wave B Visual Showcase (4 RTX 4090 Vulkan Sheets, `20` Frames, `0` Validation Errors)

Full-size PNG originals are preserved locally in gitignored `gallery-full/`; 640 px thumbnails live in
[docs/gallery/README.md](../gallery/README.md)
(`2026-12-19-m6-part-11c-wave-b-parametric-garments-horse-tac`), captured by
`crates/specula/tests/part11c_wave_b_captures.rs`.

### 1. Parametric Clothing & Armor (P5 / P50 / P95 / Anime), Live `skin_host` Swap & Wind
![Wave B 01 Parametric garments armor wind swap](../gallery/2026-12-19-m6-part-11c-wave-b-parametric-garments-horse-tac/01-wave-b-01-garments-armor-wind-swap.jpg)

### 2. Horse Parametric `saddle` + `bridle` + 2-Point Catenary `reins` with P5 & P95 Mounted Riders
![Wave B 02 Horse tack P5 P95 riders](../gallery/2026-12-19-m6-part-11c-wave-b-parametric-garments-horse-tac/02-wave-b-02-horse-tack-p5-p95-riders.jpg)

### 3. Mutual Eye Contact (`0.0°` Error), Truthful/Deceptive FACS & 15-Bone Opposed-Thumb Sword Grip
![Wave B 03 Mutual gaze FACS sword grip](../gallery/2026-12-19-m6-part-11c-wave-b-parametric-garments-horse-tac/03-wave-b-03-mutual-gaze-facs-sword-grip.jpg)

### 4. Compaction-Proof Look Ledger Auto-Save & Mathematical Slot Mixing (`body A + head B + hair C + palette D`)
![Wave B 04 Look Ledger slot mixing](../gallery/2026-12-19-m6-part-11c-wave-b-parametric-garments-horse-tac/04-wave-b-04-look-ledger-slot-mixing.jpg)

---

## B. Wave A Visual Showcase (5 RTX 4090 Vulkan Sheets, `31` Frames, `0` Validation Errors)

Archived in [docs/gallery/README.md](../gallery/README.md)
(`2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards`, `daa62ee4`, cold `sight-skeptic` Pass 3 **GO**, `0` P0s),
captured by `crates/specula/tests/part11c_wave_a_captures/`.

### 1. Part 11b Baseline vs. Part 11c Wave A UV-Atlas Skin SSS, Iris/Sclera & Hair Cards
![Wave A 01 Before vs after human realism](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/01-wave-a-01-before-vs-after-human-realism.jpg)

### 2. Close-Up Faces (Female, Male, Afro Curly, Anime), 36 Fine Facial Knobs & Hair Cards
![Wave A 02 Faces eyes hair cards closeup](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/02-wave-a-02-faces-eyes-hair-cards-closeup.jpg)

### 3. 71-Bone Articulated Hands (`15` Bones/Hand: Rest, Fist, Spread, Point, Pinch/Grip)
![Wave A 03 71-bone articulated hands](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/03-wave-a-03-71bone-articulated-hands.jpg)

### 4. Creatures (Wolf, Tiger, Horse, Eagle) with Disjoint-UV Coat Atlases & Fur Fringe Cards
![Wave A 04 Creatures coat atlas and fur cards](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/04-wave-a-04-creatures-coat-atlas-and-fur-cards.jpg)

### 5. Semantic Map Zoom (`L0..L3`) & Proximus Anomaly-Triggered Auto-Closeups (`driven_by`)
![Wave A 05 Semantic zoom and auto closeups](../gallery/2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards/05-wave-a-05-semantic-zoom-and-auto-closeups.jpg)

---

## C. Architecture & Delivered Pillars (Wave A + Form Mend + Wave B)

### 1. Wave A — Surface Realism, Articulated Hands, Knobs, Semantic Zoom & Anomaly Triggers (`daa62ee4`)
- **Hybrid two-tier surface detail (`parts` + opt-in procedural `atlas` baking):** deterministic CPU UV-atlas baking
  (albedo, normal, ORM roughness/AO, Fitzpatrick I–VI subsurface scattering presets, pores, freckles, blush, iris/sclera,
  and disjoint-UV creature coat atlases), plus `SurfaceTier::Auto` adapter-class dispatch (`parts` on Intel iGPU, `512×512`
  atlas on discrete GPUs).
- **71-bone articulated human rig (`hands: true`):** `15` finger/thumb phalange bones per hand with smooth skinning and
  hand pose repertoire (`rest`, `fist`, `spread`, `point`, `pinch`/`grip`).
- **Single-source 36 fine facial knobs (`specula_model::knobs`) & schema-derived `driven_by` handles:** round-trip
  mutation-tested parameter handles attached to `sight_nodes` landmarks and calipers.
- **Semantic Map Zoom (`L0..L3`) & `Proximus` pure-CPU anomaly triggers:** automatic scoped close-ups on eyeball
  occlusion, sharp organic crease, or arm-to-hip clearance anomalies (`one_source` verified).

### 2. Form Mend — Human Trunk, Quadruped Form, Solid `massa` Hair & `tools/tabula` (`7b4801a4`, `bf54653a`, `94d6b903`, `3951676f`)
- **Human Form Mend (`m6-mend-core`):** integrated default `TracedTrunk` cross-sections traced from CC0 reference data,
  leaner default build, full-ROM bend fixes, and `tools/tabula` (`specula-tabula`) clay-turnaround and level-cut
  instrument (kept apart from `examen` so the gate does not compile model crates).
- **Quadruped Form Mend (`m6-mend-fera`):** head-row quadruped jaw derivation and unified quadruped proportions with
  re-pinned Stage Q exemplar hashes.
- **Hair Form Mend (`m6-mend-hair`):** default solid `massa` strands on `short_crop`, `bob`, `shoulder_layered`, and
  `long_layered` (eliminating flat ribbon edge artifacts while preserving explicit `"cards": true` alpha-tested card
  mode) plus `tabula(crinis)` P.11 strand-measure checks.

### 3. Wave B — Four Parallel Lanes + Cross-Lane Engine Wiring (`3ba4ea03`, `15e9c6b7`, `909d3ca5`, `da51276b`, `0bf64387`)
- **Lane B1 (`da51276b`) — Parametric garments, armor, tack, zone masking & live secondary motion:**
  - `specula-model::vestis`: landmark-anchored, surface-offset, weight-transferred watertight garments (`tunic`, `shirt`,
    `jacket`, `trousers`, `robe_skirt`, `boots`, `gloves`, `cuirass`, `pauldron`, `belt`, `cloak`) and quadruped
    equestrian gear (`saddle` with `saddle.seat`/`saddle.stirrup_l`/`saddle.stirrup_r`, `bridle` with
    `bridle.rein_l`/`bridle.rein_r` and 2-point secondary rein chains).
  - Arm/hand bone exclusion in `sample_bridged_envelope` so `belt`, `cuirass`, and `robe_skirt` hug the torso/hips/legs
    cleanly without sweeping across hanging arms or hands.
  - Anatomical `zone_bit` partitioning on `homo_body` + per-model `masks_zones` + live `Entity::hidden_zones` and
    `Entity::skin_host` wired through `ModelDraw::of`, `GpuModels::set_externals` (`equipped_masks` union),
    `GpuModels::ensure_host_skin`, and `GpuModels::draw_model_with_overrides`.
  - Live `SecondaryChainSolver` presentation pass driven by `world.env().light.wind` with **`0` `world_hash` drift**.
- **Lane B2 (`3ba4ea03` + cross-lane wiring) — Compaction-Proof Look Ledger & Mathematical Slot Mixing:**
  - `specula-studio::look_ledger` (`LookSlots`, deterministic graft + Oklab colour-space blend, `CharacterDna` lock
    enforcement, bounded JSON/PNG atomic store, configurable external/project root with `look_ledger` disk category).
  - Launch-only `--look-ledger DIR` CLI flag and `perf.toml [disk].look_ledger_dir`, registered in
    `Tools::scrub_roots` (`remote_hygiene.rs`), `ratelimit::is_disk_write_call`, and token `disk` capability checks.
  - Non-blocking auto-save hooks in `studio.rs::encode_and_save` (`studio_stage`, `studio_sheet`, `studio_check`) and
    `taste.rs::taste_decide` (offloaded via `JobKind::LedgerRecord`, zero engine-thread I/O, opt-out via `ledger: "off"`).
  - Compact `<= 600`-char `look_ledger` summary in `agent_hello` (`185` chars observed in showcase).
  - All 5 MCP tools (`ledger_list`, `ledger_get`, `ledger_pin`, `ledger_mix` via `write_policy::Rule::Project`,
    `ledger_purge` Lead/Owner-gated) registered in `authority.rs`, `toolscope.rs` (holding `MAX_CATALOG_BYTES - 768`
    headroom), `toolkits.rs`, `tools.rs`, and `write_policy` regression table (`every_write_path_holds_the_policy`).
- **Lane B3 (`15e9c6b7`, `0bf64387`) — Character DNA & World Style Envelope:**
  - `specula-studio::dna` (`CharacterDna` canonical identity locks across outfits/age/expressions) and `style.toml`
    `[envelope]` numeric guardrails enforced in `studio_check`, plus top-level `"dna"` schema registration.
- **Lane B4 (`909d3ca5` + cross-lane wiring) — Multi-Actor Landmark-to-Landmark IK Interaction Contracts:**
  - `specula-anim::interact` (`Gaze`, `Grip` with 15-bone opposed-thumb wrap, `Mount` with seat/stirrup/rein IK,
    `parent_socket` rigid attachment, deterministic topological + 2-pass mutual-cycle solver) and `checks::check_interactions`.
  - Live presentation-only `GpuModels::sync_interactions` pass wired into `Engine::build_draws` (zero `world_hash` drift;
    2-endpoint catenary `SecondaryAnchor::TwoPoint` updates connecting horse bridle `rein_l`/`rein_r` chains to rider hands).
  - Fixed `InteractionCheckJob::new` library-mutex self-deadlock (`lib.anim_set(rm.handle)` directly under the held lock).

---

## D. Quantitative Showcase & Verification Receipts (`rustc 1.100.0`)

### RTX 4090 Vulkan Wave B Visual Showcase (`part11c_wave_b_captures`)
| Metric | Verified Result |
|---|---|
| Adapter | `NVIDIA GeForce RTX 4090 Laptop GPU` (Discrete, Vulkan `1.4.357`, `spirv-1.6`) |
| Vulkan validation | `vulkan_validation_enabled: true`, **`0` validation errors** across `20` captured frames |
| `intel_igpu_verified` | **`false`** (honestly recorded; no Intel iGPU present on this machine) |
| Live wind `world_hash` drift | **`0` drift** (`state_hash` bit-identical across animated `SecondaryChainSolver` wind frames) |
| Mutual Gaze + 15-Bone Sword Grip (`anim_check { interactions: true }`) | **`6/6` checks PASS (`0` failed)**: `gaze_angle_deg = 0.0°`, `gaze_miss_mm = 0.0 mm`, `eyelid_clearance_mm = 1.758 mm` (`>= 0.8`), `arm_ik_miss_mm = 0.0 mm`, `grip_contact_mm = 0.6 mm` (`<= 4.0`), `grip_thumb_wrap_mm = 1.061 mm` (`<= 4.0`, `thumb_finger_dot = -0.17`), `grip_penetration_mm = 1.061 mm` (`<= 2.0`), deterministic 2-pass cycle `[12, 13]` |
| Mounted P95 Rider on Trotting Horse (`anim_check { interactions: true }`) | `mount_seat_mm = 0.8 mm` (`<= 6.0`), `mount_penetration_mm = 0.0 mm`, `mount_stirrup_l/r_mm = 0.0 mm` (`<= 8.0`), `mount_rein_l/r_mm = 0.6 mm` (`<= 8.0`), `arm_ik_miss_mm = 0.0 mm` |
| Mounted P5 Rider on Trotting Horse (`anim_check { interactions: true }`) | `mount_seat_mm = 0.8 mm`, `mount_penetration_mm = 0.0 mm`, `mount_rein_l/r_mm = 0.6 mm`, `arm_ik_miss_mm = 0.0 mm`; unadjusted tall-horse stirrup reach honestly measured at `72.3 mm` |
| Look Ledger end-to-end | `4` parents auto-saved by `studio_stage`, `ledger_list` / `ledger_pin` / `ledger_mix` (committed via `Rule::Project`) / `ledger_purge --dry-run` PASS; `agent_hello` `look_ledger` summary = `185` chars (`<= 600`) |

### Automated Checks & Guards
- `cargo clippy -p specula -p specula-examen --all-targets -- -Dwarnings`: **0 warnings**
- `cargo test -p specula-model --lib -- vestis::`: **3/3 PASS**
- `cargo test -p specula --lib -- models::tests:: ledger:: toolscope:: toolscope_tools:: authority:: write_policy::`: **all PASS** (including root-cause fix of `models::tests::hair_style_meta_and_expressions_full_and_micro_detail_wire_end_to_end` for `m6-mend-hair`'s solid `massa` strands + explicit `"cards": true` path, `MAX_CATALOG_BYTES - 768` catalog headroom, and `every_write_path_holds_the_policy`)
- `cargo test -p specula --test part11c_wave_b_captures -- --nocapture --test-threads=1`: **1/1 PASS** (`0` Vulkan validation errors)
- `cargo test -p specula --test authority_guard --test clock_guard --test determinism_lints --test disk_guard --test engine_thread_guard --test print_guard --test remote_path_guard --test write_policy_guard --test zero_dep --test gallery`: **all PASS**
- `cargo run -p specula-examen -- gallery check`: **PASS** (`120` entries, `350` images)
- `cargo test -p specula-examen --test docs_links --test line_endings --test private_paths --test no_non_rust_scripts`: **all PASS** (verified post-commit)
