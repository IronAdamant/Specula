# Nervus: the engine as the agent's optic nerve

A plan, set on 2026-12-04, for how the engine prepares what it shows an agent so that the agent
can measure a form and trust the number, instead of judging a picture and testing the judgement
afterwards. Part of M6 part 4 ([ROADMAP.md](../ROADMAP.md), the item "The engine as the agent's
optic nerve"); done before part 5 begins. Nothing here is built yet.

## The owner's words

> "I'm hoping to basically build in a digital version of a wire, similar to the veins and organic
> version of cables between human eyeballs and to the brain, with low order processing, but greater
> visual."
>
> "Generate essentially a stickman, put the shapes, generate the shapes in correct order. If all is
> accurate and all is good, then no need to worry about 'sculpting' unless in extreme cases."
>
> "I need to make this so easily enough, that you can measure and actually trust the numbers, not
> just have to test them."

## Why

How a model like Claude takes in a picture (public knowledge, not any vendor's detail): the image
is shrunk, cut into tiles of about 14 to 16 pixels, and each tile becomes a list of numbers that
describes it. The tiles are read together, in parallel, but from one flat picture, at one fixed
sharpness, with no way to look closer, no ruler, no depth but what shading suggests, and no motion
unless frames are put side by side. So a picture gives a model the gestalt and loses measure. Text
and numbers arrive exactly: "0.412" is 0.412.

The engine's blind test of 2026-11-28 measured the difference: against a reference, judges given
the form as text or numbers found 9 or 10 of 12 faults, given pictures 5 to 7, given both 11; only
pictures found a dent. Four times that same day a picture was read wrongly (a near-plane cut and a
view's own stain taken for inside-out faces, a goblet's "gap", the cause of an edge between limbs).

A human eye does not send the brain pixels either: about 120 million receptors feed about a million
fibres, and the retina has already found edges, contrast, motion and change before the signal leaves
it. The engine can do that for an agent, and better than an eye, because it does not infer the scene
from light: it built the scene and knows it exactly.

## The principle: a number is trusted because its instrument is proved

A number the nerve gives is trusted for four reasons, all of them held by tests, none of them by
anyone looking:

1. **It is read from the engine's own data**: the corpus's tables, the skeleton, the mesh's
   positions and triangles, the field's values, the frame record. Never measured from pixels where
   the geometry exists. A measure of what was drawn (coverage, a cut by the near plane) comes from
   the frame record, as every fact about a frame already does (AGENTS rule 15).
2. **It carries its error.** Every number is given with its unit, what it was read from, and its
   bound: `exact`, `within ±e` (with e), or `estimate` (the engine's own, labelled so, as the
   research-gap rule says). A measure that cannot state a bound does not give a number; it says
   `not measured` and why. A share of nothing is never a pass (FORM.md's rule, made general).
3. **Its instrument is calibrated on known answers.** Each measure is run, in the gate, on a
   calibration set whose true values are known in closed form: the shape library's solids and plane
   figures (FORMAE.md: every form has closed-form measures), bodies drawn from the corpus whose
   dimensions are the tables', and seeded faults of known size (a dent of 2 mm, a limb 4% long, one
   triangle turned). A measure's stated bound must hold on every case of the set, and every seeded
   fault must be found at its size and place. A measure that fails its calibration fails the gate.
   This is what replaces "test the number afterwards": the instrument is tested once, always, and the
   number it gives is then used as it is.
4. **It is the same twice.** The same build gives the same numbers bit for bit, in debug and
   release, on both adapters where a GPU is involved (DETERMINISM.md). A number that moves between
   two runs of the same input is a defect of the measure.

An agent's own value never shows as the engine's (rule 15). A checker is given the numbers beside a
picture, never a picture alone for proportion (the blind test's rule).

## What travels along the nerve

Ordered as the eye's processing is: the coarse and certain first, the picture last. One call answers
all of it for a subject, under a ceiling of a few kilobytes, each part asked for or left out by name;
the rest is fetched by the part's own name when wanted.

| Stage | What it says | Read from | Exists today |
|---|---|---|---|
| **N1 Structure** | the skeleton as numbers: bone lengths and joint angles, each against the corpus for that body (in spreads), the balance of the pose, what is out of range and by how much | `specula-corpus` frame, `proportions`, `balance`; a kind's numbers for creatures | the measures exist; not yet one answer, not tied to a built model |
| **N2 Outline** | the form's outline in named views (front, side, top, and along any bone) as numbers: width and depth at fixed stations along the body (every 2% of stature, or of a part's length), against a reference band from the corpus or from a named reference model, with the station and size of every place outside the band | the mesh, or the field where there is one; the corpus for the band | **not built**: the queued "form probe that reports outlines as numbers" |
| **N3 Surface** | what is wrong with the surface, each with place and size: turned and folded faces, open edges, loose pieces, seams, razor edges, curvature extremes, left and right compared (the largest mirror distance, and where), a near-plane cut in a frame | the mesh; the form checks (FORM.md); the frame record | partly: the form checks; turned faces, symmetry and the near-plane cut are queued (QUEUE items 40, 41, 49) |
| **N4 Change** | between two builds, two frames or two ticks: what moved, by how much and where; over a run of ticks, the tracks of the joints, a planted foot that slides, contacts made and lost, the centre of mass against the feet | two builds' N1 to N3; the animation's pose per tick; physics contacts | **not built**; needed by everything in part 5 that moves |
| **N5 Attention** | a ranked list of the places the stages above found wrong, worst first, each with the engine's own crop of that place at full resolution in the form view that shows it (clay, curvature, normals), with its numbers beside it | N1 to N4; `sight_frame` with a camera the engine aims | **not built**: what a model's vision cannot do for itself (it cannot look closer) |
| **N6 The picture** | the whole frame, in the world view and a form view, for what no measure asked about | `sight_frame`, `sight_orbit` | built |

## The order of making, and what the nerve checks at each step

FABRICA.md's order, with the stickman first, is what makes the nerve's job small: a form that is
right by construction leaves the nerve only to confirm it and to catch the exception.

| Step (FABRICA.md) | The nerve holds it with |
|---|---|
| 1. Numbers set up the form | N1: every dimension inside its measured range, before anything is built |
| 2. The skeleton (the stickman) | N1: bone lengths and joints against the numbers they came from: `exact` |
| 3. The base surface round it | N2 against the corpus's band; N3 (no turned face, no fold, no loose piece) |
| 4. A resize is a change of numbers | N4: only what the change should move moved, by what it should |
| 5. Detail at named places | N2 and N3 at the anchor, against the detail's own bounds |
| 6. One mesh, its levels and its rig | N3 at every level of detail; N4 over a pose's ticks (the rig bends without losing volume) |

Sculpting by hand then becomes what the owner said: the rare case a person asks for, for detail past
what the generators give.

## What is built first

In part 4, in this order, each a small slice with a review by a model that did not write it:

1. **The number record** (a few hundred lines in `specula-core` or the studio): the type every
   nerve number is, with unit, source and bound, and the rule that no measure returns a bare float.
   The form checks and the corpus's proportions move onto it.
2. **The calibration set and its gate test**: the closed-form shapes, the corpus bodies, the seeded
   faults; every measure listed with the bound it claims; a test that fails when one does not hold.
   From then on a new measure is added with its calibration cases or not at all.
3. **N3's missing pieces**: turned faces (with the mesher's mend, the first of the order of
   2026-11-29, whose test "no turned triangle in any pinned sculpt" is this measure's first use),
   symmetry, the near-plane cut.
4. **N2, the outline as numbers**, with N1 joined to it in one answer: the probe the outline pass's
   review and the person's second slice are judged by.
5. **N5, attention**: the ranked list and the engine's crops.
6. **N4, change and motion**: before part 5, whose people, animals and machines all move.

One tool answers N1 to N5 (its name and family are set by the first slice's design, under rule 15:
bounded arguments, a ceiling on the answer, off the engine thread). Its first answer is short and
ranked, so that an agent reads the worst fault in the first few hundred tokens.

## What it is not

- Not a vision model inside the engine. Nothing learns, and nothing guesses what a picture shows: every
  stage reads geometry the engine made.
- Not a replacement for the picture. The picture stays (N6) for the gestalt and the fault nobody
  thought to measure, as the dent showed.
- Not a judge of taste. It says where a form departs from a reference and by how much; whether that
  is a fault or a style (a hero eight heads tall) is the project's style to say, as the corpus's
  `proportions` already leaves it.
