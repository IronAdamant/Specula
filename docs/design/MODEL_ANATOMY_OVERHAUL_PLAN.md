# Ancient Spearman & Human Model — Comprehensive Anatomical Overhaul Plan

**Status:** Forensic root-cause audit & boundary-unfrozen engineering plan (**NOT YET EXECUTED** — awaiting owner review & wave selection).  
**Date:** 2026-12-28 (baseline commit `781e03b1` / Sight v7 `5c78e9b9`).  
**Companion Plan:** [SIGHT_NEXT_AGENT_CRAFT_PLAN.md](SIGHT_NEXT_AGENT_CRAFT_PLAN.md) (Phase S2 installs the paired two-sided Anti-Goodhart Sight gates that *unfreeze* and protect every anatomical fix below).  
**Reference Discipline:** Visual evaluation was audited against all 29 owner reference sheets (24 human anatomy/expression/hair sheets + 5 hand pole-grip references) and current `--release` showcase renders. Per project policy, **zero reference images are copied into the repo and zero meshes/pixel tables are traced** — every redesign below is derived from published anthropometric/biomechanical standards (Alabi 2016, Greiner, Buryanov, FACS Ekman-Friesen, clinical craniofacial & auricular morphology) and first-principles 3D topology.

---

## Executive Diagnosis: Why All 8 Critiques Happened Together

Forensic tracing across `crates/specula-model/`, `crates/specula-anim/`, `crates/specula-gpu/`, and `crates/specula/` shows that the 8 owner-spotted defects are **NOT minor parameter nudges** — they are concrete, interacting topological, smoothing, skinning, shader, and gate-tug-of-war defects:

| # | Owner Visual Critique | Primary Code Root Cause(s) Verified | Unfrozen Structural Fix |
|---|---|---|---|
| **1** | **Muscular 20yo body regressed; skinny upper arms + Popeye forearms** | Sight v7 slashed `muscle.rs` 60–92%, added `+22.3 mm` sternum barrel fill & `+6.4 mm` spine fill; `back.rs:318-334` runs **1,052+ shrinking Laplacian sweeps AFTER `apply_muscle`** covering the entire upper arm (`N=20`, 4× faster radial collapse = **-25%..-40%**) while stopping right before unshrunk forearm `sec(1.26, 1.12)` (`N=40`)! Thighs 0% / calves 5% refined; `skin_warrior` roughness `0.98`. | Reorder fairing *before* sculpting; replace 1,200+ sweeps with 12–20 volume-preserving Taubin seam pairs gated off arms; `17×14` torso grid; restore C2 muscle/sulcus relief; fix `0.66 -> 1.26` arm/forearm stations & underside pinch; 100% Pass-1 limb refinement; athletic recipe & roughness `0.68`. |
| **2** | **Feet look worse than ever (splayed chicken-claw toes, flat forefoot)** | Toes extruded from **MTP joints** instead of **Alabi interdigital webs (`pes.rs:117`)**, making Toes 1–5 **+49%..+150% too long** (`Toe 5 = 55.6 mm`!); 4 compounding width cuts leave **`5.5–8.7 mm` air gaps**; zero yaw convergence / curl; `23.5 mm` dorsal cliff; hovering `+2.1 mm` claw tips; overhanging giant toenails; `0` sidewall verts; tiny `3.2 mm` arch; `83 mm` diagonally sheared heel. | 24-vert 4-zone foot rings with rounded sidewalls; true vertical calcaneal heel bulb; `~19 mm` medial arch + grounded lateral border + `t=0.28` medial instep crest; Alabi `f_web` commissure ring; width-weighted narrow V-webs; CC-compensated plump kissing toes with yaw cascade, sagittal curl, flush `y=0` pulp seating & recessed proportionate nails. |
| **3** | **Hands blocky/knuckles doughy; thumb & fingers wrong at rest & grip** | 9-col palm gives **0 center vertices over any MCP knuckle** (`forma.rs:7133` flat `0.88 mm` shelf); brick-wall webs (`7.6–8.7 mm` gaps); boxy 4-sided `root4`; shrinking `[0.44, -0.40]` wrist Taubin; tiny thumb hole + over-long `54.3 mm` metacarpal + `root_hi=1.24` skin weight -> **2:1 pancake (`23.6×11.7 mm`)**; **`ext_deg=-9°` sign inverted into palmar flexion**; `12.2°` splay corkscrews pinky; `max_twist<=14°` + repulsion trap thumb between index/middle fingertips. | 13-col palm with dedicated MCP crest vertices; direct 8-to-8 sockets; oblique Greiner webs; 3-ring PIP/DIP cages; embedded 1st metacarpal + sculpted thenar/hypothenar & Web-1 saddle; volume-preserving wrist Taubin; `apply_hand_relief_shape` + pinned hand fairness cage; palmar pivots; fixed CMC thumb weights; CMC IV–V cupping PSD; flip wrist to `+16..+20°` extension + `-12..-16°` ulnar deviation, parallel touching finger wrap, tightest pinky curl, `60–68°` thumb pronation locking over dorsal index/middle. |
| **4** | **Alien forehead line; need thicker closer fury brows & real forehead/glabellar creases** | Bulbous `p_zf=2.6`, `U_WIDE=0.10`, brow `-0.84 mm` behind cornea; double polar hairline retraction (`-4.1° - 10.2°` = **22–24 mm above `trichion`** + `-11.2°` Norwood III temple bays); `brow_gap=19.8 mm` faded to `~28 mm`, `4.3 mm` thin, `core_cut=0.72`; `au.rs` brow drop is **dead code**, actual `browDownL/R` drops flat `~4 mm` with `0°` V-tilt and clamps `dz <= 0`; Zone 7 collides `lip_pucker` with `neck_platysma`! | ~11° masculine frontal slope, `U_WIDE=0.30` frontotemporal plane break, `+2.5..+4.5 mm` brow overhang; lower `trichion` + positive `frontal_lift_deg` + temporal peaks + soft follicle fade; thicker `15 mm`-gap 5-row sculpted brows (`core_cut=0.50`); pivoted `-18..-20°` fury `browDownL/R` (`-9.5 mm` drop, `-4.4 mm` knit, `+3.8 mm` forward corrugator shelf); coupled 3D + RNM twin `±6 mm` "11" + procerus + gull-wing frontalis creases; split Zone 7. |
| **5** | **Eyes much improved, but faint remnant lines remain AND eyelids look erased; expand eyeballs & show curved wrap** | `eye_radius=12.01 mm` pure sphere with `0 mm` corneal dome; quadruple eyelid erasure (`eye_sulcus` sticks OUT `+0.6 mm` MORE than `eye_tarsal`, `eye_guard` + `lo_roll=0.24 mm`, 56 Taubin passes over lids, `facies_detail` crease gutted to `70 microns`!); 5 exact remnant horizontal smudge sources (`layers.rs` blobs, `facies_detail.rs` bands, `fissure_guard` edge, `fairness_cage.rs` `g_y_lo` clamp, `w_oc` `±3 mm` strip). | Expand `eye_radius=12.35 mm`, forward seat `1.45 mm`, `+0.85 mm` C1 anterior corneal dome; concentric curved C2 supratarsal crease (`-1.5..-2.0 mm` inward trough beneath hooded preseptal fold) + convex pretarsal globe wrap & `+1.0 mm` lower orbicularis roll; remove all 5 smudge sources (0 Taubin on periorbital rings, delete radial blobs, arc-aligned micro-crevice normal/AO). |
| **6** | **Ears round & earlobes incorrectly set up** | Symmetric `ear_oval`; bottom vertex pinned `11.2 mm` inside skull (`rete.rs:3510`); `ant_blend` crushes lobule to **`0.45 mm` off cheek**; `thk=6 mm` scales tragus/antitragus to `0.36 mm` & scapha to `0.48 mm`; concha clamped outward; **184 cumulative smoothing passes** melt it into a round bean. | `62–64 × 34–36 mm` (~1.82:1) anatomical pear/C-contour; raise lower attachment `+12 mm` so fleshy teardrop lobule hangs freely `~16 mm` below intertragic notch; real `14–18 mm` pinna depth stack (rolled helix, `-4 mm` scapha, Y-crura antihelix, `+4 mm` tragus, antitragus, U-notch, `-6..-9 mm` concha bowl & meatus); cut smoothing to 6–8 passes on `ear_r0` seam ONLY. |
| **7** | **Lips improved but not right; open mouth looks 2D black — want prominent tongue & visible throat** | Flat `m_open` stomion seam; `stom_seam_guard` masks out central tubercle; `corner_tuck=-0.20 mm`; shout flares lips **`21.87 mm`** over teeth; flat 14-quad vertical oral wall at `-35 mm`; `DEFAULT_ORAL=[0.068,0.024,0.028]` (**99.4% absorption**) + `roughness=0.72` dry chalk (`mean_luma=23.81`, 73% flat black!); tiny `31 mm` dark tongue drops out of sight (`9.1%` area). | Gull-wing stomion + unmasked central tubercle + lower cushions + crisp Cupid's bow/white roll + `-3 mm` commissure tuck + taut shout lip thinning (`<= 6 mm` flare); 6–7 ring 3D oral-pharyngeal tube (`-70 mm`): vaulted hard palate + rugae, soft palate/velum, bilateral faucial pillars, 3D pendulous uvula, descending oropharynx; `54–58 mm` muscular tongue with median sulcus & shout elevation (`28–38%` lower mouth); wet coral/crimson mucosa (`roughness 0.15–0.22`) + graduated throat shading + SSS. |
| **8** | **Hair better, still too flat — want individualized layered strands** | `crop_shell_scale=0.72` (`15 mm` opaque bathing cap); `lay_lock` hard-caps loft `<= 2.1 mm`; `mean_cross_section_curve_deg=179.99°` (dead-flat strips); only `217` cards; spherical normal overwriting (`pilus.rs:2526`) erases per-lock separation; double-eumelanin crushing (`roughness=0.72`, `core_cut=0.72`). | Recess dome to `0.26–0.32` dark root-seal undercap; 4-tier depth-separated curved U/V locks (`36k–48k` tris, `130°–150°` curve) including airborne `10–16 mm` wispy rim-catcher flyaways; remove `2.1 mm` lift cap & spherical overwrite (55–65% U-tube normals); 3-column clump/wispy card atlas; fix double-eumelanin & lower `roughness=0.34–0.42`, `core_cut=0.46–0.52`. |

