# Fabrica: a base model from numbers, its skeleton inside, detail sculpted on

The order in which Specula makes a person or a creature, set by the owner on 2026-11-28. It is a
plan and an order of work, not a new crate: every step is a piece that exists or is already on the
roadmap. This page says how they join, what changes in their order, and what is noted for later.

## The owner's words

> "At some point, could we consider putting procedurally generated generator? It may make it
> easier to set up models like these, as mathematcally, everything has their boundaries."
>
> "It may be the way to make 3D models much easier to generate, and you can then sculpt in
> additional stuff like nails, faces and hand."
>
> "So we generate a base model, with animation rigs inside already as skeleton, male/female,
> resize as needed. And adding sculp note. All of this in Rust, with numbers to help set up forms."

And, earlier, the standing wish this serves: a skeleton with every figure, "so that a character is a
change and not a rebuild".

## The order

**numbers, then the skeleton, then the base surface, then sculpted detail, then one mesh.**

| Step | What it is | Where it lives | State (2026-11-28) |
|---|---|---|---|
| 1. Numbers set up the form | stature, weight, sex and a few traits in; every other dimension follows, each inside its measured range | `specula-corpus` ([CORPUS.md](CORPUS.md)); for other creatures a kind's numbers ([EXEMPLARIA.md](EXEMPLARIA.md)) | people: built and reviewed; creatures: the frame (S0) is merged |
| 2. The skeleton comes from the numbers, and it is the rig | joint centres and bone lengths from the same numbers; nothing is fitted afterwards | the corpus's frame; a plan's bones | people: built; a plan declares its own |
| 3. The base surface is grown round the skeleton | one distance field for the whole body, meshed once, then simplified; skin weights from the same skeleton | the `body` shape in `specula-model` (stage S1); research R8-B1 to B4 | **next**, after the sculpt branch merges. The older figure ([FIGURE.md](FIGURE.md)) is built from columns and does not look right: its mends are made here, as the body's first test, and not as a lane of their own |
| 4. A resize is a change of numbers | the skeleton and the surface move together; a character is a change, never a rebuild | steps 1 to 3 | follows from 3 |
| 5. Detail is sculpted on at named places | a face, a hand, nails: pieces that are themselves named and bounded, added at anchors the base keeps | the shape library's forms as sculpt nodes ([FORMAE.md](FORMAE.md), the stage called 5b); the base keeps its anchors through meshing | open; moved up in part 4's order by this page |
| 6. One mesh, with its levels of detail and its rig | the detail is part of the one field, so a nail grows out of a finger and is not stuck on it | the sculpt mesher | its branch is in its last review round |

## What the bounds are for

Every number has a range, and a plan declares the relations its numbers must keep. So the engine can
say **before it builds** how large a thing can be, how many parts and triangles it can have, and
whether any draw of a kind could make a broken body: the sample library's reach does this today for
a plan's relations (EXEMPLARIA.md, "For the plans' lanes"). The same holds a level up: a base that is
bounded can promise the anchors a detail is attached to, and a detail that is bounded can promise it
fits there.

## What changes in the order of work

- **Stage S1 (`body`) is built with a person as its first test**, from the corpus's numbers and frame:
  the figure rebuilt as a `body` must measure as the figure does (its own test's table), and it is
  looked at in clay and curvature against the faults FIGURE.md lists (a trunk like a column, tubes
  for legs, a seam at the neck). "People last" in EXEMPLARIA.md's order becomes: **the base person
  comes with S1; people's kinds, faces, hair and the walk come later**, as they did.
- **The `body` keeps its anchors.** A body's named places (a fingertip, the face's region, a joint)
  come out of the meshing as anchors, as the shape library's forms carry theirs, so step 5 has
  something to attach to.
- **The form as a sculpt node (5b) comes before faces and hands**, not after everything else in
  part 4.
- A quadruped, a bird or a dragon is the same order with another skeleton and other numbers: their
  plans (EXEMPLARIA.md, section 3) do not change.

## Noted, not designed: a plan as data

Today a kind is data and a plan is Rust (`tree`, `wheeled`, `box_creature`). The owner's first
sentence above asks for the plan to be data too: parts, how they attach, repeat, mirror and taper,
every number bounded, so that a new sort of thing is set up without writing Rust. It is **not
designed and not started.** It is to be drawn out of three or four plans written by hand (trees,
machines, a quadruped), which are the evidence for what the format must say, and validated as Lex
validates gameplay rules ([LEX.md](LEX.md)): typed text, checked, compiled, the same on every
machine. Open before any design: which things it covers (rigid and branching things first; a skinned
creature's base through the `body`); how a join stays closed when it is declared and not coded; how
the reach's check of bounds generalises to every derived number; where motion comes from. It is
raised again when the third plan written by hand lands.

## The base surface from the measured body

Steps 1 to 3 for a person, first slice (2026-11-28, `crates/specula-model/src/homo.rs`): a mannequin
whose measured lengths, breadths, depths and girths are its body's. No muscles, hands, feet, face or
hair. A recipe asks for one by numbers, with the old figure's fields but its part:
`{"op": "homo", "sex": "female", "stature": 1.62, "build": 0.5, "traits": {"legs": 1}}`. The engine
makes it into a `body` shape (`Homo::recipe`), and the recipe reads that shape as it reads any
other, so a person gets every check a body gets.

**The skeleton is the body's frame.** It is posed as the old figure is (arms 35 degrees out from
hanging, an A-pose; legs 7 degrees apart). Every bone of the old figure's rig is a bone here,
between the same two joints and under the same name (`figure::BONES`; a test holds it). Two pairs
of bones carry flesh and are not in that rig: `clavicle_*`, from the top of the breastbone to the
shoulder joint, and `sole_*`, heel to toe on the ground. In the shape, an upper arm's parent is its
collar bone.

**Which dimension feeds which station.** Each station sits on its bone at the height where the
survey measured its dimension:

| Bone | Station | From |
|---|---|---|
| hips | low trunk | the engine's own: 0.85 of the hips across, 0.8 of the seat deep, its rounded end at the crotch height |
| hips, spine | waist | waist breadth, depth and girth (the squareness solved from the girth), at the navel's height |
| spine, chest | chest | chest breadth and depth, at the chest's height |
| chest | armpit, shoulders, neck base | the engine's own, at the axilla's and the shoulder joints' heights and the cervicale |
| thigh | hip joint, seat | the two thighs' tops are the hips at the seat: each reaches out to the hip breadth and is as deep as the seat; their squareness is solved so that a tape round both is the buttock girth |
| thigh | thigh | thigh girth, 1 cm under the crotch (the furrow's height is the engine's own), as broad as the room from 1.5 cm off the middle line leaves |
| thigh | lower thigh | lower thigh girth, 6 cm over the knee's middle |
| shin | calf, ankle, malleoli | calf girth (at 0.30 of the shin: the engine's own), ankle girth (at 0.92), the breadth across the malleoli |
| neck | neck | neck girth, a third of the way up |
| head | widest | head breadth, length and girth (the squareness from the girth), a quarter of the way from the ear to the top |
| clavicle | shoulder | acromial height (the shoulder's top, and 1 cm of skin) |
| upper arm | shoulder | half of bideltoid breadth less biacromial breadth, out past the joint |
| upper arm, forearm | upper arm, forearm, wrist | flexed biceps and forearm girths, wrist girth |
| hand | knuckles, fingertips | hand breadth and girth at the knuckles; a mitten to the hand's length |
| foot, sole | heel, ball, toes | heel breadth, foot breadth at the ball, the foot's length |

**The engine's own estimates** (each a number in `homo.rs` beside a comment): every station of the
table marked so; a section is round where the survey gives only a girth; the wrist is 1.16 to 0.84
across to deep and the elbow 0.92 of the forearm (the old figure's); the knee 0.93 of the lower
thigh; the chest is as square as the waist (research A13: no superellipse fits the survey's chest);
the foot's heights at the heel, the ball and the toes.

**What the field could not be asked for, and what it cost:**

- *One squareness a bone.* So the hips are not a station of the trunk: the seat is the thighs' tops.
- *A section is centred on its bone.* A woman's thighs' tops, centred on joints nearer the middle
  than half her hips, overlap at the seat.
- *A bone that steps in size or in proportion along itself has a weak field everywhere* (its `L` is
  large, so its value off its surface is a small number), and the join of the parts reads a small
  value as near: the first draft closed the trunk at the crotch with a small section 5 mm under
  the seat, and every surface within half a metre swelled by 1.3 to 2.4 cm (an arm's girth 30%).
  The field was not changed (another lane is in it); this slice has no such step. Measured, and
  reported to the lead: a surface's join should not read a bound as a distance.

The tolerances, each with its reason beside it in `homo.rs`: a length 1% and no less than 2.5 mm (the
mesher's cell is 1.4 cm); a girth 2%. Looser, each for a reason that is the slice's, and none hidden
by moving a station: the chest's girth from 17% short to none over (A13); the waist's and the chest's
breadth and depth 2.5% (each is taken at a joint of two level ends, where the join's width rises from
nothing); the shoulders' breadth (arms hanging, as the survey measured it) from 1% narrow to 4.5%
wide (the frame puts each shoulder joint under its acromion, and the arm is as round as its flexed
biceps from there); the ankle's girth from 2% short to 9.5% over (3 cm above its joint with the foot,
whose join widens it, the more on a short shin); the wrist's girth from 2% short to 3% over (at its
joint with the hand); where the legs part from 3% low to 1% high (a woman's thighs' tops,
centred on their joints, overlap); the arm to the
fingertip from 1.5% short to 1% long (a station is at most twice its bone's length out).

**Measured** (`crates/specula-model/tests/homo_bodies.rs`, which reads these two tables and fails when a row changes): each body built through its recipe at its own resolution (its stature in cells of 1.37 cm, at most 128; where the body needs more work there than a build may spend, as the median man joined 20 cm wide does and the tallest heaviest woman joined 10 cm wide (none of the bodies at the corpus's limits at the shape's defaults since the pelvis slice: the tallest heaviest woman builds at 128 in one meshing), the recipe meshes it once on the grid about half as fine, counts that mesh's work, takes the finest step of 8 down from the first, 48 at least, whose work grown as the square of the resolution fits (measured, it grows as the 1.8th to the 2.2nd power), and meshes that once, keeping the half grid's mesh if it needs more after all: at most three meshings (two for the man, who builds at 64, the half grid itself; three for the woman, who builds at 88), every try that is not the mesh used charged to the build's search (`MAX_PERSON_SEARCH_WORK`, three times a build's work) and the grid first tried said in the answer (`resolution_from`, `meshings`, `search_work`); a resolution the recipe gave is refused from the count, with the step it says fits), one closed surface, and measured with the old figure's own measuring (`figure::measure`: a level cut, or one square to a limb's bone at its station, its breadth, depth and tight girth; the hip breadth and the head's breadth and length are the greatest over their band, as the survey takes them; the shoulders on the same body with its arms hanging). The median man and woman are the survey's mean stature and weight, at which every dimension is its mean. Their meshes are pinned, the same bytes in debug and release: `0xe8de2d688aaebfc0` and `0xdbfcf097ba16f3c0`.

**The median man:**

| Measure | Dimension | Body, cm | Mesh, cm | Off | Held to |
|---|---|---|---|---|---|
| stature (as posed) | stature | 175.0 | 175.4 | +0.2% | -1.0% to +1.0% |
| shoulder breadth | bideltoid_breadth | 51.0 | 52.6 | +3.1% | -1.0% to +4.5% |
| chest breadth | chest_breadth | 28.9 | 29.0 | +0.1% | -2.0% to +2.0% |
| chest depth | chest_depth | 25.4 | 25.4 | +0.0% | -2.0% to +2.0% |
| chest girth | chest_circumference | 105.9 | 90.3 | -14.7% | -17.0% to +0.0% |
| waist breadth | waist_breadth | 32.6 | 32.7 | +0.3% | -2.0% to +2.0% |
| waist depth | waist_depth | 23.8 | 23.9 | +0.4% | -2.0% to +2.0% |
| waist girth | waist_circumference | 94.1 | 94.3 | +0.3% | -2.0% to +2.0% |
| hip breadth | hip_breadth | 34.6 | 34.4 | -0.5% | -1.0% to +1.0% |
| buttock depth | buttock_depth | 24.6 | 24.7 | +0.5% | -1.0% to +1.0% |
| hip girth | buttock_circumference | 102.0 | 101.8 | -0.1% | -2.0% to +2.0% |
| leg length (crotch height) | crotch_height | 84.0 | 83.8 | -0.2% | -3.0% to +1.0% |
| thigh girth | thigh_circumference | 62.5 | 62.6 | +0.2% | -2.0% to +2.0% |
| knee girth (lower thigh) | lower_thigh_circumference | 40.9 | 41.0 | +0.2% | -2.0% to +2.0% |
| calf girth | calf_circumference | 39.2 | 39.3 | +0.3% | -2.0% to +2.0% |
| ankle girth | ankle_circumference | 22.9 | 23.9 | +4.1% | -2.0% to +9.5% |
| upper-arm girth | biceps_circumference_flexed | 35.8 | 35.9 | +0.3% | -2.0% to +2.0% |
| forearm girth | forearm_circumference_flexed | 31.0 | 31.1 | +0.4% | -2.0% to +2.0% |
| wrist girth | wrist_circumference | 17.6 | 17.9 | +1.7% | -2.0% to +3.0% |
| neck girth | neck_circumference | 39.8 | 39.9 | +0.4% | -2.0% to +2.0% |
| head breadth | head_breadth | 15.4 | 15.4 | -0.1% | -1.6% to +1.6% |
| head length | head_length | 20.0 | 20.0 | +0.1% | -1.3% to +1.3% |
| head girth | head_circumference | 57.4 | 57.0 | -0.7% | -2.0% to +2.0% |
| arm, shoulder joint to fingertip | upper_arm + forearm + hand | 76.2 | 76.0 | -0.2% | -1.5% to +1.0% |

**The median woman:**

| Measure | Dimension | Body, cm | Mesh, cm | Off | Held to |
|---|---|---|---|---|---|
| stature (as posed) | stature | 162.3 | 162.7 | +0.3% | -1.0% to +1.0% |
| shoulder breadth | bideltoid_breadth | 45.0 | 46.2 | +2.6% | -1.0% to +4.5% |
| chest breadth | chest_breadth | 26.9 | 27.0 | +0.3% | -2.0% to +2.0% |
| chest depth | chest_depth | 24.7 | 24.8 | +0.3% | -2.0% to +2.0% |
| chest girth | chest_circumference | 94.7 | 86.6 | -8.6% | -17.0% to +0.0% |
| waist breadth | waist_breadth | 30.0 | 30.2 | +0.5% | -2.0% to +2.0% |
| waist depth | waist_depth | 21.3 | 21.4 | +0.6% | -2.0% to +2.0% |
| waist girth | waist_circumference | 86.1 | 86.5 | +0.5% | -2.0% to +2.0% |
| hip breadth | hip_breadth | 35.4 | 35.2 | -0.6% | -1.0% to +1.0% |
| buttock depth | buttock_depth | 23.3 | 23.4 | +0.3% | -1.1% to +1.1% |
| hip girth | buttock_circumference | 102.1 | 101.9 | -0.2% | -2.0% to +2.0% |
| leg length (crotch height) | crotch_height | 77.6 | 77.3 | -0.4% | -3.0% to +1.0% |
| thigh girth | thigh_circumference | 61.6 | 61.7 | +0.1% | -2.0% to +2.0% |
| knee girth (lower thigh) | lower_thigh_circumference | 40.1 | 40.2 | +0.3% | -2.0% to +2.0% |
| calf girth | calf_circumference | 37.3 | 37.4 | +0.3% | -2.0% to +2.0% |
| ankle girth | ankle_circumference | 21.6 | 22.7 | +5.2% | -2.0% to +9.5% |
| upper-arm girth | biceps_circumference_flexed | 30.6 | 30.7 | +0.4% | -2.0% to +2.0% |
| forearm girth | forearm_circumference_flexed | 26.4 | 26.5 | +0.3% | -2.0% to +2.0% |
| wrist girth | wrist_circumference | 15.5 | 15.6 | +1.0% | -2.0% to +3.0% |
| neck girth | neck_circumference | 33.0 | 33.1 | +0.5% | -2.0% to +2.0% |
| head breadth | head_breadth | 14.8 | 14.9 | +0.5% | -1.7% to +1.7% |
| head length | head_length | 19.0 | 19.0 | +0.2% | -1.3% to +1.3% |
| head girth | head_circumference | 56.1 | 56.1 | +0.0% | -2.0% to +2.0% |
| arm, shoulder joint to fingertip | upper_arm + forearm + hand | 70.2 | 70.5 | +0.5% | -1.5% to +1.0% |

The 5th-percentile woman (1.52 m) and the 95th-percentile man (1.87 m) hold every tolerance too (since the working line's merge of 2026-12-05 the ankle and where the legs part are held looser, each by what the forty then read: `homo.rs` says by how much; the waist's and chest's breadths and depths are back at 2% since DISTANCE_FIELDS.md 7.13; worst: the ankle +6.6%, the shoulders +3.3%), and so do forty bodies drawn over the survey's statures, both sexes, builds from −1.8 to +2.2 standard errors with one trait at a time (a body the corpus refuses is drawn half a spread heavier), eight with a trait three spreads out; the test prints each measure's span over them, from its least to its greatest. The corners of the range are the next paragraph's.

**At the corpus's limits** (review 2 of the person, 2026-12-06; `bodies_at_the_corpus_limits_measure_their_bodies`).
Twelve more bodies are built and measured as the forty are: each sex at its shortest and tallest
stature and its lightest and heaviest weight for it (the body mass indices of the lightest and the
heaviest person measured), two median men with three traits at their limits at once, and the tallest lightest man and woman with `shoulders` +3 and `biceps` −3.

- *The shoulders (a rule, applied).* The survey's deltoids reach `r = (bideltoid − biacromial)/2`
  past the acromion, under which the frame puts the shoulder joint: 1.0 cm on the tallest lightest
  man and woman, 4.7 cm on the median man. Two things reached further, and neither was the
  deltoid's own section (moving it alone changed nothing): the collar bone's rounded end, as long
  as its end section's least half size (there `0.6` of the biceps' radius, 2.6 cm), and that
  section's outer side. The rule: nothing of the shoulder reaches past `r`. The collar bone's
  last station moves toward its head by what its cap would overrun, `t = min(1, 1 + (r − m)/ℓ)`
  (`m` the cap's length, `ℓ` the bone's), and the upper arm's shoulder section is `r` deep on its
  outer side (its depth behind, DISTANCE_FIELDS.md 7.12) where `r` is under the depth it keeps
  inside. Where `r` is at least those, nothing changes (the median man's and woman's bytes did
  not move). The two thin tall bodies read +6.0% and +6.5% (from +11.4% and +10.9%). What is left
  is the arm itself: as round as its flexed biceps (4.4 cm) round a bone under the acromion, it
  stands 3.4 cm past the deltoids' line. Moving the upper arm's middle inward by that much (an
  offset) made it wider, not narrower (+6.7%): not adopted. The woman's upper-arm girth then reads
  +2.7% (+2.0% before): the outer depth weakens the arm's field.
- *The shoulder's floor (review 3 of the person; the engine's own estimate).* With traits at their
  limits the corpus accepts deltoids narrower than the acromions: over its accepted bodies `r` is
  as low as −1.09 cm (the tallest lightest woman with `shoulders` +3, `biceps` −3, `chest` −3),
  which no shoulder has, and a depth of nothing, which the field refuses (so the rule above
  refused such bodies). The outer depth is now `max(r, 0.2 b)`, `b` the flexed biceps' radius
  (`homo::SHOULDER_OUTER_LEAST`): over every stature and weight the corpus accepts with no trait
  set, the least `r` is 0.233 `b` (the tallest lightest man; 0.26 for the woman), so the floor
  moves no such body. Swept: no body the corpus accepts, at three statures and three weights a
  sex with every trait alone at ±3 and `shoulders`, `biceps` and `chest` at −3, 0 and +3 together
  (966 bodies), is given a section the field refuses. The tallest lightest man and woman with
  `shoulders` +3 and `biceps` −3 (`r` −0.17 and −0.43 cm) build and read wide at the shoulders
  (+8.4%, +10.2%), the upper arm (+5.1%, +8.2%) and the neck (+2.2%, +2.9%): named below.
- *The thighs of the shortest heaviest man (traced; mended by the pelvis slice below).* Until the
  pelvis slice his thighs were one piece 2.2 cm under the crotch (the thigh girth read +52.9%: the
  cut square to the thigh met the middle line 1.2 cm under the station, which is 1 cm under the
  crotch). The cause, by removing bones: the two thighs alone part 3 mm under the crotch; with
  the trunk's bone they part 2.2 cm under it, and
  moving the trunk's end 3 cm up moved that only to 1.6 cm (review 4: 2.03 to 1.59 cm, its
  divisor rising to 8.6). His seat is 4.5 cm over his crotch, and there
  each thigh's top, centred on its joint, crosses the middle line (his hip joints are 8.7 cm out,
  half his hips 18.2 cm), so the thighs come apart over 5.5 cm with the join holding them. Rules
  tried, each with numbers on every corner (scratch probes, not kept): the furrow's section
  centred in the room from `g` off the middle line to 0.985 of the hips (an offset outward) with
  `g` 1.5 to 3.5 cm, its depth held to 0.9 of the seat's and its own squareness solved from the
  girth; the same with the thighs' tops also centred in their room. Only the last parts him
  (thigh +1.6%, crotch −2.2% at `g` 2.5 cm), and it raises the hull round the tops over the hip
  girth (+2.8%; +2.0% on the tallest heaviest man) and the buttock depth (+1.6%; +1.1%), and with
  a cap of 0.85 the waist of the shortest heaviest woman swells (+2.9%): a section that changes
  its offset or squareness along the thigh weakens its field, and the join swells what is near.
  Not adopted: the mend wants the thighs' tops and the trunk's end reshaped together.
- *Named, not mended:* the test lists every measure still off its tolerance at the limits, what it
  reads and why (`OUT_AT_THE_LIMITS`); a listed measure that grows worse, or comes back within its
  tolerance, fails the test. Eighteen measures on eight bodies: the shoulder's floor's six above;
  the two shoulders and the arm above, the chest girth of the two heaviest men (−17.4%, research
  A13) and the shortest heaviest woman's ankle (+10.0%, the forty's ankle on the shortest shin);
  and six on the short room's worst, the shortest heaviest woman with `waist` +3 (below, "The
  short room"): thigh girth +58.3%, crotch −4.7%, buttock depth +7.4%, hip girth +6.1%, hip
  breadth +4.0%, ankle +9.7%.
  Until the pelvis slice there were eighteen on nine: also the shortest heaviest man's thigh,
  crotch (−3.3%), buttock depth (+1.7%) and waist depth (+2.5%), and the two median men with
  traits at their limits (waist depth +2.2%; hip breadth −1.1%). No tolerance was widened.
