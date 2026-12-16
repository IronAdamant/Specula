# M6 Part 11c (Wave A) — Visual Realism, Articulated Hands, Semantic Map Zoom & Schema-Derived `driven_by` Handles

**Status:** Locked design spec (owner rulings 2026-12-16: All A; Wave A of M6 Part 11c on `m6-part11c` off `main` `0bb22c37`).  
**Companion spec:** [LIVING_CHARACTERS_FOUNDATIONS.md](LIVING_CHARACTERS_FOUNDATIONS.md) (Wave B: Look Ledger, Parametric Garments/Gear, Character DNA & World Style Envelope, Landmark-to-Landmark IK Contracts).  
**Baseline archived in:** [PART11B_EXIT.md](PART11B_EXIT.md).

---

## 1. Goals & Non-Negotiable Invariants

Wave A closes the visual realism gap from the Part 11b mathematical baseline **and** establishes the shared `Model` anatomy/landmark/hand/zone foundation plus Pillars 1, 2, and 3:

1. **Zero third-party crates** (`Cargo.lock` workspace-only; AGENTS rule 1).
2. **Intel RaptorLake safety:** no `#[cfg(TEXTURED)]` fragment stage may ever declare or read Location 4 (`v_tint`); `check_raptorlake_guards` and `examen shaders --check --external-val` must hold on every stage (SPIR-V 1.6 + MSL 3.x).
3. **Bit-identical preservation for non-character assets & existing rigs:**
   - Non-skin `Material::Lit` draws without `EXT_SKIN_SSS` render bit-identically.
   - Existing `19` / `29` / `41`-bone human rigs remain bit-identical unless `hands: true` (or `expressions_full: true` with default `hands`) is requested; every existing `homo_forma` (`4,476` corpus bodies), `bend` (`0` rest self-intersections), `library.rs`, and `Sepulcra` test stays green.
4. **F2 Determinism:** every `TexGraph`, anatomical UV-atlas bake, eye atlas bake, `pilus` strand-card generator, `Proximus` anomaly probe, and `KnobSpec` mutation is pure deterministic Rust (`BTreeMap`, `specula_core::dmath`, integer PCG hashes — bit-identical across thread counts and runs).
5. **F3 iGPU-First Hybrid Scaling:** `surface_tier: "auto" | "parts" | "atlas"` scales cleanly from integrated GPUs (`parts`, fast low-VRAM) to discrete GPUs (`atlas`, rich `512²`/`1024²` procedural PBR + skin SSS + feathered strand cards).

---

## 2. Visual Realism & Pillar 3: Hybrid Two-Tier Surface Detail (`parts` + Procedural `atlas`)

### 2.1 Zero-Extra-Sampler Skin Subsurface Scattering & Dual-Lobe Specular (`specula-gpu`, `specula-shader`)

**Shader ABI (`crates/specula-gpu/shaders/frame.spesh`, `crates/specula-gpu/src/frame_plan.rs`):**
- Allocate **`EXT_SKIN_SSS: u32 = 32u`** in `Draw.ext.w` (bits `0..4` already used by `EXT_ALPHA_MASK`, `EXT_EMISSIVE_COLOR`, `EXT_WIND`, `EXT_WIND_PAINTED`, `EXT_HAIR`; bit `5` = `32u` is free).
- Allocate **`EXT_ORM_AO: u32 = 64u`** in `Draw.ext.w`: when set on a `TEXTURED` draw, `material_texture(mr_slot).r` carries baked per-texel **cavity / ambient occlusion** (glTF ORM packing: `R = AO`, `G = roughness`, `B = metallic`; previously `texgraph.rs` hardcoded `R = 255`).
- Add `MaterialExt::Skin(SkinStyle)` (or `Surface::skin` / `MaterialExt::Skin`) carrying:
  - `scatter_color: [f32; 3]` (sRGB hemoglobin scatter tint, default `[0.92, 0.30, 0.16]`, converted to linear in `draw.color2.rgb` when `EXT_EMISSIVE_COLOR` is clear — zero `Draw` struct growth!),
  - `scatter_strength: f32` (`0.0..=1.0`, default `0.45`, packed into `draw.ext.w` bits `16..23` as unorm8 since skin draws are skinned and never use `EXT_WIND`!),
  - `dual_spec_lobe: f32` (`0.0..=1.0`, default `0.35`, packed into `draw.ext.w` bits `24..31` as unorm8 for tight wet/sebum specular lobe).
  - Verify `shader_abi_tests.rs` and `specula-shader` SPIR-V 1.6 + MSL 3.x parity (`60/60` stages, zero `v_tint` in `TEXTURED`).