---

## Domain 1 — Muscular 20-Year-Old Body, Torso, Legs & Arms/Elbows

*(Note: `caelatura/fairness_cage.rs` is 100% innocent — its cages operate strictly on the face. The body regression stems from `muscle.rs`, `back.rs`, `forma.rs`, and `ancient_spearman_showcase.rs`.)*

### 1.1 Exact Root Causes
1. **Sight v7 Amplitude Lobotomy (`crates/specula-model/src/homo/forma/caelatura/muscle.rs` & `back.rs`):**
   - To satisfy Sight v7's one-sided `zebra_curvature` (`0.00°` back / `6.99°` chest) and `lit_shelf`, muscle amplitudes were slashed **60%–92%** and Gaussian $\sigma$ widened 2–3× (cutting surface curvature $A/\sigma^2$ by 10–40×):
     - Superior trapezius `20.5 -> 5.5 mm` (`muscle.rs:146`, -73%); posterior trapezius `9.0 -> 2.4 mm` (`muscle.rs:308`, $\sigma: 52 -> 115$).
     - Pectoralis major `7.2 -> 2.4 mm` (`muscle.rs:191`, -67%); **inferior pectoral sulcus deleted (`0.0`)**; sternal valley `-2.8 -> -0.5 mm` (`muscle.rs:202`, -82%) **AND buried beneath a `+15.5 + 6.8 = +22.3 mm` central sternum barrel fill** (`muscle.rs:194-199`) turning paired pecs into a convex mannequin barrel!
     - Deltopectoral groove `-2.1 -> -0.5 mm` (`muscle.rs:207`); clavicle/SCM `-61%..-84%`; `clav_head`, `infraclav`, `pec_shelf`, `pec_under`, `costal_arch`, `sc_spine`, `teres_maj`, `sc_medial_groove`, `trap_diamond`, `tlf` **all deleted** in `back.rs`.
     - Deltoids: lat/ant/post `8.6/10.8/10.4 -> 5.6/2.0/2.0 mm` (`muscle.rs:348-354`); inter-head/V-insertion `-3.8/-3.8/-6.4 -> -0.3/-0.3/-2.0 mm`.
     - **C7–L5 spinal furrow (`-7.6 mm`) replaced by `+6.4 mm` positive fill** (`muscle.rs:297-300`, `back.rs:371-383`)! Erectors `-71%..-87%`, lats `-71%`, abs `-59%..-65%`, linea alba/semilunaris `-82%..-88%`, serratus `-68%..-79%`.
2. **1,200+ Post-`apply_muscle` Shrinking Fairing Sweeps (`back.rs:318-337`):**
   - After `apply_muscle` AND `head_refined_quad_mesh`, `apply_back_detail_shape` runs **1,052 pure-shrinking directional Laplacian sweeps** (`124` `collar_w` + `96` `lat_w` + `280` `arch_w` + `440` `post_arch_w` + `112` `ant_sh_w`) + **64 net-shrinking pairs** `[0.45, -0.32]` (`shrink_w`) + **84 Taubin pairs**. On ~12 mm torso edges, diffusion length $L \approx h\sqrt{N \Delta t} \approx 120\text{–}180\text{ mm}$, erasing every remaining muscle!
3. **Why Upper Arms Pinched While Mid-Forearms Bulged ("Popeye" Effect):**
   - `back.rs:221-337` extends out to `ax <= half_sh * 1.92 ≈ 0.411 m` — encompassing the **entire upper arm (`0.214..0.380 m`) and elbow (`0.380 m`)**, then drops abruptly to `0.0` right before `fa_at(0.25)` (`x ≈ 0.420 m`).
   - Meanwhile `head_refined_quad_mesh` (`forma.rs:2369, 2418-2419`) leaves the **lower 50% of `limb.upper_arm` + elbow at `N=20`** while refining `limb.forearm` to `N=40`. Radial Laplacian collapse scales as $1/N^2$ (**4× faster on `N=20`!**), collapsing the upper arm & elbow **-25% to -40% radially** while leaving the forearm 100% unshrunk!
   - Base cross-sections (`forma.rs:6430-6458`) invert proportions further: mid-biceps `sec(out=0.66, inn=1.06)` (shifted `d_out=-0.08`, wafer-thin coronal width `1.72`) + `forma.rs:6585, 6619-6625` underside lift cuts **24–40%** off the proximal biceps belly, while `fa_at(0.25)` jumps +16.3% girth with `sec(out=1.26, inn=1.12)` (**coronal width `2.38` = +50% wider than the shrunk upper arm!**), topped by `muscle.rs` cutting biceps/triceps 30–47% while boosting `brachio +5.6 mm`!
4. **Coarse Unrefined Legs, De-Stacked Cage & Chalky Skin:**
   - `forma.rs:4441-4479` cut upper-back `rz_back` on rows 8–10 by `-18%..-30% * m_male`; Pass-2 torso refinement deleted (`forma.rs:2425`); `limb.thigh` (0% refined, ~75 mm vertical edges!) and `limb.calf` (5% refined, 35–55 mm edges) stay on coarse `p=2.0` superellipses with `prof: None`.
   - `ancient_spearman_showcase.rs:48-52, 143-233` weakened proportions (`build: -0.25`, `shoulders: 0.58`, `thighs: 0.65`) and set `skin_warrior` `roughness: 0.98`, `specular: 0.16`, `dual_spec_lobe: 0.10` (chalky Lambertian clay).

### 1.2 Mathematical & Topological Redesign
1. **Pipeline Reorder & Shrink-Proof Fairing (`forma.rs`, `back.rs`):**
   - Move base seam fairing **strictly BEFORE `apply_muscle`** (right after subdivision/refinement on the unsculpted surface).
   - Delete all 1,052 unidirectional shrinking sweeps and 64 net-shrinking pairs in `back.rs:318-334`. Replace with **12–20 volume-preserving Taubin pairs** (`lambda = 0.45, mu = -0.47`) localized strictly to neck/axilla seams and **bone-weight gated strictly off the arm** (`w_upperarm < 0.35 && ax <= half_sh * 1.15`).
2. **Torso Cage Upgrade (`forma.rs` & `truncus`):**
   - Upgrade torso grid from `15 × 11` to **`17 rows × 14 half-columns`** (`26 verts/ring`) so dedicated quad loops track the infrapectoral shelf, deltopectoral groove, costal arch, 3 rectus intersections, scapular spine, and latissimus border natively.
   - Smooth `TracedTrunk`'s boxy `|x|=80 mm` front ribcage corners inside `truncus::stage` (base surface) instead of stacking a `+22.3 mm` sternum barrel dome or `+6.4 mm` spine fill in `muscle.rs`.
   - Remove the `-18%..-30% * m_male` posterior `rz_back` cut on rows 8–10 (`forma.rs:4441-4479`).
3. **Restore C2-Bounded Anatomical Muscle Relief (`muscle.rs` + post-refine `back.rs`):**
   - Apply C2 raised-cosine / super-Gaussian plates + bounded-curvature sulci ($A/\sigma^2 \le 18\text{ m}^{-1}$ bellies, $25\text{–}35\text{ m}^{-1}$ sulci) *after* base fairing, with zero post-sculpt smoothing:
     - **Chest & Clavicle:** Pec major belly `+7.5 mm` ($\sigma_v = 0.30$), curved inferior pec sulcus `-2.8 mm` ($\sigma = 11\text{ mm}$), sternal cleft `-3.2 mm` ($\sigma = 14\text{ mm}$), oblique deltopectoral groove `-2.8 mm` ($\sigma = 13\text{ mm}$), clavicle `+3.2 mm` + infraclavicular hollow `-2.4 mm`, SCM `+2.8 mm`. **Delete** `barrel_y` (`+22.3 mm`) and `lower_spine_fill` (`+6.4 mm`).
     - **Shoulders & Traps:** Superior trap `+14.0 mm` continuous neck-to-acromion slope + posterior diamond `+6.5 mm`; 3-head deltoid lat `+9.0 mm`, ant `+8.0 mm`, post `+7.5 mm`, inter-head planes `-2.4 mm`, V-insertion `-4.8 mm`.
     - **Back:** C7–L5 spinal furrow `-5.8 mm` ($\sigma = 15\text{ mm}$), twin erectors `+5.2 mm` ($\sigma = 22\text{ mm}$), scapular spine `+4.2 mm` + infraspinatus `+3.8 mm` + teres major `+4.5 mm`, latissimus V-flare `+8.5 mm`.
     - **Core:** 6-pack pads `+3.2 mm` ($\sigma = 22\text{ mm}$), tendinous intersections `-1.8 mm` ($\sigma = 10\text{ mm}$), linea alba `-2.2 mm`, semilunaris `-2.4 mm`, Apollo's V `-3.6 / +4.5 mm`, 3 oblique serratus digitations `+2.6 / -1.4 mm`, lateral waist taper `-5.5 mm`.
