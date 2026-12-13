# Design: the libraries of sample assets (`exemplaria`)

Status: **designed 2026-11-24; M6 Part 5 complete & pushed to `main` (`841b5c05`), review-hardened
2026-12-13** (17 plans, 78 kinds, 315 pinned hash rows on local branch `m6-part6`; exit verification
in [PART5_EXIT.md](PART5_EXIT.md)). The design note and staged plan for ROADMAP M6 part 5, "A
library of sample assets, for any game"; what S0 settled for the other stages is in "For the plans'
lanes" (section B).

The owner (2026-11-16): "Build up the assets of animals, fantasy creatures like dragons, undead, and both
tech and living assets, and tech like robots. Set up animation. Keep them as sample, along side actually
realistic human assets. All of them by code and can be shown as in both 2D and 3D. The main logic for this
one is to build the assets that you can use in any game. the primary reason is to help you and other AI
agents build stuff and reuse, not just completely re-create. Think of it like a base template". "Those
assets must be separate from [Sepulcra] but be it's own thing." "We get model library, terrain library,
assets library, water library, grass blades. etc. ALL written in Rust ... Like having unique trees, not
copy-pasted characters as humans have done." "Renderer can come later, ONCE you have data for this."

## The name

**Exemplaria**: the plural of *exemplar*, the pattern a copyist works from. That is what an entry is: a
pattern a project copies and changes, never the thing itself. It sits beside the shape library
(*formae*, shapes) and the body's numbers (*corpus*). The crate is `specula-exemplaria`; the folder of
entries is `exemplaria/` at the repository's root. (One near name exists: the demo game
`games/exemplum`, "an example". The two are told apart by their folders; *genera*, "kinds", was the
other candidate and reads as biology's genus, which a body plan is not.)

## What exists, as read for this note

Everything below rests on code and documents read on 2026-11-24 in the merged line (`m6-una` at
`59b79140`). Where a claim is about the code, the file is named.