**Fragment math in `mesh_frag.spesh` (active ONLY when `(ext.w & EXT_SKIN_SSS) != 0u`, ~12 ALU ops):**
1. **Hemoglobin wrapped diffuse (pre-integrated Penner/Borshukov approximation):**
   - For sun and point lights, compute standard `ndl = max(dot(n, l), 0.0)` alongside soft wrapped factor `wrap = clamp((dot(n, l) + w) / (1.0 + w), 0.0, 1.0)` (`w = 0.45 * scatter_strength`).
   - Terminator scatter bell: `sss_band = clamp(wrap - ndl, 0.0, 1.0) * (1.0 - 0.5 * ndl)`.
   - Modulate by `thickness` (`mr.r` when `EXT_ORM_AO` set, else `1.0` — ears, nostrils, lips, fingers have higher translucency) and add `scatter_rgb * sss_band * light_col * shadow_soft` (using softened shadow factor `mix(shadow, 1.0, 0.25 * scatter_strength)` so shadow terminators warm rather than turn grey/muddy).
2. **Backlit rim translucency (ears/nose/fingers):**
   - `back = pow(clamp(dot(v, -l + n * 0.35), 0.0, 1.0), 3.0) * scatter_strength * 0.35 * thickness` tinted by `scatter_rgb`.
3. **Dual-lobe skin specular (oil/sebum coat + pore micro-specular):**
   - Keep primary GGX lobe at `rough` (`0.38..0.62`), add tight secondary dielectric lobe (`F0 = 0.028`, `rough_tight = clamp(rough * 0.45, 0.14, 0.35)`) weighted by `dual_spec_lobe` so T-zone, nose bridge, and lips catch crisp realistic highlights without making cheeks look metallic.
4. **Baked Cavity AO (`EXT_ORM_AO`):**
   - Multiply ambient/GI diffuse and ambient specular reflection by `mix(1.0, mr.r, 0.85)` so nostrils, ear concha, eyelid crease, lip corner, and inter-finger webs gain deep grounded occlusion at zero runtime SSAO cost.

### 2.2 Hybrid Two-Tier Surface Detail (`surface_tier: "auto" | "parts" | "atlas"`)

**Tier Resolution (`specula-model` + `crates/specula/src/models.rs`):**
- New optional knob on `homo_body`, `homo_head`, `body_plan`, and project `style.json`:
  - `surface_tier: "auto" | "parts" | "atlas"` (default `"auto"`).
  - `atlas_size: 256 | 512 | 1024` (default `512` for `"atlas"`, `256` for `"parts"` micro-detail).
- Resolution rule:
  - `"auto"` inspects `Gpu::system_info().adapter_kind`: **`AdapterKind::Discrete` -> `"atlas"` (`512²`)**; **`Integrated | Virtual | Cpu | Other` -> `"parts"` (`256²`)**.
  - Explicit `"atlas"` or `"parts"` on a recipe or style always wins (so any user on any hardware can opt into high-fidelity `512²` or `1024²` baking, or force lightweight `parts`).
  - Content-hash cache (`BTreeMap<u64, TextureSet>` keyed on canonical bake inputs — geometry/UV/landmark hash + colors + tier + size + seed) skips redundant CPU bakes across repeated builds and look iterations.
  - Update `models.rs::asset_streams` / `asset_streams_from_source` (`L932-L968`) so recipes containing `"homo_body"`, `"homo_head"`, `"body_plan"`, `"pilus"`, or `"surface_tier"` warm up textured+skinned GPU pipeline variants automatically!