4. **Uniform Limb Refinement & Balanced Arm/Leg Topology (`forma.rs`, `muscle.rs`):**
   - Refine **100% of `limb.upper_arm`, `limb.forearm`, `limb.thigh`, and `limb.calf`** in Pass 1 of `head_refined_quad_mesh` (~10–14 mm uniform edges across all major limb muscles).
   - **Arms (`build_arm_and_hand`):** Upgrade to `12`-vert base rings, remove `forma.rs:6619-6625` proximal underside pinch, set `relaxed_arm_ratios(Male) = (0.96, 0.96)`, and replace the inverted station table (`0.66 -> 1.26`) with true athletic flow:
     - `ua(0.24)` lower deltoid `g=1.12*g_bic`, `sec(1.08, 0.98, 1.14, 1.16)`
     - `ua(0.42)` insertion `g=1.02*g_bic`, `sec(0.94, 1.00, 1.10, 1.08)`
     - `ua(0.58)` mid biceps/triceps `g=1.04*g_bic`, `sec(0.96, 1.02, 1.14, 1.12)`
     - `sk.elbow` **`g_elbow = 0.92 * g_fore`** (up from `0.86`), `sec(1.08, 1.10, 0.88, 1.02)`
     - `fa(0.18)` brachioradialis radial crest `g=0.99*g_fore`, `sec(1.05, 1.04, 1.12, 0.96)` (radial `+fwd` swell, NOT lateral `1.26` Popeye slab!)
     - `fa(0.32 -> 0.52 -> 0.75 -> wrist)`: smooth continuous taper (`1.00 -> 0.68 -> 0.28 -> wrist`).
     - Rebalance `arm_relief`: biceps `+6.2 mm`, brachialis `+3.0 mm`, sulcus `-3.0 mm`, triceps `+5.8 mm`, tendon `-2.2 mm`; forearm brachioradialis `+3.6 mm`, extensors `+2.4 mm`, flexors `+2.6 mm`.
   - **Legs (`build_leg_and_foot`):** Add 2 thigh stations (`t = 0.30, 0.50, 0.68, 0.80, 0.91`) and 2 calf stations (`shin 0.16, 0.28, 0.38, 0.52, 0.68, 0.82, 0.93`) with anatomical 12-gon profiles (rectus femoris crown, vastus lateralis sweep, vastus medialis teardrop at `t=0.80`, asymmetric medial/lateral gastrocnemius lobes with central cleft, anterior tibial crest, Achilles ridge + retro-malleolar hollows).
5. **Hero Athletic Recipe & Material (`ancient_spearman_showcase.rs`):**
   - Restore young muscular 20yo proportions: `build: -0.10`, `shoulders: 0.90`, `chest: 1.15`, `waist: -1.35`, `biceps: 1.15`, `thighs: 0.95`, `calves: 0.95`, `muscle: 0.95`.
   - Update `skin_warrior`: `roughness: 0.68`, `specular: 0.26`, `dual_spec_lobe: 0.22` (restoring natural warm highlight wrap across sculpted planes).
- **Paired Sight Next Gates:** `relief_floor.rs` (pec/sternal/spinal/arm-balance/leg floors + intentional-crease exemptions) + two-sided `specular_craft.rs`.

---

## Domain 2 — Anatomical Feet & Toes

### 2.1 Exact Root Causes (`forma.rs:5841-6290`, `pes.rs:117, 421-470`)
Evaluated on adult male foot (`FL = 271 mm`, `BL = 197 mm`, `B = 101 mm`):
1. **1.5×–2.5× Over-Long Chicken-Claw Toes:** `f_ball` stops the solid forefoot at the **MTP joint centers** (`197 -> 167 mm`), extruding 5 separate tubes across the full MTP-to-tip distance instead of starting at the **Alabi 2016 interdigital web line (`pes.rs:117`)**: Hallux `74.0 vs 49.6 mm` (+49%), Toe 2 `70.4 vs 36.9 mm` (+91%), Toe 3 `67.1 vs 30.4 mm` (+121%), Toe 4 `61.3 vs 25.6 mm` (+139%), **Toe 5 `55.6 vs 22.2 mm` (+150%)**!
2. **Giant `5.5–8.7 mm` Inter-Toe Air Gaps:** Four compounding cuts (`x_ball` equal-midpoint split stealing breadth from wider toes + `2.42 mm` web cut + `0.46` `hw` clamp + `0.95->0.73` taper × `0.86` profile + uncompensated ~10% CC shrinkage) open `7.9 / 8.7 / 7.9 / 5.5 mm` air gaps between resting toes (vs `0–1.5 mm` real kissing contact).
3. **Rigid Horizontal Sticks, `23.5 mm` Vertical Cliff, Floating Claw Tips & Overhanging Toenails:** `yaw = 0°`, `pitch = 0°` on all 5 toes; `f_ball` dorsal height `39–44 mm` drops to `20.5 mm` across 1 collar; `root4` bottom dips `-2.6 mm` (clamped flat -> pinched crease) while distal tips hover `+2.1 mm` off the floor; unsubdivided `nails` (`forma.rs:724`) have width `0.64 hw > 0.56 hw` subdivided tip width and `12–16 mm` length!
4. **Slab-Sided Forefoot, Tiny `3.2 mm` Arch, Loaf Instep & Sheared Heel:** Zero medial/lateral sidewall verts (boxy vertical walls); `arch_lift` only `~3.2 mm` post-CC (vs `18–22 mm` real) with symmetric narrowing instead of medial-only concave arch; symmetric `sin(t * 180°)` instep crest peaks at `t=0.5` instead of medial 1st–2nd ray `t=0.28`; `f_heel` smears plantar `-8 mm` to dorsal `+75 mm` (**83 mm diagonal shear**!).

### 2.2 Mathematical & Topological Redesign (`forma.rs:build_leg_and_foot`, `pes.rs`)
1. **24-Vert 4-Zone Closed Foot Rings (Medial & Lateral Sidewalls!):**
   - Replace 2-row slab rings with `10 plantar + 1 lateral sidewall + 10 dorsal + 1 medial sidewall = 22` (or `24`) verts/ring across `f_calc_back -> f_calc_mid -> f_instep -> f_navicular -> f_arch -> f_meta -> f_ball -> f_web`:
   - **True Vertical Calcaneal Heel Bulb:** Seat `f_calc_back -> f_calc_mid` directly behind `sk.ankle` flush at `y = 0.0` beneath the narrow Achilles tendon (eliminating the 83 mm shear).
   - **~19 mm Medial Longitudinal Arch & Grounded Lateral Border:**
     $$\text{arch\_lift}(t, u_{\text{arch}}) = 0.072 \cdot \text{FL} \cdot \sin^2(\pi u_{\text{arch}}) \cdot (1 - \text{smoothstep}(0.0, 0.45, t))^2$$
     (`~19.5 mm` cage -> `~17 mm` post-CC navicular arch), while lateral border `t >= 0.62` stays flat at `y = 0.0` with a subtle 5th-metatarsal styloid convexity at `z = hz + 0.42 * FL` and medial waist indent `+0.16 * half_b * sin(pi * u_arch)`.
   - **Asymmetric Medial Instep Crest (`t = 0.28`):** Replace `sin(t * 180°)` with skewed beta crest `dome(t) = (t/0.28)^0.75 * ((1-t)/0.72)^1.45`, peaking over the 1st–2nd cuneiform/metatarsal ridge and sloping steeply to the low lateral edge (`t=1.0`), with dedicated mid-height 1st-MTP and 5th-MTP sidewall vertices (`y = 0.42 * yt`).
2. **Alabi 2016 Interdigital Web Commissure Ring (`f_web`):**
   - Extend the solid forefoot `22–34 mm` distal past `f_ball` to the anatomical web line:
     $$z_{\text{web}, k} = z_{\text{tip}, k} - L_{\text{free, Alabi}, k} \cdot \frac{\text{FL}}{0.2696}, \quad L_{\text{free, Alabi}} = [49.6, 36.9, 30.4, 25.6, 22.2]\text{ mm}$$
   - Taper forefoot dorsal height smoothly from `f_ball` (`39..29 mm`) to `f_web` (`23..15 mm`) (**eliminating the 23.5 mm cliff**), with a gentle `+2.5 mm` plantar sub-digital sulcus at `f_web` before toe pulps seat back down to `y = 0.0`.
