# Base-Model Accuracy & Procedural Mutation-Invariance Gaps

> Architectural notes captured after completing the Sight Next (`S1–S3`) and 8-Domain Human Model Overhaul (`M1–M5`) plans and resolving the 7,107-test `examen gate` regression sweep.
>
> **Scope:** Pure base-model anatomical accuracy and mutation invariance across arbitrary P5–P95 builds, custom proportions, and future stylized/anime rigs. Art direction and look-dev styling are intentionally out of scope here.

---

## Context

With Sight Next sensors (`spec_check`, `hand_proportions`, `ear_morphology`, `relief_floor`, `zebra_curvature`, `seam_cone`, `hairline_nape`, `sprint_drape`, `cage_probe`, `facet_advice`) and the 8-domain overhaul in place, Specula can generate and verify anatomically credible base models cheaply.

However, the full regression and chaos sweep revealed **four structural architectural gaps** that still make extreme procedural mutations fragile when constants change. Closing these four gaps is what turns base-model generation from "carefully tuned to pass gates" into "mathematically invariant under mutation."

---

## Gap 1: Spatial Distance Skinning Instead of Topological/Provenance Ownership

### Current Problem
Mesh generators in `crates/specula-model/src/homo/forma.rs` and `crates/specula-model/src/homo/caput/rete.rs` construct explicit, topologically clean anatomical structures (individual finger tubes, `eye_sac`, `face.eyelid_upper`, `face.eyelid_lower`) — and then **discard that ownership** when computing skin weights:
- `apply_hand_weights` (`crates/specula-model/src/homo/forma.rs`) re-guesses which digit owns each vertex using 3D Voronoi nearest-segment distance (`best_d_norm`).
- `apply_expression_weights` (`crates/specula-model/src/homo/forma.rs`) assigns upper-lid / fornix bone weights using hardcoded 3D coordinate boxes (`fornix_z`, `fornix_y`, `lid_y_mask`).

### Concrete Failures Observed
1. **Ring-to-Pinky Bone Hijack (`bend::part11c`):** On `!hero_detail` hands, placing Ring's outer knuckle column at `u = -0.58` crossed the Voronoi midpoint (`-0.5075`) into Pinky's bone cell (`-0.720`). A vertex physically belonging to Ring's tube grabbed `100%` weight on Pinky bones (`54/55`), twisting triangles inside out during power-fist flexion.
2. **Orbital Fornix Chord Sag (`nervus::inspect` & `anatomy_proportions`):** Expanding eyeball radius shifted the rear `eye_sac` ring behind `fornix_z`'s `-1 mm` cutoff, freezing the back ring while the front lid rotated `40°` downward and stretching a straight triangle chord into the eyeball (`0.668 mm < 0.80 mm`).

### Recommended Fix
- Emit **explicit topological bone-chain provenance** (`digit_id`, ring index, loop tag, geodesic `s_param` along the tube/loop) directly during mesh generation and carry it into the weighter.
- Spatial falloff should only blend smoothly along *topologically connected* rings; it must never jump across separate fingers or drop an internal socket ring because a radius grew by `0.4 mm`.

---

## Gap 2: Hardcoded Millimeter Constants & Parallel Hero vs. Standard Tier Drift

### Current Problem
Two separate issues compound one another:
1. **Hardcoded metric offsets instead of derived mesh/landmark quantities:**
   - `crates/specula-anim/src/secondary.rs`: `strip_hw = 0.068 * entity_scale` assumed a fixed `68 mm` loincloth half-width even though the actual generated back apron spans `~105 mm`, letting the outer edge clip the sprinting thigh (`5.20 mm`).
   - `crates/specula-model/src/homo/forma/caelatura/elastic_face.rs`: `BLINK_SEAM_PARAMS` uses fixed meter thresholds (`lat_x0 = 0.0058`, `lat_span = 0.0016`) rather than normalized fractions of actual eye fissure width (`eo.x - ei.x`).
   - `crates/specula-model/src/pilus/massa.rs`: frontal hairline drop and recess constants interact with raw millimeter thresholds rather than scaling strictly with `trichion - glabella`.
2. **Divergent parallel tiers (`head_detail: true` vs. `head_detail: false`):**
   - Hero (`13`-column palm, `14`-ring ear, blendshape blink) and standard (`5`-column palm, `2`-ring ear, pure-LBS blink) share one skeleton builder (`compute_hand_frame_l`) and weighter (`apply_hand_weights`), yet build completely separate meshes. Any anatomy upgrade to the hero tier repeatedly desyncs the standard/crowd tier.

### Recommended Fix
- Read every secondary bound directly from the live generated asset or landmarks:
  - Derive apron collision half-width (`strip_hw`) from the actual garment submesh's lateral vertex extent (`max |x|`) stored in secondary-chain metadata.
  - Derive all facial/eyelid seam intervals in normalized `[0, 1]` fissure/arch coordinates (`tx`, `ty`), never raw millimeters.
  - Derive `u_col` knuckle boundaries directly from the shared `HandDigitLayout` crest coordinates.