### 2.3 Deterministic Procedural Anatomical UV-Atlas Baker (`specula-model::atlas_bake`)

Because both `forma.rs` (human) and `planum_data.rs` (all 32+ creatures) already emit clean, non-overlapping `[0..1]²` UV atlases, `atlas_bake.rs` (zero-dep, deterministic across thread counts, row-parallelized like `texgraph.rs`) bakes complete RGBA8 PBR sets (`base_color` sRGB, `normal` tangent-space unorm, `metallic_roughness` ORM unorm where `R = cavity AO / thickness`, `G = roughness`, `B = metallic = 0`) with **4-texel UV island gutter dilation** so mipmaps never bleed background colour across UV seams:

1. **Human Skin Atlas (`homo_body` & `homo_head`, `512²` or `1024²`):**
   - **Step 1 (Triangle rasterization from mesh truth):** Rasterize mesh triangles in UV space, interpolating 3D model position `p`, geometric normal `n`, vertex color `c`, and `TAG_ORAL` flag per texel (plus exact island dilation into unused margin texels).
   - **Step 2 (3D Landmark-Guided Anatomical Layering — scale/morph invariant because evaluated in landmark-relative 3D space!):**
     - **Fitzpatrick I–VI Melanin + Hemoglobin/Carotenoid Zones:** subtle warm vascular flush on cheeks (`head.cheek_l/r`), nose tip/bridge (`head.nose.tip/sellion`), ear pinna (`head.ear_l/r.*`), chin (`pogonion`), elbows/knees/knuckles; slightly cooler forehead/temple undertone; subtle under-eye & nasolabial soft tonal gradient.
     - **Vermilion Lips (`head.mouth.*`):** soft feathered vermilion border, Cupid's bow definition, darker inner stomion crease, subtle vertical lip-line micro-normals, moist lower roughness (`0.26..0.34`).
     - **Orbital & Cavity AO (`mr.r` + subtle albedo darkening):** upper/lower lashline darkening, subtle palpebral crease shade, inner canthus pinkish caruncle tint, brow under-shadow matching hair melanin, recessed nostril rim darkening, ear concha & tragus cavity occlusion, inter-finger and under-chin soft AO.
     - **Regional Pore & Micro-Skin Normals + T-Zone Roughness:** deterministic 3D Worley+fBM micro-skin relief scaled by anatomical zone (finer pores on forehead/cheeks/nose `0.4–0.9 mm`, subtle nasolabial/forehead/knuckle/lip micro-lines, smoother body skin), with realistic regional roughness (`0.34–0.42` nose/forehead T-zone, `0.48–0.58` cheeks/body, `0.28–0.35` lips).
     - **Subtle optional organic breakup:** micro-freckles/moles/skin-tone mottling driven by deterministic `seed` (intensity `0.0..1.0`, subtle default `0.15` for realistic, `0.0` for `style: "anime"` so anime skin stays cleanly cel-smooth!).
2. **Procedural Eye Atlas (`__specula_eyes`, `256²` polar UV):**
   - Leverages `caput.rs` polar UVs (`u = azimuth 0..1`, `v = polar_deg / 180.0`):
     - Deep jet-black pupil core with soft feathered iris-pupil border (`0..pupil_v`),
     - Multi-layered radial iris stroma fibers + collarette ring + subtle central heterochromia warm ring + radial crypt variation tinted by `iris_color`,
     - Crisp dark outer **limbal ring** (`iris_v`),
     - Natural off-white sclera (`sclera_color`) with subtle posterior shadow gradient and ultra-faint medial/lateral capillary warmth,
     - Smooth dome corneal normal + wet corneal roughness (`0.04` over cornea, `0.14` over sclera) so eyes catch sharp realistic specular catchlights!
