# Nervus: the engine as the agent's optic nerve

A plan, set on 2026-12-04, for how the engine prepares what it shows an agent so that the agent
can measure a form and trust the number, instead of judging a picture and testing the judgement
afterwards. Part of M6 part 4 ([ROADMAP.md](../ROADMAP.md), the item "The engine as the agent's
optic nerve"); done before part 5 begins. Built so far: the number record and its calibration (below).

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

## The number record (built 2026-12-05: items 1 and 2 above)

**Where and what.** `specula_core::numerus`. Every crate that measures depends on `specula-core`
already, so no new edge is needed; the studio was the other choice and is unreachable from
`specula-corpus` and `specula-model`. (`mensura` is the gate's speed reference in `tools/examen`, so
the record is *numerus*, the number.) A measure answers a `Measured`, which is
`Result<Reading, NotMeasured>`: a number with its bound, or why there is none. A `Reading` holds a
value, a `Unit` (`m`, `m2`, `m3`, `kg`, `yr`, `deg`, `ratio`), what it was read from, the instrument
that read it, and a `Bound`: `Exact`, `Within(e)` or `Estimate`. Its fields are private: **a bound
comes only from an `Instrument`** (`Instrument::exact`, `Instrument::within`) or from the record's
own arithmetic; `Reading::estimate` is open to anyone and claims nothing. A value that is not a
finite number is never a reading.

**Arithmetic, only what the first measures need, each bound proved.** `add` and `sub` (the sum of
the bounds and the sum's rounding, found exactly by TwoSum: exact stays exact where nothing
rounded), `scale` by an exact constant (TwoProduct, without a fused multiply-add), `ratio` of one
unit (`(ea + |a/b| eb) / (|b| − eb)` and the rounding; not measured when the divisor's bound
reaches zero: a share of nothing is not a number). Any estimate in makes an estimate out; another
unit is not measured. `against(Band)` says `Inside` only when every value the bound allows is
inside, `Outside` with by how far (a reading), `Straddles`, or `Unknown` (an estimate, another
unit): never a pass. Every bound is rounded outwards by whole float steps.

**JSON.** `{"value":0.412346,"within":0.000051,"unit":"m","from":"a mesh","by":"mesh.extent"}`;
`"exact":true` or `"estimate":true` in place of `within`; `{"not_measured":"why"}`. A value is
printed to the decimals that keep its rounding under a tenth of its bound and to seven significant
digits at most; the bound printed is widened by that rounding and rounded up, so what is printed is
still true (a test reads the text back and holds it). A list (`Readings`) says its commonest unit,
source and instrument once and each item only what differs. Floats are written by `specula-core`'s
JSON (the shortest decimal that reads back to the same float: Rust's own, exact and the same on
every platform); the record adds only exact decimal formatting, so the same reading prints the same
bytes everywhere.

**Determinism.** Only IEEE basic operations, square roots, comparisons and exact decimal formatting
(no platform maths), so `specula-corpus` and `specula-model`, simulation crates, hold it. Debug and
release give the same bits by the same rule (Rust does not reassociate floats); no test builds both
yet: holding it would need the gate to run the calibration test in release too and compare the
bytes of `the_same_input_gives_the_same_bytes`'s text.

## The calibration set

**The registry** is `specula_model::nervus::REGISTRY`: each instrument with the function that
makes its cases. A `Case` is a reading, the true value in closed form, an *allowance* (how far the
input itself is from the truth, derived for that case: a faceted sphere's shell, the rounding of
points to f32) and a *tight* (the loosest bound the case accepts, so a loose constant fails for
being loose). `crates/specula-model/tests/calibratio.rs`, which the gate runs with the workspace's
tests, fails when a reading does not hold its truth, when a bound is looser than its case allows,
when a reading was made by another instrument or is an estimate, when a listed instrument has no
case, and when any `Instrument::new("…")` in the workspace's sources is not listed. It lives in
`specula-model` because that is the highest crate holding an instrument; an instrument in the studio
or the engine moves the registry there.

| Instrument | Claims | Cases | Worst error |
|---|---|---|---|
| `mesh.volume` | the rounding of the divergence sum, per mesh from its own terms (≤ 6e-11 m³ on the cases) | 14: boxes exact and far from the origin, four flat solids, five spheres, a 4% stretch, a 2 mm dent | 0 on exact inputs; spheres within their shell (57% of it at its worst) |
| `mesh.area` | the rounding of the cross products and the sum (≤ 7e-11 m²) | 12: as above but the dent | as above |
| `mesh.extent` | exact, or the difference's rounding found by TwoSum | 26 | exact on every box; spheres within twice their chord error |
| `corpus.dimension` | the table's six printed digits times each input, and the arithmetic (≤ 0.012 mm) | 238: every length of both typical bodies against the mean; five parts against the stature on fourteen bodies | 43% of bound and allowance |
| `corpus.row` | a row's printed digits; the line adds the slope times the stature's own bound | 52: the survey's six identities on means and lines | 28% of the bound |
| `frame.length` | the arithmetic's rounding along a path (≤ 4e-15 m) | 8: 3-4-5 paths, an ankle's height and a whole figure, level and turned | 2% |

The seeded faults are found at their size: the 4% stretch reads 0.04 m on x (and 0 on y) and
0.04 m³, off only by 1.04's own rounding to f32; the 2 mm dent reads `−h² d` in volume exactly. **No
measure in this slice sees where a dent is**: volume sees how much was taken out, extent nothing.
The dent's place belongs to N2 and N3.

**Adding a measure.** Declare its `static Instrument` beside it with its claim, give it a cases
function whose truths are closed forms, and list both in `REGISTRY`. A measure that returns a plain
struct (as N3's turned faces will) becomes records by giving each number field its instrument
(`TURNED.within(count, 0.0, "a mesh")` for a count that is exact; an area or angle with its derived
bound) and a `to_readings() -> Readings` beside its old `to_json`, its old fields kept.

## What still returns a bare number (the later slices' work)

The proof moved onto the record is `specula_corpus::proportions_read` (the plain `proportions` is
unchanged and gives the same values to the bit; no tool printed proportions). Still bare:

- `specula-studio/src/form.rs`, `measure` → `FormFacts` (`edge_m`, `open_m`, `tangled_m`,
  `crease_m`, `razor_m`, `seam_m`, `smeared_m`, `relief`, `razor_share`, each `Loose`'s `size_m`
  and `gap_m`), printed rounded to 0.001 by `FormFacts::to_json` inside the asset facts
  (`facts.rs`, `AssetFacts::to_json`) that the studio's checks and tools print: moving it changes
  those answers; the old fields can stay beside a `read` object until readers move.
- `specula-studio/src/facts.rs`, `greatest_width` and the asset facts' sizes; `colour.rs`,
  `delta_e`, `saturation`, `chroma`; `built.rs`, the built model's record.
- `specula-corpus/src/check.rs`, `balance` (`margin`, `centre`, `ground`); `inertia.rs`,
  `centre_of_mass`, `parts`; `ansur.rs`, `Row::at`, `at_stature` (behind `corpus.row` now only
  where `nervus` reads them).
- `specula-formae`: `Spec::closed`, `Built::measures`, `Mesh::measures` (`Measures`), `Spec::error`,
  `Spec::facets`, `Mesh::rounds` (`turn_deg`), `chord_error`.
- `specula-model`: `facet.rs` (`sag_of`, the faceting record), `made.rs` (`area`,
  `triangle_area`), `caro.rs` (`bend_share`, `step_share`), `poly.rs` (`signed_area`),
  `scatter.rs` (`min_spacing`).
- The engine's measures of a frame and of light (`sight_frame`'s coverage, `perf_light`): not
  surveyed in this slice.

## What it is not

- Not a vision model inside the engine. Nothing learns, and nothing guesses what a picture shows: every
  stage reads geometry the engine made.
- Not a replacement for the picture. The picture stays (N6) for the gestalt and the fault nobody
  thought to measure, as the dent showed.
- Not a judge of taste. It says where a form departs from a reference and by how much; whether that
  is a fault or a style (a hero eight heads tall) is the project's style to say, as the corpus's
  `proportions` already leaves it.