3. **Plump Kissing Toes with Natural Yaw Cascade, Sagittal Curl & Proportionate Nails:**
   - **Width-weighted contact boundaries** (`x_bound[w] = -half_b + B * sum_{j<=w} share[j]`) with narrow recessed V-webs (`web_half = 0.004 * B ≈ 0.4 mm`, recessed `-3.5 mm` in Z).
   - **CC-compensated plump widths (`cc_toe = 1.12`):** `hw = 0.49 * toe_breadth * cc_toe` at base, swelling gently (`1.03 * hw`) at the distal plantar pulp -> closing `5.5–8.7 mm` air gaps down to **`0.5–1.2 mm` kissing contact**.
   - **Medial-to-lateral yaw convergence (left foot, `+X` lateral):** `yaw_deg = [+3.5, 0.0, -2.0, -4.5, -7.5]`.
   - **Sagittal curl & flush `y = 0.0` pulp contact:** Hallux nearly flat grounded (`1.5 mm` proximal sulcus, flush `y=0` distal pulp); lesser toes 2–5 form a subtle `+1.5 mm` dorsal PIP arch and flex `-14°` distally so every toe pulp seats flush at `y = 0.0`.
   - **Zero-overhang recessed toenails:** `nail_w = 0.72 * (2 * hw / cc_toe)` (strictly narrower than subdivided toe flanks), `nail_len = 0.44 * dist_phalanx` (~10 mm hallux, ~4–6 mm toes 2–5), recessed `0.3 mm` into the dorsal nail fold.
- **Paired Sight Next Gate:** **G6 (`foot_proportions.rs`)** + `contact_graph`.

---

## Domain 3 — Hands, Knuckles, Thumb & 35 mm Pole Grip

### 3.1 Exact Root Causes (`forma.rs`, `manus.rs`, `caelatura.rs`, `atlas_bake/layers.rs`, `facs_morphs.rs`, `interact.rs`)
1. **Blocky Palm & Flat Knuckle Shelf:** `PALM_U_COL` (`forma.rs:2827`) has only **9 columns** (1 quad/finger -> **zero center vertex over any MCP knuckle!** `forma.rs:7133` flattened `mcp_head` to a constant `0.88 mm` shelf across `i=1..=7`, while `compute_hand_frame_l:2970` diverged on old sawtooth heights). Vertical brick-wall webs (`forma.rs:7154`) ignore Greiner `hand.webs` (`manus.rs:101`), causing **`7.6–8.7 mm` gaps at rest AND `7.6–7.9 mm` in grip**; `extrude_octa_digit` builds a boxy 4-sided `root4` prism; `hand.*` is excluded from `head_refined_quad_mesh` AND `caelatura::mask()`; **`forma.rs:871` wrist "Taubin" (`[0.44, -0.40]`, `|mu| < lambda`) is NET-SHRINKING `+32 mm` into the palm**; `atlas_bake/layers.rs:827` paints corduroy stripes over `0.14 mm` geometric relief.
2. **Glued-On / Pancaked Thumb:** Tiny `17×14 mm` side hole (`forma.rs:7181`) at `along=0.21..0.37` with zero Web-1 bridge; over-long `l_mc = 54.3 mm` (+8 mm vs Buryanov `46.2 mm`); `apply_hand_weights` (`forma.rs:3188`) sets `root_hi = 1.24` PAST thumb MCP -> `66–82%` mid-metacarpal pinned to static palm -> **2:1 pancake (`23.6 × 11.7 mm`)** in grip!
3. **Inverted Wrist, Corkscrew Pinky & Thumb Grip Trap (`interact.rs:1805-2720`):**
   - **`interact.rs:1805-1823` `ext_deg = -9.0°` sign is INVERTED into `9°` PALMAR FLEXION** (lifting thenar/hypothenar heels off the shaft!), plus an abrupt `+5° -> -8°` ulnar discontinuity at `r = 16.2 mm`.
   - Residual `12.2°` splay (`[+4.8, +1.0, -3.4, -7.4]°`) curls pinky around a fixed `flex_axis_d` into a **downward corkscrew dog-leg kink** (`ΔY = -0.37`), while zero CMC IV–V cupping leaves **pinky curling least (`93.0°`, DIP `23.9°`)** instead of tightest!
   - Missing distal PIP & proximal/distal DIP bracket rings + 50/50 centered pivots cause **4.7–5.6 mm post-PIP collapse** & miter-pipe kinks.
   - `max_twist_deg <= 14°` caps total thumb pronation at **`42°`** (vs `65–75°` real!), while `skin_gap_cost` + `3200× finger_clip_pen` + post-solve repulsion (`interact.rs:2645`) forbid locking over dorsal index/middle phalanges, **trapping the thumb between index and middle fingertips**!

### 3.2 Topological, Sculpting, Skinning & Kinematic Redesign
1. **Hero Hand Cage Retopology (`forma.rs`, `manus.rs`, ~350 extra cage quads/hand = ~2.8k tris at `subdiv=1`):**
   - **13-Column Anatomical Palm Grid:** Allocate 2 quad columns (3 verts: `[radial, KNUCKLE_CREST_CENTER, ulnar]`) per finger socket + 1 narrowed dorsal web valley (`~2.6–3.0 mm`). Every MCP knuckle gets a **dedicated crest center vertex (`i = 2, 5, 8, 11`)** sculpted `+2.8..+3.8 mm` above `-1.2..-1.8 mm` valleys -> spherical-ovoid knuckle domes with zero sawtooth!
   - **Direct 8-to-8 Pole-Free Sockets (`extrude_octa_digit_direct`):** Kill the boxy 4-sided `root4` prism (`max_valence <= 5`).
   - **Oblique Greiner Interdigital Webs (`manus::Hand::webs`):** Step palmar web verts `+11..15 mm` distally while dorsal valleys stay at `f_mcp - 2 mm`, bridged by a sloped 2-quad saddle membrane. Reduce rest `finger_turns` from `21°` fan (`[9.2, 2.2, -4.8, -11.8]°`) to natural relaxed **`[3.5, 0.5, -2.0, -5.0]°`** (`2.2–3.2 mm` rest gaps).
   - **Embedded 1st Metacarpal + Sculpted Thenar/Hypothenar + Triangular Web-1 Saddle:** Fix thumb CMC-to-tip length to Buryanov `[46.2, 31.6, 21.7] mm` (`~99–103 mm`), seat CMC deeper palmar-radial (`along=0.16, u=+0.58`), carry the 1st metacarpal inside a `+10..13 mm` teardrop thenar eminence & `+6..8 mm` hypothenar pad, open `thumb_base_8` obliquely across `along=0.38..0.64` up to `hand.web1`, and connect with a 2-row concave Web-1 bridge (1st dorsal interosseous + adductor margin).
   - **11-Ring Finger Cages (3-Ring Joint Cages at PIP & DIP):** Add distal PIP (`0.16 l1`), proximal DIP (`0.82 l1`), and distal DIP (`0.18 l2`) bracket rings + bilobed dorsal `Knuckle` crest (`[±0.28, +1.08]`) and flat volar `JointCrease` (`[±0.42, -0.78]`), eliminating post-PIP collapse & folded-straw bends!
2. **Post-Subdivision Hand Relief & Volume-Preserving Fairness (`forma.rs`, `caelatura`, `fairness_cage.rs`, `layers.rs`):**
   - Fix `forma.rs:871` wrist Taubin to true volume-preserving **`[0.42, -0.445]`** restricted to `s_wrist ∈ [-32 mm, +10 mm]` (stops before proximal carpal crease); move forearm refinement seam cleanly away from the wrist bend (`fa_lo = 0.35`, or refine palm uniformly).
   - Add `caelatura::apply_hand_relief_shape`: geometric dorsal MCP condyles (`+1.8..2.6 mm`), inter-knuckle valleys (`-1.0 mm`), converging extensor tendons (`+0.7..1.1 mm`), Web-1 1st dorsal interosseous mound (`+2.0 mm`), ulnar (`+1.8 mm`) & radial (`+1.2 mm`) styloids + anatomical snuffbox; dial back `atlas_bake/layers.rs:855` painted corduroy stripes by 60%.
   - Add `apply_hand_fairness_cage` in `fairness_cage.rs` strictly on wrist/carpal/web-1 transition rings (`lambda=0.34, mu=-0.36`, 8–12 passes, `max_disp=1.8 mm`), **pinning** MCP knuckles, tendons, PIP/DIP apexes, and nail folds!
3. **Eccentric Pivots, Fixed Skin Weights & Cupping/Condyle PSD (`forma.rs`, `facs_morphs.rs`):**
   - Shift MCP/PIP/DIP pivots **`0.22–0.28 * radius` palmarly** so 80° flexion naturally projects bony dorsal knuckles instead of collapsing inward.
   - Shift thumb root skin ramp onto the real CMC saddle: `(root_lo, root_hi) = (-0.15, 0.58)` palmarly (rolling the whole thenar pad!) and `(0.05, 0.72)` dorsally (**100% rigid `thumb_1` before MCP**, killing the `23.6×11.7 mm` pancake!).
   - Upgrade `handGripPadL/R` PSD: add **CMC IV–V palmar cupping** (`3.5 / 6.5 mm` palmar-radial shift bringing ring/pinky MCPs around the shaft), `+1.2..1.8 mm` dorsal MCP/PIP condyle tension, and `+3.5 mm` thenar/hypothenar squash; widen `thumbOpposeWebL/R` across `along=0.15..0.68`.