3. **Creature Anatomical Coat/Scale/Feather Atlas (`body_plan`, `512²` or `1024²` across all 32+ species):**
   - Rasterizes `BodyPlanData` vertex colors + 3D positions/normals + `scale_group` / coat-kind metadata (`fur`, `scales`, `feathers`, `chitin`, `hide`) directly onto the creature's `[0..1]²` UV atlas, preserving all species markings (wolf saddle/countershading, lion tawny & dark ear backs, tiger stripes, leopard rosettes, horse socks/blaze, eagle plumage, dragon scales, dark nose leather, dark oral pocket).
   - Composites **anisotropic directional fur/feather/scale normal + height + roughness + cavity AO maps** flowing tangentially along the creature's trunk/limb UV flow (`+V` snout-to-tail / proximal-to-distal), with distinct low-roughness leather nose/eyes/claws (`0.18..0.32`), matte fur (`0.68..0.84`), and semi-glossy keratin/scales (`0.35..0.52`).

### 2.4 Alpha-Tested Layered Hair & Fur Cards (`specula-model::pilus` + `texgraph.rs`)

- **Strand-Card Procedural Texture Set (`pilus_card_texture`, `256²` or `512²`, content-hashed):**
  - Baked deterministically per hair/fur style family (`human_straight`, `human_wavy`, `human_curly`, `fur_tuft`, `mane_lock`):
    - **Alpha (`base_color.a`)**: 18–36 tapered root-to-tip individual hair fibers across `u ∈ [0..1]`, dense near root (`v < 0.25`), separating into irregular wispy feathered tips (`v = 0.65..1.0`) so silhouettes break up naturally with zero "clay block" edges!
    - **Albedo (`base_color.rgb`)**: root-to-tip melanin occlusion gradient (darker roots `0.68×`, subtle per-strand melanin jitter `±12%`, lighter sunlit tips `1.12×`).
    - **Normal (`normal`)**: cylindrical cross-strand normals + fine longitudinal fiber grooves (`+V` aligned with `hair_tex.frag.spesh` tangent frame!).
    - **Roughness (`mr.g`) & AO (`mr.r`)**: per-strand roughness breakup (`0.28..0.46`) + deeper inter-strand root occlusion.
  - Mips automatically run through `specula_gpu::preserve_alpha_coverage` (`alpha_cutoff = 0.35`) so hair never thins out at distance.
- **Layered `pilus` Geometry (`pilus.rs`):**
  - **Opaque sculpted scalp under-cap** (fits skull tightly, prevents scalp bald spots, keeps `open_edges == 0` on base volume) **+ layered curved alpha-tested strand cards** (2–3 volumetric tiers: under-layer, mid-body flow, flyaway/framing outer cards following trichion/temple/nape/parting/whorl landmarks) for realistic human styles (`short_crop`, `bob`, `shoulder_layered`, `long_layered`, `ponytail`, `bun`, `curly_afro`, `beard`, `brows`, `lashes`) while keeping `anime_layered` cleanly stylised with crisp silhouette locks!
  - **Creature Silhouette Fur Cards (`BodyPlanData` / `pilus`):** add optional layered alpha-tested fur-tuft cards along silhouette-critical ridges (`lion_mane`, `horse_mane`, `cheek_ruff`, `dorsal_tuft`, `tail_plume`, plus optional `coat_fringe` along chest/haunch/belly/ear rims) shaded by `hair_tex.frag.spesh` (`medulla_scatter = 0.65..0.80`) within strict LOD0–LOD3 budgets.

---

## 3. Shared `Model` Foundations (`specula-model`)

### 3.1 Persisted `ModelLandmark` Table & `AnatomyFacts` on `ModelExtras`