- *A caller is told (review 3 of the person).* The list is `homo::OUT_AT_THE_LIMITS`, with the
  bodies `homo::LIMIT_BODIES`, and the test reads them. The measures are held over the range the
  forty cover (`homo::held`): statures at least 5 mm inside the survey's least and greatest,
  builds from −1.8 to +2.2, at most one trait set (to its limit of ±3), at the shape's own pose
  and join. A body outside it still builds, and its answer carries a note (`Model::notes`, at
  most 640 bytes, `homo::limits_note`): that it is outside, the worst known miss (the chest girth
  −17.4% of the shortest heaviest man, too square, research A13; until the pelvis slice it was the
  thigh girth +52.9%, his thighs fused into one piece under the crotch), the measures known to be
  off on the listed body nearest it, and this section. Every body here is outside; the four named
  bodies and the forty are inside and say nothing.

**The pelvis and the thighs, derived** (2026-12-06, slice c1; its numbers from a scratch probe of
the fields, not kept, and the person's tests). Words: `y_c` the crotch height, `y_b` the buttock
height, `y_w` the waist's (each the survey's, on the posed figure); `H` half the hip breadth, `S`
half the buttock depth, `G_b` the buttock girth, `G_t` the thigh girth, `r = G_t/2π`; `(a_w,
b_w)` the waist's half breadth and depth; `θ` the legs' spread (7°), `x_b(y)` the thigh bone's
distance off the middle line at height `y`; `k` the join's width (the shape's 0.02 m); `P(a, d,
n)` the perimeter of the superellipse `|x/a|^n + |y/d|^n = 1`; `L` a part's divisor (DISTANCE_FIELDS.md
7.3), `F` its field.

1. *The girth of a section* is `P(a, d, n)`, computed as an inscribed polygon of 8,000 sides
   (`homo::perimeter`): under the true length, by at most 2.6e-8 of it against 256,000 sides for
   `n` from 2 to 12 and `d/a` from 0.3 to 3. With a back depth unlike the front's it is the mean
   of the two halves' `P`. The hull of two equal convex sections side by side, middles `2c`
   apart, is `P + 4c`.