4. **Biomechanically Faithful 35 mm Pole-Grip Solver (`interact.rs:1765-2730`):**
   - **True Wrist Extension & Ulnar Deviation:** Flip `ext_deg` to **`+16.0°..+20.0°`** dorsal extension (seating thenar & hypothenar heels firmly onto the shaft!) and smooth **`ulnar_deg = -(12.0° + 4.0° * palm_thick_t) * sign`** across all grip radii, aligned to the oblique palmar grip line.
   - **Tight Parallel Touching Finger Cascade + Pinky Wrap:** Cancel **100% of rest splay** dynamically so all 4 proximal phalanges align perpendicular to `flex_axis_d` (`0–1 mm` touching wall, zero pinky corkscrew!), incorporate CMC IV–V cupping offset + slimmer pinky `digit_pad_scale[3] = 0.86`, targeting **progressive flexion where pinky curls tightest**: Index `58/76/43°`, Middle `62/82/47°`, Ring `66/86/50°`, **Pinky `70/90/54°`**.
   - **Pronated Opposed Thumb Locking Over Dorsal Index/Middle:** Lift caps to `cmc <= 52°`, **`max_twist_deg = 40°`** (total pronation **`60–68°`**), `mcp <= 55°`, `ip <= 65°`. Replace bare-wood tip pull + blind repulsion with a **2-Zone Pole-Grip Objective**: Zone 1 (`mcp -> ip`) presses flush on the radial-front shaft arc proximal/above index; Zone 2 (`ip -> tip`) rewards kissing (`clearance ∈ [-0.3, +1.5] mm`) the **outer dorsal envelope of wrapped index & middle middle phalanges** while strictly forbidding interpenetration (`< -0.5 mm`) and forbidding wedging between index & middle tips (`z_thumb >= z_index_mid - 0.5 * r_index`).
- **Paired Sight Next Gate:** **G5 (`hand_proportions.rs` + `dihedral_fairness.rs` + `hand_audit.rs`)**.

---

## Domain 4 — Forehead, Hairline, Eyebrows & Dynamic Fury Furrows

### 4.1 Exact Root Causes
1. **Bulbous Alien Forehead & High Receding Hairline:** `rete.rs:1084-1110` keeps `p_zf = 2.6` and ramps width early (`U_WIDE = 0.10`, `DOME_AT = 0.25`), placing `brow_overhang_over_cornea_mm = -0.84 mm` (brow *behind* cornea while upper cranium balloons!). `pilus/massa.rs:344-421, 552-570` applies **double polar retraction** (`frontal_lift_deg = -4.1°` minus `cap_recess_deg = +10.2°` = **22–24 mm ABOVE `trichion`!**) plus `-11.2°` temple bays starting at `x=0.20` (Norwood III recession!) while fringe reaches only `~6 mm`; `facies_detail.rs:368` shifts follicle shadow `+9.5 mm` ABOVE `trichion` (`hair_skin_boundary_step_p99 = 129.1`).
2. **Thin, Distant, Horizontal Brows & Dead-Code Fury Drop:** `pilus.rs:4201, 4331` sets `brow_gap = 19.8 mm` faded medially to `~28 mm`, only `4.3 mm` vertical band (vs `8.5–10.5 mm`), `volume: 0.92`, bleached `warm_mul = 1.05..1.44`, `hair_frag.spesh:383` `core_cut = 0.72` discards wispy texels. **`au.rs:640-669` brow drops (`-8.6 mm`, `18.5°`) are DEAD CODE in `solve_hybrid`!** Actual `browDownL/R` morph (`facs_morphs.rs:3003`, `elastic_face.rs:3441-3508`) drops horizontally only `~3.5–4.5 mm` (`0°` V-tilt!), knits only `1.5 mm`, and **clamps `dz <= 0.0`**, blocking forward corrugator overhang; `SHOUTING RAGE` sets `au5 = 0.25` (eye widening!) & `au9 = 0.0`.
3. **Pinched Glabellar Scratch, Flat Frontalis & Hidden Zone-7 Bug:** `wrinkle.rs:150-170` places twin "11" valleys too close (`±4.2 mm`, `sigma=2.0 mm`, `hc=-0.62`), fusing into one thin scratch; `AU1/AU2` frontalis bands are straight sines and silent during shout; **HIDDEN BUG (`wrinkle.rs:482-504`):** `Zone 7 = max(lip_pucker, neck_platysma)` merges both channels, accidentally painting radial lip-pucker wrinkles onto wide stretched shout lips!

### 4.2 Mathematical & Topological Redesign
1. **Masculine Cranial Slope & Youthful Warrior Hairline (`rete.rs`, `pilus.rs`, `pilus/massa.rs`, `facies_detail.rs`):**
   - Lower `p_zf` (`rete.rs:1084`) to `lerp(1.88, 2.05, smooth(0.15, 0.55, u))` + frontal slope `zf -= 0.0085 * fs * smooth(0.06, 0.68, u) * (1 - smooth(0.68, 1.0, u))` (~11° posterior slope above proud `+2.5..+4.5 mm` supraorbital brow ridge). Raise `U_WIDE: 0.10 -> 0.30` and `DOME_AT: 0.25 -> 0.48` to preserve crisp frontotemporal plane breaks (*linea temporalis*); balance upper vault to classical 1/3–1/3–1/3 facial thirds.
   - Lower `trichion` (`pilus.rs:1267`, `landmarks.rs:614`) from `0.44 -> 0.38..0.40` (~52–56 mm above glabella). Flip `frontal_lift_deg` to **positive `+1.5°..+4.5°`**, cut `cap_recess_deg` `10° -> 3.5°..5.0°`, cut `recess_deg` `11.2° -> 4.5°..6.5°` shifted laterally (`x ∈ [0.48, 0.86]`) so temporal peaks project toward the lateral brow tail; extend staggered frontal locks (`18–26 mm`, `±2.5 mm` irregular hairline break); anchor follicle fade AT `y_trich - 0.003 * s` (`9–12 mm` directional baby-hair gradient, `k_hl = 0.38`).
2. **Thick Closer Masculine Brows & Pivoted `-18..-20°` Fury `browDownL/R`:**
   - Narrow `x_in` (`pilus.rs:4201`) to `brow_gap ≈ 14.5–16.0 mm` with upright fanned medial hairs (`+55°..+75°`, `head_ramp >= 0.82`); expand to **5 vertical rows spanning `[-3.8, +4.4] mm`** (`8.5–9.5 mm` height), `base_w = 2.55–2.85 mm`, `per_side = 150..180` layered cards (`0.6–1.4 mm` 3D loft), remove bleaching (`eumelanin: 2.45`, `volume: 1.25`), and lower `hair_frag.spesh:383` `core_cut` for brows from `0.72 -> 0.48..0.52`.
   - Replace flat `browDownL/R` (`facs_morphs.rs:3003`, `elastic_face.rs:3441-3508`) with a **pivoted corrugator-procerus field** around `x_piv = brow_pk.x + 6 mm`:
     - **`dy`:** `-9.5 mm` medial head plunge, `-3.5 mm` peak drop, `+1.0 mm` lateral tail hold/lift -> **`-18°..-20°` fierce V-angle**!
     - **`dx`:** `-4.4 mm/side` medial knitting (pulling brow heads ~8.5 mm closer together).
     - **`dz` (REMOVE `dz <= 0.0` clamp!):** `+3.8 mm` forward `+Z` corrugator belly shelf (`x ∈ [9, 24] mm`), `-2.4 mm` twin vertical glabellar valleys (`x = ±6.0 mm`), `+1.4 mm` central glabellar pillow (`x = 0`), `-2.2 mm` horizontal procerus fold (`y = sel.y + 2 mm`).
     - Propagate local Jacobian frame rotation in `pilus_wrap` so 3D brow cards tilt `-18..-20°` cleanly without shearing.
   - Update `SHOUTING RAGE` (`ancient_spearman_showcase.rs:1507`): `au4: 1.0`, **`au5: 0.0`** (kill eye widening!), `au7: 0.85`, `au9: 0.55` (nasal-root procerus snarl).
3. **Coupled 3D + RNM Forehead & Glabellar Creases + Split Zone 7 (`wrinkle.rs`, `blendshape.rs`):**
   - **Zone 1 (Glabella/Procerus):** Widen twin "11" valleys to **`±5.8..6.2 mm`** with slight superior outward splay (`+1.8 mm`), valley `-1.15` (`sigma=2.6 mm`), flanking corrugator ridges at `±10.5 mm` (`+0.78`, `sigma=4.2 mm`), procerus fold `-1.05` (`±13 mm` span) + secondary `au9` nasal-bridge fold `-0.55`; boost `slope_scale = 2.6..3.0`, crevice AO (`0.58` floor), and ridge specular contrast.
   - **Zone 0 (Frontalis):** Replace flat sines with **anatomical gull-wing frontalis arches** (`y_warp(x) = y - 3.2 mm * exp(-(x/16mm)^2) + 2.5 mm * exp(-((|x|-30mm)/18mm)^2)`), 4–5 asymmetric sharp-valley / rounded-roll creases, plus `0.20 * au4 * au26` strain coupling during full-throat roaring.
   - **Fix Zone 7 Collision (`wrinkle.rs:482-504`):** Split `lip_pucker` (`y > chin_y`) and `neck_platysma` (`y < jaw_y`) into independent weights so shouting neck strain NEVER puts radial pucker lines on stretched shout lips!