| What | Where (read) | What it gives this design | What it lacks for it |
|---|---|---|---|
| Recipes | `crates/specula-model/src/recipe.rs`, `lib.rs` | `params` with `default`, `min`, `max`, `integer`; `let` expressions; a `seed` (a part's and an op's streams are `stream_seed(seed, name)` through `StableHasher`); `include` of another recipe by name with `params`; a `rig` of named bones; LOD ratios; budgets; strict parsing with paths. An entity's model takes its own seed (`ModelSpec::with_seed`, `crates/specula/src/models.rs`) | No way to **draw** a parameter from its range by the seed outside a scatter (`expr.rs` has no random function); a recipe names style **presets**, not roles |
| Seeded variants | `recipe/procgen.rs`, scatter `items` | An included item's `params: {name: [min, max]}` drawn uniformly by `Rng::new(vseed, 77)` for each of up to `variants` | Uniform only, independent only, inside a scatter only |
| Sculpt (tier 3) | `crates/specula-model/src/sdf.rs`, `recipe/procgen.rs` (`SDF_NODES`) | `chain` (points with radii), `column` (sections along a line, with `square`), `round_cone`, smooth unions, a mesher with a work budget | A body is written by hand, bone by bone; the sculpt's box mend is still under review (HANDOFF) |
| The human figure | `crates/specula-model/src/figure.rs`, `docs/design/FIGURE.md` | A surface from a measured body ([CORPUS.md](CORPUS.md)), six parts on their own grids, an 18-bone rig bound by flesh, a test that measures the mesh against the body | It does not look right yet (below, "People") |
| Motion generators | `crates/specula-anim/src/gen.rs` | `gait` (up to 8 legs, a phase each, one `duty` for all, two-bone IK legs with a foot that pitches like a person's, pelvis bounce and sway, arm swing, `footstep` events), `idle`, `hover`, `swing`, `leap`, `collapse`, `recoil`, `breathe`, `chain` (spring tails), `keys`, `pose`, `wobble`; `"body": "auto"` from bone names; a work budget | No flap, no travelling body wave, no three-segment leg, no duty per leg, no gait by footfall pattern (`auto` gives legs phases 0 and 0.5 in turn), no spine flexion in a gallop |
| Motion checks | `crates/specula-anim/src/checks.rs` | foot sliding, floating, ground penetration, joint limits, pops, root drift, loop seam, hover band, leap apex, thresholds from `style.toml` | Nothing asks whether a walk is a walk: no check of the order and timing of footfalls (FIGURE.md says the checks passed a lunge) |
| IK | `crates/specula-anim/src/ik.rs` | `two_bone`, `plant_feet`, `look_at` | No chain of three or more |
| Shape library | `crates/specula-formae`, `docs/design/FORMAE.md`, `crates/specula/src/formae_tools.rs` | **The pattern followed here**: a table of entries with parameters (unit, default, range), aliases, a first answer under 3 KB, rows on request, the nearest name for a wrong one, exact counts before a build; `draw` makes any solid flat in a named view with hidden faces removed | Organic shapes are "part 5's libraries" (FORMAE.md, "Not here") |
| Studio and galleries | `docs/design/ASSET_STUDIO.md`, `GALLERIES.md` | `studio_sheet` (subjects by angles by passes: colour, value, silhouette, clay, normals, curvature, stripes), `studio_lineup` (true scale beside a person and a cube), silhouette distinctness, `style.toml` budgets and palette rules | No picture with a transparent background: nothing in `crates/specula` or `crates/specula-gpu` writes one (searched); no sprite sheet is made from a model |
| Animation sight | `docs/design/ANIMATION.md` | `anim_filmstrip`: clips by frames with their checks | The same: frames on a stage, not sprites |
| Terrain, water, grass | `TERRAIN.md`, `FOLIAGE.md`, `recipe/procgen.rs` (`TERRAIN`, `SCATTER`) | A terrain generator (noise layers, warp, island, terraces, droplet and thermal erosion, splat by slope and height, edits), scatter with masks, cutout cards with wind, water as a flat surface with presets | No tree generator; no landform beyond noise and erosion (rivers, dunes, cones); water's presets are looks, not sea states |
| Research | `docs/research/library/` (README, REVIEW, and the files named in each plan below) | Most of what a plan's numbers are | What is missing is section C below |

**A probe** (scratch only, `C:/lv/lanes/tpl/probe`, not in the repository): a four-legged rig of 18
bones (each leg thigh, shin and a near-upright metapodial named `foot_*`), 5,516 triangles, walked
by today's `gait` with the measured lateral-sequence walk of a dog (C2 §1a, Maes et al. 2008: LF 0.16,
RH 0.50, RF 0.67 after LH) at a stride and duty from Alexander and Jayes's equations (C2 §3:
λ/h = 2.4 Fr^0.34 and DF = 0.51 Fr^−0.18 at Fr 0.25, h = 0.62 m: 0.93 m, 0.75 s, duty 0.65). The motion
checks with their default limits said: foot sliding 23.0 cm/s (limit 6), ground penetration 6.7 cm
(limit 3). A trot (C2's phases) slid 73.3 cm/s; with the foot's pitch held at 0, 45.2 cm/s; a stride of
0.4 m, 9.9 cm/s; penetration stayed 6.7 cm at every stride. With no foot bone (the hock as the end of a
two-bone leg) sliding was 0 and the body floated and sank 7.5 cm. `"body": "auto"` gave the same
numbers as the measured phases (its phases differ, its failures do not). **What this shows**: the gait
generator is a person's, and a digitigrade leg is not a person's leg; a four-legged walk needs its own
leg model (stage Q below). **What it does not show**: why penetration is the same at every stride; the
cause was not traced (a reading: the foot's rest orientation is held as a person's flat foot would be).

## A. The design

### 1. What an entry is

Three layers, so that "a wolf" is never one model:

- **A plan** is Rust, in `specula-exemplaria`: a skeleton's topology and bone names, the table of
  numbers it takes (each with a unit, a default and a range, as a form's parameters are), how a body's
  surface is made on that skeleton, its levels of detail, and its motions. There are few plans and they
  are code.
- **A kind** is data: a plan with its numbers set (a grey wolf, a horse, a red oak, a tracked hauler),
  each number with its source, and with how far each may vary. There are many kinds and they are text.
- **A specimen** is one seed of a kind: every varied number drawn, the result written out as an ordinary
  recipe and anims file, and built by the modeller as any recipe is. Two seeds of the oak are two oaks;
  two seeds of the villager are two people.

A kind is a file, `<name>.kind.json`. Its shape (the fields are the plan's; this is a quadruped's):

```json
{ "kind": 1, "name": "grey_wolf", "plan": "quadruped", "about": "a grey wolf, adult",
  "aliases": ["wolf"],
  "foot": "digitigrade",
  "size":    { "withers_height": { "mean": 0.629, "range": [0.579, 0.672], "unit": "m",
               "source": "Gatta et al. 2016, J Mammal Evol, p. 948 (research C1 1.2)" } },
  "numbers": { "humerus": { "of": "withers_height", "share": 0.307, "source": "..." },
               "tail":    { "of": "body_length", "share": 0.40, "own": "no measured tail length (research C1, Not found)" } },
  "vary":    { "build": 0.06, "legs": 0.03 },
  "roles":   { "coat": "#776a5a", "underside": "#b8ab98", "eye": "#c8a040", "claw": "#2a2420" },
  "motion":  { "walk": { "pattern": "lateral_walk", "froude": 0.25 }, "trot": { "pattern": "trot", "froude": 1.0 },
               "gallop": { "pattern": "rotary_gallop", "froude": 3.0 }, "idle": {}, "attack": { "preset": "bite" },
               "hit": {}, "death": { "preset": "topple" } },
  "levels":  { "near": 6000, "mid": 2000, "crowd": 800, "far": 150 } }
```

- **Every number has a `source`** (the primary source, as the corpus's rows do, with the research file
  named as where it was found) **or an `own` with the reason** the engine set it. A test refuses a kind
  with a number that has neither. A number is checked against its source as it is typed (the research
  README's rule).
- **A species overrides a plan** by naming only what differs: a plan has a default for every number, a
  kind sets some, and a kind may name another kind as its `base` (a `dire_wolf` is the `grey_wolf` with
  `withers_height` and `build` set). One level of `base` only, so what a kind is can be read from two
  files at most.
- **A project changes a copy**, never the library: the copy is the same file in the project's
  `assets/models/`, and a change is a number in it.

**Why a kind is not a recipe with `params`.** A recipe's parameters are given from outside; they are not
drawn, they carry no source, and they do not move together. A wolf's legs, trunk and skull grow with its
size by exponents (C1 §2: Kilbourne and Hoffman 2013), and its build moves many girths at once (as the
corpus's traits do for people). That is a plan's work, in Rust, once; a kind only says the numbers.

**Why a specimen is a recipe and not a mesh.** Everything after it is the engine as it is: the modeller
builds it (LODs, collider, style, budgets, form facts), the anim library generates its clips, the studio
pictures it, the checks measure it. The plan **writes text** (the recipe and the anims file) and touches
no part of the modeller but one new shape (stage S1). `exemplar_get {name, seed}` hands back that text,
so an agent can see exactly what it would build and take the recipe itself if it wants to sculpt by hand
(and then it leaves the generator: its specimens no longer vary; the answer says so).

### 2. How a seed varies a kind, and the same on every machine

- **The seed comes from where seeds already come from**: an entity's model seed (`ModelSpec::with_seed`),
  a scatter item's variant seed, or a recipe's `seed`. A kind with no seed given builds its mean. A
  scatter item names a kind as `{"kind": "box_creature", "variants": 32}` (exactly one of `shape`,
  `include` and `kind`; no `params`, since the seed draws the numbers): each variant is the specimen of
  its variant seed, so 32 variants are 32 different bodies, at most `MAX_KIND_VARIANTS` (32) an item
  where other items take 8, each built once as a template inside the build's work budget as any
  variant is. The kind is a `<name>.kind.json` in the recipe's folder (the modeller knows no kinds: the
  engine hands it `specula_model::Specimens`, `exemplar_tools::FolderKinds`).
- **Each number has its own stream**, `stream_seed(seed, "<kind>/<number>")` (the modeller's own
  `StableHasher` scheme, `specula_core::hash::stream_seed` since review 1 of S0, seeding PCG32), so
  adding a number to a kind never moves the draws of the others, and no two streams, nor two
  consecutive seeds, are related (measured: "For the plans' lanes", Streams). `<kind>` is a
  project copy's `taken.streams`, the library kind it came from, so a renamed copy draws as the
  library does. A kind whose draws could leave what its plan can write is refused when it is
  resolved (Reach, same section).
- **What is drawn, in order:** size first (one draw, normal, from the size row's spread, or from its range
  read as plus and minus two spreads where only a range is printed: the engine's assumption, said in the
  kind's answer); every length then follows size by the plan's exponents; then each **trait** of the plan
  (build, legs, neck, tail, head for a quadruped; the corpus's fourteen for a person) as a residual, normal,
  at the spread the source gives, or the kind's `vary` where it gives none (marked `own`); then a number's
  own residual, where the kind gives it a spread.
- **Every residual is drawn from a normal truncated to its window** (review 2 of S0): ±2.5 spreads,
  narrowed for the size to the kind's measured range, and for a number's own residual to where its value
  stays inside the number's measured range given what the size and traits gave it. One uniform from the
  stream becomes one residual by the inverse of the distribution (`normalis`: Φ by its series, and in
  its tails past 3 by the tail's continued fraction; Φ⁻¹ by Acklam's start and two of Halley's steps,
  `cdf(quantile(p))` within 5e-16 of `p` where the draws use it), so nothing piles at
  a window's end (a clip put 12 per cent of the design's wolves at exactly one of its two measured
  heights) and no draw is rejected and drawn again. A specimen is still always a body that was measured or
  lies between measured ones. What this costs: a normal truncated at ±2.5 has 0.955 of the spread it was
  given (the 1.2 per cent of a population beyond 2.5 spreads is left out), and one cut by a narrow
  measured range less still (the design's wolf of A.1 prints no spread, so a quarter of its range,
  0.023 m, is taken as one, and its window is -2.15 to +1.85 of those: it draws at 0.0204 m, measured
  over 200,000 seeds; a wolf with a printed spread of 0.03 m draws at 0.023 m); `exemplar_get` shows the mean, the
  spread, the range and the window each size is drawn in.
- **People are the corpus's**: a person's specimen is a `Body` with stature, build, age and traits drawn
  as CORPUS.md says a crowd is made (each trait about zero), and refused traits redrawn by a counted
  rule (at most 8 tries, then the mean), so a seed always gives a body.
- **Deterministic**: one uniform from each number's `specula_core::rng::Rng` stream, turned into a
  residual by the truncated normal's inverse (`normalis`, above: IEEE arithmetic and square roots,
  `dmath`'s `exp_f64` and `ln_f64`, a fixed number of steps), each drawn number rounded to 0.1 mm (or 0.01 degree) before it is written,
  so the recipe's text is the same bytes everywhere. A test holds a table of kinds and seeds to recipe
  hashes, and CI's Linux job runs it, so the two systems are compared on every push.
- **The text says what was drawn**: the written recipe's `description` carries the kind, the seed and
  each drawn number, so a specimen is reproducible from its own file.

### 3. The plans, their skeletons and where their numbers come from

"Research X" is a file of `docs/research/library/`. "Not delivered" means the number is in no delivered
file and must be asked for (section C); it is never written from memory.

| Plan | For | Skeleton | Numbers it takes | Where they come from |
|---|---|---|---|---|
| **biped** | people; the undead; humanoid robots; humanoid aliens | the figure's 18 bones (`figure::BONES`) plus, before people ship: clavicle and scapula each side, spine in three, toes and fingers as chains | the corpus's body (stature, build, age, fourteen traits) | CORPUS.md (ANSUR II, de Leva 1996); A1 to A16; motion H1, H3, H10. Spine curves, the shoulder girdle's place and muscle volumes: not delivered (C) |
| biped: **undead** | skeletons; the wasted dead | the biped's | the biped's, plus how much flesh is left (a share of each girth, 0 to 1) and what is missing (parts by name) | the bones' lengths are the person's; skulls and landmarks A7; **the wasting is the engine's own** (no measurement of the dead is wanted or possible): `own`, said so |
| biped: **humanoid robot** | androids, mechs on two legs | the biped's names, rigid parts | link lengths as the person's or as a named robot's; joint ranges | D1 (H1 robot layout and torques, iCub's degrees of freedom), D3 (Atlas and others, from Wikipedia: secondary) |
| biped: **alien** | the derived ("humanoid aliens") | the biped's | the person's numbers with traits past the measured range on purpose | the corpus, marked "outside measured people" in the specimen's facts (CORPUS.md: `proportions` judges nothing) |
| **quadruped** | dogs, wolves, cats, big cats, horses, deer, cattle, pigs, bears, elephants, rabbits, rats | pelvis, spine (3), chest, neck chain (3), head, jaw, tail chain (4 to 8); each foreleg scapula, humerus, radius, metacarpal, digits; each hind leg femur, tibia, metatarsal, digits; foot posture `plantigrade`, `digitigrade`, `unguligrade` | size (withers height), bone shares, foot posture, build; gait table | C1 (horse: Möller 2017 bone lengths with spread, May's factors; wolf: Gatta 2016; felids and canids: Samuels 2013, Meachen-Samuels; bears; elephant mass from shoulder height), C1 §2 allometry; C2 footfalls, duty against speed, transition Froude numbers, stride against Froude, spine flexion. **Not delivered**: neck and tail lengths, skulls, girths and trunk sections of any animal, metapodials of most (C) |
| quadruped: **sprawling** | lizards, crocodiles, tortoises, salamanders | the quadruped's with the limbs out to the side | limb angles, duty, body bend | C6 (thin: lizard proportions and croc high-walk mostly unverified) |
| **winged quadruped** | dragons (four legs and two wings), and griffins | the quadruped's plus a wing pair from the chest: humerus, forearm, metacarpals, digits II to V, a membrane between them | the quadruped's; wing digit shares, span and area from mass | C4 (bat digits against forearm, Castillo-Figueroa 2020; pterosaur wing-finger shares; wing loading and aspect ratio against mass; the largest flyers' mass against span), C10. **Six limbs are no animal's**: where the wing's root sits is the engine's own (`own`) |
| winged: **wyvern, bat** | two legs and wings that are the forelimbs | the bat's or the pterosaur's | as above | C4 (bats are measured; pterosaurs mostly as shares) |
| **bird** | birds of every flight style; flightless | pelvis, synsacrum, a long neck chain (10 to 26 vertebrae: research R7-2C, Q13), head, beak; wing humerus, ulna, carpometacarpus, primaries as one chain; legs femur, tibiotarsus, tarsometatarsus, toes; tail | wing shares by flight style, span and area, wingbeat from mass | C3 (Wang et al. 2011 wing bones by style; Alerstam 2007 span and area; Pennycuick wingbeat; stroke phases; folding, pigeon only; walking against hopping). Neck: R7-2C Q13 (cervical counts 10 to 26, parrots to swans; means by group from 11 to 16, 103 taxa). **Not delivered**: leg bones, a count for each species (B2's table S2 was not read), downstroke fraction (C) |
| **chain** | snakes, eels, fish; and as a part of other plans: tails, necks, tentacles | a chain of 8 to 32 bones with a section along it; fish add fins as their own small chains | length, girth along the length, the body wave (wavelength, amplitude envelope, frequency), fin places | C5 (Di Santo 2021 across 44 species; the eel; snakes' four gaits, Jayne 2020, Hu 2009). **Not delivered**: girth along a snake, fin places as shares of length, per-species wave numbers (Di Santo's data set, CC0, not downloaded) |
| **arthropod** | insects (six legs), spiders (eight), and crabs as a variant | body in two or three parts, legs coxa, femur, tibia, tarsus (four segments) | segment shares, gait (tripod, tetrapod, wave; the spider's) | C7 (stick insect and ant models; tripod and wave gaits; a tarantula table with garbled cells); H6 (Walknet rules). **Thin**: no measured segment table with spread (C) |
| **machine** | vehicles on wheels or tracks, walkers, arms, flyers, things that hover | rigid parts on joints: revolute, prismatic (pistons), wheel axles, track loops; no skin | wheel base and track, wheel radius, ride height, link lengths, joint ranges, cylinder lengths against angle | D1 (joint kinds, arms, legged robots, the excavator's geometry and its cylinder formula), D2 (panel gaps, fasteners: what reads as made), D3, J22 (vehicles' masses, dimensions, tyres, suspension), J5, J23 (aircraft), J28 (engine curves, for sound and speed). **Not delivered**: Ackermann geometry, track pitch and sprockets, robots' joint ranges (C) |
| **tree** | broadleaf and conifer trees, palms, shrubs | a branching structure, not a rig (wind sways it: FOLIAGE.md) | height and crown against trunk diameter, branching per order (angles, length and radius ratios), phyllotaxis, crown shape, leaves, bark, root flare | E1 (the pipe model; ABOP's tables; Weber and Penn's parameter set for a black oak; Pretzsch and Bechtold allometry by species; crown ratio by group), E2 (leaves, bark thickness and furrows, root flare), E4 (where they grow). **Not delivered**: branch angles by order for any common species (E1, Not found) |
| **plant** | grasses, flowers, ferns, reeds, moss | blades and stems as cards or thin strips | blade length, width, curve; clump density; flowering height | E3 (about thirty species' blades, densities); FOLIAGE.md's cards and wind |
| **landform** | terrain pieces: hills, ridges, valleys, rivers' beds, dunes, cones, cliffs, coasts | a terrain recipe (the generator that exists) plus shaped features | slopes, profiles, ratios | F1 (angles of repose; river concavity; Hack and Horton; meanders; V and U valleys; volcano slopes; dunes; cliffs; coasts), F2 (erosion constants), F3 (thin: no colour or roughness by rock) |
| **water** | seas, lakes, rivers, falls | a water surface and its shore; a river's path | sea state (wave height and period from wind), river flow from slope and depth | G1 (Pierson–Moskowitz, JONSWAP, Beaufort, breaking, whitecaps), G2 (Manning, hydraulic geometry, falls: half of what was asked), G3 (nearly empty) |

### 4. The surface on a skeleton

The figure builds a person from columns of sections between joint centres (`figure.rs`: `column`,
`squared`, `chain`, eggs for buttocks and breasts). Every animal plan needs the same thing with its own
bones. **One shape is added to the modeller, `body`** (stage S1): a list of bones, each with sections
along it (as `column` takes: place along the bone, half breadth, half depth, squareness), a smoothing
radius, and the parts to mesh finely (heads, feet, hands) with their own resolution. It is written once
and is what the figure is made of, generalised: the figure's own shape stays as it is, so nothing built
changes; a person's plan may move to `body` when the figure's mends (below) are made. A plan's job is
then to turn a kind's numbers into bones and sections.

### 5. Motion belongs to the plan

A clip is written in the plan's terms, not in angles for one body: a gait is a **footfall pattern** (a
phase and a duty for each foot) at a **Froude number** (speed squared over gravity times hip height), so
its stride and its period come from the specimen's own leg length by Alexander's dynamic similarity
(C2 §3). One spec, written once per plan, fits every kind and every specimen of it. The plan writes the
anims file next to the recipe, so a specimen arrives walking.

What each plan needs, against what `gen.rs` has:

| Plan | Walk, run | Idle | Attack | Hit | Death | Missing in `specula-anim` |
|---|---|---|---|---|---|---|
| biped | `gait` (exists) | `idle`, `breathe` | `swing` | `recoil` | `collapse`, ragdoll | a walk from measured curves (H1 §2, H10: hip, knee, ankle, pelvis and trunk through the stride) instead of guessed numbers; arm swing from H10-2 |
| quadruped | `gait` **with a footfall table**: lateral walk, trot, pace, canter, transverse and rotary gallops, bound (C2 §1) | `idle` | `swing` on the head and jaw (a bite), `leap` (a pounce) | `recoil` | `collapse` | **a three-segment leg** (the probe above), **a duty per leg** (fore and hind differ: C2 §3), **gait presets by name** from C2's tables, **spine flexion in a gallop** (C2 §4), phases by pattern for `body: auto` |
| winged | the quadruped's on the ground | `idle` with the wings folded | as quadruped | `recoil` | `collapse` | **`flap`**: a wingbeat from mass (Pennycuick, C3 §3), downstroke and upstroke phases (C3 §4), the fold (C3 §5); a launch (C4 §4) |
| bird | `gait` and a hop (C3 §7) | `idle` (head bobs) | a peck (`swing`) | `recoil` | `collapse` | `flap`, `glide`, a hop |
| chain | **`undulate`**: a wave travelling down the chain, its amplitude growing toward the tail by the style (anguilliform to thunniform, C5 §1), and on the ground the four snake gaits (C5 §3) | a slow `undulate` | a strike (`swing` on the front of the chain) | `recoil` | `collapse` | `undulate` with ground contact (a snake moves where its body pushes) |
| arthropod | `gait` with six or eight legs (`MAX_LIMBS` is 8: enough) by tripod, tetrapod or wave pattern (C7 §2; the spider's, §3) | `idle` | `swing` | `recoil` | `collapse` (legs curl) | four-segment legs (the same leg model as the quadruped's, one more segment), gait presets |
| machine | **`mechanism`**: wheels turn by the distance travelled, tracks scroll, suspension follows the ground, pistons follow their joints (D1's cylinder formula), a walker's legs by `gait` | `wobble` (idling engine) | `swing` (an arm) | `recoil` | `collapse` (`scatter`) | `mechanism` (rigid, no skin: the cheapest) |
| tree, plant | wind (exists, in the shader) | | | | a fall (a tree felled: `keys`) | nothing for the library's first stages |

**New checks** (in `checks.rs`, beside the nine): `footfalls`, which measures each foot's contact
intervals in the produced clip and holds their order, phase and duty to the pattern the clip was made
from (so a lunge is caught where foot sliding passes it); `stride`, the stride against leg length within
the band the plan's Froude number gives. Both read the clip, so they hold every kind.

### 6. 2D from the same source

What exists: `formae::draw` (a solid drawn flat in a named view, hidden faces removed, on the CPU),
`studio_sheet` (a model by angles and passes, on the GPU), `anim_filmstrip` (clips by frames). None writes
a sprite: no capture has a transparent background, and nothing lays frames out as an atlas with their
data.

**What is added (stage D): `sprite_bake`**, one engine tool: a model (any recipe, so any specimen) at the
angles a game asks for (`side`, `three_quarter`, `top`, `4` or `8` directions, or a list of azimuths and an
elevation), for the clips it names, at a frame rate and a pixel height, under the project's light or a
flat one, written as one PNG atlas **with alpha** and a JSON of frames (each frame's box, pivot, the
ground line, which feet are down, the clip's events). Options a 2D game asks for: an orthographic camera,
a pixel-art reduction (nearest-neighbour to the target height, the palette of the project's style, an
outline). The silhouette pass gives the alpha (the studio already renders it). It runs on the render
workers like the studio's sheets, off the engine thread, bounded in frames and pixels.

A vector 2D game takes the same specimen through `formae::draw` frame by frame (polygons with depth and
shade): stage D2, after the atlas, if a game asks for it. A 2D skeleton (the bones projected, the parts as
sprites) is cheaper at run time than baked frames; it is noted and not designed here.

### 7. The look is the project's

A kind names **roles** (`coat`, `underside`, `eye`, `claw`, `bark`, `leaf`, `hull`, `panel`, `glass`),
never a style's presets, with a hint colour each. A specimen's recipe names the roles; the build resolves
a role to the project style's preset of the same name, else through a `roles` table in the project's
`style.json` (`"roles": {"coat": "fur_brown"}`), else it is refused naming the role and the style's
nearest presets by colour to the hint. So the same wolf is built in each game's own materials and
palette, and the palette checks of `style.toml` hold it as they hold anything. No fixed art pack ships.
(A change to `crates/specula-model/src/style.rs`: a role table read beside the presets; about 200 lines.)
A kind uses at most four roles by default: each is a draw call (ASSET_STUDIO.md: Sepulcra allows six
materials a model).

### 8. Its own place

- **`exemplaria/` at the repository's root**, by plan: `exemplaria/quadruped/grey_wolf.kind.json`. Not
  under `games/`, and nothing of Sepulcra's: Sepulcra is a user, its mobs of maps 2 and 3 made from it in
  its own folder and style. **The folder is the source and the library is built into the engine**
  (`include_str!` of each file, `specula-exemplaria/src/library.rs`): what the engine answers and what the
  table of hashes holds are the same bytes, and nothing beside the executable is read, so nothing there
  can be swapped (decided by the lead on 2026-11-24; reading the folder from beside the executable, as
  this note first said, is not built). A test holds the folder and the table together: every file under
  `exemplaria/`, at any depth, is a kind with its line in the table and the same bytes, and the folder
  holds nothing else.
- **A project takes a copy**: `exemplar_take {name, as?}` writes the kind into
  **`assets/models/NAME.kind.json`**, where a new project keeps its models (`specula new`,
  `notes/models.md`), through `project_write` (rule 13: the project tools' rule; one tool call, one
  commit). So `model_build_all` (whose folder is `models` unless told) builds it with the project's own
  models, and it is listed with them. Its base, if any, is **written into the copy** (one file says
  everything; one call makes one commit), so a project's copy never has a base, and deleting the
  library kind's base in a project is moot. Never a reference to the library's file: a project's assets do
  not change when the engine does.
- **What every entry carries**: its licence (the engine's, MIT OR Apache-2.0, in a field); what it is in
  one line; its numbers with units, ranges and sources. **A project's copy also records its taking, in
  the copy itself** (no second file, which would be a second commit): `"from":
  "exemplaria/<plan>/<name>@<hash of the kind file>"`, so a later answer can say "the library's wolf has
  changed since you took it", and `"taken": {"library": <the library's version, 16 hex digits>, "base":
  <the base written into it>, "checked": <what was checked at the take>, "own": <how many of its numbers
  are the engine's own>, "streams": <the library kind's name, which its draws are keyed on>}`. At
  the take the kind is written at its mean and at seeds 1, 2 and 3, each recipe parsed and its clips generated on its rig, and `checked` says so. The checks of form and motion
  at the library's seeds (B, stages Q on) are added to `taken` by the stages that make them; a
  `<name>.record.json` beside the kind file is not made (a test may not write into the checkout, and the
  folder holds kinds only). A contact sheet per entry (thumbnail tracked under
  `docs/gallery/exemplaria/`, the full size in `gallery-full/`, as the gallery's rule has it) comes with
  the first real kinds.

### 9. The catalogue: one path, not three

An agent meets three lists: the shape library (`formae_list`), this library, and what its project holds
(the item "One call that lists what the project holds", built in another lane). Three tools that each
know nothing of the others would cost an agent a request each before it knows where to look. So:

- **`exemplar_list`**, as `formae_list` is: with nothing asked, every kind by plan, a line a plan, and how
  to ask for more, **in under 3 KB**; rows on request (by plan, word or role) with the snippet to paste
  (the spawn item with a seed, the scatter item with `variants`), each number's default, range and unit, at
  most 8 KB a page. **`exemplar_get {name, seed?, full?}`**: one kind, short by default (under 3 KB); with a
  seed, the specimen's drawn numbers and the recipe's counts before any build; `full` adds the written
  recipe and its record. **`exemplar_take`** as above. Read-only but `take`; on the caller's thread; every
  argument bounded and every answer under a ceiling (rule 15).
- **One index of names** (a module of the engine crate, `catalog_names`), which each of the three fills
  with (name, kind of thing, one line, which list): a name not found in any of the three tools answers with
  the nearest names **across all three**, each with the call that shows it. A word that names a shape and a
  kind (`egg`) is answered with both.
- **The first lines of each list name the other two**, with their counts ("also: 159 shapes,
  `formae_list`; 23 recipes in this project, `project_catalog`"), and the orientation an agent is given
  unasked (the ROADMAP item after the catalogue) names all three. A kind a project has taken shows in the
  project's list as taken, changed or not.
- `formae_list {figures: true}` already shows the human figure; it gains a line pointing at
  `exemplar_list`, and the figure appears in this library as the biped plan's people.

### 10. What "realistic" means here, and what it does not

**Means**: the proportions are measured (each number sourced), the silhouette reads as the animal at a
thumbnail (the studio's silhouette pass, seen by a model that did not make it), and the gait has the
footfall order, duty and stride of the animal at that speed (the new checks). **Does not mean**: fur,
feathers, scales or hair (a renderer's work, the Fidelity track: until then animals are smooth or
stylised, and the look is the project's style); skin shading; faces (their own lane); muscles that slide
under skin.

**People, and what the figure needs before people can be an entry.** Read in `figure.rs` and FIGURE.md,
in terms of the model, not of the picture:

1. **The trunk is one straight column on a flat frame.** `trunk()` builds a `squared` column from
   `[0, hips, 0]` to `[0, top, 0]` with four sections (hips, waist, chest, top) and one squareness (3); the
   corpus's frame is flat (CORPUS.md, "The frame is flat"). So no curve of the lower back or the upper back
   can exist, the belly and back are ruled lines, and the buttocks are eggs set on the column (a corner
   where they start). Needed: the spine's curves in the frame (numbers not delivered: C), a squareness for
   each section (A13 gives waist 2.7 to 2.8, hips 3.3 to 3.7; FIGURE.md already names this as next), and
   sections at more than four heights.
2. **Limbs are straight columns between joint centres**, their sections set by the survey's girths at the
   measured places and between them by eye (each such number commented as the engine's own). The muscle
   masses that make a thigh, calf, shoulder and upper arm read are not in the model (no deltoid, no biceps,
   no calf belly behind the shin's line but a set-back), and the research for them is thin (A14: two
   muscles; A16: none). Needed: muscle volumes as sections or eggs along each bone, from measured numbers.
3. **Six parts meshed on six grids and cut by boxes** (`room`, `without`). Each cut is a seam (FIGURE.md:
   cuff lines at wrists and ankles, a rim under the skull) that no smoothing can remove, because the two
   sides are different surfaces. Needed: one surface (a mesher that refines where a part needs it, or cuts
   placed where both grids share their samples). This is a change to the sculpt mesher, not to the figure.
4. **The skeleton has no shoulder girdle and no spine joints**: 18 bones, `chest` to `upperarm` directly,
   so a shoulder cannot rise or come forward, and binding at the shoulder creases. Needed: clavicle and
   scapula (A11 has how the shoulder blade turns at 30 to 120 degrees; A12 the joints' places), a spine of
   at least three bones, toes and fingers as chains.
5. **The walk is guessed** (FIGURE.md: "the walk is a lunge from guessed numbers"), and the checks passed
   it. Needed: a walk from H1 and H10's measured curves, and the `footfalls` and `stride` checks.
6. **A figure is 45,000 to 53,000 triangles**; Sepulcra's `style.toml` gives an enemy 300 to 800. The
   `whole` part (one coarse grid) exists for distance and has not been looked at (FIGURE.md). Needed: a
   ladder of levels made from the same body and each measured against it, within a crowd budget.

Until 1 to 6 are done, people are not an entry; the undead as **skeletons** (rigid bones, no skin: the
machine's problem, with the corpus's lengths and A7's landmarks) can be, and early.

### 11. How an entry is verified

- **Measured against its numbers**: the built rig's bone lengths against the kind's (within 1%), its
  heights (withers, hip) against the specimen's drawn numbers, its mass from its volume and a density
  (research J3) against the kind's mass where one is sourced; for people the figure's own measuring test.
  For trees, height and crown against the allometry the kind took.
- **Form**: the form checks of FORM.md (loose pieces, razor edges, faceting, seams, smeared detail),
  every entry at its library seeds, as facts in its record.
- **Looked at**: clay and curvature, colour and silhouette, front, side, three-quarter and top
  (`studio_sheet`), and a line-up at true scale beside the person and the cube (`studio_lineup`); its 2D
  sheet; **by a model that did not take the pictures** (`sight-skeptic`). Siblings (two kinds of one plan)
  held apart by the studio's silhouette distinctness.
- **Motion**: the nine checks and the two new ones, on every clip of every entry at three seeds (the
  smallest, the mean and the largest specimen), with `style.toml`'s default `[motion]` limits.
- **Budgets on the reference device** (Intel iGPU, F3): each level within its triangle ceiling, bones
  within 64 for a crowd level (ANIMATION.md), roles within four (draw calls); built and drawn with
  `perf_frame` in a scene of twenty specimens; the build's work within the modeller's budget.
- **Varied**: at 32 seeds every specimen builds, passes the checks, and no two hash alike; the spread of
  each drawn number over 1,000 seeds is within a tenth of what the kind says.
- **The same on every machine**: the table of recipe hashes, on Windows and on CI's Linux.

### 12. Faces and hair: what that lane needs from this design

Only this: the biped plan names a `head` bone with `jaw` and `eye_l`, `eye_r` beneath it; the head's
part is one region with named anchors (vertex, ear openings, eye centres, the hairline's front from B6)
in the head bone's frame; a person's specimen hands its drawn traits to the face (so a face varies with
its body); roles `skin`, `iris`, `lip`, `hair`, `brow`. Expressions are face bones, because the renderer
has no morph targets (`crates/specula-gltf/src/lib.rs`: its import says they are not supported); B3's action units map to them. Everything else is
that lane's.

## B. The staged build plan

### Order, and why

1. **The shared code first (S0, S1)**: the kind format, seeded draws, expansion to recipe and anims, roles,
   the catalogue tools and the name index; then the `body` shape. Every other stage uses them, and two
   lanes writing them separately would make two formats.
2. **Machines and trees next, at the same time.** Machines are the cheapest to make right (rigid parts,
   no skin to bend, numbers in D1, D3 and J22, motion that is a turning wheel) and they prove the whole
   path: kind, specimen, rig, clips, checks, sheet, catalogue. Trees need no rig and answer "unique trees"
   at once; E1 holds a full parameter set and allometry. Skeleton undead come with machines (the same
   rigid problem, the corpus's lengths).
3. **Quadrupeds**: the best-researched animals (C1, C2) and the leg and gait machinery that dragons,
   insects and birds' legs reuse.
4. **The 2D baker** whenever a lane is free after S0: it takes any recipe, so it needs no plan.
5. **Chains, birds, winged quadrupeds, arthropods** on the quadruped's legs and the new generators.
6. **Plants, landforms, water** beside them: they touch other files.
7. **The base person comes with S1; the rest of people last** (the owner, 2026-11-28:
   [FABRICA.md](FABRICA.md)): the `body` shape is built with a person from the corpus as its first test,
   and the figure's mends are made there, not in a lane of their own. People's kinds, faces, hair and the
   walk from measured curves still come after the animals, once the base looks right; faces and hands are
   sculpted onto the base at its anchors (FORMAE.md's forms as sculpt nodes).

### Stages

Lines are Rust including tests; data (kind files) is counted apart. "Pictures" are captures in the
engine, looked at by the builder and then by a model that did not take them.

| Stage | Adds | Tests | Pictures | Lines |
|---|---|---|---|---|
| **S0 the frame** | crate `specula-exemplaria`: the `Plan` trait, the kind format (parse with paths, sources required, `base`), seeded draws (streams, clipping, rounding), expansion to recipe and anims text; roles in `style.rs`; the engine reads `*.kind.json` as recipes (`models.rs`); tools `exemplar_list`, `exemplar_get`, `exemplar_take` (access, family, catalogue line); the name index across shapes, kinds and the project; `gen.rs` split so each generator kind is a file of its own (so lanes adding generators do not meet in one file); one test plan (`box_creature`) | kind parsing refusals; draws' spread over 1,000 seeds; hash table of seeds; a source-less number refused; nearest names across the three lists; answer ceilings; `take` through the write policy (its row in `every_write_path_holds_the_policy`) | none (a test plan only) | 5,000 |
| **S1 `body`** | the `body` shape in `specula-model` (bones with sections, fine parts, smoothing) | the figure rebuilt as a `body` measures as the figure does (its test's table within the same tolerances); a column's bound held as the figure's are | a test body in clay and curvature | 2,000 |
| **M machines** | plans `wheeled`, `tracked`, `walker`, `arm`, `hover`; the `mechanism` generator; kinds: a cart, a car, a tracked hauler, an excavator, a two-legged and a four-legged robot, an arm, a drone; **skeleton undead** (biped bones as rigid parts) | wheels turn by distance (no sliding: the foot-sliding check on wheel contacts), pistons hold their length rule, joint ranges from D1 | each kind, four views, colour and clay; clips as filmstrips | 5,000 |
| **T trees** | `tree` generator in `specula-model` (`generate: tree`): pipe-model radii, branching by order, phyllotaxis, tropism, crown envelope, leaves as cutout cards (FOLIAGE.md), bark by a texture graph; kinds for the species E1 has (oaks, maples, birch, beech, pines, spruce, firs, willow, a palm, desert and savanna shapes as E1 allows) | height and crown against each kind's allometry; radii by the pipe rule; 32 seeds unlike; budgets by level | each species at three seeds, two views, in a line-up at true scale | 5,000 |
| **D the 2D baker** | `sprite_bake`: angles, clips, frames, alpha, atlas, frame data, orthographic, pixel-art option | alpha from the silhouette pass matches the ID buffer; atlas bounds; the same bytes twice; bounded work off the engine thread | sheets of a machine and a tree, at eight directions | 3,000 |
| **Q quadrupeds** | plan `quadruped` (three foot postures, sprawling variant); three-segment legs in the gait (and four for S-A); duty per leg; gait presets from C2; spine flexion; `footfalls` and `stride` checks; kinds: wolf, dog, cat, lion, tiger, leopard, horse, deer, cattle, pig, bear, elephant, rabbit, rat (as their numbers allow; each missing number `own` or waiting) | the probe above as a test (sliding under 6 cm/s, no penetration); footfall order and duty within the table; Froude scaling across the smallest and largest specimen | each kind at three seeds, four views; walk, trot and gallop filmstrips | 7,000 |
| **C chains** | plan `chain`; the `undulate` generator (swimming styles; four snake gaits with ground contact); tails and necks for other plans; kinds: snakes, an eel, fish of three styles | wave speed and amplitude envelope against the style; a snake's contact points do not slide where its gait says they hold | swimming and slithering filmstrips; four views | 3,000 |
| **B birds** | plan `bird`; `flap`, `glide`, a hop; kinds by flight style | wingbeat against Pennycuick's frequency for the mass; stroke phases; fold | flight filmstrips; wings spread and folded | 4,000 |
| **W winged** | plans `winged_quadruped`, `wyvern`, `bat`; launch | span and area against the mass's wing loading (C4 §3, §5) | a dragon at three seeds; flight and walk | 3,000 |
| **A arthropods** | plan `arthropod` (six, eight legs); tripod, tetrapod, wave and spider gaits | footfalls by pattern; leg shares | insects and spiders, four views and gaits | 3,000 |
| **P plants** | blades, clumps, flowers, ferns, reeds, moss as kinds (E3), on the cards and wind that exist | blade sizes against E3; budgets per tuft (FOLIAGE.md's six triangles) | patches in a line-up | 2,500 |
| **L landforms** | landform kinds over the terrain generator, and what it lacks: a river carved along a path with Hack's and the meander's numbers, dunes at their slip angle, cones at their slopes, cliffs with strata (F1) | slopes against angles of repose; a river's long profile concave as F1's | each landform from above and at eye height | 4,000 |
| **H water** | water kinds: sea states by Beaufort number (G1), a river's surface on its path with flow from Manning (G2), a fall; on the water component as it is | wave height and period against the sea state | each at two times | 3,000 |
| **F people** (after part 4's figure mends) | plan `biped`: people from the corpus as kinds (a villager, a soldier, an elder within the survey's ages), the undead fleshed, humanoid robots, aliens; a walk from H1 and H10; arm swing | the figure's measuring test on every specimen; footfalls and stride; the corpus's balance on idle | crowds of twelve seeds; walks | 4,000 (plus the figure's own mends, part 4: about 6,000) |
| **H2 human motion** | run (H7, H9, H10), turning and stairs when researched | joint curves within H10's spread | filmstrips | 2,500 |

### What runs at once, and on which files

- **S0 must exist first** (one lane). **S1 after S0** or beside it (it is in `specula-model` only, and
  S0 does not touch the modeller but `style.rs`).
- **After S0 and S1, four lanes at once without a shared file**: M (its plan files, `gen/mechanism.rs`),
  T (`specula-model/src/tree.rs`, the generator's registration line), D (`crates/specula/src/sprite_bake.rs`
  and the studio's render path), and the kinds' data. The only shared lines are registrations (a plan in
  the plan list, a generator in the generator list, a tool in the tool list): one line each, merged by the
  lead.
- **Q owns `gait`** (three-segment legs, duty per leg). A, W and B's walking wait for Q; C and B's flight
  (`undulate`, `flap`) are generators of their own files and can run beside Q.
- **P, L and H** touch the terrain and foliage code and nothing of the animals': beside anything.
- **F waits** for part 4's figure lane.

### For the plans' lanes (what S0 built, and how a stage adds to it)

S0 is built in `crates/specula-exemplaria`, the folder `exemplaria/`, a hook in the modeller
(`specula_model::Specimens`, for a scatter item by kind) and these files of the engine:
`exemplar_tools.rs` (the three tools, a kind read as a recipe, `FolderKinds`),
`catalog_names.rs` (the name index), and single lines in `models.rs`, `project.rs`,
`project_kinds.rs`, `procgen_tools.rs`, `formae_tools.rs`, `tools.rs`, `authority.rs`,
`toolscope.rs`, `toolkits.rs` and `write_policy/tests.rs`. What a later stage needs to know,
beyond the code's own notes:

**Adding a plan** (a stage's plan, `quadruped`, `wheeled`...):

1. A file `crates/specula-exemplaria/src/plans/<plan>.rs` with a unit struct and
   `pub static PLAN: MyPlan`, implementing `plan::Plan`: `name`, `about`, and its tables as
   `'static` arrays (`size`, `numbers`, `traits`, `roles`, `options`, `motions`, and
   `relations`, which has a default of none), then `write`, which turns a `Specimen` into
   bones, parts and clips through `write::Writing` (`bone`, `part`, `block`, `clip`, `gait`,
   `fact`; `material(role)` resolves a role; `block(name, role, bone, size, at)` is a box of
   `size` whose **bottom face** is centred at `at`). `plans/box_creature.rs` is the pattern, at
   about 200 lines. The size's, traits' and numbers' names are unique across the three tables.
   Its ranges and relations are the next paragraphs: they are what makes every accepted kind
   build whole, and they are found by the plan's author, not guessed.
   Three things the document's own test (a table written from this section alone,
   `src/tests_table.rs`) had to guess: **every part names a bone**, so a plan with no motions
   still writes a `root` bone for its parts; **the `write` places parts from the numbers only**,
   never from the size (a relation names numbers, not the size, so a part placed by the size
   could cross one placed by a number with nothing to hold them apart: make a height a number,
   `leg_length`, with a share of the size); and **a plan is tested before it is listed** with
   `resolve_among(kind, base, &[&MY_PLAN])` (`resolve` finds plans in `PLANS` only).
2. **Two single lines** in `crates/specula-exemplaria/src/plans/mod.rs`: `pub mod <plan>;` at
   the end of the modules, and `&<plan>::PLAN,` at the end of `PLANS`.
3. Nothing else registers it: `resolve` checks a kind against the plan's tables, and the tests
   `the_plans_tables_are_sound` and `a_plans_relations_are_sound_and_can_always_be_kept` hold
   every plan's tables (names valid and unique, a number's traits known, at most four roles,
   every motion's generator in `specula_anim::gen::KINDS`, every pattern in `gaits::PATTERNS`,
   every relation's terms the plan's numbers of one unit, its margin at least two steps, and the
   relation keepable inside the ranges).

**A range is where the plan's geometry breaks, never a typical size** (review 2 of S0: the box
creature's invented 0.3 to 1.2 m refused a measured cat of 0.26 m). A `NumberDef::range` is the
least and most the plan's `write` makes a whole body for, whatever any other number is (that is
what relations are for, below). How a plan's author finds them:

- **The least.** Write down, for every pair of parts, every pair of their faces that face the same
  way and overlap when seen along that axis, and the difference between the two faces as the
  `write` computes it. A difference that is a fixed fraction of one number (a thigh's side
  `0.1 × leg_girth` inside the trunk's side) must stay at least three of the recipe's steps
  (0.3 mm: a written position can be off by up to 0.1 mm at each of two faces, and the modeller
  welds equal points), and that sets the number's least (`leg_girth` at least 3 mm). A difference
  that is a sum of several numbers is a relation. Parts that join must overlap by a fraction of a
  number, never touch: two faces in one plane are one face after rounding (the review's open
  meshes were two shins whose faces met at x = 0).
- **The most.** Where a position no longer holds the recipe's step in the modeller's `f32`: under
  256 m every position keeps the 0.05 mm grid three times over, so 60 m a length for the box
  creature. A plan whose write has another limit (a joint that folds past a straight line, a
  number of rings) says so.
- **The size has no range of its own** (review 3 of S0: a mouse of 3 cm whose numbers were its
  own was refused because the box creature's size began at 0.039 m, where its *default shares*
  put a girth at its least). The size enters the body only through the numbers, so the reach
  refuses a kind for its size only where a number the size drives leaves that number's range,
  and names the number (`number` in the error, the number's `reach`); the size's `range` is
  what the arithmetic needs and no more (the box creature's: one step to 10 km).
- **A number that does not grow with the size is absolute**: one of exponent 0 (an angle, a
  count, a ratio) a kind leaves out takes the plan's `share` as its value, in its own unit.
- **Then build at them**: a test builds the smallest body (every number at its least) and the
  largest, and checks that one step under each least is refused by name
  (`the_box_creature_builds_whole_at_its_limits`). And a test builds thousands of random accepted
  kinds at random seeds, each body closed, of its boxes' volume, with no two parts sharing a face
  (`random_accepted_kinds_build_whole_at_random_seeds`, `tests_build.rs`, which has the face check
  to copy): a pair of faces the author missed shows there as a shared face, with the two parts
  named.

**A relation is what one number may be against another** (`plan::RelationDef`, the plan's
`relations()`): `Σ coefficient × number ≥ margin` over two or three of its numbers of one unit, as
data. Each is the difference of two faces found above that is a sum of several numbers, written
exactly as the `write` computes it (the box creature's two feet of a side are apart by
`body_width - 2.3 × leg_girth`: a thigh at `body_width/2 - 0.6 × leg_girth`, a foot 1.1 girths
wide), with a margin of three steps (`0.0003` m). It names the term that yields (`yields`): if a
draw would break it, the draw moves that number until it holds (the backstop; a negative
coefficient's number goes down, a positive one's up), in the plan's order, so list them so that a
yield only helps the relations after it. The reach holds every relation over every seed: a kind
that could break one is refused, `outside_plan`, at the first of the relation's numbers the kind
sets (else a trait it sets, else its size), with the relation's name, its numbers' worst values,
and a body of the kind's own seeds at which it is least: `at` (the size on its step, each trait's
residual, each own residual's end of its window, `<number>.own`), `values` (its numbers there),
`worst` (their sum, less the rounding allowance), `worst_bound` (the check's bound) and `least`
(the margin); through the engine, the recipe error's numbers. **How the least is found**: at each
corner of the residuals the sum is linear along each residual, so its least over them is at a
corner; and **the size is one number**: at each corner the sum is a sum of powers of the size,
and its least is at an end or a stationary point, found by halving the size's window until the
sign of the sum's slope is proved on each piece (each of the slope's terms is a power of the
size, so its least and most on a piece are at the piece's ends), each stationary point
bracketed to a billionth of the size and bounded there term by term (`draw::least_over_size`).
So a girth that grows faster than the trunk's width is held against the trunk of the *same*
size. **What this costs, measured** (review 3 of S0; `tests_reach.rs`): with no measured range
narrowing one of a relation's residuals the check is exact (to a billionth of its terms, and
less a millionth of a millionth of them for floating point), and of 196 random kinds refused by
a relation alone none is whole by an independent exact check (before, each term took its own
worse end of the size: 73 of 400, by the review's check, and a dog-like kind with its girth's
exponent at 1.05 was refused at -0.128 m when its least is +0.0146 m). Where a measured range
narrows a residual the term enters at its range's end or unnarrowed (a bound): 2 of 104 such
refused kinds are whole, and the test holds it under a twentieth. By the review's own generator
and check, run again on the mended check: 2 of 400 refused kinds are whole (from 73), both with
a ranged residual and unequal exponents. Over 500 kinds bisected onto
the edge of acceptance, a million draws: no backstop acted and no body broke a relation (the
review's probe, run on the mended check). A trait both terms follow cancels between them (a wide
`build` moves the girth and the trunk's width together). The test `a_plans_relations_are_sound_and_can_always_be_kept` checks
that the yielding number's value that keeps a relation, with every other term at the end of its
range worst for it, lies inside the yielding number's own range: raise a least until it does.

**A constraint that is not linear in the plan's numbers** (an angle against a length, a ratio,
a product): a relation is `Σ coefficient × number ≥ margin` over numbers of one unit, and the reach
holds a constraint exactly only in that form. A plan whose geometry needs another does one of two
things, and its module's notes say which:

- **It declares numbers in which the constraint is linear.** A worked example, the machine's arm
  (A.3): a link of length `l` on a hinge at height `h`, tilted down from the horizontal by an
  angle `θ` from 0 to 90° (so its free end is `l sin θ` below the hinge), must stay above the
  ground: `h - l sin θ ≥ margin` is not linear in `h`, `l` and `θ`. Let the plan's number
  be the link's reach below its hinge, `drop` (metres: `l sin θ`, with a share of the size and a
  spread of its own), instead of the angle. The constraint is then the relation
  `h - drop ≥ margin`, a second relation `l - drop ≥ margin` keeps the angle defined, and the
  plan's `write` computes the angle from the two numbers, `θ = asin(drop / l)`. A kind sets the
  drop and its spread; the angle is what follows.
- **Or it bounds the constraint by a linear one, and says so.** Where the angle must stay a number
  (degrees down from the horizontal, from a measured joint range), its plan's range gives its
  most, `θmax`, which must be at most 90° (`sin θ` rises only up to there, so `sin θ ≤ sin θmax`
  for every `θ` from 0 to `θmax`; past 90° the bound is `l` itself), and
  `h - sin(θmax) l ≥ margin` (a relation with the constant coefficient `-sin θmax`) holds the
  constraint at every angle the plan can write. It is stricter than the constraint: a kind whose
  angle never comes near `θmax` is held as if it did, and the plan's notes say what that refuses.

Neither puts a degree and a metre in one relation (`a_plans_relations_are_sound_and_can_always_be_kept`
holds a relation's terms to one unit).

**What the reach may cost, and why a plan keeps its relations few.** The reach can run on the
engine thread: a gallery applied to a kind file validates the file there (taste calls are
answered on the engine thread; the exemplar tools and `project_write` validate on the caller's
thread, and a build expands a kind on the model library's worker). So its work has a ceiling,
counted as it is done (the evaluation that would pass it is not made), and a kind past it is refused `reach_too_dear` with what was counted, how
much and the ceiling (`work_of`, `work`, `max_work`):

- **Evaluations**, at most `MAX_REACH_WORK` (1,024) for the whole kind: one is a relation's terms
  at one size, or one corner of a number's windows. Measured on the development laptop, about
  0.9 µs each with thirteen traits a number, so the reach at its ceiling takes about 1 ms
  (`the_reach_at_its_ceiling_is_cheap` holds the time under a budget of 5 ms, about five times the quiet time, and the count exactly). The box creature's dearest kind
  (every number spread, ranged and given its own exponent, every trait varied) takes 190.
- **Corners of one relation**, at most `MAX_RELATION_CORNERS` (2^14), refused before any is
  visited: `2^(traits + own residuals + ranged ones)`, each choice of how the ranged terms enter
  times every corner of the residuals. `a_plans_relations_are_sound_and_can_always_be_kept` holds
  a plan's relations under it with every residual ranged.

A relation's work grows as its corners × its pieces × its range choices: every corner where its
numbers follow the size by unequal exponents and the sum is least inside the size's window costs
a search of the size (about thirty to a hundred evaluations), where one least at an end costs
two. Each trait a relation's numbers follow doubles its corners, and each number with a spread
of its own doubles them again, and with a range again. So a plan's author keeps relations few
and their traits few, and a plan whose kinds would come near the ceiling has its dearest kind
measured and the figure written in its notes.

**Spreads, and what `source` and `own` mean for them.** A spread is a coefficient of variation of
the number it moves (0.05: five in a hundred), and `source` or `own` says where *that spread* came
from as well as the mean: a source's printed standard deviation over its mean is a `source`; a
spread the engine chose is `own`, with its anchor. **A trait's spread is the spread of the lengths
it moves, never of a mass**: `build` moves girths, and a mass's coefficient of variation of 20 per
cent is a girth's of about 7 to 10 (a mass grows as a length cubed), so typing a mass's into
`vary.build` refuses honest kinds for a unit mistake (research R7-CHECK, part (f): lengths' CVs
are 4 to 12 per cent). Every residual is drawn from a normal truncated to ±2.5 spreads and to the
measured range (A.2); a size is held only through the numbers it drives (above); a number's measured range is
reached through its own spread, so a number with a range and no spread of its own must stay
inside it through the size and the traits alone, or it is refused (`out_of_range`, its range).

A plan's defaults are the engine's own numbers: a kind that leaves a number out takes the plan's
share, and `exemplar_get` counts those as "at the plan's default share". A plan writes text and
touches no part of the modeller: a new shape it needs (S1's `body`) is the modeller's lane.

**Adding a kind**:

1. Its file at `exemplaria/<plan>/<name>.kind.json` (the format: `kind.rs`'s notes; every
   number with `source` or `own`, never both). The folder holds kind files only.
2. **One line** at the end of `ENTRIES` in `crates/specula-exemplaria/src/library.rs`: its
   path and `include_str!` of it. The test
   `every_file_of_the_folder_is_built_in_and_nothing_built_in_is_missing` fails until both are
   there, and fails on any other file under the folder.
3. Rows in the table of `tests/library.rs` for the seeds worth holding (at least the mean and
   two seeds): the test prints the rows as they are, to paste once their specimens have been
   looked at. A change that moves a specimen changes those rows in the same commit, saying why.
   (A kind file's own hash is in its specimens' text, through `from`: any edit to the file moves
   every row, on purpose.)
4. A base is another kind of the same plan, by name, one level: in the library it is looked up
   in `ENTRIES`; in a project, beside the kind's file (`<base>.kind.json`, in the same folder).
   A project's copy (`exemplar_take`) has its base written into it, so it is one file.

**Adding a generator** (`mechanism`, `undulate`, `flap`) after the split: each kind is a file of
its own under `crates/specula-anim/src/gen/`. A new one is `gen/<kind>.rs` with
`use super::*;` and `pub(super) fn <kind>(o: &mut Obj, skel: &Skeleton, body: &Body, times: &[f32],
duration: f32) -> Result<Out, AnimError>` (the shared `Body`, `Frame`, `Out`, `solve_all` and the
pose helpers stay in `gen/mod.rs`, visible to its files), then, in `gen/mod.rs`: `mod <kind>;`
after the others, its name at the end of the `use {...}` line, its arm in the dispatch
(`"<kind>" => <kind>(&mut o, skel, &body, &times, duration)?,`) and its name at the end of
`KINDS`. A plan's `MotionDef.generator` names it; the plans' test reads `KINDS` itself.

**What S0 decided that the note did not say:**

- **The library is built into the engine** (A.8): the folder is the source, held to the
  built-in table by a test; nothing is read from beside the executable.
- **A kind is read as a recipe** where its path ends in `.kind.json`: the model library checks
  it at a spawn by writing its mean in the recipe's style (every role resolved), and its build
  worker writes the recipe and clips at the spec's seed; a project's `project_write` checks it
  the same way. A kind's clips are written by the plan: no `anims/<name>.json` is read for it.
  The anim set an entity's graph writes settle against (`Library::write_set`) is the specimen's
  at the entity's seed, rig and clips, not its mean's.
- **Roles** resolve through `specula_model::Style::role`: a preset of the role's name, else the
  style's `"roles"` table, else refused with the three presets nearest in colour to the kind's
  hint. A kind's first part written in an unresolved role is the one named.
- **The copy goes to `assets/models/`** (A.8). Found on the way, and mended: the project store
  mirrored a project's recipes only from folders named `recipes`, while `specula new` puts a
  project's models in `assets/models/`, its guide tells an agent to write them there and
  `model_build_all` builds that folder; so `project_write` (and every tool that writes through
  it) refused `assets/models/x.json`, and a project's models were not in `project_list`. The
  store now mirrors `.json` files whose folder is `models` as recipes too (`project::kind_for`);
  `.glb` and `.gltf` there are still models, and `models/exports/` holds no recipes (as with
  `recipes/`, the file's own folder must be named so: `models/props/x.json` is not mirrored).
- **A new project's style names the plans' roles** (`specula new`): its `style.json` carries
  `"roles"` mapping every role word of A.7 (`coat`, `underside`, `eye`, `claw`, `bark`, `leaf`,
  `hull`, `panel`, `glass`) onto its four presets, a visible line of the project's own file
  (not a guess at take time), so a first take needs no patch. A take whose roles the style does
  not resolve (a role outside that table, or a style without it) is refused with `fix`: the one
  `project_patch` of the style the copy is checked against (its path and version) that names
  every unresolved role to the preset nearest its hint colour, for every role the specimen is
  written in (the kind's own, its base's and the plan's defaults). Under the engine's `--style
  FILE` no patch is offered (the project's `style.json` is not what the copy is checked
  against): the answer names the roles to add to that file.
- **Reach** (A.2, reviews 1 and 2 of S0): when a kind is resolved (at a load, a write, a spawn,
  a take) the least and most each drawn number can be over every seed is worked out **by the
  draw's own functions** (`NumberLaw::base`, `window`, `value`, `SizeLaw::at`: the same code the
  draw calls) at every corner of the residuals' windows, on unrounded values, and a kind that
  could leave its plan's range, or break one of its relations, is refused, `outside_plan`, at the
  kind's own field (`size.shoulder_height.sd`, `vary.build.spread`, `numbers.leg_length.mean`,
  `.share`, `.exponent`, `.range`, `.spread`), with the number, the worst value and the bound
  (`reach` in the error; for a relation, `relation`; through the engine, the recipe error's
  numbers). A relation's least is found over the corners of the residuals and over the size as
  one number (its ends and its stationary points: "For the plans' lanes"); where a number's
  measured range narrows its residual a bound never above the least is used instead, and the
  rounding of each number to its step is allowed for. What the catalogue prints
  is rounded outward (the least down, the most up), so every written value lies inside it. The
  parser's own limits: a size's spread at most 0.4 of its mean, a spread of a trait or a number at
  most 0.36, a number's mean and any range above zero. **Two backstops**, which never act on an
  accepted kind (the tests count them, `draw::backstops`, and hold them at zero over 300,000
  draws and 3,000 builds of 3,000 and 1,000 random accepted kinds): a drawn value is held inside
  the plan's range, and a relation is kept by moving its yielding number.
- **Streams** (A.2): `specula_core::hash::stream_seed(seed, "<key>/<number>")`, the function
  the modeller uses for its parts and ops (moved into the core so there is one scheme), seeds
  a PCG32 generator for each number. `<key>` is the kind's name, or a copy's `taken.streams`
  (the library kind it was taken from), so a copy renamed with `exemplar_take {"as"}` draws the
  specimens `exemplar_get` showed; a copy's numbers edited keep their streams (a change of one
  number moves only what depends on it), and a copy whose `taken.streams` is set to its own
  name is a kind of its own that draws anew. A test measures the streams of every library kind
  over 40,000 consecutive seeds from 0 and 40,000 up to the largest: no pair at one seed, or at
  consecutive seeds, correlates past 0.025 (five sampling errors), where the scheme it replaced
  (`Rng::named`) is shown to fail. A plan's size, traits and numbers have names unique across
  the three tables (a test), so no two share a stream.
- **Levels**: only `near` (the specimen's triangle budget) is built; `mid`, `crowd` and `far`
  are refused (`not_built`) until the plans whose surfaces the modeller can reduce (S1 on)
  write them as the recipe's LODs.
- **A scatter item by kind** (A.2): `{"kind": NAME, "variants": N}`, at most 32 variants, each
  its own specimen; the kind is read from the recipe's folder (`<NAME>.kind.json`, its base
  beside it) and counts as an include for hot reload. The variant's seed is folded into a
  recipe's range (below 2^53: found by its test, a full 64-bit seed was refused by the written
  recipe); a build writes each variant once a pass over its parts (twice with its coarse pass),
  the same text each time.
- **The name index** is `crates/specula/src/catalog_names.rs`: a `Source` per list (`Shapes`,
  `Kinds`); the project's catalogue (lane `m6-formae`) plugs in as a third `Source` in
  `sources()` when it merges. `formae_get`'s refusal names the nearest kinds, and `exemplar_*`
  refusals the nearest names of both lists with the call that shows each. `exemplar_list`'s
  first answer names the shape library's call and count on its second line. `formae_list`'s
  first answer does **not** name the kinds: one more line puts it over its 3 KB and cuts the
  shape names it shows today (its test `index_holds_any_table` says so); the orientation an
  agent is given unasked (lane `m6-formae`) names every catalogue.
- **The tools are in the kit `make_asset`** (`toolkits.rs`): `exemplar_list`, `exemplar_get`
  and `exemplar_take` in its `more`, and its steps name `exemplar_list` beside `formae_list`.
- **A specimen's seed**: a spawn's or a build's is the model library's, 0 to 1,000,000;
  `exemplar_get` takes any seed a specimen is written with, 0 to 2^53 - 1, so a scatter's
  variant seeds (folded to 53 bits) can be previewed. `expand` refuses a larger seed: a recipe's
  JSON cannot hold it exactly. Past 1,000,000 the preview's `use` offers no spawn or build (they
  would make another specimen): it says why, and that the specimen's own recipe (`full: true`)
  saved by `project_write` builds that one. **A kind's name is its file's**: `x.kind.json` holds
  the kind `x`, or the project's checks, the build and a scatter item refuse it
  (`name_not_file`, naming both); a kind whose base is itself is `base_cycle`.
- **The catalogue's rows** carry each number's value at the kind's mean, its range over seeds
  (the reach) and its unit on one line, and the scatter snippet beside the spawn and build ones.
- **Not in S0**: the `footfalls` and `stride` checks (stage Q), and the checks of form and motion
  a copy's `taken` will carry (the stages that make them).

**Stage T, the first four slices (branch `m6-arbor`): what exists.** Whole: every kind the plan accepts builds with no open edge (the soundness search, 100 accepted kinds each, 40 built: from seed 17 in every test run, and from ten more seeds in an ignored test run by hand, `the_search_holds_from_ten_more_seeds`, which passed at `39867054` on 2026-12-11 in 117 s with the bend rule in); looked at once in the engine before the fourth slice (`C:/lv/lanes/arbor/4/picture-check-1.md`: the spruce "a telegraph pole with crossarms" from the side), the fourth slice not yet looked at; not yet reviewed.

- **The generator** `generate: {"op": "tree", ...}` (`specula_model::tree`, its recipe glue in
  `recipe/procgen/arbor.rs`): height, `dbh` (the trunk's diameter at 1.3 m, or a third of the
  height under 3.9 m), the crown's depth and radius and outline (`ellipsoid`, `dome`, `cone`,
  `column`), up to three `orders` (each a total `count` spread over the order below by length;
  `angle` from the parent, `angle_top` for the first order at the crown's top; `length`;
  `aim` and `pull`, the tropism: degrees from straight up each segment turns toward, and by
  what share; `divergence`, the phyllotaxis; `whorl`), the pipe exponent, a lean, the jitter of
  every angle, `flare` and `flare_height` (the root flare), `leaves {cards, size}` and
  `materials {bark, leaf}`. **The first order runs whorl to whorl from the crown's base to its
  top**: the lowest within a quarter of a spacing above the base, the bare leader above the
  highest at most one spacing; its angle and its `aim` each run from the order's at the base to
  `angle_top` and `aim_top` at the top (a spruce's low whorls droop). **The crown's shape is one
  function**, the outline's profile: a first-order branch reaches `length` of the way to the
  envelope, of radius `crown_radius · profile(t)` at a share `t` of the crown (a cone's `1 - t`).
  **Foliage is seen from every side**: cards come in sprays of three crossed square to one
  another, their normals' sum straight up, so a spray shows at least a third of its cards'
  area from any direction and `√2/3` from any bearing level with it; the library's trees
  cover at least 0.75 of their crowns' silhouettes from eight bearings at five seeds (a test
  holds it), and the spruce's silhouette, averaged over the bearings, narrows tenth by tenth
  from its crown's base to its top. **The trunk meets the ground in a flare**: `1 + flare`
  wider at the ground as `(1 - y/h)³` over `flare_height` (at most three quarters of breast
  height), with two to five buttress lobes by the seed (two on a trunk of fewer than twelve sides:
  at most a quarter of the sides); the trunk's sides are by its foot's
  girth (one every 6 cm, 10 to 32) and its foot is sunk so the lean takes its highest point to
  the ground. **Radii are the pipe
  model's**: every branch carries its own foliage as four pipes and its children's, `r^Δ` past
  each ring the sum of what it carries; the trunk at breast height is the `dbh` given and every
  other radius follows. **Closed**: each branch a closed tube starting on its parent's axis, at
  most 0.85 of what its parent's polygon holds there (a child the rule makes thicker is thinned
  with everything it carries, `clamped`); the wood is closed shells that cross, never share a
  face, and the model's `open_edges` is the cards' own (four a card). **Not welded across its
  tubes**: no two tubes and no two cards share a point, so the wood and the cards are meshed
  with the exact weld only (`Weld::Exact`; the finalize's 10 µm grid joined two tubes of the
  soundness search's random_370 16 µm apart along an edge and opened them), and the branches of
  one whorl start their rings a golden share of a side round from each other (two that leave a
  point alike, level at one angle and radius, would share their rings' top and bottom points and
  their caps a diagonal: a test builds such a whorl; random_524, whose points the grid weld
  joined, were near, not the same, and needs it no longer). **Pruned where the mesh is too
  fine**: a branch is left off, with all it would carry, when its rule makes it shorter than
  0.5 mm or a thousandth of the height (`short`), when it starts within 0.1 mm of the branch
  before it on its parent (`crowded`: the two would lie in one another's surface), or when its
  radius where it leaves is under 0.1 mm (`thin`, the mesh's least ring; a ring further along a
  kept branch is built at it, `floored`), or when at one of its rings its bend could bring the
  next ring so near on the inside of the bend that a triangle between them is under four times
  the modeller's least (1e-10 m², under which a weld drops it and opens the tube: `bent`, a
  short, thick branch turning hard; the search's random_462, whose rings met within 1e-7 m; the
  bound, derived in `tree::least_band_area`, asks each segment to be longer than
  `(M A / (r sin(π/n)) + r' sin φ) / cos a` at both its rings, about `r tan φ` with no margin,
  and the trunk, straight, always holds it); the build's stat line says each (`pruned`), and the
  cards are all built on what is kept. The trunk is never pruned: a `dbh` under 0.2 mm is
  refused by name, and the ranges are clamped to game-realistic tree sizes (`height` 0.05 to 60 m,
  `dbh` 0.001 to 6 m, `crown_depth` and `crown_radius` 0.001 to 60 m, `flare_height` 0 to 60 m)
  with a slenderness ceiling (`height / dbh <= 250`, refused by name as `dbh`) so extreme thin
  poles at tall heights never approach `f32` weld precision. A
  leaning tree's foot is sunk so the lean takes its highest point to the ground; a branch
  the lean takes below the ground raises the rest by as much. **Counted
  before it is built**, as ceilings (exact where nothing is pruned): at most 96, 512 and 1,024
  branches by order and 4,096 cards,
  57,856 triangles at their most, under its ceiling of 60,000; the work is counted by vertex
  and envelope test and refused past what the build has left. **No levels of its own**: the
  modeller's simplification makes the recipe's LODs as for any mesh (not tuned for a tree). A
  tree ignores the recipe's `coarse` (its glue never reads it: the branches are the same at every
  level), so its first level of detail comes from clustering, as the others do.
  **The exact weld holds only until a part operation welds again** (review rev-arbor/1, finding
  8, measured at `9f47da2b`, before the bend rule): a part's `mirror` welds the halves at 1e-5 m
  and can join two tubes' points and open the wood (random_370 under `{"op": "mirror", "axis":
  "x"}`: 4 open edges), and a `scale` that takes triangles under the modeller's least (1e-10 m²)
  drops them (random_370 scaled by 0.01 kept 220 of its 1,410 triangles; that build was closed, but nothing promises it). Neither is
  refused: a tree is mirrored or scaled small at that risk.
- **The plan** `tree` (`plans/tree.rs`): the size is the trunk's diameter at breast height,
  the number research E1's allometry is given against; a kind's height and crown radius are
  its curve's value at the kind's mean size with the curve's exponent (`ln y = a + α ln d`:
  Pretzsch et al. 2015), the crown's depth a crown ratio of the height (same exponent). Thirty-three
  numbers (`aim_1_top`, `flare` and `flare_height` the fourth slice's); counts, angles and shares have exponent 0, so one a kind leaves out is the plan's
  default in its own unit (a spruce's: 84° at the crown's base, five to a whorl); the library's
  trees set each by its mean all the same (a test holds it). The ranges are the generator's own limits (a test holds them inside it).
  **Two relations**, `crown_within_height` and `trunk_holds_height` (`height <= 250 · trunk_diameter`);
  that a child is thinner than its parent is the
  generator's pipe rule, not a number's. A trait, `crown`, moves the crown's radius and depth
  together. Options `crown_shape`, `orders`, `foliage` (`broad`, `needles`), `season` (`leaf`,
  `bare`). The leaf mask is a texture graph the plan writes into the recipe (`textures`): broad
  leaves as the cells of a tiling Worley noise, needles as broken bent stripes, at a repeat of
  five leaf lengths. It is the engine's own outline, not the shape library's leaf form: the
  modeller's texture graphs take no plane figure. A tree's recipe has the category `tree`.
- **Three kinds** (`exemplaria/tree/`): `pedunculate_oak` (Q. robur, a dome), `silver_birch`
  (B. pendula, an ellipsoid, hanging twigs), `norway_spruce` (P. abies, a cone of twenty whorls of four,
  the low ones drooping, needle sprays). **All three are open-grown** (the owner, 2026-11-28:
  "Open grown will do"; no number moves them toward a stand): each height is S6's 5% quantile
  curve itself and each crown radius S6's 95% quantile curve itself (Pretzsch et al. 2015,
  Tables 4 and 2), which research E1 reads as the open-grown ends (section 4, caveat 3), so
  18.5, 46.9 and 62.1 times their trunks' diameters at their means; the open-grown crown
  ratios 0.75, 0.83 and 0.92 are the engine's own (E1 has none; Westfall et al. 2019's 0.60,
  0.58 and 0.61 are stand-grown, S24). (Before the fourth slice the heights and crowns were the
  engine's medians from those quantiles, times or divided by 1.39.) The flares are the engine's
  own fits to Wharton 1984's stump against DBH at 1 ft (E2 7a: 1.14, 1.07 and 1.15 at the
  kinds' DBH), the lobes' three to five from Wang et al. 2025 (E2 7b, tropical; two where the trunk has fewer than twelve sides), the spruce's branch angle from Budeanu et al. 2012
  (S11), divergence angles from Okabe 2015 and ABOP (S13, S2), the pipe exponent from ABOP and
  Eloy 2011 (S2, S5), leaf and needle lengths from Flora of North America (E2 §3). Branch counts,
  every other angle, tropism, lean and the cards are the engine's own, each with its anchor: no
  measured branch angle by order exists for these species (E1 §5, R7-2I Q40).

**Stage M's first slice: `wheeled`, `mechanism`, `rolling`** (lane `m6-machina`). What it built,
beyond the code's own notes (`plans/wheeled.rs`, `gen/mechanism.rs`):

- **The plan `wheeled`**: a hull above the wheels (its underside above the tyres' tops), a frame
  `0.2 × track` wide between them carrying the axles, and on the hull a glass cabin, a walled bed,
  a cab before a walled bed, or nothing (option `top`); `axles` `two`, `three` (a rear tandem) or
  `four` (a front pair that both steer, and a rear tandem); `steering` `front` or `none`. An
  option's value is a name (a lowercase letter first), so the axle counts are words. Its parts
  are boxes and the modeller's cylinders, each closed, on one bone; a cylinder is laid along X by
  three ops (turned half a side about its axis, so a vertex is at its bottom and the wheel stands
  on it; laid down; moved). **Eight relations**, each of two or three numbers; one bounds a
  constraint that is not linear (a steered wheel sweeps a circle of `√(r² + w²/4)`, held by
  `r + w/2`), and one holds the generator's own condition (the turn's centre outside the inner
  wheel at a lock of at most 45°: the wheelbase more than half the track). **The relations hold
  every axle count at once** (a plan's relations do not read its options): a two-axle kind's
  `axle_spread` is unused and set inside its wheels' room. Three numbers have exponent 0 (two
  ratios of the cabin, the steering's lock in degrees): a kind sets them by `mean`, since a share
  is of the size. **Suspension: none**: J22-4 gives ride frequencies and damping, and R7-6 item
  19 the 2021 F-150 Raptor's travel (14.0 in front, 15.0 in rear), the off-road class's only; no
  travel of a car, a cart or a lorry is delivered. **The car is one car** (review rev-machina/2,
  finding 5): the Corolla hatchback's wheelbase, overhangs, front track (1,530 mm), width (1,790
  mm) and roof (1,460 mm, so `cabin_height` 0.476), Toyota's published specification, a named
  car, as filed in R7-2G (Q29, Q33), with a lock of 35.38° (inner 41.8°, outer 30.50° against
  Q29's 30.5°, a path of 5.20 m); the small class's average track (1.446 m, J22-1) is a
  comparison. **The truck stands on the Isuzu NRR EV's filed front track** (65.6 in, 1.66624 m;
  finding 6) on the engine's own 0.43 m wheel, the largest round radius whose frame clears the
  wheels on that track at the kind's spreads (`frame_clears_wheels` holds to 0.4387 m), with a
  lock of 41.37° (inner 46.5°, outer 37.11° against Q29's 37.1°).
- **The plan's recipe category** (`Plan::category`, `creature` by default): a machine's is
  `machine`. A new project's style gains the role `tyre` (`scaffold.rs`, one word in its
  `"roles"` line), so every plan role resolves in it.
- **The generator `mechanism`** (in `specula-anim`; it takes the clip's loop mode, as `keys`
  does): wheels about model X by `distance · t / duration / radius` (one turn of the first wheel
  a loop by default; a loop whose wheels would not each turn whole is refused with the distance
  that loops), knuckles about Y by Ackermann's geometry toward one centre on the rear group's
  middle line, lock to lock; a clip either steers or travels (a turn's root moves on a curve,
  which a clip's straight `distance` cannot say).
- **The check `rolling`** (`checks::check_rolling`): each `wheel*` bone's rim point touching the
  ground, its speed against the ground the clip travels, in the ground plane (the contact point's
  upward acceleration is not slip), at every frame from the clip sampled ε either side (ε =
  min(dt/4, 1 ms)). **The slip at a frame is `v_hub + ω × (c − hub)`** (the lead's decision
  after review rev-machina/3; built, not reviewed): `v_hub` the hub's displacement over the
  interval divided by it, in f64 from differences taken before any travel is added; `c − hub`
  the lever to the contact point at the frame's own pose (r straight below the hub, as built:
  wrong for a leaning wheel, review rev-machina/4, finding 7; D4 of "The rolling check's
  limit", below, takes the rim's lowest point); ω the
  wheel's angular velocity from its model rotation's change across the interval, the axis and
  angle of `R₁R₀ᵀ` over the interval (each rotation the bone's matrix made orthonormal from its
  columns, exact for a bone scaled along its own axes), which is exact for a constant ω at any
  ε. Before it, the check followed a rim point across the interval, whose path on an exact roll
  has a third-order term: it read v(ωε)²/6 whatever the keying and failed exact rolls past
  110 rad/s (a 0.3 m wheel at 40 m/s read 11.9 cm/s against 8; the generator's own roll of a
  5 cm wheel in 0.05 s at 960 keys a second, 1.64 against 1.26). ω read so holds while the
  wheel turns under half a turn across the interval (ω < 1,571 rad/s at ε = 1 ms): the check
  bounds, at every frame, what the rotation tracks of the wheel and of every bone above it can
  turn across the interval (`Keys::turned_at_most`: exact for nlerp, the jumps of `step`, a
  bound from the curve's derivative for `cubic`), and a wheel whose bound reaches half a turn is
  not judged: named in `skipped`, left out of `wheels_checked`, counted in `wheels_too_fast`.
  Where no wheel is judged and some are too fast, the `rolling` line is still given and fails:
  the fastest wheel's bound in rad/s against the most the check reads, π / 2ε, with
  `wheels_checked` 0 and `wheels_too_fast` in its detail (machina/8; before it the line was left
  out). **Its limit is a slip ratio, at the frame it is measured** (the lead's decision of
  2026-12-11): at each frame and for each wheel, the greater of the floor
  `[motion] rolling_cm_s` (1 cm/s by default) and `[motion] rolling_ratio` (0.002 by default,
  0 to 1) times that wheel's hub's ground speed at that frame (`|v_hub|` in the ground plane,
  with an in-place clip's travel added as the clip declares it: its `distance` over its
  `duration`, the only speed an in-place clip gives, so an in-place roll that stops and goes is
  read as if its travel were even, and fails; or carried in the root of a clip with root
  motion), **raised by what the pose's single precision cannot tell**: `2 ulp / (t₁ − t₀)`, ulp
  the step of an f32 at the largest coordinate of the root's or the hub's translation at the two
  samples (each within a step of the exact one; over the interval 2ε that is `ulp / ε`: 6.1
  cm/s at 1,000 m, 0.006 cm/s for hubs within 1 m, twice that at the clip's first and last
  frame, where the difference is one-sided: up to 0.0125 cm/s there, the bound the test holds,
  not a hundredth of the floor everywhere). The term counts the translations only, not the
  rotation's own single precision (below, the plan's corner). **As built, and replaced when the
  items of "The rolling check's limit" (below) are coded:** that term counts a hub's coordinates
  even where nothing on its chain moves it, so a real slide passes on an in-place rig far from
  the origin (1.5 cm/s at z 255 m, 50 cm/s at 10 km; review rev-machina/4, finding 3), and
  nothing allows for the rotation's rounding, so exact rolls the `mechanism` generator makes on
  wheels of 100 to 400 m fail (finding 1). An in-place clip reads the same wherever its travel
  would take it; with root motion a wheel far from the origin reads as one near it up to that
  term, and a note says so when it passes the floor ("the root is N m from the origin: a slip
  under X cm/s cannot be told; keep a clip's root near its origin"). The check is the worst
  frame by its slip over its limit, reported as that frame's slip in cm/s with that frame's
  limit; the detail gives `hub_speed_cm_s` there, `ratio`, `limit_by_ratio` (1 when the ratio,
  not the floor, set it), `floor_cm_s` and `precision_cm_s`. **Why a ratio:** vehicle dynamics
  judges a tyre's slip as a share of its speed, and what an exact roll keyed 48 times a turn
  reads (its keys' own slip, and on a large rim the pose's single precision) grows with the
  speed: so a floor alone failed exact fast rolls of large wheels (a 2 m wheel at Froude 20
  reads 1.12 cm/s); 0.002 is a fifth of one per cent, under a free-rolling tyre's slip.
  **Why at the frame:** a stop-and-go roll is fast only where it goes. **The floor** is for
  slow rolls and a wheel at rest (one turning on the spot fails by it). **Measured 2026-12-11,
  after the change** (exact rolls at 48 keys a turn, the check's slip against its limit, the
  share of the hub's speed in brackets): the library kinds at Froude 2, 8 and 20 at most 0.26
  of it (the truck at Froude 8, 0.30 against 1.17 cm/s, 0.00052; at Froude 20 0.37 against
  1.85, 0.00040; the cart 0.00029 to 0.00057, the car 0.00036 to 0.00060); bare rigs on wheels
  of 20 cm, 2 m and 20 m read 0.00029 to 0.00057, 0.00057 to 0.00066 and 0.00066 to 0.00076 of
  their speed, at most 0.35 of the limit (the 20 m wheel at Froude 2, 1.50 against 4.34, of
  which 0.38 is the precision term; the 2 m wheel at Froude 20, 1.12 against 4.01); wheels of
  3 mm, 1.5 cm and 5 cm at most 0.042 of it (their rolls last 0.05 to 0.32 s and are read at 3
  to 20 frames: a roll shorter than about twenty frames, a third of a second at the check's
  60 a second, is read at few frames, and a small wheel's worst frame may fall between them; the
  answer does not say how many frames it read). The share is not one figure whatever the wheel,
  and it was not measured to fall as one over the square of the keys. The plan's own corner, a
  20 m wheel at Froude 0.01 (a 60 s roll, 1,800 keys a turn), read 0.534 cm/s against 1.381 in
  machina/8's run (0.39 of its limit, 0.53 of the floor; 0.0025 of its 2.09 m/s, over the ratio;
  it passes by the floor and the translations' precision term, 0.38 cm/s with its hubs 60 m out);
  0.534 is the plan's roll as it loops, and the same roll played `once` reads 0.443 (machina/9,
  item 10: 0.53368 cm/s at 14.875 s looped, 0.44295 at 18.65 s once; the re-check's 0.4429 was
  the `once` roll). Read in f64 from the stored keys (rev-machina/5), the corner reads 0.0632
  cm/s with the generator's keys as they are, 0.0099 with its keys rounded once from f64, and
  0.0177 with those keys and today's seam (a loop's last key set to its first). (The other
  figures of this paragraph were read through the engine's f32 player, as the check reads
  today; they are taken again when it reads in f64, item 8 of "The rolling check's limit".) **It is
  the pose's rounding of the rotation, measured** (machina/8, 2026-12-11): read over 2, 4 and
  8 times the check's interval the corner reads 0.242, 0.127 and 0.081 cm/s, falling with the
  interval as a rounding error does, while the same keys sampled and compared in f64 read
  0.063 cm/s at every interval (the clip's own slip: constant with the interval, so an error of
  the keys and not of the sampling; the derivation below reads it as the generator's wheel angle
  computed in single precision, which can be off by about 3|θ| u₃₂ a key, a reading not measured
  as such). The precision term does not count the rotation's rounding. **The derivation owed for
  it is written below** ("The rolling check's limit", not yet reviewed): no sound term for the
  f32 player is tight enough for the plan's 20 m wheel, so the check reads the pose in f64 from
  the stored keys, and its limit allows for the keys' own rounding alone. Exact rolls of fast wheels read under a
  tenth of their limit: 0.3 m wheels at 40 and 33.34 m/s 0.009 and 0.007 in place (0.021 and
  0.016 carried in the root), a toy car's 2 cm wheels at 3 m/s 0.006, the generator's 5 cm
  roll at 960 a second 0.013; the cubic stop-and-go bursts to 30 and 40 m/s that failed, 0.52
  against 6.03 and 0.06 against 8.08. **History:** a share of the clip's mean ground speed
  stood in for under-keying and failed an exact stop-and-go roll (review rev-machina/2,
  findings 1 and 2), and was removed when the plan keyed its roll by the turn; the floor alone
  that followed failed exact large fast wheels; the rim point followed across the interval
  failed exact fast ones (review rev-machina/3, finding 1). **A roll keyed under about 48 keys a turn slips between its
  keys as it is played** (the wheel's angle is a cubic through its keys, which leaves the exact
  angle between them), and the check reads that slip; the answer's detail says why a roll fails:
  `keys_per_turn_least`, over the wheels judged, the least of a wheel's keys over the turns it
  makes (its own rotation track's key intervals over the angle turned from key to key, the
  shorter way round; a wheel that turns less than a thousandth of a turn is left out, and with
  none turning the field is not given), beside `ground_speed_cm_s` (the clip's `distance` over
  its `duration`, whether the root carries it or the clip travels in place) and `floor_cm_s`.
  **The plan keys its roll by the turn**: the roll is one turn of every wheel (they share one
  radius), and where the anim library's default (48 keys a clip, at least 30 and at most 120 a
  second) would key it under 48 times, a roll shorter than 0.4 s, the clip says its `rate`
  (48 over its duration, rounded up); the shortest roll, 0.05 s, is keyed 960 times a second,
  which is the anim library's most for a generator's `rate` (it was 120, with no reason stated
  since the first generator; what bounds the work is the 24,000 frames × bones a clip, and the
  clip format has no rate of its own); at the old keying a 5 cm cart wheel at Froude 20 read
  2.60 cm/s (12 keys a turn) and a 1.5 cm one 4.11 (7). A `mechanism` spec with no `rate`
  is keyed the same way for its fastest wheel (`gen::keys_a_turn_rate`; the plan, which does not
  depend on the anim library, keeps its own `keys_a_turn_rate` for one turn and copies of the
  three rates; the two functions agree: both round up to a ten-thousandth, the plan's by the
  ratio's step, 10⁻⁴; the test `every_roll_the_plan_writes_is_keyed_48_times_a_turn`
  (`src/tests_wheeled.rs`) holds the copied rates equal, every roll the plan writes keyed 48
  times a turn, and the two functions equal at 6,095 durations, 0.05 to 0.5999 s by 10⁻⁴ and 0.6
  to 60 s by tenths; the re-check found no difference over 3,501 more; the plan's doc comment,
  which says they round differently, is corrected with item 8 below), at most 960 a second (as
  built, the key count is the duration times the rate *rounded*, which keyed 10.005 turns in 2 s
  47.976 times a turn, and the default is not held under the track's and the work's limits, so
  specs with no `rate` can be refused by a `rate` they never set: D5 below), and where that
  holds it under 48 a turn the clip carries a note (`Clip::notes`, not in
  the clip's JSON) that reaches an agent only through `rolling`, which repeats it in its notes on
  a rig with wheels (**false until build item 4** of "The rolling check's limit": the engine's
  `anim_check` keeps only a clip's check lines and drops its notes and `skipped`,
  `crates/specula/src/anim_tools/anim_steps.rs:127`, so through the engine neither this note nor
  the names of wheels not judged reach an agent; re-check rev-machina/4, finding 4) (review
  rev-machina/3, finding 3: 10 turns in 2 s
  were keyed 6 times a turn and slid 41 cm/s); a `rate` that would make more keys than a track
  holds (8,192) is refused at the spec, by `rate` and the duration. It is one of `CHECKS` (so
  `[motion.allow]` can exempt it), and `check_clip` runs it on every clip of a rig with wheels,
  so the engine's checks run it too. **A rig without wheels gets no `rolling` line at all**,
  neither run nor skipped, where the lead's decision of 2026-11-28 said "reported as not
  applicable": a skipped line would have changed every existing clip's verdict (to "checks OK,
  skipped: rolling" on film sheets and in tool answers), so the lead accepted it as built
  (2026-12-10); the Sepulcra test holds that every check that applies runs there. A wheel that
  cannot be followed (its matrix has no inverse) is named in `skipped` and left out of
  `wheels_checked`. Every library kind, the cart on wheels of 1.5 to 5 cm and bare rigs on
  wheels of 3 mm to 20 m roll under half their limit up to Froude 20; a slide of 3 cm/s at
  Froude 20 fails the cart, the car and the truck, one of 1.5 cm/s at a walking pace fails by
  the floor, and an exact stop-and-go roll passes. The foot-sliding check does
  not hold a wheel: it measures a foot bone's head, which on a wheel is the hub, moving at the
  ground speed.
- **Tests** (`src/tests_wheeled.rs`, `tests/wheeled.rs`): every number at its least and at its
  most in all 24 layouts; each relation one step inside its edge (built) and two outside (refused,
  named; at the edges the lock is 45° and, for the two relations that keep steered wheels apart,
  the wheels are wider than their radius, where a turned wheel sweeps nearly to the bound);
  1,000 random accepted kinds drawn 100 times each and 400 built at three seeds (closed, of their
  parts' volume, no two flat faces in one plane, inside the bounds the parts say, each wheel's
  centre its radius up, its anims loaded by the anim library, and no wheel's vertex inside
  another part, each posed by its own bone, over the steer clip at nine times and the roll at
  three: the same at every limit, edge and library kind); a roll the anim library would not
  generate (more than its 24,000 frames × bones a clip) is shortened to the longest it does, and
  its note says so; the library kinds at 32 seeds; along the path, each library kind at eight
  seeds rolls (every wheel), steers by Ackermann at the lock toward a centre computed from the
  rig's own unsteered wheels (never the plan's fact), passes no wheel through another part over
  either clip, and passes the anim checks that apply, `rolling` among them.

#### The rolling check's limit

A derivation, written 2026-12-11 from review rev-machina/4 (findings 1, 3, 5, 6 and 7) and the
lead's decisions D1 to D5; **text, not built**. Reviewed as text by rev-machina/5 ("code from it
after these named changes to the text": its findings F1 to F6), and brought in line with that
review and the lead's decisions on it the same day (machina/11); that fix round is not
re-reviewed (see the end). Until its items (at the end) are coded, the bullets above say what is
built.

**What the check reads today.** At each frame t it poses the rig three times, at t and at
t₀ = t − ε, t₁ = t + ε (clamped to the clip, so `span = t₁ − t₀` is 2ε inside and ε at the two
ends), through the engine's own player in single precision: `Keys::sample` (step: the stored
key, not normalised; linear: nlerp, `a + (b − a)u` then `qnorm`; cubic: Hermite with
Catmull–Rom tangents over the neighbouring keys, wrapped on a closed loop, then `qnorm`; `u` in
f32), `blend::sample` (the rest's rotation times the sampled one by `qmul`, the rest's
translation plus the sampled one, in f32) and `Skeleton::model_space` (f32 affines composed down
the chain, each local one from `qcols` of its quaternion). Then, in f64 from those f32 entries:
each wheel's rotation made orthonormal from its matrix's columns, ω from `R₁R₀ᵀ`
(`atan2_f64`), the hub's velocity from its two translations plus an in-place clip's declared
travel, and the slip `v_hub + ω × (c − hub)` in the ground plane with `c − hub = (0, −r, 0)`. The
limit is the **greater** of the floor and the ratio times the hub's ground speed, **plus**
`2 ulp(X)/span`, X the largest |coordinate| of the root's or the hub's translation at the two
samples.

Symbols used below: `u₃₂ = 2⁻²⁴` (an f32's unit roundoff) and `ε₃₂ = 2⁻²³ ≈ 1.19 × 10⁻⁷`
(read as an angle in radians, it is the most a unit quaternion rounded once per component can
turn its rotation: the rounding moves the quaternion by at most `u₃₂`, and a rotation turns
twice its quaternion's arc). C is the wheel's chain: its bones from the root down to the wheel
b, k + 1 of them. r (m) is the wheel's rest head height, its radius. Speeds are in cm/s.

**D1 as worded is refuted for the pose the check reads today; what holds is a reading in f64,
and the lead has adopted it.** No derivable sound term for the f32 player is tight enough for the
plan's 20 m wheel. The plan's
slowest 20 m roll goes 2.09 m/s (one turn in the anim library's longest clip, 60 s), so a slide
of 1% is 2.09 cm/s. The player's rounding alone reads about 0.45 to 0.52 cm/s on a 20 m wheel
(rev-machina/4, section G: 4.4 ε₃₂ across the interval), and it can lower a slide's reading as
well as raise it. So the slide fails surely only under a term below 2.09 − 1 − 0.52 = 0.57
cm/s, while a sound term is at least the 0.52 measured: a window of 0.05 cm/s (0.52 to 0.57)
exists, and no term derived falls in it (rev-machina/5). The term derived for the player (below,
for the record) is 2.6 cm/s there: under it a 1% slide on the plan's 20 m wheels passes below
about 4.4 m/s (Froude 0.1). What holds: **the check reads each sample's chain in f64 from the
stored f32 keys and the stored rest, taking every branch the player takes, and its limit allows
for the keys' own rounding only.** That rounding is what the stored numbers cannot resolve; the
player's own rounding moves a 20 m rim by at most about 26 µm a sample (10.7 ε₃₂), which no one
sees, and the check need not read the pose through it. The rest of D1 then holds: every exact
roll of the re-check's table passes with a stated margin, and a 1% slide fails across the plan's
20 m wheels. This is a change of reading, not only a term; **the lead adopted it** (2026-12-11)
after rev-machina/5 found it sound with an f64 sampler of its own, written from this text and
not from the lane's functions: 0 of 36,000 random windows over the bound (chains of 1 and 2
bones, linear and cubic, keys up to 160° apart; the worst error 0.52 of `g(T)Θ`, 0.57 with
bake's second rounding), 0 of 32 synthetic exact rolls over it (the worst 0.58), and a 1% slide
on the plan's 20 m wheels failing at 2.09, 4.43, 19.8 and 62.6 m/s by at least 2.0 times its
limit. Said beside it, as the review words them:

- (a) **It holds for keys rounded once** (the condition below). Today's generator breaks that
  in three places, which build item 2 mends.
- (b) **The player's own rounding is a measured figure, reported and never a gate**
  (`player_rotation_cm_s`, D3): through the f32 player the slip reads 0.43 to 0.52 cm/s off the
  f64 reading at r 20 m, up to 6.0 cm/s at r 1000 m, and 16 cm/s at 125 m/s (rev-machina/5). As a
  rim error that is at most 0.25 mm a sample, about 2.5 × 10⁻⁷ of r: not visible at a wheel's own
  scale at any radius the generator allows.
- (c) **Today's translation term, `2 ulp(X)/span`, is the player's derived translation
  figure**, and is kept under that name (`player_translation_cm_s`, D3), with its note.

**D1: the rotation term.** The f64 reading: `Keys::sample_f64` does what `Keys::sample` does with
the same decisions taken in f32 (which key interval, `u ≤ 0`, the ends, which hemisphere
`qalign` picks), and the arithmetic after them in f64 (u from the f32 times, the blend, the
tangents as `Keys::cubic_coefficients` already takes them, the normalisation); the chain's local
transforms as `blend::sample` makes them (rest times sample, rest plus sample, rest scale times
sample) and their composition, in f64. **The hemisphere test is the f32 `qdot` in the player's
own order**, `a₀b₀ + a₁b₁ + a₂b₂ + a₃b₃` summed left to right in f32 (`math.rs:50`; `qalign`,
`math.rs:77`, flips where it is under 0), never a dot taken in f64: for keys about 180° apart
the two can disagree, and the f64 reading would then interpolate the other way round. **Where
the player returns a stored key as it is, the f64 reading normalises it** (a stated divergence:
it changes the key's length, not the rotation it stands for): a track of one key, a time at or
before the first key or NaN (`clip.rs:154`), at or after the last (`:157`), `u ≤ 0` (`:163`),
and a step track (`:168`). The f64 arithmetic is then of the order of 10⁻¹⁴ rad a bone, and
what is left is the keys. **The stored keys are the exact values rounded once per component**: a
rotation key turns at most ε₃₂ from the exact one, a translation key's component is within half
a step (`½ ulp`) of the exact one. This is a condition on what made the clip; it holds for any
key written once from an f64 value, and for the `mechanism` generator only from build item 2 on
(below). **A clip's values are computed at its stored f32 key times**, a requirement on clips
as the rounding once is: a value computed for another instant than its stored time is slip as
stored (an in-place clip cannot represent the difference), and the check needs no term for it
(rev-machina/5); the generator meets it from item 2, which takes every angle from the stored
time.

**Rounded once is false for the generator's keys today, and the term is then exceeded**
(rev-machina/5, F1). Three places round a second time: bake runs `qnorm` in f32 on every
rotation key (`gen/mod.rs:722`); a loop's last key is set to its first (`gen/mod.rs:686-688`)
while the exact angle there, `d_f32/r_f32`, is not 2πN, a second rounding at the seam; and the
knuckles (`ackermann`, `gen/mechanism.rs:141`) and wobbles (`qaxis`, `gen/mod.rs:435`) key the
rotations above a wheel in f32. Measured with item 2 simulated (keys rounded once from f64) and
the seam left, one-turn loops of 10 s:

| r | slip (cm/s) | P_rot (cm/s) | over the term |
|---|---|---|---|
| 20 m | 0.0376 | 0.0295 | 1.27× |
| 50 m | 0.0817 | 0.0738 | 1.11× |
| 100 m | 0.1634 | 0.1476 | 1.11× |
| 150 m | 0.2948 | 0.2214 | 1.33× |
| 159 m | 0.2707 | 0.2346 | 1.15× |

They pass only by the 1 cm/s floor (at most 0.05 of the limit). The generator as it is reads 2 to
6 times `P_rot` (0.247 against 0.072 cm/s at r 50 m and 5 m/s; 0.51 against 0.23 at r 159 m in a
loop). So **build item 2** keys every rotation the generator writes (wheel, knuckle, wobble) from
f64, rounded once; bake's f32 `qnorm` is bypassed for a key already unit by the parser's own
rule, `|l² − 1| ≤ 10⁻⁶` with `l² = x² + y² + z² + w²` summed in that order in f32
(`clip.rs:659-664`: such a key keeps its bits through a load, and bake then applies only
`qalign`'s sign flip, which is exact); and a loop takes its angle from its whole turns,
`θ = 2πN · t/duration`, so that the exact angle at its last key is 2πN. The last key computed
in f64 and rounded once is not the first key in bits: sin(πN) in f64 is about 1.2 × 10⁻¹⁶, and
f32 keeps it. The seam's copy (`gen/mod.rs:686-688`) then overwrites the last key with the first,
and for odd N bake's `qalign` stores that as the first key's negation. The error this leaves is
that one residue, about 10⁻¹⁶ in one component, which is harmless (rev-machina/5's re-check, R3).
**Every bone's rotations are composed in f64 and rounded once** (R4): spin with a wobble on the
same bone, Ackermann with a wobble. Today that composition is `Frame::rot`, a `qmul` in f32
(`gen/mod.rs:196-198`). **`WHOLE` stays at 10⁻³
turns** (the lead, 2026-12-11; `gen/mechanism.rs:37`): a loop's declared distance may be off
whole turns by up to that much, and under this rule the difference is a real slip spread over
the clip, at most `10⁻³/N` of the speed (a tenth of 1% at one turn, less at more turns). The
check reads it as it is, where today it falls hidden in the seam's last key interval. Its
reading is about 0.0018 of v against the ratio's 0.002 of v: the turns' difference plus the
curve's own slip between keys, which is up to about 0.0008 of v at 48 keys a turn (re-check, R5).
Worked: a 0.3 m wheel making one turn in 0.05 s goes 37.7 m/s, and reads about 6.4 to 6.8 against
7.5 cm/s (0.0017 to 0.0018 of 3,770 cm/s: by those fractions, not measured at this setting; the
re-check's "about 6.1" is its measured worst share, 0.81, of 7.5). Measured by the re-check's probe (section G: closed cubic loops
with keys rounded once, turns off whole by ±0.999 × 10⁻³; r 0.02 to 150 m, N 1, 2, 3 and 10,
durations 0.05 to 60 s), the worst is 0.81 of the limit (N 1, 1.6 s, 49 keys). The only
failures are N 10 in 0.05 s: the 960-a-second cap holds them at 4.8 keys a turn, and they fail
as under-keyed, with their note. **D3's reported resolution is true for generated clips only from item 2 on**, so item 2
lands before the check's item (5) or with it; the generator's rolls pass the f64 check without
it (at most 0.23 of their limit), but by the floor.

The read angle across the interval is then wrong by at most Θ, the slip by at most P_rot:

    Θ     = (1 + 2×10⁻⁴ (k + 1)) [ Σ_i (ε₃₂/h_i)(D_i + 3 W_i T)  +  Σ_j ε₃₂ T  +  64 (k + 1) 2⁻⁵³ ]   (rad)
    P_rot = 100 [ r g(T) Θ / span  +  r |ω| (Σ_i ε₃₂ W_i / h_i) / cos λ ]                          (cm/s)

- i runs over the bones of C with a rotation track, j over the bones of C whose rest rotation is
  not the identity (none for a rig a recipe makes: `Skeleton::model_aligned`).
- `W_i` is the most `Σ |w_m(u)|` over u, and `W′_i` the most `Σ |dw_m/du|`, where the sample is
  `Σ w_m(u) k_m` over the keys `k_m` it reads: linear `w = (1 − u, u)`: W = 1, W′ = 2. Cubic:
  keys a, b and the neighbours p, n, with `w_a = h₀₀ − ρ₁h₁₁`, `w_b = h₀₁ + ρ₀h₁₀`,
  `w_p = −ρ₀h₁₀`, `w_n = ρ₁h₁₁`, `ρ₀ = Δk/(t_b − t_p) ≤ 1`, `ρ₁ = Δk/(t_n − t_a) ≤ 1`; h₀₀ and
  h₀₁ are not negative and sum to 1, and `h₁₀ + |h₁₁| = u(1 − u)`, so W ≤ 1 + 2·¼ = 1.5;
  `|h′₀₀| + |h′₀₁| = 12u(1 − u)` and `|h′₁₀| + |h′₁₁| = (1 − u)|3u − 1| + u|3u − 2|`, whose
  weighted sum is greatest at u = ½: W′ ≤ 3 + 1 = 4. Step: W = 1.
- `D_i` (no unit) bounds how much the keys' errors can change across the window: for linear and
  cubic, `min(W′_i Σ_s len_s/Δk_s, 2 W_i)` over the key intervals s the window [t₀, t₁]
  overlaps (len_s the overlap, Δk_s the interval's length in s; a window before the first key
  or after the last adds nothing). The first part integrates the error's derivative (the
  weights move at `w′/Δk` a second); the second is the error at each sample, twice. Step:
  2 when a key time lies in (t₀, t₁], else 0. A track with one key: 0.
- `h_i` is the least length of the unnormalised sample over the window: linear, over each
  interval, `√((1 + |a·b|)/2)` (the chord's midpoint; a and b its keys made unit); cubic, the
  least `m` that `Keys::turned_at_most` already finds (`|h(u_a)| − M(u_b − u_a)`); step, 1. A
  key's error turns the normalised sample by at most its own size over h. **A wheel any of whose
  chain's tracks has `h_i < 10⁻³` at a frame is read as too fast** and handled as today's
  half-turn case (named in `skipped`, counted in `wheels_too_fast`): there the normalisation
  is too ill-conditioned for a first-order bound (ε₃₂/h_i stays under 1.2 × 10⁻⁴).
- `T` (rad) is the bound the check already takes for its half-turn test: the sum of
  `turned_at_most` over C's rotation tracks across the interval (under π for a wheel judged).
  `3 W_i T` counts what turns the frame an error is read in: the bones above (the error is
  carried by their rotation), the quaternion's own turning (its error is read relative to it)
  and the conjugation `E₁ Δ E₀ᵀ` (an error at t₀ is turned by Δ). It is at most
  `4.5 ε₃₂ T` a track, a slip of at most 5.4 × 10⁻⁷ of r times the chain's turning rate `T/span`
  (for a wheel whose chain turns only itself, of the hub's speed: under 3 × 10⁻⁴ of the
  ratio). A turned rest is a constant factor in its bone's rotation: its own rounding only turns
  the axis ω is read about, `ε₃₂ T`.
- `g(T) = (T/2)/sin(T/2)` (1 at 0, π/2 at π): the logarithm of a rotation magnifies an error
  across its axis by at most this.
- The last part is the lever's direction (D4): the axle a is read from the wheel's rotation,
  which is off by at most `Σ ε₃₂ W_i / h_i` at a sample; the lowest point's direction moves by
  that over `cos λ` (λ the axle's tilt from level; at most 1/0.01, D4), a slip of
  `r |ω|` times it. For an upright wheel alone it is under 2 × 10⁻⁷ of `r |ω|`.
- `64 (k + 1) 2⁻⁵³` is the f64 arithmetic, counted generously (about 64 operations a bone), not
  derived operation by operation: under 10⁻¹² rad for a chain of a hundred bones.
- First order: what is dropped is products of two errors, and each sample's error is at most
  `1.5 ε₃₂/h ≤ 1.8 × 10⁻⁴` rad a bone (the condition on h); so **Θ's whole bracket, and P_trans's
  below, are multiplied by `1 + 2 × 10⁻⁴ (k + 1)`**, which covers them: the one formula is the
  one displayed, and the factor multiplies the f64 arithmetic's `64 (k + 1) 2⁻⁵³` too (that part
  is counted generously and needs no factor; it is inside the bracket only so that Θ is one
  formula). Also argued and not proved: the change of `1/|h_i|` across the window, which the
  bound takes at its least h and does not derive (small at dense keys; rev-machina/5).
- The term covers rotation and translation tracks. **A scale track on a bone of C above the
  wheel makes the wheel not judged** (the lead, on rev-machina/5's F3): it is named in `skipped`
  with the bone that carries the track, left out of `wheels_checked` and counted in
  `wheels_scaled_above`, as a too-fast wheel is counted in `wheels_too_fast` (D4 says what the
  line does when no wheel is judged). An uneven scale on a parent shears the wheel's frame, so
  the wheel drawn is an ellipse, for which rolling without slip is not defined; and the scale
  keys' rounding moves the orthonormalised rotation by about u₃₂ a sample, the order of all of
  P_rot, and the hub by `½ ulp(s) L`, which P_trans does not count (`mechanism`'s `wobble` with a
  `scale` can put such a track on any bone, `gen/mod.rs:437-440`). **The wheel's own scale track
  stays allowed:** the check reads a rotation as its matrix's columns made orthonormal
  (`orthonormal`, `checks.rs:1131-1143`: x normalised, y less its part along x and normalised,
  z = x × y), and a bone's own scale multiplies each column of its rotation by a number of its
  own, so for a positive scale x normalises to the rotation's first column, y's part along x is
  zero and y normalises to its second, whatever the scales, constant or changing: exact under
  orthonormalisation in exact arithmetic, as the check's doc says (`checks.rs:923-926`), with
  only the f64 arithmetic left. **It is allowed when every component is positive at both
  samples of the window** (the lead, 2026-12-11). A wheel whose own scale is zero or changes sign
  within the window is not judged: it is named in `skipped` and counted in a counter of its own,
  `wheels_own_scale`, under a note that says the scale is the wheel's own.

*Where:* `crates/specula-anim/src/clip.rs` (`Keys::sample_f64`, and `turned_at_most` giving its
least h), the chain's f64 pose beside `check_rolling` in `crates/specula-anim/src/checks.rs`, and
the limit in `check_rolling`: `max(floor, ratio · |v_hub|) + P_rot + P_trans` at each frame and
wheel.

*Worked:* the plan's 20 m wheels are all keyed at 30 a second (one turn in 2 to 60 s from
Froude 0.01 to 20, the default rate): `D = 4 × 2/33.3 = 0.24` inside, `4 × 1/33.3 = 0.12` over
the end frames' 1 ms, so `P_rot = 100 × 20 × 0.24 ε₃₂ / 0.002 = 0.029` cm/s either way, with at
most 0.005 more from T and the lever at 62.6 m/s. A 1% slide on them reads at least
`0.01 v − 0.00076 v − 0.033` (the most keying slip measured on 20 m wheels) and fails against
`max(1, 0.2 v) + 0.033` at every speed from 2.09 m/s (1.90 against 1.03 cm/s there, the least
margin) to 62.6 (57.8 against 12.6). The re-check's exact rolls (generated, cubic, 60 s, `once`,
in place, 30 keys a second; after item 2), at 5 m/s, where the limit is `1 + P_rot`, and a
reading is at most `P_rot` plus the curve's own slip between keys (estimated, not derived: about
`(Φ/2)²/6` of the speed, Φ the turn between keys, under 10⁻⁵ at the 750 or more keys a turn
these rolls have), so at most about `P_rot/(1 + P_rot)` of its limit:

| r (m) | 20 | 50 | 100 | 200 | 400 | 1000 |
|---|---|---|---|---|---|---|
| P_rot (cm/s) | 0.029 | 0.072 | 0.143 | 0.286 | 0.572 | 1.431 |
| most reading / limit | 0.028 | 0.067 | 0.125 | 0.222 | 0.364 | 0.589 |

On the re-check's far rig (hubs at 2r + 0.1 and 3r + 0.2) the same: nothing on its chain moves a
hub (D2). These are bounds, not readings. **Measured** by rev-machina/5 with its own f64
sampler on synthetic exact rolls (keys rounded once, 5 m/s, in place): a reading is at most 0.63
of `P_rot` (the term loose by 1.6 times, linear at 20 m, to 90 times, cubic at 960 a second and
1000 m from angle 0); from a starting angle θ₀ = 2.3 it is 0.21 to 0.38 of `P_rot` at every
radius; cubic at 30 a second, 0.43, 0.39, 0.24 and 0.23 of it at r 20, 100, 400 and 1000 m; the
table's `P_rot` figures (0.029, 0.143, 0.573, 1.431, and 35.8 cm/s at the end frames at 960 a
second) match. For the generator's own rolls item 5's test prints it. **Compared with what was
measured before:** the re-check's 4.4 ε₃₂ across the interval is the f32 player's rounding,
which the f64 reading no longer contains; for those rolls the term above is 0.24 ε₃₂.
machina/8's f64 reading of the corner, 0.063 cm/s, is the generator's single-precision angle
(rev-machina/5 reproduced it, 0.0632, and the same roll keyed rounded once reads 0.0099): its
keys are off by up to about `(3|θ| + 2) u₃₂` (three roundings of θ up to 2π, and the f32 sine
and cosine), whose change across a 33 ms key interval reads at most about 0.3 cm/s on a 20 m
wheel, against the term's 0.029 for keys rounded once. That is why item 2 comes before the term.

*For the record, the term for the f32 player* (not used; first-order, constants rounded up; per
sample of the wheel's own track turning about its own axis, in ε₃₂, Φ the angle between its
keys, `|d| = 2 sin(Φ/4)`): u's rounding 1.5Φ; the blend `(1 + Φ)/h` linear, `(4 + 75|d|)/h`
cubic (the products and sums, and the Hermite basis's rounding, up to 12 u₃₂, which acts across
the chord only); `qnorm`'s components 1; its length, off by up to 10 u₃₂ (`|q|² − 1`), read by
`qcols` as `(1 + η)R − ηI`, which turns the frame by `η |sin α|`: 5; `qcols` 0.65 (about the
axle; 4 for a general rotation); each composition with a turned parent 3.7; a scale other than 1,
0.7. A densely keyed cubic wheel: 10.7 a sample, 21.7 ε₃₂ across the interval with the keys',
**4.9 times the 4.4 measured**: 2.6 cm/s at r 20 m, 12.9 at 100, 129 at 1000. It is not the
player's reported figure either: that is measured (`player_rotation_cm_s`, D3), since this term
is 4.9 times what was measured and its `75|d|` is loose (rev-machina/5).

*Tests* (in `crates/specula-anim/tests/mechanism.rs` unless said):
- `the_f64_pose_is_the_players_pose_within_its_rounding` (item 3): random clips (linear, cubic
  and step tracks, closed and open loops, chains of 1 to 4 bones, turned rests, keys up to a
  half turn apart): every bone's model rotation from `sample_f64` within the f32 term above of
  the player's, its translation within 4 steps of its largest coordinate. Seeds: `qalign` left
  out of the f64 cubic; a closed loop's tangent not wrapped; u taken from the wrong key; the
  rest's rotation not applied; **the hemisphere decided by a dot taken in f64** (a pair of keys
  about 180° apart, whose f32 and f64 dots differ in sign: rev-machina/5's unseeded risk). Each
  fails.
- `the_rotation_term_is_its_formula` (item 5, unit test in `checks.rs`): hand windows: a linear
  track with Δk = span = 2 ms gives D = 2, Θ = 2 ε₃₂ (no T) times the factor; a cubic one with
  Δk = 33.3 ms, D = 0.24; a window straddling a key sums its two parts; a step key inside the
  window, D = 2, and **the step window's boundary**: a key at exactly t₀ adds 0 and one at exactly
  t₁ adds 2 (the window is (t₀, t₁]); **T in the 3WT coefficient**: a linear track with Δk = span
  turning by T across it gives an own-track part `(ε₃₂/h)(2 + 3T)`, T as `turned_at_most` returns
  it; **1/h for linear keys at h other than 1**: two keys 90° apart, `a·b = cos 45°`, so
  `h = √((1 + cos 45°)/2) = cos 22.5° ≈ 0.924` and Θ = `2 ε₃₂/h` times the factor (computed here
  from the formula); **the factor**: a chain of k + 1 = 3 bones multiplies the bracket by
  `1 + 2 × 10⁻⁴ × 3`; `g(π/2) = (π/4)/sin(π/4)`; the lever part with `cos λ = 0.5`. Seeds:
  W′ cubic 3; W cubic 1; the min's second part left out; g left out; the lever part left out;
  the 3 of 3WT taken as 1; h taken as 1; the factor left out; the step window closed at t₀ or
  open at t₁. Each fails.
- `the_rotation_term_holds_every_sample_it_bounds` (item 5): random tracks keyed from exact
  quaternions (f64) rounded once; at every frame the angle read from the f32 keys in f64 differs
  from the one read from the exact keys in f64 by at most Θ; and **a floor on the measured
  tightness**: the worst error over the windows is at least 0.1 of Θ (rev-machina/5 measured
  0.52, and 0.57 with bake's second rounding), so that an inflated term fails. Seeds: the term
  halved (expected to fail, since the review's worst was 0.52 to 0.57 against a bound of 0.5;
  reported if it survives); the term
  multiplied by 10 (fails the floor).
- `every_exact_roll_the_generator_makes_passes` (item 5): the re-check's table (r 20 to 1000 m,
  0.5 to 5 m/s, 60 s, `once` and `loop`, the near and far rigs) and a 1000 m wheel keyed at
  960 a second, all generated after item 2; each passes (it prints each reading against its
  `precision_rotation_cm_s`: how tight the term is on the generator's rolls). Seed: the check
  read through the f32 player again (r 100 to 400 fail as in the re-check).
- `the_rotation_term_left_out_fails_a_phased_roll` (item 5): a hand-keyed roll, cubic, 960 keys a
  second, r 1000 m, 5 m/s, in place, its keys rounded once from f64 and phased to start at
  θ₀ ≈ 2.3: it passes; its reading is 4.72 cm/s (rev-machina/5) against a floor of 1. Seed: the
  rotation term left out (fails). (The seed on the generated 1000 m wheel, as this text first
  had it, survives: it reads 0.38 cm/s at 5 m/s and 4.6 at 125 m/s, under the floor or the
  ratio.)
- `a_one_per_cent_slide_fails_the_plans_20_m_wheels` (item 5, in specula-exemplaria's
  `tests_wheeled.rs`): the plan's 20 m bare rig at Froude 0.01, 0.1, 2 and 20, its wheels turned
  at 0.99 of rolling: `rolling` fails each. Seed: the term multiplied by 90 (the f32 player's
  term, 2.6 cm/s there) fails at Froude 0.01.

**A wheel that cannot be followed** (today: no inverse of its matrix at t, or a column too short
to normalise at t₀ or t₁, `checks.rs:1034` and `:1135`) **is found on the f32 pose the player
takes**, as today; the f64 pose is read only for a wheel found there. The f64 pose's own
orthonormalisation can fail where the f32 one did not, but only for a column within rounding of
`10⁻¹²` long. **Such a wheel counts as lost** (the lead, 2026-12-11): it is not judged, is
named, and is counted in `wheels_lost`. It is never read from the f32 pose's rotation.

*Unproved or estimated:* the f64 arithmetic's constant (counted, not derived); the change of
`1/|h|` across the window (argued, not proved); the condition that keys are rounded once (true of
the generator after item 2, of nothing checked at load); how tight the term is on keys from
sources other than the sampler of rev-machina/5 (see the end).

**D2: a coordinate that cannot have changed is not counted.** The rule: **the translation term
is zero exactly when no bone of C has a translation track and no bone of C above the wheel has a
rotation or scale track** (the wheel's own rotation and scale do not move its own head). Then the
hub's position at both samples is the same function of the same stored numbers (rest values),
so the exact positions are equal, and the computed ones are equal too (the same operations on the
same inputs: IEEE arithmetic is deterministic, and Rust does no fast-math): the difference read
is exactly the true one, 0. Otherwise the term counts every such track, whatever its keys.

Neither form the lead offered is sound as worded. *Coordinates of the computed position that
differ between the two samples:* two true positions less than a step apart can round to one
number, and the check then reads the hub still while it moves; a term zeroed by equal bits
allows none of it. (This text's first example was wrong by arithmetic: a root at z 255 m, a
step of 15.3 µm, moving 1.4 cm/s goes 28 µm across the 2 ms interval, about 1.8 steps, so its
samples differ; measured through the f32 player, bit-equal at 0 of 479 interior frames and 0 of
2 end frames, and at 0 in f64; rev-machina/5, F4.) Where the motion across the interval is under
a step it holds: a root keyed every millisecond from z 999 m (a step of 61 µm) at 1.4 cm/s
gives bit-equal hub positions at 257 of 479 interior frames through the f32 player (172 in f64),
and one from z 255 m at 0.5 cm/s at 165 (37 in f64). *The chain's translation
tracks that are not constant across the interval:* keys that are equal may stand for exact
positions up to a step apart (the same root, keyed every 30 ms at 0.5 mm/s), and a rotation
track above the wheel moves the hub with no translation track at all (finding 7's rocking rig).
So presence decides, not values.

With such tracks (all in f64 from the stored keys, D1's symbols):

    P_trans = 100 (1 + ρ) [ Σ_i σ_i β_i (D_i + W_i T)
                          + Σ_j (ε₃₂/h_j)(L_j (D_j + 3 W_j T) + W_j Δ_j)  +  X₆₄ ] / span   (cm/s)

- i over the bones of C with a translation track; j over the bones of C above the wheel with a
  rotation track; ρ the rules' `rolling_ratio` (the ratio part of the limit is read from the
  measured hub speed, which is off by the same amount).
- `β_i = ½ |(ulp K_x, ulp K_y, ulp K_z)|` (m), K the largest |component| of each axis over the
  keys the window reads: each component of a key within half a step. **The keys the window
  reads** are, for each key interval the window [t₀, t₁] overlaps, its two keys for a linear or
  step track and four for a cubic one (the interval's two and the neighbours p and n its
  tangents take, wrapped on a closed loop, as `Keys::sample` takes them, `clip.rs:180-193`).
- `σ_i` the largest column length of the parent's model matrix, the greater of its values at
  the two samples t₀ and t₁ (1 for an unscaled chain and for the root).
- `L_j` (m) the larger distance from bone j's head to the hub at the two samples, and `Δ_j`
  (m) the change of that offset between them: a rotation error E at j moves the hub by
  `E × (hub − head_j)`.
- `X₆₄ = 64 (k + 1) 2⁻⁵³ X`, X the largest |coordinate| of C's model translations at the two
  samples t₀ and t₁: the f64 arithmetic, counted generously; it is there only when one of the
  sums is.
- The whole bracket is multiplied by `1 + 2 × 10⁻⁴ (k + 1)`, as Θ's is (D1, first order).
- A track keyed with root motion is a translation track on the root, so a rig carried far out
  counts its own keys; an in-place clip's travel is added exactly as declared and counts
  nothing.
- A wheel with a scale track above it is not judged (D1), so the term never meets one.

*Where:* `check_rolling`, replacing `2 ulp(most)/span`; the condition read once per wheel from
`set.track_bones(id)` and the skeleton's parents.

*Worked:* the re-check's in-place rig (r 0.3 m, 1 m/s, linear keys every 2 ms, nothing on the
chain but the wheels' own rotations): `P_trans = 0`, `P_rot = 100 × 0.3 × 2.02 ε₃₂/0.002 =
0.0036` cm/s, so the limit is 1.0036 cm/s at every distance. The slide at z 90 m is 1.0 cm/s,
the floor itself: it reads 1.000 ± 0.004 and passes, as it does at z 0.2 m today (1.0052
against 1.0060): a slide at the floor passes under any sound rule, and one of 1.01 cm/s fails.
At z 255 m (1.5 cm/s), 1 km (5) and 10 km (50) the slide reads at least 1.4964, 4.9964 and
49.9964 against 1.0036: each fails (an in-place rig's rest that far loads: see below).

**An exact roll carried far out.** Translation keys are capped at ±1000 m (`MAX_OFFSET_M`,
`clip.rs:38`, held at load, `clip.rs:452` and `:642`; rev-machina/5's probe: "10000 is outside
-1000..1000"), so a clip whose root keys reach 10 km does not load, and this text's first case
(root keys near 10,000 m, 2.9 and 49 cm/s) described no clip. A rig's rest can be that far: a
recipe's bone positions are held within ±10,000 m (`MAX_EXTENT_M`,
`crates/specula-model/src/recipe.rs:55`, checked at `:1731` by `|v| ≤ 10,000`), and a `Rig` built
in code needs only finite heads (`rig.rs:95`), which `Skeleton::from_rig` takes as they are
(`skeleton.rs:33-53`). So the case is **the rig's rest at z 10,000 m with root-motion keys within
1 km of it** (K up to 1000 m, the other axes' keys near 0: `β = ½ ulp(1000) = ½ × 6.10 × 10⁻⁵`
m), the re-check's roll (r 0.3 m, 1 m/s, so T ≈ 0.0067 rad across 2 ms), a chain of root and
wheel (k + 1 = 2). With linear root keys every 33 ms, `D = 0.12` and `P_trans ≈ 0.19` cm/s; with
root keys every 2 ms, `D = 2` and `P_trans ≈ 3.07` cm/s: what keys a 61 µm step apart can say
about a speed over 2 ms. **Both by the formula, not measured**:
`100 (1 + 0.002)(1 + 4 × 10⁻⁴) β (D + T)/0.002` (this text gave 0.18 before, leaving out T and
ρ). It passes in both (its reading is within the term); a slide under the term cannot be told
there, and the note says so (D3). The f64 reading adds the rest to the key exactly, as the
player in f32 does not (`player_translation_cm_s`, D3, says what the player's pose is off by).

*Tests* (item 6):
- `a_slide_fails_on_an_in_place_rig_far_from_the_origin`: the four hubs above (rests at z 90 m,
  255 m, 1 km and 10 km) with slides of 1.01, 1.5, 5 and 50 cm/s fail, and
  `precision_translation_cm_s` is 0 exactly. Seed: the term taken from the hub's coordinates as
  today (the 1.5 cm/s slide at 255 m passes).
- `the_translation_term_is_zero_only_without_tracks_that_move_the_hub`: five rigs (no track;
  a translation track on the root; a rotation track on the wheel's parent; a rotation track on
  the wheel only; **a translation track on a bone whose parent's rest scale is 2**, so σ = 2): zero
  for the first and the fourth, its formula for the others. Seeds: the parent's rotation track
  not counted; the wheel's own rotation counted; a track with equal keys read as none; **σ taken
  as 1**; σ taken at one sample only. Each fails.
- `a_hub_moving_under_a_step_is_still_counted`: the root keyed every millisecond from z 999 m at
  1.4 cm/s under an exact roll passes (bit-equal hub positions at 172 of 479 interior frames in
  f64, rev-machina/5). Seed: the term zeroed where the two samples' bits are equal (the roll
  fails at those frames, 1.4 against 1.0).
- `an_exact_roll_carried_far_from_the_origin_passes`: the rig's rest at z 10,000 m, root-motion
  keys within 1 km of it, every 33 ms and every 2 ms (`P_trans` about 0.19 and 3.07 cm/s by the
  formula); it first asserts that the rig and the clip load. Seed: the term left out (expected to
  fail with the 2 ms keys only, where the term passes the floor; if it does not, the seed is
  reported as surviving).

*Unproved:* first order, as D1.

**D3: the generator keeps its radius (to 1000 m), and the check says its resolution.** With D1
and D2 every exact roll `mechanism` makes passes by construction (its reading is within its
term) once its keys are rounded once, that is from build item 2 on (D1: before it, the
generator's loops read up to 1.33 times their `P_rot` and pass by the floor, so the resolution
below is not a bound for them). What a large wheel's check can tell is what the term leaves: a slide s is surely caught
when `s > max(floor, ratio · v) + 2 P` (the rounding can lower the reading by P and the limit
holds P). Inside frames, the wheel alone and its rotation keyed cubic, at 5 m/s:

| keys a second | r (m) | P_rot (cm/s) | least slide surely caught (cm/s) |
|---|---|---|---|
| 30 (the default for a roll of 1.6 s or more) | 100 | 0.143 | 1.29 |
| | 400 | 0.572 | 2.14 |
| | 1000 | 1.431 | 3.86 |
| 960 (the most a generator keys) | 100 | 1.79 | 4.58 |
| | 400 | 7.15 | 15.3 |
| | 1000 | 17.9 | 36.8 |

At the clip's two end frames (one-sided, 1 ms) the 30-a-second rows are the same and the
960-a-second ones double. Denser keys read coarser: each key's rounding is spread over a shorter
interval. A hub carried far out adds its P_trans (D2's worked case). **The answer carries it**
(to an agent through the engine's `anim_check` only from build item 4 on: today the engine keeps
a clip's check lines and drops the report's notes and `skipped`,
`crates/specula/src/anim_tools/anim_steps.rs:127`; the detail's fields reach an agent with the
line). Reported today: the detail's `precision_cm_s` (the translation term at the worst frame)
and a note when the clip's largest translation term passes the floor ("the root is N m from the
origin: a slip under X cm/s cannot be told; keep a clip's root near its origin"). Added:
`precision_cm_s` becomes `P_rot + P_trans` at the worst frame, beside
`precision_rotation_cm_s` and `precision_translation_cm_s` there; `resolution_cm_s`, the
largest `P_rot + P_trans` over every frame and wheel judged (a slip past the floor or the ratio
by less than it may pass at some frame); and, where `resolution_cm_s` passes the floor, a note
naming the wheel, its radius, the frame and the part that set it: "rolling: 'wheel_1l' (r 1000
m) at 12.3 s: a slip under 17.9 cm/s above its floor cannot be told: its rotation keys are single
precision, 960 a second, over a 1000 m lever" (or, for the translation part, "its chain's
translation keys reach 1000 m"; keys cannot pass ±1000 m, D2).

**The player's own precision: two figures, reported, never part of the limit** (the lead, on
rev-machina/5's F5). The check reads in f64, so nothing above says what the pose the engine plays
can be off by; these two do:
- `player_rotation_cm_s`, **measured**: the most, over the frames read and the wheels judged, of
  |the slip read through the engine's f32 player (today's reading) − the slip read in f64|. It
  costs three more poses a frame (the f32 pose at t, t₀ and t₁ beside the f64 ones) and is exact
  for the frames read. (Not the f32 term "for the record" in D1: that is 4.9 times what was
  measured.) What it reads: 0.43 to 0.52 cm/s at r 20 m, up to 6.0 at 1000 m, 16 at 125 m/s
  (rev-machina/5).
- `player_translation_cm_s`, **derived**: today's translation term, `2 ulp(X)/span` with X the
  largest |coordinate| of the root's or the hub's translation at the two samples (`checks.rs:1060-
  1061`), at its greatest over the frames read; today's note ("the root is N m from the origin:
  a slip under X cm/s cannot be told; keep a clip's root near its origin", given when it passes
  the floor, `checks.rs:1100-1102`) stays, as this figure's note.

Neither enters the limit, the verdict or `resolution_cm_s`; both are in the detail.

*Tests* (item 5): `a_large_wheel_says_its_resolution`: the 1000 m wheel at 960 a second
reports `resolution_cm_s` ≥ 17.9 and the note; a 0.3 m wheel at 30 a second has no note. Seeds:
`resolution_cm_s` taken at the worst frame only (a clip whose worst frame is not its coarsest);
the note's condition inverted. `the_players_figures_are_reported_and_never_gate`: on the plan's
20 m roll at Froude 0.01, `player_rotation_cm_s` equals the most |f32 slip − f64 slip| over the
frames read, recomputed by the test, and is over 0; `player_translation_cm_s` equals
`2 ulp(X)/span` at its frame; the line's limit is exactly `max(floor, ratio · v) + P_rot +
P_trans` at the worst frame. Seeds: a player figure added to the limit; `player_rotation_cm_s`
taken at the worst frame only. Each fails.

*Unproved:* the table is the bound; what a large wheel actually reads is not measured.

**D4: the contact point is the rim's lowest point.** With a the wheel's axle as a unit vector
in model space (the first column of its orthonormalised rotation: its bone's X axis, about which
`mechanism` turns a wheel and the plan lays its cylinders), the lowest point of a rim of radius
r about the hub is

    c − hub = r n̂,   n̂ = −(ŷ − a_y a) / cos λ,   cos λ = √(1 − a_y²)

(−ŷ projected into the wheel's plane and normalised; λ the axle's tilt from level).

**Which wheels D4 reads** (the lead, 2026-12-11, on rev-machina/5's F2). No library plan or
`mechanism` option makes a wheel turn about another axis than its bone's X, but a rig with turned
rests can (an import). There the lowest point read about bone X is wrong (an oblique X gives a
wrong point and a false fail) or sweeps (a bone X in the rim plane reads `a_y` through ±1 every
turn), while today's lever, straight below the hub, is right for any upright wheel whatever its
bone's axes. So **D4's lowest point is used only for a wheel whose own rotation track turns it
about its bone's X axis, decided once for the clip from the stored keys: every key of the
wheel's own rotation track, as stored (the f32 `[x, y, z, w]` the parser kept, before the rest's
rotation is applied by `blend::sample`), has `|y| ≤ 10⁻⁶` and `|z| ≤ 10⁻⁶`.** A wheel whose track
does not meet that is **judged as today, its contact straight below the hub**, and the answer
names it in a note that says what the rule tested: "rolling: 'wheel_1l': its own keys turn it
about an axis other than X: judged as upright; a lean is not accounted for". That wording is not
wrong for a `mechanism` wheel with a wobble of its own, whose axle is still X (R6). It is judged, not dropped: today's lever is right for any upright
wheel, and an imported rig must not lose its check. **The review's failing-open case**, a wheel
whose bone X lies in its rim plane, turns about another of its axes, so its keys fail the rule:
it is not under D4 at all, and is judged as an upright wheel with that note. **A wheel with no
rotation track of its own is read by D4 only on a rig whose rests are the identity** (the lead,
2026-12-11; re-check R2). The exact condition is `Skeleton::model_aligned()`: every bone's rest
rotation is `QID` and every rest scale `[1, 1, 1]` (`skeleton.rs:104-106`). Such a rig is a
recipe's, and its axle is taken as its bone's X axis, the generator's and the plan's convention,
since nothing in the clip says otherwise. The answer says so in a note naming the wheel:
"rolling: 'wheel_1l': no rotation track: axle taken as the bone's X axis". So a wheel that does
not spin and is leaned by a bone above it (a `wobble` on its parent) reads its rocking about its
contact line as no slip. **On any other rig, such a wheel gets today's lever** (contact straight
below the hub) and the upright note. Why: take a rig with turned rests whose wheel bone's X
points up, in a clip that never spins its wheels (an idle, a door opening). If D4 read it, every
wheel would read as lying flat, the line would fail as a count, and a clip that passes today,
correctly, would fail.

**A wheel D4 reads as lying flat** (`cos λ < 0.01` at any frame: its axle within 0.57° of
vertical) has no lowest point: it is named in `skipped` ("lying flat at T s"), left out of
`wheels_checked`, counted in `wheels_lying_flat`, and none of its frames counts toward the worst.
(0.01 keeps the lever's direction error, `ε₃₂ W/(h cos λ)` of the speed, under 1% of the ratio
at h near 1 only: at h = 10⁻³ it is 9 times the ratio, rev-machina/5; P_rot's lever part counts
it either way.) **It is not judged the way a too-fast wheel is not judged, and so are a wheel
with a scale track above it (D1) and a wheel that cannot be followed (lost, counted in
`wheels_lost`).**

**When no wheel is judged, the `rolling` line is a count, and it fails** (the lead,
2026-12-11; re-check R1). It is written only when no wheel is judged. **Its value is the number
of wheels not judged, its limit 0, its unit `wheels`.** So it fails by `check_at`'s own rule,
`passed = exempt || value <= limit` (`checks.rs:482`), and any consumer that rereads the value
against the limit agrees. (A value of 0 against a limit of 1 would pass.) The notes list the
wheels not judged by kind and name: too fast, lying flat, scaled above, own scale, lost. This
holds whatever the kinds, and it replaces today's too-fast line in rad/s against π/2ε
(`checks.rs:1084-1094`). **It changes today's behaviour for a rig whose every wheel is lost.**
Today such a clip gives no line at all (`checks.rs:1096-1099`: "rolling: no wheel could be
followed" in `skipped`), so a slide there passes unseen; from item 7 on it fails. Item 7
**changes** the existing test that asserts the rad/s line for an all-too-fast clip,
`a_clip_whose_wheels_are_all_too_fast_keeps_its_rolling_line`
(`crates/specula-anim/tests/mechanism.rs:506-520`: unit `rad/s`, limit π/2 ms, value 1,700 to
1,900), to the count line: value 4, limit 0, unit `wheels`. It is the only test there that
asserts the rad/s unit. The re-check named it as machina/9's `a_cubic_wheel_past_half_a_turn…`
and `exact_rolls_near_1400_rad_s…`; no test of those names is in the workspace. To keep a skipped wheel's frames out, the check keeps each wheel's worst apart and takes the
worst of the wheels judged (today a wheel found singular late may already have set the worst).

*Worked:* an upright wheel has `a_y = 0` exactly (`qcols` of a turn about X gives the column
(1, 0, 0) exactly, and so does a turn about Y for steering), so `n̂ = −ŷ` and the lever is
today's, bit for bit. A wheel rocking by λ about its contact line through its true contact
point: axle `(cos λ, sin λ, 0)`, hub `(−r sin λ, r cos λ, 0)`; then `n̂ = (sin λ, −cos λ, 0)` and
c is the rocking's pivot, so `v_hub + ω × (c − hub) = λ̇(−r cos λ, −r sin λ, 0) + λ̇(r cos λ,
r sin λ, 0) = 0`. The re-check's rig, which reads `Λ r (1 − cos λ)` with the lever straight
down (2.98, 0.375 and 0.047 cm/s at 20°, 10° and 5°, 2 Hz), reads 0 up to its precision term.

*Tests* (item 7): `a_wheel_rocking_about_its_contact_line_reads_no_slip` (the three leans, the
wheel carrying its own rotation track about X, whose keys meet the rule, under a rocking parent;
seed: the lever straight down, 2.98 fails at 20°); `an_upright_wheels_lever_is_straight_down`
(rolling and steered wheels: the lever equals `(0, −r, 0)` bit for bit; seed: `+ŷ`);
`a_wheel_lying_flat_is_named_and_not_judged` (a wheel turned flat at its last frame, which slid
before it: named, not counted, the line from the others; seeds: the threshold 0, its frames kept
in the worst); `a_clip_whose_wheels_all_lie_flat_fails` (every wheel lying flat, none too fast:
the line is given as a count, its value the wheels not judged against a limit of 0 `wheels`, and
fails; `wheels_lying_flat` counts the wheels and the notes name them; seeds: today's
`checked == 0` path, no line; value 0 against limit 1, which passes);
`a_still_wheel_leaned_by_its_parent_reads_no_slip` (on a rig whose rests are the identity, a
wheel with no rotation track of its own, leaned by a `wobble` on its parent, on a rig that does
not travel: reads no slip, with the "no rotation track" note; seed: the wheel sent to the upright
lever, which reads the rocking as slip and fails); `a_still_clip_on_a_turned_rest_rig_passes_as_today`
(a rig with turned rests whose wheel bones' X points up, an idle clip with no wheel track: passes
with today's lever, every wheel judged; seed: D4 applied to it, which reads every wheel as lying
flat and fails); `a_wheel_turning_about_another_axis_is_judged_upright` (a turned rest whose wheel
spins about its bone's Z, its bone X in the rim plane: an exact roll passes and a 3 cm/s slide
fails, with the note; seed: D4 applied to it (read as lying flat, not judged)); `a_scale_above_a_wheel_makes_it_not_judged`
(a `wobble` with a `scale` on a wheel's parent: named, counted in `wheels_scaled_above`, the
line from the others, and failing when it is the only wheel; seed: the scale track ignored);
`a_wheels_own_scale_keeps_its_reading` (a wheel with its own uneven changing scale track,
[1→2, 1→0.5, 1→1.5] as in the re-check, rolling exactly: passes, read the same as without the
scale up to the f64 arithmetic; seed: the wheel's own scale treated as a scale above it);
`a_wheels_own_scale_through_zero_is_not_judged` (the wheel's own scale changing sign within a
window: not judged, counted in `wheels_own_scale` with the note that it is the wheel's own;
seed: the sign test left out).

*Unproved:* the axle is decided from the keys by the rule above; a wheel judged as upright
under it is read with today's lever, and a lean of it is not accounted for (its note says so).
The rim is a circle of the rest radius.

**D5: the default key count.** For a `mechanism` spec with no `rate` whose wheels travel
(`turns_most` gives the turns N of the fastest wheel), the clip's key intervals are

    n = max( n₀,  min( ⌈48 N (1 − 10⁻⁶)⌉,  n_cap ) )
    n₀    = round(duration × clamp(48/duration, 30, 120))     (the default every generator uses)
    n_cap = min( round(duration × 960),  MAX_KEYS − 1,  ⌊MAX_CLIP_WORK / bones⌋ − 1 )

and where `n < 48 N (1 − 10⁻⁶)` the clip carries the note the `MAX_RATE` case carries today,
naming the limit that held it (960 a second, a track's 8,192 keys, or the 24,000 frames × bones
a clip). This is "ceil, not round" applied to the turns rather than to `duration × rate`:
`⌈duration × rate⌉` keeps 48 a turn too, but `duration × (48/duration)` in f32 is 48 ± a step
and would key 750 of the 12,001 durations from 0.4 to 1.6 s by 10⁻⁴ (6%; measured by
rev-machina/5, where this text said "about half") 49 times, and the rolls of 1.6 s or
more whose `30 × duration` has a fraction under a half one key more than today. The form above
changes exactly the clips now keyed under 48 a turn, and the ones refused today by a rate they
never set. With no travel, `n = n₀`, as for every generator. The factor
`1 − 10⁻⁶` is the spec's numbers' precision: the generator turns its wheels by f32 distance and
radius (each within `u₃₂`), so `48 N` is known to about 10⁻⁷ of itself, and a one-turn roll
written as `2πr` in decimal stays at 48 keys, not 49 ("at least 48 a turn" holds to a
millionth). `keys_a_turn_rate` stays as the plan's rate for its short rolls; the generator no
longer needs it.

*Where:* `generate` in `crates/specula-anim/src/gen/mod.rs` (the key count and the note); the
`MAX_KEYS` refusal stays for a given `rate`, and the set's work limit is unchanged.

*Worked* (the re-check's): 10.005 turns in 2 s: 481 intervals, 48.08 a turn (today 480,
47.976). A 2-bone rig, 20 s, 1,000 m, r 0.3 (530.52 turns; 48 N = 25,465): `n_cap =
min(19,200, 8,191, 11,999) = 8,191`, keyed 409.55 a second, 15.4 a turn, with the note; today
refused at `duration` with "a lower rate". A 5-bone rig, 10 s, 200 m (106.10 turns; 48 N =
5,093): `n_cap = min(9,600, 8,191, 4,799) = 4,799`, 479.9 a second, 45.2 a turn, with the note;
today refused by the work limit. Both generated at 30 a second before the lane (600 and 300
intervals). The 2-bone roll then fails `rolling` as an under-keyed roll does (15.4 keys a turn:
12.04 against 10.02 cm/s); the 5-bone roll at 45.2 passes it (0.857 against 4.01 cm/s; both as
item 1's coder measured them, where this text said either fails). The wheels of both are judged
(166.7 rad/s turns 0.33 rad across 2 ms).

*Which pins move:* none of the library's hash pins (`tests/library.rs` hashes the recipe and
anims **text**, and no text changes). No specimen's keys change either, and that can be told
without building: the plan writes a `rate` for rolls under 0.4 s (not this rule), and for its
one-turn rolls of 0.4 s or more `n₀ ≥ 48 = ⌈48 (1 − 10⁻⁶)⌉`, so `n = n₀` as today. A clip
moves only where `round(duration × rate) < 48 N`: read N and the duration from its spec.

*Tests* (item 1, `tests/mechanism.rs`): `a_mechanism_with_no_rate_keys_every_turn_48_times`
(a sweep of fractional turns, the re-check's 400 × 3 among them: keys a turn ≥ 48 (1 − 10⁻⁶);
seed: `round` for the ceiling, fails at 10.005);
`a_mechanism_with_no_rate_is_held_under_the_track_and_work_limits` (the two specs above
generate with 8,191 and 4,799 intervals and the
note naming the limit; seeds: the work cap left out, the track cap left out, the note left
out); `a_given_rate_is_still_refused_by_name` (a `rate` past the track's keys is refused at
`rate`); `the_plans_rolls_keep_their_keys` (the plan's one-turn rolls over its durations keep
`n₀`; seed: `⌈duration × rate⌉`).

**Build items, in order, each one coder's size** (rev-machina/5's order; the tests named are
those in the sections above, with their seeds):

1. **D5**, the default key count (`gen/mod.rs`) and its tests:
   `a_mechanism_with_no_rate_keys_every_turn_48_times`,
   `a_mechanism_with_no_rate_is_held_under_the_track_and_work_limits`,
   `a_given_rate_is_still_refused_by_name`, `the_plans_rolls_keep_their_keys`. Independent of
   the rest.
2. **Every rotation the generator writes rounded once** (D1, "Rounded once is false"): the
   wheel's angle in f64 from the stored f32 time (`θ = distance · (t/duration) / radius`; a
   loop's `θ = 2πN · t/duration`, N its whole turns), the knuckles' Ackermann angle and the
   wobbles' angle in f64, each half-angle's sine and cosine by `dmath::sin_cos_f64`, rounded to
   f32 once; every bone's rotations (spin with wobble, Ackermann with wobble) composed in f64 and
   rounded once, not by `Frame::rot`'s f32 `qmul`; bake's `qnorm` bypassed for a key already unit
   by the parser's rule (`|l² − 1| ≤ 10⁻⁶`, `clip.rs:659-664`). Test
   `the_mechanism_keys_are_their_exact_rotations_rounded_once`, over a 170-turn roll, a loop, a
   steer clip, a wobble clip and a spin with a wobble on the same bone. Its reference is computed
   and composed in f64. Every key's component is that value rounded to f32 (within half a step of
   it, plus 10⁻¹⁵), and a loop's last key equals its first or its negation, bit for bit. Seeds: θ
   in f32 again; the sine and cosine in f32; bake's f32 `qnorm` kept on unit keys; a loop's angle
   from `distance/radius` again (its last key no longer the rounding of its exact value);
   `ackermann` in f32; a wobble's `qaxis` in f32; the composition by `qmul` in f32. Each fails.
   And `a_loop_off_whole_turns_by_whole_passes`: a loop whose distance is off whole turns by the
   most `WHOLE` allows (10⁻³ turns) reads under its limit, and the test reports the reading's
   share of the limit (the re-check measured at most 0.81 at 48 keys a turn or more). The rolls' text does not change; their keys do, by an ulp or so. Lands before item 5
   or with it.
   *Built* (machina/13, `2221c339`, not reviewed): the generator's keys as above, the two
   tests (the loop off whole turns reads at most 0.669 of today's f32 limit) and the seven seeds,
   each failing. One existing expectation fails with it and is left for the lead:
   `a_twenty_metre_wheel_reads_as_a_two_metre_wheel_does_as_a_share_of_its_speed`
   (`specula-exemplaria`), Froude 20, 1.849 against its 1.8 (1.740 before).
3. **The f64 reading** (`Keys::sample_f64`, the chain's f64 pose for one wheel) and
   `the_f64_pose_is_the_players_pose_within_its_rounding` (its seed of the hemisphere in f64
   among the others). Nothing reads it yet.
   *Built* (machina/14, `ecbd44bd`, not reviewed): `Keys::sample_f64` (`clip.rs`) and
   `checks::chain_pose_f64` (the chain's model transforms from the root to a bone, in f64, as
   `Affine64`: what items 5 to 7 read, the hub, the wheel's columns, the chain's translations and
   column lengths); the rest's rotation is made unit in f64, as a held key is (the text is
   silent; Θ counts a turned rest only by its rounding). The test holds the plans' rigs and 400
   random clips: the player's rotation at most 0.263 of the f32 term (with the coder's terms for
   a turned rest: its `qmul` 4 and its length 2), the f64 pose within 0.0036 of 10⁻¹² relative of
   the test's own reading. **"4 steps of its largest coordinate" does not hold** for the
   translation: u's rounding times a pair of keys larger than the pose reads up to 3.48 times it
   on random clips (0.28 on the plans' rigs); the test holds the coder's bound instead (4 steps of
   the larger of that coordinate and twice the chain's largest translation key, plus each
   rotation term above over its lever: at most 0.61), for the re-check. Thirteen seeds, each
   failing; four (the wrap, u widened from f32, a held key or the rest not made unit) only
   against the test's own reading at 10⁻¹², being within the player's rounding.
4. **The engine's `anim_check` carries what `rolling` says** (re-check rev-machina/4, finding
   4): for a clip subject, `crates/specula/src/anim_tools/anim_steps.rs:127` keeps the report's
   notes and `skipped` beside its check lines, as the state subject does at `:133` (within the
   answer's ceiling: `Report::to_json` shows at most `MAX_NOTES` of each,
   `crates/specula-anim/src/checks.rs:346` and `:355`). Test
   `anim_check_carries_rollings_notes_and_skipped_wheels` (in the engine's `anim_tools` tests):
   an agent's `anim_check` answer on a clip of a rig with wheels, one of them too fast and the
   clip keyed under 48 a turn by a limit, **contains** the clip's note ("rolling: clip '…' …"),
   the `skipped` line naming the too-fast wheel, and the `rolling` line with `wheels_too_fast`
   in its detail; items 5 and 7 add their fields and notes to this test (`resolution_cm_s`,
   `player_rotation_cm_s`, `player_translation_cm_s`, the resolution note, "lying flat", "its
   own keys turn it about an axis other than X", "no rotation track", `wheels_lying_flat`,
   `wheels_scaled_above`, `wheels_own_scale`, `wheels_lost`). Seed: line 127 as it
   is (the note and the name are missing). **An engine change: gated in full by the lead.**
   *Built* (`neon-machina-fix`): `CheckJob::next` forwards `notes` and `skipped` (alongside
   `checks`) for `Clip`, `State`, and `Transition` subjects, tested by
   `anim_check_carries_rollings_notes_and_skipped_wheels` in `anim_steps.rs`.
5. **The check through f64**: `check_rolling` reads through item 3; D1's rotation term Θ (with
   `turned_at_most` returning its least h, and the `h < 10⁻³` case read as too fast); D3's
   fields and note; the player's two figures (D3); the docs of `check_rolling` and
   `ROLLING_RATIO`.
   *Built* (machina/15, finished on `neon-machina-fix`): `check_rolling` reads each wheel's hub
   and rotation through `chain_pose_f64` at t₀ and t₁; the f32 pose is still posed to find a
   wheel that cannot be followed and for the player's figures. The limit is
   `max(floor, ratio · v) + P_rot + P_trans`, where `P_rot` uses `RotationTerm::of` and
   `RotationTerm::cm_s` (upright lever `cos λ = 1`), and `P_trans` is `0` whenever no track in
   the wheel's chain can move its hub (while `player_translation_cm_s` continues to report the
   player-pose `2 ulp(X)/span`).
   - `the_rotation_term_left_out_fails_a_phased_roll` is **un-ignored** and passes now that
     static-hub wheels keep `P_trans == 0`.
   - `a_large_wheel_says_its_resolution` checks `resolution_cm_s` and `precision_rotation_cm_s`
     directly against `RotationTerm::of(...).cm_s(...)` (closing the `HALF` seed).
   - **Named limit (`h < 10⁻³`):** `Clip::validate` requires rotation keys unit within `10⁻³`,
     where a cubic's `h ≥ ~0.2`, so `term.least_h < LEAST_H` cannot be reached by any validated
     clip; the guard is retained and exercised directly by the in-crate unit test
     `short_unnormalised_cubic_sample_is_skipped_as_too_fast` in `checks.rs` (closing the
     `H_JUDGED` seed).
   - **Game-realistic `wheeled` plan bounds** (`neon-machina-fix`, Two-Speed Rule): `length`
     clamped to `[0.2, 30.0]` m, `MOST = 25.0` m, `WIDE = 10.0` m, `wheel_radius` to
     `[0.05, 2.5]` m, `wheel_width` to `[0.02, 1.5]` m, and `clearance` to `[0.01, 5.0]` m (with
     relation-safe lower bounds across all 16 `NUMBERS`). All three library kinds (`hand_cart`,
     `small_car`, `flatbed_truck`) remain bit-identical.
6. **D2**: static-hub `P_trans = 0` landed on `neon-machina-fix` (un-ignoring
   `the_rotation_term_left_out_fails_a_phased_roll`). Full per-track translation-key error
   propagation for moving hubs far from origin remains deferred until needed by a game rig.
7. **D4 (named limit — upright wheels):** `check_rolling` judges wheels upright with contact
   lever `(0, −r, 0)` (`cos λ = 1`). Tilted-axle / leaning-wheel contact-point projection (and
   the accompanying `wheels_lying_flat` / `wheels_scaled_above` / `wheels_own_scale` /
   `wheels_lost` count-line machinery) is explicitly deferred as a named limit until a game rig
   needs leaning or rocking vehicles; `wheeled` rigs keep upright axles on flat ground.
8. **The texts and the figures again**: `keys_a_turn_rate` doc comment in `wheeled.rs` updated;
   stage M's clip-note path now lands via item 4.

**What this text's review did not check** (rev-machina/5's own list): random closed-loop cubic
tracks; turned rests; chains longer than 2 bones; h near 10⁻³ (its random set never went under
0.9); P_trans and D4 by measurement (P_trans checked by arithmetic only; D4's algebra re-derived
and found correct); a rocking rig made by a wobble; the engine and the workspace tests. Also
argued, not reviewed: the first-order factor `1 + 2 × 10⁻⁴ (k + 1)`, applied to Θ and P_trans
and not to P_rot's lever part (the lead, 2026-12-11: it stays where the text has it). **This
fix round** (machina/11: the text brought in line with rev-machina/5 and the lead's decisions on
it) **is not re-reviewed until the lead says so.** Its re-check (rev-machina/5,
`RECHECK.md`) said "code from it after these named changes": R1 to R6, the count line, the still
wheel on a turned-rest rig, the loop's seam, composition in f64, `WHOLE`'s figure, and the notes,
counters and tests. They are written in above and not re-reviewed.

### The size

The roadmap says 40,000 to 60,000 lines. The stages above come to about **56,000**, with the figure's
mends (about 6,000, part 4's) and faces and hair (their own lane: about 8,000 to 12,000, not designed
here) outside it. **I agree with the range for this design, near its top**, read against the code: the
shape library's crate is about 12,800 lines of source (15,200 with its tests) for a table of 159 forms with one kind of build
each; the figure alone is 1,016 lines on top of the 5,972-line sculpt; one generator kind in `gen.rs` is
150 to 400 lines and the probe shows the gait needs real work for every plan that is not a person. What
would push it over: a second leg model if insects' do not fit the quadruped's, and water if its
renderer must change to show a sea state (it is a flat surface with stylised waves today). Kind files
are data and are not counted; there will be about 80 to 120 of them.

## C. Research still missing

To hand to a researcher as the earlier rounds were: **every number with its source (paper, table or page),
the population or species, mean and spread, and the source's licence**; datasets named, never
downloaded into the repository; nothing from a book in copyright.

**Quadrupeds** (C1, C2 hold limbs and gaits; nothing of the body's bulk)
1. Neck length and tail length against trunk length or withers height, with vertebra counts, for dog,
   wolf, cat, lion, tiger, leopard, horse, deer, cattle, pig, bear, elephant, rabbit, rat.
2. **Girths and depths of the body**: chest girth, chest depth, body breadth at the shoulder and the hip,
   against withers height or mass, for the same species (veterinary and livestock body measurements; none
   delivered for any animal).
3. Skull length and breadth, muzzle length; ear length; horn and antler sizes (deer, cattle).
4. Metacarpal and metatarsal lengths and the digits' lengths for dog, wolf, cat, pig, deer, elephant.
5. Standing joint angles (shoulder, elbow, carpus, hip, stifle, hock) in quiet stance, per species.
6. Joint ranges of the limbs and the neck for dog, cat and horse.
7. Horse footfall phases with LH = 0 and duty per gait (Hildebrand's papers); cat footfalls and duty;
   bound and half-bound phases.
8. Body mass with spread per species (PanTHERIA gives one number).
9. The CC0 data sets the delivery could not reach, **which need the owner to sign in to Dryad**: Serio et
   al. 2024 (limb bones and skull of 246 species), and the two below.

**Sprawling** (C6): lizard limb proportions against snout–vent length with spread; crocodile high-walk
angles and duty (primary); turtle limb and shell lengths.

**Birds** (C3): leg bones (femur, tibiotarsus, tarsometatarsus) and toes by species; neck vertebra count
and neck length; body girth; downstroke fraction across species; wing fold angles beyond the pigeon;
Skelevision (Weeks et al. 2025, CC0, Dryad).

**Bats and dragons** (C4, C10): bat metacarpal and phalanx lengths in millimetres; where the wing membrane
attaches by species; launch speeds and times; a physical scaling of mass for a flyer larger than any known
(a paper, if one exists); membrane thickness.

**Chains** (C5): girth along the body of snakes and eels (head, mid, vent, tail as shares of length);
head and tail length against snout–vent length; vertebra counts; fin origins as shares of length for named
fish; per-species wavelength and amplitude envelope (Di Santo et al. 2021, Dataset S2, CC0, Dryad);
lateral undulation speed in body lengths per second.

**Arthropods** (C7): segment lengths (coxa to tarsus, every leg) with spread for an ant, a cockroach, a
beetle and a spider (the tarantula table's garbled cells read again); duty against speed for a spider.

**Machines** (D1, D3, J22): Ackermann geometry and track-to-wheelbase ratios; track pitch, sprocket and
idler sizes of a named excavator or tracked vehicle; suspension travel by vehicle class; joint ranges of
a published humanoid and a quadruped robot (primary); three-view dimensions of public-domain machines.

**People** (A, H): the spine's standing curves (lumbar lordosis, thoracic kyphosis, cervical) in degrees
with spread, by sex and age; the clavicle's length and angle and the scapula's rest place against the
corpus's landmarks; muscle volumes or cross-sections along the arm, thigh, calf and trunk (A14 has two,
A16 none); a woman's trunk sections between the hip and the shoulder; children and old age (A2 thin);
turning and stairs (H2).

**Trees** (E1, E2): branch angles by order for oak, maple, birch, beech, Douglas fir, spruce, pine, willow
(measured, e.g. by laser scans); branch length and radius ratios per order from field measurement (Bentley
et al. 2013; Malhi et al. 2018); whorl spacing of conifers; olive, coconut, baobab and acacia forms.

**Terrain and water** (F3, G2, G3): colour and roughness of rock, soil, sand, snow by type (measured);
the steps of the erosion methods as published; water colour by depth and by Jerlov type; a waterfall's
path; eddies and standing waves' places; lakes' shores.

**Not research**: grass and tree costs on the integrated GPU (measured here, not looked up); the undead's
wasting and a dragon's six limbs (no measurement exists: the engine's own, said so).

## D. Questions only the owner can answer

Each with the answer this note would choose, so the lead can decide most without the owner.

1. **The name, Exemplaria.** Chosen: yes. Lead can decide.
2. **Fantasy creatures have no measurements.** May the engine set their numbers itself, from the nearest
   real plan (a dragon's legs from big cats, its wings from bats and pterosaurs scaled by C4's loading),
   each such number marked `own` with its reasoning? Chosen: yes; there is nothing else to measure, and
   the marking keeps it honest. Lead can decide.
3. **A dragon with four legs and two wings, or a wyvern?** Chosen: both, as two plans; the four-legged one
   first, because the owner said "dragons". Lead can decide.
4. **Undead early as skeletons, fleshed undead with people.** Chosen: yes (section A.10). Lead can decide.
5. **A copy, never a reference.** The roadmap's words already say a project copies; chosen as written.
6. **Research round seven** (section C), and **signing in to Dryad** for three CC0 data sets the delivery
   could not reach. Only the owner can ask for the first and do the second. Chosen: ask for C's quadruped
   girths and necks first: without them every animal's body is the engine's own guess.
7. **Numbers from Wikipedia under CC BY-SA** (C10, D3 and some of J22): facts are used with the source
   named, as the research README's rule is; chosen: use them as facts and prefer the primary source as
   each is typed. The owner may prefer none from such pages.
8. **Pixel-art output in the 2D baker.** Chosen: yes, as an option under the project's palette.
9. **Which kinds first for Sepulcra's maps 2 and 3** (the frozen and the volcanic): the lead can choose
   them from the plans built first (a skeleton, a wolf, a machine) and say so to the owner.
10. **Faces and hair are a separate instance's** (the owner's words). The note gives that lane only what it
    needs (A.12); when it starts is the owner's.