Add two bounded, deterministic metadata fields to `ModelExtras` (`crates/specula-model/src/recipe.rs`):
- **`pub landmarks: Vec<ModelLandmark>`** (capped at `MAX_MODEL_LANDMARKS = 256`):
  ```rust
  pub struct ModelLandmark {
      pub name: String,              // e.g. "head.eye_l.pupil", "hand.grip_l", "trunk.withers", "saddle.seat"
      pub bone_idx: Option<u16>,     // resolved bone index in Model::rig
      pub pos: [f32; 3],             // rest-pose model-space position (metres)
      pub frame: [[f32; 3]; 3],      // orthonormal [right, up, forward] basis in rest model space
      pub radius_m: f32,             // optional contact/grip/eye radius (0 if point-only)
  }
  ```
  - Emitted directly by `homo_body` (all 54 `HeadLandmarks` + body stations + `hand.grip_l/r`, `hand.palm_l/r`, `thumb.tip_l/r`, `index.tip_l/r`, `pelvis.seat`, `foot.ball_l/r`), `homo_head`, `body_plan` (`trunk.withers`, `trunk.croup`, `trunk.chest_keel`, `trunk.waist`, `mouth.*`, `anchor.*`), and custom prop `"sockets"` / `"landmarks"` blocks in recipes (so swords, cups, doors, and saddles declare exact grip/seat/stirrup/rein anchors!).
- **`pub anatomy: Option<AnatomyFacts>`**:
  - `kind` (`"homo_body" | "homo_head" | "body_plan"`), `sex`, `age_years`, `style_mode`, `stature_m`, `head_height_m`, `heads_in_stature`, `eye_radius_m`, `eye_opening_m`, `eye_height_m`, `eye_to_head_ratio`, `eye_height_ratio`, `iris_ratio`, `traits: BTreeMap<String, f32>`, `overrides: BTreeMap<String, f32>`, `bone_ratios: BTreeMap<String, f32>`, `dna_id: Option<String>`.
  - Hash both only when non-empty/Some (backward-compatible content hashes for existing props/Sepulcra assets).

### 3.2 Anatomical Zone Tagging on `forma.rs` & `planum_data.rs`

- Extend `Shape` with an optional parallel `pub zones: Vec<u16>` (empty on regular props; 1:1 with `tris` on `homo_body` and `body_plan`) encoding stable anatomical zone bits (`AnatomicalZone`: `Head = 0`, `Neck = 1`, `Chest = 2`, `Abdomen = 3`, `Pelvis = 4`, `UpperArmL = 5`, `UpperArmR = 6`, `ForearmL = 7`, `ForearmR = 8`, `HandL = 9`, `HandR = 10`, `ThighL = 11`, `ThighR = 12`, `ShinL = 13`, `ShinR = 14`, `FootL = 15`, `FootR = 16`, `Oral = 17`, `Eyes = 18`, plus creature trunk/neck/limb/tail zones).
- Propagated cleanly through Catmull-Clark subdivision and post-LOD simplification so both Wave A anomaly clustering and Wave B post-LOD zone-partitioned under-garment skin masking (`hidden_zones: u32`) share one exact zone map!

### 3.3 Full 15-Bone/Hand Articulated Human Rig (`+30` Bones -> `71` Total, Owner Decision 1A)

- Add opt-in **`hands: bool`** field on `homo_body` and `rig.homo`:
  - Defaults to `false` when `expressions_full == false` (preserving existing `19` and `29`-bone rigs bit-for-bit).
  - When `hands: true` (or default `true` when explicitly requested alongside `expressions_full: true`, while keeping existing `41`-bone tests/fixtures passing when `hands: false` or omitted on legacy 41b fixtures — exact rule: `hands` defaults to `false` unless set `hands: true` in recipe/rig, and all new Part 11c character recipes & exemplars set `hands: true` so ZERO existing 41-bone snapshots break!).
  - Adds **15 bones per hand (`+30` total -> `71` bones, vs. `MAX_BONES = 255`)**:
    - Left (`parent = hand_l`): `thumb_1_l -> thumb_2_l -> thumb_3_l`, `index_1_l -> index_2_l -> index_3_l`, `middle_1_l -> middle_2_l -> middle_3_l`, `ring_1_l -> ring_2_l -> ring_3_l`, `pinky_1_l -> pinky_2_l -> pinky_3_l`.
    - Right (`parent = hand_r`): mirrored `*_r`.
  - Exact bone head/tail positions come directly from `manus::Hand` Greiner (1991) phalanx joints computed in `forma.rs::build_arm_and_hand` (already sculpted as distinct 4-ring quad tubes per digit!).
  - Smooth C2 phalanx LBS weights assigned per ring along each digit (`mcp`, `pip`, `dip`, `tip`) with zero hard kinks and `0` rest-pose self-intersections (`bend` test extended to verify full power-fist & opposed-thumb pinch flexion!).

