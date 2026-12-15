# Design: Anatomical Accuracy, Visible Nodes, Silhouettes, Hair/Fur & Dynamic Expressions (M6 Part 11b)

Status: **authoritative design spec for M6 Part 11b** ([ROADMAP.md](../ROADMAP.md), M6 Part 11b; [PART11_11B_HANDOFF.md](PART11_11B_HANDOFF.md); [NERVUS.md](NERVUS.md); [FABRICA.md](FABRICA.md); [CORPUS.md](CORPUS.md)).

## 1. Owner Mandate & Core Principle (2026-12-16)

1. **Accuracy first on human & creature base bodies and silhouettes:** Every default `homo_body`, `homo_head`, `homo/manus`, and `BodyPlanData` creature mesh is upgraded **directly** (no opt-in polish flag). Real-world anatomical proportion and silhouette fidelity take precedence over surface ornament.
2. **Animation skeletons, meshes, shapes, and nodes are one unified system:** A rig skeleton, its base mesh, its style/proportion morphs (`BodyStyleOverrides`, `FaceOverrides`, creature `scales`), its anatomical landmark nodes, and its hair/fur anchors are derived from **one shared deterministic geometry source**. Resizing or morphing moves bones, nodes, mesh, and hair together with zero drift.
3. **Nodes and proportions must be visually visible AND numerically measurable by agents:** Extend `sight_nodes` and skeletal overlays so agents and `sight-skeptic` can **see and measure** both human faces and human bodies — plus all 32+ creature species — with named landmarks, skeleton bone overlays, caliper lines, mesh-to-landmark surface errors (mm), bone-inside-mesh checks, and corpus/anthropometric proportion verdicts in **one call** (at rest AND posed).
4. **Hard engine rules (`AGENTS.md`):** Zero third-party crates; Rust-only tooling (Rule 16); strict F2 determinism in `specula-model`, `specula-exemplaria`, `specula-anim`, and `specula-shader` (`BTreeMap`/`BTreeSet`, `specula_core::dmath`, zero `HashMap`/wall-clock/threads); every number tagged `MEASURED` (with verified research citation) or `ESTIMATE` (explicitly labelled); bounded MCP tool arguments & answers with zero engine-thread blocking (Rule 15).
5. **100% Part 4/5 contract preservation:** Preserve 4,476-body ANSUR II corpus tolerances, `0` self-intersections / `0` flipped triangles across functional-ROM bends, watertight manifolds (`0` open edges, `0` turned faces), existing rig bone names (new facial/hair bones are strictly additive/optional), exact ground contact (`y = 0`), gait checks (`footfalls`, `stride`, H10), JSON plan-as-data parity, and realistic/anime/stylised morphs. Affected exemplar specimen hashes in `crates/specula-exemplaria/tests/library.rs` are re-pinned intentionally with explicit provenance notes.

---

## 2. Pillar 1 — Visible Nodes, Skeleton Alignment & Proportion Measurement Instrumentation

### 2.1 Closing the Current Visibility Gap (`crates/specula/src/nodes_view.rs`)

Today `sight_nodes` ([nodes_view.rs](../../crates/specula/src/nodes_view.rs)) only reads legacy unrigged `{"op": "homo"}` SDF fields and explicitly refuses rigged recipes (`"skinned"`) as well as modern `{"op": "homo_body"}`, `{"op": "homo_head"}`, and `{"op": "body_plan"}` recipes. Part 11b closes this gap completely while keeping legacy `{"op": "homo"}` bit-identical:

| Recipe Op | Rest Nodes | Posed Nodes (FK / Live Entity) | Visual Overlay (`picture`) | Numeric Proportion & Rig Report |
|---|---|---|---|---|
| `homo` (legacy) | Unchanged (`vinculum::of_homo_planned`) | Unchanged (rest only) | Unchanged | Unchanged |
| `homo_body` (unrigged or rigged) | **New:** full body corpus stations + all 19–41 rig joints + all 54 `facies` face landmarks + B13 trunk/bust landmarks + `manus` hand/thumb + `pes` foot + hair anchors | **New:** transforms every node & bone by the entity's posed skeleton (`live_pose: true` or explicit `pose` / `clip`+`t`) via owning bone/weights | **New:** labelled dots (colour-coded by category), bone skeleton sticks, anatomical caliper lines, optional mesh-error ticks over `clay`/`normals`/`curvature`/`stripes`/`world` | **New:** `body_proportions` (24 ANSUR II marks + B13 bust/trunk + ratios), `face_proportions` (B1/NIOSH/3D Facial Norms + 54 landmark surface errors + eyelid/cornea clearance), `skeleton_alignment` (bone containment + weight sum + symmetry) |
| `homo_head` (unrigged or rigged) | **New:** all 54 `facies` landmarks + neck/head/jaw/facial rig pivots + ear/eyelid/cornea landmarks + hair/beard/brow/lash anchors | **New:** posed jaw/facial expression transforms | **New:** close-up face nodes, facial rig bones, face-thirds & face-fifths calipers | **New:** `face_proportions` + `skeleton_alignment` |
| `body_plan` (32+ creatures, unrigged or rigged) | **New:** every rig bone head/tail + dorsal spine/withers/croup/chest/waist stations + snout/upper-lip/lower-lip/jaw-hinge/oral-pocket + ear/eye/paw/hoof/wing/tail + fur/mane anchors | **New:** posed skeleton (e.g. walk, gallop, flap, **jaw open 35°**) | **New:** creature nodes + skeleton sticks + withers/rump/jaw-opening calipers | **New:** `creature_proportions` (withers/rump/chest/waist/haunch-vs-fore ratios, jaw-open edge-stretch ratio, ground contact, bone-inside-mesh containment) |

### 2.2 Unified One-Source Node & Measurement Architecture (`specula-model::nervus::inspect`)

A deterministic, pure-CPU inspection module in `specula-model` computes every node, link, caliper, and measurement directly from the built mesh (`BuiltBody`, `BuiltHead`, `BuiltPlanBody`), its `Rig`, and its corpus/anthropometric target tables — never from pixels:

1. **Human Face Proportion Suite (`FaceProportions`, grounded in [B1](../research/library/B1-face-measurements.md), [B9](../research/library/B9-face-teeth-eye-ear-dimensions.md), [B5](../research/library/B5-eyes.md)):**
   - **All 54 `facies` landmark surface errors (`mesh_surface_dist_mm`):** exact Euclidean distance from each emitted landmark (`sellion`, `pronasale`, `subnasale`, `alare_l/r`, `labiale_superius/inferius`, `stomion`, `cheilion_l/r`, `menton`, `gonion_l/r`, `zygion_l/r`, `tragion_l/r`, `eye_l/r.*`, `brow_l/r.*`, `ear_l/r.*`, `cheek_l/r.apex`) to the finalized mesh surface. Target: `<= 2.0 mm` mean, `<= 3.5 mm` max on realistic adults.
   - **Caliper ratios & dimensions against B1 sex-specific means ± SD:**
     - Head length (`g–op`: F `189.8 ± 7.4 mm`, M `199.5 ± 7.0 mm`), head breadth (`eu–eu`: F `147.8 ± 5.2 mm`, M `154.3 ± 5.5 mm`), cranial height (`t–v`: F `126.5 ± 6.5 mm`, M `131.1 ± 6.2 mm`).
     - Morphological face height (`se–me`: F `113.1 ± 6.1 mm`, M `122.6 ± 6.7 mm`), bizygomatic width (`zy–zy`: F `133.8 ± 5.6 mm`, M `142.6 ± 6.2 mm`), bigonial jaw width (`go–go`: F `110.1 ± 8.9 mm`, M `120.4 ± 10.4 mm`), facial index (`se–me / zy–zy`), jaw-to-face ratio (`go–go / zy–zy`).
     - Face thirds (`trichion–glabella`, `glabella–subnasale`, `subnasale–menton`) and face fifths (`ex–en` fissure F `27.7` / M `28.6 mm` vs intercanthal `en–en` F `31.3` / M `33.0 mm`, IPD F `61.7` / M `64.0 mm`).
     - Nose (`se–sn` F `48.2` / M `52.0 mm`, `al–al` F `33.2` / M `36.6 mm`, protrusion F `19.8` / M `21.1 mm`), philtrum (`sn–ls` F `14.0` / M `15.7 mm`), vermilion heights (`upper` `7.6 mm`, `lower` `8.9 mm`), mouth width (`ch–ch` F `48.0` / M `51.1 mm`).
     - Ears (length F `59.4` / M `64.2 mm`, breadth F `33.2` / M `36.1 mm`, protrusion F `20.4` / M `23.2 mm`, top aligned near brow-peak level, bottom near subnasale).
   - **Orbital & articulation checks:** minimum signed clearance between eyeball cornea/sclera and eyelid mesh across rest, `blink` (AU45), `squint` (AU7), `surprised` (AU5), and `±25°` gaze (`>= 0.8 mm` clearance — zero poke-through); TMJ jaw hinge alignment (`tragion`-derived pivot inside mandibular ramus).
2. **Human Body Proportion Suite (`BodyProportions`, grounded in [CORPUS.md](CORPUS.md), [B13](../research/library/B13-female-cross-sections.md), [A9](../research/library/A9-hand-dimensions.md)):**
   - All **24 ANSUR II corpus measurements** (`Homo::forma_marks()`): stature, bideltoid, chest/waist/buttock/hip breadths, depths & girths, thigh/lower-thigh/calf/ankle/biceps/forearm/wrist/neck/head girths, head length/breadth, crotch height, arm span.
   - **Silhouette & anatomical proportion checks:** heads-in-stature ratio (`~7.2–7.8` adults), waist-to-hip ratio (female `~0.74–0.82`, male `~0.84–0.92`), shoulder-to-hip ratio, clavicle/acromion slope, sagittal spine S-curve (thoracic kyphosis + lumbar lordosis + gluteal projection), **B13 female bust landmarks** (`SN-N` ~`21.6 cm` scaled by trunk height, `BBW` ~`14.3 cm`, `N-IMF` ~`7.5 cm`, `N-S` ~`10.0 cm`, `BP` standing projection, IMF at 5th–6th rib level), Greiner 1991 hand/digit proportions + rest-thumb palmar opposition angle (`28–42°` volar opposition + `20–35°` axial pronation), and foot length/breadth/arch + exact `y = 0` ground contact.
3. **Creature Proportion & Jaw Suite (`CreatureProportions`, grounded in [C1](../research/library/C1-mammal-proportions.md), [C3](../research/library/C3-birds.md), [C11](../research/library/C11-quadruped-cross-sections.md)):**
   - Withers height, rump height, trunk length, chest depth/width, waist tuck ratio, hindquarter-to-forequarter cross-section ratio (felid `19.8%` vs `15.1%`, canid balanced `~18.5%`, equine gluteal croup), head/snout length & width, exact `min_y = 0 ± 0.5 mm` ground contact.
   - **Jaw-open oral-pocket integrity check:** poses the creature's `jaw` bone to `+35°` and measures maximum quad edge-stretch ratio across lip/oral rings (must stay `<= 1.45×`, zero self-intersections, zero open edges, non-zero oral cavity aperture height).
4. **Skeleton-to-Mesh & Shape Alignment Suite (`SkeletonAlignment`, Humans & Creatures):**
   - **Joint-in-volume containment:** casts deterministic ray parity / signed checks for every non-root rig bone `head` (and segment midpoint) confirming every anatomical joint lies strictly inside its closed mesh shell (exceptions only for explicit exterior root bone `root` at ground origin and exterior attachment tips).
   - **Joint-to-surface symmetry:** mirrors left/right joint pairs (`_l`/`_r`) across `X = 0` confirming `<= 0.1 mm` bone asymmetry and `<= 0.5 mm` surface radius asymmetry at rest.
   - **Weight integrity:** every mesh vertex has `sum(weights) == 255`, zero out-of-range joint indices, zero non-zero weight on root bone `0`, and smooth continuous weight gradients across every joint loop (verified by `0` self-intersections & `0` flipped triangles across functional-ROM bends).
   - **Shape-morph lockstep:** under `BodyStyleOverrides` (e.g. `anime`, custom `head_scale`/`trunk_scale`/`leg_scale`/`torso_width`) and creature `scales`, asserts that every rig bone, landmark node, and hair anchor transforms identically with the mesh (`delta <= 1.0 mm`).

### 2.3 Visual Overlay Upgrades (`sight_nodes` & `sight_frame`)

- **`sight_nodes` picture options (additive, backward-compatible):**
  - `picture: { entity, form, labels, show_skeleton?: bool, show_calipers?: bool, live_pose?: bool }`
  - `show_skeleton: true` paints rig bones as crisp directed tapered segments with distinct joint pivot rings directly over the rendered body/face/creature.
  - `show_calipers: true` draws key anatomical measurement spans (face thirds/fifths, bizygomatic/jaw/mouth/nose/ear spans; body height stations, shoulder/bust/waist/hip widths; creature withers/rump/jaw-aperture) with millimetre/ratio tags directly on the capture from the exact same `InspectReport` numbers returned in the JSON payload (`one_source` calibrated pixel-exact!).
  - `sight_frame { overlays: ["skeletons"] }` gains joint pivot markers and optional bone-name labels (`overlay_entities` filtered, bounded by `MAX_LABELS`) so animated filmstrips (`anim_filmstrip`) and live captures clearly display bone-to-mesh tracking during motion.