- **Paired Sight Next Gate:** **G1 (Forehead `zebra`, facial thirds, brow overhang, rest gap & Fury AU4 V-tilt/creases)**.

---

## Domain 5 — Eyes, Expanded Globes, Corneal Dome & Curved Eyelids

### 5.1 Exact Root Causes
1. **Small Flat-Cornea Globe:** `B9_AXIAL = (24.02, 23.44)` -> `eye_radius = 12.01 mm`, `eye_seat_back = 1.92 mm`, pure sphere with **0 mm anterior corneal bulge** (`caput.rs:1375, 2408`).
2. **Quadruple Erasure of Supratarsal Fold:** (1) `rete.rs:2466-2545` sets `eye_sulcus` (`R + 4.7 mm`) sticking OUT **`+0.6 mm` MORE** than `eye_tarsal` (`R + 4.1 mm`) — **0 mm inward crease**! (2) `face.rs:550` `eye_guard` blocks sculpting + `lo_roll` gutted to `0.24 mm`; (3) `face.rs:256-320` runs **56 Taubin passes** directly over `eye_sulcus`/`eye_orbit`; (4) `facies_detail.rs:125` gutted baked crease to `0.07 mm = 70 microns`!
3. **All 5 Faint Remnant Horizontal Smudge Sources:** (1) `layers.rs:463-466, 539, 635` 5 floating isotropic radial AO blobs; (2) `facies_detail.rs:133-175` wide flat horizontal Gaussian AO bands (`sigma = 5.2 / 14 mm`) over flat geometry; (3) `face.rs:248` abrupt `fissure_guard` Taubin boundary; (4) `fairness_cage.rs:285-325` `g_y_lo` hard Y-clamp step (`75.6°` medial bridge jump!); (5) `face.rs:334-411` `±3.0 mm` horizontal `w_oc` strip.

### 5.2 Mathematical & Topological Redesign
1. **Expand Eyeball + C1 Anterior Corneal Dome (`facies.rs:861`, `caput.rs:1375, 2408`):**
   - Expand `B9_AXIAL` to `(24.7, 24.0)` -> **`eye_radius = 12.35 mm`** (male), `12.0 mm` (female); bring `eye_seat_back` forward `1.92 -> 1.45 mm`.
   - Add physical corneal dome on `polar_sphere_z` & cornea shell: for polar angle $\theta < 29^\circ$ (limbus radius ~5.9 mm), C1-smoothly bulge from `R_sclera = 12.35 mm` onto a tighter anterior cap (**`+0.85 mm` apex protrusion**, smooth limbal sulcus over $\theta \in [24^\circ, 31^\circ]$) so eyelids and specular catchlights wrap a real curved cornea!
2. **Concentric Curved C2 Eyelid Architecture (`rete.rs:2466-2545`, `face.rs`):**
   - Add 1 dedicated orbital-fold control ring (`eye_fold` between `eye_orbit` and `eye_sulcus`) following the concentric palpebral arch:
     - **Upper pretarsal (`eye_lash -> eye_tarsal`, 0..4.5 mm above lash):** Hugs globe cleanly at **`r_tars = eye_radius + 2.4 mm`** (convex curved strip showing true eyeball curvature!).
     - **Supratarsal crease (`eye_sulcus`, 5.5..7.5 mm above lash, curving smoothly down into medial & lateral canthi):** Recesses **INWARD** to **`r_sulc = eye_radius + 0.9..1.2 mm`** (**`-1.5..-2.0 mm` true 3D radial concavity**!).
     - **Preseptal / hooded orbital fold (`eye_fold`, 8..13 mm above lash):** Rolls **OUTWARD** to **`r_fold = eye_radius + 3.8..4.6 mm`** (`+1.2 mm` extra lateral male hooding, tapering medially).
     - **Lower lid:** Convex pretarsal orbicularis cushion **`r_lo_tars = eye_radius + 2.9..3.2 mm`** (`+1.0 mm` proud in `face.rs:603`) above a soft curved palpebromalar sulcus `r_lo_sulc = eye_radius + 1.8 mm` (`-0.9 mm` along curved `d_arc`, NOT flat `q.y`).
3. **Eradicate All 5 Remnant Horizontal Smudges:**
   - Set `w_taubin_face = 0` inside periorbital rings (`eye_lash..eye_orbit`) in `face.rs:256-320` (zero smoothing erosion, zero `fissure_guard` cutoff ring).
   - Remove `fairness_cage.rs:285-325` hard `g_y_lo` Y-clamp step; convert `face.rs:334-411` `w_oc` into a smooth 3D radial Gaussian (`sigma = 7 mm`).
   - Delete the 4 floating radial AO blobs in `layers.rs:463-466, 539` and replace `facies_detail.rs:125-175`'s flat smudges with crisp **arc-aligned crevice normal + AO** (`sigma_arc = 1.6..2.0 mm`, `dh = -0.35 mm`, `dao = -0.18`) strictly following the 3D supratarsal crease!
- **Paired Sight Next Gate:** **G2 (Supratarsal concavity `>= 1.1 mm`, pretarsal wrap, 3D corneal dome `+0.6..+1.3 mm`, multi-pixel coherent catchlight)** + `face.eyelid_crease` intentional-crease exemption.

---

## Domain 6 — Ears & Free Hanging Earlobe

### 6.1 Exact Root Causes (`rete.rs:2133-2165, 3219-3510`, `facies.rs:922`, `face.rs:285-320`)
1. Symmetric `ear_oval` base silhouette; bottom vertex pinned to skull `11.2 mm` further inward than top (`rete.rs:3510`); `lobule_tuck` shrinks rim & cushion while `ant_blend` (`rete.rs:3233`) crushes the entire lower-anterior earlobe to **`0.45 mm` off the cheek**!
2. Tiny `ear_thickness = 6 mm` (`facies.rs:922`) scales scapha depth to `0.48 mm`, tragus to `0.36 mm`, antitragus to `0.36 mm`, helical crus to `0.24 mm`, and intertragic notch to `0 mm`; `ear_r5` concha floor is clamped outward (`rete.rs:3351`).
3. **184 cumulative smoothing passes** (`12` `p1_buf` + `16` joint radial/tangential + `92` Taubin + `64` contractive in `face.rs:285-320`) shrink height and melt the pinna into a round pebble!

### 6.2 Mathematical & Topological Redesign (`rete.rs`, `face.rs`)
Target adult male proportions: **`ear_height = 62–64 mm`**, **`ear_width = 34–36 mm`** (aspect `~1.82:1`), posterior tilt `15°`, auriculocephalic projection `17–20 mm`, **`lobule_height = 15–17 mm`**.
1. **Anatomical Pear/C-Contour & Detached Hanging Lobule (`rete.rs:2133-2165, 3510`):**
   - **Raise lower skull attachment (`ear_r0` *otobasion inferius*) by `+11..13 mm` above `ear_bot`**, allowing outer rim `ear_r1`/`ear_post` to **hang freely downward to `ear_bot`** (`~16 mm` below intertragic notch, clearing the cheek/jaw laterally by `5–8 mm` as a plump `5.5–6.5 mm`-thick teardrop cushion with a crisp retroauricular tuck behind it!).
   - Replace `ear_oval(ang)` with harmonic auricular contour `r(ang)`: `+14%` broader superior-posterior scapha arc (`ang ∈ [30°, 150°]`), subtle Darwin's tubercle inflection (`~130°`), gentle anterior-inferior waist at intertragic zone (`[-35°, -10°]`), and full rounded anteriorly-swept lobule (`[-120°, -50°]`, breadth `19–22 mm`).
2. **Real `14–18 mm` Pinna Relief Stack (Decoupled From `thk = 6 mm`):**
   - **Helix roll (`ear_post -> ear_r1 -> ear_r2`):** Rolled C-tube `4.5–5.5 mm` diameter along `u_norm > -0.35`, smoothly broadening into the soft fleshy lobule (`u_norm < -0.45`).
   - **Scapha trough (`ear_r3`) & Triangular fossa:** Recessed **`-3.5..-4.5 mm`** medial to helix crest.
   - **Antihelix stem + bifurcated Y-crura (`ear_r4`):** Proud `+3.5..+4.2 mm` cartilaginous ridge splitting into broad superior crus (`u_norm ≈ +0.52`) & sharper inferior crus (`+0.22`) framing the triangular fossa.
   - **Tragus, Antitragus, Intertragic Notch & Helical Crus:** Tragus `+3.8..+4.5 mm` lateral / `-2.5 mm` posterior shield flap; Antitragus `+3.2 mm` nodule opposite; clean U-shaped Intertragic Notch (`-3.5 mm` deep, `5–6 mm` wide) directly above the hanging lobule; transverse Helical Crus (`+2.2 mm`) dividing cymba & cavum conchae.
   - **Deep Concha Bowl & Auditory Meatus (`ear_r5` + inner cap):** **Remove outward clamp (`rete.rs:3351`)**; recess cavum conchae **`-6..-9 mm`** medial to antihelix into a dark `-5 mm` auditory canal depression tucked behind the tragus + `-4..-5 mm` retroauricular sulcus behind the ear.