### 3.4 All 36 Fine Facial Knobs + `homo_head` Overrides + `pilus` Host & Chain Fixes (Owner Decision 3A)

1. **All 36 `facies::Face::table()` knobs in `recipe/procgen.rs`:**
   - Accept all 36 dotted facial override keys (`eye.spacing`, `eye.drop`, `eye.radius`, `eye.set`, `eye.opening`, `eye.height`, `eye.tilt`, `nose.length`, `nose.projection`, `nose.breadth`, `nose.root`, `mouth.drop`, `mouth.breadth`, `mouth.red_upper`, `mouth.red_lower`, `mouth.project`, `mouth.corner_back`, `ear.length`, `ear.breadth`, `ear.protrusion`, `ear.tilt`, `ear.thickness`, `jaw.breadth`, `brow.ridge`, `brow.drop`, `brow.length`, `brow.orbit_height`, `brow.rim_back`, `cheek.prominence`, `cheek.drop`, `chin.breadth`, plus macro shorthands `eye_scale`, `jaw_narrow`, `nose_scale`, `ear_scale`, `brow_ridge`, `iris_ratio`) in `overrides` on **BOTH** `homo_body` and `homo_head` (and `rig.homo`), validated by one shared `KnobSpec` table and `Face::check()`.
   - Reconcile the `iris_ratio` default mismatch (`0.41` everywhere for realistic, `0.50` for anime).
2. **`pilus` sibling host inheritance (`host: "<part_name>"`):**
   - `pilus` may reference a sibling `homo_body`, `homo_head`, or `body_plan` part in the same recipe via `"host": "<part_name>"`, inheriting its exact morphed `HeadLandmarks` / `BuiltPlanBody` (including `style: "anime"`, all 36 facial overrides, `stature`/`weight`/`traits`, and `scales`).
3. **Merge `pilus` `chain_bones` into `Model::rig`:**
   - Run a deterministic post-part rig extension pass in `recipe.rs` that appends `pilus` (and Wave B garment/rein) `chain_bones` (`<= MAX_SECONDARY_BONES`, bumped to `64` in `specula-anim::secondary`) onto `Model::rig` under their verified `chain_host_parents`, preserving exact chain skinning weights instead of folding them back onto `head`/`neck`/`tail_tip`, and recording `SecondaryChainSpec` entries in `ModelExtras` for runtime animation!

---

## 4. Pillar 1: Semantic Map Zoom (`Macro -> Region -> Micro`) & Numeric Anomaly Triggers

### 4.1 Unify `sight_nodes` onto `specula_model::nervus::inspect`
- Eliminate the duplicate parser in `crates/specula/src/nodes_view/inspect.rs` (`parse_body_style` dropping 5 overrides!) by calling one shared parser/builder from `specula-model` and wiring `nervus::inspect` (`orbital_clearance`, face thirds/fifths, bust metrics, hand opposition angles, bad-weight count) plus `planum_data` `jaw_max_edge_stretch` directly into `sight_nodes`.
- Keep sibling `pilus` parts visible to `sight_nodes` for hair-to-scalp gap inspection and `pilus` knob discovery.

