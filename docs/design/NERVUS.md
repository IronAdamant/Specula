# Nervus: the engine as the agent's optic nerve

A plan, set on 2026-12-04, for how the engine prepares what it shows an agent so that the agent
can measure a form and trust the number, instead of judging a picture and testing the judgement
afterwards. Part of M6 part 4 ([ROADMAP.md](../ROADMAP.md), the item "The engine as the agent's
optic nerve"); done before part 5 begins. Built so far: the number record and its calibration, and
the first slice of N1 and N2 (below).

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
7. **The proof as an instrument** (`intervallum` and `certa`, on the main line since 2026-12-06,
   DISTANCE_FIELDS.md 7.14; no mesher uses them). Next: an enclosure of `caro`'s evaluation, to
   replace the counted slack by a proved bound: derived in DISTANCE_FIELDS.md 7.15 with its build
   list. **Built: items 1 to 5** (the derived numbers enclosed, `inclusio::Derived`; I5 to I7,
   `intervallum::potentia`; I4, `inclusio::join`; a part's enclosure, `inclusio::Parts`; the
   body's, `inclusio::Body`), used by nothing but their tests. **Item 9, the cost slice, is begun**
   (the root's search): 41 to 48 µs a culled reading (71 to 78 before it by the same test; 87 to
   249 µs as review 2 measured items 4 and 5) against 1.3 µs in `f32`, about 16 to 19 s a station
   of 400,000 readings. The instruments switch only under 20 µs, which is not met; the cull is
   now the largest part left (DISTANCE_FIELDS.md 7.15, its cost and build item 9). **Not built:
   items 6 to 8, 10 and 11** (calibration against `certa`, B checked at build, G1 against the old
   constant, `ambitus` and `cujus` on the enclosure, measured and written).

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
and `specula_model::nervus` (`mesh.volume`, `mesh.area`, `mesh.extent`; and in
`nervus::sectio`, its own list, `skeleton.point`, `skeleton.length`, `skeleton.direction`,
`outline.breadth`, `outline.depth`, `outline.tape`; a section's area is not read from a mesh:
"The skeleton and the outline as numbers" says why). A `Case` is a reading,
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
| `skeleton.point` | half the f32 step of the coordinate built on, `h(x̃)` | 612: every coordinate of the median man's skeleton as his recipe asks for it, a random skeleton of 40 bones within 2 m and one 1 km out | a coordinate 1 km out, 0.999 |
| `skeleton.length` | the ends' rounding to f32 as vectors and `4u` of itself | 102: the same bones, the truth the asked ends' distance in double-double | the median man's head, 0.77 |
| `skeleton.direction` | `2(η_a + η_b)/(L̂(1 − 4u)) + 6u|û_k|` | 303: the same bones' components (bones of no length left out) | a random bone's x, 0.27 |
| `outline.breadth` | `2d + 2u B̂`, `d = δ_P + η` | 20: an inscribed capsule at its head, quarters and tail and in its cap; two capsules bent 60° (the bones meet at 120°), three stations each, four with two loops; a section with a front, a back, an offset and squareness 3, three stations; the mesher's capsule at resolution 48, three stations; a peanut; a zigzag of ±4 mm about a circle | the zigzag, 0.997 (the capsule's cap 0.79; the mesher's capsule 0.012: its `√3 h` is loose) |
| `outline.depth` | `d + 2u |D̂|`, in front and behind | 40: the same stations, in front and behind | the zigzag behind, 0.997 (the capsule's cap 0.79; the mesher's 0.012; the shaped section's 0.06 to 0.10) |
| `outline.tape` | `2πd + (n + 4)u Ĝ`, the hull's perimeter, no convexity assumed (Cauchy) | 20: the same stations, with the peanut (not convex) and the zigzag (its loop 3.4 times the circle's length); the shaped section's truth bracketed by polygons of 4,096 points | the zigzag, 0.996 (the capsule's cap 0.76; the peanut 0.33; the mesher's 0.004) |
| `field.breadth` | the sum of the `+U` and `−U` support intervals of certified discs (inner chain and outer chain), padded by `η` and `4u` of the ends; rests on caro's slack | 14: a round capsule at 0.25, 0.5 and 0.75 (1 mm) and at 0.5 (3 mm), the same read through a field off by 0.99 of its slack each way, a skewed capsule, bent limbs at three stations, 7.12's section at three, two bones read whole ("The field outline run") | the capsule at the worst slack away from zero, 0.998 (the bound 0.79 of the expected width) |
| `field.depth` | `[max (V(a_i) + r⁻_i), max V(b_i)]`, in front and behind, padded as above | 28: the same stations, in front and behind | the same capsule behind, 0.999 (7.12's section behind 0.71 to 0.73) |
| `field.tape` | `[per conv{p_i}, per conv{b_i}]`, `(n + 4)u` and `2πη + 4η`; no convexity assumed | 14: the same stations | the same capsule, 0.997 (the two bones, not convex, 0.80) |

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

## The skeleton and the outline as numbers (N1 and N2, first slice: 2026-12-06)

The first part of N1 and of N2, as instruments with derived bounds and calibrations; no tool yet
(the tool is "What is built first"'s, with the boundary check owed there). The code is
`specula_model::nervus::sectio`. What the note left open and this slice decided is marked
*decided*, with the reason.

**Words.** `u = 2⁻⁵³`, the unit roundoff of `f64`. A body's skeleton is a list of named bones,
each with a parent earlier in the list (or none), a head `a` and a tail `b`, and a side direction
(caro's: the bone's breadth is measured toward it). The recipe gives each coordinate as a number
`x` (an `f64`), and the body is built on `x̃ = fl₃₂(x)`, the `f32` nearest it. For an `f32` value
`y`, `h(y) = 2^(E(y) − 24)` with `E(y)` its binary exponent (`2⁻¹⁵⁰` for 0 and the subnormals):
half its step, so `|x̃ − x| ≤ h(x̃)` whatever `x` rounded to `x̃` (at a power of two the step below
is half the one above, and `h` takes the larger). A bone has at most `caro::MAX_PARTS` = 64 bones
(twins of mirrored bones counted) and each at most `caro::MAX_STATIONS` = 8 stations: every
answer is bounded by those.

### N1: the skeleton

For each bone: its name, its parent's name, its head and tail (six coordinates), its length and
its direction (three components). *Decided:* the reading's value is the built body's (`x̃`: what
the field and the mesh were made from), and its bound covers the number asked for (`x`), which is
the truth a calibration holds it against. **The number asked for is the `f64` the recipe's JSON
parsed to**, not the decimal written: the recipe reads a number as `f64` and rounds that to `f32`,
so the body is built on `fl₃₂(x)` of that `f64` and no rounding of the decimal is in between to
account for (and the person's recipe prints each `f64` so that it parses back to itself). A
skeleton's stations must rise along each bone, no two the same (as caro asks of a bone's
sections), and a list of readings with one name twice is an error, never a reading dropped.

- **A coordinate** (`skeleton.point`, m): `x̃`, within `h(x̃)`.
- **The length** (`skeleton.length`, m): `L̂ = fl(√(d₀² + d₁² + d₂²))`, `d_k = fl(b̃_k − ã_k)`. The
  vectors asked and built differ at each end by at most `η_a = ‖h(ã)‖₂` and `η_b = ‖h(b̃)‖₂`
  (`h` of each coordinate), so by the triangle inequality `|L̃ − L| ≤ η_a + η_b` (`L̃` the length
  of the built bone, `L` of the one asked). Computing `L̃`: each difference rounds once (`u`
  relative), each square once, two sums of positive terms, a root: the sum is within `5u` of
  itself (to first order; `(1 + u)⁵ − 1`), the root halves that and rounds once more:
  `|L̂ − L̃| ≤ 3.5u L̃ ≤ 4u L̂`. **Bound: `η_a + η_b + 4u L̂`**, rounded up by whole steps.
- **The direction** (`skeleton.direction`, ratio): `û_k = fl(d_k / L̂)`. For two vectors `p`
  (asked) and `q` (built), `|p/|p| − q/|q|| ≤ |p − q|/|q| + ||q| − |p||/|q| ≤ 2|p − q|/|q|`, and
  `|p − q| ≤ η_a + η_b`; each component is at most the vector's length. Computing it: `d_k` one
  rounding, `L̂` `3.5u`, the division one: `6u |û_k|`. **Bound: `2(η_a + η_b) / (L̂(1 − 4u)) +
  6u |û_k|`**. A bone shorter than caro's least length (`LEAST_LENGTH`, 1e-6 m) has no direction:
  not measured (the same test as the frame the outline cuts by).

### N2: the outline at the skeleton's stations

**Where.** A bone's stations are its own sections' places `t` (the body's own stations, where it
has them), else `t ∈ {0, ¼, ½, ¾, 1}` (*decided:* the section stations are where the body was
given its sizes, so the outline is read where it was asked for). The station's point is `c = ã +
t (b̃ − ã)`; its plane `P` passes through `c` square to the bone, `e = (b̃ − ã)/L̃`; in it, `s` is
the side (the bone's side made square to `e`, or caro's fallback: X, or Z for a bone along X) and
`w = e × s` is the front. Coordinates in the plane are `(U, V) = ((p − c)·s, (p − c)·w)`.

**The cut.** A vertex is above when `(p − c)·e ≥ 0`, else below (a vertex on the plane counts
above: so every triangle has none or two edges that cross). A crossing edge gives the point where
its straight line meets `P`. In a triangle wound counter-clockwise from outside, with its lone
vertex `k` (the one on its own side), the segment runs from the point on edge `(k, k+1)` to the
point on edge `(k+2, k)` when `k` is above, and back when it is below: then the solid's section
lies to the left of every segment seen from `+e` (by the winding alone, with no arithmetic to go
wrong). Points on one edge are one point; segments joined at points are a **loop**. A loop's
**winding** about the bone's point (`U = V = 0`) and its **area** (`½ Σ a × b` over its segments)
need no order of the segments.

**Which loop.** *Decided:* the loop that winds round the bone's point (the least in area when
several do: a hole's loop winds the other way); when none does, the one whose segments come
nearest it, at what distance. The answer says how many loops the plane cut and which was read.

**The loop guard.** Before anything is read, the chosen loop must be one closed cycle: every
point of it with exactly one segment in and one out. Else the station is **not measured**, with
the reason (`not one closed cycle`, and how many segments in and out). A face wound inward gives a
point two segments out; a missing face, one in and none out; and with either, the winding, the
loop's choice and every bound below rest on nothing (review 2: a cylinder with one face turned was
taken as holding the bone and its area read 6.5 times outside its bound). Held by a cylinder of
64 points with one face of its side turned or removed, on the ray the winding is counted along and
across from it: all four come back not measured, the intact one reads. The guard refuses nothing
on the calibration (every station still read) and nothing on the median man (every station of
every bone, held in `sectio_homo`). A fused section is closed and manifold, and passes it
("Known fault" below).

**The readings of the loop** (each through its own instrument):
`outline.breadth` = max U − min U; `outline.depth`, in front = max V and behind = −min V (from the
bone, so a section off the bone reads its offset); `outline.tape` = the perimeter of the loop's
convex hull, a tape drawn tight round it (*decided:* the hull's and not the loop's own length,
because the loop's length has no bound against the surface: a mesh within any distance of a
surface can zigzag to any length; and the survey's girths are tapes). **The tape is not the
length of the section's curve**: the two are equal where the section is convex and differ
wherever it has a concavity (on the peanut below by 0.0255 m, 5.4%: a tape of 0.4741593 m round a
curve 0.4996183 m long). It was called the girth until review 2; it is named the tape so that no
caller takes it for the curve's length. The area the loop encloses
is **not measured** from a mesh (below).

**What the mesh is to the surface: `δ_P`.** Every bound below is in terms of one number given with
the mesh, `δ_P`: *the read loop and the surface's loop in the same plane are each within `δ_P` of
the other* (their Hausdorff distance in `P`). It is not the instrument's to know: it is a fact of
how the mesh was made, derived for each kind of mesh:

- *A polyhedron whose vertices lie on the surface* (the calibrations'): the plane's cut of each
  face is a chord inside the surface, so `δ_P` is the largest sag of those chords in the plane,
  in closed form for each shape (a ring of `N` points on a circle of radius `r`: `r(1 − cos π/N)`;
  a sphere's lat-long faces at height `z`: from each face's circumradius), plus what rounding the
  vertices to `f32` moved (each mesh is made on its bone as built, its ends rounded to `f32`, so
  the bone's own rounding is not in `δ_P`; each vertex at most `m`, so every point of a face at most `m`; a face
  square to the plane moves its cut by at most `2m`, a face of slope `g` to the plane by `(1 + g)m`).
- *The engine's mesher* (dual contouring, `sdf.rs`): **it states no tolerance.** What it does
  guarantee: every vertex is kept in its own cell (clamped to the cell's box), and every face lies
  in the four cells round an edge whose two samples differ in sign. Those four cells make a box
  `2h × 2h × h` round the edge (`h` the cell), and the edge holds a zero of the sampled field, so
  **every vertex of the mesh is within `√3 h` of the sampled field's surface** (the box's far
  corner from the edge's farthest point). **That is shown for the vertices only** (review 2): not
  for the points of the faces between them, nor for the sheet polygons and their weld; on the
  median man's `lods[0]` a certified probe of every vertex (12,454) found the farthest at 0.199
  `√3 h` and none past it, which is evidence, not a proof for the faces. The other way: a surface
  point `x` whose surface has a reach at least `√3 h / 2` has balls of that radius touching it
  inside and outside; each holds a sample (no point is farther than `√3 h / 2` from one), the two
  samples differ in sign, and a mesh that separates the inside samples from the outside ones
  crosses the segment between them, within `√3 h` of `x` (not shown: that the mesh separates
  them). The sampled field is the exact one within its rounding `σ` (caro's `slack`,
  `2⁻¹⁴(|x|₁ + W)`, counted and tested, not proved line by line: DISTANCE_FIELDS.md 7.6), which
  moves the surface by `σ_d ≈ L σ` (`L` the field's divisor, the least slope of the field at its
  surface taken as `1/L`). **On the median man `σ_d` is about 2.0e-4 to 2.8e-4 m** (review 2's
  probe: the slack at the four girth stations' bone points is 1.58e-4 to 2.22e-4 m, the divisor
  1.25), about 1% of his `√3 h` (2.76e-2 m); the first slice took it as 1e-6, 200 to 280 times too
  small. So **`δ = √3 h + σ_d` is the engine's own estimate** on a real mesh, under those
  assumptions (a reach of `√3 h / 2`, a mesh that separates its samples, a slope of `1/L`, the
  faces as near as their vertices): not a proof, and loose: the mesher's vertices lie much nearer
  than that where the surface is smooth.
- *From 3D to the plane.* `δ` is a distance in space; the cut is in a plane. Let `r̂` be the
  direction in `P` from the bone's point, and `κ` the least of `n · r̂` over the surface near the
  station (`n` its unit normal). A point of the plane `a` from the surface along `r̂` is at least
  `κ a` from it, so in the plane, along `r̂`, each loop is within `δ_P = δ/κ` of the other (given
  that the section is star-shaped round the bone's point and the mesh separates in the plane as in
  space). **`κ` is an estimate, not a bound** (review 2, 200,000 samples of the plane's own `κ`):
  the formula `2AB / (A² + B²)` is the in-plane `κ` of a centred ellipse (`p = 2`) and nothing
  more. Squareness lowers it (a square section `A = B` reads 0.943 at `p = 4` and **0.825 at
  `p = 12`, where the formula gives 1**; 2:1 at `p = 12` reads 0.566 against 0.800); a middle off
  the bone lowers it (a circle with its middle `0.5 r` off reads 0.866, **`0.9 r` off reads 0.436,
  where the formula gives 1**); and a back of its own changes it (the calibration's shaped section,
  0.818, where a sampler that ignores the back and the offset gave 0.944). The slope `g` it is
  divided by is a chord's in the test that uses it, where the bound needs the surface's own: at a
  station caro's slope is the harmonic mean of the neighbouring chords (DISTANCE_FIELDS.md 7.1),
  and inside a piece it reaches 1.5 to 2 times the chord. So a `δ_P` from `κ` is an estimate; on a
  body with offsets or square sections it can understate `δ_P` by up to 2.3 times. A proved `κ`
  needs the field's own normals with a proved slope, or the field's instrument, which needs no
  `δ_P` at all (review 2's design).

**The bounds.** With `d = δ_P + η`, where `η = 2⁻²⁸ (R + |c|₁)` (`R` the most `|p − c|₁` of the
loop's edges' ends) covers the arithmetic of the frame, the heights and the points on the edges
(each a few `u` of those sizes, through a slope of `(1 + g)/κ` up to `2¹⁶`):

- **Breadth: `2d + 2u B̂`** (the difference's rounding, `u B̂`, taken twice as the code does). The breadth is the sum of the loop's support functions at `s` and
  `−s`; two sets within Hausdorff distance `d` have support functions within `d` in every
  direction (no convexity needed).
- **Depth in front, behind: `d + 2u |D̂|`**, the support function at `w` and at `−w`.
- **Tape: `2πd + (n + 4) u Ĝ`** (`n` the hull's corners), **with no convexity assumed** (review
  2's derivation, re-derived and checked by a probe there). For compact sets `X` (the read loop)
  and `K` (the surface's section) at Hausdorff distance at most `d`:
  1. each point of `X` is within `d` of `K`, so their support functions satisfy `h_X ≤ h_K + d`,
     and in the same way `h_K ≤ h_X + d`;
  2. a set's support function is its hull's, so `|h_conv X − h_conv K| ≤ d` in every direction;
  3. by Cauchy's formula a convex `C` has perimeter `per(C) = ∫₀^{2π} h_C(θ) dθ`;
  4. so `|per conv X − per conv K| ≤ 2πd`.

  No convexity of `K` is used, and the constant is sharp (concentric circles of radius `r` and
  `r + d`). The reading is the tape round the section, the hull's perimeter; the chord polygon of
  the cut reads under it, within the bound. What still needs the section's shape is `δ_P` itself:
  carrying the mesher's distance in space into the plane ("From 3D to the plane") needs the
  section **star-shaped about the bone's point**, which is weaker than convex. Probed on a peanut
  (two discs of 5 cm, middles 4 cm either side, 256 points of the exact curve), with the
  convexity test that stood here removed: inscribed, `δ_P` 9.6e-6 m, the tape read within 0.33
  of its bound; with 1 mm and 3 mm of radial noise, 0.68 and 0.78. The convexity test refused all
  three, and is gone. The calibration holds the inscribed peanut (0.33 of its bound).
- **Area: not measured from a mesh** (*decided* after the second review, 2026-12-06). The
  bound that was here, `(Ĝ + 2πd) d + πd² + …` by Steiner's formula, needs the surface's loop
  convex, and the read loop simple, wound one way and winding round the inner parallel set
  `C ⊖ d`. Nothing a mesh gives proves any of those. The test that was meant to refute
  convexity (a point deeper than `2d` inside the hull) is only a necessary sign, and a
  counter-example passes it: a gear of radius 0.1 m with 196 teeth, notches `1.8 d₀` deep
  (`d₀` = 4 mm), cut from a mesh whose ring runs `0.98 d₀` outside it with spikes to `0.85 d₀`
  inside at the notches (`δ_P` 4.46e-3 m, sampled and about 11% over the exact). Its deepest
  point lay `1.83 d₀` inside the hull, under `2d`, so the area was read: 0.0339119 ± 3.10e-3 m²
  against a true 0.0292342, **off 4.68e-3, 1.51 times its bound**, with nothing to say so (the
  tape and the breadth held on the same mesh). One turned face on a cylinder put the area 6.5
  times outside its bound (the loop guard now refuses such a loop). So `outline.area` is off the calibration
  list and the instrument is gone; a section's `area` says `not measured` with the reason. It
  returns with the instrument read from the field (review 2's design: balls free of surface on
  each ray, which bound the area from above with no convexity, and from below once the inside is
  covered).

**What the calibrations hold** (`sectio`'s cases, run by the gate with the other instruments):
an inscribed capsule (circles of `2πr` at every station of its cylinder, and a station in
its cap at height `z`, a circle of radius `√(r² − z²)`), two capsules bent 60 degrees (the bones
meet at 120; stations away from the join, where four of the six planes also cut the other limb: two
loops, the right one read), a
section with a front and a back of different depths, an offset middle and a squareness of 3 (its
perimeter held between the inscribed and the circumscribed polygons of 4,096 points on
the exact curve: those brackets are the truth's own stated error), the engine's mesher's capsule
(the `√3 h` bound), a peanut (two discs and a neck: a section that is not convex, its tape the
hull's `2πr + 4c`), a zigzag (a ring alternating `r ± d` about a circle, `d` = 4 mm: every point
within `δ_P = r − (r − d) cos(π/256)` of the circle both ways, its loop 3.4 times the circle's
length), and the skeleton of the median man as his recipe asks for it.

**The seeded faults the calibration fails on** (`every_seeded_fault_fails_the_calibration`, each
held to fail at a named case): the plane tilted 5° (the capsule); the largest loop read in place of
the one that holds the bone (the bent limbs); an edge's crossing taken at its midpoint, `λ = ½`
(the capsule's cap; review 2 found it also fails the head and tail); and the tape taken as the
loop's own length (the zigzag, which was added for it: before it no case failed, since every loop
of the calibration lay near its hull; the peanut now catches it too).

**On a person** (`crates/specula-model/tests/sectio_homo.rs`): the median man built from his
recipe's `body` shape, cut at the stations of his thigh, calf, upper arm and forearm. **The test
reports and does not hold**, since on his mesh the bound rests on estimates (`√3 h` for the faces,
`σ_d`, `κ` and `g`, above): it asserts that the loop guard refuses none of his stations and that at
each of the four the loop read holds the bone and its tape is measured, and writes the four lines
to the file `SPECULA_SECTIO_HOMO_REPORT` names. On 2026-12-06 (with `σ_d` = 2.8e-4 m, `κ` from the
section asked with its back, offset and squareness, `g` twice the steepest neighbouring chord): the
tapes read 0.28 to 0.39% over his measured girths, within estimated bounds of 35 to 59% of the
girth (his cell about 1.59 cm). Review 2's prototype of the field's instrument bracketed the same
four tapes within the shape's 2% (resting on the tested slack), where this one says nothing.

**Known fault: a station where the limb is fused with its neighbour** (review 2; mended
2026-12-06 for a mesh with its field beside it). Where a limb joins the trunk, the plane square to
the limb at its head cuts the limb and the trunk as one closed, manifold loop: it winds round the
bone's point, passes the loop guard, and `section` reads and labels it as the limb. On the median
man (`lods[0]`): `thigh_l` at `t = 0` (the recipe's own hip-joint station) reads 3 loops, the one
chosen holding the bone, **breadth 0.3427 m against an asked 0.159** (2 × 0.0797) and a tape of
1.019 m against about 0.64 for the asked section (an ellipse of 0.0797 by 0.1229); at `t = 0.05`
the same (0.343, 1.023). `upperarm_l` at `t = 0` reads a breadth of 0.254 and a depth in front of
0.445 m, the trunk's. **The mend:** `sectio::section_beside` takes the body's flesh beside the mesh
and labels each point of the chosen loop by the one rule of both outline instruments ("Whose
surface: own, joined, another's" below); a loop any point of which is certainly another part's
surface is **not measured**, every reading saying `fused with another part` and naming the parts
with how many of the loop's points are theirs and the arc; points joined with another part (or not
certainly either's) are reported in `Section::joined` by part and arc, and read. `section`, with
no field, is kept for meshes that have none, and still has the fault. On the median man, of his 70
stations read through `section_beside` (`cujus_homo`'s report), **15 are fused** (both thighs and
upper arms at `t = 0`, the thighs also at 0.041 and 0.105, where the legs are not yet parted, both
clavicles and feet and soles at 0, the chest at 0.508), 44 joined and 11 own. Before the rule was
one, 40 were fused, almost every joint's end among them, some by one tied point (`thigh_l` at 1: one
of 59 points nearer `shin_l`): those were ties in the join, and are now joined. The four girth
stations are not fused and read as before (the readings' code is unchanged; only a fused station's
are withheld). `the_loop_at_a_limbs_join_with_the_trunk_is_not_measured` still passes.

**Left of N1 and N2 after this slice:** joint angles and the corpus's bands (N1's table); the
named views (front, side, top) and stations every 2% of stature with a reference band (N2's
table); a tighter mesher bound (from the field at the cut's points and a proved slope, which the
parked proof work has the pieces of); the tool that hands these to an agent (with the
calibrated-instrument check at its boundary).

## The outline read from the field (N2's second instrument: 2026-12-06)

The mesh instrument above needs `δ_P`, and on the engine's mesher that is an estimate. A body made
by `caro` has a field, and the field says, at every point it is read, how far that point is at
least from the surface. This instrument reads a station's section from the field alone, with **no
mesh and no triangles**, and gives each reading as an interval that holds the truth whatever the
section's shape: no convexity and no star shape is assumed **for soundness** (a reading never
excludes the truth for the section's shape). **In practice** a section that is not star-shaped
about `c` (a ray crossing the surface more than once, or a wall along a ray) is **not proved**: the
chain cannot go round it. Review 1's hook (a round bone with a bridge to a 300 degree arc of
discs) is refused at every band from 1e-5 to 1e-2 m (bar a 1 cm band on a hook scaled to 2.5 mm),
and a fin 4 mm proud of a 5 cm circle is refused at every band under 1 cm; the hook is held as a
refusal by the instrument's tests. The two bones side by side of the calibration are a section
that is not convex, but star-shaped about the bone's point. The code is
`specula_model::nervus::ambitus` (*ambitus*, the way round). Review 2 of the first slice designed
it and ran a prototype (`C:/lv/lanes/rev-nerv2/2/`); this is that design, derived.

**Words.**

- `H`: the body's exact field, of the numbers `caro` stores (7.5 and 7.9's `H`, held at `T` and
  divided by 7.9's `1 + Λ/2`). The solid is `S = {H ≤ 0}`, the surface `Z = {H = 0}`.
- `F̃(q)`: what `caro::Flesh::value` returns at a point `q` of `f32` coordinates (the field is only
  ever read at such points). `σ(q) = 2⁻¹⁴ (|q|₁ + W)`: caro's slack, `W` = `Flesh::scale`, worked
  out here in `f64` and rounded up.
- The station: the bone, `t` along it, its point `c`, its frame `(e, s, w)` and its plane `P`,
  exactly as the mesh instrument takes them (`sectio::frame`): the two instruments read one plane.
  In `P`, `(U, V) = ((x − c)·s, (x − c)·w)`, and `d_θ = s cos θ + w sin θ` is the ray at angle
  `θ` from the side toward the front.
- `C`: **the component of `S ∩ P` that holds `c`**: the section of the limb at its station. Its
  readings are those of the mesh instrument: the breadth `h_C(s) + h_C(−s)`, the depth in front
  `h_C(w)` and behind `h_C(−w)` (`h_X(u) = sup_{x∈X} x·u`, the support function, measured from
  `c`), and the tape `per(conv C)`, the perimeter of its hull.
- `W`: the band, the distance between the two points read on each ray (the caller's).

**What is used of `F`, and where each is proved.**

1. **`H` is 1-Lipschitz**: 7.3 (2) for a bone, 7.5 (1) for the join of bones, 7.8 for widths that
   fall at joints, 7.9 (5) for the join of any number of parts with groups; holding at `T` (a
   least with a constant) and the division by `1 + Λ/2 ≥ 1` keep it so.
2. **Free balls** (2.3's argument): if `H(q) > 0`, no point `y` with `|y − q| < H(q)` has `H(y) ≤
   0`, since `H(y) ≥ H(q) − |y − q| > 0`; the open ball `B(q, H(q))` lies in `{H > 0}`, outside
   the solid. If `H(q) < 0`, `B(q, −H(q))` lies in `{H < 0}`, inside it. Nothing else of the
   field is used: not that it is a distance, not its slope, not the section's shape.
3. **The slack**: `|F̃(q) − H(q)| ≤ σ(q)`. **This is the instrument's one unproved input.** It is
   counted in caro (7.6, "In `f32`": about 350 rounding units of the 1,024 the factor `2⁻¹⁴`
   allows) and held by caro's tests against a reference in `f64`; it is not proved line by line.
   On the median man's limbs `σ` is 1.6e-4 to 2.3e-4 m. Every interval below rests on it, and the
   answer says so in its source. The factor `2⁻¹⁴` is caro's own constant (`caro::SLACK`), which
   the instrument and its calibration both read, so a change of it moves them with it. **What
   review 1 measured:** about 1.1 million points on the typical man and woman (every limb bone's
   station planes at seven places along it, 90 rays each, from 3 mm inside to 3 mm outside the
   surface and 1 mm off the plane, and 200,000 points near each body) against the `f64`
   reference: the worst `|F̃ − H|` was **0.0002 of `σ`**. So the slack is about 5,000 times the
   error it covers, and it, not the field, sets the instrument's floor (on the thigh a 1 mm band
   reads `|v|` = 2.2e-4 against `σ` = 1.8e-4). It stays counted and tested, not proved. **The way to
   remove it** (a pointer, not this slice; derived in DISTANCE_FIELDS.md 7.15, its enclosure built,
   the instruments not yet switched to it): evaluate
   the exact field of caro's stored numbers (`E` there) at each point read in interval arithmetic
   rounded outward (`intervallum`), and read that enclosure in place of `F̃` with `σ`; it would
   lower the floor by orders. A reading is then about `E`'s body, given the build's bounds B
   (B1 to B5 there, checked at build by its item 7) and the proofs of 7.3 to 7.13; it says nothing
   proved about `F̃`'s zero set or the mesh. Until then the instrument is **certified given caro's
   slack** (review 1's words): every interval holds for the exact field of caro's stored numbers
   provided `|F̃ − H| ≤ σ` at the points read; it rests on B as well, unstated until 7.15.

**A disc certified free.** At a point `q` read: `v = F̃(q)`; `q` is certified *inside* when `v + σ
< 0` and *outside* when `v − σ > 0` (else it is not certified). Its ball has radius at least `|v| −
σ` (3). Its height off `P` is `z = (q − c)·e`, and a ball of radius `ρ` cut by a plane `|z|` from
its centre leaves a disc of radius `√(ρ² − z²) ≥ ρ − |z|`. So the disc of centre `(U(q), V(q))`
and radius

`r = |v| − σ − |z| − 3η`,  `η = 2⁻⁴⁶ (|c|₁ + |q − c|₁ + |v|)`,

when positive, lies in `P ∩ {H < 0}` (inside) or `P ∩ {H > 0}` (outside). `η` is 128 `u` of the
sizes: it covers the `f64` rounding of `q − c`, the three dot products, the frame's departure from
a turn (a few `u` a component) and the subtractions that make `r`, each a few `u` of those sizes.

**Two discs overlap** when `|p − p′| (1 + 10⁻¹²) < r + r′` (the factor covers the distance's
rounding). The segment between overlapping discs' centres lies in their union (the part of it
within `r` of `p` is in the first, and the rest is shorter than `r′`).

**The chains.** On rays `θ₀ = 0 < θ₁ < … < θ_{n−1} < 2π`, each ray `i` has an inner certified
disc `D⁻_i` (centre `a_i`, radius `r⁻_i`) and an outer one `D⁺_i` (`b_i`, `r⁺_i`), read at
`t_i ∓ W/2` along the ray, `t_i` the crossing as found (below). A ray is kept only if its inner
disc overlaps the last kept ray's inner disc and its outer disc the last outer disc. The outer
chain is **closed** when `D⁺_{n−1}` overlaps `D⁺_0`. A **trace** of inside discs runs from `c`
out along ray 0 (the first, read at `c` rounded to `f32`, must hold `c`: `|a| (1 + 10⁻¹²) < r`,
checked, the station refused if not), each overlapping the next, the last overlapping `D⁻_0`.

- *Inside.* The trace's and the inner chain's discs form a connected set in `{H < 0} ∩ P` that
  holds `c`, so it lies in `C`; so do their closures (in `S`, connected, meeting `C`). Hence
  `h_C(u) ≥ max_i (a_i·u + r⁻_i)` for every unit `u`, and `conv C` holds the points `p_i = a_i +
  r⁻_i d_{θ_i}` (each on its disc's rim), so `per(conv C) ≥ per(conv{p_i})` (perimeter grows with a
  convex set: Cauchy's `∫ h`).
- *Outside.* By overlap the closed polygon `B = b₀ b₁ … b_{n−1} b₀` lies in the outer discs, so in
  `{H > 0}`, and does not meet `C`. If `B` winds round `c` (winding number not 0; counted from the
  points, and `c` is at least `−(v_c + σ_c) > 0` from `B` by (1), far beyond the count's
  rounding), `c` lies in a bounded component of `P ∖ B`; `C` is connected, holds `c` and misses
  `B`, so it lies in that component, and every bounded component of `P ∖ B` lies in `conv{b_i}`
  (a point outside the hull leaves to infinity along a line that misses the hull). Hence `h_C(u) ≤
  max_i b_i·u` and `per(conv C) ≤ per(conv{b_i})`.

**The readings**, each an interval `[lo, hi]` given as its middle within half its width, rounded
outward (every sum one `u`, a hull's perimeter `(n + 4) u` of itself as in the mesh instrument; a
point a hull drops within a few `u` of an edge changes its perimeter by at most twice that, inside
`2πη`):

- **depth in front** (`field.depth`): `[max_i (V(a_i) + r⁻_i), max_i V(b_i)]`; **behind**: the
  same with `−V`;
- **breadth** (`field.breadth`): the sum of the intervals for `+U` and `−U`;
- **tape** (`field.tape`): `[per conv{p_i}, per conv{b_i}]`.

**Where a chain does not close, nothing is said.** The step to the next ray is `Δθ = 1.6 min(r⁻,
r⁺)/|b|` (two discs of radius `r` overlap across a chord under `2r`; 1.6 leaves room), at most
0.25 rad. A ray that finds no certified pair, or whose discs do not meet the last ray's, halves the
step; under `10⁻⁷` rad the station is **not proved**, with the angle (radians and degrees), the
discs' radii and `σ` there. A trace that does not reach `D⁻_0`, a bone's point that is not
certified inside, and an outer chain that does not wind round `c` are not proved, each with its
numbers. A pair whose inner point reads under its slack (`|v| ≤ σ`: the band under the field's
floor there) is refused with the band that would serve, estimated from the field's slope on that
ray (`W σ / |v|`, the engine's estimate).

**Why the area is not given.** `C` lies inside `B`, so its area is at most what `B` encloses: an
upper bound. The number record's bound is two-sided, and the lower bound needs a cover of the
inside of the inner chain by certified discs (a filling, not a ring); that is not built. So the
area stays `not measured`, as from a mesh.

**The crossing on a ray.** The first ray's crossing is found by stepping out from `c` by the free
balls (`t += 0.9 (−v − σ)`, which is also the trace), then a bracket. Each next ray starts from the
last crossing `t_g`: the two points `t_g ∓ W/2` are read and the crossing `t̂` interpolated between
them (the line through their values); the pair is kept if it is *centred* (below), else it is read
again about `t̂`, twice at most, and failing that a bracket is grown (doubling) and narrowed
(Illinois' false position) to `W/16` and the pair about it read and re-centred the same way. Where
the crossing is found does not enter any certificate (the discs certify themselves); it decides
how tight the intervals are, and whether the chain can go on.

**The search keeps the chain** (review 1 of this slice found it did not). Two consecutive kept
rays, `Δθ` apart, read their pairs at `t ∓ W/2` and `t′ ∓ W/2`; their inner centres lie at `ρ =
t − W/2` and `ρ′ = t′ − W/2` along the rays (the outer at `+W/2`), so

`|p − p′|² = (ρ − ρ′)² + 4ρρ′ sin²(Δθ/2)`,  and the discs overlap if `|t − t′| + ρ̄ Δθ < r + r′`

(`ρ̄` the larger distance; the point's rounding to `f32` and its height off `P` add a few `u`). The
two terms are the gap **along** the rays and the gap **across** them. Halving the step drives the
second to 0, never the first: `|t − t′|` tends to the distance between where the two pairs sit
relative to their crossings. The first search kept a pair up to `W/16` off its crossing; the next
pair, re-centred, sat that far from it along the ray, and where the band is near its floor the
discs are smaller than `W/16` (on the median man's mid-thigh at 1 mm: a pair 63 µm off, discs of
7.0e-5 and 1.4e-5 m against a centred 4.2e-5), so no step closed it. Hence the rule: **a pair is
kept only when its own crossing `t̂` lies within half its least disc `m = min(r⁻, r⁺)` of its
middle.** Then, with `t*` the crossing on each ray, `|t − t′| ≤ |t* − t*′| + (m + m′)/2 + |e −
e′|`, where `e` is the interpolation's error (the field's bend over the band, the same on two
near rays), and `(m + m′)/2 ≤ (r + r′)/2`; so the overlap holds once `|t* − t*′| + |e − e′| + ρ̄
Δθ < (r + r′)/2`, and each of those terms goes to 0 with `Δθ` where the ray crosses the surface
once and the field read moves with the point as `H` does (its rounding error, about 0.0002 of `σ`
where review 1 measured it, is far under the discs: the engine's estimate, not proved). Halving
the step reaches it. Near the floor `m` is small, the pair is read again, and where the band is at
the field's floor on a ray (`|v| ≈ σ` with the pair centred) no pair is centred: the station is
refused there, with the field's slope along the ray and a band that would serve. Nothing of the
certificates changed: every kept ray still overlaps the last, and the chain still closes.

**How wide, on a round bone.** On a section that is a circle of radius `R` about `c`, with a field
that is the distance (a caro bone of constant round sections, `L = 1`), the crossing is found
within `ε = W/16 + 2σ`, every inner disc reaches out to at least `R − 2σ − |z| − 3η`, and every
outer point is within `R + W/2 + ε`; the rays nearest a direction miss it by at most half a step,
which loses `R Δθ²/8 ≤ 0.32 (W/2 + ε + σ)² / R`. So **each support interval is at most `ω = W/2 +
ε + 2σ + 0.32 (W/2 + ε + σ)²/R` wide** (and a little for `z` and `η`, under 1e-7 m), the breadth's
`2ω` and the tape's `2πω` (the hull of points at least `R′` out with gaps `Δθ` holds the circle of
radius `R′ cos(Δθ/2)`). The calibration asserts these widths. On a section that is not round, or a
field steeper or shallower than the distance (the body's divisor 1.25, 7.13's local `L`, a ray
that meets the surface aslant), the discs shrink by the field's slope along the normal and by the
cosine of the ray to the normal, and the widths grow by the same factors.

**What it costs.** Two readings a ray where the last crossing serves, four where it must be read
again, about ten where a bracket is grown. The rays number about `∮ |b| dθ / (1.6 r̄)` with `r̄ ≈
κ W/(2L) − σ` (`κ` the cosine of ray to normal, `1/L` the field's slope there), so about `1.25 P L
/ (κ W/2 − Lσ)` for a section of tape `P`: **inversely as the band less its floor `2Lσ/κ`**, and
without bound as the band comes down to it (the prototype: 1,513 readings at 3 mm on the median
man's mid-thigh, 22,168 at 1 mm, none closing at 0.6 mm). Which part each crossing belongs to costs
one reading of each part near it (below), taken as each ray is kept and counted with the rest
against the ceiling (review 1 found them read after the loop, outside it). **A station is refused past
400,000 readings** (the ceiling), with the share of the circle closed so far and the band that
would fit, estimated from that share (the engine's estimate). Its answer is bounded: four readings,
the counts, and at most 16 spans of rays named by part.

**Which part a ray's surface is.** At each kept ray's crossing `x` (half way between its two
points, so within `band/2` of the surface) the ray is labelled by the one rule of both outline
instruments ("Whose surface: own, joined, another's" below): **the bone's own**, **joined with** a
part (or not certainly either, counted with joined), or **another's**, by name. A station any of
whose rays is certainly another's is **not measured**, each reading saying `fused with NAME` and
the angles: the component `C` there is the limb and its neighbour as one, which is exactly the
mesh instrument's known fault. Joined spans are reported, not refused. It is taken at the kept
rays' crossings only: a neighbour's surface lying wholly between two rays lies within the annulus
the discs leave (about a band wide), so it moves the readings by under their width, and the
certificate holds whatever the label.

### The field outline run (2026-12-06)

**The calibration** (`ambitus::calibrated()`, listed in `crates/specula/tests/calibratio.rs`): 14
stations, each read at its truth in closed form, with each case's `tight` set to the width the
derivation above expects. "Error" is the truth's distance from the middle over the reading's
half-width; "share" is the half-width over the expected one. From the cases' report
(`SPECULA_AMBITUS_CASES_REPORT`):

| Station | Error of the bound (breadth, front, back, tape) | Share of the expected width | Rays, readings |
|---|---|---|---|
| capsule r 0.05 at 0.25, band 1 mm | 0.941, 0.936, 0.937, 0.936 | 0.81 | 410, 824 |
| capsule at 0.5, band 1 mm | 0.916, 0.917, 0.916, 0.913 | 0.79 | 416, 836 |
| capsule at 0.75, band 1 mm | 0.895, 0.896, 0.893, 0.891 | 0.77 | 421, 846 |
| capsule at 0.5, band 3 mm | 0.966, 0.969, 0.964, 0.965 | 0.84 | 137, 277 |
| capsule at 0.5, read at the worst slack away from zero | **0.998, 0.996, 0.999, 0.997** | 0.79 | 415, 834 |
| capsule at 0.5, read at the worst slack toward zero | 0.837, 0.837, 0.837, 0.830 | 0.79 | 457, 918 |
| a skewed capsule r 0.04 | 0.450, 0.444, 0.457, 0.451 | 0.51 | 512, 1,028 |
| bent limbs, upper at 0.25 | 0.816, 0.812, 0.814, 0.812 | 0.71 | 443, 890 |
| bent limbs, lower at 0.5 | 0.716, 0.707, 0.707, 0.710 | 0.64 | 478, 960 |
| bent limbs, lower at 0.75 | 0.691, 0.681, 0.681, 0.686 | 0.62 | 488, 980 |
| 7.12's section (front, back, offset, squareness 3) at 0.25 | 0.328, 0.496, 0.728, 0.321 | 0.37 to 0.49 | 934, 2,921 |
| the same at 0.5 | 0.334, 0.499, 0.737, 0.323 | 0.37 to 0.50 | 923, 2,883 |
| the same at 0.75 | 0.321, 0.486, 0.717, 0.313 | 0.37 to 0.49 | 950, 2,967 |
| two round bones side by side (not convex), read whole | 0.906, 0.917, 0.918, 0.824 | 0.82 to 0.89 | 932, 6,460 |

No bound is wider than the derivation expects (every share under 1). The certificate is also held
directly (`certify`, the one function `read` and the checks call; it checks the discs' places, not
their sides: that each disc is certified inside or outside is checked where it is read, a ray's pair
in the search and the trace's discs as they are laid, and no disc reaches `certify` without it):
discs placed by hand that overlap
round the point are certified; the same with the outer discs 1 % short of touching (a polygon edge
between two of them then leaves their union), a chain with a gap at its closure, and one that does
not wind round the point are refused; a disc read 5 mm off the plane is no wider than its ball's
cut; review 1's hook (a section of one piece that is not star-shaped about the bone's point) is
refused at 0.1, 1 and 3 mm. Five seeded faults each fail a case or a direct check: the slack
taken as 0 and a disc's radius taken as `|v|` the worst-slack capsule; the inside's sign the
capsule; a disc's height off the plane dropped the disc read off the plane; the overlap loosened
by 2 the discs just apart (review 1's two seeds, which had passed every case). Refused, by the
instrument's tests: the bent limbs' lower bone at its head, `fused with 'upper'` with the angles
(read whole, it is measured); a band under the field's floor 10 m out, and bands out of range, with
numbers; a disc at the bone's point that does not hold the point.

**The median man** (`crates/specula-model/tests/ambitus_homo.rs`; report in
`SPECULA_AMBITUS_HOMO_REPORT`). Each station is tried at a band of 1 mm, else 1.25, 1.5, 2 or 3. The
certified interval holds his section's tape (resting on caro's slack, above). The mesh's tape is
the mesh instrument's on his built mesh at the same station, with `δ_P = (√3 h + σ_d)/κ` (an
estimate, as `sectio_homo` takes it); its stated bound is ±0.175 m (±0.200 m at the thigh), about
`2π δ_P`. "Mesh less middle" is the mesh's tape less the interval's middle: the mesher's error
there is that number to within the interval's half-width. Readings and evaluations are the release
run's after the search was mended (review 1's first fix); debug gave the same bits for every
reading. The time is the station's, its refused bands included.

| Station | Band | Certified tape (m) | Measured girth (m) | Within 2%? | Mesh tape (m) | Mesh less middle (mm) | Readings + of parts | Release time |
|---|---|---|---|---|---|---|---|---|
| thigh_l, middle (t 0.5) | 1.25 mm | [0.51835, 0.52573] | | | 0.52271 | +0.67 | 22,253 + 36,130 | 0.051 s |
| thigh_l, thigh (t 0.17) | 1.5 mm | [0.62102, 0.62962] | 0.6251 | within (the whole interval) | 0.62632 | +1.00 | 31,318 + 37,328 | 0.069 s |
| shin_l, middle (t 0.5) | 1 mm | [0.35049, 0.35548] | | | 0.35359 | +0.61 | 2,162 + 3,534 | 0.001 s |
| shin_l, calf (t 0.3) | 1 mm | [0.39038, 0.39540] | 0.3923 | within | 0.39344 | +0.55 | 2,462 + 3,241 | 0.002 s |
| upperarm_l, middle (t 0.5) | 1 mm | [0.34944, 0.35499] | | | 0.35269 | +0.47 | 3,853 + 10,265 | 0.004 s |
| upperarm_l, upper arm (t 0.45) | 1 mm | [0.35557, 0.36128] | 0.3581 | within | 0.35918 | +0.76 | 4,971 + 13,227 | 0.005 s |
| forearm_l, middle (t 0.5) | 1 mm | [0.25342, 0.25913] | | | 0.25781 | +1.53 | 4,517 + 5,514 | 0.001 s |
| forearm_l, forearm (t 0.25) | 1 mm | [0.30765, 0.31320] | 0.3101 | within | 0.31144 | +1.02 | 3,373 + 6,032 | 0.002 s |

Every mesh tape lies inside its certified interval, so on these stations the mesher's error is not
resolved below 2.5 to 4.3 mm (the half-widths); its stated bound is 45 to 70 times the interval's
half-width. **Not proved at 1 mm: both thigh stations, at the field's floor.** Review 1 found the
first account here wrong: the refusals at 1 mm ("the step fell under 1e-7 rad" near 0.058 and
0.050 rad) were the search's, not the floor's (above, "The search keeps the chain"). With the
search mended, the chain at the mid-thigh closes 1 mm up to 0.979 rad and at the girth station up
to 0.702 rad, and stops there because the band is at the field's floor on those rays: the field's
slope along the ray falls to 0.365 and 0.380 (its gradient 0.387 and 0.416, the divisor 1.25 and
the bone's own `L`; the ray 19 to 24 degrees off the normal), so the pair centred on the crossing
reads `±1.826e-4` against a slack of `1.825e-4` (and `1.898e-4` against `1.898e-4`): a floor of
`2σ/slope` ≈ 1.0 mm. The refusal now says so, with a band that would serve. The chest at 1 and 2
mm (read whole) is refused the same way: at 0.153 and 0.317 rad its ray meets the surface 33 and
58 degrees off the normal, where the chest's field joins the parts beside it, the slope along the
ray 0.458 and 0.228, a floor of about 1.0 and 2.0 mm. Nothing was refused at every band, and no ray
met another part. The mid-thigh reads at 1.25 mm and the girth station at 1.5 mm (refused at 1.25
mm, at 1.142 rad, the same way), where both were read at 2 mm before. The thigh's girth station is
**joined with `hips`** over 0.245 rad (86 rays in two spans), reported, not refused: there the
hips' own field reads within the join's width of the thigh's, the join's fill shapes the surface,
and **the certified tape is the body's surface there, the join's fill included**, not the thigh
alone (`C` is the section of the whole body's field). Where that matters, the joined spans say
over what angle.

## Whose surface: own, joined, another's (2026-12-06)

Both outline instruments ask, at a point near the body's surface, which parts make the surface
there: the field outline at each kept ray's crossing, the mesh instrument at each point of the
loop it cut. Before this they asked it two ways (the field outline: another's where another part
reads less than the bone by any amount, joined where it reads up to `K` more; the mesh instrument:
fused where one point reads less by any amount) and disagreed on one station: `thigh_l` at 1 was
measured by the first, joined with `shin_l` on every ray, and refused by the second, one of 59
points nearer `shin_l` (review 1 of the field outline, its fix 2). One rule now answers for both
(`nervus::cujus`), derived here from DISTANCE_FIELDS.md 7.8 and 7.9.

**Words.** `a_i` is part `i`'s own value (`Flesh::part_field`: 7.3, 7.4, 7.13; 1-Lipschitz), `K`
the body's width (`Flesh::smooth`). A body with no seam (`Flesh::seams` 0) joins at one level,
`G = J_K(a)`. A body with seams puts its parts in groups (7.8, "Where three or more bones meet"):
`V_g = J_{K_g(x)}` of group `g`'s values, `G = J_K` of the `V_g`, with `0 ≤ K_g(x) ≤ K`; a part no
seam joins is a group of its own, and then `V_g` is its value (7.9 (4) with one value). The body's
field is `(G ∧ T)/div`; near the surface `G` is far under `T` and the division keeps zeros, so the
surface is `G = 0`. A part's **share** at `x` is `∂G/∂a_i` = its group's share in the outer join
times its own in its group's (7.9 (5) and the chain rule); where it is 0, 7.9 (6) says more: the
part is left out and the number is the same. **Which parts make the surface at a point is which
parts have a share there.**

**The bone's parts.** caro numbers the parts `PartOf::Bone(i)` (skeleton bone `i`'s flesh) and
`PartOf::Swell(k)`; a swell is an ellipsoid set on a bone (`Swell::bone`) and is that bone's flesh
(7.4: a calf, a forearm's belly). So `S`, the bone's own parts, is its bone part and every swell on
it (`Flesh::part_bone`, made crate-visible for this rule; nothing caro computes changed). Let `o`
be the least value in `S` and `m′` the least value outside it, `a_b` the bone part's own value.

**Lemma (a member that takes part holds its join above its value less the width).** If `a_i` has a
share in `J_k(a)`, then `J_k(a) > a_i − k`. *Proof.* By 7.9 (7), `J_k = m + λ − k/2 − Σ (λ − d_j)²
/ (2k)` over the values that take part, whose `λ − d_j` are positive and add to `k`; a sum of
squares of positive numbers is at most the square of their sum, `k²`, so `J_k ≥ m + λ − k`. A
share means `d_i < λ`, so `J_k > m + d_i − k = a_i − k`. ∎ (Sharp: one value near share 1, `a_i`
just under `k` above it.)

**(ii) Another's.** A part `i` of `S` has no share where any of these holds:

- **(A1)** a part `p` of `i`'s group reads `a_p ≤ a_i − K` (its group's join leaves `i` out: 7.9
  (6) at `K_g ≤ K`);
- **(A2)** the body has no seam, or `i` is alone in its group, and some part reads `a_j ≤ a_i − K`
  (`V` of `i`'s group is `a_i`, `j`'s is at most `a_j` by 7.9 (4), and the outer join leaves `i`'s
  out);
- **(A3)** a part `j` of another group reads `a_j ≤ a_i − 2K`. *Proof.* If `i` has no share in its
  group, done. Else by the lemma `V_{g(i)} > a_i − K_g ≥ a_i − K ≥ a_j + K ≥ V_{g(j)} + K`, and the
  outer join leaves `g(i)` out (7.9 (6)). ∎

The surface is **another's** where every part of `S` has no share: then `G` is a join of the
other parts alone. The least part of `S` can only be left out by a part outside `S` (nothing in `S`
reads below it), so the part named is the least outside `S`. **So the width for a pair is `K`
within one group, or where either is alone in its group, or in a body with no seam; and `2K` for
parts of two groups of which the bone's has more than one part.** That `2K` is the least that can
be said from the two values: a group of two whose values differ by just under `K` gives the upper
a share near 0 and holds `V` near the lower, and a part of another group just under `K` below that
reads just under `2K` below the upper, which still has a share. (The previous builder's guess, `K +
3/2 max K_g`, is replaced by this proof.)

**(i) The bone's own.** The surface is `S`'s alone (the join adds nothing from outside `S`) where
no part outside `S` has a share. That holds where every part `j` outside `S` reads

- `a_j ≥ a_b + K` where `j` is in the bone part's group (its group's join leaves it out);
- `a_j ≥ o + K` where `j` is alone in its group, or the body has no seam;
- `a_j ≥ o + K (1 + (1 − 1/n)/2)` where `j`'s group has `n ≥ 2` parts: `V_g ≥` its least `− (K_g/2)
  (1 − 1/n)` (7.9 (4)) `≥ o + K`, and the group holding `S`'s least has `V ≤ o`, so the outer join
  leaves `g` out.

So "every other part at least `K` above" is exact for parts alone in their group and not otherwise:
a group of `n` tied values dips under its least by `(K/2)(1 − 1/n)` (7.9 (4)'s equality) and then
takes part, up to `3K/2` as `n` grows. A part the instrument does not read (no part of its capsule
within caro's reach of the point, `Flesh::meets`) reads at least that reach (`F_i ≥ c_i`), which
stands in for its value: it can only make a point not certainly own.

**(iii) Joined.** Neither: the join's fill shapes the surface there.

**A point's uncertainty.** The rule is asked at a point read, not at the surface. The field outline
asks at its ray's crossing, half way between a point certified inside and one certified outside,
`band` apart: the surface crosses that segment within `δ = band/2` of it (and the point's rounding to
`f32`, `2⁻²² |x|₁` counted). The mesh instrument asks at a point of its loop. Its `δ_P` (the
caller's estimate of how far the cut is from the surface's, about 2.8 cm on the median man) would
leave nearly every point near a join uncertain, so each point's distance is **certified from the
field where it can be** (`cujus::within`): the body's field is read at `x ∓ e·n` (`n` the field's
slope at `x` laid in the plane and made unit, else the ray from the bone's point), `e` from a
quarter of a millimetre doubling to 1.6 cm; where both read beyond caro's slack with opposite signs,
the field, being continuous, is zero on that segment, so a surface point lies within `e` (and the
points' rounding) of `x`. That rests on the slack as the field outline does; where no `e` under
`δ_P` serves, `δ_P` is taken, and the section says how many of its points were (`Section::at_delta_p`).
`within` says which it gives (`Near::Certified` or `Near::Cap`, the caller's own cap); a certified
distance is never cut to the cap (it may pass it by the points' rounding), and a cap that is not a
distance is refused. A label asked with a `δ` that is not a distance (not finite, or negative) is
uncertain.
At most 14 readings of the field and 6 for the slope a point, counted (`Section::field_evals`, and
the parts' readings `part_evals`); joined parts past the 16 named are counted (`joined_left`). Each `a_i` is 1-Lipschitz, so at the surface point
it differs from its value at the point read by at most `δ`, and each is read within caro's slack
`σ(x)` (7.6, "In `f32`": counted and tested, not proved; the instruments' own footing). A
difference of two values, or of a value and `S`'s least, moves by at most `2(δ + σ)`. **A label is
certain only where its inequality holds with `2(δ + σ)` to spare**; else the point is
**uncertain**, and is counted with joined: an uncertain point is never called the bone's own and
never another's. Where no other part was read there, both instruments name its span `uncertain`
(`ambitus::UNCERTAIN`), never after the bone itself (two round bones 0.3 m apart, width 1 mm, keep
0.5 mm, band 2 mm: every crossing is so).

**What a station is.** The readings are the body's section that holds the bone's point; the
limb's own section only where the station is own. From the labels of its points (rays or loop
points):

- **own** where every point is certainly own: the readings are the bone's section, as stated;
- **joined over arcs** where some points are joined or uncertain and none is certainly another's:
  the readings are given, each arc reported by part and angles, and each reading's source says
  so: **the body's section there, the join's fill included**, not the limb alone. A caller may
  conclude only that they are **upper bounds of the limb's own breadth, depths and tape**: the
  body's field is at most every part's value (`J_k ≤` its least, at both levels), so the body's
  section holds the limb's own, and breadth, depth and a hull's perimeter grow with a convex set
  that holds another. Nothing below them follows;
- **fused**, not measured, naming the part, where any point is certainly another's.

**Why one point another's refuses (the strict choice).** The threshold the slice asked for, an arc
of another part's surface short enough that the readings' own bounds already cover it, has no bound
that can be proved from the labels. At a point certainly another's, `S`'s least reads at least `K`
above zero, so the body's surface lies at least `K` outside the bone's own flesh there; but how far
the other part's surface runs past the arc is not bounded by anything the instrument holds (at a
hip it runs on into the other thigh), and whether the point lies on the section's hull or in a
notch, so whether breadth, depth or tape move at all, is not known either. So a certain another's
point refuses, by itself. The tied points at a joint (`thigh_l` at 1, one of 59 points nearer
`shin_l`; the chest's two; the elbow's and the wrist's five to eleven) come out by the mathematics,
not by a count: a point nearer another part by less than the width for the pair is the join's fill
(iii), not another's surface.

**Held by test.** *In closed form* (`cujus::tests`): two round bones of radius 5 cm end to end at a
right angle, `K` 2 cm, one level; on the first bone's surface facing the second, `s` below the
joint, the first reads 0 and the second `s − r` (checked within the slack), so (i) to (iii) put own
from `s = r + K + 2(δ + σ)` up and another's from `r − K − 2(δ + σ)` down; with `δ` 1 mm, every
point of a half-millimetre grid from 2 mm to 0.2 m has the predicted label and the labels flip
within 10 µm of both boundaries. Seeded: the width halved and the `2(δ + σ)` margin dropped each
fail that case (seen). A swell on the bone is the bone's own. *Grouped* (`cujus::tests`, review 2
of the rule): a fork, a trunk (r 5 cm, 0.4 m up `Z`) with a limb alone along `+X` from its tail (r
3 cm) and a second limb from the same point toward `(−0.3, 0, 0.2)` (r 4 to 3.5 cm) joined to the
trunk with its own width `0.9 K`, so trunk and second limb are a group of two; `K` 2 and 4 cm. At
points near its surface round the joint (each bone's stations within about 0.2 m of it, 48 rays
each, `δ` 0.1 and 1 mm), every certain label is held against the join itself: at the surface point
and 24 points of the label's `δ`-ball, the body's join with the parts the label says have no share
set out of reach equals the full join bit for bit (6,468 own and 1,195 another's labels, none
differs). Seeded: (A3)'s `2K` taken as `K` (708 points differ) and the group-of-`n` own bound taken
as `o + K` (1,299 points, at `K` 4 cm) each fail it, and both pass the closed-form case and the
median man's. A third seed, `cujus::within` returning its cap always, fails `cujus_homo` (below)
at the thigh's girth station, not at the limb heads. *On the median man* (`cujus_homo`):
`thigh_l` at 1 and at its girth station, `upperarm_l` at 1 and at its girth station, have one
status from both instruments: joined with `shin_l`, joined with `hips`, joined with `forearm_l`, and
own; the four limb heads at 0 are fused by the mesh instrument and refused by the field outline.
Every station of every bone (70), by both (the report, release):

| Instrument | Own | Joined (or uncertain) | Fused | Refused for another reason |
|---|---|---|---|---|
| Mesh beside its field (`section_beside`) | 11 | 44 | 15 | 0 |
| Field outline (`ambitus::read`, `Parts::Own`, bands 1 to 3 mm) | 13 | 41 | 2 (the feet at 0) | 14 |

The two never contradict: every station the mesh calls fused the field calls fused or does not
measure (its chain or floor at every band: the thighs at 0, 0.041 and 0.105, the upper arms,
clavicles and soles at 0, the chest at 0.508), and the head at 0.25 is refused by the field and
joined by the mesh; the only other difference is the forearms at 0.85, own by the field and joined
by the mesh, whose points there are less certain (a certified distance larger than the field's half
band), never more. The field outline's eight readings above are unchanged in their bits and their
counts of readings (the label decides only whether a station is withheld, and none of them is).
Re-run after review 2's fixes (release and debug, the reports identical save the times): every
count above unchanged; over the 70 stations the mesh instrument labelled 28 points at `δ_P` (no
distance under it certified), with 90,462 readings of the body's field and 36,910 of parts.

## The mesh tied to the field (designed 2026-12-06; build items 1 and 2 built)

**The owner's ask (2026-12-06):** "link the mesh with the numbers and make sure they're accurate
and in one"; and, the same day, "a mesh skin linked to the nodes where numbers are". Today a
body's numbers live in its field (`caro`; read by `ambitus` and `cujus`) and its mesh is a
separate object that only approximates it (read by `sectio` and `inversa`). Nothing joins them: a
vertex does not know which bone made it, how far it lies from the true surface, or whether its
normal agrees with the field. This part designs **one record, the tie** (`vinculum`), that joins
every vertex and face of a body's mesh to the field, and every named place of the generator to the
mesh, each number with its bound. **It reads a mesh against the field it was made from; it changes
nothing of how a mesh is made** (the mesher is parked). What a fault of the mesher is, it reports by
address; it never mends one.

**Said plainly first** (corrected after review 1, `C:/lv/lanes/rev-nerv4/1/review1.md`, 2026-12-06):

- **Which body the mesh is tied to (T3).** The surface is `E`'s zero set (7.15's `E`, `H` below) for
  **this flesh's stored numbers**, in the field's frame, mapped into the model by the part's
  transform `A`; **given B** (7.15 E0: `|E| ≤ dist` and 1-Lipschitz rest on B, unchecked until 7.15's
  item 7) **and** given the reading (caro's slack today, `[E]` later). D1, D2, S and V4 rest on B
  today, not only the `[E]` path. The record's header and every instrument's source say so.
- **What a node is, in data (T9),** so that a face's nodes are added later as data without changing
  the record: a `name` (the generator's own address, the same name an agent writes to change it), a
  `kind`, a `bone`, an origin in the bone's frame (`t` unrestricted, so below the head or past the
  tail, plus an offset `(u, v)`), a **3D unit direction** in the bone's frame (or azimuth and
  elevation), the part whose surface is meant (own or any), the twin rule for `_r`, and three
  values: **asked** (the generator's number), **got** (on the field's surface, with its band) and
  **mesh** (the nearest point and its distance). Section 2.
- **A node is not placed, with its reason (T8),** where its crossing is another part's surface
  (the part named), or where the crossing cannot be certified (no outside point within the cap; a
  ray that cannot be traced). Section 2.
- **Where the join width is 0 (T6)** (a standing person's knee, elbow and wrist, and straight trunk
  joints, inside their seam discs: FABRICA `0cc51744`, section 1; `caro.rs:1049`) **the shares are a
  step, with no bound**: the least's share is 1 (ties: the code's order). Section 1, S.

**Decided by the lead on review 1's five questions (2026-12-06):**

1. **Shading a person from its field** (`op: "homo"` given `FieldNormals`) **and skipping the
   smooth-angle split are not this lane's:** they change built models (normals, vertex buffers,
   `Model::hash`, and through a person's reserve possibly the grid). Put to the owner as changes to
   built models (section 9). **Rule: the tie is never charged to a build's work and can never change
   a grid or a mesh** (T12): a person's grid is chosen with the charges after its mesh reserved
   (`procgen::Owed`, `recipe.rs:1414`), so a new charge there could lower the grid and change the
   mesh; the tie runs on request, offloaded, under its own ceiling.
2. **"Certainly joined" is not derived, so it is not claimed.** `cujus` keeps its three verdicts;
   the record names the third honestly ("not certainly own nor another's"). Splitting uncertain from
   joined is "derive it as text first", not in this build list (section 9).
3. **The nodes view is for the rest pose only in this lane.** A posed or animated body is refused
   with a named reason (a structured error) until the skin is bound and a node can follow its bone's
   pose. That is the next step after binding, not a permanent limit.
4. **One source.** The tie reads every part's value through caro's one interface (T13, section 1,
   S), and the skin-binding rule (FABRICA.md, "The skin bound to the bones, derived", on another
   branch) is to derive its weights from the same interface. Its cost: about 15 more readings a
   vertex on a person.
5. **The build list is reordered** as the review gives it (section 8): nodes from the field and the
   nodes view first.

**Decided: read after the fact, never carried through the build.** Between the mesher and the
built model a vertex is welded (`Shape::finalize_with_uvs`, 10 µm), split where faces turn past the
smooth angle, appended part after part (`MeshData::merge`), and at a coarser level moved to the
mean of its cell (`lod::cluster`). Carrying an attribute through all of that would touch every one
of those steps and still say nothing of where a moved vertex now is. So the tie is computed **on
the finished mesh of each level**, from three things only: the level's `MeshData`, the body's
`Flesh`, and the transform from the field's frame to the part's (`FieldNormals::to_part`, today
dropped after assembly). This is 7.15's choice (a posteriori) made for the mesh: it asks nothing of
what the build did, and stays true when the build changes.

**Words.** `H` the exact field of caro's stored numbers (7.15's `E`; NERVUS's `H` above), 1-Lipschitz
(DISTANCE_FIELDS 7.3 (2), 7.9 (3)), with `|H(x)| ≤ dist(x, Z)` (7.3 (3), 7.5 (3); 7.15's E0), where
`Z = {H = 0}` is **the surface**: the body, not the mesh and not the zero set of caro's `f32` value
(7.15: that set has no Lipschitz bound and is never what a certificate is about). `F̃(q)` and `σ(q)`
as in "The outline read from the field". A mesh point `y` (model frame) is read at `q = fl₃₂(A⁻¹ y)`,
`A` the part's transform. **A stored `f32` affine is almost never an exact similarity (T2)**, so no
similarity is asked for: distances are bounded through `A`'s least and greatest singular values,
`s_min` and `s_max`, computed from `AᵀA` in `f64` with their rounding counted (`s_min` rounded down,
`s_max` up). A distance `δ` in the field's frame is at least `s_min δ` and at most `s_max δ` in the
model. A singular or non-finite `A` is refused (`not measured: the part's transform cannot be
inverted`), as `FieldNormals::shade` refuses it, and so is an `A` not certified invertible in `f64`
(`AᵀA` not shown positive definite at `λ = 0`: a condition number `κ` past about `1e7`; review
rev-vinc/1). **A mirror** (`det A < 0`): the field's slope maps
to the model as `A⁻ᵀ ∇H`, whose outward sense holds for any invertible `A`; F1 reads a face's normal
from its winding in the model and compares it with that mapped slope, so the test needs no flip, and
a mirrored part whose winding the build did not reverse reads every face turned. **This body, given
B** (T3): the surface tied to is `E`'s zero set for this flesh's stored numbers, in the field's
frame, mapped by `A`; D1, D2, S and V4 rest on B (7.15 E0) and on the reading. `ρ(y)`: the rounding of `q` from the exact preimage, `2⁻²² |q|₁`
(cujus's `rounding`) plus `8u |A⁻¹| |y|` for the `f64` inverse, rounded up, with `|A⁻¹| = 1/s_min`
and `|y|` meaning `|y − t|` for an affine `A y = M y + t` (the code reads it as `|y| + |t|`). **That
second term is not the `f64` inverse's whole error** (review rev-vinc/1, finding 3). With `d = y − t`
exact (`f32` inputs), each cofactor rounded once (its products exact), `det` off by at most `4u S`,
`S = Σ_j |c0_j · cof0_j|`, and each numerator off by at most `4u |cof_k| |d|`, the inverse as
computed, `x̂`, holds `|x̂ − x| ≤ (4u S/|det| + u) |x| + 7u |d| / s_min`, with `S/|det| ≤ κ`; the
part `4uκ|x|` (the determinant's cancellation) is not in the `8u` term. **`ρ` as coded still
holds:** `2⁻²² |q|₁` is four times `q`'s own `f32` rounding (at most `2⁻²⁴ |q|₁`), and its spare
`3 · 2⁻²⁴ |q|` covers `4uκ|q|` for every `κ` under `4e8`, while the certificate forces `κ` under
`8.2e7` (at `λ = 0`, `η ≥ 4u max G_ii ≥ (4/3) u λ_max`, so `κ² < 3/(4u)`). The review's
measurements, in double-double over 48,000 near-singular matrices (`c0` near the plane of `c1` and
`c2`): the `f64` error up to 4.9e5 times the `8u` term, and `|q − x| / ρ` at most 0.236. The seed
that drops the `f64` term from `ρ` (R13) survives every test, and no test can decide it: that term
is never the one that carries `ρ`.

**One reading function, so that 7.15 drops in.** Every place below that reads the field reads it
through one function, `side(q) -> [lo, hi]`: today `[F̃(q) − σ(q), F̃(q) + σ(q)]` (resting on caro's
slack, counted and tested, not proved); after 7.15's item 9, `[E_lo(q), E_hi(q)]` (proved, given B
and 7.3 to 7.13). A point is **certified inside** where `hi < 0`, **outside** where `lo > 0`, else
**unknown**; an unbounded or `ENTIRE` enclosure is unknown, never a side. A part's own value has the
same function (`part_side(i, q)`). Each reading's source says which it rests on; nothing else in the
record changes when the enclosure arrives, save that its floors fall by about ten orders (7.15, "What
it buys").

### 1. The record

**Per vertex** (one entry per vertex of the level as stored; the welded and the split copies of one
point read alike and are reported once, by the lowest index, with the count of copies):

| Field | Unit | What | Bound and where it comes from |
|---|---|---|---|
| V1 place | m | the vertex's position as stored | exact (it is the mesh) |
| V2 value | m | `side(q)` | the slack (counted), or `[E]` (proved) |
| V3 off the surface | m | an interval `[d_lo, d_hi]` for `dist(y, Z)`, and the side (in, out, unknown) | **D1** and **D2** below: proved given the reading function |
| V4 whose | | `cujus`'s verdict, its three as they are: own, another's (with the part), or not certainly own nor another's (cujus's `Joined`, named so); and the part read least (the owner) | cujus's derivation (7.8, 7.9) at `δ` = the field-frame `d_hi` (T1: before `A`'s scale; `label` takes a field-frame `δ`): proved given the reading and B |
| V5 shares | ratio | 7.9's shares `w*_i` of **every** part (T13: from `Flesh::part_values`, uncull'd), at the vertex and at the surface; where the join width is 0, "a step: no bound" (T6) | **S** below: proved given the reading, B, 7.8 and 7.9 |
| V6 station | m, rad | for each named part: its bone, `τ` along it (metres and share of its length), and the angle round it in the bone's frame `(s, w)` | `τ` is 1-Lipschitz in the point: within `d_hi` of the surface point's, plus the frame's rounding (as `skeleton.point`) |
| V7 slope | rad | the field's slope made unit (`Flesh::normal_at`) and its angle to the vertex's normal and to each face round it | **estimate** (below) |
| V8 thin | m | where a line through the vertex along V7 crosses `Z` twice within the mesher's cell: the span | proved given the reading (below); its absence proves nothing |

- **D1 (how far at least).** If `side(q)` is certified, `dist(q, Z) ≥ |H(q)| ≥ min(|lo|, |hi|)`: the
  open ball of that radius about `q` lies on one side of `Z` (2.3's free ball). So `d_lo = s_min ·
  max(0, min(|lo|, |hi|) − ρ)` (T2), and 0 where the side is unknown. *Proof:* the free ball, and
  `dist(·, Z)` is 1-Lipschitz, so the preimage's rounding moves it by at most `ρ`. ∎
- **What `|H|` does not give: how far at most.** `|H|` is a bound of the distance from below only.
  The body's value reads short of the distance by the divisor (1.25), by each part's `L` and by 7.3
  (4)'s `ρ = M/m`; 7.3 (4) bounds the distance from above by `L ρ |F|` for one part, outside, where
  `n ≤ 2`, and **no such bound is derived for the join of parts: NOT PROVED**. So an upper bound is
  found another way:
- **D2 (how far at most, by a bracket).** On the line `q + t u`, if `side` is certified with
  opposite signs at `t_a < 0 < t_b` (or both on one side of 0), `H` is continuous and so is 0
  between them: `dist(q, Z) ≤ max(|t_a|, |t_b|)`. So `d_hi = s_max · (max(|t_a|, |t_b|) + ρ +
  ρ_ends)` (T2), `ρ_ends` the larger of the two ends' `f32` rounding as read (`2⁻²² |z|₁` of each
  end `z`: the segment between the two points as read lies within the larger of their distances
  from `q`); the field-frame `d_hi` is the same without `s_max`. `u` may be any unit direction
  (it decides how tight, not whether true); the record takes V7's. The search is `cujus::within`'s
  (doubling from 0.25 mm to the cap), then **bisection** between the last certified point of the
  vertex's own side and the first of the other, until a midpoint is unknown. No bracket under the
  cap: `d_hi` is **not measured** (`far`), never the cap. **Three things this bracket is (T4):**
  (a) where `side(q)` is unknown there is no own side to bisect from: the bracket is two-sided,
  certified points of opposite sides at `t_a < 0 < t_b`, and `d_hi = max(|t_a|, |t_b|)` (scaled and
  rounded as above). As built, both ends at one step, `±e`, each certified and of opposite sides
  (one certified end and one unknown is no bracket), and a two-sided bracket is **never bisected**,
  so there `d_hi` is the step. Two-sided places are most places on a person: on the median man's
  level 0, 7,368 of 10,558 (70%; review rev-vinc/1, pinned in `cujus_homo`), so the bisection
  tightens the other 30% only; (b) the steps actually available are `within`'s `STEPS`, which end at 1.6 cm
  whatever the cap, so `d_hi ≤ 1.6 cm` where a bracket is found (the probe's "under 3.2 cm" below
  is the segment); (c) `d_hi` bounds the distance to **any** sheet of `Z` (the far side of a thin
  limb, another part, a sheet the mesh does not have): it is the distance to the body, not to "the
  vertex's own sheet". That is exactly why F2 and D say nothing of a fused or missing limb
  (section 4).
- **How tight.** A bracket cannot close below where `side` is unknown on both its ends: about `2σ /
  g` across, `g` the field's slope along `u` (about 1 mm on a thigh today, as the field outline's
  floor; about `1e-13` m on `[E]`). So today `d_hi − d_lo` is at least a few tenths of a millimetre
  wherever the vertex is near the surface. **Measured** (a probe, release, 2026-12-06: the median man
  built from his recipe, `lods[0]`, 12,297 vertices, 21,112 triangles, cell 1.59 cm; doubling only,
  no bisection): 4,262 vertices are certified off the surface, `d_lo` at most **2.30 mm** (99th
  percentile 0.80 mm); `d_hi` at the 50th, 99th percentile and most 1.0, 4.0 and 8.0 mm; every vertex
  bracketed under 3.2 cm; 5.87 readings a vertex for the bracket. So the mesher's vertices are
  certified at least 2.3 mm off the field's surface at the worst place (0.14 of a cell), where the
  mesh instrument's estimate `√3 h` is 27.6 mm.
- **V4.** The owner is the part read least at `q` (ties: the lower index), chosen among the same
  parts `label` reads. `cujus::Rule::of(flesh, owner's bone).label(q, δ)`, `δ` the **field-frame**
  `d_hi` (T1), gives the verdict. **`label` is unchanged (T7; decided 2026-12-06):** its third
  verdict, `Joined`, means "not certainly own nor another's" and the record names it so; "certainly
  joined" (some part outside the bone's own has a positive share at every point within `δ`) is not
  derived anywhere and is not claimed (section 9). So no existing instrument or pinned count moves
  (`ambitus` and `sectio` read only `Whose`). A vertex with `d_hi` not measured is uncertain
  (a `δ` that is not a distance bounds nothing: cujus's own rule). *Another* cannot be the answer for
  the owner's own bone (nothing reads under the least); it is the answer when the vertex is asked
  against a bone named from outside (a skin binding, a seeded label: section 5).
- **S (the shares, and how far they move).** At one level, `w* = P(−a/k)` (7.9 (5): the nearest
  point of the shares' simplex), unchanged by adding one number to every value (the simplex lies in
  `Σ w = 1`), so `w* = P(−d̄/k)` with `d̄_i = min(a_i − m, k)` (a value `k` or more above the least has
  share 0 either way, 7.9 (6), and `λ` is unchanged). A nearest-point map onto a convex set moves no
  farther than its argument, so for two readings `(a, k)` and `(a′, k′)`:
  `|w* − w*′|₂ ≤ |d̄/k − d̄′/k′|₂ ≤ √n (2 max_i |a_i − a′_i| + |k − k′|) / min(k, k′)`,
  `n` the values within the width of the least at either reading. *The step, corrected (T5):* with
  separate caps `min(d_i, k)` and `min(d′_i, k′)` a component moves by `max(|Δd_i|, |Δk|)`, not
  `|Δd_i|`, so cap both at `c = max(k, k′)` instead (the shares are unchanged: `λ ≤ k ≤ c`), and
  first drop the parts at or beyond the width at both readings (7.9 (6): the projection on the
  smaller simplex is the same). Then `|Δd̄_i| ≤ 2 max |Δa|` and `d̄′_i ≤ c`, each `|d̄_i/k − d̄′_i/k′|
  ≤ |Δd̄_i|/k + d̄′_i |Δk|/(k k′)`, and the bound follows with `/min(k, k′)`. With groups a part's
  share is its group's share in the outer join times its own in its group (7.9 (5), the chain rule),
  and moves by at most the sum of the two moves (`|gh − g′h′| ≤ |Δg| + |Δh|` on `[0, 1]`), each by
  the formula (the outer values `V_g` move by at most `max |Δa| + |ΔK_g|/2`, 7.9 (3)). *At the
  vertex*, `Δa_i` is the part's reading half-width (the slack or `[E_i]`'s); the widths are exact
  functions of the point for `E`, **not for the reading**: the `f32` width carries rounding (7.8,
  "In f32"), counted as a `|Δk|` at the vertex, or the width computed in `f64` with its error
  stated. *At the surface point* nearest, `Δa_i ≤ d_hi` (field frame; each part is 1-Lipschitz) and
  `|ΔK_g| ≤ Λ d_hi`, `Λ = 1/2` (the softened width is still Λ-Lipschitz, 7.8: that is why 7.9
  divides by `1 + Λ/2`); there `k′` is unknown, so the denominator is `k − Λ d_hi` and `n` counts
  the parts within `k + 2 max |Δa| + |Δk|` of the least **at the vertex**. So the shares are given
  twice, at the vertex within the reading's bound and at the surface within `d_hi`'s: **proved given
  the reading, B, 7.8 and 7.9**. Where `n` is large and `k` small the bound is loose (`√n`); it is a
  bound, not an estimate. **Where the width is 0 (T6)** the shares are a step: at `k = 0` the least's
  share is 1 (ties: the code's order), recorded as "a step: no bound"; and S is "not bounded"
  wherever `k − Λ d_hi ≤ 0`.
- **One source with the skin rule (T13; decided 2026-12-06).** The tie does not derive skin weights
  (FABRICA, "The skin bound to the bones, derived", on another branch), and it does not copy them
  either: both read **one interface of caro's**, `Flesh::part_values(q) -> [(part, value,
  half_width)]` for **all** parts, uncull'd (21 on a person; `meets` reads about 6), with each
  part's static data (bone, kind: bone or swell, group) and `Flesh::part_local`, a pure function of
  the field-frame point usable at build (FABRICA binds in `assemble_counted`) and after (the tie).
  7.9's shares, the tie's labels and FABRICA's weights are each a function of that vector; neither
  copies the other. The extra cost: about 15 readings a vertex on a person (section 5).
- **V7 (an estimate).** The slope is central differences of `F̃` 0.1 mm apart. The counted slack
  (about 2e-4 m on the median man) is larger than the step, so it bounds nothing of a difference;
  the measured error of `F̃` (0.0002 of the slack, review 1 of the field outline) suggests a few
  thousandths of a radian, which is **the engine's estimate**. `[E]` at the two points does not fix
  this: it encloses a secant, and the secant's distance from the slope at the point needs a bound on
  the field's bend, which nothing gives. **A proved angle needs 7.15's G2** (the slope over a box:
  then every slope in a box round the vertex lies in a known box, and the angle to a face's normal is
  an interval). On the probe the vertices' normals (the field's own, a `body` part) were within 0.02
  degrees of V7, as they should be: the same differences.
- **V8 (thin).** On the line of V7 within `± h` (the mesher's cell, from the build's `cell_m`), five
  readings, in this order along the line: at `−h`, `−h/2`, `0` (the point itself), `+h/2` and `+h`.
  A sign counts only where it is certified (past the slack at that reading; a reading of 0 or not a
  number has no sign and is passed over). Where the certified signs change at least twice (`+ − +`
  or `− + −` in order, signless readings passed over), `Z` crosses the line at least twice within
  that span, so the solid (or the gap) there is at most that thick along the line: where one cell's
  vertex stands for two sheets (7.11's third cause). **Proved given the reading.** Fewer than two
  changes prove nothing (five samples). *Why five and not four* (the lead's decision of 2026-12-11
  on the builder's finding, not reviewed as text before it was coded; the item's review covers
  it): two changes of certified sign among readings within `±h` on one line show, by the field's
  continuity, that `Z` crosses the line at least twice within `2h`, however many readings are
  taken, so the fifth reading weakens nothing. Without it a sheet thinner than half a cell along
  the line is missed whenever the point stands between its two faces, which is where the mesher
  puts a cell's one vertex and where the centroid of every turned face of a slab under a cell
  thick was found (8a.4's builder, on the pinned 0.72-cell slab at detail 32, tilt (20, 30, 0):
  2 of 368 turned faces read thin by the four readings at `±h/2` and `±h`, and 365 of 368 by the
  five). For a vertex (this section's own use), the reading at the point is passed over where it
  lies within the slack and counts wherever the vertex is certified off the surface (4,262 of
  12,297 vertices — about a third — on the median man's `lods[0]` in the D2 probe above), where it
  can add a sign change.

**Per face** (each triangle of the level):

| Field | Unit | What | Bound and where it comes from |
|---|---|---|---|
| F1 turned | deg | `inversa`'s verdict: right, turned (with its angle) or not judged (with why) | an exact count **of `inversa`'s rule**; whether the true surface faces so is an **estimate** (the rule's slope is central differences); proved with G2 (the slope box's sign against the face's normal) |
| F2 off the surface | m | an upper bound of `dist(p, Z)` over **every point `p` of the triangle**, not only its corners | **T** below: proved given the reading |
| F3 parts | | one part (all three own, one bone), not certainly own (any corner with cujus's third verdict, "not certainly own nor another's"), or a seam (all three own, of two or more bones), with the parts | V4's |
| F4 crossing | | whether `Z` passes through the face: its corners certified on both sides | proved given the reading |

- **T (a triangle's farthest point).** For a triangle with corners `v_i` and longest edge `ℓ`, every
  point `p` of it has a corner within `ℓ/√3`. *Proof:* with `p = Σ λ_i v_i` (`λ_i ≥ 0`, `Σ λ_i = 1`),
  `Σ λ_i |p − v_i|² = Σ_{i<j} λ_i λ_j |v_i − v_j|² ≤ ℓ² Σ_{i<j} λ_i λ_j = ℓ² (1 − Σ λ_i²)/2 ≤ ℓ²/3`,
  and the least of the `|p − v_i|` is at most their mean. ∎ (Equal at the centroid of an equilateral
  triangle.) As `dist(·, Z)` is 1-Lipschitz, **`sup_T dist(p, Z) ≤ max_i d_hi,i + ℓ/√3`**, rounded
  up, with `d_hi` and `ℓ` both in the model's frame (T1: `ℓ` the model-frame edge, or `s_max` times
  the field-frame edge; `d_hi` already carries its scale, so `ℓ` is not scaled twice). With a
  corner's `d_hi` not measured, F2 is not measured.
- **How loose.** First order in the face's size, where the truth between corners on the surface is
  second order (a chord's sag, `ℓ²/(8r)`). On the probe `ℓ/√3` is 10.8 mm at the median face and 17.5
  mm at the largest, against `d_hi` of about 1 mm: the bound is set by the triangle, not the mesher,
  and is loose by about 20 to 50 times on smooth places (a face of 1.9 cm on a limb of radius 8 cm
  sags about 0.6 mm). **Tightened on demand:** the face cut into `n²` small triangles, a bracket at
  each of their `(n + 1)(n + 2)/2` corners, gives `max d_hi + ℓ/(n√3)` (T1) by the same lemma (at `n =
  8`, 45 brackets, the term falls to about 1.35 mm at the median face). A bound of second order needs
  the field's bend or its slope over a box (G2): **NOT PROVED**, not attempted.
- **The calibration's stress case is exact:** an equilateral triangle inscribed in a great circle of
  a sphere has its corners on `Z` and its centroid at the centre, `ℓ/√3` from every point of `Z`.

### 2. Named nodes: the other side of the tie

A **node** is a named place of the generator, in data (T9; `{bone, t, angle}` cannot hold the
landmarks a face and the body's caps need: the vertex along the axis past the tail, the menton below
the head bone's start at the tragion with `t < 0`, a fingertip, the heel, an eye's corner off the
station plane):

- `name`: the generator's own address, the same name an agent writes to change it;
- `kind` (the table below) and `bone`;
- an **origin** in the bone's frame: `t` unrestricted, plus an offset `(u, v)`;
- a **3D unit direction** in the bone's frame (or azimuth and elevation);
- the part whose surface is meant: the bone's own, or any;
- the twin rule for an `_r` node;
- three values: **asked** (the generator's number), **got** (on the field's surface, with its band)
  and **mesh** (the mesh's nearest point and its distance).

With that, a face generator, `feature` chains and styles as numbers are additions of data. Today's
"angle" equals `Place.side` and is kept as a special case (a direction in the station's plane).

| Kind | What | Where it comes from | On the surface? |
|---|---|---|---|
| joint | a bone's head or tail (`t` 0 or 1) | the skeleton (N1's `skeleton.point`) | no: inside |
| station | a section's place along a bone, with a ring of rays round it | the body's own stations (`sectio::stations`) | its ring is |
| place | a direction across a bone at `t`: homo's `Place {name, at, side}` (today one: `face`, on the head at 0); FABRICA's anchors for detail | the generator's numbers | yes |
| landmark | a corpus landmark the frame defines (`specula_corpus::frame`'s joints: the head joint at the tragion's height, the vertex, the cervicale's neck joint and the rest), with the dimensions that pass through it | the corpus's tables, through the frame | as its kind |

**Placed from the frame and the sections, never picked off a mesh.** A joint is its skeleton point
(`x̃`, within `h(x̃)` of the number asked: `skeleton.point`). A place's or a ring's surface point is
found on the ray from the node's origin `c` along its direction (for today's places and rings
`d = cos θ s + sin θ w`, the frame `sectio::frame`'s, which both outline instruments read).
**`ambitus` as it is does not give the first crossing (T8):** its trace runs from `c` to ray 0's
inner disc only, and `find` brackets near a guess (`ambitus.rs:347`), so a ray may cross `Z` before
its inner point (its soundness does not assume a star shape). So a node is placed by **a one-ray
function of its own**, with its own budget (not a whole station's 400,000 readings): it covers `[c,
inner]` with certified inside balls, then takes the certified pair at `t ∓ W/2`. Together they say:
the segment from `c` to the inner point is inside, the outer point is outside, so **the first
crossing of `Z` along the ray from `c` lies between them**, within `W/2` of the middle (proved given
the reading and B; the band `W` at its floor, about 1 mm on a thigh today and about 0.01 mm on
`[E]`: 7.15's estimate). **The crossing is labelled** by cujus at `δ = W/2 +` rounding: another's →
**not placed**, the part named; cujus's third verdict ("not certainly own nor another's") → placed
and flagged; no outside point within a cap → **not placed**, said. A node whose ray cannot be
covered is not placed, with the reason. A landmark the frame does not define (sellion, menton,
pronasale: no face exists) is **not placed**, never guessed.

**What a node carries.** Its surface point (an interval of the ray's distance), the radius there
(`|p* − c|` as that interval), its section's field readings when it is a station (breadth, depths,
tape: `ambitus`), the corpus dimensions that pass through it (a table from node to dimension names,
written with the generator: the thigh's girth station names the thigh's circumference), and **the
mesh at it**: the face nearest the surface point with that distance (the closest point of each
triangle, in `f64`, a reading of the mesh, exact but for rounding), the up to eight nearest vertices
with their V3 and V4, and the face's F1 to F3. The node's surface point less the mesh's nearest point
is **the mesher's error at that named place**, within the node's band. **From a vertex**: its nearest
nodes (at most three, within a radius the caller gives, on the vertex's own or neighbouring bones by
V6), each with the distance to the node's surface point, bounded by the node's band and `d_hi`.

At most 1,024 nodes a body (`caro::MAX_PARTS` bones, each with two joints, `MAX_STATIONS` = 8
stations and a handful of places); a station's ring at most 64 rays.

#### Nodes, as built (build item 2, after reviews 2 to 4)

`nervus::vinculum` places a body's named nodes from its field alone; no mesh is read.

- **A node** has a name, a kind (`Joint`, `Station`, `Place`, `Landmark`), its bone, `t` along it,
  an offset and a direction in the bone's frame, a target (`Own`: its bone's own surface; `Any`:
  the body's outline), a twin (`Of` the `_l` node an `_r` node mirrors), for a station's ray its
  station and ray index and ring size, and what the generator asked (a point, a distance along the
  ray, or nothing). **Names** are addresses: two or more words of ASCII letters, digits, `_` or
  `-` joined by `.`, then for a station's ray `@` and its index in plain decimal
  (`chest.shoulders@0`, `landmark.knee_l`), at most 128 bytes, unique in a body (a duplicate refuses
  the list).
- **Reasons are enums with their numbers:** `Why` (not a node, `Bad`; a joint at `t` other than 0
  or 1; no flesh; another part met first; past the cap; uncertified, each band's `Miss`; the body's
  ceiling), `Miss` (origin not inside, no pair, off the ray, the cover's floor, a band's ceiling),
  `Flag` (`Joined`, naming the part read least outside the bone's own; `Another`, for an outline
  ray) and `Refused` (the bands, a duplicate name, the body not read).
- **Two instruments.** `node.surface` is the distance along the ray to the first crossing, within
  the certified pair's half width and the points' rounding. `node.point` is that crossing's three
  coordinates, each within the half width times the direction's component plus the sum's rounding.
  Both rest on caro's slack and the field's bound B, as every reading here does.
- **The engine's own choices, not derived:** the cap (a ray is not placed past 2 times its asked
  distance and the band, for its own surface and the outline alike); the outline stations (the
  chest's shoulders' side rays, asked half the body's bideltoid breadth, the generator's outline
  measure there); the four rays of a ring; the bands 1, 2 and 4 mm.
- **Buried** means only this: the point the generator asked for lies certainly inside another part
  by more than the first band. Nothing is claimed about where the ray crosses its bone's own
  surface. The 1 mm margin is the band's size, a choice.
- **Hard ceilings:** 1,024 nodes (the rest named as `LeftOut`), 20,000 readings a node at one band,
  4,000,000 for the body. The search's most, 205 readings, is built in `ambitus` from `find`'s own
  loop limits (6 + 129 + 64 + 6) and kept back before it starts, and the label's readings are kept
  back from each band, so no count passes its ceiling.
- **Calibration** reads a capsule from its axis, offset and tilted, through a field off by 0.99 of
  caro's slack either way; two joined links away from the join; the capsule through its field held
  flat a sixth of a band inside or outside the surface, which puts the truth near one end of the
  pair (`max(F, −m)` and `min(F, m)` have F's surface and solid and shrink |F| only, so a ball free
  on them is free on F); and a second surface hidden 1.5 mm past the first. The cover's soundness
  rests on each step being read at 0.9 of the ball's reach, inside the ball.
- **The median man and woman:** 329 nodes each, 24 buried; 9,316 and 8,522 readings; 177 and 185
  placed nodes flagged. The station most off its asked distance is the clavicle's
  (`clavicle_l.shoulder@1`, 28.1 mm and 23.3 mm). The outline's shoulders: asked 0.2552 m, got
  0.2696 to 0.2706 m on the man; asked 0.2252 m, got 0.2376 to 0.2386 m on the woman.
- **Owed:** `Miss::NoPair` as fields (it carries `ambitus`'s words); a cap for places (a place ray
  may still run through the body); burial judged on the bone's own certified crossing on the ray,
  its margin that crossing's half width; a station's breadth, depth and tape, and the corpus's
  table; joints at any `t`; landmarks away from bone ends; rings of 64 rays; a grazing ray on a real
  field as a calibration case; the head's two rays that need wider bands or the enclosure (7.15).

### 3. The nodes view: one picture and its numbers from one source

The same call returns the nodes and their links **as numbers and as a picture**: `sight_frame` (or
`sight_orbit`) with `nodes` asked draws, over a form view (`clay` first: FORM.md's "the one to trust
first") or alone on a plain ground, each node as a dot with its label and each link as a line; the
answer lists what was drawn. **What was drawn is read from the frame record** (AGENTS rule 15): the
renderer records each node's pixel and whether it was hidden (behind the surface, by the depth
buffer, or off the frame), and the list says exactly those, so a picture and its list cannot
disagree.

- **A link** is `{from, to, kind}` and is **derived from the generator's structure, never drawn by
  eye**: `bone` (a bone's head to its tail: the skeleton), `parent` (a bone's head to its parent's
  tail where they differ), `ring` (consecutive rays of one station's ring, closing), `feature` (a
  named chain of places in the order the generator lists them: a jawline, an eye's rim, once a face
  generator writes them; none exists today). Its numbers: the length in space (a reading, from the
  two nodes' bounds by the triangle inequality) and in pixels as drawn.
- **Each node in the answer:** name, kind, bone and `t`, its point (3D, a reading), its pixel as drawn
  and hidden or not, the measures through it (section 2), and the mesher's error there.
- **Labels, as built** (`nodes_view::layout`; review 15): `picture.labels` says a label's words:
  `short` (`"332 menton"`, the default), `full` (`"332 head.face.menton"`) or `index` (`"332"`).
  Dots joined by a chain within 3 px of each other are one group, whatever their order, at its
  lowest node's pixel, with one label of its indices (`"54+57+59+68"`; past four, the group's
  number first, `"g3: 54+56+58+335 +3"`, so the whole list is found under that number);
  each node names its
  `group` (listed whole once in the record's `together`) and at most four others in
  `coincides_with`, the rest counted in `coincides_more`. At most 64 labels, each tried at 48
  places round its dot (six rings of eight) and taken at the first wholly inside the picture that
  covers no dot's disc, comes within 3 px of no other label and lies across no leader, and whose
  own leader (a label away from its dot gets one: a thin green line, a colour no link uses,
  under the dots and labels) passes over no other dot, under no other label and across no other
  leader. Past them the index alone, on the first two rings only (within about 12 px of the
  dot); else the dot is marked with a short red tick and its nodes listed in the record's
  `marked`. A node not labelled says `label_why`: `no_room` (its index may show:
  `index_shown`; else marked), `max_labels`, or `not_placed` (the text pass did not place it).
  The dots' discs, placed labels and placed leaders are kept in 32 px buckets, so the work on
  the engine thread is counted and bounded. The answer's `one_source` reads the record as
  painted: label boxes, labels covering dots, labels over each other, the least gap between two
  labels, leaders, leaders missing, through dots, under labels and crossing, and the nodes with
  no room marked and unmarked. The legend names the leader's and the mark's colours and the
  paint order (links, leaders, solid dots then rings, marks, labels: a ring is on top). An entity
  whose model is not built yet is refused (`entity_not_built`, its `model_state`, what to try).
- **Bounds:** at most 256 nodes and 512 links an answer, the rest counted and named by bone; at most
  64 labels drawn (above); the concise answer at its
  defaults under 16 KB, and any answer, detailed and with its picture included, at most 196,608
  bytes (`nodes_view::ANSWER_BYTES`): past it, nodes and links are cut from the end before
  anything is drawn and the answer's `cut` says so (with `ceiling_bytes`; a cut without it is
  the call's own `max_nodes` or `max_links`, 48 and 72 concise). The 16 KB is held for the whole
  body only: a filter onto the face's numbers is not under it (the head's first 48 nodes,
  concise, are 43,492 bytes). The picture's share is held as at most 16 KiB, 256 bytes a node
  and 32 a link, charged for the nodes and links the call shows, never for its limits alone
  (until 2026-12-08 a filter's 67 nodes were charged for 256). Every bound is written rounded up
  to three significant digits (at least 1e-9 m), so a bound only grows.
- **3D and flat alike.** In a perspective camera the dots sit at the nodes' projections; in a named
  flat view (front, side, top: orthographic, N2's views) the same nodes and links are drawn in the
  plane and the list gives plane coordinates with depth for order. A 2D sprite of the body (the sprite
  baker's cell) keeps the nodes' pixels the same way.
- **Calibration:** a node is drawn at the pixel its numbers project to, within half a pixel plus the
  dot's rasterisation (the check reads the frame record and the projection of the node's own point,
  both from the engine, never from the picture); a hidden node is not drawn and is listed hidden.
  Seeded: a node drawn one bone off; a link drawn to the wrong end; a hidden node drawn.

**What the slice that builds it must hold (T10; (a) decided by the lead 2026-12-06):**

- **(a) Rest pose only.** Nodes are computed at rest. A posed or skinned entity is refused with a
  named reason (a structured error) until the skin is bound and a node can follow its bone's pose:
  the next step after binding, not a permanent limit.
- **(b) Hidden, for a point on the surface,** is judged against the depth buffer with a stated
  depth tolerance: the node's band plus the mesh's local distance from the tie. Without it, surface
  nodes read hidden at random.
- **(c) A world entity reaches its model's `ties`** by its instance and its world transform; the
  slice says which instance and how the transform is applied.
- **(d) The depth read-back is GPU work, off the engine thread** (AGENTS rule 15).

**Open, for the slice that builds it:** whether nodes are a new `form` (`nodes`) or an overlay any
form takes (the lead's lean: an overlay, `clay` by default; the review found it sound); the label's
font size against the frame's size; how a link hidden at one end is drawn.

### 4. What makes the mesh and the numbers one: aggregates

- **Per part and per level:** `d_lo` and `d_hi` at the 50th, 90th, 99th percentile and the most,
  the worst vertex by address (index, place, part, `τ`, angle); F2 likewise by face; counts of
  vertices by V4 and V8, of faces by F1 (right, turned, not judged), F3 and F4.
- **Proved of the whole mesh (given the reading):** *every point of the mesh lies within `D` of the
  surface*, `D` the most F2 over its faces (on the probe, with corners only, between 1.75 and 2.55
  cm by its parts, not computed whole: true and loose, section 1). *Every vertex lies at least `d_lo` from it.* *These faces cross the surface*
  (F4).
- **The converse, every point of the surface within `D′` of the mesh, is NOT PROVED.** It needs the
  surface covered: either a cover of `Z` by boxes each proved to hold one sheet that a face of the
  mesh crosses (G2, and the proof lane's classification, parked as an instrument), or a grid of
  certified inside and outside points whose every point of `Z` is near both and which the mesh
  separates, which needs the surface's reach. Without it, a hole or a missing limb of the mesh
  would pass the first statement; and as `d_hi` bounds the distance to **any** sheet of `Z` (T4 (c)),
  a vertex of a fused limb near the other limb's surface passes too. The two together are the Hausdorff distance that `sectio`'s `δ`
  estimates; until then `δ_P` stays an estimate. **For the distance alone (2026-12-10; Lemma C
  found sound by review 1 of 8a):** section 8a's cover of cells bounds it one way with neither the reach nor a proved
  sheet (Lemma C); the topology stays unproved.
- **A station's two readings reconciled (T11).** `ambitus` reads the section of `Z` (an interval
  `[a, b]`) and **`sectio::section`** (the mesh only) reads **the mesh's own loop** in the same plane,
  exactly up to the arithmetic's `η` (`2⁻²⁸`-scale over `f64`): both are true readings of two
  objects, so **their difference is the mesher's error in that measure at that station, as the
  certified interval `[a − m − η, b − m + η]`** (`m` the mesh's reading, the same frame through `A`).
  **Not `section_beside`:** with `δ_P = 0`, `cut` sets `d = η` (`sectio.rs:657`), `within` stops at
  once (its first step 0.25 mm is past the cap) and returns `Cap(η)`, and every loop point is
  labelled at `δ ≈ η`: unsound labels and a possible "fused" refusal. **The mesh's reading has an
  instrument of its own** ("the mesh's own cut", `mesh.loop.*`): `outline.*` with `δ_P = 0` would
  claim the **surface's** breadth within `2η`, which is false. The tie explains it by address: the loop's points with their faces' F2, sides and
  parts, the farthest first. That the difference is bounded by the loop's F2 is not claimed (it
  needs `κ`, an estimate: "From 3D to the plane").
- **Volume and area of the body: NOT PROVED** from the tie. `mesh.volume` and `mesh.area` are
  readings of the mesh, and say nothing of the body's beyond it without the converse above (a mesh
  within `D` of `Z` one way can miss a limb). The area is not measured off a mesh at all (HANDOFF;
  "The skeleton and the outline as numbers").

### 5. Cost, where it runs, bounds

- **Readings.** A vertex: one for V2, about 6 for the bracket's doubling (measured: 5.87) and about
  5 more for its bisection (estimate), 6 for V7, 5 for V8, and its parts' own values for V4 and V5
  (measured: 6.05 parts met a vertex; reading every part through `part_values`, T13, adds about 15 a
  vertex on a person). A face: `inversa`'s 9, and at a crease up to 118 more. **On
  the median man's `lods[0]`** the vertex readings the probe took (value, slope, bracket by doubling,
  parts met) cost **0.136 s** in release on one thread; the whole record is about 30 readings a vertex
  and 9 a face, about 560,000 readings, **an estimate of 0.3 to 0.6 s** for the level. A coarser
  level has fewer vertices and faces than the full one; all levels together under twice the full
  level (estimate). On `[E]` a reading costs 41 to 48 µs culled (DISTANCE_FIELDS.md 7.15, measured after the
  root's search; review 1's estimate of 5 to 20 µs, which gave 3 to 11 s for the level, 7.15
  calls wrong by an order). The refined face bound at `n = 8` is about 45 brackets a face (about 6.6 million readings on
  the full level): asked for the worst faces only, by count.
- **Where (T12).** Never on the engine thread (AGENTS rule 15), and **never charged to a build's
  work**: a person's grid is chosen with the charges after its mesh reserved (`procgen::Owed`,
  `recipe.rs:1414`), so a new charge there could lower the grid and change the mesh. The tie runs
  **on request**, through `Engine::offload`, under its own ceiling (below). It can never change a
  grid or a mesh. A build keeps only the tie's inputs (below), not the record.
- **Ceilings.** The mesh under `nervus::MAX_TRIANGLES` (4 million); the work under a ceiling of 50
  million readings a call (refused past it with the share done); the answer: aggregates under 8 KB,
  vertices and faces only by request, a page at most 256 entries, the worst first.
- **Determinism.** Vertices and faces in index order; a level may be split by index range across
  workers with each result written to its own slot, and every aggregate taken in index order after;
  only IEEE operations, square roots and `dmath` (the determinism guard of `calibratio.rs` holds every
  `nervus` module). The same build gives the same record to the bit, in debug and release.

### 6. Where it lives and how each use takes it

- **Module `specula_model::nervus::vinculum`** (*vinculum*, the tie). Instruments, private statics
  as every `nervus` module's: `tie.near` (`d_lo`), `tie.far` (`d_hi`), `tie.face` (F2), `tie.share`
  (V5), `tie.along` (V6's `τ`), `node.surface` (a node's point), `mesh.loop.*` (the mesh's own cut
  at a station, T11). Each instrument's source says which body it is about (T3). Counts are exact readings; V7 and
  F1's agreement with the true surface are estimates and never carry an instrument's claim.
  **As built (item 6):** `tie.near` and `tie.far` both carry the bound `d_hi − d_lo` (`numerus` has
  no one-sided reading: sound, and twice the one-sided width), so `tie.near` is not measured where
  `d_hi` is not (no bracket under the cap), though `d_lo` is certified there. Where the field gives
  no slope at `q`, a mesh's tie seeks the bracket along `+Y`, and the vertex's `no_slope` says so
  (`direction` alone would read `[0, 1, 0]`, as a true `+Y` slope does); the interval is as sound
  along it (T4 (c)).
- **What the built model keeps:** `ModelExtras::ties`, one per body part: the `Arc<Flesh>`, the
  transform `A`, and for each level the range of vertices the part made (vertices keep their order
  through `merge`; `group_by_material` reorders indices only; `assemble_counted` already returns the
  counts). **The levels of detail are assembled by `assemble` (`recipe.rs:1588`), which drops the
  counts (T15):** they use `assemble_counted` there. No build charge, and no change to normals or
  buffers (T12). The flesh is its stored numbers (kilobytes); `Model::hash` does not include it (it is a
  function of the recipe, which the hash already covers), and equality compares the flesh's stored
  numbers.
- **(1) Measures reconciled:** `vinculum::station(tie, level, skeleton, bone, t, band)` (section 4),
  through `sectio::section` (T11).
- **(2) Skin weights:** not the tie's. FABRICA's binding (in `assemble_counted`, at build) and the
  tie (after, on request) read the same `Flesh::part_values`, `part_local` and `shares` (T13); the
  tie's V5 and V6 are a reading of them, never the source of the weights.
- **(3) Shading: not this lane (decided 2026-12-06).** A person (`op: "homo"`) given the field's
  normals as `body` is (today `FieldNormals` only for `node.op == "body"`, `recipe.rs:2389`; review
  5 of `homo`: shade work 0 on every person), and the smooth-angle split skipped for a part shaded by
  its field (its split copies get one normal: the person's vertices grow 16% to 63% at assembly),
  change built models: normals, vertex buffers, `Model::hash`, and through a person's reserve
  possibly the grid. **Put to the owner as changes to built models** (section 9). V7's test does
  not need them.
- **(4) The mesher's faults by address,** for when the owner reopens meshing: turned faces (F1),
  thin places (V8), vertices certified farthest off (V3), faces with the largest F2, seams (F3),
  each with part, bone, `τ` and place. Reported in N3, ranked for N5; nothing mended.
- **The tool:** none of its own. The record is the nerve's one tool's (`What is built first`), asked
  by name, with the calibrated-instrument check at its boundary; until then it is reached by tests.

### 7. Calibration

**Known answers.** A ball (a caro point bone of constant round section: the field is the distance
less the radius, `L = 1`), a capsule, and two round bones end to end and bent, with a width `K`
(cujus's closed-form case: the labels own, joined and another's flip at `r ± K ± 2(δ + σ)`; at a
point where the two values are equal the shares are exactly one half, and the quadratic join's shares
`(1 ± (b − a)/K)/2` elsewhere). Meshes: polyhedra with every vertex on the surface (a lat-long ball,
a capsule's rings: the true `dist` of each vertex 0, of each face's farthest point its sag in closed
form), the same with chosen vertices moved along the normal by `ε` (true distance `ε`), the
great-circle triangle (F2's truth equals its bound), and the median man's nodes against his recipe's
numbers. Each instrument's case that stresses it, as the calibration asks: a vertex `ε` = 2 mm off
(D1 within its slack of `ε`), the great-circle triangle (F2 at about 1.0 of its bound), `n ≥ 5`
equal values moved alternately by `±Δa` (S; T14).

**Seeded faults the calibration must catch,** each failing a named case: a vertex moved off the
surface by 2 mm (listed among the farthest, at its index, with `d_lo ≥ 2 mm − σ − ρ`); a face turned
(two corners swapped: F1 lists it); a vertex labelled to the wrong part (asked against that part's
bone, V4 says another's); a normal flipped (V7's angle over 90 at that vertex, listed); and in the
bounds: `σ` left out of D1, **caught only with a perturbed reading** (T14: the reading's real error
is about 5,000 times under `σ`, so on a ball, a capsule or a moved vertex `|F̃|` alone still lies
under the truth; a reading pushed by `σ` toward the far side, as `ambitus::read_by` does, makes the
dropped `σ` fail); `d_hi` taken from another point than the bracket's far end, two seeds as built:
from its near end (the last certified step of the vertex's own side), and from the last point the
search read (the unknown midpoint where the bisection stopped: caught on every moved vertex only
under a reading whose unknown band lies on the vertex's own side); a two-sided bracket taken with one
end certified and one unknown (caught only by a reading wider than a step: slack 1.2 mm on a vertex
1 mm inside, review rev-vinc/1's R3); `d_lo` scaled by `s_max` for `s_min` (caught only by a vertex
off a short axis: under diag(1, 1, 2), the vertex `ε` off the x pole, whose truth is `ε`; R5); `√3` taken as 3 in
T; the `√n` dropped from S, **caught only on `n ≥ 5` equal values moved alternately `±Δ`** (T14: on
two values the truth `Δ/(√2 k)` is under `2Δ/k` even without `√n`; on `n ≥ 5` the true move `√n Δ/k`
is over `2Δ/k`); a node placed off its ray by one band; a crossing before the inner point (T8).

### 8. The build list (one coder an item: one commit, its tests and seeded faults)

Reordered after review 1 (confirmed by the lead, 2026-12-06): nodes from the field and the nodes
view first, as the owner's purpose is served by them and they need none of the per-vertex record.

1. **`caro`: the one interface** (T13; the old item 3, widened). `Flesh::part_values(q) ->
   [(part, value, half_width)]` for **every** part, uncull'd; each part's static data (bone, kind,
   group); `Flesh::part_local(i, x)`; `Flesh::shares(x)` (7.9 (7) at both levels, in `f64` from the
   parts' `f32` values and the widths, the width's rounding counted (T5); at `k = 0` a step, T6). A
   pure function of the field-frame point; it serves the tie and FABRICA's binding alike. Touches
   `crates/specula-model/src/caro.rs` (beside `Flesh::value`, `meets`, `joined_without`) and
   `caro/tests.rs`. Tests: shares add to one; two values against section 1's S; the dual form of
   7.9 (7) on random lists; **a share 0 ⇒ the same value from `joined_without` dropping that part**
   (not the converse: a tiny positive share can round away, T15); `k = 0` gives the least share 1.
   Not: `value`, `blend`, any number the field gives.
2. **Nodes from the field** (built: `f406d2ee` to the fixes of review 4, which follow `061afc43`;
   section 2, "Nodes, as built"; the old item 9's first half). Node data as T9 gives it (section 2): the
   median man's joints, stations and `face` place, asked and got; **the one-ray certified crossing**
   (T8: `[c, inner]` covered by certified inside balls, then the pair; its own budget), labelled by
   `cujus` at `δ = W/2 +` rounding (another's: not placed, the part named; the third verdict: placed
   and flagged; no outside point: not placed, said); instrument `node.surface`. Touches a new
   `crates/specula-model/src/nervus/vinculum.rs` (declared and its instrument listed in
   `nervus.rs`), reading `sectio::frame` and `sectio::stations`, `homo.rs`'s `Place`, and
   `ambitus.rs`'s disc machinery (shared, not copied); no mesh. Seeds: a node off its ray by one
   band; a crossing before the inner point. Needs nothing of items 3 to 9.
3. **The nodes view** (the old item 10; section 3), **rest pose only**, a posed or skinned body
   refused with a named reason (T10 (a)): the overlay on `clay`, the frame record's node pixels and
   hidden flags with the stated depth tolerance (T10 (b)), the entity's instance and world transform
   to its model's ties (T10 (c)), the depth read-back off the engine thread (T10 (d)), the answer
   within section 3's bounds; its pixel calibration and three seeds (a node drawn one bone off; a
   link to the wrong end; a hidden node drawn). Touches `crates/specula/src/sight_tools.rs`
   (`sight_frame`'s and `sight_orbit`'s `nodes` argument and answer), `crates/specula/src/response.rs`
   (`sight_frame`'s concise answer), `crates/specula/src/capture/flight.rs` (the frame record) and
   `crates/specula-gpu/src/lib.rs` (the overlay and the depth read-back). After 2. The owner's
   visible deliverable: a picture and its numbers.
4. **`cujus`'s verdicts** (the old item 1): **nothing to build** (decided 2026-12-06): `label`
   keeps its three verdicts and the record names the third "not certainly own nor another's" (T7);
   splitting uncertain from joined waits for a derivation in text (section 9).
5. **`inversa`: one face's verdict** (the old item 2). `inversa::judge` for one triangle;
   `against_field` built on it, its results unchanged (the 52 meshes' counts and `TURNED_LEFT`
   unmoved). Touches `inversa.rs`; not the mesher.
6. **`vinculum`, distances (V1 to V3)** (the old item 4; built (`a8f14e0b`), reviewed
   (`C:/lv/lanes/rev-vinc/1/REPORT.md`: merge after fixes), fixed; the fix round not re-reviewed):
   the reading function, D1, D2 with
   bisection and its two-sided case (T4), `A`'s singular values and `ρ` (T2); instruments
   `tie.near` and `tie.far`; the ball, the capsule, the moved vertex; seeds `σ` dropped, **caught by
   a perturbed reading** (T14), the far end taken from the near end and from the last point read
   (section 7), a two-sided bracket with one end unknown, `d_lo` scaled by `s_max`, the bisection's
   ceiling and the readings' bound each one off, and the missing slope unsaid.
7. **`vinculum`, whose, shares and station (V4 to V6)** (the old item 5): after 1; `label` at the
   field-frame `d_hi` (T1); S with T5's step and `k − Λ d_hi` at the surface, width 0 as a step
   (T6); instruments `tie.share`, `tie.along`; the two bones' cases; seeds the wrong part and `√n`
   dropped, **caught on `n ≥ 5` equal values moved alternately `±Δ`** (T14).
8. **Faces (F1 to F4) and T** (the old item 7), with the refinement by `n` and `ℓ` in the model's
   frame (T1); instrument `tie.face`; the great-circle triangle; seeds the turned face and `√3` as 3.
   After 5 and 6.
9. **The mesh at a node and a vertex's nearest nodes** (the old item 9's second half), after 6 to 8.
   The mesh at a node is written out as 8a.2 (section 8a), after 8a.1 and item 6 (its distance's
   interval needs `s_max` and a point node's `ρ`: review 1 of 8a, finding 5).
10. **Aggregates and the station reconciled** (the old item 8; section 4), through
    `sectio::section`, never `section_beside`, with the instrument `mesh.loop.*` (T11); the median
    man's four girth stations as a report, not held.
11. **Slope and thin (V7, V8)** (the old item 6): estimates labelled, the last of the record; the
    flipped normal and a slab thinner than the cell (two crossings found) as cases.
12. **The tie kept with the model** (`ModelExtras::ties`, half of the old item 11): **no build
    charge, no change to normals or buffers** (T12); the levels of detail assembled by
    `assemble_counted` (T15); **how each level was made** (meshed at cell `h`, made coarse by the
    mesher at cell `h_L`, or simplified from level `k`), which section 8a's report and its rule R4
    read (review 1 of 8a, question 5). Touches `recipe.rs` (`build_parts`, `assemble`'s and
    `assemble_counted`'s callers); not the mesher, not `finalize`.
13. **On `[E]`** (the old item 13): after 7.15's item 9, the reading function reads the enclosure;
    the cases re-derived; seeds `ENTIRE` taken as a side and the half width dropped.
14. **Measured and written** (the old item 14): the median man and woman, every level, into this
    page beside the probe's numbers. Widened as 8a.6 (the five test bodies too, both ways, read by
    section 8a's rule); item 10's aggregates are 8a.5's.

**Not this lane: put to the owner as changes to built models** (decided 2026-12-06): a person shaded
by its field (half of the old item 11) and the smooth-angle split skipped for a part shaded by its
field (the old item 12). They change normals, vertex buffers and `Model::hash`, and through a
person's reserve possibly the grid; the mesher is parked.

### 8a. The mesh's faults, located and measured (written 2026-12-10; round 2 reviewed, its fixes not re-reviewed)

**Where this text stands.** Round 1 was reviewed (`C:/lv/lanes/rev-nexus/1/REPORT.md`): Lemma C,
`reach_box(0)` holding `{H ≤ 0}` given B, and the capsule test's bound were found sound; the verdict
was "fix first" on the rule (R0 to R2) and on 8a.3's tests. Round 2, rewritten on the lead's
decisions of 2026-12-10 on that review's thirteen findings, **was reviewed**
(`C:/lv/lanes/rev-nexus/1/round2.md`): part 1 (c)'s lemmas held on the reviewer's model (2 million
edges and 2 million faces against a double-double reference); 8a.3's tests (iv) to (vii) each caught
its seed on the reviewer's model; the verdict was "8a.2, 8a.3 and 8a.4 may be briefed; 8a.5 and 8a.6
after these fixes" (R0's gate, finding N1; the mesh side's expected outcome, N2; one seed of 8a.1,
A1; a wording in part 1 (c)). **Those fixes were made by a finisher and read by the lead from the
diff on 2026-12-10** (a reading, not a review); they are not re-reviewed. Build item 8a.1 was started from round 1 with the review's
findings 8 and 9 in its brief; its text below agrees with them and is otherwise round 1's, less the
seed A1 removes. Figures marked **the reviewer's model** come from the reviews' own simulations
(round 1's `sim/cover.rs`, round 2's `sim/prox.rs` and `sim/cover2.rs`: `f64`, exact ball fields,
lat-long meshes, brute-force nearest faces), not from the engine and not from this lane.

**Why now.** The owner reopened the mesh on 2026-12-10: "Feel free to also work on mesh again, so
long as you have nodes and numbers in place", and "both animation skeleton and nodes need to be one
with the mesh, as well as with each other". The lead's order: no mesher code until its faults are
located and measured by an instrument. This part defines that instrument. **It reads a built mesh
against the field it was made from and changes nothing of how a mesh is made** (T12: never charged
to a build, never a grid or a mesh changed). What is on record of the mesher's faults:
DISTANCE_FIELDS 7.10 and 7.11 (turned faces: 418 of 141,780 over the 52 meshes, the third cause,
two sheets nearer than a cell, not mended) and the outline lane's worst gaps of 2.4 to 4.5 mm on the
five test bodies (its own estimate, centroids along the slope: not a bound). What was missing to
locate them: a bound in the converse direction (a part of the surface the mesh lacks), the mesh at
each named node, and turned faces sorted by cause.

**What this part adds, and what it takes from sections 1 to 8 unchanged.** It takes D1, D2, T, F2
and the reading function `side` as section 1 gives them, and the record's ceilings and where it
runs as section 5 gives them. It adds: (1) a bound of the converse distance, every point of the
surface near the mesh, by a cover of cells (Lemma C below), which **corrects section 4's "NOT
PROVED" for the distance** (the topology stays unproved); a sampler of points on the surface, each
proving a lower bound; (2) the mesh at a node, build item 9 written out; (3) turned faces by class;
(4) the report; (5) what is measured first and the rule the numbers will be read by, stated before
they exist; (6) a build list.

#### 1. The tie's distances, both ways

**What a reading of the field gives, and on what.** The field read at `q` (field frame, `f32`) is
`F̃(q)`, caro's `Flesh::value`. The constants every bound below uses, and where each comes from:

- **Lipschitz constant 1.** `H` (caro's stored numbers' exact field) is 1-Lipschitz: 7.3 (2) for a
  bone, 7.5 (1) and 7.9 (3) for the join. The join's width is divided out by 7.9's `1 + Λ/2`, which
  caro keeps as `Flesh::divisor` and has already applied to the value, so no constant multiplies a
  distance read off the field.
- **`|H| ≤ dist(·, Z)`**: 7.3 (3) and 7.5 (3), a bound from below only (section 1, "What `|H|`
  does not give"). It and the Lipschitz constant rest on B (7.15 E0, unchecked until 7.15's item 7).
- **The reading's slack** `σ(q) = 2⁻¹⁴ (|q|₁ + W)` (`Flesh::slack`), `W` the flesh's `scale` (its
  widest part's reach plus `9 k` plus the held level, set in `Flesh::with_keep`); about `2e-4` m on
  the median man (section 1).
- **`ρ(y)`**, the rounding of a model point to the field frame, and **`s_min`, `s_max`**, the
  part's transform `A`'s least and greatest singular values (section 1, "Words", T2).

**What "counted, not proved" does to every bound here.** A side is certified only if `|F̃(q) −
H(q)| ≤ σ(q)` holds at each point read. That inequality is a budget counted over caro's `f32`
operations and tested (readings pushed by `σ`, T14; the measured error is about 5,000 times under
`σ`); it is not derived. Where it failed, a side could be certified wrongly: D1 could put a vertex
farther off the surface than it is, a bracket could hold no crossing, a cell of the cover below could
be called free while it holds the surface, and the converse bound would then miss that piece.
Nothing in this instrument can see such a failure. So every bound in this part is **proved given the
reading** (and B); when the reading function reads 7.15's enclosure (build item 13) the same text
holds, proved given B, with nothing else changed.

**(a) From the mesh to the field.** Sections 1 and 4, unchanged; said here at which points:

- **A vertex:** V3, the interval `[d_lo, d_hi]` for `dist(y, Z)` (D1 from below; D2's bracket from
  above, `not measured` where no bracket is found under the cap). On the probe of 2026-12-06 (the
  median man, `lods[0]`, doubling only): `d_lo` at most 2.30 mm, `d_hi` at the 99th percentile
  4.0 mm (section 1).
- **A face, at its corners:** the three vertices' V3; **over every point of the face**, F2 `= max
  d_hi + ℓ/√3` (T).
- **A face, at more points, on request:** cut into `n²` triangles, a bracket at each of the
  `(n + 1)(n + 2)/2` points with barycentric coordinates `(i/n, j/n, k/n)`; then F2 `= max d_hi +
  ℓ/(n √3)` (section 1, "Tightened on demand"). Asked for the worst faces only, by count.
- **New: the face's lower reading,** `F2_lo = max d_lo` over the points read: the face certainly has
  a point at least that far from `Z` (D1 at that point). Nothing here bounds a face's *least*
  distance from below; F4 says where it is 0.
- **Of the whole mesh** (section 4): every point of the mesh lies within `D = max F2` of the
  surface, and some point lies at least `L_M = max` over all vertices and points read of `d_lo` from
  it. Both proved given the reading.

**(b) From the field to the mesh: a cover of cells.** Section 4 said the converse needs a cover of
`Z` by boxes each proved one sheet, or the surface's reach. Those are ways to the *topology*; the
*distance* needs neither: a cell that may hold the surface is bounded as a whole.

*Words.* `M` the level's mesh in the model frame as a set of triangles: the part's own vertices'
faces where the model has several parts (build item 12's ranges), the whole level for a model of
one body. `dist(y, M)` the distance from `y` to the nearest triangle, computed in `f64` (8a.1) as a
value `d̂` and a half-width `η_M` with `dist(y, M) ∈ [d̂ − η_M, d̂ + η_M]`, derived in (c) below
(the rounding of `y = A o` itself included). `T` the tolerance a run is asked at (part 5).

**Lemma C (a cell).** Let `Q` be a closed cube of side `g` in the field's frame and `o` its centre.
(i) Every point of `Q` lies within `(√3/2) g` of `o`. (ii) If `side(fl₃₂(o))` is certified and `r =
min(|lo|, |hi|) − ρ(o) > (√3/2) g`, then `Q` holds no point of `Z`. (iii) For every point `p` of
`Q`, `dist(A p, M) ≤ dist(A o, M) + s_max (√3/2) g`.
*Proof.* (i) Each coordinate of `p − o` is at most `g/2`. (ii) With `q = fl₃₂(o)` and `ρ(o) ≥ |q −
o|` its rounding (cujus's `rounding`; a centre computed in `f64` adds its own, counted there), and
`H` 1-Lipschitz, so `|H(o)| ≥ |H(q)| − ρ(o) ≥ r`; the open ball of radius `|H(o)|` about `o`
holds no point of `Z` (`|H| ≤ dist`, 2.3's free ball), and by (i) `Q` lies inside it. (iii)
`dist(·, M)` is 1-Lipschitz and `|A p − A o| ≤ s_max |p − o|`. ∎

**The cover.** Start from a box `B₀` that holds `Z`: `Flesh::reach_box(0)`. Its derivation (7.5 (2)
with 7.9: where the exact `G` is at most a level, some part's capsule term is at most the level
widened by the join) is about the exact field, and its corner's slack is padded for the box's own
arithmetic; so it holds every point where `H ≤ 0`, `Z` among them. **Proved given B** (review 1
checked it against the code: caro's join lowers the least value by at most the fall the code takes,
`K/2` a level or `K` with two; some capsule lies within that fall wherever `G ≤ 0`; the pad, `2⁻¹³
(far + W) + 1e-6 far`, more than covers the corners' `f64` arithmetic). 8a.3's test of it is **a
regression check**, not what holds the claim: a body whose surface touches the box's face cannot be
built, as the face lies at least the fall plus the pad beyond every surface point unless `K = 0`.
Cut `B₀` into cubes of side `g₀` (four
of the level's cells, proposed), each split into eight while it is not settled, down to `g_min`. At
each cube, one reading at its centre, then the first of these that holds:

1. **free**: Lemma C (ii) holds; the cube is dropped (it holds no point of `Z`);
2. **clean**: `u(Q) = dist(A o, M) + s_max (√3/2) g + η_M ≤ T` (every point of `Z` in it lies
   within `T` of the mesh, by (iii));
3. **a fault**, where `g ≤ g_sample`: a bracket from `o` (below) proves a point of `Z` farther than
   `T` from the mesh; the cube is split no further, so its `u` may stand above the truth by up to
   `s_max √3 g_sample` (the report says so). Every run whose `D′` a rule reads is made at
   `g_sample = g_min` (part 5): the reviewer's model, a ball's mesh shrunk by 2 mm against the
   truth of 2.077 mm, reads `D′` = 8.81 mm at `g_sample` = 4 mm and 2.505 mm at `g_sample = g_min`
   = 0.25 mm;
4. else split, or at `g_min` kept as **unsettled**, with `u(Q)` and the bracket's lower reading.

**The bound (the converse, one way).** *Every point of `A Z` lies within `D′ = max u(Q)` of the
mesh, the most over the cubes kept (clean, faults and unsettled).* *Proof.* The kept and the dropped
cubes cover `B₀`, which holds `Z`; a dropped cube holds no point of `Z` (C (ii)), and for a point of
`Z` in a kept cube C (iii) gives the bound. ∎ **Proved given the reading and B.** No reach, no
assumption about how the sheets lie, no sampling: a part of `Z` the mesh lacks lies in some kept
cube, and that cube's `u` is at least the distance from the mesh of each of its points in the cube.

**The sampler: points on the surface, and what each proves.** At a kept cube whose `u(Q)` passes
`T`, one bracket from its centre along the slope estimated there (D2's search, shared, not copied:
any unit direction is sound, the slope only makes it tighter): certified opposite sides at `o + t_a
u` and `o + t_b u` put a point `z*` of `Z` on the segment between (`H` continuous). With `m` the
segment's middle and `w = t_b − t_a`, **`dist(A z*, M) ≥ dist(A m, M) − s_max w/2 − η_M`** (with
the ends' rounding as D2 counts it). *Proof:* `|z* − m| ≤ w/2`, and the 1-Lipschitz distance. ∎
Each such reading proves that **this** point of `Z` is at least that far from the mesh; it says
nothing of the points between samples, which only `D′` bounds. A placed surface node is a sample of
the same kind (8a.2: its crossing is a certified point of `Z` within its band). **How dense:** one
sample a kept cube not settled clean, so at most one a `g_min` cube where the mesh is worst, and
none where it is clean. A lost part farther than `T` from the mesh is found, to within its cube's
half-diagonal and its bracket's reach: the lower reading is at least `dist(A z, M) − s_max ((√3/2)
g + |m − o| + w/2) − η_M` for the part's point `z` in the cube. Where the field reads short of the
distance (joins: section 1, "What `|H|` does not give") `|m − o|` may be large, or no bracket is
found under the cap: the cube keeps its upper bound only, and says so. So too a part no point of
which the reading can certify inside (thinner than about `2σ` along every line: a ball of radius
under `σ`): it is kept unsettled, never found as a fault, and only `D′` bounds it (8a.3, tests (iv)
and (v)).

**Both ways together.** The Hausdorff distance between the mesh and the surface lies in **`[L, U]`**,
`L` the most of `L_M` and the samples' lower readings, `U = max(D, D′)`. Proved given the reading and
B. Reported whole and by part (part 4). **No rule reads `U` (review 1, finding 1): it measures the
instrument, not the mesher.**

- *`D` is set by the largest triangle.* `D = max F2` carries `ℓ/√3` for every face, 17.5 mm at the
  median man's largest face on the probe (section 1, "How loose"), plus that face's corners' `d_hi`
  (1.0 mm at the median, 8.0 mm at the most: section 1, "How tight"). So on a full level of a person
  `U` is about 20 mm (the reviewer's reading of those two figures) **whatever the mesher does**:
  `ℓ/√3` does not depend on where the corners lie, so a mesh with every corner on the surface and
  the same triangles' sizes reads nearly the same.
- *`D′` is a certificate, not a measurement.* The cover stops refining a cube once it is clean, so
  where the mesh lies within `T` of the surface `D′` sits just under `T`, whatever the truth. The
  reviewer's model: a ball of radius 20 mm meshed with its largest true distance 0.085 mm reads
  `D′` = 0.9998 mm at `T` = 1 mm. `D′ ≤ T` says "every point of the surface lies within `T` of the
  mesh", and nothing finer; at faults it stands above the truth by up to `s_max √3 g_sample` (the
  figures under "The cover" above), which is why a rule reads it only from runs at `g_sample =
  g_min`.
- *What measures the mesher* is each fault place's **proved lower reading** (a point of the surface
  at least that far from the mesh, or a point of the mesh at least that far from the surface) and
  their count (part 4). Part 5's rule decides on those, and on turned faces.

**What it does not prove.** The topology: a mesh within `U` of `Z` both ways may fuse a gap
narrower than about `2U` (two fingers joined by a web: each web point lies within half the gap of
`Z`), add a small handle, or hold a sheet twice. The faces' orientation (F1 and V7 are estimates
until 7.15's G2). The body's area and volume from a mesh (section 4). That a *cube* holds `Z`: a kept
cube may hold none, and then its `u` makes `D′` loose there, never wrong.

**How tight, and what it costs (measured on the median man, `rev-tegmen/1`, 2026-12-11).** A cube
that holds a point `z` of `Z` has `u(Q) ≤ dist(A z, M) + s_max √3 g + η_M` (C (i) twice), so `D′`
exceeds the truth by at most `s_max √3 g` over the cubes that hold `Z`; and by more at kept cubes
that hold none (where the reading cannot free them: within about `(√3/2) g + 2σ` of `Z` in value,
which near a join can be farther in distance). A cube is clean once `s_max (√3/2) g + η_M ≤ T −
dist(A o, M)` (`η_M` is under a micrometre on a person, (c) below, and `s_max` is about 1 on a part
with no scale). **Every cube visited is a reading**, not only those kept: the freed siblings of kept
cubes outnumber them.

The earlier model estimate (30 million readings for a person at 1 mm, scaling as `T⁻²` to 7.5
million at 2 mm, assuming the mesh stood `T/2` off) is refuted by measurement. Measured in release
on the median man (`lods[0]`, 21,112 triangles, cell 15.9 mm, `g₀` = 64 mm, `g_min = T/4`,
`g_sample = g_min`) under a raised ceiling:

- **Whole-body cover (median man) vs section 5's 50 M ceiling:** **10.4 M** readings at `T` = 5 mm
  (36.8 s; fits at 0.2× ceiling), **103 M** at `T` = 2 mm (325–468 s; 2.1× ceiling), and **852 M**
  at `T` = 1 mm (1,552 s; 17× ceiling). The local scaling exponent is 3.05 between 1 and 2 mm and
  2.50 between 2 and 5 mm (not 2), because with a 15.9 mm cell much of the head and thighs stands
  1.5 to 2.5 mm off the field: at `T` = 2 mm the unsettled band around `T` takes **53%** of all
  readings (54.5 M at `g_min`, 3.13 M cubes), freed cubes at `g_min` 21%, upper levels 18%, clean
  cubes 5%, and faults only 2.1% (145,783 cubes).
- **Decided: per-part covers only — no whole-body cover and no higher ceiling.** 8a.5 and 8a.6 run
  per-part covers at a `T` chosen from 8a.1's distances, which fit under section 5's 50 M ceiling:
  at `T` = 2 mm on the median man, **head 37 M** (37.2 M), **hand 2.4 M** (4.8 M both hands),
  **foot 3.6 M** (7.3 M both feet), thighs 27.0 M (both), trunk 14.4 M, arms and shins 9.2 M,
  neck 2.9 M. Past the ceiling the call is refused with the share done.
- **Owed cost cuts (as text, not yet coded; ~35–40% together at 2 mm):** (a) bracket along the
  direction from `A⁻¹` of the nearest mesh point already computed for `u` instead of estimating the
  field's slope (6 readings saved per bracket, ~19%); (b) stop bisection once the decision against
  `T` is settled (`lower > T` or `d̂(A m) + η + s_max w/2 ≤ T`, ~18%).
- **On `[E]`** a reading costs 41 to 48 µs (7.15).

**(c) The distance to the mesh in `f64`, and its rounding `η_M`** (8a.1; review 1's finding 9).
`u = 2⁻⁵³`. The mesh's corners are `f32`, exact in `f64`; a query point `y` is `f64`. Where `y = A o`
is computed from a field-frame point (a cube's centre, a bracket's middle, a node), its own rounding
is at most `ρ_A(o) = 2⁻⁵⁰ √3 (a |o|₁ + |t|_∞)`, `a` the largest `|A_ij|` and `t` `A`'s translation
(four roundings a coordinate, `γ₄ < 2⁻⁵⁰`), and `dist(·, M)` is 1-Lipschitz, so it adds to `η_M`.
Below, a vector's length is computed in `f64` and rounded up, and `a ⊠ b` is the cross product of
the vectors of absolute values with each `−` made `+` (so `|a × b| ≤ |a ⊠ b| ≤ √2 |a| |b|`, by
Cauchy–Schwarz on each coordinate). Each bound is first order in `u`, its constant at least twice
what the count gives, which covers the terms of second order.

*Each triangle* `T = (v₀, v₁, v₂)` gives a value `d̂_T` and an interval `[lo_T, hi_T]` that holds
`dist(y, T)`. Its closest point is the seven regions' (three corners, three edges, the face),
**decided as the least of candidates**, never by a branch on a sign that rounding could flip:

- **An edge** `[a, b]`, `e = b − a`, `f = y − a`: `t = clamp(f·e / e·e, 0, 1)`, `t = 0` where `e·e =
  0` (in `f64` that is only `e = 0`: a nonzero difference of two `f32` corners squares to at least
  `2⁻²⁹⁸`, far above `f64`'s least normal); `d̂_e = |f − t e|`. **Lemma E.** `|d̂_e − dist(y, [a, b])|
  ≤ e_e = 2⁻⁴⁸ (|f| + |e|)`. *Proof.* The computed `t̂` lies in `[0, 1]`, so `a + t̂ e` is a point of
  the edge; `D(t) = |f − t e|` is evaluated at `t̂` within `5u |f| + 6u |e|` (the differences, the
  product, the sum of squares and the root), and `dist ≤ D(t̂)`. `D` is `|e|`-Lipschitz in `t` and
  the clamp 1-Lipschitz, so `D(t̂) − D(t*) ≤ |e| |t̂ − t*|`, with `|t̂ − t*| ≤ (5u |f| |e| + 6u |f·e|) /
  |e|²` (the dot product's error, then the quotient's relative error), so `|e| |t̂ − t*| ≤ 11u |f|`.
  Together `16u (|f| + |e|) < e_e`. ∎ No division by an edge's length survives: an edge of any
  length, 0 included, reads within `e_e`. The corners' regions are the edges' clamped ends.
  **The underflow floor** (the engine's own, added in the build's fix round, rev-prox/1 finding 5;
  `UNDERFLOW_FLOOR` in `proximus.rs`). The count above is of relative roundings only; below `2⁻¹⁰²²`
  a product or a sum is rounded by up to `2⁻¹⁰⁷⁵` absolutely (a face of one point and a query 1e-200
  m from it read `d̂ = 0` in `[−1.5e-323, 1e-323]`). So `e_e` is taken at least `2⁻⁵⁰⁰` m. *Why that
  is enough:* where `e·e` underflows, `|e| < 2⁻⁵¹¹` (with `f32` corners only for `e = 0`, above), and
  any `t` in `[0, 1]` reads within `|e|`; otherwise `f·e`, off by under `2⁻¹⁰⁷³`, moves `t̂` so that
  the reading moves by under `2⁻¹⁰⁷³ / |e| ≤ 2⁻⁵⁶²`; `w·w`, off by under `2⁻¹⁰⁷²`, moves its root by
  under `2⁻⁵³⁶`. Every reading is then within `2⁻⁵¹⁰` of Lemma E's, under the floor; `e·t`'s
  subnormal products and `len_up`'s underflow are each at most about `2⁻¹⁰⁷⁴` or only shrink `e_e`'s
  own term (the re-check, rev-prox/2). Above about `2⁻⁴⁵²` m (`2⁻⁴⁸ (|f| + |e|) ≥ 2⁻⁵⁰⁰`) the floor
  moves nothing. The floor must be at least `2⁻⁵¹⁰`: a floor of `2⁻⁵⁶⁰` misses where `w·w` is
  subnormal but not 0 (`a_distance_whose_square_is_subnormal_is_still_held`; where it is 0,
  `a_distance_whose_square_underflows_is_still_held`). **The certified face takes the same floor on
  its spread** (rev-prox/2, finding 1): with `f32` corners each component of `n` is an exact multiple
  of `2⁻²⁹⁸`, so `|n| ≥ 2⁻²⁹⁸` for a face of any area; `n·f`'s subnormal products put it off by under
  `2⁻¹⁰⁷³` beyond the count, so `d̂_T = |n̂·f| / |n̂|` by under `2⁻⁷⁷⁵`; a side test `ŝ_i` misjudged by
  its own subnormal roundings puts the foot outside the face by under `2⁻⁹²⁴ + 2⁻⁷⁷⁵`, the most the
  plane's distance can then differ from the face's. Both are far under the floor. Without it, a face
  of `2⁻¹⁰` m tilted off the axes and 400 points a few `1e-308` m from its corner, each certified,
  read 400 intervals that missed the distance by up to about `2⁻¹⁰⁵⁵` m
  (`a_certified_reading_whose_products_underflow_is_still_held`).
- **The face.** `n = (v₁ − v₀) × (v₂ − v₀)`, `Ñ = |(v₁ − v₀) ⊠ (v₂ − v₀)|`, and the face's shape number
  `κ = Ñ / (|n̂| − 2⁻⁵⁰ Ñ)` rounded up (`|n̂ − n| ≤ 8u Ñ < 2⁻⁵⁰ Ñ`), infinite where that denominator
  is not positive (the area not certified above 0); `κ ≥ 1`. **`κ` is the cross product's condition as it is
  computed in the model's axes, not the face's shape** (the coder's find of 2026-12-10, written here
  by the lead, not reviewed): with `a`, `b` the two edges, `Ñ² = Σ (|a_j b_k| + |a_k b_j|)² ≤ 2 |a|²
  |b|²`, so `κ` is at most about `√2` over the sine of the angle at `v₀` and is large only for a thin
  face; but a face however thin whose edges lie in a coordinate plane has one product only, nothing
  cancels, and `κ` is 1 (the sliver `(0,0,0)`, `(1,0,0)`, `(0.5, 2⁻²², 0)` read `κ` =
  1.000000000000005). There the certified test is used, and rightly: the cross product is as exact
  as the bound needs. For each edge `i` (`v_i → v_{i+1}` in the face's winding), `s_i = n · ((v_{i+1}
  − v_i) × (y − v_i))`: all three are positive exactly when `y`'s foot `p` on the face's plane lies
  inside `T` (the part of `y − p` along `n` drops out of the triple product). Computed, `|ŝ_i − s_i|
  ≤ ε_i = 2⁻⁴⁸ Ñ |(v_{i+1} − v_i) ⊠ (y − v_i)|` (about `13u` of it: `n`'s, the cross product's and the
  dot's roundings and their inputs'). **Certified inside** where `κ ≤ κ₀ = 2²⁰` and `ŝ_i > ε_i` for
  every `i`; then `s_i > 0`, the closest point is the foot, and `d̂_T = |n̂ · f| / |n̂|` (`f = y − v₀`)
  with `[lo_T, hi_T] = d̂_T ∓ 2⁻⁴⁸ κ |f|` (the numerator's `9u Ñ |f|`, the length's `8u Ñ`, the
  quotient's `u`). `κ₀` is the engine's choice; it keeps that term under `2⁻²⁸ |f|`.
- **Otherwise, the edges.** `d̂_T = min_i d̂_{e_i}`, `hi_T = min_i (d̂_{e_i} + e_{e_i})` (each edge is
  part of `T`), `lo_T = min_i (d̂_{e_i} − e_{e_i}) − b_T`. **Lemma B.** `dist(y, T) ≥ dist(y, ∂T) −
  b_T` with `b_T = min(r̄, min over the `i` not certified of 2⁻⁴⁶ κ |y − v_i|)` and `r̄ = (|n̂| + 2⁻⁵⁰
  Ñ) / (2 ℓ̂)` rounded up (`ℓ̂` the longest edge rounded down; `r̄ = 0` where `ℓ̂ = 0`, a face of one
  point). *Proof.* If the foot `p` is outside `T` or on its boundary, the closest point of `T` is on
  an edge and `b_T` is not needed. If `p` is inside, `dist(y, T) = h` (the plane's distance) and
  `dist(y, ∂T) = √(h² + δ²) ≤ h + δ`, `δ` the in-plane distance from `p` to `∂T`. For a point of a
  convex set, the distance to its boundary is the least of its distances to the lines of its sides,
  and the most it can be is the inradius `r_in = |n| / P ≤ |n| / (2ℓ)` (`P` the perimeter, at least
  twice the longest edge). For a side `i` not certified, `s_i ≤ ŝ_i + ε_i ≤ 2ε_i`, so `p` lies within
  `s_i / (|n| |v_{i+1} − v_i|) ≤ 2ε_i / (|n| |v_{i+1} − v_i|) ≤ 2⁻⁴⁶ κ |y − v_i|` of that side's line
  (the `⊠` bound). ∎ The per-side term is held by
  `lemma_bs_per_side_term_holds_a_foot_inside_by_an_uncertified_side` (a sliver at `κ = 2¹⁹`, read
  inside it by a side not certified: the term four bits smaller, `2⁻⁵⁰`, leaves `lo_T` above the
  distance). Where the face test is not tried (`κ > κ₀`, a zero area included), `b_T = r̄ ≤
  2⁻²⁰ ℓ` (`Ñ ≤ √2 ℓ²`), under 2e-8 m on a 2 cm face; a face of zero area is the union of its edges
  and reads them within `e_e` (its `r_in` is 0).

**A face of zero or near-zero area is read by its edges, not refused**, because refusing it would
blind the instrument where the mesher is worst (7.11's sliver in `pelvis_legs`' notch is such a
face), and its edges are points of it: read by them it is never read nearer than it is (`hi_T`), and
at most `b_T` farther (`lo_T`). No division by its area is made.

*The mesh:* `d̂ = min d̂_T` (ties to the lower face index: the face named), `dist(y, M) ∈ [min lo_T,
min hi_T]`, and `η_M = max(min hi_T − d̂, d̂ − min lo_T)`, rounded up, for the point `y` as given
(the module's `Nearest::eta`, which leaves `ρ_A` out: `proximus` is given `y`, never `o`); a caller
that computed `y = A o` adds its own `ρ_A(o)` by name before using it as `η_M` (`dist(·, M)` is
1-Lipschitz; part 2 does). Under a micrometre for any point within a metre of a person's mesh.
*The search* (a bucket grid of the triangles, each in
every bucket its box meets; shells of buckets about `y`'s): it stops at shell `k` only when `s_k (1 −
2⁻²⁷) − 2⁻²⁷ ℓ_max > d̂` over the faces seen so far, `s_k` the least distance from `y` to the buckets
past shell `k`, rounded down, `ℓ_max` the mesh's longest edge. *Why that holds:* a face not yet seen
lies past shell `k`, so `dist(y, T) > s_k`; its `d̂_T ≥ dist(y, T) − (2⁻²⁸ (dist(y, T) + ℓ_max) +
2⁻⁴⁸ ℓ_max)` (the larger of the two error terms, with `|f| ≤ dist + ℓ`; round 2's review corrected the
quantity's name, the inequality was right), so its `d̂_T` passes the best `d̂`: the
search names the face brute force names, with the same `d̂` to the bit; and every face not seen is
farther than `d̂ ≥ min lo_T` over those seen, so the interval from the faces seen holds `dist(y, M)`.
The rounding of which bucket a face is put in is not counted above: **the reviewer's statement**
(round 2, not derived here, as this text does not say how a bucket's index is computed) is that it
lies far inside the stop's `2⁻²⁷ ℓ_max` margin (the stop's terms leave about `2⁻²⁸ (s_k + ℓ_max)`
beyond what the bound above needs).

*As built* (`proximus.rs`; the build's fix round and the re-check, rev-prox/1 and rev-prox/2):

- **The shell's pad.** The code takes `s_k = √(|o|² + (k g − pad)²)` rounded down, `g` the cell,
  `o` the gap per axis from `y` to the grid's box, `pad = 2⁻²⁸ g` for the rounding of a cell index
  (monotone in the coordinate). The pad is held by `a_face_just_past_the_querys_cell_is_found_within_the_pad`
  (a query `2⁻³⁰` m inside its cell, the nearer face just past the boundary: the pad added in place
  of subtracted stops after shell 0 with the wrong face).
- **The margin is reached in `f64`.** A face read at an edge's clamped far end (`t = 1`, through
  `(y − a) − (b − a)`) can read below the rounded-down gap to its own box (in the reviewer's 20,000
  random draws 40 % did, by up to 5,400`u` relative). With another face's reading between the two, a
  stop without its rounding term (`s_k > d̂`) passes that face over, and the grid names the other:
  the two exact two-face meshes of `a_face_read_below_its_boxs_rounded_gap_is_still_found` are the
  stop seed's catcher (`the_stop_counts_the_rounding_as_the_text_gives_it` holds the rule's
  arithmetic directly).
- **The search's bound.** The shells' loops are clamped to the grid and walk only planes and rows
  that hold a cell of the shell, so they pass at most three times for each cell walked, and every
  shell within the search's reach reads at least one cell
  (`the_shell_is_the_chebyshev_shell_in_its_old_order_within_three_passes_a_cell`, against brute
  force; `a_thin_grids_search_walks_no_more_than_its_steps_say`). A step is a cell read or a face
  entry looked at; past `MOST_STEPS` (`2²⁴`) the reading is refused (`too_much_work`). So a reading
  is at most `MOST_STEPS` steps and one face reading an entry, and its loops pass at most `3 ·
  (MOST_STEPS + one shell)` times, a shell being at most `MOST_CELLS` (`2²²`) cells: after the
  refusal no further cell is read, but the shell under way is walked to its end, uncounted.

#### 2. The mesh at a node (build item 9, written out)

`vinculum::MeshAt` is today a face and a distance, "always `None`". For a body's nodes and one
level (the level asked; another level is another call), each node gets, by what it came to
(`Got`), so that each of a person's 489 nodes says how far the mesh is from it, or why it cannot:

| Node came to | Its point (model frame) | What `MeshAt` holds | Bound |
|---|---|---|---|
| `Surface(Crossing)` (station rays, places, ray-placed feature nodes) | `A · at` | nearest face, its barycentrics and point; the distance; **the error along the node's own ray**; up to 8 nearest vertices | below |
| `Point` (joints, landmarks at a bone's end) | `A · point` | nearest face and point; the distance; **inside the mesh or not**; up to 8 nearest vertices; later the field's depth there | below |
| `NotPlaced(InNumbersOnly { at })`, `NotPlaced(NotRead { at })` (numbers-only features; extremes) | `A · at`, the asked point | as `Point`; labelled **asked**, never the mesher's error | below |
| any other `NotPlaced` | none | none: the reason stands | |

- **The distance.** `d̂ = dist(A x, M)`, the closest point of each triangle in `f64` (8a.1), the
  nearest by distance, ties to the lower face index. For a crossing, the true point lies within
  `e`, the ball of `node.point`'s three coordinate bounds (which count the rounding of `c + m d`,
  as `node.surface`'s bound on `t` alone does not), of `at`, so the true distance is in `[d̂ − s_max
  e − η_M, d̂ + s_max e + η_M]`; for a joint, `e` is likewise the ball of its three readings'
  bounds; an asked point is exact. *(Changed in 8a.2's fix round, review `rev-meshat/1`'s m2; not
  reviewed as text.)*
  Here **`η_M` is 8a.1's `eta` plus `ρ_A(o)` by name**, `o` the node's field-frame point (`at`, or
  `point`): `Nearest::eta` leaves `ρ_A` out, as part 1 (c) says, and this item computed `A o`.
- **The error along the ray** (a crossing only): the ray `c + t d` maps to the model line `A c + t
  A d`; its first hit on `M` from `t = 0` (a watertight test, so a hit on a shared edge or vertex is
  counted once) at `t_M`; the crossing lies at `t` = mid ± e on the point's ball (`node.surface`'s
  middle and bound, which hold the pair `[lo, hi]`), so **the mesh stands `[t_M − (mid + e), t_M −
  (mid − e)] · |A d|` beyond the field's surface along the node's ray** (positive: the mesh outside
  the surface; an interval, exact but for the hit's rounding). *(Changed in 8a.2's fix round,
  review `rev-meshat/1`'s m2 and the builder's reading 1; not reviewed as text.)* **Not counted
  in that interval** (m3): the hit's own rounding and the model line's (`ρ_A(c)`, and the rounding
  of `A d`, so `|A d|` is not certified); their size is about `u |c| / sin θ`, `θ` the angle between
  the ray and the face hit, which can leave the truth out only for a ray grazing a face below about
  `1e-10` rad at a body's scale. Neither bounded nor refused in this round (owed, build list). It
  is the mesher's error **in the node's own measure**: at a station's ray, the mesh's radius less
  the field's. No hit within the node's cap (`CAP` times its asked distance and its band): `not
  measured`, said; a crossing whose own place along the ray was not measured is said so too, never
  given bounds. **A ray asked no distance** has no cap: it is searched to the level's box's far
  side, as the field's search is (m9); from an origin outside the mesh its hit can then be another
  part's, and the reading's side says when the origin is outside (a cap of `CAP · t_hi + band` is
  owed, as text first). Whether `c` is inside the mesh (the winding below) is given beside it, **taken
  at `A c`** (the builder's reading 2, kept): a ray from outside the mesh first *enters* it.
- **Inside or not** (a point node, an asked point): the winding number of the closed mesh at the
  point (the sum of its triangles' signed solid angles over `4π`), an integer for a closed,
  consistently wound mesh away from it (the mesher's output is closed:
  `every_sculpt_is_a_closed_surface`; a level with open edges, as some coarse ones have, reads off an
  integer near them). **Shared, not copied** (review 1, finding 8): `inversa::winding` (`inversa.rs`,
  Van Oosterom and Strackee's formula with `dmath::atan2_f64`) is made `pub(crate)` and summed over
  the level's faces as they are wound (its `way` all 0), or its loop's body becomes one `pub(crate)`
  sum that both call; `by_winding`'s answers do not move by a bit (its tests and the 52 meshes'
  counts hold it). **Its judgements, each named:** the integer `k` nearest the sum, where the sum
  lies within 1/4 of it and the point is farther than `η_M` from every face; else **not judged**
  (the sum's rounding grows as the point nears a face; the 1/4 is the engine's choice, not derived).
  `k = 1`: **inside**. `k = 0`: **outside** (a hollow: a point inside a piece wound inside out within
  a piece wound right reads 0 too, and is outside the solid). Any other `k`: **wrapped `k` times**,
  with `k` given: 2 or more is the mesh's surface wrapping the point twice (a fold, or two sheets
  over one place), −1 a point inside a piece wound inside out; never called inside or outside, and a
  finding for the mesher at that node (counted in the report). A joint outside its own mesh is a
  finding for the binding; a joint wrapped `k` times is a finding for both.
- **The field's depth** at a point node and at an asked point: V3's `[d_lo, d_hi]` there (D1 and D2,
  after build item 6). With it, an asked point's gap from the mesh splits into the generator's gap
  from the field and the field's from the mesh; without it the asked distance is a sum of the two
  and is labelled so.
- **The nearest vertices:** up to 8 **places**, by distance, ties to the lower index, each with
  its distance; copies of one place (vertices at one `f32` point, welded or split) are one place,
  listed once with its lowest index and its count of copies, as `tie_vertices` reads them (m4,
  decided by the lead in 8a.2's fix round). V3 at those places is owed (8a.2b, build list); V4
  once item 7 is built.
- **The level read** is named in each reading (its counts of vertices and triangles and a CRC-32
  of its positions and indices): a call on another level overwrites every node's reading (m8).
- **Later, the weights.** Once the skin is bound (FABRICA's binding, its build item 3), the bone
  weights at the nearest point, interpolated from its face's three vertices by the barycentrics. A
  node whose own bone weighs nothing at its mesh point is a finding: this is where the skeleton, the
  nodes and the mesh are read as one. Empty until then, with the reason.

**What it is, said plainly.** For a crossing, the distance and the error along the ray are **the
mesher's error at that named place**, within the node's band and the hit's rounding. For an asked
point it is the distance from the generator's number to the mesh, which includes the field's own
gap. A vertex's nearest nodes (section 2, "From a vertex") are the same query turned round and wait
for build items 6 and 7. **Bounds:** at most `MAX_NODES` nodes a call, 8 places a node. The work a
node: one nearest query (a crossing two, its point's and its origin's), one ray, one pass over every
place of the level for the nearest (the builder's reading 9), and one winding sum (every triangle)
**for each distinct point judged**: a point's or an asked point's own, a crossing's origin `A c`,
memoised by the point, so a station's rays share one (m5, decided). The call returns its work
(winding sums times triangles, nodes times places). **Cost, measured** (review `rev-meshat/1`,
release, the median man at level 0: 467 nodes, 21,112 triangles): 1.31 s a call before the memo,
1.23 s of it 465 winding sums at 126 ns a face; after the memo, measured once in release by the fix round (the median man's test, alone in its run): 0.774 s a call, 199 winding sums (4,201,288 solid angles, about 0.53 s at that rate) and 4,909,470 place distances. Its ceiling is the product of
the limits: `MAX_NODES` sums of `MOST_TRIANGLES` faces, about 4.1e9 solid angles, **about 8.6
minutes a call** at that rate. No cap on that work is built: owed, a work cap refused by name; and
an engine caller must offload the call (AGENTS rule 15). Rest pose only (T10 (a)).

#### 3. Turned faces by class

`inversa` judges each face (build item 5's `judge`; F1) and gives no cause. Of 7.11's three causes
the first (a vertex held in its cell coordinate by coordinate) cannot be seen on a finished mesh,
whose cells are not kept; it is mended and not classed. Each turned face is put in the **first**
class that holds, in this order, and each class's own count is given as well (a face may meet
several):

1. **thin** (7.11's third cause): on the line through the face's centroid along the slope `inversa`
   judged it by, five readings at `−h`, `−h/2`, the centroid, `+h/2` and `+h` (V8's rule, `h` the
   level's cell; five since the lead's decision of 2026-12-11, section 8, V8) give certified signs
   that change at least twice in order along the line (`+ − +` or `− + −`, a signless reading passed
   over): **`Z` crosses that line at least twice within the span read**
   (from `−h` to `+h`), so the two crossings are at most `2h` apart. That is what is proved, given the
   reading, **of the field**. It is not proved that two sheets lie nearer than a cell (the crossings
   may be up to two cells apart: review 1, finding 7), nor that the two crossings are why the face
   turned: both are the class's attribution.
2. **sliver**: the face's least altitude is under `h/16` (7.11's sliver in `pelvis_legs`' notch: two
   vertices 0.9 mm apart in a 25.9 mm cell). An exact fact of the mesh; the `1/16` is the engine's
   choice.
3. **other split** (7.11's second cause, where its mend did not take): with the face wound `(a, b,
   c)` and its longest edge `(b, c)`, the class applies only where that edge is **manifold and
   consistently wound**: exactly one other face holds it, and that face is wound `(c, b, d)` (the
   edge the other way). Then the two faces make the quad `a → b → d → c`, and its other split is
   the two faces `(a, b, d)` and `(a, d, c)`, wound as the quad is; the face is **other split**
   where `inversa` judges both right. Exact, of `inversa`'s rule. Where the longest edge is open
   (one face), non-manifold (three or more) or wound the same way by both faces (as a face turned by
   swapping two corners is), the class does not apply, and the face goes on to the next class.
4. **unclassed.**

A face may meet the thin rule and the sliver rule at once, and is then thin, the first that holds;
each rule's own count is kept apart. V8 and the sliver check's `two_sheets_near` (7.11) can
disagree on one face: V8 does not read the angle between the slopes at the two crossings, which
`two_sheets_near` does, so a ridge or a notch thinner than a cell along the slope is a thin place
by V8 even where `two_sheets_near` finds no second sheet (`pelvis_legs`' pinned sliver, below, is
both).

**V8's blind spot is its direction, not the count of readings** (`rev-inversa/1`, 2026-12-11).
V8 reads only along the slope `inversa` judged the face by, so thinness across the slope — a thin
sheet's rim or edge, or a face judged at a crease where the slope is read at the crossing rather
than the centroid — is missed. On the 52 meshes (418 turned: 360 thin, 17 sliver, 13 other split,
28 unclassed), of the 58 turned faces not thin, 50 show two crossings within `±h` along the face's
own normal (49 found by five readings there), while only 2 of the 58 have two crossings along the
slope that fall between the five readings. Of the 28 unclassed, 22 were judged at a crease, 25
show two crossings within `±h` along the face's normal or between the slope's readings, 24 have a
second crossing along the slope between `h` and `2h`, and only 1 shows none (`runestone_t3` mesh 3,
triangle 1040). Thus "unclassed" mostly means features one to two cells thick, creases and rims
seen across the slope, not "no thinness". On thick bodies (sphere, box, rounded box, torus,
capsule and two joined balls, field shifted up to `±0.45 h`), five readings gave 0 false thin in
about 92,000 face judgements.

Faces not judged are counted apart, with `inversa`'s reason. A level with no cell of its own (a
simplified one) is classed with the cell of the level it was simplified from, and says so: the
answer records the cell it was classed with and whether that cell is the level's own or the cell
of the level it was simplified from (`cell_of` is what the caller asserts; on a simplified level,
whose faces are larger than the source cell, `thin` still proves two crossings within `2h` of the
source cell, but the attribution to the mesher's cell does not hold and `h/16` is a sixteenth of
a cell the simplified level does not have). On a sculpt (a prop) there is no counted slack, so the
thin class there is **an estimate**, labelled.

Settled as built (the builder of 8a.4 found the text silent; the lead's decision of 2026-12-11):
where two or three edges tie for the longest, the last of them in the face's order is taken, as
`face()` picks its widest corner; a face "holds" an edge where its corners stand at the edge's
two ends by position, as `by_winding` joins corners (not by vertex index); a reading's sign is
certified only past the slack at that reading (with no slack counted, a reading's sign is its own,
and 0 or not a number has none).

**Owed (`rev-inversa/1`, 2026-12-11):**

- *Face-normal line count:* a second five-reading line along the face's own normal, reported as a
  count of its own and **not** folded into `thin` (a tangent line at depth `d` crosses a convex
  surface of radius `R` twice within `±h` when `d < h²/(2R)`, so its false positives on thick
  curved bodies must be measured first).
- *Bracket search between readings:* on a 1-Lipschitz field, no crossing lies between two readings
  where `|v_i| + |v_j| ≥ |x_i − x_j| + 2σ`; otherwise halve up to `k` halvings (at most `4 · 2^k`
  readings), giving "no sheet thicker than `h/2^(k+1) + 2σ` along this line" (proved on a body, an
  estimate on a sculpt).
- *Thin sub-kind:* `thin` lumps together a thin sheet, a ridge or notch, a gap and two bodies,
  whose mesher mends differ (finer cell; sharp-feature vertex; meshing per part); report the
  crossings' brackets (free from the five readings), the angle between slopes at the two crossings
  (`two_sheets_near`'s measure, about 12 readings), and on a body `cujus` at both crossings.

#### 4. The report

What an agent reads, one body and one level a report, every number with its bound and what it
rests on (`side`'s source: caro's slack today, `[E]` later; B):

- **Header:** the body, the level and how it was made (meshed at cell `h`, made coarse by the mesher
  at cell `h_L`, or simplified from level `k`, as build item 12 keeps it; `not known` where it did
  not, and then no rule of part 5 reads the level), `T`, `g_min`, `g_sample`, the readings spent,
  whether a ceiling cut the work.
- **Both ways:** `[L, U]`, said to measure the instrument (part 1, "Both ways together"); `D` and
  `L_M` (mesh to surface); `D′`, labelled **a certificate, not a measurement** (at most `T` where every
  kept cube is clean; inflated by up to `s_max √3 g_sample` at faults), with the `g_sample` it was
  read at, and the most sampled lower reading (surface to mesh); counts of cubes free, clean, faults
  and unsettled; percentiles 50, 90 and 99 of `d_lo` and `d_hi` (section 4).
- **Samples, and what each is.** A **sample** is a point with an interval for its distance:
  a vertex (`[d_lo, d_hi]`, mesh side), a face point read on request (the same, mesh side), a kept
  cube (its bracket's lower reading, or none, and `u(Q)`: field side, at `A m` for a bracket's middle
  `m`, else at `A o`), a node placed by a crossing (its distance's interval, part 2: field side). A
  face's F2 is a bound over the whole face, not a sample (it never settles below `ℓ/√3`). Against
  `T`, a sample is a **fault** where its lower reading passes `T`, **clean** where its upper bound is
  at most `T`, and **unsettled** where it straddles `T` (lower at most `T`, upper above it, or no
  upper: `d_hi` not measured).
- **Places and sites.** In the model frame, over a grid of cell `h` (the level's cell, in the model
  frame) kept in an **ordered map** (a `BTreeMap` keyed by the cell's integer coordinates: the crate's
  `clippy.toml` forbids a `HashMap`), members within `h` of each other are joined by single link, in
  index order. A **site** (a fault place) joins the fault samples **and the turned faces** (each by its
  centroid) together; an **unsettled place** joins the unsettled samples alone. A site gives its worst
  member, its **span** (the greatest distance between two members), the sides its fault samples are
  on (mesh side: a part of the mesh far from the surface; field side: a part of the surface far from
  the mesh, which the mesh lacks), the part read least there
  (`Flesh::part_values`), its bone, `τ` and angle (V6), whether V8's rule finds two crossings there,
  and its **class**, the first that holds: **thin** (V8's rule holds at a fault sample, or a turned
  face of it is thin), **sliver**, **other split**, **unclassed** (by its turned faces, part 3), else
  **distance** (fault samples only, none thin). Each site is counted once whatever it holds: a thin
  turned face inside a thin fault place is one site (review 1, finding 4). Sites and places, not
  samples, are counted.
- **Extents, each way apart** (review 1, finding 2): how much of the surface the faults and the
  unsettled stand for. *Mesh side:* a vertex stands for a third of the area of the faces round it
  (these shares add up to the mesh's area); a face point read on request adds none (it locates, it
  does not measure). *Field side:* a kept cube stands for `g²`; in a run at `g_sample = g_min` every
  fault and unsettled cube is at `g_min`, so this is a count of cubes, written as an area so that a
  run at another `g_sample` compares alike. (`g²` is not the area of `Z` in the cube, which nothing
  here measures; on a smooth surface that is about `g²/√3` a kept cube by the count in part 1, an
  estimate. Both sides of one comparison use the same measure, so the factor cancels.) Each way,
  the report gives the faults' extent and the unsettled extent, and the unsettled share of the whole
  (a printed figure, never a gate: R0), and never adds the two ways.
- **By part:** for each part, the same pair `[L, U]` each way, its sites and unsettled places with
  their extents, its turned faces by class.
- **Turned faces** by class (part 3), each listed with its triangle, centroid, angle and part.
- **The nodes:** each node's `MeshAt` (part 2), the worst error along its ray first.
- **Ceilings** (AGENTS rule 15; section 5's): the aggregates under 8 KB; vertices, faces, cubes,
  places and nodes by page only, at most 256 entries and 64 KiB a page (proposed), the worst first,
  with `cut` saying what was left out; 50 million readings a call.
- **Where it runs:** pure functions of the level's mesh, the `Flesh` and `A` in `specula-model`,
  reached by tests and by the measuring item; in the engine only through `Engine::offload`, on
  request, once the nerve's tool asks for it (no tool in this list). Never on the engine thread,
  never charged to a build, never changing a grid or a mesh (T12). Deterministic as section 5: cubes
  visited in a fixed order (Morton order inside each root, roots by index), every aggregate taken in
  that order; the same build gives the same report to the bit.

#### 5. What is measured first, and the rule the numbers will be read by

**Measured first:** the median man and the median woman, and the five test bodies (`biped`,
`quadruped`, `serpent`, `forked`, `pelvis_legs`), each at every level of detail as built, with
their nodes where they have them (the person's; the five have none). Beside them, the 52 meshes of
7.11 for turned faces by class only.

**`T`, set by the lead (2026-12-10).** `T₀` = **2 mm for the first run, under caro's counted
slack**, and **1 mm once the enclosure's readers exist** (build item 13). The reason is the
reading's floor: a bracket cannot close below where `side` is unknown at both its ends, about 1 mm
across on a thigh today (section 1, "How tight"; `d_hi` is 1.0 mm at the median vertex), so at 1 mm
under the slack about half the median man's vertices would straddle `T` and R0 would be decided
before any number came in (review 1, finding 2). 2 mm lies above that floor and below the 2.4 to
4.5 mm gaps the outline lane reported, so the faults it was meant to find can still be told. On
`[E]` the floor falls by about ten orders (7.15), and 1 mm is then the target. At a level the
mesher made at cell `h_L`, `T_L = T₀ h_L / h₀`. `g_min = T/4`. **`g_sample = g_min`** for every run
whose `D′` a rule reads; a quicker locating run may take `g_sample = 4 T`, and its report marks its
`D′` inflated.

**The rule, stated before any number exists.** The levels R0 to R3 read are those **the mesher
made**, full or coarse (each at its own `T_L`), as the header says; never a simplified level, and
never a level whose making is `not known` (R4).

- **(R0) What counts, and when the instrument can decide** (round 2's finding N1, the lead's
  decision of 2026-12-10). Only faults (sites) and turned faces decide anything; clean and unsettled
  samples decide nothing (part 4's words). Turned faces are exact counts and always decide. **A
  proved fault site always decides**: R2's trigger and R3 fire on any proved site, whatever the
  unsettled extent, as each rests on a point proved farther than `T` and needs no completeness.
  **R0's gate applies only to the two rules that claim something is absent: R1's ratio and R2's
  adoption.** For those, the instrument **can decide at this `T`** only where, on the levels read,
  the unsettled extent is at most the faults' extent on the way concerned (mesh side by area, field
  side by `g²`: part 4). Where it is not:
  1. **one tightening, and one only:** the reading function moved to the enclosure's readers (build
     item 13) once they exist, and the run made again at `T₀` = 1 mm. Faces at `n = 8` or `g_min`
     halved are not a tightening here: neither moves the reading's own width;
  2. if the unsettled extent still exceeds the faults' on that way (or item 13 does not yet exist),
     the report says **"the instrument cannot decide at this `T`"** for R1's ratio or R2's adoption,
     that rule is not applied, and the decision goes to the lead. There is no loop.

  **Where a level has no fault site**, the report says **"no distance fault proved at `T`"** and
  prints the unsettled share of the whole each way (the unsettled extent over the sum of the fault,
  unsettled and clean extents on that way: part 4). The share is **a printed figure, never a gate**;
  no threshold is named.
- **(R1) Mend today's mesher where the field is thin within a cell's span** (7.11's third cause and
  its end: sample finer there), written as text first, if the **thin sites** are at least half of
  all sites, over the seven bodies' levels read (a ratio, so R0's gate applies to it). Sites are
  counted in one unit, each once (part 4):
  a thin turned face inside a thin fault place is one site, not two. Under half: the class with the
  most sites is written up first instead.
- **(R2) The outline pass (`m6-ora`)** is reviewed, brought level with the working line in its own
  worktree and measured again by this instrument if any level read has a **site that holds a fault
  sample and is not thin** (distance error the thin mend does not reach, which is what the pass is
  for; any proved site triggers it, R0's gate not applying). It is adopted for distance (R0's gate
  applying to the adoption) only if, on every body and level measured, **by the sites' proved
  lower readings**: the count of sites holding a fault sample does not rise, the largest proved lower
  reading among them does not rise, and on at least one level one of the two falls; `inversa`'s
  turned count does not rise; and a level certified within `T` before (`D′ ≤ T`, read from a run at
  `g_sample = g_min`) stays so. **Never by `U`** (part 1: it is the largest triangle's size), and not
  by the pass's own `farthest` (an estimate, by its own handoff). With no such site, it stays parked.
- **(R3) A certified mesher** (the proof lane's, after its refuted default cutting is mended) is put
  to the owner only if, after R1's and R2's mends are built and measured here, a site remains on a
  level read that neither reaches: an **unclassed** site (a turned face that is not thin, not a
  sliver and not other split), or **a site that is not thin, holds a field-side fault sample, and
  spans at least the level's cell `h`** (a part of the surface the mesh lacks that the mesher's grid
  was fine enough to sample). Any such proved site fires it, R0's gate not applying. Class, sides
  and span are fields of the report. Its cost goes beside it (5 to 10 times the triangles and 10 to 41
  times the time, as measured on that lane).
- **(R4) Coarse levels.** A simplified level's faults go to the levels-of-detail work (`lod.rs`,
  owed), not to the mesher, and no rule here reads it; a level the mesher made coarse is read by R0
  to R3 at its own `T_L`; a level whose making is `not known` is reported and read by no rule (build
  item 12 keeps how each level was made).
- **(R5) Nodes.** A node's error along its ray is a sample like any other and joins a site or a
  place; the nodes decide nothing of the mesher alone. A joint outside its mesh, or a node whose own
  bone weighs nothing at its mesh point, goes to the binding's work; a node wrapped `k` times (part 2)
  is reported beside the turned faces and, like every node, decides nothing alone.

**Why R0's gate reads only claims of absence (round 2, finding N1).** The reviewer's model: a
ball's mesh shrunk uniformly by `δ`, at `T` = 2 mm, `g_min` = 0.5 mm, `σ` = 0.2 mm, field side,
shares by `Σ g²` of the kept cubes (`sim/summary2.txt`):

| `δ` (mm) | Faults | Unsettled |
|---|---|---|
| 0 or 0.5 | 0 | 0 |
| 1.0 | 0 | 0.107 |
| 1.5 | 0 | 0.454 |
| 2.0 | 0 | 0.826 |
| 2.25 | 0.129 | 0.871 |
| 2.5 | 0.475 | 0.525 |
| 3.0 | 0.681 | 0.319 |

The gate as round 2 wrote it (unsettled at most faults each way, gating every rule) read "cannot
decide" for a mesh uniformly 25% beyond `T` (`δ` = 2.5 mm), and a level with no fault read
unsettled from about `δ = T/2`; the unsettled band is set mostly by the cover's geometry (`(√3/2)
g_min` and the bracket's `w/2`), not only by the slack. The caveat, in the reviewer's words: "my
model gives no bracket where the centre's side is unknown (T4 (a)'s two-sided bracket is missing),
which inflates unsettled near the surface. The fix (cover3.rs) is written and not run. It would
lower the δ >= 2.25 unsettled shares and not the δ <= 2.0 ones, where nothing is a fault anyway."

#### 6. The build list (one coder an item; none changes how a mesh is made)

Each item: its files, its tests, a seeded fault for each test (seen to fail, then put back), what it
waits for. **Every seed names a listed test it fails** (review 1, finding 3). With section 8's items:
8a.1, item 5 and item 6 can go side by side; build item 9 is 8a.2, item 10's aggregates are 8a.5's,
and item 14 is 8a.6. After round 2's review, 8a.2, 8a.3 and 8a.4 may be briefed: **8a.2 and 8a.3
start after item 6, and 8a.4 after item 5**, both of which are being coded from 2026-12-10; 8a.5
and 8a.6 after round 2's fixes (made, and read by the lead from the diff).

- **8a.1 `proximus`: the nearest point on a mesh.** *Status:* built; reviewed (`rev-prox/1`),
  fixed, re-checked (`rev-prox/2`: merge after named fixes), those made by a finisher and not
  re-reviewed. New
  `crates/specula-model/src/nervus/proximus.rs` (declared in `nervus.rs`) and its tests: the closest
  point of a triangle in `f64` (by its seven regions, decided as the least of candidates), its
  interval and `η_M` as part 1 (c) derives them (Lemmas E and B; `κ₀ = 2²⁰`; a face of zero or
  near-zero area read by its edges, never refused, no division by its area); a bucket grid of
  triangles with an exact search by shells (part 1 (c)'s stop, which counts the rounding); the first
  hit of a ray, watertight; the winding number **shared with `inversa::winding`** (part 2: made
  `pub(crate)` or its sum split out, `by_winding` unchanged) and its four judgements (inside,
  outside, wrapped `k` times, not judged). Deterministic, ties to the lower index. *Tests:* against
  brute force on seeded random meshes (the same face and `d̂` to the bit); a point on a face within
  `η_M`; a lat-long ball's vertices and face centroids against the closed form, each closed-form
  distance inside its interval; **faces of no area**: three collinear corners, two corners the same,
  all three the same (each interval holds the closed-form distance to the segment or the point, and
  nothing reads NaN); **a sliver below the floor** (altitude `2⁻²² ℓ`, **turned off the axes** so
  that `κ > κ₀`, which the test asserts before it reads; and the same sliver lying in a coordinate
  plane, where `κ` is 1 and the certified test is used: the same assertion on both) with the point
  at its incentre in its plane (true distance 0 up to the point's own rounding, which the test
  bounds: `lo_T` at most that bound); a ray through a shared edge and
  through a vertex hits once; a closed ball's winding 1 inside and 0 outside; two balls one inside
  the other wound alike, wrapped 2 times inside the inner; a ball wound inside out, wrapped −1 times
  inside; `by_winding`'s pinned answers unchanged. *Seeds:* the search stops one shell early
  (caught by a long thin triangle across buckets, against brute force; that this seed is caught was
  checked by neither review); the search stops without its rounding term (caught not by the long
  thin triangle but by a face read at an edge's clamped far end below the rounded-down gap to its
  own box, another face's reading between: the two exact meshes of
  `a_face_read_below_its_boxs_rounded_gap_is_still_found`, part 1 (c), "As built"); an
  edge region taken as a vertex region (caught by the ball's closed form); `b_T` dropped from `lo_T`
  (caught by the sliver at its incentre: `lo_T` above 0); the winding's sign flipped
  (caught by the ball: −1 inside); a wrapped 2 judged inside (caught by the nested balls); the edge
  hit counted twice (caught by the ray through the shared edge). **`κ₀` has no seed** (round 2,
  finding A1): "the face's plane tried at every `κ`" is not a fault (in a face of no area the exact
  `s_i` are 0, so it is never certified inside; the reviewer's model certified 15,912 faces with `κ`
  above `2²⁰` with no NaN and no miss), and a `κ₀` of `2⁶⁰`, which the reviewer suggested, fails no
  test listed here by anything this text shows (the sliver's interval only widens, and the search's
  agreement with brute force rests on the actual roundings, not on the bound). What `κ₀` is for: it
  makes the face's bound tighter (`2⁻⁴⁸ κ |f|` under `2⁻²⁸ |f|`) and keeps the first-order count
  valid (`8uκ` far under 1); the bound stays sound without it for `κ` up to about `2⁴⁰` (the
  reviewer's model). Waits for nothing.
- **8a.2 The mesh at a node** (part 2; build item 9). `vinculum.rs` (`MeshAt` widened, `mesh_at`)
  and `vinculum/tests.rs`. *Tests:* a capsule's nodes on a capsule's ring mesh with every vertex on
  the surface (each distance within the chord's sag in closed form); the same mesh with the vertices
  near one node moved out by 2 mm (the error along the ray reads 2 mm within its bound); a joint of
  the capsule inside, a point past its cap outside; the median man's nodes at `lods[0]`: the count by
  what each came to pinned, every crossing with a `MeshAt`, the numbers reported, not held. *Seeds:*
  the crossing's bound `e` left out of the distance (caught with the field held flat a sixth of a band
  inside, item 2's calibration, which puts the truth near the interval's end); the sign of the error
  along the ray flipped; a joint judged by the wrong winding; the asked point labelled the mesher's
  error. **Waits for 8a.1 and item 6** (review 1, finding 5): the distance's interval needs `s_max`,
  and a point node's needs `ρ`, both item 6's (`A`'s singular values and `ρ`, T2); so does the
  field's depth.
  *Status:* built (`m6-mesh-at`); reviewed (`rev-meshat/1`: "merge after these fixes": the
  intervals held an independently computed truth in every probe, the tests did not hold the
  bounds); the fix round made by a finisher and not re-reviewed: tests computed outside the code
  (seven transforms, a held-off crossing at scale 100 and 1 km away, the asked point 1 km away by
  TwoSum, the depth at 1 km, a joint's ball, a refusal mid-list, `η_M`'s formula), and the
  builder's four seeds with the review's ten kept in the module's `Faults`, each failing a named
  test; a crossing not measured along its ray said so; the spread on `node.point`'s ball; places
  once; the winding memoised by origin, the work returned; the level named. **8a.2 merges without
  V3 at the vertices** (8a.2b). *The median man at level 0, as the review attributed his figures:*
  +4.823 mm along the ray at `neck.under_the_skull@0` is **the mesh's** (it bridges the crease
  between the neck and the skull; the top four errors are two rays); the widest interval, 2.354 mm
  at `head.crown@3`, is **the node's band**; `hand_r.web.1` outside and `hand_l.web.1` inside is
  **the mesh's** asymmetry of about 0.4 mm at mirrored points (the instrument is right); `root.head`,
  `root.tail`, `head.tail` with `landmark.vertex`, and the 99 asked points outside are **the nodes'
  places** (95 of the 99 outside the field too). *Owed from the review, each in no lane yet:*
  - `t_M`'s rounding bounded, or grazing hits refused (m3): about `u |c| / sin θ`, which leaves the
    truth out only below about `1e-10` rad;
  - a work cap on `mesh_at`, refused by name (m5): today's ceiling about 8.6 minutes a call; an
    engine caller offloads it meanwhile (AGENTS rule 15);
  - a cap on the search of a ray asked no distance (m9): `CAP · t_hi + band`, as text first.
- **8a.2b V3 at the nearest vertices** (part 2, owed since item 6 merged, `b835addb`; decided not
  in 8a.2's fix round). Each of a node's 8 nearest places gets item 6's `[d_lo, d_hi]` (V3) through
  the same reading as the node's own depth. Its cost is not measured: about 8 field readings' worth
  of `off` a node, each up to `MAX_VERTEX_READINGS`. Waits for nothing but a coder.
- **8a.3 `tegmen`: the cover and the sampler** (part 1 (b)). New
  `crates/specula-model/src/nervus/tegmen.rs`. The cover takes the reading function as an argument
  (`side`; `Flesh`'s is the one used outside tests), so that a test can give it a field in closed
  form and a reading pushed by `σ` (T14). *Tests* (the letters are the seeds' below):
  - (i) a ball's field against a lat-long ball, `A` the identity (`D′` at or above the true most,
    the chord's sag in closed form, and at most `T`);
  - (ii) the same mesh with a cap of faces taken out and the hole closed flat (the cap's far point is
    found: a fault, its lower reading at least its true distance less the cube's half-diagonal and
    the bracket);
  - (iii) two balls' field with only one ball meshed (the other is a fault, by part);
  - (iv) **a small ball between samples**, set at a corner shared by eight cubes at every level and
    not meshed at all (the mesh is of another ball, about 10 mm away), of radius 0.05 mm at `T` = 1
    mm (`g_min` = 0.25 mm: under a third of it), read with a `σ` of 0.002 mm, so that its inside can
    be certified: **found, a fault**, its lower reading at most its true distance. This is the part
    lost between samples. (A part whose radius is under about `σ` cannot be bracketed, as no point of
    it is certified inside: it is then kept unsettled, never found, and `D′` alone bounds it, as (v)
    holds);
  - (v) the same small ball **under a reading pushed outward by `σ`** (`F̃ = H + σ`), with `σ` = 0.2
    mm, the median man's: the eight cubes round it are kept, unsettled, at every level, and **`D′` is
    at least the ball's distance from the mesh** (closed form, less its radius);
  - (vi) **the cube's bound, cube by cube** (review 1, finding 3 (a)): a plane field (`H` the height
    above a plane set `g_min/64` above one of the cubes' grid planes, which is a grid plane at every
    level, so that every cube meeting `Z` has its centre `g/2 − g_min/64` from it, on the mesh's side)
    against a mesh of the parallel plane `ε = 0.6 T` above it in the model frame, under `A = 2I`, the
    mesh wide enough that every kept cube's points have their nearest mesh point straight above, the
    cover given the start box: **every kept cube that meets `Z` has `u(Q)` at least `ε`**, the farthest
    point of `A (Z ∩ Q)` from the mesh, in closed form. (Such cubes are clean at `g ≤ (0.4 T −
    g_min/32) / (√3 − 1)`, about `0.55 T`, so under `ε`);
  - (vii) **each fault's lower reading at most the true distance of the point it brackets** (finding
    3 (b)): the ball's field read pushed outward by `σ`, against its lat-long mesh grown outward by 2
    mm, at `T` = 1 mm: for each fault, the lower reading is at most the upper end of `dist(A z*, M)`
    (8a.1's interval), `z*` the bracket's segment's crossing of the sphere in closed form. The push
    leaves the unknown band, and so the bracket's middle, inside the surface, farther from a mesh
    outside it than `z*` is;
  - (viii) a capsule mesh shrunk by `ε` = 2 mm, at `T` = 1 mm and `g_sample = g_min` (`D′` at least
    `ε`, and at most `ε` plus the sag, `√3 g_min`, `2σ`, `2ρ` and `η_M`: a kept cube's centre is
    within `(√3/2) g + 2σ + 2ρ` of a capsule's surface in value, and a capsule's field is its
    distance, review 1);
  - (ix) **one person's cover counted** (finding 6): the median man at `lods[0]`, `T` = 2 mm, under
    the slack: the readings spent (kept, freed, parents, brackets) and the time, reported and not
    held; it says whether a person fits under the ceiling before 8a.6 commits to a `T`;
  - (x) a regression check of `B₀` (part 1, `reach_box(0)`, proved given B): every certified point of
    `Z` the sampler finds on the seven bodies' `lods[0]` lies inside it.

  *Seeds, each with the test that fails:* `√3/2` taken as `1/2` in the free test (iv: the seeded
  test frees a cube once `0.366 g` passes the ball's radius, `σ` and `ρ`, so the eight cubes round the
  ball go at `g_min` and above, and it is lost; the reviewer's model, with its own `σ`, reads `D′` =
  0.9998 mm against a truth of 10.29 mm in round 1's run, and the ball lost with `D′` = 0.9998 mm
  against a truth of 12.05 mm in round 2's); `σ` dropped from the free radius, `|F̃|` taken for
  `min(|lo|, |hi|)` (v: under the push the seeded radius `|F̃| − ρ = H + σ − ρ` passes the half-diagonal
  wherever `σ` passes the ball's radius and `ρ`, so the eight cubes are freed at every level and `D′`
  falls under the ball's distance); the bracket's `w/2` dropped from the lower reading (vii: the
  middle lies inside the surface, `|H(m)|` up to `2σ` deep, and so farther than `z*` from a mesh
  outside it); a cube's `u` taken without `s_max` (vi: the seeded `u` is `|ε − g + g_min/32| +
  (√3/2) g = ε − 0.134 g + g_min/32`, under `ε` at every such cube). *As built (`rev-tegmen/1`
  fixes):* corners lie on a dyadic lattice (quantum `2⁻⁴⁰` m, past 1,024 m refused) so `ρ(o)` is
  the `f32` reading only; brackets are capped at the cube's scale (`√3 g + 2σ(o) + ρ(o)`), a fault
  is counted only when its middle lies within the cube widened by its reach and is reported at
  `sample.middle` (M1); `clean_cubes`, `faults` and `unsettled` lists carry a hard `most_listed`
  ceiling (default 4,096, max 65,536, worst first, with exact omitted and per-level counts;
  `g_sample < g_min` refused, M2); non-ignored tests hold `cover()` directly on a one-bone capsule
  flesh (m3) and all four rounding terms `ρ(o)`, `ρ_ends`, `ρ_A` and `η_M` (m4). Waits for 8a.1
  and item 6 (the bracket, `s_max` and `ρ`).
- **8a.4 Turned faces by class** (part 3). `inversa.rs` (`classify`, beside `against_field`) and
  `inversa/tests.rs`; not the mesher. *Tests:* a slab thinner than a cell, meshed, **with its count
  of turned faces pinned and above 0** (review 1, finding 12: with none the test holds nothing),
  every one of them whose five readings are certified thin, the share that is thin pinned exactly,
  and each face not thin counted with its reason (a reading passed over: 0 or not a number, or
  within the slack) (restated by the lead's decision of 2026-12-11: under V8's four readings the
  claim "each of them thin" was refuted by the builder, 2 of 368). **Settled after `rev-inversa/1`
  (2026-12-11):** on the test's slab (detail 32, 0.72 cells thick) the five readings call 365 of
  368 thin; the other three (triangles 4, 5531 and 5536) are **rim faces** of the slab, not a
  separate sliver cause — their slope line lies in the slab's plane and leaves through the rim
  (readings at `−h` and `−h/2` equal at `−0.004325` and `−0.004326` m, then rising at unit rate,
  five certified readings `− − − + +`, one change), their own normals stand 91.6°, 128.6° and
  94.1° from that line (5531 and 5536 read thin along their own normals; 4 does not), and their
  sliver altitude is only the rim squeezed; the rule stands and the test pins the 365 and names
  the three rim faces; `pelvis_legs`' pinned sliver
  thin with the sliver rule also met (the class is the first that holds, part 3); a quad folded by
  hand, its least altitude
  about `h/4`, whose other split faces out, other split; a quad whose other split gives `(a, b, d)`
  right and `(a, d, c)` turned, not other split; a face whose longest edge is open, and one whose
  longest edge three faces hold, not other split (part 3); a face turned by hand on a ball (two
  corners swapped, so its longest edge is wound the same way by both faces) unclassed; the 52
  meshes' 418 and 16 unmoved, their classes reported; a level classed with the cell of the level
  it was simplified from says so. *Seeds:* the thin rule satisfied by one
  crossing (`+ −`: the hand-turned face on the ball is then called thin); the sliver's `h/16` taken as
  `h/1.6` (the folded quad, at `h/4`, is then called a sliver); the other split's check reading one
  triangle of the two, `(a, b, d)` (the quad with one face turned is then called other split); V8
  without its reading at the point (the slab's faces are then not thin); the record of a simplified
  level dropped (the answer then says the cell is the level's own); slack doubled (caught by a V8
  case whose slack sits between a reading's depth and half of it); the first tied longest edge
  taken instead of the last (caught by an isosceles turned face with two exact tied longest edges
  whose class depends on which edge is taken); corners joined by index rather than position
  (caught by the folded quad with duplicated vertex indices on its second face). Waits
  for item 5; shares V8's rule with item 11 (whichever lands first owns it).
- **8a.5 `vitia`: the report** (part 4; section 8's item 10, its aggregates). New
  `crates/specula-model/src/nervus/vitia.rs`, **public** (its report and its entry point), so that
  8a.6's integration test reaches it. Places in an ordered map (part 4). *Tests:* `[L, U]` on a
  moved-vertex ball against its closed form; places joined within `h` and counted once; **a thin
  turned face inside a thin fault place: one site**; unsettled places formed from samples that
  straddle `T`, and none from clean or fault samples; **the extents**: a vertex's shares add up to
  the mesh's area, and on a ball meshed at a known offset the fault, unsettled and clean extents each
  way against their closed forms; R0's verdict "cannot decide at this `T`", for R1's ratio and R2's
  adoption only, on a case whose unsettled extent exceeds its faults' on that way; on a level with no
  fault site, "no distance fault proved at `T`" with the unsettled share printed each way; by part
  on the two balls; every ceiling (pages of 256, the bytes, the readings) cuts with `cut` said; the same report twice to the bit. *Seeds:* `U` taken without `D′`
  (the lost ball passes the `[L, U]` test); a sample's lower reading taken as its upper (a clean place
  called a fault: the extents test); places joined across `2h` (the counted-once test); a site's
  thin turned face counted again as a turned face (the one-site test: two); an unsettled sample
  joined into a site (the unsettled-places test); a page past 256 (the ceilings test). Waits for
  8a.2, 8a.3, 8a.4 and items 6, 7 (V6's `τ` and angle, which each site reports: review 1, finding 5)
  and 8.
- **8a.6 Measured and written** (section 8's item 14, widened). The seven bodies at every level (part
  5) through build item 12's ties, at `T₀` = 2 mm under the slack and `g_sample = g_min`; an ignored
  **integration test in `crates/specula-model/tests/`** (`CARGO_TARGET_TMPDIR` is set only for
  integration tests and benches: review 1, finding 12) that writes each report there and holds only
  what the design guarantees (`L ≤ U`, the reports deterministic); the measuring agent copies the
  reports into its own scratch folder with the run (the target folder is not kept) and the numbers
  written into this page come from that copy, beside the probe's; R0 to R5 applied in words, the
  decision named, or, for R1's ratio or R2's adoption, R0's "cannot decide at this `T`" and that
  decision left to the lead. Waits for 8a.5 and item 12 (which keeps how each level was made).
  **The mesh side's expected outcome at `T₀` = 2 mm, predicted, not run** (round 2's finding N2,
  the review's prediction from section 1's probe of the median man): faults need `d_lo` above 2 mm
  and `d_lo` is at most 2.30 mm there, so a handful of mesh-side faults at most; at least 1% of the
  vertices have `d_hi` at or above 4.0 mm (doubling only), so about 120 or more are unsettled. The
  mesh side would then read "cannot decide at this `T`" for R1's ratio and R2's adoption. Item 6's
  bisection may shrink `d_hi` and so the unsettled count. Under R0 as now written this outcome blocks
  nothing that a proved site decides (R2's trigger, R3).

#### 7. Proved, sampled, estimated

| What | Its standing |
|---|---|
| A vertex's `[d_lo, d_hi]`; a face's F2 and `F2_lo`; `D`, `L_M` | proved given the reading and B |
| `D′`, the converse bound (Lemma C) | proved given the reading and B; **a certificate, not a measurement**: at most `T` where every kept cube is clean, whatever the truth below it; above the truth by up to `s_max √3 g` at a cube that holds `Z`, more at a kept cube that holds none |
| `dist(y, M)`'s interval and `η_M` (Lemmas E and B) | proved, of `f64` arithmetic, first order in `u` with each constant doubled |
| A sample's lower reading | proved for that point of `Z` only: between samples, only `D′` |
| `[L, U]`, the Hausdorff distance | proved given the reading and B; `U` measures the instrument (the largest triangle), and no rule reads it |
| `B₀` holds `Z` | proved given B (review 1 checked the pad); 8a.3's test (x) is a regression check |
| A node's distance and error along its ray | exact but for rounding, within the node's band |
| Inside or not by winding | exact for a closed mesh away from it; "not judged" outside 1/4 of an integer or within `η_M` of a face; any integer but 0 and 1 "wrapped `k` times" |
| A turned face's class | thin: proved of the field (two crossings within the `2h` span read), its attribution not (nor that two sheets lie nearer than a cell); sliver and other split: exact of the mesh and of `inversa`'s rule; on a prop, thin is an estimate |
| Sites, places and extents | exact functions of the samples; the extent's `g²` is a measure chosen, not the area of `Z` in a cube |
| The topology, the faces' orientation, area and volume | **not proved** |
| Every cost in this part | an estimate (the reviewer's model; 8a.3 (ix) measures one person) |

**Decided by the lead (2026-12-10):** `T₀` = 2 mm under the slack, 1 mm on `[E]`; `g_min = T/4`;
`g_sample = g_min` for every run a rule reads; the reports from an ignored integration test, a copy
kept with the run's scratch; a level keeps how it was made (build item 12); R0's gate applies only
to R1's ratio and R2's adoption, R2's trigger and R3 fire on any proved site, and a level with no
fault site reads "no distance fault proved at `T`" with the unsettled share of the whole printed
each way, a figure and never a gate (after round 2's finding N1).
**Open, for the lead:** the 64 KiB page; `κ₀ = 2²⁰` and the winding's 1/4 (the engine's choices).

### 9. What stays unproved, and what this does not do

- **Unproved:** caro's slack until 7.15 lands (every "proved given the reading" rests on it today);
  B and 7.3 to 7.13 as 7.15 says; any upper bound of distance from `|H|` alone for a join of parts;
  the angle between the mesh and the true surface (V7, F1's agreement), until G2; a second-order bound
  on a face; **that every point of the surface lies near the mesh** (section 4), and so any
  Hausdorff bound, `δ_P`, and the body's volume and area from a mesh (the distance one way is
  bounded by section 8a's cover, written 2026-12-10, its Lemma C found sound by review 1, its round
  2 reviewed (part 1 (c)'s lemmas and 8a.3's tests (iv) to (vii) held on the reviewer's model; "8a.2,
  8a.3 and 8a.4 may be briefed; 8a.5 and 8a.6 after these fixes"), the fixes made by a finisher and
  read by the lead from the diff; the topology, `δ_P` as
  `sectio` uses it, volume and area stay unproved); the absence of a thin place
  where V8 finds none; every cost above but the probe's 0.136 s; the shares where the join width is
  0 or `k − Λ d_hi ≤ 0` (a step, or not bounded: T6).
- **Certainly joined: derive it as text first (not in this build list; decided 2026-12-06).** Some
  part outside the bone's own has a positive share at every point within `δ`: not derived anywhere
  (cujus's `Joined` is "not certainly own nor another's"), so not claimed. The review's sketch for
  the derivation: one level, the least is not own, or `d_j < λ_lo − margin` with `λ ≥ k/n_within`;
  groups separately (T7).
- **It does not mend a mesh,** move a vertex, choose a resolution or judge a fault; it reports. It
  is never charged to a build and never changes a grid or a mesh (T12).
- **It does not derive skin weights** (FABRICA's; both read caro's one interface, T13), nor make a
  face.
- **Not this lane, put to the owner as changes to built models (decided 2026-12-06):** a person
  shaded by its field, and the smooth-angle split skipped (section 6 (3); section 8).
- **A face in three styles, not yet.** Because a node is a named place with numbers (a bone, an origin, a
  direction, a section: T9), a realistic face, an anime face and a pixel face can be the same nodes with other
  numbers: an eye's rim, a jawline and a nose's line as `feature` chains of places, whose distances,
  sections and sizes are the style (an anime eye a larger ring set higher, a smaller nose's section,
  the same jaw's nodes on a softer curve), drawn in 3D through the body's field, or flat through the
  nodes view's orthographic projection at a sprite's pixel size. **What is missing today:** the head
  bone runs from the tragion's height (the frame's head joint, "the nearest landmark the survey
  measured to where the skull sits on the spine. An assumption") to the vertex, with one station
  (`crown`) and one place (`face`, at its head, across the bone); there is no skull, no face, and no
  landmark of the face is placed (no sellion, menton, pronasale, eyes or mouth). The corpus has the
  head's and face's dimensions to place them by: `head_length`, `head_breadth`,
  `head_circumference`, `bizygomatic_breadth`, `interpupillary_breadth`, `menton_sellion_length`,
  `tragion_top_of_head`, `tragion_height`, `bitragion_chin_arc`, `bitragion_submandibular_arc`,
  `ear_length`, `ear_breadth`, `ear_protrusion`, `neck_circumference`, `neck_circumference_base`,
  `vertex_to_cervicale` and `eye_height_sitting`. Missing besides: a face generator that writes
  those places and `feature` chains from them, the styles as tables of numbers at the same nodes, and
  a flat view of a body (the shape library draws its solids flat; a body has none).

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