2. *The trunk cannot carry the seat.* A bone's end is a cap as long as its end section's least
   half size. The seat lies `y_b − y_c` over the crotch, 0.5 to 8.3 cm on the twelve limit
   bodies, while its least half size `S` is 8.8 to 19.2 cm: a trunk ending at the crotch would
   step from about `S` to under `y_b − y_c` over `y_b − y_c`, a slope near 3 and a divisor near
   5. The old low trunk (0.7 `H` by 0.8 `S`, a step to the waist) had `L` 4.3 on the shortest
   heaviest man and 5.0 on the tallest heaviest: a weak field reads far points as near, and the
   join held the thighs to it. So the seat stays the thighs' tops, and **the trunk under the
   waist is a column of the waist's own section** (`L = 1`: no step), its rounded end at `y_c` on
   the middle line: the station sits `min(a_w, b_w)` over the crotch.

   *The short room.* With `R = y_w − y_c`, `m_w = min(a_w, b_w)` and `g` the stations' spacing
   (`4 · 0.02` of the bone), the column fits when `R ≥ m_w + g`. Over a grid of 4,476 bodies the
   corpus accepts (nine statures by nine weights a sex, no trait or one trait at ±3; review 4's)
   48 do not, none in the held range: heavy bodies with `waist` +3 or `legs` +3, and one with
   `shoulders` −3; `R/m_w` 0.87 to 1.05. Two parts of the trunk reach down there:
   - *The hips.* A section that is the waist's at the waist and ends at the crotch shrinks by
     its whole size over less than `R`. Ending at a station of `s` times the waist's, `s m_w`
     over the crotch, a scaled copy of the waist's section has the slope `(a_w/m_w)(1 − s)/(ρ −
     s)` with `ρ = R/m_w < 1`, which rises with `s`: so at least `a_w/R > 1`, and `L ≥ √(1 + (1.5
     a_w/R)²)` (7.3's plain bone); that form holds for the scaled copy only. **For any plain
     section that steps there, `L > 1.8`** (review 5 of the person): an end section `(a_e, b_e)`
     whose least half size `m_e` is under `R` (its cap ends at the crotch, its station `m_e` over
     it) gives the axis least at the end the slope `(x_w − m_e)/(R − m_e) > 1`, `x_w` that axis's
     half size at the waist, since `a_w, b_w ≥ m_w > R`; with more stations the steepest segment
     is at least their mean; so `g > 1` and `L ≥ √(1 + (1.5 g)²) > 1.8`. (A sloped cap divides
     by `√(1 + σ²) + |σ|` instead, more than 2.4 there by review 5's count; not built.) Before
     this the room's shortfall was taken by such a step (the low
     station `s` times the waist's, the top the waist's): `L` 1.0 to 11.9 over the 48, the legs
     parting 0.3 to 4.0 cm under the crotch. **So in the short room the hips carry none of the
     waist's section: they are a column of one section, `s (a_w, b_w)` on both stations with
     `s = (R − g)/m_w`** (`L = 1`), its rounded end at `y_c`, and the waist's section is the
     spine's first station alone.
   - *The spine's head cap.* The waist's own section on the spine's first station has a level cap
     (measured: its end lies `m_w` under the waist, to 0.01 cm, on all 48), so when `R < m_w` it
     passes the crotch by `m_w − R`: on 35 of the 48, by up to 2.15 cm (the sweep holds 35 and
     2.1492 cm exactly; the field's parting (d) holds on 8 of the 48, none of the 35, and the
     closed form's `δ*` is 0.47 cm at most). There the trunk's end is
     the spine's, under the crotch, whatever the hips are, and the legs part about `m_w − R` lower
     than the derivation below says. **(d) also fails on 5 of the other 13** (review 5, its point
     6: 48 − 35 = 13 whose cap does not pass the crotch, (d) holding on 8 of them), whose caps end
     0.01 to 0.39 cm over the crotch (measured, release, 2026-12-06; on the 8 that hold, 0.41 to
     1.12 cm), within the join's width of it; **the cause on those 5 is not traced.** A cap is shortened only by tilting it (7.3: on the axis it
     reaches `m/(√(1 + σ²) + |σ|)`, and that end's divisor is the same `√(1 + σ²) + |σ|`, so a
     cap ending at the crotch costs `m_w/R`, at most 1.15 here); that needs the spine's profile
     to grow from the waist, which this slice does not change.

   **What is derived, what was tried, what is left.** Derived: the hips' column (above; `L = 1`
   on all 48) and why no section that steps can do better. Tried and failed: a bound on where
   the legs part, `(y_c − y_s) + L_s δ*` (the cap's overreach and the spine's divisor times the
   closed form's parting), which the field does not hold. Left: the spine's cap, which passes the
   crotch on the bodies counted by `the_short_room_holds_its_derivation`; deriving it (a tilted
   cap, or a section of 7.12's form) is not done. **So the short room is a known fault, named and
   told:** `homo::in_short_room` is the shaping's own test; such a body is never `homo::held`, and
   its note says it is in the short room and names the short room's worst known miss. The worst
   of the grid's corners measured on the mesh, the shortest heaviest woman with `waist` +3, is a
   limit body (`homo::SHORT_ROOM_WORST`) with her six rows above; in the field check (d) is known
   on her (the cap past her crotch, which the check reads), and in the outlines test her crotch.
3. *Where the legs part.* On the middle line under the trunk's end, the trunk reads the distance
   `δ` down (`L = 1`) and each thigh `f`, equal by symmetry. 7.9's join of `(δ, f, f)` is, for
   `δ ≤ f` and `Δ = f − δ < k`, `J = δ + λ − k/2 − (λ² + 2(λ − Δ)²)/(2k)` with `λ = (k + 2Δ)/3`;
   for `δ > f` and `Δ′ = δ − f < k/2`, `J = f + λ′ − k/2 − (2λ′² + (λ′ − Δ′)²)/(2k)` with `λ′ =
   (k + Δ′)/3`; past that `J = f − k/4`. Written out, the first piece is `J = δ − (k − Δ)²/(3k)`
   and the second `J = f − (k² − kΔ′ + Δ′²)/(3k)`; each rises with `δ`. The legs part at the
   `δ*` where `J = 0` (`homo::parting`), with `u = k − f`:
   - `δ* = 0` for `f ≥ k`;
   - `δ* = [(3k − 2u) − √(9k² − 12ku)]/2` for `k/3 ≤ f < k` (the first piece's smaller root:
     `3kδ = (u + δ)²`);
   - `δ* = f + [k − √(12fk − 3k²)]/2` for `k/4 < f < k/3` (the second's: `Δ′² − kΔ′ + k² − 3kf =
     0`).

   So `δ*/k` is 0.340, 0.229, 0.134 and 0 for `f/k` = 0.33, 0.4, 0.5 and 1, and `δ* = 0.3k` at
   `f = (1.3 − √0.9)k = 0.3513k` (`homo::THIGH_FIELD_FLOOR`). **No parting for `f ≤ k/4`**: the
   two thighs' own join then fills the middle line (`J = f − k/4 < 0` far down), the trunk only
   lowers it further, and the crotch is the thighs'. At `f = k/4` exactly `J` is 0 on the whole
   half-line from `0.75k` down: a limit, not a parting. (Derived by the lane and re-derived by
   review 4, which found the pieces equal to the coded join to 2.2e-16 on a grid.) (The spine's cap, `b_w` under the waist, comes within 1.7 to 2.3 cm
   of the crotch on the four heaviest bodies; its value is unlike the others', and it moves the
   parting by under a millimetre.)
4. *How far off the middle line the thighs stand.* Near a thigh's inner side its gauge gives `ψ`
   at least the distance of the side off the middle line square to it, `x_in cos θ` (the least
   half size is the breadth there), so `f ≥ x_in cos θ/L_t`: at least, not at most. **Each
   thigh's inner side is a line parallel to its bone, `x_in = k` off the middle line at `y_c`**
   (`homo::THIGH_PARTING`, one join width; the engine's own choice of the bound below): then
   `f ≥ k cos θ/L_t`. Over the fifty-four bodies `L_t` is 1.13 to 2.98, which alone gives only
   `f/k ≥ 0.33` and `δ* ≤ 0.34k`; what holds `δ* ≤ 0.3k` (6 mm) is the measured `f/k`, 0.372 at
   least (the median man with `thighs` +3 and `hips` −3), over the floor 0.3513. (The bound is
   met to within 0.13% on the field, not exactly: the inner side is its line only at the
   stations, and the field between them interpolates.) Measured on the field: the
   legs part 0.05 to 0.55 cm under the crotch (at a half join width, `x_in = k/2`, 0.45 to 2.8 cm:
   the thighs' `L_t` reaches 3 there and `f` falls under `k/4`). On the mesh the crotch reads
   −0.83% to −0.11% over the forty. `L_t` comes from the thigh's proportion falling from deep at
   its top to round at the knee (7.12's `4k` term) and, on short seats, from the seat's and the
   furrow's sections lying 1.5 cm apart: not from the side's line, whose offset changes as the
   breadth does. **`x_in` is the shape's own join width, 0.02 m, whatever `smooth` a recipe
   gives** (review 4): the rule `x_in = k` holds only at the shape's own join, which is where the
   measures are held. At a wider join `f/k` falls under ¼ and, as point 3 says, the legs do not
   part at the crotch: measured on the median man (release, 2026-12-06, the field test's own
   checks and the middle line read down in 0.1 mm steps), at `smooth` 0.02 `f/k` 0.573, the
   closed form's parting 0.18 cm and the field's 0.18 cm; at 0.1 `f/k` 0.115 and the legs part
   15.9 cm under the crotch; at 0.2 `f/k` 0.057 and 84.0 cm, the whole leg (the median woman: 0.14
   and 0.14 cm, 15.8 cm, 77.7 cm). (a) and (b) hold at every width (`|L − 1|` 1.07e-6, the trunk
   at the crotch under 0.001 mm). **So a join wider than the body's widest is refused** (lanes
   16 and 17):
   - *The widest join.* With the inner side held at 0.02 m, each thigh's own field `f` at the
     crotch on the middle line does not depend on `k` (the join's width enters only where parts
     meet; measured from 0.02 to 0.2: 11.46 mm on the median man, 12.25 on the median woman,
     7.75 on the shortest heaviest man). Point 3 then puts the parting within 0.3 `k` for every
     `k ≤ k_max = f/φ`, `φ = 1.3 − √0.9` (`Homo::widest_join`; by point 4's bound at least `x_in
     cos θ/(φ L_t)`): 32.6, 34.9 and 22.1 mm on those three, 49.6 and 49.9 mm on the tallest
     lightest woman and man.
   - *Why not let the inner side follow `k`* (`x_in = k`, the rule's own form at any width).
     Measured and not taken: `f/k` is then not monotone in `k` (the median woman 0.297 at 0.05,
     0.413 at 0.08), the thigh's divisor `L_t` grows from 1.8 to 11.3 by 0.1, and past `k` near
     `H` the seat has no section at all. caro has no width for the crotch's three-way join of
     its own (a bone's `smooth` narrows only the seam at its head), so the width cannot be held
     there alone.
   - *The rule, one rule with one named exemption* (review 5 of the person, its point 4). **A
     width `k` is taken where `f/k ≥ φ`** (so `k ≤ k_max`, and the legs part within 0.3 `k`);
     **exempt: no width at or under the shape's own 0.02 is refused** (a narrower width a recipe
     asks is not checked; review 6 of the person), and where `f/0.02 < φ` the parting is
     lower than 0.3 `k`, as "Under the floor" below says (the 16 held men there, and 37 bodies of
     the grid outside the held range, whose `f/k` at 0.02 is 0.290 to 0.351). The 16 held men do
     not satisfy the rule; they satisfy the exemption. So the same `f/k`, about 0.31, is taken at
     0.02 and refused at a wider width. Read in `f/k` alone that is inconsistent; read in what
     each width promises it is not: a width a recipe chooses promises the parting within 0.3 `k`
     and nothing more, while the shape's own width promises the measures, which are held at it
     alone (`HELD_INSIDE`) and were checked on the field at each body's own `δ*` (16 of 16) and on
     the mesh (3 of 16). A join wider than `max(k_max, 0.02)` is refused at its `smooth`, with
     the width asked and the body's widest as the error's numbers; the error says the legs part
     lower than 0.3 of the width (with the closed form's depth) where `f > k/4`, and that they
     fuse only where `f ≤ k/4` (`a_join_wider_than_the_bodys_widest_is_refused`: on the three
     bodies, 0.02 and a tenth of a millimetre under `k_max` build and hold the field check's four
     checks; a tenth over, 0.05, 0.1 and 0.2 are refused).
5. *Each thigh's sections.* At the seat and the hip joint: from its inner side `x_in(y_b)` out to
   `H`, half breadth `(H − x_in)/2` (times `cos θ`, square to the bone), its middle off the bone by
   what puts it there, `S` deep, and its squareness `n` from the hull: `P((H − x_in)/2, S, n) =
   G_b − 2(H + x_in)`. `n = 12` is never too short over review 4's grid; **`n = 2` is too long
   round on 1,693 of its 4,476 bodies, 462 of them held** (review 4, point 4), and there the girth
   gives (lane 16, 2026-12-06):
   - *What is over-determined.* At the seat the body gives three numbers, `2H`, `2S` and `G_b`.
     With the inner side held at `x_in` (point 4: it keeps the crotch) and every squareness at least
     2 (the field's range), the hull `P((H − x_in)/2, S, n) + 2(H + x_in)` is least at `n = 2` for a
     given `H` and `S`, so where that is over `G_b` one of the three must give. Moving the inner side
     in at the seat (the tops crossing the middle line: as one shape, `P(H, S, 2)`, the hull is
     under `G_b` on every body of the grid) moves it at the crotch too, 0.5 to 8.3 cm under, where
     `f/k` is 0.372 against the floor 0.3513: not taken.
   - *The breadth is not carried elsewhere.* The survey's hip breadth is the greatest over a band
     (the mark's `Most`, from the crotch up to the hip height), and the frame's hip joint is the hip
     height on every body of the grid (to 0.01 cm): the top of that band. So a seat narrower than
     `H`, with `H` at the hip joint's station, keeps every number in closed form. Built and
     measured (the worst held body below): the girth −0.05%, but the breadth −1.42%, past its 1%:
     the seat lies 0 to 2.9 cm under the joint (on 37 bodies over it), the joint's section is square
     to the leaning bone, and the level cut at the joint's height meets the outer side about a
     third of the way to the seat's narrower section. Not taken.
   - *So one gives, and the cheapest is the girth.* Making the hull `G_b` by `S` alone (solved at
     `n = 2`) costs 4.15% of the depth, by `H` alone 3.47% of the breadth, on the worst held body:
     2.2 and 1.8 times the girth's 1.904%, in measures whose tolerance (1%) is half the girth's.
     **So `n = 2`, `H` and `S` as measured, and the girth reads over by `E = (P((H − x_in)/2, S, 2)
     + 2(H + x_in) − G_b)/G_b`** (`homo::seat_excess`; the thigh's squareness is then said to be
     the engine's own, an ellipse). Over the grid (`the_seats_excess_over_review_4s_grid`, held
     exactly): `E` at most **1.904%** held (the man of 1.554 m and 87.8 kg with `waist` +3), 2.302%
     outside; over 1% on 56 held bodies, over 1.5% on 11. On the mesh the two worst held of two
     traits (`the_held_seats_furthest_over_measure_their_bodies`) read hip girth +1.64% (`E`
     1.904%), hip breadth −0.36%, buttock depth +0.30%; and +1.22% (`E` 1.644%, `hips` +3),
     −0.47%, +0.09%: each measure within its tolerance. The mesh reads the girth 0.26 to 0.42 of a
     point under `E` there (its vertices lie inside a curved surface); that margin is measured, not
     derived, and only these two of the 462 are built.

   At the furrow (1 cm under the crotch, the engine's own): from
   its inner side to 0.985 `H`, as broad as that room and at most `r`, at least `0.6 r`, and as
   deep as `P(a, d, n) = G_t` needs at the seat's `n` (a depth always exists). Where the room is
   under `0.6 r` (least over the fifty-four: 0.62 `r`, the median man with `thighs` +3 and `hips`
   −3) the thigh reaches past 0.985 `H` outward: its inner side, which keeps the crotch, never
   gives. Under the seat: halfway, as before. **0.985 and 0.6 are not derived: the engine's own
   estimates** (review 4), carried over from the old figure's thighs (`figure.rs`, 2026-11-17,
   "thighs that fit the hips", where they were set while every breadth and depth of its level
   cuts was brought within 3% and its girths within 5%) through the first person; what either was
   chosen against beyond that is not recorded.

What it gave (release, every body built and measured as the forty): the shortest heaviest man's
thigh girth +0.21% (from +52.9%), crotch −1.04% (−3.27%), buttock depth −0.08% (+1.69%), waist
depth +0.98% (+2.52%); the median man with `thighs` +3 and `hips` −3 waist depth +0.23% (+2.15%);
with `legs` −3 hip breadth −0.87% (−1.06%): six rows leave `OUT_AT_THE_LIMITS`, none is added,
no tolerance moved. The forty hold every measure (crotch −0.83% to −0.11%, hip girth −0.37% to
+0.77%, buttock depth +0.03% to +0.65%, thigh girth +0.04% to +0.28%). The median man's and
woman's tables above and their pins were re-taken after it (their rows moved by at most half a
point, every one within its tolerance; the same bytes in debug and release), and the note's worst
known miss is now the heaviest men's chest girth. The tallest heaviest woman now builds at the
full grid of 128 in one meshing (1.23e9 work units, under a build's 1.5e9).

*The search's charge* (review 4 of the person, point 9; lanes 16 to 18; review 5, its points 1
and 4). A person's grid search kept a mesh whose own work fitted and whose charges after it did
not, and the build was refused after the mesh. **What review 5 saw** (an instrumented build): the
shape gains nothing after its mesh. The tallest lightest man at `smooth` 0.047 was meshed at 128
with 9,787 positions; assembling (`Shape::finalize_with_uvs`) splits a vertex where its faces turn
past the part's smooth angle (30°) and at texture seams, to 14,676 vertices, and the collider is
charged 600 for each assembled one: 1,467,588,035 + 24,467,500 + 8,805,600 = 1,500,861,135, over
by 861,135. Two people were refused at the collider (10,360,876 over: the second's search did not
take off what the first still owed), and with the default levels `[0.5, 0.25]` (a recipe without
`"lods"`) the median man at `lods[1]` (1,535,234,827), as were two of the thirteen limit bodies:
"every body builds" held only with `"lods": []`.

**Every charge after a person's mesh, in the order the build makes it** (`recipe.rs`,
`build_once`; `procgen::Owed`), with `V` the mesh's positions, `T` its triangles, `n` the
recipe's levels, `e` its paint edits, `p` the collider's charge a point (600 a hull, 30
otherwise):
1. the paint edits, `V · e · 12` (known);
2. `parts`, `V · 2,500` (known);
3. a body's field normals (`FieldNormals::shade`): none for a person, whose part has no field;
4. with `n > 0`, the coarse rebuild: the whole recipe again, this shape meshed whole on half its
   first grid (`(r_0/2)`, whatever grid is used), then that mesh's positions `V_c · 2,500`.
   **Counted** where a try of the search was that mesh (its probe at the half grid is, for every
   body first meshed on 128); **else the engine's estimate**: `W_c = W (r_c/r)^1.8` (the least of
   the measured powers 1.8 to 2.2), `V_c` and `T_c` by the square. The safe side only where the
   grid used is above the coarse grid: where a person is lowered under it (`r < r_c`, the
   tallest heaviest woman on 48 to 56 against a coarse grid of 59 to 64), `(r_c/r)^1.8` is under
   `(r_c/r)^2.2` and under-estimates; the build catches it, at the cost of a try (review 6);
5. each level simplified, `T · 3,000` (known), on every level less the first where the coarse
   rebuild is predicted to save (its triangles at most 0.8 of the mesh's; the build keeps it
   under 0.9): an estimate where `T_c` is;
6. the collider, `p` for each vertex of the first level **as assembled**: not known when the grid
   is chosen; **bounded by `3T`, proved**: the finalizing makes each vertex at one corner of a
   triangle and no other (on the bodies measured the assembled count is 1.16 to 1.63 `V`,
   about 0.6 to 0.8 `T`, so with a hull the bound reserves 1.3e3 to 1.4e3 work units a triangle
   more than is charged: about 30 million on the median man at 128, 2% of a build).

The same charges for the parts built before it, from their positions and triangles, and the
coarse rebuild the people among them were estimated to cost, are taken off what is left for it:
a second person reserves what the first owes. **Not reserved** (not known when the grid is
chosen): a part's or the recipe's operations after the mesh, later parts, other parts' coarse
rebuild, textures. A mesh is used only if its work and all of that fit what is left; a first mesh
that fits its work and not that is searched as one over its work, and so is one refused for its
triangles. The step searched for is the finest under the first whose work, positions and
triangles, grown from the counted mesh (by the power the first and the counted mesh give between
them where both were counted whole, else by the square), fit with their charges; one meshing
confirms it, else the counted mesh is used.

**The build verifies it, in part** (`build_recipe`): where a try runs past the build's work (a
charge refused at the build's own limit, or a person refused for its work), every person whose
grid that try chose within the reserve (not one given its `resolution`, not one for which no grid
was found to fit) is lowered by the square root of what the try fell short by, a step at least,
and the build is tried again; the whole work of the try that failed is charged to the people's
search (`MAX_PERSON_SEARCH_WORK`, three builds' work), and when that is spent, or no person can be
lowered, the refusal says how many tries were made, every person of the last try with its grid
and why the search may not lower it, and that fewer levels or a lower `resolution` costs less.
The person's stat `builds` says a build that was tried again. A person refused for its work names
the work it had, what the parts before it spent and what they owe; where no grid down to 48 fitted
the reserve it says so as the reserve's reading (an estimate of what follows the mesh, which does
not show that no build fits), and where the search's work ran out first it says that. The error's
`reasons` tell them apart: `person_reserve`, `person_search_spent` or `person_work`, then
`people_not_lowerable` or `people_search_spent` where the build stopped trying.

**What the search spends** (review 6, its fix 4). `MAX_PERSON_SEARCH_WORK` stops the search; it is
not a bound on what one build spends. The probes are capped by what is left of it, but each
person's first mesh, made on its first grid at up to the build's work `M` before the search, is
charged in full where it is not the one used, and a try's own work is up to `M`. So one build
spends at most `(4 + P) · M`, `P` the people of its last try: five builds' work for one person,
six for two (and what a refused meshing counts past its cap, a few thousand units). Measured: the
two people below with the default levels, refused after two tries, 5,370,191,758 work units in
all, 3.58 times a build's.

What it gives (release, 2026-12-06): every body at the limits and each of the forty builds with
the default levels, none tried twice (`every_body_builds_with_the_default_levels`, ignored, about
45 s): of the thirteen, 4 lowered (the tallest heaviest woman and man to 112, the median man with
`thighs` +3 `hips` −3 and with `legs` −3 `arms` +3 `hands` +3 to 120); of the forty, 10, the least
to 105. The median man with the default levels is lowered from 128 to 120 in three meshings
(1.40e9 work units) and the median woman meshed once on 119 (`the_median_people_build_with_the_
default_levels`); with `"lods": []` every one of the thirteen is meshed once on its stature's grid,
as before. The tallest lightest man at 0.047 now builds on 120
(`the_search_reserves_the_vertices_assembling_splits`). The lowered pins did not move (the
tallest lightest woman at 0.042 and man at 0.049, each lowered to 120 in three meshings, the same
bytes), nor the crowded man's (72). Two people: with `"lods": []` the median man on 128 and the
tallest heaviest woman lowered to 56 build (`two_people_reserve_what_the_first_owes`). A later
part's operations that are not reserved are found by the build where they are refused at the
build's own work: the median man and a sphere displaced 32 times are refused in the first try and
built in the second with the man on 120 (`a_build_past_its_work_is_tried_again_on_a_lower_grid`).
No body that may be asked is lowered to the half grid itself (two meshings), so that path is not
held. The two limit bodies review 5 saw refused with the default levels build with them in one
try, each lowered to 120 (`the_two_limit_bodies_once_refused_build_with_the_default_levels`, run
by the gate).

**Named faults, held by tests as they are** (review 6; a fix must change the tests knowingly):
- *Two people with the default levels are refused though a build fits*
  (`two_people_with_the_default_levels_are_refused_though_a_build_fits`). The median man and the
  tallest heaviest woman: given the grids (120, 48) the recipe builds at 1,364,035,824 work units
  (review 6, its caps given to one try: (48, 48) 1,144,256,047, (96, 48) 1,313,156,596). The loop
  refuses after two tries, the woman's search spent, for three causes: (a) the reserve
  over-counts and refuses where it should choose (at 48 her mesh reads short by the reserve, so no
  grid fits and her first mesh, over its work, is the error); (b) a person for whom no grid fits
  the reserve is never lowered by the loop, which lowers only the man, a step a try; (c) her own
  search spends the people's (try 1's search 2,506,156,849; at the end 5,370,191,758).
- *A procedural part after a person is not tried again*
  (`a_procedural_part_after_a_person_is_refused_though_a_build_fits`). It is refused at the work
  the build had left, not at the build's own limit. The median man, then a union of four displaced
  spheres at resolution 72 (593,680,847 alone): refused at `parts[1].shape` in one try
  (383,286,912 against 383,278,891 left); with the man given 96 it builds (1,277,495,536). At
  resolutions 88 and 96 it is refused the same way and builds with the man given 48 (review 6).
- *Lowering is not monotone.* Given the caps (112, 48), the two people above are refused at
  `lods[1]` (1,542,293,876), while (120, 48) builds: the loop can lower a person into a failing
  state and must go lower again (review 6, not held by a test of its own).
- *A loop-lowered person's lower levels are not those of the same grid given.* The coarse rebuild
  meshes on half the *first* grid: the median man with the default levels, lowered to 120, has
  three levels, and given 120 two, the first level and the collider byte-equal, the lower levels
  not (review 6). Deterministic; a person's model depends on its first grid, not only the one
  used.

**Owed:** a budget planned across a recipe's parts (each part's work and the charges after it
apportioned before any is meshed) in place of a greedy search per person with tries again; with
it, a person for whom no grid fits the reserve meshed at its floor where that fits its own work
and verified by the build, and a procedural part's refusal at the work left tried again.

The property itself is tested (`the_thighs_are_two_outlines_under_the_crotch`): every body at
the limits and each of the forty, cut level halfway between the measured crotch and the knee's
middle and 3 cm under the measured crotch, has two closed outlines of legs, one each side of
the middle line (an outline whose middle lies more than half the hip breadth out is a hand or
an arm, counted apart: 95 over the 104 cuts), and its crotch within its tolerance. Seeded: with
`THIGH_PARTING` halved it fails on three bodies, the shortest heaviest man among them, by the
crotch alone (−4.16%: his legs part 2.8 cm under it, inside the cut); at zero every body's cut
3 cm under the crotch is one outline.

A cut 3 cm under the crotch cannot see a parting promised within 6 mm (review 4), so the claim
is also held on the field itself, with no mesh (`the_field_parts_the_legs_where_the_derivation_
says`, `Homo::field`): on the twelve limit bodies out of the short room and the forty ((a) to
(c) also on the short room's worst, whose (d) is known), (a) the trunk's divisor is 1
(1 + 1.07e-6 at most: the headroom its bound is stored with, rounded up to single precision);
(b) its field at the crotch on the middle line is nothing (0.0008 mm at most); (c) each thigh's
`f/k` there is at least the floor 0.3513 (0.372 at least); (d) the middle plane, 40 cm before
and behind the pelvis, from the ground up to `δ*(f/k)·k + ε` under the crotch is proved outside
square by square by the field's bound over each square's ball (`Flesh::range`), split down to
0.05 mm, nothing left (`δ*/k` 0.267 at most; `ε` is 0.5 mm and six times the field's own slack
there, 1.3 to 1.7 mm, since a bound over a ball cannot tell a value within twice that slack of
nothing). Why that margin is enough is not a slope of `J` (review 5, its point 5): on point 3's
first piece (`δ ≤ f`) `dJ/dδ = 1 − 2(k − Δ)/(3k) ≥ 1/3`, but on the second (`δ > f`: every body
under `f/k = 1/3`, the 54th below among them) `dJ/dδ = (k − 2Δ′)/(3k)` falls from 1/3 to 0 and
`J` levels off at `f − k/4` (1.2 mm on the 54th). (d) is a proof square by square whatever the
slope: `ε` only sets how deep under the closed form's parting the proved region starts, and a
margin too small would leave squares listed, never pass one that is inside. Seeded with the low
trunk 0.8 as deep as wide (a step, `L` up to 3.6): (a) fails on all 52 and (d) on 26.

*Under the floor* (lane 17, release, 2026-12-06). The floor 0.3513 is what the 53 bodies above
meet (0.372 at least); it bounds the promise that the legs part within 0.3 `k` (6 mm), not the
parting. Point 3's third branch says the legs part for every `f/k` over a quarter, lower: `δ* = f
+ [k − √(12fk − 3k²)]/2`. Over review 4's grid at the shape's own join 16 held bodies read under
the floor, all men with `thighs` +3 (statures 1.554 to 1.742 m). On the worst three: `f/k`
0.3115, 0.3154 and 0.3198 (the man of 1.554 m at 87.8, 79.4 and 70.9 kg); the closed form's `δ*`
7.64, 7.45 and 7.24 mm; the field check (d) at each body's own `δ*` proved, nothing listed (4,365,
3,798 and 3,321 squares); on the mesh their crotch heights −1.12%, −1.39% and −1.38% and thigh
girths +0.19%, +0.24% and +0.31%, every measure of the seat and thigh within its tolerance. So
they are held: the parting is 7.6 mm at most where the 53 promise 6, and the field test holds
the worst of them as a 54th body, (c) as `f/k` over a quarter and (d) at its own `δ*`. The other
13 were checked on the field ((d) proved on all 16), not on the mesh.

## What the person is held to, and what it is not

*(2026-12-06, lane 22.)* The person passes every check it has, and a picture check of the median
man and woman (24 clay captures) says it is not yet showable as a human figure: no hands (the arms
taper to points), half a head (a dome, no jaw, a ledge where it meets the neck) on a long neck, a
trunk like a slab (no waist, chest or buttocks in outline, a straight side profile), a flat knee and
no calf, a thin upper arm under the shoulder, the sexes alike in outline. So the checks measure too
little. This section turns each fault into numbers, so that the next slices are judged by them. It
changes no shaping rule and no tolerance. `Homo::unheld` (`homo.rs`) names the new measures, each
with how it is taken and where that cannot match the survey; `tests/homo_unheld.rs` pins every one
(`the_person_is_not_yet_held_to_these`, `the_sexes_differ_by_these_ratios`) and holds the tables
below as written. None of them is part of `Homo::marks` or of what `homo::held` says.

### The corpus's dimensions, sorted

The corpus (`specula-corpus`, `ansur::names()`) has 114 dimensions a sex: 93 the survey measured,
the age, and 20 links made of them. **For the 93 the corpus states no definition of its own**: it
keeps the survey's names and refers to the survey's definitions (Gordon et al. 2014, NATICK/TR-15/007;
`ansur.rs`, its header). The landmark, posture and instrument of each are in that report, not in the
repository; where a measure below needs them, its `how` in `homo.rs` says what was taken from the
survey's definition, as the lead's reading of it. For the 20 links the corpus states how each is
made (`ansur::link`), and they are given here as it states them. The corpus carries no measurer's
error for any dimension, so the tolerances below are the brief's (1% for a length, breadth or depth,
no less than 2.5 mm; 2% for a girth), never one the corpus's error suggests.

**Held by tests of the person** (`Homo::marks`, read on the mesh by `homo::measure`; held on the
median man and woman, the 5th-percentile woman and the 95th-percentile man in
`the_named_bodies_measure_what_their_bodies_do`, on forty drawn bodies in
`forty_bodies_across_the_range_measure_their_bodies`, at the corpus's limits in
`bodies_at_the_corpus_limits_measure_their_bodies` but for `homo::OUT_AT_THE_LIMITS`; all in
`tests/homo_bodies.rs`): `stature` (1%); `bideltoid_breadth`, arms hanging (−1% to +4.5%);
`chest_breadth`, `chest_depth` (2%); `chest_circumference` (−17% to 0: research A13, the tape
bridges what calipers do not); `waist_breadth`, `waist_depth` (2%), `waist_circumference` (2%);
`hip_breadth` (1%, the greatest over the band); `buttock_depth` (1%); `buttock_circumference` (2%);
`crotch_height` (−3% to +1%, where the legs part); `thigh_circumference`,
`lower_thigh_circumference`, `calf_circumference`, `biceps_circumference_flexed`,
`forearm_circumference_flexed`, `neck_circumference`, `head_circumference` (2%);
`ankle_circumference` (−2% to +9.5%); `wrist_circumference` (−2% to +3%); `head_breadth`,
`head_length` (1%, no less than 2.5 mm: about ±1.6% and ±1.25% on the median man; the greatest over the head); and the links `upper_arm` + `forearm` + `hand`
together (the arm, shoulder joint to fingertip, −1.5% to +1%).

**Built from, not checked on the mesh.** The heights the frame's joints stand at (`Body::frame`),
true of the skeleton by construction and never read off the surface: `waist_height_omphalion`,
`tenth_rib_height`, `chest_height`, `cervicale_height`, `lateral_malleolus_height`, and through
links `trochanterion_height` (`hip_height`: "the hip joint's centre: trochanterion height and 2.8
or 3.2 mm"), `tibial_height` (`knee_height`: "the knee's centre: tibial height and 32.2 or 34.25
mm"), `tragion_top_of_head` (`tragion_height`: "stature less tragion to the top of the head"),
`acromial_height` (`shoulder_height`: "acromial height less 33.7 mm (women) or 34.5 mm (men) of de
Leva's"), `bicristal_breadth` (`hip_spacing`: "0.72 of the breadth between the front points of the
hip bones ... following each person's bicristal breadth"), `biacromial_breadth` (the shoulders'
spacing), `acromion_radiale_length` and `radiale_stylion_length` (`upper_arm`, `forearm`),
`foot_length`, `ball_of_foot_length`, `heel_breadth` (the foot's joints); and the sizes and places of
stations (`Homo::new`): `axilla_height` (the armpit's station), `neck_circumference_base` (the neck's
base), `suprasternale_height` (the collar bone's head), `bideltoid_breadth` less
`biacromial_breadth` (the deltoid's reach), `hand_breadth`, `hand_circumference`, `hand_length`
(the hand), `buttock_height` (the seat), `knee_height_midpatella` (the lower thigh's station),
`bimalleolar_breadth` (the malleoli), `foot_breadth_horizontal` (the ball). `weight` and `age`
choose the body. **Measured since this section** (`Homo::unheld`, below): `neck_circumference_base`,
`hand_breadth`, `hand_circumference`, the link `hand`, `foot_length`, `foot_breadth_horizontal`,
`bimalleolar_breadth`, and four not used before: `shoulder_circumference`,
`crotch_length_omphalion`, `crotch_length_posterior_omphalion`, `bizygomatic_breadth`, and the
head's height made of `sitting_height`, `eye_height_sitting` and `menton_sellion_length`.

**Not used at all** (neither built from nor measured): `abdominal_extension_depth_sitting`,
`ball_of_foot_circumference`, `bitragion_chin_arc`, `bitragion_submandibular_arc`,
`buttock_knee_length`, `buttock_popliteal_length`, `ear_breadth`, `ear_length`, `ear_protrusion`,
`elbow_rest_height`, `forearm_center_of_grip_length`, `forearm_forearm_breadth`,
`forearm_hand_length`, `functional_leg_length`, `heel_ankle_circumference`, `hip_breadth_sitting`,
`iliocristale_height`, `interpupillary_breadth`, `interscye_i`, `interscye_ii`, `knee_height_sitting`,
`lateral_femoral_epicondyle_height`, `overhead_fingertip_reach_sitting`, `palm_length`,
`popliteal_height`, `shoulder_elbow_length`, `shoulder_length`, `sleeve_length_spine_wrist`,
`sleeve_outseam`, `span`, `thigh_clearance`, `thumbtip_reach`, `vertical_trunk_circumference_usa`,
`waist_back_length`, `waist_front_length_sitting`, `wrist_height`; the links `thigh_link`
("trochanterion height less lateral femoral epicondyle height"), `calf_link` ("lateral femoral
epicondyle height less lateral malleolus height"), `neck_link` ("tragion height less cervicale
height"), `thorax_link` ("cervicale height less tenth rib height"), `abdominal_link` ("tenth rib
height less iliocristale height"), `pelvic_link` ("iliocristale height less trochanterion height"),
`vertex_to_cervicale` ("stature less cervicale height: the head and the neck"), `subischial_leg`
("stature less sitting height"), `arm` ("the upper arm and the forearm"), `thigh` ("hip centre to
knee centre"), `shank` ("knee centre to the lateral malleolus"), `trunk` ("cervicale height less the
hip centres' height"). (The last three and `vertex_to_cervicale` and `neck_link` hold of the frame
by construction: their ends are joints the frame places.) Many of the unused are sitting postures,
reaches and clothing tapes (sleeves) a standing figure does not take.

**Which dimensions would catch each fault:**

- (a) *No hands.* `hand_length` (as the link `hand`), `hand_breadth`, `hand_circumference`,
  `palm_length` (not yet measured: where the fingers begin), `wrist_circumference` (held). **No
  corpus dimension** for the fingers (their lengths, breadths, thickness or parting), the thumb, or
  the hand's thickness: ANSUR II's 93 take none.
- (b) *Half a head, a ledge, a long neck.* `head_length`, `head_breadth`, `head_circumference`
  (held, and met: the skull is right where it is), the head's height (no dimension; made of
  `sitting_height` − `eye_height_sitting` + `menton_sellion_length`), `tragion_top_of_head`,
  `menton_sellion_length`, `bizygomatic_breadth`, `bitragion_chin_arc`,
  `bitragion_submandibular_arc` (the jaw's arcs: not yet measured), `neck_circumference` (held),
  `neck_circumference_base`, `neck_link`, `vertex_to_cervicale`. **No corpus dimension** for the
  jaw's breadth (bigonial), the chin's projection, or the face's depth.
- (c) *A slab of a trunk.* `chest_breadth`, `chest_depth`, `chest_circumference`, `waist_breadth`,
  `waist_depth`, `waist_circumference`, `hip_breadth`, `buttock_depth`, `buttock_circumference`
  (all held), `shoulder_circumference`, `crotch_length_omphalion`,
  `crotch_length_posterior_omphalion`, `vertical_trunk_circumference_usa`, `waist_back_length`,
  `waist_front_length_sitting`, `interscye_i`, `interscye_ii`, `abdominal_extension_depth_sitting`.
  **No corpus dimension** for the lumbar curve or where the buttocks or the chest lie front and back
  of the spine: the survey takes depths, not their place. Nearest: the share of the crotch length
  behind the crotch, and `waist_back_length` against the straight height from the cervicale to the
  waist.
- (d) *A flat knee, no calf.* `lower_thigh_circumference` and `calf_circumference` (held),
  `knee_height_midpatella`, `lateral_femoral_epicondyle_height`, `heel_ankle_circumference`. **No
  corpus dimension** for the knee's girth or breadth or the calf's depth or the place of its bulge.
- (e) *A thin upper arm under the shoulder.* `biceps_circumference_flexed` (held, at its station),
  `shoulder_circumference`, `bideltoid_breadth` (held). **No corpus dimension** at the axilla.
- (f) *The sexes alike.* Every dimension by sex: the man's over the woman's on the corpus against
  the built pair, and the outline's ratios within each sex (the table of the sexes below).

### The median man and woman, measured

Read as `homo::measure` reads the marks, on the median man and woman built as
`tests/homo_bodies.rs` builds them (the meshes pinned there). "Should meet" is the tolerance the
measure would be held to; "out" or "within" is where it stands now. A reference is the nearest corpus
dimension where the corpus takes nothing at that place: a number to read against, never a target. A
reading has no corpus number at all.

**The median man:**

| Measure | Dimension | Body, cm | Mesh, cm | Off | Should meet | Now |
|---|---|---|---|---|---|---|
| head height, vertex to menton | sitting_height - eye_height_sitting + menton_sellion_length | 23.6 | 12.0 | -49.2% | -1.1% to +1.1% | out |
| bizygomatic breadth (at the tragion's height) | bizygomatic_breadth | 14.3 | 13.4 | -6.0% | -1.8% to +1.8% | out |
| neck girth at its base | neck_circumference_base | 43.5 | 46.0 | +5.9% | -2.0% to +2.0% | out |
| hand length (wrist centre to fingertip) | hand | 19.1 | 19.0 | -0.9% | -1.3% to +1.3% | within |
| hand breadth (at the knuckles) | hand_breadth | 8.8 | 8.9 | +1.2% | -2.8% to +2.8% | within |
| hand girth (at the knuckles) | hand_circumference | 21.2 | 21.4 | +0.9% | -2.0% to +2.0% | within |
| fingers' breadth halfway from the knuckles to the tip | hand_breadth (a reference) | 8.8 | 8.1 | -8.6% | none | reference |
| fingers' thickness halfway from the knuckles to the tip | hand_breadth (a reference) | 8.8 | 3.2 | -63.4% | none | reference |
| shoulder girth (arms hanging) | shoulder_circumference | 117.9 | 124.4 | +5.6% | -2.0% to +2.0% | out |
| crotch length, front of the waist to the back | crotch_length_omphalion | 62.2 | 55.9 | -10.2% | -1.0% to +1.0% | out |
| crotch length, behind | crotch_length_posterior_omphalion | 35.6 | 28.4 | -20.2% | -1.0% to +1.0% | out |
| buttocks behind the small of the back | none | | 0.4 | | none | reading |
| chest in front of the waist | none | | 0.8 | | none | reading |
| shoulder blades behind the small of the back | none | | 0.8 | | none | reading |
| upper arm girth under the shoulder (a fifth down the bone) | biceps_circumference_flexed (a reference) | 35.8 | 36.1 | +0.9% | none | reference |
| knee girth at the knee joint | calf_circumference (a reference) | 39.2 | 38.2 | -2.5% | none | reference |
| calf depth (front to back) at the calf station | calf_circumference (a reference) | 12.5 | 12.5 | +0.4% | none | reference |
| foot length | foot_length | 27.1 | 27.2 | +0.2% | -1.0% to +1.0% | within |
| foot breadth | foot_breadth_horizontal | 10.2 | 11.0 | +7.6% | -2.5% to +2.5% | out |
| ankle breadth (malleoli) | bimalleolar_breadth | 7.5 | 8.7 | +16.8% | -3.3% to +3.3% | out |

**The median woman:**

| Measure | Dimension | Body, cm | Mesh, cm | Off | Should meet | Now |
|---|---|---|---|---|---|---|
| head height, vertex to menton | sitting_height - eye_height_sitting + menton_sellion_length | 22.2 | 11.8 | -46.9% | -1.1% to +1.1% | out |
| bizygomatic breadth (at the tragion's height) | bizygomatic_breadth | 13.4 | 10.8 | -18.9% | -1.9% to +1.9% | out |
| neck girth at its base | neck_circumference_base | 37.1 | 39.5 | +6.4% | -2.0% to +2.0% | out |
| hand length (wrist centre to fingertip) | hand | 17.9 | 18.3 | +1.8% | -1.4% to +1.4% | out |
| hand breadth (at the knuckles) | hand_breadth | 7.8 | 7.9 | +1.5% | -3.2% to +3.2% | within |
| hand girth (at the knuckles) | hand_circumference | 18.7 | 19.0 | +1.7% | -2.0% to +2.0% | within |
| fingers' breadth halfway from the knuckles to the tip | hand_breadth (a reference) | 7.8 | 7.3 | -6.7% | none | reference |
| fingers' thickness halfway from the knuckles to the tip | hand_breadth (a reference) | 7.8 | 2.8 | -64.2% | none | reference |
| shoulder girth (arms hanging) | shoulder_circumference | 102.8 | 110.6 | +7.5% | -2.0% to +2.0% | out |
| crotch length, front of the waist to the back | crotch_length_omphalion | 62.1 | 52.0 | -16.2% | -1.0% to +1.0% | out |
| crotch length, behind | crotch_length_posterior_omphalion | 34.2 | 26.0 | -23.9% | -1.0% to +1.0% | out |
| buttocks behind the small of the back | none | | 1.0 | | none | reading |
| chest in front of the waist | none | | 1.7 | | none | reading |
| shoulder blades behind the small of the back | none | | 1.7 | | none | reading |
| upper arm girth under the shoulder (a fifth down the bone) | biceps_circumference_flexed (a reference) | 30.6 | 31.2 | +2.3% | none | reference |
| knee girth at the knee joint | calf_circumference (a reference) | 37.3 | 37.4 | +0.2% | none | reference |
| calf depth (front to back) at the calf station | calf_circumference (a reference) | 11.9 | 12.0 | +0.7% | none | reference |
| foot length | foot_length | 24.6 | 24.6 | -0.2% | -1.0% to +1.0% | within |
| foot breadth | foot_breadth_horizontal | 9.3 | 10.6 | +14.6% | -2.7% to +2.7% | out |
| ankle breadth (malleoli) | bimalleolar_breadth | 6.7 | 7.9 | +18.2% | -3.7% to +3.7% | out |

The held chest girth reads −14.7% (man) and −8.6% (woman) under its waiver; it is counted with the
unheld below.

**The sexes** (`the_sexes_differ_by_these_ratios`): each measure's man over woman on the corpus and
on the built pair, then the outline's ratios within each sex.

| Ratio | Corpus | Built | Off |
|---|---|---|---|
| stature (as posed) (stature), man over woman | 1.079 | 1.078 | -0.1% |
| shoulder breadth (bideltoid_breadth), man over woman | 1.133 | 1.139 | +0.5% |
| chest breadth (chest_breadth), man over woman | 1.075 | 1.072 | -0.3% |
| chest depth (chest_depth), man over woman | 1.026 | 1.023 | -0.3% |
| chest girth (chest_circumference), man over woman | 1.118 | 1.043 | -6.7% |
| waist breadth (waist_breadth), man over woman | 1.089 | 1.086 | -0.2% |
| waist depth (waist_depth), man over woman | 1.116 | 1.114 | -0.2% |
| waist girth (waist_circumference), man over woman | 1.093 | 1.091 | -0.2% |
| hip breadth (hip_breadth), man over woman | 0.977 | 0.978 | +0.1% |
| buttock depth (buttock_depth), man over woman | 1.055 | 1.058 | +0.2% |
| hip girth (buttock_circumference), man over woman | 0.998 | 1.000 | +0.1% |
| leg length (crotch height) (crotch_height), man over woman | 1.081 | 1.083 | +0.1% |
| thigh girth (thigh_circumference), man over woman | 1.015 | 1.015 | +0.1% |
| knee girth (lower thigh) (lower_thigh_circumference), man over woman | 1.021 | 1.020 | -0.1% |
| calf girth (calf_circumference), man over woman | 1.051 | 1.051 | -0.0% |
| ankle girth (ankle_circumference), man over woman | 1.063 | 1.052 | -1.0% |
| upper-arm girth (biceps_circumference_flexed), man over woman | 1.172 | 1.171 | -0.1% |
| forearm girth (forearm_circumference_flexed), man over woman | 1.174 | 1.176 | +0.1% |
| wrist girth (wrist_circumference), man over woman | 1.136 | 1.144 | +0.7% |
| neck girth (neck_circumference), man over woman | 1.206 | 1.205 | -0.1% |
| head breadth (head_breadth), man over woman | 1.044 | 1.039 | -0.6% |
| head length (head_length), man over woman | 1.051 | 1.050 | -0.1% |
| head girth (head_circumference), man over woman | 1.024 | 1.016 | -0.7% |
| arm, shoulder joint to fingertip (upper_arm + forearm + hand), man over woman | 1.085 | 1.078 | -0.7% |
| head height, vertex to menton (sitting_height - eye_height_sitting + menton_sellion_length), man over woman | 1.065 | 1.017 | -4.5% |
| bizygomatic breadth (at the tragion's height) (bizygomatic_breadth), man over woman | 1.066 | 1.236 | +15.9% |
| neck girth at its base (neck_circumference_base), man over woman | 1.171 | 1.165 | -0.5% |
| hand length (wrist centre to fingertip) (hand), man over woman | 1.067 | 1.038 | -2.7% |
| hand breadth (at the knuckles) (hand_breadth), man over woman | 1.129 | 1.126 | -0.3% |
| hand girth (at the knuckles) (hand_circumference), man over woman | 1.138 | 1.130 | -0.7% |
| shoulder girth (arms hanging) (shoulder_circumference), man over woman | 1.146 | 1.125 | -1.8% |
| crotch length, front of the waist to the back (crotch_length_omphalion), man over woman | 1.002 | 1.074 | +7.2% |
| crotch length, behind (crotch_length_posterior_omphalion), man over woman | 1.041 | 1.091 | +4.8% |
| foot length (foot_length), man over woman | 1.101 | 1.106 | +0.4% |
| foot breadth (foot_breadth_horizontal), man over woman | 1.099 | 1.031 | -6.1% |
| ankle breadth (malleoli) (bimalleolar_breadth), man over woman | 1.115 | 1.103 | -1.1% |
| man: shoulder breadth over hip breadth | 1.476 | 1.530 | +3.6% |
| man: chest breadth over waist breadth | 0.887 | 0.884 | -0.3% |
| man: hip breadth over waist breadth | 1.059 | 1.050 | -0.8% |
| man: buttock depth over waist depth | 1.034 | 1.035 | +0.1% |
| man: chest depth over waist depth | 1.068 | 1.064 | -0.4% |
| man: shoulder girth (arms hanging) over hip girth | 1.156 | 1.221 | +5.7% |
| woman: shoulder breadth over hip breadth | 1.273 | 1.314 | +3.2% |
| woman: chest breadth over waist breadth | 0.898 | 0.896 | -0.2% |
| woman: hip breadth over waist breadth | 1.180 | 1.167 | -1.1% |
| woman: buttock depth over waist depth | 1.093 | 1.090 | -0.3% |
| woman: chest depth over waist depth | 1.161 | 1.158 | -0.3% |
| woman: shoulder girth (arms hanging) over hip girth | 1.007 | 1.085 | +7.8% |

**At the corpus's limits** (`the_limit_bodies_worst_unheld_measures`): the thirteen bodies of
`homo::LIMIT_BODIES`, each built at the shape's own defaults; for each measure its span over them
and the worst with whose it is (a reading: its span alone). The upper arm's +277.8% on the short
room's worst is read as the gauge's, not the arm's: a tape nearly four biceps' girths round is a trunk's, so on
that body the cut a fifth down the arm meets the trunk (inferred from the length, not looked at).

| Measure | Kind | Span | Worst |
|---|---|---|---|
| head height, vertex to menton | corpus | -53.8% to -43.6% | -53.8%, male tallest 1.993 m heaviest 172.2 kg |
| bizygomatic breadth (at the tragion's height) | corpus | -24.5% to +2.3% | -24.5%, female shortest 1.409 m lightest 32.6 kg |
| neck girth at its base | corpus | +5.7% to +13.5% | +13.5%, female tallest lightest, shoulders +3 biceps -3 |
| hand length (wrist centre to fingertip) | corpus | -4.6% to +1.5% | -4.6%, female tallest 1.829 m lightest 54.8 kg |
| hand breadth (at the knuckles) | corpus | -1.9% to +2.4% | +2.4%, female tallest 1.829 m lightest 54.8 kg |
| hand girth (at the knuckles) | corpus | -0.4% to +1.1% | +1.1%, median man, thighs +3 hips -3 |
| fingers' breadth halfway from the knuckles to the tip | reference | -11.6% to -6.0% | -11.6%, female tallest 1.829 m lightest 54.8 kg |
| fingers' thickness halfway from the knuckles to the tip | reference | -66.2% to -61.1% | -66.2%, female tallest 1.829 m lightest 54.8 kg |
| shoulder girth (arms hanging) | corpus | +4.7% to +13.7% | +13.7%, female tallest 1.829 m heaviest 136.1 kg |
| crotch length, front of the waist to the back | corpus | -20.4% to -2.6% | -20.4%, female shortest 1.409 m heaviest 80.9 kg |
| crotch length, behind | corpus | -26.8% to -11.9% | -26.8%, female shortest 1.409 m lightest 32.6 kg |
| buttocks behind the small of the back | reading | -1.5 to 2.1 cm | |
| chest in front of the waist | reading | -1.1 to 2.6 cm | |
| shoulder blades behind the small of the back | reading | -1.2 to 2.7 cm | |
| upper arm girth under the shoulder (a fifth down the bone) | reference | -8.6% to +277.8% | +277.8%, female shortest heaviest, waist +3 | gauge failure, not the arm's measure (the cut meets the trunk; inferred, not looked at) |
| knee girth at the knee joint | reference | -5.7% to +6.3% | +6.3%, female tallest 1.829 m heaviest 136.1 kg |
| calf depth (front to back) at the calf station | reference | -0.0% to +1.3% | +1.3%, female shortest 1.409 m lightest 32.6 kg |
| foot length | corpus | +0.0% to +3.8% | +3.8%, female shortest heaviest, waist +3 |
| foot breadth | corpus | -0.0% to +20.9% | +20.9%, female shortest 1.409 m heaviest 80.9 kg |
| ankle breadth (malleoli) | corpus | +13.6% to +27.6% | +27.6%, female shortest 1.409 m heaviest 80.9 kg |


### The faults ranked by number

Worst first in each region, the man then the woman; "out" is against what the measure should meet.

- **Head and neck.** The head's height, vertex to menton: −49.2% (11.6 cm short) and −46.9% (10.4
  cm). The breadth at the tragion's height against the cheek bones: −6.0% (0.9 cm) and −18.9% (2.6
  cm). The neck's base: +5.9% (2.5 cm) and +6.4% (2.4 cm). The skull itself (breadth, length,
  girth) is held and met within 0.7%.
- **Hands.** Nothing the corpus takes is far out: the hand's length −0.9% and +1.8% (0.3 cm, the
  woman's out), its breadth and girth at the knuckles within (+0.9% to +1.7%). The fingers, which the
  corpus does not take, read halfway to the tip 92% and 93% of the hand's breadth across and 3.2 and
  2.8 cm thick (36% of it). So by number the hand is a mitten of the right size; what the picture
  calls a spike is its rounded end, which no corpus dimension reaches.
- **Trunk in breadth.** Held and met (within 0.6%). The shoulders' girth, arms hanging: +5.6% (6.5
  cm) and +7.5% (7.8 cm).
- **Trunk in depth and profile.** The crotch length from the front of the waist to the back: −10.2%
  (6.3 cm) and −16.2% (10.1 cm); its part behind: −20.2% (7.2 cm) and −23.9% (8.2 cm), so the share
  behind is 51% and 50% where the corpus has 57% and 55%. The chest's girth, held under its waiver:
  −14.7% (15.6 cm) and −8.6% (8.1 cm). The readings with no corpus number: the buttocks reach 0.4
  and 1.0 cm behind the small of the back, the chest 0.8 and 1.7 cm in front of the waist, the
  shoulder blades 0.8 and 1.7 cm behind it: each exactly half the difference of the two depths,
  because every section of the trunk is centred on the spine's one straight line (`Form::PLAIN`,
  no offset). The side profile is a tube by construction, not by a fault of the field.
- **Limbs' bulges.** The knee at its joint is 97.5% and 100.2% of the calf's girth (no corpus
  knee); the calf's depth is its girth over π within 0.4% and 0.7% (a round calf: nothing behind).
  The upper arm a fifth down from the shoulder is +0.9% and +2.3% over the flexed biceps' girth: the
  thin place the picture saw is not there; between the shoulder and a fifth down it is not measured.
- **Feet.** The malleoli +16.8% (1.3 cm) and +18.2% (1.2 cm); the foot's breadth +7.6% (0.8 cm) and
  +14.6% (1.4 cm); its length within.
- **The sexes.** Every held measure's man over woman is the corpus's within 1%, but the chest's
  girth (1.043 built against 1.118) and the ankle's (−1.0%). Of the unheld, the breadth at the
  tragion's height (the cheek bones' measure in the corpus; until a face exists the cut reads the
  neck-head join, not a cheek, so its ratio follows the neck's 1.205) is 1.236 against 1.066, the crotch length's 1.074 against 1.002 (behind: 1.091 against 1.041), the
  foot's breadth 1.031 against 1.099, the head's height 1.017 against 1.065. Within each sex the
  trunk's breadths and depths keep the corpus's ratios within 1.1%; the shoulders over the hips are
  1.530 and 1.314 against 1.476 and 1.273, both 3% to 4% wide (the shoulders' allowed +4.5%). So the
  eye's 1.45 against 1.29 is the corpus's own difference, built: the sexes differ in breadth and
  depth as much as the survey says. What else tells them apart (the bust in front, the seat behind,
  the waist's curve between stations) is where the trunk lies front and back and its shape between
  levels, which the corpus takes only through the chest's girth (waived) and the crotch length
  behind (out).

**What the numbers say to mend first.** (1) *The head under the ear* (a jaw, a chin, a face, and
the join to the neck without a ledge): the largest error by far, 10 to 12 cm; judged by the head's
height, vertex to menton, the breadth at the cheek bones, the neck's base girth, and the jaw's two
arcs (`bitragion_chin_arc`, `bitragion_submandibular_arc`) and `menton_sellion_length`, to be
measured when the jaw exists. (2) *The trunk's profile* (sections off the spine's line: the seat
behind, the chest in front, a lumbar hollow): judged by the two crotch lengths and the share behind,
the chest's girth brought to 2% (its waiver retired or argued again), the shoulders' girth, and the
three profile readings, pinned as readings until a source gives them a number. (3) *The ankle and
the foot*: judged by the malleoli's breadth, the foot's breadth and the ankle's girth at 2%. The
hands, the knee and the calf have nothing the corpus takes out of tolerance: their mends are judged
by the references here (the fingers against the hand's breadth, the knee against the calf, the
calf's depth against a round calf) until a source for fingers and knees is found.

### Three things the picture check could not name

- *(i) "10 cells hold something thinner than a cell", between y 0.74 and 1.06 m.* The mesher keeps
  only the box round such cells, so it is told by building the same body at the same resolution
  again with a part left out (`the_cells_thinner_than_a_cell_are_the_hands`; leaving one out can
  move the grid, since the bounds move). As the test builds them (no levels of detail; cells of about 1.6
  cm) the man has 6 (resolution 128, in a box from a foot at y 0.043 to a hand at 0.840) and the
  woman 10 (resolution 119, the box the picture check's build named: x −0.580 to 0.477, y 0.736 to
  1.057). Without the soles every cell starts at the hands' height: the man's 6 lie between y 0.802 and
  0.864 (fingertip 0.776, knuckle 0.861), the woman's 10 between 0.755 and 0.818 (fingertip 0.723,
  knuckle 0.802). Without the hands the woman has none (the man 2, at his left elbow, x 0.36 to
  0.38, y 1.16 to 1.17, on a grid moved with the bounds). So: **the hands**, the mitten between its
  knuckles and its rounded end, and the man's foot when the grid falls so. Not proved cell by cell.
- *(ii) The pair of prongs near the woman's knee in her left side view.* **The man's toes**
  (`the_prongs_by_the_womans_knee_are_the_mans_toes`, from the camera in the picture check's index):
  he stands at x = −2, 7.9 m from the camera against her 3.9 m, so his ground projects to about 0.4
  m up her shin. In rows 730 to 760 nothing of hers reaches left of pixel 475.8 (her shin); his
  reach pixel 450.6, and the 172 of his vertices left of hers there are all within 3.5 cm of the
  ground and 12.7 to 20.5 cm in front of his middle, on both feet. No geometry of hers.
- *(iii) The half head.* **What `homo` asks for, not a fault in building it.** The head's bone runs
  from the tragion (the frame's head joint, at `tragion_height`) to the vertex:
  `tragion_top_of_head`, 13.1 cm on the man and 12.6 on the woman. Its stations: at the tragion 0.9
  of the neck's radius (11.4 cm across on the man), the skull's widest (15.4 by 20.0 cm) a quarter of
  the way up (3.3 cm higher), and the crown. Under the tragion there is only the neck's bone, at the
  neck's girth; the face is a reserved place (`Place` "face") for a later slice. So the head reads
  12.0 and 11.8 cm high where the corpus's vertex to menton is 23.6 and 22.2, and the ledge is the
  step between the stations asked for, from 11.4 to 20.0 cm of depth in 3.3 cm of height (each side
  4.3 cm out over 3.3 cm up); the mesh itself is 13.1 cm deep at the tragion (the join's swelling)
  and reaches 20.0 cm about 4 cm higher. The
  skull's three measures are within 0.7%: what is built is built as asked.

## The skin bound to the bones, derived

(2026-12-06, text only: nothing below is built. The derivations are the engine's own; the
numbers of section 3 come from a throwaway probe, `C:/lv/lanes/homo/23/lbs_probe.rs`, which is
not in the repository; the joints' ranges are research A5's, CDC table, adults 20 to 44.)

**Corrected after review 8** (`C:/lv/lanes/rev-homo/8/review8.md`, its corrections T1 to T10, the
same day). Two changes of substance, each marked where it is made: **the rule reads each part's
undivided value, a length** (within 0.70 to 1.36 of the true distance, review 9's C3) (T3, decided by the lead: section 2, "The values the rule
reads"), and **the skin widths are read on the person's own field per joint**, not set from a
round limb's formula (T1: section 2, "The skin widths, read on the field"). The rest are exact
corrections: T2 (section 3's table), T4 to T6 (build item 3), T7 (one source with NERVUS), T8 and
T9 (section 2's proofs), T10 (section 4's checks). T1 and T3 are derivations and wait for a narrow
re-review before build item 2. The numbers of T1 and T3 below come from a second throwaway probe,
`C:/lv/lanes/homo/24/skin_probe.rs` (not in the repository), to be measured again by the coder.

**Corrected after review 9** (`C:/lv/lanes/rev-homo/9/review9.md`, the narrow re-review of T1 and
T3, its corrections C1 to C11, the same day). Each is marked where it is made. Of substance:
**the continuity check is held in the values, not in `x`** (C2: the check as first written could
not fail); `Q` is **a length within 0.70 to 1.36 of the true distance**, measured, not "metres"
(C3); the honest gate for "exactly own" (C11); and **the lead's decision on the hip, the shoulder
and the neck (2026-12-06): the review's option (a)** (section 2, "Where the reading does not
hold"). Build item 0's interface is stated exactly (section 5); items 1 and 2 are ready to code
after it.

### 1. The facts

- **A person has no skin data.** A recipe whose part is `homo` and which has no `rig` section
  builds with `rig: null` (`build_once`, `recipe.rs:1495`), and every motion tool answers
  `not_rigged` (`anim_tools.rs:597`). `homo.rs:8` says a later slice binds skin to the bones.
- **What a skinned model is here.** Each vertex carries up to four bone indices (`u8`) and four
  `unorm8` weights that sum to exactly 255 (`mesh.rs:30`, checked by `MeshData::validate`,
  `mesh.rs:195`). A rig has 1 to 255 bones, parents before children, bone 0 the only root
  (`rig.rs:23`, `Rig::validate`). Rest frames are aligned with the model's axes: a bone's rest
  local transform is the translation `head − parent.head`, and its inverse bind is the
  translation `−head` (`Skeleton::from_rig`, `specula-anim/src/skeleton.rs:33`). Skinning is
  linear blending, the same on the CPU (`skin.rs`, `skin_into`) and the GPU (`write_gpu_matrices`).
  Binding is done at build time, part by part, as a pure function of each vertex's position
  (`assemble_counted`, `recipe.rs:2304`), so split vertices at one place move together and every
  level of detail, the coarse rebuild included, is bound by the same function.
- **How the older figure binds** (FIGURE.md, "The skeleton"): `rig.figure` gives eighteen bones,
  `figure::BONES` (`figure.rs:510`), placed by `figure::bones` (`figure.rs:536`) at the joints of
  `body.frame().spread(arms, legs)`. A vertex goes to the bone it is fewest of that bone's own
  radii from (`Rig::bind_fleshed`, `rig.rs:128`, radii from `figure::flesh`, `figure.rs:568`),
  behind-the-joint planes decide between a bone and its neighbours, and a linear ramp of `blend`
  metres shares at most two adjacent bones. It is a rule of distances to segments; it never
  reads the surface's own field.
- **The person's bones.** `Homo::new` (`homo.rs:647`) writes fourteen bones (`homo.rs:666` to
  `1008`): `root`, `hips`, `spine`, `chest`, `neck`, `head`, and the left `clavicle`, `upperarm`,
  `forearm`, `hand`, `thigh`, `shin`, `foot`, `sole`, each `_l` mirrored to its `_r` twin by the
  shape `body`. So a build has 22 bones and 21 parts (the root has no flesh). The eighteen that
  are the figure's run between the same joints of the same frame (`homo::SHAPING`, arms 35 and
  legs 7 degrees, is the figure's default posing): `hips` pelvis to waist, `spine` waist to
  chest, `chest` chest to neck, `neck` neck to head, `head` tragion to vertex, `upperarm`
  shoulder to elbow, `forearm` elbow to wrist, `hand` wrist to knuckle, `thigh` hip to knee,
  `shin` knee to ankle, `foot` ankle to ball. Two pairs are not in that rig: `clavicle_*`
  (breastbone notch to the shoulder joint, parent `chest`; the person's `upperarm_*` hangs from
  it) and `sole_*` (heel to toe on the ground, parent `foot_*`).
- **The rig a person gets, decided here: the figure's eighteen bones**, with this map from the
  person's parts to them: every part to the bone of its own name, except `clavicle_*` → `chest`
  and `sole_*` → `foot_*`. Why not the person's 22: the motion checks take a foot's soles as
  the skinned vertices the foot bone drives (`checks.rs`, module doc), so a sole bone of its
  own would leave the checks reading the instep; and with `upperarm_*` under `chest`, every clip
  and generator written for the figure (`"body": "auto"`, `gen/mod.rs:22`) drives the person
  unchanged. The cost is named in section 6: the top of the shoulder rides the chest.
- **What the field gives at a point** (DISTANCE_FIELDS.md 7.8, 7.9; `caro.rs`). Each part `i`
  has a value `F_i(x)` (`Flesh::part_field`, `caro.rs:1919`), 1-Lipschitz. **It is a bound, not a
  length** (review 8, T3): a bone's `F = max(ψ / L, c)` (7.3), or `max(ψ · r(τ), c)` with 7.13's
  local divisor, where `ψ = m (h(n) − 1)` is the section's own gauge scaled by its least half size
  and `L` (or `1 / r`) is the most `ψ` may change a metre anywhere on the bone. The divisors on
  the median man (review 8's probe, `Flesh::part_lip`): hips 1.00, spine 1.22, chest 1.61,
  clavicle 1.41, upper arm 1.27, forearm 1.19, hand 1.41, thigh 1.80, shin 1.11, foot 1.43,
  sole 1.43, neck 1.75, head 5.50 (the woman's alike; her head 6.01). Parts joined through
  seams form groups; `G = J_K(V_g)`, `V_g = J_{K_g(x)}(F_i : i ∈ g)`, with the body's width
  `K = 0.02 m` for a person (`homo::SHAPING.smooth`). 7.9 (5) gives the join's shares
  `w*(a; k) = P(−a/k)`, the nearest point of the simplex to `−a/k`: non-negative, summing to
  one, continuous in `a` for `k > 0`, zero for a value `k` or more above the least (7.9 (6)).
  `nervus::cujus` (`cujus.rs:110`) labels a point its bone's `Own` when every other part reads
  at least the pair's width above the bone's own (with the margin `2(δ + σ)`).
- **Where the field's width is nothing.** The person's knee, elbow and wrist are straight in its
  rest pose (the frame turns each arm and each leg as one line, `Frame::spread`) and their two
  bones end in one section (the knee's at `homo.rs:948` and `:963`, the elbow's at `:836` and
  `:849`, the wrist's at `:852` and `:870`): bend 0, step 0, so the joint's own width is
  `K·max(s(u), s(v)) = 0` (7.8), and inside its seam disc (half thickness `Λ R`, `R` the
  greater reach of the two bones: several centimetres) `K_g(x) = 0`. There `V_g` is the plain
  least, and **the field's shares are a step**: one at the thigh's side of the plane where
  `F_thigh = F_shin`, the other beyond it.

### 2. The weights, derived from the field (the engine's own)

**Why not the field's own shares.** They are the shares of the rest shape's fill, not of how
flesh moves. Where the field's width is nothing (the knee, the elbow, the wrist, the trunk's
straight joints) they jump; section 3 proves a jump folds the inside of any bend. Where it is
the body's 2 cm (the hip, the shoulder, the ankle) it is the width of a fillet, not of a joint's
bending flesh. So the rule keeps the field's **values** and the **form** of its join (7.9's
shares), and sets the **width** by bending.

**The rule (a tree of joins).** Let `β(i)` be the rig bone of part `i` (the map above). For a
rig bone `b` and a point `x` (a vertex, at rest):

- its own value `U_b(x) = min over parts i with β(i) = b of Q_i(x)`, `+∞` for the root, where
  `Q_i` is part `i`'s undivided value (below: T3, decided; it was `F_i`);
- its subtree value `S_b(x) = min(U_b, min over children c of S_c)`;
- at `b`, its children's values joined at the sibling width `K` (the body's):
  `V_b = J_K(S_c : c a child of b)`, with shares `γ_c = w*((S_c); K)`;
- own against children at `b`'s skin width `κ_b`: `(α_b, 1 − α_b) = w*((U_b, V_b); κ_b)`
  (`α_b = 1` for a bone with no children, `0` for the root);
- masses down the tree: `M_root = 1`, `M_c = M_b (1 − α_b) γ_c`; and **the weight of bone `b`
  is `ω_b = M_b α_b`.**

Every part's field is read at every vertex (21 values, not the culled set): with the cull a part
past the reach reads as absent, and the tree's sums of widths along a path can exceed the cull's
margin (7.6), which would make a weight jump where a part leaves the culled set.

**One source (T7, decided with NERVUS as its T13).** The values come from caro's one interface,
`Flesh::part_values` (every part, uncull'd, with its static data: bone, kind, group) and
`Flesh::shares` (7.9 (7) in `f64`), NERVUS's build item 1; `cutis` keeps no loop of its own over
`part_field` and no projection of its own onto the simplex (it calls caro's projection with its
own widths, through `caro::join_shares_of`, build item 0). Whichever of the two lands first defines the interface with NERVUS's signature. The
tie may record the skin weights by calling `cutis` on the same vector; **`cutis` never reads the
tie** (the tie runs after a build and is never charged to it). The rule needs one number the
interface as NERVUS writes it does not return: each part's undivided value `Q_i` (below). It is
computed in the same evaluation as `F_i` (the `psi` in `Part::field` before its division, then
the greater with `c`), so build item 0 returns it beside `F_i`, and changes no number the field
gives.

**The values the rule reads are lengths (T3, decided by the lead; C3).** The weights are defined
on lengths, so that a skin width `κ` is a length on the surface: **a length within 0.70 to 1.36 of
the true distance in the 2 to 30 mm band on the median man** (review 9's measure, C3, in (3)
below), not "metres". Read on `F`, a part with a
large divisor reads short over a wider band and takes its share over a wider band than `κ` says:
by up to its `L` (the head's 5.5 down the neck), and at a node of several children the one with
the larger divisor is favoured (the thighs, 1.80, over the spine, 1.22, at the hips). The
quantity, for a bone part and with a swell's unchanged (its value has no divisor, 7.4):

`Q_i = max(ψ_i, c_i)`, `ψ_i = m (h(n) − 1)` and `c_i` exactly as 7.3 (and 7.12, 7.13) define them.

Why not the divisor times the value, `L_i F_i` (or `F_i / r(τ)`): the two agree where `ψ` rules,
but where the capsule term rules (`c > ψ / L`) `L F = L c`, which over-reads by `L`, and that
happens at the surface itself at a bone's widest station (there `c` is the distance and `ψ / L`
a fraction of it). `Q` has no such band. What is proved of `Q`, each from 7.3:

1. **Sign and zeros: PROVED.** `ψ` has the sign of the flesh's signed distance and is zero exactly
   on its surface (7.3 (3)); `c ≤ 0` on the flesh. So `Q < 0` inside, `Q = 0` exactly on the
   part's own surface, `Q > 0` outside: the zero set is `F`'s.
2. **Lipschitz: PROVED, with `L_i`, not 1.** `ψ` changes by at most `L_i` a metre (7.3 (1); for a
   bone with 7.13's knots, `L_i` is still 7.3's greatest need, and one over its least knot is at
   least that), `c` by at most 1, and the greater of two such functions by at most the greater
   constant. So `Q_i` is `L_i`-Lipschitz, and every `U_b`, `S_b`, `V_b` is `Λ`-Lipschitz with
   `Λ = max_i L_i` (5.50 on the median man, 6.01 on the woman: the head's).
3. **How near it is to the distance `s` from the part's surface: PROVED, two-sided, local.**
   Outside and where `n ≤ 2`: **`s / ρ ≤ Q ≤ max(1, L_loc) s`** (C1), `ρ = M / m` of the station
   (or end) nearest along the axis, **`M` the section's farthest point from its middle** (7.2's
   `M ≤ √(A² + B²)`, 7.12's `A √(1 + max(q±)²)` for a squareness above 2), not its greatest half
   size (at `p = 12` the two differ by up to 1.33) (7.3 (4)'s lower bound read before the
   division: `s ≤ M (n − 1)` and `ψ = m (n − 1)`; past a tilted end `ρ κ_σ`, 7.3's
   `κ_σ = σ⁺ + √(1 + σ⁺²)`), and `L_loc` the most `|∇ψ|` reaches on the segment from the point to
   its nearest surface point (`ψ` is zero there, 7.3's lemma; `c ≤ s` as the flesh lies in its
   capsule, which gives the 1). `Q ≤ L_loc s` alone is false where `L_loc < 1` and the capsule term
   rules (C1): at the long-axis tip of a section with `A > m` at the bone's widest station
   (`R = A`), `c = s` and `ψ = (m/A) s`, so `Q = s` while `|∇ψ| = m/A < 1` along the segment. So the
   error is the section's own shape (`ρ`) and its local slope (a piece's `√(1 + D_j²)` or a cap's
   need), **not the bone's worst place**. For a round section of one size and a level cap, `Q` is
   the distance exactly (across a station `ψ = |y| − m`; past such an end `ψ = |x − end| − m`;
   beyond `n = 2` the capsule `c` is the distance when `R = m`): section 3's model is then caro's
   own field. Beyond `n = 2` `ψ` is held and `Q ≥ c ≥ s − (R − m_min)`, and with 7.12's offsets
   `Q ≥ s − (R + |o|_max − m_min)` (C1). A width `κ` no larger than
   the part's least half size `m` keeps the ramp where `n ≤ 2` (`ψ ≤ κ ≤ m` gives `n ≤ 2`), so the
   hold never shapes a ramp of the design's widths.
   **What "a length" means, measured (C3; review 9's probe, `rev9_probe.rs`, not in the
   repository):** `Q/s` at points of the body's surface where the part reads 2 to 30 mm (the band
   the rule's ramps use), `s` the true distance to the part's own surface (its zero set bisected on
   a 1 mm grid, ±13 cm):

   | joint | parts | `Q/s` man | `Q/s` woman | `F/s` (all `F > 0` points) |
   |---|---|---|---|---|
   | knee | thigh, shin | 0.958 to 1.000, 0.963 to 1.000 | 0.938 to 1.000 (both) | 0.56 to 0.96 |
   | elbow | upper arm, forearm | 0.949 to 1.000, 0.966 to 1.000 | 0.953 to 1.000, 0.964 to 1.000 | 0.51 to 0.99 |
   | neck | neck, head | 0.964 to 1.000, **0.915 to 1.339** | 0.973 to 1.000, **0.904 to 1.358** | head **0.11 to 0.25** |
   | hip | hips, thigh | **0.702** to 0.999, 0.715 to 1.000 | 0.696 to 1.000, 0.721 to 1.000 | thigh 0.38 to 0.74 |

   The lows near 0.95 are the sampling's own (a 1 mm cloud over-reads `s` by about 0.1 mm at
   2 mm); the head's 1.34 is `L_loc > 1` on its lower cap, and the hip's 0.70 is `ρ` of the
   pelvis's wide section. So a width means the same length at the knee and the elbow within about
   5%, and **within a factor 0.70 to 1.36 at the neck and the hip**, where `F` was off by up to 9
   times (the head).
4. **What the rule keeps: PROVED.** Section 2 (1) (sum and sign) asks nothing of the values;
   (3) (culls, the join's edge) asks only continuity; (4) (exactly own) is a statement about the
   values whatever they are. **Only (2) changes**: every `|Δx|` is multiplied by `Λ` (and (2) is
   held in the values, C2).
5. **NOT PROVED:** the `f32` error of `Q`. caro's counted slack `σ(x)` is for `F`; `Q`'s is
   estimated as `L_i σ(x)` (the same rounding before the division), **the engine's estimate**,
   rightly marked so; with continuity held in the values (C2, C4), **no test of the rule depends
   on it**. And `cujus`'s `Own` reads `F`, not `Q`: the
   bridge between the two in section 2 (4) is stated below with that in mind.

**The bias, had the rule read `F` (kept as a number for the re-review, from the probe):** per
joint, the width C2 asks when read on `F` against on `Q` is given in the table of the widths
below; the head's share down the neck is the case the review named.

**The skin widths, read on the field (T1; they were `ρ(θ) r`).** Each joint `j` has a **design
bend** `θ_j`, an engine's estimate: 90 degrees for the knee, the elbow, the hip and the shoulder;
60 for the wrist and the ankle; 30 for the trunk's joints and the neck's. Section 3's widths
`ρ(θ) r` are for a round limb whose two values are distances; the person's are not (tapers,
tilted caps, sections of their own shape), and on the person's own field the text's first widths
missed the proved necessary condition (C2) at 90 degrees at three of the four knees and elbows of
the median two (review 8). So the width is **read on the person's field at build**, by this
procedure (deterministic: fixed samples, `f64`, the parts' order; bounded: the counts below):

1. *The line.* `p` the joint (the child bone's head in the rig), `d` the child bone's direction,
   `s₁ = d × z / |d × z|`, `s₂ = s₁ × d`; eight directions `n_k = cos(45° k) s₁ + sin(45° k) s₂`.
   For a bone along `z` (a foot, a sole), where `d × z` is undefined, `s₁` falls back to `x`
   (C8; no read joint meets it).
   On each, for `y = −0.2 m … 0.2 m` in steps of `Δ = 0.5 mm` (801 samples), where `p + y d` is
   inside the whole field: march outward along `n_k` in 2 mm steps to the first point outside,
   **at most 200 steps (0.4 m, the probe's cap; the hip's surface lies 263 mm out)**, then bisect
   40 times: the surface point `x(y) = p + y d + a(y) n_k`. **A sample with no exit within the cap,
   or whose axis point `p + y d` is outside, is dropped and leaves a gap**; a gap inside
   `[y_p, y_c]` or the ramp makes the direction **not read** (C5; the probe's C1 silently skipped
   pairs farther apart than 1.5 Δ, which the build does not). (The model's hinge is on the axis
   through `p`, square to `d` and `n_k`.)
2. *The crossing (C2's geometry, from the actual sections).* In the bend plane `(y, a)`, the
   parent's outline is the polyline of `(y, a(y))` for `y ≤ 0`; the child's is that of `y ≥ 0`
   turned rigidly by `θ_j` toward `n_k` (`(y, a) ↦ (y cos θ − a sin θ, y sin θ + a cos θ)`). Their
   first crossing, nearest the joint along the child, gives `y_p < 0` and `y_c > 0`; the tie rule
   (C8, as the probe does it): the child's segments are taken outward, and for the first that
   crosses, the parent's segment nearest the joint. For the round
   limb it is `∓ r tan(θ/2)`; with a taper it is not (review 8: a widening child moves it to
   about `r (1 + b)`).
3. *C2 on the read values.* With `U = U_b` (the parent bone's own `Q`) and `V` the child subtree's
   least `Q` at `x(y)`, the child's share at that joint is `w = clamp(1/2 + (U − V)/(2κ), 0, 1)`.
   The parent's rigid part (`w = 0`) must stop before the crossing and the child's (`w = 1`)
   begin after it: `κ_C2 = max( max_{y_p ≤ y ≤ 0} (V − U), max_{0 ≤ y ≤ y_c} (U − V) )`. **What
   is proved is weaker:** C2 as proved (section 3) is that the two rigid parts do not overlap,
   which one side alone ensures; the reading asks both sides, **a choice**: with one side only,
   the blended band on the other side is met by a rigid part, which nothing here covers.
4. *C1 on the read ramp.* The test: section 3's
   `det J = c(w)² + w′ (−a sin θ − (1 − 2w)(1 − cos θ) y)` is positive at every midpoint of
   consecutive samples (`w′` their difference over `Δ`; `x = −a`, the inside line). **The cap is
   tested first** (C6): if the test fails at `κ = 0.4 m`, the direction is **not read**. Otherwise
   40 bisections in `[κ_C2, 0.4 m]` give **a width at which C1 holds, found by bisection**, not
   the least such width: that the test is monotone in `κ` on the read line is not shown (at the
   neck it asks 31 to 125 mm for 30 degrees, a sign that it is not well behaved). This applies the
   model's formula to the read line (`w` a function of `y` on it): **a check, not a proof** for
   the person's surface.
5. *The width.* `κ_j` is the greatest over the eight directions, **raised by the chord margin**
   `(L_U + L_V) δ`, `δ` the longest step between consecutive surface points, **`L_V` the greatest
   `L` of the parts of the child's subtree** (`V` is the least over it: knee, shin 1.11, foot and
   sole 1.43; elbow, forearm 1.19, hand 1.41) **and `L_U` the greatest of the parent bone's parts**
   (C7): the values are `L`-Lipschitz (section 2, T3), so this covers the chord between samples.
   The curve between two samples is **NOT PROVED** to stay near its chord (as for every sampled
   reading). **The greatest of eight directions is an estimate** (C9): a lower bound of the
   greatest over all directions, not a bound, as nothing bounds the width between them. At the
   knee and the elbow the eight differ by at most 0.5 mm (29.2 to 29.7); at the wrist the extremes
   fall on the section's axes, which coincide with `s₁`, `s₂` for limbs in the frontal plane. And
   the rig bends about model axes (the elbow about model X, 55 degrees from a forearm held 35
   degrees out), so the bend the walk asks is not one of the eight hinges square to `d`; the walk
   and the bend check measure it. **At the final `κ_j`** (after the greatest over the directions
   and the chord margin) **C1 and C2 are checked again in every direction**, and the joint is
   named not read if either fails there (C6). Where a direction has no crossing, or C1 fails at the
   cap, the direction is named in the build's answer and the joint is **not read** (below). Cost:
   at most 8 × 801 × (200 marches and 40 bisections) evaluations of the whole field a joint, plus
   40 × 801 rule evaluations with the cap's test and the final re-check beside them; a pure function of the body, charged to the build.

`κ_b`, a node's width, is the greatest of its joints' (the hips: the lumbar joint and two hips;
the chest: the neck and two shoulders). **The probe's readings** (`skin_probe.rs`, the
reviewer's direction kept; to be measured again by the coder; the chord margin not included;
review 9 reproduced the knee, elbow and wrist exactly):

| joint | man: κ read | (C2 / C1) | text's `ρ r` | woman: κ read | (C2 / C1) | text's | C2 had the rule read `F` |
|---|---|---|---|---|---|---|---|
| knee (90°) | **29.7 mm** | 29.7 / 25.9 | 25.0 | **30.3** | 30.3 / 25.2 | 24.4 | 26.8 (man), 29.0 (woman) |
| elbow (90°) | **22.0** | 22.0 / 17.2 | 18.7 | **18.6** | 18.6 / 14.5 | 15.9 | 21.7, 15.8 |
| wrist (60°) | **7.7** | 6.4 / 7.7 | 6.1 | **6.8** | 5.5 / 6.8 | 5.4 | 6.1, 5.2 |
| hip (90°) | not read: 63 to 124 by direction, no crossing on one | | 41 (girth) | not read: 56 to 107 | | 41 | |
| shoulder (90°) | not read: no crossing on three directions | | 23 (girth) | not read: C1 holds at no width on two | | | |
| neck to head (30°) | not read: C1 asks 31 to 125 | | | not read: 36 to 85 | | | 4.5 against 9.7 |

The knee and the elbow read alike in all eight directions (their end sections are round); the
wrist's broad side rules, by C1, as section 3 found under 75 degrees. The last column is T3's
bias in numbers: at the neck the head's value, read on `F`, is about a fifth of its `Q` (C2's
parent side 1.8 mm against 9.7), which is the head's divisor 5.5 at work; at the knee and the
elbow the divisors 1.1 to 1.8 move C2 by 1 to 6 mm.

**Where the reading does not hold: the hip, the shoulder, the neck, the trunk and the ankle.**
The reading's premise is two outlines along one line meeting end to end. At the hip the parent's
outline is the trunk's side above the hip joint, 80 to 260 mm from the line, and the read widths
(6 to 12 cm) exceed the thigh's least half size, where `Q`'s hold begins (T3 (3)); at the
shoulder and the neck the line meets the chest, the jaw or nothing. **Their widths are NOT
DERIVED**: the hip and the shoulder keep the first estimate (the thigh's and the flexed biceps'
girths as circles, about 41 and 23 mm on the man: section 3's formula used as an estimate, the
review's "measured, then pinned"), the trunk's joints, the neck's and the ankle's `ρ(θ) r` of
their stations, each named as an estimate in the build's answer, and the bend check measures
them. A derivation for a joint bent or branched at rest is open; one width per node means the
hips' estimate is also the lumbar joint's.

**Decided by the lead (2026-12-06): review 9's option (a).** The hinge-on-axis cylinder model is
**the wrong model** at the hip, the shoulder and the neck. Linear blending turns the child about
its head, so the hinge's place is right; what fails is the premise that the parent's surface is an
outline coaxial with the child's: at the hip the parent along the thigh's line is **the trunk's
flank** (80 to 263 mm out); at the shoulder the line meets **the chest wall** or nothing; at the
neck the head's outline **steps from the neck's at the jaw** and occiput, and C1's `w′ a` term
blows up on the step (31 to 125 mm for 30 degrees). The inside of a bend there is a limb against a
trunk's wall (groin, armpit, under the jaw). So: build items 1 to 5 are coded with those joints'
girth widths **named as estimates**; build item 4 pins the fold counts at those joints as **named
faults held by a test** (failing when a count rises or falls) and, in the test only, reports for
the median man and woman the least width that folds nothing there at 45 and 90 degrees beside each
estimate. A trunk-limb derivation (a limb against a plane at a rest angle read per direction) is
listed in section 6 as text to be written later; it does not block motion. The field's own width is 0 at the knee, the elbow and
the wrist, and 20 mm at the hip (no seam: the hip joint is at no end of the `hips` bone) and the
shoulder (the collar bone and the upper arm bend by 55 degrees, past 7.8's 40).

**Four influences.** Where more than four `ω_b` are positive, let `τ` be the fifth greatest and
`ω′_b = (ω_b − τ)⁺ / Σ_c (ω_c − τ)⁺`; where at most four are positive, `τ = 0` and `ω′ = ω`.
Then **quantised** to `unorm8` by largest remainders (floor each `255 ω′_b`, give the remaining
units to the greatest fractional parts, ties by rig bone order): the sum is 255 exactly.

**What is proved, and what is not.**

1. **`ω ≥ 0` and `Σ ω = 1`: PROVED** (in exact arithmetic). Each node's shares are 7.9's, so
   non-negative and summing to one; by induction from the root the masses reaching a node's own
   weight and its children add to the node's mass, and the root's is 1. `ω′` keeps both: each
   term is non-negative and the sum is divided out (its denominator is section 2's (4)). The
   quantised weights sum to 255 by construction.
2. **Continuity: PROVED, with a bound** (T8), for `κ_b > 0` and `K > 0`, before reduction. Each
   `Q_i` is `L_i`-Lipschitz (T3 (2)), so `U_b`, `S_b` (least of such) and `V_b` (7.9 (3): a join
   moves by at most the most any of its values moves) are `Λ`-Lipschitz, `Λ = max_i L_i`. `P`
   does not move a point farther than its argument moves (the nearest point of a convex set). At a
   node, the pair `(α_b, 1 − α_b)` moves in the Euclidean norm by at most `√2 Λ |Δx| / κ_b`, so
   `|Δα_b| ≤ Λ |Δx| / κ_b`; the children's shares `γ` (`m_b` of them) by at most
   `√m_b · √m_b Λ |Δx| / K` in the sum of their sizes. **Change one node's split at a time:** the
   split `(α, (1 − α) γ)` moves in ℓ1 by at most `2|Δα| + ‖Δγ‖₁ ≤ 2Λ|Δx|/κ_b + m_b Λ|Δx|/K`, and
   its effect on the leaves is at most that times the node's mass, which is at most 1 (the leaves
   below a node are a fixed distribution of each unit of its split, given the other nodes' splits).
   Summing over the nodes:
   **`‖ω(x) − ω(y)‖₁ ≤ L_ω |x − y|`, `L_ω = Λ (Σ_{b ∈ A} 2/κ_b + Σ_{b : m_b ≥ 2} m_b/K)`**, `A` the
   nodes with an own part **and** children (a leaf has `α = 1` always and no `κ`; the root has no
   own part and `α = 0`), the second sum over the nodes with two or more children (one child takes
   the whole mass, `γ = 1`). On the person, `A` is the hips, spine, chest, neck, upper arms,
   forearms, thighs and shins (the head, the hands and the feet are leaves); the second sum is the hips' and the chest's, `3/K` each. `L_ω`
   is a number of the build, written in its answer. **This `x`-bound stays as proved and loose,
   useful only as a statement, never as a test** (C2): `Λ` is the head's, while at the limbs'
   nodes the parts that can be least have `L` 1.1 to 1.8, so it is loose by about 3 to 5 there.
   **Held in the values (C2), where it is exact and needs no slack:** for the two value vectors
   read at a segment's ends,
   **`‖Δω‖₁ ≤ C ‖ΔQ‖_∞`, `C = Σ_{b∈A} 2/κ_b + Σ_{m_b≥2} m_b/K`** (the proof above with `Λ |Δx|`
   replaced by `‖ΔQ‖_∞`: each `U_b`, `S_b`, `V_b` moves by at most `‖ΔQ‖_∞`, the least and 7.9's
   join being 1-Lipschitz in the sup norm). **Why not the check in `x`: it cannot fail.** Its right
   side is `L_ω (|Δx| + 2σ_Q)`; on the median man `Λ = 5.50` and the widths of this section (knee
   29.7, elbow 22.0, wrist 7.7, hips 41, shoulders 23, and the `ρ(θ) r` estimates of the trunk's,
   the neck's and the ankle's, about 5 to 11 mm) give `Σ_A 2/κ_b + 6/K` of about 2,400 a metre, so
   `L_ω` is about 13,000 a metre; caro's slack at the knee is 0.164 mm, so `2σ_Q = 2 · 5.5 · σ` is
   about 1.8 mm and the right side about 24. No two weight vectors differ by more than 2 in ℓ1, so
   no segment of any length fails, and the seeded fault `κ_sib = 0` (a jump of at most 2 at the
   crotch) passes; even without the slack term the bound is vacuous past `|Δx|` of about 0.15 mm.
   The values' check is made on segments of at most 20 µm through the placed ties (then
   `C ‖ΔQ‖_∞` is under 0.1 and the seed's step fails); `|ΔQ_i| ≤ L_i |Δx|` stays item 0's own
   test. **Where it fails:** a width of 0 (the seeded fault `κ_sib = 0` gives a step where two
   siblings tie).
   **The reduction (T9).** Where more than four weights are positive and the fifth greatest `τ`
   is below the fourth, the reduction is continuous (the fifth greatest of continuous functions
   is continuous, and the denominator is positive). **Where the five greatest are equal**
   (`Σ (ω_c − τ)⁺ = 0`, the form `0/0`) it is **undefined, and no definition makes it
   continuous**: approaching that point with the fourth greatest ahead gives each of the four
   `1/4`, approaching with another of the five ahead gives that one's share, so the limits
   differ. **It is a point of discontinuity**, not only a place without a uniform bound. The rule
   defines it so that it is deterministic: at `0/0`, the four of the five with the least rig bone
   indices take `1/4` each. **At `0/0` the reduction is deterministic and not mirror-symmetric**
   (C10): `figure::BONES` lists every `_l` just before its `_r`, so where both of a pair are among
   the five and hold the greatest index (`thigh_l` 12, `thigh_r` 13 with three trunk bones), the
   rule drops `thigh_r` at the point and also at its mirror image, where symmetry asks it to drop
   `thigh_l`. Elsewhere the reduction (the fifth greatest, `τ`) is invariant under a permutation
   of bones and so mirror-symmetric. Five equal weights is four equations on a surface; that no vertex lies
   at or near one is **NOT PROVED**: the build counts the vertices the reduction touches, the least
   denominator, and those at `0/0`. Quantisation moves each weight by under 1/255; it is not
   continuous, and is not meant to be.
3. **Culls and the join's edge: PROVED harmless.** A value `k` or more above a node's least has
   share 0 and leaves the others unchanged (7.9 (6)), and reaches it continuously (the
   projection is continuous); no part is culled (all are read). Two parts on one rig bone
   (`chest` and both clavicles; `foot` and `sole`) are joined by their least, which is continuous
   and 1-Lipschitz; at their tie the weights have a kink, not a step.
4. **A bone's own surface gets exactly that bone: PROVED under a condition, false in general,
   by design.** *Exactly:* `ω_B = 1` if and only if at every node `a` on the path from the root
   to `B` the option toward `B` is the least and every other option (own, the subtree toward
   `B` among its siblings) reads at least `κ_a` (own against children) or `K` (between siblings)
   above it, and at `B` every child subtree reads at least `κ_B` above `U_B` (7.9 (6) at each
   node, and the shares' sum for the converse). *From `cujus`:* a point `Own` for a part of `B`
   (every part not on `B` reading at least `K` above the least of `B`'s parts, with the margin)
   has `ω_B = 1` **whenever every `κ` on the path and at `B` is at most `K`.** (`cujus` reads `F`,
   the rule `Q`: on `B`'s own surface `Q_B = F_B = 0` and every other part's `Q ≥ F` outside its
   flesh, so the statement carries to `Q` there. At a vertex off that surface by `e`, `Q_B` may
   exceed `F_B` by up to `(L_B − 1) e`, which `cujus`'s margin `2(δ + σ)` is not shown to cover:
   **NOT PROVED** off the surface; build item 1 holds it on hand-made bodies, T10.)
   *The honest gate (C11), which is not the rule's own condition:* inside a part's flesh `ψ < 0`
   gives `Q ≤ F`; outside `Q − F = ψ (1 − 1/L) ≥ 0`. So **at a vertex where `cujus` says `Own(B)`
   (with its margin `2(δ + σ)`), every `κ` on the path and at `B` is at most `K`, and
   `Q_i − F_i ≤ 2(δ + σ)` for the part `i` of `B` that reads least by `F`, the rule gives 255 on
   `B`** (the competitors' `Q_j ≥ F_j ≥ F_i + K + 2(δ + σ) ≥ Q_i + K`, and review 8's argument
   for the joins). The gate reads only `B`'s own part, never a competitor, so it is no tautology.
   The knee's,
   elbow's, hip's and shoulder's skin widths exceed `K` on purpose (section 3), so near those
   joints a point the field calls a bone's own is shared with the next bone. The checks hold the
   exact condition, not the field's label.
5. **Left and right: PROVED for the function, NOT PROVED for the mesh.** The shape `body` makes
   each `_r` bone the mirror of its `_l` (X negated) and the tree is mirror-symmetric (the hips
   and the chest have twin children joined by one width), so in exact arithmetic
   `ω_{b′}(Sx) = ω_b(x)`. In `f32` it holds bit for bit only if each twin's field is the bit
   mirror of the other's (not checked), and on the mesh only as far as the mesh itself is
   mirrored (the mesher's grid is not shown to be). Quantisation's tie-break by bone order can
   give a vertex on the middle plane `1/255` more on one side. **This holds away from `0/0`
   points and quantisation ties** (C10: at `0/0` the reduction is deterministic and not
   mirror-symmetric, (2) above); the build counts such vertices.
6. **How many influences, where.** On the person, the nodes with more than one child are the
   hips (`spine`, `thigh_l`, `thigh_r`) and the chest (`neck`, `upperarm_l`, `upperarm_r`). The
   most a point can have from one node is its own and its children; along the path, every node
   the mass passes adds at most its own. Expected at rest: the crotch three (`hips` and both
   thighs); under the arm three or four (`spine`, `chest`, `upperarm`, where the chest joint's
   height is near the armpit's); the neck's root three (`chest`, `neck`, a little `spine`).
   **NOT MEASURED**: build item 2 counts, on the median man and woman and the forty,
   the vertices with five or more before reduction and the greatest `τ`.

### 3. What linear blending does at a bend

The model: a round limb of radius `r` along `y`, its joint at `y = 0`, the child bent by `θ`
about an axis through the joint square to the limb, the child's weight `w(y)` rising from 0 to 1
through the joint. Linear blending moves a point `p` (from the joint) to
`p′ = (1 − w) p + w R p`. In the bend plane, as complex numbers, that is multiplication by
`z = 1 − w + w e^{iθ}`, a turn and a scaling by
`c(w, θ) = |z| = √(1 − 2w(1 − w)(1 − cos θ))`.

**(A) Where the weight is one half, the limb is squashed by `cos(θ/2)`: PROVED, exact, for any
width.** Every point with `w = 1/2` keeps its component along the axis of the bend and has the
rest scaled by `cos(θ/2)` and turned by `θ/2`. So the section through the points of weight one
half, which lies in the plane that halves the bend (the mitre), is the rest section squashed by
`cos(θ/2)` in the bend's direction, whatever the section's shape and whatever the transition's
width. A rigid (mitred) bend makes that section stretched by `1/cos(θ/2)` instead. For a round
limb the girth there is (Ramanujan's perimeter):

| bend | `cos(θ/2)` (area kept) | girth / rest | girth / mitred bend |
|---|---|---|---|
| 45° | 0.924 | 0.962 | 0.924 |
| 90° | 0.707 | **0.860** (−14.0%) | 0.707 |
| 135° | 0.383 | 0.726 | 0.383 |
| knee, man's range 137.7° | 0.361 | 0.719 | 0.361 |
| knee, woman's 141.9° | 0.326 | 0.707 | 0.326 |
| elbow, man's 144.6° | 0.304 | 0.699 | 0.304 |
| elbow, woman's 150.0° | 0.259 | 0.685 | 0.259 |

The median man's knee (radius 60.6 mm at the station, 0.93 of the lower thigh's girth): a girth
of 380.8 mm at rest reads 327.4 mm at 90 degrees. His elbow (45.4 mm): 285.3 to 245.3 mm. **This
is accepted for the first slice: linear blending loses 14% of girth at a right angle at the
joint's middle, 28 to 32% at the end of a knee's or an elbow's range, whatever the weights.**
No width of transition changes it; only a different deformer does (below).

**(B) The volume lost: PROVED, closed form, for a weight that depends on `y` alone and no fold.**
The map's Jacobian is `det J = c(w)² + w′(y) [x sin θ − (1 − 2w)(1 − cos θ) y]` (`x` across the
limb in the bend plane, toward the outside of the bend; the matrix determinant lemma on
`M(w) + (R − I) p ⊗ ∇w`). Over a round section the `x` term integrates to 0, and with
`g = w(1 − w)`, `w′(1 − 2w) = g′` and `∫ y g′ = −∫ g`:

**`ΔV = π r² (1 − cos θ) ∫ w(1 − w) dy`.**

For a linear ramp of half-length `h` it is `π r² (1 − cos θ) h/3`, a share `(1 − cos θ)/6` of the
ramp's own volume (16.7% at 90 degrees, 29.0% at 137.7). The wider the transition, the more is
lost, at every bend: that is the price of (C).

**(C) No fold on the inside, two conditions.** *(C1), local:* `det J > 0` on the inside line
`x = −r`. The `y` term is never negative for a ramp with `w ≥ 1/2` exactly where `y ≥ 0`, so a
sufficient condition is `w′(y) r sin θ < c(w(y))²`; at the joint's plane it is also necessary:
`w′(0) < 1/(2 r tan(θ/2))`. *(C2), global:* the two rigid remainders' inside lines cross at the
mitre, `r tan(θ/2)` from the joint along each; a transition shorter than that leaves them
crossing, an overlap of the rigid parts themselves. For a linear ramp both are **`h ≥ r
tan(θ/2)`**, C2 as a necessary condition and C1 (strictly, `h > r tan(θ/2)`) **PROVED on the
whole inside line** (T2): `w′ = 1/(2h)` is constant on the ramp, `w ≥ 1/2` exactly where `y ≥ 0`
so the `y` term is never negative, and the sufficient condition's right side `c(w)²` is least at
`w = 1/2`, where it is `cos²(θ/2)`; `r sin θ / (2h) < cos²(θ/2)` is `h > r tan(θ/2)`. And as
`x ≥ −r` on a round section and `w′ ≥ 0`, `det J` anywhere on the limb is at least its value on
the inside line at the same `y`: **local injectivity on the whole limb, PROVED for the model**.
Not proved, for the model or the person: that no two distant parts of the posed surface meet
(C2 is necessary, not sufficient). **A step (`h = 0`, the field's own shares at a straight
joint) folds at any bend: PROVED** (`w′` unbounded at the plane).

**The rule's ramp at a straight joint.** Two capped round bones of radius `r` meeting straight
on, as the knee and the elbow are: on the surface at `y` past the joint, the other bone reads
`√(y² + r²) − r`, so the child's share is `w = 1/2 + sign(y)(√(y² + r²) − r)/(2κ)`, held to
`[0, 1]`, reaching 1 at `y_s = √(2rκ + κ²)`. (With T3's `Q`, this is caro's own value for a
round bone of one radius with a level cap: `Q` is the distance there, T3 (3).) Its slope is 0 at
the plane and greatest at its ends, where `c = 1`. (C2) asks `y_s ≥ r tan(θ/2)`, that is
**`κ ≥ r (sec(θ/2) − 1)`** (PROVED, as a necessary condition, for this model); (C1) was searched
by the probe (a bisection on `κ/r`). **`ρ(θ) = max(C1 probe, sec(θ/2) − 1)`** (T2): the first
probe's crossing test (1,200 points over `10 r`) missed small crossings, so its "least" sat just
under the proved bound from 90 degrees on (0.412, 0.998, 1.771, 2.862); those are replaced by the
bound. Only `≥` is proved; that C1 does not bind from 90 degrees on is the probe's:

| design bend | `ρ = ` least `κ/r` | C1 probe | `sec(θ/2) − 1` | volume lost at that bend, `π r³` | ramp half-length `y_s/r` |
|---|---|---|---|---|---|
| 30° | 0.087 | 0.087 | 0.035 | 0.023 | 0.43 |
| 60° | 0.189 | 0.189 | 0.155 | 0.127 | 0.64 |
| 90° | **0.414** | under 0.414 | 0.414 | 0.389 | 1.00 |
| 120° | **1.000** | under 1.000 | 1.000 | 0.986 | 1.73 |
| 137.7° | **1.772** | under 1.772 | 1.772 | 1.670 | 2.58 |
| 150° | **2.864** | under 2.864 | 2.864 | 2.532 | 3.73 |

(The volume and ramp columns are the first probe's at its widths; at the bound they move in the
third place.) Under about 75 degrees the local condition rules (a narrow ramp is steep at its
ends), above it the crossing at the mitre does. **This table is the model's illustration only**:
the person's widths are read on its field (section 2, T1). In millimetres at the 90-degree design, on the median man, at the
first widths (25.0 and 18.7 mm; the read widths of section 2 are larger, so the losses are too,
measured by build item 4): the knee loses about 272 cm³ (of the 1.39 litres of limb in its 12 cm ramp, 19.5%), the elbow about
114 cm³. Designing for the knee's whole range instead (137.7 degrees) asks `κ` of 107 mm, a ramp
of 31 cm (most of a thigh), and loses 1.17 litres at that bend: so **the design bend is 90
degrees, and past it the inside folds** (the calf meets the thigh as flesh does, but through it);
the checks count those faces.

**Why the skin's width is not the field's.** The field's join width says how far the rest shape's
fill reaches: nothing at a straight joint, 2 cm where bones bend. The skin's width must reach
`r (sec(θ/2) − 1)` for the bends the joint is asked to make: it scales with the limb's radius and
the bend, not with the fillet. The values the rule reads are the field's; the width is the
joint's.

**What the model leaves out.** The hinge on the limb's axis (a real knee's axis is behind it);
round sections (the wrist's is 1.16 by 0.84; the formulas use the half size in the bend's
direction, the rule the greater); joints that bend at rest or branch (the hip, the shoulder, the
ankle, the neck's root: there the widths are the same formula used as an estimate, not derived,
and only the checks judge them); and twist. A rig of model-aligned frames bends an arm held 35
degrees out by a turn about model X, an axis 55 degrees from the forearm, so part of the turn is
a twist; at weight one half a twist by `φ` squashes the whole section by `cos(φ/2)` (the same
algebra, every direction square to the axis).

**Options, named and not designed.** (1) *The field in the posed frame:* evaluate each part's
field in its bone's posed frame, join as at rest, and mesh again (or move each vertex along the
field's slope onto the posed zero set): the join then fills the bend as it fills the rest pose,
with no collapse; cost: a meshing or a projection per pose, so key poses baked as corrective
shapes at build time, not per frame. (2) *Two-bone corrections:* a corrective shape per joint
and design bend, the difference between (1) and linear blending, blended by the bend's angle at
run time. (3) *Dual quaternions:* keep (A)'s area at the price of a bulge; the engine's skinning
has none.

### 4. Checks that judge it by number

For the coder, each a test that fails on its seeded fault:

- **Sum and sign:** every vertex of every level of detail of a rigged person: weights sum to
  255, at most four, each index a bone of the rig, **no positive weight on bone 0** (the root;
  "none on the root" is read so, as unused slots carry index 0 with weight 0)
  (`MeshData::validate` and more).
- **Continuity, before reduction, in the values** (C2: the check in `x`,
  `‖Δω‖₁ ≤ L_ω (|Δx| + 2σ_Q)`, cannot fail, section 2 (2)): along 10,000 segments of at most
  20 µm between nearby rest points on the median man, for the value vectors read at the ends,
  `‖Δω‖₁ ≤ C ‖ΔQ‖_∞`, `C = Σ_{b∈A} 2/κ_b + Σ_{m_b≥2} m_b/K`, **the segments placed, not only
  random** (T10): a share of them crossing each sibling tie (the crotch, between the thighs at the
  hips; the armpits, between the upper arms and the neck's subtree at the chest) and each place
  where a part leaves the culled set of 7.6 (found by the cull's own test along the segment).
  Seeded faults: `κ_sib = 0` (fails at the ties); the culled set read in place of every part
  (fails where a part leaves it).
- **The reduction, after it** (T9): every vertex's reduced weights sum to 1 and are at most four;
  vertices whose fifth greatest was positive are counted with the least denominator; a small body
  built to have a point where five weights are equal (five parts meeting at one point, made with
  `Flesh::jointed`) gives the defined `0/0` answer there, and along a segment through it the
  reduced weights change by no more than the bound **except within a stated distance of that
  point**, where the test expects the jump. Seeded fault: the reduction without `τ` (dropping the
  fifth weight and dividing by the four): the reduced weights then jump where the fifth and the
  fourth exchange, which the post-reduction check along segments through such places fails.
- **Exactly own, judged independently** (T10): the rule's own condition is not the judge (that
  would be a tautology). (a) **the gate of section 2 (4) (C11)**, tested at every gated vertex:
  `cujus` `Own(B)` with its margin, every `κ` on the path and at `B` at most `K`, and
  `Q_i − F_i ≤ 2(δ + σ)` for the part `i` of `B` that reads least by `F`, gives 255 on `B`; the
  count of `Own` vertices the gate excludes is reported; and points exactly on `B`'s own surface
  (bisected on `F_B`), where `Q_B = F_B = 0` and the gate holds by construction, are added; (b) a
  small hand-made body (two capsules straight on, and a three-bone chain, built with
  `Flesh::jointed`, widths given) where the answer is known in closed form: points on one bone's
  surface farther than `κ` (by `Q`) from every other give that bone 255, and points at known
  places in the ramp give `w` within `1e-6` of its closed form. The share of vertices with 255 on
  each bone is written in the build's answer.
- **The rest pose:** skinned with the rest pose, every vertex within 2 µm of its built place
  (not bit for bit: the chain of translations `head − parent.head` and the weights over 255 are
  rounded in `f32`).
- **The half-weight theorem:** posing only the shin (then only the forearm) by `θ` about the axis
  square to it in the bend plane, every vertex bound to the two bones alone moves to
  `(1 − w) p + w R p` (within 1 µm), and its distance from the bend's axis is `c(w, θ)` times its
  rest distance (within 1e-5).
- **Girth at the bend:** the posed mesh cut by the mitre plane, at 45, 90 and 135 degrees: its
  length against the rest cut squashed by `cos(θ/2)` (section 3 (A)), within 1% (the engine's
  estimate of the mesh's own error there; a miss is a finding, not a tolerance to widen).
- **No fold to the design bend:** for the knees, the elbows, the hips and the shoulders, 0 to 90
  degrees in 15-degree steps: (i) no face turned, a face being turned when its posed normal and
  its rest normal moved by its vertices' blended rotation point apart; (ii) the posed mesh cut by
  the bend plane has no crossing of its own outline. **What "no fold up to 90 degrees" means
  (T1):** for the knee, the elbow and the wrist (to 60), whose widths were read on the field, the
  two conditions the text can state hold on the read line: C2, which is necessary and is met on
  both sides, and C1 by the model's formula on that line. **Nothing sufficient is proved for the
  person** (the model's local injectivity needs `w` to depend on `y` alone, round sections and
  the hinge on the axis; global injectivity is not proved even for the model). So 0 there is
  **predicted, not proved; the bend check counts**. For the hip, the shoulder and the joints not
  read, measured only; at the hip, the shoulder and the neck the counts are **pinned as named
  faults** (the lead's decision, section 2), and the test reports for the median two the least
  width that folds nothing there at 45 and 90 degrees beside each estimate. Past 90 degrees to the joint's range: both counted and pinned, as the person's
  faults are (a count that moves fails until it is moved on purpose). Linear blending keeps a
  closed mesh closed (the faces do not change), so "closed" is a property, not a check.
- **The walk:** a gait made with `"body": "auto"` on the median man's person and on the figure of
  the same body; `check_clip` with each mesh, at the default `[motion]` numbers: `foot_sliding`,
  `floating`, `ground_penetration` (skinned vertices), `joint_limits`, `root_drift` and
  `loop_seam` (`pops`, `hover` and `leap_apex` do not apply to a walk). The person passes every
  check the figure passes; where it does not, the number is the finding. And `anim_get` on a
  rigged person answers its clips, not `not_rigged`.

### 5. The build list

Review 8's list (items 0 to 6), each item one coder and one commit with its tests and its seeded
faults named. No item touches a shaping rule (`Homo::new` and its stations), a tolerance, the
mesher, a number `caro`'s field gives or the fourteen bones. **Which can start:** item 0 now;
**items 1 and 2 are ready to code after item 0** (the narrow re-review of T1 and T3, review 9, is
applied here); items 3 to 6 follow 2 (item 3 needs only 1 and fixed widths to start its
plumbing, but its tests pin weights, so it lands after 2).

0. **caro's one interface: two additions** (review 9's paragraph, as given). `Flesh::part_values`,
   `part_data`, `part_local` and `shares` already exist on branch `m6-nervus3` (commit
   `e44c57b4`; `part_values(q) -> Vec<(usize, f32, f32)>`: part, `F`, half width; `join_shares`
   is private there). Add to `caro` (`crates/specula-model/src/caro.rs`), without changing
   `part_values`, `shares`, or any bit of `F`:
   - **`Flesh::part_values_undivided(q: V3) -> Vec<(usize, f32, f32, f32)>`**: for every part in
     order, uncull'd, `(part, F_i, Q_i, half_width)`, where `F_i` is the same bits
     `part_field(i, q)` gives and `Q_i = max(ψ_i, c_i)` (a swell's `Q` is its `F`). Both come from
     one evaluation: `Part::field` is split so that `ψ` (`m · (eased(n) − 1)`) is computed once
     and `F` is formed from it by exactly today's operations in today's order
     (`(ψ / lip).max(c)` or `(ψ * ratio).max(c)`): no new rounding enters `F`, so no mesh, normal,
     `Model::hash` or pinned hash moves (tested: `F` bit for bit against `part_field` over a
     million points, and the crate's pinned hashes unchanged). `half_width` is caro's slack for
     `F`; `Q`'s is the engine's estimate `lip_i · σ`, documented as an estimate. Cost: one extra
     `max` a bone part beyond `part_values`, 21 parts a vertex on a person.
   - **`caro::join_shares_of(values: &[f64], k: f64, out: &mut [f64]) -> f64`**: 7.9 (7)'s
     projection made public (the private `join_shares` without its seed), so that `cutis` projects
     at its own widths through caro's one implementation.

   Tests as NERVUS states them, and: `Q_i` is 0 on
   the part's surface (on points `whole` bisects to) and has `F_i`'s sign everywhere sampled;
   `Q_i ≥ F_i` outside; along a million pairs `|ΔQ_i| ≤ L_i |Δx|` (with `L_i σ` of slack); for a
   round bone of one radius with level caps `Q` is the distance within `1e-6` m. Seeded faults:
   `Q` returned as `L F` (fails the round-bone distance where the capsule term rules, at the
   widest station); `Q` returned as `F` (fails the distance by `L`).
1. **The rule, alone** (`crates/specula-model/src/cutis.rs`, new; `lib.rs` declares it). A
   `Tree` (parents, each node's `κ_b`, the sibling width), the map part → rig bone, and
   `weights(values, map, tree)` → up to four `(bone, u8)`, section 2 exactly, on the vector item 0
   returns (**only that interface of caro**: no loop of its own over `part_field`, no projection of
   its own), shares in `f64` from the `f32` values (arithmetic and sorting only: the determinism
   lints hold). Tests on small bodies made with `Flesh::jointed`: "sum and sign" (no positive
   weight on bone 0), "continuity, before reduction" **in the values** (C2:
   `‖Δω‖₁ ≤ C ‖ΔQ‖_∞` with T8's index set `A`, on segments of at most 20 µm through the placed
   ties of T10), "the reduction, after it" with T9's five-way body and its `0/0` answer,
   "exactly own, judged independently" (T10's hand-made bodies, and C11's gate where `cujus` is
   at hand); mirror symmetry on a mirrored body, away from `0/0` points and quantisation ties
   (C10); two equal round bones straight on have `w = 1/2` on the joint plane. The projection is
   `caro::join_shares_of` (item 0). Seeded faults:
   `κ_sib = 0` (fails the values' check at the tie); the reduction without `τ` (caught after reduction); the culled set (caught by the
   placed segments); a quantisation whose sum is not 255; `F` read in place of `Q` (the hand-made
   body with a divisor above 1 gives the ramp's closed form wrong).
2. **The widths and the map for a person, read on the field** (T1, with T3 as decided; `homo.rs`:
   the rig map, and each joint's `κ_j` by section 2's reading procedure, steps 1 to 5 as review 9
   corrected them (the march's cap and gaps, the cap tested first, the final re-check of C1 and C2
   at `κ_j`, the subtree's `L` in the chord margin, the fallback and the tie rule: C5 to C8; the
   greatest of eight an estimate, C9), from the frame and the person's own field at build; the
   hip's, the shoulder's and the neck's widths **named as estimates** in the build's answer, the
   lead's decision). Tests: the median man's and woman's knee, elbow and
   wrist widths printed beside the probe's (29.7, 22.0, 7.7 mm; 30.3, 18.6, 6.8 mm) and **pinned
   as the coder measures them** (a difference from the probe of more than 0.5 mm is reported to the
   lead, not tuned away); per joint and direction the C2 margin (the read `κ` less each side's
   requirement) printed; the hip, the shoulder, the neck, the trunk and the ankle named as "not
   read" with their reason and their estimate; the same for the forty, pinned; the influence count
   of section 2 (6) on the median two and the forty, pinned (vertices with five or more before
   reduction, the greatest `τ`, the least denominator, any `0/0`). Seeded faults: the crossing taken
   at `r tan(θ/2)` in place of the read polylines (moves the knee's width); one side of C2 only
   (the knee's width falls below the probe's).
3. **`rig.homo` and the binding** (`recipe.rs`): `RigDef` gains `homo`, read with
   `procgen::HOMO_FIELDS` as `figure` is; `rig.homo` beside `rig.bones` or `rig.figure` is refused
   by name.
   - **The bones** (T5): `build_rig` makes `figure::bones` of the person's body and shaping, and a
     `homo` part's bones are compared with the rig's **within 1 µm per coordinate**, refused as
     `rig_mismatch` past it. Why that tolerance: `Homo::recipe` writes each bone end rounded to a
     micrometre (`round_to`, `homo.rs:1194`), which moves a coordinate by at most 0.5 µm, while
     `figure::bones` casts the unrounded frame to `f32`; each `f32` rounding moves a coordinate
     under 2 m by at most half an ulp, under 0.12 µm; so 1 µm holds both with room, and is a
     thousand times under the millimetres by which another body's joints differ. Tests: the median
     two and the tallest heaviest woman are not refused; a part whose bones are moved by 10 µm is.
   - **The binding** (T4): it neither uses nor adds `FieldNormals` (a `homo` part has none,
     `recipe.rs:2389`, and giving it one would change its normals, its hash and, through the
     reserve, its grid). The weights are computed by evaluating caro's one interface (item 0) at
     each finished vertex's position, taken back into the part's own frame (the person's field
     frame, rest pose; the inverse of the part's followed transform, as `FieldNormals::shade` does;
     a part whose transform cannot be followed is refused by name for `rig.homo`), then the rule
     (item 1); off the engine thread, as the build is. They are stored as the model's skin
     (`MeshData`'s joints and weights). **No normal, position, colour, index or part range
     changes.**
   - **What each hash covers.** `MeshData::content_hash` covers positions, normals, colours,
     indices and part ranges, and joints and weights only when the mesh is skinned (`mesh.rs:398`);
     the model's hash is each level's content hash, the collider, textures, then the rig when there
     is one (`Rig::hash_into`: names, parents, ends), then wind (`recipe.rs:1630` to `:1650`). So
     **an unrigged person's hashes do not move** (nothing of its path changes; its pinned hashes are
     the test), and **a rigged person built on the same grid differs from the unrigged only by the
     joints and weights appended to each level's content hash and the rig appended to the model's
     hash**: the test builds both and holds every buffer but the skin equal, bit for bit, and the
     content hash recomputed with the skin stripped equal to the unrigged one.
   - **The charge** (T6): the binding's work is charged per vertex (21 values and the tree) and goes
     into the list of charges after a person's mesh and into the search's reserve (`procgen.rs`,
     FABRICA "Every charge after a person's mesh") **only for a recipe with `rig.homo`**; an
     unrigged recipe's charges and reserve, and so its grid, are unchanged. A rigged person's grid
     may be lower than the unrigged one's (the reserve is larger): the test builds the median man
     and the tallest heaviest woman both ways, **reports both grids**, and where they differ the
     hash comparison above does not apply and the person's held measures are read again on the
     rigged mesh (a measure out is a finding, not a tolerance to widen). The recipe comment at
     `recipe/caro.rs:325` says `blend` is not read for a person's skin. Tests: "sum and sign" on
     every level; split vertices alike; the build answers eighteen bones.
   - Seeded faults: the bones compared bit for bit (refuses the median man); the charge added to an
     unrigged recipe (moves a pinned hash or grid); a normal written by the binding (the buffer
     comparison fails).
4. **The bend checks** (`crates/specula-anim/tests/homo_skin.rs`, new): "the rest pose", "the
   half-weight theorem", "girth at the bend", "no fold to the design bend" (predicted 0 only for the
   joints whose `κ` was read, item 2; measured for the rest), with the counts past it pinned.
   **At the hip, the shoulder and the neck** (the lead's decision, section 2): the fold counts from
   0 to 90 degrees are pinned as **named faults held by a test** (it fails when a count rises or
   falls), and, **in the test only** (a sweep, never in the build), the least width that folds
   nothing at 45 and at 90 degrees is reported for the median man and woman beside each estimate
   (41 and 23 mm on the man, and the neck's). Seeded faults: weights from the field's own shares at its own widths (the step: folds at 15
   degrees); a ramp half as wide (folds before 90); the first widths `ρ(θ) r` (the C2 the reading
   says they miss: the count at 90 degrees is reported, not predicted).
5. **The walk**, as written (the same test file, and one engine test that `anim_get` on a rigged
   person is not `not_rigged`): section 4's last check. Seeded fault: soles mapped to their own
   bone (the checks then read the instep: `floating` fails).
6. **Pictures, for the lead**, as written: the median man and woman, rigged, knee and elbow at 0,
   45, 90 and 135 degrees and mid-stride, in clay, each with its numbers (girth at the bend, turned
   faces), checked by a model that did not take them.

### 6. What stays unproved or unknown

- Every statement of section 3 is about a round limb with its hinge on its axis; the person's
  joints are measured by section 4, not proved. The knee's, the elbow's and the wrist's widths are
  read on the field (T1): C2 met on both sides and C1 by the model's formula on the read line,
  sampled (the curve between samples not proved near its chord); **nothing sufficient against a
  fold is proved for the person**, and no global injectivity even for the model.
- Nothing is derived for the hip, the shoulder, the ankle, the trunk or the neck's root (bent or
  branched at rest): the reading's premise fails there (section 2) and their widths are an
  estimate; at the hip the reading asks 6 to 12 cm, which no design here accepts or refutes.
  **A trunk-limb derivation** (a limb against a plane at a rest angle read per direction) is to be
  written later, as text; it does not block motion (the lead's decision, section 2: review 9's
  option (a), the fold counts there pinned as named faults).
- The width over all directions: the greatest of eight is an estimate (C9).
- The `f32` error of `Q` (an estimate, `L σ`; no test of the rule depends on it, C4); that
  `cujus`'s `Own` implies 255 at a vertex off the surface by more than its margin over `L_B`
  (C11's gate holds it where `Q_i − F_i ≤ 2(δ + σ)`, and counts the `Own` vertices it excludes).
- (C1) under 90 degrees is a probe's number, not a closed form; from 90 degrees on, that C1 does
  not bind is the probe's (only C2's `≥` is proved).
- That no vertex lies at or near five equal weights (a point of discontinuity of the reduction);
  how many vertices the reduction touches.
- Mirror symmetry of the mesh, and so of its weights; at `0/0` the reduction is not
  mirror-symmetric (C10).
- That the design bend of 90 degrees is right: a judgement between volume lost at every bend and
  folds past it. The checks give the numbers; the owner may choose another.
- **Losses accepted for this slice:** 14% of girth at a right angle at the joint's middle, about
  30% at the end of a knee's or an elbow's range (section 3 (A)), and folds past the design bend.
  The top of the shoulder rides the chest (the clavicle has no bone): raising an arm pinches it.
  The options that remove the collapse (the field in the posed frame, corrections) are named in
  section 3 and not designed.

## Decided: generators within generators (2026-12-04)

The owner, 2026-12-04: "Generator within generator. Ones that, with mathematical formula, cheaply
generates a models at each specific point of their body. In the first, you get the points,
connected by lines, generating a shape around those lines, connected together are the bodies. By
then, once connected, you don't need these shapes to clash but merge together. In and out. Those
lines would, at same time, act as an animation skeleton." Good enough to look real (the owner named
Skyrim, Fallout and Kingdom Come: Deliverance as the bar), by numbers and not by sculpting; the
same source restyled to anime; and the same shape serving 2D and 2.5D. And on where it lives: "This
stays within Part 4 and shape libraries", with the model library "merged or coupled with generator
library". So the plan as data above is no longer only noted: it is part 4's, after the person's
second slice, and before part 5, whose people, animals, creatures and machines are all plans.

### Three levels

| Level | What it generates | From | Exists |
|---|---|---|---|
| 1. The kind | the skeleton (points joined by lines; the lines are the rig) and the plan of what sits on each bone | a few numbers: sex, stature, weight, age, build, style; a kind's numbers for creatures | the corpus's frame for people; plans in Rust for three kinds |
| 2. Along each bone | the cross-section at every station: width, front and back depth, squareness, its offset from the bone, a muscle's swell where the muscle lies; a formula of the station's place, bounded | the kind's numbers; research R9 and R10 (sections, muscle thickness, skinfolds) | **not built**: the person's second slice builds its words (QUEUE item 48 (b)) |
| 3. At named places | details: a nail, an ear, a knuckle, a face; each a small bounded generator of its own, set at an anchor the body keeps | the shape library's forms as sculpt nodes (FORMAE.md, 5b); the atlas of small parts (QUEUE item 29) | anchors exist; the rest is not built |

The parts merge and never clash: every level feeds the one distance field of the `body`
(`caro`, DISTANCE_FIELDS.md section 7), which joins any number of parts smoothly; one mesh comes
out, once, at build time. In the game it is an ordinary skinned mesh, cheap on the low-end
reference machine.

**"Until they all match"** (the owner, 2026-11-29): a fit inside the engine adjusts each
section's numbers until the mesh's own measures (girths, breadths, depths, outlines) meet the
body's targets, and reports what is left over. The agent gives a few dozen numbers and reads a
short table; the engine handles the thousands of points.

### Where it lives

No new crate. The generators are `specula-exemplaria`'s plans, written as data (validated, compiled
and the same on every machine, as Lex is); kinds stay its numbers and specimens its seeded draws. A
generator's output is an ordinary recipe, built by `specula-model`, which stays the builder for
every recipe of every project; so the catalogue, levels of detail, colliders, the 2D baker and the
nerve take a generated body with no change. The shape library (`specula-formae`) is the vocabulary
the generators place. The three plans written in Rust (`tree`, `wheeled`, `box_creature`), with the
machines' and the person's, are the evidence for what the format must say.

### The look

- **Real enough, in this order of difficulty:** the body's outline and proportion (numbers, the
  corpus); joints that keep their volume as they bend (the field evaluated at key poses gives the
  corrective shapes those games make by hand); then the hard part, a face, as a generator with its
  own small skeleton (FIGURE.md); skin's fine relief (pores, wrinkles) as noise and curvature by
  formula, never a drawn image (the owner's "maths, not pictures"); hair and clothing as generators
  of their own (clothing is another layer of field over the body).
- **Anime is the same generator with other numbers:** the head's share of the body, the eyes' size,
  how soft the merges are, how simple the sections are, flat shading with outlines. A character is
  a change, not a rebuild.
- **2D and 2.5D from the same shape:** the shape library already draws a solid flat in a named view
  with its hidden faces removed, and the 2D baker is merged; one generated character gives a model,
  a layered sprite and an outline from the same numbers and skeleton.

### What the nerve does with it

A generator knows the width it meant at every station, so the nerve's outline (NERVUS.md, N2)
compares what was built with the generator's own numbers: an exact reference, and the difference
is a number to trust. Every generated thing comes with its own answer key, and its seeded faults
are the nerve's calibration cases.

### Open before the format is designed

Which joins a declared plan can promise to close; how the reach's bounds carry to every derived
number; where motion comes from for a plan with no hand-written gait; how a section's formula is
written so it stays bounded (a table of stations with smooth curves between, or a few named
curves); what the person's second slice teaches about the words. Designed after that slice, from
the plans in hand.