- **Rule 15 ceilings preserved:** `MAX_NODES = 256`, `MAX_LINKS = 512`, `MAX_LABELS = 64`, `ANSWER_BYTES = 192 KiB`, caller-thread placement / `Engine::offload`, zero engine-thread blocking.

---

## 3. Pillar 2 — Human Base Bodies, Heads, Hands & Biped Walk Accuracy

### 3.1 Human Body & Torso Musculature (`crates/specula-model/src/homo/forma.rs`)

Replace the uniform symmetric `superellipse_pt` rings and crude scalar `bust_amp`/`glute_amp` offsets with anatomically profiled cross-sections driven by corpus dimensions + [B13](../research/library/B13-female-cross-sections.md) / [A13](../research/library/A13-trunk-sections.md) / [A14](../research/library/A14-muscle-thickness.md) / [R9-A2](../research/library/R9-A2-muscle-and-fat-shapes.md):

1. **Higher vertical trunk resolution where anatomy turns:** Expand torso control rows cleanly (pure-quad, 1-to-1 welded to `caput` collar, armhole, and leg crotch bridge) to articulate distinct anatomical landmarks: suprasternal notch/clavicle, upper chest (`T3/T4`), pectoral/bust apex (`T5/T6`), inframammary crease / lower pectoral border (`5th–6th rib`, Wang 2023), costal arch (`T10`), natural waist (`L3`), iliac crest, greater trochanter / hip apex, gluteal apex & subgluteal fold, and perineal crotch.
2. **Sex-differentiated thoracic & bust geometry (`B13`, `MEASURED` proportions + `ESTIMATE` surface blending):**
   - **Female:** teardrop-profiled paired breast mounds anchored by Huang 2017 ratios scaled to corpus trunk height & chest breadth/depth (`SN-N` ~`21.6 cm`, `BBW` ~`14.3 cm`, `N-S` ~`10.0 cm`, `B-B` sternal cleavage gap ~`1.75 cm`, `N-IMF` ~`7.5 cm`, `BP` standing projection constrained so chest depth & tight-tape chest girth stay strictly inside ANSUR II corpus bounds), crisp-yet-smooth inframammary under-contour at the 5th–6th rib level, softer T5 subcutaneous transition, and natural tapered lower ribcage into the waist and iliac curve.
   - **Male:** flatter, broader upper thoracic cage with distinct clavicular shelf, bilateral pectoralis major plates separated by a subtle sternal furrow, defined lower pectoral edge, subtle costal/oblique taper, stronger latissimus dorsi V-taper on the back, and firmer L3 abdominal profile (reflecting Marquardt 2025 CT visceral vs subcutaneous distribution).
3. **Shoulders, back & pelvis:** Defined clavicle ridge and sternocleidomastoid collar transition; sculpted deltoid cap rounding smoothly from the acromion into the biceps/triceps groove (no blocky shoulder corner or shelf); scapular relief + paraspinal thoracic furrow + natural lumbar lordosis curve on the back; defined iliac crest and distinct gluteal fullness with natural subgluteal fold and clean midline cleft (no flat-board back or boxy seat).
4. **Limb musculature & joints (`Hassler 2021`, `A14`, `R9-A2`):**
   - **Thigh & knee:** anterior quadriceps sweep (rectus femoris + vastus lateralis/medialis), posterior hamstring fullness, clean patella + suprapatellar contour + popliteal hollow behind the knee.
   - **Lower leg & ankle:** asymmetric medial/lateral gastrocnemius heads (higher lateral/medial belly, tapering cleanly into the Achilles tendon) and distinct medial/lateral malleoli at the ankle (`bimalleolar_breadth`).
   - **Upper arm & forearm:** deltoid insertion taper, subtle biceps/triceps front-back contour, olecranon elbow definition, proximal brachioradialis/flexor bulk tapering smoothly to the oval wrist.
5. **Preserved quantitative & bend guarantees:** Every body across the 4,476-body ANSUR II corpus grid passes all 24 `Homo::forma_marks()` tolerances; functional-ROM `bend` sweeps (Male & Female) hold **`0` self-intersections and `0` flipped triangles** with smooth volume-preserving joint weights.

### 3.2 Relaxed Opposed Rest-Thumb & Hand Polish (`homo/manus.rs`, `homo/forma.rs`)

- **Observed defect:** Today `forma.rs:2621–2639` extrudes the thumb nearly flat in the palm plane (`scale(h_out, -0.18)`), reading stiff and paddle-like.
- **Fix:** Sculpt a natural relaxed anatomical rest hand preserving all Greiner 1991 link lengths and digit breadths:
  - Rotate the thumb CMC/metacarpal out of the palm plane into true **volar opposition (`32–38°` palmar tilt + `25–30°` pronation toward the fingers)** with a sculpted **thenar eminence** bulge on the radial palm, clean **hypothenar** pad on the ulnar palm, gentle transverse **palmar arch**, crisp interdigital webbing (`crotch 1..4`), slight natural relaxed finger cascade flexion (`~8–16°` progressive curl from index to little finger, strictly keeping zero self-intersection), and softly tapered fingertip pads.
  - Emit exact matching thumb & finger landmark nodes in `sight_nodes` so hand proportions and thumb opposition angle are directly verifiable visually and numerically.

### 3.3 Close-Up Human Head & Face Polish (`crates/specula-model/src/homo/caput.rs`)