3. **Stop Melting the Ear:** Cut `p1_buf` to `2` tangential passes, `rete.rs:3375` to `3–4` tangential-only passes (zero radial averaging!), and `face.rs:285-320` from `92+64` -> **`6–8` volume-preserving Taubin passes strictly on `ear_r0` seam** (`w_taubin_ear = 0` on sculpted rings `ear_r1..ear_r5`).
- **Paired Sight Next Gate:** **G4 (Ear aspect `1.65..2.05`, free hanging lobule `>= 8 mm` below otobasion & `>= 3.5 mm` cheek clearance, concha `>= 6 mm`, scapha `>= 2.5 mm`, seam-only fairness)**.

---

## Domain 7 — Lips & True 3D Mouth Interior (Prominent Tongue, Palate, Uvula & Visible Throat)

### 7.1 Exact Root Causes (Engine-Verified Measurements!)
1. **Lips:** Flat `m_open` stomion (`rete.rs:2745`, overwritten flat again in `caput.rs:1303`); `face.rs:656` `stom_seam_guard` (`|y - stom| > 3.8 mm`) **zeros out the central upper tubercle**; `corner_tuck` only `-0.20 mm` (flush!); blurry `0.44` vermilion blend (`layers.rs:568`); wide shout piles on `+2.8/+3.2 mm` peel (`elastic_face.rs:4064`), flaring lips **`21.87 mm` over the teeth** (`ancient_spearman_anthro_calipers.json:103`) instead of pulling taut!
2. **2D Pitch-Black Mouth Void (`ancient_spearman_anthro_calipers.json:1369-1400`):**
   - `__specula_oral` (`3,322 px` = 73% of open mouth) measures **`mean_luma = 23.81`, `p10 = 3.35`** (flat `#1D1615` black!). Reason: `rete.rs:2876-2966` terminates the cavity in a **flat 14-quad vertical wall at `-35 mm`** (zero palate vault, soft palate, uvula, faucial pillars, or descending throat!), colored `DEFAULT_ORAL = [0.068, 0.024, 0.028]` (**99.4% light absorption**!) with **`roughness: 0.72`** dry chalk, `specular: 0.08`, zero SSS, and zero texture (`recipe.rs:1910, 3729`).
   - `__specula_mouth_tongue` occupies only **`418 px` (9.1%!)** because it is tiny (`t_len = 31 mm` vs `55 mm`, `thick = 11.2 mm` vs `19 mm`, `caput.rs:1729`), **3× darker than gingiva** (`[0.095..0.36]`), dry (`roughness: 0.36`), and drops out of sight behind lower teeth during `28.8°` jaw shout (`au.rs:808` moves tongue only `+0.5 mm Y`!).

### 7.2 Mathematical & Topological Redesign
1. **Sculpted Rest Lips & Taut Wide-Shout Tension (`rete.rs`, `caput.rs`, `face.rs`, `layers.rs`, `elastic_face.rs`):**
   - **Gull-wing stomion + unmasked tubercle + lower cushions:** Shape `m_open` seam Y to `y_stom(t) = lerp(stom.y, corner.y, t^2) - 1.35 mm * exp(-(t/0.22)^2) + 0.55 mm * exp(-((t-0.45)/0.25)^2)` and preserve it in `tighten_rest_lip_seal`. Add `+1.6 mm` Z upper central tubercle (gated by upper-lip UV/ring ID, NOT `stom_seam_guard`!), `+0.6 mm` upper lateral pads, `+2.1 mm` twin paramedian lower cushions (`x = ±7 mm`) split by a `-0.7 mm` central cleft, crisp Cupid's bow (`bow = 0.24`), `-1.1 mm` philtral dimple + `+1.0 mm` columns, and `+0.9 mm` vermilion white roll (`sigma_y = 1.4 mm`).
   - **Deep oral commissures:** Increase `corner_tuck` from `-0.20 mm -> -2.6..-3.4 mm` (`t ∈ [0.68, 1.0]`) + `-1.4 mm` modiolus hollow + `+0.5 mm` upper-over-lower corner fold. Tighten vermilion border (`1 - ss(0.76, 1.04, s)`), boost blend `0.44 -> 0.64`, closure shadow `0.07 -> 0.24`, glossy lip roughness `0.36..0.44` (`0.18` wet inner border).
   - **Taut wide-shout wrap (`elastic_face.rs:4064`, `facs_morphs.rs:3235`):** Cut `up_peel`/`lo_peel` `+Z` flare from `+2.8/+3.2 mm -> +0.6/+0.8 mm` (keeping `>= 1.0 mm` dental clearance while dropping flare from `21.87 mm -> <= 6 mm`!), add `-1.4..-1.8 mm` orbicularis tangential thinning scaled by `jawOpen * max(upperUp, lowerDown)`, and pull corners cleanly back/out (`dx=+2.5 mm, dz=-3.0 mm`).
2. **True 3D Oral-Pharyngeal Tube (`rete.rs:2876-2966`, 6–7 Longitudinal Rings to `z = stom.z - 70 mm`):**
   - **Rings 1–2 (Buccal Vestibule + Vaulted Hard Palate, `-12..-36 mm`):** Expand laterally to `±26..30 mm` inner cheeks; arch roof **`+16..20 mm`** above upper gums with subtle transverse palatal rugae (`±0.6 mm`).
   - **Rings 3–4 (Soft Palate / Velum + Faucial Pillars + 3D Uvula, `-38..-52 mm`):** Slope roof down posteriorly, pinch bilateral curved **palatoglossal & palatopharyngeal arches** (`x = ±13..15 mm`), and sculpt a distinct **3D pendulous uvula** (`-6..-8 mm` drop at `x=0`, `r ≈ 3.2 mm`).
   - **Rings 5–6 (Descending Oropharynx / Posterior Pharyngeal Wall, `-55..-70 mm`):** Curve smoothly **downward `-32 mm`** behind the tongue root into the hypopharynx so light enters, models the wet palatal arch & uvula, and falls off into genuine 3D throat perspective!
3. **Prominent Sculpted Muscular Tongue (`caput.rs:1726-1817`, `au.rs:808-819`):**
   - **Geometry:** Lengthen `t_len: 31 -> 54–58 mm` (arching smoothly down into the pharyngeal tongue root), widen `w_half = 17–19 mm`, thicken `t_thick_max = 18–20 mm`, carve a crisp **`-2.0 mm` median dorsal sulcus** flanked by bilateral rounded muscular ridges, slightly upturned rounded tip behind lower incisors, ventral **lingual frenulum**, and fine procedural papillae normal map.
   - **Dynamic Shout Elevation:** On `au26 / au27`, dynamically elevate & arch the tongue (`ty += +3.5..+5.5 mm`, `tz += -3.0 mm`, posterior dorsum arched `+5 mm` with cupped mid-groove) so the wet muscular tongue fills **`28–38%`** of the lower open mouth naturally!
4. **Wet Vascular Mucosa Albedo, Depth Gradient & Saliva Specular (`caput.rs:64, 1782`, `recipe.rs:1899-1919`):**
   - **Depth-graded sRGB vascular mucosa:** Hard palate `[0.68, 0.34, 0.32]`, buccal vestibule `[0.62, 0.25, 0.24]`, soft palate/uvula/pillars `[0.54, 0.18, 0.19]`, descending pharynx smooth gradient **`[0.38, 0.12, 0.13] -> [0.16, 0.048, 0.052]`** (never flat `#1D1615` black!). Tongue dorsum `[0.66, 0.30, 0.30]` (lighter central papillae coat `[0.72, 0.37, 0.36]`, richer red margins `[0.60, 0.22, 0.23]`).
   - **Wet Saliva PBR Materials:** `__specula_oral` **`roughness: 0.16–0.22`**, `specular: 0.50–0.60`, warm `EXT_SKIN_SSS` (`radius: 0.008`) + wet micro-ripple normal; `__specula_mouth_tongue` **`roughness: 0.15–0.20`**, `specular: 0.55–0.65` + papillae normal + warm SSS!
- **Paired Sight Next Gate:** **G3 (3D oral depth `>= 40 mm`, visible tongue `>= 22%`, graduated non-black palatal/throat shading, wide-shout lip flare `<= 7.5 mm`)**.

---

## Domain 8 — Volumetric Multi-Tier Individualized Hair

### 8.1 Exact Root Causes (`pilus/massa.rs`, `pilus.rs`, `texgraph.rs`, `hair_frag.spesh`, `ancient_spearman_showcase.rs`)
1. **Opaque Bathing-Cap Dome Dominates Silhouette:** `crop_shell_scale = 0.72` creates a `15.02 mm`-thick solid dome (`pilus_mass_texture` `alpha=255`, `ao=0.95..1.00`, `nx=0.12`).
2. **Dead-Flat Crushed Cards:** `lay_lock` (`massa.rs:2416`) hard-caps loft to `<= 2.1 mm` (`~1.0–1.5 mm` effective); Tier 2 `camber_m = 0.45..0.80 mm` yields **`mean_cross_section_curve_deg = 179.99°`** (2D ribbons!) with only **`217` cards total**; `EarZone` pastes side cards flat at `1.2–1.65 mm`; **zero airborne flyaway strands**.
3. **Spherical Normal Overwrite & Double-Eumelanin Crushing:** `pilus.rs:2526-2753` overwrites every card's vertex normals with `ha.mass_normal(p)` (`FORM_MEND 4`), erasing per-lock highlights and shadow troughs! Dark hair is multiplied **twice** (`melanin_srgb(2.45)` × `#211610` × `exp(-SIGMA_EU * 0.55)` in `hair_frag.spesh:460`) with `roughness: 0.72`, `sheen: 0.16`, and harsh Pass-1 `core_cut = 0.72` (`hair_frag.spesh:383`).