- Unify standard and hero tiers around **one** parametric topology/layout (with standard tier as a clean coarser ring/subdiv reduction of the same parameterization) so upgrades propagate automatically with zero drift.

---

## Gap 3: Open-Loop Empirical Pad Tables Instead of Surface-Closed-Loop Solvers

### Current Problem
Several kinematic and soft-tissue solvers mix analytic geometry with open-loop millimeter trim tables:
- **Hand grip (`crates/specula-anim/src/interact.rs`):** `palm_thick_off` and per-digit `d_pad_s` tables approximate skin flesh thickness around `handle_r_m`. Mutating finger breadth, soft-tissue thickness, or shaft diameter (`14–35 mm`) requires balancing palm proximity (`local_contact >= 55%`) against per-digit penetration (`<= 1.50 mm`).
- **Eyelid blink/wink seam (`crates/specula-model/src/homo/forma/caelatura/elastic_face.rs`):** Hand-tuned `y_tgt`, `lat_y_r1/2/3`, `lat_z_r1/2`, and `blink_clear_r` constants fight opposing gates (`CENTER_0_0 = 0 px`, oblique `Y±15 / P±10` cone leaks, `rim_gap`, `cornea_clear`, `normal_flips`).
- **Cloth drape (`crates/specula-model/src/vestis.rs` + `crates/specula-anim/src/secondary.rs`):** Static hip/glute clearance offsets (`back_glute_clear`, `curve_back_hang`) conflict between tight rest-pose waist-hip conformance (`p5_f` float `<= 16 mm`) and high-flexion sprint clearance (`<= 0.5 mm`), while thigh capsules use fixed bone-length ratios (`l * 0.268`) rather than fitted mesh cross-sections.

### Recommended Fix
Close each solver loop directly against the **actual posed surface geometry**:
- **Grip:** Bisect each phalanx flexion angle directly against posed volar mesh vertices (or exact per-phalanx radial surface distances sampled once at rest from the actual hand mesh) — eliminating `d_pad_s` / `palm_thick_off` magic tables.
- **Blink/Wink:** Solve a coupled contact projection where the upper and lower posterior lid margins converge directly onto a shared smooth 3D target curve derived from the actual eyeball globe + actual lid thickness, with zero hardcoded `Z` step discontinuities across `[0, 1]`.
- **Cloth:** Fit secondary thigh/pelvis/glute colliders automatically from the actual host mesh's radial cross-sections (already available at build time) and store them in the rig/asset metadata so petite P5, athletic muscular, and heavy P95 bodies get exact zero-penetration / zero-float colliders automatically.

---

## Gap 4: Raw-Millimeter Gates vs. Dimensionless Proportional Invariants

### Current Problem
While core ANSUR II proportion tests (`crates/specula-model/tests/anatomy_proportions.rs`) scale cleanly across P5, P50, and P95 male/female builds, some downstream generators and Craft V3 audits still assert raw millimeter ranges across all statures:
- Example: `audit_hairline_nape_v3` (`crates/specula-sight/src/passes/craft_v3_hairline.rs`) checks a fixed `47.0..=57.0 mm` 3D `frontal_card_tip_mm` from glabella even on a petite `1.66 m` female whose anatomical upper facial third is naturally shorter than a `1.84 m` male's.
- Example: Hairline cards with only `2` segments (`seg2`) bypassed `lock_v_body`'s `fade` curve via linear UV interpolation across a single quad from dome edge to tip, decoupling visual opacity from mesh tip length.

### Recommended Fix
- Express anatomical generators and quality gates in **dimensionless ratios** of canonical landmarks (`(y - glabella) / (trichion - glabella)`, `% of eye_radius`, `% of palm_length`, `% of head_height`) alongside physical sanity bounds.
- Keep UV/alpha subdivision coupled to physical arc length (minimum station density along any alpha-fading border) so texture fade curves always reflect actual geometry.

---

## Recommended Priority Order for the Next Milestone

1. **Topological/provenance skinning** for hands (`apply_hand_weights`) and eyes/fornix (`apply_expression_weights`) — highest immediate leverage, eliminates an entire class of silent cross-bone bugs under mutation.
2. **Mesh-fitted secondary colliders & apron width metadata** (`vestis.rs` -> `secondary.rs`) — eliminates rest-float vs. sprint-penetration coupling across all body types.
3. **Mesh-measured per-phalanx radii in the grip solver** (`forma.rs` -> `interact.rs`) — eliminates `d_pad_s`/`palm_thick_off` drift across hand builds and prop diameters.
4. **Dimensionless landmark-ratio normalization** across facial seams (`elastic_face.rs`), hairline (`pilus/massa.rs`), and Craft V3 audits — makes P5–P95 and future stylized proportions scale cleanly out of the box.