- **Observed defects:** Coarse `11×17` half-grid leaves blocky eye sockets, flat nasal alae/philtrum, simple ears, coarse lip/jaw planes, and tight eyelid margins under strong expressions.
- **Upgrades (pure-quad, landmark-pinned to all 54 `facies` landmarks, zero poles on critical expression regions):**
  - **Refined facial topology:** Upgrade the half-head control cage with concentric quad edge loops around the **orbital/eyelid ring**, **nasolabial/mouth ring**, and **ear attachment** so Catmull-Clark `subdiv = 1` produces crisp anatomical planes with zero shading artifacts or `smooth_angle` creases.
  - **Eyes & orbital clearance:** Sculpt true upper-eyelid supratarsal crease, rolled upper/lower lid margins with thickness (`~1.8 mm`), crisp medial/lateral canthi (`en`/`ex`) and lacrimal caruncle pocket, seating eyeballs with guaranteed `>= 0.8 mm` radial clearance under the lid shell across rest, `blink`, `squint`, `surprised`, and `±25°` gaze (zero eyeball poke-through).
  - **Nose:** Sculpted glabella-to-sellion concavity, defined bony/cartilaginous nasal bridge, distinct rounded tip (`pronasale`), flaring nasal alae (`alare_l/r`) with recessed alar crease, columella, and subtle recessed nostril openings (manifold closed pocket, zero open edges).
  - **Lips, philtrum & chin:** Concave philtral dimple + columns (`crista philtri`), defined Cupid's bow, full rolled upper/lower vermilion lips matching 3D Facial Norms heights (`7.6 / 8.9 mm`), crisp oral commissure pockets (`cheilion_l/r`), closed watertight inner oral cavity (so open-mouth speech/surprise never exposes backfaces), labiomental sulcus, and sculpted chin boss (`menton`) flowing cleanly along the mandibular border to `gonion`.
  - **Ears (`R9-B3`):** Multi-ring sculpted pinna pinned to the 5 ear landmarks (`top`, `bottom`, `back`, `front`, `lobe`) showing outer rolled **helix**, inner **antihelix** ridge, recessed **concha** bowl, anterior **tragus** tab, and distinct **earlobe**.
  - **Style morph fidelity:** Realistic, anime (`StyleOverrides::anime()`), and stylised morphs drive the exact same 54 landmarks + refined edge loops cleanly with zero shading seams or turned faces.

### 3.4 Biped Walk Arm-Carry Fix (`specula-anim/src/gen/gait.rs`, `specula-exemplaria/src/plans/biped.rs`)

- **Observed defect (carried from Part 6):** Humanoid figures are built in a `35°` A-pose (`arms = 35°`); `gait.rs` swings `upperarm_l/r` forward/back around X without first adducting them down from the `35°` rest spread, so characters walk with stiff `35–40°` abducted arms.
- **Fix:** In `specula-anim/src/gen/gait.rs` (when `body.arms` have non-zero rest abduction detected from `Skeleton::heads`/`tails`), automatically compute the rest-pose arm abduction angle and apply an exact deterministic adduction offset toward a natural side-hanging clearance (`~6–8°` from vertical, scaled smoothly by hip/thigh width so hands never clip the thighs!) before layering Killeen 2017 (`H10`) contra-lateral arm swing and gentle elbow flexion (`~12–22°`). Verified by both `gait_checks` (zero hand-thigh penetration, exact H10 swing range) and `sight-skeptic` walk filmstrips.

---

## 4. Pillar 3 — Creatures: Separated Upper/Lower Jaw Oral Pocket, C11 Musculature & 32+ Species Polish

### 4.1 Critical Manifold Bug Fix: Separated Creature Jaws & Closed Oral Pocket (`planum_data.rs`)