### 8.2 4-Tier Volumetric Redesign (`pilus/massa.rs`, `pilus.rs`, `texgraph.rs`, `hair_frag.spesh`)
1. **Recessed Dark Root-Seal Undercap (`massa.rs:2885`):** Drop `crop_shell_scale` from **`0.72 -> 0.26–0.32`** (`~3–4.5 mm` scalp-hugging dark root bed only, pulled back `5–8 mm` behind frontal/temple hairline). The dome ONLY prevents bald-spot peek-through — it NEVER forms the outer hair silhouette!
2. **4-Tier Depth-Separated Curved Lock Architecture (`HUMAN_LOD_TRIS[0]: 14_400 -> 36_000–48_000`):**
   - **Delete `2.1 mm` `max_center_lift` cap in `lay_lock` (`massa.rs:2416`)** and relax `EarZone` clamp so locks drape organically around the top of the ear.
   - **Tier 1 (Foundation Volume Locks, ~160–220 cards):** Sculpted **U/V-profile 3D curved ribbons** (`camber_m = 2.2–3.5 mm` over `9–12 mm` width -> **`130°–150°` true 3D curved tubes**, NOT `179.99°`!), lifting `3.0–6.5 mm` with organic S-waves (`arch_m = 2.5–4.5 mm`), `roll_deg = ±18°..±35°`, and dark root AO (`0.35..0.50 -> 1.0` at tips).
   - **Tier 2 (Mid-Body Sculpted Clumps, ~140–180 cards):** Narrower (`6–9 mm`) twisted crossing locks lifting `6.5–11.0 mm` (crown/fringe `8–13 mm`, tapered temples/nape `3.5–6.5 mm`), `±18%` per-lock tonal melanin variance, and `±25%` staggered tips.
   - **Tier 3 (Feathered Hairline & Temple Strands, ~80–110 cards):** Narrow `3.5–6.5 mm` locks bridging the recessed root-cap down across `trichion` & temporal points (`fringe_extend = 18–26 mm` staggered, soft root alpha fade).
   - **Tier 4 (Airy Wispy Flyaways & Rim-Catchers, ~60–90 narrow `2.5–4.5 mm` cards):** Lifting **`10–16 mm`** off the crown, temples, and silhouette outline using a sparse 4–8-strand wispy strip, catching backlit Marschner TRT rim glow!
3. **Per-Lock Cylindrical Normals & 3-Column Clump/Wispy Atlas (`pilus.rs:2526`, `texgraph.rs:972`):**
   - Blend **55–65% geometric U-tube card normal** with **35–45% spherical `mass_normal`** so every lock has its own cylindrical specular ribbon + shadowed flank separating it from neighbors!
   - Split `pilus_card_texture` into **3 U-atlas columns** (dense foundation clump, mid layered clump with deep dark inter-strand valleys `ao = 0.55..1.0` & `nx = 0.38`, and sparse 5–8 filament wispy flyaway strip with natural multi-point tips).
4. **Fix Double-Eumelanin & Marschner Sheen (`hair_frag.spesh:383, 455-505`, `ancient_spearman_showcase.rs:65-70`):**
   - Eliminate double darkening (drive absorption once via physical melanin `0.55–0.75` on neutral albedo, OR set shader `eumelanin: 0.0` when baked into vertex/texture color).
   - Drop `hair_dark` roughness `0.72 -> 0.34–0.42`, raise Marschner R+TRT `sheen: 0.45–0.60`, and lower Pass-1 `core_cut` (`hair_frag.spesh:383`) from `0.72 -> 0.46–0.52` with soft Pass-2 translucent feathering (`0.08..0.50`). Also resolve Audit 3's wide-shout cheek-beard grazing gloss flare via grazing roughness clamp in `hair_frag.spesh`.
- **Paired Sight Next Gate:** **G7 (Root-anchor float `<= 2.5 mm` vs tip loft `6–16 mm`, `mean_cross_section_curve_deg <= 160°`, combined silhouette breakup, two-sided `specular_craft.rs`)**.

---

## Triangle & Memory Budget Accounting (Hero LOD0)

All topology upgrades keep the hero Spearman well inside `MAX_PART_TRIANGLES` and iGPU frame-time targets (while `hero_detail: false` crowd LOD remains unchanged at `HALF_BODY_OWN_QUADS = 671`):

| Component | Current LOD0 Tris (Approx.) | Planned LOD0 Tris | Delta |
|---|---|---|---|
| Body cage + torso `17×14` + uniform Pass-1 limbs | ~52,000 | ~74,000 | +22,000 |
| Hero Hands (`13-col` palm + 11-ring fingers × 2) | ~5,400 | ~11,000 | +5,600 |
| Hero Feet (24-vert rings + `f_web` + curled toes × 2) | ~3,800 | ~7,200 | +3,400 |
| Head extras (corneal dome + `eye_fold` + 3D oral/uvula/throat + sculpted tongue) | ~24,000 | ~27,500 | +3,500 |
| Hair + 5-row Brows (4-tier curved U-locks + flyaways) | ~14,400 | ~42,000 | +27,600 |
| **Total Hero Spearman LOD0** | **~99,600** | **~161,700** | **+62,100** |

*(LOD1/LOD2 automatic decimation and `hero_detail: false` keep crowd scenes lightweight; `stage_cache.rs` `<= 128 MB` cap keeps Windows memory safe.)*

---

## Recommended Phased Execution Order (Zero Gate Tug-of-War)

Execute **Sight Next Phases S1–S2 FIRST** (so every defect fails cleanly on negative controls and intentional anatomical creases are exempt from one-sided smoothness ceilings), then execute the Model Overhaul in **5 clean, independently verifiable waves** using CPU-first fast checks + Tier-2 landmark-framed `512×512` `sight_stream diff` strips:

| Wave | Domains Covered | Prerequisites | Visual & Quantitative Sign-Off |
|---|---|---|---|
| **Pre-Req** | **Sight Next S1 + S2 (+ S3 optional before Wave M4)** | Owner approval | All 8 defects fail negative controls G1–G7 + `relief_floor`; `compact` JSON `< 1.2 KB`, `include_image: false` default. |
| **Wave M1** | **Domain 1 (Body, Torso, Legs, Arms/Elbows) + Domain 2 (Feet & Toes)** | Sight S2 (`relief_floor`, `G6`) | Full-body clay & PBR 4-view shows muscular 20yo V-taper, deep spinal furrow, balanced biceps/forearms (zero Popeye!), `~19 mm` medial arch, kissing curled ground-seated toes. |
| **Wave M2** | **Domain 3 (Hands, Knuckles, Thumb & 35 mm Pole Grip)** | Sight S2 (`G5`) | Rest & spear-grip macro renders show distinct dorsal MCP knuckle domes, meaty thenar/Web-1 saddle, `+16..+20°` extended wrist, tight parallel touching finger wrap with tightest pinky curl, and `60–68°` pronated thumb locking cleanly over dorsal index/middle phalanges. |
| **Wave M3** | **Domain 5 (Eyes/Cornea/Eyelids) + Domain 6 (Ears & Hanging Lobule)** | Sight S2 (`G2`, `G4`) | Macro eye shows `12.35 mm` globe + corneal dome highlight, curved C2 supratarsal crease beneath hooded fold, zero remnant horizontal smudges; 3-angle ear shows ~1.82:1 pear contour, deep concha/helix/antihelix/tragus/notch, and free fleshy hanging earlobe. |
| **Wave M4** | **Domain 4 (Forehead, Hairline, Brows & Fury Furrows) + Domain 7 (Lips & 3D Mouth/Tongue/Throat)** | Sight S2 (`G1`, `G3`) + S3 (`stage_cache` makes FACS iteration 5× faster!) | Rest + `SHOUTING RAGE` show masculine sloped forehead & lower hairline, thick closer brows slamming into `-18..-20°` V-fury with twin "11" + procerus creases & zero Zone-7 lip-pucker leak, sculpted rest lips & taut shout lips (`<= 6 mm` flare), and true 3D illuminated mouth interior with prominent wet muscular tongue (`28–38%`), vaulted palate/uvula, and shaded descending throat! |
| **Wave M5** | **Domain 8 (4-Tier Volumetric Hair & Shader) + Final `--release` Showcase & `examen gate`** | Sight S2 (`G7`, `specular_craft`) + S3 (`stage_cache`) | 4-seed hair showcase shows airy layered 3D U-curved locks (`<= 160°`) + backlit wispy silhouette flyaways with per-lock Marschner sheen & zero cheek-beard grazing flare; full `examen gate` green + gallery archive. |
