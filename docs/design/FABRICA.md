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

**Corrected after review `rev-cutis/2`** (written 2026-12-10 after review `rev-cutis/2`, not
reviewed; `C:/lv/lanes/rev-cutis/2/review.md`, the review of build item 2 as coded at `1577e864`
on `m6-cutis`). Its corrections J1 to J9 are in section 2, "The width where C1 is not monotone,
and a line that leaves the joint", and the build list's items 2, 2b, 2c-1 and 2c-2 and what item 3 needs
are in section 5. Of substance: **each direction's width is the infimum of the widths at which
C1 holds, from a set computed exact up to the rounding of each root** (J1: the test is a
piecewise quadratic in `1/(2κ)`, so no bisection, and no dependence on the cap but a named
refusal); **a direction is read on its line up to the first sample of another's surface on
each side** (J2: `nervus::cujus`, not a step's length); the five places the text was
silent are now the rule (J3 to J7); C9's spread of the eight is corrected (J8) and the reading's
cost placed (J9). The numbers are from a throwaway probe, `C:/lv/lanes/cutx/1/cutx_probe.rs`
(not in the repository; its output `probe_summary.txt` and `probe_detail.txt` beside it), which
read the median two and the forty through junctura's own reading.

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
   through `p`, square to `d` and `n_k`.) **Superseded by J2 (below):** the direction is read
   on its line `L`, which ends at the first sample of another part's surface on each side; a
   pair across a gap is skipped by C1, `H_k` and `δ`, the crossing joins the kept samples on
   either side of a gap (as built), C2 reads samples, and every gap of `L` is refused at the final width (J2 (a), as fixed
   2026-12-11).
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
   the person's surface. **Superseded by J1 (below):** the bisection's width depended on the cap
   where the test is not monotone (body 18's elbows); the width is now the infimum of the widths
   at which C1 holds, from the set of such widths computed exact up to the rounding of each root.
   (The neck's 31 to 125 mm is a spread
   across the eight directions, not a sign of a test that is not monotone: on each of its
   directions C1 holds on one interval, J1's table.)
5. *The width.* `κ_j` is the greatest over the eight directions, **raised by the chord margin**
   `(L_U + L_V) δ`, `δ` the longest step between consecutive surface points, **`L_V` the greatest
   `L` of the parts of the child's subtree** (`V` is the least over it: knee, shin 1.11, foot and
   sole 1.43; elbow, forearm 1.19, hand 1.41) **and `L_U` the greatest of the parent bone's parts**
   (C7): the values are `L`-Lipschitz (section 2, T3), so this covers the chord between samples.
   The curve between two samples is **NOT PROVED** to stay near its chord (as for every sampled
   reading). **The greatest of eight directions is an estimate** (C9): a lower bound of the
   greatest over all directions, not a bound, as nothing bounds the width between them. At the
   knee and the elbow the eight differ by at most 0.5 mm (29.2 to 29.7) (**false; corrected by
   J8**: the median woman's knee spreads 1.826 mm, 28.472 to 30.298); at the wrist the extremes
   fall on the section's axes, which coincide with `s₁`, `s₂` for limbs in the frontal plane. And
   the rig bends about model axes (the elbow about model X, 55 degrees from a forearm held 35
   degrees out), so the bend the walk asks is not one of the eight hinges square to `d`; the walk
   and the bend check measure it. **At the final `κ_j`** (after the greatest over the directions
   and the chord margin) **C1 and C2 are checked again in every direction**, and the joint is
   named not read if either fails there (C6). Where a direction has no crossing, or C1 fails at the
   cap, the direction is named in the build's answer and the joint is **not read** (below). Cost:
   at most 8 × 801 × (200 marches and 40 bisections) evaluations of the whole field a joint, plus
   40 × 801 rule evaluations with the cap's test and the final re-check beside them; a pure function of the body, charged to the build.
   (Where it runs and what item 3's charge must hold: J9.)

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

**The width where C1 is not monotone, and a line that leaves the joint (J1 to J9; written
2026-12-10 after review `rev-cutis/2`; reviewed (`C:/lv/lanes/rev-cutx/1/REPORT.md`: fix first);
fixed by a finisher on the lead's decisions; second review (`C:/lv/lanes/rev-cutx/2/REPORT.md`):
build 2b from it; 2c after eleven fixes; those fixes made by a finisher on the lead's decision
that there is one stretch `L`; third review (`C:/lv/lanes/rev-cutx/3/REPORT.md`): fix first, ten
fixes; made by a finisher on the lead's decisions (the guarantee is for the kept samples,
`gaps_passed` reported; `C2PastCap` stays; 2c split into 2c-1 and 2c-2); the fixes read by the
lead from the diff, not re-reviewed; brought in line with item 2c-1's code (`304ab05f`) by a
finisher on 2026-12-11, not reviewed: J2's *Recomputed* and its note on refusing every gap
(body 18's elbows pass no gap: trailing drops, run, not reasoned), J1's double root (the code's
discriminant rounds above 0: test (xiv)), J9's bounds (1,544,328 whole-field evaluations a
joint, with the axis-point test; the undivided readings and the arithmetic's bounds added)).**
Build item 2 was coded to steps 1 to 5
(`homo::junctura`, `1577e864` on `m6-cutis`) and reviewed: the median two's widths are right to
the micrometre, and the review found where the steps themselves are weak. Body 18 of the forty (a
woman of 1.479 m, build +2.20, shoulders −3) reads both elbows at 401.562 mm, past the reading's
own cap of 0.4 m: in two of the eight directions C1 holds at 20.636 mm, fails from 71.420 mm to
117.147 mm and holds again from there; the 40 bisections landed on 117.147; the window at that
width took in a step of the read line of 110.657 mm onto the chest; and the chord margin with
that step added 284.415 mm. With the cap at 0.8 m the same code reads 21.930 mm. So the width
depended on an arbitrary cap (J1) and on samples that are not the joint's surface (J2). The
probe (`cutx_probe.rs`) read every direction of the knees, elbows and wrists of the median two
and the forty, and the neck to the head for comparison (not read by the build): 42 bodies, 2,352
joint-directions. Its checks of itself: the exact set below against the code's own test on a
1 mm grid from 1 to 400 mm, 0 disagreements; the polynomial against the code's expression at
every piece's middle, 0 disagreements; its replay of the bisection as built against the forty's
pins, 0 differences.

J1. **Which width is the joint's where C1 is not monotone in `κ`.**

*The test as a function of the width: PROVED (algebra on the samples).* Fix one direction's
samples. For a pair of consecutive samples (no dropped sample between) put `t = U − V` at each,
`ȳ` and `ā` the pair's middle, `k = 1 − cos θ`, and `s = 1/(2κ)`. Each share is
`w = clamp(1/2 + t s, 0, 1)`: held at 0 or 1 for `s ≥ 1/(2|t|)`, and `1/2 + t s`, affine in `s`,
below. The pair's two points `1/(2|t|)` cut `s > 0` into at most three pieces, on each of which
`w̄ = (w_i + w_{i+1})/2` and `w′ = (w_{i+1} − w_i)/Δ` are affine in `s`. Step 4's test at the
pair is `D = 1 − 2k w̄ + 2k w̄² + w′ (e + f w̄)`, `e = −ā sin θ − k ȳ`, `f = 2k ȳ` (`c(w̄)²` written
out, and `1 − 2w̄` at the middle): **on each piece a polynomial of degree at most 2 in `s`.** So
the widths at which the pair fails (`D ≤ 0`) are a union of at most six closed intervals, their
ends the roots of those quadratics or the pieces' ends, and C1 at `κ` (every pair) holds exactly
outside the union over the pairs (at most 4,800 intervals a direction). **The set `H_k` of
widths at which C1 holds on the read line is computed exact up to the rounding of each
root**: the f64 rounding of a simple root, and about its square root near a double root (a
change ε in the coefficients moves a double root by about √ε: the pair below carries a spurious
failing band of about ±3.7e−8 of `κ*`, some 0.7 nm at 20 mm, harmless against the pins'
micrometres; the review `rev-cutis/4`, finding 9), with no bisection and no grid: each pair's quadratics are solved, the sign of each
sub-interval is read by the code's own test at its middle, and the intervals are merged. `H_k` is
open (C1 is `D > 0`), so its ends are roots at which `D = 0`, where the code's own test may hold
or fail (the review's `roots_side.py`: of 76,372 computed roots it held at 38,359 and failed at
38,013); nothing below asks C1 at an end. Rounding can lose a root: near a double root a
discriminant rounded below 0 merges two sub-intervals, and the test at their middle gives one
sign to both, which nothing in the computation shows. What guards the width is not the exact
set but the check of C1 by the code's own test at `κ_j`, on every pair (the rule, below). The
degenerate cases, each written so the coder handles it: a **zero leading coefficient** (the
quadratic term vanishes: on the piece where both shares are in the ramp it is `2k t̄ (t̄ + ȳ t′)`,
`t′` the pair's slope of `t`, zero at `t̄ = 0` among others): the piece is linear, or
constant, and is solved as such; a **discriminant below zero** (`< 0`): no root inside the piece,
whose one sign is read at its middle; a **discriminant of exactly zero**: the double root, a
failing set of one point (or a holding one), kept as an interval of length zero, never dropped.
The code's own test can disagree with the computed set beside a double root (the review
`rev-cutx/2`'s `lead_term.py`: 90 degrees, `ā` 40 mm, `t′` 1, the pair at `j` = 60 and 61,
`t̄` 9.950 mm, where `B² = 4AC`: the computed discriminant is 0, the double root
`κ*` = 20.000 mm, and the code's `D` is +2.1e−15 at `κ*` and −3.1e−15 at `κ*(1 + 1e−9)`, so the
code's test fails just above a width the computed set holds; in the code as built the same pair's
computed discriminant rounds above 0, so the width where the set holds and the test fails lies at
`κ*(1 + 44e−9)`, not `κ*(1 + 1e−9)`, a rounding accident no test now rests on: build row 2c-1,
test (xiv), takes `band: None` directly, and the branch of an exact zero is tested on
`s² − 2s + 1`); the check of C1 at `κ_j` by the
code's own test (the rule, below) is what refuses such a width, as `C1AtFinal` with no band to
name. Cost: arithmetic on samples already read; no evaluation of the field.

*What C1 at a width is about: PROVED.* A pair with both shares 0, or both 1, has `w′ = 0` and
`c = 1`, so `D = 1 > 0`. C1 at `κ` therefore tests only the pairs with a sample in the ramp at
`κ` (or across it): **it is a statement about the ramp chosen.** What the rule rests on is that
the weights are made at `κ_j` alone (below), so only C1 at `κ_j` concerns the weights made; a
failing band at other widths concerns ramps never used. (An earlier sentence here said a band of
failing widths above `κ` is made only by pairs that enter the ramp at those larger widths: false,
by the review's counterexample at 90 degrees, a pair at `y` = 10.0 and 10.5 mm with `t` = 0.75
and 1.25 mm and `ā` = 10 mm, both shares in the ramp for every `κ` above 1.25 mm, which holds at
1.2505 mm, fails from about 1.27 to 8.7 mm and holds again from 8.8 mm.) Section 3's "a smaller ramp is less safe" is proved for its linear ramp
(`h > r tan(θ/2)` is monotone) and was assumed for its capped straight joint ("the least
`κ/r`"); on that model sampled as the reading samples (`r` = 40 mm, `Δ` = 0.5 mm, `y` to `5 r`)
the probe finds one interval, `κ/r` from 0.0853 (30 degrees), 0.1892 (60) and 0.3278 (90) up to
the cap: **checked, not proved**. (Section 3's 0.087 at 30 degrees is its first probe's, sampled
otherwise; the estimates keep it.) On a read line it is false in general: body 18.

*The rule.* In each direction `κ_k` is **the infimum of the widths at or above `κ_C2,k` at which
C1 holds**, `inf (H_k ∩ [κ_C2,k, ∞))`: `κ_C2,k` where C1 holds there, else the upper end of the
failing band that contains it (a computed root, at which C1 itself is not required: `H_k` is
open). The joint's width is `κ_j = max_k κ_k + (L_U + L_V) δ`, as in step 5 (`δ` as J5 states);
the chord margin `(L_U + L_V) δ` is positive, so `κ_j` lies strictly above every `κ_k`, and C1 is
required at `κ_j` only. **Two refusals come before any width, as built, in the order the
directions are read (k = 0 to 7), the reading stopping at the first** (`read_joint`'s `?`,
junctura.rs:765 at `ac021bc0`): a direction of fewer than two samples on `L`, or with no
crossing on `L`, is refused `NoCrossing { k }` (J2); and a direction whose `κ_C2,k` passes the
cap is refused **`C2PastCap { k, needs }`** as soon as its C2 is read (junctura.rs:715 at
`ac021bc0`; **it stays as built**, the lead's decision after review `rev-cutx/3`, finding 6).
So `κ_j` is formed only when all eight directions passed both; a joint with a direction refused
`C2PastCap` is never named `PastCap`, and its fallback is J4's `ρ(θ) r` alone. The checks at
`κ_j`, **in this order**, the refusal named by the first that fails, and the joint **not read**:
(1) `κ_j` is at most the cap, else `PastCap` (a `κ_j` that is not a number, NaN, is refused `PastCap` too, as built: the review `rev-cutis/4`, finding 11); then **for each direction in turn, k = 0 to 7**:
(2) **C1 holds**
at `κ_j` on `L` (`κ_j` lies in no failing band of that direction, and the code's own test at
`κ_j` passes on every pair of `L`), else `C1AtFinal { k, band }`, `band` the failing band of
that direction's set that holds `κ_j`, **`None` when only the code's own test fails** and no
band of the set holds `κ_j` (the double root above); (3) **the gap test**: `L` has no gap (J2 (a): every gap is refused, the lead's decision of 2026-12-11), else `RunEnds { k, y, why: dropped }`; (4) **the window lies
inside `L`** (J2), else `RunEnds { k, y, why }`. C2 at `κ_j` holds by construction (`κ_j > κ_k ≥ κ_C2,k`; the review's finding 6):
a refusal named for it (`C2AtFinal`) is unreachable, kept so that a fault shows as a named
refusal, never as a panic in a build.

*Why the least.* (a) Among the widths that pass both checks it loses least volume: section 3 (B),
`ΔV ∝ ∫ w(1 − w) dy`, grows with the width; the text's own model asked for the least `κ/r`. (b)
It is defined without monotonicity, and it depends on the cap only through a named refusal (as
built, 401.562 mm was accepted past a cap of 400). (c) Where `H_k` above `κ_C2,k` is one interval
reaching the cap, the bisection found its lower end: the rule moves no width but those where it
is not.

*Why C1 at `κ_j` and not on all of `[κ_k, κ_j]`.* The weights are made at `κ_j` alone, and C1 at
a width is about that width's ramp (above): a failing band between `κ_k` and `κ_j` concerns ramps
never used. Reported, not required: each direction's clearance, the distance from `κ_j` down and
up to its nearest failing band (the vertices lie between the samples and between the eight
directions, so a width near a band's edge is fragile; no threshold is set, as none is derived).

*Why a refusal and not the next width at which every direction holds.* That width is set by the
edge of some direction's failing band, the same accident that gave body 18 117.147 mm, and
nothing bounds how far up it lies. A refused joint falls back to its named estimate (J4), and
the bend check measures it.

*Recomputed* (mm; `cutx_probe.rs`). **Joint-directions with more than one interval of `H_k`
above `κ_C2`: 4 of 2,352**, all body 18's elbows (the same 4 over `(0, cap]`; on the stretch the
probe read for J2, which is `L` in every direction but body 18's elbow_l k0 and elbow_r k4 (J2,
*Recomputed*), none):

| body, joint, directions | `κ_C2` | C1 holds over `(0, cap]` | as built | J1 |
|---|---|---|---|---|
| forty 18, elbow_l k1 and k7, elbow_r k3 and k5 | 20.636 | [15.669, 71.420] and [117.147, 400] | 117.147 | 20.636 |

Every other direction of the knees, elbows and wrists, and every direction of the neck, has one
interval reaching the cap. **Widths by J1 against as built**, every read joint of the 42 bodies:
equal to the micrometre but **body 18's elbows: 401.562 as built, 21.930 by J1** (greatest of
eight 20.636, `δ` 0.504, chord margin 1.294; the review's seed of a cap of 0.8 m read the same
21.930), and C1 holds at `κ_j` in every direction of every read joint (no `C1AtFinal`). The neck
to the head (not read by the build): J1 reads 58.410 to 394.400 on 24 bodies and passes the cap
on 18 (the bisection as built accepted 422.137 to 870.194 on those); J2 refuses all 42 (below).

J2. **A read line that leaves the joint's surface.**

*What a jump is, by what it means.* Step 1's surface point `x(y)` is the first exit of the whole
field along `n_k`. Where the ray leaves through the joint's own flesh it is a sample of the two
outlines the reading compares; where its first exit is on another part's surface (the chest
beside an arm held 35 degrees out; the trunk below the neck), it is not, and `U`, `V` there are
not the joint's blend. **A sample is the joint's** when its surface point is not certainly
another part's: `nervus::cujus`'s label, read with the rule of each of the person's bones that
carries a part of the parent rig bone or of the child's subtree (`S`: the thigh, shin, foot and
sole at the knee; the upper arm, forearm and hand at the elbow; the forearm and hand at the
wrist), is `Another` for none of them, with 1 µm as the point's distance from the surface (the
exit is bracketed to 2 mm / 2⁴⁰; cujus adds caro's slack itself). `Another` for every bone of `S`
means each part of `S` is left out of the join by a part reading its width below it, which is
cujus's (ii) for the set; `Joined` counts as the joint's, as a part of `S` takes part there.

*A join with a part outside `S`* (the lead's decision of 2026-12-11, after the review
`rev-cutis/5`, finding 5). A sample whose kept label is `Joined` with a part outside `S`, inside
the window, counts as the joint's like any other `Joined` sample, so **a joint's width can be
shaped by another part's join**. It happens: at the grid's heavy-short corner with thighs +3
(the shortest stature at the greatest weight), man and woman, 31 samples at each knee are joined
with a part outside `S`, and the knees read 36.556 mm (the man) and 40.278 mm (the woman). The answer
says so: `joined_least_outside_in_window` is above 0 (a lower bound: below). **The width stands
as read and is labelled by that count; whether the binding may use such a width as the joint's
own is the binding's text to decide** (owed there, not here).

*Why not a step's length.* On one smooth sheet consecutive points lie `Δ √(1 + (da/dy)²)` apart,
and `da/dy = −(∇G·d)/(∇G·n)` has no bound where the ray grazes the sheet: a Lipschitz constant
bounds `|∇G|` from above, never from below, so it bounds no ratio of slopes. Over the forty the
wrists' longest steps run without a break from 1.79 to 7.0 mm, on the hand's own surface, grazing
at the fingertip's end (the review); and a step onto another surface can be short (an arm lying
against the chest). **No step length certifies or refutes a change of surface, and no cheaper
certified test is known; the Lipschitz argument shows that no threshold on a step's length can
be one**: a threshold on the step would be fitted to these bodies. Only the
label says whose surface a point is on.

*The rule: the line to another's surface.* One stretch of a direction's line, about the joint
(`y = 0`): **the line `L`**, the samples from `y = 0` outward up to the first sample of another's
surface on each side, that sample left out (or to the line's end at ±0.2 m, or to where the
samples stop), dropped samples included as gaps: a dropped sample at `y = 0` is a gap of `L` like
any other (inside `[y_p, y_c]`, so (a) refuses it), and a sample of another's surface at `y = 0`
leaves `L` empty. **Everything is read on `L`:** the crossing `[y_p, y_c]`; C2; `H_k`; C1 at
`κ_j`; and `δ` (over the pairs in the window, J5). **A pair across a gap (a dropped sample
between its two samples) is skipped by C1, `H_k` and `δ`** (as built for C1, `c1_holds`, and
for `δ`, `longest_step`; `H_k` is new and does the same); **the crossing joins the kept samples
on either side of a gap, as built** (`first_crossing`, junctura.rs:615 at `ac021bc0`, makes its
polylines of the kept samples); **C2 reads samples, not pairs.** (The review `rev-cutx/3`,
finding 2: with the crossing's segments across a gap skipped, the round limb with the sample at
+40.0 mm dropped gives `NoCrossing`; as built it gives `RunEnds { why: dropped }` at
`y` = 39.5 mm, which is the rule.) A direction with fewer than two samples on `L`, or with no
crossing on `L`, is refused by name, `NoCrossing`, as built. At
`κ_j` (the checks (3) and (4) of J1's rule, after C1 in the same direction):
- (a) **every gap of `L` is refused** (the lead's decision of 2026-12-11, after the review
  `rev-cutis/4`, findings 1 to 3; `gap_in`): a gap (a dropped sample with kept samples on both
  sides) is refused wherever it lies, as `RunEnds { k, y, why: dropped }`, `y` the gap's lower
  sample (`gap_in` reports `p[0]`: on the parent's side the sample beyond the gap, on the
  child's the one before it). (Until then a gap was judged by C5's test as built: refused when
  its span overlapped `[y_p, y_c]`, which also caught a gap whose dropped samples all lay
  outside the interval beside a kept neighbour inside it, when the sample on either side of it
  was in the ramp, or when the shares at `κ_j` differed across it; two of those three clauses
  were held by no test, the review's seeds 6 and 7. That code is deleted.)
- (b) **the window lies inside `L`**: `L`'s two end samples with `w` equal to 0 or 1 at `κ_j`
  (that `[y_p, y_c]` lies within `L`'s ends holds by construction, as the crossing is found on
  `L`'s own segments: no branch is written for it); otherwise `RunEnds { k, y, why }`, `y` that
  end sample and `why` what lies beyond `L`'s last kept sample on that side, **dropped samples
  skipped**: **`another`** (the next kept sample is of another's surface, dropped samples
  between or not: the review `rev-cutx/3`'s case, drops at −42.0 to −44.5 mm and another's at
  −45.0 mm, is `another` at `y` = −41.5 mm), **`line_end`** (the end sample is the line's own at
  ±0.2 m), or **`samples_end`** (nothing more: no kept sample lies beyond, and the end sample is
  not at ±0.2 m; a wrist's line past the fingertip, where the march's start falls outside; 592
  of the 672 wrist lines of the 42 bodies end so, at +175.5 to +188 mm; trailing dropped samples
  are not a gap, as no kept sample lies beyond them).

  *Why cut and not skip:* past a sample of another's surface the line is no longer the joint's
  outline (it may come back to the arm beyond the chest, or not), and skipping it would join two
  outlines that do not meet. *Why cut and not refuse the direction:* a sample of the chest 199 mm
  up the upper arm, outside every ramp the joint has, says nothing about the elbow. *Why a
  dropped sample does not cut the line:* a dropped sample is not another's surface (the march
  found no exit, or its axis point fell outside), so the line beyond it may still be the
  joint's; C1 and `δ` read the pairs beyond it as they read every pair of `L`, and what lies
  under the drop is not read, so the direction is refused by (a). (An earlier wording read C1, `H_k` and `δ` on the run of
  consecutive samples about the joint alone; the review `rev-cutx/2` found that one dropped sample
  then turned a refusal into a read: its finding 1, below.)

*What a dropped sample can hide: every gap is refused* (the lead's decision of 2026-12-11,
after the review `rev-cutis/4`, finding 3; it replaces the decision after review `rev-cutx/3`,
finding 3, that refused only some gaps and reported the rest as `gaps_passed`). Every pair of
consecutive kept samples on `L` is read, by C1, `H_k` and `δ`. **A dropped sample hides its own
two pairs** (those it would make with its neighbours), which nothing reads, so a C1 failure
carried by the hidden sample alone would not be seen. The review's example (`one_L.py`, output
`one_L.out`): the round limb of 40 mm at 90 degrees with `t = max(0.5 y, −30 mm)`, except `t` =
+30 mm at the one sample at `y` = −94.5 mm. Read whole, it is refused **`PastCap`** (`κ_k` =
4,800.000 mm, from that sample's two pairs). With that one sample dropped, its two neighbours
are clamped alike at `κ_j` (both shares 0); C5's test passed such a gap and the direction read
21.000 mm. **The rule:** any gap of `L` refuses the direction, `RunEnds { why: dropped }`, and
the joint falls back to J4's estimate with that refusal; drops with no kept sample beyond them
(trailing drops) are not a gap. **Its reason:** passing a gap was said to keep real bodies read,
and no read joint of the 42 bodies has a gap (0 of 42: body 18's elbows end in trailing drops,
*Recomputed* below), while the clauses that passed some gaps were held by no test (the review
`rev-cutis/4`, seeds 6, 7 and 14). **Its cost:** a lone dropped sample anywhere on `L`, far from
the crossing with both sides held, sends the joint to J4's estimate. No pin of the 42 moved
(run, 2c-1's fix round). `gaps_passed` went with it, from `Counts` and from the answer.

*What is kept of C5, and what is added: by construction.* Clause (a) refuses every gap, so it
refuses every gap C5's test refused at `κ_j`, and C1 skips the pair across a gap as the code
does. On a line with no sample of another's surface `L` is the whole line and its crossing is
the one C5 read, so **every case C5 refused at `κ_j` is still refused**, by (a). On a line with
one, C5 as built read the crossing and the gaps
past that sample, which the rule does not read: there the rule is not compared with C5. **What
the line adds is the refusal of another's surface in the window** (b). Judged once: the ramp
grows with the width (`|U − V| < κ` holds at every larger `κ`), and a pair's shares alike at
`κ_j` (both 0, or both 1) are alike at every smaller width, so a check at `κ_j` implies the same
check at each direction's own width (as built, beside the final one). The review's cases against
this wording (`C:/lv/lanes/cutx/3/one_stretch.py`, `python -I`, its output `one_stretch.out`;
the code's helpers transcribed by the review `rev-cutx/2`'s `rule2.py`, the rule the script's
own): case A (a limb of 4 mm at 90 degrees, a dropped sample at −10.5 mm, the far samples at
`t` = −5 mm, in the ramp) and case B (shares 0 and 1 across the same gap) are both refused
`RunEnds { why: dropped }` by (a), at `y` = −11.0 mm; the control (the far side at `t` = −50 mm,
shares alike, nothing in the ramp), which C5's test passed at 17.000 mm, is now refused too, at
`y` = −11.0 mm (test (xvi)). The round limb of 40 mm
(`t` = 0.5 `y`) with one sample dropped at −30.0, −40.0 or −39.5 mm is refused
`RunEnds { why: dropped }` by (a), at `y` = −30.5, −40.5 and −40.0 mm, and read whole it reads
21.000 mm, as built. The review's case of its finding 1 (the same limb, `t = clamp(0.5 y, −30 mm)`
with `t` = −8 and +8 mm at `y` = −95.0 and −94.5 mm, one sample dropped at −60 mm), which the
earlier wording, reading on the run, read at 21.000 mm: on `L` C1 fails at every width the script tried from `κ_C2` up past the cap (in
steps of 0.1 mm to the cap and 1 mm beyond; at 21 mm at the pair at `y` = −94.75 mm alone), so
its `κ_k`, the infimum of `H_k` above `κ_C2`, is 1,713.3 mm and the direction is
refused **`PastCap`**, the first check of J1's rule; the same line with nothing dropped is refused
alike (as built both are `C1AtCap`). What changes from as built: the line is cut at another's
surface, the gaps are judged once at `κ_j`, and the window is held inside `L`.

*Cost.* At most `|S|` labels a sample (4 at the knee), stopped at the first bone of `S` whose label
is not `Another`; each label reads the parts `caro::Flesh::meets` names and the bone's own, one
`part_field` each: at most 8 × 801 × 4 = 25,632 labels a joint, beside the reading's 1,544,328
evaluations of the whole field (a count, not a time; J9).

*Recomputed.* Samples certainly another's, over the 42 bodies: among the knees, elbows and wrists
**only body 18's four elbow directions**, two samples each at `y` = −200.0 and −199.5 mm (the
upper arm's end, on the chest), so each `L` is [−199.0, 200.0] mm, ending at another's surface
and at the line's end. Inside the window at the built 401.562 mm: 2 a direction; **at J1's 21.930
mm: none. So with J1 the jump no longer enters the window, and J2 changes no read width of the
42** (J1 and J2 together equal J1 to the micrometre, `δ` included). These figures are the probe's
under J2 as first written (everything on the run of consecutive samples about the joint, no test
across a gap). **For the wording above, on the whole line (item 2c-1, no labels), they are
run** (`m6-cutis`, `304ab05f`, test (vii) and the forty's and the median two's pins): no read
width of the 42 bodies moves, and **no read joint of the 42 has a gap** (`gaps_passed` 0, as
it was counted until every gap was refused: J2 (a); refusing every gap moved no pin). (Written here before it was run: `L` differs from the run only at body
18's elbow_l k0 and elbow_r k4, "a gap at −166.5 mm whose parent segments beyond lie more than
140 mm from the child's". Run, there is no gap there: in those two directions every sample from
`j` = −400 to −334, `y` = −200.0 to −167.0 mm, is dropped, and the first kept sample is at
`j` = −333, −166.5 mm; with no kept sample beyond them the drops are trailing drops, not a gap,
by (b)'s own definition, and `L`'s parent end there is −166.5 mm with `why` `samples_end`; the
line has 734 kept samples and no gap. On the child's side the wrists' fingertip lines end in
trailing drops, as the probe read them (b); every wrist of the 42 is read, so none of them is a
gap.) The run that settles it for the labels (the review
`rev-cutx/2`): `cutx_probe.rs` again with the crossing, C2, `H_k`, C1, `δ` and the gap test on `L`
at `κ_j`, printing per direction `(y_p, y_c)` on `L` and on the run, and the count of `L`'s
samples outside the run in the ramp at `κ_j`; it went to 2c-2's coder as part of test (x).
(With every gap refused, J2 (a), `L` differs from the run only where it has a gap, and such a
direction is refused: test (x) counts `RunEnds { why: dropped }` over the grid in its place, and
no count of samples past a gap is built.) At the
neck to the head (not read by the build): samples another's in 296 of its 336 directions, from
`y` = −200 mm up to as little as −117 mm below the joint (the line descends into the trunk), all
inside the ramp at J1's width. The probe (`probe_detail.txt`) refuses the neck on all 42 bodies:
**38 at the run's end in direction 0** (toward the side), **1 in direction 1**, and **3 past the
cap** (bodies 6, 18 and 24, with `δ` 70.0, 111.2 and 60.7 mm: steps inside the run, jumps onto
the head, which is a part of the joint's own set `S`, so no sample there is another's and the
line is not cut). Those counts were printed by **the probe's own order** (`cutx_probe.rs`,
`rule_joint`): the cap; then for each direction in turn, k = 0 to 7, C2 at the final width, C1
(a failing band of the set, then the code's own test), the gap test, and the ramp at the run's
ends; it is J1's order with C2's unreachable check in it, read on the run, not on `L`. **The line
does not catch a jump within the joint's own set**; there the chord margin carries it, and the
cap refuses. That is the lead's decision to leave the neck unread (option (a), below), now given
by the reading's own rule.

J3 to J7. **The five places the text was silent, which the coder chose** (the review judged each);
each is now the rule.

J3. *The estimate's radius* for the trunk's joints, the neck's and the ankle's: `r` is **the
greatest of the half sizes** (the half breadth, the half depth in front, the half depth behind) of
the parent bone's station nearest the joint (its last), and the width is `ρ(θ) r`. A right
joint's estimate reads its left twin's station (`junctura.rs:693`: a right bone's twin is its
left), so the estimates are **mirror-symmetric by construction**, unlike the read widths, whose
symmetry J7 measures. Why the
greatest: a read joint's width is the greatest over eight directions, which on an oval section
its greater half size rules (section 3, "What the model leaves out": the formulas use the half
size in the bend's direction, the rule the greater); C2 is monotone in `κ` (PROVED: `w > 0` on
`[y_p, 0]` exactly when `κ > max(V − U)` there), so a larger estimate never breaks the one
condition proved necessary, while a smaller one may; and a trunk's 30-degree design bend has no
one direction (forward, sideways, a twist). Its price is volume (section 3 (B)), which item 4
measures. As built (mm): the man's lumbar 14.200, thorax 12.591, neck root 6.258, neck to head
5.396, ankle 7.067; the woman's 13.045, 11.716, 5.345, 4.475, 6.336. **Correction:** proof (2)
below read "about 5 to 11 mm" for these, the text's rough input and not a rule; with the widths as
built `C` is 2,270.6 a metre on the median man and 2,518.8 on the woman (build item 2's print),
against the "about 2,400" written there, and its conclusion holds (a larger `κ` only lowers `C`).

J4. *A read joint that fails its reading* falls back to an estimate named with the reading's
refusal (`NotRead`), never a read width: **the greater of `ρ(θ) r` (J3's `r`) and the greatest
of the eight directions' `κ_C2,k`**, used **only when all eight directions passed their early
refusals** (`NoCrossing`, `C2PastCap`: J1's rule), so that all eight `κ_C2,k` were read and each
is at most the cap. They are read before any `C1AtFinal`, `RunEnds` or `PastCap` refusal (each
is a check at `κ_j`, after every direction's crossing and C2), so after those refusals the
fallback meets C2 in every direction, which `ρ(θ) r` alone need not (review 8: the first widths
`ρ(θ) r` missed C2 at 90 degrees at three of the four knees and elbows of the median two; J3: a
larger width never breaks C2). Otherwise, **a joint with any direction refused `NoCrossing` or
`C2PastCap`** (the reading stops at the first, as built; a `κ_C2,k` past the cap would make the
fallback a width past the cap, body 18's old defect by another road), the fallback is the
station estimate **`ρ(θ) r` alone, reported as a possible C2 miss**, which item 4 reports. Item 4 treats every fallback as it treats the other estimates: measured,
not predicted. No read joint of the 42 bodies is refused under J1 and J2, so no pin moves.

J5. *Over which samples `δ` is taken:* the pairs of consecutive samples of `L` (none across a
gap) of which either
lies in `[y_p, y_c]` or in the ramp at the greatest of the eight (before the chord margin), the
greatest over the eight directions. Why there: the margin covers the values between samples
where the width is decided (C2's window and the ramp); a step elsewhere on the line moves nothing
the reading reads. At the final width in its place `δ` moves by at most 0.0006 mm, the chord
margin by at most 2 µm (the review), and no fixed point is needed. Over the whole line it would be
4.2 mm at the median man's wrist (a chord margin of about 11 mm), from the fingertip's grazing
steps, which have nothing to do with the joint.

J6. *Gaps judged twice, and C1 skipping pairs across a gap:* subsumed by J2: a gap is judged
once, at `κ_j`, by J2's clause (a), which refuses every gap of `L` wherever it lies (C5's test as
built, which refused some gaps and passed others, is deleted: J2, "What a dropped sample can
hide"), and C1,
`H_k` and `δ` are read on `L` with every pair across a gap skipped, as the code does for C1 and
`δ` (the crossing joins the kept samples across a gap, and C2 reads samples: J2).

J7. *Both sides read:* each side is read on its own lines, not mirrored; on all 42 bodies the two
sides are identical to the micrometre (the review, and this probe). Mirror symmetry is therefore
measured here, not given by construction: item 3's mirror test pins the widths left against right
before it compares weights.

J8. **C9's spread, corrected.** The eight directions' widths (each direction's `κ_k`, before the
chord margin) differ, greatest less least, by: the median man's knee 0.243 mm, elbow 0.000, wrist
3.306; the median woman's knee 1.826 (28.472 to 30.298), elbow 0.000, wrist 2.909; over the forty
the knee 0.290 to 3.318, the elbow 0.000 (by J1; as built body 18's reached 96.511), the wrist
2.543 to 3.634. The neck to the head (not read): 93.616 and 48.362 on the median two, 25.722 to
296.300 over the forty: the "31 to 125 mm" of step 4 is this spread across directions. So **at
the knee the eight differ by up to 3.3 mm, not 0.5**; the elbows read alike in all eight (their
end sections are round); the wrist's spread is its section's oval.

J9. **The reading's cost, and where it runs.** At most 8 × 801 × (1 + 200 + 40) = 1,544,328
evaluations of the whole field a joint read (each sample's axis-point test, then at most 200
march steps and 40 bisections; corrected 2026-12-11 from 8 × 801 × (200 + 40) = 1,537,920, which
left out the axis-point test that `Line::samples` makes and counts), six read joints:
**9,265,968 a person** (a bound; the march stops at the first exit), and 8 × 801 = 6,408 readings
of the parts' undivided values a joint (one a kept sample; 38,448 a person), both counted
(`JointWidth::evals`); plus J2's labels (at most 153,792) and J1's arithmetic, which reads no
field: for a direction's `H_k` at most 800 pairs × 9 sub-intervals = 7,200 tests of one pair and
a sort of at most 800 × 15 = 12,000 intervals (6 roots and 9 failing sub-intervals a pair), and
for the checks at `κ_j` at most 800 tests of one pair a direction (the module doc of
`homo::junctura` states the same bounds). It is
a pure function of the person, independent of the mesher's grid. **The proof is the code**: the
flesh is made by `body_plan` (`recipe/caro.rs:218-347`), which reads no resolution. The probe is
a spot check of it, not more: `part_values_undivided` and `whole` bit for bit alike on the
knee's and the elbow's direction-0 lines at resolutions 128, 48 and the person's own (the median
man's own is 128, so he was compared at two), 0 of 3,204 comparisons on each median body. So it runs **once a
person a build**, off the engine thread as the build runs, outside the grid search (its result
does not depend on the grid), and **item 3's charge (T6) must include it**: a fixed charge a
rigged person (`rig.homo` only), added to the list of charges after a person's mesh and to the
search's reserve beside the per-vertex binding. T6's charges are work units; the bound above is
in whole-field evaluations and labels, and **their conversion to work units is owed before item
3 is briefed** ("What item 3 needs before it starts", (b)).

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
   the neck's and the ankle's, about 5 to 11 mm; as built 5.4 to 14.2, J3) give `Σ_A 2/κ_b + 6/K`
   of about 2,400 a metre (as built 2,270.6, J3), so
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
   **After reduction: PROVED, with a bound that grows as `D` falls** (the engine's own; review
   11, which checked the build's test bound against it). With `n = (ω − τ)⁺`, `D = Σ n` (`D = 1`,
   `n = ω` where nothing is reduced), between two points neither at `0/0`:
   `n/D − n′/D′ = Δn/D + n′(D′ − D)/(DD′)` and `‖n′‖₁ = D′`, so
   `‖Δω′‖₁ ≤ (‖Δn‖₁ + |ΔD|)/D ≤ 2‖Δn‖₁/D`, for either end's `D`; at most four `n` are positive at
   each end, so `‖Δn‖₁ ≤ ‖Δω‖₁ + 8|Δτ|`; the fifth greatest is 1-Lipschitz in the sup norm and
   both ends sum to one, so `|Δτ| ≤ ‖Δω‖_∞ ≤ ‖Δω‖₁/2`. Hence
   **`‖Δω′‖₁ ≤ 10 ‖Δω‖₁ / min(D, D′) ≤ 10 C ‖ΔQ‖_∞ / min(D, D′)`**; unbounded as `D → 0` (T9's
   point). `cutis`'s tests hold the reduced weights against the proof's first step
   `(‖Δn‖₁ + |ΔD|)/max(D, D′)`, the tightest of the chain, which implies the others.
3. **Culls and the join's edge: PROVED harmless.** A value `k` or more above a node's least has
   share 0 and leaves the others unchanged (7.9 (6)), and reaches it continuously (the
   projection is continuous); no part is culled (all are read). Two parts on one rig bone
   (`chest` and both clavicles; `foot` and `sole`) are joined by their least, which is continuous
   and 1-Lipschitz; at their tie the weights have a kink, not a step.
4. **A bone's own surface gets exactly that bone: PROVED under a condition, false in general,
   by design.** *Exactly:* `ω_B = 1` if and only if at every node `a` on the path from the root
   to `B` the option toward `B` is the least and every other option (own, the subtree toward
   `B` among its siblings) reads at least `κ_a` (own against children) or `K` (between siblings)
   above it, and at `B` its children's join `V_B = J_K(S_c)` reads at least `κ_B` above `U_B`
   (7.9 (6) at each node, and the shares' sum for the converse). `V_B` is the least `S_c` only
   where the next reads `K` or more above it; otherwise it lies below the least by up to
   `K(m_B − 1)/(2m_B)` (`m_B` the count of `B`'s children; two children tied: `K/4`; three:
   `K/3`). So a point of `B`'s surface gets 255 on `B` when every other part reads at least `g_B`
   above `U_B`, `g_B` the greatest of: `κ_a` at each node `a` with an own part on the path from
   the root to `B` (not `B`); `K` where a node on that path has two or more children; and, where
   `B` has an own part and children, `κ_B + K(m_B − 1)/(2m_B)`. For a chain `g_B` is the greatest
   `κ` on the path and at `B`; a smaller uniform gap does not give 255. *Worked (review 11, held
   by `cutis`'s test of a fork's closed form):* root → `a` → {`b`, `c`}, `κ_a` = 23.4375 mm,
   `K` = 15.625 mm, `Q` = (0, `κ_a` + 0.1 mm, `κ_a` + 0.1 mm) gives `ω_a = 1/2 + (g − K/4)/(2κ_a)`
   = 0.919 (units 234, 11, 10); `ω_a = 1` is reached at exactly `g = κ_a + K/4` (27.344 mm), and
   with three tied children at exactly `κ_a + K/3`. Above `B` the dip never enters (`V_a` is the
   value toward `B` when the other children read `K` or more above it). (Before review 11 this
   clause read "every child subtree reads at least `κ_B` above `U_B`", which is false at a fork.)
   *From `cujus`:* a point `Own` for a part of `B` (every part not on `B` reading at least `K`
   above the least of `B`'s parts, with the margin) has `ω_B = 1` **whenever every `κ` on the
   path is at most `K` and, where `B` has `m_B ≥ 2` children, `κ_B + K(m_B − 1)/(2m_B) ≤ K`**
   (for `m_B = 1`, `κ_B ≤ K`). (`cujus` reads `F`,
   the rule `Q`: on `B`'s own surface `Q_B = F_B = 0` and every other part's `Q ≥ F` outside its
   flesh, so the statement carries to `Q` there. At a vertex off that surface by `e`, `Q_B` may
   exceed `F_B` by up to `(L_B − 1) e`, which `cujus`'s margin `2(δ + σ)` is not shown to cover:
   **NOT PROVED** off the surface; build item 1 holds it on hand-made bodies, T10.)
   *The honest gate (C11), which is not the rule's own condition:* inside a part's flesh `ψ < 0`
   gives `Q ≤ F`; outside `Q − F = ψ (1 − 1/L) ≥ 0`. So **at a vertex where `cujus` says `Own(B)`
   (with its margin `2(δ + σ)`), every `κ` on the path is at most `K` and, where `B` has
   `m_B ≥ 2` children, `κ_B + K(m_B − 1)/(2m_B) ≤ K` (`κ_B ≤ K` for one child), and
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
  `cujus` `Own(B)` with its margin, every `κ` on the path at most `K` and, where `B` has
  `m_B ≥ 2` children, `κ_B + K(m_B − 1)/(2m_B) ≤ K` (`κ_B ≤ K` for one child), and
  `Q_i − F_i ≤ 2(δ + σ)` for the part `i` of `B` that reads least by `F`, gives 255 on `B`; the
  count of `Own` vertices the gate excludes is reported; and points exactly on `B`'s own surface
  (bisected on `F_B`), where `Q_B = F_B = 0` and the gate holds by construction, are added; (b) a
  small hand-made body (two capsules straight on, and a three-bone chain, built with
  `Flesh::jointed`, widths given) where the answer is known in closed form: points on one bone's
  surface at least `g_B` (section 2 (4)) above `U_B` (by `Q`) from every other give that bone
  255, and points at known
  places in the ramp give `w` within `1e-6` of its closed form. The share of vertices with 255 on
  each bone is written in the build's answer. **On a person the gate (a) holds nowhere**, so there
  "exactly own" is a reported share and the gate is tested on hand-made bodies only: `K` =
  `Homo::smooth` = 0.02 m, and the hips' width is at least 31.328 mm over the forty and the hips
  are on every bone's path, so every `Own` vertex fails `κ ≤ K` (item 2b).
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
   (the knee's width falls below the probe's). **It also carries what item 1 left (review 11,
   A5):** the tests on bodies made with `Flesh::jointed` (two round bones, `w` = 1/2, on the
   plane; T10's hand-made bodies) and C11's gate (section 2 (4), as corrected), which item 1
   holds only on plain values. (**Split off as item 2b**, below: item 2 as built did not do it.)

   **As built and reviewed (written 2026-12-10 after review `rev-cutis/2`; reviewed,
   `rev-cutx/1`: fix first; fixed by a finisher; second review (`C:/lv/lanes/rev-cutx/2/REPORT.md`):
   build 2b from it; 2c after eleven fixes; those fixes made by a finisher on the lead's decision
   that there is one stretch `L`; third review (`C:/lv/lanes/rev-cutx/3/REPORT.md`): fix first,
   ten fixes; made by a finisher on the lead's decisions (the guarantee is for the kept samples,
   `gaps_passed` reported; `C2PastCap` stays; 2c split into 2c-1 and 2c-2); the fixes read by the
   lead from the diff, not re-reviewed).** Built as `homo::junctura` (`crates/specula-model/src/homo/junctura.rs` and `junctura/tests.rs`;
   `1577e864` on `m6-cutis`), 16 tests, and reviewed: the median two's knee, elbow and wrist
   widths equal an independent probe's to the micrometre (as built, with the chord margin: the man
   31.307, 23.382, 9.029 mm; the woman 31.984, 19.874, 8.080); the map, the estimates, the forty's
   pins and the influence count (at most four weights on any vertex of level 0) are held by its
   tests. The review's verdict was "fix first", with a fix round of marks and no change of rule:
   (1) a read width whose `δ` is far above `Δ`, or past the cap, flagged in `Status::Read` and
   in the answer, and kept out of `tree()` (body 18's 401.562 mm); (2) body 18's explanation
   corrected in the tests and the report (C1 not monotone, the width dependent on the cap: J1);
   (3) unit tests on hand-made sample lists that hold C5 to C8 (a gap in the window and in the
   ramp, C1 failing at the final width, the tie rule, the march's cap: four lines no test held);
   (4) the `JUMP` doc and the wrists' count corrected (a 5 mm threshold on a continuum); (5) a
   missing girth refused by name (`NoDimension`), not read as 0. Item 2c-1 replaces (1), (4) and
   the gap and final-C1 parts of (3) by the rule.
2b. **`Flesh::jointed`'s tests and C11's gate** (what item 1 left and item 2 did not do; one coder;
   `crates/specula-model/src/cutis.rs`'s tests, beside item 1's on plain values). Bodies made
   with `Flesh::jointed`, widths given (not read), the projection caro's:
   - *Two equal round bones straight on* (radius `r`, level caps, one group, the straight joint
     of section 3): on the joint plane the child's share is 1/2 within `1e-6`; at points of the
     surface at known `y` in the ramp it is section 3's closed form
     `1/2 + sign(y)(√(y² + r²) − r)/(2κ)` within `1e-6` (`Q` is the distance there, T3 (3)).
     Seeded fault: the shares read on `F` in place of `Q` on the same pair with the child's
     bone given a taper (a divisor above 1), against the closed form taken on `Q` (fails by the
     divisor).
   - *T10's bodies* (two capsules straight on; a three-bone chain): points on one bone's
     surface (bisected on `F_B`) at least `g_B` (section 2 (4)) above `U_B` by `Q` from every
     other give that bone 255. Seeded fault: `g_B` taken as the least `κ` on the path in place of
     the greatest (fails on the chain, whose widths are unequal).
   - *C11's gate*, at every vertex of those bodies' meshes where `cujus` says `Own(B)` with its
     margin, every `κ` on the path at most `K` (and the fork's term), and `Q_i − F_i ≤ 2(δ + σ)`:
     255 on `B`; the count of `Own` vertices the gate excludes, reported; points bisected onto
     `B`'s own surface added. Seeded fault: the gate without its condition on `Q_i − F_i`, which
     **must fail** on a hand-made body built for it (the review `rev-cutx/1`, finding 8): a
     tapered `B` (`L_B` above 1), vertices off `B`'s surface with `Q_B − F_B` more than
     `2(δ + σ)`, and a competitor at `F_B + K` plus a margin; without the condition such a vertex
     is gated and does not give 255 on `B`, and the test fails. The body is part of the test.
   **On a person the gate holds nowhere** (a finding of this text, by reading): the hips' width is
   the greatest of the lumbar's and the two hips' (41.212 mm on the median man, 40.619 on the
   woman, at least 31.328 over the forty), above `K` = 20 mm, and the hips are on every bone's
   path; so on a person C11's test counts every `Own` vertex as excluded, and "exactly own" is
   held on the hand-made bodies only. Item 4 reports the person's share of 255 per bone, ungated.
2c. **The change of rule, in two build items, each one coder's, 2c-2 after 2c-1** (the review
   `rev-cutx/3`, finding 10: one item was too large for one coder). **Their base is `ac021bc0`
   on `m6-cutis`** (item 2's fix round, `1c868127`, and one commit after it that names a pinned
   flag's type, `type Flag`, tests.rs:96; its newest commit when this was written), not
   `1577e864`: the fix round's flags, its suspect marks and the tests that hold them are what
   2c-1 replaces. Every pin and line named below is read from `ac021bc0`'s `junctura.rs` (935
   lines) and `junctura/tests.rs` (805 lines, 25 tests); if `m6-cutis` has moved when 2c-1
   starts, its coder reads them again there and says so.

   **Status of 2c-1: built, reviewed (`C:/lv/lanes/rev-cutis/4/REPORT.md`: merge after fixes),
   fixed; the fix round not re-reviewed.** Owed, not in the fix round: the cost cut the review
   names (stop a sample's bisection once the `f32` points of its two ends coincide, about 37%
   fewer whole-field readings, deterministic; it moves `a` by less than 0.1 µm, so every pin
   must be run again).

   **2c-1. J1 on the whole line, no labels** (one coder; `homo/junctura.rs`, `junctura/tests.rs`
   and `crates/specula-model/examples/work_calibration.rs`; no other file). `L` is here the
   whole line, from `y = 0` outward to the line's end at ±0.2 m or to where the samples stop,
   dropped samples included as gaps: no sample is another's until 2c-2 gives the labels, so
   `why` is `dropped`, `line_end` or `samples_end`, never `another`.
   - **First: the prints go.** `junctura/tests.rs` prints (14 `println!` at `1577e864`, 25 at
     `ac021bc0`) and has no allowance in `print_guard` (`crates/specula/tests/print_guard.rs`,
     `engine_sources_gain_no_prints`), so the workspace's `print_guard` test fails on item 2's
     code as it stands: 2c-1 removes every print, and a figure a test wants seen goes in the
     message of an assertion. `print_widths` (used only to print) goes with them.
   - *What goes, from `ac021bc0`* (with the suspect marks and the `JUMP` instrument). From
     `junctura.rs`, with the bisection: `Suspect`, `Suspected`, `suspects`, `least_c1`,
     `c1_width`, `LEAST_STEP`, `LEAST_WIDTHS` (:271, used only by `least_c1`; being `pub` it would
     stay with no warning) and `LEAST_SLACK`; and with `Suspected`, `Direction::least` (:222),
     `Status::Estimate`'s `suspect` field (:349), `JointWidth::suspect()` (:373) and the answer's
     suspect branch (:441-449). **`BISECTIONS` stays:** the march's 40 bisections use it (:587).
     Nothing outside `junctura.rs` and its tests reads any of them (the review `rev-cutx/3`,
     `git grep` at `ac021bc0` over crates, tools and games). From `junctura/tests.rs`: the helpers
     `flagged`, `type Flag` (:96, used only by `flagged` and `BODY_18_FLAGS`; left behind it is an
     unused private alias, which fails clippy with `-D warnings`), `assert_named` (it reads
     `Status::Estimate { suspect: Some(..) }`), `forty_flagged`, `jumps`, `print_jumps`, `JUMP`,
     `FORTY_JUMPS` and `BODY_18_FLAGS`; the tests
     `the_wrists_longest_steps_have_no_break_at_the_jump_threshold` (it reads `JUMP`; the wrists'
     longest steps stay pinned as values in `FORTY_WRIST_STEP` and `MEDIAN_WRIST_STEP`, read by
     `wrist_step`), `body_18s_elbows_are_marked_suspect_and_take_the_estimate` (replaced by
     (vii)), `a_width_that_is_not_the_least_or_past_the_cap_is_marked` (replaced by (ii) and
     (iv)), `c1_failing_at_the_final_width_makes_the_joint_not_read` (rewritten as (iii)),
     `a_gap_inside_the_crossing_makes_the_direction_not_read` and
     `a_gap_in_the_ramp_at_the_final_width_makes_the_joint_not_read` (rewritten to the refusal
     `RunEnds { why: dropped }` of J2 (a)). **Rewritten without them:** `median_pins` (it
     prints, calls `flagged`, `assert_named` and `print_jumps`, and asserts `jumps`, at
     tests.rs:178-210) and `forty_from` (it calls `flagged`, `forty_flagged` and
     `assert_named`, compares `jumps` with `FORTY_JUMPS`, and asserts `δ` above `JUMP` only on
     body 18's elbows at tests.rs:500), each keeping its pins of widths, estimates, influences
     and the wrists' longest step, and asserting every read joint read (none of the 42 bodies
     is refused under J1: J4) and every estimate named with its reason.
     The other tests stay as they are, their prints removed.
   - *The reading:* each direction's `H_k` exact up to the rounding of each root (J1's pieces
     and quadratics, each sub-interval's sign read by the code's test, the degenerate cases as
     J1 names them), `κ_k` the infimum at or above `κ_C2,k`; the bisection and its cap test
     removed; everything read on `L` as J2 states it (pairs across a gap skipped by C1, `H_k`
     and `δ`; the crossing as built, joining the kept samples across a gap; C2 on samples).
     **The order, as J1's rule states it:** while the directions are read, k = 0 to 7, the
     early refusals `NoCrossing { k }` (no crossing on `L`, or fewer than two samples on it) and
     `C2PastCap { k, needs }` (as built, junctura.rs:715), the reading stopping at the first;
     then at `κ_j`: the cap (`PastCap`); then for each direction, k = 0 to 7: C1 (in no failing
     band, and by the code's test on every pair of `L`), J2's (a), J2's (b); the refusal named
     by the first that fails. New refusals `PastCap`,
     `C1AtFinal { k, band: Option<(f64, f64)> }` (`None` when only the code's own test fails),
     `RunEnds { k, y, why }` with `why` one of `another`, `dropped`, `line_end`, `samples_end`
     (`another` is declared here and first given by 2c-2), replacing `C1AtCap`, `Gap`,
     `GapAtFinal`; `NoCrossing` and `C2PastCap` as built; C2 at `κ_j` an unreachable named
     refusal (`C2AtFinal`), never a panic (the reading runs in a build from a recipe).
     `why` is what lies beyond `L`'s last kept sample, dropped samples skipped (J2 (b)).
     `Status::Read` carries per direction `L`'s ends with why, the clearance at `κ_j`, and
     `H_k` above `κ_C2,k`: in the answer **at most its first 4 intervals a direction and a count
     of the rest** (rule 15: the answer's ceiling; `H_k` can hold up to 4,800 intervals). **As
     fixed (2026-12-11, the review `rev-cutis/4`, finding 10): `H_k` is written on `[0, cap]`
     only.** An interval's end at or past the cap is written `null`, as the open end always was;
     an interval that starts at or past the cap is not written and is counted in `holds_more`
     (which counts every interval not written); the clearance up to a band at or past the cap
     is `null`. Nothing is lost by the cut: a width past the cap is refused `PastCap` anyway, so
     no interval past it can be a joint's width. Before it an end could be any finite width (the
     4,800.000 mm of J2's example, or far more), written in full, and the answer's bytes had no
     bound. The ceiling is the constant **`ANSWER_CEILING` = 16,384 bytes**, held by
     `the_answer_keeps_under_its_ceiling` on two hand-made persons: the worst case below the cap
     (six read joints, eight directions, four intervals each of five-character ends, every other
     length at its longest; C2's margins, which the cut does not reach, at 9,999.9 mm) and one
     whose ends reach 1e300 m (seed: the cut removed, and the second passes the ceiling).
     The `JUMP` instrument and its counts go (review `rev-cutis/2`, finding 4); each line's longest
     step stays as a value. A refused read joint falls back as J4 states.
   - *The joint's counts, begun:* `JointWidth::counts: Option<Counts>` (`None` where the reading
     stopped before `κ_j`: `NoCrossing`, `C2PastCap`), public. **As fixed (2026-12-11, the
     lead's decision on the review `rev-cutis/4`): `Counts` has no field in 2c-1** and the
     answer writes no `counts` while it has none. Its one field as first built, `gaps_passed`
     (the gaps of `L` that passed C5's test at `κ_j`), went when every gap of `L` was refused
     (J2, "What a dropped sample can hide"): it would be 0 on every joint. Its readers in 2c-2's
     text (its test (vii) continued and its grid test (x)) read the refusal
     `RunEnds { why: dropped }` instead (brought in line 2026-12-11). 2c-2 adds the fields.
   - *The counts of the field readings,* for the calibration row (xii): the reading counts its
     evaluations of the whole field (`Flesh::whole`, the march) and of `part_values_undivided`
     (one a kept sample), per joint, as `nervus::cujus`'s `Rule::evals` counts its own; a count,
     public, never asserted against a time.
   - *Tests, each with its seeded fault seen to fail:*
     (i) the exact set against the code's test on a 1 mm grid from 1 to 400 mm, every direction of
     the median two's six read joints and body 18's elbows: 0 disagreements (seed: the `2k w̄²`
     term dropped from the polynomial: disagreements);
     (ii) a hand-made sample list where C1 holds on two intervals above `κ_C2`: the width is the
     lower interval's start, the same with the cap at 0.4 and at 0.8 m (seed: the bisection
     restored: the width moves with the cap);
     (iii) a hand-made list where `κ_j` falls in a failing band of one direction: `C1AtFinal`
     naming that band (seed: the next width at which all hold taken: the test fails);
     (iv) a list whose `κ_j` passes the cap: `PastCap` (seed: accepted);
     (vii) body 18: both elbows read **21.930 mm** (greatest 20.636, chord margin 1.294), C1
     holding there in every direction, and **no gap on either elbow** (`gaps_passed` 0 as it
     was counted; corrected 2026-12-11 from "1 on each", which was reasoned and not run; with
     every gap refused, a gap would refuse the elbow: in elbow_l's k0 and elbow_r's
     k4 every sample from `j` = −400 to −334 is dropped and the first kept sample is at
     −166.5 mm, so the drops are trailing, not a gap, and `L`'s parent end there is −166.5 mm,
     `samples_end`; no line of either elbow has a gap: J2, *Recomputed*) (seed: the bisection:
     401.562);
     (ix) J4: a read joint whose reading refuses at `κ_j` is an estimate named with its refusal,
     the greater of `ρ(θ) r` and the greatest `κ_C2,k`, on a hand-made list where the second is
     the greater; one refused `NoCrossing` and one refused `C2PastCap` (a direction whose
     `κ_C2,k` passes the cap) are `ρ(θ) r` alone, reported as a possible C2 miss (seed: `ρ(θ) r`
     alone in all three: the first fails);
     (xii) **the reading's cost, a row of `crates/specula-model/examples/work_calibration.rs`**
     (the review `rev-cutx/3`, finding 1: an ignored test whose figures sit in a holding
     assertion's message shows nothing on a passing run). The example times each tier's worst
     cases and prints a line a case, most through its `report(name, t0, work, outcome)`: the
     case's name, its wall time in ms, the work units charged, their ratio (wall ns a unit), and
     an outcome; its prints are outside `print_guard`'s scope (it reads `crates/*/src` and
     `games/*/src`, print_guard.rs:155-158), and it carries the file's allowance of `Instant`
     (`clippy::disallowed_methods`, with its reason). 2c-1 adds **the junctura row**, two lines:
     *the build*, the median man (`Body::typical(Sex::Male)`) as a recipe of one `homo` part at
     his own grid, built by `specula_model::build` as `tests/homo_bodies.rs` builds a person, its
     time and its charged units (`extras.work`), so the build's ns a unit; and *the reading*,
     `homo::junctura::widths` alone on the same man (`Homo::new(&Body::typical(Sex::Male),
     &SHAPING)`, his `field()` made before the clock starts), its time, its field readings (the
     counts above) for the whole person and for one read joint (`knee_l`), and the work units
     they come to at the build's ns a unit, for the person and for that joint (the joint's time
     taken as the person's in proportion to its field readings). Nothing about time is asserted.
     Run as "What item 3 needs" (b) says. No seed (a measurement).
     **Measured** (2026-12-11, `m6-cutis` at `ed88ad24`, `cargo run --release -p specula-model
     --example work_calibration`; **not with nothing else building**: 9 `rustc` and 8 `cargo`
     processes of other lanes ran beside it, so both times are high by an unknown factor, and
     the ratio of the two is the steadier figure): the build, **1,198 ms, 1,337,319,299 units,
     0.90 ns a unit**; the reading alone, **10,687 ms**, field readings for the person
     **2,497,144 whole + 38,064 undivided** (against the bounds of 9,265,968 and 38,448: J9),
     for `knee_l` **476,334 + 6,408**; at the build's 0.90 ns a unit, **11,929,349,518 units
     for the person and 2,271,528,823 for `knee_l`**: **a time ratio, not work units, and not asserted** (the review `rev-cutis/4`, finding 12: the reading's "units" are its time over the build's ns a charged unit, taken under load; the build line's "ok" says only that the build returned `Ok`; `knee_l`'s share weighs an undivided reading as a whole-field one; the printed row says so). So the reading takes about nine times the
     median man's whole build at his grid, in time and so in units: a figure for item 3's
     charge (T6) and for the lead, not judged here;
     (xiii) **the order** (the review `rev-cutx/3`, finding 8), on hand-made lists of eight
     directions: C1 fails at `κ_j` in direction 1 and the gap test in direction 0: refused
     `RunEnds { k: 0, why: dropped }`; the same joint with both failures in direction 0:
     `C1AtFinal { k: 0 }` (seed: the checks taken by kind over all directions, C1 in every
     direction before any gap test: the first gives `C1AtFinal { k: 1 }` and fails; seed: the gap
     test before C1 in a direction: the second gives `RunEnds` and fails);
     (xiv) **`C1AtFinal { band: None }`**, the review `rev-cutx/2`'s double-root pair
     (`lead_term.py`: 90 degrees, `ā` 40 mm, `t′` 1, the pair at `j` = 60 and 61, `t̄` 9.950 mm,
     `κ*` = 20.000 mm): at a width where the computed set holds and the code's own test fails,
     the direction is refused `C1AtFinal { band: None }` (seed: C1 at `κ_j` judged by the computed
     set alone, the code's own test left out: the pair is read and the test fails). **As built
     (corrected 2026-12-11; the row said `κ_j = κ*(1 + 1e−9)`, which is not such a width there):**
     the computed discriminant rounds above 0, not to 0, so the computed set fails on a band of
     about `κ*(1 ± 3.7e−8)`, which holds `κ*(1 + 1e−9)`. The test scans the widths
     `κ*(1 + m·1e−9)`, `|m| ≤ 1000`, keeps those where the set holds and the code's own test fails
     (34 of them), takes the first above `κ*` (`m` = 44), and asserts `C1AtFinal { band: None }`
     there. The case rested on the rounding of one discriminant, and the branch of an exactly
     zero discriminant never ran in it. **As fixed (2026-12-11, the review `rev-cutis/4`,
     finding 8), the scan is gone and (xiv) is two direct cases:**
     `c1_failing_by_the_codes_test_alone_names_no_band` gives a direction no failing band
     (`fails` empty) and a pair the code's own test fails at its width (the two-interval line's
     pair at `j` = 9 and 10, `a` 50 mm, at 10 mm): `C1AtFinal { band: None }`; and
     `a_zero_discriminant_gives_the_double_root` holds `roots` on `s² − 2s + 1` (the double root
     1, kept) beside J1's other cases (seed: the exact-zero root dropped);
     (xv) **`line_end` against `samples_end`**: a hand-made list whose samples stop inside the
     ramp at `κ_j`, before ±0.2 m: `RunEnds { why: samples_end }` at the last kept sample; the
     same with trailing dropped samples after it: `samples_end` still (not a gap); a list kept to
     ±0.2 m whose end sample is in the ramp: `RunEnds { why: line_end }` (seed: `why` named
     `samples_end` for every end, or `line_end` for every end: one of the three fails). **As
     built:** the second case is the same input as the first (a line holds its kept samples
     only, so samples to +20 mm with those past +10 mm dropped are the list that stops at +10
     mm), so it holds that trailing drops leave no trace, and tests nothing the first does not;
     (xvi) **every gap refused** (as fixed, 2026-12-11, the lead's decision on the review
     `rev-cutis/4`; as first built it read 17.000 mm with `gaps_passed` 1): the review's control
     (`c5_vs_run.py`; a limb of 4 mm at 90 degrees, `t` = 4 `y` near the joint, one sample
     dropped at −10.5 mm, the far side at `t` = −50 mm, shares alike and nothing in the ramp):
     refused `RunEnds { why: dropped }` at −11.0 mm, and read 17.000 mm with the sample kept
     (`a_gap_with_shares_alike_and_nothing_in_the_ramp_is_refused`); beside it, a lone dropped
     sample far from the crossing with both sides held (the 2 mm limb, at ±17.5 mm) is refused,
     and trailing drops alone are not (`a_lone_dropped_sample_anywhere_on_the_line_is_refused`),
     and the ramp test's gap outside the ramp is refused too (seed: only a gap overlapping
     `(y_p, y_c)` refused: the far gaps pass and both tests fail).
     No test of 2c-1 needs a label: (i) and (vii) read persons on the whole line, the rest are
     hand-made lists with no sample of another's surface.
   - *Pins that move* (from `ac021bc0`): body 18's elbows in the forty's table (`FORTY[18]`,
     tests.rs:408), **16.757 → 21.930 mm** on both sides (from the estimate `ρ(90°) r` the fix
     round gave a suspect reading to the reading: the ramps grow 1.31-fold); body 18's own test,
     which asserted the suspect reading (401.562 mm, greatest 117.147, chord margin 284.415, `δ`
     110.657) and `BODY_18_FLAGS`, is replaced by (vii), not moved; body 18's influence row
     (`[8570, 0, 4, 0, -1, 0]`, tests.rs:408), measured again; the jump counts (`FORTY_JUMPS`),
     which go, and with them `forty_from`'s assertion that ties `δ` above `JUMP` to body 18's
     elbows (tests.rs:500).
   - *Pins that must not move:* every other read width of the median two and the forty (the probe:
     equal to the micrometre under J1, `δ` included; among them body 18's knees 35.467 and
     wrists 7.951), every estimate, every other influence row, the map. `gaps_passed` is 0 on
     every other read joint of the 42 by the probe's reading (no other gap with a kept sample
     beyond it: J2, *Recomputed*); the coder pins what it reads and reports a difference. (As
     built, `304ab05f`: 0 on every read joint of the 42, body 18's elbows included, (vii). As
     fixed, every gap refused: every read joint of the 42 still read, no pin moved.)
   - Cost: J1's arithmetic (J9); no change to the evaluations of the field.
   - *As built* (`m6-cutis`, `304ab05f`; written 2026-12-11 from the code): **what the code
     has beyond this row.** `PastCap` carries the width it refused, **`PastCap { width }`**
     (`κ_j` in metres; the message gives it and the cap in mm). **`NotRead::code()`** names
     each refusal as the answer writes it (`no_crossing`, `c2_past_cap`, `past_cap`,
     `c2_at_final`, `c1_at_final`, `run_ends`: the estimate's `refused` field), and
     `NotRead::early()` says whether the reading stopped before `κ_j` (J4's choice of
     fallback). The answer's ceiling on `H_k` is the constant **`HOLDS_IN_ANSWER = 4`**
     (`holds_mm`, then `holds_more`, the count of the rest). **`Why::Another` is declared and
     never given** in 2c-1 (no sample is labelled; 2c-2 gives it), and its name `another` is
     in `Why::name`. Test (xv)'s case of trailing dropped samples is the same input as its
     case of samples that stop (above). Test (vii)'s gaps are 0, not 1, and test
     (xiv)'s width was `κ*(1 + 44e−9)`, not `κ*(1 + 1e−9)` (each corrected in its place; (xiv) is
     now two direct cases).

   **2c-2. J2's labels** (one coder, after 2c-1 has landed; `homo/junctura.rs` and
   `junctura/tests.rs`, `tests/homo_bodies.rs` for the grid test (x), and the junctura row of
   `examples/work_calibration.rs` for the labels' count; no other file).
   - *The labels:* `L` cut at the first sample of another's surface on each side (J2), with
     labels from `nervus::cujus` (the labels a function the reading is given per sample, so the
     unit tests give them by hand). A sample's labels are read with the `Rule` of each bone of
     `S` **in the order of the bones' indices** (`Flesh::part_bone`), stopped at the first whose
     label is not `Another` (J2's cost); whether a sample is the joint's does not depend on that
     order, only which label is kept. `why: another` is now given. The labels' count joins the
     junctura row (xii). A bone of `S` with no rule (`cujus` gives one only to a bone with flesh
     of its own; `caro` accepts a swell on a bone with no sections) refuses the widths by name,
     `Refused::NoRule { joint, bone }`, never skipped (item 2c-2's fix round; no person has such
     a bone).
   - *The rest of `Counts`* (per joint, as its definition: each field summed over the joint's
     eight directions, at most 8 × 801, `u16`; in the joint's answer as `counts`, three counts
     and a flag, within the answer's ceiling): **`c1_split_directions`**, the directions of the
     joint in which C1 holds on more than one interval of widths at or above `κ_C2,k`
     (`H_k ∩ [κ_C2,k, ∞)` has more than one interval), read **on `L`**, as J2 reads everything:
     0 of the 42 bodies' read joints, as J1's *Recomputed* says in its parenthesis (on the whole
     line it is 4 of 2,352 joint-directions, body 18's elbows). On `L` it is not 0 everywhere: the
     review `rev-cutis/5`'s probe read, at the grid's heavy-short female corner (the shortest
     stature, the greatest weight), 1 split direction at each elbow with no trait, with thighs +3
     and with hips +3, and 3 at each elbow with chest +3, every one of those joints still read
     (the review's probe, not held by a test, but for the elbows of the corner with thighs +3,
     which the test `the_thick_thigh_corner_reads_joined_outside_s_at_its_knees` holds: 1 each);
     `another_in_window`, the samples of another's surface on the whole line inside `[y_p, y_c]`
     or the ramp at `κ_j`; **`joined_least_outside_in_window`**, the samples inside the same
     window whose kept label (the first in `S`'s order that is not `Another`) is `Joined` and
     names as its `part` a part of no bone of `S`. A cujus `Label` names one part, the part read
     least outside that bone's own (cujus.rs:24-29, :145-146), so this is **a lower bound** of
     the samples joined with a part outside `S`: a sample joined with such a part where a part
     of `S` reads less is not counted; `fallback_by_c2: bool`, the joint fell back (J4) and the
     greatest `κ_C2,k` was the greater. (**`past_gap_in_ramp` is not built** (the lead's
     decision of 2026-12-11): it was to count the samples of `L` past a gap in the ramp at
     `κ_j`, but with every gap of `L` refused (J2 (a)) no sample past a gap is ever read; what
     it was for, J2's *Recomputed*, holds by construction (a read joint has no gap in any
     direction), and the grid test (x) counts `RunEnds { why: dropped }`, a lower bound of the
     joints with a gap (below). `gaps_passed`, which this list once ended with, went in 2c-1's
     fix round.)
   - *Tests, each with its seeded fault seen to fail:*
     (v) a list with a sample of another's surface inside the ramp: `RunEnds { why: another }`;
     the same sample outside the ramp: read, with the width of the list without the samples
     beyond it; the review `rev-cutx/3`'s list with dropped samples at −42.0 to −44.5 mm and
     another's at −45.0 mm: `RunEnds { why: another }` at `y` = −41.5 mm (seed: the sample
     skipped and the line read on past it: the width moves);
     (vi) the review's case (`crossing_on_run.py`): a round limb of radius 40 mm, straight, at
     90 degrees, whose whole line crosses at `(y_p, y_c)` = (−40, 40) mm, with one sample
     dropped inside that interval (at −30 mm): the crossing is found on `L`, joining the kept
     samples across the gap, at (−40, 40) mm, and the direction is refused
     `RunEnds { why: dropped }` by J2 (a), the gap inside `[y_p, y_c]`; the same with the far
     sample beside an outside gap in the ramp, and with the shares 0 and 1 across it (the
     review's `c5_vs_run.py`, cases A and B): refused by (a); the same gap with the shares alike
     and nothing in the ramp: refused `RunEnds { why: dropped }` by (a) (as 2c-1's test (xvi)
     already holds; until 2026-12-11 this case read 17.000 mm on `L`) (seed: the crossing read on the run of
     consecutive samples, as J2 was first written: the round limb then gives no crossing, not
     `RunEnds`, and the test fails);
     (vii), continued: body 18's `L` of k1 and k7 (left) and k3 and k5 (right) ending at
     another's surface at `y` = −199.0 mm, the width still 21.930 mm (no count of gaps: every
     gap is refused, J2 (a), and neither elbow is refused);
     (viii) the neck to the head, read by J1 and J2 in the test only (the build does not read it):
     not read on the median two, `RunEnds` at another's surface, direction 0 (a pin of the lead's
     decision), with each one's `counts` pinned (item 2c-2's fix round, the review `rev-cutis/5`,
     finding 1: the man's `another_in_window` 194, `joined_least_outside_in_window` 1,808,
     `fallback_by_c2` true; the woman's 324, 1,660, true: the one body that holds the labeller's
     join with a part outside `S` and `fallback_by_c2`) (seed: J2 off: both medians are refused
     `RunEnds { k: 0, y: −200.0 mm, why: line_end }`, not `another`, and fall back, the man to
     9.674 mm and the woman to 7.843 mm, J4's greatest `κ_C2,k`; the test fails);
     (x) **an ignored grid test** over the 4,476 bodies of `tests/homo_bodies.rs` (the bodies of
     `the_face_emits_over_review_4s_grid`), counting per joint, from the joint's `Counts` and its
     `Status`: `c1_split_directions`; `C1AtFinal`, `RunEnds` by `why`, `PastCap`, `NoCrossing`
     and `C2PastCap`; `another_in_window` and `joined_least_outside_in_window`;
     the count of `RunEnds { why: dropped }` (the joints whose first refusal is a gap: **a lower
     bound** of the joints with a gap, as the checks stop at the first refusal, the cap, then
     direction by direction C2, C1, the gap test and the ramp's ends, so a gap behind an earlier
     refusal is not counted; what J2's *Recomputed* needs holds by construction, not by this
     count: a direction whose `L` differs from the run of consecutive samples about the joint has
     a gap, every gap is refused, so a read joint has no gap in any direction); J4 fallbacks, and among them `fallback_by_c2`. Its counts are pinned by the coder and given in the
     coder's report (the review `rev-cutx/1`: 42 bodies are not enough; body 18, the one
     failure, has a trait its twin of the other sex did not fail on). **Seed:** the gap test
     (J2 (a)) skipped: the count of `RunEnds { why: dropped }` must move; if it moves none over
     the grid, that is reported, not replaced by another seed. **Its time is an estimate:** 2 to
     3 hours on 8 threads (the review `rev-cutx/1`), not measured; it is run by itself,
     `cargo test --release -p specula-model --test homo_bodies -- --ignored` with the test's
     name, not inside a batch on a machine short of memory;
     (xi) the review `rev-cutx/2`'s finding 1 (`rule2.py`; this text's `one_stretch.py`): a round
     limb of 40 mm at 90 degrees, `t = clamp(0.5 y, −30 mm)` with `t` = −8 and +8 mm at `y` =
     −95.0 and −94.5 mm, one sample dropped at −60 mm: refused **`PastCap`** (C1 on `L` fails at
     the pair at −94.75 mm, so `κ_k` lies past the cap), as is the same line with nothing dropped
     (seed: C1, `H_k` and `δ` read on the consecutive samples about the joint only: the dropped
     line's `κ_j` is then 21.000 mm, below the cap, so it is not refused `PastCap` (with every
     gap refused, J2 (a), it is refused `RunEnds { why: dropped }` instead of read at 21.000 mm,
     as it was before 2026-12-11) and the test fails).
   - *Pins:* none moves. That J1 with J2 gives the widths J1 alone gives (2c-1's pins, `δ`
     included) is the probe's result (`cutx_probe.rs`) under J2 as first written,
     on the run of consecutive samples, and for `L` it is reasoned (J2, *Recomputed*); the
     review's scripts (`one_L.py`) check the rule on hand-made lines only. None of it is a run of
     this code on a person: **2c-2's coder reports any pin that moves**, and does not move it
     without the lead.
   - Cost: J2's labels (J9); no change to the evaluations of the field.

   **What item 3 needs before it starts** (the review's "What item 3 would trip on", each
   answered):
   (a) *Unmarked suspect widths:* item 2c-2 landed, after 2c-1 (no read width past the cap, none set by
   samples of another's surface, none set by the cap); until then, item 2's fix-round flag, with
   `tree()` refusing a flagged joint.
   (b) *The reading's cost:* J9: the charge of the widths (a constant a rigged person, at most
   9,265,968 whole-field evaluations (J9, as corrected 2026-12-11), 38,448 undivided readings
   and 153,792 labels) in T6's list of charges and in the
   reserve, computed once a build outside the grid search. **Owed before item 3 is briefed**
   (the review `rev-cutx/1`, finding 3: T6's charges are work units, and no conversion is
   given): the work units of one whole-field evaluation and of one label, and the reading's
   share of a median person's build, from timing `homo::junctura::widths` alone on the median
   man against his build at his own grid. The command: `cargo run --release -p specula-model
   --example work_calibration`, with nothing else building; the lines to read are **the
   junctura row's two** (the build's: its time, units and ns a unit; the reading's: its time,
   its field readings and labels, and the units they come to for the person and for `knee_l`).
   That row does not exist yet: 2c-1 adds it, its test (xii), and 2c-2 adds the labels' count to
   it; nothing is asserted about time. No figure is written here until that run is, after 2c-2.
   (c) *A second field:* the flesh does not depend on the resolution: proved by the code
   (`body_plan`, `recipe/caro.rs:218-347`, reads no resolution), spot-checked by the probe on
   the knee's and the elbow's direction-0 lines (J9). `widths()` on
   `Homo::field()` reads the flesh the build binds **provided it is the same person**: the binding
   reads the widths of the `Homo` the build made (`PersonPart::homo`), never one made again.
   (d) *One level only:* the influence count (five or more weights before reduction, the greatest
   `τ`, the least denominator, `0/0`) is counted and pinned on every level of detail and on the
   coarse rebuild, not on level 0 alone.
   (e) *Mirror symmetry:* measured, not assumed (J7): the mirror test pins left against right
   widths, then compares weights as section 2 (5) states (away from `0/0` points and
   quantisation ties).
   (f) *C11 on a person:* the gate holds nowhere on a person (item 2b); item 3's and item 4's
   "exactly own" on a person is a reported share, not a gated test.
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
   - **"Exactly own" on a person is a reported share**, never C11's gate: the gate holds nowhere
     on a person (`K` = 0.02 m, and the hips, on every bone's path, at least 31.328 mm wide over
     the forty: item 2b), so it is tested on hand-made bodies only (items 1 and 2b), and the
     binding writes each bone's share of 255 in the build's answer.
   - Seeded faults: the bones compared bit for bit (refuses the median man); the charge added to an
     unrigged recipe (moves a pinned hash or grid); a normal written by the binding (the buffer
     comparison fails).
4. **The bend checks** (`crates/specula-anim/tests/homo_skin.rs`, new): "the rest pose", "the
   half-weight theorem", "girth at the bend", "no fold to the design bend" (predicted 0 only for the
   joints whose `κ` was read, item 2; measured for the rest), with the counts past it pinned.
   "Exactly own" on the median two is reported as each bone's share of 255, ungated, and not
   asserted: C11's gate holds nowhere on a person (`K` = 0.02 m; the hips, on every bone's path,
   at least 31.328 mm wide over the forty: item 2b). A J4 fallback of `ρ(θ) r` alone (the
   reading failed before C2) is reported as a possible C2 miss. **At the hip, the shoulder and the neck** (the lead's decision, section 2): the fold counts from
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
- (J1, J2; written 2026-12-10 after review `rev-cutis/2`; reviewed, `rev-cutx/1`; fixed, the
  fixes not re-reviewed.) That C1 is monotone in `κ` on a read line is not proved and is false on
  body 18's elbows; the rule no longer needs it (the infimum of the holding widths, from the set
  computed exact up to the rounding of each root, and C1 checked at `κ_j` by the code's own test).
  The run does not catch a jump onto a surface of the joint's own set (the neck onto the head). That it is monotone on section 3's capped
  straight joint is checked at 30, 60 and 90 degrees, not proved. Whether a vertex between two
  directions, or between two samples, is safe at a width close to a failing band's edge is not
  known (the clearance is reported, not bounded). Whose surface a sample is on rests on `cujus`'s
  margin; a sample `cujus` calls `Joined` with a part outside the joint counts as the joint's.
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

## Features at the nodes: a face, fingers and toes

(2026-12-07, text only: nothing below is built. Corrected the same day after review 10, its
corrections C1 to C13 and its other findings, with the owner's three answers and the lead's
decisions on the review. It answers the owner's words of the same day: "Nodes do make sense for
the body. I think you can do more, adjusting nodes alongside facial features like eyes, nose and
mouth as well as fingers and feet, toes. Etc. All linked to original nodes and numbers"; and of
2026-12-06: "a mesh skin linked to the nodes where numbers are that you can see them, and thus
allow you actually make a 3D realistic face. Or anime face of varying styles or 2D pixel styled
faces." The derivations are the engine's own. Every number carries its source: a corpus dimension
(`specula-corpus`, ANSUR II), a filed source in `docs/research/library/` (named by file and
table), or **"the engine's own estimate"**, which is a number to be replaced, never a
measurement. **Every range below is the engine's own** (no source gives a range for a modelled
feature): a range says what the generator accepts, not what people measure. **Nothing here is
mesher work**: a feature the body's grid cannot hold waits on the body (decision 3), and is seen
now on a study part (section 7).)

**The owner's answers (2026-12-07), decided:**

1. *Features with no corpus measurement* take their numbers from the measured sources filed in
   `docs/research/library/`, scaled to the person's own dimensions and labelled with their source
   (section 3): "Yes. That's what the sources I got for you before."
2. *The rig:* one bone per finger joint and one toes bone per foot: "Larger rig doesn't matter.
   Accuracy matters here."
3. *Features the body's grid cannot hold* stay nodes and numbers only on the whole body until the
   mesher is reopened: "Mesher will be re-opened once all of this is done beforehand."

The owner also said the same system must later serve "creatures and fantasy/alien types": what
is human here is the human plan's data (section 2), never a rule of the node type or the nodes
view.

### 1. The facts

**What the body has today** (`homo.rs`, `Homo::new`; "What the person is held to, and what it is
not", above):

- **The head.** One bone, `head`, from the tragion's height (the frame's head joint) to the vertex,
  `tragion_top_of_head` long (13.1 cm on the median man, 12.6 on the woman), stations "under the
  skull" (t 0, 0.9 of the neck's radius, an estimate), "head" (the widest, t 0.25: `head_breadth`,
  `head_length`, `head_circumference`) and "crown"; one place, `face`, at t 0 with side `[0, −1]`
  (forward), reserved "for the slice that sculpts one". **Nothing exists under the ear but the
  neck**: the head's height, vertex to menton, reads −49.2% and −46.9%; the breadth at the
  tragion's height −6.0% and −18.9% (it reads the neck's join, not a cheek); the skull itself is
  within 0.7%. The head's field divisor is 5.50 (6.01 on the woman, "The skin bound to the bones",
  section 1), the weakest of the body, and **two of the head's node rays are not certified**
  (NERVUS, "Nodes, as built", owed: they need wider bands or the enclosure of 7.15); the
  certification floor there is about 6 to 8 mm.
- **The hand.** One bone, `hand_l` (twin `hand_r`), wrist to knuckle, stations wrist, wrist a fifth
  on, knuckles (`hand_breadth`, `hand_circumference`) and fingertips (an estimate: 0.8 of the palm
  across, 0.6 as thick, its end at the measured hand length less its least half size,
  `homo.rs:860`); places `palm` and `fingertip`. A mitten: its length, breadth and girth are within
  tolerance (but the woman's length, +1.8%); the fingers read 92% and 93% of the hand's breadth
  across and 36% of it thick halfway to the tip. **The hand bone ends at the frame's knuckle**, at
  0.459 of the hand link from the wrist (`specula-corpus/src/body.rs:491`: 78.0/170.1 and
  86.2/187.9, the frame's own ratios).
- **The foot.** Two bones, `foot_l` (ankle to ball: stations ankle, instep) and `sole_l` (heel to
  toe on the ground: stations heel, ball, toes; the toes' station an estimate, 0.8 of the ball's
  breadth); place `sole`. **No toes**: the toe end is one rounded block. The malleoli read +16.8%
  and +18.2%, the foot's breadth +7.6% and +14.6%.
- **Nodes there today** (`nervus::vinculum`, 329 on each median body): the joints of these bones,
  their stations' rings of four rays, the places `face`, `palm`, `fingertip` and `sole`, and the
  frame's landmarks. No eye, nose, mouth, ear, finger or toe node exists, because no generator
  number exists for any of them; NERVUS's rule holds: a landmark the frame does not define
  (sellion, menton, pronasale) is not placed, never guessed.
- **The grid.** A body is meshed on one uniform grid whose cell is its box's longest side over the
  resolution (`facet.rs:300`, `certa.rs:1255`). The man's box is about 2.05 m: about 16.0 mm cells
  at the default 128 (`homo.rs:43-59`) and about 12.8 mm
  at `sdf::MAX_RESOLUTION` = 160 (`sdf.rs:28`); the woman's about 15.0 and 12.0 mm. A recipe
  already meshes every part on its own grid and merges the meshes (`recipe.rs:2298`): a model
  built of fewer parts has a smaller box and so a finer cell at the same resolution.

**The corpus's dimensions by region.** The corpus keeps for each dimension its mean, spread, 5th
and 95th percentiles and regressions (`ansur::Row`), **no median**; the means are given (mm, read
from `ansur_data.rs`).

| Region | Dimension | Man | Woman | What it would hold |
|---|---|---|---|---|
| head | `head_length` | 199.5 | 189.8 | glabella to the back of the skull (held now) |
| head | `head_breadth` | 154.3 | 147.8 | the skull's breadth (held now) |
| head | `head_circumference` | 574.4 | 561.1 | the skull's girth (held now) |
| head | `tragion_top_of_head` | 131.1 | 126.5 | the ear's height under the vertex (built from) |
| head | `sitting_height` − `eye_height_sitting` | 113.8 | 108.9 | the vertex above the eye's outer corner |
| face | `menton_sellion_length` | 122.6 | 113.1 | the face's length, nasal root to chin, **a straight distance** (sliding caliper) |
| face | `bizygomatic_breadth` | 142.6 | 133.8 | the face's breadth at the cheek bones |
| face | `interpupillary_breadth` | 64.0 | 61.7 | the eyes' spacing (stored in millimetres since build item 2, which put right a row stored in tenths, the survey's own unit for it: 640.2 and 617.1; held by `specula-corpus`'s plausibility test) |
| face | `bitragion_chin_arc` | 331.7 | 311.0 | a tape from ear to ear over the chin |
| face | `bitragion_submandibular_arc` | 315.7 | 288.0 | a tape from ear to ear under the jaw |
| ear | `ear_length` | 64.2 | 59.4 | the ear's length |
| ear | `ear_breadth` | 36.1 | 33.2 | the ear's breadth |
| ear | `ear_protrusion` | 23.2 | 20.4 | how far the ear stands off the head |
| neck | `neck_circumference`, `neck_circumference_base` | 397.6, 434.6 | 329.8, 371.2 | the neck under the jaw and at its base (held; out) |
| hand | `hand_length` (link `hand`) | 193.3 (191.3) | 181.1 (179.3) | wrist crease (centre) to the middle fingertip |
| hand | `hand_breadth` | 88.3 | 78.2 | across the knuckles II to V |
| hand | `hand_circumference` | 212.3 | 186.6 | round the knuckles |
| hand | `palm_length` | 116.5 | 108.7 | wrist crease to the middle finger's base (not the frame's knuckle: section 6) |
| hand | `wrist_circumference` | 175.9 | 154.8 | the wrist (held) |
| foot | `foot_length` | 271.2 | 246.3 | heel to the longest toe |
| foot | `ball_of_foot_length` | 200.9 | 182.1 | heel to the first metatarsal head |
| foot | `foot_breadth_horizontal` | 101.9 | 92.7 | across the ball |
| foot | `ball_of_foot_circumference` | 252.0 | 228.1 | round the ball |
| foot | `heel_breadth` | 72.5 | 67.2 | the heel |
| foot | `bimalleolar_breadth` | 74.8 | 67.0 | the malleoli |
| foot | `heel_ankle_circumference`, `ankle_circumference`, `lateral_malleolus_height` | 343.5, 229.3, 72.9 | 310.3, 215.7, 62.7 | the ankle |

So: **twelve dimensions of the head, face and ear** (with the head's height made of three),
**five of the hand** and **nine of the foot and ankle**.

**No corpus dimension at all** for: the jaw's breadth (bigonial), the face's depth, the forehead;
the nose (length, breadth, projection); the mouth and lips; the eye's opening, its corners, its
tilt and how deep it is set; the brow; the chin's projection; every finger (lengths, breadths,
thickness, the thumb), the hand's thickness; every toe, the arch, the toes' heights. **Filed
sources fill part of that** (each from a population other than the corpus's, so each is scaled to
the person's own corpus dimensions by section 3's rule, unless the rule says not to): B1 (NIOSH
2003 head-and-face survey, Table 2: bigonial breadth, nose length, breadth and protrusion, nasal
root breadth, mouth width, minimum and maximum frontal breadth; 3D Facial Norms, Table 3:
intercanthal, outercanthal, eye fissure, lip heights, vermilion, philtrum, three facial depths
from the tragion, cranial base width), A9 (Greiner 1991: every finger's links, breadths and
circumferences at the two finger joints, the thumb's links, the webs' heights), A10 (Parham 1992:
toe heights, the fifth toe's length from the heel, the outside ball's length, the first-to-third
toes' breadth), B9 (the eyeball's axial length), **R10-D** (NIOSH's face correlations, D-S1: each
dimension's mean correlation with the other 18, Table II; R² for predicting eight dimensions from
ten, Table III; a principal-component analysis of ten face dimensions, Tables IV and VI; the full
matrix is not printed). **Not filed anywhere:** the eye opening's height, the canthal tilt, the
brow's and the chin's and the lips' projection, the hand's thickness (A9, "Not found"), each toe's
length from its joint (A10, "Not found"), nail sizes (R9-B2: in S4's tables as images, not
extracted), the gonion's height and depth.

### 2. One tree of nodes, and what the plan declares

**A feature node** is a node (NERVUS, "Nodes, as built") with two additions: a **parent** (an
existing node, named) and a **table of named numbers**. Its origin is given in its parent's terms:
the parent's asked point (the generator's asked point, never a placed one: placing never feeds
shaping) plus an offset written in the frame of the bone the root of its chain belongs to.
Because the asked points are pure functions of the generator's numbers, a resize (other corpus
numbers) moves every feature node with its parent, and so will a pose once nodes follow bones
(NERVUS 3 (a): rest pose only until the skin is bound).

**What changes in the built node type** (`vinculum::Node`, checked against `vinculum.rs:113-206`
and `:926-968`; build item 1). The old text said the kinds, targets, twin rule and parents did not
change; that was false in four places:

1. **Kinds.** `Landmark` is joint-like: its offset and direction must be zero or it is refused
   (`vinculum.rs:179-184`). A face landmark placed by a ray (sellion, subnasale, stomion, menton,
   tragion, zygion) is therefore a `Place` that carries the corpus dimensions it serves
   (`serves: Vec<&str>`, empty for a place that serves none). A point that is an extreme of a
   surface or the corner of a crease (the eye's corners on a closed lid, the mouth's corners on a
   closed mouth, the alae, the ear's top, bottom, front and back, pogonion, gonion) is a new kind,
   `Extreme`, asked by a direction and a region and read by the extremum instrument (section 8);
   `node.surface` cannot read it.
2. **Twins.** Today a twin is made per `_r` bone by replacing the bone's name and negating the
   across component (`vinculum.rs:929-938`). Twins that hang from a middle bone (`head.eye_l` and
   `head.eye_r` on `head`; `jaw_l` on `face`) are a new case. **A twin is the reflection in the
   plan's mirror plane: the components of the offset and of the direction along the mirror's
   normal, expressed in the bone's frame, negated** (`vinculum::mirror_twin`, the one way a plan
   makes one; review 11 found the first statement here, "the across component negated on the same
   bone", wrong: a middle bone along +Y with no side has side X and across −Z, so negating across
   mirrors front to back, and it is the side components that the human plan's mirror X = 0
   negates). On a bone in the mirror plane whose side or across is the normal every step is a sign
   change, and the twin is the exact mirror, bit for bit; on a bone out of the plane, within the
   roundings of the dot products. A turn (n-fold) is not a mirror: its twins are the plan's own
   numbers on the turned bones. Twins come from the plan's pairing (below), never from a suffix
   (a twin naming no node of the list, or itself, refuses the list; whether a pair is a reflection
   under the plan's symmetry is not checked yet: the list declares none), and are exact mirrors
   only if every offset is written in a frame the mirror maps to itself (the chain's root bone's
   frame: along, side, across): stated here, and tested to a depth of three (a twin's child's
   child).
3. **Targets.** `Target::Own` means the bone's own part and its swells. The nose, lips, ears, face
   and jaw are separate parts, so a ray from a `head.*` node meets "another's" and is refused. A
   new target, `Target::Parts(names)`, names the feature's own parts.
4. **Parents.** `parent: Option<u16>` (an index into a list) is not stable: nodes move to `buried`
   and are cut to `LeftOut`. **The parent is named** (names are stable). A `Place` asks only a ray
   (`Asked::Ray`); a parent must ask a point, so a ray-asked node gives its children its ray's
   origin as its asked point (the engine's choice, stated), and nothing else is a parent.

Also added: `numbers: Vec<Number>` (section 3) and one reason, `Why::InNumbersOnly`, for a node of
a feature that is not in the field (section 7; decision 3), with its asked point kept. **Unchanged:**
the name grammar (two or more words of ASCII letters, digits, `_` or `-` joined by `.`, at most
128 bytes, unique in a body: `head.eye_l.inner`, `hand_l.index.tip` and `foot_r.hallux.nail`
pass `name_ok`; nothing in the model crate splits node names on `.` but `name_ok` and the
bone-name `replacen`), the bands, the caps, the ceilings, the two instruments `node.surface` and
`node.point`, and the nodes view's links (a feature's points in plan order are the `feature` links
NERVUS 3 names).

**What the plan declares** (data of the plan, here the human plan; the node type and the nodes
view assume none of it, so that a four-legged creature, a six-fingered hand, a body with radial
symmetry or an eyeless body uses them unchanged):

- **Symmetry**: none; a mirror across a named plane with a pairing of names (the human plan's:
  across `x` = 0, words ending `_l` and `_r`, at most one sided word in a name); or n-fold about a
  named axis with a pairing into n names. The node type stores twins as the pairs the plan emits.
- **Digit chains**: per limb end, the chains' names, how many, and each one's bones and joint
  names (the human plan's: five a hand, `thumb`, `index`, `middle`, `ring`, `little`, three bones
  each with `mcp`, `pip`, `dip`; five a foot as field parts and one toes bone a foot in the rig).
- **Features**: the list, their parents, their points in order, their numbers, and their validity
  relations (the human plan's: section 5's face, and the order of heights `head.face.menton` <
  `head.chin.side_l` < `head.jaw.gonion_l` < `head.mouth.stomion` < `head.face.subnasale` <
  `head.face.zygion_l` < `head.face.sellion` < `head.face.glabella` < `head.tail`; an eyeless or
  one-eyed plan lists other features and other relations).
- **Sources of defaults**: the human plan's are the corpus by sex and the filed sources (section
  3); a creature's plan names its own (R10-F, animals, is filed for that).
- **The name convention** for features: the human plan's is "the first word the bone the chain
  hangs from; each later word but the last a feature from the plan's list; the last a point of
  it; a feature word never a station word of its bone or `landmark`", checked at build and refused
  by name. The node type checks only the grammar and uniqueness.

`vinculum` holds only: the name, the parent by name, the kind, the numbers, the twin pairs the
plan gave, the target, and `InNumbersOnly`.

- **Stable under rebuild.** A name comes from the plan, never from an order of placing or a count.
  A feature that is not in the field keeps its names; its nodes are listed, not placed.
- **Counts.** Sections 5 and 6 add about 60 nodes on the head, 60 on the two hands and 40 on the
  two feet: about 490 a body against the ceiling of 1,024. The readings stay far under the body's
  4,000,000 (today 9,316 and 8,522).

### 3. Adjusting is changing numbers

To **adjust a node** is to change one of its feature's numbers. The numbers are parameters of the
generator, written in the recipe's `homo` part as a `features` table (`{"nose": {"projection":
0.018}}`; a twin's numbers are shared, and a side given apart, `eye_r`, makes the pair asymmetric
on purpose, which the twin check then reports as asked). Changing a number rebuilds the person; the
build is whole, as now, but **the field changes only within the reach of the parts that number
shapes**: outside it every value is the same bits (a test holds it, build item 21). The nodes view
then shows, for every node of the feature, the asked point and the got interval, so the change is
read as numbers before it is looked at. A change that moves the grid (the search is charged by the
parts' work) is said in the build's answer, since the mesh then changes everywhere.

**Every number is a closed entry**: name, unit, range (the engine's own; a number outside it is
refused by name, as caro refuses), default and its source, and **what it is measured as on the
built surface**, by a named instrument (`node.surface`, `node.point`, `ambitus`, the arc instrument
or the extremum instrument of section 8), or "no defined measure yet" where none can read it. **One
number drives**: where two names would hold one quantity (the nose's `length` and section 4's N,
the mouth's `upper` and U, the chin's `breadth` and section 4's chin, the mouth's `forward` and the
stomion's depth), the feature's number is the one asked and section 4 reads it.

Two kinds of default:

- **Corpus**: the person's own value of a corpus dimension (their stature, weight and traits through
  the corpus's regressions).
- **Filed, scaled**: a filed source's mean for the person's sex, times the ratio of the person's
  value of the nearest corpus dimension to the source population's mean of it (named per number).
  This is the engine's own rule, not a regression: it keeps a feature in proportion to the face it
  sits on. **How strongly a feature follows the face's size is measured** (R10-D, D-S1): each
  dimension's mean correlation with the other eighteen is 0.17 for nose protrusion (range 0.01 to
  0.42), 0.23 for nasal root breadth, 0.24 for nose length (subnasale to sellion), 0.33 for mouth
  width, 0.34 for nose breadth, 0.41 for the eyes' spacing, 0.42 for face length, 0.50 for face
  width (Table II); on the first principal component of ten face dimensions (overall size, 42.1% of
  their variance, Tables IV and VI) nose protrusion loads 0.11, nose length 0.19, nasal root breadth
  0.20, nose breadth 0.30, and the breadths of face, jaw and head 0.37 to 0.43. **So a number whose
  dimension loads under 0.25 on that component is not scaled** (the engine's own threshold on the
  source's loadings): nose length, nose protrusion and nasal root breadth take the source's mean as
  it is. The rule still predicts nothing about how features vary between people of one face size:
  a regression would need the full matrix, which the source does not print (section 10).

The tables of each feature are in sections 4 to 6. **Validity** is checked before building, by the
plan's relations (section 2): for the human plan the heights' order of section 4, an eye's inner
corner nearer the middle than its outer and on its own side of the midline (`spacing`/2 −
(`opening`/2) cos `tilt` > 0), the fissure on the eyeball (section 5), a finger's links
positive and its tip beyond its last joint. A violation is refused naming the numbers, never
clamped.

### 4. The head below the ear, first

Nothing can hang on half a head, so this comes first. **Frame:** origin `T` at the head joint (the
tragion's height, on the middle plane: the head bone's start); `y` up the head bone, `f` forward
(the `face` place's direction), `x` toward the person's left. All in millimetres here; the man's
then the woman's numbers from the means above. Arithmetic is to 0.1 mm; the item computes it in
f64 and pins its own values.

**Heights, derived** (from the corpus, and the filed nose and lip):

- vertex: `y_V = tragion_top_of_head` = 131.1; 126.5.
- the eye's outer corner (ectocanthion): `y_E = y_V − (sitting_height − eye_height_sitting)` =
  17.4; 17.5.
- sellion: `y_S = y_E`. **Assumed** (A1): the nasal root is at the eye corners' height. It usually
  lies a few millimetres above them; the consequence is that the nasal root sits slightly low,
  while the head's height stays self-consistent by construction.
- subnasale: `y_Sn = y_S − N`, `N` the nose's `length` (NIOSH subnasale–sellion, B1 Table 2, 52.0;
  48.2, **not scaled**, section 3): −34.6; −30.7.
- stomion: `y_Sto = y_Sn − U`, `U` the mouth's `upper` (3D Facial Norms sn to sto, B1 Table 3,
  22.03; 20.47, scaled by `menton_sellion_length` over that source's n to gn, 126.58; 118.35):
  −56.0; −50.2.
- glabella: at the skull's widest station (t 0.25 today, `y_G` = 32.8; 31.6 above `T`), since
  `head_length` is taken at the glabella. **Check, not a target:** it lies 15.4 and 14.1 above the
  sellion; a glabella from 10 to 25 mm above it is the engine's estimate of a plausible range.
- zygion (the bizygomatic breadth's level): `y_Zy = 0`, the tragion's height, where the measure is
  read today. **Assumed** (A3): the zygomatic arch's widest is at the ear's height; no filed source
  places it.

**Depths, derived** by the right triangle from the tragion: a facial depth `D_P` (3D Facial Norms,
tragion to nasion, subnasale and gnathion, B1 Table 3, scaled by `head_length` over that source's
cranial length) runs from the tragion at `x = ±w_t` (half the cranial base width t–t, the same
table, scaled by `head_breadth` over its cranial width: 74.7; 70.2) and at the head joint's depth
`f = 0` (**assumed**, A5) to a point `P` on the middle plane at height `y_P`; so

`f_P = √(D_P² − w_t² − y_P²)`.

| Point | `D_P`, man | `f_P`, man | `D_P`, woman | `f_P`, woman |
|---|---|---|---|---|
| sellion (soft nasion, A2) | 126.8 | 101.0 | 120.0 | 95.7 |
| subnasale | 132.6 | 104.0 | 125.0 | 98.8 |
| menton (gnathion, A2) | 151.9 | 82.0 | 140.7 | 77.6 |

The item's own values, in f64 (millimetres; pinned to 1e-6 m by `homo::facies`'s test, to which
the figures here are rounded), man; woman: sellion (17.370364, 100.975401); (17.536045,
95.724498); subnasale (−34.629825, 104.004875); (−30.664091, 98.788117); stomion (−55.974921,
102.004875); (−50.225181, 96.788117); menton (−103.796760, 81.995333); (−94.101524, 77.626597);
glabella height 32.786250; 31.618387; tragion half breadth `w_t` 74.692760; 70.213374; zygion half
breadth 71.311282; 66.882470 at depth `f_c` 32.798133; 31.050639; gonion (59.831905, −74.885823,
10); (54.505995, −67.163339, 10); chin station `y_1` −93.796724; −84.101496 with `b_chin`
17.949572; 16.351799; pogonion depth 91.995333; 87.626597; the chin's `forward` −10.009542;
−9.161521.

**A2, assumed:** the survey's sellion is the source's soft nasion, and its menton the source's
gnathion (they differ by a few millimetres on a real chin; the item reads both).

**The menton, corrected (the engine's own, unreviewed).** `menton_sellion_length` is a caliper's
straight distance, and the menton lies 18 to 19 mm behind the sellion, so its height is not
`y_S − menton_sellion_length`. It is the root of
`h(y) = (y_S − y)² + (f_S − f_M(y))² − L²`, `f_M(y) = √(D_M² − w_t² − y²)`, `L` =
`menton_sellion_length`, on `Y = [y_S − L, y_S − 0.9 L]`. On `Y`, `f_M(y) < f_S` (at `y_S − 0.9 L`
it is 94.1 against 101.0 on the man, 88.1 against 95.7 on the woman), so both squares fall as `y`
rises and `h` is strictly monotone; `h(y_S − L) > 0` and `h(y_S − 0.9 L) < 0` (on the man
12,223 against 15,031); so one root, found by bisection to 1e-9 m (at most 64 halvings):
`y_M` = −103.8; −94.1, `f_M` = 82.0; 77.6 (the table's). (The premise `f_M(y) < f_S` is false
under item (f)'s anchors, and on 580 grid bodies today: section 11, "Item (f)'s text", 3, replaces
it with `h′(y) = −2(y_S − f_S y / f_M(y))`, negative wherever `y < 0 < y_S`.) The head's height `y_V − y_M` is then
234.8; 220.6. **The head-height target in `homo_unheld` adds the straight face length as if it were
vertical** (236.4; 222.0): it reads 0.7% and 0.6% long against this construction, inside its 1%
but most of it; build item 10 sets the target to `y_V − y_M`.

**Checks against filed sources** (references, pinned as readings): subnasale to menton, as a
straight distance, is 72.5; 66.9, against the 3D Facial Norms' lower facial height (sn to gn),
scaled, 70.0; 63.5: +3.6% and +5.4% (the old text compared a height with a distance and read 1.0%
and 2.4%); whether that is within the source's spread is the item's reading (its SD is in B1
Table 3).

**The tragion (O1), settled (review 13).** The depths use `w_t` = 74.7; 70.2, the source's
tragion, which is on the ear's tragus. Today's built head at `T` is the under-skull station, about
57 to 63 mm half breadth, set from the neck's girth, not from any head measure: a side ray at `T`
meets it 12 to 18 mm inside where the derivation puts the tragion. It matters: `∂f_P/∂w_t =
−w_t / f_P`, about −0.74 (linear); the exact change over those 12 to 18 mm is 7.9 to 11.1 mm on
the sellion's depth and 9.5 to 13.3 mm on the menton's. **The derivation's `w_t` is right by the
text's own inputs:** the corpus's `bitragion_chin_arc` (331.7; 311.0 mm), read as a half ellipse
through the tragions at `±w_t` and the menton at `b = |(y_M, f_M)|` (132.26; 121.94 mm), gives by
Ramanujan's perimeter **331.4 mm at `w_t` = 74.7 (−0.1%) and 307.3 mm at 70.2 (−1.2%)**, and
309.2, 312.8 and 316.4 mm at 57, 60 and 63 (−4.6% to −6.8%; the woman's 290 to 298); A3 puts the
zygion at the tragion's height at a half breadth of 71.3; 66.9, so a tragion 57 to 63 mm out would
lie 8 to 14 mm inside the cheek bones at the same height. The half ellipse is an assumption, so this
is strong consistency, not a proof. **Settled, as a build requirement on the head:** the head's
half breadth at the tragion's height comes from `w_t` (the ear's part with its tragus at `w_t`, or
the station at `T` set to `w_t`), not from the neck's girth; it is checked by the arc instrument's
chin arc (section 8), pinned against `bitragion_chin_arc`. No filed bitragion breadth is needed.
Until the ear's part exists the tragion node reads the head's surface; once it exists its target
is the ear's tragus (`Target::Parts`). The submandibular arc is not a second check: it is not
defined (section 8).

**The jaw's corner (gonion), by a direct construction.** Its half breadth `x_go` is the jaw
feature's `breadth` over two (NIOSH bigonial breadth, B1 Table 2, 120.4; 110.1, scaled by
`bizygomatic_breadth` over NIOSH's 143.5; 135.1, loading 0.37 on size: 59.8; 54.5). B1 Table 3 has
103.9 and 96.6 for the same name: the two sources disagree by 16 mm, by landmark or instrument;
NIOSH is chosen because it is by calipers, as the corpus is. **Its height and depth have no source.**
The old text fitted them to the two arcs ("two equations, two unknowns"); nothing showed a root
exists, is unique or is well conditioned, the arcs depend on the gonion only weakly and mostly
through estimates (the chin's breadth, the jaw's thickness, the line's depth, the squareness), and
its start sat on the stomion's station. **Replaced by a direct construction** (the engine's own):

- `y_go` = midway between the stomion and the chin station (below): (`y_Sto` + `y_1`)/2 = −74.9;
  −67.2, so strictly inside its domain `y_1 < y_go < y_Sto` by construction;
- `f_go` = 10 (the engine's own estimate: a little in front of the tragion's depth).

**What is then not held:** both arcs. The chin arc is read by the arc instrument (section 8) and
pinned as a reference (and as O1's check) until text item F; the submandibular arc is not defined
(section 8: its third point is not a node) and is neither read nor held. Item F (the gonion
fitted to the arcs, written and reviewed before it is used) needs the submandibular arc defined
first, then: a model of each tape as a function of `(y_go, f_go)` that equals what the instrument reads, its domain, a
proof that a root exists and is unique there (or the named fault), a deterministic solver with its
iteration cap, the Jacobian's condition reported, and the estimates the arcs also depend on named.

**The construction, in the one field.** Kinds of part `caro` has, no new operation; all of them in
one group, the face group, joined at the feature width `w_f` = 3 mm (G2, below), and the group
joined to the head and neck at the body's width:

- **`chin`** (a bone across the face, flesh only, parent `face`): round sections of radius
  `r_ch` = 10 (the engine's own estimate), its axis from `x = −(b_chin − r_ch)` to
  `+(b_chin − r_ch)` at height `y_1 = y_M + r_ch` and depth `f_M`; `b_chin` the chin feature's
  `breadth` over two (default 0.30 of the bigonial breadth, the engine's own: 17.9; 16.4). Its
  lowest point in the middle plane is `(y_M, f_M)`, the menton; its front there,
  `(y_M + r_ch, f_M + r_ch)`, is the pogonion (92.0; 87.6 deep, 10.0 and 9.2 behind the stomion's
  depth: the chin's `forward`, derived, not set). Under A2 its 45° point is the built gnathion,
  about 2 mm farther from the tragion than `D_M` (a reference that shows A2 wrong if it is).
- **`face`** (a bone on the middle plane, parent `head` for the field and for the rig, flesh
  only): its line at depth `f_c` = 0.4 `f_M` = 32.8; 31.1 (the engine's own), seven stations
  (`caro::MAX_STATIONS` is 8), each `[t, half breadth, front depth]` with a `Form` (back depth,
  offset, squareness: DISTANCE_FIELDS 7.12), listed from the bottom:

  | # | Station | Height, man; woman | Half breadth | Front (from the line) | Back | Source |
  |---|---|---|---|---|---|---|
  | 1 | chin (bottom end) | `y_1` = −93.8; −84.1 | `b_chin` | `f_M − f_c` | 10 | the engine's own (end sizes) |
  | 2 | gonion | `y_go` = −74.9; −67.2 | `x_go − r_go` (47.8; 42.5) | the profile, linear between stations 1 and 3 | `f_c` | NIOSH; the engine's own |
  | 3 | stomion | `y_Sto` | linear between 2 and 5 | `f_Sn + forward − f_c` (`forward` the mouth's, −2) | `f_c` | filed; derived |
  | 4 | subnasale | `y_Sn` | linear between 2 and 5 | `f_Sn − f_c` | `f_c` | derived |
  | 5 | zygion | 0 | `bizygomatic_breadth`/2 (71.3; 66.9) | linear between 4 and 6 | `f_c` | corpus |
  | 6 | sellion | `y_S` = 17.4; 17.5 | `b_e` (51.2; 48.2, derived below; the woman's 49.46 after build item (c), section 11) | `f_S − f_c` | `f_c` | derived |
  | 7 | top (end) | `y_G` = 32.8; 31.6 | 20 | `head_length/2 + g_skull − f_c` | 10 | the engine's own |

  Squareness 2 (an ellipse, the fastest-receding `caro` allows: `caro.rs:74`, 2 to 12) at
  stations 5 and 6, 2.5 elsewhere (the engine's own). The back depth `f_c` reaches the head
  joint's depth and no farther; the side of the column behind its line is the cheek's run back to
  the ear, and the item checks with `nervus::cujus` that no point of the column behind `f = 0` is
  its own.
- **`jaw_l`** (twin `jaw_r`; a bone, flesh only, parent `face`): from `(x_go − r_go, y_go, f_go)`
  to the chin's axis end `(b_chin − r_ch, y_1, f_M)`, round sections of the jaw's soft thickness
  (the engine's own: `r_go` = 12 at the gonion, `r_ch` = 10 at the chin, so its end lies inside the
  chin's end). Its outermost point at the gonion is `x_go`, so the bigonial breadth is the jaw's;
  its lowest points at the chin's ends are at `y_M`, 7.9 and 6.4 mm off the middle plane.

**It closes. The arithmetic, man; woman:**

- **The order.** Menton −103.8; −94.1 < chin station −93.8; −84.1 < gonion −74.9; −67.2 <
  stomion −56.0; −50.2 < subnasale −34.6; −30.7 < zygion 0 < sellion 17.4; 17.5 < glabella 32.8;
  31.6 < vertex 131.1; 126.5. The build checks this order (the plan's relation, section 2) and
  refuses a body that breaks it by name, never clamps.
- **The bottom cap.** A free end's cap is level (7.3; no bone runs on from either end of `face`;
  a tilted cap there fails the item's containment test by name) and reaches past the end
  `m √(1 − n²)` at a point of section gauge `n`, `m` the end's least half size (`homo.rs:860`
  places the fingertip by the same rule). At station 1, `m` = min(17.9, 49.3, 10) = 10; min(16.4,
  46.5, 10) = 10. So the column reaches `y_M` only on its line, at depth 32.8; 31.1, inside the
  neck (radius `neck_circumference`/2π = 63.3; 52.5: the corpus's girth read as a circle about a
  neck through `T`, the engine's reading of today's neck, which the item reads). In front of the
  neck the gauge is at least (63.3 − 32.8)/49.3 = 0.62; (52.5 − 31.05)/46.5 = 0.46, so the column's
  lowest visible point is at least 2.14; 1.12 mm above the menton (`10 − 10 √(1 − n²)` at
  `n` = 0.6187; 0.4612, with `f_c` at the item's 32.798; 31.051; rounded down; review 13: this
  said 2.2 for the man; review 14: 1.13 for the woman, from `f_c` rounded to 31.0). Its nearest point to the menton
  in the middle plane is about 7.2; 7.1 mm away.
- **The menton is the chin's: NOT today (corrected 2026-12-07, from a review of the nodes
  branch).** The chin's lowest point is `(y_M, f_M)`. The join adds flesh only where parts' values
  are close: within the face group the column is 7.1 mm or more from the menton, but the jaws'
  7.9; 6.4 mm, which this bullet first read as their distance, are the distances to the jaws'
  lowest points, not their nearest: the jaws' flesh is 2.744 mm (man) and 1.873 mm (woman) from
  the menton, under `w_f` = 3, and **the menton is buried at least 3.99; 4.39 mm today**
  (DISTANCE_FIELDS.md 7.16 (e) 1: from `F ≤ s` and the jaws' end balls, not from values reading
  short; the "about 2.8 mm" this bullet gave before is overtaken). So the claim that nothing is
  added at the menton within the face group is false; the worked chin is DISTANCE_FIELDS.md
  7.16 (e). Within the face group at `w_f` = 3 the jaws move the menton by 0.0074; 0.147 mm
  (7.16 (e) 2): the group does act on the jaws. **Across the groups** the neck joins at the
  body's width in values, the neck's front 18.8; 25.0 mm from the menton; the menton moves by at
  most Lemma 4 (b)'s `t̄` (7.16 (e) 3): 0.02 mm at `μ_n` = 1, 2.67 mm (man) at 2; it stays within
  1% of each sex's own `menton_sellion_length` (1.226; 1.131 mm) for `μ_n ≤ 1.42` (man), 1.89
  (woman), with the head's group's dip (7.16 (e) 5, under that clause's conditions); read on the
  built body. (G2's two metric bounds are statements about a group's own solid, so they do not
  give the menton's movement across the groups; this bullet read them so before, with 0.02 mm.)
  **So G2 comes before the head** (build list).
- **The top cap is buried.** At station 7, `m` = min(20, 71.0; 67.9, 10) = 10, so the cap reaches
  42.8; 41.6 on the line at depth 32.8; 31.0, inside the skull (its widest station is 10 mm below,
  half length 99.8; 94.9); the station's own section (front at the skull's front, breadth 40)
  lies inside the skull's section there, touching it only at the glabella, where `cujus` says
  "joined".
- **The profile from the glabella down.** The column's front in the middle plane runs from
  `head_length/2 + g_skull` at the glabella to `f_S` at the sellion (101.0; 95.7), then forward to
  the subnasale (103.9; 98.8). The sellion is the profile's deepest point between the glabella and
  the subnasale (the survey's definition) **if and only if** the glabella lies in front of it:
  `g_skull` > 1.2; 0.8 mm. Today's skull, centred on `T` (`g_skull` = 0), puts the glabella 1.2;
  0.8 mm behind. **The lead's choice, open to the owner** (a look decision): the skull centred
  `g_skull` = 4 mm forward of `T`, inside the 3 to 6 mm the depths' spread allows; it moves no held
  measure of the skull (its length, breadth and girth are its own). The sellion node is placed by
  its ray at `y_S`; that it is the deepest point is a pinned reading.

(Once build item (c) is built, this paragraph's figures are superseded by section 11, "Item (c)'s
text: the eyes against the column at the new lid edge, and the corner's depth as a ratio", which
also gives 7.1's reading of the column beside this paragraph's linear one; they stand for today's
defaults until then.)

**The eyes against the column (C3), derived.** The pupil is asked `set` = 12 mm behind the
sellion's depth (`f_P` = 89.0; 83.7) at `x_e` = ±`spacing`/2 = 32.0; 30.85. The column must lie
behind the cornea there by the lid's thickness `c_lid` = 3 (the engine's own). At station 6, an
ellipse of half breadth `b` and front `d` = `f_S − f_c` (68.2; 64.7) recedes at `x_e` by
`d (1 − √(1 − (x_e/b)²))`; asking that it recede `set + c_lid` = 15 gives
`b_e = x_e / √(1 − (1 − 15/d)²)` = 51.2; 48.2, station 6's breadth. **At the pupil the column is
then exactly `c_lid` behind the cornea: the eye is not buried there.** It is buried below: at the
fissure's lower edge (`height`/2 under the pupil: 12.4; 12.65 above `T`), with sizes interpolated
linearly between stations 5 and 6 (7.1's form is the item's reading), the column's front at `x_e`
is 89.5; 84.1 deep, against the cornea there less `c_lid`, 84.9; 79.7: **4.6; 4.4 mm in front**.
One convex section cannot hold the cheek bones' breadth at `y` = 0 and keep the fissure clear 12 mm
above: a face's orbit is concave, and a union of convex sections makes concavity only between
parts. **So the eyes are nodes and numbers only on the body** (decision 3: below the grid in any
case, section 7), and on the head study part they need **text item O (the orbit)**: either the face
split into a middle column and two cheek-bone parts (the concavity then a crease between parts),
or carving (G1); it is written and reviewed before the eyes are built anywhere.

**The head's own stations** change in one place: "under the skull" (t 0), the estimate that made
the ledge, is set from the neck's measured girth at the ear's height and checked against
`neck_circumference` (held) and `neck_circumference_base` (out by +5.9% today).

**Landmarks as nodes** (each with the dimensions it serves, `serves`; the names are those build
item 5 emits, the lead's decision on review 14): `head.face.glabella` (a `Place`, forward ray at
`y_G`: `head_length`), `head.face.sellion` (forward ray at `y_S`: `menton_sellion_length`),
`head.face.subnasale`, `head.mouth.stomion` (forward rays), `head.face.menton` (a downward ray at
`x` = 0, `f = f_M`: `menton_sellion_length`, the chin arc), `head.face.tragion_l` (side ray at
`T`: the chin arc; O1), `head.face.zygion_l` (side ray at `y_Zy`, target the face group's parts:
`bizygomatic_breadth`), `head.jaw.gonion_l` and `head.chin.pogonion` (`Extreme`: the jaw part's
extreme out and down; the chin's extreme forward); each `_l` with its `_r`. The pronasale is the
nose's `head.nose.tip` (section 5). When the head is built these nodes keep their names and
change from numbers only to placed; no landmark is made twice.

**What judges it** (read on the field by nodes, `ambitus`, the arc instrument and the extremum
instrument, and on the mesh by `homo::measure`, as the body's marks are): **held** at the brief's
tolerances: the head's height, the vertex node to the menton node (1%, against `y_V − y_M`);
`menton_sellion_length` (1%, the straight distance between the two nodes); `bizygomatic_breadth`
(1%, between the two zygion nodes); the skull's three, unchanged; `neck_circumference`.
(`menton_sellion_length` is met only when its nodes' intervals lie within 1%: precondition 5 of
the build list, section 9.) **References**, pinned as readings: the chin arc (until item F; it is
also O1's check), the three facial depths, the bigonial breadth, subnasale to menton, the glabella
above the sellion, the sellion as the deepest point, the built gnathion. The submandibular arc is
not defined and not held (section 8). **Required of the build:** the head's half breadth at the
tragion's height is `w_t` (O1, section 4), the tragion node's reading against it reported. **Derived:** every height and
depth above, the menton, station 6's breadth. **Assumed:** A1, A2, A3, A5. **The engine's own:**
`f_c`, `r_ch`, `b_chin`, `r_go`, `f_go`, the gonion's height rule, the end sizes, `c_lid`, the
squareness, `g_skull`.

**The gauges are redefined** (build item 10). The bizygomatic gauge is today the greatest breadth at
the tragion's level (`homo.rs:1401`); once the ears enter the field it would read across them
(about +37%), so it becomes the distance between the two zygion nodes, whose rays meet only the
face group's parts. The head-height gauge stops "until girth 1.1 × neck" (`homo.rs:1397`) and may
stop at the jaw's angle; it becomes the vertex node's height less the menton node's.

### 5. The face's features as numbers at nodes

Each feature: its parent node, its numbers (unit metres unless said; every range the engine's own),
the part kinds that build it in the one field, and the nodes that measure it. "Scaled" names the
corpus dimension of section 3's rule. Defaults are the man's then the woman's. What a feature's
points are read by: `surface` is `node.surface` along the point's ray, `extreme` the extremum
instrument (section 8), `ambitus` the field instrument at a station. A filed source's id on a
number is its file's stem and table (`B1-face-measurements.table2`; the node type's id grammar has
no `#`); a scaled number carries beside it the file's own value (`<name>_filed`) and the scale
(`<name>_scale`); and every placement these tables do not give (the nose's tip at 0.15 of its
length, the mouth's corners 10 mm back, the gonion's depth and the rest: `homo::facies`'s module
doc lists them) is a number of the engine's own on the node it places.

**Eyes** (`head.eye_l`, twin `eye_r`; parent `head.face.sellion`). Points: `pupil` (the cornea's apex,
`extreme` of the eyeball forward), `inner`, `outer` (the fissure's corners, `extreme` along the
crease between the lids), `upper`, `lower` (the lids' edges at the pupil's `x`, `surface`).

| Number | Range | Default | Source | Measured as |
|---|---|---|---|---|
| `spacing` | 0.040 to 0.110 | 0.0640; 0.0617 | corpus `interpupillary_breadth` (stored in millimetres since item 2) | the two `pupil` nodes' distance |
| `drop` (pupil below the sellion) | −0.020 to 0.060 | 0 | A1 | the `pupil` node's height less the sellion node's |
| `radius` (the eyeball) | 0.008 to 0.030 | 0.0120; 0.0117 | B9 section 3 (axial length 24.02; 23.44, adults 40 to 80), not scaled | the part's own radius (a check of the part) |
| `set` (pupil behind the sellion's depth) | −0.005 to 0.030 | 0.012 | the engine's own estimate | the `pupil` node's depth less the sellion node's |
| `opening` (fissure, inner to outer) | 0.015 to 0.060 | 0.0286; 0.0277 | B1 Table 3, not scaled (no corpus dimension is measured alike in that source) | `inner` to `outer` |
| `height` (fissure, lid to lid) | 0.002 to 0.040 | 0.35 `opening` | the engine's own estimate | `upper` to `lower` |
| `tilt` (degrees, inner to outer, from level) | −15 to 25 | 4 | the engine's own estimate | the angle of `inner` to `outer` in the front view |

**Where the pupil lies in its fissure** (it was undefined): at the fissure's middle (the engine's
own rule). Then the intercanthal breadth is `spacing − opening` = 35.4; 34.0, against the 3D Facial
Norms' 33.0; 31.25 (B1 Table 3): pinned as a reference; the two sources' populations differ, and
the corpus's spacing and the source's fissure are kept. **The fissure lies on the eyeball** (a
validity relation of the human plan, the engine's own): `opening` ≤ 1.3 × 2 `radius` (the realistic
fissure is 1.19 times the ball's diameter: 28.6 against 24.0) and `height` ≤ 2 `radius`. **Each
fissure on its own side** (a validity relation, the engine's own): the inner corner is nearer the
middle than the outer and on its own side of the midline,
`spacing`/2 − (`opening`/2) cos `tilt` > 0 (spacing 0.040 with opening 0.060 would put the inner
corner 9.9 mm across the middle).

Built of: the eyeball, a `Swell` (a sphere) on the head bone; the lids, two flattened swells (upper
and lower) wrapping it, meeting at the corners. **Not built on the body or on a study part until
text item O (the orbit) is reviewed** (section 4: the face covers the fissure's lower part by
4.4 to 4.6 mm). Check on the filed numbers: intercanthal 33.0 plus two fissures 57.2 is 90.2
against the outercanthal 88.9 (B1 Table 3): the source is consistent within 1.5%.

**Nose** (`head.nose`; parent `head.face.sellion`). Points: `root` (the sellion), `tip` (pronasale, a
`Place` serving the nose's projection, `surface` forward at its height), `base` (subnasale),
`ala_l`, `ala_r` (`extreme` across).

| Number | Range | Default | Source | Measured as |
|---|---|---|---|---|
| `length` (sellion to subnasale, in height; drives section 4's N) | 0.020 to 0.080 | 0.0520; 0.0482 | B1 Table 2 (NIOSH), not scaled (loading 0.19) | heights of `root` and `base` |
| `projection` (subnasale to tip, forward) | **0** to 0.040 | 0.0211; 0.0198 | B1 Table 2, not scaled (loading 0.11) | depths of `tip` and `base` |
| `breadth` (ala to ala) | 0.010 to 0.060 | 0.0364; 0.0329 | B1 Table 2, scaled by `bizygomatic_breadth` (loading 0.30) | `ala_l` to `ala_r` |
| `root` (breadth at the nasal root) | 0.008 to 0.030 | 0.0166; 0.0163 | B1 Table 2, not scaled (loading 0.20) | the nose part's breadth at the sellion (`ambitus`) |

`projection`'s range now starts at 0 (the pixel style needs it): at 0 the nose part is not built
and its points are read on the face. Reference, not a number: the bridge, `root` to `tip` (B1
Table 3, n to prn, 49.8; 47.3). Built of: a bone `nose` from inside the face at the root to the
tip, sections root, mid-bridge and tip; two swells for the alae. Nostrils need carving (G1) and
are left out.

**Mouth** (`head.mouth`; parent `head.face.subnasale`). Points: `stomion` (the landmark of section 4),
`corner_l`, `corner_r` (`extreme` along the lips' crease), `upper_mid` (labrale superius),
`lower_mid` (labrale inferius), `sublabiale` (`surface` forward at their heights).

| Number | Range | Default | Source | Measured as |
|---|---|---|---|---|
| `breadth` (corner to corner) | 0.020 to 0.080 | 0.0508; 0.0475 | B1 Table 2, scaled by `bizygomatic_breadth` (mean r 0.33) | `corner_l` to `corner_r` |
| `upper` (subnasale to stomion; drives U) | 0.008 to 0.035 | 0.0213; 0.0196 | B1 Table 3, scaled (section 4) | heights of `head.face.subnasale` and `stomion` |
| `lower` (stomion to sublabiale) | 0.008 to 0.035 | 0.0185; 0.0169 | B1 Table 3, scaled likewise | `stomion` to `sublabiale` |
| `red_upper`, `red_lower` (vermilion) | 0 to 0.020 | 0.0076, 0.0090; 0.0076, 0.0089 | B1 Table 3 (no sex difference, d 0.05), not scaled | `upper_mid` and `lower_mid` to `stomion` |
| `upper_protrusion`, `lower_protrusion` (each lip's middle in front of the line from the subnasale to the pogonion) | −0.010 to 0.015 | 0.0039, 0.0024; 0.0028, 0.0021 | Celebi 2013 (B10 1.1), by sex, not scaled; his range by the rule beside it | perpendicular distances of `upper_mid` and `lower_mid` from that line (section 11, "The lips in depth", M1) |
| `sulcus_depth` (the sublabiale behind the line from the lower lip to the pogonion) | 0 to 0.015 | 0.0054; 0.0059 | Celebi 2013 likewise | `sublabiale`'s distance from that line (M2) |
| `cleft_depth` (the stomion behind the rearmost lip's middle; drives the stomion's depth) | 0 to 0.006 | 0.0012 | the engine's own | depths of `stomion` and the rearmost of `upper_mid`, `lower_mid` (M3) |
| `open` (the lips' gap) | 0 to 0.030 | 0 | the lead's choice (a closed mouth) | refused above 0 until carving exists (G1) |

Built of: each lip a short bone from corner to corner (its ends inside the face, sections thicker
at the middle); the line between them is where the two lips' values meet.

**Ears** (`head.ear_l`, twin; parent `head.face.tragion_l`). Points: `top` (superaurale), `bottom`
(subaurale), `front`, `back` (each `extreme` of the ear part), `rim` (the helix's farthest point off
the head, `extreme` along the side ray).

| Number | Range | Default | Source | Measured as |
|---|---|---|---|---|
| `length` | 0.030 to 0.090 | 0.0642; 0.0594 | corpus `ear_length` | `top` to `bottom` |
| `breadth` | 0.015 to 0.050 | 0.0361; 0.0332 | corpus `ear_breadth` | `front` to `back` |
| `protrusion` | 0.005 to 0.040 | 0.0232; 0.0204 | corpus `ear_protrusion` | `rim` from the skull's surface along its side ray |
| `tilt` (degrees back from vertical) | −10 to 35 | 15 | the engine's own estimate | `bottom` to `top` in the side view |
| `thickness` | 0.002 to 0.015 | 0.006 | the engine's own estimate | the ear part's least half size, doubled (a check of the part) |

Built of: a bone `ear_l` from lobe to top, flat sections (breadth by thickness), set off the skull
by `protrusion` with a `Form` offset; joined at the tragion; a plate (the lead's choice). Its folds
(helix, concha) need carving and a fine grid: left out.

**Jaw** (`head.jaw`; parent `head.face.menton`): `breadth` (bigonial, 0.080 to 0.160, default 0.1197;
0.1090, NIOSH scaled by section 3's rule as section 4 says, 54.5 × 2; measured as `gonion_l` to `gonion_r`, both `extreme`).
**Brow** (`head.brow_l`, twin; parent `head.face.glabella`; points `inner`, `peak`, `outer`, each
`extreme` of the brow part, and `orbit`, a `Place` (since BR7, section 11's "The brow's own
rule")): `ridge` (how far it stands over the eye, 0 to 0.025, default 0.012; measured as `peak`'s
depth less the sellion's less 12, `behind_sellion`), `drop` (−0.005 to 0.005, default 0; `peak`'s
height is the glabella's less `drop`; it replaced `height`, "above the pupil, 0.010 to 0.050,
default 0.025", at BR7), `length` (0.020 to 0.070, default 1.6 `opening`; `inner` to `outer`):
**the engine's own estimates**; and two measured numbers, each with its human range attached
(BR5): `orbit_height` (`orbit`'s height above `T`, Scarlat 2026's orbit height, 0.0332; 0.0328,
0.026 to 0.040; B11 section 14) and `rim_back` (`outer`'s depth behind the sellion, Young 1993's
lateral orbital rim line, 0.03299; 0.02956, 0.018 to 0.044; B11 section 15). NIOSH's minimum
frontal breadth (B1 Table 2) bounds the temples. Built of: a swell.
**Cheek** (`head.cheek_l`, twin; parent `head.face.zygion_l`; point `apex`, `extreme` of the cheek part
forward): `prominence` (0 to 0.020, default 0.008; `apex`'s depth less the face column's front at
the same point, read by `node.surface` on the column alone) and `drop` (below the pupil, 0.010 to
0.050, default 0.025; heights of `apex` and the pupil): estimates. A swell.
**Chin** (`head.chin`; parent `head.face.menton`; points `pogonion` (`extreme` forward), `side_l`,
`side_r` (`extreme` across)): `breadth` (0.010 to 0.060, default 2 `b_chin` = 0.30 of the jaw's
`breadth`, the engine's own; drives `b_chin`; measured `side_l` to `side_r`), and the reading
`forward_of_glabella` (P18: the pogonion in front of the glabella's vertical, the engine's own, a
reported reading that drives nothing and refuses nothing, with Celebi's mean, the rule's range and
the count of his SDs beside it; section 11, C2 of "The chin against Celebi"). The chin's old
`forward` (the pogonion against the stomion's depth) is no number of the plan since the lips were
built. The chin part is section 4's.

**The join width (gap G2).** A person joins every part at the body's width, `smooth` = 0.02 m
(`homo::SHAPING`). The join acts on the parts' **values**, and a part's value reads its distance
short by up to its ratio (7.3 (4); the parts' divisors run from 1 to about 6, review 8), so a fill
of `k/4` in values is a metric fill between `k/4` and that ratio times `k/4` (this text's reading
of 7.3 (4); review 10 wrote "between `k/24` and `k/4`"; G2's text, DISTANCE_FIELDS 7.16 (b),
settled it as this text's reading, from 7.3's statement; either way every crease named below is
filled). At a crease where `n` parts meet the
fill reaches `(k/2)(1 − 1/n)` in values, and up to `K` where groups meet (7.9 (4), 7.8 (6)). A
lid's crease, the lip line, the alar groove and the nasolabial fold are each under 5 mm deep, so
**at the body's width every one of them is filled**. The face's parts need their own, smaller
width (the engine's estimate: `w_f` = 3 mm among them, the body's width where the face group meets
the head and neck). `caro` has groups (7.8, 7.9: `G = J_K(V_g)`), but a group's width there comes
from a joint's bend, never a stated constant. **G2: a group of a stated metric width `w`**, written
as DISTANCE_FIELDS 7.16 and reviewed as text before it is coded. It must give two bounds **in
metres**: the fill at most `w/4`, and no fill where the parts' metric distances differ by `w` or
more (joining at a value width of `w` over the larger ratio gives the first). **Both follow, for
the group's own solid** (DISTANCE_FIELDS 7.16 (c), M1 and M2, PROVED: M2 from Lemma 2's right
side); this text said before that the second "does not follow" and that 7.16 "must define the join
so that it holds", which 7.16 (c) overtakes. On the body M2 holds only outside the border's band
(7.16 (c′)), since a part outside the group joins at the body's width in values. It must keep the
join 1-Lipschitz (7.9 holds for every fixed `k > 0`) and the cull's reach (the reach uses the
body's width, the larger), and count its slack. Section 4's menton rests on M1 within the face
group and on 7.16 (e) 3 and (e) 5 across the groups (section 4, "The menton is the chin's").

**G1: carving** (a part that removes: a smooth `max(F, −C)`), for nostrils, an open mouth, a deep
socket and the ear's folds. Also 1-Lipschitz, but it needs its own cull rule (a carve only raises
values, so a point beyond its reach is unchanged), a fourth label in `cujus` (a surface that is
the carver's) and its slack counted. **It moves up**: the eyes need it or the face split (text item
O, section 4) before they are built anywhere; it is written as text after G2.

**Three styles are three sets of the same numbers at the same nodes.** The values are **the lead's
illustrative choices, not measured, open to the owner**: what a style changes, shown by value.
Every value lies in its number's range (ranges extended where said) and passes the validity
relations, so a style is validated exactly as a realistic face is; what a style's face is **held
to** is asked against got only, since no corpus describes it. The realistic column is the man's
defaults. Two numbers of the whole head belong to a style and are now numbers of the plan's
`head` feature: `scale` (0.5 to 2.0, default 1, the engine's own range; every head and face
dimension, corpus and feature, is multiplied by it about `T`; measured as the head-height gauge
over `y_V − y_M`) and `join` (the face group's `w`, 0.001 to 0.020, default 0.003; a check of the
part).

| Number | Realistic | Anime, large-eyed | Anime, restrained |
|---|---|---|---|
| head `scale` | 1 | 1.25 | 1.10 |
| head `join` | 0.003 | 0.006 | 0.004 |
| eye `radius` | 0.0120 | 0.020 | 0.014 |
| eye `opening` | 0.0286 | 0.050 | 0.036 |
| eye `height` | 0.010 | 0.035 | 0.016 |
| eye `drop` | 0 | 0.030 | 0.012 |
| eye `spacing` | 0.064 | 0.080 | 0.070 |
| eye `set` | 0.012 | 0 | 0.006 |
| nose `projection` | 0.0211 | 0.004 | 0.010 |
| nose `breadth` | 0.0364 | 0.012 | 0.022 |
| mouth `breadth` | 0.0508 | 0.030 | 0.040 |
| mouth `red_upper` | 0.0076 | 0.001 | 0.003 |
| chin `breadth` | 0.036 | 0.016 | 0.026 |
| jaw `breadth` | 0.1196 | 0.090 | 0.104 |
| brow `ridge` | 0.012 | 0 | 0.004 |

(The fissure on the ball: large-eyed 0.050 ≤ 1.3 × 0.040 and 0.035 ≤ 0.040; restrained 0.036 ≤
1.3 × 0.028 and 0.016 ≤ 0.028; realistic 0.0286 ≤ 1.3 × 0.024. The two balls of the large-eyed
style, 0.080 apart with radius 0.020, leave 0.040 between them.)

**2D pixel** is the same numbers read at a sprite's pixel size. The sprite baker keeps each node's
pixel (NERVUS 3, "3D and flat alike"); for a pixel face what is read is **the nodes' projected
pixels in the baker's cell**, and the check is that each feature's defining nodes fall on distinct
pixels: `eye_l.pupil` and `eye_r.pupil` at least two pixels apart, `head.mouth.stomion` at least one
pixel under the eyes, and so on. Two nodes of a feature in one pixel are listed as **collapsed**.
At a 64-pixel stature a realistic man's pixel is about 27.4 mm (1,756 mm over 64): his head is 8.6
pixels high and his pupils 2.3 apart, so the realistic numbers collapse the nose and mouth into
one pixel. **The pixel style is a set of numbers in metres**, like the others; a pixel extent `p`
at head scale `s` is asked as `p × 27.4 mm / s` (the pixel size is the person's stature over 64,
the man's here):

| Number | Realistic (pixels) | Pixel style: aimed at | Asked (metres, `scale` 1.8) |
|---|---|---|---|
| head `scale` | 1 (head 8.6 px) | head about 16 px | 1.8 |
| eye `spacing` | 2.3 | 5 px | 0.076 |
| eye `opening` | 1.0 | 1 px | 0.0152 |
| eye `height` | 0.4 | 2 px | 0.0304 (with `radius` 0.016: 0.0304 ≤ 0.032) |
| eye `radius` | | | 0.016 |
| eye `drop` | 0 | 1 px | 0.0152 |
| nose `projection` | 0.8 | no pixel | 0 (the range's new floor) |
| mouth `breadth` | 1.9 | 3 px | 0.0457 |
| mouth `upper` | 0.8 | 2 px | 0.0304 |

How the face is drawn at that size (a mark at each node's pixel over the baked body, or the model
itself) is the baker's, not this section's; marks at nodes are not built and are named in build
item 29.

### 6. Fingers and toes

**Fingers** (the human plan's digit chains, section 2). Each hand gets five chains, as parts of
the one field (on a study hand now; on the body when the mesher can hold them, decision 3) and as
rig bones, one a joint (decision 2):

- index, middle, ring, little (`hand_l.index`, `.middle`, `.ring`, `.little`): three bones each,
  proximal, middle and distal phalanx, from the knuckle joint (MCP) through PIP and DIP to the tip;
- the thumb (`hand_l.thumb`): metacarpal (from its joint at the wrist's side), proximal, distal.

**Lengths (corrected, C5; each chain from Greiner's links, the lead's decision of 2026-12-08).**
Man; woman; millimetres; the median two: hand link `L` = 191.310; 179.346, `hand_breadth` 88.261;
78.154. The middle finger's MCP is **the frame's knuckle**, where the hand bone ends: 86.2/187.9 =
0.45875; 78.0/170.1 = 0.45856 of the hand link from the wrist (`body.rs:491`), `kb` = 87.765;
82.240. The other digits' MCPs lie behind the middle's by Greiner's metacarpal link differences
(index 7.8, ring 6.5, little 10.7 mm on the man; 8.5, 6.5, 10.2 on the woman), times `s`, the hand
link over Greiner's middle tip to wrist crease (19.45; 17.84 cm), **0.983601; 1.005305**. The MCPs
are placed as before; what changes is the chains.

**Each finger's chain is Greiner's own links, which do not depend on pose, times one factor for
the four fingers.** Write `S_d` for the digit's proximal + middle + distal links (A9 section 1 and
its section 2; the index's distal derived, section 12 flag (a)): 10.83, 10.96, 10.68, 8.63; 10.02,
10.03, 9.73, 7.78 cm (index, middle, ring, little). The factor is the middle's chain from the
frame's knuckle to the hand link's end over its scaled link sum:

  `c` = (`L` − `kb`) / (`s` × `S_middle`) = 103.546/107.803 = **0.960513**; 97.106/100.832 =
  **0.963051**.

Each chain is `c` × `s` × `S_d`, split by that digit's own links (each segment `c` × `s` × its
link, so the shares are A9 section 2's), and **the tip is the MCP plus the chain along the finger's
axis** (its turn, under "Rest pose" below). `c` is one number a sex on every body: `kb` and `s` are
fixed shares of `L` (the frame's ratio; `s`'s definition), so `c` = (1 − 86.2/187.9) × 19.45/10.96;
(1 − 78.0/170.1) × 17.84/10.03, and over review 4's grid of 4,476 bodies it is 0.9605129;
0.9630509 in f64 (a std-only program, the corpus's data file read as written). **In the engine it
holds to 1e-6, not to the seventh digit:** `Hand::of` reads the knuckle from the f32 `hand_l` bone,
which moves `c` by about 4e-7 (review 17's estimate: 0.96051261 to 0.96051327; 0.96305055 to
0.96305124), so no test pins `c` to more than six decimals.
**`c` is the engine's own: it carries the knuckle choice.** Greiner's rows end the middle's
metacarpal link at the proximal transverse palm crease (section 12, flag (c)), `s` × 8.46 =
83.213; `s` × 7.81 = 78.514 from the wrist, and the frame's knuckle lies **4.552; 3.726** beyond
it. Keeping the knuckle and the held hand link, the four chains give up that much between them in
one proportion, so each chain over the middle's is Greiner's link sums' ratio exactly (0.9881, 1,
0.9745, 0.7874; 0.9990, 1, 0.9701, 0.7757). Without the knuckle choice the factor would be (`L` −
83.213)/107.803 = 1.0027; (179.346 − 78.514)/100.832 = 1.0000: the rows' own closure (8.46 + 10.96 =
19.42 against the printed 19.45; 7.81 + 10.03 = 17.84 exactly).

**The first construction, withdrawn.** It put each tip at `L` times the digit's height share (A9
dimensions 11, 23, 35, 47 over 23: index 0.927, ring 0.928, little 0.749 on the man; 0.928, 0.925,
0.743 on the woman) and took the chain as that height less the MCP's distance. A height is the
perpendicular distance from the tip to the wrist-crease baseline in Greiner's photographed spread
hand (A9's definitions), so it is the digit's along-axis tip to wrist crease (dimensions 12, 24,
36, 48) times the cosine of the digit's angle in that hand (acos of height over tip to wrist
crease: 13.61°, 3.68°, 13.08°, 24.59°; 13.65°, 4.29°, 12.96°, 24.78°): **a height of a pose used
as a length**, while the engine spreads the fingers 6°. Its chains were 97.321, 103.546, 96.239,
66.070; 92.747, 97.106, 90.233, 61.188, that is 0.9136, 0.9605, 0.9161, 0.7784; 0.9207, 0.9631,
0.9225, 0.7823 of `s` × `S_d`. Each was short of `s` × `S_d` by 9.203, 4.257, 8.810, 18.814;
7.984, 3.726, 7.583, 17.025: 4.552; 3.726 on every finger from the knuckle choice (A), and the
rest, 4.652, −0.295, 4.258, 14.263; 4.258, 0.000, 3.858, 13.299, from the heights and from each
digit's rows' closure (B; the posture part alone, read with dimensions 12, 24, 36 and 48, is 4.75,
0, 4.35, 13.97 on the man: `s` × (tip to wrist crease − the middle's × the height share), the
index's 0.983601 × (185.2 − 180.371) = 4.750, where the investigator of 2026-12-08 gave 4.65 and
review 17 corrected it). The two readings of (B) differ on all four fingers by exactly that digit's
rows' closure times `s` (0.098, 0.295, 0.098, −0.295 mm on the man: the printed link sum against
the printed link, 0.01 to 0.03 cm a digit), and by nothing else. The little finger's chain was 0.810; 0.812
of what Greiner's proportions give it: relative to the middle 0.638; 0.630 against his 0.787;
0.776. Section 6's code followed that text to 0.01 mm, so the fault was the text's. (The text
before that ran the chain from `palm_length`, a landmark that is neither Greiner's nor the frame's
knuckle: its PIP lay about 155 mm from the wrist against Greiner's 139, or its tip 27 mm short.)

| Digit | MCP from the wrist (height); across | `S_d`, cm | `s` × `S_d` | **Chain, `c` × `s` × `S_d`** | **Proximal : middle : distal** | The first construction's chain |
|---|---|---|---|---|---|---|
| index (turn +6°) | 80.092, 32.903; 73.695, 29.295 | 10.83; 10.02 (distal derived) | 106.524; 100.732 | **102.318; 97.010** | 57.441 : 21.352 : 23.525; 54.701 : 20.428 : 21.880 | 97.321; 92.747 |
| middle (0°) | 87.765, 10.349; 82.240, 9.208 | 10.96; 10.03 | 107.803; 100.832 | **103.546; 97.106** | 51.773 : 24.942 : 26.831; 48.118 : 24.301 : 24.688 | the same |
| ring (−6°) | 81.371, −12.204; 75.705, −10.879 | 10.68; 9.73 | 105.049; 97.816 | **100.900; 94.202** | 49.978 : 22.958 : 27.965; 46.859 : 22.074 : 25.269 | 96.239; 90.233 |
| little (−6°) | 77.240, −34.758; 71.986, −30.967 | 8.63; 7.78 | 84.885; 78.213 | **81.533; 75.323** | 39.208 : 16.533 : 25.792; 36.596 : 15.781 : 22.945 | 66.070; 61.188 |

Every node of a finger, along its axis from its MCP, its height above the wrist (the MCP's plus the
along times cos of the turn), its across from the hand bone's axis (the MCP's plus the along times
sin of the turn, positive toward the thumb), and how far the height moved from the first
construction (man; woman):

| Node | Along from the MCP | Height above the wrist | Across | Height moved |
|---|---|---|---|---|
| index `pip` | 57.441; 54.701 | 137.219; 128.096 | 38.907; 35.013 | +2.790; +2.390 |
| index `dip` | 78.793; 75.129 | 158.454; 148.412 | 41.139; 37.149 | +3.827; +3.283 |
| index `nail` | 92.908; 88.257 | 172.491; 161.469 | 42.614; 38.521 | +4.513; +3.856 |
| index `tip` | 102.318; 97.010 | 181.850; 170.173 | 43.598; 39.436 | +4.970; +4.239 |
| middle `pip` | 51.773; 48.118 | 139.537; 130.357 | 10.349; 9.208 | 0 |
| middle `dip` | 76.715; 72.418 | 164.479; 154.658 | 10.349; 9.208 | 0 |
| middle `nail` | 92.813; 87.231 | 180.578; 169.471 | 10.349; 9.208 | 0 |
| middle `tip` | 103.546; 97.106 | 191.310; 179.346 | 10.349; 9.208 | 0 |
| ring `pip` | 49.978; 46.859 | 131.075; 122.308 | −17.428; −15.777 | +2.296; +1.964 |
| ring `dip` | 72.936; 68.933 | 153.907; 144.261 | −19.828; −18.085 | +3.351; +2.889 |
| ring `nail` | 89.715; 84.094 | 170.594; 159.339 | −21.582; −19.670 | +4.122; +3.524 |
| ring `tip` | 100.900; 94.202 | 181.719; 169.391 | −22.751; −20.726 | +4.636; +3.947 |
| little `pip` | 39.208; 36.596 | 116.233; 108.382 | −38.856; −34.792 | +7.395; +6.830 |
| little `dip` | 55.741; 52.377 | 132.676; 124.076 | −40.584; −36.442 | +10.513; +9.775 |
| little `nail` | 71.216; 66.145 | 148.066; 137.768 | −42.202; −37.881 | +13.432; +12.344 |
| little `tip` | 81.533; 75.323 | 158.326; 146.896 | −43.280; −38.840 | +15.378; +14.057 |

(The `nail` is 0.6 of the distal past the `dip`, as before; its `length` number, 0.5 of the distal,
becomes 11.762, 13.416, 13.982, 12.896; 10.940, 12.344, 12.634, 11.473, from 11.188, 13.416,
13.336, 10.450; 10.460, 12.344, 12.102, 9.320.) **The tips' share heights are comparisons only**:
`L` × the height share is 177.413, 191.310, 177.610, 143.310; 166.442, 179.346, 165.938, 133.174
(the lead's figures, 181.8 against 177.4, 181.7 against 177.6, 158.3 against 143.3, confirmed), and
the tips now lie 4.437, 0, 4.109, 15.016; 3.731, 0, 3.453, 13.722 above them, because the engine's
6° spread is narrower than Greiner's photographed one (`fabrica.12.pose`). The figures are from
the program `fingers.rs` (std only; the corpus's data file read as written; `kb` as the frame's
ratio in f64: the frame's f32 bone may differ in the fourth decimal).

**In code** (`manus.rs`, `Hand::of`, the closure `finger`; the coder's item, not this text's):
- before the closure, once: `let factor = (link - knuckle) / (scale * cm(PROXIMAL[row][1] +
  MEDIAL[row][1] + DISTAL[row][1]));`, kept as a new field `Hand::factor`;
- old `let tip_from_wrist = base + link * HEIGHT[row][d] / HEIGHT[row][1];` and `let length =
  tip_from_wrist - from_wrist;` become, after `links` and `sum`, `let length = factor * scale *
  cm(sum);` and `let tip_from_wrist = from_wrist + length * cos(TURN[d]);` (cos by
  `dmath::sin_cos_deg`, as `check` reads it);
- `segments` stays `links.map(|l| length * l / sum)` (now `factor * scale * cm(l)`), the `unsplit`
  fault as it is;
- the seeded fault `tip_from_knuckle` reads nothing any more and is replaced by `factor_from_wrist`
  (`c` taken as `L`/(`s` × `S_middle`), 1.7746; 1.7787: the index's tip at 268.1; 251.9 mm, against
`hand_length` 193.277; 181.083), which
  "tip within the hand's length" refuses on the index, as the old fault was;
- one relation is added, a construction check as "segments sum to the chain" is: **"chains in
  Greiner's proportions"**, |`length_d` × `S_middle` − `length_middle` × `S_d`| ≤ 1e-12 ×
  `length_middle` × `S_middle`, refused by name, where each `S_d` is the digit's link sum read
  through `distal()` (so the index's is its derived distal, 2.49 cm on the man and 10.02 − 5.65 −
  2.11 = 2.26 cm on the woman, never a printed row it lacks); a second new fault,
  `length_from_height` (the first construction), is refused by it on the index;
- `Finger::tip_from_wrist`'s doc becomes "the tip's height above the wrist: `from_wrist` + `length`
  cos `turn` (derived)", `length`'s "MCP to tip: `factor` × `scale` × the digit's link sum".

**What each number's source label is now** (on the finger's `mcp` unless said): `from_wrist`
unchanged (the corpus's on the middle, filed on the others); **`chain_factor`, new**: `c`, the
engine's own, a ratio, no source range (as the chain's `scale` has none), the same on the four;
**`length`** stays labelled filed (B10's id, Greiner's sample) and now reads "Greiner's link sum,
times the two factors shown beside it": `scale` (`s`, the corpus's, on the chain) and
`chain_factor` (`c`, the engine's), so the printed sum is recovered as `length`/(`s` × `c`); the
segments `proximal`, `medial`, `distal` likewise (each Greiner's link × `s` × `c`, beside its
`*_filed` as printed), as the thumb's segments are `s` × a printed spacing and labelled filed;
**`tip_from_wrist`** becomes a derived place, labelled the engine's own because it depends on the
engine's pose, the 6° turn (unresolved, `fabrica.12.pose`): `length` and the segments carry `c`
too and stay filed, since each is a filed sum shown beside its two factors, while the tip is a
place no source gives in this pose; and **the filed height goes to a comparison record** on it (`Compared`: B10's id,
Greiner's sample, reads `L` × the height share in metres, the note "Greiner's tip height over the
middle's, times L: a height in his spread hand, not a length"); `height_filed` stays as printed.
The nail's `length` stays the engine's own (0.5 of the distal), its value as above.

The woman's middle: 48.118 : 24.301 : 24.688 (97.106), unchanged by the correction; her middle PIP
at 82.240 + 48.118 = 130.357 mm, the man's at 139.537 against Greiner's 139.4 as printed (8.46 +
5.48 cm; 137.114 at his scale: "Nodes", below, says what the difference is). The thumb
is placed in section 12, "The thumb, placed" (its links as spacings along one measured axis,
flag (b)). **Greiner and
the corpus disagree on the palm** (A9, "Sources disagree": different landmarks); the frame's
knuckle and the corpus's hand link are kept, so the hand's held length does not move. **The
frame's knuckle gives the knuckle row's place along the hand; across, the four centres are spread
evenly over `hand_breadth`, centred on the hand bone** (the first at `B`/2 less half the index's
PIP breadth, the last at −`B`/2 plus half the little's, the two between at even steps: the engine's
own). That puts the middle's MCP 10.35; 9.21 mm toward the thumb on the median two (8.64 to 12.52;
7.95 to 10.89 over review 4's grid of 4,476 bodies), off the frame's knuckle across. The row is
centred because the palm is (`homo.rs`'s knuckles station is centred on the bone, its breadth the
hand's): with the middle on the bone's axis the little finger's knuckle centre would lie past the
palm's edge on every one of the 4,476 bodies (−45.11 against −44.13; −40.18 against −39.08 on the
median two). Labelled the engine's own, to be revisited with the rig's item (27) and with any
source that places the metacarpal heads across (section 12, "The thumb, placed", reading (b)). The
relation stays "knuckle within `hand_breadth`/2".

**Sections.** At PIP and DIP: breadth from Greiner (index PIP 2.30, DIP 2.01 cm on the man, and so
for each), scaled by `hand_breadth`; **thickness derived** from Greiner's circumference at the same
joint and that breadth, as `homo` already derives a palm's depth from a breadth and a girth
(`other_half`: an ellipse). The tip: the distal's least half size, so its cap ends at the `tip`
node, the MCP plus the chain (`homo.rs:860`'s rule; the tip is no longer a measured height, "Lengths"
above). The thickness is derived in section 12, "The fingers' thickness,
derived" (item `fabrica.12.thickness`: the depth of the ellipse of each joint's breadth and girth,
at nine joints; owed in code until built). **Rest pose:** straight, each finger's axis at the engine's own 6 degrees
from the middle's, **unresolved** (item `fabrica.12.pose`: Greiner's rows read the thumb's way give
a wider spread; section 12, reading (d)); the thumb at 43.21; 42.38 degrees from the hand's axis in
the palm's plane, the engine's frame convention read from two measured rows (section 12, "The
thumb, placed"; the first text's 40 degrees from the index is withdrawn as a convention choice). The
rest pose so mixes the survey's thumb convention with an unsurveyed finger spread until
`fabrica.12.pose` is resolved. Straight joints are the case the skin's widths are read in (the
knee's).

**Nodes:** each joint (`hand_l.index.mcp`, `.pip`, `.dip`: `Place`, since the plan takes only
`Place` or `Extreme` as a child), each `tip` (`extreme` of the
distal along the finger), each `nail` (a fifth node of the digit, hanging from its `tip`; the nodes
view draws a tip-to-nail link; a `Place` on the distal's back at t 0.6, numbers `width` 0.8
of the DIP breadth and `length` 0.5 of the distal link: the engine's own estimates until R9-B2's S4
tables are read; "no defined measure yet" for both, since a nail's relief is under any grid), and
the webs (`hand_l.web.1` to `.4`: the emitter's names have three words; `extreme` of the crease between two proximal phalanges toward
the wrist, at Greiner's crotch heights as shares of the middle finger's height, 0.356, 0.569,
0.566, 0.498 on the man). A web's place reads the crotch's share of `L` (its height) and the two
fingers' axes at that height (each from its MCP's height and across and its turn); web 1 reads the
index's MCP, across, PIP breadth and turn and the thumb's numbers. **No web reads a finger's
length**, so the correction of 2026-12-08 ("Lengths") moves none: webs 2 to 4 stay at 108.813,
108.320, 95.212; 101.317, 101.115, 88.615 above the wrist, each below the lower PIP of its two
fingers (137.219, 131.075, 116.233; 128.096, 122.308, 108.382), and web 1 at 68.107; 63.311.

**What the finger's nodes are (a reader's note, 2026-12-08).** A finger's `pip`, `dip` and `tip`
are **Greiner's link points**: his estimates, from photographs, of the joints' centres, and the
skin of the fingertip (A9's definitions: "joint-centre-to-joint-centre approximations from
photographed landmarks, not bone lengths"). They are neither the skin's creases nor the bones' joint
centres. His distal link runs to the fingertip's skin and **is longer than his middle link on all
four fingers in both sexes**: index 2.49 (derived) against 2.26, middle 2.84 against 2.64, ring
2.96 against 2.43, little 2.73 against 1.75; 2.26 against 2.11, 2.55 against 2.51, 2.61 against
2.28, 2.37 against 1.63 cm. X-rays of the bones run the other way, proximal > middle > distal:
research file A6, Table A6-3 (Buryanov and Kotiuk 2010, 66 adults, sexes pooled, interarticular
lengths; licensed non-commercial, so **a comparison only**, never a number's source) gives 39.78 >
22.38 > 15.82, 44.63 > 26.33 > 17.40, 41.37 > 25.65 > 17.30, 32.74 > 18.11 > 15.96 mm, with 3.84,
3.95, 3.95, 3.73 mm of soft tissue beyond the distal phalanx (request 11 asks why the two differ).
The finger's **`mcp` is the frame's knuckle**, 4.552; 3.726 beyond Greiner's scaled palm crease
(his metacarpal link's end, section 12 flag (c)), not his landmark. **So the proportional split
puts the middle finger's PIP and DIP 2.423 and 1.398; 1.880 and 0.947 beyond Greiner's scaled
places** (139.537 against `s` × (8.46 + 5.48) = 137.114, 164.479 against `s` × 16.58 = 163.081;
130.357 against 128.478, 154.658 against 153.711): the knuckle's 4.552; 3.726 less (1 − `c`) of
the scaled links up to that joint (4.552 − 0.039487 × 53.901 = 2.423 at the PIP).

**What else the correction of 2026-12-08 moves, and what it does not.** Checked on the median two
against every relation of `Hand::check` (the figures above; `L`, `kb` and `s` are shares of `L`, so
each margin below but the first is one share a sex, least on the grid's shortest hand):
- "tip within the hand's length": `hand_length` − the tip's height is 11.428, 1.967, 11.558,
  34.951; 10.910, 1.736, 11.691, 34.187 (index, middle, ring, little). Least over review 4's grid
  (the grid's own `hand_length`, which is not a fixed share of `L`): 8.778, 1.670, 8.876, 26.450;
  8.442, 1.503, 9.034, 26.050. The middle's is unchanged and the closest; **none comes within 1
  mm**, and none fails.
- "links positive": the least segment, the little's middle, 16.533; 15.781 (12.421; 11.938 over the
  grid). "Segments sum to the chain" and "tip beyond the knuckle" hold by construction.
- "knuckle within the hand's breadth", web 1's three checks (webs 2 to 4 carry no relation), "the thumb's base within the
  hand's breadth" and the thumb's own: unchanged (none reads a finger's length), so the grid test's
  pins (the thumb's base: 28.20, 42.09, −3.09, 12.27, −13.97, 2.71; 24.85, 38.68, −1.59, 10.37,
  −11.35, 1.75) stand.
- "the thumb's tip below the index's PIP": 38.361; 34.743 to spare (35.571; 32.353 before), least
  28.819; 26.282 over the grid. It is now implied on every body by "the chain reaches the tip's
  height", and its old seed `TipHigh` no longer reaches it: "The thumb, placed", part 8, says what
  replaces the seed.
- No finger crosses or touches another at the 6° spread (the axes are unchanged): the least gap,
  ring to little, which run parallel, is 3.06; 3.23 at the PIP and 5.37; 5.40 at the DIP;
  index to middle 6.28; 6.48 and middle to ring 6.29; 6.40 at the lower PIP (review 17, each
  tilted strip's half breadth taken horizontally).
- Section 7's finger rows read breadths and depths, and "The fingers' thickness, derived" reads no
  segment length: neither moves. The gaps between fingers at a given height do not move (the axes
  are as before); the little finger's gap to the ring now runs 15.4; 14.1 mm farther toward the tip.
- **The coder's tests that pin the first construction** (`manus/tests.rs`): `rows_hold` (each tip
  as `L` × the share, each segment from it), `the_middle_finger_is_section_6s_table` (the ring's and
  little's tips 177.5 and 143.3, now 181.719 and 158.326), `each_relation_refuses_by_name` (the
  fault `tip_from_knuckle`, replaced as "In code" says, and the thumb's `TipHigh` row, replaced as
  "The thumb, placed", part 8, says), and **`the_turn_the_webs_and_the_nails_are_held_on_the_nodes`**
  (about line 443: it works each length out the old way, `link` × the height share less
  `from_wrist`, and holds the emitted tip's across to `across` + `length` × sin `turn` within 1e-6
  m). Its tips' across move from 43.076, 10.349, −22.264, −41.664 to 43.598, 10.349, −22.751,
  −43.280; from 38.990, 9.208, −20.311, −37.363 to 39.436, 9.208, −20.726, −38.840 mm (index,
  middle, ring, little; review 17's program, the before figures as its new across less the
  height moved times tan 6°); it is to read `length` from the hand, as built. The grid test (`homo_bodies.rs`,
  ignored) asks no refusal over the 4,476 bodies: computed above, none.
- **Pictures:** a nodes view of the hand taken before this correction shows the old tips (the
  little finger 15.4 mm short); build item 30's close-ups and any nodes-view check of the hand are
  taken after the coder's change.

**Decisions, as taken by the lead (2026-12-08), on the fingers' lengths.**
- Each finger's chain comes from Greiner's links, which do not depend on pose: `c` × `s` × the
  digit's link sum, split by its links as before.
- The held hand link `L` and the frame's knuckle are both kept, by one factor for the four fingers,
  `c` = (`L` − `kb`)/(`s` × the middle's link sum): 0.960513; 0.963051, the engine's own, shown on
  each finger's `mcp` as `chain_factor`.
- The MCPs are placed as before; the tip is the MCP plus the chain along the finger's axis.
- The height shares are comparisons only (a `Compared` record on `tip_from_wrist`).
- The 6° spread and the knuckle row centred on the bone stay as decided (`fabrica.12.pose`,
  section 12 reading (b)).
- `tip_from_wrist` is the engine's own, with the filed height in a `Compared` record on it, for the
  reason "What each number's source label is now" gives (it depends on the 6° pose).
- The relation "chains in Greiner's proportions" (each `S_d` through `distal()`) and the faults
  `factor_from_wrist` and `length_from_height` are taken as "In code" states them (review 17
  checked both faults refused and every other seed kept).
- `c` shortens every finger by the same 3.95%; 3.69% of its scaled link sum (the middle's PIP
  2.423; 1.880 beyond Greiner's scaled place), accepted until the rig's item 27 decides the
  knuckle: a finger's `mcp` at Greiner's crease would keep `c` at 1.0027; 1.0000, and that is a
  change of the frame's knuckle, not this text's. Along its axis the little finger then ends 1.50;
  1.04 mm past `s` × Greiner's dimension 48 (wrist crease to tip), the knuckle's shift and the
  rows' closure together; accepted with it.
- At the 6° spread no finger crosses or touches another (least gap ring to little 3.06; 3.23 at
  the PIP, 5.37; 5.40 at the DIP).
- The two readings of the first construction's (B) are one, the investigator's index figure
  corrected to 4.75: they differ by exactly the rows' closure on all four fingers (above).

**Left for later items:** the knuckle's place (rig item 27) and the spread (`fabrica.12.pose`); nothing else
of the fingers' lengths. The rig's joint centres are build item 27's, not these
nodes'; a bone pivoting at a `pip` would pose the finger about Greiner's photographed point.

**Toes** (`foot_l.hallux`, `.toe_2` to `.toe_5`). **Placed in section 12, "The toes, placed"**,
which replaces this paragraph's first text (the hallux from `foot_length − ball_of_foot_length`,
the fifth from Parham's outside ball, the tips of toes 2 to 4 on an arc, toes 4 and 5 at 0.8 and 0.7
of toe 3's breadth, nodes `base`, `tip`, `nail`): the tips are Seal's shares of the hallux's, the
bases lie on the ball line at shares of the ball's breadth that fill it (the first text's breadths
overfilled it), and the interphalangeal joints and the nails are owed. Kept from it: the hallux the
longest (A4), Parham's first toe height and greatest toe height scaled by `foot_length`, **in the
field, one part a toe** (toes do not curl one by one in any motion the engine has), and **in the
rig, one bone a foot**, `toes_l`, at the MTP line (decision 2).

**Field parts and rig bones are counted apart (C12).** `caro::MAX_PARTS` (64) counts parts of one
field; the rig's bones are limited by `sectio::MAX_BONES` (64) and the rig's own 255.

| | Field parts | Rig bones |
|---|---|---|
| today | 21 | 18 (the skin's decision) |
| head below the ear (`face`, `jaw_l`, `jaw_r`, `chin`) | +4 | +1 (`jaw`, at the jaw's joint in front of the tragion, for a mouth that opens later: the lead's choice, open to the owner) |
| features (nose bone and two alae, two lips, two ears, two brows, two cheeks, two eyeballs, four lids) | +17 (13 of them swells; `caro::MAX_SWELLS` is 24) | +2 (`eye_l`, `eye_r`, for gaze: the lead's choice, open to the owner) |
| fingers (15 a hand) | +30 | +30 |
| toes (5 a foot) | +10 | +2 |
| **total** | **82** | **53** |

**The rig fits today** (53 under 64). **The field needs more than 64 parts only when the fingers
enter the whole body's field** (after the mesher is reopened); a study hand (the hand and 15
digits, 16 parts), a study foot (about 8) and a study head (the head, the neck and the face's 21,
about 23) fit today. **G3, raise `MAX_PARTS` to 128**, waits for that. It enters caro's slack count
once (7.6, "the join of up to 64 values": `64 u smooth` for `λ` and `32 u smooth` for the squares
become `128 u` and `64 u`; the total stays under the `2⁻¹⁴` = `1024 u` the slack allows, by the
module's own sum) and the node ceiling (1,024) and `MAX_GROUP_SEAMS` follow it: a count re-checked
in text, then a constant. **For creatures 128 is tight**: a dragon-like plan (legs, toes, wing
fingers, tail, neck) is about 110 to 130 parts (review 10's count); G3's text says what a larger
ceiling would cost in slack.

**What it does to the skin's text** ("The skin bound to the bones, derived"). Its section 1 decision
(the figure's eighteen bones, the map part to bone) gains rows: digit parts to their own phalanx
bones, toe parts to `toes_*`, `face`, `chin` and the features to `head`, `jaw_*` and the lower lip
to `jaw`, eyeballs and lids to `eye_*`. In its build list (section 5): **item 3 must build from
the person's own bone list**, never a fixed eighteen (say so now, so the rig grows without a
rewrite: 53 later); **item 1**'s `Tree` gains the five digits as siblings under `hand_*` (the
sibling width then matters between fingers); **item 2** reads a width at every finger joint
(straight at rest, so the reading's premise holds, as at the knee); **item 4** adds the finger
joints' bend checks; **item 5** must say the toes' vertices are `toes_*`'s, since its checks take
the soles the foot bone drives. The four-weights rule stands (FABRICA, "The skin bound to the
bones", the reduction where more than four bones reach); in a web between two fingers a vertex
sees the hand and two proximal phalanges, and near the thumb a fourth: the count past four is
pinned, as that section's influence count is. **None of this is done before the skin slice lands
on today's eighteen bones**: it is build item 27 here.

### 7. Resolution, honestly, and study parts

The body's mesh is one uniform grid: cells of 16.0; 15.0 mm at the default resolution 128, and at
most `MAX_RESOLUTION` = 160, **12.8; 12.0 mm** (section 1: the box's longest side over the
resolution; the old text's 11 mm divided the stature, not the box). The field itself has no
resolution: a feature in the field is exact there, and its nodes are placed on its true surface
whatever the grid.

**The admission rule, the engine's own, by the shape of the part** (`h` the cell, `t` the part's
least size):

- **A free ball** (or any part that holds a ball of diameter `t`) holds a lattice point wherever the
  grid falls if `t ≥ √3 h` (the farthest a point can be from the lattice is half a cell's diagonal,
  `√3 h / 2`).
- **A long rod** of diameter `t` (a finger, a toe) holds a lattice point in every lattice layer
  across it if `t ≥ √2 h`, exact for a rod along a grid axis; that no other direction is worse is
  not proved here (the projected lattice of another rational direction has less area a point, and
  area alone does not bound how far a point can be from it): the item sweeps directions and
  reports.
- **A broad plate** of thickness `t` (an ear, a lid) holds a lattice point under every patch broad
  enough if `t ≥ h`, in any direction (the lattice's planes are at most `h` apart along any
  direction).
- **Holding a point is not holding a piece**: none of these guarantees that what the mesh shows of
  a rod or a plate is connected; the item counts the mesh's pieces per part and reports them.
- **A bump joined to a larger part** (the nose, the brow, the lips, the cheeks, the chin, the jaw's
  line) never appears or vanishes: it **aliases in its height**, by up to about a cell as the grid
  moves. The same rule applies to its least size, and what it excludes is the same fault: a feature
  whose look changes when an unrelated number moves the grid cannot be adjusted by number.

A part is **shaped** (its outline, not only its presence) at `h ≤ t / 4` (an estimate, to be
measured). A gap (between fingers, between lips) is a plate of air of its own width.

**On the whole body** a feature enters the field only where the build's grid admits it (decision
3). The grid is chosen first without the features; the features that pass are admitted; if the
search then lowers the grid, those that no longer pass are left out (once, determined by the
numbers). A feature left out is **in numbers only**: its nodes are listed with their asked points
and `Why::InNumbersOnly`, drawn by the nodes view as asked (a hollow dot, drawn through the surface:
build item 4), and enter the field by themselves when a finer grid exists, with no number or name
changed.

**Study parts (C9; not mesher work).** A head alone, a hand alone or a foot alone, each built as a
model of its own at its own grid, never joined to the body (so no seam), for seeing and measuring
the fine features now. A study part is a person recipe with one word more (`"study": "head"`,
`"hand_l"`, `"foot_l"`; build item 16), and it **shares with the body**:

- **the numbers**: the same `Homo` from the same corpus values, traits, sex, seed and `features`
  table; the generator runs whole and emits the same part list, and the study part keeps the
  region's parts (the head, the neck and the face group; the hand and its digits; the foot, the sole
  and the toes) bit for bit, features included;
- **the node names**: every node of the region, named as on the body, asked at the same points; a
  node of the body outside the region is not listed;
- **the frame**: the body's coordinates, the region not moved, so a node's asked point is the same
  number on both.

What it does not share: the grid (its own box over its own resolution: a hand, about 0.25 m, at 64
gets about 3.4 mm cells; a head with its neck, about 0.3 m, at 96 to 128 gets 3.1 to 2.3 mm), and
the parts it leaves out. **A feature judged on a study part is the feature the body will get** where
the study field equals the body's: at every point farther than the join's reach (the body's width,
20 mm, plus the omitted parts' cull reach) from every omitted part. A node within that reach is
listed "near the cut" and its got is not the body's. On the body the same feature is in numbers
only until the mesher can hold it (decision 3); when it can, the body admits the same parts, and
its nodes' got becomes the study part's wherever the two fields agree. What a study part costs is
generator work (a body built from a region of its parts) and the work budget planned across parts,
which is still owed (above, "The search's charge").

**What is visible, and where** (thresholds: the body at 16.0 mm, ball 27.7, rod 22.6, plate 16.0;
at the ceiling, 12.8 mm, ball 22.2, rod 18.1, plate 12.8; a head study part at 3.1 to 2.3 mm,
ball 5.4 to 4.0, rod 4.4 to 3.3, plate 3.1 to 2.3; a hand or foot at 3.4 mm, ball 5.9, rod 4.8,
plate 3.4; the woman's cells are about 6% smaller):

| Feature | Least size `t` (source) | Shape | Whole body, default | Whole body, ceiling | Study part |
|---|---|---|---|---|---|
| face column below the ear | about 100 (section 4) | solid | yes | yes | yes, shaped |
| jaw's line, chin | 20 to 24 (section 4) | joined | aliased | aliased | yes, shaped at ≤ 5 mm |
| cheeks | 35 (estimate) | joined | aliased | aliased | yes, shaped |
| nose | 21.1; 19.8 (projection) | joined | aliased | aliased (21.1 < 22.2: the old "at the ceiling" was false) | yes; shaped at ≤ 5 mm, alae at ≤ 2.5 (only at 2.3) |
| brow ridge, lips | about 8 to 12 (estimates) | joined | no | no | yes; shaped at ≤ 2 to 3 mm |
| ear, as a plate | 6 (thickness, estimate) | plate | no | no | yes (6 ≥ 3.1); shaped needs ≤ 1.5 |
| eyeball's exposed part, lids | 2 to 4 | ball, plates | no | no | **waits for text item O** (section 4); lids at 2.3 mm only |
| fingers | 22.5 to 14.7 (Greiner's breadths, middle PIP to little DIP) | rods | no | the man's index and middle at PIP (22.5, 22.0) only, not their tips (wrong by breadths and by depths: superseded by section 12, "The fingers' thickness, derived", part 4) | yes (≥ 4.8); shaped at ≤ 3.7 to 5.6 |
| gaps between fingers at rest | 5 to 10 (the spread, estimate) | plate of air | no | no | yes (≥ 3.4) |
| toes | 29.0 to 13.7; 26.1 to 12.8 (breadths, the engine's own shares), 22.1 and 25.6; 19.6 and 23.2 (heights, toes 1 and 2 only) (section 12, "The toes, placed", part 9) | rods | no | the hallux and toe 2 only (toe 3: no height filed; toes 4 and 5 under 18.1) | yes, once toes 3 to 5 have heights |
| nails | about 0.5 (relief) | relief | no | no | no: never by these grids |
| nostrils, an open mouth, the ear's folds | | carved | no | no | no: G1 |

**What one uniform grid costs on the body.** The surface's cells grow as `(16 / h)²`: fingers shaped
at 4 mm would cost about 16 times today's triangles and field work at the surface, lips and lids
at 1.5 mm about 110 times, and anything under 12.8 mm is past the mesher's ceiling. Raising the
ceiling, or welding a finer part onto the body's mesh with a smooth seam, **is mesher work and waits
until the owner reopens the mesher**. (A finer part merged onto the body's mesh as two overlapping
closed shells, as a recipe already merges its parts, would show a crease line with a break in the
normals at the wrist or neck: not a weld, and not proposed.)

So, **before the mesher is reopened**:

- **On the whole body:** the head below the ear (face, jaw, chin), with the jaw's line, chin and
  cheeks aliased at the default grid; every other feature as nodes and numbers, drawn as asked.
- **On study parts:** the nose, lips, brows, cheeks and ears as plates; fingers with gaps between
  them; toes; and the eyes once text item O is settled.
- **Nowhere:** nails, nostrils, the ear's folds, an open mouth.
- **Every node, everywhere:** as numbers, in the nodes view.

### 8. Checks and instruments

- **Asked against got, every number** (section 3's "measured as"), on the field, by the feature's
  nodes and the instrument named (certified intervals): a number is met when its interval lies
  within its tolerance of the asked value. Tolerance: 1% for a length (no less than 0.5 mm, the
  engine's own floor for features), 2% for a tape. **A node's band never widens a tolerance** (the
  lead's decision, 2026-12-07): where the band is wider than the tolerance the number is not judged
  by that node; it is read with a narrower band or by the field instrument, and until then it is
  reported as not judged, never as met. A feature in numbers only has no
  got, and says so; on a study part, a node near the cut says so.
- **The extremum instrument** (`nervus`, new; build items 11 and 12, text first). Given a direction
  `u`, a region (a box, and the surface points of named parts as `cujus` sorts them: a part's own,
  or "joined" between two named parts for a crease's corner), it gives a certified interval
  `[lo, hi]` holding the greatest `u · p` over the surface points `p` of the region, and a box
  holding every such point whose `u · p` exceeds `lo`. Certified as `ambitus` is: from the field's
  bounds (`caro`'s values, 1-Lipschitz, with its slack counted), a box is dropped when it certainly
  holds no surface (its value bound excludes zero) or when its greatest `u · p` is below a surface
  point already found; what is left is split to a stated floor. It is calibrated as NERVUS asks
  (a sphere's and a capsule's known extremes, a crease of two spheres' known corner) and its seeded
  faults are a wrong sign of `u` and a region that leaks another part's points. A point that is a
  crease's corner on a closed lid or mouth is that crease's extreme along the feature's axis,
  **with a bias:** `cujus`'s "joined" set is a band about `w_g/4` wide, not the crease's line, so
  the corner read in it lies off the line along the axis by up to that band (reported with the
  reading), and at `w_g` = 0 the set is empty (the outcome `Empty` below).
  *What it certifies, exactly.* The region is defined pointwise by `cujus`, which has an undecided
  outcome, so `hi` comes from every box that **may** be in the region (an undecided box counts),
  and `lo` from a point **certainly** on the surface (a certified sign change of the field) and
  **certainly** in the region (`cujus` decided). *How it answers* (a structured result, in the
  style of `nervus::vinculum`'s `Why` and `Miss`: each failure a named variant with its numbers,
  never a string or a clamp):
  - `Found { lo, hi, box }`: `hi − lo` within the asked width and the box holding every point
    with `u · p ≥ lo` within the node's band.
  - `Uncertain { lo, hi, boxes }`: the floor reached and the boxes that keep `hi` above the asked
    width are of undecided `cujus` class (their count and extent named).
  - `Floor { lo, hi, floor }`: the floor reached with `hi − lo` still wider than asked, for any
    other reason.
  - `Empty { boxes }`: the region holds no point certainly on the surface and certainly in it, so
    there is no `lo` (the undecided boxes, if any, named).
  - `NotAPoint { lo, hi, extent }` (**the choice, the lead's, 2026-12-07:** the instrument answers
    the set's extent and refuses the place): `hi − lo` is within the asked width but the box
    holding every point with `u · p ≥ lo` is wider than the node's band, as at the gonion "out and
    down" on the jaw's nearly cylindrical side, where the maximisers are a segment. The value is
    certified and a number that reads only the value (a depth, a breadth) is met from `lo` and
    `hi`; an `Extreme` node, which needs a point, is refused by this name with the extent, never
    placed at the box's centre.
  - `Ceiling { readings, lo, hi }`: past its count of field readings (the corrector's own addition,
    after `vinculum`'s `Ceiling`; unreviewed).
- **The arc instrument** (build item 13): an oblique planar section of the surface through three
  named nodes, and the length of its convex hull between two of them, the side that passes the
  third (the engine's reading of the survey's tapes: the two tragions and the menton for the chin
  arc). Certified as an interval from the section's enclosure; calibrated on an ellipsoid's known
  sections. *Its plane* is the plane through the three nodes' interval centres: a definition, so the
  plane carries no uncertainty of its own, and the reading is labelled as on that plane. *How the
  arc's bound takes in its end nodes' own intervals* (the corrector's own formula, unreviewed): a
  hull arc between two hull points changes, when an end moves along the hull, by exactly the hull's
  length between the old end and the new; so with `r_A`, `r_B` the end nodes' interval radii and
  `s_A`, `s_B` the length of the enclosed hull inside the disc of radius `r_A` (`r_B`) about the
  node's centre (taken from the enclosure's outer hull, so an upper bound), the arc is
  `[lo − s_A − s_B, hi + s_A + s_B]`, `[lo, hi]` the arc between the hull points nearest the two
  centres. This is sound for the fixed plane where the hull inside each disc is one arc. **NOT
  PROVED:** what the nodes' uncertainty does through the plane itself (a hull's partial arc is not
  monotone under inclusion; what would settle it: a bound of the arc's change under a rotation of
  the plane by about `(r_A + r_B + r_M) / |A − B|`, with its proof). *How it answers:*
  - `Found { lo, hi }` with the plane and the two `s`.
  - `NotOnHull { node, inside }`: an end node is not a vertex of the section's hull (it lies inside
    the hull, by `inside` mm): refused by name. Met on today's head: the tragion node at 57 to
    63 mm can lie inside the face column's section in that plane, about 59 to 62 mm half breadth
    (an estimate from section 4's breadths), until the head's breadth at the tragion's height is
    `w_t` (O1, section 4).
  - `EndAmbiguous { node }`: the hull inside an end node's disc is not one arc.
  - `Floor { lo, hi, floor }`: the enclosure's floor reached with the interval wider than asked.
  **The submandibular arc is not defined, and not held.** Its third point ("where the jaw's
  underside meets the neck") is not a named node of section 4, and the jaw–neck join is at the
  body's width, a soft fillet with no crease (DISTANCE_FIELDS 7.16 (e) 4), so that point is not
  defined on the field. What would define it, as text reviewed before it is coded: a named node
  there, for example an `Extreme` of a named direction in a named region (the lowest point of the
  jaw's own surface in the middle plane), with its outcomes as above; or the arc kept as a
  reference (the corpus's number pinned, nothing read). No point is invented for it here.
- **Twins exact:** every pair the plan emits is an exact mirror (as built for the body), to a depth
  of three (section 2); a pair asked apart is reported with its asked asymmetry, and its got
  asymmetry must match it.
- **The face against the corpus** (realistic only): the held measures of section 4, the ear's
  three, the eyes' spacing, at the brief's tolerances; the filed numbers pinned as references (nose,
  mouth, depths, bigonial, intercanthal) at their defaults; the sexes' ratios for each, as the
  body's table of the sexes does.
- **Consistency checks that fall out** (sections 4 and 5): subnasale to menton against the filed
  lower face; the glabella above the sellion; the sellion as the profile's deepest point; the
  nasion's depth against the skull's front; the intercanthal and fissures against the
  outercanthal; the tragion against `w_t`. Each pinned as a reading.
- **The field outside a feature's reach unchanged** when one of its numbers changes (bit for bit),
  and the grid before and after reported.
- **Calibration and seeded faults** of the new nodes, as NERVUS's (build item 22): a feature's tip
  and corners on a capsule and a sphere of known surface; seeded: a twin's side not swapped, a
  middle-bone twin not negated, a parent's offset applied in the wrong frame, a number read from
  the wrong sex, a parent named that asks no point.
- **By picture, second:** clay front, side and three-quarter close-ups of the head study part and
  a hand study part with the nodes view over them, before and after a number's change, checked by
  a model that did not take them; a picture never overrules a number, and finds what nobody
  measured.

### 9. The build list

One coder an item: the code and its tests, one commit, or one text and its review. **Now** marks
what can be started today (its dependencies are met on this line). The first five give the owner
nodes to look at through the nodes view early.

**Preconditions of the head's build items (8, 9, 10, 12 and 13): what the head's coder reads on
the built body first** (review 13; the same list stands in DISTANCE_FIELDS 7.16 (i); none is read
yet, and a number below is trusted only once its precondition is read):

1. Each face-group member's `μ_i`, from the pointwise bound (7.16, *Words*), not from station
   values; `μ_g` and the member that sets it; B7 for every member, the skull included.
2. The neck's `μ_n` and `β_n`, and the neck's and the trunk's distances and group shares at the
   menton: `μ_n ≤ 1.42` (man), 1.89 (woman, at her 1.131 mm), `β_n ≥ 21.2` mm, the neck alone
   sharing in its outer group there, and no other outside part within its band.
3. The skull's metric distance from the menton (3.30 mm or more, 7.16 (e) 2) and its value along
   the normal (`D_s ≥ 1.2 (1 + μ_skull)`, 7.8 mm at 5.5, 7.16 (e) 5); the jaws' `μ ≤ 3.09; 2.42`;
   the column's `μ ≤ 5.00; 4.92`.
4. The jaws' real nearest distance to the menton (2.744; 1.873 mm is the engine's arithmetic from
   section 4's construction).
5. The node intervals' widths against the tolerances: a number is met only when its interval lies
   within its tolerance. 1% of `menton_sellion_length` is 1.226; 1.131 mm, and the menton's
   movement may use nearly all of it, while today's widest node interval is ±2.0 mm. **Node
   intervals of up to ±2 mm cannot hold a 1.13 to 1.23 mm tolerance at the menton: the head's
   landmarks need a narrower band there, or the tolerance is judged by the field instrument (the
   extremum instrument, section 8), not by a node.**
6. The neck's girth at and below `T` with the head–neck joint as built (no seam across the head's
   group's border, so 7.5 (4)'s ring: 7.16 (c)), with and without the group, against
   `neck_circumference`.
7. The tragion's built half breadth against `w_t` (O1, section 4, a build requirement): the chin
   arc's half-ellipse check gives 331.4; 307.3 mm at `w_t`.
8. Whether the tragion nodes are vertices of the chin arc's hull (the arc instrument's
   `NotOnHull`, section 8).
9. `m_min` in the code taken anywhere along the bone, not at stations (7.16, *Words*).

1. **The node type** (`nervus/vinculum.rs`, section 2, C4): parent by name (only a node that asks a
   point; a ray's origin as a ray-asked node's point), `numbers`, `Why::InNumbersOnly`, `serves` on
   a `Place`, kind `Extreme` (asked, not yet read), `Target::Parts`, twins from the plan's pairs
   with a middle bone's twin its reflection on the same bone (`mirror_twin`, section 2 (2)). Tests: section 5's and 6's names pass
   `name_ok`; mirrors to depth 3; each refusal; the median two's 329 nodes unchanged. **Now.**
2. **The corpus's `interpupillary_breadth` row** (`specula-corpus`): stored in millimetres or read
   as tenths, the file's header and a test saying which (the mean read as 64.0; 61.7). **Now.**
3. **The plan's data** (`homo.rs`): the human plan's symmetry, digit chains, feature list, validity
   relations and sources as data (section 2); a test that the node type and the nodes view take a
   plan with no mirror, six digits or no eyes unchanged (a made-up plan in the test). Depends on 1.
   **The rule for symmetry (the lead's decision, 2026-12-07):** a twin's numbers are the plan's
   numbers read in the twin bone's own frame, which is what stays right when the body is posed; so
   a twin bone's frame (head, direction, side and across) must be the symmetry's image of its
   partner's, within the stated f32 bound, or the plan is refused by name (`planum::Refused::Frame`,
   saying when a bone has no side). A bone with no side declared cannot carry a turned twin: its
   frame falls back to a world axis, which no turn carries. Side bones under a mirror are held the
   same way (a hand that is not the other's mirror is refused, never given a world mirror). The
   view-side test of a plan with no mirror and six digits is `nodes_view`'s (review 12, item 4).
4. **The nodes view draws nodes in numbers only** (and other asked-only nodes) distinctly: a hollow
   dot drawn through the surface, its asked point, labelled as not got. Depends on 1 and on the
   nodes view (`sight_nodes`) on this line.
5. **The face's numbers and nodes, in numbers only** (`homo.rs`, the `features` table and its
   validation; `procgen::HOMO_FIELDS`): every number of section 5 with unit, range, default,
   source and "measured as"; the validity relations; the nodes listed with asked points and drawn
   by item 4 on today's body. Tests: each default against its source's value (the spacing read
   through item 2; the unscaled three as the source's); each refusal; twins. Depends on 1 to 4.
   **Built** (`homo::facies`, reviews 13 and 14) as numbers and nodes, with every refusal's
   fields in the nodes view's answer and the engine's own placement estimates labelled on the
   nodes they place. **Owed from it:** the recipe fields for the face's numbers
   (`procgen::HOMO_FIELDS`: no recipe word sets a face number yet); a "measured as" reading for
   each number (the instruments of items 11 to 13 read them; until then each is "no defined
   measure yet"); the style tables of section 5 as data (item 26).
6. **G2 as text**: DISTANCE_FIELDS 7.16, a group of a stated metric width, its two metric bounds
   (section 5), its Lipschitz bound, its cull and its slack; and the fill's direction under 7.3 (4)
   settled; reviewed. **Now.**
7. **G2 in `caro`**: the group and its width; no bit of any existing body's field moves (pinned
   hashes). Depends on 6.
8. **The head below the ear, the parts** (`homo.rs`: `face`, `jaw_l`, `chin`, the skull's offset,
   the "under the skull" station, the gonion by section 4's construction; the order refused by
   name; the head's half breadth at the tragion's height from `w_t`, not the neck's girth, O1).
   Tests: each station's height and size against section 4's values; the caps' containment
   by `cujus`; the grid before and after reported. Depends on 7 and the preconditions above.
9. **The head's landmarks as nodes** (section 4's list, with their rays and targets; the menton
   and sellion read by `node.surface`). Tests: `menton_sellion_length` and the head's height held
   on the median two and the forty (precondition 5); the tragion's half breadth against `w_t`
   reported (O1). Seeded: A1
   dropped (the sellion at the tragion: the head's height fails), the menton taken as vertical (the
   length fails). Depends on 1, 8.
10. **The gauges redefined** (`homo.rs:1397`, `:1401`; `tests/homo_unheld.rs`): the head's height
    between nodes against `y_V − y_M`, the bizygomatic breadth between the zygion nodes; the rows
    that move from unheld to held (no tolerance widened). Depends on 9. The head row is specified
    in section 11, "The head-height gauge"; its asked layer (section 11's build item (i)) needs no
    built head and can come first, its got layer is section 11's (j).
11. **The extremum instrument as text** (NERVUS: what it certifies, its region by `cujus`, its
    floor, its calibration and faults; section 8). **Now.**
12. **The extremum instrument** (`nervus`), calibrated in the gate (`tests/calibratio.rs`); the
    gonion and pogonion nodes read by it. Depends on 11 (and 8 for the head's nodes).
13. **The arc instrument** (`nervus`: the oblique section and its hull, calibrated, with section
    8's outcomes); the chin arc pinned as a reference and as O1's check; the submandibular arc not
    read (not defined, section 8). Depends on 9.
14. **Text item F: the gonion fitted to the arcs** (section 4's list of what it must show). Depends
    on 13 (it models what 13 reads).
15. **Text item O: the orbit** (the face split into a middle column and two cheek-bone parts, or
    carving; the arithmetic of section 4 redone for the fissure's whole height, both sexes).
    Depends on 6; G1's text (item 17) if it chooses carving. Its numbers are written: section 11,
    "The orbit, placed (item O)" (2026-12-08): every size of the form is the engine's own until
    requests 12 to 14 are answered.
16. **Study parts** (`"study": "head" | "hand_l" | "foot_l"`): the region's parts kept bit for bit,
    the region's nodes, the body's frame; nodes near the cut listed. Tests: a study head's field
    equals the body's at points beyond the reach (sampled, bit for bit); its node names and asked
    points equal the body's. Depends on 8.
17. **G1 as text** (carving: its cull, `cujus`'s fourth label, its slack). Depends on 6.
18. **The face's features in the field** (nose, alae, lips, brows, cheeks, ears as plates; not the
    eyes): on the body each admitted by section 7's rule (the list for the median two pinned at the
    default grid), on the head study part all of them; asked against got for every admitted number.
    Seeded: a feature admitted under its threshold. Depends on 5, 8, 12, 16.
19. **The eyes in the field** (eyeballs and lids), by text item O's choice. Depends on 15, 18 (and
    G1 in `caro` if O chose carving).
20. **The admission rule's sweep**: rods and plates in many directions and grid offsets, the
    lattice-point and piece counts reported against section 7's bounds. Depends on 18.
21. **The field outside a changed feature unchanged** (a test over every feature number on the
    median man: values outside the reach bit for bit). Depends on 18.
22. **Calibration and seeded faults of the feature nodes** (section 8's list). Depends on 12, 18.
23. **Fingers' numbers and nodes, in numbers only** (section 6's chains from the frame's knuckle,
    lengths, sections, nodes); the hand's held length, breadth and girth unchanged. Depends on 1, 3.
    Built; **its lengths are corrected by the text of 2026-12-08** (section 6, "Lengths": each chain
    Greiner's link sum times `s` and one factor `c`, the tips derived, the share heights compared;
    the code change, the new relation and the two seeded faults are listed there).
24. **Toes' numbers and nodes, in numbers only** (section 12, "The toes, placed": the frame, the bases, the tips, the heights, 13 nodes a foot, the relations and the source ranges). Depends on 1, 3.
25. **Fingers and toes in the field of the study hand and foot.** Depends on 16, 23, 24.
26. **Styles as presets** (section 5's two tables as recipe words): each validated, each held asked
    against got for what is admitted. Depends on 18.
27. **The rig grows** (after the skin's items 0 to 6, its item 3 building from the person's bone
    list): 53 bones, the map's new rows, and the skin items 1, 2, 4 and 5 amended as section 6
    says. Depends on the skin slice and 23, 24.
28. **G3**: the slack recount for 128 parts in text (7.6's sum), then `MAX_PARTS` 128; pinned
    hashes unchanged. Waits until fingers enter the whole body's field.
29. **2D pixel**: the baker's cell keeps every node's pixel and lists collapsed features; marks at
    nodes named and not designed here. Depends on 5.
30. **Pictures, for the lead**: section 8's close-ups of the study head and hand. Depends on 16,
    then 18 and 25.

**Waiting for the mesher, named:** every feature on the whole body below its grid (section 7), and
any weld of a finer part onto the body's mesh.

### 10. What stays unproved or unknown

- A1 (sellion at the eye corners' height), A2 (the sources' nasion and gnathion are the survey's
  sellion and menton), A3 (the zygion at the ear's height), A4 (the first toe the longest), A5 (the
  tragions at the head joint's depth): assumed, each with a measure that would show it wrong. A2
  and A3 lie within the sources' spread.
- **O1, the tragion: closed** (review 13). The derivation's `w_t` agrees with the corpus's chin
  arc (331.4 against 331.7 mm; 307.3 against 311.0), the built head's 57 to 63 mm is the
  neck-derived station; the head's half breadth at the tragion's height comes from `w_t`, checked
  by the chin arc (section 4, a build requirement). The half ellipse it rests on is an assumption.
- The gonion's height and depth (the engine's own construction) and the chin arc (a reference)
  until text item F; whether a fit exists is not shown. **The submandibular arc is not defined**
  (its third point is not a node; section 8 lists what would define it).
- The extremum instrument's and the arc instrument's outcomes are named (section 8); the arc's
  bound through its plane's uncertainty is NOT PROVED.
- The eyes: one convex column covers the fissure's lower part (shown); text item O decides between
  a split face and carving.
- Section 4's closure at the menton rests on M1 within the face group and on DISTANCE_FIELDS
  7.16 (e) 3 and (e) 5 across the groups, whose premises are read on the built body (the
  preconditions of section 9); the fill's direction under 7.3 (4) was settled by 7.16 (b), as this
  text's reading.
- Scaling a filed source by one corpus dimension (section 3) keeps proportion and, by the
  measured loadings, is withheld from three nose numbers; it is not a regression: the source prints
  the correlations' means, the components and some R², not the matrix a regression needs.
- The admission rule (section 7): `√3 h` is exact for a ball, `h` for a plate in any direction,
  `√2 h` for a rod along a grid axis only; connectedness is counted, not guaranteed; `t / 4` is an
  estimate; whether feature nodes certify narrower than the head's 6 to 8 mm floor (their own parts
  have small divisors) is measured by item 18, not proved.
- That a study part's feature is the body's holds where the two fields agree (section 7); near the
  cut it is not claimed.
- Every "engine's own estimate" and every range above, and the styles' tables, until a source or
  the owner replaces them.

**The lead's choices, recorded and open to the owner** (they were taken silently in the first
text): the skull centred 4 mm forward of `T` (section 4: it decides whether the sellion is the
profile's deepest point); a closed mouth and plate ears for the first face; the `jaw` and `eye_*`
bones in the rig; the style presets' head scales and joins (section 5). The owner's three answers
of 2026-12-07 are at the top of this section and replace the first text's three questions.

### 11. The face's numbers re-sourced (B10)

(2026-12-07, text only: nothing below is built. Corrected the same day after its review, review 9
of the nodes lane; where the review left a choice, the lead's decision is marked. Corrected again
after review 10, by the lead's decisions of the same day.) Research file B10
(`docs/research/library/B10-measured-landmarks-hands-feet-trunk.md`) answers the request of the
same day. This section takes every number of the face that was **the engine's own** (34 rows: 18
placement rows, holding 20 numbers since P7 and P14 hold two each, and 16 feature numbers, as
`homo::facies` labels them after review 14) and says
what B10 gives for it, the new default, its range and a verdict. **Nothing here is built**; the
defaults change only by the build list below.

**The owner's decisions (2026-12-07), binding on this section:**

- Sources with an unclear licence (Robbins 1983, Seal 2025, Vasanthakumar 2013) are used, labelled.
- Games built on the engine are sold (MIT/Apache). **The two non-commercial sources (Gao 2025,
  CC BY-NC-ND; Alabi 2016, CC BY-NC-SA) are never a number's source.** They are compared against
  only ("ours v; that study reads w"), and nothing built traces to them.
- One baseline form. **Every number has a default and a range** (its boundaries). A population is
  a named set of numbers at the same nodes, like a style. A source's population is never a reason to
  refuse it, and is always kept on the number (population, n, sex, age, statistic).
- Where nothing is measured the engine estimates, labelled the engine's own. A design value (Young
  1988) or a dummy specification (Robbins 1983) is labelled as that, never as a measured mean.

**What each source is** (B10's own words, checked as typed):

| Source (B10 section) | What its numbers are | Population, n, sex, age | Licence |
|---|---|---|---|
| Young 1988, AAMRL-TR-88-010, Table 1 (§1.2) | **design values** (regression estimates at the 3rd, 50th and 95th percentile of stature and weight), standing, Frankfurt plane; "wall" is the plane touching the back of the head; cm to one decimal | US male aviators; no women; n not given (1960s to 1980s surveys) | public domain |
| Robbins 1983, UMTRI-83-53-2 and -3, Tables 4, 1, 2 (§1.1) | **dummy specifications** (one coordinate each), seated, H-point frame; mid-size male, small female (151.1 cm), large male (186.4 cm) | none (specifications) | unclear, used |
| Celebi 2013, Table 2 (§1.1) | measured means ± SD, soft-tissue cephalograms, natural head position | Turkish orthodontic patients, Class I; 48 men, 48 women; 20 to 27 | CC BY 3.0 |
| Vasanthakumar 2013 (§1.3) | measured means ± SD, frontal photographs | South Indian; 100 men, 100 women; 18 to 26 | unclear, used |
| Acharya 2025, Table 2 (§1.7) | measured means, goniometer; sides apart, sexes pooled; the printed SD (0.77°) looks like a standard error | South Indian; 40; young adults | CC BY 4.0 |
| Wu 2015 (§1.3) | measured means ± SD, Hertel exophthalmometer | Han Chinese; 287 men, 295 women; 20 to 69 | CC BY 4.0 |
| Gao 2025 (§1.3, §1.5) | measured means ± SD, 3D photographs | Caucasian and Chinese; 147; 18 to 30 | **NC: compared only** |

**Source ids**, in the code's form (`<file stem>.<table or section>`, lower case, as
`B1-face-measurements.table2`); the stem is `B10-measured-landmarks-hands-feet-trunk`:
Robbins's head landmarks (Table A) `.table-a`; Robbins's clay and Celebi `.section1_1`; Young's
design values `.section1_2`; Vasanthakumar and Wu `.section1_3`; Acharya `.section1_7`; Greiner
`.section2_1`; Seal `.section2_2`; White and ANSUR II's malleoli `.section2_3`. Every number of
sections 11 and 12 carries its source's id from this list: P1's comparisons (Young #59, #112,
#130: `.section1_2`; Robbins's glabella: `.table-a`), P5's sum and its source range (Young #112,
#47: `.section1_2`), P6 (Young: `.section1_2`; Robbins's clay comparison: `.section1_1`), P11
(`.section1_2`), P12 and P13 (`.table-a`), P18 (Celebi Table 2: `.section1_1`), F3 (Young #46,
#111, #129: `.section1_2`), F4 (Young: `.section1_2`; Wu: `.section1_3`), F5 and F6
(`.section1_3`), F7 and F8 (Young #88, #121: `.section1_2`; Robbins's clay and Celebi:
`.section1_1`), F9 (`.section1_7`), item (f)'s Young heights (`.section1_2`) and Robbins's glabella
(`.table-a`), the filed numbers compared (Young: `.section1_2`; Robbins's clay: `.section1_1`), the
worked example (White Table 10a and ANSUR II's 72.9: `.section2_3`), and in section 12 Greiner's
rows and the index's derived distal (`.section2_1`, the distal labelled derived), Seal's ratios
(`.section2_2`) and White's malleoli (`.section2_3`). Gao 2025 and Alabi 2016 are never an id as a
source: their numbers carry a "compared against" record. **Ids owed:** none of the numbers review
10 listed.

**Frames.** Ours (section 4): origin `T` on the middle plane at the tragion's height, `y` up the
head bone, `f` forward, the tragions at `f` = 0 (A5). Young's depths run from the wall and his
heights from the vertex: a depth from the tragion is (that point to wall) − (tragion to wall, #130),
and a height above the tragion is (tragion to top, #129) − (that point to top). Robbins's coordinates
are taken minus his tragion; his head is **pitched**: the line from tragion to infraorbitale (the
soft-tissue Frankfurt line) rises 6 in 89 mm (mid male, 3.86°), 5 in 77 (small female, 3.72°), 4 in
84 (large male, 2.73°). **Every Robbins number used below is levelled first** (turned about the
tragion so that line is level: `d' = d cos θ + h sin θ`, `h' = −d sin θ + h cos θ`); a tabulated value
is quoted only beside its levelled one and is never used (the lead's decision, 2026-12-07). The
pitch alone moves the gonion's depth by 3.35 (large male) to 4.74 mm (mid male). **Assumed (A6,
new):** our head bone's up is the Frankfurt plane's normal. Not checked. A tilt `φ` between the two
moves a depth difference over a height `Δy` by about `Δy sin φ`, and a height difference over a
depth `Δf` by about `Δf sin φ`. Per 3° (an example tilt, the engine's own: no source gives one):
P6's tip rise (24 mm of depth from the base) 1.26 mm, a tenth of it; F3 (the corner 24 behind the
sellion) 1.26 mm; P1's frame-free 2.0 (over 15 mm of height) 0.8 mm, 40% of it; P12's default
3.14 to 3.65 mm and P13's `p` (a comparison now) 0.020 to 0.022, 2.1 to 2.2 mm on the man (both
levelled points turned, so the ratio's denominator moves too); P18 3.1; 2.8 mm; F9 by the whole
angle.

**How a value is scaled to the person** (section 3's rule, kept): a ratio of two numbers from the
**same table and sex**, times the person's own dimension. Young's head length is his glabella to
wall, 204 mm (#59); his vertex height above the tragion is 135 (#129). A Young number given to the
woman is the man's ratio on her own dimension, labelled **"the man's ratio, her dimension: the
engine's own extension"**; Young has no women.

**Ranges.** A number keeps the range it has (what the generator accepts, the styles included,
section 5) and gains a **source range**, whose kind is named on the number. The rule, in order: (1) a
**human range**: a measured mean ± 3 SD of one named sample, where the source prints the SD (for a
ratio whose SD is not printed: the numerator's mean ± 3 SD over the denominator's mean, said); it is
that sample's, and another population may lie outside it (F6); (2) otherwise a **spread of design
points**: the spread of the specifications or design values, with their count; it is not a range of
people; (3) otherwise **"not sourced"**. **Rounding:** each printed value is widened by half its
last printed digit before a ratio's range is taken (Young prints to 1 mm: each value ±0.5, a
difference ±1). The rule is applied the same way to P5, P6, P11, F5 and F6; Robbins's values (P12, P13) are widened
by ±0.5 at every printed Table A coordinate (the tragion's and the infraorbitale's included, so the levelling angle too), the ratio taken at the 2⁸ corners of that box (build item (a) computes them; the lead's decision, 2026-12-07). **A number whose default a source contradicts, not yet
resolved, carries no source range** (P1, F3, P18: "unresolved", with the text item that resolves
it; the lead's decision, 2026-12-07). A range's end that breaks a validity relation is cut where the
relation holds, and the cut is said. Where the relation's bound is another node of the same face, so
that it differs from body to body, no cut is computed: the range is printed whole, the relation is
attached and refuses on each body by name, and that is said at the number (the brow's `orbit_height`
under R4, "The brow's own rule"; the lead's decision of 2026-12-10, written by the lead, not
reviewed). No end below breaks one, so no cut is made; the first draft's
cut of P1's range at the sellion-deepest relation went with that range.

**The table.** Millimetres unless said; man; woman. `T`-frame values are section 4's (the item's f64,
rounded): `f_S` 100.98; 95.72, `f_Sn` 104.00; 98.79, `f_M` 82.00; 77.63, `y_M` −103.80; −94.10,
`y_1` −93.80; −84.10, `y_Sto` −55.97; −50.23, the pupil at `f` 88.98; 83.72.

| # | Number (node) | Today | What B10 gives | New default, arithmetic | Source range (its kind) | Verdict |
|---|---|---|---|---|---|---|
| P1 | `skull_forward` (`head.face.glabella`) | 4; 4 | Young #59, #112, #130 (design values, male): glabella 204, sellion 202, tragion 104 from the wall. Robbins Table A (dummy specs): glabella 105; 90 in front of the tragion (mid male; small female), levelled 107.25; 91.95 | **4; 4, kept, unresolved.** Frame-free, the glabella in front of the sellion: Young 204 − 202 = 2.0, scaled 1.96; 1.86 (the woman: the man's ratio, her dimension); ours (`head_length`/2 + 4) − `f_S` = 103.75 − 100.98 = 2.8; 98.90 − 95.72 = 3.2. From the tragion: ours 103.8; 98.9; Young 100 × 199.5/204 = 97.8; 100 × 189.8/204 = 93.0; Robbins levelled 107.25; 91.95 (unscaled dummies). Young's `skull_forward` in our frame: 97.8 − 99.75 = −1.96; 93.0 − 94.9 = −1.86 | unresolved, see item (f) | **contradicted, unresolved (listed).** The face's own shape agrees: the glabella over the sellion is 0.8; 1.3 more than Young's (A6 moves it 0.8 per 3°). Its depth from the tragion does not: ours lies 5.96; 5.86 in front of Young's scaled. That is the whole face's depth from the tragion (P5, item (f)), not `skull_forward` alone. The first draft's "Young's value breaks the sellion-deepest relation" is withdrawn: it mixed Young's glabella with section 4's sellion, and Young's own glabella lies 1.96 in front of his own sellion |
| P2 | zygion `depth` | 0.4 `f_M` (32.80; 31.05) | not found (§1.6) | kept | not sourced | stays own |
| P3 | zygion `rise` (A3) | 0; 0 | not found (§1.6) | kept | not sourced | stays own |
| P4 | tragion `depth` (A5) | 0; 0 | Young places the tragion against the back of the head (P1); no source places the rig's head joint | kept | not sourced | stays own |
| P5 | eye corners `back` | 1 radius (12.01; 11.72) | Young #112 − #47: the ectocanthus 202 − 178 = 24 behind the sellion (design value, male; small 23, large 25) | **kept.** Ours, `set` + `back` = 12 + 12.01 = 24.0; 12 + 11.72 = 23.7, against Young scaled by head length, 24 × 199.5/204 = 23.47; 24 × 189.8/204 = 22.33 (the woman: the man's ratio, her dimension) | on the sum `set + back` (a reading on two numbers): man [21.51, 25.43]; woman [20.47, 24.19]: Young's three sizes 23, 24, 25, ±1 for his rounding, times the person's head length over his 204 (a spread of three design points) | **confirmed** as the sum with `set` (0.5; 1.4 more than Young's); the split between them stays own. From the tragion the corner lies at `f` = 88.98 − 12.01 = 76.97; 72.00 (89.0; 83.7 is the pupil), against Young's 74 scaled, 72.37; 68.85: ours 4.60; 3.16 in front. That is the face's depth from the tragion measured at the corner (P1, item (f)); the frame-free sum agrees. **After build item (c)** the sum is 0.120348300 of the head length (24.010; 22.844, 0.54; 0.51 more than Young's) and this range is attached: "Item (c)'s text", below |
| P6 | nose `tip` `rise` | 0.15 of `length` (7.80; 7.23) | Young #106, #120, #111, #100 (design values, male): pronasale 148, subnasale 161, sellion 108 below the vertex; nose length 51. Robbins clay midline: tip 13 above the nose base (small female), 10 (large male), levelled 11.94 and 9.18 | **0.245283 of `length`** (13/53, Young's mid size, one table): the tip's rise over the nose's **height**, #120 − #111 = 161 − 108 = 53, from his own height rows, since our `length` is a height (sellion to subnasale, section 5) and the denominator must be the same quantity (the lead's decision, 2026-12-07). Young is not consistent with himself here: #100 prints 51, his heights give 53 (small 50 against 53, large 53 against 55). 0.245283 × 52.0 = **12.75**; × 48.2 = **11.82** (the man's ratio, her dimension) | [0.222, 0.296] of `length`: man 11.56 to 15.41, woman 10.71 to 14.28 (a spread of Young's three design points): Young by heights, small 13/53 = 0.245, large 15/55 = 0.273, widened by the rounding rule (12/54 = 0.222 to 16/54 = 0.296). Robbins's two points are dropped from the range, because his clay "root" is not the sellion (B10: his glabella for the small female, 14 mm below his glabella for the large male), so they break the row's same-denominator rule; levelled, as same-table ratios on that root (small female 0.199, large male 0.164), they are a comparison only | **re-sourced.** Robbins's small female is no check of the woman's value: as a levelled same-table ratio it reads 0.199 × 48.2 = 9.61, 2.21 below (the first draft's "13 against 12.29" compared an unscaled, pitched clay point) |
| P7 | alae `rise`, `back` | 0, 0 | not found (§1.4: alare, alar base) | kept | not sourced | stays own |
| P8 | mouth corners `back` | 0.010 | not found (§1.4: cheilion) | kept | not sourced | stays own |
| P9 | mouth corners `rise` | 0 | not found | kept | not sourced | stays own |
| P10 | ear `centre_back` | 0.5 breadth (18.05; 16.60) | not found (§1.7: no tragion offset in depth) | kept | not sourced | stays own |
| P11 | ear `centre_rise` | 0 | Young #43, #44 (design values, male): ear length 66, of which 29 above the tragion; the centre 29 − 33 = 4 below | **−0.060606 of the ear's `length`** (−4/66; a number in metres today, a ratio after the item): −0.060606 × 64.2 = **−3.89**; × 59.4 = **−3.60** (the man's ratio, her dimension) | [−0.0766, −0.0349] (a spread of three design points): Young small −3/64 = −0.047, large −4.5/69 = −0.065, widened by the rounding rule (the first draft's flat ±0.015 is replaced) | **re-sourced.** Whether #44 is read along the ear or vertically is not said (under 15° tilt they differ by 1 mm): asked of the research side (section 12, requests) |
| P12 | gonion `depth` (`f_go`) | 0.010; 0.010 (10; 10 in front of the tragion) | Robbins Table A (dummy specs, seated, pitched): in front of the tragion 12 (mid male), 13 (small female), 17 (large male) tabulated, levelled 7.26, 9.02, 13.65; the gnathion (A2: our menton) levelled 76.88, 83.63, 99.55 in front | **re-sourced (the lead's decision, 2026-12-07): 0.094488 of `f_M` (man), 0.107857 (woman)**: the levelled gonion's depth over the levelled gnathion's, one specification each, size-matched: the mid male 7.264/76.882 for the man, the small female 9.020/83.629 for the woman. × 82.00 = **7.75**; × 77.63 = **8.37**. Source labelled "dummy specification, seated, levelled under A6; licence unclear, used by the owner's decision". A length in metres today, a ratio of `f_M` after the item. The mid male's pitch rise is printed to 1 mm: a rise of 5 or 7 gives 8.46 or 7.02 | [0.0945, 0.137] of `f_M`: man 7.75 to 11.24, woman 7.34 to 10.64 (a spread of three design points, levelled; not a human range); widened by the rounding rule (every printed Table A coordinate ±0.5), [0.071578, 0.154134] of `f_M`: man 5.869 to 12.638, woman 5.556 to 11.965. **Owed with item (c), not attached:** today's fixed 10 mm lies above it on small heads the corpus accepts (the woman of 1.409 m and 32.6 kg with `head` −3 is pinned outside it; review 11 counted 15 of its 830 grid bodies, all with `head` −3, against the narrower ±1 spread, and the count is not redone for this one) | **re-sourced** (2.25; 1.63 nearer the tragion than today's 10). The first draft's "confirmed" read ours against a spread mixing tabulated values, which under A6 are not in our frame; against the size-matched levelled specification ours lay 2.25 in front, outside its pitch's rounding. The pitch moves this depth by 3.35 to 4.74 mm, which levelling removes. A picture check's "behind the earlobe" is not supported. Medial: Robbins 13; 12 inside the tragion (levelling leaves it), ours `w_t − x_go` = 14.86; 15.71 |
| P13 | gonion `rise` | 0.5 of chin station to stomion | Robbins Table A, levelled: the gonion above the gnathion as a share `p` of the tragion-to-gnathion height, 37.77/108.42 = 0.348 (mid male), 23.89/85.60 = 0.279 (small female), 25.11/95.84 = 0.262 (large male); tabulated 0.320, 0.238, 0.231, not used. A first reading, with numerator and denominator ±1 after levelling, put `p` in mid male [0.336, 0.361], small female [0.264, 0.294], large male [0.249, 0.275]; it is narrower than the rounding rule and is not what the range uses (the next column) | **0.5; 0.5, kept** (`p` = (`y_go` − `y_M`)/(−`y_M`) = 0.2785; 0.2863; `y_go` −74.89; −67.16) | `p` in [0.262, 0.348] (a spread of three design points, levelled), that is `rise` in [0.455, 0.692]; [0.433, 0.673]; widened by the rounding rule (every printed Table A coordinate ±0.5), `p` in [0.243320, 0.362930], `rise` 0.403 to 0.732 (man); 0.381 to 0.713 (woman) | **kept; comparison listed.** Ours lies inside the three-point spread for both sexes. The levelled specifications are not taken: the two male specifications disagree beyond rounding (the mid male's band and the large male's do not overlap), and the 186-cm male reads below the 151-cm female, so the difference is the source's, not a sex difference |
| P14 | brow `end_drop`, `end_back` | 0, 0 | Gao (NC) only: lower margin's medial end 17.4 from the endocanthion, lateral end 15.9 from the exocanthion, over the pupil 9.5 from the upper lid (Caucasian men): distances, not heights | kept | not sourced | stays own. Compared (NC): the ends read within about 2 of the middle's height, as 0 says; not convertible. **Since BR7** (section 11, "The brow's own rule"): `end_drop` on both ends, `end_back` on `inner` only; `outer`'s depth is `rim_back` (Young 1993) behind the sellion |
| P15 | cheek `out` | 0.5 opening | not found (§1.6) | kept | not sourced | stays own |
| P16 | cheek `back` | 0.020 | not found (§1.6) | kept | not sourced | stays own |
| P17 | chin `end_radius` (`r_ch`) | 0.010 | not found (§1.1) | kept | not sourced | stays own |
| P18 | chin `forward` (derived from `r_ch`) | −10.01; −9.16 behind the stomion | Celebi Table 2 (measured): G vertical to Sn 5.2 ± 3.7; 5.8 ± 4.0, to Pg′ −1.9 ± 7.6; −3.5 ± 6.9: **Pg′ 7.1; 9.3 behind Sn** (B10's difference of means) | **kept, unresolved.** Ours, the pogonion behind the subnasale: `f_Sn` − (`f_M` + `r_ch`) = 104.00 − 92.00 = **12.0**; 98.79 − 87.63 = **11.2**: 4.9; 1.9 farther back than Celebi's means. Celebi's horizontal is 7° above sella–nasion; how it lies against our frame is not known (the first draft's "3° between frames" had no source and is removed); a tilt `φ` moves this by 59.2 sin `φ`; 53.4 sin `φ` (3.1; 2.8 at 3°, A6's example). Taking Celebi asks `r_ch` = 104.00 − 7.1 − 82.00 = 14.9; 98.79 − 9.3 − 77.63 = 11.9 | unresolved, see item (g) | **consistent with Celebi; kept** (pending (g), listed). For any correlation the difference's SD lies in [3.9, 11.3]; [2.9, 10.9]; taking the bound's lower ends, the man lies at most 1.26 SD from Celebi's mean and the woman at most 0.66 SD, so both sexes get the same verdict. Celebi's value breaks no relation (with `r_ch` 14.9; 11.9 the order of heights holds and no validity relation fails); it is kept only because taking it moves the chin DISTANCE_FIELDS 7.16 (e) was worked on, which item (g) redoes. B10 compared Pg′ with our "behind the lips"; the measure is behind Sn |
| F1 | face `scale` | 1 | a style number | kept | not sourced | stays own |
| F2 | face `join` | 0.003 | G2's width, not a measurement | kept | not sourced | stays own |
| F3 | eye `drop` (A1) | 0; 0 | Young #46, #111 (design values, male): the ectocanthus 120, the sellion 108 under the vertex: **the sellion 12 above the eye's outer corner** (small 12, large 12) | **0, kept, unresolved (listed).** `drop` is the pupil below the sellion (section 5; `y_p = y_s − eye_drop` in the code), and the code puts the outer corner (`opening`/2) sin `tilt` above the pupil: 0.996; 0.966 today, 1.257; 1.472 with F6's tilt. Young scaled by `tragion_top_of_head` over #129: the sellion (12/135) × `tragion_top_of_head` = 11.66; 11.24 above the corner (the woman: the man's ratio, her dimension), so Young's `drop` is 11.66 + 1.26 = **12.91**; 11.24 + 1.47 = **12.71** | unresolved, see item (f) (Young's three sizes all read 12) | **contradicted, unresolved (listed).** A1 as coded puts the **pupil**, not the outer corner, at section 4's `y_E` (17.37; 17.54, the corpus's ectocanthion): the outer-corner node sits 0.996; 0.966 above the corpus's ectocanthion today and 1.26; 1.47 above it after F6 (at 18.63; 19.01), so F6 widens that gap by 0.26; 0.51. Taking Young's value (`drop` 12.91; 12.71 with the outer corner at `y_E`) puts the sellion at 29.03; 28.78, fails section 4's glabella check (the engine's own estimate, 10 to 25 above the sellion: 32.79 − 29.03 = 3.76; 31.62 − 28.78 = 2.84) and moves every height of section 4: text item (f). A6 moves this by 1.26 mm per 3°. Young's menton to vertex scaled, 228 × 0.97146 = 221.5; 228 × 0.93685 = 213.6, against our 234.8; 220.6 |
| F4 | eye `set` | 0.012 | Young: as P5's sum. Wu (measured): the cornea 15.7 ± 1.8 ahead of the lateral orbital rim (Han Chinese) | **kept** | the sum's, P5 | **confirmed** as P5's sum. Wu is not convertible: the rim is not a node. Were the rim at the outer corner's depth (not shown), the cornea would lie 24.0 − 15.7 = 8.3 behind the sellion against `set` 12. **After build item (c)** `set` is derived, P5's sum less the radius (12; 11.1245 on the median two; 8.12 to 15.87 over the grid): "Item (c)'s text", below |
| F5 | eye `height` | 0.35 opening (9.996; 9.695) | Vasanthakumar (measured): fissure height over the pupil 11.30 ± 1.66; 11.58 ± 1.65, width 31.08 ± 1.79; 29.90 ± 2.18 | **height/width of one table, by sex: 11.30/31.08 = 0.363578; 11.58/29.90 = 0.387291**, on our opening (B1 Table 3): × 28.56 = **10.38**; × 27.70 = **10.73**. The ratio, not the 11.30, keeps the fissure's shape on the opening we measure (11.30 on 28.56 would be 0.396). Gao (NC) reads 0.37; 0.39 (Caucasian): within 0.01 | (11.30 ± 4.98)/31.08, widened by the rounding rule 6.300/31.085 to 16.300/31.075 = [0.2027, 0.5245]; (11.58 ± 4.95)/29.90, widened 6.610/29.905 to 16.550/29.895 = [0.2210, 0.5536] (a human range of one South Indian sample, n 100 by sex) | **re-sourced** |
| F6 | eye `tilt` (degrees) | 4; 4 | Vasanthakumar (measured): the angle from the line through the inner corners to the outer corner, 5.05 ± 2.47; 6.10 ± 2.85 | **5.05; 6.10**, as measured (the same definition as ours: inner to outer from level, front view). Gao (NC), read by B10 as 180° − its 2D angle: 0.8; 2.4 (Caucasian), 4.9; 6.0 (Chinese) | 5.05 ± 7.41, widened by the rounding rule 5.05 ± 7.43 = [−2.38, 12.48]; 6.10 ± 8.55, widened 6.10 ± 8.57 = [−2.47, 14.67] (a human range of one South Indian sample, n 100 by sex; another population can lie outside it: Gao's (NC) Caucasian men, 0.8 ± 2.75, reach −7.4, and such a face is reported, never refused) | **re-sourced** (South Indian; kept on the number) |
| F7 | mouth `forward` | −0.002 | Young #88 − #121: the lips' most protruding point 1 in front of the subnasale. Robbins clay: the top lip's middle 4 in front of the nose base (small female, large male). Celebi: the lips 2.4 to 3.9 in front of the Sn–Pg′ line | kept | not sourced | stays own for the stomion (every source reads the lips' front; ours is the stomion, where the lips meet: not convertible). **Revised by "The lips in depth" below:** the two lips' middles get depths of their own from Celebi, and the stomion is tied to them |
| F8 | mouth `open` | 0 | Celebi: the interlabial gap at rest 1.1 ± 1.4; 1.1 ± 1.7 | kept (refused above 0 until carving, G1) | not sourced | stays own (the lead's choice); compared |
| F9 | ear `tilt` (degrees) | 15 | Acharya (measured): 15.1 right, 14.6 left, sexes pooled, n 40 | **14.85** ((15.1 + 14.6)/2), both sexes | not sourced (the printed 0.77° reads as a standard error: not used) | **re-sourced** (weak: one small sample, labelled) |
| F10 | ear `thickness` | 0.006 | not found | kept | not sourced | stays own |
| F11 | brow `ridge` | 0.012 | not found (§1.5) | kept | not sourced | stays own |
| F12 | brow `height` (since BR7: `drop`) | 0.025 (since BR7: `drop` 0) | Gao (NC) only: the lower margin 9.48; 10.93 above the upper lid at the pupil | kept | not sourced | stays own. Compared (NC): the lower margin at 9.48 + 10.38/2 = 14.7; 10.93 + 10.73/2 = 16.3 above the pupil; ours is the brow part's peak, not its margin. **Since BR7** (section 11, "The brow's own rule"): `height` is replaced by `drop`, default 0, −0.005 to 0.005, the engine's own: the peak at the glabella's height less `drop` |
| F13 | brow `length` | 1.6 opening (45.70; 44.32) | Gao (NC) only: the lower margin's curve 69.5; 61.4 | kept | not sourced | stays own. Compared (NC): a curve against our chord, not convertible; far apart |
| F14 | cheek `prominence` | 0.008 | not found (§1.6) | kept | not sourced | stays own |
| F15 | cheek `drop` | 0.025 | not found | kept | not sourced | stays own |
| F16 | chin `breadth` | 0.30 jaw (35.90; 32.70) | not found (§1.1) | kept | not sourced | stays own |

**Counts:** re-sourced 6 (P6, P11, P12, F5, F6, F9); confirmed or kept, estimate kept with a
comparison, 3 (P5, F4, P13); contradicted or unresolved, listed, with no source range, 3 (P1, F3
contradicted; P18 consistent with Celebi, pending (g));
the engine's own, not found, 22. The menton's bisection bracket (section 4) is not a number of a
node; B10 has nothing on it.

**Filed numbers compared** (not the engine's own; nothing changes): nose `projection` 21.1; 19.8
(NIOSH, measured) against Young's 24 (design value) and Robbins's clay 17; 16 (large male; small
female), levelled 17.46; 16.81; nose `length` 52.0 against Young's 51 (#100) or 53 (his heights,
P6); nose `breadth` 36.4 against Young's 36; ear `length`, `breadth`, `protrusion` (corpus) 64.2,
36.1, 23.2 against Young's 66, 38, 22; eye `opening` 28.56; 27.70 (B1 Table 3) against
Vasanthakumar's 31.08; 29.90; the corpus's ectocanthion `y_E` 17.4; 17.5 above the tragion (where A1
as coded puts the pupil; the outer-corner node is at 18.63; 19.01 after F6) against Young's
ectocanthus 15 (scaled 14.6).

**Women.** B10 has almost no female depth. Per number: F5 and F6 are her own rows (Vasanthakumar);
P6, P11 and F3 are the man's ratio on her own dimension (her nose length, ear length,
`tragion_top_of_head`), labelled "the engine's own extension"; Robbins's small female is no check
of her P6 (9.61 as a levelled same-table ratio, against 11.82); P5's comparison is the man's 24
scaled by her head length over Young's (22.33); P12 is re-sourced to Robbins's small-female
specification, levelled, as a ratio on her own `f_M`; P13 is kept, with the three levelled
specifications compared; F9 is pooled. No female
depth from a measured survey exists in B10.

**The relations, checked on the new defaults** (numbers man; woman):

- *The order of heights* (section 4): none of its nodes moves (P13 and F3 are kept): menton
  −103.8; −94.1 < chin −93.8; −84.1 < gonion −74.9; −67.2 < stomion −56.0; −50.2 < subnasale
  −34.6; −30.7 < zygion 0 < sellion 17.4; 17.5 < glabella 32.8; 31.6 < vertex 131.1; 126.5 holds.
  The nose tip (P6) at −34.63 + 12.75 = −21.88; −30.66 + 11.82 = −18.84 lies between the subnasale
  and the sellion.
- *Each fissure on its own side:* `spacing`/2 − (`opening`/2) cos `tilt` = 32.01 − 14.28 × cos 5.05°
  (0.99612) = 17.79 > 0; 30.86 − 13.85 × cos 6.10° (0.99434) = 17.08 > 0. Holds; it holds at every
  tilt in the human range, since `spacing`/2 exceeds `opening`/2.
- *The fissure on the eyeball:* `opening` ≤ 2.6 `radius`: 28.56 ≤ 31.23; 27.70 ≤ 30.47 (unchanged);
  `height` ≤ 2 `radius`: 10.38 ≤ 24.02; 10.73 ≤ 23.44. Holds, and at the human range's top (0.524 ×
  28.56 = 14.97; 0.553 × 27.70 = 15.32).
- *The gonion's domain* `y_1 < y_go < y_Sto`: `rise` 0.5; 0.5, inside (0, 1), and over the
  whole spread of `p` (`rise` 0.455 to 0.692; 0.433 to 0.673); widened by the rounding rule, the
  man's `rise` 0.403 to 0.732, the woman's 0.381 to 0.713. Holds.
- *The sellion as the profile's deepest point* (`g_skull` > 1.2; 0.8): `skull_forward` kept at 4.
  Holds.
- *The glabella 10 to 25 above the sellion* (section 4: the engine's own estimate of a plausible
  range, not a validity relation; `y_G` is the engine's skull station): 15.4; 14.1. Holds. F3's
  value would fail it (3.77; 2.84): listed, and item (f) treats the check as an assumption in doubt.
- *Twins:* the re-sourced numbers are shared by each pair; `centre_rise` and `tilt` are components
  the mirror leaves (the rise is along `y`; the tilt is read from inner to outer on each side), so
  `mirror_twin` gives each twin its partner's reflection as before.

**Populations as sets.** A population is declared as data: a **name**, and a list of **overrides**,
each a number's name, its value and its sample (source id, population, n, sex, age, statistic). A
set is applied by section 3's rule: the person's value times the set's mean over the baseline
source's mean **of the same dimension**, so a set moves a feature in proportion and the person's
own size still comes from the corpus; a number the set does not give keeps the baseline; a sex the
set has no row for keeps the baseline, and the build's answer says so. A set never refuses for its
population; it is refused only for a number name the plan does not have, a definition that does not
match the baseline's (the set records the match), or a source that is non-commercial. **Worked
example, from usable sources only:** set `usaf-flying-1967` overrides `lateral_malleolus_height` for
men with White 1982 Table 10a (USAF flying personnel 1967, men, n 2420, measured mean 70.4, SD
5.4, public domain): the median man's value times 70.4/72.9 = 0.96571 (ANSUR II's mean, B10 §2.3);
its human range 70.4 ± 16.2 = [54.2, 86.6]; the woman keeps ANSUR II's, said. White's definition
("to the midpoint of the outer ankle bone") and ANSUR II's are each the source's own words; that they
are one landmark is the set's recorded claim, not checked here. The recipe word and its syntax are
build work (item (e)).

**What the pictures should show after the change** (a nodes view framed on the head, the side and
front views, the median man; woman; read against the nodes' numbers, since every move is a few
millimetres):

1. Side view: `head.nose.tip` is 4.95; 4.59 higher than before, at the same depth; `head.nose.base`
   and `head.face.sellion` do not move.
2. Side view: the ear's five nodes (`top`, `bottom`, `front`, `back`, `rim`) are 3.89; 3.60 lower,
   at the same depth; the tragion does not move. Today `front`, `back` and `rim` sit at the
   tragion's height (`y` = 0 in `facies.rs`), not the centre's: item (c) moves them with the centre.
   `top` and `bottom` also turn with F9 (15° to 14.85°) about the centre, so they are not at quite
   the same depth: `top` is 0.022; 0.020 higher and 0.081; 0.075 farther forward than the centre's
   drop alone puts it, `bottom` as much lower and farther back.
3. Front view: on each side the outer corner rises against the inner by 28.56 × (sin 5.05° −
   sin 4°) = 0.52; 27.70 × (sin 6.10° − sin 4°) = 1.01 more than before; `upper` and `lower` are
   0.39; 1.03 farther apart.
4. Side view: the gonion is 2.25; 1.63 nearer the tragion in depth (`f_go` 7.75; 8.37 from 10), at
   the height it had (P13 is kept).
5. Every other face node is at the place it had (the pogonion, menton, sellion, the brows): a pin
   of the asked points, not a reading by eye. The eyes' depth is the exception, on the woman only:
   her `set` goes from 12 to 11.1245, so her five eye nodes on each side come 0.8755 forward; the
   man's do not move (review 14).

**The build list of this section** (one coder an item):

- (a) **The source range on a number** (`nervus::vinculum`'s `Number`, `homo::facies`'s
  `Face::check`): the range with its kind (a human range of a named sample, a spread of design
  points, or not sourced) beside the generator's range, which is unchanged; a number listed
  unresolved (P1, F3, P18) carries none and names the text item that resolves it. A range may sit
  on a named sum of numbers (P5's `set + back`), read as that sum. The rounding rule of "Ranges" is
  applied to every source range, and computed where the text has not (P12's spread, F5's human
  range, the woman's widened P13 `rise`). A default outside its source
  range refuses the plan by name; the rule applies only to numbers that have one. **An attached
  range must hold on every body the corpus accepts with today's defaults**, or it is owed with
  item (c): P12 (its fixed 10 mm lies above the range on small heads) and P5 (the sum `set + back`
  on small heads) are owed so, beside P6 and P11. A recipe's value
  outside it and inside the generator's is reported, never refused. Tests: every default that has a
  attached source range inside it on the median two and the forty, and no body the corpus accepts
  refused by one (the grid test over all 4,476, which is ignored by default and run by hand when
  the face's code changes); P1, F3 and P18 carry none and say so; a
  seeded default outside its range refused; the styles of section 5 build, reported.
- (b) **The sample on a filed number:** population, n by sex, age, statistic (measured mean, design
  value, dummy specification, clay point), licence (public domain, CC BY, unclear and used), and
  "compared against" records that never feed a value. Tests: a source id naming Gao 2025 or Alabi
  2016 as a source refuses the plan; every Young and Robbins number says its statistic. As built,
  a number filed in B10 must carry its sample (`vinculum::SAMPLED_FILES`); B1's and B9's filed
  numbers carry none yet, and their samples are owed.
- (c) **The six re-sourced defaults** (P6; P11 as a ratio of the ear's length; P12 as a ratio of
  `f_M` by sex; F5, F6, F9), each with its source id as "Source ids" gives it
  (`B10-measured-landmarks-hands-feet-trunk.section1_2`, `.section1_3`, `.section1_7`, and for P12
  `.table-a`), the file's values beside it
  (`_filed`; Robbins's tabulated and levelled both, with the pitch), the woman's extensions
  labelled, and pins to 1e-6 m. **The corner's depth behind the sellion, the sum `set + back`,
  becomes a ratio of the head's length**, `ρ` = 0.120348300, the median man's 24.010 over his
  199.504272, and `set` = `ρ` × head length − `radius`, the eyeball's radius staying the filed
  measured value (the engine's own estimate; the lead's decision, 2026-12-07, which replaces "`set`
  becomes a ratio of the head's length"). Why: the fixed 12 mm puts 7 of the forty outside P5's
  range, and `set` alone as a ratio still left 46 of the grid's 4,476 bodies outside it (30 women,
  16 men, all `head` −3); the sum as a ratio lies inside P5's range on every body, so **P5 is
  attached** with this item. **The ear's `front`, `back` and `rim` nodes move with its centre**
  (they sit at `y` = 0 in `facies.rs` today, not at the centre's height). **Section 4's C3 burial
  figures are redone as text first** at F5's new lid edge (12.18; 12.17 above `T`, from 12.37;
  12.69): done below ("Item (c)'s text"). Tests: each default against the B10 values as typed; the
  relations above on the median two and the forty; P5 attached and no body refused by it over the
  grid (`the_face_emits_over_review_4s_grid`, ignored by default, run by hand). Owed: the burial by 7.1's
  reading is not pinned by any test (no instrument reads it; review 14). Depends on (a), (b).
- (d) **The comparisons as readings**, pinned and never targets: glabella over sellion (P1), the
  corner behind the sellion (P5), the face's depth from the tragion at the sellion, the outer corner
  and the glabella (P1, P5, item (f)), the gonion's depth against the other two levelled
  specifications (P12), its `p` against the three levelled specifications with their rounding
  bands (P13), Young's heights against section 4's (F3), the pogonion against Celebi
  (P18). A reading that moves fails. Gao's comparisons for P14, F12 and F13, the Robbins clay
  comparison on P6 and Wu's on F4 are attached with this item, not with (b). Depends on (b).
- (e) **Population sets as data:** a set's name and overrides with samples, applied by section 3's
  rule; the worked example as a test; a set without a female row leaves her baseline and says so;
  the refusals named above. Depends on (a), (b).
- (f) **Text item A1′: the face's heights and its depth from the tragion.** It resolves P1 and F3.
  (i) *Heights.* A1 as coded puts the pupil at the corpus's ectocanthion height `y_E`; Young puts the
  sellion 11.66; 11.24 above the outer corner, `drop` 12.91; 12.71. Young's scaled heights also put
  the subnasale 9.37; 6.31, the stomion 8.37; 4.32 and the menton 13.45; 6.97 higher than ours.
  The assumptions in doubt are named: A1, and section 4's glabella check with its skull station
  `y_G`, both the engine's own. Both anchors are tested: the outer corner at `y_E` and the sellion
  11.66; 11.24 above it (sellion 29.03; 28.78: `f_S` = √(126.8² − 74.7² − 29.03²) = 98.26;
  √(120.0² − 70.2² − 28.78²) = 92.97; the glabella check reads 3.76; 2.84), and Young's
  tragion-anchored sellion (26.23; 25.30 above `T`: `f_S` 99.04; 93.97; the check reads 6.56;
  6.32), each against Young's `f_S` scaled, 95.84; 91.18 (2.4 mm left on the first anchor, 3.2 on
  the second, for the man). Robbins's glabella, levelled, lies 29.85 above the tragion (mid male;
  small female 27.10, large male 33.15; tabulated 37), below today's `y_G` of 32.8: it does not
  rescue the check. What hangs from the heights: every height of section 4, the menton, C3 (the
  eyes against the column, at `drop` 0 in "Item (c)'s text"), and the
  head-height target of `homo_unheld`, which adds the face length to the eye's height. (ii) *The
  face's depth from the tragion.* Measured from the tragion, our whole face lies in front of Young's
  scaled: 5.14; 4.54 at the sellion, 4.60; 3.16 at the outer corner, 5.96; 5.86 at the glabella,
  while the frame-free checks agree (P1, P5). The item decides between moving the face's depths
  (`f_S`, `f_Sn`, `f_M`: section 4's `D_P`, `w_t`, A5 and A1; then every face node's depth:
  sellion, subnasale, stomion, menton, pogonion, chin sides, eyes, nose, mouth, brows, cheeks,
  glabella) and moving the tragion and `T` (A5; then `tragion_l`/`_r`, the gonion's `f_go` and the
  ear's nodes), and lists what hangs from each. Written and reviewed before build item 8. **Now.**
  (Written below, "Item (f)'s text"; reviewed once and corrected after it.)
- (g) **Text item: the chin against Celebi**, which P18 is kept pending: Celebi's means taken
  (`r_ch` 14.9; 11.9) or not, how Celebi's horizontal lies against our frame, and DISTANCE_FIELDS
  7.16 (e) redone for the new chin. After (f), whose heights it reads.
- (h) **Pictures, for the lead:** the head-framed nodes view before and after (c), through the
  picture check with the five statements above. Depends on (c) and the nodes view's readability
  slice.
- (i) **The head-height gauge, asked layer** ("The head-height gauge", below: readings H1 to H5
  on the nodes' asked points, instruments in `nervus` calibrated in the gate with the
  closed-form case and seeds s1 to s4; `homo_unheld`'s head row split into the construction's
  share and the form's, the composite a reference). The first half of section 9's item 10; it
  needs no head built. Depends on the nodes as built (section 9, items 1 and 5). H1 and H2 are
  held at 1% without the floor as regression guards (exact by construction, not evidence); H3 is
  reported per body under every anchor and held under none until request 16 is answered (the
  lead's, 2026-12-08). **Its place in the order: after (f1).** Its pins are the readings of the
  corner as (f1) places it, where H3 reads 0 on every body (a regression guard of (f1)). Since H3
  is not held, (i) may be coded before (f1) lands, pinning today's −1.10%; −1.35%, and its pins
  move with (f1). **How H3 meets (f2):** under A-ratio or B′ H3 departs from 0 off the medians
  ("The head-height gauge", HG5's grid table) and is reported per body, never held, so (f2) does
  not fail (i)'s grid test; the grid's spread of H3 under the chosen anchor is pinned as a
  reference with (f2).
- (j) **The gauge's got layer**: a node `head.vertex` with its upward ray; H1 to H5 on the got
  points, held only where the two bands fit inside the tolerance; seeded faults on the built head
  (a dent at the menton, a crown 1% low). Depends on section 9's items 8, 9 and 12 (the corner is
  an `Extreme` node).
- (k) **The eye's filed numbers from the orbit** ("The orbit, placed (item O)", OR2 1 and 2): the
  `radius`'s human range attached with its exact ends; the cornea's radius and limbus as numbers
  with their sample (Hartmann 2024, by sex), **together with the globe's sphere moved back** so
  that the two spheres meet at the limbus (1.244; 1.213 with the radius kept, or the radius
  11.438; 11.164 with the axial length kept: OR2 2; the item says which), since as two spheres
  sharing the apex the cornea lies inside the globe and is never seen; item (c)'s burial figures
  redone as text with the cornea. Depends on (a), (b).

**Item (c)'s text: the eyes against the column at the new lid edge, and the corner's depth as a
ratio** (2026-12-07, text only; nothing is built. Corrected after review 13 of the nodes lane, and
recomputed under the lead's new decision of the same day, below.) It redoes section 4's "The eyes
against the column (C3), derived" with F5's new `height` and the new rule for the eye's depth.
Millimetres, man; woman. The arithmetic was done in f64 and is rounded here; the item's tests pin
the defaults, the sums and the grid's extremes of `set`, and no test pins the burial figures (below).

*The decision (the lead's, 2026-12-07; the engine's own estimate).* The first draft of this part
made `set` a ratio of the head's length, with `back` the fixed eyeball radius. Under that rule
P5's sum still fell outside its range on 46 of review 4's 4,476 grid bodies (30 women and 16 men,
every one with the `head` trait at −3), so P5 could not be attached (item (a)'s rule). The rule
now: **the corner's depth behind the sellion, the sum `set + back`, is a ratio `ρ` of the head's
length** (it is what Young measured, P5). The eyeball's `radius` stays the filed measured value,
not scaled: an adult eye varies little with the size of the head (the engine's own reasoning, not
sourced). So `back` = 1 radius as before, and `set = ρ × head_length − radius`. `ρ` is the median
man's sum over his head length, so his values do not move:

`ρ` = (12 + 12.01) / 199.504272127 = **0.120348300** (0.120348300034 to twelve figures). The head
length is the median man's as the code reads it (`Body::typical(Male)`'s `head_length`, the row's
regression at the survey's mean stature and weight, `ansur_data.rs`); the row's printed mean,
199.505, would give 0.120347861, which moves the man's sum by 1e-4 mm. The coder takes the first
and names it.

*(1) P5 holds for every head length.* P5's range is itself proportional to the head length:
(23 − 1) to (25 + 1) times the head length over Young's 204, the rounding rule applied, that is
**0.107843137 to 0.127450980** of the head length. `ρ` = 0.120348300 lies inside, 0.012505 above
the lower ratio and 0.007103 below the upper. The sum is `ρ` times the head length on every body,
so it lies in P5's range on every body the corpus can make, whatever its head length: **P5 can be
attached**. On the median two: 24.010 in [21.515, 25.427]; 22.844 in [20.471, 24.193]. Against
Young scaled (23.47; 22.33) ours is 0.54; 0.51 more (the woman's was 1.39 more under the fixed 12).

*(2) The median woman.* `set` = 0.120348300 × 189.819691 − 11.72 = 22.8445 − 11.72 = **11.1245**
(from 12, 0.8755 less).

*(3) Over the grid* (review 4's 4,476 bodies, drawn from the corpus rows as review 13's program
does: `c0 + c1·stature + c2·weight + Σ t·z`, no build). The head length runs 164.851 to 219.217
(women) and 171.491 to 231.645 (men):

| Body | Head length | Sum `ρ H` | `set` |
|---|---|---|---|
| least woman (1.4095 m, 32.58 kg, `head` −3) | 164.851 | 19.840 | **8.120** |
| greatest woman (1.8285 m, 136.07 kg, `head` +3) | 219.217 | 26.382 | **14.662** |
| least man (1.4915 m, 34.22 kg, `head` −3) | 171.491 | 20.639 | **8.629** |
| greatest man (1.9925 m, 172.16 kg, `head` +3) | 231.645 | 27.878 | **15.868** |

Every grid body's `set` lies in 8.12 to 14.66 (women), 8.63 to 15.87 (men), inside the generator's
range for `set`, −5 to 30 (`facies.rs`), and well above `c_lid`'s 3. No validity relation in
`facies.rs` reads `set` (they read `opening`, `height`, `radius`, `spacing` and `tilt`). At the
four bodies above, station 6's breadth (below) is real and narrower than station 5's. This is a
reading of the corpus rows by the text's construction, not of the built code; the grid test is the
coder's.

*(4) F4* (the eye's `set`, "kept, confirmed as P5's sum") is no longer a number of its own default:
`set` is derived, the sum less the radius. Its default becomes `ρ × head_length − radius` (12;
11.1245 on the median two), its unit stays metres, and P5's source range is attached on the sum it
shares with `back`.

*Inputs, each with its place.* Section 4's construction on the median body, as `facies.rs` builds
it: `f_S` 100.975401; 95.724498, `f_c` 32.798133; 31.050639, `y_Sn` −34.629825; −30.664091, `f_Sn`
104.004875; 98.788117, station 5's half breadth `bizygomatic_breadth`/2 = 71.311282; 66.882470;
`y_S` = 17.370778; 17.536353 from `Body::typical` (section 4's pinned 17.370364; 17.536045 differ
by 4e-4 mm; the effect on every figure here is under 0.001 mm). `x_e` = `interpupillary_breadth`/2
= 32.007786; 30.853797 (the corpus row on the median body; section 4's 32.0; 30.85 are these
rounded). `opening` 28.56; 27.70 (section 5, B1 Table 3). The eyeball's `radius` 12.01; 11.72
(section 5, B9). F5's ratio 0.363578; 0.387291, so `height` = 10.383784; 10.727960 (the table, F5).
`c_lid` 3 (section 4, the engine's own). **`drop` 0: F3 is contradicted and unresolved** (Young
gives 12.91; 12.71, which moves the pupil and the lid edge about 13 mm down, below station 5);
everything in this part holds at `drop` 0 only, until text item (f). For the 7.1 reading, station
4's half breadth is linear in height between stations 2 and 5 (section 4's table: 60.4537;
55.7532) and station 7 is the table's (half breadth 20; front `head_length/2 + 4 − f_c`, at `y_G`
32.786250; 31.618387).

*The cornea* is taken as the eyeball's own sphere, its apex the pupil at `f_P = f_S − set`, so at a
height `h/2` under the pupil it lies at `f_P − r + √(r² − (h/2)²)`. This is **the engine's own
assumption** (the old paragraph's reading). A real cornea is more curved than the globe and
recedes faster below its apex, which only adds burial.

*Two readings of the column.* (i) **7.1's** (DISTANCE_FIELDS 7.1 and 7.12, `caro`'s `slopes`): the
half breadth `A` and `q⁺ = B⁺/A` are Hermite pieces through the stations, slopes the harmonic mean
of the neighbouring rises and level where they differ in sign. Between stations 5 and 6 `A`'s
slope is level at station 5 (4 to 5 rises, 5 to 6 falls). **This is the field's own reading, as the text's arithmetic: no test
pins it, because no instrument reads a burial yet (owed).** (ii) **The linear reading**, the old paragraph's (breadth and front linear in
height between stations 5 and 6, station 5's front linear between stations 4 and 6, `d_5` =
69.189246; 65.788457): kept only to compare with the old figures. In both, the section is an
ellipse (squareness 2), its front at `x_e` is `f_c + B √(1 − (x_e/A)²)`, and the burial is that
less (the cornea there less `c_lid`).

*The fissure's lower edge* (`height`/2 under the pupil, at the pupil's `x`): 17.370778 − 5.191892
= **12.1789**; 17.536353 − 5.363980 = **12.1724** above `T` (item (c)'s 12.18; 12.17). Today's, at
0.35 `opening` (half 4.998; 4.8475): 12.373; **12.689** (section 4 and item (c) wrote the woman's
as 12.65, from rounded inputs).

*Station 6's breadth* (`b_e = x_e / √(1 − (1 − a/d_6)²)`, `a = set + c_lid`, `d_6 = f_S − f_c` =
68.177268; 64.673859):

- man: `a` = 15, `b_e` = **51.1472** (section 4's 51.2, rounded); `f_P` = 88.9754. Unchanged.
- woman: `a` = 11.1245 + 3 = **14.1245**, `1 − 14.1245/64.673859` = 0.781603, `b_e` = **49.4631**
  (today 48.1812, section 4's 48.2); `f_P` = 95.724498 − 11.1245 = **84.6000** (today 83.7245).

At the pupil the column is still exactly `c_lid` behind the cornea, by construction.

*At the new lid edge, the decision applied:*

| | Man | Woman |
|---|---|---|
| the cornea at the lid edge, `f_P − r + √(r² − (h/2)²)` | 88.9754 − 12.01 + 10.8298 = 87.7952 | 84.6000 − 11.72 + 10.4205 = 83.3005 |
| less `c_lid` | **84.7952** | **80.3005** |
| the column's front at `x_e`, 7.1 (the text's arithmetic, not pinned) | **90.7220** | **85.9570** |
| **burial, 7.1 (the text's arithmetic, not pinned)** | **5.93** | **5.66** |
| the column's front at `x_e`, linear (comparison) | 89.5409 | 84.7775 |
| burial, linear (comparison) | 4.75 | 4.48 |

Today's defaults (`set` 12, `height` 0.35 `opening`) give 5.69; 5.59 by 7.1 and 4.54; 4.39 by the
linear reading. Section 4 printed 4.6; 4.4 and the man's column as 89.5: those come from the
rounded `b_e` 51.2 and `x_e` 32.0 (column 89.452), so the man's 4.6 is a rounding of
intermediates; the woman's 4.4 agrees. Over the grid, by the same construction at `drop` 0, the
least burial is 4.33 (man) and 4.53 (woman) by 7.1 and 3.59; 3.72 by the linear reading (the 7.1
figures there take station 7 at the median body's `y_G`, a station of the head bone the text does
not give per body; the linear ones do not read station 7).

*The conclusion, at `drop` 0 and until text item (f):* at the new lid edge the column lies 5.93;
5.66 in front of the cornea less the lid (7.1; the linear reading 4.75; 4.48), so the eyes are
still buried below the pupil, and section 4's conclusion stands (the eyes nodes and numbers only on
the body; text item O before the eyes are built anywhere). Item (f) moves the pupil's height and
with it every figure here (C3 is among what hangs from the heights).
(Re-scoped by "Item (f)'s text", 9: under either buildable anchor the column covers the pupil itself.)

**Item (f)'s text: the face's heights and its depth from the tragion** (2026-12-07, text only;
nothing is built; reviewed once, by a reviewer's own recomputation, and corrected after it). It resolves item (f) in its own order. Millimetres, man; woman, on
the median bodies (`Body::typical`), computed in f64 by section 4's construction with only the named
input changed, and rounded here; "the grid" is review 4's 4,476 bodies drawn from the corpus rows
as review 13's program does (no build). Young's heights are scaled by `tragion_top_of_head` over his
#129 (135): 0.971457; 0.936854; his depths by `head_length` over his #59 (204): 0.977962; 0.930489.
`set` is item (c)'s (`ρ` × head length − radius). The figures are the engine's arithmetic on filed
numbers; every choice of the engine's own is marked.

*Sources, or a mix of sources?* The sellion's rise of 11.66; 11.24 over the outer corner comes from
Young's 12 alone (a design value, male). No corpus dimension constrains the sellion's height: the
corpus has no vertex to menton and no sellion height (A1 says so). `menton_sellion_length` is held
under every anchor by construction; `tragion_top_of_head` and, on the median, the eye height are
held under A-ratio; the chin arc and the bizygomatic breadth do not move. So **no measured corpus
dimension breaks on the medians.** (Corrected after review 18: off the medians A-ratio departs
from the survey's eye height by more than 1% on about half of real bodies; "The head-height
gauge", HG5.) The only thing that breaks there is `homo.rs`'s head-height target, which is itself
built on assumption A1 (the eye height plus a straight length taken as vertical), not a
measurement. The mixing is narrower than "Young's head on the corpus's": A-ratio puts Young's 12
on the corpus's outer corner, which sits 2.80; 3.48 above Young's scaled corner (vertex to corner
113.78 in the corpus against 116.57 for Young scaled, the man).

*(i) Heights.*

**1. What the corpus pins: the outer corner.** Section 4 reads the corpus's `eye_height_sitting` as
the ectocanthion's, so `y_E` = 17.37; 17.54 is the **outer corner's** height. The code puts the
pupil there (`y_p = y_s − eye_drop`, `y_s = y_E`, `drop` 0), and the outer corner `k` = (`opening`/2)
sin `tilt` above it: 0.996; 0.966 at tilt 4°, 1.257; 1.472 at F6's 5.05°; 6.10°. That is the code
against its own source, whatever the sellion does. **Resolved: the outer corner at the anchor of 3
below, the pupil `k` under it** (on the median, 16.11; 16.07). No filed source contradicts it. **To
confirm from the source:** ANSUR II's definition of eye height, sitting (to the ectocanthus) and the
head's posture in it are not filed in the library (the same request as A6's).

**2. The sellion above the outer corner.** Young #46 − #111: 12 at all three sizes (117 − 105,
120 − 108, 122 − 110). Scaled, `s` = (12/135) × `tragion_top_of_head` = 11.66; 11.24. No other filed
source gives it (3D Facial Norms, NIOSH and Karaca give lengths, not heights); A1's 0 is the
engine's own and is contradicted. Scaled instead by `menton_sellion_length` over Young's sellion to
menton height (228 − 108 = 120), it would be 12.26; 11.31: inside the range of 5, not taken (the F3
row's scale is kept).

**3. Where the pair sits on the head (A1′).** Five anchors, each on the median two and the grid
(section 4's order of heights, the sellion below the glabella station `y_G` included; `y_G` is the
head bone's station at t 0.25, so a fixed share of `tragion_top_of_head`):

| Anchor | outer corner | sellion | median sellion | grid |
|---|---|---|---|---|
| A1 kept, the corner moved (1 only) | `y_E` | `y_E` | 17.37; 17.54 | holds; contradicted by Young (2) |
| A: per body | `y_E` | `y_E + s` | 29.03; 28.78 | **the sellion above `y_G` on 563 men and 799 women** |
| B: Young's sellion from the tragion | `y_E` | (27/135) tth | 26.23; 25.30 | the pupil above the sellion on 12 women, a relation the plan's order list (`facies.rs`) does not hold, so nothing in code refuses them; the outer corner above the sellion on 80 women and 11 men; `s` per body −2.89 to 17.93, outside F3's range |
| **A-ratio**: the median's share | `ρ_E` tth, `ρ_E` = 0.132453; 0.138654 (each sex's median `y_E` over its tth) | `ρ_E` tth + `s` | 29.03; 28.78 | holds on every body |
| **B′**: Young's shares | (15/135) tth | (27/135) tth | 26.23; 25.30 (corner 14.57; 14.05) | holds on every body |

*Why A fails.* `y_E` = tth − (`sitting_height` − `eye_height_sitting`) is a difference of three
regressions, and it falls with stature: −0.0240 mm per mm (man), −0.0317 (woman) at a fixed weight
(`ansur_data.rs`: the stature coefficients 0.01396 − 0.39328 + 0.35532; 0.01328 − 0.39404 +
0.34909). Over the grid it runs 8.93 to 25.89 (men) and 8.06 to 27.63 (women): 0.067 to 0.205 and
0.063 to 0.224 of tth. Young's ectocanthus above his tragion (#129 − #46) is 15 at all three sizes,
over 205 mm of stature: a slope of 0 within ±0.0098 per mm by the rounding rule; the corpus's over
the same span, at a fixed weight, is a fall of 4.9; 6.5. The glabella station does not follow
`y_E`, so a per-body sellion crosses it. **Today's A1 drifts the same way:** over the grid the
glabella stands 5.57 to 24.66 (men), 3.27 to 24.22 (women) above the sellion, so section 4's
check of 10 to 25 already fails on part of the grid (it is pinned on the median only).

*What each moves* (median; today is A1 as coded; A-ratio is A on the median two):

| | today | A-ratio | B′ |
|---|---|---|---|
| sellion `y_S` | 17.37; 17.54 | 29.03; 28.78 | 26.23; 25.30 |
| pupil `y_p` | 17.37; 17.54 | 16.11; 16.07 | 13.31; 12.58 |
| subnasale; stomion | −34.63, −55.97; −30.66, −50.23 | −22.97, −44.32; −19.42, −38.98 | −25.77, −47.12; −22.91, −42.47 |
| menton `y_M` | −103.80; −94.10 | −93.53; −84.22 | −96.14; −87.45 |
| ours less Young: sellion, subnasale, stomion, menton | −8.86, −9.37, −8.37, −13.45; −7.76, −6.31, −4.32, −6.97 | +2.80, +2.29, +3.29, −3.18; +3.48, +4.94, +6.92, +2.91 | 0, −0.51, +0.49, −5.80; 0, +1.45, +3.44, −0.32 |
| gonion `y_go` (Robbins levelled 70.6 under the tragion, mid male; 61.7, small female) | −74.89; −67.16 | −63.92; −56.60 | −66.63; −59.96 |
| `f_S`; `f_Sn` | 100.98, 104.00; 95.72, 98.79 | 98.26, 107.18; 92.97, 101.60 | 99.04, 106.55; 93.97, 100.87 |
| `f_M` (so `f_c` = 0.4 `f_M`, the column's line) | 82.00; 77.63 | 93.54; 88.25 | 90.85; 85.05 |
| P18, the pogonion behind the subnasale (Celebi 7.1; 9.3) | 12.01; 11.16 | 3.64; 3.35 | 5.70; 5.82 |
| P13's `p` (range [0.2433, 0.3629]); P12's `f_go` | 0.2785, 7.75; 0.2863, 8.37 | 0.3165, 8.84; 0.3279, 9.52 | 0.3070, 8.58; 0.3144, 9.17 |
| head height `y_V − y_M` (Young 228 scaled: 221.49; 213.60) | 234.94; 220.58 | 224.67; 210.69 | 227.29; 213.92 |
| `homo.rs`'s head-height target, sitting − eye + `menton_sellion_length` (236.42; 222.03): ours over the target, less 1, as `homo_unheld` reads it | −0.63%; −0.66% | **−4.97%; −5.11%** | **−3.86%; −3.65%** |
| the same, the target over ours, less 1 | +0.63%; +0.66% | +5.23%; +5.38% | +4.02%; +3.79% |
| the glabella over the sellion, in height | 15.42; 14.08 | 3.76; 2.84 | 6.56; 6.32 |
| subnasale to menton (3D Facial Norms sn–gn scaled, 70.04; 63.50) | 72.58; 66.87 | 71.86; 66.16 | 72.10; 66.45 |

The menton rises less than the sellion and comes forward: `y_M² + f_M²` = `D_M² − w_t²` whatever
the sellion's height (section 4's `f_M(y)`), so the menton slides on that circle. **Held measures:**
`menton_sellion_length` is held by construction under every anchor (the menton's root; its bracket
holds on the grid); **the chin arc does not move** (`|(y_M, f_M)|` is fixed, so the half ellipse
reads 331.43; 307.41 against 331.65; 311.01, −0.07%; −1.16%, under every anchor); the
bizygomatic breadth, the skull's three and the neck do not move. **The zygion nodes do move:** their
depth is `f_c` = 0.4 `f_M`, so under A-ratio they come forward from 32.80 to 37.42 (+4.62) and
31.05 to 35.30 (+4.25).

*The menton's root, re-proved.* Section 4 proved the root unique from "on `Y`, `f_M(y) < f_S`".
**Under the anchors of (f) that premise is false:** under A-ratio at the top of `Y` `f_M` is 104.30
against `f_S` 98.26 on the median man (97.73 against 92.97 on the woman), and it fails on 4,473 of
the 4,476 grid bodies; under B′ on 3,935 of them (2,175 men, 1,760 women; both medians too). It
fails today on 580 grid bodies (355 men, 225 women), the medians not among them. The argument for
every anchor is instead this. With `f_M(y) = √(D_M² − w_t² − y²)`, `f_M′ = −y / f_M`, so
`h′(y) = −2(y_S − y) + 2(f_S − f_M) y / f_M = −2(y_S − f_S y / f_M(y))`, exactly. Where
`y < 0 < y_S`, `f_S > 0` and `f_M(y) > 0`, the second term `f_S y / f_M` is negative, so
`h′(y) < −2 y_S < 0` and `h` is strictly decreasing on `Y`; with the bracket's end signs there is
one root. The conditions hold on every grid body under each anchor (the corpus rows, review 4's
grid): `y_S` at least 8.93; 8.06 today, 26.48; 25.94 under A-ratio, 23.93; 22.80 under B′; the top
of `Y`, `y_S − 0.9 L`, at most −77.66; −70.67, −71.91; −65.58, −74.47; −68.88; `f_S` at least
77.19; `D_M² − w_t² − y²` at its least, at the bottom of `Y`, 50.52² or more. A dense scan of 2,001
points per body agrees: `h′` is at most −176.4 on any grid body under any of the three. **What
breaks:** `homo.rs`'s head-height target (above), which adds the face length to the eye's height
(A1): build item 10's `y_V − y_M` must come with (f). Read as `homo_unheld` reads it (ours against
the target), the old target gives −4.97%; −5.11% on the median under A-ratio, and over the grid
−1.0% to −8.3% (men), −0.3% to −9.1% (women). The gonion goes from 4.3; 5.5 below Robbins's
levelled specifications to 6.7; 5.1 above (A-ratio). P13's `p` stays inside its range.

*A measured head height to compare.* Research file A2 (`A2-proportions-by-age.md`, Table A2-3,
Snyder and others 1977, p. 464) gives vertex to menton, seated, perpendicular to the Frankfurt
plane, 21.8 cm, SD 0.9, n 38, for **US boys of 16.5 to 17.5 years measured in 1975 to 1977**; the
file divides it by the WHO median stature at 17 years, 175.2 cm (the median man's is 175.6), not by
the sample's own, and its digits were read by eye from scanned pages. **These are adolescents and
there are no women: a comparison of little weight**, though measured. Against 218 ± 9, today's
234.94 is +1.9 SD, A-ratio's 224.67 +0.7 SD, B′'s 227.29 +1.0 SD. It favours the move and weakly
A-ratio over B′. A1's Drillis and Contini 0.130 of stature (secondary, no sample) gives 228.3;
211.7. After build item 10 the head-height gauge compares the build with its own construction, so
no measured head height checks the face's vertical placement unless this comparison is added.

*P18 and Celebi.* Celebi's means (the pogonion behind the subnasale) are 7.1; 9.3. For the man,
A-ratio is nearer than today (3.64, 3.46 short, against 12.01, 4.91 over); for the woman it is
farther (3.35, 5.95 short, against 11.16, 1.86 over). Read against the glabella's vertical instead,
from the same Celebi table with the glabella placed by P1's rule (7): the subnasale stands 6.96;
6.77 in front of it under A-ratio against Celebi's 5.2; 5.8 (today 0.25; −0.12), and the soft
pogonion 3.32; 3.42 in front against −1.9 ± 7.6; −3.5 ± 6.9 (today −11.75; −11.28): A-ratio is
nearer on the subnasale and comparable on the pogonion. All of these rest on A6 and on Celebi's
frame. The menton's depth behind the sellion goes from 19.0; 18.1 today to 4.7; 4.7 under A-ratio
(`f_S − f_M`): section 4's "18 to 19 mm behind", on which its correction of the menton rests, no
longer describes the face. Item (g) reads these heights and is not optional. DISTANCE_FIELDS 7.16 (e)'s
worked chin (the menton, the jaws' ends, the neck's front 18.8; 25.0 from the menton) was worked at
`f_M` 82.00; 77.63 and is to be redone at the new chin: not computed here.

**4. The choice (the lead's; a look the owner may overturn).** A1 kept is contradicted, so it is no
resolution. A is not buildable: it refuses a third of the grid unless the glabella's height follows
the sellion, which no filed source places. B breaks Young's own 12 per body and puts the outer corner above the sellion on 80 women and 11
men (the pupil on 12 women).
**A-ratio and B′ both build and both carry F3 (5).** They differ in where the eye's group sits: on
the median by 2.80; 3.48 (B′ lower), and neither follows the corpus's per-body drift of `y_E`.
A-ratio keeps the corpus's measured mean (n 4,082; 1,986) and is item (c)'s rule again (a share
fixed on the median, as `ρ` for P5); B′ keeps Young's design values whole and leaves the corpus's
eye height a comparison (2.80; 3.48 off on the median). By the section's rule (a measured mean
before a design value) **the text recommends A-ratio**. It leaves the lower face 2.3 to 3.3 above
Young's on the man (2.9 to 6.9 on the woman, where Young is the man's ratio on her dimension),
against 8.4 to 13.5 and 4.3 to 7.8 below today. **Its cost: the glabella stands 3.76; 2.84 over
the sellion** (B′: 6.56; 6.32). Section 4's 10 to 25 is the engine's own and no filed number
supports it. Robbins's glabella and his clay form's highest midline point (the small female's
"top of head", the large male's highest), both levelled, put the glabella 0.222 to 0.252 of the
tragion-to-top height above the tragion. Against Young's sellion at 0.200 of it, that puts the glabella 0.022
to 0.052 of tth above the sellion. This is cross-source and clay, a comparison only. A-ratio reads
0.0287; 0.0224 and B′ 0.050. **The check is withdrawn** and becomes the order relation "glabella above
the sellion", which holds on every grid body under both: A-ratio 3.43 to 4.12 (men), 2.56 to 3.19
(women).

**5. F3, resolved.** `drop` = `s` + `k` = (12/135) × `tragion_top_of_head` + (`opening`/2) sin
`tilt`: **12.91; 12.71** (F6's tilt: 11.6575 + 1.2570; 11.2422 + 1.4718). Inside the generator's range (−0.020 to 0.060 m). Source: Young #46, #111
(`B10-measured-landmarks-hands-feet-trunk.section1_2`), design values, US male aviators; the
woman's is the man's ratio on her dimension, the engine's own extension. **Source range**, on the
reading `drop − k` (the sellion above the outer corner, a named reading as P5's sum is): Young's
three sizes all 12, ±1 by the rounding rule, over #129 ±0.5: [11/137.5, 13/131.5] =
**[0.0800000, 0.0988593] of `tragion_top_of_head`**: 10.49 to 12.97; 10.12 to 12.50 (a spread of
three design points). The default 0.0888889 lies inside on every body (both are shares of one
dimension), so it can be attached. The value is the same under A-ratio and B′; only A1′ (3, 4) is
open. **The number's form is the lead's:** (a) `drop` stays "the pupil below the sellion" and is
derived, as `set` is after item (c); or (b) a new number, the sellion's rise over the outer corner,
with `drop` derived. Both give the same values; (b) keeps the source's own quantity in the plan, and
a style that changes `tilt` then moves the pupil and not the sellion.

*(ii) The face's depth from the tragion.*

**6. What is left once the heights move.** Our face in front of Young's from the tragion, at the
sellion, the outer corner and the subnasale: today 5.14, 4.60, −0.64; 4.54, 4.02, −0.77; A-ratio
2.42, 1.88, 2.54; 1.78, 1.26, 2.04; B′ 3.20, 2.67, 1.90; 2.79, 2.27, 1.31. (Today's woman's corner
is 4.02 with item (c)'s `set`; the P5 row's 3.16 is with the fixed 12.) One number is behind the
rest, whatever the anchor: Young's tragion-to-sellion distance, with our `w_t` and his own height and
depth, is √(95.84² + 26.23² + 74.69²) = 124.31; 117.84, against 3D Facial Norms' t–n scaled,
`D_S` = 126.79; 120.00. Young's is 2.49; 2.17 shorter, **0.48; 0.45 of that sample's SD** (5.15;
4.73 in B1 Table 3, scaled 5.19; 4.80). Young's design value lies inside the measured sample's
spread.

**7. P1, resolved.** The glabella does not hang from the sellion today (`head_length`/2 +
`skull_forward` from `T`), so it stays 5.96; 5.86 in front of Young's under every anchor. Young's own
glabella lies 2 in front of his sellion at all three sizes (200 − 198, 204 − 202, 208 − 206); in a
skull-centred frame his tragion lies 2 in front of mid-head (#130 104 against #59/2 = 102), ours 4
behind it. Frame-free, the sources agree; from the tragion, they disagree. **So the glabella is
placed from the sellion:** `skull_forward` = `f_S` + (2/204) `head_length` − `head_length`/2,
derived like `set`. Under A-ratio that is **0.46; −0.08** (B′ 1.25; 0.92; at today's heights 3.18;
2.67). Source: Young #59, #112 (`.section1_2`), design values. **Source range** on the reading
"the glabella's depth less the sellion's": [1/208.5, 3/199.5] = **[0.0047962, 0.0150376] of
`head_length`**: 0.96 to 3.00; 0.91 to 2.85 (a spread of three design points, the rounding rule
applied). It holds on every body, both being shares of `head_length`. The sellion-deepest relation
then holds by construction with a margin of 0.0098 `head_length` (1.96; 1.86), and at every point of
the range (its lower end is positive). **Keeping 4 is contradicted:** under A-ratio the glabella
would stand 5.49; 5.95 in front of the sellion, above the range's top 3.00; 2.85 (at today's heights,
2.78; 3.19: the woman's already outside; outside the range on 1,558 men and 1,457 women today,
2,155 and 2,238 under A-ratio). The rule moves the glabella node by −3.54; −4.08 on the median
(A-ratio) and station 7's front. **Over the grid the derived `skull_forward` runs −4.59 to +4.82
(men) and −3.62 to +3.22 (women) under A-ratio** (the woman's values are the man's ratio, 2/204, on
her dimension): against today's fixed 4, the node moves toward the head joint by up to 8.59; 7.62
on some bodies and away from it by up to 0.82 on some men (no woman's exceeds 4: her largest is
3.22), and the tragion's place in the skull ranges about ±4.8. Section 4's
design moves the skull, and with it the back of the head, by the same. **The built skull does not
read `skull_forward`:** `homo.rs` centres the head's stations on the head bone (the head's flesh,
lines 765 to 785: half the head's length front and back, `Form::PLAIN`), and `G_SKULL` is read only
by the glabella node (`facies.rs`, lines 695 and 786). So today the rule moves the glabella node
alone; moving the skull is building section 4's skull frame, not yet built. No held measure of the
skull moves. **It is a look decision** (section 4's 4
was the lead's choice, open to the owner). Skull-centred, our tragion then lies 0.46 behind; 0.08 in
front of mid-head, against Young's 1.96; 1.86 in front: the same residual as 6.

**8. The residual `δ` (2.42; 1.78 under A-ratio, at the sellion and now the glabella alike).**
Four candidates:

- **D1, keep** the depths from 3D Facial Norms (measured means; Young within half an SD, 6). Moves
  nothing; the comparisons of build item (d) are pinned with A-ratio's figures. **The text's
  recommendation**, by the section's rule.
- **D2, move the face back to Young's**: every face node's depth by −`δ` (sellion, subnasale,
  stomion, menton, pogonion, chin sides, eyes, nose, mouth, brows, cheeks, the glabella by the rule
  of 7), `f_c` and the column's line, `f_go` (a share of `f_M`). It replaces three measured means
  (`D_S`, `D_Sn`, `D_M`) by design values (by 2.49; 2.17 on `D_S`), and the chin arc moves, since
  `y_M² + f_M²` no longer equals `D_M² − w_t²` (not computed here).
- **D3, A2 (the soft nasion is not the sellion).** 3D Facial Norms' depths run to its `n`. Two
  cross-source differences suggest that `n` stands above the survey's sellion: 3D Facial Norms n–sn
  less NIOSH's subnasale–sellion (56.74 − 52.0 = 4.74; 54.49 − 48.2 = 6.29), and its n–gn less the
  corpus's `menton_sellion_length` (126.58 − 122.64 = 3.94; 118.35 − 113.09 = 5.26). These are lengths
  read as heights, the engine's own reading. Reading `D_S` at `y_S` + 4.74; 6.29 gives 96.73; 90.78
  (A-ratio): the man's 0.89 in front of Young's, the woman's 0.41 behind. A2 could be most of `δ`. It would move
  `f_S` by −1.53; −2.19 and everything hung from it. Not taken: it rests on two sources' lengths, and
  how deep the sellion lies behind `n` has no source.
- **D4, move the tragion (A5)** forward of the head joint by `δ`: the tragion nodes, the ear's
  nodes, the chin arc's tragions, and the head joint's place under the face. It breaks the three
  measured distances as D2 does, and keeps the face where it is on the rig.

**What A6 does in (f).** Young's and the corpus's heights are read along our head bone's up.
`s` is a height over 24 of depth (the corner behind the sellion): 1.26 per 3°. A-ratio's `ρ_E`
rests on the corpus's sitting measures being taken with the head as the head bone stands; a tilt
moves the corner by about its depth from the vertex times sin φ. The vertex's depth is not in our
frame; with it over the tragion (the engine's estimate) that is 76 sin φ, 3.98 per 3°. B′ rests on
Young's heights from the tragion over 74 to 98 of depth: 3.9 to 5.1 per 3°. The depths depend on
the frame only through `y`: a tilt moves the sellion's depth from the tragion by about `y_S` sin φ,
1.52; 1.51 per 3° (A-ratio). `δ` alone would need 4.8° (A-ratio) or 7.0° (B′). P1's rule reads a
depth difference over 3.76; 2.84 of height: 0.20; 0.15 per 3°. Robbins's comparisons in 4 are
levelled under A6. The 3D Facial Norms distances and `w_t` are frame-free.

**9. C3, re-scoped.** Under A-ratio and B′ the pupil lies 12.9; 12.7 below station 6 (0.555;
0.558 and 0.508; 0.497 of the way up from station 5). At the pupil, section 4's station-6 rule
buries the eye 10.71; 9.84 (7.1) under A-ratio and 9.90; 8.85 under B′; at the new lid edge 13.27;
12.58 and 12.28; 11.34. **No breadth of station 6 clears the cornea at the pupil:** the least linear
burial is 2.26; 1.51 (A-ratio) and 2.79; 2.14 (B′), reached at the least breadth, `x_e`.
Item (c)'s conclusion stands and is stronger: the face's one column covers the pupil itself, so
text item O (the orbit) comes before any eye is built (its numbers: "The orbit, placed (item O)",
below; the filed cornea adds 0.77; 0.85 of burial at the lid edge; its form stays build item 15).
Item (c)'s figures hold under A1 only. Under
A1 kept with the corner moved (1 only), the pupil would be buried 1.31; 1.39 (7.1) with today's
breadth, and a breadth of 49.48; 47.74 (linear) clears it.

**10. Owed by the build, after review (one coder an item):** (f1) the outer corner at the anchor and
the pupil `k` under it; (f2) A1′ as the lead chooses (A-ratio: `y_S` = `ρ_E` tth + `s`); (f3) `drop`
derived, with its source range; (f4) `skull_forward` derived, with its range, if the look is
accepted; (f5) build item 10's head-height target, with (f), not after (specified below, "The
head-height gauge"; its asked layer is build item (i) of this section); (f6) pins: the order of
heights over the grid (the ignored test), the chin arc unchanged, item (d)'s comparisons at the new
heights, and **the 22 coordinates of `SECTION4` in `homo/facies/tests.rs`** (the exact median
heights and depths of the sellion, subnasale, stomion and menton, the glabella, the zygion's depth,
the pupil, the gonion, the chin's side and the pogonion), which are pinned at today's heights and
move with (f); then item (g) and 7.16 (e) at the new chin. **Decisions left:** A-ratio or B′ (lead;
the look the owner's); F3's number form (a) or (b) (lead); the glabella moved back 3.54; 4.08 on the
median (−4.59 to +4.82; −3.62 to +3.22 derived over the grid) by P1's rule, or 4 kept against
Young's range (look: lead, then owner); D1 to D4 (lead); the glabella check withdrawn for the order
relation (lead).

**Not proved here:** that the corpus's eye height and Young's ectocanthus are one landmark (2.80;
3.48 apart on the median); A2's `ν` (D3); every
Young number given to the woman. Seen on the grid, not caused by (f): the chin arc against
`bitragion_chin_arc` reads −10.84% to +10.39% (men), −10.35% to +5.81% (women), though O1's check
is pinned on the median only. (Corrected after review 18: the first draft also listed "whether
the corpus's fall of `y_E` with stature is real or a property of the regressions" as not proved.
The corpus decides it: least squares are linear, so on one sample and one design the regression
of a difference is the difference of the regressions, which `specula-corpus` asserts for its
links in `ansur.rs`, `sums_stay_sums_in_every_column`. The fall is the conditional mean of the
measured quantity `tragion_top_of_head − sitting_height + eye_height_sitting` over the same
4,082 men and 1,986 women; error of measurement or posture remains possible, a property of the
regressions does not. "The head-height gauge", HG5, reads what that does to H3.)

**Decisions, and what the evidence supports (not decided):**

- *The anchor, A-ratio or B′.* The evidence supports dropping A1 and A, and either buildable anchor:
  both keep the plan's whole order of heights on all 4,476 grid bodies. It cannot decide between
  them: they differ by whether the corpus's eye height and Young's ectocanthus are one landmark
  (2.80; 3.48 apart), which no filed source settles. Weak support for A-ratio: the section's rule
  (a measured mean before a design value) and Snyder's 218 (above, a comparison of little weight).
- *`drop` derived, or a new number for the sellion's rise.* The values are identical and the
  arithmetic and range hold. A form choice only; (b) keeps the source's own quantity and keeps a
  tilt style from moving the sellion.
- *`skull_forward` by P1's rule, or 4 kept.* Keeping 4 is contradicted by Young's range under
  A-ratio on the median (both sexes) and on about half the grid. The rule is sound arithmetic; it is
  a look decision, and its per-body spread (7) must be shown before the owner judges it. The built
  skull does not follow it yet (7).
- *The depth gap, kept or moved.* The evidence supports D1 (keep): Young's design distance lies
  within 0.48; 0.45 SD of 3D Facial Norms' measured one. It cannot decide A2 (D3) without a source
  for the sellion's depth behind `n`.
- *The 10-to-25 glabella check.* Withdraw it: it is the engine's own, it already fails today on the
  grid (least 3.27), no filed number supports it, and the order relation "glabella above the
  sellion" holds on every grid body under both buildable anchors.
- *How the rise is judged* (added 2026-12-08, corrected after review 18). The two texts this
  question waits on are below: "The orbit, placed (item O)" (the orbit as filed neither confirms
  nor changes F3 or P1, OR5) and "The head-height gauge" (HG6: the corner on the corpus's anchor
  is what the code's own source asks, given request 16; the eye's height can follow the survey
  body by body or the face can rise as a fixed share, not both; the rise is favoured by Young's
  design values, Snyder's boys and Celebi's frame-dependent adult readings, and no measured adult
  reading speaks against it; H3 is reported, not held, until request 16 is answered).

**Not proved / not sourced:**

- A6 (our head bone's up is the Frankfurt normal): assumed, and every number it touches is listed
  with its effect under "Frames" (P6, F3, P1, P12, P13, P18, F9). What would check it: the angle of
  the built head bone from vertical, given that the body data's heights were taken with the
  Frankfurt plane level. **To confirm from the source:** that protocol is not in B10. Robbins's head pitch (2.7° to 3.9°) is read from his own tragion and infraorbitale;
  whether his seated head was meant level is not said, and levelling him rests on A6.
- Young's numbers are design values for male aviators, to 1 mm, and not consistent with themselves
  on the nose (P6); the woman's P6, P11 and F3 are the man's ratios on her dimensions, not measured.
- P12 is re-sourced to one dummy specification by sex, levelled; P13 is kept, its three levelled
  specifications compared; no measured gonion position exists in B10, and their ranges are spreads
  of three design points.
- The man's gonion lies 74.9 under the tragion against the mid male's levelled 70.6, the woman's
  67.2 against the small female's 61.7 (a 151-cm specification, unscaled). The first
  draft's "as A1 predicts" is withdrawn: Young's heights move the face's lower points 8.4 to 13.5 on
  the man, more than that gap, so A1 would overshoot it.
- The A1 finding (F3) rests on Young alone; whether the corpus's eye height and Young's ectocanthus
  are one landmark is not checked.
- P18: the difference's SD is not printed (it needs a correlation; only its bounds, [3.9, 11.3];
  [2.9, 10.9], are known); how Celebi's horizontal lies
  against our frame is not known.
- F9: one sample of 40, sexes pooled, an SD that looks like a standard error.
- The face's depth from the tragion (P1, P5, item (f)): our face lies 3.2 to 6.0 mm in front of
  Young's scaled from the tragion. Unresolved: it is between design values and section 4's measured
  depths, and neither is shown wrong.
- Not sourced at all: the zygion's depth and height, the alae, the mouth's corners, the ear's depth,
  the cheek, the chin's radius and breadth, the brow (only a non-commercial source), the ear's
  thickness, the stomion's depth.
- Every spread of design points (P5, P6, P11, P12, P13) is a spread of specifications or design
  values, not of people; every human range (F5, F6) is one sample's.
- **Not done here:** Greiner's index page read, and Young #44's definition: asked of the research
  side (section 12, requests; Greiner's joint circumferences, first asked too, are typed in A9). A9's own split was not
  re-checked against B10 (only its arithmetic).

**The orbit, placed (item O)** (2026-12-08, text only; nothing is built; not reviewed). Build item
15 of section 9 named text item O for the orbit's form (a middle column and two cheek-bone parts,
or carving). This part is its other half, written first: **what filed measurements fix the eye
against the skull**, so that the eye's depth, `set`, `drop` and the brow are held against
something measured rather than against each other. The form half stays item 15 and reads this.
Millimetres, man; woman, on the median bodies after build item (c) (tilt 5.05°; 6.10°, `set`
12; 11.1245). The arithmetic was done in f64 by a throwaway program and is rounded here.

*OR1. What is filed about the orbit* (every file searched for orbit, exophthalmometry, the canthi,
the palpebral fissure, the globe and Hertel):

| Source (file) | What it gives | Sample | Licence |
|---|---|---|---|
| Wu 2015, Tables 1 and 2 (B10 §1.3; R10-B, B-S2) | Hertel: the corneal apex 15.8 ± 1.8; 15.7 ± 1.8 in front of the lateral orbital rim's level (left eye; right 15.7; 15.8); the distance between the two lateral rims 111.0 ± 4.0 (range 90 to 122), sexes pooled, and whether adults only or all 2,010 people aged 8 to 87 is not said (B10 prints it after the adults' percentiles; R10-B does not give it) | Han Chinese, Shenyang; adults 20 to 69; 287 men, 295 women; measured means ± SD | CC BY 4.0 |
| Revankar 2022, Table 1 (R10-B, B-S3) | Hertel: adults 20 to 60 15.5 ± 2.54; by sex over all ages 5 to 85, 15.4 ± 2.51; 14.49 ± 2.27 | North Indian clinic; 496 men, 504 women | CC BY-NC-SA: **compared only** |
| Hartmann 2024, Table 1 (B9 §3) | axial length 24.02 ± 1.19; 23.44 ± 1.17 (the eyeball's `radius` is half of it today); corneal radius 7.90 ± 0.28; 7.78 ± 0.26; white-to-white (the cornea's visible diameter) 12.29 ± 0.44; 12.12 ± 0.41; anterior chamber 3.30; 3.20 | German, 40 to 80; 4,359 men, 4,173 women; measured | CC BY 4.0 |
| 3D Facial Norms, Kesterke 2016, Table S6 (B1 Table 3) | fissure length 28.56 ± 1.80; 27.70 ± 1.95; intercanthal (en–en) 33.01 ± 3.01; 31.25 ± 2.83; outercanthal (ex–ex) 88.92 ± 3.88; 85.42 ± 3.75; tragion to nasion 125.87; 118.22 | US whites, 22 to 25; about 216 to 222 men, 349 to 360 women by row; measured | CC BY 4.0 |
| Vasanthakumar 2013 (B10 §1.3) | fissure height and inclination (F5, F6) | South Indian, 18 to 26; 100 men, 100 women; measured | unclear, used |
| Young 1988, Table 1 (B10 §1.2) | the ectocanthus 24 behind the sellion (P5), 74 in front of and 15 above the tragion, 12 below the sellion (F3) | US male aviators; design values; no women | public domain |
| Robbins 1983, Table A (B10 §1.1) | the infraorbitale (the orbit's lower rim, on the surface): 89 in front of, 6 above, 49 inside the tragion (mid male); 77, 5, 35 (small female); 84, 4, 46 (large male) | dummy specifications, seated; no sample | unclear, used |
| Hona and Stephan 2023, Table 3 (A7 Table A7-4) | soft tissue over the mid-supraorbital 7.0 (s 2.0) and the mid-infraorbital 6.5 (s 3.0), n 8,966 | pooled across studies, sexes, ancestries and methods | CC BY 4.0 |
| Gao 2025 (B10 §1.3, §1.5) | fissure, canthal and brow distances by sex | Caucasian and Chinese, 18 to 30; 147 | CC BY-NC-ND: **compared only** |

**Not filed** (B10 says so of the first two in its own words: "Not found: corneal-apex-to-sellion,
inner and outer corner depth relative to the corneal apex"): the depth of either canthus against
the corneal apex; the endocanthion's depth against anything; the lateral orbital rim's place
against the canthi, the sellion or the tragion; the supraorbital rim's place; the bony orbit's
height and breadth; any height of the eye against an orbital rim; the corneal apex against the
infraorbital rim (the globe's "vector").

*OR2. What each filed number fixes.*

1. **The globe.** The axial length (B9) is measured, from the corneal apex. The `radius` as half
   of it, on a sphere whose front is at the apex, is **the engine's own model** built on that
   measurement: a real eye is not one sphere (2, below). The radius carries a human range (the
   rounding rule, half of 24.02 ± 3 × 1.19 widened by 0.005; 23.44 ± 3 × 1.17), printed exactly:
   **[10.2225, 13.7975]; [9.9625, 13.4775]**, the default the sample's mean (12.01; 11.72).
2. **The cornea, not a sphere of the globe.** Item (c) took the cornea as the eyeball's own
   sphere (the engine's own) and said a real one recedes faster. With the filed cornea as its own
   sphere (radius 7.90; 7.78, apex at the pupil node, within the limbus of half 6.145; 6.06: the
   engine's composition of filed numbers), at the new lid edge (`height`/2 = 5.192; 5.364 under
   the apex, inside the limbus) it recedes 7.90 − √(7.90² − 5.192²) = **1.946**; **2.145**,
   against the globe's 1.180; 1.300: **0.765; 0.845 more**. Item (c)'s burial by 7.1 at `drop` 0
   becomes 5.93 + 0.765 = **6.69**; 5.66 + 0.845 = **6.50** (the linear reading 5.51; 5.32), as
   a statement about the real corneal surface. Item (c)'s conclusion is stronger, and item
   (f) 9's (the column covers the pupil) is not touched, since at the pupil the cornea is the
   apex.
   **As two spheres sharing the apex, the cornea cannot be seen.** The smaller sphere lies inside
   the larger everywhere but at the apex: behind the apex, at the lid edge the cornea lies 1.946;
   2.145 deep and the globe 1.180; 1.300; at the limbus 2.935; 2.901 against 1.691; 1.688. Built
   so, the eye's visible surface is the globe alone and adding the cornea changes nothing. **Build
   item (k) must move the globe's sphere back** until the two meet at the limbus: by 2.935 −
   1.691 = **1.244**; 2.901 − 1.688 = **1.213**. Then the cornea's centre lies 7.90; 7.78 behind
   the apex, the globe's 13.254; 12.933 behind it (radius 12.01; 11.72 kept), and the two
   spheres meet on the circle of radius 6.145; 6.06 (the limbus) 2.935; 2.901 behind the apex;
   in front of that circle the cornea is the surface, behind it the globe. The eye's length from
   the apex to the globe's back is then 25.264; 24.653, the axial length plus the shift. Keeping
   the axial length instead asks a globe of radius ((AL − c)² + w²) / (2 (AL − c)), with `c` the
   cornea's depth at the limbus and `w` the limbus's half: **11.438; 11.164**, centred 12.582;
   12.277 behind the apex. Either is the engine's own composition of filed numbers (a real
   sclera's radius is not filed); the choice is build item (k)'s, and it says which.
3. **The corners across** (the sellion's `x` is 0). The code puts the inner corner at
   `spacing`/2 − (`opening`/2) cos `tilt` = **17.78; 17.08** and the outer at **46.23; 44.63** off
   the middle plane, against 3D Facial Norms' halves en–en/2 16.51; 15.63 and ex–ex/2 44.46;
   42.71: **+1.28; +1.46** and **+1.77; +1.92**, each within about one SD of the half width (the
   halves' SDs 1.51; 1.42 and 1.94; 1.88). A cross-source reading (the pupils from the corpus, the
   fissure from 3D Facial Norms, the tilt from Vasanthakumar); nothing moves.
4. **Hertel's lateral rim.** Wu's corneal apex lies 15.8; 15.7 in front of the lateral rims'
   level. The rims stand 111.0 apart, so each about 55.5 off the middle: **9.27; 10.87
   lateral of our outer corner node** (11.04; 12.79 of 3D Facial Norms' corner: another
   population). The 111.0 is pooled across the sexes, so these carry an unknown sex bias, of
   opposite sign for each sex; whether it is the adults' figure or that of all 2,010 people aged
   8 to 87 is not said in the filed files. So the rim point Hertel reads is not the outer corner, and the depth between the
   two is not filed. **`back` and the pupil's depth are not derivable from Hertel** without that
   depth (request 12). The F4 row's "were the rim at the outer corner's depth (not shown)" is
   the hypothesis R below; the rim's place across makes it doubtful, not false.
5. **The lower rim's height.** Robbins's infraorbitale defines his levelling (section 11,
   "Frames"): levelled, it lies at the tragion's height by construction, 89.20 (mid male), 77.16
   (small female), 84.10 (large male) in front of it and 34, 32, 37 off the middle. Under A6 the
   Frankfurt plane is our level, so **the orbit's lower rim lies at `y` = 0**: a statement of the
   frame, not a measurement, and it says nothing of where the eye sits above it. It gives one
   relation, which holds under every anchor of item (f): **the fissure's lower edge above the
   lower rim**, by 12.18; 12.17 today, 10.92; 10.70 with the outer corner on the corpus's anchor
   (item (f) 1, A-ratio alike), 8.12; 7.22 under B′. How far above it the lid should be is not
   filed (request 14).
6. **The brow.** Hona and Stephan's 7.0 over the mid-supraorbital is skin over a bone that no
   filed source places against our nodes. **Not derivable** (request 13). Gao (NC) stays a
   comparison (P14, F12).

*OR3. The table, number by number* (millimetres, man; woman; "today" is after build item (c), at
today's heights; R is the hypothesis that the outer corner stands at the depth of Hertel's rim
point, not shown and made doubtful by 4):

| Number | Present default | What the orbit gives | Difference, ours less it | Verdict |
|---|---|---|---|---|
| eyeball `radius` | 12.01; 11.72 | half B9's measured axial length, human range [10.2225, 13.7975]; [9.9625, 13.4775] | 0; 0 | **determined** as half a measured length; the sphere is the engine's model; the range is attached (the lead's, below) |
| the cornea (no number today: the globe's sphere) | recedes 1.180; 1.300 at the lid edge | its own sphere, 7.90; 7.78, recedes 1.946; 2.145 | −0.765; −0.845 | **determined** as filed numbers; added only with the globe's sphere moved back 1.244; 1.213 (OR2 2, build item (k)) |
| `back` (the corners behind the pupil) | 1 radius: 12.01; 11.72 | **not derivable** (request 12). Under R: Wu's 15.8; 15.7, human range [10.35, 21.25]; [10.25, 21.15] | under R −3.79; −3.98 (−2.11; −2.21 SD, inside the range) | **the engine's own**, not contradicted |
| `set` (the pupil behind the sellion) | 12.00; 11.1245 | **not derivable** (P5's sum less `back`). Under R: 24.010 − 15.8 = 8.21; 22.844 − 15.7 = 7.14 | under R +3.79; +3.98 | **the engine's own** (the split of P5's sum) |
| `set + back` (P5) | 24.010; 22.844 | nothing new; Young's spread [21.515, 25.427]; [20.471, 24.193] | 0 (inside) | **confirmed by Young only** (design values) |
| `drop` (the pupil below the sellion) | 0; 0 (F3: Young's 12.91; 12.71) | **not derivable**: no filed height of the eye against an orbital rim or the sellion but Young's (requests 14, 15). The lower lid above the lower rim holds under every anchor (OR2 5) | none to state | **undetermined by the orbit**; F3 unchanged |
| the pupil's depth from the tragion | 88.98; 84.60 (A-ratio 86.26; 81.84; B′ 87.04; 82.85) | no filed depth of the cornea. Compared: Robbins's infraorbitale 89.20 (mid male, unscaled, levelled under A6); no size-matched female specification | compared: −0.23 today, −2.94 A-ratio, −2.16 B′; woman none | **not derivable**; a comparison of little weight |
| the brow's depth (`behind_sellion` less `ridge`, the peak at the sellion's depth) | 0; 0 | **not derivable** (request 13) | none to state | **the engine's own** |
| the corners across (inner; outer) | 17.78, 46.23; 17.08, 44.63 | 3D Facial Norms' halves 16.51, 44.46; 15.63, 42.71 | +1.28, +1.77; +1.46, +1.92 | **consistent** (about one SD) |

*OR4. What is determined, and what is not.* Determined by filed measured numbers: the globe's
size, the cornea's shape, the corners across (to about one SD). Determined only by a design value:
the corner's depth behind the sellion (P5) and the sellion's height over the corner (F3), both
Young's. **Still the engine's own**: how P5's sum splits into `set` and `back`, the eye's height
against any rim, the brow's place. So the orbit as filed **holds nothing against anything
measured that P5 and F3 did not already hold**, and its new relations (the lid above the lower
rim; the corners across) hold under every anchor of item (f).

*OR5. Item (f)'s F3 and P1 under the orbit.* **F3 is unchanged and undetermined by the orbit**:
the sellion 11.66; 11.24 above the outer corner rests on Young's 12 alone, and no filed orbital
number places the sellion, or any rim, in height against the eye. The rise of item (f) is neither
confirmed nor changed by the orbit; it is decided by the readings of "The head-height gauge",
below. **P1 is untouched**: no filed orbital point is placed against the glabella except
Robbins's infraorbitale, 18.05 behind his glabella levelled (mid male), a dummy specification
that P1's rule does not read.

*OR6. What item O's form half (build item 15) can read now.* Under either buildable anchor the
column covers the pupil (item (f) 9), and the filed cornea adds 0.77; 0.85 of burial at the lid
edge. A middle column with two cheek-bone parts, or carving, has to place the lateral rim, the
supraorbital rim and the lower rim's depth; of these only the lower rim's height is fixed (by the
frame, OR2 5). Until requests 12 to 14 are answered **every size of the orbit's form is the
engine's own**, and item 15 says so on each number.

**Decisions, as taken by the lead (2026-12-08)** (after review 18 of the nodes lane):

- The eyeball's `radius` carries B9's measured human range, with the exact ends of OR2 1
  ([10.2225, 13.7975]; [9.9625, 13.4775]); it holds on every body (the default is the mean, the
  same for every body). The note says the sphere is the engine's model of a measured length.
- The cornea becomes a number of the eye (`cornea_radius`, `limbus`, filed by sex, Hartmann 2024)
  **only together with the globe's sphere moved back** so that the two meet at the limbus
  (OR2 2): build item (k). Item (c)'s burial figures are then redone as text with it (6.69; 6.50
  at `drop` 0).
- "The corner at the rim's depth" (R) stays a comparison on `back` (Wu, Chinese; Revankar,
  non-commercial, beside it), never a source.
- Build item 15 goes ahead with its sizes labelled the engine's own; it does not wait for
  requests 12 to 14, which may never be answered.
- "The fissure's lower edge above the lower rim" (`y` > 0 under A6) becomes one of the plan's
  order relations: it holds under every anchor of item (f).

**The head-height gauge** (2026-12-08, text only; nothing is built; not reviewed). The
specification of a reading, not code: it makes "the face moves up 11.66 mm" a question answered
by readings on the median two and the grid rather than by this text's arithmetic. It is build
item 10's head row (section 9; section 4, "The gauges are redefined"), specified here in two
layers, and it replaces the head-height target that item (f) found built on A1.

*HG1. The corpus's dimensions that bear on the head's heights* (read from
`specula-corpus`'s `ansur_data.rs`): `tragion_top_of_head`, `menton_sellion_length`,
`sitting_height`, `eye_height_sitting`, `head_length`, `head_breadth`, `head_circumference`,
`bitragion_chin_arc`, `bitragion_submandibular_arc`, `bizygomatic_breadth`,
`interpupillary_breadth`, and the links `tragion_height` (stature less `tragion_top_of_head`) and
`vertex_to_cervicale`. **There is no sellion height, no vertex to menton and no orbital
dimension** (no `sellion_z`, no `ectoorbitale_top_of_head`): B1 says the same of ANSUR II and
NIOSH ("Total head height vertex–menton as a single caliper measure: not in ANSUR II or NIOSH
tables"). The only measured height of a face point the corpus gives is the eye's:
`sitting_height − eye_height_sitting`, the vertex above the point eye height sitting is taken to,
which section 4 reads as the ectocanthion (its definition and posture are not filed: request 16,
which the survey's own report answers: NATICK/TR-15/007, already cited with page numbers in
research file A1, `A1-segment-lengths.md`).

*HG2. The two layers, and why they are apart.* A node has an **asked** point (the generator's
number) and, once its part is built, a **got** point on the field's surface with `node.point`'s
bound (NERVUS, "Nodes, as built"). The gauge reads both and never mixes them:

- **The asked layer** compares the construction with the corpus. It reads numbers, needs no head
  built, and its bound is the arithmetic's (exact sums and differences of f64 values, and the
  menton's root to its 1e-9 m bracket), so a fault of any size above a nanometre is read at its
  size.
- **The got layer** compares the built surface with the asked points: the form's error. Its
  bound is the two nodes' bands along `y` added (today up to ±2.0 mm a node), so it cannot hold a
  1% tolerance near 113 mm (1.14; 1.09) until the bands narrow (precondition 5 of section 9's
  build list); a got reading whose bound does not fit inside its tolerance is reported, not
  held. Until the face is built its nodes are numbers only, and the got layer answers `not
  measured: the face is numbers only` for every reading below, never a number.
- **The old row** (`homo_unheld`'s "head height, vertex to menton", read on the mesh from the
  vertex down to where the cut becomes the neck's) is the form's alone. Its −49.2%; −46.9% are
  against the composite target 236.42; 222.03 (`sitting_height − eye_height_sitting +
  menton_sellion_length`, which takes the face length as vertical: A1). The asked layer reads the
  construction against that composite at −0.63%; −0.66%, so the rest, −48.9%; −46.5% (the mesh
  reads about 120.1; 117.9 against the asked 234.94; 220.58), is the form's: the head bone stops
  at the ear and the mesh has no face. The gauge names it so and does not count it as the face's
  height.

*HG3. The readings* (each a `numerus` reading of an instrument in `specula-model`'s `nervus`,
family `head`, unit metres, read from the nodes as built; names the coder's to confirm):

| Reading | Quantity | Against | Kind | Bound, asked layer; got layer |
|---|---|---|---|---|
| H1 `head.tragion_to_vertex` | the vertex's height less the tragion's (T) | `tragion_top_of_head` | **held**, 1%; on the asked layer **a regression guard, not evidence** (the vertex joint is `tth` above T by construction, so it reads 0 unless the code is wrong) | exact (`y_V` is the frame's vertex joint, `tth` by construction); the vertex node's and the tragion nodes' bands |
| H2 `head.sellion_to_menton` | the straight distance from the sellion to the menton | `menton_sellion_length` | **held**, 1%; on the asked layer **a regression guard, not evidence** (the menton is solved so that this length is the corpus's) | the root's 1e-9 m and the sum's rounding; the two nodes' bands (a ball each) |
| H3 `head.vertex_to_corner` | the vertex's height less each outer corner node's (`eye_l.outer`, `eye_r.outer`); in millimetres it is the pupil's height less the corpus's corner less `k`, with the sign turned, so HG6 no longer keeps that as a row of its own | `sitting_height − eye_height_sitting` | **reported** per body under every anchor, **held under none** until request 16 is answered (a reference reading; the lead's, 2026-12-08). Under an anchor that puts the corner at the corpus's `y_E` body by body it reads 0 by construction: **a regression guard, not evidence** | exact; the corner is an `Extreme` node, so its got point waits on the extremum instrument (section 9, item 12) |
| H4 `head.vertex_to_menton` | the vertex's height less the menton's | Young's 228 scaled by `tth`/135 (221.49; 213.60, design value); Snyder 1977's 218 ± 9 (men only, research file A2, Table A2-3: US boys 16.5 to 17.5 years, n 38, seated, Frankfurt; read by eye from scans) | **reference**, pinned as a reading | exact; the two nodes' bands |
| H5 the heights above T of the sellion, the pupil and the menton | `y` of each node | HG6's references, each named with its kind | **reference** | exact; each node's band |

The composite target is kept beside H4 as a reference, never held (it is A1's). The vertex has no
node with a ray today (the face's 54 nodes have none; the frame's vertex joint is the head bone's
tail): **the got layer needs a node `head.vertex`, a `Place` on the middle plane with an upward
ray from inside the skull** (its name the coder's, by item 5's rule), placed on the head's crown
as built. Every reading carries its source (the nodes' names and the corpus row) and its
tolerance's kind; the asked layer is held at `LENGTH_TOLERANCE` (1%) **without**
`LENGTH_FLOOR` (2.5 mm, the mesher's: a sixth of a cell; the asked layer reads no mesh), and the
floor applies to the got layer only (the lead's, 2026-12-08). On H3 the floor would be 2.20%;
2.29%.

*HG4. Calibration, as NERVUS's "How a new measure joins" asks.*

- **A case with a closed-form truth.** `y_S` 20, `f_S` 115, `w_t` 70, `D_M` = √21300 (145.945),
  `L` 125, `y_V` 130: the menton's root is exactly `y_M` = −100 (`f_M`(−100) = √(21300 − 4900 −
  10000) = 80, and `h`(−100) = 120² + 35² − 125² = 0), inside `Y` = [−105, −92.5] where `h` is
  +1,737.7 and −2,269.9 at the ends. Truths: H1 130, H2 125, H4 230. Its stressing case (an
  allowance at most a tenth of the bound, an error at least a thousandth of it) is the coder's
  to find, as step 3 says; if the bisection's error never reaches a thousandth of its bracket,
  the reading is declared exact on its inputs and the case where a naive root is wrong is given.
- **Seeded faults, each read at its size within the bound** (asked layer, median two):
  (s1) the pupil at the corpus's corner height (A1 as coded today): H3 reads **−1.257; −1.472**
  (−1.10%; −1.35%); (s2) the vertex at 0.98 `tth`: H1 reads −2.623; −2.530 and H3 and H4 move by
  the same; (s3) the menton 2.5 lower than its root: H2 reads **+2.471; +2.469** (+2.01%;
  +2.18%) and H4 +2.5; (s4) a bound set to zero and to half (step 5). The got layer's seeds (a
  dent at the menton, a crown 1% low) wait on the head's build and are named with build item (j).

*HG5. What it reads today* (the median two, asked layer; the got layer `not measured` throughout):
H1 0; 0 (131.15; 126.48) and H2 0; 0 (122.65; 113.10), regression guards; **H3 112.52 against
113.78, −1.26 (−1.10%); 107.47 against 108.94, −1.47 (−1.35%): outside 1% for both**, inside the
floor were it applied; H4 234.94; 220.58 (Young's scaled 221.49; 213.60; Snyder's 218 ± 9 for
the man, +1.88 SD). H3's departure is item (c)'s tilt (5.05°; 6.10°) acting on A1 as coded: the
pupil sits at the corpus's corner height and the outer corner node `k` = 1.257; 1.472 above it.
Item (f) 1 resolved this on paper ("the outer corner at the anchor, the pupil `k` under it"); the
gauge is what reads it.

**H3 over the grid** (added after review 18; review 4's 4,476 bodies, 2,232 men and 2,244 women,
drawn from the corpus rows by a throwaway program as review 13's does, no build). H3 is `y_E`
less the anchor's corner height, over `sitting_height − eye_height_sitting`: `y_E` = tth −
(`sitting_height` − `eye_height_sitting`) moves body by body (8.93 to 25.89; 8.06 to 27.63 over the grid), while
A-ratio's corner is `ρ_E` tth with `ρ_E` = 0.132453; 0.138654 fixed on the median, and B′'s is
(15/135) tth. "Along the usual weight" is stature alone, at the weight row's line for that
stature, every trait 0; its share of people is the normal share of stature in that interval, an
estimate that leaves out every other input (age at +2 SD alone, at the median stature, moves
A-ratio's H3 by +2.00; +1.96 mm, +1.81%; +1.84%).

| Anchor (the outer corner at) | grid bodies within 1% | within the floor (1% or 2.5 mm) | H3 over the grid | along the usual weight, within 1% from … to (stature z) | people within 1%, by stature alone |
|---|---|---|---|---|---|
| today: `y_E` + `k` | 10 of 2,232 (0.4%); 0 of 2,244 | all | −1.27% to −0.99%; −1.55% to −1.20% (always −1.257; −1.472 mm) | nowhere (−1.16% at z −2, −1.06% at +2; −1.43%, −1.28%) | none |
| the corner per body, `y_E` (item (f) 1, with or without the per-body rise of anchor A) | all | all | 0 by construction (a regression guard, not evidence) | everywhere | all |
| A-ratio: `ρ_E` tth | 414 (18.5%); 408 (18.2%) | 901 (40.4%); 894 (39.8%) | −7.05% to +9.16%; −8.09% to +10.92% (−8.85 to +9.06; −9.81 to +10.46 mm) | 1,706 to 1,808 mm (z −0.73 to +0.76); 1,588 to 1,670 (z −0.63 to +0.65) | 54.5%; 47.7% |
| B′: (15/135) tth | 400 (17.9%); 298 (13.3%) | 803 (36.0%); 642 (28.6%) | −4.76% to +11.85%; −5.15% to +14.47% | 1,832 to 1,940 mm (z +1.10 to +2.69); 1,720 to 1,808 (z +1.43 to +2.80) | 13.2%; 7.4% |

The grid is not weighted as people are (its corners are the corpus's extremes and its trait sets
±3 SD), so its shares are of the grid. **The trade-off this shows**, which HG6's first table hid
by reading the medians only: the eye's height can follow the survey body by body (the corner
placed at `y_E`, the conditional mean of a measured quantity, since the regression of a
difference is the difference of the regressions: item (f)'s "Not proved here", corrected), or
the face can rise as a fixed share of the head (A-ratio), which departs from the survey's eye
height by more than 1% on about half of real bodies (outside 0.73; 0.64 SD of stature on
stature alone, more with the other inputs). Not both: they agree only where the glabella's
height follows the sellion's, which is anchor A, refused by item (f) because the sellion then
crosses the glabella station on 563 men and 799 women. B′ departs on the medians too.

*HG6. The reading that decides item (f).* Each cell is ours less the reference, in height,
millimetres, man; woman; a reference's kind is said on its row. "(f) 1 only" is the outer corner
on the corpus's anchor with no rise of the sellion (item (f), 3's first row with 1 applied);
A-ratio is item (f)'s recommendation (the rise of 11.66; 11.24); B′ is Young's shares.

| | today (as built) | (f) 1 only | A-ratio | B′ |
|---|---|---|---|---|
| sellion `y` | 17.37; 17.54 | 17.37; 17.54 | 29.03; 28.78 | 26.23; 25.30 |
| sellion less Young's 12 over the corpus's corner (design value; **no measured sellion height exists**) | −11.66; −11.24 | −11.66; −11.24 | 0; 0 | −2.80; −3.48 |
| sellion less Young's 27 over the tragion (design value) | −8.86; −7.76 | −8.86; −7.76 | +2.80; +3.48 | 0; 0 |
| pupil `y` | 17.37; 17.54 | 16.11; 16.06 | 16.11; 16.06 | 13.31; 12.58 |
| the brow's three points a side and the cheek apices, which hang from the pupil's height (before BR7; since BR7 the brow hangs from the glabella's height and only the cheek apices from the pupil's) (`facies.rs`: the brow's peak at the pupil's `y` plus `brow_height`, its inner and outer points at the peak's; the cheek's apex at the pupil's `y` less `cheek_drop`) | 0 | −1.26; −1.47 | −1.26; −1.47 | −4.06; −4.96 |
| H3 on the medians, the vertex to the outer corner against `sitting_height − eye_height_sitting` (the survey's eye height, measured; reported, not held; mm and %; the first draft's row "the pupil less the measured corner less `k`" was this quantity with its sign turned, and is merged here) | **−1.26, −1.10%; −1.47, −1.35%** | 0; 0 (a regression guard: the corner is set from this number) | 0; 0 (on the medians only, where `ρ_E` is fixed: a regression guard) | **+2.80, +2.46%; +3.48, +3.20%** |
| H3 over the grid: bodies within 1% (HG5) | 0.4%; 0% | all (by construction) | 18.5%; 18.2% | 17.9%; 13.3% |
| H3, people within 1% by stature alone (HG5; an estimate) | none | all | 54.5%; 47.7% | 13.2%; 7.4% |
| F3's owed source range on the sellion over the outer corner, [0.0800, 0.0989] of tth (build item (f3)) | −`k`: **refused** | 0: **refused** (A1 kept) | `s`: inside | (12/135) tth: inside |
| menton `y` | −103.80; −94.10 | −103.80; −94.10 | −93.53; −84.22 | −96.14; −87.45 |
| menton less Young's 228 under the vertex, scaled (design value) | −13.45; −6.97 | −13.45; −6.97 | −3.18; +2.91 | −5.80; −0.32 |
| menton less Snyder's 218 ± 9 under the vertex (measured; boys of 17; men only) | −16.94 (−1.88 SD); none | −16.94; none | −6.67 (−0.74 SD); none | −9.29 (−1.03 SD); none |
| Celebi: G vertical to Sn, 5.2 ± 3.7; 5.8 ± 4.0 (measured adults; **frame-dependent**: rests on A6 and Celebi's horizontal; the glabella by P1's rule under A-ratio and B′, at 4 today; a comparison) | 0.25 (−1.34 SD); −0.12 (−1.48 SD) | as today | 6.96 (+0.48 SD); 6.77 (+0.24 SD) | 5.55 (+0.09 SD); 5.04 (−0.19 SD) |
| Celebi: G vertical to Pg′, −1.9 ± 7.6; −3.5 ± 6.9 (as above) | −11.75 (−1.30 SD); −11.28 (−1.13 SD) | as today | 3.32 (+0.69 SD); 3.42 (+1.00 SD) | −0.15 (+0.23 SD); −0.78 (+0.39 SD) |
| Celebi: the facial convexity angle G′–Sn–Pg′, 13.6° ± 4.2; 14.7° ± 5.1 (**free of the frame**, though it reads the glabella's depth) | 11.69°; 11.69° | as today | 10.57°; 11.05° | 10.80°; 11.37° |
| H1 and H2 (`tragion_top_of_head`, `menton_sellion_length`), asked layer | 0; 0 | 0; 0 | 0; 0 | 0; 0 (each a regression guard, not evidence: exact by construction) |

(Item (f)'s table prints the woman's pupil under A-ratio as 16.07; it is 17.536353 − 1.471757 =
16.064596.)

**What the table decides, and what it does not** (corrected after review 18). Every reading
that compares a number with what it was set from is a regression guard, not evidence: H1 and H2
on the asked layer, and H3 under an anchor that puts the corner at `y_E` (and under A-ratio on
the two medians). They catch faults of the code (seeds s1 to s3); they say nothing of the anchor.

(1) *The outer corner on the corpus's anchor (item (f) 1) is what the code's own source asks.*
Today the code puts the pupil at the survey's eye height and the outer corner `k` above it, so
H3 reads −1.10%; −1.35%; with the corner at `y_E` it reads 0, by construction. That is a fix of
the code against its source, not a finding about the face, and it is true only if eye height,
sitting, is taken to the ectocanthus, which is not filed (request 16; were it another point, the
fix would be to that point). **It is not a change of the eye alone:** the brow's three points on
each side (before BR7) and both cheek apices hang from the pupil's height (`facies.rs`, the brow's peak and
the cheek's apex), so they move down 1.26; 1.47 with it unless `brow_height` and `cheek_drop` are
derived again. And it keeps A1 (the sellion at the corner, `drop − k` = 0), so F3's owed source
range, [0.0800, 0.0989] of tth (build item (f3)), refuses it by name. Built ahead of the rise, it
holds only while that range is not attached: so (f3) is built together with (f2) and never
before it, and the brows' and cheeks' move is shown with (f1).

(2) *The rise itself* (A-ratio against (f) 1 only). **What it is:** the triangle of the tragion,
the sellion and the menton is rigid (`D_S` and `D_M` from 3D Facial Norms, the length `L` and
`w_t` are fixed), so the rise turns the whole lower face about the ear's axis: the sellion from
9.76°; 10.38° to 16.46°; 17.20° above T's horizontal, the menton from 51.69°; 50.48° to 45.00°;
43.66° below it, **a turn of about 6.7°; 6.8° chin-forward**. **What it changes in the corpus's
readings:** H1 and H2 are regression guards either way and the chin arc does not move (item (f)
3); H3 is the eye's height, and the rise as a fixed share (A-ratio) departs from the survey's eye
height by more than 1% on about half of real bodies while matching it on the medians (HG5). **What
speaks for it:** Young's design values (the sellion over the corner, the menton under the
vertex); Snyder's boys for the man (the menton from −1.88 SD to −0.74 SD), a measured sample of
16.5 to 17.5 years: a sample still growing would read a shorter head than adults, which would
favour the rise, and whether head height still grows after 17 is not filed, so **the direction of
that bias is unknown**; and **Celebi 2013's measured adults, both sexes** (CC BY 3.0; Turkish
orthodontic patients, Class I, aged 20 to 27, 48 men and 48 women, natural head position; filed in
B10 §1.1 and already used in item (f) 3). Against the glabella's vertical the subnasale stands
0.25; −0.12 in front of it today (−1.34; −1.48 SD) and 6.96; 6.77 under A-ratio (+0.48; +0.24 SD),
against 5.2 ± 3.7; 5.8 ± 4.0; the soft pogonion −11.75; −11.28 today (−1.30; −1.13 SD) and 3.32;
3.42 under A-ratio (+0.69; +1.00 SD), against −1.9 ± 7.6; −3.5 ± 6.9. **These readings depend on
the frame**: they rest on A6 (our head bone's up is the Frankfurt normal: unchecked), on how
Celebi's horizontal (7° above sella–nasion) lies against ours, and on the glabella's depth (by
P1's rule under A-ratio; with 4 kept, A-ratio reads the subnasale 3.43; 2.69 and the pogonion
−0.21; −0.66 in front of it). **The frame-free reading does not separate them:** Celebi's facial
convexity angle G′–Sn–Pg′, 13.6° ± 4.2; 14.7° ± 5.1, reads 11.69°; 11.69° today and 10.57°;
11.05° under A-ratio (it still reads the glabella's depth: with 4 kept, 6.97°; 6.51°). **What
speaks against it:** no measured adult reading was found; P18's difference (the pogonion behind
the subnasale, which reads the chin's own radius) is mixed for the man and worse under A-ratio for
the woman (3.35 against 7.1; 9.3: 5.95 short, against 1.86 over today). Without a measured sellion
height or a measured adult head height (requests 15 and 17) and without request 16, **no reading
makes the rise right or wrong.** That rests on request 16 as (1) and (3) do: were eye height,
sitting, taken to another point, H3 would read another landmark.

(3) *B′ on the eye's height.* B′ departs from the survey's eye height by 2.46%; 3.20% on the
medians, beyond 1% and beyond the floor, and is within 1% on 17.9%; 13.3% of the grid (13.2%;
7.4% of people by stature alone, all of them tall). With H3 reported and not held, the gauge does
not refuse B′; it reports it. That rests on reading eye height sitting as the ectocanthion's
(section 4; request 16); were it another point, the choice would return to item (f) 4.

**The deciding table, in short** (ours less the reference, man; woman; the rise is item (f)'s
11.66; 11.24; every eye-height row rests on request 16):

| | the corner per body, no rise ((f) 1 only) | the rise as a fixed share (A-ratio) | Young's shares (B′) | kind of reference |
|---|---|---|---|---|
| sellion over the survey's corner height (`y_E`), less Young's 12 scaled | −11.66; −11.24 | 0; 0 | −2.80; −3.48 (over B′'s own corner 0; 0 by construction: that corner sits 2.80; 3.48 below the survey's) | Young (design); no measurement exists |
| menton under the vertex, less Young's 228 scaled | −13.45; −6.97 | −3.18; +2.91 | −5.80; −0.32 | Young (design) |
| menton under the vertex, less Snyder's 218 ± 9 | −1.88 SD; none | −0.74 SD; none | −1.03 SD; none | Snyder (measured; boys of 17, men only; the bias's direction unknown) |
| G vertical to Sn, Celebi 5.2 ± 3.7; 5.8 ± 4.0 | −1.34; −1.48 SD | +0.48; +0.24 SD | +0.09; −0.19 SD | Celebi (measured adults; frame-dependent, rests on A6; a comparison) |
| G vertical to Pg′, Celebi −1.9 ± 7.6; −3.5 ± 6.9 | −1.30; −1.13 SD | +0.69; +1.00 SD | +0.23; +0.39 SD | the same |
| facial convexity angle, Celebi 13.6° ± 4.2; 14.7° ± 5.1 | 11.69°; 11.69° | 10.57°; 11.05° | 10.80°; 11.37° | Celebi (measured adults; free of the frame); does not separate the three |
| the eye's height (H3) on the two medians | 0; 0 (a regression guard) | 0; 0 (a regression guard) | +2.46%; +3.20% | the survey's eye height (measured) |
| the eye's height (H3): grid bodies within 1% | all | 18.5%; 18.2% | 17.9%; 13.3% | the same, body by body |
| the eye's height (H3): people within 1%, by stature alone | all | 54.5%; 47.7% | 13.2%; 7.4% | the same; an estimate |
| F3's owed source range on the sellion over the corner | refused (A1 kept) | inside | inside | Young (design; build item (f3)) |
| what else moves | the pupil, the eye's nodes, the brows and the cheek apices: −1.26; −1.47 | the same, and the lower face turned about 6.7°; 6.8° chin-forward about the ear | the pupil and what hangs from it −4.06; −4.96, and the lower face turned about 5.1°; 4.7° | the construction |
| `tragion_top_of_head`, `menton_sellion_length` (H1, H2, asked layer) | 0 | 0 | 0 | regression guards in every column, exact by construction; not evidence |

**Decisions, as taken by the lead (2026-12-08)** (after review 18 of the nodes lane):

- H3 is reported per body under every anchor and held under none until request 16 is answered:
  a reference reading. H1 and H2 on the asked layer are held at 1% and labelled as what they
  are, regression guards exact by construction. The 2.5 mm floor applies to the got layer only.
- Build item (i) stands after (f1) in the build's order and meets (f2) as its text says (H3
  reported, the grid's spread pinned as a reference).
- Snyder's head height and Celebi's three readings are pinned as comparisons, each with its
  sample, ages and kind (Celebi's G-vertical readings labelled frame-dependent), never held.
- The vertex node is `head.vertex`, a `Place` on the middle plane on the head bone's up ray.
- `homo_unheld`'s head row is split, when build item 10 is built, into the construction's part
  (the asked layer against the composite, a reference) and the form's (kept unheld).

The question of the rise stays with the owner and is restated here, not answered. The evidence
leaves three choices. The first keeps the face where it is and moves only the eye's outer corner
to the survey's eye height, body by body; it moves the brows and cheek apices with the pupil, it
is the only choice that follows the survey's eye height on every body, and it leaves the sellion
11.66; 11.24 under Young's design value, the head 1.88 SD taller than Snyder's boys and the face
1.1 to 1.5 SD behind Celebi's frame-dependent adult means, and F3's owed range refuses it. The
second raises the face as a fixed share of the head (A-ratio); it turns the lower face about 7°
chin-forward about the ear, matches Young's design values, reads nearer Snyder's boys than either
other choice (−0.74 SD) and within about one SD of Celebi's frame-dependent means, and departs
from the survey's eye height by more than 1% on about half of real bodies. The third takes
Young's shares whole (B′); it turns the lower face by about 5°, reads
nearest Celebi's frame-dependent means (within 0.4 SD) and −1.03 SD against Snyder's boys, and
departs from the survey's eye height on the medians too (2.46%; 3.20%) and on most bodies. No
frame-free measured reading separates the three. The lead recommends that nothing be built from item (f)
beyond the gauge's asked layer (build item (i)) until the owner has seen this table and request
16 is answered.

**The three choices, built as an experiment (2026-12-08).** The owner, shown the table: "Best to
wait. You can experiment by building 3 models, each model from each one of your choices then
tell me." The three were built on a branch that is never merged (`x-facies-three`: one switch on
the face plan's defaults), with today's face beside them, and the median two's heads pictured
from the front and the side with every head node. All three build with no relation or attached
range refusing them, and every figure of this text that was checked came out within 0.01 mm (the
sellion's rise, the pupil's move, the turn of 6.69°; 6.82° and 5.07°; 4.68°). Read off the built
nodes, man; woman, in the order today, the first, the second, the third choice: the sellion over
the pupil 0, 1.26, 12.91, 12.91; 0, 1.47, 12.71, 12.71; the glabella over the sellion 15.4, 15.4,
3.8, 6.6; 14.1, 14.1, 2.8, 6.3; the pogonion behind the subnasale 12.0, 12.0, 3.6, 5.7; 11.2,
11.2, 3.4, 5.8; the pupil over the stomion 73.3, 72.1, 60.4, 60.4 (man). The second and third
also move the upper face back (the man's sellion 2.7 and 1.9) while the chin comes forward
(11.5 and 8.9). A checker that did not take the pictures read the profiles by eye, from general
knowledge and no filed source: the third most natural (the glabella over the pogonion), then
the second (the glabella nearly level with the sellion, the chin past the glabella), then today
and the first, which read alike (the nasal root at eye level, the chin receding). So the look
ranks the choices in the opposite order to the one measured reading (H3). **The pictures
compare the nodes' layouts only:** from the eyes down the head's form has nothing behind the
nodes (the nose, mouth and chin stand 15 to 45 mm in front of the neck column). Found on the
way: the woman's glabella stands 3.19 in front of her sellion today, outside P1's owed range
[0.91, 2.85] before any choice (the second and third bring it to 1.86). The owner's answer
stood: wait for requests 15 and 16.

**What research file B11 decides (2026-12-09; the lead's reading by hand, not reviewed).** B11
(`docs/research/library/B11-eye-height-sellion-orbit-toes-fingers.md`) answers requests 16 and 17
and, for men, 15 and part of 13. Its sources for what follows are public domain: ANSUR II's
report (NATICK/TR-15/007) and Kennedy 1986 (AAMRL-TR-85-062: USAF men of 1965, n 1,236, and
rated men of 1967, n 2,420; USAF women of 1968, n 1,905, and its rated-size subset, n 455; head
in the Frankfort plane; means, and differences of two means of one sample, for which no SD is
printed).

1. *Request 16.* ANSUR II takes eye height, sitting, to the **ectocanthus** with the head in the
   Frankfurt plane, and sitting height and tragion to top of head in the same plane. So the
   survey's `y_E` is the outer corner's height, as conclusions (1) to (3) assumed, and the
   caveat on them falls. **H3 may be held**, and only a corner placed per body holds it on every
   body: the third choice (B′) is refused by it on the medians and the second as a fixed share
   off them, as the grid table says.
2. *Request 15, men.* The sellion stands **8.2 (1965) and 12.0 (1967) above the ectocanthus**.
   Built: today −1.26 (the sellion below the corner), the first choice 0, the second and third
   11.66 over their own corner. A nose bridge level with the eye is not what was measured;
   Young's design 12 is the upper of the two measured means. No woman's figure and none to the
   pupil exist.
3. *The chin under the eye, both sexes* (the same samples' menton to top of head less
   ectocanthus to top of head, so free of the vertex and of hair): **109.4 and 108.2; 101.5 and
   103.5**. Built, the menton under the outer corner: today 122.42; 113.11, the first choice
   121.16; 111.64, the second 110.89; 101.75, the third 110.71; 101.50. Today's lower face
   hangs 13.0 to 14.2; 9.6 to 11.6 too low under the eye; the second and third are within 2.7;
   2.0. This is the only measured reading on the woman, and it points to a rise; **review 19:
   it rests on reading 6's assumption and is likely, not established** (below). With
   `menton_sellion_length` as the survey gives it, it puts her sellion about 9.3 to 11.5 above
   her corner (by the anchor's own slope, 0.88 of the menton's move for one of the sellion's):
   derived across two surveys, an estimate and no number's source.
4. *The glabella, men* (request 13 in part): **16.2 and 14.8 above the sellion**, 2.0 and 1.8 in
   front of it; so 24.4 and 26.8 above the ectocanthus. Built, above the outer corner: today
   14.16, the first and second choice 15.42, the third 18.22: **too low by 6 to 13 under every
   choice**, because the glabella is a station of the head bone and does not move. Above the
   sellion the built 15.42 of today matches only because the sellion is low too; the second
   choice leaves 3.76. So the glabella must rise with the sellion: the crossing review 18 found
   under anchor A is this same fault, not a reason against the anchor.
5. *Depths, men:* the sellion 21.9 and 23.8 in front of the ectocanthus; built 24.01 under every
   choice. Nothing to change.
6. *Heights from the vertex are not compared across the two surveys for women:* Kennedy's women
   have the ectocanthus 117.6 and 119.6 under the vertex against ANSUR II's 108.9 (the men's
   114.5 and 119.5 against 113.8). Head height (request 17: 223.9 and 227.7; 219.1 and 223.1)
   therefore reads the second choice level for the man (224.67) and 8 to 12 short for the woman
   (210.69) while reading 3 already shows her chin at the measured distance under her eye: the
   difference is above the eye. **That it lies in the two samples' vertex (hair, say) is an
   assumption, not shown** (review 19): if Kennedy's women's corner was instead taken lower, as
   his own 1967 men's seems to have been against his 1965 men's, the difference does not cancel
   in reading 3, and by the vertex today's woman (220.57) fits his 219.1 and 223.1.

**What the measurements together ask for is none of the three as built:** the outer corner on
the survey's height body by body (the first choice's eye), the sellion a measured amount above
it (8.2 to 12.0; Young's 12 scaled is 11.66; 11.24), the nose, mouth and chin following the
sellion (the second choice's lower face on the medians), and the glabella about 15 to 16 above
the sellion. That is item (f)'s anchor A with the glabella hung from the sellion. Owed before
anything is built: item (f) written again on B11 as text and reviewed (the amount above the
corner and whether it scales; the woman's figure, which is derived; the glabella's and the
brow's new rule; what the turn of the lower face becomes when the corner is per body; the
ranges P1 and F3 re-sourced from Kennedy's men), then the gauge's rows for the sellion, the
glabella and the menton under the corner, each held against Kennedy as a measured reference.

**Item (f) on B11: the face's heights, written again** (2026-12-09, by the lead by hand; text
only; **reviewed: "do not build from it as written"; K1 to K3 and K5 to K8 are replaced by
"The anchor after review 19" below, and stand here as the record of what was reviewed**;
nothing is built from it). The owner, given the reading above: "Go
ahead. At your discretion". It replaces item (f)'s parts 3 and 4 (where the pair sits, and the
choice) and the glabella's height; part 1, part 2's value, part 5's form of F3 and (ii) stand.
Millimetres, man; woman, on the median two; the built figures are those of the experiment
branch's fourth switch (`x-facies-three`, never merged), read off the emitted nodes.

K1. *The outer corner follows the survey, body by body:* `y_E` = `tragion_top_of_head` −
(`sitting_height` − `eye_height_sitting`), 17.37; 17.54 above the tragion. Source: the corpus
(ANSUR II, to the ectocanthus, head in the Frankfurt plane: B11, 16). The pupil is `k` under it
(part 1). H3 then reads 0 on every body by construction: a regression guard, not evidence.

K2. *The sellion is `s` above the corner:* `s` = (12/135) × `tragion_top_of_head` = 11.66; 11.24,
part 2's value kept. Its source stays Young's design 12; beside it, as comparisons, stand
Kennedy's two measured means for men, 8.2 and 12.0. Why the upper of the two and not their
middle: the 1967 sample is the larger (2,420 against 1,236), and reading 3 above, the only one
with women in it, asks for it in both sexes: with `s` the menton stands 110.89; 101.75 under the
corner against the measured 109.4 and 108.2; 101.5 and 103.5, and with 8.2 in the man's place
(7.97; 7.68 scaled) it would stand about 114.1; 104.9 (by the medians' slope of the menton on
the sellion, 0.88: an estimate, not built). F3's source range stays Young's, [0.0800000,
0.0988593] of `tragion_top_of_head`; Kennedy's means cannot be made shares of it, because his
samples' tragion to top of head is not filed (request 18).

K3. *The glabella hangs from the sellion:* `y_G` = `y_S` + `g`, `g` = (15.5/131.15) ×
`tragion_top_of_head` = 15.50; 14.95. Source: Kennedy's men (16.2 and 14.8 above the sellion;
15.5 is their middle); the scale, the median man's own dimension, is the engine's own, and the
woman's is the man's ratio on hers. Its depth follows P1's rule (item (f), 7): built 1.96; 1.86
in front of the sellion against Kennedy's measured 2.0 and 1.8. The node leaves the head
bone's station at t 0.25 (on the medians it stands at 0.3395; 0.3457 of the bone). "The
glabella above the sellion" holds by construction, so no body's sellion crosses it: what
refused anchor A is gone. Section 4's withdrawn check of 10 to 25 has a measured reference now.

K4. *The nose, the mouth, the chin, the gonion and the zygion's depth follow the sellion* by
section 4's construction, unchanged. On the medians every figure of the A-ratio column of
"What each moves" stands (the corner per body is the median's share there), except the
glabella's two rows. The menton's root: its proof's conditions (`y` < 0 < `y_S`, `f_S` > 0,
`f_M` > 0 on `Y`) were not recomputed per body for this anchor; the build over the grid met no
refusal of the root (K5), which is evidence and not the proof. Owed with the review.

K5. *Built.* The medians emit 67 head nodes with both owed readings inside their ranges (P1
1.96; 1.86, F3 11.66; 11.24). Over review 4's grid **4,454 of 4,476 bodies emit; 22 are refused,
all women, all by one attached range:** the gonion's `rise` of 0.5 lies above P13's range, whose
upper end on those bodies is 0.4836 to 0.4985 (statures 1.462 to 1.567 m, 80.5 to 99.9 kg, most
with the head trait at 3). Under today's defaults all 4,476 emit. Nothing is loosened. **The
cause, read from the code and not computed per body:** the gonion stands halfway between the
chin's station and the stomion (`rise` 0.5, the engine's own), while P13's range is Robbins's
share `p` of the tragion-to-gnathion height, [0.2433, 0.3629], turned into a `rise` on each body
(`facies.rs`, `rise_of`). The stomion now rides on `y_E`, which is highest on the shortest
bodies (K8), so on them the halfway point passes 0.3629 of that height. **Proposed, for the
review:** the gonion's height is no longer tied to the stomion but placed by Robbins's own
quantity, `p` of the tragion-to-menton height, with `p` each sex's median value under this
anchor (0.3165; 0.3279, item (f)'s A-ratio column: inside the range on every body, being a
fixed share), and `rise` becomes a derived reading. **Tried on the experiment branch** (`p`
0.31658; 0.32795): the median two's gonion moves 0.01, and **all 4,476 grid bodies emit**, with
every attached range of the face holding. The rule itself (a fixed share where Robbins gives
three design points) is still for the review.

K6. *The anchor against what was measured* (built; then Kennedy's 1965 and 1967 men; his 1968
women and their rated-size subset):

| | built | measured |
|---|---|---|
| the sellion above the outer corner | 11.66; 11.24 | 8.2, 12.0; none |
| the glabella above the sellion | 15.50; 14.95 | 16.2, 14.8; none |
| the glabella above the outer corner | 27.16; 26.19 | 24.4, 26.8; none |
| the menton under the outer corner | 110.89; 101.75 | 109.4, 108.2; 101.5, 103.5 |
| the sellion in front of the outer corner | 24.01; 22.85 | 21.9, 23.8; none |
| the glabella in front of the sellion | 1.96; 1.86 | 2.0, 1.8; none |
| the outer corner under the vertex | 113.78; 108.94 (the corpus, by construction) | 114.5, 119.5; 117.6, 119.6 |
| the menton under the vertex | 224.67; 210.69 | 223.9, 227.7; 219.1, 223.1 (the woman's: reading 6) |

Every row with a man's measurement lies inside or within 0.4 of the two samples' span, but the
menton under the corner, 1.5 past it. Today's face reads −1.26, 15.42, 14.16, 122.42; 113.11 on
the first four rows.

K7. *The brow is left behind, and is open.* The brow's points hang 25 over the pupil (the
engine's own; request 13 found no usable source), so with the glabella raised the brow's peak
stands 3.41; 2.66 **below** the glabella, where it stood 9.58; 10.92 above. Nothing in the plan
refuses it. Whether the brow hangs from the glabella, the sellion or the pupil is not decided
here. **Proposed as text since: "The brow's own rule", the last part before section 12 (round 1
reviewed, "fix first"; rewritten on the lead's decision of 2026-12-10; round 2 reviewed, "fix
first", its four fixes made and checked by the lead from the diff).**

K8. *What the per-body corner costs.* The eyes, and with K2 to K4 the whole face, now ride on
`y_E`, which runs 8.93 to 25.89; 8.06 to 27.63 above the tragion over the grid and falls with
stature (item (f), "Why A fails"): the survey's conditional mean, where a fixed share (A-ratio)
departs from it by more than 1% on about half of real bodies. Not computed: the glabella's
share of the head bone over the grid, and how near the vertex it comes on the shortest heads.
`homo.rs`'s head-height target and `homo_unheld`'s row change as item (f) says (build item 10
comes with it).

**Owed before a build, in order:** a review by a model that wrote none of this (the lead wrote
it and ran its experiment); K5's rule for the gonion; the brow (K7); K4's proof and K8's two
figures over the grid; request 18; then the gauge's rows of K6 as held readings and build items
(f1) to (f3) written again on this anchor.

**The anchor after review 19** (2026-12-09; `C:/lv/lanes/rev-nerv4/19/review19.md`, by a model
that wrote none of the text above; verdict "do not build from it as written"; this part is the
lead's by hand, reviewed once more (review 20) and corrected; **nothing is built from it yet**). Millimetres, man; woman,
the median two; built figures are the experiment branch's seventh switch (`x-facies-three`,
never merged), read off the emitted nodes.

*What the review found, each checked by the lead against the experiment's own output.*

- **K2 took the largest of three measured figures and K6 left out the rows that go against
  it.** From the vertex, with no eye landmark involved, Kennedy's men have the sellion 106.3 and
  107.5 down and the glabella 90.1 and 92.7; K built 102.12 and 86.62: **4.2 to 5.4 and 3.5 to
  6.1 too high.** His 1965 sample's vertex agrees with ANSUR II's (ectocanthus to top 114.5
  against 113.8); his 1967 sample's does not (119.5), and what grew between the two is the
  eye's row (5.0) and not the sellion's (1.2) or the glabella's (2.6): the 12.0 is that
  sample's eye landmark, not a higher sellion. A third row was not used at all: the 1950 men's
  sellion stands 6.6 above the **inner** corner (n 4,000), where K built 14.17. A larger sample
  does not settle a difference between surveys. Young's 12 is a design value for male aviators
  and may come from the 1967 men: whether it is a second source or the same one is not known.
- **Reading 3 on the woman** rests on reading 6's assumption (corrected in place above). What
  survives the most hostile fair reading of "10 to 14 too low": for men 6 to 10 (the rest is
  face length: Kennedy's sellion to menton is 117.6 and 120.2 against the survey's 122.3 to
  122.6, which the body data hold); for women between 0 and about 6.
- **K3** moved the glabella off the station that carries the measured head length without
  saying so, scaled by the head bone's length where it wrote `tragion_top_of_head`, and made a
  share of Kennedy's means by the median man's own 131.15, which K2 had refused to do.
- **K5** described the 22 bodies wrongly (they are 1.409 to 1.567 m and 62.8 to 99.9 kg, 13 of
  them at 1.409; the ranges' upper ends 0.4758 to 0.4986; the head trait at 3 on 10), and its
  rule fixed `p` inside P13's range, so that the check could no longer fail: "all 4,476 emit"
  held by construction. Its two values were today's halfway rule on the medians, in the
  opposite order by sex to Robbins's.
- **K8:** a corner per body puts the eye's corner 8.1 to 27.6 above the orbitale across the
  grid, in an orbit 33 high (B11, 14a): a small difference of three regressions on stature,
  mostly measurement error by B11's own warning. It is what refused the 22.
- Arithmetic: the experiment's pupil over the stomion under the first choice is 72.1, not 73.3
  (corrected in place); K6's "within 0.4" fails on one row by 0.72.

*The anchor, as it stands.* One measured sample carries the upper face: **Kennedy's USAF men of
1965** (n 1,236; ectocanthus, sellion, glabella and menton each to the top of the head, the head
in the Frankfurt plane), chosen because its vertex-to-corner height is the survey's own.

L1. *The outer corner is a fixed share of the head's height:* `y_C` = `ρ_E` ×
`tragion_top_of_head`, `ρ_E` = 0.132453; 0.138654 (the median body's `y_E` over its
`tragion_top_of_head`; ANSUR II's means give 0.1327; 0.1383, the same within 0.04 mm on the
medians). 17.37; 17.54 above the tragion, 113.78; 108.94 under the vertex. **The cost:** a
body's eye no longer stands at its own survey height. Over the grid the departure reaches about
10 (`y_E` runs 8.06 to 27.63 there), and the eye's heights above the seat and the floor depart
by the same amount. H3 is a reported reading and not held: within 1% on about 18% of the grid's
bodies, and on 54.5%; 47.7% of people by the gauge's estimate (HG5). Reading 1's "H3 may be
held" is true of the landmark and is not taken up: holding it is what K8 costs.

L2. *The sellion and the glabella stand at that sample's proportions under the vertex:* with
`V` = `tragion_top_of_head` − `y_C`, the sellion is (106.3/114.5) × `V` under the vertex and the
glabella (90.1/114.5) × `V`. Built: the sellion 105.63; 101.14 under the vertex, **8.15; 7.80
above the corner**; the glabella 89.53; 85.72, 16.10; 15.41 above the sellion. A share of a
length the same sample measured, so K2's objection does not arise; the scaling by `V` is the
engine's own, and it rests on the built `V` being Kennedy's "Ectocanthus-to-Top of Head": the
same landmark by name, and means 0.7 apart. The woman's are the men's proportions on her own
`V`: **derived, not measured** (no women's sellion or glabella is filed: request 18).

L3. *The glabella leaves the head-length station, and the text says so.* It stands at t 0.317;
0.322 of the head bone where the skull's widest section, which carries `head_length`, is at
0.25. **Until the head's form decides otherwise the section stays at 0.25**, and the node's
height over it, 8.83; 9.13, is a pinned reading of the build, so that a later move of either is
seen. The node's depth is a number of the plan and not read off the form: P1's rule from the
sellion's depth (1.96; 1.86 in front of it, inside P1's range: a guard by construction as F3
is, since no recipe moves it: review of (L-a)), so it needs no section under
it. The brow's parent, the order relation and three pinned test values read the glabella's
height and change with it.

L4. *The lower face follows the sellion* as in K4. *The gonion keeps today's rule* (halfway to
the stomion): under L1 all 4,476 grid bodies emit with every attached range holding, P13's
among them (the grid run of the seventh switch; its log does not record the switch, the
lead's command did), so K5's proposal is withdrawn and the check can still fail.

L5. *The anchor against what was measured* (built; Kennedy's 1965 and 1967 men; his 1968 women).
**Four rows are the 1965 sample by construction** (L2) and are no evidence; they are marked.

| | built | measured |
|---|---|---|
| outer corner under the vertex | 113.78; 108.94 | 114.5, 119.5; 117.6, 119.6 (her vertex: reading 6); ANSUR II 113.8; 108.9 |
| sellion under the vertex (by construction) | 105.63; 101.14 | 106.3, 107.5 |
| glabella under the vertex (by construction) | 89.53; 85.72 | 90.1, 92.7 |
| menton under the vertex | 227.94; 213.88 | 223.9, 227.7; 219.1, 223.1 (her vertex: reading 6) |
| sellion above the outer corner (by construction) | 8.15; 7.80 | 8.2, 12.0 |
| sellion above the inner corner | 10.66; 10.74 | 6.6 (1950 men) |
| glabella above the sellion (by construction) | 16.10; 15.41 | 16.2, 14.8 |
| menton under the outer corner | 114.16; 104.94 | 109.4, 108.2; 101.5, 103.5 |
| sellion in front of the corner | 24.01; 22.84 | 21.9, 23.8 |

**The rows that test it, for the man, against the 1965 sample:** the corner under the vertex
0.72 short; the menton under the vertex 4.04 past (0.2 past the 1967); the sellion above the
inner corner 4.06 over the 1950 men's; the sellion 2.11 further in front of the corner. The
menton's 4.0 is the face's length: the survey's is 4.76 more than Kennedy's 1965 men's (122.31
against 117.6 from sellion to menton), the body data hold it, and the same 4.76 is the menton
under the corner. **How high the sellion stands over the corner is uncertain by about 8:** the
1950 men give about 4 (6.6 over the inner corner, less the 2.51; 2.95 the engine's own tilt
puts between its two corners: an estimate through that tilt), the 1965 men 8.2, the 1967 men
12.0. The anchor takes the middle one because that sample's vertex-to-corner height is the
survey's (114.5 against 113.8), which is a weak discriminator: for women the same comparison
is 8.7 to 10.7 apart. **The woman:** her chin under her eye's corner moves 8.17 (113.11 to
104.94), where review 19 found only 0 to about 6 of today's excess established for her; it
ends 1.4 to 3.4 past Kennedy's women's 101.5 and 103.5, and under the vertex 5.2 to 9.2 short
of theirs. Her face follows the man's rule; nothing measured on women says it should not, and
nothing measured says it should. Against today (the sellion 1.26; 1.47 under the corner, the
menton 234.94; 220.57 under the vertex): the sellion rises 8.15; 7.80, the glabella 8.83;
9.13, the menton 7.00; 6.69; the outer corner falls 1.26; 1.47.

L6. *The brow* hangs 25 over the pupil as today and ends 0.51 under the glabella; 0.31 over it:
level. Proposed with the build: the order relation "the brow's peak no lower than the glabella
less 1", which holds on the median two and has not been run over the grid; it is attached only
if the grid holds it. The brow's own rule is still for the brow's item. **Since BR7** ("The
brow's own rule", BR5): the peak hangs from the glabella, at its height less `drop` (default 0),
so L6's reading is exactly 1 − `drop`, an identity; the relation is **retired**, never attached
(it failed on 676 of the grid's 4,476 under the old 25), and its reading is pinned as a check of
the construction (t4, and `caput::brow_margin`).

L7. *F3 becomes a guard by construction, and the measured rows go to the gauge.* Young's
[10.49, 12.97] no longer holds the reading (8.15; 7.80). Under L2 the sellion over the corner
is 8.2/114.5 of `V` on every body, so no range on it can fail: it is kept as a regression
guard and called one. The rows of L5 that test the anchor are held as readings of the
head-height gauge, each with its sample. One more is reported and not held: the sellion to the
menton over `V`, **1.075; 1.035 built against 1.027 and 1.006 measured (men)**: the one place
the survey's face and Kennedy's disagree, and the only part of the anchor that varies by body.

**Owed before a build, in order:** L3's question to the head's form; K4's proof per body; L6's
relation over the grid; request 18; then the gauge's rows of L5 as held readings (the 1965 men
a measured reference for the man, a comparison for the woman) and build items (f1) to (f3)
written again on this anchor. Review 20 (`C:/lv/lanes/rev-nerv4/20/review20.md`, by a model that
wrote none of it): "build from it after these text fixes"; its eight are made above by the lead
and are not re-reviewed.

**The build on the anchor, one coder an item** (2026-12-09; the lead's by hand; it replaces
build items (f1) to (f4) of "Item (f)'s text", part 10; (f5) and (f6) stand as they are, on
these heights). The experiment branch's seventh switch (`x-facies-three`, `d0736630`) is a
reference to read and is never merged: the build has no switch.

- **(L-a) The heights and the glabella, in `homo/facies.rs`.** The outer corner at `ρ_E` ×
  `tragion_top_of_head` with the pupil `k` under it (item (f), 1); `ρ_E` computed from the
  corpus's median body of the sex and not typed. `V` = `tragion_top_of_head` − `y_C`; the
  sellion (106.3/114.5) × `V` under the vertex; the glabella (90.1/114.5) × `V` under it, its
  depth by P1's rule with P1's range attached; `drop` derived (`y_S` − `y_C` + `k`) with F3 as
  a guard by construction, named so. Kennedy's four means are filed numbers with their sample
  (USAF men 1965, n 1,236, measured), and research file B11 joins `vinculum::SAMPLED_FILES`.
  The gonion, the lower face's construction and every attached range are untouched. **Held
  to:** the median two's nodes as L5's built column and the seventh switch's landmark print
  give them, to 0.01; all 4,476 grid bodies emit (the ignored test); the 22 coordinates of
  `SECTION4` moved on purpose, each named in the report (the nodes view's glabella is a recorded
  layout of 2026-12-07 and not a computed pin: left as it was).
  **Seeds the coder shows failing a test:** the sellion at 12/135 of the head's height over
  the corner; the glabella left on its station; the corner per body; `V` taken as the whole
  `tragion_top_of_head`.
  **Built (`feaa9b03` and the review's test gaps after it; review: "merge after these fixes",
  made by the lead; the lead's batch green):** the median two match the print on all 26 values;
  all 4,476 bodies emit; the coder's four seeds and the reviewer's five each fail a test. P12's
  spread in millimetres and P13's `rise` range moved with the face's own heights, no constant
  retyped.
- **(L-b) The readings, in the head-height gauge and the plan.** The four rows of L5 that
  test the anchor, held with their samples (the 1965 men a measured reference for the man, a
  comparison for the woman); the sellion to the menton over `V` reported and not held; the
  glabella over the widest section (8.83; 9.13) pinned; H3 reported per body; L6's relation
  run over the grid and attached only if every body holds it, else reported with the count.
- **(L-c) Pictures.** The head's nodes, front and side, the man and the woman each alone in
  the scene, through the picture check, against today's (`C:/lv/pics/7`, `v0_*`): every move
  of L5's last sentence and the moves in depth P1's rule brings (the eye band about 2.7 back,
  the nose and mouth about 3 forward, the zygion's depth) stated before the pictures are read.
  **Taken (`C:/lv/pics/8`, `la_*`; the picture check did not call it green, for the lead's list
  and not for the build):** every stated height and depth holds within 0.01 (the woman's eye
  falls 1.47, not 1.48; the man's brow ends 0.50 under the glabella, not 0.51); every ring at
  its pixel; one head a picture. **The lead's list of moves was incomplete:** the nose's root,
  tip and alae and the mouth's six points follow the sellion; the pogonion and the chin's sides
  the menton; the cheek apex and the two lid points the eye (1.26; 1.47 down, 1.75; 1.76 back).
  Nothing moved that the construction does not move. **By eye, mixed**, on the checker's own
  recollected norms and no filed source: the chin recedes less behind the subnasale (12.0 to
  6.2; 11.2 to 5.8) and the pupil nears half the head's height (48.4% to 50.5%; 49.4% to
  51.6%); the pupil to the stomion shortens (73.3 to 63.9; 67.8 to 58.5), and it reads the
  shorter head as worse where Kennedy's men measure it (L5). **Unchanged and still wrong:** the
  four mouth points stand at one depth (lips with no protrusion); the three brow points at one
  height and depth (before BR7: since BR7 the outer end stands `rim_back` behind the sellion and
  a fourth point, `orbit`, sits at the orbit's margin); in the side views the upper lid's label has no room, and coincident nodes
  share one label.

**The gauge on the anchor: build item (L-b) made exact** (2026-12-09; the lead's by hand, not
reviewed; it is build item (i), "The head-height gauge, asked layer", as HG1 to HG6 specify it,
with these changes and nothing else; the got layer, item (j), is not part of it).

- H1 and H2 as HG3 has them (regression guards, held at 1%).
- H3 `head.vertex_to_corner` against `sitting_height − eye_height_sitting`: **reported per
  body, held on none** (L1). On the median two it reads 0 to rounding; its least and most over
  the forty bodies are pinned as references.
- H4 `head.vertex_to_menton` (227.94; 213.88 built): references, none held: Kennedy's men
  223.9 (1965, n 1,236) and 227.7 (1967, n 2,420), his women 219.1 and 223.1 (1968; her vertex
  not comparable: reading 6) beside Young's and Snyder's rows as HG3 lists them.
- H5, the references of L5 that test the anchor, each a reading with its sample and its
  departure, none held: the outer corner under the vertex against Kennedy's 114.5 (0.72
  short, the man); the sellion over the inner corner against the 1950 men's 6.6 (4.06 over);
  the sellion in front of the outer corner against 21.9 (2.11 over); the menton under the
  outer corner against 109.4 and 108.2; 101.5 and 103.5; the sellion to the menton over `V`,
  1.075; 1.035 against the men's 1.027 and 1.006. The four rows that are Kennedy's by
  construction (L5) are regression guards and said to be.
- One pinned reading: the glabella node's height over the head bone's widest station (8.83;
  9.13), named so that a move of either is seen (L3).
- L6's relation, "the brow's peak no lower than the glabella less 1 mm": computed over the
  forty bodies and the grid's ignored test; attached to the plan only if every body holds it,
  otherwise reported with the count of bodies that do not and left unattached. **Since BR7**
  ("The brow's own rule", BR5) it is **retired as a relation**: the peak hangs from the glabella,
  so its reading is exactly 1 − `drop`, an identity, attached to nothing, with no bound;
  `caput::brow_margin` reads it as a pinned check of the construction.
- Seeds the coder shows failing a test, beside HG's s1 to s4: a reference's value mistyped by
  1 mm; a guard row reported as evidence (its kind); the pinned glabella reading moved by 1 mm.

*Built* (2026-12-09; `specula-model` `nervus::caput`, reviewed to "merge after these fixes"; the fix round is checked by the lead's batch and its twelve seeds, not by another reviewer): two
instruments, `head.offset` (one asked point's coordinate less another's, exact by TwoSum) and
`head.distance` (in double-double), calibrated in the gate; fourteen rows per person. Guards: H1
and H2 held at 1%; the four rows that are Kennedy's 1965 men by construction, each read as a
share of the body's own `V` against his share and held at 1e-4 of it (they read 0 to the f32
frames). Reported: H3 against the survey's own eye height. References, held on none: H4 and H5
with their samples. One pinned reading (L3). Every row of the median two is pinned as literals,
and H3's least and most over the forty (103.80 mm, body 0; 117.23 mm, body 29) as references.
L6: 4 of the 40 fail at 1 mm, the worst by 0.24 mm on a tall man: not attached. **Owed:** the
split of `homo_unheld`'s head row; L6's count over the grid; HG4's menton-root calibration case;
Celebi's rows of HG6.

**The lips in depth: text item (g), first part** (2026-12-09; the lead's by hand; text only,
**reviewed once and corrected; M1 to M3 built on 2026-12-10, commit `538d80dc`**, with P18 a
reported reading). Millimetres, man; woman, the median two on the anchor as
built; heights above the tragion, depths in front of it. Reviewed again in review 22 on
2026-12-10 (`C:/lv/lanes/rev-nerv4/22/report.md`); its fixes made by a finisher and checked in
that review's second round (`C:/lv/lanes/rev-nerv4/22/round2.md`).

*What is built.* M1 to M3 are built (2026-12-10, commit `538d80dc`), with P18 a reported
reading (C2), and reviewed (`C:/lv/lanes/rev-homo/58/REPORT.md`: merge after its fixes). That
round's fixes: three test comparisons written as clippy asks with a NaN still failing; two
figures of the grid's part below (4.22, 3.42) brought to the built code's; tests of the lower
lip's refusal at its boundary and of P18 at a face scale of 1.5; this text's M2, C2 and section
5 brought to what is built. *Before the build* (as this part was written), the mouth's four
middle points stood at one depth, `mouth_forward` = −2 from
the subnasale (the engine's own): subnasale 106.37; 100.88, and the upper lip's middle
(`upper_mid`, the labrale superius), the stomion, the lower lip's (`lower_mid`, the labrale
inferius) and the sublabiale all 104.37; 98.88, at heights −40.19, −47.83, −56.82, −66.33;
−34.86, −42.42, −51.30, −59.33. The pogonion 100.16; 95.09 at −86.79; −77.41.

*What is measured* (research file B10, 1.1 and 1.2).
- Celebi and others 2013 (CC BY 3.0; 48 Turkish men, 48 women, 20 to 27 years, Class I
  occlusion, an orthodontic clinic's and not a population's; lateral cephalograms, lips at
  rest; measured means): the upper lip **3.9 ± 1.7; 2.8 ± 2.1 in front of the line from the
  subnasale to the soft pogonion**, the lower lip 2.4 ± 1.9; 2.1 ± 1.6 in front of it; the
  mentolabial sulcus 5.4 ± 1.6; 5.9 ± 1.6 behind the line from the lower lip to the pogonion.
  Each is a distance from a line through two points of the face itself, so it does not
  depend on how the head was held: the three numbers can be filed before the question of Celebi's
  horizontal against our frame (item (g)'s second part) is answered; the depths placed from
  them wait for the chin (M5). His pogonion behind the
  subnasale (7.1; 9.3, a difference of means along his horizontal) does depend on it and
  stays with that part; built it is 6.21; 5.79.
- Young 1988 (design values, male aviators): the lips' most protruding point 1 in front of
  the subnasale (1, 1, 2 on his small, mid and large). A comparison.

*Built against measured.* From the built subnasale-to-pogonion line the upper lip's middle
stands **0.58; 0.72 behind** it (measured 3.9; 2.8 in front) and the lower lip's 1.12; 1.01 in
front (measured 2.4; 2.1). Against Young the lips stand 2 behind the subnasale where his
stand 1 in front. The sign of `mouth_forward` is wrong for the lips, as the research side
said on 2026-12-09; for the stomion, which lies in the cleft behind both lips, no figure is
filed.

*Proposed* (reviewed once: the first review's report was in the reviewer's message and no file
was kept; "build from it after these text fixes"; the eight made here by the lead were
reviewed in review 22, as the opening says; no number mismatched).

- M0. *Which points these are, assumed and said.* `upper_mid` and `lower_mid` are the
  vermilion's borders in the middle (the stomion plus and minus the filed red heights; Farkas's
  ls and li) and `sublabiale` the border of lip and chin (Farkas's sl, the stomion less the
  lower lip's height). Celebi's Ls and Li are cephalometric points, often each lip's most
  forward point, and his sulcus is read at its deepest point; his paper's definitions were not
  read. On the built line's slope a point 2 higher or lower changes the upper lip's depth by
  about 0.2 and, through the lower lip's line, the sublabiale's by up to about 0.4. Whether
  his lengths are corrected for the radiograph's enlargement is not known (at most about 0.3
  here). **Answered by B12 (the part after the chin's): the two lips' points are his; the
  enlargement's bound is 0.5.**
- M1. `upper_mid` and `lower_mid` each get a depth of their own: Celebi's distance in front
  of the subnasale-to-pogonion line, perpendicular to the line, at the point's own height, by
  sex, not scaled (as the filed red heights are not; the line they hang from scales with the
  face). On the median two: the upper lip 108.88; 102.42 (2.51; 1.54 in front of the
  subnasale; a horizontal reading would give 108.86; 102.41), the lower lip 105.66; 99.97
  (0.71; 0.91 behind it). Two numbers of the mouth, `upper_protrusion` and
  `lower_protrusion`, filed with Celebi's sample, each with the source range the rule gives
  ("Ranges" above: his mean less and plus 3 SD, mean and SD each widened by half the last
  printed digit): the upper lip −1.40 to 9.20; −3.70 to 9.30, the lower lip −3.50 to 8.30;
  −2.90 to 7.10. What the generator accepts for each, the lead's choice, 2026-12-10: −0.010
  to 0.015 m.
- M2. `sublabiale` stands Celebi's sulcus depth behind the line from the placed lower lip to
  the pogonion, perpendicular to the line, at its own height: 98.42; 92.47, which is 1.74;
  2.62 behind the pogonion. The number is `sulcus_depth` (5.4; 5.9), filed with Celebi's
  sample like the two protrusions, with the source range by the same rule, 0.40 to 10.40;
  0.90 to 10.90. What the generator accepts, the lead's choice, 2026-12-10: 0 to 0.015 m.
  **As built, a lower lip's middle at or under the pogonion's height is refused by name**
  ("lower lip's middle above the pogonion"): the line from it to the pogonion is then level or
  turned over, so the sulcus's perpendicular divides by zero at the pogonion's height and changes
  sign under it. At default numbers it cannot fire on the grid (the lower lip's middle stands at
  least 18.80; 16.72 above the pogonion, review 58); within the generator's ranges it can (the
  median woman with `upper` 0.035 and `red_lower` 0.020; the median man with `red_lower` 0.020
  and the nose's `length` 0.080).
- M3. *The stomion is tied to the placed lips:* it stands exactly `cleft_depth` behind the
  rearmost of the two lips' middles (1.2 by default: the engine's own figure, today's 1.29;
  1.09 at the means rounded), so that by construction, over the whole of M1's ranges, the
  stomion is never in front of either lip, and behind both wherever `cleft_depth` is above 0
  (at the default 1.2, on every body of the grid). A stomion
  fixed 2 behind the subnasale would fail it below about two thirds of an SD under Celebi's
  lower-lip mean. On the median two the stomion moves 0.09 forward; 0.11 back, and the mouth's
  corners with it. `mouth_forward` is no longer a number of the plan; the cleft's 1.2 is, as
  `cleft_depth` (the engine's own; what the generator accepts, the lead's choice, 2026-12-10:
  0 to 0.006 m). `upper_protrusion`, `lower_protrusion`, `sulcus_depth` and `cleft_depth`
  replace the mouth's `forward` (which accepted −0.015 to 0.015). Nothing filed supports or
  rules out the 4.4; 3.7 it leaves between the upper lip's middle and the stomion.
- M4. *Against the other two filed figures for the lips' front:* Young's design values have
  it 1 in front of the subnasale (each printed to a millimetre, so 0 to 3), and Robbins's
  clay about 4 (small female, large male). M1's 2.51; 1.54 lies between them.
- M5. *What moves with the chin.* The three distances are numbers that can be filed now; the
  placed depths hang from the built pogonion and are placed after the chin is settled, or
  read again when it moves: for a pogonion 1 further back the upper lip goes back 0.23; 0.22,
  the lower 0.50; 0.52 and the sublabiale about 0.66. How far the chin may move is wider than
  1 to 3.5: Celebi's convexity angle (soft glabella, subnasale, soft pogonion: 13.6 ± 4.2;
  14.7 ± 5.1, which does not depend on the head's posture) reads 10.2; 10.6 built, inside one
  SD, and its means would put the pogonion about 9.8 behind the subnasale, 3.6; 4.0 further
  back than built. It reads the glabella too, which the anchor has just moved: a check for
  item (g)'s second part, not a number's source here.
  **Settled since by C1 of the chin's part below: the chin is not moved,** and the angle is a
  comparison there; the depths printed in M1 and M2 stand.
- The figures over the grid (the line's slope varies by body) are counted in the last part
  before section 12 ("The chin's reading and the lips' placement over the grid"). Owed with
  it: what a lip 3.9 in front of the line does to the head's form when the face is built
  (DISTANCE_FIELDS 7.16's crease at the lips' line).

**The chin against Celebi: text item (g), second part** (2026-12-09; the lead's by hand; text
only, nothing built; reviewed once, "build from it after these text fixes", every number
recomputed and none mismatched; the seven fixes made here by the lead were reviewed in
review 22 on 2026-12-10, `C:/lv/lanes/rev-nerv4/22/report.md`, and its own fixes, made by a
finisher, checked in that review's second round, `C:/lv/lanes/rev-nerv4/22/round2.md`).
Millimetres and degrees, man; woman, the median two on the anchor as built; depths in front of
the tragion.

*What the anchor changed.* P18's row above was written before the anchor: the pogonion stood
12.0; 11.2 behind the subnasale against Celebi's 7.1; 9.3. The menton's height comes from the
survey (its menton-to-sellion length under the sellion); its depth is what is left of the 3D
Facial Norms' mean distance from the tragion to the gnathion (one filed mean a sex, scaled by
head length, the gnathion taken as the menton) once the height and the tragion's half breadth
are taken out. The anchor raised the menton by 7.00; 6.69 at that distance, which carried it
forward; the chin's construction is as it was (`r_ch` = 10, the pogonion `r_ch` in front of the
menton and `r_ch` above it). Built now: the glabella 101.19; 95.82 deep, the subnasale 106.37;
100.88, the pogonion 100.16; 95.09, the menton 90.16; 85.09.

*Celebi's three figures for the chin, read on the built face* (his Table 2; B10, 1.1):

| | Celebi, men; women | built | apart, in his SDs |
|---|---|---|---|
| the subnasale in front of the glabella's vertical | 5.2 ± 3.7; 5.8 ± 4.0 | 5.19; 5.06 | 0.0; 0.2 |
| the soft pogonion in front of it | −1.9 ± 7.6; −3.5 ± 6.9 | −1.03; −0.73 | 0.1; 0.4 |
| the pogonion behind the subnasale (a difference of his means; no SD printed) | 7.1; 9.3 | 6.21; 5.79 | |
| the convexity angle at the subnasale (0° a straight profile) | 13.6 ± 4.2; 14.7 ± 5.1 | 10.24; 10.60 | 0.8; 0.8 |

Read by the glabella's vertical the man's chin stands 0.9 in front of his men's mean and the
woman's 2.8 in front of his women's (by the subnasale 0.9 and 3.5), inside one SD. His angle
and his two distances do not say one thing for the men: on the built heights (the glabella
68.10; 63.61 above the subnasale, the subnasale 60.31; 54.55 above the pogonion) his mean
distances make an angle of 11.08; 14.89, against his printed 13.6; 14.7. The women's agree;
the men's differ by 2.5°. Heights alone would have to be about 19% shorter, for the men only;
a tilt of the head changes neither side to first order; a mean of angles differs from the
angle of the means by about 0.1; 0.2° here (B12 section 7: −0.12; −0.22). That leaves a misprint or a definition the engine
cannot check (request 19). The distances are used; the angle is a comparison.

*His frame against ours.* His distances are along a horizontal constructed 7° from the line
sella to nasion (B10), whatever the head's posture in the radiograph. That construction is the
usual stand-in for the Frankfurt horizontal in this kind of analysis, the two lines standing
about 7° apart on average and a few degrees either way from person to person: **the lead's
recollection, shared by the reviewer, not filed** (request 19). If it is so, his frame is
ours on average under A6 (the head bone's up is the Frankfurt normal); if his sample's mean
angle between the two lines is not 7°, his means are tilted by the difference, which moves
the pogonion against the subnasale by 1.05; 0.95 a degree and against the glabella by 2.24;
2.06. The first row above, which the chin has no part in, reads 0.0; 0.2 SD apart, but it is
our constructions against his mean, each uncertain by a millimetre or more at 1.19; 1.11 a
degree: it could not show a mean tilt under 1° to 3°. Nothing speaks for a tilt, and nothing
filed excludes a small one.

*Decided.*
- C1. **The chin is not changed.** `r_ch` stays 10 for both (the engine's own; no chin radius
  is filed, B10, so nothing measured asks for 10 either). His means would ask 9.1 of the man
  and 7.2 (by the glabella) or 6.5 (by the subnasale) of the woman. The reasons to stay: the
  built readings are 0.1; 0.4 SD from his means; the frame is not settled; and it would be one
  filed mean (the Norms' depth) corrected by another through the one number that has none.
  `r_ch` is one of the face's unscaled lengths (the others: the corner's and the cheek's
  set-backs, the brow's set-back behind the sellion, the red heights, M1's protrusions, M2's
  `sulcus_depth` and M3's cleft); it is unscaled by oversight and not by choice: scaled by the
  menton-to-sellion length the woman's would be 9.22 and her chin would
  read −1.51 against the glabella's vertical (0.29 SD). Left until the head's form reads the
  chin's radius.
- C2. **P18 is resolved as a reading with a range, not as a default taken:** the chin's
  number becomes "the pogonion in front of the glabella's vertical" (−1.03; −0.73), filed
  against his printed row with its sample and **the range the rule gives it** (the lead's
  decision, 2026-12-10; "Ranges" above: his mean less and plus 3 SD, mean and SD each widened
  by half the last printed digit): −24.9 to 21.1; −24.4 to 17.4 in his frame as printed, and
  every body of the 4,476-body grid lies inside it by at least 15.44; 12.76. It takes the
  place of `forward` against the stomion, which the lips' part above moves. Beside it stands a
  **named comparison, "one SD either side of his mean"** (−9.5 to 5.7; −10.4 to 3.4 before the
  rounding's widening), never called the rule or the range: it is where about two thirds of
  his 48 lie, and a reading outside it is reported as such and refuses nothing. It is the row
  with a printed SD, and it sets two constructions against each other (the glabella by P1's
  rule from the Norms' nasion depth; the pogonion from the Norms' gnathion depth and the
  survey's menton height), so it can fail. What it costs, said: it is twice as sensitive to
  the unsettled frame as the difference against the subnasale; and even one SD either side
  is loose (the man's median would have to move 6.7 forward or 8.5 back to leave it, the
  woman's 4.1 or 9.7). **P18 stays a reported reading, not attached:** one of build item
  (d)'s comparisons, pinned and never a target. **Counted since (the last part before
  section 12): every body inside the rule's range; against one SD either side, unwidened, 16
  women outside as printed and one man as restated, and with the rule's widening 15 women as
  printed and none as restated.**
  **As built** (2026-12-10, reviewed in review 58): the reading is the chin's
  `forward_of_glabella`, the engine's own, with Celebi's printed mean and the rule's range beside
  it (`forward_of_glabella_filed`, `_least`, `_most`) and the count of his SDs the reading lies
  from his mean (`forward_of_glabella_sds`), from which the one-SD band is read (inside it when
  the count is at most 1 either way); B12's frame shift is said in this text and in the code's
  comment beside the reading, not carried as data. The reading's own range is labelled
  `Unresolved { item: "fabrica.11.g" }` in the type as built, which the nodes view shows as
  "unresolved" though this item is done. **Owed** (a build item of its own, a `vinculum`
  change): a `SourceRange` variant for a range that is reported and never attached, shown with
  its ends and skipped by `outside_sources` and by the plan's default refusal.
- C3. The woman's chin 2.8 in front of his women's mean (by the glabella), and both medians'
  angle 0.8 SD under his, are said and not mended.
- C4. **The lips' part above stands as written:** the pogonion does not move, so M1's and
  M2's depths are the ones printed there.
- C5. DISTANCE_FIELDS 7.16 (e)'s burial figures for the menton (4.00; 4.39) were computed
  before the anchor raised it: owed again with the head's form, not with this item.
- Not settled: A6 itself; the sulcus's point against `sublabiale`. **The frame, the lips'
  landmarks and the enlargement are answered by B12: the part below.**

**What research file B12 gives the chin and the lips** (2026-12-09; the research side's answer
to request 19, filed as `docs/research/library/B12-celebi-2013-frame-landmarks-vertical.md`;
read into this text by the lead by hand, **reviewed in review 22, nothing built**: review 22
on 2026-12-10, `C:/lv/lanes/rev-nerv4/22/report.md`, its fixes made by a finisher and checked
in its second round, `C:/lv/lanes/rev-nerv4/22/round2.md`). Millimetres and degrees, man;
woman, the median two as built.

*The frame, answered.* Celebi's horizontal is the line sella to nasion turned 7° nose-end
down about the nasion (his Figure 1, as Legan and Burstone's analysis; the original paper
was not obtained). Measured, sella to nasion stands 7.28 ± 3.10; 8.06 ± 3.46 above the
Frankfurt horizontal (Tone and others 2023, CC BY: 60 men and 60 women, 12 to 25 years,
an orthodontic school's records in Pune; measured means; the one sample found that is both
usable and a mean). So his horizontal is tilted nose-up against Frankfurt by 0.28; 1.06 on
average, and one person's by 3 or so either way. The lead's recollection in the chin's part
stands, with a size: **his frame is ours to a third of a degree for men and one degree for
women, on another population's angle.** A point `h` under the glabella stands `h` tan δ
farther forward in the Frankfurt frame than in his: 0.33; 1.18 at the subnasale, 0.63; 2.19
at the pogonion. His two rows, restated so (the engine's own conversion, two samples in one
figure), beside the built face:

| | his row, in the Frankfurt frame | built | apart, in his SDs |
|---|---|---|---|
| the subnasale in front of the glabella's vertical | 5.53; 6.98 | 5.19; 5.06 | 0.1; 0.5 |
| the soft pogonion in front of it | −1.27; −1.31 | −1.03; −0.73 | 0.0; 0.1 |
| the pogonion behind the subnasale | 6.80; 8.29 | 6.21; 5.79 | |

The woman's chin, 2.8 in front of his mean in his frame, is 0.6 in front in ours; what is
left of her difference sits at the subnasale, 1.9 behind his (0.5 SD). **C1 stands, and its
reason "the frame is not settled" is replaced by this table.** C2's range is filed as he
prints it, in his frame: the shift at the pogonion (0.6; 2.2) is said in this text and in
the code's comment beside the reading (`homo/facies.rs`, P18), not applied to it and not
carried as data, and it is this shift that decides whether the foremost women lie inside one SD
either side of his mean (the grid part below).

*The landmarks* (his figures; the words from Legan and Burstone as quoted by Al-Jasser 2003,
a secondary source of unclear licence, labelled so). Ls and Li are "a point indicating the
mucocutaneous border" of each lip: the vermilion's borders, which is what `upper_mid` and
`lower_mid` are. **M0's assumption holds for the two lips.** The sulcus's point is "the
point of greatest concavity in the midline between the lower lip and chin", its depth taken
to the line from Li to Pg′, printed with a minus sign that the research side reads as the
paper's convention (B12 2.1: its reading, not a statement in the paper; the magnitude is the
depth, as M2 took it); `sublabiale` is placed at a filed height, not at the
deepest point of a form that does not exist yet: still assumed. Pg′ is "the most anterior
point on soft tissue chin", which the built pogonion is by construction.

*Enlargement.* The paper states a magnification of 1.09 and does not say its lengths were
corrected for it. If they were not, the distances M1 and M2 use are 3.58; 2.57 (upper lip),
2.20; 1.93 (lower) and 4.95; 5.41 (the sulcus): up to 0.5 less, not the 0.3 M0 says. **The
numbers are filed as printed, with this said beside them**; the angles and ratios are not
touched by it.

*His heights, and the men's angle.* The paper prints no height in millimetres; it prints two
ratios, and the built face can be read on both (the engine's own readings; its one stomion
for his two, the gap of 1.1 left out):

| | Celebi, men; women | built | apart, in his SDs |
|---|---|---|---|
| the glabella to the subnasale over the subnasale to the menton | 1.1 ± 0.1; 1.0 ± 0.1 | 0.97; 0.99 | 1.3; 0.1 |
| the subnasale to the stomion over the stomion to the menton | 0.47 ± 0.1; 0.49 ± 0.05 | 0.44; 0.43 | 0.3; 1.1 |

The built man's lower face (70.31 from the subnasale to the menton; the woman's 64.55) is 8.4
longer than his men's ratio would make it under the built upper face (61.9; the woman's 0.9).
It comes from the survey's menton-to-sellion length and the filed nose length, both measured
on other people than his; a comparison sample of adults (Kathole and others 2026, CC BY 4.0,
Central India) has about 63 for both sexes. With a lower face that short the men's angle on
his two distances would be 12.2, not 11.1: **about half of the 2.5° is the men's proportions,
and the rest stays unexplained** (his pooled table agrees with the men's 13.6, so it is not
a slip of one cell; the research side's figure of "1.6 between the pogonion and the menton"
set the built pogonion's height against a menton's, and the built pogonion stands 10 above
its menton). The woman's lip-to-chin ratio reads 1.1 SD under his: said, not mended, and to
be read again when the lips are built.

*What changes.* Nothing built; in the two parts above: the frame is answered (this part),
M0 holds for the lips, the enlargement's bound is 0.5, and C2's range is filed in his frame
with the shift said. Request 19 is answered save Legan and Burstone's own text and Celebi's
heights, which the paper does not print.

**The chin's reading and the lips' placement over the grid** (2026-12-09; counted by the lead
by hand with a throwaway test over `review_grid()` on `nervus::caput::asked_points`, not kept;
recounted in review 22 on 2026-12-10 by a test of the reviewer's own, kept at
`C:/lv/lanes/rev-nerv4/22/zz_rev22_throwaway.rs` (report `C:/lv/lanes/rev-nerv4/22/report.md`;
its fixes made by a finisher and checked in its second round,
`C:/lv/lanes/rev-nerv4/22/round2.md`): the coder's own grid test pins them from the built code;
logs `C:/lv/lanes/grid-lips-chin.txt` and `grid-lips-chin-restated.txt`; millimetres, man;
woman).
All 4,476 bodies emit (2,232 men, 941 of them held; 2,244 women, 896 held). Every extreme
below is the head trait at +3 or −3 on the shortest lightest or the tallest heaviest body.

- *C2's reading, the pogonion in front of the glabella's vertical:* −8.94 to 5.66; −8.06 to
  4.65. Counted against three named ranges:
  (i) *One SD either side of his mean, not widened.* As printed (−9.5 to 5.7; −10.4 to 3.4):
  every man is inside, the foremost by 0.042; **16 of the 2,244 women are outside at the front
  end, 6 of them held.** Restated in our frame by B12 (−8.87 to 6.33; −8.21 to 5.59): every
  woman is inside, the rearmost by 0.151; **one man is outside at the back end, at −8.944**
  (not held).
  (ii) *One SD either side with the rule's widening* (his mean less and plus (SD + 0.1)): **15
  women outside the printed form** (6 held); none of either sex outside the restated form, the
  man inside by 0.026.
  (iii) *The rule's range* (C2): every body inside, by at least 15.44; 12.76.
  **The lead's decision, 2026-12-10: P18 is a reported reading with the rule's range beside it
  and the count of his SDs it lies from his mean (`forward_of_glabella_sds`), from which the
  one-SD band is read (inside it when the count is at most 1 either way), not attached** (as H3
  is reported and L6 was not attached; as built, review 58). The one-SD band holds or fails
  bodies by less than the frame's own uncertainty, so no count against it refuses anything.
- *The subnasale in front of the glabella's vertical:* 3.32 to 6.91; 3.37 to 6.71: inside his
  mean less and plus one SD for every body, in his frame and restated.
- *The convexity angle:* 3.94 to 16.35; 5.09 to 16.90 (his 9.4 to 17.8; 9.6 to 19.8): the low
  end lies outside; not counted.
- *M1 over the grid:* the upper lip's middle 0.79 to 4.00; −0.04 to 2.70 in front of the
  subnasale (on the tallest heaviest woman with the head at −3 it stands 0.04 behind it); the
  lower lip's 4.22 behind to 2.63 in front; 4.28 behind to 1.85 in front.
- *M2 over the grid:* the sublabiale 6.18 to 8.61; 6.68 to 8.75 behind the placed lower lip,
  always; against the pogonion's depth 3.97 behind to 1.52 in front; 4.39 behind to 0.43 in
  front; the sublabiale stands in front of the pogonion's depth on 120 men and 5 women
  (review 22's count). Where the chin recedes the sulcus point is in front of the pogonion's
  depth and still behind the line to it: **no relation "the sublabiale behind the pogonion"
  may be written.**
- *M3 over the grid:* the stomion moves from where it is built by 3.42 back to 3.43 forward;
  3.48 back to 2.65 forward, the mouth's corners with it.
- *Built today, for the comparison:* the upper lip's middle 2.10 behind to 1.17 in front of
  the line; 1.90 behind to 0.88 in front (his 3.9; 2.8 in front); the lower 2.23 behind to
  4.58 in front; 1.75 behind to 4.33 in front (his 2.4; 2.1).

The test's geometry is M1 to M3's as written (the perpendicular distance from the line, the
point at its own height); on the median two it gives the depths M1 and M2 print, checked by
hand to 0.02.

**The brow's own rule** (2026-12-10; round 1 written by a lane builder; **reviewed twice**
(`C:/lv/lanes/rev-brow/1/REPORT.md`, "fix first", nine findings; `C:/lv/lanes/rev-brow/1/round2.md`,
round 2 "fix first", four fixes); rewritten after round 1 on the lead's decision of 2026-12-10,
and round 2's four fixes made on the lead's decisions of 2026-12-10 and checked by the lead from
the diff; **R4's counts at the range's high ends, the thirteen limit bodies and Gao's distances
are the writer's and were not recounted in review**; branch `m6-supercilium`; written as text
first, then built as BR7 says (its status there); it answers K7 and L6). Millimetres, man; woman; heights above `T`, depths in front of it, `x` from
the middle, on the anchor as built. Every count below comes from one throwaway test over the
median two, the forty, the corpus's thirteen limit bodies and review 4's grid (all 4,476 emit),
read off today's emitted nodes; the rule's values are that test's arithmetic on those nodes, not
a build. Source and output: `C:/lv/lanes/brow/2/` (`brow2b_probe.rs`, `probe_out2.txt`).

*What is built.* The three points of `head.brow_l` stand at one height, the pupil's `y` plus
`height` (25, the engine's own), and one depth, the sellion's (`behind_sellion` 12 less `ridge`
12, both the engine's own); `inner` and `outer` lie half the brow's `length` (1.6 `opening`) to
either side of the pupil's `x`. The plan names `head.face.glabella` as the feature's parent, but
no number reads it. On the median two: the peak at 41.11; 41.06 (pupil 16.11; 16.06), 0.50
under the glabella; 0.31 over it; the ends at `x` 9.16 and 54.86; 8.69 and 53.01, all three at
depth 99.23; 93.96. So the outer end stands 24.01; 22.84 **in front of** the eye's outer corner,
which is 24.01; 22.84 behind the sellion: the brow's tail is at the nose root's depth, 32.99;
29.56 in front of the lateral orbital rims' line (BR3 5).

*BR1. The facts.* Everything filed that places a brow, an orbit's margin or the skin over it:

| Source (file) | What it gives | Sample | Licence |
|---|---|---|---|
| A7's own gloss of ANSUR II's landmarks (A7 line 23, in a list headed "Other bony landmarks the report defines (no height given here)") | "glabella (brow ridge midpoint)", "orbitale (lower rim of the eye socket)": **A7's paraphrase, not ANSUR II's wording** (ANSUR II's own definition of the glabella is not filed); definitions in words of **bony** points, no height, no place against any other point (the node is Kennedy's **skin** glabella) | a definition | public domain |
| Scarlat and others 2026, Table 4 (B11 14a) | the bony orbit's height (OBH), right **33.2 ± 2.16; 32.8 ± 2.08** (left 33.7 ± 2.28; 33.2 ± 2.07), "the distance between the superior and inferior orbital border along an imaginary line perpendicular to the long axis of the orbit and bisecting it": between the **supraorbital and infraorbital margins** of the aperture; breadth (dacryon to ectoconchion) 41.8 ± 2.12; 39.9 ± 1.81; between the dacryons 20.9; 19.7, between the ectoconchions 97.6; 94.1 | Romanian adults, head CT; 78 men (42.65 ± 14.67 years), 85 women (45.02 ± 16.24); measured means ± SD; bone, not skin | CC BY 4.0 |
| ANSUR II's glossary (B11 16) | the Frankfurt plane passes through the right tragion and the lowest point of the right orbitale: **the orbitale is at the tragion's height**, so at `y` = 0 under A6 (OR2 5) | a definition | public domain |
| ANSUR II, computed (B11 16, 14b) | the ectocanthus 17.4 ± 8.1; 17.5 ± 7.8 above the orbitale's level (the means dependable, the SDs inflated) | US Army, 4,082 men, 1,986 women | public domain |
| Young 1993, Table 23 (B11 15, 12) | the sellion **32.99 ± 3.44; 29.56 ± 3.80 in front of the lateral orbital plane line**, the line through "the antero-lateral aspects of the lateral orbital rims, just lateral of the right and left ECTOCANTHION landmarks", at the ectocanthus's level; "a perpendicular projection distance", read by B11 as a depth | US civilians, 17 to 69, mostly white; this row 38 men, 58 women; measured means ± SD | public domain |
| Young 1993, p. 7 (B11 15) | the sellion's definition: "immediately inferior to the supraorbital ridge level" (no number) | a definition | public domain |
| Hona and Stephan 2023 (A7) | the skin over the mid-supraorbital 7.0 (s 2.0), over the glabella 5.5 (s 1.0), over the mid-infraorbital 6.5 (s 3.0), each over the bone, not a place | pooled across studies, sexes, ancestries; n 8,966; 15,937; 8,966 | CC BY 4.0 |
| Kennedy 1986 (B11 13) | the glabella 16.2 and 14.8 above the sellion (the anchor's, L2); nothing of a brow | USAF men | public domain |
| Wu 2015 (B10 1.3) | the corneal apex 15.8; 15.7 in front of the lateral orbital rim (Hertel, left eye); the rims 111.0 apart, sexes pooled | Han Chinese adults | CC BY 4.0 |
| Kim and others 2019 (B11 12, 14b) | the lateral canthus 17.2 above the inferior orbital margin and 8.1 below the zygomaticofrontal suture; 7.8 across from the lateral margin | Korean cadavers, 77 sides; abstract only | © Wiley: **compared only** |
| Gao 2025 (B10 1.5) | the eyebrow's (the hair's) lower margin 9.48 ± 2.22; 10.93 ± 2.32 above the upper lid over the pupil; its medial end 17.36; 17.52 from the endocanthion, its lateral end 15.92; 18.53 from the exocanthion (3D distances); its length 69.54; 61.37 along the curve | white Europeans, 18 to 30 | CC BY-NC-ND: **compared only** |

**Not filed** (B10 1.5 and B11 13 say so in their own words): the superciliary arch's (the brow
ridge's) height, or the supraorbital margin's, against the pupil, the sellion, the glabella or
any eye landmark, in a source usable commercially; the brow ridge's depth; the brow's peak's
place along the arch; where along the rim the orbit's highest and lowest points lie, how its long
axis tilts, and how far the upper margin stands in front of the lower.

*BR2. What the `brow` node is* (the lead's decision of 2026-12-10). The node stays what section 5
says: a swell over the eye, **the brow ridge** (section 7 calls the part so), its `peak` the
swell's forward extreme over the pupil, its parent `head.face.glabella`. It is not the eyebrow
(the hair: Gao's points are its lower margin) and not the orbit's upper margin (the bone's edge
below the ridge, BR3's point). Its height is taken **from the glabella**: A7's own gloss (A7 line
23; ANSUR II's wording is not filed) calls the glabella the brow ridge's midpoint, which places
it across, midway between the ridges; **taking the ridge's peak over the pupil at that height is
the engine's inference**, and the peak is placed at the glabella's height less a number `drop`
(default 0). The gloss is of a bony point; the node it is hung from is Kennedy's skin glabella.
**This tie is a gloss in words read as a height, not a measurement:** nothing filed says whether the arch rises, keeps level or falls from the middle to
a point 32.01; 30.85 off it, and `drop` 0 is the engine's own reading of the gloss. It replaces
`height`, "25 above the pupil", which had no source and, as a fixed length on a face whose pupil
is a share of the head's height (L1), drifted against the glabella as heads grew: L6's failures
(BR5) are exactly that drift.

*BR3. The orbit's upper margin* (round 1's orbit work, kept as a point of its own beneath the
brow). What the facts compose to (the engine's own composition; each step's assumption said):
1. **The margin above the pupil stands OBH above `T`.** The orbitale is at `y` = 0 (ANSUR II's
   Frankfurt definition under A6); Scarlat's line runs from the infraorbital margin to the
   supraorbital; so the supraorbital margin over the pupil is taken at **33.2; 32.8** above `T`,
   by sex, from the right orbit (the survey's frame is the right side's: its tragion, orbitale
   and ectocanthus; the left is 0.5; 0.4 taller).
2. **The point is the skin over that margin, at the margin's height.** The 7.0 of skin lies
   mostly forward of the bone; how much of it is upward is not filed (0 to perhaps 3): the
   engine's own, said.
3. **The evidence, stated as it is.** The margin's height rests on **one sample** (Scarlat:
   bone, CT, 78 men and 85 women), placed by **the Frankfurt definition** (a definition, not a
   measurement of where the orbitale lies). The eye's share of the orbit, its outer corner
   17.37; 17.54 above `T` (L1: ANSUR II's own corner height, the corpus's median, the same
   within 0.04) over 33.2; 32.8, is **0.523; 0.535**: a ratio of two inputs (ANSUR II's 17.4;
   17.5 over Scarlat's gives the same quotient, 0.524; 0.534, computed twice), **not a check**.
   The one figure from elsewhere is Kim's (closed licence, compared only): the canthus 17.2
   above the inferior margin, beside ANSUR II's 17.4 above the Frankfurt plane. It supports
   only that **the orbitale is at the tragion's height**, not the margin's height. Gao and Kim
   are never a number's source.
4. **What the height may be off by** (none filed; each worked out):
   - *The recline of the line.* OBH is a distance in space between two margins at different
     depths, and in profile the upper margin stands forward of the lower (how far is not filed).
     The vertical is √(OBH² − dz²): **0.38; 0.38** less at dz 5, **0.98; 0.99** at 8, **1.54;
     1.56** at 10. The brow's depth (99.23) against Robbins's levelled infraorbitale (89.20, mid
     male dummy, a comparison) is about 10 apart. **For this term the rule's height is an upper
     bound.**
   - *The line's tilt in the frontal plane.* The line is perpendicular to the orbit's long axis,
     which tilts (not filed); the vertical is OBH cos θ: 0.10; 0.10 less at 4.4°, 0.50; 0.50 at
     10°, 1.13; 1.12 at 15°. "Under a tenth" (round 1) holds only to 4.4°. An upper bound too.
   - *The line's lower end against the orbitale.* The orbitale is the infraorbital margin's
     lowest point; the line bisects the orbit and may meet the margin above it, which would put
     the upper margin higher than the rule by that amount (not filed; for this term the rule's
     height is a lower bound).
   - *The frame's pitch* (A6). A pitch of the head bone against the Frankfurt plane moves the
     orbitale against the tragion by its depth times the angle's sine: **1.52; 1.45 a degree**
     at the pupil's depth (87.23; 82.84 in front of `T`; the orbitale's own depth is not filed).
5. **The lateral rim's depth.** Young 1993's line through the lateral rims lies 32.99; 29.56
   behind the sellion, by sex, measured. Read as B11 reads it, a depth. Were it a distance in the
   profile from the sellion to the line (the sellion stands 8.15; 7.80 above the line's level,
   L2), the depth would be √(32.99² − 8.15²) = 31.97; 28.51: 1.02; 1.05 less. Compared: Wu's
   rim (the cornea, our pupil node, less 15.8; 15.7) would lie 5.19; 2.74 in front of Young's on
   the medians (another people, sexes pooled), and Wu's rims 55.5 off the middle against our
   outer end at 54.86; 53.01.
6. **Not scaled** (the lead's answer to round 1's Q2): no head dimension of Scarlat's sample is
   filed, so section 3's rule has nothing to scale by, as the eyeball's radius and the red
   heights are not scaled; scaling would make one sample's mean a share of another sample's
   median, which review 19 refused in K3. Not scaling is what spreads the eye's share of its
   orbit over the grid (0.477 to 0.573; 0.482 to 0.600) and the glabella over the margin (BR5).
   **The scaled variant, beside it** (OBH times the body's glabella-over-outer-corner height
   over the sex's median's, both shares of `V` under L1 and L2): the glabella 7.68 to 9.22; 7.17
   to 8.93 over the margin on the grid, R1's least margin 10.51; 9.86 (not scaled, BR5: 4.76 to
   12.39; 3.93 to 12.95, and 10.24; 9.22).

*BR4. The rule.*
- **`peak`**: `x` the pupil's, as built; height **the glabella's less `drop`** (default 0);
  depth as built, the sellion's less `behind_sellion` plus `ridge`.
- **`inner`**: `x` as built (the pupil's less half the `length`); height the peak's less
  `end_drop` (0), depth the peak's less `end_back` (0): both the engine's own, kept. It lies at
  `x` 9.16; 8.69, 1.29; 1.16 medial of Scarlat's dacryon, at the glabella's height and 1.96;
  1.86 behind it: nothing usable places the brow's head (medially the margin falls and the arch
  rises toward the glabella; neither is filed): **the least supported point of the four**.
- **`outer`**: `x` as built; height the peak's less `end_drop` (0, the engine's own, kept);
  depth **`rim_back` behind the sellion's depth**, Young 1993's lateral orbital plane line by
  sex, not scaled (no head dimension of the row is filed). Assumed, the engine's own: the
  brow's tail lies over the lateral rim, and the rim's front at the tail's height is at its
  depth at the corner's height. `rim_back` replaces `end_back` on this point.
- **`orbit`** (new; proposed name `head.brow_l.orbit`, a point of the brow, `Kind::Place`,
  direction forward): the skin over the orbit's upper margin above the pupil. `x` the pupil's;
  height **`orbit_height` above `T`** (BR3 1); depth the peak's (the engine's own: the skin
  over the margin is the brow's skin there; a recipe that changes `ridge` moves it with the
  peak). **Why the brow and not the eye:** the margin is the frontal bone's edge under the
  ridge, and the one new relation it carries with the brow (R4) is the brow's; a point
  appended after `outer` leaves every emitted node up to the brow's (index 375) where it is,
  where a point of the eye would move the nose's, the mouth's, the ears', the jaw's and the
  brow's indices and touch the eye's feature, which the anchor's pins and the gauge read. The
  ear already has a point `rim`, so `orbit`, not `rim`, keeps the nodes view's short labels
  apart.
- **The twin**: `brow_r` is `brow_l` mirrored in `x`, every number shared, as built (the new
  point included).

*BR5. The relations, the ranges, and the counts.*

**The numbers** (section 11's "Ranges", rule (1): each printed value widened by half its last
printed digit, the mean's and the SD's each by its own; the generator's range is what
`Face::check` accepts, styles included):

| number | default | source | human range (rule (1)) | generator range | kind |
|---|---|---|---|---|---|
| `drop` (replaces `height`, F12) | 0; 0 | the engine's own (A7's gloss read as a height, BR2) | none: not sourced | **−0.005 to 0.005 m**, both ends the engine's own | the engine's own |
| `orbit_height` (new; on `inner`, the feature's first point, as every feature's numbers are; it places `orbit`) | 0.0332; 0.0328 m | `B11-eye-height-sellion-orbit-toes-fingers.section14`, Scarlat's sample by sex | 33.2 ± (6.48 + 0.015) widened by 0.05: **[26.655, 39.745]**; 32.8 ± (6.24 + 0.015) widened by 0.05: **[26.495, 39.105]**, printed whole, not cut; its top is bounded on each body by R4 (below) | **0.026 to 0.040 m** | measured, one Romanian sample (another people may lie outside it) |
| `rim_back` (new; on `inner`, the feature's first point, as every feature's numbers are; it places `outer`) | 0.03299; 0.02956 m | `B11-eye-height-sellion-orbit-toes-fingers.section15`, Young 1993's sample (this row's n) | 32.99 ± (10.32 + 0.015) widened by 0.005: **[22.65, 43.33]**; 29.56 ± (11.40 + 0.015) widened by 0.005: **[18.14, 40.98]**, uncut (R3 is reported) | **0.018 to 0.044 m** | measured, one US sample |

- *`drop`'s range.* **Both ends are the engine's own**, and `drop` has no human range: nothing
  filed bounds it. The lower end lets a style raise the peak up to 5 over the glabella, and no
  relation below is broken by a lower `drop` (each only grows); the upper end lets a style lower
  it up to 5 under the glabella. **L6 is retired as a relation:** with the peak hung from the
  glabella, the peak less (the glabella less 1) is exactly 1 − `drop`, an identity, and nothing
  filed sources a bound on it; an end of `drop`'s range set to hold it would carry an unsourced
  relation into what styles may do. What keeps the ridge above the eye's orbit is **R4**, which is
  sourced (below): at `drop`'s top it refuses, by name, the faces whose peak falls to the margin.
- *`orbit_height`'s generator range* is the two sexes' human ranges joined and rounded out to
  the millimetre, so that it fits the number's meaning: at its low end, 26, the margin stands
  above the upper lid on every body (R1's least 3.04; 2.42 on the grid), where the old `height`'s
  low end lay below the lid on every body; at its high end, 40, R4 refuses it on the bodies whose
  peak is lower (counted below).
- *`rim_back`'s generator range* likewise (18 to 44). At 18 the tail stands in front of the
  eye's outer corner on every body (R3's reading negative on all 4,476): reported, not refused.
- Both defaults are their sample's means, so the person's defaults lie inside on every body:
  **both human ranges are attached** (the person's default outside refuses the plan by name;
  any other face's value outside is reported).
- `end_drop` (P14) on both ends, `end_back` on `inner`, `ridge` (F11), `behind_sellion` and
  `length` (F13) keep their values and their "the engine's own".

**The relations**, each with why it is held or reported:
- **R1, the orbit's margin above the eye's upper lid** (`eye_l.upper` below `brow_l.orbit` on
  the up axis): **attached.** An eye opens inside its orbit; it is the margin's meaning. At
  `orbit_height`'s human low end it holds on every body (least 3.69; 2.92 on the grid), so the
  range needs no cut there.
- **R4, the brow's peak above the orbit's margin** (`brow_l.orbit` below `brow_l.peak`):
  **attached.** It is what BR2 and BR3 mean by "the ridge over the margin", and the filed means
  alone put the glabella about 8.6 above the margin on men (ANSUR II's 17.4 + Kennedy's 8.2 +
  16.2 = 41.8 against Scarlat's 33.2). At the defaults it holds on every body. At
  `orbit_height`'s human upper end it does not: at `drop` 0 the peak stands below the range's
  top on 78 of the 2,232 men and 165 of the 2,244 women of the grid (**the writer's count, not
  recounted in review**), on 1 of the forty (body 0, a woman of 1.414 m, peak 38.83), on 1 of
  the limit bodies (the shortest, lightest woman), and on none of the median two (their peaks
  at 41.62; 40.75 are above the rule's ends). **The range is printed whole and not cut.** R4,
  attached, bounds its top on each body: a value at or above that body's peak is refused by R4
  by name (`head.brow_l.orbit` against `head.brow_l.peak`), as a recipe that puts the margin
  above the ridge has made a different part. A cut range would add nothing R4 does not already
  refuse, and it would make a measured human range depend on `drop`, the engine's own number.
- **R2, the peak above the sellion** (Young 1993's definition): **held by construction, not an
  order.** The peak less the sellion is (16.2/114.5) `V` less `drop` (L2), at least 14.69;
  13.89 on the grid at `drop` 0 and 9.69; 8.89 at its generator top (5 mm): no face `Face::check`
  accepts can break it, so an order would hold nothing (no seeded fault could fail its test). A
  test pins the reading, as F3's guard is pinned (L7).
- **L6, the peak no lower than the glabella less 1**: **retired as a relation**, as above: its
  reading is exactly 1 − `drop` (1.000 on every body at the default), an identity, and nothing
  filed sources a bound on it, so it is neither attached nor held by `drop`'s range. Its reading
  is still pinned (t4), as a check of the construction.
- **R3, the brow's outer end behind the eye's outer corner** (forward axis): **reported, not
  held.** It sets one sample's measured spread (Young 1993's rim line) against a corner placed
  from another source's design value scaled (P5): at `rim_back`'s human low end it fails on
  2,087 of the 2,232 men and all 2,244 women, so a cut would replace the low third of a measured
  range by a construction; that is a disagreement between two sources, not anatomy, and it is
  reported with its counts.
- **The order of the plan's relations.** The face's existing order on the up axis stays first
  (index 0); the brow's is index 1, its names `head.eye_l.upper`, `head.brow_l.orbit`,
  `head.brow_l.peak` in that order, checked pair by pair: a face failing both R1 and R4 is
  refused by R1, and a face failing index 0 is refused there first.

**The counts** (every body at the defaults; the least margin with its body; the forty's bodies
by index, the grid's by stature, mass and head trait):

| relation or reading | median two | forty: fails; least | limits (13): fails; least | grid: fails; least |
|---|---|---|---|---|
| R1 the margin over the upper lid | 11.89; 11.37 | 0; 11.37 (29), 10.77 (28) | 0; 11.00, 10.07 (tallest, heaviest) | 0; 10.24 (1.993 m, 172.2 kg, head +3), 9.22 (1.829 m, 136.1 kg, head +3) |
| R4 the peak over the margin (= the glabella over the margin at `drop` 0) | 8.42; 7.95 | 0; 6.66 (1), 6.03 (0) | 0; 6.59, 5.90 (shortest, lightest) | 0; 4.76 (1.492 m, 34.2 kg, head −3), 3.93 (1.409 m, 32.6 kg, head −3); most 12.39; 12.95 |
| R2 the peak over the sellion (by construction) | 16.10; 15.41 | 0; 15.42 (1), 14.69 (0) | 0; 15.39, 14.64 | 0; 14.69, 13.89 (smallest heads) |
| L6's reading, the peak less (the glabella less 1): 1 − `drop`, an identity, no relation | 1.000 | 1.000 on all | 1.000 on all | 1.000 on all |
| R3 the outer end behind the outer corner (reported) | 8.98; 6.72 | 0; 7.99 (35), 5.79 (34) | 0; 6.86, 4.82 (tallest, heaviest) | 0; 5.11, 3.18 (largest heads) |
| the outer corner's share of OBH (reported) | 0.523; 0.535 | 0.501 to 0.539; 0.509 to 0.553 | 0.500 to 0.550; 0.508 to 0.574 | 0.477 to 0.573; 0.482 to 0.600 |

At the ends of the ranges (grid; the forty's in brackets):

| case | men: fails; least | women: fails; least |
|---|---|---|
| R1 at `orbit_height`'s human low end (26.655; 26.495) | 0; 3.69 (0; 4.82) | 0; 2.92 (0; 4.47) |
| R1 at its generator low end (26) | 0; 3.04 (0; 4.17) | 0; 2.42 (0; 3.97) |
| R4 at its human high end (39.745; 39.105), `drop` 0 (refused by R4, not cut) | 78; −1.78 (0; 0.11) | 165; −2.38 (1; −0.27) |
| R4 at its human high end, `drop` 0.005 (its top) | 2,223; −6.78 (20; −4.89), counted by the coder, 2026-12-10 | 2,225; −7.38 (20; −5.27), counted by the coder, 2026-12-10 |
| R4 at its generator high end (40), `drop` 0 | 149; −2.04 (1; −0.14) | 584; −3.27 (5; −1.17) |
| R4 at its generator high end, `drop` 0.005 | 2,226; −7.04 (20; −5.14), counted by the coder, 2026-12-10 | 2,240; −8.27 (20; −6.17), counted by the coder, 2026-12-10 |
| R4 at the default margin, `drop` 0.005 | 3; −0.24 (0; 1.66), counted by the coder, 2026-12-10 | 14; −1.07 (0; 1.03), counted by the coder, 2026-12-10 |
| R3 at `rim_back`'s human low end (22.65; 18.14) | 2,087; −5.23 (19; −2.35) | 2,244; −8.24 (20; −5.63) |
| R3 at its human high end (43.33; 40.98) | 0; 15.45 (0; 18.33) | 0; 14.60 (0; 17.21) |
| R3 at its generator low end (18) | 2,232; −9.88 (20; −7.00) | 2,244; −8.38 (20; −5.77) |
| R3 at its generator high end (44) | 0; 16.12 (0; 19.00) | 0; 17.62 (0; 20.23) |

The rows at `drop` 0.005 replace rows the writer counted at `drop` 0.001, the old top: R4's
reading falls by exactly the change in `drop`, so each least is that row's less 4 (the forty's
too); the counts of failing bodies cannot be had by arithmetic, and were counted by the coder of
BR7 on 2026-12-10 over the emitted nodes (the grid test `the_brows_r4_at_the_ends_over_review_4s_grid`,
the forty's in `the_brows_readings_over_the_forty`), with every least as printed (the women's
least at the generator's high end, −3.2742 at `drop` 0 and −8.2742 at 0.005 by review
rev-brow/2's probe, was first printed −3.28 and −8.28, the writer's −3.275 rounded twice). At the new top R4
refuses some default faces of the grid by name (3 men and 14 women, the smallest heads); it holds
on the forty.

**L6 and K7, counted.** Today L6 fails on **4 of the 40** (the worst by 0.24, body 29) and on
**676 of the 4,476** (530 men, worst by 1.82, 1.993 m, 172.2 kg, head +3; 146 women, worst by
1.53, 1.829 m, 136.1 kg, head +3): it fails where the head is tall, because the glabella rises
with the head's height and the fixed 25 does not. Under the rule it reads 1 − `drop`, 1.000 on
every body at the default: an identity, retired as a relation (BR5).

*BR6. The numbers on the median two* (built, then the rule; `x`, `y`, `f`):

| | built | the rule | moved |
|---|---|---|---|
| `peak` | 32.01, 41.11, 99.23; 30.85, 41.06, 93.96 | 32.01, **41.62**, 99.23; 30.85, **40.75**, 93.96 | up 0.50; down 0.31 |
| `inner` | 9.16, 41.11, 99.23; 8.69, 41.06, 93.96 | 9.16, 41.62, 99.23; 8.69, 40.75, 93.96 | up 0.50; down 0.31 |
| `outer` | 54.86, 41.11, 99.23; 53.01, 41.06, 93.96 | 54.86, 41.62, **66.24**; 53.01, 40.75, **64.40** | up 0.50; down 0.31, back 32.99; 29.56 |
| `orbit` (new) | none | 32.01, **33.20**, 99.23; 30.85, **32.80**, 93.96 | new |
| the peak over the pupil | 25; 25 | 25.50; 24.69 | |
| the peak over the sellion | 15.60; 15.73 | 16.10; 15.41 | |
| the margin over the pupil | | 17.09; 16.74 | |

What moves from today's build, over all bodies: the peak and both ends move up by the glabella
less (the pupil plus 25): −0.52 to +1.24; −1.41 to +0.48 over the forty, −1.63 to +2.82; −2.61
to +2.53 over the grid (up on tall heads, down on small ones); the outer ends move back by
`rim_back` (32.99; 29.56, on every body); `x` and the depths of `peak` and `inner` do not move;
the two `orbit` points are new. No other node moves.

Compared, never a source: Gao's (non-commercial) hair's lower margin 9.48; 10.93 over the upper
lid, against our ridge's peak at 20.31; 19.32 (built 19.81; 19.64), and the margin at 11.89;
11.37: his points are the hair's, ours the ridge's and the margin's skin, so only order is read
(the hair's lower margin near the margin, the ridge above it). His lateral end 15.92; 18.53 from
the exocanthion, against our outer end 27.26; 25.58 from the outer corner (built 34.85; 33.85);
his medial end 17.36; 17.52 from the endocanthion, against our inner end 36.97; 35.73 (built
36.61; 35.96). Kim's (closed) suture 8.1 over the canthus puts **the suture's height** at 25.47;
25.64, and our outer end stands 16.15; 15.12 above it: with Gao's lateral end, a sign that
`end_drop` at the tail is too small (Q3). The brow's chord (9.16 to 54.86) spans Scarlat's orbit
(the dacryon at 10.45, the ectoconchion at 48.8; 9.85 and 47.05) with 6.06; 5.96 beyond it
laterally; NIOSH's least frontal breadth halved, 52.75; 51.45, lies 2.11; 1.56 inside the outer
end (the frontotemporale is on the temporal line above the tail: a comparison, not a bound).

*Found on the way, for the eye's own item:* the eye's inner corner is built at the outer
corner's depth, 24.01; 22.84 behind the sellion, against Young 1993's Table 22 line just medial
of the inner corners at 12.87; 11.42 behind it (at least 11 apart under either reading).

*BR7. The build item (one coder).* It depends on nothing unmerged. **Status:** built
(`fe92524d`), reviewed (`C:/lv/lanes/rev-brow/2/REPORT.md`: merge after fixes), fixed; the fix
round not re-reviewed.
- **Files.** `crates/specula-model/src/homo/facies.rs`:
  - `Face`: `brow_height` becomes `brow_drop` (default 0; generator range −0.005 to 0.005, both ends the
    engine's own, no human range; `Source::Engine`); new `brow_orbit_height` (default 0.0332; 0.0328 by sex; generator 0.026
    to 0.040; `Source::Filed` with B11's `section14` id and Scarlat's sample) and
    `brow_rim_back` (default 0.03299; 0.02956; generator 0.018 to 0.044; B11's `section15` id
    and Young 1993's sample, this row's n). Both are carried on `inner`, the feature's first
    point, as every feature's numbers are; `orbit_height` places `orbit` and `rim_back` places
    `outer` (the lead's decision on review rev-brow/2's finding 4). The table's brow rows in the order `ridge`, `drop`,
    `length`, `orbit_height`, `rim_back`. Scarlat's and Young 1993's rows are filed constants
    with their samples (a new sample each; Young 1993 is not `young_sample`'s design values),
    typed against B11 as they are entered.
  - `plan_with`: the peak `[x_p, y_g − brow_drop, f_s − BROW_BEHIND_SELLION + brow_ridge]`;
    `inner` and `outer` at the peak's height, `inner` at its depth, `outer` at `f_s −
    brow_rim_back`; a fourth point `orbit` after `outer`, `Kind::Place`, forward, at `[x_p,
    brow_orbit_height, the peak's depth]`, carrying `behind_sellion` as the peak does; the
    outer point's own numbers lose `end_back` and `behind_sellion` (it carries `end_drop`
    only). A second `Order` on the up axis after the face's: `head.eye_l.upper`,
    `head.brow_l.orbit`, `head.brow_l.peak`.
  - The two human ranges, attached, exactly as BR5. `human()` takes one half for the mean and
    the SD; Scarlat prints them to different digits (0.1 and 0.01), so his range needs the two
    halves apart (0.05 on the mean, 0.005 on the SD): a form that takes both. `orbit_height`'s
    range is the rule's whole, not cut on any body; the code's comment says that R4 bounds its
    top on each body, by name.
  - The module's doc: the brow's height from the glabella (A7's gloss, a definition in words),
    the orbit's margin from `T` (Scarlat; ANSUR II's Frankfurt definition under A6), the outer
    end's depth from Young 1993.
  - `crates/specula-model/src/homo/facies/tests.rs`, `crates/specula-model/src/nervus/caput/tests.rs`,
    `crates/specula-model/src/homo/manus/tests.rs`, `crates/specula-model/src/homo/pes/tests.rs`,
    `crates/specula-model/tests/homo_bodies.rs`.
- **Tests, each with a seeded fault that fails it:**
  - (t1) *The brows stand on the glabella and the orbit* (replaces
    `the_brows_stay_where_they_were_before_item_c`): on the median two and the forty, both
    sides, the peak at the pupil's `x`, the glabella's height less `drop` and the sellion's
    depth less 12 plus `ridge`; the ends at its height, `x` ± half the length, `inner` at its
    depth, `outer` at the sellion's depth less `rim_back`; `orbit` at the pupil's `x`, 33.2;
    32.8 typed, the peak's depth; to 1e-6 m. Seeds: the peak hung from the pupil again (`y_p +
    0.025`); the woman given 33.2; `rim_back` left unused (the outer end at the peak's depth);
    the sexes' `rim_back` swapped; the right brow's `orbit` not mirrored.
  - (t2) *The ranges* (in `ranges_hold` and a test of its own): both human ranges' ends to
    1e-9 m as BR5, their kind, sample and source id. Seeds: the widening left out; the mean's
    half used for the SD (Scarlat's range 0.135 too wide at each end).
  - (t3) *Refused by name:* the median man with the eye's `drop` −0.010 (the upper lid then at
    40.71, the margin at 33.20) is refused by order 1, `head.eye_l.upper` against
    `head.brow_l.orbit` (R1); the median woman with `orbit_height` 0.040 and `drop` 0.001 (the
    peak at 39.75) is refused by order 1, `head.brow_l.orbit` against `head.brow_l.peak` (R4);
    a face with `drop` 0.0051 is refused by `Face::check` as `brow.drop` out of range (this
    tests the range, the engine's own, and no relation). Seeds: the brow's order left out; its
    first two names swapped; `drop`'s top raised past 0.0051.
  - (t4) *The readings over the forty* (replaces `l6_over_the_forty`; `caput::brow_margin`
    stays and reads L6): L6's reading 1.000 on all forty; R4's, R2's and R3's least as BR5 with
    their bodies, to 0.001. Seeds: the woman's `rim_back` typed 29.65 (R3's least moves 0.09);
    `drop`'s default 0.0005 (L6 reads 0.500, R2's and R4's least move 0.5).
  - (t5) In the ignored grid test (`the_face_emits_over_review_4s_grid`): all 4,476 emit
    (the new order holds on every body); R1's, R4's and R3's least per sex, pinned as BR5
    gives them. The batch runs it (`cargo test -p specula-model
    --test homo_bodies -- --ignored the_face_emits_over_review_4s_grid`).
  - (t6) A grid test of its own (ignored, run by the batch as t5 is): the count of the grid's
    bodies whose peak stands below `orbit_height`'s human top at the default `drop`, **78; 165**
    (the writer's count, not recounted in review), pinned. **If it does not come out, the coder
    stops and reports**; the count is not taken again to make it pass. Seed: the peaks read at
    `drop` 0.001 (every peak 1 mm lower: the count rises).
  - `the_order_holds_at_the_corpus_limits` passes unchanged with the new order (BR5: least
    11.00; 10.07 and 6.59; 5.90 on the limit bodies).
- **Pins that move:** `ANCHOR`'s `head.brow_l.peak` row, 41.11; 41.06 to **41.62; 40.75**
  (the glabella's row, by construction at `drop` 0); **`FACE_NODES`, defined three times**
  (`homo/facies/tests.rs:14`, `homo/manus/tests.rs:15`, `homo/pes/tests.rs:13`), each 52 to
  54, with the asserts it drives (`homo/facies/tests.rs:97`; `homo/manus/tests.rs:212` and
  `312`; `homo/pes/tests.rs:419`, `608` and `659`); its doc at `homo/facies/tests.rs:12-13`
  ("brows 3 x 2" becomes 4 x 2); `pictures_hold`'s doc link to `brows_hold`
  (`homo/facies/tests.rs:720`), which (t1) replaces; the twins' count in `twins_mirror`
  (`homo/facies/tests.rs:373`, its comment at 372), 14 to 15 ("brows 4"); the person's node count, 489 to
  **491**, in `homo/manus/tests.rs` (line 213 and its doc, line 19) and `homo/pes/tests.rs`
  (line 420 and its docs, lines 15 and 410); the brow rows of `ENGINE_PLACED` in
  `homo/facies/tests.rs` (`inner` [end_drop, end_back, behind_sellion], `peak`
  [behind_sellion], `outer` [end_drop], `orbit` [behind_sellion], both sides); **`ranges_hold`'s
  `want("human", ...)` at `homo/facies/tests.rs:472`**, which gains `("brow_l",
  "orbit_height")` and `("brow_l", "rim_back")` after the eye's: **the lips' branch (`m6-homo`,
  `538d80dc`) edits the same line** (it adds the mouth's three), so the two branches conflict
  there and the merge keeps all seven, in the plan's order (eye, mouth, brow); (t1) and (t4)
  replace the two tests named. **The indices** (checked in the code and the recording by review
  round 2): the brow's points are emitted with the two sides interleaved, point by point (370 to
  375), so the new `orbit` pair is 376 and 377, and every emitted node after the brow's moves
  two places (the cheeks' from 376 and 377 to 378 and 379, the chin's, the hands', the feet's);
  no test reads an emitted index (the nodes view's `FACE_FRONT`, and its label test's
  `text(377)`, are a recording); the live nodes-view tests do not all count nodes as they come:
  `a_picture_is_charged_for_what_is_shown_not_for_the_limits`
  (`crates/specula/src/nodes_view/tests.rs`) pins the head's node count and its concise cut, 67
  and 19 before BR7, 69 and 21 after it (review rev-brow/2, finding 2, moved in the fix round).
- **What may not move:** the anchor (every other `ANCHOR` row, `anchor_holds`, F3's guard),
  the gauge (H1 to H5 and the glabella's pinned reading, 8.83; 9.13; `caput`'s `NODES` lists
  `head.brow_l.peak` and no row of the gauge reads it, as review rev-brow/1 found), the chin
  (C1, the pogonion, the menton, `r_ch`), the lips (the mouth's six points; this item reads none of their depths), `SECTION4`'s
  22 values, the nodes view's recorded layout of 2026-12-07 (a recording, left as it was, as
  (L-a) left it), the pictures pin (`the_pictures_items_1_to_5_hold_as_pins`: the brow no
  longer reads the pupil, so neither face of that pin should move it; the coder confirms it
  passes unchanged), and every node not of the brow.
- **Texts to bring in line after the build** (the lead's or a finisher's): section 5's brow
  paragraph (`height` "above the pupil" becomes `drop`, the new point and its two numbers);
  rows F12 and P14 of the table; L6 and its line in (L-b)'s list.

*BR8. What stays unproved or unsourced, and the questions.*
- Unproved: that the brow ridge's peak over the pupil is at the glabella's height (BR2: A7's
  gloss of a bony point, not ANSUR II's filed wording, read as a height of the skin: the
  engine's inference); that Scarlat's orbital height is the vertical from the
  orbitale to the margin over the pupil (BR3 4: off by the recline, up to 1.54; 1.56 at dz 10,
  and by the line's tilt, 0.50; 0.50 at 10°, both making the rule's height an upper bound; by
  where the line meets the infraorbital margin, a lower bound; and by the frame's pitch, 1.52;
  1.45 a degree under A6); that the skin over the margin stands at the margin's height (BR3 2);
  that the brow's tail lies over the rim at the rim's depth at the corner's height (BR4); that
  Young 1993's figure is a depth and not a distance in the profile (1.02; 1.05 at stake).
- Unsourced, the engine's own: `drop` and its generator range; `end_drop` on both ends,
  `end_back` on `inner`; the peak's and the margin's depth (`ridge`, `behind_sellion`); the
  brow's `length`; the inner end's place (BR4).
- Mixed peoples: the orbit is Romanian adults (mean age 43 and 45), the eye's height over the
  orbitale US soldiers, the rim's depth US civilians, the anchor and the glabella USAF men of
  1965 (the woman's glabella is the men's proportions on her head, L-b).
- Not checked: whether the brow's points lie on the head's field (the face's parts are numbers
  here, not form); the woman's figures by a second sample (Scarlat's and Young 1993's rows are
  hers, measured, each by one sample only); the original papers (Scarlat's, Young 1993's: typed
  from B11 only).
- **Q1 (the lead), closed by the decisions of 2026-12-10:** the brow from the glabella; the
  orbit a point beneath it; L6 retired as a relation after review round 2 (an identity in
  `drop`; `drop`'s range −0.005 to 0.005, the engine's own; R4 keeps the ridge over the margin).
- **Q2 (the lead), closed:** not scaled; the scaled variant's figures in BR3 6.
- **Q3 (the research side, through the lead).** Request: the superciliary arch's height and the
  supraorbital margin's, above the pupil, the orbitale or the glabella, and the lateral end of
  the brow or the frontozygomatic suture against the ectocanthus, by sex, measured, from a
  source usable commercially. It decides `drop`, `end_drop` (Kim's suture and Gao's lateral end,
  compared, put the tail lower than the peak) and the peak's depth. *Recommended: ask; `end_drop`
  stays 0, the engine's own, until it is answered.*
- **Q4 (the lead).** Scarlat's orbital breadth (dacryon to ectoconchion, 41.8; 39.9) could
  source the brow's `length` and `x`, which stay the engine's own here. *Recommended: a later
  item, after Q3.*

### 12. Fingers and toes: what B10 gives

B10 §2.1 re-files **Greiner 1991** (public domain; the 1987–88 ANSUR survey, 1,003 men and 1,304
women; `B10-measured-landmarks-hands-feet-trunk.section2_1`), already filed as A9. **Rows for build item 23:** each digit's metacarpal link, proximal,
middle and distal links, link (tip to palm crease) and tip to wrist crease, by sex with SDs; the
joint breadths (thumb IP; PIP and DIP of digits 2 to 5) by sex; the digit heights and free lengths;
the crotch heights 1 to 4. The middle finger's split agrees with A9's (5.48 : 2.64 : 2.84 = 50.0 :
24.1 : 25.9 men; 4.97 : 2.51 : 2.55 = 49.6 : 25.0 : 25.4 women, section 6). Circumferences at the
same joints are printed in Greiner (dimensions 5, 14, 16, 26, 28, 38, 40, 50, 52); B10 does not type
them, but **A9 types all nine**, by sex with SDs and a scan leaf each, and A9's second check verified
dimension 40: section 6's thickness reads them from A9 (item `fabrica.12.thickness`, "The fingers'
thickness, derived", below).

**Flags** (man; woman, as everywhere in this document; B10 prints women first). (a) The index:
proximal + middle + distal = 6.08 + 2.26 + 2.84 = 11.18 cm against the printed link 10.83 for men,
0.35 off (not flagged in B10); 5.65 + 2.11 + 2.55 = 10.31 against 10.02 for women, 0.29 off (B10's
flag). **The index's distal (2.84; 2.55) equals the middle's in both sexes**: A9's "likely
duplicated page". **Item 23 trusts** the index's link (corroborated: metacarpal link + link = tip to
wrist crease, 7.68 + 10.83 = 18.51; 6.96 + 10.02 = 16.98 against the printed 18.52; 16.99) and its
proximal and middle as printed, and **derives its distal** as link − proximal − middle = 10.83 −
6.08 − 2.26 = **2.49**; 10.02 − 5.65 − 2.11 = **2.26** cm, labelled derived, with no SD; the printed
distal is never used (the lead's decision, 2026-12-07). The page is asked of the research side
(requests, below). (b) The thumb's split: a metacarpal link of 8.23; 7.57 and a proximal of 2.11;
1.92 (landmarks 40 and 41 unresolved; A9 reads the
proximal and distal as inverted); its link and tip-to-crease lengths are used, its split with
caution. (c) The metacarpal link ends at the proximal transverse palm crease, beyond the MCP joint:
it is not a bone length and does not place the knuckle. Also: the women's index metacarpal (6.96) is
derived from inches; the women's hand length cell is unread.

**Missing:** joint depths (thickness), MCP breadths, the knuckles' positions across the hand (only
the hand's breadth), nail sizes. Section 6's thickness from a circumference and a breadth, and its
knuckle spread, stay as section 6 says.

**Toes.** *Usable:* Seal 2025 (unclear licence, used; Rajasthan, 128 men, 77 women, 17 to 26;
`B10-measured-landmarks-hands-feet-trunk.section2_2`): heel to each toe's tip, used **as
proportions** behind the hallux (its feet are shorter than ANSUR II's): men 0, −0.39, −1.20, −2.53,
−4.14 cm; women 0, −0.45, −1.12, −2.28, −3.77 (right foot). The denominator is the same sample's
heel to the hallux's tip (T1), the longest on average, right foot (23.13; 21.30 cm, the hallux's
mean lengths): men 0, −0.0169, −0.0519, −0.1094, −0.1790; women 0, −0.0211, −0.0526, −0.1070,
−0.1770, times the person's own length: the corpus's `foot_length` (ANSUR II; its definition not
quoted here). The hallux is longest on average there, which agrees with
A4. The malleoli: ANSUR II's lateral malleolus height 72.9; 62.7 and bimalleolar breadth 74.8; 67.0
(the corpus's own); White 1982's (`.section2_3`) medial heights for men 8.32 to 8.78 cm, above the lateral by
1.16, 1.53 and 1.84 cm in its three series (B10 rounds this to 1.3 to 1.7). White's two women's series
(lateral 6.77, 1968; medial 6.03, 1952) are different surveys and are not combined. *Comparison
only (NC):* Alabi 2016's toe lengths from the MTP crease (Igbo, 210 men, 210 women). *Not found:*
each toe's breadth, its base across the foot, its height; the malleoli's protrusions apart. Item
24's own text is "The toes, placed", below.

**The thumb, placed (text item `fabrica.6.thumb`; build item 23's remainder).** Written here, in
section 12, not in section 6: every number of it is one of Greiner's rows as B10 section 2.1 and A9
file them, or is derived from them, and it settles flag (b), which is this section's; section 6
keeps the fingers' construction and points here. Man; woman; millimetres unless said. The median
two: hand link `L` = 191.31; 179.35, `hand_breadth` `B` = 88.26; 78.15, the frame's knuckle `kb`
= 87.765; 82.240. The fingers' scales: `s` = `L` over Greiner's middle tip to wrist crease (19.45;
17.84 cm), 0.983601; 1.005305 (mm of the person per mm of Greiner's); `σ` = `B` over Greiner's
measured hand breadth (9.04; 7.95 cm), 0.976342; 0.983070. As for the fingers: a height is along
the hand bone from the wrist, Greiner's wrist-crease baseline taken as the wrist line, and a measured
height is `L` times its share of the middle's height (19.41; 17.79 cm); across is the bone's side
axis, positive toward the thumb (the code's `across`); depth is the frame's third axis, positive
toward the palm (`homo.rs`: the hand bone's `palm` place is at side `[0, 1]`).

*1. The rows, read.* Greiner's thumb (A9 dimensions 2 to 9, 69): height, the tip above the
baseline, 10.03 ± 0.74; 9.26 ± 0.73 cm (dimension 2); tip to wrist crease "measured along the axis
of the digit", 13.79 ± 0.87; 12.57 ± 0.87 (3); IP breadth 2.40 ± 0.13; 2.06 ± 0.13 (4); link, the
tip to landmark 41, "the base of the first metacarpal on the thenar crease", 12.34 ± 0.72; 11.05 ±
0.69 (6); metacarpal, proximal and distal links 8.23 ± 0.71, 2.11 ± 0.30, 3.45 ± 0.26; 7.57 ±
0.70, 1.92 ± 0.29, 3.08 ± 0.24 (7 to 9); crotch 1, 6.91 ± 0.47; 6.28 ± 0.46 (69). **Flag (b),
handled as it says:** the link and the tip to wrist crease are used as measured; the split is used
only as spacings along the thumb's axis, never as bone lengths, and no relation but order reads it.
Its printed sums say how to lay it: metacarpal + proximal + distal = the tip to wrist crease to the
hundredth in both sexes (8.23 + 2.11 + 3.45 = 13.79; 7.57 + 1.92 + 3.08 = 12.57), so the three are
successive spacings on one axis, the baseline to landmark 40, 40 to the IP joint (landmark 15), the
IP to the tip, as the metacarpal link of digits 2 to 5 runs from the baseline to a crease.
**Landmark 41** lies 12.34; 11.05 from the tip, so at 13.79 − 12.34 = **1.45**; 12.57 − 11.05 =
**1.52** cm along the axis from the baseline if it lies on the axis, and no nearer the baseline if
it does not (a point 12.34 from the tip projects onto the axis at most 12.34 from it): derived, on
the stated assumption that 41 lies on the axis.

**This straight reading is the engine's choice, not forced by the rows.** B10 transcribes all four
thumb links as straight landmark-to-landmark distances, "metacarpal link = 40 to 41" among them.
Under those words the rows fit a bent chain as well: 41 on the baseline, dimension 3 (13.79; 12.57)
the chain's length, the chord from 33 to 41 the link (12.34; 11.05); the triangle 41–40–33 (8.23,
5.56, 12.34; 7.57, 5.00, 11.05) has an interior angle at 40 of 125.87°; 121.72°, **a bend of
54.1°; 58.3° at landmark 40**, and the tip's direction from 41 is **35.46°; 32.82°** in the frame's
way (35.63°; 33.07° raw), with 41's height 0. The rows show neither reading: under any one of them
the source is inconsistent somewhere, and one definition must give way. Whatever 41 is, the
direction of part 2 rests on dimension 3 being **one straight line** from the tip to the baseline
(B10's wording of dimension 3); it does not depend on where 41 lies. **Request 5 decides between
the readings.** Until then the straight chain is what is coded, labelled **the engine's convention
until request 5**.

*2. The direction, resolved.* The text gave it twice. Worked exactly:
- **The measured constraint is the tip's height**: dimension 2 over dimension 23, measured on the
  same photographs, 10.03/19.41 = 0.516744; 9.26/17.79 = 0.520517 of `L`: **98.86; 93.35**.
- The chain from the wrist line to the tip, measured along the axis (dimension 3), scaled as the
  fingers' lengths are: `c` = `s` × 13.79 = 13.79/19.45 `L` = 0.708997 `L` = **135.64**; 12.57/17.84
  `L` = 0.704596 `L` = **126.37**.
- So cos θ = 0.516744/0.708997 = (10.03 × 19.45)/(19.41 × 13.79) = 195.0835/267.6639 =
  **0.728838**; (9.26 × 17.84)/(17.79 × 12.57) = 165.1984/223.6203 = **0.738745**: θ = **43.211°;
  42.375°** from the hand's axis, sin θ 0.684687; 0.673985, tan θ 0.939423; 0.912338. From the
  index (turned 6°): **37.211°; 36.375°**. Both terms are shares of `L`, so θ is one number a sex.
  Greiner's own ratio, 10.03/13.79 = 0.727339 (43.336°; 9.26/12.57, 42.551°), differs by 0.125°;
  0.176°: the fingers' frame reads heights over the middle's height (19.41; 17.79) and lengths over
  its tip to wrist crease (19.45; 17.84), and θ is taken the frame's way so that the tip lands on its
  measured share exactly.
- **θ is the frame's convention, not a measured angle.** Greiner's height (dimensions 2 and 23) is
  the perpendicular distance to the wrist-crease baseline, and his own rows put the middle finger
  off that baseline's normal: acos(19.41/19.45) = 3.675°; acos(17.79/17.84) = 4.291°, its side not
  printed. The frame scales heights by 19.41; 17.79 and lengths by 19.45; 17.84, which lays the
  middle along the normal: so "43.21° from the hand's axis" means from the baseline's normal with
  the middle's own tilt set to 0, the engine's choice (the fingers' heights are read the same way).
  **Measured from the middle finger's axis**, Greiner's rows put the thumb at **39.66° or 47.01°**
  (man) and **38.26° or 46.84°** (woman), as the middle leans one way or the other; the thumb tip's
  height along the middle's axis is then uncertain by about **±6.0; ±6.4 mm** at the median scale
  (10.03 cm ± 0.61 on the man, ± 0.64 cm on the woman).
- **The first text's "40 degrees from the index"** (46° from the axis) is withdrawn as a
  **convention choice**, not as a measurement it failed: in the frame's convention it puts the tip
  at 0.708997 × cos 46° (0.694658) = 0.492511 `L` = 94.22; 0.704596 × 0.694658 = 0.489453 `L` =
  87.78, 4.64; 5.57 below the measured share, while 46° from the middle's axis lies inside both
  windows above. The engine takes θ = 43.21°; 42.38° because it is the frame's own reading of the
  two rows, the one the fingers use; the window is stated beside it.
- **Out of the palm's plane: 0, the engine's own, not sourced.** Greiner's hands were photographed
  flat and digitised in the plane, so dimensions 2 and 3 are in-plane; a palmar angle φ at rest would
  lower the tip to `c` cos φ cos θ and break the measured share. The rest pose keeps 0; turning the
  thumb out of the plane is a pose of the rig (build item 27), not a rest number.

*3. The base joint.* **Along:** landmark 41 at `s` × 1.45 = 14.26; `s` × 1.52 = 15.28 along the
axis, a height of 14.26 × 0.728838 = **10.40**; 15.28 × 0.738745 = **11.29** above the wrist
(derived, on 41 lying on the axis). **Across: no row gives it** (B10 section 2.1: no lateral
coordinate is published). The engine's own rule, every input of it filed: **the first web closes at
its measured height.** At crotch 1's height `h1` = `L` × 6.91/19.41 = **68.11**; × 6.28/17.79 =
**63.31**, the thumb's ulnar border (half its IP breadth off its axis, `r_T` = `σ` × 1.20; × 1.03 =
11.72; 10.13: the proximal phalanx's breadth is not filed, the IP's stands for it) meets the index's
radial border (half the index's PIP breadth `w_II` off the index's axis, the border the fingers'
layout counts). Measured across the hand, with the thumb's axis `x_T(h)` = `x0` + `h` tan θ (`x0`
where it crosses the wrist line) and the index's `x_II(h)` = `a_II` + (`h` − `m_II`) tan 6° (`a_II`,
`m_II` its MCP's across and height):

  `x0` = `x_II(h1)` + (`w_II`/2)/cos 6° + `r_T`/cos θ − `h1` tan θ.

The median man, with the index where section 6's centred knuckle row places it (reading (b) below:
`a_II` 32.90, `m_II` 80.09, `w_II` 22.46): `x_II(h1)` = 32.903 − 11.985 × 0.105104 = 31.643; `x0`
= 31.643 + 11.290 + 16.075 − 68.107 × 0.939423 (63.981) = **−4.97**. The woman (`a_II` 29.30,
`m_II` 73.70, `w_II` 19.56): 28.204 + 9.835 + 13.707 − 57.761 = **−6.02** (−6.015). Then 41's
across = `x0` + 14.26 sin θ = −4.973 + 9.765 = **+4.79**; −6.015 + 10.299 = **+4.28** from the hand
bone's axis: **5.56; 4.92 on the little finger's side of the middle finger's axis** (which lies at
+10.35; +9.21), where a point of the thenar crease near its proximal end may lie, and not where the
carpometacarpal joint's centre lies. Every across in this part is written from the index's, so it
moves with the index; measured from the middle's axis none of them depends on how the knuckle row is
placed across (the commit before this one wrote them with the middle on the bone's axis, each
10.35; 9.21 smaller). Over review 4's grid 41's across from the bone ranges −3.09 to +12.27;
−1.59 to +10.37.
**Depth: 0**, the plane of the fingers' nodes (the engine's own; not sourced: B10 has no depths).
**Not derivable: the joint's own centre** (its across and depth, and its place along beyond 41's):
it needs a source that places the first carpometacarpal joint in the hand's frame (request 4). The
node `thumb.cmc` is landmark 41 on the measured axis, named for the joint it stands for until then,
and says so (a number `greiner_landmark` = 41, the engine's own). **How much rests on "41 on the axis":** θ does not (it uses dimensions 2 and 3 only).
If 41 lay 10 or 20 mm off the axis, its foot on the axis would move from 1.450 to 1.491 or 1.613 cm
(man) and from 1.520 to 1.565 or 1.703 cm (woman): **under 2 mm along** (0.40 or 1.61; 0.46 or
1.84 mm at the median scale). **Its across would move by the whole offset, 10 to 20 mm**, two to
four times its computed distance from the middle's axis (5.56; 4.92). So the cmc node's across is
set by the on-axis assumption, not by the web-1 rule.

*4. The chain.* One more digit of the chain `fingers` (`Chain` has one parent for all its digits:
`hand_l.tail`), first in the order across the hand from the thumb's side, so the chain's numbers move
from `index.mcp` to `thumb.cmc`. Joint words: `cmc`, `mcp`, `ip`, `tip`, `nail`, the thumb's own
joints (section 2's "`mcp`, `pip`, `dip` each" is for the four fingers; a thumb node called `mcp`
at the carpometacarpal place would name the wrong joint). **`cmc` and `mcp` each carry
`greiner_landmark`:** `cmc` 41, `mcp` 40, the number of Greiner's surface landmark the node stands
in for (his numbering; the engine's own number, unit a count). The node is placed at that landmark,
**not at the joint's centre**. Landmark 40 is not shown to be the
metacarpophalangeal joint's centre: A9's "Sources disagree" says the thumb's proximal phalanx is
anatomically the longer bone, yet 40 to 15 (2.11; 1.92) is shorter than 15 to 33 (3.45; 3.08), and
B10's flag (b) leaves 40 and 41 unresolved; the node is named for the joint it stands for, as `cmc`
is. **The thumb's `mcp` is Greiner's landmark 40** (unlike a finger's `mcp`, which is the frame's
knuckle: section 6, "Nodes"), and **its spacings are not phalanx lengths**: by his landmarks the
middle one, 40 to 15, is the shortest of the three (6.78, 2.11, 3.45; 6.05, 1.92, 3.08 cm from 41),
while the thumb's proximal phalanx is the longer of its two bones (A9, "Sources disagree"). Kinds
and rays as the fingers': `cmc`, `mcp`, `ip`, `nail` are `Place`s with a ray to the back of the hand
`[0, 0, −1]`, `tip` an `Extreme` along the thumb `[cos θ, sin θ, 0]`. Each segment is `s` times its
printed spacing (the chain has no frame joint: it starts on the wrist line, and `s` is the fingers'
`scale`), so the segments from 41 sum to `s` × the link exactly.

**Where the thumb's `link`, `link_filed` and `tip_to_wrist_filed` sit: on `thumb.tip`, together.**
A node's number names are unique, and `cmc`, as the chain's first joint, carries the chain's own
numbers, among them `link` (the corpus's hand link `L`, 191.31 mm on the median man) and
`tip_to_wrist_filed` (Greiner's dimension 24). So the thumb's own `link` (`s` × 12.34; × 11.05),
its printed `link_filed` and its `tip_to_wrist_filed` (dimension 3) ride on its tip. `link_filed`
sits beside the thumb's `link` because everywhere else an `X_filed` is the printed value of the `X`
beside it; on `cmc` it would read as the hand link's printed value.

| Node | Place along the thumb's axis from the wrist line (cm × `s`) | Segment from the node before | Height; across from the hand bone's axis (median, mm) | Numbers it carries (source) |
|---|---|---|---|---|
| `hand_l.thumb.cmc` | 1.45; 1.52 (41) | (from `hand_l.tail`: `t` = (10.40 − 87.765)/87.765 = −0.88156; (11.29 − 82.240)/82.240 = −0.86274, offset across +4.79; +4.28) | 10.40, 4.79; 11.29, 4.28 | `greiner_landmark` 41; `along` 14.26; 15.28 and `from_wrist` (its height, `along` × cos θ) (both derived, on 41 lying on the axis), `across` and `axis_at_wrist` (`x0`) (own), `turn` θ (the engine's: the frame's convention, degrees, its range unresolved until request 5, the angle of Greiner's own ratio compared beside it; part 9), `tip_from_wrist` 98.86; 93.35 (filed share), `height_filed`; and the chain's numbers (`link` there is the hand link `L`) |
| `hand_l.thumb.mcp` | 8.23; 7.57 (40) | 66.69; 60.82 (`s` × 6.78; × 6.05) | 59.00, 50.45; 56.22, 45.28 | `greiner_landmark` 40; `metacarpal` (derived: dimension 7 less 41's place), `metacarpal_filed` |
| `hand_l.thumb.ip` | 10.34; 9.49 (15) | 20.75; 19.30 (`s` × 2.11; × 1.92) | 74.13, 64.66; 70.48, 58.29 | `proximal`, `proximal_filed`, `breadth` `σ` × 2.40; × 2.06 = 23.43; 20.25, `breadth_filed` |
| `hand_l.thumb.tip` | 13.79; 12.57 (33) | 33.93; 30.96 (`s` × 3.45; × 3.08) | 98.86, 87.90; 93.35, 79.16 | `distal`, `distal_filed`; the thumb's `link` 121.38; 111.09 (`s` × 12.34; × 11.05), `link_filed`, `tip_to_wrist_filed` (dimension 3) |
| `hand_l.thumb.nail` | 0.6 of the distal past the IP: 12.41; 11.34 | (hangs from `tip`, back 0.4 of the distal; the nodes view draws a tip-to-nail link) | 88.97, 78.60; 84.20, 70.81 | `at` 0.6, `width` 0.8 of the IP breadth, `length` 0.5 of the distal (the engine's own, as the fingers') |

(Across from the middle finger's axis, each figure is 10.35; 9.21 smaller: 41 at −5.56; −4.92, the
tip at 77.55; 69.95.)

*5. Web 1* (`hand_l.web.1`, an `Extreme` toward the wrist `[−1, 0, 0]`, as webs 2 to 4): at `h1`,
68.11; 63.31 (filed: crotch 1 over the middle's height, 0.356002; 0.353007 of `L`), across **at
the point where the two borders meet**, the web's closure under part 3's own rule: `x_II(h1)` +
(`w_II`/2)/cos 6° = 31.643 + 11.290 = **42.93**; 28.204 + 9.835 = **38.04** from the hand bone's
axis (32.58; 28.83 from the middle's). Midway between the thumb's axis and the index's, as webs 2
to 4 are placed, would lie 2.39; 1.94 farther toward the thumb (45.33; 39.98), since the thumb is
broader across the hand than the index; between two fingers the two differ by a quarter of their
breadths' difference, under 0.6, and there midway stands. Web 1 to the thumb's tip is then 5.54;
5.06 cm in Greiner's units.

*6. Counts.* A hand: 5 digits × 5 + 4 webs = 29 nodes; two hands 58; the plan on a median body 52 +
58 = 110; with the body's 353, 463, under the ceiling of 1,024. The nodes view still lists at most
256 and counts the rest as cut.

*7. Rig (build item 27).* Today the thumb hangs, as the fingers do, from the frame's knuckle; the
skeleton has no thumb bone and no joint at the wrist's side but `hand_l.head`, the wrist. Item 27's
one bone a joint gives the thumb three (metacarpal from `cmc` to `mcp`, proximal to `ip`, distal to
`tip`) under `hand_l`, and the nodes then hang from them with the same numbers. A metacarpal bone
pivoting at landmark 41 would pose the thumb about a point that is not the joint's centre and whose
across moves 10 to 20 mm with the on-axis assumption alone (part 3): **the rig's thumb metacarpal
waits for request 4**; the nodes stand meanwhile, labelled.

*8. Relations, refused by name* (as the fingers': `PlanRefused::Hand(Relation{digit: "thumb", ..})`).
All but the last are shares of `L` alone, one number a sex, so they hold on every body if they hold
on one; the last mixes `B` and `L` and was computed over review 4's grid of 4,476 bodies (a
throwaway program, std only, the corpus's data file read as written).
- "links positive": 41's place, and the spacings 6.78, 2.11, 3.45; 6.05, 1.92, 3.08 cm.
- "the chain reaches the tip's height": cos θ < 1 (0.728838; 0.738745).
- "the tip at its measured height": |tip height − `L` × 10.03/19.41| ≤ 1e-12 `L` (a construction
  check, as "segments sum to the chain"; with it, "segments sum to the link": `s` × 12.34).
- "the thumb clear of the index above web 1": θ > the index's 6° (43.21; 42.38).
- "web 1 between the thumb's `mcp` and `ip`, and below the index's MCP": 59.00 < 68.11 < 74.13 and
  < 80.09 (margins 9.11, 6.02, 11.99); 56.22 < 63.31 < 70.48 and < 73.70 (7.09, 7.17, 10.38).
- "the thumb's tip below the index's PIP": 98.86 < 137.22; 93.35 < 128.10 (38.36; 34.74 to spare,
  under section 6's lengths as corrected on 2026-12-08; 134.43 and 125.71 before; a share of `L`,
  so least on the grid's shortest hands, 28.82; 26.28;
  with the thumb laid along the index, its 13.79 cm would reach Greiner's index PIP at 7.68 + 6.08 =
  13.76: the rows' own sign that the thumb's tip and the index's PIP are of one scale).
  **Under the corrected lengths this relation is implied on every body.** "The tip at its measured
  height" with "the chain reaches the tip's height" (cos θ < 1) caps the thumb's tip at `s` ×
  dimension 3, 135.639; 126.367, under the index's PIP at 137.219; 128.096, with 1.581; 1.729 to
  spare; both are fixed shares of `L` a sex, so no body breaks it while those two hold (under the
  first lengths the cap lay 1.209; 0.661 above the old PIP). **Decided (2026-12-08): the relation
  stays**, as a guard against a later change of either side (the thumb's rows, the index's chain or
  the knuckle). Its seed `TipHigh` (dimension 2 typed 13.66 cm) puts the tip at 134.637 on the man,
  below the new PIP, and is refused instead by "the thumb's base within the hand's breadth" (its
  across 48.143 against 44.131); that relation is already seeded by `Out`, so `TipHigh` seeds no
  relation of its own and **is removed**. The coder adds a test-only fault that lowers the index's
  PIP below the thumb's tip (98.861; 93.351) and is refused by this relation by name, with no
  earlier relation refusing it first (webs 2 to 4 carry no relation in the code: section 6 states as a
  fact that each lies below the lower PIP of its two fingers, and only the median two's pins hold it), and
  `each_relation_refuses_by_name`'s row becomes that fault with "the thumb's tip below the index's
  PIP".
- "the thumb's base within the hand's breadth" (41's across within `hand_breadth`/2 of the bone,
  the knuckle row's own bounds, section 6): on the median two 39.34; 34.79 inside the radial edge
  and 48.92; 43.36 inside the ulnar; on all 4,476 bodies at least **28.20; 24.85** and **42.09;
  38.68** (the same with the middle on the bone's axis, since 41 moves with the row). No relation
  asks 41 to lie on the thumb's side of the middle's axis: on the median two it does not, and over
  the grid its across from the middle's axis ranges −13.97 to +2.71; −11.35 to +1.75 (from the bone,
  −3.09 to +12.27; −1.59 to +10.37), as a thenar-crease point may.
- No row gives a breadth of the hand with the thumb, so no relation holds the thumb inside one.

*9. Source ranges* (section 11's rule: a human range, mean ± 3 SD of Greiner's sample, every
printed value widened by 0.005 cm, his last digit's half, **the SD included**, as section 11's F5
and F6 rows do; for a ratio, the numerator's range over the denominator's mean, so with `h` = 0.005
the share's least is (mean − `h` − 3 (SD + `h`)) / (over + `h`) and its most (mean + `h` + 3 (SD +
`h`)) / (over − `h`), `facies::human_ratio`'s arithmetic). **On which quantity** (the coder's open
question, for the fingers as well): on the share the default is computed from, of Greiner's
denominator (`L`'s for a length or height, `B`'s for a breadth), so a person's range is that share
range times their own `L` or `B`. Every default of a number the plan carries lies inside its range.
Two rows below are comparison text only: **no number of the plan carries these** (the chain to the
tip and node 40's place along), so no range is attached to them.

| Number | Default (share) | Source range (a human range of Greiner's sample, man; woman) |
|---|---|---|
| `tip_from_wrist` | 0.516744; 0.520517 of `L` | [0.401236, 0.632311]; [0.396179, 0.644925] (dimension 2 over 23) |
| chain to the tip, `c` (comparison only: no number of the plan carries it) | 0.708997; 0.704596 of `L` | [0.573631, 0.844433]; [0.557019, 0.852257] (3 over 24) |
| `turn` θ (the frame's convention, part 2) | 43.211°; 42.375° | **none attached until request 5** (`SourceRange::Unresolved`, item `fabrica.12.request5`): θ is the frame's reading, the engine's, not Greiner's quantity. Computed from Greiner's own ratio (cos θ: 2 over 3) by the rule above, the range would be [27.11°, 55.62°]; [24.10°, 55.90°], of a different quantity from the default; the number carries instead, as a "compared against" record, the angle of that ratio's means, 43.336°; 42.551° |
| `link`, 41 to the tip | 0.634447; 0.619395 of `L` | [0.522231, 0.746722]; [0.502101, 0.736754] (6 over 24) |
| node 40's place along (comparison only: no number of the plan carries it) | 0.423136; 0.424327 of `L` | [0.312516, 0.533813]; [0.305408, 0.543314] (7 over 24) |
| `proximal` | 0.108483; 0.107623 of `L` | [0.061167, 0.155824]; [0.057719, 0.157555] (8 over 24) |
| `distal` | 0.177378; 0.172646 of `L` | [0.136212, 0.218565]; [0.131129, 0.214186] (9 over 24) |
| IP `breadth` | 0.265487; 0.259119 of `B` | [0.220011, 0.311013]; [0.207417, 0.310887] (4 over 63) |
| web 1 `height` | 0.356002; 0.353007 of `L` | [0.282256, 0.429786]; [0.274234, 0.431825] (69 over 23) |
| 41's place along, the `metacarpal` segment | 1.45; 1.52 cm, 6.78; 6.05 cm, × `s` | not sourced: differences of rows whose covariance is not printed |
| every across, `x0`, depth, the palmar angle, the nail | the engine's own | not sourced: no row gives them |

*10. Readings the coder had to choose, resolved.*
- **(b) The middle's knuckle against the even spread: the row stays centred on the bone, as the
  code has it** (the lead's decision, 2026-12-07, reversing the first text of this part). The
  frame's knuckle is the middle finger's (`frame.rs`) and the hand link runs wrist to knuckle to
  tip, so the frame's knuckle gives the row's place **along** the hand. Across, the four centres are
  spread evenly over `B`, centred on the bone, at steps of (`B` − `w_II`/2 − `w_V`/2)/3 = 22.55;
  20.09, which puts the middle's MCP **10.35; 9.21 toward the thumb** on the median two (8.64 to
  12.52; 7.95 to 10.89 over the grid; the code's report said 4 to 5 mm). The reason: the palm
  (`homo.rs`'s knuckles station) is centred on the bone and its breadth is the hand's, so with the
  middle on the bone's axis the little finger's knuckle centre (−45.11; −40.18) would lie past the
  palm's edge (−44.13; −39.08) on all 4,476 bodies. The relation stays "knuckle within
  `hand_breadth`/2". Labelled the engine's own, to be revisited with the rig's item (27) and with any
  source that places the metacarpal heads across (anatomically the row II to V is lopsided about ray
  III). Every across of the thumb in this part is written under this layout; measured from the
  middle's axis they are as before.
- **(d) Which way each 6 degrees turns.** The coder's reading is the text's: each finger's axis at 6°
  from the middle's, not added up, the index toward the thumb (+6), the ring and the little away (−6),
  so the ring and the little are parallel. **The 6° stays as the engine's own rest pose and is
  marked unresolved, item `fabrica.12.pose`** (the lead's decision, 2026-12-07; section 11's rule: a
  default a source contradicts, not yet resolved, carries no source range). Greiner's rows read the
  thumb's way (cos of the angle = height over tip to wrist crease) give the fingers at 13.6°, 3.7°,
  13.1°, 24.6°; 13.7°, 4.3°, 13.0°, 24.8° (index, middle, ring, little) from the baseline's normal,
  their sides not printed: a spread hand as measured, at least about 9.4° wider than 6° even
  measured from the middle (the little at least 20.9°). For digits 2 to 5 that reading is better
  founded than the thumb's (B10's definitions make metacarpal link and link collinear, and the rows
  close on that axis: 18.51; 19.45; 18.50; 15.99 against the printed tip to wrist crease). **The
  segment lengths are Greiner's links, which do not depend on pose**, times `s` and one factor `c`
  for the four fingers (0.960513; 0.963051, the engine's own, carrying the frame's knuckle), and
  no length is taken from a height (section 6, "Lengths", corrected 2026-12-08). **The tips' share
  heights are comparisons, not constraints**: the turned tips lie 4.437, 0, 4.109, 15.016 (man) and
  3.731, 0, 3.453, 13.722 (woman) above their shares (index, middle, ring, little). *Corrected:*
  this reading said until 2026-12-08 that "the segment lengths stay as filed … not lengthened to
  reach posture-dependent heights", with the tips 0.53, 0.53, 0.36; 0.51, 0.49, 0.34 low; that was
  false of the construction it described, which took each chain as a tip's height less its MCP's
  distance, so every length but the middle's was a posture-dependent height (the little's chain
  0.810; 0.812 of its proportion). **The rest pose so mixes the survey's thumb convention with an
  unsurveyed finger spread until `fabrica.12.pose` is resolved.**
- **(f) The table's figures against Greiner's rows.** The coder's readings are right; section 6's
  table and figures are corrected above to the rows at the median man's scale (the knuckle 87.8, not
  87.7; the index MCP 80.1, its chain 97.3; the woman's distal 24.7 and chain 97.1). The chains
  but the middle's are corrected again on 2026-12-08 (section 6, "Lengths": the index's 102.318;
  97.010).

*11. Request 1 withdrawn.* A9 already types every joint circumference request 1 asked for, by sex
with SDs and a scan leaf each (dimensions 5, 14, 16, 26, 28, 38, 40, 50, 52; the thumb's IP 7.23 ±
0.29; 6.30 ± 0.25), and A9's second check re-opened one of them (dimension 40) and verified it. A9
lacks none of the nine, so the request is withdrawn whole.

*12. The fingers' thickness (item `fabrica.12.thickness`).* Section 6's thickness is built from
A9's circumferences and the joint breadths by section 6's ellipse rule (`other_half`), one scale for
both (`σ`, as A9's join note scales breadths and circumferences by hand breadth). Derived as text in
"The fingers' thickness, derived", below (the depths, the method and its bound, the woman's middle
PIP deeper than broad, the numbers at the nodes and their relations); **owed in code** until a coder
builds that part.

*13. Dimensions 1 and 68.* **Dimension 1** (thumb length, 6.97; 6.35 cm) is not used: its base
landmark is not filed (B10: "the digit's base landmark"). In this part's geometry web 1 to the tip is
5.54; 5.06 cm, and 6.97 cm back from the tip along the axis reaches a height of 4.95 cm, 1.96 below
crotch 1; request 5 asks for the landmark. **Dimension 68** (wrist to thumbtip, 12.45; 11.77) is
inconclusive: the tip lies 12.76; 11.58 from the middle's axis at the wrist line and 12.33; 11.03
from 41, and neither point matches both sexes.

**Decisions, as taken by the lead (2026-12-07).**
- Joint words: `cmc` (stands for landmark 41), `mcp` (stands for landmark 40), `ip`, `tip`, `nail`.
- The thumb is first in the chain `fingers`.
- Web 1 at the point where the two borders meet.
- The straight chain is coded, as the engine's convention until request 5; θ is the frame's
  convention, its window stated.
- The knuckle row stays centred on the bone (reading (b)); the fingers' 6° stays as the engine's
  rest pose, unresolved (`fabrica.12.pose`).
- The rig's thumb metacarpal waits for request 4.

**The fingers' thickness, derived (text item `fabrica.12.thickness`; build item 23's
remainder).** Written in section 12 for the reason "The thumb, placed" is: every number is one of
Greiner's rows as A9 types them, or derived from them. Man; woman; millimetres unless said. Built
in code: not yet (the item stays owed in code, `manus.rs`'s `OWED_THICKNESS`, until a coder builds
this part). The scale is the breadths' `σ` (`breadth_scale`), 0.976342; 0.983070 on the median two
(`hand_breadth` 88.2613; 78.1541 over Greiner's measured hand breadth, dimension 63, 9.04; 7.95 cm).

*1. The joints, and the depth of an ellipse of a breadth and a girth.* **Which joints:** A9 section
1 prints a breadth and a circumference at nine joints, and at no other: the thumb's IP (dimensions
4 and 5) and the PIP and DIP of the index (13 and 14; 15 and 16), the middle (25 and 26; 27 and 28),
the ring (37 and 38; 39 and 40) and the little finger (49 and 50; 51 and 52). No joint has one
without the other: the MCPs and the thumb's MCP and CMC have neither (B10 section 2.1, "Missing";
A9, "Not found"), and the other circumferences A9 types (hand, wrist, forearm: 60, 65, 77) belong to
no finger joint. A9's second check re-opened dimension 40 and verified it; the other seventeen
rows are as A9 typed them.

**The rule.** At each of the nine joints the section is the ellipse whose full breadth is the
joint's breadth `B` and whose perimeter is its circumference `C`; its depth `D` (full, along the
frame's third axis) is the unknown. Write `a` = `B`/2, `b` = `D`/2 and `P(a, b)` = 4 ∫₀^{π/2}
√(a² sin² t + b² cos² t) dt.
- *Monotone in `b`:* ∂P/∂b = 4 ∫ b cos² t / √(a² sin² t + b² cos² t) dt > 0 for `b` > 0, so there
  is at most one root.
- *A bracket, proved here.* Below: by Cauchy–Schwarz on the full turn, `P` ≤ √(2π · ∫₀^{2π} (a²
  sin² t + b² cos² t) dt) = π √(2(a² + b²)), so the root has `b` ≥ √(max(0, C²/(2π²) − a²)).
  Above: the rhombus through the four vertices is a convex polygon inscribed in the ellipse, so `P` ≥
  4 √(a² + b²) and the root has `b` ≤ √(C²/16 − a²). **A root exists if and only if `C` > 2`B`**
  (as `b` → 0, `P` → 4`a` = 2`B`, and `P` grows without bound): the existence condition, refused
  by name (part 5).
- *The perimeter, for the table:* the Gauss–Kummer series, exact, `P` = π(a + b) Σ_{n≥0} c_n hⁿ with
  `h` = ((a − b)/(a + b))² and `c_n` = (½ choose n)², that is 1, 1/4, 1/64, 1/256, 25/16384,
  49/65536, 441/1048576, … (Ivory 1798; Kummer's form). Every term is positive and the coefficients
  decrease from `n` = 1, so the remainder after the terms to `n` = N − 1 is at most `c_N` h^N/(1 −
  h) times π(a + b). Here `h` ≤ 0.0132 (the man's little DIP), and seven terms leave at most 9e-17
  cm of perimeter on any of the eighteen rows (the program below sums thirty). **Why this one:** it
  is exact with a bound derived in two lines, and needs no table of elliptic integrals. Ramanujan's
  second approximation gives the same eighteen depths to within 1e-13 cm (measured here, not used).
- *The perimeter, for the code:* `homo::other_half(a, C)` (`homo.rs:395`), which section 6 already
  names: bisection, fifty halvings over [0.05`a`, 8`a`], on `homo::perimeter`, an inscribed polygon
  of 2,000 steps a quadrant in the parameter `t` (`Δt` = π/4000). **Its error, derived:** a chord of
  an arc `s` on a curve of curvature at most κ is at least `s` − κ² s³/24 (κs well under π); the
  ellipse's curvature is at most `M`/`m`² and its speed in `t` at most `M` (`M`, `m` the larger and
  smaller half sizes), so the polygon is short by at most (M/m)⁴ Δt²/24 of `P`: 6.5e-8 of it at the
  most elongated row (M/m 1.259). Since ∂P/∂b ≥ π b/a (the integrand is at least b cos² t/a when a
  ≥ b; with the roles swapped otherwise), the depth is long by at most 4e-6 mm at the largest `σ`
  of the grid. **Measured on a replica, not on the engine's function:** a copy of `other_half` in
  plain Rust (the standard library's sine and cosine in place of `dmath`) lies 0.72e-6 to 1.18e-6 mm
  above the series' depth on the median two; a reviewer's own replica gives 0.72e-6 to 1.12e-6 there
  and at most 1.43e-6 at the grid's largest `σ`, under the bound derived for each row (at most 3.0e-6
  mm). The engine's `homo::other_half` itself is measured by the coder's test: a coder uses
  `other_half` and holds its result to the table below within 0.001 mm. Its bracket holds for
  2.0097 < `C`/`B` < 16.37 (`perimeter(0.5, 0.025)` and `perimeter(0.5, 4)`); part 5's share
  relation lies inside that. **`other_half` does not refuse an input outside its bracket:** it
  returns a value pinned at 0.05`a` or 8`a`, with no error. So the existence relation (`C` > 2`B`)
  and the guard (part 5) are checked, and refused by name, **before** it is called.
- *Precision.* The bisection stops below 1e-13 `a` (29 to 37 halvings from the bracket above). The
  depths are given to 0.001 mm as arithmetic, not as precision: **Greiner's printed rounding alone
  (each value ±0.005 cm) moves a depth by about ±0.085 mm** at his scale (the depth falls with `B`
  and rises with `C`, so its extremes lie at the corners (`B` + h, `C` − h) and (`B` − h, `C` + h)).
- *One scale.* `P(σa, σb)` = σ `P(a, b)`, so with breadth and girth both scaled by `σ` (section 6;
  A9's join note), the person's depth is `σ` times the depth of Greiner's means and the share `D`/`B`
  is one number a joint and sex, the same on every body.

| Joint (A9 dimensions) | `B`, `C` (cm, as printed) | `D` at Greiner's means (cm) | `D`/`B` | Breadth, median (`σ` × `B`) | Girth, median (`σ` × `C`) | **Depth, median** | Depth over review 4's grid |
|---|---|---|---|---|---|---|---|
| thumb IP (4, 5) | 2.40, 7.23; 2.06, 6.30 | 2.200600; 1.949949 | 0.9169; 0.9466 | 23.432; 20.251 | 70.590; 61.933 | **21.485; 19.169** | 17.946 to 25.986; 16.551 to 22.661 |
| index PIP (13, 14) | 2.30, 6.84; 1.99, 6.12 | 2.050914; 1.905656 | 0.8917; 0.9576 | 22.456; 19.563 | 66.782; 60.164 | **20.024; 18.734** | 16.725 to 24.219; 16.175 to 22.146 |
| index DIP (15, 16) | 2.01, 5.74; 1.73, 5.08 | 1.634520; 1.499930 | 0.8132; 0.8670 | 19.624; 17.007 | 56.042; 49.940 | **15.959; 14.745** | 13.330 to 19.302; 12.732 to 17.431 |
| middle PIP (25, 26) | 2.25, 6.96; 1.93, 6.13 | 2.180602; 1.972364 | 0.9692; **1.0220** | 21.968; 18.973 | 67.953; 60.262 | **21.290; 19.390** | 17.783 to 25.750; 16.742 to 22.922 |
| middle DIP (27, 28) | 1.98, 5.78; 1.71, 5.09 | 1.694098; 1.527832 | 0.8556; 0.8935 | 19.332; 16.811 | 56.433; 50.038 | **16.540; 15.020** | 13.815 to 20.005; 12.968 to 17.755 |
| ring PIP (37, 38) | 2.14, 6.49; 1.84, 5.74 | 1.990306; 1.814152 | 0.9300; 0.9860 | 20.894; 18.088 | 63.365; 56.428 | **19.432; 17.834** | 16.231 to 23.503; 15.399 to 21.083 |
| ring DIP (39, 40) | 1.85, 5.38; 1.58, 4.68 | 1.569249; 1.396553 | 0.8482; 0.8839 | 18.062; 15.533 | 52.527; 46.008 | **15.321; 13.729** | 12.797 to 18.531; 11.854 to 16.230 |
| little PIP (49, 50) | 1.92, 5.78; 1.65, 5.06 | 1.757875; 1.570809 | 0.9156; 0.9520 | 18.746; 16.221 | 56.433; 49.743 | **17.163; 15.442** | 14.336 to 20.758; 13.333 to 18.255 |
| little DIP (51, 52) | 1.74, 4.92; 1.47, 4.25 | 1.381891; 1.230313 | 0.7942; 0.8369 | 16.988; 14.451 | 48.036; 41.780 | **13.492; 12.095** | 11.269 to 16.318; 10.443 to 14.298 |

The first draft's figures (part 12's 0.794 to 1.022, the woman's middle PIP 1.972) are confirmed.

*2. Deeper than broad.* On the mean rows **one joint of eighteen: the woman's middle PIP**, `D`/`B`
1.0220 (`C`/π 1.9512 against `B` 1.93 cm; at the median 19.390 against 18.973). It holds in every
corner of the rounding box (depth 1.9642 to 1.9805 against breadth 1.925 to 1.935 cm). The nearest
others are the woman's ring PIP (0.9860) and the man's middle PIP (0.9692). **What it means is not
settled.** A9 defines links, heights and crotch heights, and nothing of how a joint's breadth or
circumference was taken (instrument, posture, whether the breadth is across the condyles and the
tape over the same line); B10 does not type the circumferences. **But a filed file bears on the
circumferences themselves:** research file R10-D, section D3 (Greiner 1991, read from the report's
text and page images), says of Greiner's Tables 7 and 8: "Pearson r for all dimensions except finger
circumferences (those were predicted by regression, so not correlated)". So the nine joint
circumferences may be **regression predictions**, not tapes. The rows agree with it: at the finger
joints a circumference's SD over its mean is 2.4% to 4.0% (thumb IP 4.0%; 4.0%; the PIPs and DIPs of
digits 2 to 5, 2.4% to 3.3%; 3.1% to 3.7%), against 5.4% to 7.6% for the breadths at the same
joints, while at the hand the two vary alike (circumference, dimension 60, 4.6%; 4.6%; breadth,
dimension 63, 4.6%; 4.8%). A predicted value's SD is shrunk by its correlation with its predictors;
a measured tape's is not. This is evidence, not proof: nobody here has read Greiner's pages on it.
**Three readings stay open:** a woman's middle PIP that is really as deep as broad; two rows of
different conventions; or a circumference that the regression model, not the finger, made this
large (if it was predicted from the breadth or the lengths, the 1.022 may be the model's). One thing
the rows do say: **a ratio of two means is not one person's pair**, and the middle finger's PIP is
narrower than the index's in both sexes (2.25 against 2.30; 1.93 against 1.99) while its
circumference is larger (6.96 against 6.84; 6.13 against 6.12). Request 6 asks whether and how the
circumferences were predicted, and both definitions. Until it is answered, `girth` and every number
derived from it rest on "one of the two rows may be a prediction".

**The rule's behaviour there: nothing changes.** The ellipse simply has its long axis in depth (`b`
> `a`); the bracket, the series (`h` uses (a − b)²) and `other_half` all hold for either order. No
clamp and no swap: `breadth` stays the across size and `depth` the depth. **What a coder must
check:** (i) `manus.rs`: nothing reads the breadths as the larger size today (`Finger::breadths`
feeds the `breadth` numbers, the nail's width, the knuckle row's two ends and web 1's border, each
an across size, as it should); a new use of "the least half
size" must take min(`breadth`, `depth`), not `breadth` (section 6's tip cap, part 4); (ii) the node
type (`nervus::vinculum`): a number is a name and a value, with no order between two numbers, so
nothing to change; (iii) the field, for item 25: `caro`'s `q` = `B`/`A` is not limited to 1 (the
head's station is deeper than broad today: half the head breadth across, half the head length deep,
`homo.rs:792`); (iv) the station's `half` is [across, depth], never [larger, smaller].

*3. Is the ellipse the right section?* For the same breadth and girth the depth depends on the shape
assumed. The man's middle PIP; the woman's, at the median (mm, from four-decimal cm, so to about
0.01): ellipse 21.29; 19.39; `caro`'s superellipse of squareness 2.5, 19.52; 17.84; of 3, 18.28;
16.74; of 4, 16.69; 15.33; a stadium (two half discs and two flats, the long axis in depth for the
woman), 21.04; 19.30. At squareness 4 the depth is already 21% to 22% less than the ellipse's,
so the choice matters. **Decided from the
text: the ellipse, as the engine's own estimate.** A breadth and a girth are two numbers; a
squareness would need a third (a measured depth), and none is filed: A9 lists hand thickness under
"Not found" ("not measured by Greiner 1991; ANSUR II has no hand-thickness variable either"), B10's
section 2.3 says "Finger joint depths: No", and R9-B2 says "Thickness is not measured". So no
measured depth contradicts the ellipse, and none supports it. **Its bias has one direction:** among
the squareness range the body's sections use (`caro`, squareness 2 and up), the ellipse gives the
**greatest** depth for a given breadth and girth (squareness 2.5, about 8% less; 3, about 14% less;
4, about 21% less), and a section flatter on its palmar side, or with squarer condyles, also gives
less. The derived depths are the upper end of what `caro` can represent at these two numbers, and
the woman's middle PIP's 1.022 is partly a product of the choice. The source label on `depth`
(filed, with A9's id, part 5) covers the two rows it comes from, not the shape: `vinculum`'s
`Source` has no fourth kind for "filed rows through an engine assumption", and this paragraph is
where the assumption is stated. Where the person has no measured depth, `homo` already builds an
ellipse (the forearm and the hand bone, `square: 2.0`, "an ellipse", `homo.rs:886`, `:907`; the
palm's depth by `other_half`, `:898`). The stadium is not a section `caro` has. So **item 25 builds
the fingers' bones at squareness 2**, and then the number `depth` is the depth of the field's own
section at that station. If item 25 chooses another squareness it must recompute `depth` with
`other_half_of` at that squareness, and the node's number changes with it. What the field shows at
a joint is more than the station's ellipse (the two phalanges' ends meet there in one join): item
25 measures its girth there; that is a reading, not a change of this number.

*4. Between the joints, the tip and the nail.* Section 6 gives sections **at PIP and DIP only**, and
at the tip "the distal's least half size, so its cap ends at the measured tip" (`homo.rs:860`'s
rule; since 2026-12-08 the `tip` node, the MCP plus the chain, is not a measured height: section 6,
"Lengths"; no figure of this part reads a segment's length, so none moves): with the depths, **the least half size at every DIP is the half depth** (every DIP has `D` <
`B`), 7.979; 7.373 on the index, so a coder reads min(`breadth`, `depth`)/2 there, not `breadth`/2.
**Not given:** a section at an MCP (no breadth or girth is filed: B10, "Missing"), at the thumb's
MCP or CMC, or between two joints (Greiner measured at the joints only, so a phalanx's narrower
shaft is not represented). Between two stations the field's own rule applies (DISTANCE_FIELDS 7.1:
`A` and `q` each a Hermite piece), which is construction, not measurement; what the proximal
phalanx is at its root is item 25's to state, as the engine's own. **The nail:** its `width` stays
0.8 of the DIP breadth (the engine's own); no nail thickness and no depth of the nail bed are given.
**Section 7's admission table** reads a finger's least size as its breadth (22.5 to 14.7); with the
depths the least size is the depth at every joint but the woman's middle PIP, **21.485 (the man's
thumb IP, min(23.432, 21.485))** down to 12.095 (the woman's little DIP) on the median two. Per
joint, the man: thumb IP 21.49, index PIP 20.02, index DIP 15.96, middle PIP 21.29, middle DIP
16.54, ring PIP 19.43, ring DIP 15.32, little PIP 17.16, little DIP 13.49. **Section 7's finger row
is wrong** in saying only the man's index and middle PIP (22.5, 22.0) pass the ceiling's rod
threshold of 18.1 mm. By breadths it was already false: the thumb IP 23.4, ring PIP 20.9, little
PIP 18.7, index DIP 19.6 and middle DIP 19.3 also pass. By depths, which give the least size, the
thumb IP, index PIP, middle PIP and ring PIP pass, and the little PIP and every DIP do not. These
figures supersede that row (a pointer is left there; the row itself is section 7's to rewrite).

*5. The numbers at the nodes.* On each finger's `pip` and `dip` and on the thumb's `ip`, three
numbers join `breadth` and `breadth_filed` (metres, as all):
- `girth`: `σ` × `C`, labelled filed, id `A9-hand-dimensions.section1` (the stem and section by
  "Source ids"' form; B10 does not type the circumferences), with Greiner's sample
  (`greiner_sample`, as the breadths). Its source range: a human range by part 9's rule on the share
  of the hand breadth (here `H`, Greiner's dimension 63, so as not to be read as the joint's `B` of
  part 1): (`C` ± 3 SD, widened by 0.005 cm) over (`H` = 9.04; 7.95 ∓ 0.005), times the person's
  `hand_breadth`. **Its kind is said with a caveat:** if Greiner's circumferences were predicted by
  regression (part 2), their printed SD is a predicted value's and this range understates people's
  spread; it is computed from the printed rows and stands labelled so until request 6 is answered.
  The shares, man; woman (default [least, most]): thumb IP 0.799779 [0.70260, 0.89707]; 0.792453
  [0.69705, 0.88798]; index PIP 0.756637 [0.69596, 0.81738]; 0.769811 [0.69327, 0.84644]; index DIP
  0.634956 [0.58098, 0.68899]; 0.638994 [0.56631, 0.71177]; middle PIP 0.769912 [0.70260, 0.83730];
  0.771069 [0.69830, 0.84393]; middle DIP 0.639381 [0.58541, 0.69341]; 0.640252 [0.57511, 0.70548];
  ring PIP 0.717920 [0.65395, 0.78196]; 0.722013 [0.64928, 0.79484]; ring DIP 0.595133 [0.55113,
  0.63918]; 0.588679 [0.52734, 0.65009]; little PIP 0.639381 [0.57877, 0.70006]; 0.636478
  [0.57134, 0.70170]; little DIP 0.544248 [0.49033, 0.59823]; 0.534591 [0.47706, 0.59220].
- `girth_filed`: `C` as printed.
- `depth`: derived, labelled filed with the same A9 id (A9 section 1 types both rows it comes from,
  the breadth and the circumference: one id names both; the label covers the rows, not the
  ellipse, part 3) and Greiner's sample. **Its source range: the ratio rule, as part 9 applied it to
  the thumb's `turn` θ.** By "One scale" (part 1), `P(σa, σb)` = σ `P(a, b)`, so the share `D`/`B`
  is a function of one ratio, `D`/`B` = g(`C`/`B`), and g is strictly increasing (part 1's
  monotonicity). So the range is section 11's rule on the ratio `C`/`B` (the numerator `C` ± 3 SD,
  widened by 0.005 cm, over the denominator `B`'s mean, widened by 0.005 cm the other way), carried
  through g at its two corners: `C`/`B` from (`C` − 3 SD − 0.005)/(`B` + 0.005) to (`C` + 3 SD +
  0.005)/(`B` − 0.005). A person's depth range is that share range times their own `breadth`. The
  four-row box this replaces (each row's ±3 SD taken independently, 0.36 to 2.06 cm on the man's
  little DIP) was a range of the formula, not of people, and is withdrawn with the proposal that
  went with it. Computed from the printed rows (a std-only program; a reviewer's four rows agree
  to the last digit), man; woman:

| Joint | `C`/`B` range | `D`/`B` range (default) | Depth on the median two (mm), range (default) |
|---|---|---|---|
| thumb IP | [2.6424, 3.3841]; [2.6852, 3.4331] | [0.6654, 1.1517] (0.9169); [0.6958, 1.1818] (0.9466) | [15.591, 26.988] (21.485); [14.091, 23.933] (19.169) |
| index PIP | [2.7310, 3.2179]; [2.7644, 3.3879] | [0.7279, 1.0483] (0.8917); [0.7510, 1.1541] (0.9576) | [16.345, 23.540] (20.024); [14.692, 22.577] (18.734) |
| index DIP | [2.6079, 3.1047]; [2.5965, 3.2783] | [0.6405, 0.9765] (0.8132); [0.6322, 1.0861] (0.8670) | [12.570, 19.163] (15.959); [10.752, 18.472] (14.745) |
| middle PIP | [2.8182, 3.3697]; [2.8708, 3.4831] | [0.7878, 1.1428] (0.9692); [0.8233, 1.2123] (1.0220) | [17.306, 25.106] (21.290); [15.621, 23.002] (19.390) |
| middle DIP | [2.6675, 3.1722]; [2.6676, 3.2874] | [0.6833, 1.0194] (0.8556); [0.6833, 1.0918] (0.8935) | [13.208, 19.707] (16.540); [11.487, 18.354] (15.020) |
| ring PIP | [2.7576, 3.3091]; [2.7995, 3.4414] | [0.7463, 1.1053] (0.9300); [0.7751, 1.1869] (0.9860) | [15.593, 23.095] (19.432); [14.020, 21.469] (17.834) |
| ring DIP | [2.6873, 3.1301]; [2.6467, 3.2794] | [0.6973, 0.9927] (0.8482); [0.6684, 1.0868] (0.8839) | [12.595, 17.930] (15.321); [10.382, 16.881] (13.729) |
| little PIP | [2.7195, 3.3029]; [2.7462, 3.3891] | [0.7198, 1.1014] (0.9156); [0.7384, 1.1548] (0.9520) | [13.494, 20.648] (17.163); [11.978, 18.731] (15.442) |
| little DIP | [2.5415, 3.1153]; [2.5729, 3.2116] | [0.5917, 0.9832] (0.7942); [0.6149, 1.0443] (0.8369) | [10.052, 16.703] (13.492); [8.886, 15.092] (12.095) |

  Every range lies inside the guard 0.5 ≤ `D`/`B` ≤ 2 (part 5's relations), and every default
  inside its range. "Deeper than broad" lies inside fifteen of the eighteen ranges, all but the
  man's index, ring and little DIP (the man's middle PIP reaches 1.143, the woman's little DIP
  1.044): part 2's "one joint of eighteen" is a statement about the means. **These ranges are computed from the printed rows;
  not attached until request 6 says the girths are measured.** If the circumferences were predicted
  (part 2), their SD is shrunk and every range above is too narrow. So in code each `depth` carries
  `SourceRange::Unresolved { item: "fabrica.12.request6" }` until request 6 is answered; the table
  is what is attached then, if the girths are measured as printed.
The breadths of the four fingers carried no source range before this item (only the thumb's IP breadth did):
by part 9's rule each gets one, the shares (`B` ± 0.005 ± 3 (SD + 0.005)) over (`H` = 9.04; 7.95 ∓ 0.005): index
PIP [0.19900, 0.30991]; [0.19862, 0.30208], DIP [0.17026, 0.27449]; [0.16970, 0.26558]; middle
PIP [0.19348, 0.30437]; [0.19107, 0.29452], DIP [0.17026, 0.26785]; [0.17096, 0.25928]; ring PIP
[0.18463, 0.28888]; [0.18353, 0.27942], DIP [0.15589, 0.25346]; [0.15462, 0.24292]; little PIP
[0.16694, 0.25789]; [0.16342, 0.25173], DIP [0.14704, 0.23796]; [0.14079, 0.22907], times the
person's `hand_breadth` (attached in the same build item as the depths: the decisions below). When
`depth` lands, the chain's `breadth_scale` loses its `Owed { fabrica.12.thickness }` and carries no
source range, as `scale`. A9 joins `vinculum`'s `SAMPLED_FILES` (B10's only today) in the same build
item (the decisions below), so every number filed from it must carry its sample.

**Generator range.** `depth` is not a free number: it follows from `breadth` and `girth`. A style
that wants thicker or thinner fingers moves `girth` (or `breadth`); neither has a generator range in
the text yet (owed with the styles, item 26), so none is invented here.

**Relations, refused by name** (`PlanRefused::Hand(Relation{digit, relation, ..})`, as the
fingers' others):
- "girth more than twice the breadth" (`C` > 2`B`): an ellipse exists. On the means `C`/`B` is
  2.83 to 3.18.
- "depth between half and twice the breadth" (0.5 ≤ `D`/`B` ≤ 2, the engine's own guard against a
  mistyped row or unit, not a statement about people; equivalently 2.422112 ≤ `C`/`B` ≤ 4.844224):
  on the means 0.7942 to 1.0220; the opposed one-SD corners of every row (`B` + SD with `C` − SD,
  and the reverse) give 0.59 to 1.23, and the depth's ranges (part 5's table) 0.5917 to 1.2123. It
  lies inside `other_half`'s bracket, whose ends give shares of 0.05 and 8. `other_half` itself
  returns a value pinned at a bracket's end with no error, so this relation and the existence
  relation are checked, and refused by name, **before** `other_half` is called; checked so, an input
  outside the bracket is never returned silently.
- "DIP no deeper than PIP", strict: the DIP's depth is 0.770 to 0.797 of the PIP's in every digit
  and both sexes (the breadths' 0.859 to 0.906), so the rows support it with a margin.
- Depth positive follows from the existence relation.

*6. Over review 4's grid of 4,476 bodies* (a throwaway program, std only, the corpus's data file
read as written). `σ` ranges 0.815505 to 1.180868; 0.848812 to 1.162134, and the depths with it (the
table's last column). Every relation of part 5 is a share, one number a joint and sex, so it holds on
every body of the grid because it holds on the median: computed, not left to the coder.

**Decisions, as taken by the lead (2026-12-08).**
- `depth`'s source range is computed by the ratio rule (part 5's table) and held
  `Unresolved { item: "fabrica.12.request6" }` in code until request 6 says whether the girths are
  measured; the computed ranges stand in the text, labelled so.
- The four fingers' PIP and DIP breadths and the thumb's IP breadth get their source ranges (part 5
  and part 9's table) in the same build item as the depths.
- Research file A9 joins `vinculum::SAMPLED_FILES`; the new numbers (`girth`, `girth_filed`,
  `depth`) carry Greiner's sample with the source id `A9-hand-dimensions.section1` ("Source ids"'
  form: the file stem, then the section, lower case, as `B10-measured-landmarks-hands-feet-trunk.section2_1`;
  A9's Greiner table is its section 1).
- The relation "depth between half and twice the breadth" is the engine's own guard against a
  mistyped row or unit, labelled so, never a measurement.
- The knuckles (the MCPs), the thumb's MCP and CMC, and the shafts between the joints stay without a
  section until a source gives one.

**The toes, placed (text item `fabrica.12.toes`; build item 24).** Written here for the reason "The
thumb, placed" is: every number is a corpus dimension, one of Parham's rows (A10) or Seal's (B10
section 2.2), derived from them with the arithmetic shown, or the engine's own, labelled. It
replaces section 6's paragraph on the toes, whose numbers it corrects (part 3: section 6's breadth
split overfills the ball). Man; woman; millimetres unless said. The median two (the corpus's
typical bodies, to four places): `foot_length` `FL` = 271.1774; 246.2919, `ball_of_foot_length`
`BL` = 200.9346; 182.0511, `foot_breadth_horizontal` `B` = 101.8589; 92.7119, `heel_breadth`
72.5057; 67.1626, `lateral_malleolus_height` 72.9044; 62.7481. The other foot dimensions the corpus
holds (`ball_of_foot_circumference`, `bimalleolar_breadth`, `ankle_circumference`,
`heel_ankle_circumference`) are not read here. Figures over review 4's grid of 4,476 bodies (2,232
men, 2,244 women) were computed by a throwaway program, std only, the corpus's data file read as
written.

*1. The sources, read.*
- **The corpus** (ANSUR II, public domain): `FL` heel to the longest toe; `BL` heel to the first
  metatarsal head (the ball's medial point); `B` across the ball, square to the foot's long axis
  (section 1; `homo.rs`'s gauge text).
- **Parham 1992** (A10 section 1, `A10-foot-dimensions.section1`; public domain; US Army recruits,
  Fort Jackson, 1985, standing, weight on both feet; men n 293, women n 491, varying by a few by
  variable (A10's checker: 292 men on variable 4, 490 women on variable 22); ages not filed; measured
  means with SDs; right foot where two are printed). Rows read, cm, mean ± SD: 8, ball-of-foot height
  3.91 ± 0.28; 3.59 ± 0.24; 9, first toe height 2.20 ± 0.21; 1.94 ± 0.20; 10, maximum toe height
  2.55 ± 0.26; 2.30 ± 0.22; 11, outside ball-of-foot height 2.93 ± 0.28; 2.70 ± 0.23; 18, ball
  breadth diagonal 10.54 ± 0.56; 9.50 ± 0.48; 24, ball-of-foot length 19.67 ± 1.07; 17.75 ± 1.10;
  25, foot length 26.96 ± 1.37; 24.38 ± 1.30; 26, ball breadth horizontal 10.09 ± 0.54; 9.14 ±
  0.46; 27, outside ball-of-foot length 16.66 ± 1.01; 14.92 ± 0.98; 28, heel to the fifth toe's tip
  21.72 ± 1.14; 19.57 ± 1.12; 33, first-to-third toe breadth 7.19 ± 0.53; 6.44 ± 0.43. Table 9:
  the first toe is the longest on 88.1%; 92.6% of right feet; the second toe is the highest on 65.5%;
  72.9%. **A10 names each variable but does not type its definition** (Chapter III): where along or
  across each height is taken, the landmarks of variable 33, and whether lengths are projected on an
  axis are not filed (request 8).
- **Seal 2025** (B10 section 2.2, `B10-measured-landmarks-hands-feet-trunk.section2_2`; licence
  unclear, used by the owner's decision; Rajasthan, North-west India, 128 men, 77 women, aged 17 to
  26, measured means with SDs, right foot): the pternion to each toe's most forward point, by
  anthropometric rod compass, cm: 23.13 ± 1.03, 22.74 ± 1.10, 21.93 ± 1.13, 20.60 ± 1.15, 18.99 ±
  1.00; 21.30 ± 1.35, 20.85 ± 1.45, 20.18 ± 1.48, 19.02 ± 1.47, 17.53 ± 1.40. The sample holds
  17-year-olds; it is used only as shares of its own hallux, never as lengths. **B10 has no second
  check** (no `.verify.md`); the rows are as B10 typed them.
- **Comparison only:** Alabi 2016 (B10 section 2.2; CC BY-NC-SA 3.0, non-commercial: never a source,
  `vinculum::NON_COMMERCIAL`; Igbo, Nigeria, 210 men, 210 women, 18 to 65): each toe from its tip to
  its MTP crease, right foot, 49.63, 36.92, 30.35, 25.55, 22.21; 45.73, 33.31, 26.63, 22.89, 19.77.
  Matsumoto 2022 (R10-A S6; CC BY 4.0; Japan, 654 men, 1,342 women, mean age 64.2, supine
  radiographs): the hallux valgus angle 14.4 ± 6.2; 18.0 ± 7.9 degrees, the proximal phalanx against
  the first metatarsal (part 4).
- **Not filed anywhere:** each toe's phalanges or joint places; any toe's breadth, or its base's
  place across the foot; the heights of toes 3 to 5; the MTP joints' centres (along, across, height);
  the toes' directions at rest standing (B10, "Not found"; A10, "Not found"; R10-A, "Gap").

*2. The foot's frame for the nodes.* **Origin: the pternion**, the corpus frame's heel
(`Joint::Heel`: on the ground, `ANKLE_ALONG_FOOT` = 0.245 `FL` behind the ankle, at the hip's
across in the straight frame; under the leg's spread, `SHAPING`'s 7°, at the ankle's across, since
`Frame::spread` moves the foot with its ankle). **Axes:** `u` forward along the foot's axis, the frame's line through heel, ball and toe
(the frame's foot points straight ahead: no toe-out at rest; R10-A's foot progression angle is a
gait angle and is not read); `v` across, **positive toward the medial side** (the hallux's); `w` up.
For the left foot a point (`u`, `v`, `w`) is the model point (`x_heel` − `v`, `w`, `z_heel` + `u`)
(the left is +X, so medial is −X); the right foot's nodes are its mirror twins. **The features'
points and the five `mtp` nodes hang from `foot_l.tail`**, the frame's ball (`u` = `BL`, `v` = 0,
`w` = 0). **Each `tip` hangs from its own `mtp`**, not from the ball: the emitter hangs a chain's
joint from the joint before it (`planum::emit`), and a child's place is added to its parent's asked
point, so a tip's place is (tip − mtp) in `foot_l`'s frame. The coder converts each place and ray
to that bone's frame (`t` along `foot_l`, which runs from the ankle down to the ball, and the
offset on `caro`'s `side`, which is +X here, and `across`), with the pitch read from the built bone,
never set by hand. **The conversion** (from `caro`'s frame: along `e` = (0, −sin φ, cos φ), side
+X, across `e` × side = (0, cos φ, sin φ), φ the bone's pitch below level): a ground point Δ`u`
ahead of its parent's point and Δ`v` across from it gives `t`·`L` = Δ`u` cos φ and offset
[−Δ`v`, Δ`u` sin φ] on the left foot (`L` the bone's length; `t` is in bone lengths, the offset in
metres in code). **Worked on the median man's hallux** (the corpus frame's bone: the ankle 72.90
above the ground, the ball 134.50 ahead of it, so `L` = 152.98 and φ = 28.46°, cos φ = 0.879149,
sin φ = 0.476548). Its `mtp` from the ball: Δ`u` = 196.60 − 200.93 = −4.33, Δ`v` = 36.41, so
`t` = −0.024886 (`t`·`L` = −3.81) and offset [−36.41, −2.06]. Its `tip` from the `mtp`: Δ`u` =
271.18 − 196.60 = 74.57, Δ`v` = 0, so `t` = 0.428547 (`t`·`L` = 65.56) and offset [0, 35.54].
Put back together, the tip lands on the ground at 271.18 from the pternion. Converting the tip
from the ball instead would move it by its base's offset (36.41 across, 4.33 along). The woman:
`L` = 136.93, φ = 27.27°; the `mtp` `t` = −0.026258, offset [−33.29, −1.85]; the `tip` `t` =
0.443244, offset [0, 31.29]. **Since section 12 (build item 24b) the `mtp` stands at its joint**,
`u` = `BL`: Δ`u` = 0, `t` = 0, offset [−36.41, 0]; its tip Δ`u` = 70.24, `t` = 0.403661 (`t`·`L` =
61.75), offset [0, 33.47]; the woman: the `mtp` offset [−33.29, 0]; the tip Δ`u` = 64.24, `t` =
0.416986 (`t`·`L` = 57.10), offset [0, 29.44] (the emitted nodes of the median two, read from the
code; `t` from the built bone's unrounded `L` and pitch). The example above is the conversion as
built before. Names:
`foot_l.<word>.<word>` (`planum::emit` names a node by its parent's bone, the digit or feature, and
the joint or point; each word ASCII letters, digits, `_` or `-`).
- **`w` = 0 for every node**, the ground plane of the frame's heel, ball and toe: the engine's
  convention, not sourced (as the thumb's depth 0). The joints' heights are not filed (request 9).
- **The pternion** (`foot_l.heel.pternion`, an `Extreme` backward, `[−1, 0, 0]` in (`u`, `v`, `w`)):
  (0, 0, 0). From the corpus frame.
- **The ball's medial point** (`foot_l.ball.medial`, an `Extreme` toward `+v`): (`BL`, +`B`/2, 0) =
  (200.93, 50.93; 182.05, 46.36). Along: the corpus (`BL`). **Across: the engine's own**: the ball's
  breadth centred on the foot's axis, because the sole's ball station is (`homo.rs`: `sole_l`'s
  `ball` station, half breadth `B`/2 on the bone), as the knuckle row is centred on the hand bone
  (part 10, reading (b), of "The thumb, placed"). No row places the foot's axis across the ball.
- **The ball's lateral point** (`foot_l.ball.lateral`, an `Extreme` toward `−v`): (`BL` − `d`,
  −`B`/2, 0). **The drop `d` is derived** from Parham's rows as the ball line's slope, kept on the
  person's breadth: `d` = `B` × (24 − 27)/26 = `B` × (19.67 − 16.66)/10.09 = 0.298315 `B` =
  **30.39**; `B` × (17.75 − 14.92)/9.14 = 0.309628 `B` = **28.71**, so the lateral point lies at
  **170.55; 153.34**, and the ball line runs at **16.61°; 17.20°** behind the square across. The
  slope, not Parham's lengths, is carried because the medial point is the corpus's (`BL`/`FL` is
  0.741 in ANSUR II, 0.730 in Parham's sample, A10): scaling 27 by `FL` instead would mix the two
  samples' ball places. **A check from the same sample:** if the diagonal breadth (18) is the
  distance between the two ball points and the horizontal (26) its square-across part, their
  along-difference is √(10.54² − 10.09²) = 3.05; √(9.50² − 9.14²) = 2.59 cm, against 24 − 27 =
  3.01; 2.83: the men's agree to 0.04, the women's differ by 0.24 (that reading of 18 is the
  engine's; its definition is not filed, request 8).

*3. Each toe's base (`mtp`).* **Not derivable from what is filed: needs each toe's breadth at its
base, or the metatarsal heads' places across and along** (request 9). The stand-in is **the
engine's own**, every input filed or the corpus's: the five bases lie on the ball line from the
medial point to the lateral, each at the middle of its share of `B`, the shares filling `B`
exactly. **The shares:** Parham's first-to-third toe breadth (33) as a share of his horizontal ball
breadth, `W` = 7.19/10.09 = 0.712587; 6.44/9.14 = 0.704595 (read as the span of toes 1 to 3, a
reading, request 8), split 0.40 : 0.30 : 0.30 (section 6's split, the engine's own); the rest, 1 −
`W`, split 0.8 : 0.7 for toes 4 and 5 (section 6's ratio, the engine's own). Shares of `B`:
0.285035, 0.213776, 0.213776, 0.153287, 0.134126; 0.281838, 0.211379, 0.211379, 0.157549,
0.137856. **Section 6's own breadths are withdrawn**: toes 4 and 5 at 0.8 and 0.7 of toe 3's sum
with the first three to 1.45 `W` = 1.033 `B`; 1.022 `B` when `W` is scaled by `B` as here
(section 6 named no scale for a breadth; scaled by `s_f`, part 5, it is 104.87; 94.33 on the median
two, still wider than their ball). With `c` the base's distance from the medial point in shares of `B`
(the shares before it plus half its own): across `v` = `B`(1/2 − `c`), along `u` = `BL` − `d c`.

| Node | `c` | Along `u` (man; woman) | Across `v` (man; woman) | Breadth (its share × `B`) |
|---|---|---|---|---|
| `foot_l.hallux.mtp` | 0.142518; 0.140919 | 196.60; 178.01 | 36.41; 33.29 | 29.03; 26.13 |
| `foot_l.toe_2.mtp` | 0.391923; 0.387528 | 189.03; 170.93 | 11.01; 10.43 | 21.77; 19.60 |
| `foot_l.toe_3.mtp` | 0.605699; 0.598906 | 182.53; 164.86 | −10.77; −9.17 | 21.77; 19.60 |
| `foot_l.toe_4.mtp` | 0.789231; 0.783370 | 176.95; 159.56 | −29.46; −26.27 | 15.61; 14.61 |
| `foot_l.toe_5.mtp` | 0.932937; 0.931073 | 172.59; 155.32 | −44.10; −39.97 | 13.66; 12.78 |

(The joints moved off the ball line: "The toes' joints and the fingers' distal joints", part 3,
below; the along above is kept there as each `mtp`'s `ball_line_along`.)

The foot's axis then passes between toes 2 and 3. **What the straight ball line does:** it puts
toe 2's base 7.58; 7.08 behind the hallux's. Whether the heads lie on a line or toe 2's stands
forward of the first is not filed (request 9). One consequence is listed, not refused: from the
base, toe 2 (77.58; 70.16) is longer than the hallux (74.57; 68.29), and it is so **on all 4,476
bodies of the grid** (a property of the shares), where Alabi's crease lengths (non-commercial, a
comparison, never a source) put the hallux 12.7; 12.4 longer than toe 2 from their creases. A
crease is not a joint, so the two are not the same quantity. **The comparison shows a pattern, not
only that swap:** our base-to-tip length minus Alabi's tip-to-crease length is **24.9, 40.7, 44.2,
39.0, 27.8; 22.6, 36.9, 41.9, 37.5, 27.6** for toes 1 to 5. The crease-to-joint distance should be
of one size across the toes; toes 2 to 4 stand 10 to 19 mm apart from toes 1 and 5, as if their
bases lay that much too far back, which is what a straight line between the first and fifth heads
gives if the middle metatarsal heads lie forward of it (request 9 asks exactly this). **So the free
length (`free`) of toes 2 to 4, and their bases' along place, rest on the stand-in** (the straight
ball line), and are labelled so on their nodes; the comparison is recorded on the five `tip` nodes
and decides nothing.

*4. Tips, and the direction at rest.* **The hallux's tip** (`foot_l.hallux.tip`, an `Extreme`
forward): `u` = `FL` = 271.18; 246.29, **assuming the hallux is the longest toe** (A4; Parham's
Table 9 gives 88.1%; 92.6% of right feet; a foot whose second toe is longer is not modelled in the
baseline form, part 8).
**Toes 2 to 5** (`foot_l.toe_k.tip`): `u` = `FL` × `T_k`/`T_1`, Seal's shares, **B10's reading**
(heel-to-tip lengths taken along the foot's axis): 0.983139, 0.948119, 0.890618, 0.821012;
0.978873, 0.947418, 0.892958, 0.823005, giving **266.61, 257.11, 241.52, 222.64; 241.09, 233.34,
219.93, 202.70**. **Across: each tip at its base's across**, the toes straight and parallel to the
foot's axis at rest: **the engine's own, unresolved, item `fabrica.12.toe_pose`** (section 11's rule:
no source range). No filed measurement gives a toe's direction against the foot's axis: the hallux
valgus angle (Matsumoto, part 1) is the toe against its own metatarsal, and the metatarsal's angle
to the foot's axis is not filed (R10-A gives the first and second metatarsals' angle, both sexes pooled, 8.6 ± 2.6
degrees, and not the second's to the axis); the toe-line classifier of R10-A S8 is a threshold, not a
measured angle. **The toe line that follows**, hallux tip to fifth tip: 31.08°; 30.76° behind the
square across (derived from the table, not measured).

**Reading (o), the rod compass's straight distance.** Seal's rows are distances from the pternion;
whether each was taken along the foot's axis or straight to the tip is not in what B10 files
(request 7). Read straight, and read so for every toe, the hallux's tip at (`FL`, 36.41; 33.29) is
√(`FL`² + `v1`²) = 273.61; 248.53 from the pternion, so the fifth's straight distance is that times
0.821012; 0.823005, 224.64; 204.54, and its along place √(224.64² − 44.10²) = **220.27**;
**200.60** (with the bases' across, the engine's own). Against Parham's own heel to the fifth tip,
scaled by `FL`, 21.72/26.96 `FL` = **218.47**; 19.57/24.38 `FL` = **197.70**, that lies **1.80;
2.90 ahead**, where B10's reading lies 4.17; 5.00 ahead. (An earlier figure here, 218.23; 198.72,
"within 0.24; 1.02", took the hallux's straight distance as `FL` and only the fifth's as straight:
a mixed reading, withdrawn, and with it the claim that the comparison is evidence for the straight
reading.) **The comparison cannot decide between the readings:** with Seal's left-foot shares
(T5/T1 0.8137; 0.8102 against the right's 0.8210; 0.8230) B10's reading puts the fifth at 220.65;
199.54 and reading (o) at 218.22; 197.35, so Seal's own two feet move the fifth by 2.0; 3.2, the
size of the gap between the two readings (2.4; 2.1), before any difference between the samples
(Rajasthan, 17 to 26, against US recruits). **On the instrument:** an anthropometric rod compass
reads the separation of its two branches along its rod, so with the rod laid along the foot's axis,
as for foot length, the reading is the projection on that axis, which is B10's reading; reading (o)
needs the rod turned toward each toe. That is a reading of the instrument, not of Seal's methods,
so request 7 stays. **B10's reading is coded** (one
sample's shares, as section 12 already took them); Parham's fifth is a "compared against" record on
`foot_l.toe_5.tip` (public domain; it could be a source, and is not, so that the four tips are one
sample's line); request 7 decides.

*5. Heights.* Scaled by `s_f` = `FL` over Parham's foot length (25): 1.005851; 1.010221 (section 6's
choice). **The hallux's** (Parham 9) on `foot_l.hallux.mtp`: 0.081602; 0.079573 of `FL` = **22.13;
19.60**. **The greatest toe height** (10) on `foot_l.toe_2.mtp`: 0.094585; 0.094340 of `FL` =
**25.65; 23.24**: the engine's reading that it is toe 2's (Table 9: the second toe is the highest on
65.5%; 72.9% of feet). **The ball's heights** on the ball's points: 8 on `ball.medial` (0.145030;
0.147252 of `FL` = 39.33; 36.27) and 11 on `ball.lateral` (0.108680; 0.110746 = 29.47; 27.28), each
read as the height at that point (a reading: where each is taken is not filed, request 8). Toes 3 to
5 carry no height (not filed); no toe carries a depth or section (owed, part 9).
(The heights moved: row 9 to `hallux.tip`, row 10 onto the chain's numbers as `greatest_height`:
"The toes' joints and the fingers' distal joints", part 4, below.)

*6. Nodes and numbers.* A chain `toes` (parent `foot_l.tail`, numbers only, twinned): digits
`hallux`, `toe_2`, `toe_3`, `toe_4`, `toe_5`, medial to lateral, each with joints `mtp` (a `Place`
with a ray up, `[0, 0, 1]` in (`u`, `v`, `w`)) and `tip` (an `Extreme` along the toe, `[1, 0, 0]`).
Two features on `foot_l.tail`, numbers only, twinned: `heel` (`pternion`) and `ball` (`medial`,
`lateral`). **Left out, owed by item `fabrica.12.toe_joints`:** the interphalangeal joints (each toe's
`ip`, or `pip` and `dip`) and the nails. The fingers' nail rule is defined on the distal link, which
for a toe is not filed, and a share of the whole toe would be a new guess with no basis. A node
without numbers is not made. **Counts:** 13 a foot, 26 a person; with the 463 of "The thumb,
placed", 489, under the ceiling of 1,024 (the nodes view still lists at most 256).

| Node | Numbers it carries (source) |
|---|---|
| `foot_l.hallux.mtp` (first of the chain: the chain's numbers first) | chain: `foot_length`, `ball_length`, `ball_breadth` (corpus), `scale` `s_f` (corpus over filed), `foot_length_filed` 0.2696; 0.2438, `ball_breadth_filed` 0.1009; 0.0914, `toe_breadth_13` (`W` × `B`, filed share) and `toe_breadth_13_filed` 0.0719; 0.0644 (filed); own: `along`, `across`, `share`, `breadth` (owed range: `fabrica.12.toe_sections`), `turn` 0 (degrees, unresolved: `fabrica.12.toe_pose`); `height` and `height_filed` 0.0220; 0.0194 (filed, Parham 9) |
| `foot_l.toe_k.mtp`, k 2 to 5 | `along`, `across`, `share`, `breadth`, `turn` as the hallux's; toe 2 also `height` and `height_filed` 0.0255; 0.0230 (filed, Parham 10, the engine's reading of which toe) |
| `foot_l.hallux.tip` | `tip_from_heel` (corpus `foot_length`, under A4), `free` (`tip` − `mtp` along, derived; owed range: `fabrica.12.toe_joints`); compared against: Alabi's crease length |
| `foot_l.toe_k.tip`, k 2 to 5 | `tip_from_heel` (filed, Seal's share × `FL`), `share` `T_k`/`T_1` (filed), `tip_filed` and `hallux_filed` (Seal's cm), `free` (derived; owed as the hallux's; for toes 2 to 4 labelled as resting on the straight ball line's stand-in, part 3, whose Alabi pattern puts them 10 to 19 mm apart from toes 1 and 5; since build item 24b labelled as resting on the arcs with the stand-in's across: "The toes' joints and the fingers' distal joints", part 4, below); toe 5 also compared against Parham 28 (part 4); every one compared against Alabi |
| `foot_l.heel.pternion` | `ankle_along` 0.245 (the corpus's `ANKLE_ALONG_FOOT`, its own estimate from one survey) |
| `foot_l.ball.medial` | `along` (corpus `BL`), `across` (own), `height`, `height_filed` 0.0391; 0.0359 (filed, Parham 8) |
| `foot_l.ball.lateral` | `along` (derived), `drop` `d` (derived, part 2), `outside_ball_filed` 0.1666; 0.1492, `ball_length_filed` 0.1967; 0.1775 (filed), `across` (own), `height`, `height_filed` 0.0293; 0.0270 (filed, Parham 11) |

(The `mtp` nodes' numbers and the two toe heights changed with build item 24b: "The toes' joints
and the fingers' distal joints", part 4, below.)

Every Seal number carries its sample (B10 is in `SAMPLED_FILES`): `seal-2025`, Rajasthan, men 128,
women 77, ages 17 to 26, measured means, licence unclear and used. Parham's carry `parham-1992`,
US Army recruits, Fort Jackson 1985, men 293, women 491, ages not given, measured means, public
domain (decision below: A10 joins `SAMPLED_FILES`). Alabi's records are comparisons and feed no
value.

*7. Relations, refused by name* (`PlanRefused::Foot(Relation{digit, relation, ..})`, as the
hand's). A relation made of shares holds on every body if it holds on one; the rest were computed
over the grid.
- "the hallux the longest" (A4): every `T_k`/`T_1` < 1 for k from 2 to 5 (shares).
- "tips in order": the tips' `u` fall strictly from toe 1 to toe 5 (shares; the least step is the
  first, 4.57; 5.20).
- "each tip ahead of its base": `free` > 0. Least over the grid **39.61; 39.34** (always toe 5);
  the median two 50.05; 47.38.
- "the fifth's tip ahead of the lateral ball point": 52.09; 49.35, over the grid at least **41.32;
  41.07**.
- "the ball line falls back to the lateral side": `d` > 0 (a share of `B`: 0.298315; 0.309628).
- "the lateral ball point ahead of the pternion": `BL` − `d` > 0 (170.55; 153.34). Over the grid
  `BL`/`FL` lies in 0.7321 to 0.7510, `B`/`FL` in 0.3293 to 0.4393 and `FL` − `BL` is at least
  50.31, so `FL` ≥ 50.31/(1 − 0.7321) = 187.8 and `BL` − `d` ≥ `FL`(0.7321 − 0.309628 × 0.4393) ≥
  111.9 on every body (a bound from the grid's ranges, both sexes together).
- "the shares fill the ball": the five shares sum to 1 within 1e-12 (a construction check, with "the
  hallux's tip at `FL`" and "the medial point at `BL`").
- "the toes below the ball": each toe height under the ball's (22.0 < 25.5 < 39.1; 19.4 < 23.0 <
  35.9 cm × 10 in Parham's units, shares).
- None asks a tip to lie within the ball's breadth across: the tips sit at their bases' across.

*8. Source ranges* (section 11's rule). On the share each default is computed from, so a person's
range is the share range times their own `FL` (a length or height) or `B` (a breadth).

| Number | Default (share) | Source range (man; woman) |
|---|---|---|
| tips 2 to 5, `T_k`/`T_1` | part 4 | a human range of Seal's sample (the numerator's mean ± 3 SD over the hallux's mean, every printed mean and SD widened by its half digit, 0.005 cm, as F5 and F6 widen them): [0.83942, 1), [0.80052, 1), [0.74044, 1), [0.69030, 0.95178]; [0.77353, 1), [0.73785, 1), [0.68482, 1), [0.62474, 1). **Each end above 1 is cut at 1**, open, by "the hallux the longest" (uncut: 1.12692, 1.09578, 1.04086; 1.18432, 1.15708, 1.10120, 1.02137). The rule ignores that a toe's length follows its hallux's, so these are wide |
| hallux height | 0.081602; 0.079573 of `FL` | [0.057482, 0.105732]; [0.054132, 0.105026] (9 over 25) |
| greatest toe height | 0.094585; 0.094340 | [0.064899, 0.124281]; [0.066434, 0.122256] (10 over 25) |
| ball height | 0.145030; 0.147252 | [0.113110, 0.176962]; [0.116875, 0.177641] (8 over 25) |
| outside ball height | 0.108680; 0.110746 | [0.076766, 0.140605]; [0.081608, 0.139897] (11 over 25) |
| `toe_breadth_13`, `W` of `B` | 0.712587; 0.704595 | [0.552749, 0.872583]; [0.560962, 0.848385] (33 over 26) |
| `d`, the ball line's slope | 0.298315; 0.309628 of `B` | not sourced: a difference of rows whose covariance is not printed |
| every `across`, `share`, `breadth`, `turn`, `w`, the medial point's across | the engine's own | not sourced: no row gives them (`turn`: unresolved) |
| the hallux's tip | `FL` | the corpus's own range |

The widening is section 11's (F5, F6): each printed mean and each printed SD moves by half its last
digit, the way that widens the range, the denominator's mean the other way. Against a first draft
that widened the means only, the ends move by at most 0.0007, and by 0.0016 on `toe_breadth_13`
(its three SDs over a breadth near 10). **The cut at 1 is assumption A4's limit, not a bound of
Seal's sample.** It follows section 11's rule (a range end that breaks a validity relation is cut),
and the relation it serves is A4, which a filed source contradicts for a minority: Parham's Table 9
(A10) puts the second toe longest on **11.9%; 7.1%** of right feet. The cut therefore excludes those
feet, about one in eight men and one in fourteen women; it does not say such feet are outside the
sample. **At exactly 1 the relation wins:** "the
hallux the longest" is strict (`T_k`/`T_1` < 1), so a share of exactly 1 is refused, and the cut end
is open, written `1)`. **The cut is the baseline form's**, not a refusal for ever: a longer second toe
is a population or style number for later (a named set of numbers at the same nodes), which would
drop A4 and its relation for that set.

*9. What section 7 says of the toes, checked.* Its row is corrected: breadths 29.0 to 13.7; 26.1 to
12.8 (the engine's own shares, part 3), heights 22.1 and 25.6; 19.6 and 23.2 for toes 1 and 2 only.
A toe is a rod of least size its smaller of breadth and height. **At the default grid** (rod 22.6;
about 21.2) none is admitted (the hallux 22.1; 19.6). **At the ceiling** (rod 18.1; about 17.0) the
hallux (22.1; 19.6) and toe 2 (21.8; 19.6) are; toe 3's breadth passes (21.8; 19.6) but its height is
not filed, so it is not admitted; toes 4 and 5 (15.6, 13.7; 14.6, 12.8) are not. **A study foot**
(about 3.4 mm, rod 4.8) admits all five by breadth, shaped at least size over 4 (3.4; 3.2 mm for
toe 5), once toes 3 to 5 have heights. **Owed by named item:** the toes' sections and thickness
(`fabrica.12.toe_sections`: no toe's depth or breadth is filed beyond 9, 10 and 33, request 10); the
interphalangeal joints and nails (`fabrica.12.toe_joints`, request 9); the arch, which is the
foot's (`fabrica.12.arch`: Parham's plantar and dorsal arch heights, 7 and 6, are filed and not read
here; a text item for the sole's sections). Build item 25 (toes in the study foot's field) waits on
the first.

*10. Rig (build item 27).* One bone a foot, `toes_l`, its hinge on the ball line through the five
`mtp` nodes (collinear by construction), the engine's own. Its height above the ground is not filed
(request 9); item 27 states the one it takes, labelled.
(The joints moved, and the hinge's line and height: "The toes' joints and the fingers' distal
joints", part 7, below.)

**Decisions, as taken by the lead (2026-12-08)** (after review 16; each that is the engine's own
stays labelled so on its numbers):
- (a) The ball centred on the foot's axis (part 2), as the hand's knuckle row: **yes, the engine's
  own.**
- (b) The ball line carried as Parham's slope on the person's `B`, not Parham's lengths on `FL`:
  **yes.**
- (c) The bases on a straight ball line, at the middle of shares from section 6's split of `W` with
  the rest to toes 4 and 5: **yes, as a labelled stand-in until request 9 is answered**, with the
  Alabi pattern of part 3 recorded (toes 2 to 4 10 to 19 mm apart from toes 1 and 5) and the free
  length of toes 2 to 4 labelled as resting on it; toe 2 is then longer from its base than the
  hallux on every body.
- (d) **B10's reading of Seal's rows is coded**, not reading (o); Parham's fifth is a comparison,
  not a source (part 4: the comparison cannot decide; the rod compass favours B10's reading).
- (e) The toes parallel to the foot's axis at rest: **yes, unresolved**, under
  `fabrica.12.toe_pose`.
- (f) **Every node at `w` = 0**; joints' heights not given (request 9).
- (g) **Heights scaled by `FL`**, not by `ball_of_foot_circumference`; the greatest toe height on
  toe 2.
- (h) **Interphalangeal joints and nails left out**, owed by `fabrica.12.toe_joints`, not estimated.
- (i) **Research file A10 joins the files whose filed numbers must carry a sample**
  (`vinculum::SAMPLED_FILES`); Parham's numbers carry the id `A10-foot-dimensions.section1` and the
  sample of part 6.
- (j) **The names as proposed:** digits `hallux`, `toe_2` to `toe_5`, joint words `mtp`, `tip`;
  features `heel` and `ball` (section 6's `base` is not a kind the plan takes).
- The cut at 1 (part 8) is the baseline form's: a longer second toe, about one foot in ten, is a
  population or style number for later, not refused for ever.

**What research file B11 gives the toes and the fingers** (2026-12-09; the lead's reading by
hand, not reviewed; nothing here changes a built number). Millimetres, the median man.

- *Request 8, answered.* Parham's lengths are read on a foot box's scale with **the foot's medial
  side parallel to the box**: they are projections on the line of the medial border (the heel
  and the first ball point), not on a heel-to-second-toe axis, and the report's "long axis of
  the foot" is never defined. Variable 18 joins the same two protrusions that 24 and 27 measure
  to. His heights (8, 11) are taken on the skin of the dorsum over the protrusions, not at the
  joints' centres. "The toes, placed" reads his lengths along the foot bone's axis: what the
  medial border's line is in the engine's frame, and what the difference moves, is owed to that
  text (parts 2, 3 and 5).
- *Request 7, not settled:* Seal 2025 says only "the longest distance" from the heel point to
  each toe's point, by a rod compass; neither reading of part 4 is confirmed. `Unresolved` stays.
- *Request 9, in part: the bases stand too far back to be joints.* The built `mtp` nodes stand
  196.7, 189.1, 182.6, 177.0 and 172.6 in front of the pternion, hallux to toe 5, on the straight
  ball line (the stand-in of part 3), and each tip 74.5, 77.6, 74.6, 64.6 and 50.1 beyond its
  base. Two measured sources say otherwise. *Where the metatarsal heads stand* (Domínguez-
  Maldonado and others 2014, CC BY, standing radiographs, 97 men's and 72 women's feet, adults
  over 20): against the second's, the first head +0.58; +1.43, the third −4.87; −3.87, the
  fourth −12.33; −9.60, the fifth −21.93; −17.88 (arcs about a point near the tarsus, not
  straight projections). Built, against toe 2's base: +7.6, −6.5, −12.1, −16.5: the hallux's
  base stands 7 too far forward of the second's, or the second's 7 too far back, and the fifth's
  5 too far forward. *How long the toes' bones are* (Patil and others 2017, licence unclear and
  labelled so, seated radiographs of 33 Indian men, magnification not corrected, bones between
  the middles of their joint surfaces): the phalanges of each toe sum to 50.5, 44.3, 40.6, 36.0
  and 32.3. Against the built 74.5 to 50.1 from base to tip that leaves 24, 33, 34, 29 and 18
  for the pulp beyond the bone, the sample's smaller feet, the toes' curl and the base itself.
  The first three cannot make up 30: **the `mtp` nodes are points of the ball line, behind the
  metatarsophalangeal joints' lines (the joint surfaces) by something like 10 to 25, most at toes 2 to
  4; against the joints' centres of turning, a head's radius of 8 to 10 further back, by about 0
  to 5 at the hallux, 8 to 14 at toes 2 and 3, 5 at toe 4 and nothing at toe 5 (review 19)**
  (which the first
  foot picture's check also read as toes too long from their bases). Owed as text, then review:
  the joints placed from each tip back by the toe's bones, the heads' stagger from the measured
  parabola, and what Parham's protrusion is against the joint; the joints' height stays not
  found. Until then the nodes' name says more than they are.
  (Written: "The toes' joints and the fingers' distal joints", below, for review.)
- *Request 10, not found:* each toe's breadth and height and its direction at rest.
  `fabrica.12.toe_sections` and `fabrica.12.toe_pose` stay as they are.
- *Request 11, answered from Greiner's own definitions:* his DIP point is the **palmar flexion
  crease** carried to the finger's two edges (the most proximal crease where there are several),
  his fingertip the most distal point of the hand's silhouette (the pulp, and the nail where it
  passes it), and a link runs along the line through a finger's tip and base points. So a
  distal link starts at or behind the joint line and ends beyond the bone, which is why it runs
  5 to 8 longer than a radiographic length (`fabrica.6.distal`). No source gives the size of
  either effect, and none has both lengths on one sample. The fingers' `dip` and `tip` stay his
  surface link points, as section 6 says; build item 27 must not hinge a distal bone on `dip`
  as if it were the joint's centre without a rule for the difference, which is still owed.
  (Written: "The toes' joints and the fingers' distal joints", part 6, below, for review.)

**Requests to the research side** (from sections 11 and 12, 2026-12-07; nothing waits on them but
what each names):

1. Withdrawn: Greiner 1991's joint circumferences (dimensions 5, 14, 16, 26, 28, 38, 40, 50, 52)
   are typed in A9, by sex with SDs ("The thumb, placed", part 11).
2. Greiner 1991's index-finger page read: whether its distal link is printed as the middle
   finger's (2.84; 2.55) by a duplicated page, and its true value (item 23 derives 2.49; 2.26 until
   then).
3. Young 1988's #44 (ear length above the tragion): read along the ear or vertically (P11).
4. The first carpometacarpal joint's centre in the hand's frame (across from the third
   metacarpal's axis, along from the wrist crease, and its depth toward the palm), by sex, from an
   open measured source: "The thumb, placed" stands landmark 41 in for it until then.
5. Greiner 1991's definitions read from pp. 19 to 29: landmarks 40 and 41 (and which ends the
   thumb's metacarpal link joins: this decides between the straight chain the engine codes and the
   bent chain of B10's wording, "The thumb, placed", part 1), whether dimension 3 (tip to wrist
   crease) is one straight line, dimension 1 (thumb length, 6.97; 6.35) and its base landmark, and
   dimensions 62 (hand breadth, digitizer), 67 (wrist to index finger) and 68 (wrist to thumbtip,
   12.45; 11.77): if dimension 68 is a straight distance from a named wrist point to the thumb's tip
   in the photographed pose, it places the thumb across, which no row does now (as the rows stand it
   is inconclusive, part 13).
6. Greiner 1991's finger joint circumferences (dimensions 5, 14, 16, 26, 28, 38, 40, 50, 52):
   whether they were measured or predicted by regression (research file R10-D, section D3: "finger
   circumferences (those were predicted by regression, so not correlated)"), and if predicted, how:
   the regression's form, its predictors, its standard error (or R²) and the subsample it was fitted
   on. And the definitions of a joint's breadth and of its circumference (dimensions 4 and 5, 13 to
   16, 25 to 28, 37 to 40, 49 to 52): the instrument, the hand's posture, and whether the breadth and
   the tape are taken over the same line at the joint. It decides whether the depths' source ranges
   are attached ("The fingers' thickness, derived", part 5) and whether the woman's middle PIP,
   deeper than broad on the means, is a finger's shape, two conventions, or the regression model's
   (part 2).
7. Seal 2025's method for the heel-to-toe-tip lengths (Eur J Anat 29(2):181–191, its methods
   section): whether each was taken straight from the pternion to the tip or projected on the
   foot's axis, and which axis. It decides between B10's reading and reading (o) of "The toes,
   placed", part 4 (the fifth tip 220.27 against 222.64 on the median man).
8. Parham 1992's definitions from Chapter III for variables 6 to 11, 18, 24, 26, 27, 28 and 33:
   where along and across each height is taken; the landmarks of the first-to-third toe breadth
   (33: across toes 1 to 3 at their bases, or elsewhere); whether the lengths are projected on the
   foot's axis and which axis; whether the diagonal breadth (18) joins the two ball points that 24
   and 27 measure to. Each decides a reading of "The toes, placed" (parts 2, 3 and 5).
9. The forefoot's skeleton in an open measured source, by sex: each toe's phalanx lengths (or its
   interphalangeal joints' places from the MTP joint), the metatarsal heads' places along and
   across the foot (whether toe 2's head stands forward of the first's), and the MTP joints'
   centres' height above the floor standing. It decides the bases' stand-in (part 3), the
   interphalangeal joints and nails (`fabrica.12.toe_joints`) and the toes bone's hinge (part 10).
10. Each toe's breadth and height at its base and at its interphalangeal joints, standing (B10:
   "Not found"), for the toes' sections (`fabrica.12.toe_sections`); and each toe's direction at
   rest standing against the foot's axis, weight-bearing (`fabrica.12.toe_pose`; the hallux valgus
   angle is against the metatarsal, part 4).
11. Why Greiner 1991's distal links are longer than radiographic DIP-to-fingertip lengths
   (`fabrica.6.distal`; section 6, "Nodes"). On the man, as printed against research file A6's
   Table A6-3 (Buryanov and Kotiuk 2010: distal phalanx plus the soft tissue beyond it, sexes
   pooled, unscaled; non-commercial, a comparison only): index 24.9 (derived) against 19.66,
   middle 28.4 against 21.35, ring 29.6 against 21.25, little 27.3 against 19.69 mm, **5.24, 7.05,
   8.35 and 7.61 longer**, while his middle links lie within 1.35 of theirs (22.6, 26.4, 24.3, 17.5
   against 22.38, 26.33, 25.65, 18.11); on the woman 2.94, 4.15, 4.85 and 4.01 longer. Where is
   Greiner's landmark for the DIP's centre (on the back of the finger, at the crease, at the
   condyles' middle), where is his fingertip (the pulp's farthest point in the flat hand, or the
   nail's end), and how were the photographs' points placed (pp. 19 to 29)? Does an open source
   give both a surface link and a radiographic length on one sample? It decides whether a finger's
   `dip` and `tip` stay Greiner's link points or are moved, and what build item 27 hinges a distal
   bone on.
12. The depth of the outer and the inner canthus against the corneal apex (or against the point
   of the lateral orbital rim a Hertel exophthalmometer rests on), by sex, measured, from an open
   source usable commercially; best on one sample with its Hertel values. It decides the eye's
   `back` and so the split of P5's sum into `set` and `back` ("The orbit, placed", OR2 4 and OR3).
13. The supraorbital rim's place (or the brow's lower margin, on the skin) above and in front of
   the corneal apex or the sellion, by sex, measured, usable commercially (Gao 2025 is
   non-commercial). It decides the brow's depth and height (F11, F12, P14).
14. The bony orbit's aperture (height and breadth), and in the Frankfurt plane the height of the
   pupil or the outer canthus above the orbitale and the corneal apex's depth against the
   infraorbital rim, by sex, measured. It gives `drop` a measured check apart from Young and sizes
   the orbit's form (section 9, items 15 and 19).
15. A measured (not design) height of the sellion above the outer canthus or the pupil, head in
   the Frankfurt plane, by sex, with women. It decides F3 apart from Young 1988 and is the
   measured reference the head-height gauge lacks for the sellion ("The head-height gauge", HG6).
16. ANSUR II's definitions and postures for eye height, sitting (which landmark: the
   ectocanthus?), tragion to top of head, menton–sellion length and sitting height, and whether
   the head was held in the Frankfurt plane for each. The source is the one the library already
   cites for ANSUR II: Gordon and others 2014, *2012 Anthropometric Survey of U.S. Army Personnel:
   Methods and Summary Statistics*, NATICK/TR-15/007 (research file A1, `A1-segment-lengths.md`,
   cited there with page numbers); its measurement descriptions answer this directly. It decides
   whether the gauge's H3 is held or stays a reference, and A6; conclusions (1) to (3) of "The
   head-height gauge" all rest on it.
17. A measured adult vertex-to-menton height (head height), by sex, head in the Frankfurt plane,
   from an open source usable commercially (Snyder 1977 has boys of 17 at most and no women of
   that age). It is the measured reference for the menton's height in the gauge's H4.
   **Requests 7 to 17 were answered on 2026-12-09 by research file B11**
   (`docs/research/library/B11-eye-height-sellion-orbit-toes-fingers.md`): 16, 17, 8 and 11 in
   full, 15, 13, 14, 9 and 7 in part, 12 and 10 not found. Section 11, "What research file B11
   decides", reads 15 to 17; section 12, "What research file B11 gives the toes and the fingers", reads 7 to 11.
18. Kennedy 1986 (AAMRL-TR-85-062): tragion to top of head for the two men's samples (1965 and
   1967) and the women's (1968), mean and SD, so that his sellion above the ectocanthus (8.2 and
   12.0) and his glabella above the sellion (16.2 and 14.8) can be made shares of the dimension
   the engine scales them by; whether the two men's samples took the ectocanthus and the sellion
   by the same instrument and posture (their ectocanthus to top of head differs by 5.0, their
   sellion to top of head by 1.2); and any measured sellion height for women, in any survey
   usable commercially. It decides K2's and K3's ranges ("Item (f) on B11").
19. Celebi and others 2013 (The Scientific World Journal 2013:806203) and Legan and Burstone
   1980, whose analysis it uses: how the horizontal plane is constructed and how it lies against
   the Frankfurt horizontal (the mean angle between sella to nasion and Frankfurt, with an SD,
   from a source usable commercially); the definitions of Ls, Li, the mentolabial sulcus's
   point and Pg′ (the most forward point of each lip, or the vermilion's border); whether the
   lengths are corrected for the radiograph's enlargement; and the paper's vertical rows by
   sex (the glabella to the subnasale, the subnasale to the soft menton or pogonion, the
   lips' lengths), to say why the men's convexity angle (13.6) and their two distances
   (5.2 and −1.9) do not make one angle on our heights. It decides the frame of "The chin
   against Celebi" and assumption M0 of "The lips in depth".
   **Answered 2026-12-09 by research file B12** (the frame, the landmarks as quoted second-hand,
   the magnification stated and its correction not; no heights in the paper): "What research
   file B12 gives the chin and the lips".

**The toes' joints and the fingers' distal joints (text item `fabrica.12.toe_joints`, its
metatarsophalangeal part; and the rule build item 27 is owed, `fabrica.6.distal`)** (2026-12-10;
written for review before any code). **Build item 24b: built (`61bcac24`), reviewed
(`C:/lv/lanes/rev-digiti/2/REPORT.md`: merge after fixes), fixed; the fix round not
re-reviewed.** **Reviewed twice** (`C:/lv/lanes/rev-digiti/1/REPORT.md`,
ten findings, "fix first"; `C:/lv/lanes/rev-digiti/1/round2.md`, verdict "build 24b from it");
**round 2's five fixes made after it and checked by the lead from the diff** (R0's two
observations, each said to decide nothing, and the conclusion resting on the unfiled
definitions alone; the scale of toe 2's lead; 24b's unit and its seed; 24a written in full when
request 23 is answered). Round 1's fixes, checked in round 2 (2026-12-10): the arcs'
reading is the rule for toes 2 to 4 and round 1's shares are kept only as a comparison (finding
1); Parham's medial border is sized as reading R0 and not corrected, with build item 24a blocked
on a new request (finding 2); 24b's seeds and the two tests it changes are named (finding 3);
findings 4 to 10; and the lead's answers to round 1's five questions (part 12). Written here for
the reason "The toes, placed" is: every number is a corpus dimension, a row of a filed source,
derived from them with the arithmetic shown, or the engine's own, labelled. It moves the five
`mtp` nodes from the ball line to the metatarsophalangeal joints, says why the interphalangeal
joints are still not placed, and gives build item 27 its rule for the toes' hinge and for a
finger's distal hinge. Man; woman; millimetres unless said. The median two as "The toes, placed"
gives them: `FL` = 271.1774; 246.2919, `BL` = 200.9346; 182.0511, `B` = 101.8589; 92.7119, `d` =
0.298315 `B` = 30.3861; 0.309628 `B` = 28.7062. Every figure of parts 3, 7 and 8, on the median
two, the forty and review 4's grid of 4,476 bodies, was recounted in round 2 by a throwaway test,
std only, its bases, tips, drop and lateral point checked against the built `Foot::of` to 1e-6 on
the median two (`C:/lv/lanes/digiti/3/digiti3_probe.rs`, not committed).

*1. The facts.* **The toes' metatarsophalangeal (MTP) joints.**
- **Parham 1992** (A10 section 1; definitions quoted in B11 section 8, from Chapter II and III;
  public domain; men n 293, women n 491; measured means). Landmark 6, the first MTP protrusion:
  "the most medial aspect of the ball of the foot in the region of the first
  metatarsal-phalangeal joint as determined with the aid of a plain block. If maximum protrusion
  occurs over a wide surface, the midpoint where the block is in contact with the surface is
  selected for marking"; landmark 9, the fifth's, "the most lateral aspect of the ball of the
  foot in the region of the 5th metatarsal-phalangeal joint". Variables 24 and 27 are the heel to
  those two marks read on the foot box's scale, "the right foot is positioned so that its medial
  side is parallel to the side of the box, the heel touches the rear of the box": **projections
  on the line of the medial border** (B11's answer; R0 in part 3). Variables 8 and 11 are dorsal
  skin heights over the two marks; **9 is "the highest point on the dorsal surface of the distal
  phalanx of the 1st toe"** and **10 the highest phalangeal surface of the lesser toe that has
  one** (the toe recorded; what is filed prints no count by toe beyond Table 9: the second on
  65.5%; 72.9%). 33 is the greatest breadth from the hallux's medial border to
  the third toe's lateral border, square to a "long axis" the report never defines.
- **Domínguez-Maldonado and others 2014** (B11 section 9 (b); **CC BY**; Seville, 169 feet, 97
  men's and 72 women's, of 105 students whose number by sex is not filed, mean age 23.6 ± 2.7,
  none under 20; weight-bearing dorsoplantar radiographs; measured means with SDs). The method,
  quoted: "We use the intersection between the diaphyseal axis of MTT II and the transverse axis
  of the tarsus as point of rotation to project the tangent to the metatarsal heads on the axis of
  ray II"; a protrusion is "the distances between the arcs of circumference tangent to the most
  distal points of each metatarsal head and the most distal point of the head of MTT II". Each
  head's protrusion against the second's: I +0.58 ± 3.00; +1.43 ± 2.17, III −4.87 ± 1.73; −3.87 ±
  1.27, IV −12.33 ± 2.54; −9.60 ± 2.08, V −21.93 ± 3.55; −17.88 ± 2.65; and, from the abstract,
  **as percentages of ray II's length**: men +0.5, −3.77, −9.57, −17.05 %; women +1.27, −3.36,
  −8.34, −15.54 %. **These are radial differences of the heads' distal points about the pivot,
  not along differences of the joints' centres.** The percentages give ray II's length (part 3);
  what that length runs between is not defined in what B11 quotes, and the heads' places across
  are not filed.
- **Patil and others 2017** (B11 section 9 (a); **licence unclear, used and labelled so**;
  Indian adults, 33 men aged 21 to 36, 27 women aged 21 to 37; seated, foot flat on the
  cassette; magnification not corrected). Phalanges "from the middle of the articular surfaces
  both proximally and distally" (a distal phalanx has no distal articular surface: where its
  length ends is not in what B11 quotes). Sums of each toe's phalanges, hallux to toe 5: men
  28.0 + 22.5 = **50.5**, 26.3 + 11.1 + 6.9 = **44.3**, 24.6 + 9.7 + 6.3 = **40.6**, 22.8 + 7.6 +
  5.6 = **36.0**, 21.3 + 5.8 + 5.2 = **32.3**; women 25.8 + 20.8 = **46.6**, 24.2 + 9.3 + 6.9 =
  **40.4**, 22.6 + 7.4 + 6.3 = **36.3**, 20.9 + 5.8 + 5.3 = **32.0**, 19.3 + 5.1 + 4.4 = **28.8**.
  **No foot length and no stature are filed for the sample**, so its lengths have no scale to a
  person.
- Seal 2025 (the tips), Alabi 2016 (non-commercial, a comparison only) and Matsumoto 2022: as
  "The toes, placed", part 1.
- **Not filed anywhere:** the MTP joints' centres' height standing (B11 section 9 (c)); any
  head's radius; the heads' places across; the direction of ray II's axis against the foot's long
  axis; what "ray II length" runs between; any protrusion's place against its joint's centre;
  the soft tissue beyond any toe's distal phalanx; the toes' curl standing; **ANSUR II's own
  definitions of foot length, ball of foot length and foot breadth** (A6 and A10 section 2 file
  their values; A6 glosses ball of foot length "(heel to first metatarsal head)" and says the
  definitions are on each page of the report, and quotes none: along which line each is read,
  and where the heel is touched, are not filed; the corpus's `BL` is read in section 12 as
  Parham's 24's landmark, as its gauge text says); and where on the heel Parham's box's rear and
  side meet it.

**The fingers' distal interphalangeal (DIP) joints.**
- **Greiner 1991** (B11 section 11, pp. 9 to 12 and 23 to 27; public domain; the 1987–88 ANSUR
  survey, 1,003 men, 1,304 women; landmarks placed by an operator on a palm photograph and
  moved to the nearest edge of a collimated silhouette). Landmarks 25 to 32: "the projection of
  the distal interphalangeal joint crease" to the finger's radial and ulnar edges, **the most
  proximal crease** where there are several (where no crease shows, the point of the greatest
  breadth). The tip: "the most distal point" of the finger (on the silhouette: the pulp, and
  the nail where it passes it; B11's reading). A link is measured along the line through a
  finger's tip and base points, to "the center of the distal interphalangeal joint", which the
  report does not define (B11's inference: midway between the two edge points). His distal
  links, DIP breadths and circumferences are section 6's and A9's.
- **Rhee, Neumann and Lewis 2006** (research file R9-B2, source S2; ACM copyright, posted by an
  author; read in full by the research side; a modelling paper, not a measured sample). As filed,
  about **palm** creases: "Palm creases are skin flexion folds tied to the fascia beneath. Most
  lie near the centre of curvature of the head of the bone proximal to the joint", which the
  anatomy literature takes as the joint's mechanical centre. Their joint rule: the DIP and PIP of
  the fingers (and the thumb's IP and MCP) go "where the crease line crosses the finger's medial
  axis. If two creases are found near one joint, the joint is put at the lower one." **Two
  glosses are the engine's own:** that the palm creases' sentence holds for the finger creases
  too, and that "lower" means proximal. Their basis is a radiographic study (Bugbee and Botte
  1993) that is not filed. **No number is taken from it.**
- **Comparison only:** Buryanov and Kotiuk 2010 (A6 Table A6-3; CC BY-NC 4.0; 66 adults, sexes
  pooled, unscaled; interarticular lengths): Greiner's middle links lie within 1.35 of their
  middle phalanges on the man (22.6, 26.4, 24.3, 17.5 against 22.38, 26.33, 25.65, 18.11), his
  distal links 5.24, 7.05, 8.35, 7.61 beyond their distal phalanx with its soft tissue (request
  11).
- Research file A12: a finger joint's centre's depth below the dorsal skin, **not found**. A11
  section 3b: DIP flexion 0 to 70 or 80 degrees, a rating convention (US 38 CFR §4.71a, public
  domain), not a measured sample.
- **Not filed:** a crease's distance from its joint's line or centre on any sample (B11: no
  source has both lengths on one sample); the definitions of Greiner's PIP landmarks and of the
  thumb's landmark 15 (its `ip`): B11 quotes landmarks 25 to 32 only.

*2. The lead's reading of B11, checked against the file.* Where the reading of 2026-12-09
("What research file B11 gives the toes and the fingers", above) says more than B11 or other:
- (a) It gives the built `mtp` nodes as 196.7, 189.1, 182.6, 177.0 and 172.6 from the pternion.
  Built (`Foot::of`, the median man) and printed in "The toes, placed", part 3: **196.60,
  189.03, 182.53, 176.95, 172.59** (0.05 to 0.10 apart); toe 5 against toe 2's base is −16.44,
  not −16.5.
- (b) It compares Domínguez's protrusions with the built bases as if both were along the foot
  ("the hallux's base stands 7 too far forward of the second's ... the fifth's 5 too far
  forward"). B11 says the protrusions are differences of arcs about a point near the tarsus, to
  the heads' most distal points; it notes the arcs and then reads them as along differences
  all the same. An arc's radial difference is foreshortened on the foot's axis by each head's
  angle about the pivot, and a head's distal point is not its joint's centre. The pivot's
  distance from the heads follows from B11's own percentages under a reading (part 3, A1); the
  heads' places across are not filed. **So the protrusions give the heads' radial order, and
  their places along only through the arcs with an across the engine supplies** (part 3).
- (c) It names Patil's sample "33 Indian men" and gives the men's sums only. B11 files 33 men
  and **27 women**, with every row by sex (the women's sums are in part 1). It also leaves out
  that the sample has no foot length or stature, which is why its bones cannot be placed on a
  person (part 5), and that a distal phalanx's length has no defined distal end.
- (d) "a head's radius of 8 to 10", the joints' centres "by about 0 to 5 at the hallux, 8 to 14
  at toes 2 and 3, 5 at toe 4 and nothing at toe 5", and "behind the joints' lines by something
  like 10 to 25": **none of these is in B11.** The per-toe figures for the joints' centres are
  attributed in the reading, to review 19; the head's radius and the 10 to 25 are not
  attributed. This part's rule, from filed rows and the engine's readings, moves the five by
  **+4.33, +13.58, +14.23, +8.79, −2.04; +4.05, +11.90, +12.79, +8.33, −1.98** (part 3): near
  review 19's estimates at the hallux and toes 2 and 3 (the man's toe 3 0.23 past 14), beyond
  them at toe 4; not because of them.
- (e) Of Parham's heights it says only that 8 and 11 are skin over the protrusions. B11 also
  quotes **9 as over the hallux's distal phalanx and 10 as a lesser toe's highest phalangeal
  surface**, so the built `height` on `hallux.mtp` (row 9) and on `toe_2.mtp` (row 10) stand at
  nodes their rows do not describe (part 4 moves them).
- (f) "Variable 18 joins the same two protrusions that 24 and 27 measure to": B11 holds it by
  the landmarks' names only, and records that the report calls the fifth's mark its "medial
  aspect" in 18 and 27 while landmark 9 is "the most lateral aspect" (the report's wording). B11
  also quotes two placings of the box: for 24 the fifth MTP touches the box's side, for 27 it is
  about 10 cm from it, the medial side parallel in both. Neither changes a reading here; both
  are left out of the lead's.
- (g) "which is why it runs 5 to 8 longer than a radiographic length": B11 gives Greiner's
  definitions and, labelled as its own reasoning, why a link would run long; it states that no
  source measures either effect. The figures 5 to 8 are request 11's comparison against a
  non-commercial source, not B11's, and B11 does not say the definitions are the cause of their
  size. The reading also leaves out that "the center of the DIP joint" is undefined in the
  report (B11's midpoint is an inference) and the fallback where no crease shows.
- (h) The rest holds: request 7 (Seal's wording, neither reading confirmed), request 8's
  answer as filed (lengths projected on the medial border, heights on the skin; how the rule
  reads them is R0, part 3), request 10 (not found), Domínguez's rows and signs, the men's sums
  from Patil and their differences from the built free lengths (24, 33, 34, 29, 18).

*3. The rule: the five MTP joints.* The hallux's and the fifth's joints stand at Parham's two
protrusions; toes 2 to 4 stand between them at the shares Domínguez's arcs give, read along the
foot through an across the engine supplies.
- **Ray II's length**, `R` = `P_V` / (its percentage of ray II, as a fraction) = −21.93 / −0.1705
  = **128.62**; −17.88 / −0.1554 = **115.06**. Rows III and IV give 129.18 and 128.84; 115.18 and 115.11: one length
  within 0.44 %; 0.10 %. **Not from head I**, which gives 116.0; 112.6: the men's +0.5 % is
  printed to one place (any length from 104.5 to 130.0 rounds to it), and the women's 1.43 over
  1.27 % gives 111.8 to 113.4 with both rounded, short of rows III to V. Why head I disagrees is
  not filed (B11 quotes the abstract only); **the engine's reasoning**: if the percentages are
  means of each foot's ratio, such a mean departs from the ratio of the means most where the mean
  is small against its SD, as head I's is (+0.58 ± 3.00; +1.43 ± 2.17). Row V is used: the largest protrusion, so its rounding is the least share of
  it; III or IV instead moves no joint by more than 0.01.
- **The pivot** stands on ray II's axis, `R` behind head II's distal point. **A1 (inferred):**
  "ray II length" runs from the pivot to head II's distal point; B11 does not define it. **A2
  (the engine's own):** ray II's axis runs through toe 2's across, `v_2`, parallel to `u`;
  neither its direction nor its place across is filed.
- **Each head's distal point** lies on its arc, at radius `R_k` = `R` + `P_k` (the protrusion's
  definition, part 1), at `x_k` = `v_k` − `v_2` across from ray II's axis, `v_k` = `B`(1/2 − `c_k`)
  the stand-in of "The toes, placed", part 3, decision (c) (**the engine's own**), and so at
  `a_k` = √(`R_k`² − `x_k`²) along from the pivot.
- **Along:** `α_k` = (`a_1` − `a_k`) / (`a_1` − `a_5`), and each `mtp` stands at

  `u_k` = `BL` − `drop` × `α_k`,

  `drop` = `d` in today's frame (R0, below, is the reading that would change it). So the
  hallux's joint stands at `BL` (`α` = 0), the fifth's at the lateral ball point's along,
  `BL` − `drop` (`α` = 1), and toes 2 to 4 at the arcs' shares between them. **Across:** as
  today, `v_k`. **Height:** `w` = 0, as every foot node (decision (f)); the joints' height stays
  not filed.

| The median two | hallux | toe 2 | toe 3 | toe 4 | toe 5 |
|---|---|---|---|---|---|
| `x_k` | 25.40; 22.86 | 0 | −21.77; −19.60 | −40.47; −36.70 | −55.11; −50.39 |
| `R_k` | 129.20; 116.49 | 128.62; 115.06 | 123.75; 111.19 | 116.29; 105.46 | 106.69; 97.18 |
| `a_k` | 126.68; 114.22 | 128.62; 115.06 | 121.82; 109.45 | 109.02; 98.87 | 91.36; 83.09 |
| `α_k`, man | 0 | −0.054985 | 0.137555 | 0.499886 | 1 |
| `α_k`, woman | 0 | −0.026847 | 0.153379 | 0.493262 | 1 |

`α_k` varies with `B` (the heads' across in millimetres against radii that do not scale): over
the grid toe 2's from −0.0746 to −0.0379; −0.0490 to −0.0101, toe 3's 0.1077 to 0.1612; 0.1233
to 0.1748, toe 4's 0.4735 to 0.5183; 0.4691 to 0.5086.

Five readings make it, **each labelled**:
- **R1 (the engine's own): the protrusions stand at the joints' centres along.** Parham's
  landmarks 6 and 9 are the most medial and most lateral aspect of the ball "in the region of"
  the first and fifth MTP joints, found with a plain block (part 1). On a head rounded about its
  centre, the point that stands out furthest sideways lies level with the centre along the
  foot. No source places a protrusion against its joint (part 1, "not filed"); if a head is not
  round there, or the protrusion is the phalanx's base, each end moves by that offset.
- **A1 (inferred) and A2 (the engine's own)**, above.
- **A3 (the engine's own): the arcs' shares between the heads' distal points are the shares
  between the joints' centres.** A head's radius, and how far its centre stands behind its
  distal point, are not filed (part 1); A3 takes them to change no share.
- **Today's frame (the engine's own): Parham's projections on the medial border are read along
  `u`**, as "The toes, placed" reads them for `d` and the lateral point. R0, below, reads them
  along the border instead: sized, and **not corrected**.

**How much the readings carry** (the median two; the grid's range in brackets):
- the heads' across at 0.7 of the stand-in's spread moves toes 2 to 4 by −0.98, −1.32, −1.00;
  −1.15, −1.43, −0.99 [−0.65 to −1.90; −0.71 to −1.97], and puts the woman's toe 2 0.38 behind the
  hallux; at 0.85, −0.48, −0.66, −0.52; −0.56, −0.71, −0.51;
- ray II's length shorter or longer by 10 % moves them by +0.13, +0.30, +0.36 and −0.13, −0.25,
  −0.26; +0.17, +0.31, +0.34 and −0.16, −0.26, −0.25 [at most 0.65; 0.57].

**Why the shares, not Domínguez's millimetres or the arcs' own:** read straight as along
differences his rows put the fifth head 22.51; 19.31 behind the first; the arcs with the
stand-in's across put it 35.32; 31.13 behind; Parham's `d` is 30.39; 28.71 on the median two. A
different sample, a different landmark (a distal point of a bone, not a protrusion of the skin)
and an across the engine supplies: the shares keep Parham's two ends (public domain, the lengths
the ball line already carries) and take from the radiographs only the order and the shape
between them. **Why not from each tip back by the toe's bones** (the reading's proposal): part
5.

| Node | Along `u` (man; woman) | Moved from the ball-line point | Across `v` (unchanged) | `free`, tip − `u` (was) |
|---|---|---|---|---|
| `foot_l.hallux.mtp` | 200.93; 182.05 | +4.33; +4.05 | 36.41; 33.29 | 70.24; 64.24 (74.57; 68.29) |
| `foot_l.toe_2.mtp` | 202.61; 182.82 | +13.58; +11.90 | 11.01; 10.43 | 64.00; 58.27 (77.58; 70.16) |
| `foot_l.toe_3.mtp` | 196.75; 177.65 | +14.23; +12.79 | −10.77; −9.17 | 60.35; 55.69 (74.58; 68.48) |
| `foot_l.toe_4.mtp` | 185.75; 167.89 | +8.79; +8.33 | −29.46; −26.27 | 55.77; 52.04 (64.56; 60.36) |
| `foot_l.toe_5.mtp` | 170.55; 153.34 | −2.04; −1.98 | −44.10; −39.97 | 52.09; 49.35 (50.05; 47.38) |

**The hallux against toe 2 is not a relation of the rule.** On the arcs toe 2's joint stands
**1.67; 0.77** ahead of the hallux's (the arcs' own 1.94; 0.84 times `drop` / (`a_1` − `a_5`),
0.8603; 0.9221: the rule scales the arcs' shares onto Parham's drop), on every body of the forty
(1.11 to 2.09; 0.38 to 1.05) and of the grid (0.97 to 2.76; 0.25 to 1.68). Domínguez's order is
radial (head I +0.58; +1.43 beyond head II); which of the two joints stands ahead along turns on
the across the engine supplies (at 0.7 of the spread the woman's toe 2 is 0.38 behind), so it is
reported, never required. The rule requires toes 2 to 5 in order (part 9).

**Round 1's reading, kept only as a comparison** (R2: the radial differences' shares,
`σ_k` = (`P_I` − `P_k`) / (`P_I` − `P_V`), read as the same shares along: 0, 0.025766, 0.242115,
0.573523, 1; 0, 0.074055, 0.274469, 0.571207, 1). It puts toes 2 to 4 **2.45, 3.18, 2.24; 2.90,
3.48, 2.24** behind the arcs' places (the forty 1.58 to 3.86; 1.73 to 3.99, the grid 1.41 to
4.96; 1.56 to 5.18), and the hallux's joint 0.78; 2.12 ahead of toe 2's, the order the arcs
reverse.

**What it does, checked against what decides nothing** (comparisons, never sources):
- **The hallux is again the longer from its joint:** 70.24 against toe 2's 64.00; 64.24 against
  58.27 (by 6.24; 5.97), as Patil's bones have it (50.5 against 44.3; 46.6 against 40.4), where
  the straight ball line had toe 2 longer on every body. Over the forty and the grid it holds on
  every body (part 8).
- **Free length less the toe's phalanges** (Patil, unscaled), hallux to toe 5, and its spread
  over the five toes:

| Reading | Man | Spread | Woman | Spread |
|---|---|---|---|---|
| the arcs (the rule), today's frame | 19.74, 19.70, 19.75, 19.77, 19.79 | 0.09 | 17.64, 17.87, 19.39, 20.04, 20.55 | 2.91 |
| round 1's shares (R2), today's frame | 19.74, 22.15, 22.93, 22.01, 19.79 | 3.19 | 17.64, 20.76, 22.87, 22.27, 20.55 | 5.23 |
| the arcs, R0's frame | 19.74, 20.18, 18.55, 15.39, 11.02 | 9.16 | 17.64, 18.07, 18.21, 16.24, 12.86 | 5.36 |
| the ball line (built) | 24.07, 33.28, 33.98, 28.56, 17.75 | 16.23 | 21.69, 29.76, 32.18, 28.36, 18.58 | 13.61 |

  Over the forty the rule's spread is 0.22 to 3.63; 0.92 to 6.01, over the grid 0.07 to 7.64;
  0.81 to 9.39 (the bones unscaled against feet of every length). The remainder holds what a
  joint's centre is behind its joint surface, the soft tissue beyond the distal phalanx, the
  curl, and the difference between the samples' feet. None of these is filed, and reading the
  evenness as support assumes they are alike over the five toes, which nothing filed says: **the
  table is a comparison, and it tests no reading.**
- **Free length less Alabi's crease length** (non-commercial): 20.61, 27.08, 30.00, 30.22,
  29.88; 18.51, 24.96, 29.06, 29.15, 29.58. The pattern of "The toes, placed", part 3 (toes 2
  to 4 10 to 19 apart from toes 1 and 5) is now the hallux alone, 6 to 10; 6 to 11 below the
  rest. A lesser toe's plantar crease lies near the web, the hallux's near its own base: they are
  not one landmark, and this decides nothing.

**R0: Parham's lengths read along the medial border, sized and not corrected.** B11 section 8:
24 and 27 are read on the box's scale with the foot's medial side parallel to the box's side and
the heel against its rear, so they are projections on the line of the medial border; the rule
reads them along `u`, the line through a centred heel and the ball's middle ("The toes, placed",
part 2). The size of the difference, from the corpus and two choices of the engine's own (the
heel breadth `HB` centred on `u`, and its widest point at the sole's heel station, 0.45 `HB` ahead
of the pternion, `homo.rs`'s `sole_l`):
- the medial border lies `a` = atan(((`B` − `HB`)/2) / (`BL` − 0.45 `HB`)) = **4.98°; 4.81°** off
  `u` (the forty 4.80 to 5.21; 4.27 to 5.27, the grid 4.06 to 6.16; 3.55 to 6.16; with the heel's
  widest point anywhere from the pternion to 0.25 `FL`, 4.18 to 6.29; 4.01 to 6.05 on the median
  two);
- the two protrusions, `d` apart along the border, then stand `drop` = (`d` − `B` sin `a`) / cos
  `a` = **21.62; 21.01** apart along `u`, against 30.39; 28.71 (23.03 to 19.34; 22.27 to 19.04
  over the heel's place).

What it would move: the lateral ball point of "The toes, placed" (`ball.lateral`'s `along` and
`drop`) and toe 5's joint forward by `d` − `drop` = **8.77; 7.70** (the forty 8.01 to 9.67; 6.64
to 8.00, the grid 7.01 to 10.65; 6.30 to 8.88); toes 2 to 4 by that times `α_k`, −0.48, +1.21,
+4.38; −0.21, +1.18, +3.80; the hinge's angle (part 7) from 20.68°; 21.40° to 15.03°; 16.00°
(the grid 13.66° to 16.09°; 14.44° to 17.44°); toe 5's `free` from 52.09; 49.35 to 43.32; 41.66,
and its least over the grid from 41.32; 41.07 to 33.51; 32.68. The medial point stays at `BL`.

**Why it is sized and not corrected now.** One reason decides it, the next paragraph's ("What
would decide it is not filed"): if ANSUR II's lengths are border projections too, correcting the
drop alone would be wrong, and nothing filed settles it. Two observations sit beside it, and
neither decides anything by itself:
- the free length less Patil's phalanges becomes less even (spread 9.16; 5.36 against 0.09;
  2.91, the table above): a comparison, which, as said under the table, tests no reading and
  decides nothing;
- with head V at least as far across from ray II's axis as head I (**the engine's premise**; the
  stand-in has 55.11 against 25.40; 50.39 against 22.86), the arcs' own along distance from head
  I to head V is at least the radial difference, 22.51; 19.31 (for `R_1` > `R_5` and |`x_5`| ≥
  |`x_1`|, √(`R_5`² − `x_5`²) ≤ √(`R_5`² − `x_1`²), and √(`R_1`² − `x`²) − √(`R_5`² − `x`²) rises
  with |`x`| from `R_1` − `R_5` at 0). That R0's drop is then below what any across of that kind
  gives needs two further premises, **each the engine's own**: (i) Domínguez's millimetres taken
  unscaled for the person, which part 3's "Why the shares, not Domínguez's millimetres" refuses
  (a different sample, a different landmark; the radial difference is a constant while the drop
  scales with the foot); (ii) the along distance between the heads' distal points taken as the
  distance between the protrusions (A3 says this of shares, not of millimetres, and the heads'
  radii differ by an amount not filed). Under (i) and (ii) the drop is below the bound on the
  median man (21.62 against 22.51, by 0.89), on 1,486 of the grid's 2,232 men and on 300 of its
  2,244 women, and **not on the median woman** (21.01 against 19.31). It is an observation under
  those premises, and it decides nothing by itself. On the median two today's `d` lies between
  the radial difference and the arcs' own under the stand-in.

**What would decide it is not filed:** ANSUR II's own definitions of foot length, ball of foot
length and foot breadth, that is, along which line each is read and where the heel is touched
(part 1, "not filed"), and where Parham's box's rear and side meet the heel. If ANSUR's lengths
are border projections too, the corpus's frame is the border's, the whole foot turns by `a`, and
correcting the drop alone would be wrong. So R0 is a labelled reading with its size; request 23
asks for the definitions (part 12), and build item 24a, which would apply it, is blocked on it
(part 11). 24b is written in terms of `drop`, so that 24a changes one number.

*4. What happens to today's `mtp` nodes.* **Decided by the lead (2026-12-10, question 1 of round
1): they move and keep their name.** Reasons: the plan's joint words name joints, and item 27
hinges on joints; the ball-line points are a landmark of no source (the middle of a share of `B`
on a straight chord), so as nodes they would show a place nobody measured; and what they carried
stays: `across`, `share`, `breadth` (still taken on the ball line) and `turn` keep their values
on the moved node, and the ball line's place is kept as a number. Kept as nodes under another
name (`base`, ten more a person) was weighed and not taken: two nodes 2 to 14 apart along a toe,
one of them a construction. Each `mtp` then carries:
- `along` (`u_k`; the engine's own: R1, A1 to A3, in today's frame), `across`, `share`, `breadth`,
  `turn` as today;
- **`ball_line_along`, new** (the engine's own: `BL` − `d c`, the old along, where `share` and
  `breadth` are taken);
- **`stagger`, new** (`α_k`, a ratio; **the engine's own**: made of filed rows, the inferred A1
  and the stand-in's across) and **`stagger_filed`** (the printed `P_k`, carried in metres: +0.58,
  0, −4.87, −12.33, −21.93; +1.43, 0, −3.87, −9.60, −17.88 mm as printed; filed,
  `B11-eye-height-sellion-orbit-toes-fingers.section9`, with Domínguez's sample: "Seville
  students, 169 feet (97 men's, 72 women's) of 105 people, weight-bearing radiographs" as its
  population's words, **its counts by sex `NotGiven`** (the people of each sex are not filed;
  the counts above are feet), age as words (`Age::Said` takes no figures), measured means, CC
  BY), on all five;
- toe 5's `along` beside the lateral point's: one value, `BL` − `drop`.
- on the `tip` nodes of toes 2 to 4, the Alabi comparison on `free` reads "tip to the MTP crease,
  not the joint; ours rests on the arcs with the stand-in's across (section 12, part 3)": their
  `free` now rests on the arcs (through the stand-in's across, `x_k`), no longer on the straight
  ball line's along.

The chain's numbers (once a foot) gain **`ray_2_length`** (`R`, filed, the same file and sample:
the quotient of row V's protrusion and its percentage; what it runs between is A1, the engine's
reading, said in its note).

**Parham's toe heights** (part 2 (e); **decided by the lead, question 2**):
- row 9's `height` and `height_filed` go from `hallux.mtp` to **`hallux.tip`**, with their
  values, ranges and samples unchanged and the note "over the distal phalanx; its place along not
  filed": the tip is the only node on the hallux's distal phalanx;
- row 10's go **off the nodes, onto the chain's numbers**, as `greatest_height` and
  `greatest_height_filed`, values, ranges and samples unchanged, with the note "the highest
  lesser toe's phalanges, the toe recorded (the second on 65.5%; 72.9%); its place along not
  filed": no filed place along a toe gives it a node.
- "The hallux under the greatest toe height" and "the toes below the ball" read the numbers, not
  the nodes, and do not change.

**The notes are owed** (review `C:/lv/lanes/rev-digiti/2/REPORT.md`, finding 4). `vinculum::Number`
has no note field, so the notes this part gives row 9 on `hallux.tip`, row 10 on the chain's
`greatest_height` and `ray_2_length` (what it runs between, A1) are code comments in `pes.rs` today
and are not in the nodes' answer. They are owed by the item **a note on a node's number, in
`nervus::vinculum`**: the same build item that owes a label for a range reported and never
attached (section 11 (g)). Until it is built, the hallux tip's `height` of 22.13; 19.60 is a number
an agent reads on a node at the tip with nothing saying that it is not read at the tip.

*5. The interphalangeal joints: still not placed.* **Not derivable from what is filed, and not
estimated** (decision (h) stands). Placing them forward from the MTP by Patil's bones needs a
scale from his sample to the person, and he files no foot length and no stature; the
magnification is not corrected. Placing them back from the tip needs the soft tissue beyond each
toe's distal phalanx, filed for no toe. Either way the joints' centres stand off the articular
surfaces Patil measures between by radii nobody filed, and a toe standing is curled by an amount
not filed (request 10). A share of the free length would carry the unknown pulp into every joint.
So no `ip` (hallux), `pip` or `dip` node and no nail is made; `free` keeps its owed range
(`fabrica.12.toe_joints`). Request 20 asks what would decide it.

*6. The fingers' DIP: the rule (`fabrica.6.distal`).* **A finger's distal bone may hinge at its
`dip` node, which does not move.** Along the finger the difference between Greiner's DIP point
and the joint's centre of turning is **taken as zero**: his point is the most proximal DIP
crease (part 1); Rhee and others, the one source filed on where creases lie against joints, file
of palm creases that most lie near the centre of curvature of the head of the bone proximal to
the joint, and place a finger's DIP where its crease crosses the finger's axis, at the "lower"
crease where two are near one joint. Carrying the palm creases' sentence to the finger's crease,
and "lower" as proximal, are **the engine's glosses** (part 1). **This is the engine's reading of
a modelling paper's rule, not a measurement**; its error is not filed ("near"). Across, the hinge
is on the finger's axis (Greiner's centre between the two edge points, B11's inference); in depth,
at the plane of the fingers' nodes, **the engine's own** (A12: not found); its axis square to the
finger's in the palm's plane, the engine's own.
- **The comparison is consistent with it and does not decide it:** with both of Greiner's points
  at their heads' centres, his middle link is the distance between two centres of turning, which
  equals the joint-to-joint length when the two heads' radii are alike; his middle links lie
  within 1.35 of the radiographic ones (part 1). Points on the joint lines would agree as well.
- **The distal link's excess is not placed at the joint.** Under this reading it lies between
  the joint and the tip: the head's radius (the joint line stands that far beyond the centre),
  the nail beyond the pulp, the samples' difference (Buryanov pools the sexes and is unscaled;
  on the woman the excess is 2.94 to 4.85). No source sizes any of them; `dip` is not moved by
  any share of 5 to 8.
- **The distal bone runs from `dip` to `tip`**, `c` × `s` × the distal link: 23.525, 26.831,
  27.965, 25.792; 21.880, 24.688, 25.269, 22.945 (section 6's table; shares of `L`, so the same
  share on every body). It is the surface link, labelled so on the bone, **not a phalanx's
  length**: its end is the skin of the fingertip, where nothing hinges.

*7. What item 27 may hinge on, joint by joint.*

| Joint | Item 27 may | It must not |
|---|---|---|
| the toes, `toes_l` (one bone a foot, part 10 of "The toes, placed") | hinge on the line through `hallux.mtp` and `toe_5.mtp` as moved (part 3): in plan **20.68°; 21.40°** behind the square across (`atan(drop / (v_1 − v_5))`, a share of `B` a sex in today's frame; the ball line's is 16.61°; 17.20°; in R0's frame 15.03°; 16.00°), at a height of its own: **half the dorsal skin height over each protrusion, a placeholder of the engine's own, labelled so** (the lead's answer to question 3), Parham's 8 and 11 scaled, **19.66 and 14.74; 18.13 and 13.64**; only "between 0 and that height" is supported | hinge on the old ball-line points or on the skin's ball points; take `w` = 0 as the hinge's height; label the half sourced; give a toe a hinge of its own; hinge any toe's interphalangeal joint (none is placed) |
| toes 2 to 4 under that bone | be posed about that line, labelled: their joints stand **10.53, 12.75, 9.05; 9.06, 11.39, 8.55** off it, ahead (measured square to it; part 8 gives the forty's and the grid's ranges) | claim the line passes through them |
| a finger's `dip` | hinge the distal bone there (part 6), flexion 0 to 70 or 80 degrees as A11's convention, labelled a convention | move it by the distal link's excess, or by any share of it; give the bone a radiographic length; label its depth sourced |
| a finger's `tip` | end the distal bone there | treat it as a joint |
| a finger's `pip` | hinge the middle bone there **labelled `Unresolved`** (the lead's answer to question 4), by the same reading, until Greiner's PIP landmarks' definition is read (request 21); Rhee's rule names the PIP with the DIP | label it as the joint's centre |
| a finger's `mcp` | (not this text's: the frame's knuckle, section 6, "Left for later items") | |
| the thumb's `ip` (Greiner's landmark 15) | hinge the distal bone there **labelled `Unresolved`** until landmark 15's definition is read (request 21; the lead's answer to question 4). **An exception to flag (b) of "The thumb, placed"**, which uses the thumb's split only as spacings, never as bone lengths: a hinge at landmark 15 makes landmark 15 to the tip a bone, and A9 reads the thumb's proximal and distal links as inverted (21.1; 19.2 against 34.5; 30.8) | label it the joint's centre; give the distal bone the split's length as a bone length |
| the thumb's `mcp` and `cmc` (landmarks 40 and 41) | as "The thumb, placed", part 7: the metacarpal waits for request 4 | |

*8. The numbers over the forty and the grid* (round 2's throwaway test; each range least to
greatest). Each place of part 3 is `BL` less `drop` × `α_k`; `α_k` varies with `B` (part 3), so
no move or offset is a fixed share of `B`, and each free length moves with `FL`, `BL` and `B`. The hinge's angle is one value a sex (its ends are shares of `B`).
- Over the forty (20 men; 20 women): moved +3.79 to +4.70, +11.53 to +15.03, +11.96 to +15.86,
  +7.31 to +9.89, −2.21 to −1.78; +3.66 to +4.29, +10.45 to +12.85, +11.17 to +13.88, +7.24 to
  +9.07, −2.10 to −1.79. `free` at least 60.23, 55.22, 52.36, 48.58, 45.38; 55.89, 51.00, 49.06,
  46.15, 44.10, toe 5's always the least. Free less Patil's phalanges spread 0.22 to 3.63; 0.92
  to 6.01 over the five toes of one body. The hallux longer from its joint than toe 2 on every
  one, by 5.02 to 7.17; 4.89 to 6.80. Toe 2's joint ahead of the hallux's on every one, by 1.11
  to 2.09; 0.38 to 1.05 (part 3; not a relation). Toes 2 to 5 strictly in order on every one.
  Toes 2 to 4 off the hinge's line, square to it, 8.89 to 11.70, 10.70 to 14.23, 7.56 to 10.15;
  7.90 to 9.83, 9.93 to 12.37, 7.46 to 9.29.
- Over review 4's grid (4,476 bodies: 2,232 men, 2,244 women): moved +3.63 to +5.26, +10.94 to
  +17.23, +11.31 to +18.39, +6.90 to +11.66, −2.48 to −1.71; +3.52 to +4.83, +9.93 to +14.95,
  +10.60 to +16.29, +6.86 to +10.76, −2.36 to −1.72. `free` at least **54.88, 50.24, 47.67,
  44.23, 41.32; 50.31, 45.98, 44.54, 42.39, 41.07**, toe 5's always the least; toe 5's `free` is
  now its tip over the lateral ball point, so its least equals that relation's (41.32; 41.07,
  unchanged). The hallux longer from its joint than toe 2 on every body, by 4.54 to 8.36; 4.32
  to 8.13. Toe 2's joint ahead of the hallux's on every body, by 0.97 to 2.76; 0.25 to 1.68.
  Toes 2 to 5 strictly in order on every body, and the middle joints ahead of the
  first-to-fifth line on every body (the least margins of part 9's relation: 0.3534, 0.4248,
  0.2999; 0.3222, 0.4049, 0.3044). Toes 2 to 4 off the hinge's line, square to it, 8.42 to
  13.48, 10.12 to 16.53, 7.14 to 11.91; 7.49 to 11.51, 9.42 to 14.55, 7.08 to 10.97. The
  hinge's placeholder heights (part 7) 15.19 to 24.33 and 11.38 to 18.23; 14.19 to 22.50 and
  10.67 to 16.92.
- **What a test pins of these, as built** (review `C:/lv/lanes/rev-digiti/2/REPORT.md`, finding 8).
  The grid test (`the_toes_emit_over_review_4s_grid`) pins two columns, the least `free` and the
  least margin of the fifth's tip over the lateral ball point, and they are now **one quantity
  read twice**: `u_5` = `BL` − `drop` is the lateral point's along exactly, so toe 5's `free` is
  measured from the point the second column measures from. Beyond "every body's plan emits" (the
  three relations of part 9 hold) and "toe 5's `free` the least", **none of the grid's figures
  above for toes 2 to 4 is pinned by a test** (their moves, `free`, toe 2 ahead of the hallux, the
  line margins, the offsets from the hinge's line, the hinge's heights): they rest on round 2's
  throwaway test. **Owed, not built:** pins of part 8's grid figures for toes 2 to 4.

*9. Relations, refused by name* (`PlanRefused::Foot(Relation{..})`, as part 7 of "The toes,
placed"; each with its seeded fault in part 11).
- **"the first and fifth joints at the protrusions"**: |`u_1` − `BL`| ≤ 1e-12 `BL` and |`u_5` −
  (`BL` − `drop`)| ≤ 1e-12 `BL` (a construction check, as "the medial point at `BL`"). `u_5` is
  computed from `drop`, the same `drop` the ball line's bases use, **never read from
  `lateral`**.
- **"the lesser toes' joints in order"**: `u_k` falls strictly from toe 2 to toe 5. The hallux
  is not in it (part 3). Not by construction (`α_k` varies with `B`): it holds on every body of
  the forty and the grid (part 8).
- **"the middle joints ahead of the first-to-fifth line"**: for toes 2 to 4, `α_k` < (`c_k` −
  `c_1`)/(`c_5` − `c_1`) (the line's shares: 0.315535, 0.585994, 0.818189; 0.312102, 0.579618,
  0.813071 on the median two; the margins 0.370521, 0.448439, 0.318303; 0.338949, 0.426239,
  0.319809; the grid's least in part 8). Strict.
- **"each tip ahead of its base"** stays, now ahead of the moved joint: least over the grid
  **41.32; 41.07** (always toe 5's; it was 39.61; 39.34), the median two 52.09; 49.35.
- **Where they go in `Foot::check`:** the three new relations after "the medial point at BL" and
  before "the hallux the longest", in the order above. So the eleven rows of
  `each_relation_refuses_by_name` keep their names: `drop_negative`, `drop_tenfold` and
  `shares_overfill` are refused before the joints are judged; no other row moves a joint;
  `tip_of_ball` still fails "each tip ahead of its base" at toe 5 (its tip 164.97 behind `u_5`
  170.55); and `lateral_forward` moves only `lateral` (`u_5` comes from `drop`), so it still
  fails "the fifth's tip ahead of the lateral ball point" and not "each tip ahead of its base".
- Not made relations: the hallux against toe 2 (reported, part 3), and "the hallux the longer
  from its joint" (a property of the numbers, not a guarantee of the design; it holds on every
  body of the grid, part 8).

*10. Source ranges* (section 11's rule). `stagger`: **not sourced**, the engine's own share of
derived quantities, none. `ray_2_length`: **not sourced**, a quotient of two printed means whose
covariance is not printed (as `d`). `along`, `ball_line_along`: the engine's own, none.
`stagger_filed`: as printed. The heights keep their ranges where they move (row 10's on the
chain's numbers). The hinge's height (part 7) is item 27's own, with its range.

*11. Build items 24a and 24b.*

**24a (blocked on request 23): the ball line's drop read along the medial border (R0).** Not to
be started before request 23 is answered. If ANSUR II's lengths are read along the foot's axis
and Parham's heel contact is filed, it changes one number, `drop` (from `d` to (`d` − `B` sin
`a`) / cos `a`, part 3), and with it every place read from it: the lateral ball point, toe 5's
joint, toes 2 to 4 by their shares, the hinge's angle, and the pins of "The toes, placed", of 24b
and of the grid test that print them. If ANSUR's lengths are border projections too, the whole
foot turns: a text first, not this item. It names no tests or seeds yet: it is written in full
when request 23 is answered.

**24b, for one coder: the toes' joints, numbers only.** Built (`61bcac24`), reviewed
(`C:/lv/lanes/rev-digiti/2/REPORT.md`: merge after fixes), fixed; the fix round not re-reviewed.
Depends on 24 (built) and on the lead's
answers to round 1's questions (2026-12-10): the `mtp` nodes move and keep their name (question
1); row 9's height to the hallux's tip and row 10's onto the chain's numbers (question 2).
Questions 3 to 5 concern item 27 and this text only. Everything is written in terms of `drop`,
which is `d` in this item.
- **Files:** `crates/specula-model/src/homo/pes.rs` (`Toe` gains `joint: f64`, `u_k`, and
  `stagger: f64`, `α_k`; `base` keeps the ball-line point and is renamed `ball_line` in code
  only; `free` = `tip` − `joint`; Domínguez's rows typed as `DOMINGUEZ: [[f64; 5]; 2]` and the
  percentages of row V as `DOMINGUEZ_V_PERCENT: [f64; 2]` (−17.05, −15.54), with
  `dominguez_sample`, as Seal's are; ray II's length computed from them; the arc rule's `R` and
  `x` in one unit, metres (the code's, as `v_k` is); `u_5` from `drop`; the
  three relations of part 9, where part 9 puts them; the numbers of part 4; the two heights
  moved; the module doc's "The frame" and "Owed by name" brought in line); `pes/tests.rs`;
  `tests/homo_bodies.rs` (the grid test's pins); nothing in `vinculum` (B11 is already in
  `SAMPLED_FILES`).
- **Tests**, each with the fault it is seen to fail on, seeded once and put back:
  - `rows_hold` re-derives `joint` from the rows typed in the test (part 3's formulas) to 1e-9
    m. Fault: the men's head IV typed −12.03 for −12.33 (every relation still holds; toe 4's
    joint moves 0.28).
  - `the_median_two_are_the_texts_table` (`pes/tests.rs:124`) pins part 3's table (along,
    moved, `free`), toe 2's 1.67; 0.77 ahead of the hallux (a printed figure, not a relation)
    and part 7's offsets to the printed places. **Its last assertion (`pes/tests.rs:159`), toe 2
    longer from its base than the hallux, is reversed**: the hallux is longer from its joint, by
    6.24; 5.97. Fault: the men read the women's rows (protrusions and percentage): every
    relation still holds; toes 2 to 4 move −0.43, −0.02, +0.47. Fault: `R` left in millimetres
    while `x` is in metres: `x` is then tiny, `α_k` falls back to round 1's shares, and toe 2 is
    off by 2.45; 2.90, every relation still holding.
  - `each_foot_number_and_ray_is_the_foots_and_the_texts` (`pes/tests.rs:256`) changes: each
    `mtp`'s list gains `ball_line_along`, `stagger` and `stagger_filed` and its `along` is the
    joint; the hallux's `height` and `height_filed` move from `hallux.mtp` to `hallux.tip`, and
    toe 2's leave `toe_2.mtp` for the chain's numbers (`greatest_height`,
    `greatest_height_filed`, with `ray_2_length`; the test lists the chain's numbers under
    `hallux.mtp`); `PRINTED`'s along row, `FREES` and `AHEAD` take part 3's figures. Fault: an
    `mtp`'s `along` left at the ball-line point (its printed pin fails by the move).
  - `each_relation_refuses_by_name` gains three rows, its eleven keeping their names (part 9):
    `stagger_unshared`, the joints placed by Domínguez's millimetres, `u_k` = `BL` + `P_k` −
    `P_I` (toe 5 at `BL` − 22.51 against `BL` − 30.39, 7.88 off; 9.40 on the woman): "the first
    and fifth joints at the protrusions", at `toe_5`; `stagger_swapped`, III and IV's `P` swapped
    (toe 4's joint 192.56 ahead of toe 3's 190.23; the ends stay): "the lesser toes' joints in
    order", at `toe_4`; `joints_on_the_ball_line`, `α_k` replaced by the ball line's share for
    toes 2 to 4 (each joint on the line, 0 off it): "the middle joints ahead of the
    first-to-fifth line", at `toe_2`, which is strict.
  - `each_number_carries_the_texts_label` gains `ball_line_along` (own), `stagger` (own),
    `stagger_filed` and `ray_2_length` (filed, B11, Domínguez's sample), and the heights at their
    new places. Fault: `stagger_filed` labelled the engine's own.
  - `the_samples_are_as_typed` gains Domínguez's sample (counts `NotGiven` by sex, the feet in
    the population's words). Fault: the men's count typed `Of(97)`.
  - `every_foot_node_lands_where_the_foot_and_the_text_put_it`: the five `mtp` land at part 3's
    places, each tip still on the ground at its `u`. Fault: the tip hung from the ball-line
    point while the `mtp` moved (the tips shift by the move).
  - `the_toes_emit_over_review_4s_grid` (ignored): its least `free` pin moves from 39.61;
    39.34 to part 9's 41.32; 41.07, the fifth's margin over the lateral ball point stays 41.32;
    41.07 (the two are now one quantity), and every body's plan emits (the three new relations
    hold). Fault: `free` taken from the ball-line point (the pin reads 39.61; 39.34). Run it
    once in the batch.
- **What may not move:** each tip, the pternion, both ball points, every `across`, `share`,
  `breadth` and `turn`, each height's value and range, the node counts (13 a foot, 489 a
  person), every hand and face node (`placing_the_toes_moves_no_hand_or_face_node`), and no
  field.
- **Not in this item:** R0 (24a), the interphalangeal joints, nails, the hinge (item 27),
  anything of the fingers (part 6 changes no code; it is item 27's rule).

*12. What stays unproved or unsourced, the questions as answered, and the requests.*
- R1, A2, A3 and today's frame are the engine's readings, and A1 an inference; nothing filed
  tests them (part 3's tables are comparisons). The heads' across (the stand-in), the joints' height,
  the interphalangeal joints, the toes' curl and the pulp: not filed. The DIP's zero difference
  rests on a modelling paper's sentence about palm creases, the engine's two glosses and an
  unread source; its size is not filed. R0 is sized and not settled (part 3).
- **Round 1's questions, answered by the lead (2026-12-10):** Q1, the `mtp` nodes move and keep
  their name (part 4). Q2, Parham's height 9 to the hallux's tip, height 10 onto the chain's
  numbers, not at a node (part 4). Q3, the hinge's height half the dorsal height, a placeholder
  of the engine's own, labelled (part 7). Q4, item 27 hinges a finger's middle bone at `pip` and
  the thumb's distal at `ip` labelled `Unresolved`, the thumb's an exception to flag (b) of "The
  thumb, placed" (part 7). Q5, Rhee and others is cited as a reason only, no number taken from
  it; its anatomical sentence is filed about palm creases, and "lower" read as proximal is the
  engine's gloss (parts 1 and 6).
- **Requests to the research side** (numbered after 19):
  20. The forefoot's bones placed on a person: an open source, by sex, standing, with each toe's
     phalanx lengths **and** the foot's length (or Patil 2017's sample's foot length and stature,
     and its radiographs' magnification), and the soft tissue beyond each toe's distal phalanx
     (the pulp's length, by toe). It decides the interphalangeal joints and the nails
     (`fabrica.12.toe_joints`).
  21. Greiner 1991's definitions of the PIP landmarks and of the thumb's landmarks 15 and 40
     (pp. 19 to 29), quoted as B11 quotes 25 to 32. It decides whether item 27's middle bones
     and the thumb's distal hinge drop `Unresolved`.
  22. Domínguez-Maldonado 2014: what "ray II length" runs between (the pivot to head II's most
     distal point, or another pair); the direction of ray II's axis against the foot's long
     axis; the heads' places across the foot, or their angles about the pivot; and the MTP
     joints' centres' height standing (request 9's part not found). It decides A1, A2 and the
     hinge's height.
  23. **ANSUR II's own definitions** (Gordon and others 2014, NATICK/TR-15/007, the measurement
     pages) of foot length, ball of foot length and foot breadth, horizontal, quoted as B11
     quotes Parham: how the foot is placed, along which line each length is read, where the heel
     is touched, and ball of foot length's landmark; and, from Parham 1992, where the box's rear
     and side meet the heel (the heel's medial prominence along the foot), if the report says.
     It decides R0 and unblocks build item 24a.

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