### 4.2 Semantic Zoom Levels & Region Table (`sight_nodes`)
- New `Ask` fields (`nodes_view.rs`):
  - `zoom: "macro" | "region" | "micro"` (optional; default preserves current behavior when omitted, or `"macro"` when `region` omitted and `auto_closeups` requested),
  - `region: Option<String>` (human: `full_body`, `head`, `face`, `eyes`, `mouth`, `nose`, `ears`, `torso`, `pelvis_hips`, `arms`, `hand_l`, `hand_r`, `legs`, `foot_l`, `foot_r`, `hair`; creature: `full_body`, `head_snout`, `mouth_jaw`, `trunk`, `forelegs`, `hindlegs`, `tail`, `mane`),
  - `focus_anomaly: Option<usize>` (auto-frames anomaly `i` at `micro` zoom),
  - `auto_closeups: Option<u8>` (`0..=4` on `picture`: packs primary `macro` frame + up to `K` scoped anomaly close-up tiles into one `<= 2048×2048` contact sheet PNG using `orbit::layout`, with per-tile `one_source` verification!).
- **Overlay scoping across ALL 3 layers (nodes, skeleton bones, calipers):**
  - `macro`: core body joints (19-bone skeleton, suppressing facial/finger micro-bones), body stations, macro calipers only. Zero facial/finger clutter.
  - `region`: strictly bones, landmarks, and calipers owned by `region` (e.g., `face` shows head/jaw + facial bones + B1 face calipers; `hand_l` shows `hand_l` + 15 left finger bones + hand calipers).
  - `micro`: dense sub-region landmarks + local anomaly crosshair/bounds + micro-calipers.
- **Region auto-framing:** when `picture` sets `zoom`/`region`/`focus_anomaly`, `eye` and `target` become optional — camera solves cleanly from the region's posed AABB + canonical viewing direction (`+Z` face/front, `3/4` ear/hand/creature) via `orbit::fit_distance`.

### 4.3 Pure-CPU Numeric Anomaly Detectors (`specula-model::nervus::anomalies`)
All detectors run deterministically on CPU (caller thread, zero GPU dependency, capped at `MAX_ANOMALIES = 16`, sorted worst-first):

| Code | What It Measures (Pure CPU) | Default Warn / Error Threshold |
|---|---|---|
| `eyeball_occluded` | `Proximus` hemisphere ray-visibility from anterior iris/cornea vertices of `eyes` (human) or eye `SpherePartDef` (creature) against body skin mesh | `> 25%` warn / `> 55%` error |
| `orbital_clearance` | Minimum eyelid-to-eyeball clearance across rest + 8 FACS/blink poses (`nervus::inspect`) | `< 0.8 mm` error |
| `organic_sharp_crease` | Shared-edge dihedral / shading-seam angle on organic zones (excluding `TAG_ORAL` inner seam & nostril rim), clustered by dominant zone | `> 2.0%` organic edges `> 65°` |
| `arm_hip_clearance` | Minimum distance / penetration between arm+hand vertex group and torso/hip/thigh vertex group (excluding shoulder weld band) | `< 5.0 mm` warn / `< 0 mm` error |
| `lip_eyelid_gap` | Rest-pose stomion lip gap & palpebral fissure vs. `face.eye_height` | `lip_gap > 3.0 mm` or inverted |
| `jaw_open_stretch` | Max triangle edge stretch at `+35°` creature / `+25°` human jaw open | `> 1.60×` error |
| `hair_scalp_gap` | `Proximus` signed distance from `pilus` scalp-cap / root verts to host skull/neck mesh | `< -3.0 mm` (buried) or `> 12.0 mm` (floating) |
| `bone_outside_mesh` / `landmark_drift` / `ground_contact` | Promoted from existing `skeleton_alignment` & `calipers` | `outside > 0`, `max_dist > 3.5 mm`, `|ground_y| > 2.0 mm` |

Every emitted `Anomaly` carries `{ code, severity, region, metric, value, threshold, unit, at: [f64; 3], bounds, camera: { eye, target, fov_y_deg }, driven_by: Vec<String> }`.

---

