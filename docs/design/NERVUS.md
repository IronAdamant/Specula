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
ranked, so that an agent reads the worst fault in the first few hundred tokens. **Owed by that
slice:** the tool is where calibration is enforced, not the source scan (which guards against
ordinary forms only; "The calibration set"). It emits a reading only when its instrument's name is
in the calibrated set the gate ran, and otherwise `not measured: uncalibrated instrument`; a reading
made by arithmetic (no instrument) only when every reading it was computed from was emitted.

## The number record (built 2026-12-05: items 1 and 2 above)

**Where and what.** `specula_core::numerus`. Every crate that measures depends on `specula-core`
already, so no new edge is needed; the studio was the other choice and is unreachable from
`specula-corpus` and `specula-model`. (`mensura` is the gate's speed reference in `tools/examen`, so
the record is *numerus*, the number.) A measure answers a `Measured`, which is
`Result<Reading, NotMeasured>`: a number with its bound, or why there is none. A `Reading` holds a
value, a `Unit` (`ratio`, `count`, `m`, `m2`, `m3`, `kg`, `yr`, `s`, `deg`, `rad`, `px`; the
engine's angles are radians, degrees are for what a table or a person states), what it was read
from (at most four sources named, then "and N more"), the instrument that read it, and a `Bound`:
`Exact`, `Within(e)` or `Estimate`. `Exact` means the binary number the f64 holds is the truth; a
decimal the f64 cannot hold (a table's `0.1`) is read by `Instrument::decimal`, within the print's
rounding and half the float's step. Its fields are private: **a bound comes only from an
instrument** (`exact`, `within`, `decimal`) or from the record's own arithmetic;
`Reading::estimate` is open to anyone and claims nothing. A value that is not a finite number is
never a reading.

**Arithmetic, each bound proved and held against exact truths.** `add` and `sub` (the sum of the
bounds and the sum's rounding, found exactly by TwoSum: exact stays exact where nothing rounded),
`scale` by an exact constant and `mul` of two readings (TwoProduct; the unit kept where one is: m ×
m is m², m × m² is m³, anything by a ratio or a count is itself; any other pair is not measured),
`ratio` of one unit (`(ea + |a/b| eb) / (|b| − eb)` and the quotient's rounding; not measured when
the divisor's bound reaches zero: a share of nothing is not a number). Any estimate in makes an
estimate out; another unit is not measured. **A reading made by arithmetic names no instrument**
(`by` is absent): a sum of five dimensions is not "corpus.dimension", whose claim is for one read.
`against(Band)` says `Inside` only when every value the bound allows is inside, `Outside` with by
how far (a reading), `Straddles`, or `Unknown` (an estimate, another unit): never a pass. Whether a
truth is within a bound (`holds`, `holds_dd`) is decided exactly (the sign of a sum of floats, as
an expansion), never by floating comparison. Every bound is rounded outwards by whole float steps.
A product (`scale`, `mul`) is measured only inside the range where TwoProduct is exact: no factor
or product near overflow, and a product of 0 only when a factor is 0 (one that underflowed to 0
was read as an exact 0 until the second review: `exact(1e-200).scale(1e-200)`; it is not measured
now). The module's tests hold each operation against truths computed in double-double or integers
on fixed random inputs, and at the ends of the range (subnormals, the largest floats, products
that underflow or overflow, bounds larger than the values) against exact binary numbers at every
corner the operands' bounds allow, not only that a bound is positive.

**JSON.** `{"value":0.412346,"within":0.000051,"unit":"m","from":"a mesh","by":"mesh.extent"}`;
`"exact":true` or `"estimate":true` in place of `within`; `"by"` left out when no instrument read
it; `{"not_measured":"why"}`. A value is printed to at most seven significant digits (values of
1e7 and over too) and no finer than a tenth of its bound; the bound to two
significant digits, widened by the value's rounding and rounded up, so what is printed is still
true (a test reads the text back and holds it); `-0` is never printed. A list (`Readings`) is
`{"unit":…,"from":…,"by":…,"read":{name:item,…}}` in one pass: its commonest unit once; one
source, or a table of sources that items name by index (`"from":2`, the first by nothing); one
instrument, or a table that items name by index (an item with no `by` was made by arithmetic).
Names in a list are unique (`push` refuses a second). Floats are written by `specula-core`'s JSON
(the shortest decimal that reads back to the same float: Rust's own, exact and the same on every
platform); the record adds only exact decimal formatting, so the same reading prints the same bytes
everywhere. `specula_corpus::proportions_read` of the typical female body (55 readings) prints
4,267 bytes, against 5,082 before the sources and instruments were tabled.

**Determinism, and why no fused multiply-add.** Only IEEE basic operations, square roots (correctly
rounded on every target), comparisons and exact decimal formatting: no platform maths, no hashed
containers. `f64::mul_add` is not used, and may not be: on this toolchain (windows-gnu) it is not
correctly rounded. The review's example: for a = 497171198.0026858 and b = fl(1/3), the residual
`mul_add(a, b, −a·b)` came out 2^32 units off where Dekker's exact product gives 0, so a TwoProduct
built on it would have reported a rounding that never happened (and its first fuzz run reported
1,645 false violations from it). Dekker's splitting is used instead. `crates/specula/tests/calibratio.rs`
holds this: `numerus.rs`, its folder and every `nervus` module call (or take as a value, after `.`
or `::`) no `mul_add`, `powi`, `powf`,
logarithm, exponential, trigonometry or rounding except through `dmath::`, and name no `HashMap`,
`HashSet` or `RandomState` (the number record is in `specula-core`, which the simulation crates'
clippy lists do not cover). Debug and release give the same bits by the same rule (Rust does not
reassociate floats); no test builds both yet.

## The calibration set

**Each crate that measures has a module `nervus`** whose instruments are private `static`s and whose
`calibrated() -> &'static [Calibrated]` lists each with the function that makes its cases (only the
module mints readings; the list hands out the name, unit and claim and runs the cases, never the
instrument). Today: `specula_corpus::nervus` (`corpus.dimension`, `corpus.row`, `frame.length`)
and `specula_model::nervus` (`mesh.volume`, `mesh.area`, `mesh.extent`). A `Case` is a reading,
the true value (with a low part where one float is not enough), an *allowance* (how far the input
itself is from the truth, derived for that case: a faceted sphere's shell, the rounding of points
to f32) and a *tight* (the loosest bound the case accepts, so a loose constant fails for being
loose).

**`crates/specula/tests/calibratio.rs`**, which the gate runs with the workspace's tests, runs every
crate's list (each crate also runs its own in its own tests) and fails when:

- a reading does not hold its truth within its bound and the allowance (decided exactly), a bound is
  looser than its case allows, a reading was made by another instrument or is an estimate, or an
  instrument has no case;
- **an instrument has no case that stresses its bound**: an allowance of at most a tenth of the bound
  and an error of at least a thousandth of it. Without such a case a bound set to zero or to a
  thousandth of itself passes (the first review seeded ten such faults and every one passed), since
  a case with no allowance on exact input has no error, and a case with a large allowance hides the
  bound in it. An instrument exact on every input is declared so (`Calibrated::exact_everywhere`),
  must read exact on every case, and must name a case where a naive computation is wrong: that case
  allows nothing for its input (so, holding, the reading is the truth) and the naive value differs
  from the reading;
- **the scan** of `crates/`, `games/` and `tools/` (by tokens: comments and every literal form are
  skipped, nested block comments, strings of any prefix raw or not (`b`, `c`, `r`, `br`, `cr`,
  any number of `#`), and characters and bytes with their escapes, a `\u{…}` read to its closing
  brace however long) finds an instrument made any other way
  than as the initialiser of a non-`pub` `static` in a `nervus` module (`nervus.rs` or a file under
  `nervus/`), named by a string literal, through the constructor (any spacing, across lines); or an
  alias (`as`) or a glob import of the number record; or the type imported outside a `nervus` module
  or re-exported; or a name declared twice; or a name declared and listed by no crate's
  `calibrated()`, or listed and not declared. The number record's own tests (`numerus/`) are the one
  named exemption. The first review's five evasions (a public static minted from another crate, a
  second static under a listed name, an alias, a spaced call, an instrument leaked at run time) and
  a comment that looks like a declaration are fixtures of the test: the five are refused and the
  comment is not read. So are the second review's four: a child file of a nervus module that
  reaches the type through `use super::*` without naming the record; a character's escape
  (`'\''`) and a raw C string (`cr#"…"#`) that threw the tokens off and hid what followed (from
  the determinism guard too); and an `include!` of a file the walk does not read. And the third
  review's: a `\u{…}` escape longer than eight characters (`'\u{1_F_6_0_0}'`) that hid what
  followed; `include!` and `#[path]` built from a macro's fragment (`$m!(…)`, `#[$k = …]`, also
  inside `cfg_attr`); a `#[path]` inside an inline module; a module named `target`; and
  `f64::mul_add` taken as a value (the determinism guard flags a platform-maths name after `.` or
  `::` whether or not a call follows). Every file of a
  nervus path is held whether or not it names `numerus`; any other file is held when it names it,
  so the musical `Instrument` of `specula-audio` is not read as this one. In the plain forms, no
  held file uses `include!`, no nervus module names a `#[path]`, and in any other file both may
  name only a `.rs` file the walk reads, by one literal (so it is scanned under its own path),
  never from inside an inline `mod NAME { … }` (rustc reads that from the module's folder). In
  every file read, a macro invoked through a fragment (`$x!`) and an attribute with a fragment in
  it are refused, but for one use allowed by its file and form: `#[$meta]` (and its matcher
  `#[$meta:meta]`) in `crates/specula-gpu/src/vk.rs`, whose every invocation is in that file and
  read. The walk skips a name beginning with `.` and only cargo's own target folders (one
  directly under the workspace root or directly beside a `Cargo.toml`); `src/target/mod.rs` is
  read.
  **What the scan cannot see:** a procedural macro's output (and `include_str!` handed to one); a
  `macro_rules!` macro defined outside the folders it reads; code outside `crates/`, `games/` and
  `tools/`; a `mod target;` in a file that sits beside a `Cargo.toml` (a build script, or a crate
  root placed there), which reaches the cargo target folder the walk skips; an instrument copied
  by `unsafe`; and a function of a `nervus` module that mints readings for any number it is given
  and is made public (the statics are private; what the module does with them is its review's to
  read).
  **The bar, by the lead's decision (2026-12-05):** the scan is a guard against careless and
  ordinary forms, not a proof against an author who sets out to deceive it. Each of three review
  rounds found new evasions of a textual scan, and that will not end: a scan of text cannot be
  made a complete reading of what rustc compiles. **The proof belongs at the boundary, and is
  owed to the slice that builds the tool exposing readings to agents (N1 to N5's one tool, "What
  is built first"):** the tool emits a reading only if its instrument's name is in the calibrated
  set the gate ran, and answers `not measured: uncalibrated instrument` otherwise; a reading with
  no instrument (made by the record's arithmetic) is emitted only when every reading it was
  computed from was. Not built yet.

| Instrument | Claims | Cases | The case that stresses it (error / bound) |
|---|---|---|---|
| `mesh.volume` | the rounding of each determinant and of the sum, per mesh from its own terms, widened by the rounding of computing it | 1,894: boxes, flat solids, spheres in their shells, the stretch and the dent, twelve jagged closed meshes at 0, 1e4 and 1e6 m (truths in integers), 2,000 thin tetrahedra drawn by a fixed generator (those on the grid and measurable) | a thin tetrahedron, 0.13 |
| `mesh.area` | the rounding of the cross products and of the sum, and then the whole doubled "for computing it" (the doubling `mesh.volume` no longer has): sound but loose, about 77 times its best case's error; a derivation without the doubling and the slack, and single slivers as an adversarial case reaching 0.1 of it, are owed to the next slice | 24 | a jagged mesh at 1e4 m, 0.013 |
| `mesh.extent` | exact, or the difference's rounding found by TwoSum | 65 | a tetrahedron spanning 66 bits, 1.0 |
| `corpus.dimension` | each coefficient's print (half a unit of its last digit) times its input, the float's step, and the arithmetic | 1,182: every length of the typical bodies against the means; five parts against the stature on 37 bodies; every length of two bodies against the farthest value the printed table allows | the farthest value, 1.0 (the five-part identity alone reaches 0.32) |
| `corpus.row` | a row's printed digits; the line adds the slope times the stature's own bound | 52: the survey's identities on means and lines | a mean from its parts, 0.83 |
| `frame.length` | the arithmetic's rounding along a path | 728: 3-4-5 paths, an ankle above its sole, a whole figure, level and turned, and random frames with truths in double-double | a random frame's knee to hip, 0.16 |

**Why `mesh.volume`'s bound is no longer doubled.** Its derivation (9 u of each determinant's
products' sizes, the sum's n + 1 u, over 6) was doubled "for computing it". That made the bound twice
what the derivation proves, and the best case then used 0.002 of it: the jagged spheres' many
roundings cancel. The rounding of computing a bound of positive terms is at most (n + 16) u of it,
so it is widened by 2(n + 16) u (under 1e-9 at the four million triangles measured). A thin
tetrahedron (one determinant, its products cancelling) is where the roundings are least cancelled:
2,000 of them, and the worst uses 0.13 of the bound. More is not to be had honestly: 9 u is the
worst case of five roundings and the inputs' differences, and a single determinant's error is
seldom over 2 u.

**What volume says of a sheet.** A mesh met on both sides (a two-sided sheet), or a solid that f32
has collapsed flat (a small box far from the origin), is closed and its faces cancel: its volume is 0
within its bound, which would read as a measured solid of no size. Such a mesh is **not measured**
(`not_measured`: its faces cancel). An open mesh is not measured; an inward one reads negative.

The seeded faults are found at their size: the 4% stretch reads 0.04 m on x (and 0 on y) and
0.04 m³, off only by 1.04's own rounding to f32; the 2 mm dent reads `−h² d` in volume exactly. **No
measure in this slice sees where a dent is**: volume sees how much was taken out, extent nothing.
The dent's place belongs to N2 and N3. The first review's ten faults that passed before (each bound
set to zero, halved or divided, a rounding left out of the arithmetic) are each failed now by a
case: the record is in the lane's notes.

**How a new measure joins.**

1. In the crate's `nervus` module (make one if there is none: `nervus.rs`), declare
   `static NAME: Instrument = Instrument::new("family.measure", Unit::…, "what it reads", "how its
   bound is derived");`. Not `pub`; the name a string literal, unique in the workspace.
2. Write the measure there, returning `Measured`, its bound derived from its own terms (never a
   constant), as `NAME.within(value, e, from)` or `NAME.exact(…)`; `not_measured(why)` where no
   bound can be stated.
3. Write a cases function whose truths are known apart from the measure (closed form, integers,
   double-double), with **at least one case that stresses the bound** (an input where the
   arithmetic rounds and the truth is exact: allowance at most a tenth of the bound, error at least a
   thousandth of it); or declare it exact on every input with `Calibrated::exact_everywhere` and a
   case where a naive computation is wrong.
4. Add `Calibrated::new(&NAME, cases)` to the module's `calibrated()`. A crate whose list is new is
   added to `lists()` in `crates/specula/tests/calibratio.rs` (the scan fails until it is).
5. Seed a fault in the bound (zero, half) and see the calibration fail before you trust it.

A measure that returns a plain struct (as N3's turned faces will) becomes records by giving each
number field its instrument (`TURNED.exact(count, "a mesh")` for a count; an area or angle with its
derived bound) and a `to_readings() -> Readings` beside its old `to_json`, its old fields kept.

**Owed to the slice that makes the tool.** The measures are not a tool yet. When one is: `volume`'s
test of closure keeps two ordered maps (the points and the edges) and takes about 1.5 s on 2 million
triangles (area 60 to 90 ms; the triangles themselves are read in place, nothing collected), so the
tool runs it off the engine thread (`Engine::offload`, AGENTS rule 15) with the triangle ceiling of
`MAX_TRIANGLES` (4 million) as its argument's bound.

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