- **Root cause (`crates/specula-model/src/nervus/planum_data.rs:1778–1789`):** Today `BodyPlanData::mouth` does not separate the upper and lower lips — it pinches a single continuous trunk column `c == m.split_col` inward and assigns `jaw` weights below it. Opening the jaw stretches one column of quads vertically across the mouth gap like taffy.
- **Exact manifold replacement (species-agnostic, pure quads, 0 open edges, 0 turned faces):**
  1. For rows `r in m.row_start..=m.row_end`, split the continuous half-trunk column `c == m.split_col` cleanly into TWO coincident-at-rest (or slightly parted) lip-margin chains:
     - **Upper lip chain (`u_lip[r]`):** weighted `100%` to the upper skull bone (`head` / trunk row's base weights) for `r > m.row_start`, sharing the single commissure vertex at `r == m.row_start` (weighted smoothly `55% head / 45% jaw` so the mouth corner hinges cleanly with zero gap).
     - **Lower lip chain (`l_lip[r]`):** weighted `100%` to `jaw_bone` for `r > m.row_start`, sharing the commissure vertex at `r == m.row_start`.
  2. **Front snout cap separation (`r == m.row_end`):** The front tip of the upper jaw (muzzle/rhinarium/upper beak) caps cleanly down to `u_lip[m.row_end]`, while the lower jaw/chin caps cleanly up to `l_lip[m.row_end]` — leaving an authentic horizontal mouth slit from `m.row_start` to `m.row_end` across the symmetry plane `X = 0`!
  3. **Closed inner oral pocket (`oral_depth`):** Both `u_lip` and `l_lip` fold inward along their lip thickness (`lip_roll`) into an interior mouth cavity colored with `m.oral_color`:
     - **Upper palate roof** (midline `X = 0` to `u_lip`, weighted `100% head`),
     - **Lower mouth floor / tongue bed** (midline `X = 0` to `l_lip`, weighted `100% jaw`),
     - **Posterior throat wall** at `r == m.row_start` closing the back of the oral cavity seamlessly from upper palate to lower floor + commissure corner (`50/50 head/jaw`).
  4. **Mathematical guarantee:** At `+35°` jaw rotation, the upper jaw and palate stay rigid on `head`, the lower jaw and mouth floor swing cleanly on `jaw`, the mouth opens to reveal a dark closed interior pocket with zero wall stretching (`edge_stretch <= 1.45×`), `0` open edges, `0` non-manifold edges, `0` turned faces, and works identically for **every** creature plan declaring `mouth` (`wolf`, `fox`, `dog`, `lion`, `tiger`, `leopard`, `cat`, `bear`, `horse`, `deer`, `boar`, `pig`, `crocodile`, `dragon`, `wyvern`, `griffin`, `eagle`/`raven`/`owl` beaks, etc.).

### 4.2 Species-Agnostic Musculature Profiles & 32+ Species Silhouette Polish

- **Additive `BodyPlanData` contour fields (100% backward-compatible JSON defaults):**
  - Optional per-trunk-section `profile` contour modifiers: `dorsal_crest` (withers/spine ridge), `ventral_keel` (deep thoracic sternum / avian keel), `flank_tuck` (athletic lumbar narrowing), `shoulder_flare` (scapular/deltoid bulk), `haunch_swell` (pelvic/gluteal musculature).
  - Optional per-branch-station asymmetric radii (`rx`, `ry_front`, `ry_back`, `muscle_offset`) allowing true anatomical limb silhouettes (proximal triceps/biceps/quad/hamstring bulk tapering cleanly across elbow/stifle/hock/fetlock to distinct paws, toes, claws, or hooves) and hollowed/curved outer ear pinnae.
  - Optional `nodes` / `landmarks` declarations on `BodyPlanData` (and auto-emitted defaults for every trunk station, bone, mouth lip/hinge, and branch tip) consumed directly by `sight_nodes` and `pilus` hair/fur anchors!
- **Targeted species silhouette & anatomy polish across all 4 creature plans (`crates/specula-exemplaria/src/plans/`):**
  - **`quadruped.rs` (`18` kinds):** Apply `C11` musculature profiles — felids (`lion`, `tiger`, `leopard`, `cat`) heavier hindquarter (`19.8%` vs `15.1%`) + deep flexible lumbar + broad blunt muzzle + **remove the inflated `"claw"` neck tube (`quadruped.rs:976`) on `lion`, replacing it with a real landmark-anchored `pilus` layered mane**; canids (`wolf`, `fox`, `dog`) deep chest keel + athletic greyhound waist tuck + balanced limb taper + tapered brush tail + pointed cupped ears; equids (`horse`, `zebra`) high withers + dominant gluteus medius / biceps femoris rounded croup (`Payne 2005`) + long arched crest neck + refined hoof/fetlock + `pilus` crest mane & tail; ursids (`bear`) heavy shoulder hump + stout plantigrade limbs; cervids/bovids/suids/reptiles (`deer`, `elk`, `bull`, `cow`, `sheep`, `boar`, `pig`, `elephant`, `crocodile`, `rat`) species-accurate spinal profiles, muzzles/snouts, hooves/paws, and separated jaws!
  - **`biped.rs` (`6` kinds):** Upgrade humanoid/fantasy bipeds (`human`, `elf`, `dwarf`, `orc`, `goblin`, `troll`, etc.) on top of the upgraded `homo_body` / `BodyPlanData` silhouettes + natural walk arm carry.
  - **`winged.rs` (`4` kinds: `dragon`, `wyvern`, `griffin`, `bat`):** Separated horned/snouted jaws with closed oral pockets, muscular thoracic pectoral keel anchoring wings, clean wing-membrane/phalanx contour, sculpted limbs/claws, and sinuous tapered tails.
  - **`bird.rs` (`4` kinds: `eagle`, `owl`, `raven`, `duck`/waterfowl):** Separated upper/lower hooked or flat beak halves with closed oral cavity, prominent avian sternum keel, feathered/tapered wing folds, distinct tarsometatarsus + grasping talons/webbed feet, and fan tail plumes.
- Re-pin affected specimen hashes in `crates/specula-exemplaria/tests/library.rs` with explicit commit messages documenting each deliberate geometry improvement.

---

## 5. Pillar 4 — Deterministic UVs, Tangents & Organic Surface Micro-Detail

1. **Seam-Clean Deterministic UVs & Tangents (`homo/forma.rs`, `homo/caput.rs`, `nervus/planum_data.rs`):**
   - Generate deterministic `(u, v)` coordinates directly on the control cage and interpolate through Catmull-Clark subdivision (respecting seam splits along the posterior midline / inner limbs / under-jaw so front faces, chests, hands, and flanks remain completely seam-free!).
   - Compute deterministic MikkTSpace-style / analytic tangent frames `[tx, ty, tz, handedness]` (using `dmath`, zero `HashMap`) so normal maps and anisotropic hair tangents shade identically on every platform and backend.
2. **Procedural Organic Micro-Detail Presets (`crates/specula-model/src/texgraph.rs`, `style.rs`):**
   - Add six built-in deterministic `TexGraph` material micro-detail presets selectable via `style.json` / recipe material parameters (strictly bounded by `texgraph::MAX_WORK` and `MAX_MODEL_GPU_BYTES`, default `256×256` on iGPU-friendly budgets):
     - **`skin`:** multi-octave fine pore + micro-crease height -> subtle tangent-space normal map, regional roughness modulation (nose/forehead slightly smoother, cheeks/arms matte), faint warm/cool melanin & capillary mottling, subtle crease AO.
     - **`fur`:** directional anisotropic strand-flow noise -> normal + strand-aligned roughness + guard/underfur mottling (`C8` coat pattern compatible).
     - **`scales`:** overlapping Worley/hex shingle height -> crisp bevelled scale normals, glossy ridge / matte groove roughness, subtle iridescent/melanin variation.
     - **`feathers`:** directional rachis + barbule chevron pattern -> normal + soft anisotropic sheen roughness.
     - **`chitin`:** smooth high-spec carapace micro-pitting + suture crease AO.
     - **`horn_claw`:** longitudinal keratin growth ridges + transverse growth rings -> normal + tip-to-base roughness gradient.

---

## 6. Pillar 5 — Landmark-Anchored Parametric Hair & Fur (`specula-model::pilus`)

### 6.1 Data-Driven Parametric Generator (`crates/specula-model/src/pilus.rs`)

Pure-number deterministic generator (`SIMULATION`, `dmath`, zero `HashMap`) anchored directly to emitted `HeadLandmarks` (human: `trichion`, `crown_whorl`, `vertex`, `temple_l/r`, `ear_l/r.top`, `nape`, `brow_l/r.{inner,peak,outer}`, `eye_l/r.{inner,upper,lower,outer}`, `subnasale`, `cheilion_l/r`, `menton`, `gonion_l/r`) and `BodyPlanData` creature anchors (neck dorsal crest, lion mane collar, cheek ruff, dorsal spine ridge, shoulder tufts, tail tip):

- **Core numeric parameters (`HairParams` / `FurTuftParams`):**
  - `style`: named preset (Human scalp: `short_crop`, `bob`, `shoulder_layered`, `long_layered`, `ponytail`, `bun`, `curly_afro`, `anime_layered`; Facial: `stubble`, `short_beard`, `full_beard`, `mustache`; Eyes: `brows`, `lashes`; Creature: `lion_mane`, `horse_mane`, `cheek_ruff`, `dorsal_tuft`, `tail_plume`).
  - `length_m`, `curl_class` (Loussouarn I–VIII mapped directly to `B6b` §1.2 curve diameters: I `> 10.8 cm`, II `5.7–10.8`, III `3.1–5.7`, IV `1.2–3.1`, V–VI `< 1.2 cm`, VII–VIII tight coil), `part` (`center`, `left`, `right`, `none`), `whorl` (`cw` | `ccw` at crown), `density` (`0.2..=2.0`), `volume` (`0.5..=2.0`), `eumelanin` (`0.0..=1.5`), `pheomelanin` (`0.0..=1.5`), `dye_tint` (optional sRGB), `morph` (`realistic` | `anime` | `stylised`), `seed: u64`.
- **Geometry construction:**
  - **Scalp base cap** offset cleanly (`+2–4 mm`) over the skull so zero bald scalp gaps poke through at grazing angles.
  - **Layered guide ribbons & tapered cards/volumes:** Built along deterministic Catmull-Rom / helical guide splines rooted at scalp/landmark surface normals, flowing away from the crown whorl and parting line, draped clear of the skull/ears/neck/shoulders, with strand-flow tangents (`root -> tip`) encoded in vertex tangents for the `.spesh` anisotropic hair shader (`RENDER_BACKEND.md §7`).
  - **Directional eyebrows & eyelashes (`B6` Rajput 2021 flow):** Brow strips anchored precisely to `brow_l/r.{inner,peak,outer}` and skinned to the brow expression bones so brows deform identically with AU1/AU2/AU4 expressions; upper/lower lash strips anchored to `eye_l/r` lid curves and skinned to `eyelid_up_l/r` / `eyelid_lo_l/r` so lashes sweep seamlessly during blinks without detaching!
  - **Beards & mustaches:** Anchored to jaw/chin/upper-lip landmarks and skinned to `jaw`, `chin`, `lip_up`, `mouth_l/r` so facial hair moves with speech and smiles!
- **LOD Collapse Budgets & 2D Parity:**
  - Explicit deterministic triangle/card ceilings: **LOD0** `<= 4,800` tris (human full hairstyle) / `<= 2,800` tris (creature mane), **LOD1** `<= 1,800` tris (thicker merged cards holding exact silhouette), **LOD2** `<= 650` tris (sculpted volume cap + key silhouette locks), **LOD3** `<= 220` tris (solid silhouette shell, optional `Material::Lit` fallback).
  - Full **2D `sprite_bake` parity**: strand cards render cleanly into orthographic sprite sheets with preserved silhouette and alpha coverage.

---

## 7. Pillar 6 — Deterministic Hair & Fur Secondary Mechanics (`specula-anim::secondary`)

- **Determinism (F2):** Lives in `SIMULATION` crate `specula-anim` (`clippy.toml` enforced: `dmath` only, `BTreeMap`/`BTreeSet`, fixed timestep `dt`, zero `HashMap`/wall-clock/threads). Identical initial state + wind + motion produces bit-for-bit identical bone transforms on every run and platform.
- **Additive Hair/Fur Chain Bones:** `pilus` optionally emits lightweight guide bone chains (`hair_front_l/r`, `hair_side_l/r`, `hair_back_0..3`, `ponytail_0..4`, `mane_0..3`, `tail_plume_0..2`, strictly `<= 24` secondary bones per character, well inside `MAX_BONES = 255`) parented to `head` / `neck` / `chest` / `tail_tip`.
- **Verlet / Spring-Constraint Solver (`SecondaryChainSolver`):**
  - Driven by: parent bone world linear acceleration & angular velocity (natural head-turn inertia & walk bounce), gravity (`-9.81 m/s²`), material stiffness & damping grounded in [B6b](../research/library/B6b-hair-fur-physics-supplement.md) §2 (dry hair baseline `E = 3.85 GPa` vs wet `E = 1.7 GPa` stiffness scaling, hair-on-hair damping/friction `0.12–0.25`, length-scaled bend resistance), and world wind (`effects_wind`: base vector + deterministic sinusoidal/hash spatial gusting).
  - **Anatomical Capsule Colliders (Zero Clipping):** Auto-derived from the character's `MorphedSkeleton` / `BodyPlanData` (`head` cranium ellipsoid/capsule, `neck` capsule, `chest`/upper-torso capsule, left/right `shoulder`/`upperarm` capsules). After each distance-constraint pass (3 deterministic PBD/Verlet iterations), chain nodes penetrating any collider are projected smoothly outside `+ margin_m` (`3–5 mm`), guaranteeing zero skull, face, or shoulder clipping even under gale-force wind or rapid `90°` head turns!
- **Zero-Compute Skinning Integration & iGPU Budget (F3):**
  - Emits ordinary local bone rotations directly into the **existing `Pose` -> GPU skinning bone palette stream** (zero compute shaders required; works identically on Vulkan and Part 13 Metal).
  - Budget target: `<= 0.08 ms` CPU per animated character (24 hair bones, 3 iterations) and `<= 0.05 ms` incremental GPU skinning overhead, verified via `perf_frame` and speed-budget tests.

---

## 8. Pillar 7 — Dynamic Non-Static Human Expressions, Emotions, Truth/Deception Cues & Expressiveness Spectrum

### 8.1 Additive Backward-Compatible Expressive Facial Rig (`homo/forma.rs`, `homo/caput.rs`)

- **`expressions: false` (default):** exact 19-bone rig (`figure::BONES` 0..18 + `jaw` = 18) — bit-compatible with existing 19-bone clips.
- **`expressions: true` (classic 29-bone compatibility):** preserves bone indices `19..29` (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`, `mouth_l/r`, `eye_l/r`) with refined smooth C2 skin weights on the upgraded `caput` mesh.
- **`expressions: "full"` (or `facial_detail: "full"`, additive 12 bones -> 41 bones total, indices `29..41`, still far below `MAX_BONES = 255`):**
  - `brow_in_l`, `brow_in_r` (AU1 medial frontalis raise / AU4 corrugator furrow independently of outer brow!)
  - `brow_out_l`, `brow_out_r` (AU2 lateral frontalis — critical for **unilateral skepticism** and arched surprise!)
  - `eyelid_lo_l`, `eyelid_lo_r` (AU6/AU7 lower-lid orbicularis oculi lift & squint — critical to visually distinguish a **genuine Duchenne smile** from a **fake/polite non-Duchenne smile**!)
  - `nose_l`, `nose_r` (AU9 levator labii alaeque nasi scrunch & AU10 upper-lip sneer / disgust!)
  - `lip_up`, `lip_lo` (AU10/AU16/AU18/AU22/AU23/AU24/AU25 lip parting, pucker, tight press, and crisp bilabial/labiodental speech visemes!)
  - `chin` (AU17 mentalis chin-raise / doubt / pout / suppressed emotion!)
  - `tongue` / `jaw` refinement (jaw drop AU26/AU27 + subtle clench tension).
- **Graceful Rig Fallback (`specula-anim`):** Every expression generator and runtime controller queries `FaceBones::of(skel)` and automatically maps full FACS AU activations onto whichever facial bones exist (`41`-bone full expressive, `29`-bone standard expressive, or `19`-bone jaw-only), never failing or dropping a character.

### 8.2 Full Emotional & Compound FACS Repertoire (`specula-anim/src/gen/expression.rs`)

Grounded directly in [B3-facs-expressions.md](../research/library/B3-facs-expressions.md) (Clark 2020 Table 1 & 3, CK+ Lucey 2010 Table 2, Du & Martinez 2015 Table 3, Schutte 2023 mm displacements, da Cruz 2004 `7.57–9.20 mm` brow raise, Kwon 2023 `86.7%` natural asymmetry) and [B4-visemes.md](../research/library/B4-visemes.md):

- **AU Activation Layer (`AuState`):** All presets compile through a clean deterministic vector of FACS AU intensities (`AU1, 2, 4, 5, 6, 7, 9, 10, 12, 14, 15, 16, 17, 18, 20, 22, 23, 24, 25, 26, 27, 41, 43, 45, 46` — each split into independent **left** and **right** channels!) before solving mm-scaled bone translations/rotations (`head_scale` normalized) + subtle head/neck posture punctuation.
- **18 Built-in Basic & Social Presets:**
  - `neutral` (soft living rest tone, never frozen mannequin)
  - `happy` (genuine **Duchenne**: AU6 cheek/lower-lid raise + AU12 lip-corner pull `~9.3 mm` + AU25 slight part + soft eye crinkle)
  - `polite_smile` (**non-Duchenne**: AU12 lip pull ONLY, zero AU6 cheek/lower-lid engagement, flatter eyes)
  - `smirk` (asymmetric unilateral AU12 + AU14 dimpler + slight contralateral brow drop)
  - `skeptical` (unilateral outer brow raise AU2 + contralateral AU4 lower + AU7 lid tighten + subtle AU14/AU17 lip press/chin raise + `~6°` head tilt/turn)
  - `contempt` (unilateral AU14 dimpler + slight ipsilateral AU10 upper-lip lift + cool half-lid AU41)
  - `angry` (AU4 strong furrow + AU5/AU7 stare/tighten + AU23/24 tense pressed lips or AU10/25 snarl + AU17 chin tension)
  - `disgust` (AU9 nose scrunch + AU10 upper-lip raise + AU17 chin push + AU7 squint)
  - `fear` (AU1+2+4 brows drawn up and together + AU5 wide-eye + AU20 horizontal lip stretch + AU25/26 jaw drop)
  - `sad` (AU1 inner brow raise + AU4 + AU15 lip-corner depressor + AU17 slight quiver/chin + AU41 drooping lids)
  - `surprised` (AU1+2 full brow raise `~8.6 mm` + AU5 wide lids + AU26 jaw drop)
  - `suspicious` (AU4+7 narrowed eyes + AU23/24 pressed lips + slow lateral gaze scan)
  - `amused` (soft asymmetric AU6+12 + micro head tilt + bright gaze)
  - `nervous` (slight AU1+4 tension + AU20/23 lip press + restless micro-saccades + elevated blink cadence)
  - `focused` (mild AU4+7 concentration + suppressed blink rate matching Bentivoglio 1997 reading rate `4.5/min` + steady gaze)
  - `blink` (AU45 asymmetric Kwon 2013 profile: `76 ms` fast close / `58 ms` hold / `438 ms` eased reopen)
  - `wink` (unilateral AU46 + slight ipsilateral AU6 cheek lift)
  - `talk` (B4 viseme cycle synced to syllables / live `lip_flap` with upper/lower lip shaping, brow beats, and subtle head nods)
- **Compound & Arbitrary Blends:** Supports all Du & Martinez 2015 compound names (`happily_surprised`, `happily_disgusted`, `sadly_angry`, `fearfully_surprised`, `angrily_disgusted`, `disgustedly_surprised`, `awed`, etc.) AND custom weighted mixes (`blend: { "skeptical": 0.65, "amused": 0.35 }`, `asymmetry: -1.0..=1.0`, explicit per-AU overrides). Natural human asymmetry (seeded slight L/R amplitude & `20–55 ms` phase offset per Kwon 2023) is enabled by default whenever `expressiveness > 0.25`.

### 8.3 Truthfulness vs. Deception Behavioral Delivery Modifiers (`veracity`)

Composable on ANY preset, compound, or `talk` clip (`veracity: "sincere" | "guarded" | "deceptive"`, `concealed_emotion?: Preset`, `tell_intensity: 0.0..=1.0`, `seed: u64`):

- **`sincere` (truthful):**
  - Spontaneous timing (`Schmidt 2009`: `~0.60 s` smile onset, `~0.74 s` brow onset, smooth gradual offset).
  - Full Duchenne eye/cheek coupling (AU6+12) on positive expressions; steady conversational eye contact with natural `~17–26/min` blinks (`Bentivoglio 1997`) and head nods coherent with speech peaks.
- **`deceptive` (lying / masking / concealing):**
  - **Non-Duchenne mask timing:** Faster deliberate lip pull (`~0.54 s`, `Schmidt 2009`) with attenuated/absent AU6 orbicularis oculi involvement and slightly crisper drop-off.
  - **Leaked micro-expressions (`Yan 2013`, `B3` Table 5):** At deterministic seeded timestamps, brief **`< 0.50 s`** flashes (`0.08–0.24 s` onset, `0.25–0.42 s` total duration) of `concealed_emotion` (defaulting by mask context: e.g. `fear`, `nervous`, `contempt`, `smirk` duping-delight, or `angry`) break cleanly through the surface mask scaled by `tell_intensity`.
  - **Gaze & blink tells (`B5`):** Subtle brief oblique gaze aversion (`eye_l`/`eye_r` saccade `8–16°`, with restrained head lag per Fang 2015) or overly stiff gaze fixation during the statement, accompanied by temporary blink suppression followed by a deterministic post-statement **double-blink recovery flurry** (2× AU45 spaced `~0.35 s`).
  - **Micro-tension & body incongruence:** Subtle lip compression (AU23/24), unilateral corner tension (AU14), jaw/chin clench (AU17), and subtle discordant micro-head-shake (`±2–3°` yaw while delivering an affirmative mask) scaled strictly by `tell_intensity`.
- **`guarded`:**
  - Dampened outer-face amplitude (`~0.55×`), slightly delayed reaction onset, tighter lip baseline (mild AU23), slower deliberate gaze shifts, and minimal head punctuation.

### 8.4 Expressiveness / Temperament Spectrum (`expressiveness: 0.0..=1.5`)

Humans span a wide continuum from nearly impassive poker-faced stoics to vividly animated speakers. Every expression clip and runtime controller takes an explicit `expressiveness` parameter (or named temperament preset):

| Preset | `expressiveness` | Facial Macro Scale | Micro-Life (Blinks, Saccades, Breath) | Head / Neck / Shoulder Punctuation |
|---|---|---|---|---|
| `static` / `stoic` | `0.0–0.25` | Near-zero (`0.0–0.25×`, deadpan/poker-faced) | Minimal subtle blinks & tiny gaze drifts only (`0.2×`) | Virtually still (`0.0–0.1×`) |
| `reserved` | `0.40–0.60` | Controlled, understated (`0.45–0.60×`) | Calm natural blinks, steady gaze (`0.6×`) | Subtle low-amplitude nods (`0.3×`) |
| `natural` (default) | `0.85–1.05` | Authentic human baseline (`1.0×`, Kwon asymmetry) | Full living micro-life: Bentivoglio blinks, micro-saccades, soft breathing, smooth transitions (`1.0×`) | Natural Fang 2015 eye–head lead/follow + conversational nods & tilts (`0.8–1.0×`) |
| `animated` / `theatrical` | `1.20–1.50` | Rich, expansive brows/cheeks/mouth (`1.25–1.50×`) | Lively gaze tracking, vivid brow/speech beats (`1.3×`) | Active head tilts, emphatic nods, and subtle chest/shoulder punctuation synced to speech (`1.3–1.5×`) |

### 8.5 Runtime & Dialogue Integration (`specula-anim` + `crates/specula`)

- **Baked clips:** `anim_generate` / `anim_set` JSON accepts all new `expression` fields (`preset`, `blend`, `au_overrides`, `veracity`, `concealed_emotion`, `tell_intensity`, `expressiveness`, `temperament`, `asymmetry`, `seed`) with bounded schema validation.
- **Deterministic Runtime Facial & Micro-Life Controller (`FacialController` in `specula-anim`, wired in `crates/specula`):**
  - Presentation-side additive layer composited cleanly over base locomotion/idle poses on any rigged entity carrying facial bones — **never mutates simulation state or breaks existing `world_hash` / replay determinism!**
  - Connects directly to Part 6's `AudioService::sample_lip_flap` (`caption.lip_flap`) and dialogue/mood metadata so speaking characters move their jaw, lips, brows, eyes, and head smoothly in real time according to their configured `emotion`, `veracity`, and `expressiveness`.
  - New bounded MCP control parameters on `anim_play` / `anim_expression` (registered in `authority::access`, `toolscope.rs`, `toolkits.rs`, `bounds.rs`, using `trace_event!`).

---

## 9. Verification, Visual `sight-skeptic` Capture Suite & Exit Bar (`PART11B_EXIT.md`)

1. **Automated Quantitative & Geometry Guards (Workspace Tests):**
   - `homo_bodies` 4,476-body ANSUR II corpus sweep passes 100% of 24 marks + new `BodyProportions` (B13 bust/trunk/waist/hip/hand/thumb) and `FaceProportions` (54 landmarks `<= 2.0 mm` mean error, B1/NIOSH/3D Facial Norms ratios, `>= 0.8 mm` eyelid/eyeball clearance in rest/blink/squint/surprised/gaze).
   - `bend` functional-ROM sweeps (Male & Female) hold **`0` self-intersections, `0` flipped triangles**, `0` open edges, `0` turned faces.
   - `SkeletonAlignment` suite passes on human male/female (realistic, anime, stylised) AND all 32+ creature species: every joint inside mesh volume, weight sums == 255, morph lockstep `<= 1.0 mm`, and **creature jaw-open `+35°` oral-pocket check (`edge_stretch <= 1.45×`, `0` open edges)** across every creature with a mouth!
   - `sight_nodes` calibration tests prove `one_source` pixel-exact projection & caliper alignment on `homo_body`, `homo_head`, and `body_plan` (both rest and posed), plus Rule 15 byte/count bounds and zero engine-thread blocking.
   - `pilus` determinism, LOD triangle ceilings, and `secondary` hair-mechanics determinism + zero-capsule-penetration tests + `expression` FACS/deception/temperament unit & determinism tests.
   - `specula-exemplaria` library tests pass with intentionally re-pinned hashes and gait/footfall/H10 walk arm-carry checks.
2. **Cold `sight-skeptic` Visual + Numeric Vulkan Capture Suite (Mandatory):**
   - **Visible Nodes, Skeletons & Proportions Contact Sheets (Owner Focus):**
     - Human male & female body front/side/3-4/back in `clay` + **nodes + skeleton + caliper overlay** alongside full `BodyProportions` numeric tables.
     - Human male & female close-up faces (front/side/3-4, realistic + anime) in `clay` & `lit` + **54-node + facial-rig + face-thirds/fifths caliper overlay** alongside `FaceProportions` tables.
     - Close-up hands (relaxed opposed thumb + thenar eminence + fingers) & ears (`clay` + `normals` + nodes).
     - Creatures (`wolf`, `lion`, `horse`, `tiger`, `bear`, `eagle`, `dragon`) turnarounds + **skeleton & node overlays** + **open-mouth `+35°` close-ups** proving clean separated oral pockets with zero taffy wall stretching.
   - **Hair, Fur, Micro-Detail & Mechanics:**
     - Parametric human hairstyles (`short_crop`, `bob`, `long_layered`, `ponytail`, `curly_afro`, `anime_layered`), beards, brows/lashes at LOD0/LOD1/LOD2 + 2D sprite sheet + lion layered mane & horse crest mane shaded by the `.spesh` anisotropic hair/fur shader.
     - Wind-blown & head-turn hair/mane motion filmstrip proving smooth secondary motion, zero skull/shoulder clipping, and `perf_frame` iGPU budget compliance.
   - **Dynamic Expressions, Truth/Deception & Temperament Filmstrips:**
     - Genuine Duchenne `happy` vs. non-Duchenne `polite_smile` vs. `deceptive` masked smile + leaked `< 0.5 s` micro-expression frame (`fear`/`contempt`/`smirk`), plus `skeptical`, `angry`, `disgust`, `fear`, `sad`, `surprised`, `contempt`, `suspicious`, `talk`.
     - Side-by-side temperament filmstrip comparing `stoic` vs. `reserved` vs. `natural` vs. `animated` human expressiveness + fixed natural-arm-swing biped walk filmstrip.
3. **2 Independent Adversarial Review Rounds + Full Workspace Gate:**
   - Round 1 (fresh Reviewer + Challenger) -> fix all findings -> Round 2 (fresh Reviewer + Challenger) -> fix all findings.
   - Single-shot `cargo run -p specula-examen -- gate --all` + relevant `examen live` checks green before requesting merge/push approval.