## 5. Pillar 2: Single-Source Schema-Derived `driven_by` Handles (`specula-model::knobs`)

- **One authoritative `KnobSpec` registry (`crates/specula-model/src/knobs.rs`)** consumed identically by:
  1. `recipe/procgen.rs` parser validation (ranges, units, defaults),
  2. `model_schema` (within existing `8 KiB` bounds),
  3. `sight_nodes` (`nodes_view/inspect.rs`).
- **Sources derived mechanically (never hand-duplicated):**
  - Corpus knobs (`stature`, `weight`, `build`, `age`, all 14 `traits.*`) derived directly from `specula_corpus::ansur::{statures, mass_indices, traits, row}` — including exact dynamic BMI `[min, max]` for the active `stature` and `coupled_with: ["weight"]`!
  - `homo_body` & `homo_head` overrides derived from one shared `HOMO_OVERRIDE_SPECS` + `facies::Face::table()` (all 36 fine facial knobs + 14 macro shorthands + colors).
  - `body_plan` knobs derived mechanically from `PLAN_SCALE_SPECS` (`overall`, `width`, `height`, `length`, `head_scale`, `snout_length`, `ear_scale`, `tail_length`, `limb_slender`) joined against each node's actual `scale_group` on `BodyPlanData`!
  - `pilus` knobs derived from `PILUS_KNOB_SPECS` shared with `HairParams::validate()`.
- **Bounded wire format in `sight_nodes` (respecting `CONCISE_BYTES = 16 KiB` / `ANSWER_BYTES = 192 KiB`):**
  - Top-level deduplicated `knobs: { "<id>": { path, rig_path?, param?, unit, min, max, current, coupled_with? } }` (reporting `rig_path` whenever `rig.homo` / `rig.body_plan` lockstep applies, and `param` when bound to a recipe `$param`!).
  - Compact `driven_by: ["<id>", ...]` (capped at `<= 6` handles) on every caliper, anomaly, and (in `region`/`micro`/`detailed` views) node.
- **Mechanical Anti-Drift Guarantee (Round-Trip Mutation Test Suite):**
  - Automated integration test iterates over emitted `(caliper/node, knob_id)` pairs across `homo_body` (male/female/anime), `homo_head`, `body_plan` (wolf/lion/horse/dragon), and `pilus`: parses the emitted `path` + `rig_path`, mutates the recipe JSON by a legal `Δ` inside `[min, max]`, rebuilds via `Recipe::build` + `sight_nodes`, and **asserts the build succeeds AND the target caliper/node moves by `> 0.5 mm` in the expected direction!**

---

## 6. Wave A Verification & Exit Bar

1. `examen shaders --check --external-val`: **all stages PASS** (`spirv-val --target-env vulkan1.3` + MSL 3.x + `.spv` sync + RaptorLake guards).
2. Unit & integration tests: `specula-gpu`, `specula-shader`, `specula-model` (including `homo_forma` 4,476 corpus, `atlas_bake` determinism, 71-bone hand rig + `bend` finger flexion, all 36 facial knobs, `pilus` strand cards & chain rig merge, `Proximus` anomaly suite, `driven_by` round-trip mutation suite), `specula-anim`, and `crates/specula` (`nodes_view::`).
3. **Real RTX 4090 Vulkan visual showcase (`part11c_wave_a_captures`, `vulkan_validation_enabled: true`, `0` errors):**
   - Side-by-side **Part 11b baseline vs. Wave A realism** (male/female P50 + Fitzpatrick V + anime faces & bodies with Skin SSS + Anatomical UV Atlas + Eye Atlas + feathered `pilus` strand-card hairstyles; articulated 15-bone hand close-up curling fingers + opposed thumb; creatures with coat/fur/scale UV atlases + fur tufts; Semantic Map Zoom `macro` -> `region` -> `micro` + anomaly-triggered auto-closeup sheet).
4. **Cold `sight-skeptic` visual audit** (fresh eyes, `0` P0s) + **Adversarial Review** (fixes verified) before launching Wave B!
