# M6 Part 11c (Wave B) — Parametric Clothing & Gear, Look Ledger, Character DNA & Style Envelope, and Landmark-to-Landmark IK Contracts

**Status:** Locked design spec (owner rulings 2026-12-16: All A; Wave B of M6 Part 11c on `m6-part11c`, building directly on Wave A's [REALISM_SIGHT_HANDLES.md](REALISM_SIGHT_HANDLES.md)).

---

## 1. Pillar 4: Compaction-Proof Auto-Saved Look Ledger with Mathematical Slot Mixing

### 1.1 Pure Deterministic Core (`crates/specula-gustus/src/ledger.rs`, `SIMULATION`-Clean)

`specula-gustus` stays `#![forbid(unsafe_code)]`, zero-dep, `BTreeMap` + `specula_core::dmath` only (no wall clock, no filesystem, no `HashMap`):

- **Orthogonal Look Slots (`LookSlots`):**
  1. `body`: `sex`, `style`, `stature`, `weight`/`build`, `age`, `traits`, body `overrides` (`head_scale`, `trunk_scale`, `leg_scale`, `arm_scale`, `limb_slender`, `torso_*`), or creature `body_plan` `scales.*`.
  2. `head`: `style`, macro face `overrides` (`eye_scale`, `jaw_narrow`, `nose_scale`, `ear_scale`, `brow_ridge`, `iris_ratio`), and all 36 granular `facies::Face::table()` overrides.
  3. `hair`: `pilus` fields (`style`, `length`, `curl`, `part`, `whorl`, `density`, `volume`, `eumelanin`, `pheomelanin`, `dye`, `morph`, `seed`).
  4. `expression`: `FacialParams` (`preset`, `intensity`, `veracity`, `concealed_emotion`, `tell_intensity`, `temperament`, `expressiveness`, `asymmetry`, `gaze`, `au_overrides`, `micro_life`).
  5. `palette`: `skin`, `lip`, `iris`, `sclera`, coat/role colors, and material roughness/specular hints.
  6. Forward-compatible slots: `garments` (Pillar 5 recipe parts/params) and `props` (attached items).
- **Deterministic Slot Extraction & Application (`extract_slots` / `apply_slots`):**
  - Parses any character/creature recipe JSON into `LookSlots` and writes mixed `LookSlots` cleanly back into a valid recipe JSON, **automatically synchronizing `rig.homo` / `rig.body_plan` and `pilus` `host`/anchors** so mesh, skeleton, and hair never drift out of alignment!
- **Mathematical Slot Mixing (`mix_looks`):**
  - **Cherry-pick (`graft`):** pick exact whole slots from different historical iterations (`body` from `look_0012`, `head` from `look_0008`, `hair` from `look_0019`, `palette` from `look_0004`).
  - **Weighted convex blend (`blend` with normalized weights $\sum w_i = 1$):**
    - Continuous scalars/maps: `dmath` convex combination clamped to `KnobSpec` legal ranges (corpus `traits` L2 norm clamped `< 2.5` so `CorpusBody::with_traits` never rejects; `weight` re-clamped to active `stature`'s BMI band).
    - Colours (`skin`, `lip`, `iris`, `sclera`, `dye`, `palette`): weighted blend in **Oklab `(L, a, b)`** space, clamped cleanly back to sRGB gamut.
    - Ordinal enums (`curl` I..VIII): deterministic nearest-integer index (`dmath::floor(x + 0.5)`).
    - Nominal enums (`sex`, `style`, `hair.style`, `part`, `whorl`): highest-weight contributor with deterministic tie-break on explicit `primary` parent then sorted ID.
  - **DNA lock guard:** when a `dna_id` is bound, mixing refuses silent mutation of locked `body`/`head` DNA fields unless `unlock_dna: true` is passed (and flags `dna_broken: true`).
- **Gustus Gallery Bridge:** extend `specula-gustus::space::Target` with `slot.<slot>.<field>` so `gallery_create` / `gallery_round` can visually explore character look spaces and log accepted picks straight into the Look Ledger.

### 1.2 Storage, External Drives, Security & Auto-Save (`crates/specula/src/ledger.rs`)

- **Operator-Configured Root (Zero Arbitrary Agent Host Paths):**
  - New launch-only CLI flag: `--look-ledger DIR` (also configurable in operator settings; **never** accepted as a host path in MCP tool arguments).
  - When `--look-ledger DIR` is set (e.g. an external SSD/HDD `E:\SpeculaLedger`), entries are automatically namespaced under `<DIR>/<project_slug>/` (canonical project slug + short SHA-256 suffix) so multiple projects share one drive with zero ID collisions.
  - When omitted, defaults to gitignored `<project>/.specula/look_ledger` (never auto-pruned by `Category::Captures`).
- **Disk Book & Guard Compliance:**
  - Add **`Category::LookLedger`** in `crates/specula/src/disk.rs` (`look_ledger_mb` in `DiskConfig` / `perf.toml`, default **`2048 MiB`**, **never silently auto-pruned**; when full, returns structured `Limit` error suggesting `ledger_purge`).
  - Add crash-safe **`disk::book().write_atomic(...)`** inside `disk.rs` (temp write + flush + rename inside the registered root) so `index.json` + `entries/<id>.json` + `entries/<id>.png` pairs stay consistent across crashes while satisfying `disk_guard.rs`.
  - Add the resolved ledger root to `Tools::scrub_roots` (`remote_hygiene.rs`) so remote sessions never see drive letters or host directories, register ledger writes in `ratelimit::is_disk_write_call`, and execute all ledger I/O on caller/worker threads (zero engine-thread I/O; `engine_thread_guard.rs` compliant).
  - Content digests use OS SHA-256 (`specula_sys::digest::sha256`; AGENTS rule 12).
- **Auto-Save Hooks & Compaction Proofing:**
  - `studio.rs::encode_and_save` (`studio_sheet`, `studio_check`, `studio_stage`) and `taste.rs::taste_decide` (picked gallery variants) automatically record a Look Ledger entry (`entries/look_<nnnnn>.json` + `.png`, deduplicated by `(recipe_sha256, params_hash, style_sha256, stage_hash)`) unless `ledger: "off"` is passed.
  - `agent_hello` appends a compact `look_ledger` summary (`<= 600` chars: active entry count, pinned & recent IDs per subject, active `dna_id`s) so any agent resuming after `/compact` immediately recovers visual history.
- **MCP Tools (`authority::access` + `toolscope.rs` registered):**
  - `ledger_list` (paginated filter by `subject`, `dna_id`, `pinned`, `tag`, `limit <= 64`; `Access::Read`),
  - `ledger_get` (returns JSON metadata + slots + optional bounded PNG attachment / remote artifact handle; `Access::Read`),
  - `ledger_pin` (pin/unpin, tag, note; agent-accessible with attribution),
  - `ledger_mix` (graft or weighted-blend slots from 2..=8 entry IDs -> returns preview recipe JSON + optional atomic commit via `write_policy::Rule::Project` into a target recipe path),
  - `ledger_purge` (**Lead/Owner-gated**, `dry_run: true` default, `keep_pinned: true` default, filters by `older_than_days` / `keep_last` / `subject` / `unpinned_only`).

---

## 2. Pillar 5: Math-Driven Parametric Clothing, Armor, Saddles & Live Secondary Motion

### 2.1 Parametric Garment, Armor & Saddle Op (`specula-model::vestis`)

New recipe op `"op": "garment"` (internal module `crates/specula-model/src/vestis.rs`) referencing a sibling host body (`"host": "<part_name>"`, supporting both `homo_body` and `body_plan` quadrupeds/creatures):

- **Presets (Human + Creature, all pure math from host zones, `y_rows`, and landmarks):**
  - **Fitted / Tailored Shells (cage-wrapped along smoothed outward normals with parametric `ease_m`, `thickness_m`, `hem`, `sleeve_len`, `collar`):**
    - `tunic`, `shirt`, `jacket`, `trousers`, `boots`, `gloves` (automatically following Wave A's 15-bone/hand geometry!), `robe_skirt` (bridged circumferential waist-to-hem loft that spans cleanly across both thighs without shrink-wrapping into the crotch!).
  - **Landmark-Anchored Rigid/Semi-Rigid Armor & Accessories:**
    - `cuirass` (chest/back plate anchored to torso `y_rows` + 100% `chest`/`spine` rigid weighting so metal never rubber-stretches), `pauldron` (`upperarm_l/r`), `belt` (`waist` + hanging strap chain), `cloak` (clavicle/shoulder clasp + draped multi-panel back chain).
  - **Creature Equestrian & Utility Gear (anchored to `BodyPlanData` `trunk.withers`, `trunk.croup`, `trunk.chest_keel`, `trunk.waist`, `head`):**
    - `saddle` (curved tree following dorsal trunk sections between `withers` and `croup`, pommel, cantle, side flaps following `rx(s)`, girth band around `chest_keel`, left/right stirrup leathers + treads), emitting exact **`ModelLandmark` sockets**: `saddle.seat`, `saddle.pommel`, `saddle.stirrup_l`, `saddle.stirrup_r`!
    - `bridle` (headstall/cheekpieces/noseband around creature snout/head + bit rings emitting `bridle.bit_l/r` and `bridle.rein_l/r` 2-endpoint rein chains!).
    - `collar` / `saddlebag` (general quadruped gear).
- **Watertightness & Exact LBS Weight Transfer:**
  - Every garment shell is thickened into a **closed watertight mesh** (outer shell + rolled hem/collar rim + recessed inner cuff; `open_edge_count() == 0`).
  - Surface-wrapped vertices inherit exact host `[u8; 4]` joints + weights via direct correspondence (bridged skirt/cloak vertices blend smoothly across `hips`/`thigh_l`/`thigh_r`/`shin_l`/`shin_r`; rigid armor/saddle plates lock to their anchor bone) and pass through `AnalyticSkin { always_fold: true }` so QEM LOD1–LOD3 keep clean weights.

### 2.2 Post-LOD Zone-Partitioned Under-Garment Skin Masking & Dynamic Outfit Swapping (Locked Ruling 4A)

- **Zero-hole skin masking (`open_edge_count() == 0` preserved!):**
  - During `recipe.rs::assemble_counted`, **AFTER** QEM LOD simplification (following the exact proven pattern of `TAG_ORAL` partitioning!), `homo_body` (and optionally `body_plan`) partitions its `MeshData` into anatomical zone `Part`s (`zone_bit: Option<u8>` on `mesh::Part` and `GpuPart`), keeping **100% of body triangles intact in `MeshData`** so:
    - `Model::open_edges == 0` (`closed: true`),
    - `lod.rs` QEM volume preservation (`0.6..=1.4`) stays airtight,
    - `specula-anim::bend` whole-body signed volume stays mathematically valid!
  - Every opaque garment declares `masks_zones: u32` (only masking zones strictly interior by `>= 1–2` mesh rings from collar/cuffs/hem so skin never disappears outside the hem!).
  - **Runtime outfit swapping (`crates/specula/src/models.rs` + `world.rs`):**
    - Add optional `Entity.hidden_zones: u32` (hashed in `Entity::hash_into` only when non-zero, saved in `world_save`, written via `write_policy::Rule::World`) and optional `Entity.skin_host: Option<u64>` (allows a separate equipped garment entity to share its host character entity's exact posed bone palette `skin: Option<u32>` with zero rebuild and zero per-frame pose mismatch!).
    - In `GpuModels::draw_model`, skip submitting any `GpuPart` whose `zone_bit` is set in `effective_hidden_zones` (`entity.hidden_zones | union(equipped_garments.masks_zones)`). Skin poke-through under covered opaque clothing becomes mathematically impossible!

### 2.3 Live `SecondaryChainSolver` Runtime Wiring (`specula-anim::secondary` + `crates/specula/src/models.rs`)

- Raise `MAX_SECONDARY_BONES` from `24` -> **`64`** (partitioned deterministically across hair + cape/skirt/belt + reins) and add cloth/leather material stiffness presets (`linen`, `heavy_wool`, `leather`, `cape`) plus a **2-endpoint pinned catenary/PBD chain solver** (`SecondaryAnchor::TwoPoint`) for horse reins connecting `bridle.bit_l/r` to the rider's posed hands!
- Wire `SecondaryChainSolver` into `GpuModels` (`AnimFrame`) as a **pure deterministic presentation pass**:
  - Given `(World, time_s)`, advance deterministically (with a fixed deterministic pre-roll window of `N = 24` substeps at `dt = 1/60 s` on random-access jumps such as `anim_filmstrip` or captures!) against `effects_wind` and host body `CapsuleCollider`s, writing solved chain-bone transforms directly into the GPU skinning palette with **zero `world_hash` drift**!

---

## 3. Pillar 6: Project-Level Character DNA & World Style Envelope

### 3.1 Project-Level Character DNA (`specula-studio::dna`, `FileKind::CharacterDna`)

- **Location & Governance:** `assets/characters/<id>.dna.json` (`FileKind::CharacterDna`, validated on `project_write` via `CharacterDna::parse`, committed via `write_policy::Rule::Project`, never colliding with `assets/style/*.json` Priors).
- **Schema (`specula.character_dna.v1`):**
  - `id`, `anchor_age_years`, `sex`, `style`, `locked` (`stature_m`, optional `build_factor`, `traits`, `body_overrides`, `face_overrides` across all 36 `facies` knobs, optional `pigment: { skin, iris }`), `tolerances` (`ratio_abs`, `color_delta_e`), `age_curve` (`"ansur_canonical"` for `17..=58` + explicit deterministic `child`/`teen`/`elder` stature & `head_scale` proportion curve when outside `17..=58`, Owner Decision 6A), `mutable_slots` (`["outfit", "age", "hair", "expression", "lip_color", "props"]`).
  - `CharacterDna::canonical_bytes()` emits canonical sorted JSON bytes (fixed precision via `dmath`) inside `specula-studio` (zero `specula-sys` dependency); `crates/specula` computes `identity_hash` via OS SHA-256 (`specula_sys::digest::sha256`; AGENTS rule 12).
- **Recipe & Exemplaria Integration:**
  - Optional top-level `"dna": "<id>"` field on character recipes (strictly optional — zero effect on existing recipes/Sepulcra).
  - `exemplar_take` gains optional `create_dna: "<id>"` flag to stamp a starter `.dna.json` directly from any chosen seeded `biped` specimen!
  - `records::CheckInputs` hashes referenced `dna_json` in `inputs_digest` so changing a `.dna.json` invalidates stale `studio_check` receipts before `review_submit`.
  - New `specula-studio` findings (`dna_identity_hash`, `dna_body_proportions`, `dna_face_proportions`, `dna_pigment`) registered in `critique::PASSES` under `"dna"`.

### 3.2 World Style Envelope (`[envelope]` in `assets/style.toml`, Locked Ruling 6A)

- **Optional `[envelope]` (plus `[[envelope.override]]` selector by `category`/`name`/`when`) in `specula-studio/src/rules.rs`:**
  - `heads_in_stature = [lo, hi]` (evaluated on `AssetFacts::anatomy`; skipped cleanly on non-character props),
  - `eye_to_head_ratio = [lo, hi]` & `eye_height_ratio = [lo, hi]`,
  - `roughness = [lo, hi]` & `metallic = [lo, hi]` (from extended `MaterialFact`: `roughness`, `metallic`, `specular`, `area_m2`, `has_micro_detail`, `has_hair_meta`, `has_texgraph`, `render_tier`),
  - `chroma = [lo, hi]` (Oklab chroma `C`) **and/or** `saturation = [lo, hi]` (perceptual HSV saturation `0..1`) measured across area-weighted `AssetFacts::colours` (p95 & mean),
  - `silhouette_sharpness = [lo, hi]` measured on **both** CPU mesh (`form.rs` crease+razor share in `style_check`) and rendered outline (`shape.rs` pointed+square share in `studio_check`),
  - `render_tier = [...]` allowed tier whitelist (`"vertex_color"`, `"parts_micro"`, `"procedural_atlas"`, `"texgraph"`, `"hair_anisotropic"`, `"gltf_textured"`, `"custom_shader"`),
  - `allow = { "<glob>" = ["<check>", ...] }`.
- **Zero Breakage Guarantee:** `EnvelopeRules::default()` leaves every field `None`/empty (`0` active checks when `[envelope]` is omitted), keeping `games/sepulcra/assets/style.toml` and `every_sepulcra_recipe_keeps_the_style_rules` 100% green. Every new check registers in `critique::PASSES` (`every_check_has_a_pass` holds), and `project_kinds.rs` validates `[envelope]` syntax on `project_write`.

---

## 4. Pillar 7: Landmark-to-Landmark IK Interaction Contracts (Gaze, Grip & Mounting)

### 4.1 Scene Truth Declarations on `Entity` (`world.rs`, `write_policy.rs`)

Add optional, bounded interaction fields to `Entity` (hashed in `Entity::hash_into` **only when non-empty/Some** for 100% backward-compatible `world_hash`, serialized in `Entity::to_json` & `.specsave`, mutated via `write_policy::Rule::World`, new MCP tools `anim_interact` / `anim_interact_clear` registered in `authority::access` and `toolscope.rs`):

1. **`parent_socket: Option<SocketBind>`** (`{ target_entity, landmark, offset_pos, offset_rot_deg }`): attaches a prop (sword, cup, saddle) or rider root frame deterministically to a named `ModelLandmark` on `target_entity` (resolved in world-pose evaluation).
2. **`interactions: Vec<InteractionContract>`** (capped at `MAX_ENTITY_INTERACTIONS = 8`):
   - **`Gaze { target_entity, target_landmark, weight, head_share, max_head_deg, eye_vergence }`**: e.g. Actor A looks at Actor B's `"head.eyes_mid"` or `"head.eye_l.pupil"` while keeping truthful/deceptive FACS expressions active!
   - **`Grip { hand: Left | Right, target_entity, target_landmark, grip_kind: Power | Pinch | Rein | Flat, grip_radius_m, grip_shape, thumb_oppose: bool, pole_hint }`**: oriented arm IK and finger contacts. Rust constructors use `grip_shape: None` for existing grips. In `anim_interact` and saves, omit `grip_shape` to use companion prop landmarks, falling back to a cylinder. An explicit shape overrides companions: `{"kind":"elliptical_hilt","rx":0.011,"rz":0.017}`, `tapered_haft` (`r0`, `r1`, `span`), `curved_riser` (`r`, `curvature`) or `cylinder` (`r`). Dimensions are in world metres, curvature in inverse metres. `grip_radius_m` supplies defaults; the explicit cross-section survives save, reload and replay.
   - **`Mount { mount_entity, seat_landmark, stirrup_l, stirrup_r, rein_l, rein_r, bounce_damping }`**: seats rider `pelvis.seat` onto `saddle.seat` (following mount gait pitch/roll/heave), solves 2-bone leg IK onto `saddle.stirrup_l/r` (`foot.ball_l/r`), solves 2-bone arm IK + finger/thumb wrap onto `bridle.rein_l/r`, and updates the 2-endpoint rein `SecondaryChainSolver`!

### 4.2 Pure Deterministic Multi-Actor Solver (`specula-anim::interact`)

- **Topological DAG Ordering + Mutual-Cycle Handling (`BTreeMap`/`BTreeSet`, `dmath` only):**
  1. Build dependency edges across active entities (`mount -> saddle -> rider -> held_prop`, `target -> observer`).
  2. Run Kahn's topological sort breaking ties strictly by **ascending `Entity::id`**.
  3. Any remaining cycle (e.g. **mutual eye contact**: Actor A gazes at Actor B AND Actor B gazes at Actor A!) runs **Pass 0** from base clip/graph poses followed by **2 fixed deterministic refinement passes** in ascending `Entity::id` order. O(N) bounded, bit-identical across runs and thread counts!
- **Unified Post-Pose Evaluation Order (fixing the `FacialController` vs `LookAt` conflict):**
  1. Base `GraphPlayer::evaluate` (clip/blend/feet IK) -> base pose.
  2. `Mount` pelvis placement + leg/stirrup 2-bone IK (with pole vector & soft-reach clamping) -> update body pose.
  3. `Grip` oriented 2-bone arm IK and 15-bone hand/finger/opposed-thumb solver. Transform the prop section into actor space once; use the measured hand landmark positions and radii in model space.
  4. `FacialController::apply_to_pose` (FACS emotions, truth/deception tells, lip-flap).
  5. **Unified `Gaze` pass (LAST!):** distributes yaw/pitch smoothly across `chest -> neck -> head` with world-up stabilization (zero roll drift on diagonal gaze!), recomputes posed world head transform, then solves **per-eye independent vergence** on `eye_l` and `eye_r` (clamped `±25°` yaw / `±18°` pitch) + coupled upper/lower eyelid follow so close-range eye contact converges accurately without eyeball poke-through!
  6. `SecondaryChainSolver` (hair, capes/skirts, 2-endpoint horse reins) -> final GPU skinning palette.
- **Extend `IkReport` (`play.rs`):** retain `TwoBone` reach miss/orientation error and `LookAt`/Gaze angles so `anim_check` reads exact solver telemetry.

### 4.3 Millimetre & Degree Verification in `anim_check` (`specula-anim::checks` + `crates/specula/src/anim_tools.rs`)

Add entity/scene interaction verification mode (`anim_check { entity, interactions: true, sample_hz, duration_s }`, running off the engine thread on a cloned world snapshot per AGENTS rule 15) using the **exact same `specula-anim::interact` solver**:
- **Gaze:** `gaze_angle_deg` (`<= 1.5°` within cone), `gaze_miss_mm`, `eyelid_clearance_mm` (`>= 0.8 mm`), plus explicit `"out_of_cone"` diagnostic when target is behind actor.
- **Grip:** `grip_contact_mm` (palm-to-handle surface error `<= 4.0 mm`), `grip_thumb_wrap_mm` (verifies thumb distal phalanx sits on opposite hemisphere `dot(thumb_dir, finger_dir) < 0` within `<= 4.0 mm`), `grip_penetration_mm` (`<= 2.0 mm`), `arm_ik_miss_mm`.
- **Mount:** sampled across mount idle/walk/trot/canter frames: `mount_seat_mm` (`<= 6.0 mm`), `mount_penetration_mm` (`<= 2.0 mm`), `mount_stirrup_l_mm` / `mount_stirrup_r_mm` (`<= 8.0 mm`), `mount_rein_l_mm` / `mount_rein_r_mm` (`<= 8.0 mm`).
  An explicit grip on the same hand, mount entity and rein landmark replaces that rein's default grip.
  Solve once and report that solution in both the grip and mount measurements. The other rein is independent.

---

## 5. Wave B Verification & Exit Bar

1. Unit & integration tests across `specula-gustus`, `specula-studio`, `specula-model`, `specula-anim`, and `crates/specula` (`disk_guard`, `engine_thread_guard`, `write_policy_guard`, `remote_path_guard`, `authority::access`, `toolscope`, `every_sepulcra_recipe_keeps_the_style_rules`, `every_check_has_a_pass`, Look Ledger crash-safe atomic write + Oklab mix + purge, parametric garment skin-masking + `open_edges == 0` across P5/P50/P95/anime & horse seeds, Character DNA + `[envelope]`, multi-actor Gaze/Grip/Mount `anim_check`).
2. **Real RTX 4090 Vulkan visual showcase (`part11c_wave_b_captures`, `vulkan_validation_enabled: true`, `0` errors):**
   - Parametric clothing/armor on P5/P50/P95/anime humans (showing zero skin poke-through during walk & bend + dynamic outfit swap + live wind-blown hair & cloak),
   - Horse with parametric saddle + bridle + reins + 5th & 95th percentile human riders seated cleanly with feet in stirrups and hands gripping reins across gait frames,
   - Two characters in mutual eye contact playing truthful/deceptive expressions while one grips a sword/cup with full 15-bone opposed-thumb hand wrap,
   - Look Ledger slot-mixed before/after visual sheet (`body A + head B + hair C + palette D`).
3. **Cold `sight-skeptic` visual audit** (`0` P0s) + **2 independent Adversarial Review rounds** + archive historical Part 11c showcase in `docs/gallery/` + `docs/design/PART11C_EXIT.md` + full **`cargo run -p specula-examen -- gate --all`** + relevant `examen live` checks before requesting merge/push sign-off!
