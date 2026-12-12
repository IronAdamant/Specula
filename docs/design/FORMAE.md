# Design: the shape library (`specula-formae`)

The shape library is a table of named shapes that an agent starts from by name and changes by
numbers: plane figures (a heart, a gear, a Reuleaux triangle), curves (a spiral, a catenary) and
solids (the Platonic, Archimedean and Catalan solids, spheres three ways, tori, solids of
revolution, sweeps). The owner asked for it on 2026-11-19: "all known shapes ... in 2D, 2.5D and
3D", "scalable", and "a base template" to reuse rather than make again. It sits beside the
measured human figure: `formae_list` shows both.

This document says what the library is, its conventions, how detail and error work, its limits,
what is not in it and why, how the engine and the modeller take it, and the table of every form.
The crate's own top comment (`crates/specula-formae/src/lib.rs`) is the reference for the code.

## What it is

- **A table.** Every form is one entry: a name (snake_case, unique over every name and alias), a
  kind (`plane`, `curve` or `solid`), a family, one line of what it is, its parameters (each with
  a unit, a default and a range), whether it is curved, its kin in the other dimensions (a
  circle's are the disc, the cylinder, the cone and the sphere), and the functions that build it.
  An alias is another word for a form, perhaps with numbers set (`hexagon` is `regular_polygon`
  with six sides; `cube` is `box` with one size). Words people use resolve: `ball`, `donut`,
  `pill`, `coin`, `pie`. Where a word is both a plane figure and a solid (`egg`, `disc`), the
  kind is asked.
- **Counted before it is built.** `count(detail)` is exact: the points and faces a build will
  have. A build over the ceiling (262,144 points) is refused with both numbers before any work.
- **Measured twice.** A form's measures (area or volume, perimeter or surface area, centroid,
  bounds) come in closed form where one is known, and as built from the shape itself. The tests
  hold one against the other.
- **Built well or refused.** A build is well made at every detail it accepts (outlines simple
  and wound right; solids watertight, wound outward, of the right genus, not crossing
  themselves), or it is refused as data: a code, the numbers, and a detail that holds where
  one does.
- **Deterministic.** The same arguments give the same bytes on every machine.

## Conventions

- Metres. Plane figures in x right, y up; solids right-handed, +Y up, standing on y = 0 with
  their middle on the Y axis, as the modeller's own solids do.
- A plane figure is rings of points: the first the outer boundary, counter-clockwise; further
  rings holes, clockwise. A curve is points in order, open or closed.
- A solid is a closed mesh of planar faces wound counter-clockwise from outside, each face in a
  named surface that is flat or smooth, with exact normals where a smooth surface is analytic.
- Each form says where its origin is (a circle's centre, a triangle's centroid, an arch's base).
- Angles in degrees.

## Detail and error

`detail` is the number of segments in a full turn (8 to 4,096; default 64). An arc of a quarter
turn has a quarter of them, at least two. The error at a detail is how far the build stands from
the true shape: for an arc, its sag `r (1 − cos(π/n))`, exact; for most solids of revolution a
bound; for parametric pieces (a spiral, a superellipse's own curve) an estimate, and said to be
one. `detail_for(radius, error)` answers the detail that keeps every facet within an error, so
an agent can ask for "no facet over a millimetre".

## Two and a half dimensions

In the three senses the word has in games, all built:

- **Raised**: any closed plane figure made a solid (`slab`, `bevelled`, `pillow`, `stepped`,
  `relief`), holes and all.
- **Drawn**: a solid drawn flat in a named view (top, front, side, isometric, the 2:1 game
  isometric, dimetric, cavalier, cabinet) with its hidden faces removed, each face with its
  depth and a shade from 0 to 1.
- **Layered**: a solid cut by a plane, or into evenly spaced layers (what sprite stacking draws).

### A raise past its first event

A bevel, a pillow and terraces are a profile of insets: at each the figure's outline is moved in
by a depth and the bands between are faces. **The plain raise** moves every sampled corner along
its miter, which keeps every edge parallel to its figure's and every band a planar trapezoid, and
it stops where that stops being true: the first inset at which an edge closes (its length reaches
0) or the inset outline stops being simple. A heart's point and notch, a crescent's horns, a
gear's teeth and a dart's notch meet that at a fraction of a millimetre, so until 2026-11-24 they
took no soft edge at all (`inset_too_deep`). **The plain raise is kept as it was**: wherever its
own test of its deepest inset holds, it builds the raise, bit for bit as before (held by a test
over every figure of the table). **Except at an inward corner** (2026-11-28): a figure with a
corner that turns inward by more than a step of the detail (a star's inner corners, a gear's roots,
a cross's, an arrow's) is raised past its events even where the plain raise's inset holds, since
the plain raise mitres such a corner and its round runs a crease in from it along the miter,
standing up to 22% of the inset farther from the outline than the profile asks (a star's inner
corner; 18% at a gear's root), where the true inset is an arc about the corner, which the plan's
round join is (within 0.1% after it). Where that plan cannot be made, the plain raise builds it
as before. A figure with no such corner (any convex figure, a teardrop, an ellipse, a curve
sampled at the detail's own step) is as before, bit for bit.

Where it does not hold, **the raise goes past its events** (`crate::ultra`, built 2026-11-24):

- **The inset is a straight skeleton's wavefront with round joins at inward corners.** Each edge
  moves in at unit speed parallel to itself; a convex corner rides its miter, as before; an inward
  corner that turns by more than a step of the detail (`2π / detail`) is first cut into corners
  that each turn by at most a step, joined by edges of no length that grow with the inset: the
  polygon round an arc of radius `s` about the corner, which is what the true inset (the points at
  least `s` from the outline) has there. Mitred, a heart's notch (it turns back by nearly 180°)
  would race into the figure at `1 / sin(α / 2)` and cut the heart in two at once.
- **Its events**, in order of inset: an edge closes (it goes, and its neighbours meet at a new
  corner); an inward corner meets an edge across the figure (the edge is split: the ring is cut in
  two where the figure pinches, as a dart's wings part, or two rings join where a hole's wavefront
  meets the outline's); a ring ends (down to two corners, a ridge, or one, a point: a crescent's
  horn, a star's point, a heart's lobe). Two pieces of one line that meet again are one piece.
  Events within a hundred-thousandth of the solid's size of a level of the profile happen at it,
  corners within five millionths of it at an event are one, and at a level a piece shorter than
  that closes there, so a symmetric figure's simultaneous events (a star's ten edges closing at
  its middle) make one node. An event made at a level stands where its corners have run on to by
  the level, apart by their speeds times the snap: so, in a second series of tries made only where
  the first five all fail, at an event a neighbour whose piece is shrinking and whose own edge
  event falls by the last inset made at that level closes at the same node (an edge closing at
  the inset it closes at), within the distance two corners part in a level's tolerance (their
  speed taken as at most eight times the wavefront's). In the first series it would have
  changed 67 builds of the review's dump into refusals (superformulas, spirals, a keyhole whose
  stem's sides close as its end does), so every raise built before is built as before. Without it a heart's notch, whose two round joins' last lines close at once
  with the line between them, was made as two or three nodes microns apart at the level it fell
  near, and a face beside them could not be cut (below, "The heart's refusals").
- **The mesh** is the skeleton lifted by the profile: a point at inset `s` stands at the
  profile's height for `s`. Each edge's face of the skeleton between two of the profile's insets
  is a polygon (its edge at the lower inset, its corners' paths with the events on them, its
  edge at the upper), cut into triangles; walls are quads over each ring where the profile rises
  at one inset; the caps are the rings at the first and the last inset (one face a region, or cut
  by the cap's cutter where a region has holes). Where a part of the figure ends before the last
  inset its top is its ridges (a heart's point, a crescent's horns), not a flat. A part narrower than
  twice the inset (a gear's tooth, a crescent's horn) is rounded on both sides up to that ridge,
  which stands at the profile's height for half the part's width: the pictured 30 cm gear's teeth
  (11 mm half-width at their tips) end in ridges once the inset passes 3.7% of its size, so
  pillowed at 10% each tooth is a roof whose sides have gone 51° of the profile's quarter (its angle) when they meet.
  That is the form a ball of the inset's radius leaves, not a fault.
- **Near points: welds at a join, one merge, no ladder** (the lead's decision of 2026-11-27).
  At each level, a round join's own corners nearer than a ten-thousandth of the plan's size (or
  than the distance below, if greater) are welded: each run of a join's corners, each that near
  the next, is cut evenly along its length into as many groups as keep them that far apart (one
  for a join shorter than that), and each group is its middle corner's point (the corner
  straight in from the outline's corner). A corner born at the level itself stands at its birth node, which the
  corners that end there reach too, so a group that has one keeps it. One rule with and without a caller's floor, but for
  the distance; the farthest a corner moved is in the chord error. Then **one merge, at one
  distance**: points nearer than the merge distance (five millionths of the plan's diagonal, or
  half the figure's own least gap where its samples stand nearer: a heart's curve bunches its
  samples at its point and notch), or than a caller's floor where there is one, and joined by an
  edge or facing each other across one, are made one; a group never grows wider than twice that
  distance along any axis, and what a point moved is in the chord error. The faces that lose
  their area go, and the whole is checked again after this, the last step that moves a point:
  each band triangle and cap face still turns its way in plan, the mesh is well made, it stands
  from the ground to its top, and **no two of its points are nearer than that distance**, or the
  build is refused (`under_floor` with a floor, `inset_not_sound` without, each with the gap).
  The merge is kept because the ordinary cases need it (measured 2026-11-27 on the table below):
  without it, 30 of its 773 cases failed with no floor and 89 of 773 with one, at a heart's
  point, a horn tip and a gear's root, where an event a fraction of a micron from a level
  leaves its node microns from the level's own points; without the merge of two points facing
  each other across one edge (the far corners of a thin quad cut along its diagonal, which no
  edge joins), 4 and 11. It merges only along edges or across one, never two points that merely
  stand near, and it is checked as the geometry literature asks of a weld (the library's
  research, round 8, R8-A4): every band triangle and cap face of the result keeps its turn in
  plan by a margin over rounding (so a sign that rounding could decide is a refusal, not a
  guess), and the mesh as a whole is well made, closed and of its genus, which a contraction
  that broke the link condition would not leave; such a merge is not undone and tried another
  way: the build is refused (promise 4 below). Until 2026-11-27 a merge that failed was tried again at
  twice and four times its distance (the ladder), and a group was held to one distance wide:
  under a floor the heart's point then kept three nodes of its last events 20 and 25 µm apart.
- **Under a caller's floor** the floor is that distance; nothing in the events changes. The
  figure's own features finer than the floor go first (a sample whose neighbours stand within
  two floors of each other, the tip of a cusp: a 30 cm heart's point is cut back by under half a
  millimetre; samples within a floor of each other), and so do **the profile's own**: a round
  step (a pillow's, a round bevel's quarter) is cut into no more segments than keep each chord
  two floors long (a pillow's round half a millimetre deep at detail 256 has chords of 12 µm:
  every ring of the profile a floor's half from the next, in the plain raise as past its
  events). Both are in the chord error. With no floor, the profile is as it always was.
- **What is promised, with and without a floor** (the lead's decision of 2026-11-27, in this
  order):
  1. **The ordinary cases build.** A heart, a crescent, a lune, a star of five points, a dart, a
     teardrop and a gear of 12 teeth, at 5 cm, 30 cm and 5 m, at details 16, 64 and 256, as a
     pillow, a bevel and a round bevel, at insets of 1, 3, 5 and 10% of the figure's size, and
     the modeller's own examples (a 30 cm heart pillowed with a rise and a side of 2 cm at insets
     of 1.5 mm to 3 cm, at details 64 and 128; the crescent pillowed at 256): every one builds a
     sound mesh under the modeller's floor (25 µm) and without one, 1,546 cases in all, none
     named as refused (`tests_ultra::the_ordinary_cases_build_with_and_without_a_floor` and
     `..._at_256`, whose list of refused cases is empty). Swept finely (each figure at 30 cm, the
     three profiles, insets from 0.5% to 12% in 116 steps, details 64 and 256, with and without
     the floor: 9,744 builds), every one builds and none comes and goes with the inset (measured
     2026-11-28 on lane 5's mends; the floor test's sweep, 1,500 builds at details 64 to 256,
     refuses none under the floor, and with no floor one past the ordinary: the heart round
     bevelled both ways 15 mm deep at 256, `inset_not_sound`, as before them).
     **The heart's refusals** (found by lane 5, 2026-11-28; until then the 30 cm heart at detail
     256 came and went with the inset: refused at 7.4% of its width pillowed and round bevelled, at
     8.6% pillowed, and under the floor pillowed at 2.0% and 2.6%; and at 128, in the floor test's
     sweep, pillowed or round bevelled both ways 4 mm deep under the floor). Each was one event
     falling within a level's tolerance at that inset alone, not two events ordered by rounding:
     the notch's two round joins' last lines close at once with the line between them, and made
     at the level the event was two or three nodes 0.6 to 4.4 µm apart (its corners parted by 2 to
     9 µm by the snap), joined by corners born and gone at the level; a face beside them could not
     be cut into triangles that turn its way (`Ear`), or its edges did not close into a loop
     (`Chain`), or two of its points stood under the floor with no edge between (`under_floor`).
     At 8.6% a second cause stood behind it: a corner born at a level was welded to its round
     join's mate while the corners ending at its node reached the node, and the join line's face
     did not close. Both mended (the events and the welds above); each case builds, checked whole
     (`tests_ultra::the_hearts_refusals_between_insets_that_build_are_mended`), and the floor
     test's sweep names none.
  2. **Nothing that builds is unsound**: closed, well made, standing from the ground to its top,
     no two points nearer than the merge distance or the floor, the profile within the chord
     error; checked after the last step that moves a point, on every build.
  3. **Work is bounded by counted operations** (below).
  4. **Past the ordinary** (figures of a centimetre and under at high detail, insets near the
     middle, hundreds of teeth) a refusal is cheap, true and useful: `figure_under_floor` is said
     from the figure's samples alone, before any plan, with the coarser detail whose samples keep
     the floor and the size at which this detail does
     (`tests_ultra::a_figure_under_the_floor_names_a_detail_and_a_size_that_keep_it`); the
     others name their cause and, where a search is allowed, an inset that holds.
  Where raises are still refused, measured over every plane figure of the table, its variants
  and 24 profiles at details 8, 30, 64 and 256 (110,812 builds, the second review's dump):
  45,901 build exactly as at `939185c7`, bit for bit, and none built there is refused. Measured
  on lane 5's second commit (`50d0cc56`, 2026-11-28): 15,012 more build past their events;
  34,113 are refused `inset_past_middle`, 13,891 `inset_meets_parallel_sides` (below), 1,156
  `too_much_work`, 196 `edge_under_floor`, 132 an error of their count, and **411
  `inset_not_sound`** (from 16,336): bands along curves whose sides are not sampled in pairs
  (188 sawtooth, 76 sine, 52 parabola, 32 logarithmic spiral, 2 catenary and 1 zigzag band),
  arrows and double arrows with a shaft as wide as the head or a head of a tenth of a
  millimetre (34), polygon rings of 256 sides at detail 8 (10), and 17 others (ogee arches,
  superformulas, sectors, ovoids, two hypocycloids and an annular sector): not each explained.
  67 keys that built before lane 5 were refused on that commit; the third commit moved its
  merge to a second series of tries, and all 67 build again (checked one by one; the whole dump
  on the final commit is owed: lane 5's HANDOFF).
- **Why it is sound**, checked on every build, not assumed: the rings at every level are a
  well-made outline (each region simple, wound right, its holes inside, the regions clear of each
  other: `Outline::validate`); every band face is a triangle that turns counter-clockwise in plan
  past rounding; and the mesh is closed, of its genus, with a positive volume (`Mesh::validate`).
  Then the triangles of a band tile the region between its two wavefronts once (the cap's
  argument), the top is a graph over the figure, and it does not cross itself, as the plain
  raise's does not. That argument is also checked, from outside it, on every build (2026-11-28,
  `Mesh::turned_in`, `plica.rs`): no face points into the solid, by the exact count of the
  winding number (signed crossings of an upward ray) just in front of each face (the number just
  behind is that and one: the face alone lies between). Its cost is charged before its work, as
  every part of a raise is: 6.65% of the steps of the 262 builds of the table at 30 cm (details
  16 and 64) that go past their events, and 6.1% and 4.8% of the two dearest keys of the
  review's dump (a twelve-lobed superformula round-bevelled both ways, a spiral band pillowed,
  at 256), which at first it pushed over their budget (it cost 20% and 15% of them: every
  triangle was clipped to its columns three times, two points counted a face, and every face's
  inner points were made and charged at once). `Mesh::validate` cannot see such a fold (every edge is still met once each way, the volume
  still positive), and the turns checked in plan say nothing of a wall, whose face is upright.
  A fold found is a refusal, `inset_not_sound` with `face_turned_in`. An independent picture
  check saw two models red in places (a 30 cm gear pillowed at 10%, a 30 cm heart at 3%): neither
  had a face turned in; the camera's near plane (0.05 m) cut them open, the eye 0.07 and 0.06 m
  from its target. No model of promise 1's table, nor of the eight figures the reviewer's checker
  sweeps, had one. Where two events fall so near that rounding decides their order, the
  tolerances above decide what the skeleton does, so a plan that fails a check is made again
  at four and sixteen times them, then at a tenth and a hundredth, and the first that passes
  every check is the build: the same one every time, at most five plans; where all five fail, the
  same five again with an event at a level closing its neighbours' due pieces at its node
  (above), at most ten in all.
- **Counted before it is built.** A raise whose plain count (a ring of the figure's samples at
  each of the profile's points) is over the ceiling is refused by it before any work. Otherwise
  the count is its plan's: the skeleton, its points and its faces' loops are worked out once at a
  detail and held to the ceiling (and to the bound below) before any face is cut; the route is
  kept, with its mesh, for the last two details asked, so `count` and `build` agree exactly and
  make one plan. **`Solid::count_most`** answers with no plan at any detail: the count where the
  raise is the plain one, and else a bound its plan is held to (`levels · (4c + 8h + 16)` points
  at the levels and six times `n + 8c + 16h + 32` for the nodes, for `n` samples, `c` corners
  with their round joins' and `h` holes: a straight skeleton has at most `c − 2 + 2h` events).
  It is loose: measured on 2026-11-27 over 565 builds past their events (the five figures at
  30 cm, pillowed and round bevelled both ways, details 64 to 256), 4.5 to 9.7 times the points
  built, 6.0 in the middle (a gear of 60 teeth round bevelled both ways at 256 is bounded at 4.2
  million points, 135 times its plain count, and its plan is refused for its work).
  The modeller weighs other details with it (its faceting record), where it planned each detail
  before: a crescent's pillow at detail 256 took 58 s and kept 4.7 million points.
- **Its work is bounded, said before it is spent, and can be stopped.** A **step** is one basic
  operation of a plan (a line looked at for a corner's meeting, a corner of a level's rings, a
  comparison of a sort, a point of a face looked at while it is cut, a pair of points looked at
  for a merge). Every loop of a plan that can run more than a fixed number of times is charged
  before it runs, at least the steps it will take (a cap's cutter, which cannot be stopped part
  way, its square), so a plan stops before the work that would pass its budget; the tests count
  the operations themselves and hold them to the steps charged, with none after a refusal
  (`tests_ultra::charged_steps_bound_the_operations`, and `..._wide` to detail 1024). The budget
  is the caller's (`Solid::with_work`, with a cancel asked at the first charge and every 65,536
  steps after, so a cancel given before a plan is always answered `cancelled`), or
  `raise::PAST_WORK` (a thousand million) without one. Measured on 2026-11-27 (release, one
  thread, other builds beside it, fifteen plans twice): 6.6 to 17.4 ns a step, so the default is
  7 to 17 s; a gear of 12 teeth round bevelled both ways at detail 256 took 209 million steps
  (3.1 s), a flower of 24 petals round bevelled there 277 million (4.7 s), a 30 cm heart pillowed
  1.5 mm under the floor at detail 128 21 million (0.14 to 0.19 s). The modeller charges 20 work
  units a step (`PAST_STEP`, from these). The solids a refusal builds to name an inset spend
  from the same budget. Past it, or cancelled, the build is refused
  (`too_much_work` with the budget and what was spent; `cancelled`); `Solid::work_spent` says
  what was spent, and the modeller charges it to the model's build.
- **What it still refuses**, each with its cause as a code and its numbers:
  - **`inset_past_middle`**: every part of the figure ends before the inset asked for (a
    pillow's flat top, or terraces, deeper than the figure is thick; or, cut both ways, a bottom
    bevel that leaves no floor), so the solid would not stand from the ground to the top asked.
    It names `middle`, the inset at which the last part ended at this detail, and an inset that
    holds (fractions of the middle tried in turn, the first that is built named: at most three
    plans; not the deepest). **Up to the middle the raise is built**, however small its top: a
    star chamfered deep is a faceted pyramid and a dart a ridged roof, as a hip roof is on a
    building's plan (the straight skeleton's roof): intended forms, not accidents.
  - **`figure_under_floor`**: under a caller's floor, the figure's own samples still nearer than
    it once its finer features went. No raise of it keeps the floor at that detail, at any inset
    alike; it names the gap, the size from which the figure keeps it at that detail, and a
    coarser detail whose samples keep it.
  - **`under_floor`**: two points of the build nearer than the floor with no short edge between.
  - **`inset_meets_parallel_sides`** (lane 5, 2026-11-28): two sides of the figure, parallel and
    facing each other with nothing between, meet along their length at the inset named `meets`,
    under the one asked: the bar of an H, T, U, L or Z section, an arrow's shaft, a frame's or a
    polygon's ring's sides, a band along a line or a curve. The part between them vanishes there
    and the rest goes on: the straight skeleton's simultaneous edge event (the library's
    research, round 8, R8-A1 and A2), which this stage does not carry a raise past (not done,
    below). Said only where no plan passed: two sides whose directions are opposite to within a
    quarter of the detail's step, each in front of the other, the gap the same at both ends to
    2%, overlapping along half the shorter, nothing across the gap; they meet at half of it. It
    names `meets` and, where a search is allowed, an inset under it that was built (0.98, 0.9 and
    0.75 of `meets` tried in turn): ask for that, or widen that part of the figure. Where the
    whole figure is gone by `meets` (nothing of it found farther from its outline, along each
    side's normal and each corner's bisector), it is `inset_past_middle` with `meets` its middle
    (an annulus, a band with its ends).
  - **`inset_not_sound`**: no plan passed every check at any tolerance tried, and no parallel
    sides explain it. Another detail or inset may hold; one tried is named.
  - **`too_much_work`** and **`cancelled`**, above. Degenerate high-frequency outlines with more
    than 128 sharp inward corners (`MAX_INWARD_CORNERS`) or more than 16,384 initial wavefront
    vertices (`MAX_FIRST_VERTS`) — such as 256-tooth sawtooth/zigzag bands or 200-tooth gears —
    are refused early as `too_much_work` (`past_its_own_bounds`) before O(V²) candidate pairing.
  - The plain raise's own refusal (`inset_too_deep`, the deepest inset that holds by a halving of
    plain builds) stands only where no plan past events was made.
- **What it gives up.** Past its events an inset polygon's area is no longer `A − P s + K s²`, so
  such a raise has no closed volume or surface (`Solid::closed` gives its bounds alone, and
  `Solid::past_its_events` says which). Whether a polygon's raise passes an event is the same at
  every detail, so `closed` tells it from the plain raise's own test with no plan, and never says
  a negative measure. Its error adds the round joins' polygon, `s (sec(θ / 2) − 1)` for the
  deepest inset `s` and the joins' step `θ`, and what the merge and the floor moved.
- **A pillow sits on a surface.** Its base is the figure, flat, and its side rises straight for
  its thickness before the round begins, so its bottom rim is a real edge, square: the form
  checks' razor figure for a pillow is that rim, and it is right.

## How the engine and the modeller take it

- **In a recipe** (`crates/specula-model`, PROCEDURAL_MODELLING.md, "Shapes by name"): an
  outline by name, `{"form": "heart", "args": {...}, "detail": 64}`, wherever an outline goes;
  a solid by name, `{"op": "form", "form": "icosahedron", "args": {...}}`; a plane figure
  raised, `{"op": "form", "form": "annulus", "raise": {"as": "slab", "thickness": 0.1}}`.
- **In the 2D world**: a `shape2d` item by a form's name, beside `rect`, `circle`, `polygon` and
  the rest. A plane figure or a curve:
  `{"form": "heart", "args": {"width": 1}, "detail": 64, "at": [x, y], "scale": 1, "rotate": 0,
  "fill": "#c03040"}` (a figure's holes are holes; a curve is stroked, never filled). A solid,
  drawn in a view or cut into layers, as polygons filled with the item's colour darkened by each
  face's shade (`0.25 + 0.75 × shade`):
  `{"solid": "icosahedron", "view": "isometric", "fill": "#8c96a3"}`, or
  `{"solid": "torus", "layers": {"count": 8, "axis": "y", "step": [0, 0.05]}, "fill": "#8c96a3"}`
  (each layer drawn `step` further than the one under it, lighter as it rises). **It is an item
  kind, and `formae_get` also hands back the item to paste**: the 2D world's shapes are saved
  and hashed by their description, so an item by name saves as its name and numbers (a few
  dozen bytes) and is built again the same on every machine, where a pasted list of polygons
  would save every point. What it makes is counted against the shape's own point budget (16,384
  input points) before it is built, and against the world's vertex budget as every shape is. A
  solid in the 2D world has at most 4,096 points and 4,096 faces (hidden faces are found pair by
  pair where the solid is not convex), and at most 64 layers.
- **Two read-only tools**, in a family of their own (`formae`):
  - `formae_list`: the catalogue. **With nothing asked, every family by kind, a line a family
    with its first names, and how to ask for more, in under 3 KB** (about 600 tokens: stage 3b, a
    cheap first read for a cold agent; it was 39 KB). Until stage 4 every name fitted; since, a
    family longer than the rest keeps its first names (as many as fit for every family alike: six
    or seven) and says how many more it has (`"circle (10): circle semicircle ... +3 more"`).
    **Within a family the names are ordered by hand, the ones an agent building a game reaches
    for first** (`COMMONEST` in `formae_tools.rs`: `stadium` and `rounded_rectangle` before
    `lune`, `capsule` and `rounded_cylinder` before `bicone`, `truncated_icosahedron` first of
    its family), then the rest in the table's order; so the names cut from the first answer are
    the rarer ones, one `word` or `family` call away. A test holds that every hand-ordered name
    among its family's first six is in the first answer. With a kind, a family or a word, or `rows: true`: rows
    that paste (the recipe shape, a plane figure's outline in an extrusion and its `shape2d`
    item), each parameter with its default, at most 200 rows and 8 KB a page. `figures: true`
    adds the measured human figure: the `figure` shape and the `figure` rig, with their fields
    read from the modeller's own field table.
  - `formae_get {name, kind?, args?, detail?, view?, full?}`: one form, short by default (under
    3 KB, nothing built): the snippets to paste first (the recipe shape or outline, the raised
    forms, the `shape2d` item, a solid drawn and layered), then each parameter's default, unit
    and range, and its count. `full: true` adds its measures in closed form and as built, the
    error at that detail, its anchors, its kin and a drawing. An unknown name answers with the
    nearest. When the whole short answer would pass its ceiling (3,072 bytes, which does not
    move), the parameters' lines shorten in a fixed order (first the about text of each number
    not given, then every about text, then all but the names and the values given), the first
    stage that fits is used, and `args_shortened` says what was left out and that `full: true`
    has it. The snippets, `not_used`, the count, the proportion class, the detail and `alias_of`
    are never shortened; with no number given every word fits whole. Because each given value is
    echoed in the snippets and in `args` (four times for a solid), every word and alias with
    every parameter given fits at or under 3,072 bytes whenever each non-integer argument prints
    in at most 11 characters (across every profile, part, detail up to 4,096 and view; tightest
    on `mug` at `profile = 1`, `part = 0`: 3,053 bytes at 11 characters, 3,084 bytes at 12 even
    at default detail and view; 136 characters total across its 12 non-integer arguments, or 8
    characters per argument counted uniformly across all 16). Past that width (for instance,
    every parameter given as a long-printing float), stage 3 still passes 3,072 bytes and the
    call is refused cleanly, pointing to `full: true`.
  - **Where a cold agent meets it** (stage 3b): `model_build`'s description, the modelling
    family's line in the tool catalog, a new project's `notes/how.md` (so the brief at an
    agent's first call), and PROCEDURAL_MODELLING.md's list of shapes each name `formae_list`.
    A recipe that names a library word as a shape (`{"op": "heart"}`) or as an outline's kind
    (`{"heart": ...}`) is answered with how to write it by name, and a near miss
    (`{"op": "icosahedrn"}`) with the library's nearest names.
  - **Where their work runs**: on the calling agent's own protocol thread, never the engine
    thread. They read nothing of the world and the library is pure, so the engine neither waits
    for them nor holds anything for them. Each is bounded before it works: `formae_get` builds at
    most 16,384 points (a larger count is answered without the measures as built, with what to
    ask instead), draws at most 4,096 faces, and its answer has a ceiling of 64 KB.

- **What a project has made already** is catalogued the same way (`project_catalog`: a first
  answer under 3 KB, rows by kind, folder or word, the snippet that reuses each, the nearest
  names of the project and of this library for a wrong one), and the library's counts and its
  call are in the orientation every agent is given unasked: [ORIENTATION.md](ORIENTATION.md).

## Limits

- Lengths from 0.1 mm to 10 km; counts and ratios within each form's own range.
- At most 262,144 points a build; at most 41 extra builds when a raised form's refusal looks for
  an inset that holds (the modeller gives it only what its budget has room for).
- The modeller holds `f32`: a form whose parts fall under what `f32` keeps at its size is refused
  there with its numbers, and a shape made of an outline by name is built closed or refused.

## Not here, and why

- **The four Kepler–Poinsot solids** as self-crossing surfaces, and **non-orientable or
  self-crossing surfaces** (a Klein bottle): every solid here is one closed, outward surface.
  The small stellated dodecahedron and the stella octangula are here as their outer surfaces.
- **A cross of three boxes as one surface**: a union, which the modeller's booleans make.
- **A hollow sphere**: two surfaces (the dome and the bowl, shells with an opening, are here).
- **Letters and symbols; organic shapes** (bones, bodies): part 5's libraries. A leaf (and a
  petal) is here, as two arcs a side.
- **An involute gear**: the gear's teeth have straight flanks.
- **The Johnson solids** (cupolas, rotundas, augmented and diminished solids): rarely what a game
  asks for; a later stage.
- **Fractals whose parts touch**: the Sierpinski triangle (its holes meet the outline at points:
  not simple rings) and tetrahedron (its pieces meet at points: not one closed surface). The
  Menger sponge is one closed surface, but its count and its genus grow twentyfold a level:
  later. The Koch snowflake and the Sierpinski carpet are here, to a bounded depth.
- **Pipe tees and crosses**: two tubes' union, which the modeller's booleans make; the saddle
  where they meet is not a construction this library proves sound.
- **A screw's thread**: sound by construction (each section star-shaped about the axis), but its
  distance has no closed form and its build's field is past the field's ceiling at any useful
  detail: later.
- **What a recipe already says in one line from the table**: a chamfered or bevelled prism of
  any figure, a pillow, a plaque (the raise of a figure: `bevelled`, `pillow`, `slab`); an arch's
  ring and a barrel vault (`annular_sector` raised and turned upright); a ramp (`wedge`). The
  rounded cylinder is here although the raise of a circle bevelled round is the same solid,
  because turned it has exact measures and a field of a few operations, where the raise's is its
  build's.
- **A raise past parallel sides that meet at once** (`inset_meets_parallel_sides`): the part
  between them vanishes at one inset and the wavefront goes on as the parts either side (or as
  one, with a hole closed), the straight skeleton's simultaneous edge events (R8-A1 and A2).
  The plan meets them as many events at one inset along a whole side, which its tolerances do
  not make one node; carrying it past them is a later stage.
- **A cut across a tip thinner than the floor** (the lead's decision of 2026-11-28, a mitre
  limit's idea, R8-A3): not built. After lane 5's mends no case of it is left in the table,
  the fine sweep or the floor test's sweep: the floor test's heart, whose top kept the two sides
  of its point 21.7 µm apart, builds at the second tolerance (its first still keeps them so), so
  a cut would have no case to need it or to test it by.

## Stage 4: further families (2026-11-24)

What an agent building props, buildings, machines, plants and creatures reaches for and the first
table lacked: 12 plane figures and 13 solids, in seven new families and four old ones, each
entered once with its parameters, measures, anchors, count and field by the rules above.

**One unit for one name** (review 1 of stage 4, finding 3). A parameter that is a length is in
metres under a plain name (`radius`, `height`, `wall`); a parameter that is a share of another
has a name that says so (`height_ratio`, `waist_ratio`, `table_ratio`) and the unit `ratio`. A
form whose proportions must be shares to build across its ranges (drawn as free lengths over
eight decades, the bell and the bottle never built once in 300 draws) keeps them as named
ratios, and keeps its wall in metres like every vessel's. The rows `formae_list` gives say each
parameter's unit (`radius=0.5 m, height_ratio=1.5 ratio`). Older stages have three ratios under
length names (`pointed_arch.radius`, `ogee_arch.radius`, `flower.inner`); they are left as they
are, since recipes name them.

- **Plane figures** (lines and arcs only, so everything about them is exact; the mouldings stood so in
  stage 4 and are Gibbs's constructions since 2026-11-28, "The research's round" below): four moulding
  profiles in a profile's frame (back on `x = 0`, bed on `y = 0`, face toward `+x`, so an outline
  by name sweeps along a wall): `cavetto`, `cyma_recta`, `cyma_reversa` (each S is two equal arcs
  of at most a quarter turn, point-symmetric about its middle, so its area is a polygon's; an S
  flatter than fifty to one is refused, as its arcs' centres would be too far off to keep the
  measures' digits) and `bead` (a half disc on its back: `half_round`, `reed`; the `astragal`
  and the `ovolo` are forms of their own, with Gibbs's constructions, below);
  `arch_portal` (the wall round an arched opening); `stair_profile`; `grate` and `truss`
  (figures with holes; their border has a point level with every hole's corner on it, so a
  raise's cap between the border and the holes is cut into rectangles a bar wide, where a side
  with no point on it made a triangle from a hole's corner to the side's far end, `b g / 2L`
  across, under the mesh's floor for a ladder of a grate 65 m tall with bars of 2.5 mm);
  `banner`; `leaf` (on its stalk: a blade rounded at its base, widest where asked, and drawn out
  to a point at its tip by a convex arc and a concave one); `koch_snowflake` (depth 0 to 5) and
  `sierpinski_carpet` (depth 1 to 3). A new word for an old shape: `quarter_round` (the sector
  at 90 degrees, which is in the frame).
- **Solids**: turned (a profile of lines and arcs from the axis to the axis: exact measures, a
  bounded error, an exact field): `rounded_cylinder`; the hollow vessels `cup`, `bell`, `goblet`,
  `bottle` and `vase`, each open at its mouth, its cavity part of the one profile (in from the
  floor's middle, round the rim, down the outside), its wall `wall` thick measured across the
  wall (the inside is the outside moved along its normal: lines parallel, arcs about the same
  centres); the props `baluster` and `mushroom`. Where a turned profile swells and narrows (the
  vase's foot, waist, belly, neck and lip; the bottle's shoulder; the baluster's bulb, neck,
  collar and throat) each stretch is an S of two arcs of one radius between two points where
  the profile runs upright, so every join is smooth; an S whose rise is under its step across
  (its arcs would turn past a quarter) or over fifty times it is refused with its numbers. The
  bell (remade in round 3, after the second picture check read its old lip as "a flat
  plate-like flange, a top hat or a plunger knob"): from the mouth, upright at the lip, an S of
  two arcs up to the waist, the lower one convex (the sound bow, rounding in from the lip, three
  tenths of the two radii) and the upper one concave and longer (the flare curving in to the
  waist; both turn by one angle, so the join is smooth), a short straight waist, a quarter round
  into a flat crown; the inside is the outside moved a wall across all the way down, and the
  mouth is a ring a wall wide. Its wall is one thickness: a sound bow thicker than the waist, as
  a cast bell has, is not built. Its error does not fall a steady four times when the detail
  doubles (its volume is the outside's less the inside's, whose chords' errors cancel in part);
  what holds across its range, and is tested, is that each measure is within the bound the build
  states. The baluster (remade in round 3, after "a thin spindle with plain disc ends"): a plinth
  with a torus (a quarter round) and a cavetto off it, a full belly at 0.27 of the height
  (95% of the plinth's radius by default), an S in along a long neck, a collar of a fillet, a bead
  and a fillet, a cyma out to the abacus; its mouldings are the library's own profiles turned. The
  cup's defaults are a drinking cup, a beaker with no handle (6.4 cm across at the foot, 8 at the
  rim, 10 tall); a bucket or a pot is its arguments (radius 0.4, top 0.45, height 0.5 were its
  old defaults). The proportions of the bell, the vase and the baluster were the engine's own (the bell's and the baluster's are the research's since 2026-11-28: "The research's round", below)
  (the research library holds no bells, vessels or balusters), and said in the code. Flat: `chamfered_box` (every edge cut at 45
  degrees and a triangle at each corner: 24 points, 26 faces), `stairs`, `crystal`, `gem` (a
  crown of triangles between the girdle and a table turned half a side, an upright girdle band
  `girdle` tall, 0 for a knife edge; the table's corners must lie inside the girdle's sides). And
  `chain_link`: a round wire along a stadium, two half tori and two cylinders with every quad
  planar, whose field is the stadium's plane field lifted (`wire`: the distance to the curve less
  the wire's radius, exact on both sides while the wire is thinner than the bend, which the form
  requires).
- **The leaf** (round 3): where the blade meets the stalk a concave round, tangent to the
  stalk's side and crossing the blade's base at 25 degrees, takes the place of the blunt cusp the
  picture check saw (tangent at both ends, the two arcs made an inflection whose chords lay on one
  line at a coarse detail, and an extrusion's cap a triangle under the modeller's floor);
  its radius is an eighth of the blade's half width, halved until its foot lies in the stalk's
  upper half and below the blade's base. Such a round turns by the base's angle off upright at
  the stalk's top less its crossing, so (review 3, finding 1, which found every narrow blade
  widest high up refused): **where the base leaves the stalk at 25 degrees or less off upright**
  (a willow's, a lanceolate leaf's) **there is no round**, the base meeting the stalk at a turn no
  sharper than the round's own crossing; between 25 and 50 degrees the round crosses at half the
  base's angle, so it always turns by at least half of it; and where ten halvings do not fit it,
  or its arc would be under a millionth of the leaf's height, there is no round either. No leaf
  is refused for its round. The review's 498 draws build as at `d6172439` (444; the other 54 are
  `edge_under_floor`, a blade of 0.1 mm on a stalk of metres), and a grid over the three ranges
  builds (`tests_stage4.rs`).

**Facets** (review 2 of stage 4, finding 1; round 3). A form is **faceted** when its flat faces
are the point of it (`Form::faceted`): the Platonic, Archimedean, Catalan and stellated solids,
and `chamfered_box`, `crystal` and `gem` (`FACETED_NAMES`): 40 forms. The modeller tags the faces
of a faceted form `TAG_FACET`, and shades each face flat, with a hard edge against every face not
within a degree of its plane, whatever the recipe's smooth angle or its default of 30 degrees: a
cut stone's crown facets meet at under 30 degrees and were shaded as one curve. Every other form
carries no tag and is shaded by the smooth angle exactly as before the tag existed: a prism or a
pyramid of many sides, a rounded form's flat patches, every plane figure raised (a slab's cap and
walls). **So do a `box`, a prism or a pyramid of few sides, and a bipyramid**: they follow the
recipe's smooth angle like any other form, so `box` at a smooth angle of 120 shades as a blob
while `cube_in_sphere` stays flat (and a `bipyramid` of 4 sides as one, while `octahedron`
stays flat), and the default hexagonal `prism` at 60 has its sides shaded round. An author who wants one
flat gives its part a `smooth_angle` below the angle between its faces (a part's own angle wins,
below). Round 2 had tagged every flat surface of every form, which put seams at tangent joins (a
raised stadium's walls into its ends, a rounded box's faces into its rounds, an arch's legs into
its arch) and faceted a 64-sided prism at a smooth angle of 60; that is undone.

- **Two faces within a degree of each other are one surface** at a shared corner, tag or none:
  a facet never creases against a face within a degree of its plane, and a plain face already
  took the smooth angle as at least one degree.
- **A part's own `smooth_angle` wins over the tag**: a part that gives one is shaded by it,
  facets and all (`{"name": "stone", "smooth_angle": 60, "shape": {"op": "form", "form":
  "gem"}}` is a smoothed gem). The recipe's own `smooth_angle` and the default of 30 do not
  un-facet a faceted form: they are the recipe's general setting, and a part's is the author's
  word for that shape. (A `form` op has no `smooth_angle` of its own: the modeller's smooth angle
  is a part's, applied when the part is finished, so the part is the nearest place it can be
  said explicitly.)
- **The modeller's vertex count of a faceted form** is not the library's point count: each point
  is a vertex once for every plane its faces lie in (faces in one plane, as the stella
  octangula's, share their corners). At their defaults: the gem has 25 library points and
  33 faces, and 112 vertices and 46 triangles in the model; the crystal 14 and 18,
  60 and 24; the chamfered box 24 and 26, 96 and 44. What the catalogue promises before a
  build (`count`) is the library's points and faces; what a recipe's budget holds is triangles
  (`budget.max_triangles`, the studio's `max_triangles`), which a split vertex does not change,
  and the modeller predicts triangles only (`2V − 4 + 4g` from the library's count). No budget
  counts vertices.
- **Held by tests** (`crates/specula-model/tests/formae_facets.rs`): every form that is not
  faceted makes the same model, every level's positions, normals and indices, as at `939185c7`
  (the working line before the tag), at its defaults, at the recipe's default smooth angle and
  at 60 (110 forms pinned; the stage-4 forms are new since and not pinned); no form, at its
  defaults and at one drawn set of arguments, solid or raised as a slab, at 30 or at 60 (the
  spindle at 60 left out, below), has two normals under a degree apart at one position; each
  faceted form at its defaults and two drawn sets, at 30, 60 and 120, has every corner on its
  face's normal and its vertices as above, and the gem at 64 sides and the crystal at 24 (facets
  a few degrees apart: a gem's girdle facets at 64 sides are 5.6 degrees apart) have exactly
  their faces' corners as vertices (896 and 240); a part's smooth angle smooths the gem and the
  recipe's does not. More draws are not held by a test: what they show is the next point.
- **Pairs of normals under a degree apart that the modeller's smoothing makes**, not the facet
  tag's (review 3 of stage 4, finding 3, over the defaults and five drawn sets of every form,
  solid or raised six ways, at 30 and 60): where a fan of faces turns past the smooth angle
  around one point, each corner takes the faces within the angle of its own face, which is not
  the same set at each corner, so one position carries normals a fraction of a degree apart.
  **173 models of older forms have such pairs, the same 173 at `939185c7`** (before this stage)
  and now: bevelled (64), bevelled-and-rounded (50) and pillow (55) raises of 33 plane figures
  (the semicircle, the circular segment, the sector, the cross, the annular sector, the
  epicycloid and others), and four solids at some arguments (the ellipsoid, the bicone, and the
  spindle at two: its tips at a smooth angle of 60 are the case the test leaves out). The angles
  in a pair are 0.007 to 0.997 degrees (median 0.55): a step in shading under 2 percent even at a
  grazing light, a seam a normals view shows. This stage adds none among older forms. Among its
  own forms, 52 such models are in bevelled, bevelled-and-rounded and pillow raises of `bead`,
  `banner`, `stair_profile`, `cyma_recta`, `cyma_reversa` and `arch_portal` (none in the bell,
  the baluster, the cup or the leaf). They are not mended: mending them (gathering a point's
  normals into groups before averaging) would change older models' bytes, and the lead decided
  to leave them.

**Old parameter names** (review 2 of stage 4, finding 3). A name a stage-4 form took before its
remake is refused (`unknown_param`) with the name that took its place, or, where none did, with
what to give instead (`RENAMED`, `Error::renamed`): `bell` `height` is now `height_ratio`;
`crown` and `curve` are gone (the shoulder and the flare's S, set by `waist_ratio`,
`shoulder_ratio`, `flare_ratio`); `bottle` `height`, `neck`, `neck_length`, `shoulder` and `vase`
`foot`, `neck`, `mouth` are their `_ratio`s; `vase.neck_length`, `baluster.base`, `thickness`
and `neck_length` are gone; `baluster.neck` is `neck_ratio`; `gem.table` is `table_ratio`; `leaf`
`width` and `widest` are `width_ratio` and `widest_ratio`. The modeller's parse-time refusal
says the same. A name whose meaning changed and kept its spelling (`baluster.radius`, once the
ball's and now the plinth's; `bell.wall`, a share at `bc2f5a91` and metres since) cannot be told
from its value and is not caught.

**Not done in stage 4:**
- A relief of a ladder grate with a margin far under a bar is refused `edge_under_floor` with
  words that are not true of it (the plate's rim has only its four corners and makes a sliver
  against the grate's border): review 2's finding 2, in `raise.rs`, which another lane (soft
  edges) holds; left for it.
- The leaf's round crosses the blade's base at an angle, not tangent, because the modeller's
  `extrude` of the outline refuses the tangent round at ordinary details (20, 33, 100, 128, 150,
  256: its cap's triangulation drops near-collinear ears and the extrusion is not closed), while
  the library's own slab (`"raise": {"as": "slab"}`) builds the tangent one at every detail tried
  (review 3 of stage 4, finding 4). The kink this leaves is the cusp the picture check saw. And
  the modeller's extrusion of the default leaf at detail 200 builds a sliver, a triangle whose
  altitude is 7.2e-7 of its longest edge (1.9e-9 m2, above the floor), at the inflection between
  the blade's two upper arcs, which did not change in this round. Both are the modeller's to
  mend, not done here: route a library outline's `extrude` through the library's slab (its cap
  cutter), or drop points collinear within rounding before ear clipping; then the round can be
  tangent.
- The bell's sound bow is not thicker than its waist (mended on 2026-11-28: the research's round, below); the bell has no crown loop to hang it by.
- The cup has no handle.

**What the second picture check saw that is not in the forms** (round 3, measured):
- *A faint horizontal line* on the mushroom's stem and the bottle's body. The mushroom's stem is one
  band of the mesh from the ground to the cap (rings at y = 0 and 0.06 only; 1,790 triangles, `2V − 4`
  of its 897 points): no edge is there. The line is the rasterised silhouette: the camera looks down
  on the stem, so its sides lean in by about a pixel over its height and step one pixel at one row,
  both sides at the same row (4x crops of two different sheets). On the bottle, the line near 60% is
  where the straight body meets the shoulder's arc: the profile turns there smoothly but its
  curvature steps, which clay's raking light shows as a change of tone. Neither is mended.
- *A diagonal light and dark band* in clay on rounded forms: clay has no shadows (`form.glsl`); it is
  the terminator of clay's raking key from the upper left, weak fill from the right. The library's
  sphere shows the same band (`sphere_ref`), and the lit colour pass of the same forms has none. The
  stage is as FORM.md designs it ("clay's key rakes"); nothing in the engine was changed.

**The raise's cap cutter** (`cap.rs`; review 1 of stage 4, findings 1, 2 and 7). A quarter of
the trusses the figure accepted could not be raised (`not_well_made`, the cap not cut), at every
scale: not for their bars' thinness (the lane had guarded bars under a ten-millionth of the size,
a cause that was not the cause; the guard is gone) but for three faults of the cutter, each
mended there and held by a test of its own (`tests_cap.rs`), and one of quality:

1. A bridge from a hole's corner was checked against the other holes' edges with a box test that
   a point a rounding off a level line falls outside; a truss's hole corners lie on its chords'
   lines to a rounding, so a bridge along a chord ran through another hole's base and the cut
   found no ear. "On a segment" is now within rounding of its line and between its ends along it.
2. Two holes bridged to one corner of the outer ring were spliced in at whichever of its two
   places came first, which crosses the polygon where the second bridge leaves on the wrong side
   of the first; the place whose corner opens toward the hole is taken.
3. The rounding bound of a turn was 16 ε times the product of the longer sides, far more than
   the error of the computation where two sides are long and nearly parallel (a 0.3 mm side and
   two of 7,500 m: a true turn of 9e-8 held flat against 2e-7), which left the strip between a
   long side and a column of holes with no ear. A cut is now tried by that wide bound first (so
   whatever it cut is cut as before, byte for byte, and corners that line up to a rounding are
   kept out of one triangle) and, where it finds none, by the computation's own bound, 8 ε times
   the sum of the two products' sizes. The proof holds by either.
4. Not a fault of the proof but of the cut's quality: an ear clipper's greedy order can leave a
   fan from one far corner across a strip whose sides' points are not level (a bevelled ladder
   of a grate, whose holes grew by the inset and whose border did not: triangles 4.5e-8 m across
   in a strip 1.3 mm wide, under the mesh's floor). Where a cut of a region with holes still has a
   triangle under the floor after the old sliver flips, it is made Delaunay by Lawson's flips
   (each keeps the proof's premises; they are checked after). Only a cut that the floor would
   have refused is touched.

Every truss of review 1's scan (length 4, heights 0.05 to 6.4 m, bars 3 to 18% of the height,
1 to 100 bays, at scales 0.37, 1 and 1,000), every grate of a grid over its ranges and every
arched wall of a grid over its ranges is raised by every profile or refused by a true rule
(`inset_too_deep`, or `edge_under_floor` where a part is within a few decades of the floor),
never `not_well_made`. The raises of every older plane figure (slab, bevelled, pillow, stepped
and relief, random arguments) and every older solid were dumped before and after these mends:
the same bytes.

## The research's round: turned and moulded forms (2026-11-28)

The bell, the baluster and the mouldings stand on the research of round 8, section D
(`docs/research/library/R8-D1-baluster-and-moulding-constructions.md`, `R8-D2-tower-bell-profile.md`
and their checks): stage 4's proportions for them were the engine's own, and the second picture
check called the bell and the baluster doubtful. Every parameter whose meaning moved has a new
name, and the old name is refused with it (`RENAMED`): no recipe is silently changed. Their bytes
moved on purpose; stage 4's pin is now one a form (`PINNED_4_EACH`), and no other form's moved.

- **The bell** is Grimthorpe's construction (1903, pp. 357-359, Fig. 80), in parts of the mouth's
  diameter D (24 parts). Inside: a quarter ellipse from the lip, level there, up to the shoulder,
  its half axes the sweep's height (14 parts) and the lip's radius less the shoulder's (6 parts),
  then straight up to the crown. Outside: an arc of 3¾ parts from the lip up to the sound bow's
  outside Q; Q is the sound bow's thickness (D/13) from the inside along the line from the outer
  sweep's lower focus to the mouth 4 parts in; a faired piece (a biarc: Grimthorpe's "filled up
  by hand") to the outer sweep, a second quarter ellipse ½ part lower, its level half axis the
  inside's less the waist's thickness (D/39) and its upright one 11/14 of the inside's; up its
  side and straight up to the crown, an arc about the mouth's middle (17 parts). Each ellipse is
  drawn as eight biarcs through points of the true ellipse with its tangents there, so the
  measures stay exact; they stand off it by under 1e-4 of its half axis at Grimthorpe's numbers
  (1.3e-3 at 15 to 1, the most slender the ranges reach). The sound bow is measured on the drawn
  inside, so it is D/13 on the build itself (`the_bell_stands_on_grimthorpes_numbers`). The bell
  is a shell open below, closed, its wall thickest at the sound bow and thinnest at the waist,
  as a cast bell's is: stage 4's "one thickness" is gone. Its refusals: `sweep_too_short` (the
  outer sweep would have no foci), `sound_bow_past_its_line`, `sound_bow_off_the_outer_sweep`,
  `crown_under_the_sweep` and `wall_crosses_itself` (sampled before building, so a crossing is
  refused by name and not as a build not well made); each is reached by a test and its advice
  builds.
- **The baluster** takes Gibbs's bands (1732, Plate LXII, his stoutest stone baluster: plinth an
  eighth, base mouldings to 2.4 eighths, the belly widest at 3.2, the neck from 5 to 6 eighths and
  half the belly's breadth, a collar to 6.7, a small ovolo to 7, the block an eighth) or Ware's
  (1902, p. 39: a base and a cap a quarter of the height each, the shaft a cyma reversa widest a
  quarter up the shaft and turning half way between cap and base) by `pattern` (1 or 2), and
  its breadth by `breadth_ratio` (¼ Gibbs's, the default; ⅓ Ware's). The base mouldings are a
  torus, a fillet, Gibbs's two-centre scotia, a fillet and an astragal, the collar an astragal
  and a fillet, the ovolo Gibbs's (its centre on its upper line), each the library's moulding
  turned. Gibbs's belly is an arc about a centre near the axis through the base's top at 0.6 of
  the belly's half breadth, and the curve in to the neck an arc about a centre level with the
  neck's foot, tangent to it: the plate's dotted lines, which the research's check marks WEAK
  (read from the plate; Gibbs's text says only that the dotted lines mark the centres). The
  hollow's radius follows from the tangency: 2.49 eighths at Gibbs's numbers, its lowest reach
  2.51, where the research reads "down to the top of the base mouldings" (2.4). A half round
  never meets a ledge running back along it: the torus
  sits with its centre four fifths of its radius over the plinth, and the astragals are met
  running out below. On a baluster more slender than about a fifth, Gibbs's belly circle is so
  large that the neck's foot lies inside it and no tangent hollow exists: there the curve in is
  an S of two equal arcs, upright at both ends (the engine's own). No refusal: every argument in
  the ranges builds (a slender one at a coarse detail can be `crosses_at_this_detail`, which
  names a finer detail that holds).
- **The mouldings** are Gibbs's constructions, each in the profile's frame: the `cavetto` (a flat
  at its foot, then an arc leaving upright, its centre level with the foot, `(w² + h²) / 2w`
  out: Gibbs's six fifths of the width at the default height `√1.4 w`; its old `radius` is gone);
  the `ovolo` (an arc from the back's foot, its centre on its upper line where the chord's
  perpendicular bisector meets it; less than a quarter while taller than wide: the word was an
  alias of the quarter sector, which `quarter_round` still is); `torus_moulding` (a half round
  its height across on a block; `torus` is the solid); the `scotia` (the two-centre hollow:
  small radius 3/7 of its height, large 8/7, tangent on the line through the centres); the
  `astragal` (a fillet a third of its height under a half round, projecting as much as it is
  high: the word was an alias of `bead`, which `reed` now is); the `fillet` (`listel`); and the
  cymas, Gibbs's S of two equal arcs on the diagonal, each turning `arc_angle` (60 degrees,
  the research's reading of his plate). Ware defines the recta as level at its ends and the
  reversa as upright; Gibbs's arcs give that where the S rises at 30 and 60 degrees, so the
  defaults are drawn there and both sources hold (`the_mouldings_stand_on_gibbss_constructions`);
  elsewhere `arc_angle` reaches Ware's (`2 atan(rise / run)`, `180 − 2 atan(rise / run)`). An S
  that would dip under level or lean past upright is refused by those names (`dips_under_level`,
  `leans_past_upright`: the old rules of a level- or upright-ended S are gone); a cove or an ovolo
  over fifty times as tall as it is wide is refused (`too_tall_for_its_cove`,
  `too_tall_for_its_round`), as its centre would be too far off to keep the measures' digits; a
  cove or an ovolo wider than tall turns past a quarter (`wider_than_tall`). Each is a plane
  figure, so it runs along a line raised as a slab (`"raise": {"as": "slab"}`) or swept along a
  wall by the modeller, as stage 4's were; around a circle it is the baluster's own turning.
  No new sweep was added.
- **The drinking vessels** (`forms/vasa.rs`) stand on R8-D3: the Met's measured medians
  (`R8-D3-drinking-vessel-proportions.md`, D3-1), the ISO tasting glass and five measured tulip
  bowls (D3-2), and the pottery guide's classes and profiles (`R8-D3-vessel-forms-MPRG-1998.md`,
  sections 3 to 5). One machinery builds every wall: `profile` (1 to 7, the same numbers in every
  vessel) chooses an outline from the guide's written definitions, each a short list of lines and
  arcs through the base `(b, y0)`, the greatest diameter `(m, ym)` and the rim `(r, h)`:
  cylindrical and conical and flared one line (rim and base the greatest, the base the greatest,
  the rim the greatest), rounded two arcs meeting upright at the greatest diameter, barrel-shaped
  one arc from base to rim widest between them, carinated two lines meeting at the greatest
  diameter rounded by an arc two walls thick, waisted two arcs meeting upright at a waist. Every
  piece rises and turns at most a quarter, so the inside is the outside moved `wall` across,
  cut level at the floor and at the rim (cut square across the wall where the inside ends under
  the rim's height). **An end a profile makes the greatest is the greatest by construction**, its
  ratio not read (a cylindrical wall's rim and base, a conical one's base, a flared or
  hemispherical one's rim, a waisted one's wider end; a tall hemispherical wall swells past its
  rim below it, the round base's paragraph below): numbers drawn inside the ranges never meet
  a rule that asks for a ratio of exactly 1. A profile whose numbers contradict it is refused by
  name with the number to change (`girth_not_widest`, `turns_past_level`,
  `barrel_rim_and_base_unequal`, `barrel_too_squat`, `waisted_with_no_waist`), as is a wall that
  fills the vessel (`wall_past_a_curve`, `wall_fills_the_vessel`, `floor_over_the_rim`) and a
  profile the form does not take (`profile_not_of_this_form`: each form's `profile` runs from the
  least to the greatest it takes, and between them its about names the ones it takes). The
  carination's round is two walls, cut to reach at most 0.45 of the shorter side it joins.
- **A number given and not read is said** (review 1 of stage 5, finding 5). A word does not take
  a number that can never change its shape: the tumbler takes no `rim_ratio` (both its profiles
  make the rim the greatest), and an alias marks such numbers of its form as not taken (the
  plate, flared: no `rim_ratio`, no `turn_ratio`; the tyg, flared, and the tankard, conical: no
  `turn_ratio`, `neck_ratio`, `neck_height_ratio` or `rim_angle`). One given is refused as any
  number the word does not take is (`unknown_param`, naming the word). A number that changes the
  shape at some profile or part but not at the one given is listed by `Spec::not_used`, each
  with the choice that makes it so: an end the profile makes the greatest (a waisted wall's
  wider end), a neck that sets the rim, a wall with no turn (unless a jug's or a jar's handle
  stands at its girth), no waist, no neck, the handle's numbers on the body (part 0) or with no
  handles, the floor on a handle, a round base's floor under the wall, and a jug's or a jar's
  base under a handle on a rounded or globular wall (its lower arc meets the upper one upright
  at the girth, where the handle's foot is). The choices themselves (`profile`, `part`,
  `handles`) are never listed. It is read from the arguments, with no build: `formae_get`
  carries it in both answers (`not_used`) and a recipe's build in the model's notes, and the
  mesh is the one built without the number. `tests_mend` holds it against the build over every
  word and alias of the table, at each profile, part and count of handles: moved alone, a
  listed number changes nothing and an unlisted one changes the shape; and every number a word
  takes changes its shape at one of them at least.
- **The neck and the round base** (the last slice of R8-D3) give four more profiles, 8 to 11. A
  **neck** is a constriction above the shoulder, narrowest and upright at `(n, yn)` (`neck_ratio`
  of the girth, `neck_height_ratio` of the wall's height under the rim), with the rim above it:
  one arc from the neck to the rim's height that ends turned out (everted), upright or in
  (inturned) by `rim_angle` (MPRG 11.7). Along an arc turning from α₁ to α₂ from upright, the rise
  is ρ |sin α₂ − sin α₁| and the step out ρ (cos α₁ − cos α₂): ρ follows from the rise, and the
  mouth from ρ (a necked form has no `rim_ratio`). Under the neck the shoulder is an S of two
  arcs of one radius, upright at the girth and at the neck (rounded, necked, globular, and a
  cylindrical jug's upright body; steeper than fifty times its step in, the wall rises upright
  from the girth first and the S takes the last 49.5 steps), or a straight shoulder meeting the upright neck in a marked
  angle rounded by two walls (shouldered: its lower body straight and rounded into the shoulder,
  the round's tangent 0.4 of the shorter side; carinated; conical, the lighthouse jug). A
  barrel-shaped jug ("little or no neck") runs its one arc to the neck's point and the rim leaves
  along it. The neck's round is cut, as the carination's, to reach at most 0.45 of the shoulder
  or of the neck's rise. Refused: `shoulder_turns_past_level` (the S rises less than its step
  in), `rim_closes_the_mouth` (an inturned rim past the axis). A **round
  base** leaves the base level, with no basal angle, on one curve: a biarc from the small flat
  `(b, y0)` up to the girth (globular, then the shoulder) or to the rim (hemispherical: the rim
  laid out on the greatest diameter given, but a tall wall's biarc swells past it below the rim:
  a bowl's greatest breadth is 1.034 of its rim at a `height_ratio` of 1 and 1.127 at 1.25, the
  rim the greatest at 0.75 and under); its floor is at least its wall by construction (a thinner floor given is the
  wall's). Any new form stands on its base or on a **foot-ring**
  (`stand` 2: a band one wall wide and one wall high round the base's edge, the underside
  recessed above it; `foot_ring_past_the_axis` where the base is no wider than the band). Still
  left out: concave-sided (the waisted's curve without its constriction's place), biconical (the
  carinated's two cones, told apart by the guide only by size and period: a jar or a jug takes
  the carinated with its neck for it), pear-shaped and baluster jugs (the guide says where the
  widest is and no more), inturned (the dish's one exception to its rim over its base, and the
  jar's: a wall sloping in from its base, which a rising outside with its rim narrower than its
  base and no girth between does not make here), flared and concave-sided jars, cylindrical
  jars (the machinery's cylinder is upright to its base, which the jar's rule refuses), a jug's
  lip or spout (MPRG 11.8: a pulled or pinched rim, a tube or a bridge, none of them turned).
- **The classes** are the guide's rules (MPRG section 3), held by the ranges where the rule is a
  number's own and refused by name where it is between two: a tumbler, a beaker and a mug are
  taller than their greatest diameter (`height_ratio` from 1, `lower_than_wide` at 1 itself: "a
  cup, a bowl or a jar by the guide"); a cup's rim is wider than its height and its base
  (`height_ratio` at most 1, `rim_ratio` from 0.6, what the rule allows at the height's default;
  `taller_than_its_rim` where the height passes the rim, `base_past_the_rim`): a mug's and a
  cup's heights cannot meet, so neither is refused as the other. **A bowl's and a dish's
  `height_ratio` is over the rim's diameter and its range is the class's band**: a bowl from a
  third to 1.25 (the engine's reading of the depth sheet's "about equal"; lower a dish, taller a
  beaker, said in its about), a dish from a seventh to a third (the guide's own tie at a third:
  both build there); their `base_ratio` is over the rim's diameter too, and under 1
  (`base_past_the_rim` at 1) but a straight-sided one's, "roughly cylindrical". The rules between
  two numbers kept as rules, and where each range comes from, are in "The vessels' ranges and
  rules" below. A jug is taller than its mouth is wide (`mouth_wider_than_tall`)
  and **never refused for its proportion** (the lead's decision: the guide has a squat jug); a
  jar's mouth and base are narrower than its girth (`is_a_bowl`: "use `bowl`";
  `base_as_wide_as_the_girth`). A jug is told from a jar by its neck and handle, never by
  proportion. `the_classes_hold_at_their_boundaries` builds just inside each and is refused just
  outside. **The proportion classes** are reported, not refused (and shown by `formae_get` in
  both its answers, as `proportion`): `formae::proportion(&spec)`
  gives a jug's slender (at least twice its girth tall), medium or squat (under it; a height
  equal to it, which the guide puts in no class, is medium), a jar's narrow, medium (within a
  tenth, the engine's own: the guide gives no tolerance) or wide, a bowl's shallow (under two
  thirds of its rim's diameter), medium or deep (at least its rim's diameter). **A jug's and a
  jar's class is the built shape's** (review 1 of stage 5, finding 6): its height over the
  greatest breadth of the profile as laid out, not over the `diameter` given, which is the
  girth the profile is laid out on: a globular profile's round base swells past it (a jug at a
  `height_ratio` of 2 is built 0.154 m wide on a `diameter` of 0.14, 1.82 times as tall as wide:
  medium), and a shouldered one's round at the girth falls short of it (a jar's reaches 0.188 of
  0.2). At a boundary exactly, the built ratio is the layout's to its rounding (a rounded jug at
  a `height_ratio` of 2 reads 1.9999…), so each class's comparison carries a relative allowance
  of 1e-9 (`CLASS_ROUNDING`): a value the guide names as a boundary falls in the class the guide
  names for it (a rounded jug at 2 slender, at 1 medium; a jar at 1.1 and at 0.9 medium; a bowl
  at two thirds medium, at 1 deep), held at each boundary exactly. A bowl's class is read on its rim, as the
  guide's rule is. **The bowl's
  depth sheet is garbled as printed** (MPRG p. 58: "maximum diameter between one-third and
  two-thirds of height"): the research's reading, the two quantities swapped, is taken, as an
  inference.
- **The handle** is a part of its own (the lead's decision): a closed strap (an oval section 2.5
  times as wide as thick) or rod (round), swept along two biarcs from an upper point on the wall
  (its top 4% of the body's height under the rim) out to the grip and back to a lower point (20%
  up), each end leaving the wall along its normal and sunk into it by half the wall's thickness,
  its flat end inside the wall. A jug's and a jar's run "from the rim or neck to the shoulder":
  the top at the middle of the neck's rise, the foot at the girth. **A finger's room is a size**
  (the lead's decision: a hand does not grow with the cup): `finger_room`, the clear gap in
  metres between the handle's inside and the farthest of the wall at the grip and the two ends,
  whose default is a measured finger (research A9, below). A mug, a cup, a jug or a jar builds
  its body as `part` 0 and each handle as `part` 1 or 2, in the body's frame: placed together
  unmoved, they make the vessel, and no two share a face or a point. Refused:
  `handle_without_a_fingers_room` (its opening between its ends under the finger's room),
  `handle_through_the_body` (within half
  its thickness of the body between its ends), `handle_bends_too_tight` (an arc of its line
  tighter than half its thickness), `handle_end_out_of_the_wall` (an end's section standing out
  of the wall or into the vessel; and, at the build, a point of the handle's end faces outside
  the body **as built at the asked detail**, by its winding number: the wall's chords lie
  inside the true wall by `r (1 − cos π/n)`, 3 mm at detail 8 against a sink of half a 4 mm
  wall. Refused at that detail, it names the least finer detail that holds,
  `finer_detail_that_holds`, and the `wall` and `handle_thickness` it read, so that the
  nearest of each that holds is suggested; no geometry moves. With their defaults every handled
  vessel, mug, cup, jug, jar with handles, tankard, tyg, double_cup, pitcher, lighthouse_jug and
  handled_jar, is refused so at detail 8, and builds at 16 and at the default 64),
  `no_such_part`. The body's anchors `handle_top` and
  `handle_foot` (`handle_1_…`, `handle_2_…` with two) are where the handle meets the wall, the
  same points as the handle's own, and the handle has its `grip`.
- **`handle` is also a form of its own** (the lead's decision: a lid, a drawer or a door can use
  it): a strap or a rod whose middle line is one arc between two points `span` apart on a
  surface (the plane y = 0), its inside `finger_room` clear of the surface at the middle; the
  arc runs on under the surface until its middle line is `sink_ratio` of the thickness deep,
  where each end is closed flat. Through the two points and the top `(0, g)` (`g` the room and
  half the thickness, `s` half the span) the circle's centre is `(g² − s²) / 2g` up the axis and
  its radius `g` less that. Refused: `handle_bends_too_tight`, `handle_cannot_sink` (the arc
  comes round under itself, its lowest point −s²/g, before its ends sink), `handle_ends_meet`
  (the ends within its thickness of each other), `handle_end_out_of_the_surface`. Its ends sink
  under y = 0, so it is the one form that does not stand on it. Anchors: `end_1`, `end_2` (where
  the middle line meets the surface), `grip`, `surface`.
- **The old `bowl` is `bowl_shell`.** The hemispherical shell (radius, thickness) that stage 3
  called `bowl` gave its name to the pottery guide's vessel; its build is unchanged and
  `RENAMED` answers its old parameters on `bowl`: the library's own refusal (`unknown_param`)
  lists the new parameters and names `bowl_shell`, and `formae_get` relays it as the modeller
  does.
- **The vessels' ranges and rules.** Each dimensionless number's range is where the form builds
  with its other numbers at their defaults: the jug's `height_ratio` 0.57 to 10, `turn_ratio`
  0.13 to 0.78, `neck_ratio` 0.28 to 0.97 (a narrower neck puts the handle's top out of the
  wall), `neck_height_ratio` 0.042 to 0.6; the jar's `height_ratio` 0.4 to 5.8 (taller, its
  neck's rim passes its girth), `turn_ratio` 0.22 to 0.86, `neck_ratio` 0.18 to 0.95,
  `neck_height_ratio` 0.02 to 0.46; the cup's `height_ratio` 0.41 to 1 (lower, the handle has no
  finger's room between its ends). **The lengths keep the library's range** (0.1 mm to 10 km):
  a vessel scales, and a wall's, a floor's or a handle's thickness against the diameter is a
  rule between two lengths, kept as a rule (`wall_fills_the_vessel`, `wall_past_a_curve`,
  `floor_over_the_rim`, `foot_ring_past_the_axis`, `handle_bends_too_tight`,
  `handle_end_out_of_the_wall`, `handle_without_a_fingers_room`), never as a range fitted to the
  default size, which would refuse a giant's cup its thick wall. So are `part` against `handles`
  (`no_such_part`) and the profile a form does not take. Drawn at random inside the ranges, 300
  sets a word (`tests/random_arguments.rs`), every vessel builds from some: a solid that built
  from none of its 40 sets is drawn on to 300 before it is called a word that never builds.
- **A range is each number's own; the rules are between them.** A vessel's range says where
  that number builds with the others at their defaults, not that any set drawn inside all the
  ranges builds: the rules between the lengths (above) refuse most sets drawn independently
  over 0.1 mm to 10 km. Of 300 sets drawn at random inside the ranges (detail 64), these built
  (before the ranges were set where the forms build, then after): tumbler 0, 64; beaker 13, 63;
  mug 5, 13; cup 0, 8; bowl 0, 27; dish 0, 24; plate 0, 65; jug 8, 19; jar 2, 9; double_cup 0,
  9; flowerpot 13, 63; ginger_jar 2, 8; handled_jar 1, 10. That is a measure of how many rules a
  vessel has, not a fault. A refusal by a rule names it and the numbers it read, and
  `Spec::nearest_passing` gives, for each of those numbers the caller may give by that word
  (never one an alias fixes), the nearest value of it, moved alone, at which the set **builds
  at the asked detail** (found by building, not from the rule alone: a rule between lengths
  has its edge where a piece of the shape shrinks to nothing, and a value a hair inside it is
  refused as `edge_under_floor`). Where no one number moved alone builds and the rule bounds
  two at once (`girth_not_widest`: a rounded or barrel wall is widest between base and rim
  only with `rim_ratio` and `base_ratio` both under 1, so a rounded mug at its defaults),
  `Spec::nearest_together` names the two and values that build together. `formae_get` says
  them with a refusal (in its text, and in full as `nearest_passing` or
  `nearest_passing_together` beside `refused`), and so does the modeller's refusal of a `form`
  shape or a raised figure, held to its own floor; so that a set is mended in one step.
- **The scaling law.** A form given every length `k` times is the same mesh `k` times as large
  (`tests/corners.rs`); no vessel's number is left out of it. `finger_room` is a size and is
  scaled with the rest by that law: what does not grow with a cup is the default, not the
  number. The handle form's circle is computed so that a wide span over a small room loses no
  digits (the ends' `x² = (s²/g − d)(g + d)`, the two factors of `r² − (d + cy)²`).
- **The cup and the goblet moved** (their bytes and their parameters): the old cup was taller
  than its rim with no handle, which the guide calls a beaker or a tumbler; its aliases `bucket`,
  `pail` and `flowerpot` are the beaker's now, `tumbler` is a form. Every old name is in
  `RENAMED`. The cup's `wall` and `floor` keep their names (their meaning is the same).


### Where the numbers come from

One row a number. "Research" names the file and the row of its check (`.verify.md`); "the
engine's own" says how it was chosen.

| Form | Parameter or number | Default, range | Source |
|---|---|---|---|
| bell | `diameter` | 1 m (0.0001..10000) | the engine's own: stage 4's default mouth (radius 0.5) |
| bell | the 24 parts of the diameter | 24 | R8-D2 D2-1, check row 3 |
| bell | `sweep_ratio` | 14/24 (0.3..1.4) | R8-D2 D2-1, check 3; 12/24, the older English pattern, D2-3, check 16. Range: where the outer sweep keeps its foci (low) and the wall its clearance (high). It moves the inside and the outer sweep's height (at 0.5 the volume 0.0695 against the default's 0.0729, review 1 of stage 5); the outline's height is `crown_ratio`'s, and at the default `crown_ratio` a sweep past 0.618 is refused (`edge_under_floor`; by 0.7 `crown_under_the_sweep`) |
| bell | `shoulder_diameter_ratio` | 0.5 (0.15..0.85) | R8-D2 D2-1, check 4 (verified as reasoning) |
| bell | `crown_ratio` | 17/24 (0.45..2.5) | R8-D2 D2-1 (16½ to 18, the figure 17), check 8; 1.2, the Britannica's rule, D2-4, check 18 (unsourced there, as the research says) |
| bell | `sound_bow_ratio` | 1/13 (0.02..0.15) | R8-D2 D2-1, check 5 (1/12 heavy, 1/15 old thin: D2-2, checks 12 and 14; 1/10 at the lip, the Britannica's, D2-4) |
| bell | `waist_thickness_ratio` | 1/39 (0.005..0.08) | R8-D2 D2-1, check 5. Grimthorpe rounds it to ⅔ part (1/36) in the construction; the stated rule is chosen, and it matches the figure's cb of 5⅖ parts (6 less 1/39 of 24 is 5.38), where ⅔ would give 5⅓ (check 10: the label is WEAK, read at low resolution) |
| bell | lip arc | 3¾ parts | R8-D2 D2-1 (3½ to 4, "hardly any difference"): the middle, the engine's choice |
| bell | outer sweep ½ part lower, 11/14 of the inside's height | | R8-D2 D2-1, check 6; 11/14 for sweeps other than 14 is the engine's reading |
| bell | the sound bow's line to the mouth 4 parts in | | R8-D2 D2-1, check 7 |
| bell | the faired piece meets the outer sweep 3 parts over Q | 3 parts | the engine's own: Grimthorpe leaves it to the hand; a biarc there keeps it smooth at both ends |
| bell | the crown's thickness | 1 part | the engine's own: Grimthorpe gives none |
| bell | eight biarcs to a quarter ellipse | 8 | the engine's own: under 1e-4 of the half axis at Grimthorpe's 14 by 6 (four gave 1.1e-3) |
| baluster | `height` | 0.7 m | the engine's own, from Ware: a balustrade 3 to 4 ft high (3½ ft, 1.07 m) with rails ⅙ and ²⁄₆ of the space between them leaves 0.71 m (R8-D1 D1-2, check 11) |
| baluster | `breadth_ratio` | ¼ (0.1..0.45) | R8-D1 D1-2, Gibbs, check 6 (a plate reading); ⅓ Ware's, check 10. Range: the engine's own, from slender (Gibbs's 12-part balusters are 1/6) to stouter than either |
| baluster | `neck_ratio` | ½ (0.2..0.8) | R8-D1 D1-2, Gibbs, check 6; Ware's "less than half", check 10 |
| baluster | `pattern` | 1 Gibbs's, 2 Ware's | Gibbs chosen: his bands are measured off a plate of one stone baluster at one scale; Ware's are rules of thumb in quarters |
| baluster | Gibbs's bands (eighths): 1, 2.4, 3.2, 5, 6, 6.7, 7, 8 | | R8-D1 D1-2 table, check 6 (±0.2 part) |
| baluster | Gibbs's belly-to-neck arcs | | R8-D1 D1-2, check 8: **WEAK** (read from the plate's dotted lines) |
| baluster | the belly's foot at 0.6 of its half breadth | | the engine's own, from the plate reading: where the circle about (0, 3.2) of radius 1 meets 2.4 |
| baluster | Ware's bands: base ¼, belly at ⅜, turn at ½, cap ¼ in thirds | | R8-D1 D1-2, Ware, checks 9 and 10. Ware's text puts the belly at "about one third" of the height while its rule (a quarter of the shaft over a base of a quarter) gives ⅜: the rule is taken |
| baluster | the base mouldings' split of Gibbs's 1.4 eighths: torus 0.4, fillet 0.1, scotia 0.5, fillet 0.1, astragal 0.3 | | the engine's own (the plate does not measure them, D1-2 table) |
| baluster | the torus's seat (centre 0.8 of its radius over the plinth), the collar (astragal 2/7 of its band, a quarter of the step out), the ovolo's projection (0.8 of its height) | | the engine's own |
| cavetto | `width`, `height`, `fillet` | 0.1, √1.4 × 0.1, 0.01 | height: R8-D1 D1-3 (Gibbs's cavetto radius 6/5 of the projection), check 20; width and fillet the engine's own |
| ovolo | `width`, `height` | 0.08, 0.1 | the construction: R8-D1 D1-3 (Tuscan ovolo), check 19; the ratio 0.8 the engine's own (Gibbs: "less than a quarter circle") |
| torus_moulding | `width`, `height` | 0.05, 0.05 | the half round: R8-D1 D1-3, check 21; sizes the engine's own |
| scotia | `width`, `height`, `fillet` | 0.06, 0.05, 0.005 | the 3/7 and 8/7: R8-D1 D1-3, check 22 (the construction checked as stated in the text; the plate's letters were not resolved, a known problem the research names); sizes and the ledges as wide as a fillet is tall the engine's own |
| astragal | `width`, `height` | 0.03, 0.03 | the third to the fillet and the projection equal to the height: R8-D1 D1-3, check 20; size the engine's own |
| fillet | `width`, `height` | 0.02, 0.01 | the engine's own |
| cyma_recta | `arc_angle` | 60° (2..178) | R8-D1 D1-3, Gibbs's ogee, checks 16 and 17 (the equal radius is the research's reading of Plate XXIV, verified as reasoning) |
| cyma_recta | `height` | 0.01 + 0.09 tan 30° | where Gibbs's 60° and Ware's definition (level at both ends, D1-3, check 14) agree |
| cyma_reversa | `height` | 0.08 + 0.26 tan 60° | where Gibbs's 60° and Ware's definition (upright at both ends) agree |
| cyma_recta, cyma_reversa | `width`, `fillet` | 0.1, 0.01; 0.3, 0.04 | the engine's own (stage 4's) |
| tumbler | `height_ratio` | 1.21 (0.1..10) | R8-D3 D3-1, the Met's tumblers' median (n = 8), check 3. The class rule (over 1) is MPRG 6.1's for beakers, the guide's nearest (it has no tumbler) |
| tumbler | `diameter`, `base_ratio`, `wall`, `floor` | 0.075 m, 0.8, 3 mm, 6 mm | the engine's own: the guide gives no sizes and the research no base; "straight or slightly flared" is the research's summary (D3 summary) |
| tumbler | `profile` | 3 flared (1 or 3) | the research's summary: "straight or slightly flared". It takes no `rim_ratio`: both profiles make the rim the greatest (review 1 of stage 5, finding 5) |
| beaker | `height_ratio` | 1.27 (0.1..10) | R8-D3 D3-1, the Met's beakers' median (n = 63), check 3; over 1: MPRG 6.1 (p. 81, "generally"), section 3 |
| beaker | `profile` | 3 flared (1 to 7) | MPRG 6.1: a beaker takes the jar and bowl profiles, rounded and waisted its own (section 4.4); the default the engine's own |
| beaker | `diameter`, `base_ratio`, `turn_ratio`, `waist_ratio`, `wall`, `floor` | 0.08 m, 0.75, 0.5, 0.7, 3 mm, 5 mm | the engine's own |
| beaker | `pedestal_ratio`, the column's neck 0.55 of the base | 0 (0..0.6) | the pedestal: MPRG section 4.4 and 5.1 ("a constricted column below the body"); its proportions the engine's own |
| mug | `height_ratio` | 1.25 (0.1..10) | R8-D3 D3-1, the Met's mugs' median (n = 9, small), check 3; over 1: MPRG 6.3 (p. 90), section 3 |
| mug | `profile` | 1 cylindrical (1 to 5) | MPRG section 4.6 lists barrel-shaped, conical, cylindrical, flared and rounded; the default the engine's own |
| mug | `diameter`, `wall`, `floor` | 0.08 m, 4 mm, 6 mm | the engine's own |
| mug, cup | `handles` | 1 (1..2) | MPRG 6.3 and 6.2: one or more vertical loop handles, two opposed or together (p. 90) |
| mug, cup | the handle's top 4% of the body's height under the rim, its foot 20% over the base | | "commonly set just below the rim" (MPRG p. 90); the shares the engine's own |
| mug, cup | `handle_thickness`, `handle_shape` | 7 mm (mug), 6 mm (cup); 1 strap | strap and rod: MPRG section 5.3 (p. 179); the sizes, the strap's 2.5 to 1 oval and the ends' sink of half the wall the engine's own |
| mug, jug, jar, handle | `finger_room` | 25 mm | research A9 (Greiner 1991, men, n = 1,003): the middle finger at its middle joint (D3 PIP), breadth 22.5 mm (SD 1.6), circumference 69.6 mm. A9 has no finger's depth ("not measured"): read from the two as an ellipse's other axis (Ramanujan's perimeter), 21.8 mm, the engine's own reading; with a margin of twice the breadth's SD, 3.2 mm |
| cup | `finger_room` | 19 mm | research A9: the index finger at its end joint (D2 DIP: a cup takes a finger to its last joint, the engine's reading), breadth 20.1 mm (SD 1.5), circumference 57.4 mm, read as 16.3 mm deep, the same way; with 3 mm |
| mug, cup | `neck_ratio`, `neck_height_ratio`, `rim_angle` (profile 9, necked) | 0.8, 0.3, 10° (mug); 0.85, 0.3, 15° (cup) | the profile: "a rounded body under a deep neck" (MPRG 6.2, 6.3); the numbers the engine's own |
| tyg, tankard (aliases of mug) | no `turn_ratio`, `neck_ratio`, `neck_height_ratio` or `rim_angle` | | a flared (the tyg) or a conical wall (the tankard) has no turn and no neck, so neither reads them (review 1 of stage 5, finding 5) |
| cup | `height_ratio` | 0.6 (0.1..10) | the engine's own: the research found no cup (the Met's search returned none, check 2); the class rule (rim over height and base) is MPRG 6.2, section 3 |
| cup | `profile` | 3 flared (3, 4, 6) | MPRG section 4.5 (carinated, flared, rounded; necked left out); the default the engine's own |
| cup | `diameter`, `base_ratio`, `wall`, `floor` | 0.1 m, 0.5, 3 mm, 5 mm | the engine's own |
| goblet | `diameter` | 65 mm | the ISO tasting glass's bowl at its widest, R8-D3 D3-2 (S3, second-hand from Wikipedia), check 11: WEAK as to the standard |
| goblet | `bowl_ratio` | 1.48 (0.3..4) | R8-D3 D3-2, S2's measured ISO bowl (1.48; five tulip bowls 1.45 to 1.54), checks 7 and 9; S2's "Height" read as the bowl's is WEAK (check 10). The ISO nominal 1.54 is in range |
| goblet | `rim_ratio` | 0.71 (0.2..1) | R8-D3 D3-2, ISO 46/65, check 13 |
| goblet | `stem_ratio` | 0.35 (0.05..0.8) | R8-D3 D3-2, ISO 55/155, check 13 |
| goblet | `foot_ratio` | 1 (0.2..3) | R8-D3 D3-2, ISO foot 65 = bowl 65, check 13 |
| goblet | `stem_diameter_ratio` | 0.14 (0.02..0.9) | R8-D3 D3-2, ISO's 9 mm over 65: **WEAK** (check 14: Wikipedia labels it the foot's diameter) |
| goblet | `turn_ratio` | 0.35 | the engine's own: ISO's "elongated egg" (D3-2) is widest below its middle; no source measures where |
| goblet | `wall`, the foot's thickness (a twentieth of its diameter), the bowl's floor (two walls) | 2.5 mm | the engine's own; 2.5 mm keeps the bowl's sides apart at the least detail |
| bowl | the class: `height_ratio` at least ⅓ of the rim's diameter, the rim over the base | 0.5 (⅓..1.25) | MPRG 5.1 (p. 56), research section 3; the default the middle of the shallow band (⅓ to ⅔), the guide's first; the upper end 1.25 the engine's reading of the deep bowl's "about equal to the diameter" |
| bowl | the depth classes: shallow under ⅔, medium under 1, deep from 1 | | MPRG p. 58 as the research reads it (the sheet is garbled as printed: "maximum diameter between one-third and two-thirds of height"; read with the two quantities swapped, an inference the drawings would settle) |
| bowl | `profile` | 11 hemispherical (1, 3, 4, 6, 11) | MPRG section 4.3 (straight-sided, flared, rounded, carinated, hemispherical). Conical is not a bowl's here: the machinery's conical narrows to its rim, which r > b refuses; the guide's inverted cone is flared. Concave-sided, biconical left out (above) |
| bowl | `diameter`, `base_ratio`, `wall`, `floor`, `turn_ratio`, `stand` | 0.16 m, 0.4, 5 mm, 5 mm, 0.5, 1 a flat | the engine's own (the guide gives no sizes) |
| dish | the class: `height_ratio` from ⅐ to ⅓ of the rim's diameter, the rim over the base | 0.24 (⅐..⅓) | MPRG 5.3 (p. 73), research section 3; the default the band's middle |
| dish | `profile` | 3 flared (1, 3, 4, 6, 11) | MPRG section 4.3 (dishes take the bowls' profiles; inturned, the dish's own, left out) |
| dish | `diameter`, `base_ratio`, `wall`, `floor` | 0.24 m, 0.6, 6 mm, 6 mm | the engine's own |
| plate (alias of dish) | `height_ratio` ⅙, `profile` 3; no `rim_ratio`, no `turn_ratio` | | MPRG p. 78: a plate is under a fifth of its rim's diameter with its upper wall everted, a word the guide keeps for post-medieval vessels. Redirected, not refused: a sixth is the middle of the plate's band within the dish's (⅐ to ⅕); a flared wall, turned out from its base, is the everted wall the machinery builds. A flared wall reads neither the rim ratio (its rim is the greatest) nor the turn, so the plate takes neither (review 1 of stage 5, finding 5) |
| jug | `height_ratio` | 1.5 (0.57..10) | MPRG 3.1 (p. 15): slender at least 2, medium 1 to 2, squat under 1 (the lead: no jug refused for it); the default the middle of medium |
| jug | `profile` | 4 rounded (1, 2, 4, 5, 6, 8, 10) | MPRG section 4.1 (cylindrical, conical, rounded, barrel-shaped, biconical as carinated, shouldered, globular; baluster, pear-shaped and waisted left out); the default the engine's own |
| jug | `neck_ratio`, `neck_height_ratio`, `rim_angle` | 0.5, 0.2, 20° | the engine's own: the guide gives no neck's proportions (research section 8) |
| jug | `diameter`, `base_ratio`, `turn_ratio`, `wall`, `floor`, `handle_thickness` | 0.14 m, 0.7, 0.45, 5 mm, 6 mm, 10 mm | the engine's own |
| jug, jar | the handle's top at the middle of the neck's rise, its foot at the girth | | "from the rim or neck to the shoulder" (MPRG 3.1); the places the engine's reading |
| jar | `height_ratio` | 1 (0.4..5.8) | MPRG 4.1 (p. 35): narrow over 1, medium equal, wide under; medium within 0.1, the engine's own |
| jar | `profile` | 4 rounded (4, 6, 8, 10) | MPRG section 4.2 (rounded, biconical as carinated, shouldered, globular; cylindrical, concave-sided, flared, inturned left out) |
| jar | `neck_ratio`, `neck_height_ratio`, `rim_angle` | 0.75, 0.08, 30° | MPRG 4.1: "wide mouth, short neck with a marked constriction"; the numbers the engine's own |
| jar | `handles` | 0 (0..2) | MPRG 4.2: the handled jar by its number of handles; two here at most (opposed) |
| jar | `diameter`, `base_ratio`, `turn_ratio`, `wall`, `floor` | 0.2 m, 0.6, 0.55, 6 mm, 8 mm | the engine's own; the base under the girth is MPRG 4.1's rule |
| handle | `span`, `thickness`, `shape`, `sink_ratio` | 96 mm, 10 mm, 2 rod, 1 | the engine's own; loop, rod and strap: MPRG 11.4 |
| bowl, dish, jug, jar | `stand`: the foot-ring one wall wide and one wall high | 1 a flat | the foot-ring: MPRG 11.1 ("band of clay around the edge or underside"); its size the engine's own |
| all vessels | the neck's marked angle rounded by two walls; a shouldered wall's round 0.4 of the shorter side | | the engine's own |
| all vessels | the carination's round (two walls), a barrel's rim and base "about equal" (within 0.15 of the greatest) | | the engine's own: the guide gives no tolerance |

**What the research marks WEAK, and where it is used:** the bell's figure label cb (5⅖ against
5⅓): the stated D/39 is used, which agrees with the label; Gibbs's two-arc belly-to-neck (a
plate reading): used, as the only construction given; the equal-radius reading of Gibbs's ogee
is "verified as reasoning", not WEAK, and is used. The goblet's stem (the ISO glass's 9 mm read
as the stem's) and S2's bowl height (read as the bowl's): both WEAK, both used, as the only
measures given.

**Not done in this round:** the vessels' pictures (a finisher's, with the handoff note), and
the profiles still left out (above, under the neck and the round base).

## Adding a form

One entry in its family's list (`crates/specula-formae/src/forms/*.rs`) with its parameters and
its functions beside it: its exact pieces (lines, arcs, parametric pieces) or its construction,
its textbook formulas where there are any, its anchors. Counting, building, the exact measures
of lines and arcs and the error are derived from the pieces; the crate's tests run over the whole
table, so a new entry is tested by being there. Then write this document's table again:
`cargo test -p specula-formae --test doc_table -- --ignored` (a test holds the table to the
crate's, so it cannot go stale).

## What was measured

- The library's own build costs 2,800 to 6,400 ns a point for every curved solid near 32,000
  points (the Möbius band 99,000, which searches its twisted strips for faces that cross), on
  the reference laptop while other builds ran on it (PROCEDURAL_MODELLING.md, "Shapes by name").
- Its default tests run in about a minute and a half of wall time on a busy machine, every word
  covered; the full runs are marked and run in release at a stage's end.

## Distance fields

`specula_formae::field` gives every form a signed distance field (negative inside), so that a
form can become a node of a sculpt tree (PROCEDURAL_MODELLING.md, tier 3; the node itself is a
later stage). A field says, beside its values:

- **its sides**: exact or a bound, outside and inside (a bound has the right sign and is never
  more than the distance, DISTANCE_FIELDS.md section 1);
- **its truth**: the form itself, or the form sampled at a detail (its parametric pieces, or its
  whole build), with how far that is from the form and whether that is a bound or the library's
  estimate (then the field is within twice it of the form's: DISTANCE_FIELDS.md 4.4);
- **a box** that holds its solid;
- **what a sample costs**, by count: the pieces looked at, the square roots, the trigonometric
  calls and the powers (a test holds every sample to it).

How each kind of form gets its field, and what it rests on:

| Forms | Field | Sides | Rests on |
|---|---|---|---|
| Plane figures | the distance to their lines and arcs exactly, a parametric piece's samples; the sign by a ray's crossings | exact | 2.1; the sign rule below |
| A figure raised as a slab (`raise::slab`, `ops::prism_of`, the table's extrusions) | the plane field raised | exact | 4.1 |
| A relief | the plate's slab and the figure's, the lesser | exact outside, a bound inside | 3.2, 4.1 |
| Solids of revolution (circle ring), and `ops::revolve_of` | the profile's field at the radius, the axis left out of its surface | exact | 4.2 |
| The same through part of a turn | its meeting with the turn's wedge | exact inside up to a half turn, else a bound; a bound outside | 3.3 |
| On an ellipse (ellipsoids, the elliptic cylinder) | the turned field scaled unevenly | a bound | 2.5 |
| Spheres built any way, the rounded box, the bicylinder | in closed form | exact; the bicylinder exact inside only | 2.1, below; 3.3 |
| A wire along a plane figure's boundary (the chain link) | the plane field's size at `(x, −z)`, lifted: `√(d² + (y − y₀)²) − r` | exact while `r` is under the curve's reach | 4.3; `field::Plan::wire` |
| Any other solid (polyhedra, pyramids, bevelled, pillowed and stepped figures, superellipsoids, sweeps) | its build at the detail: the nearest face, edge or corner where it is convex, else the nearest triangle with the winding number's sign | exact for the build | 2.1 |
| Curves | refused: a curve has no inside | | |

**The sign of a plane figure.** The parity of the crossings of a ray from the point along +x.
For simple rings, the holes inside the outer ring, the parity is odd exactly inside the figure.
A line is counted half-open in height, so a ray through a vertex where the ring passes through
counts it once and where the ring only touches the ray counts it twice or not at all; whether a
line is crossed is one orientation test with a fixed tie-break (a point on the line is read as
moved a little along +x, then a little less along +y), so a point on an edge is read as just to
its right, the same way every time. An arc counts as its chord and its segment: the arc with
its chord turned back is a simple closed curve, so the ring's winding number at a point is the
chord polygon's plus one for each arc's segment that holds the point, and the parity of a sum
is the sum of the parities. Whether a point is in a segment is "inside the circle, on the arc's
side of the chord", and the side is the same orientation test, with the same tie-break, as the
chord's crossing: so the two can never disagree at a point on a chord, which lies inside the
figure. An arc's distance and in-circle test are written from its ends (`|p − c|² − r²` as
`|w|² + 2r w·u` with `w` from the end and `u` the unit direction from the centre to it), so a
shallow arc whose centre is far away keeps the digits of its own size.

**The axis of a turned figure.** DISTANCE_FIELDS.md 4.2 takes the figure with its mirror image
in the axis. For a point on the figure's side of the axis, a mirrored piece is never nearer
than the piece it mirrors (`|r + r′| ≥ |r − r′|` for `r, r′ ≥ 0`), so the mirror changes only
which pieces are surface: the stretch of axis the figure touches is inside the mirrored figure
and is left out of the distance, and nothing else is.

**A convex solid swollen by a ball is its distance less the radius, on both sides** (the
rounded box: a box swollen by its rounding). *Proof.* Let `K` be convex and `K_r` the points
within `r` of it. Outside `K_r` this is DISTANCE_FIELDS.md 4.3. Inside `K_r`: let `x` be in it
and `s = s_K(x)`, so `s ≤ r`. A point `y` within `r − s` of `x` is within `r` of `K`
(`d(y, K) ≤ d(x, K)⁺ + |x − y|` where `x` is outside `K`; inside `K`, the ball of radius `−s`
about `x` is in `K`, so `d(y, K) ≤ (|x − y| + s)⁺ ≤ r`): the depth is at least `r − s`. And it
is no more: let `n` be the outward normal of a supporting plane of `K` at the point of `∂K`
nearest `x` (outside `K`, along `x` minus that point; inside, the plane of the nearest face
reached at depth `−s`); then `K` lies behind that plane, `K_r` lies behind it moved out by `r`,
and `x` is `r − s` from it. ∎ (Held by `tests/fields.rs` against the built rounded box.)

**What is not here.** No field of a curve. No field of a bevelled, pillowed or stepped figure,
a pyramid, a cone over a curved outline, a superellipsoid or a sweep (helix, torus knot, Möbius
band) of its own: theirs is their build's, exact for the build and within its chord error of
the form (an estimate for the sweeps and for a parametric piece of a figure), at a cost by its
triangles, and refused past 4,096 (`field_too_large`, naming a coarser detail that fits).

<!-- fields-table: begin -->
Every form at its defaults and detail 64 (made from the crate; held by `crates/specula-formae/tests/fields.rs`, written again by its ignored `write_the_fields_table`). Cost: pieces, roots and trigonometric calls a sample takes at most.

| Form | Kind | Field | Outside | Inside | Of | Cost |
|---|---|---|---|---|---|---|
| `triangle_sss` | plane | plane | exact | exact | the form | 3 / 1 / 0 |
| `triangle_sas` | plane | plane | exact | exact | the form | 3 / 1 / 0 |
| `triangle` | plane | plane | exact | exact | the form | 3 / 1 / 0 |
| `rectangle` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `parallelogram` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `rhombus` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `kite` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `dart` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `trapezium` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `regular_polygon` | plane | plane | exact | exact | the form | 6 / 1 / 0 |
| `star` | plane | plane | exact | exact | the form | 10 / 1 / 0 |
| `star_polygon` | plane | plane | exact | exact | the form | 10 / 1 / 0 |
| `cross` | plane | plane | exact | exact | the form | 12 / 1 / 0 |
| `saltire` | plane | plane | exact | exact | the form | 12 / 1 / 0 |
| `arrow` | plane | plane | exact | exact | the form | 7 / 1 / 0 |
| `double_arrow` | plane | plane | exact | exact | the form | 10 / 1 / 0 |
| `chevron` | plane | plane | exact | exact | the form | 6 / 1 / 0 |
| `shield` | plane | plane | exact | exact | the form | 5 / 3 / 0 |
| `l_section` | plane | plane | exact | exact | the form | 6 / 1 / 0 |
| `t_section` | plane | plane | exact | exact | the form | 8 / 1 / 0 |
| `u_section` | plane | plane | exact | exact | the form | 8 / 1 / 0 |
| `h_section` | plane | plane | exact | exact | the form | 12 / 1 / 0 |
| `z_section` | plane | plane | exact | exact | the form | 8 / 1 / 0 |
| `frame` | plane | plane | exact | exact | the form | 8 / 1 / 0 |
| `polygon_ring` | plane | plane | exact | exact | the form | 12 / 1 / 0 |
| `gear` | plane | plane | exact | exact | the form | 48 / 1 / 0 |
| `sawtooth_band` | plane | plane | exact | exact | the form | 18 / 1 / 0 |
| `battlement_band` | plane | plane | exact | exact | the form | 20 / 1 / 0 |
| `circle` | plane | plane | exact | exact | the form | 1 / 2 / 0 |
| `semicircle` | plane | plane | exact | exact | the form | 2 / 2 / 0 |
| `sector` | plane | plane | exact | exact | the form | 3 / 2 / 0 |
| `circular_segment` | plane | plane | exact | exact | the form | 2 / 2 / 0 |
| `annulus` | plane | plane | exact | exact | the form | 2 / 3 / 0 |
| `annular_sector` | plane | plane | exact | exact | the form | 4 / 3 / 0 |
| `lune` | plane | plane | exact | exact | the form | 2 / 3 / 0 |
| `lens` | plane | plane | exact | exact | the form | 2 / 3 / 0 |
| `stadium` | plane | plane | exact | exact | the form | 4 / 3 / 0 |
| `rounded_rectangle` | plane | plane | exact | exact | the form | 8 / 5 / 0 |
| `ellipse` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `superellipse` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `moss_egg` | plane | plane | exact | exact | the form | 4 / 5 / 0 |
| `oval` | plane | plane | exact | exact | the form | 4 / 5 / 0 |
| `ovoid` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `teardrop` | plane | plane | exact | exact | the form | 3 / 2 / 0 |
| `heart` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `round_arch` | plane | plane | exact | exact | the form | 4 / 2 / 0 |
| `pointed_arch` | plane | plane | exact | exact | the form | 5 / 3 / 0 |
| `horseshoe_arch` | plane | plane | exact | exact | the form | 4 / 2 / 0 |
| `ogee_arch` | plane | plane | exact | exact | the form | 7 / 5 / 0 |
| `keyhole` | plane | plane | exact | exact | the form | 4 / 2 / 0 |
| `reuleaux_polygon` | plane | plane | exact | exact | the form | 3 / 4 / 0 |
| `foil` | plane | plane | exact | exact | the form | 4 / 5 / 0 |
| `flower` | plane | plane | exact | exact | samples (error estimated) | 66 / 1 / 0 |
| `limacon` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `epicycloid` | plane | plane | exact | exact | samples (error estimated) | 66 / 1 / 0 |
| `hypocycloid` | plane | plane | exact | exact | samples (error estimated) | 64 / 1 / 0 |
| `superformula` | plane | plane | exact | exact | samples (error estimated) | 66 / 1 / 0 |
| `cavetto` | plane | plane | exact | exact | the form | 4 / 2 / 0 |
| `ovolo` | plane | plane | exact | exact | the form | 3 / 2 / 0 |
| `torus_moulding` | plane | plane | exact | exact | the form | 4 / 2 / 0 |
| `scotia` | plane | plane | exact | exact | the form | 9 / 3 / 0 |
| `astragal` | plane | plane | exact | exact | the form | 5 / 2 / 0 |
| `fillet` | plane | plane | exact | exact | the form | 4 / 1 / 0 |
| `cyma_recta` | plane | plane | exact | exact | the form | 6 / 3 / 0 |
| `cyma_reversa` | plane | plane | exact | exact | the form | 7 / 3 / 0 |
| `bead` | plane | plane | exact | exact | the form | 2 / 2 / 0 |
| `arch_portal` | plane | plane | exact | exact | the form | 8 / 2 / 0 |
| `stair_profile` | plane | plane | exact | exact | the form | 12 / 1 / 0 |
| `grate` | plane | plane | exact | exact | the form | 100 / 1 / 0 |
| `truss` | plane | plane | exact | exact | the form | 53 / 1 / 0 |
| `banner` | plane | plane | exact | exact | the form | 5 / 1 / 0 |
| `leaf` | plane | plane | exact | exact | the form | 11 / 9 / 0 |
| `koch_snowflake` | plane | plane | exact | exact | the form | 192 / 1 / 0 |
| `sierpinski_carpet` | plane | plane | exact | exact | the form | 40 / 1 / 0 |
| `line_segment` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `zigzag` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `arc` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `elliptical_arc` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `parabola` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `catenary` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `sine_wave` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `archimedean_spiral` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `logarithmic_spiral` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `involute` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `lemniscate` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `rose_curve` | curve | refused | - | - | refused: `a_curve_has_no_inside` | - |
| `zigzag_band` | plane | plane | exact | exact | the form | 18 / 1 / 0 |
| `elliptical_arc_band` | plane | plane | exact | exact | samples (error estimated) | 34 / 1 / 0 |
| `parabola_band` | plane | plane | exact | exact | samples (error estimated) | 48 / 1 / 0 |
| `catenary_band` | plane | plane | exact | exact | samples (error estimated) | 38 / 1 / 0 |
| `sine_band` | plane | plane | exact | exact | samples (error estimated) | 258 / 1 / 0 |
| `archimedean_spiral_band` | plane | plane | exact | exact | samples (error estimated) | 386 / 1 / 0 |
| `logarithmic_spiral_band` | plane | plane | exact | exact | samples (error estimated) | 386 / 1 / 0 |
| `involute_band` | plane | plane | exact | exact | samples (error estimated) | 248 / 1 / 0 |
| `box` | solid | convex_build | exact | exact | the form | 30 / 1 / 0 |
| `wedge` | solid | convex_build | exact | exact | the form | 23 / 1 / 0 |
| `tetrahedron` | solid | convex_build | exact | exact | the form | 16 / 1 / 0 |
| `octahedron` | solid | convex_build | exact | exact | the form | 32 / 1 / 0 |
| `dodecahedron` | solid | convex_build | exact | exact | the form | 72 / 1 / 0 |
| `icosahedron` | solid | convex_build | exact | exact | the form | 80 / 1 / 0 |
| `tetrahedron_in_sphere` | solid | convex_build | exact | exact | the form | 16 / 1 / 0 |
| `cube_in_sphere` | solid | convex_build | exact | exact | the form | 30 / 1 / 0 |
| `octahedron_in_sphere` | solid | convex_build | exact | exact | the form | 32 / 1 / 0 |
| `dodecahedron_in_sphere` | solid | convex_build | exact | exact | the form | 72 / 1 / 0 |
| `icosahedron_in_sphere` | solid | convex_build | exact | exact | the form | 80 / 1 / 0 |
| `truncated_tetrahedron` | solid | convex_build | exact | exact | the form | 44 / 1 / 0 |
| `cuboctahedron` | solid | convex_build | exact | exact | the form | 62 / 1 / 0 |
| `truncated_cube` | solid | convex_build | exact | exact | the form | 86 / 1 / 0 |
| `truncated_octahedron` | solid | convex_build | exact | exact | the form | 86 / 1 / 0 |
| `rhombicuboctahedron` | solid | convex_build | exact | exact | the form | 122 / 1 / 0 |
| `truncated_cuboctahedron` | solid | convex_build | exact | exact | the form | 170 / 1 / 0 |
| `snub_cube` | solid | convex_build | exact | exact | the form | 158 / 1 / 0 |
| `icosidodecahedron` | solid | convex_build | exact | exact | the form | 152 / 1 / 0 |
| `truncated_dodecahedron` | solid | convex_build | exact | exact | the form | 212 / 1 / 0 |
| `truncated_icosahedron` | solid | convex_build | exact | exact | the form | 212 / 1 / 0 |
| `rhombicosidodecahedron` | solid | convex_build | exact | exact | the form | 302 / 1 / 0 |
| `truncated_icosidodecahedron` | solid | convex_build | exact | exact | the form | 422 / 1 / 0 |
| `snub_dodecahedron` | solid | convex_build | exact | exact | the form | 392 / 1 / 0 |
| `triakis_tetrahedron` | solid | convex_build | exact | exact | the form | 48 / 1 / 0 |
| `rhombic_dodecahedron` | solid | convex_build | exact | exact | the form | 60 / 1 / 0 |
| `triakis_octahedron` | solid | convex_build | exact | exact | the form | 96 / 1 / 0 |
| `tetrakis_hexahedron` | solid | convex_build | exact | exact | the form | 96 / 1 / 0 |
| `deltoidal_icositetrahedron` | solid | convex_build | exact | exact | the form | 120 / 1 / 0 |
| `disdyakis_dodecahedron` | solid | convex_build | exact | exact | the form | 192 / 1 / 0 |
| `pentagonal_icositetrahedron` | solid | convex_build | exact | exact | the form | 144 / 1 / 0 |
| `rhombic_triacontahedron` | solid | convex_build | exact | exact | the form | 150 / 1 / 0 |
| `triakis_icosahedron` | solid | convex_build | exact | exact | the form | 240 / 1 / 0 |
| `pentakis_dodecahedron` | solid | convex_build | exact | exact | the form | 240 / 1 / 0 |
| `deltoidal_hexecontahedron` | solid | convex_build | exact | exact | the form | 300 / 1 / 0 |
| `disdyakis_triacontahedron` | solid | convex_build | exact | exact | the form | 480 / 1 / 0 |
| `pentagonal_hexecontahedron` | solid | convex_build | exact | exact | the form | 360 / 1 / 0 |
| `prism` | solid | slab | exact | exact | the form | 6 / 2 / 0 |
| `antiprism` | solid | convex_build | exact | exact | the form | 62 / 1 / 0 |
| `pyramid` | solid | convex_build | exact | exact | the form | 31 / 1 / 0 |
| `pyramid_frustum` | solid | convex_build | exact | exact | the form | 30 / 1 / 0 |
| `bipyramid` | solid | convex_build | exact | exact | the form | 48 / 1 / 0 |
| `trapezohedron` | solid | convex_build | exact | exact | the form | 60 / 1 / 0 |
| `star_prism` | solid | slab | exact | exact | the form | 10 / 2 / 0 |
| `stella_octangula` | solid | mesh_build | exact | exact | the form | 24 / 73 / 24 |
| `small_stellated_dodecahedron` | solid | mesh_build | exact | exact | the form | 60 / 181 / 60 |
| `sphere` | solid | turned | exact | exact | the form | 2 / 3 / 0 |
| `icosphere` | solid | ball | exact | exact | the form | 0 / 1 / 0 |
| `cube_sphere` | solid | ball | exact | exact | the form | 0 / 1 / 0 |
| `ellipsoid` | solid | turned_stretched | bound | bound | samples (error a bound) | 33 / 2 / 0 |
| `hemisphere` | solid | turned | exact | exact | the form | 3 / 3 / 0 |
| `spherical_cap` | solid | turned | exact | exact | the form | 3 / 3 / 0 |
| `spherical_segment` | solid | turned | exact | exact | the form | 4 / 3 / 0 |
| `spherical_wedge` | solid | turned_part | bound | exact | the form | 2 / 3 / 0 |
| `cylinder` | solid | turned | exact | exact | the form | 4 / 2 / 0 |
| `elliptic_cylinder` | solid | turned_stretched | bound | bound | the form | 4 / 2 / 0 |
| `cylinder_sector` | solid | turned_part | bound | exact | the form | 4 / 2 / 0 |
| `tube` | solid | turned | exact | exact | the form | 4 / 2 / 0 |
| `cone` | solid | turned | exact | exact | the form | 3 / 2 / 0 |
| `frustum` | solid | turned | exact | exact | the form | 4 / 2 / 0 |
| `bicone` | solid | turned | exact | exact | the form | 3 / 2 / 0 |
| `capsule` | solid | turned | exact | exact | the form | 4 / 4 / 0 |
| `torus` | solid | turned | exact | exact | the form | 1 / 3 / 0 |
| `torus_sector` | solid | turned_part | bound | exact | the form | 1 / 3 / 0 |
| `elliptic_torus` | solid | turned | exact | exact | samples (error a bound) | 64 / 2 / 0 |
| `biconvex_lens` | solid | turned | exact | exact | the form | 3 / 4 / 0 |
| `spindle` | solid | turned | exact | exact | the form | 2 / 3 / 0 |
| `barrel` | solid | turned | exact | exact | the form | 4 / 3 / 0 |
| `hourglass` | solid | turned | exact | exact | the form | 4 / 3 / 0 |
| `egg_of_revolution` | solid | turned | exact | exact | the form | 4 / 5 / 0 |
| `teardrop_of_revolution` | solid | turned | exact | exact | the form | 3 / 3 / 0 |
| `paraboloid` | solid | turned | exact | exact | samples (error a bound) | 14 / 2 / 0 |
| `hyperboloid` | solid | turned | exact | exact | samples (error a bound) | 15 / 2 / 0 |
| `superellipsoid` | solid | convex_build | exact | exact | samples (error a bound) | 10112 / 1 / 0 |
| `rounded_box` | solid | rounded_box | exact | exact | the form | 0 / 1 / 0 |
| `dome` | solid | turned | exact | exact | the form | 4 / 4 / 0 |
| `bowl_shell` | solid | turned | exact | exact | the form | 4 / 4 / 0 |
| `helix` | solid | refused | - | - | refused: `field_too_large` | - |
| `torus_knot` | solid | refused | - | - | refused: `field_too_large` | - |
| `mobius_band` | solid | mesh_build | exact | exact | samples (error estimated) | 1024 / 3073 / 1024 |
| `steinmetz_solid` | solid | meeting | bound | exact | the form | 0 / 2 / 0 |
| `round_arrow` | solid | turned | exact | exact | the form | 5 / 2 / 0 |
| `rounded_cylinder` | solid | turned | exact | exact | the form | 6 / 4 / 0 |
| `chamfered_box` | solid | convex_build | exact | exact | the form | 122 / 1 / 0 |
| `stairs` | solid | mesh_build | exact | exact | the form | 44 / 133 / 44 |
| `bell` | solid | turned | exact | exact | the form | 40 / 39 / 0 |
| `bottle` | solid | turned | exact | exact | the form | 14 / 6 / 0 |
| `vase` | solid | turned | exact | exact | the form | 21 / 16 / 0 |
| `baluster` | solid | turned | exact | exact | the form | 24 / 11 / 0 |
| `mushroom` | solid | turned | exact | exact | the form | 5 / 3 / 0 |
| `crystal` | solid | convex_build | exact | exact | the form | 78 / 1 / 0 |
| `gem` | solid | convex_build | exact | exact | the form | 145 / 1 / 0 |
| `chain_link` | solid | wire | exact | exact | the form | 4 / 4 / 0 |
| `tumbler` | solid | turned | exact | exact | the form | 6 / 2 / 0 |
| `beaker` | solid | turned | exact | exact | the form | 6 / 2 / 0 |
| `mug` | solid | turned | exact | exact | the form | 6 / 2 / 0 |
| `cup` | solid | turned | exact | exact | the form | 6 / 2 / 0 |
| `goblet` | solid | turned | exact | exact | the form | 11 / 6 / 0 |
| `bowl` | solid | turned | exact | exact | the form | 8 / 6 / 0 |
| `dish` | solid | turned | exact | exact | the form | 6 / 2 / 0 |
| `jug` | solid | turned | exact | exact | the form | 12 / 10 / 0 |
| `jar` | solid | turned | exact | exact | the form | 12 / 10 / 0 |
| `handle` | solid | mesh_build | exact | exact | samples (error a bound) | 3580 / 10741 / 3580 |
<!-- fields-table: end -->

## The table of every form

Made from the crate; held by `crates/specula-formae/tests/doc_table.rs`.

<!-- formae-table: begin -->
#### plane forms, triangle

| Form | What it is | Parameters |
|---|---|---|
| `triangle_sss` | a triangle by its three sides | `a` m 1 (0.0001..10000), `b` m 1 (0.0001..10000), `c` m 1 (0.0001..10000) |
| `triangle_sas` | a triangle by two sides and the angle between them | `a` m 1 (0.0001..10000), `b` m 1 (0.0001..10000), `angle` deg 60 (1..179) |
| `triangle` | a triangle by its base, its height and where the apex is | `base` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `apex` ratio 0 (-2..2) |

#### plane forms, quadrilateral

| Form | What it is | Parameters |
|---|---|---|
| `rectangle` | a rectangle | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `parallelogram` | a parallelogram by its base, height and bottom-left angle | `base` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `angle` deg 60 (10..170) |
| `rhombus` | a rhombus by its two diagonals | `width` m 1 (0.0001..10000), `height` m 0.6 (0.0001..10000) |
| `kite` | a convex kite: two pairs of equal sides next to each other | `width` m 0.8 (0.0001..10000), `top` m 0.4 (0.0001..10000), `bottom` m 0.8 (0.0001..10000) |
| `dart` | a concave kite (an arrowhead): a tip, two wings and a reflex notch | `width` m 0.8 (0.0001..10000), `length` m 1 (0.0001..10000), `notch` m 0.4 (0.0001..10000) |
| `trapezium` | a quadrilateral with one pair of parallel sides (US: trapezoid) | `bottom` m 1 (0.0001..10000), `top` m 0.6 (0.0001..10000), `height` m 0.6 (0.0001..10000), `lean` ratio 0 (-4..4) |

#### plane forms, polygon

| Form | What it is | Parameters |
|---|---|---|
| `regular_polygon` | a regular polygon, a vertex on +y | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000) |

#### plane forms, star

| Form | What it is | Parameters |
|---|---|---|
| `star` | a star of n points with its tip and notch radii | `points` count 5 (3..100), `outer` m 0.5 (0.0001..10000), `inner` m 0.2 (0.0001..10000) |
| `star_polygon` | the outline of the regular star polygon {n/k} | `points` count 5 (5..100), `step` count 2 (2..49), `radius` m 0.5 (0.0001..10000) |

#### plane forms, symbol

| Form | What it is | Parameters |
|---|---|---|
| `cross` | a plus-shaped cross | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `bar` m 0.3 (0.0001..10000) |
| `saltire` | an X-shaped cross (the plus turned 45 degrees) | `span` m 1 (0.0001..10000), `bar` m 0.25 (0.0001..10000) |
| `arrow` | an arrow pointing along +x: a shaft and a triangular head | `length` m 1 (0.0001..10000), `shaft` m 0.2 (0.0001..10000), `head_length` m 0.35 (0.0001..10000), `head_width` m 0.5 (0.0001..10000) |
| `double_arrow` | an arrow with a head at each end | `length` m 1 (0.0001..10000), `shaft` m 0.2 (0.0001..10000), `head_length` m 0.35 (0.0001..10000), `head_width` m 0.5 (0.0001..10000) |
| `chevron` | a chevron: a V band pointing up, of a thickness measured vertically | `width` m 1 (0.0001..10000), `height` m 0.6 (0.0001..10000), `thickness` m 0.2 (0.0001..10000) |
| `shield` | a heater shield: a straight top and sides, and two arcs meeting at the point | `width` m 1 (0.0001..10000), `height` m 1.2 (0.0001..10000), `curve` ratio 1 (0.5..4) |

#### plane forms, section

| Form | What it is | Parameters |
|---|---|---|
| `l_section` | an L (angle) section | `width` m 0.6 (0.0001..10000), `height` m 1 (0.0001..10000), `thickness` m 0.15 (0.0001..10000) |
| `t_section` | a T section: a flange on top of a web | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `flange` m 0.2 (0.0001..10000), `web` m 0.2 (0.0001..10000) |
| `u_section` | a U (channel) section, open upward | `width` m 1 (0.0001..10000), `height` m 0.8 (0.0001..10000), `thickness` m 0.15 (0.0001..10000) |
| `h_section` | an H (I-beam) section: two flanges joined by a web | `width` m 0.8 (0.0001..10000), `height` m 1 (0.0001..10000), `flange` m 0.15 (0.0001..10000), `web` m 0.15 (0.0001..10000) |
| `z_section` | a Z section: a web with flanges to opposite sides | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `thickness` m 0.15 (0.0001..10000) |

#### plane forms, frame

| Form | What it is | Parameters |
|---|---|---|
| `frame` | a rectangle with a rectangular hole of an even border | `width` m 1 (0.0001..10000), `height` m 0.8 (0.0001..10000), `border` m 0.1 (0.0001..10000) |
| `polygon_ring` | a regular polygon with a similar hole | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `inner` m 0.35 (0.0001..10000) |

#### plane forms, gear

| Form | What it is | Parameters |
|---|---|---|
| `gear` | a spur gear with straight flanks (not an involute profile) | `teeth` count 12 (3..200), `root` m 0.4 (0.0001..10000), `tip` m 0.5 (0.0001..10000), `tooth` ratio 0.5 (0.1..0.9), `land` ratio 0.5 (0.05..1) |

#### plane forms, band

| Form | What it is | Parameters |
|---|---|---|
| `sawtooth_band` | a strip with sawteeth on its top edge (a ramp and a drop) | `length` m 2 (0.0001..10000), `base` m 0.1 (0.0001..10000), `height` m 0.2 (0.0001..10000), `teeth` count 8 (1..1000) |
| `battlement_band` | a wall with merlons on its top edge, one at each end | `length` m 2 (0.0001..10000), `base` m 0.3 (0.0001..10000), `height` m 0.2 (0.0001..10000), `merlons` count 5 (2..200), `merlon` ratio 0.5 (0.1..0.9) |

#### plane forms, circle

| Form | What it is | Parameters |
|---|---|---|
| `circle` | a circle | `radius` m 0.5 (0.0001..10000) |
| `semicircle` | a half disc, flat side down | `radius` m 0.5 (0.0001..10000) |
| `sector` | a circular sector (a pie slice), from +x counter-clockwise | `radius` m 0.5 (0.0001..10000), `angle` deg 60 (1..359) |
| `circular_segment` | the part of a disc cut off by a chord | `radius` m 0.5 (0.0001..10000), `angle` deg 60 (1..359) |
| `annulus` | a disc with a round hole (a ring) | `radius` m 0.5 (0.0001..10000), `inner` m 0.3 (0.0001..10000) |
| `annular_sector` | a sector of a ring (a thick arc) | `radius` m 0.5 (0.0001..10000), `inner` m 0.3 (0.0001..10000), `angle` deg 90 (1..359) |
| `lune` | a crescent: a disc less an overlapping disc | `radius` m 0.5 (0.0001..10000), `cut` m 0.45 (0.0001..10000), `offset` m 0.25 (0.0001..10000) |
| `lens` | the common part of two equal discs | `radius` m 0.5 (0.0001..10000), `separation` ratio 1 (0.05..1.95) |
| `stadium` | a rectangle with half discs on its ends (the plane capsule) | `length` m 1 (0.0001..10000), `radius` m 0.25 (0.0001..10000) |
| `rounded_rectangle` | a rectangle with corners of a true radius | `width` m 1 (0.0001..10000), `height` m 0.6 (0.0001..10000), `radius` m 0.1 (0.0001..10000) |

#### plane forms, oval

| Form | What it is | Parameters |
|---|---|---|
| `ellipse` | an ellipse | `rx` m 0.6 (0.0001..10000), `ry` m 0.35 (0.0001..10000) |
| `superellipse` | a superellipse (Lamé curve) | `rx` m 0.5 (0.0001..10000), `ry` m 0.5 (0.0001..10000), `exponent` ratio 4 (0.25..20) |
| `moss_egg` | Moss's egg: four arcs of circles (a half circle, two of twice its radius, a small cap) | `radius` m 0.5 (0.0001..10000) |
| `oval` | the four-centre oval of the drafting construction (arcs of two radii) | `width` m 1 (0.0001..10000), `height` m 0.6 (0.0001..10000) |
| `ovoid` | an egg of two half ellipses on one widest line | `width` m 0.8 (0.0001..10000), `top` m 0.6 (0.0001..10000), `bottom` m 0.4 (0.0001..10000) |
| `teardrop` | a disc drawn out to a point by two tangent lines | `radius` m 0.3 (0.0001..10000), `length` m 0.8 (0.0001..10000) |
| `heart` | the classic heart curve (x = 16 sin³t, y = 13 cos t − 5 cos 2t − 2 cos 3t − cos 4t) | `width` m 1 (0.0001..10000) |

#### plane forms, arch

| Form | What it is | Parameters |
|---|---|---|
| `round_arch` | a round arch's opening: legs and a half circle | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `pointed_arch` | a pointed (gothic) arch's opening: two arcs meeting at the apex | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `radius` ratio 1 (0.5..3) |
| `horseshoe_arch` | a horseshoe arch's opening: an arc past the half circle, wider than its legs | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `bulge` deg 30 (0..60) |
| `ogee_arch` | an ogee arch's opening: convex then concave arcs meeting at a point | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `radius` ratio 0.4 (0.25..2) |

#### plane forms, tracery

| Form | What it is | Parameters |
|---|---|---|
| `keyhole` | a keyhole: a round head over a straight slot | `radius` m 0.25 (0.0001..10000), `slot` m 0.2 (0.0001..10000), `length` m 0.6 (0.0001..10000) |
| `reuleaux_polygon` | a Reuleaux polygon: a figure of constant width from arcs about opposite vertices | `sides` count 3 (3..15), `width` m 1 (0.0001..10000) |
| `foil` | an n-foil: overlapping round lobes about a filled middle | `lobes` count 4 (3..12), `radius` m 0.3 (0.0001..10000), `lobe` ratio 0.9 (0.2..1) |
| `flower` | a flower of rounded petals with sharp valleys (r = R (c + (1 − c)/cos(nθ/2)/)) | `petals` count 6 (3..24), `radius` m 0.5 (0.0001..10000), `inner` ratio 0.4 (0.05..0.95) |

#### plane forms, roulette

| Form | What it is | Parameters |
|---|---|---|
| `limacon` | the limaçon of Pascal, r = b (1 + k cos θ); past k = 1 its outer loop alone | `radius` m 0.3 (0.0001..10000), `ratio` ratio 0.6 (0..4) |
| `epicycloid` | the curve a point of a circle traces rolling round the outside of another | `cusps` count 3 (1..24), `radius` m 0.1 (0.0001..10000) |
| `hypocycloid` | the curve a point of a circle traces rolling round the inside of another | `cusps` count 4 (3..24), `radius` m 0.125 (0.0001..10000) |
| `superformula` | Gielis's superformula, a polar curve (closed and simple wherever it is accepted) | `m` count 6 (0..40), `n1` ratio 1 (0.5..20), `n2` ratio 7 (0.5..20), `n3` ratio 8 (0.5..20), `a` ratio 1 (0.25..4), `b` ratio 1 (0.25..4), `scale` m 0.5 (0.0001..10000) |

#### plane forms, moulding

| Form | What it is | Parameters |
|---|---|---|
| `cavetto` | a cove moulding (Gibbs's): a flat at its foot, then an arc leaving upright and curving out to the full projection at its top, its centre level with the foot (back on x = 0, bed on y = 0) | `width` m 0.1 (0.0001..10000), `height` m 0.11832159566199232 (0.0001..10000), `fillet` m 0.01 (0.0001..10000) |
| `ovolo` | a quarter-round moulding (Gibbs's, less than a quarter when taller than wide): an arc from the back's foot out to the full projection at its top, its centre on its upper line | `width` m 0.08 (0.0001..10000), `height` m 0.1 (0.0001..10000) |
| `torus_moulding` | a torus (Gibbs's): a half round its height across, on a block from the back (a bead when the block is nothing) | `width` m 0.05 (0.0001..10000), `height` m 0.05 (0.0001..10000) |
| `scotia` | a scotia (Gibbs's two-centre hollow of a column's base) between a lower fillet and a narrower upper one | `width` m 0.06 (0.0001..10000), `height` m 0.05 (0.0001..10000), `fillet` m 0.005 (0.0001..10000) |
| `astragal` | an astragal (Gibbs's): a fillet a third of its height and on it a half round of the other two thirds, projecting as much as it is high | `width` m 0.03 (0.0001..10000), `height` m 0.03 (0.0001..10000) |
| `fillet` | a fillet (a listel): a plain flat band between mouldings | `width` m 0.02 (0.0001..10000), `height` m 0.01 (0.0001..10000) |
| `cyma_recta` | an ogee moulding (Gibbs's construction): an S of two equal arcs, convex below and concave above, each turning arc_angle; level at its ends at the defaults (Ware's definition) | `width` m 0.1 (0.0001..10000), `height` m 0.06196152422706632 (0.0001..10000), `fillet` m 0.01 (0.0001..10000), `arc_angle` deg 60 (2..178) |
| `cyma_reversa` | a reverse ogee moulding (Gibbs's construction): an S of two equal arcs, concave below and convex above, each turning arc_angle; upright at its ends at the defaults (Ware's definition) | `width` m 0.3 (0.0001..10000), `height` m 0.5303332099679083 (0.0001..10000), `fillet` m 0.04 (0.0001..10000), `arc_angle` deg 60 (2..178) |
| `bead` | a bead moulding's profile: a half disc whose flat side is the back (back on x = 0, bed on y = 0, bulging toward +x); raised as a slab as long as the run, or swept along a wall, it is the moulding | `radius` m 0.02 (0.0001..10000) |

#### plane forms, arch

| Form | What it is | Parameters |
|---|---|---|
| `arch_portal` | a wall with a round-arched opening from its floor (a doorway or a gate's wall) | `width` m 2 (0.0001..10000), `height` m 3 (0.0001..10000), `opening` m 1 (0.0001..10000), `spring` m 1.6 (0.0001..10000) |

#### plane forms, stair

| Form | What it is | Parameters |
|---|---|---|
| `stair_profile` | the side of a flight of steps rising along +x, down to the floor | `steps` count 5 (1..100), `rise` m 0.18 (0.0001..10000), `run` m 0.28 (0.0001..10000) |

#### plane forms, frame

| Form | What it is | Parameters |
|---|---|---|
| `grate` | a panel with a grid of rectangular holes (a grille, a vent, a window's bars) | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `columns` count 4 (1..8), `rows` count 4 (1..8), `bar` m 0.05 (0.0001..10000) |
| `truss` | a Warren truss panel: chords, end posts and diagonals of one width, with triangular holes | `length` m 4 (0.0001..10000), `height` m 0.6 (0.0001..10000), `bays` count 4 (1..100), `bar` m 0.05 (0.0001..10000) |

#### plane forms, symbol

| Form | What it is | Parameters |
|---|---|---|
| `banner` | a swallowtail banner: a rectangle with a V cut into its fly end | `length` m 1 (0.0001..10000), `height` m 0.6 (0.0001..10000), `notch` m 0.25 (0.0001..10000) |

#### plane forms, leaf

| Form | What it is | Parameters |
|---|---|---|
| `leaf` | a leaf on its stalk: a blade rounded at its base and drawn out to a point at its tip, widest where asked (arcs only) | `length` m 0.1 (0.0001..10000), `width_ratio` ratio 0.5 (0.1..0.9), `widest_ratio` ratio 0.38 (0.15..0.6), `stalk` m 0.02 (0.0001..10000) |

#### plane forms, fractal

| Form | What it is | Parameters |
|---|---|---|
| `koch_snowflake` | the Koch snowflake to a depth: each side of a triangle replaced by four, again and again | `side` m 1 (0.0001..10000), `depth` count 3 (0..5) |
| `sierpinski_carpet` | the Sierpinski carpet to a depth: a square with its middle ninth taken out, and each of the eight left the same | `size` m 1 (0.0001..10000), `depth` count 2 (1..3) |

#### curve forms, line

| Form | What it is | Parameters |
|---|---|---|
| `line_segment` | a straight segment along x | `length` m 1 (0.0001..10000) |
| `zigzag` | a zigzag polyline along x | `length` m 1 (0.0001..10000), `height` m 0.2 (0.0001..10000), `teeth` count 4 (1..1000) |

#### curve forms, arc

| Form | What it is | Parameters |
|---|---|---|
| `arc` | a circular arc from +x counter-clockwise | `radius` m 0.5 (0.0001..10000), `angle` deg 90 (1..359) |
| `elliptical_arc` | an arc of an ellipse, by polar angle from +x | `rx` m 0.6 (0.0001..10000), `ry` m 0.35 (0.0001..10000), `angle` deg 90 (1..359) |
| `parabola` | an arc of the parabola y = c x², its vertex at the origin | `width` m 1 (0.0001..10000), `height` m 0.5 (0.0001..10000) |
| `catenary` | a hanging chain, y = a (cosh(x / a) − 1) | `width` m 1 (0.0001..10000), `a` m 0.5 (0.0001..10000) |
| `sine_wave` | a sine wave along x | `length` m 2 (0.0001..10000), `amplitude` m 0.2 (0.0001..10000), `cycles` ratio 2 (0.25..100), `phase` deg 0 (-360..360) |

#### curve forms, spiral

| Form | What it is | Parameters |
|---|---|---|
| `archimedean_spiral` | the spiral r = start + pitch θ / 2π | `start` m 0.05 (0..10000), `pitch` m 0.1 (0.0001..10000), `turns` ratio 3 (0.25..50) |
| `logarithmic_spiral` | the spiral whose radius grows by a ratio each turn | `start` m 0.05 (0.0001..10000), `growth` ratio 1.5 (1.01..100), `turns` ratio 3 (0.25..20) |
| `involute` | the involute of a circle: the path of a string's end unwound from it | `radius` m 0.1 (0.0001..10000), `turns` ratio 2 (0.1..20) |

#### curve forms, loop

| Form | What it is | Parameters |
|---|---|---|
| `lemniscate` | the lemniscate of Bernoulli, a figure eight crossing itself at the origin | `radius` m 0.5 (0.0001..10000) |
| `rose_curve` | the rose r = R cos(kθ), every petal through the pole | `k` count 3 (1..24), `radius` m 0.5 (0.0001..10000) |

#### plane forms, band

| Form | What it is | Parameters |
|---|---|---|
| `zigzag_band` | a zigzag given a vertical thickness | `length` m 1 (0.0001..10000), `height` m 0.2 (0.0001..10000), `teeth` count 4 (1..1000), `thickness` m 0.05 (0.0001..10000) |
| `elliptical_arc_band` | an elliptical arc given a width: between two nested ellipses, by polar angle | `rx` m 0.6 (0.0001..10000), `ry` m 0.35 (0.0001..10000), `angle` deg 90 (1..359), `width` m 0.05 (0.0001..10000) |
| `parabola_band` | a parabola given a vertical thickness | `width` m 1 (0.0001..10000), `height` m 0.5 (0.0001..10000), `thickness` m 0.05 (0.0001..10000) |
| `catenary_band` | a catenary given a vertical thickness | `width` m 1 (0.0001..10000), `a` m 0.5 (0.0001..10000), `thickness` m 0.05 (0.0001..10000) |
| `sine_band` | a sine wave given a vertical thickness | `length` m 2 (0.0001..10000), `amplitude` m 0.2 (0.0001..10000), `cycles` ratio 2 (0.25..100), `phase` deg 0 (-360..360), `thickness` m 0.05 (0.0001..10000) |
| `archimedean_spiral_band` | an Archimedean spiral given a width along the radius | `start` m 0.05 (0..10000), `pitch` m 0.1 (0.0001..10000), `turns` ratio 3 (0.25..50), `width` m 0.04 (0.0001..10000) |
| `logarithmic_spiral_band` | a logarithmic spiral given a width along the radius, as a share of it | `start` m 0.05 (0.0001..10000), `growth` ratio 1.5 (1.01..100), `turns` ratio 3 (0.25..20), `width` ratio 0.2 (0.001..1.9) |
| `involute_band` | an involute given a true width, from where its curvature allows | `radius` m 0.1 (0.0001..10000), `turns` ratio 2 (0.1..20), `width` m 0.05 (0.0001..10000) |

#### solid forms, block

| Form | What it is | Parameters |
|---|---|---|
| `box` | a rectangular box (a cuboid) | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `depth` m 1 (0.0001..10000) |
| `wedge` | a ramp: a box cut along a diagonal, rising to the high end at +x | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `depth` m 1 (0.0001..10000) |

#### solid forms, platonic

| Form | What it is | Parameters |
|---|---|---|
| `tetrahedron` | the regular tetrahedron, by its edge | `edge` m 1 (0.0001..10000) |
| `octahedron` | the regular octahedron, by its edge | `edge` m 1 (0.0001..10000) |
| `dodecahedron` | the regular dodecahedron, by its edge | `edge` m 1 (0.0001..10000) |
| `icosahedron` | the regular icosahedron, by its edge | `edge` m 1 (0.0001..10000) |
| `tetrahedron_in_sphere` | the regular tetrahedron, by the radius of the sphere through its points | `radius` m 1 (0.0001..10000) |
| `cube_in_sphere` | the cube, by the radius of the sphere through its corners | `radius` m 1 (0.0001..10000) |
| `octahedron_in_sphere` | the regular octahedron, by the radius of the sphere through its points | `radius` m 1 (0.0001..10000) |
| `dodecahedron_in_sphere` | the regular dodecahedron, by the radius of the sphere through its points | `radius` m 1 (0.0001..10000) |
| `icosahedron_in_sphere` | the regular icosahedron, by the radius of the sphere through its points | `radius` m 1 (0.0001..10000) |

#### solid forms, archimedean

| Form | What it is | Parameters |
|---|---|---|
| `truncated_tetrahedron` | the truncated tetrahedron: 4 triangles, 4 hexagons | `edge` m 1 (0.0001..10000) |
| `cuboctahedron` | the cuboctahedron: 8 triangles, 6 squares | `edge` m 1 (0.0001..10000) |
| `truncated_cube` | the truncated cube: 8 triangles, 6 octagons | `edge` m 1 (0.0001..10000) |
| `truncated_octahedron` | the truncated octahedron: 6 squares, 8 hexagons | `edge` m 1 (0.0001..10000) |
| `rhombicuboctahedron` | the (small) rhombicuboctahedron: 8 triangles, 18 squares | `edge` m 1 (0.0001..10000) |
| `truncated_cuboctahedron` | the truncated cuboctahedron (great rhombicuboctahedron): 12 squares, 8 hexagons, 6 octagons | `edge` m 1 (0.0001..10000) |
| `snub_cube` | the snub cube: 32 triangles, 6 squares (this hand of the two) | `edge` m 1 (0.0001..10000) |
| `icosidodecahedron` | the icosidodecahedron: 20 triangles, 12 pentagons | `edge` m 1 (0.0001..10000) |
| `truncated_dodecahedron` | the truncated dodecahedron: 20 triangles, 12 decagons | `edge` m 1 (0.0001..10000) |
| `truncated_icosahedron` | the truncated icosahedron (a football's pattern): 12 pentagons, 20 hexagons | `edge` m 1 (0.0001..10000) |
| `rhombicosidodecahedron` | the (small) rhombicosidodecahedron: 20 triangles, 30 squares, 12 pentagons | `edge` m 1 (0.0001..10000) |
| `truncated_icosidodecahedron` | the truncated icosidodecahedron (great rhombicosidodecahedron): 30 squares, 20 hexagons, 12 decagons | `edge` m 1 (0.0001..10000) |
| `snub_dodecahedron` | the snub dodecahedron: 80 triangles, 12 pentagons (this hand of the two) | `edge` m 1 (0.0001..10000) |

#### solid forms, catalan

| Form | What it is | Parameters |
|---|---|---|
| `triakis_tetrahedron` | the triakis tetrahedron: 12 isosceles triangles (the truncated tetrahedron's dual) | `radius` m 1 (0.0001..10000) |
| `rhombic_dodecahedron` | the rhombic dodecahedron: 12 rhombi (the cuboctahedron's dual) | `radius` m 1 (0.0001..10000) |
| `triakis_octahedron` | the triakis octahedron: 24 isosceles triangles (the truncated cube's dual) | `radius` m 1 (0.0001..10000) |
| `tetrakis_hexahedron` | the tetrakis hexahedron: 24 isosceles triangles (the truncated octahedron's dual) | `radius` m 1 (0.0001..10000) |
| `deltoidal_icositetrahedron` | the deltoidal icositetrahedron: 24 kites (the rhombicuboctahedron's dual) | `radius` m 1 (0.0001..10000) |
| `disdyakis_dodecahedron` | the disdyakis dodecahedron: 48 scalene triangles (the truncated cuboctahedron's dual) | `radius` m 1 (0.0001..10000) |
| `pentagonal_icositetrahedron` | the pentagonal icositetrahedron: 24 irregular pentagons (the snub cube's dual) | `radius` m 1 (0.0001..10000) |
| `rhombic_triacontahedron` | the rhombic triacontahedron: 30 golden rhombi (the icosidodecahedron's dual) | `radius` m 1 (0.0001..10000) |
| `triakis_icosahedron` | the triakis icosahedron: 60 isosceles triangles (the truncated dodecahedron's dual) | `radius` m 1 (0.0001..10000) |
| `pentakis_dodecahedron` | the pentakis dodecahedron: 60 isosceles triangles (the truncated icosahedron's dual) | `radius` m 1 (0.0001..10000) |
| `deltoidal_hexecontahedron` | the deltoidal hexecontahedron: 60 kites (the rhombicosidodecahedron's dual) | `radius` m 1 (0.0001..10000) |
| `disdyakis_triacontahedron` | the disdyakis triacontahedron: 120 scalene triangles (the truncated icosidodecahedron's dual) | `radius` m 1 (0.0001..10000) |
| `pentagonal_hexecontahedron` | the pentagonal hexecontahedron: 60 irregular pentagons (the snub dodecahedron's dual) | `radius` m 1 (0.0001..10000) |

#### solid forms, prismatoid

| Form | What it is | Parameters |
|---|---|---|
| `prism` | a right prism on a regular polygon (a vertex on −z) | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `antiprism` | a regular antiprism: two regular polygons, the top turned half a side, joined by triangles | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `pyramid` | a right pyramid on a regular polygon | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `pyramid_frustum` | a right pyramid's frustum: a regular polygon below, a smaller one above | `sides` count 4 (3..256), `radius` m 0.5 (0.0001..10000), `top` m 0.25 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `bipyramid` | two right pyramids base to base (a dipyramid), standing on a tip | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `trapezohedron` | a trapezohedron: 2n kites about two tips (the antiprism's dual; d10 at five), standing on a tip | `sides` count 6 (3..256), `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `star_prism` | a prism on a star of n points | `points` count 5 (3..100), `outer` m 0.5 (0.0001..10000), `inner` m 0.2 (0.0001..10000), `height` m 0.2 (0.0001..10000) |

#### solid forms, stellated

| Form | What it is | Parameters |
|---|---|---|
| `stella_octangula` | the stella octangula's outer surface: a regular tetrahedron raised on each face of an octahedron (two tetrahedra through each other) | `edge` m 1 (0.0001..10000) |
| `small_stellated_dodecahedron` | the small stellated dodecahedron's outer surface: a pentagonal pyramid of golden triangles on each face of a dodecahedron of this edge | `edge` m 1 (0.0001..10000) |

#### solid forms, sphere

| Form | What it is | Parameters |
|---|---|---|
| `sphere` | a sphere of latitudes and longitudes (rings of points at equal angles from pole to pole) | `radius` m 0.5 (0.0001..10000) |
| `icosphere` | a geodesic sphere: an icosahedron's faces cut into triangles and pushed out to the sphere (points spread nearly evenly) | `radius` m 0.5 (0.0001..10000) |
| `cube_sphere` | a cube's faces cut at equal angles and pushed out to the sphere (an equiangular cube-sphere) | `radius` m 0.5 (0.0001..10000) |
| `ellipsoid` | an ellipsoid of three semi-axes (an elliptic profile turned on an ellipse: latitudes and longitudes, cut at the equator and the axes) | `rx` m 0.6 (0.0001..10000), `ry` m 0.4 (0.0001..10000), `rz` m 0.5 (0.0001..10000) |
| `hemisphere` | half a ball, flat side down | `radius` m 0.5 (0.0001..10000) |
| `spherical_cap` | the part of a ball cut off by a plane, flat side down | `radius` m 0.5 (0.0001..10000), `height` m 0.25 (0.0001..10000) |
| `spherical_segment` | a zone: the part of a ball between two parallel planes | `radius` m 0.5 (0.0001..10000), `from` ratio -0.5 (-0.999..0.999), `to` ratio 0.5 (-0.999..0.999) |
| `spherical_wedge` | a wedge of a ball between two half planes through its axis (Y) | `radius` m 0.5 (0.0001..10000), `angle` deg 90 (1..359) |

#### solid forms, cylinder

| Form | What it is | Parameters |
|---|---|---|
| `cylinder` | a right circular cylinder | `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `elliptic_cylinder` | a right cylinder on an ellipse | `rx` m 0.6 (0.0001..10000), `rz` m 0.4 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `cylinder_sector` | a sector of a cylinder between two half planes through its axis (Y) | `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000), `angle` deg 90 (1..359) |
| `tube` | a hollow cylinder (a pipe; a washer when short) | `radius` m 0.5 (0.0001..10000), `inner` m 0.4 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `cone` | a right circular cone | `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `frustum` | a truncated cone: a cone with its tip cut off | `radius` m 0.5 (0.0001..10000), `top` m 0.25 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `bicone` | two cones base to base, standing on a tip | `radius` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `capsule` | a cylinder with half balls on its ends (the solid pill) | `radius` m 0.25 (0.0001..10000), `length` m 0.5 (0.0001..10000) |

#### solid forms, torus

| Form | What it is | Parameters |
|---|---|---|
| `torus` | a ring torus: a circle turned about an axis in its plane | `radius` m 0.5 (0.0001..10000), `tube` m 0.15 (0.0001..10000) |
| `torus_sector` | a bend of a torus between two half planes through its axis (a pipe elbow), capped | `radius` m 0.5 (0.0001..10000), `tube` m 0.15 (0.0001..10000), `angle` deg 90 (1..359) |
| `elliptic_torus` | a torus whose tube is an ellipse | `radius` m 0.5 (0.0001..10000), `width` m 0.15 (0.0001..10000), `height` m 0.25 (0.0001..10000) |

#### solid forms, revolution

| Form | What it is | Parameters |
|---|---|---|
| `biconvex_lens` | a lens of two equal spherical caps, rim to rim | `radius` m 0.5 (0.0001..10000), `thickness` m 0.2 (0.0001..10000) |
| `spindle` | a spindle (a lemon): a circle's arc turned about its chord | `radius` m 0.3 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `barrel` | a barrel: flat ends, its side an arc bulging out | `radius` m 0.4 (0.0001..10000), `bulge` m 0.5 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `hourglass` | an hourglass: flat ends, its side an arc drawn in to a waist | `radius` m 0.5 (0.0001..10000), `waist` m 0.2 (0.0001..10000), `height` m 1 (0.0001..10000) |
| `egg_of_revolution` | Moss's egg turned about its axis (arcs of circles) | `radius` m 0.5 (0.0001..10000) |
| `teardrop_of_revolution` | the plane teardrop turned about its axis: a ball drawn out to a point | `radius` m 0.3 (0.0001..10000), `length` m 0.8 (0.0001..10000) |
| `paraboloid` | a paraboloid, its bowl filled and capped flat | `radius` m 0.5 (0.0001..10000), `height` m 0.5 (0.0001..10000) |
| `hyperboloid` | a hyperboloid of one sheet, capped flat at both ends (a cooling tower) | `radius` m 0.5 (0.0001..10000), `waist` m 0.3 (0.0001..10000), `height` m 1 (0.0001..10000) |

#### solid forms, rounded

| Form | What it is | Parameters |
|---|---|---|
| `superellipsoid` | a superellipsoid, /x/a/^n + /y/b/^n + /z/c/^n = 1 (a rounded cube by its exponent): a superellipse profile turned on a superellipse | `rx` m 0.5 (0.0001..10000), `ry` m 0.5 (0.0001..10000), `rz` m 0.5 (0.0001..10000), `exponent` ratio 4 (1.5..32) |
| `rounded_box` | a box with edges and corners of a true radius (quarter cylinders and eighth balls) | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `depth` m 1 (0.0001..10000), `radius` m 0.1 (0.0001..10000) |

#### solid forms, shell

| Form | What it is | Parameters |
|---|---|---|
| `dome` | a hemispherical shell, rim down | `radius` m 0.5 (0.0001..10000), `thickness` m 0.05 (0.0001..10000) |
| `bowl_shell` | a hemispherical shell, rim up (the pottery guide's vessel is `bowl`) | `radius` m 0.5 (0.0001..10000), `thickness` m 0.05 (0.0001..10000) |

#### solid forms, sweep

| Form | What it is | Parameters |
|---|---|---|
| `helix` | a round wire wound in a helix about Y (a spring), its ends cut square | `radius` m 0.3 (0.0001..10000), `wire` m 0.03 (0.0001..10000), `pitch` m 0.15 (0.0001..10000), `coils` ratio 5 (0.25..50) |
| `torus_knot` | a round wire along the (p, q) torus knot: p times about the axis, q times through the hole | `radius` m 0.5 (0.0001..10000), `tube` m 0.2 (0.0001..10000), `wire` m 0.05 (0.0001..10000), `p` count 2 (2..16), `q` count 3 (1..16) |
| `mobius_band` | a Möbius band with a thickness: a rectangle swept round a circle turning half a turn | `radius` m 0.5 (0.0001..10000), `width` m 0.2 (0.0001..10000), `thickness` m 0.02 (0.0001..10000) |

#### solid forms, compound

| Form | What it is | Parameters |
|---|---|---|
| `steinmetz_solid` | the bicylinder: where two cylinders of one radius, along x and along z, cross | `radius` m 0.5 (0.0001..10000) |
| `round_arrow` | an arrow as one solid of revolution along +Y: a shaft and a conical head | `shaft` m 0.05 (0.0001..10000), `length` m 0.8 (0.0001..10000), `head` m 0.12 (0.0001..10000), `head_length` m 0.25 (0.0001..10000) |

#### solid forms, cylinder

| Form | What it is | Parameters |
|---|---|---|
| `rounded_cylinder` | a cylinder with its two rims rounded to a true radius (a puck, a coin, a button, a cushion) | `radius` m 0.5 (0.0001..10000), `height` m 0.2 (0.0001..10000), `fillet` m 0.05 (0.0001..10000) |

#### solid forms, block

| Form | What it is | Parameters |
|---|---|---|
| `chamfered_box` | a box with every edge cut at 45 degrees and a triangle at each corner (the bevelled cube of modelling tools) | `width` m 1 (0.0001..10000), `height` m 1 (0.0001..10000), `depth` m 1 (0.0001..10000), `chamfer` m 0.1 (0.0001..10000) |

#### solid forms, stair

| Form | What it is | Parameters |
|---|---|---|
| `stairs` | a straight flight of steps rising along +x, solid down to the floor | `steps` count 5 (1..100), `rise` m 0.18 (0.0001..10000), `run` m 0.28 (0.0001..10000), `width` m 1 (0.0001..10000) |

#### solid forms, vessel

| Form | What it is | Parameters |
|---|---|---|
| `bell` | a tower bell on Grimthorpe's construction: the inside a quarter ellipse from the lip to the shoulder, the outside a lip arc, a thick sound bow and a second ellipse up the waist, a crown arc about the mouth's middle; hollow, open below | `diameter` m 1 (0.0001..10000), `sweep_ratio` ratio 0.5833333333333334 (0.3..1.4), `shoulder_diameter_ratio` ratio 0.5 (0.15..0.85), `crown_ratio` ratio 0.7083333333333334 (0.45..2.5), `sound_bow_ratio` ratio 0.07692307692307693 (0.02..0.15), `waist_thickness_ratio` ratio 0.02564102564102564 (0.005..0.08) |
| `bottle` | a hollow bottle open at the mouth: a straight body, a shoulder curving in to the neck (an S, smooth at both ends), a neck and a lip ring; its wall one thickness | `radius` m 0.038 (0.0001..10000), `height_ratio` ratio 8 (3..30), `neck_ratio` ratio 0.36 (0.1..0.9), `neck_length_ratio` ratio 0.28 (0.05..0.6), `shoulder_ratio` ratio 1.6 (1..10), `wall` m 0.003 (0.0001..10000) |
| `vase` | a hollow vase open at the mouth: a foot, a waist, a belly, a neck and a lip flaring out, every join smooth; its wall one thickness down to a floor at the waist | `radius` m 0.12 (0.0001..10000), `height_ratio` ratio 3 (1.5..8), `foot_ratio` ratio 0.6 (0.2..0.98), `waist_ratio` ratio 0.6 (0.1..0.95), `neck_ratio` ratio 0.4 (0.1..0.95), `mouth_ratio` ratio 1.5 (1.05..4), `wall` m 0.006 (0.0001..10000) |

#### solid forms, lathe

| Form | What it is | Parameters |
|---|---|---|
| `baluster` | a turned baluster (a balustrade's post, a table's leg) on Gibbs's bands or Ware's: a plinth, a torus, a scotia and an astragal, a full belly low down, the neck, a collar, an ovolo and the cap's block | `height` m 0.7 (0.0001..10000), `breadth_ratio` ratio 0.25 (0.1..0.45), `neck_ratio` ratio 0.5 (0.2..0.8), `pattern` count 1 (1..2) |
| `mushroom` | a mushroom: a stem under a spherical cap | `stem` m 0.02 (0.0001..10000), `stem_height` m 0.06 (0.0001..10000), `cap` m 0.06 (0.0001..10000), `cap_height` m 0.04 (0.0001..10000) |

#### solid forms, crystal

| Form | What it is | Parameters |
|---|---|---|
| `crystal` | a crystal: a prism on a regular polygon with a pyramid on its top and, if asked, under its foot | `sides` count 6 (3..64), `radius` m 0.1 (0.0001..10000), `height` m 0.3 (0.0001..10000), `tip` m 0.1 (0.0001..10000), `foot` m 0.05 (0..10000) |
| `gem` | a cut stone: a flat table, a crown of triangles, an upright girdle band (or a knife edge) and a pointed pavilion, every facet flat | `sides` count 8 (3..64), `radius` m 0.05 (0.0001..10000), `table_ratio` ratio 0.55 (0.1..0.95), `crown` m 0.016 (0.0001..10000), `girdle` m 0.0015 (0..10000), `pavilion` m 0.043 (0.0001..10000) |

#### solid forms, torus

| Form | What it is | Parameters |
|---|---|---|
| `chain_link` | a chain link: a round wire along a stadium (two half tori and two cylinders), lying flat | `radius` m 0.03 (0.0001..10000), `length` m 0.04 (0.0001..10000), `wire` m 0.008 (0.0001..10000) |

#### solid forms, vessel

| Form | What it is | Parameters |
|---|---|---|
| `tumbler` | a tumbler: a drinking vessel with no handle, taller than wide (the Met's median 1.21), cylindrical or a little flared, a flat floor; hollow, its wall one thickness | `diameter` m 0.075 (0.0001..10000), `height_ratio` ratio 1.21 (1..10), `base_ratio` ratio 0.8 (0.05..1), `wall` m 0.003 (0.0001..10000), `floor` m 0.006 (0.0001..10000), `profile` count 3 (1..3) |
| `beaker` | a beaker: a drinking vessel with no handle, taller than its greatest diameter (MPRG 6.1; the Met's median 1.27); any of the guide's seven profiles, waisted by profile, on a pedestal by pedestal_ratio; hollow, its wall one thickness | `diameter` m 0.08 (0.0001..10000), `height_ratio` ratio 1.27 (1..10), `rim_ratio` ratio 1 (0.05..1), `base_ratio` ratio 0.75 (0.05..1), `wall` m 0.003 (0.0001..10000), `floor` m 0.005 (0.0001..10000), `profile` count 3 (1..7), `turn_ratio` ratio 0.5 (0.02..0.98), `waist_ratio` ratio 0.7 (0.05..1), `pedestal_ratio` ratio 0 (0..0.6) |
| `mug` | a mug: taller than its rim, base and greatest diameter (MPRG 6.3; the Met's median 1.25), one or two loop handles, the top just below the rim; the body and each handle are parts of their own (part) | `diameter` m 0.08 (0.0001..10000), `height_ratio` ratio 1.25 (1..10), `rim_ratio` ratio 1 (0.05..1), `base_ratio` ratio 1 (0.05..1), `wall` m 0.004 (0.0001..10000), `floor` m 0.006 (0.0001..10000), `profile` count 1 (1..9), `turn_ratio` ratio 0.5 (0.02..0.98), `neck_ratio` ratio 0.8 (0.05..0.98), `neck_height_ratio` ratio 0.3 (0.02..0.6), `rim_angle` deg 10 (-60..60), `handles` count 1 (1..2), `part` count 0 (0..2), `finger_room` m 0.025 (0.0001..10000), `handle_thickness` m 0.007 (0.0001..10000), `handle_shape` count 1 (1..2) |
| `cup` | a cup: its rim wider than its base and its height (MPRG 6.2), flared, rounded or carinated, one or two loop handles; the body and each handle are parts of their own (part) | `diameter` m 0.1 (0.0001..10000), `height_ratio` ratio 0.6 (0.41..1), `rim_ratio` ratio 1 (0.6..1), `base_ratio` ratio 0.5 (0.05..1), `wall` m 0.003 (0.0001..10000), `floor` m 0.005 (0.0001..10000), `profile` count 3 (3..9), `turn_ratio` ratio 0.5 (0.02..0.98), `neck_ratio` ratio 0.85 (0.05..0.98), `neck_height_ratio` ratio 0.3 (0.02..0.6), `rim_angle` deg 15 (-60..60), `handles` count 1 (1..2), `part` count 0 (0..2), `finger_room` m 0.019 (0.0001..10000), `handle_thickness` m 0.006 (0.0001..10000), `handle_shape` count 1 (1..2) |
| `goblet` | a goblet: a rounded bowl (an elongated egg, its rim narrower than its girth) on a straight stem and a flat round foot, on the ISO tasting glass's numbers (R8-D3) | `diameter` m 0.065 (0.0001..10000), `bowl_ratio` ratio 1.48 (0.3..4), `rim_ratio` ratio 0.71 (0.2..1), `turn_ratio` ratio 0.35 (0.05..0.95), `stem_ratio` ratio 0.35 (0.05..0.8), `stem_diameter_ratio` ratio 0.14 (0.02..0.9), `foot_ratio` ratio 1 (0.2..3), `wall` m 0.0025 (0.0001..10000) |
| `bowl` | a bowl: open, its rim wider than its base and its height at least a third of its rim's diameter (MPRG 5.1); straight-sided (1), flared, rounded, carinated or hemispherical (a round base); shallow, medium or deep by its numbers; on a flat or a foot-ring (stand) | `diameter` m 0.16 (0.0001..10000), `height_ratio` ratio 0.5 (0.3333333333333333..1.25), `rim_ratio` ratio 1 (0.05..1), `base_ratio` ratio 0.4 (0.05..1), `wall` m 0.005 (0.0001..10000), `floor` m 0.005 (0.0001..10000), `profile` count 11 (1..11), `turn_ratio` ratio 0.5 (0.02..0.98), `stand` count 1 (1..2) |
| `dish` | a dish: open, its height between a seventh and a third of its rim's diameter, its rim wider than its base (MPRG 5.3); straight-sided (1), flared, rounded, carinated or hemispherical; on a flat or a foot-ring (stand) | `diameter` m 0.24 (0.0001..10000), `height_ratio` ratio 0.24 (0.14285714285714285..0.3333333333333333), `rim_ratio` ratio 1 (0.05..1), `base_ratio` ratio 0.6 (0.05..1), `wall` m 0.006 (0.0001..10000), `floor` m 0.006 (0.0001..10000), `profile` count 3 (1..11), `turn_ratio` ratio 0.5 (0.02..0.98), `stand` count 1 (1..2) |
| `jug` | a jug: closed, taller than its mouth is wide, with a neck (its rim everted, upright or inturned by rim_angle) and one loop handle from the neck to the shoulder, a part of its own (MPRG 3.1); slender, medium or squat by its numbers, never refused for its proportion; no lip or spout | `diameter` m 0.14 (0.0001..10000), `height_ratio` ratio 1.5 (0.57..10), `base_ratio` ratio 0.7 (0.05..1), `wall` m 0.005 (0.0001..10000), `floor` m 0.006 (0.0001..10000), `profile` count 4 (1..10), `turn_ratio` ratio 0.45 (0.13..0.78), `neck_ratio` ratio 0.5 (0.28..0.97), `neck_height_ratio` ratio 0.2 (0.042..0.6), `rim_angle` deg 20 (-60..60), `stand` count 1 (1..2), `part` count 0 (0..1), `finger_room` m 0.025 (0.0001..10000), `handle_thickness` m 0.008 (0.0001..10000), `handle_shape` count 1 (1..2) |
| `jar` | a jar: closed, a wide mouth over a short neck with a marked constriction, its base narrower than its girth (MPRG 4.1); rounded, carinated (biconical), shouldered or globular; narrow, medium or wide by its numbers; no handle unless asked (handles) | `diameter` m 0.2 (0.0001..10000), `height_ratio` ratio 1 (0.4..5.8), `base_ratio` ratio 0.6 (0.05..1), `wall` m 0.006 (0.0001..10000), `floor` m 0.008 (0.0001..10000), `profile` count 4 (4..10), `turn_ratio` ratio 0.55 (0.22..0.86), `neck_ratio` ratio 0.75 (0.18..0.95), `neck_height_ratio` ratio 0.08 (0.02..0.46), `rim_angle` deg 30 (-60..60), `stand` count 1 (1..2), `handles` count 0 (0..2), `part` count 0 (0..2), `finger_room` m 0.025 (0.0001..10000), `handle_thickness` m 0.007 (0.0001..10000), `handle_shape` count 1 (1..2) |

#### solid forms, sweep

| Form | What it is | Parameters |
|---|---|---|
| `handle` | a loop handle of its own: a strap or a rod along one arc between two points on a surface (the plane y = 0), its inside a finger's room clear of it, its ends sunk under it and closed flat (MPRG 11.4: a loop handle, fixed at both ends), for a lid, a drawer or a door | `span` m 0.096 (0.0001..10000), `finger_room` m 0.025 (0.0001..10000), `thickness` m 0.01 (0.0001..10000), `shape` count 2 (1..2), `sink_ratio` ratio 1 (0.1..5) |

#### Aliases

| Word | Kind | Is | With |
|---|---|---|---|
| `equilateral_triangle` | plane | `triangle_sss` | `side` sets a, b, c |
| `isosceles_triangle` | plane | `triangle` | `apex` = 0 |
| `right_triangle` | plane | `triangle` | `apex` = -0.5 |
| `square` | plane | `rectangle` | `size` sets width, height |
| `oblong` | plane | `rectangle` | - |
| `diamond` | plane | `rhombus` | - |
| `lozenge` | plane | `rhombus` | - |
| `trapezoid` | plane | `trapezium` | - |
| `isosceles_trapezium` | plane | `trapezium` | `lean` = 0 |
| `isosceles_trapezoid` | plane | `trapezium` | `lean` = 0 |
| `right_trapezium` | plane | `trapezium` | `lean` = -1 |
| `right_trapezoid` | plane | `trapezium` | `lean` = -1 |
| `pentagon` | plane | `regular_polygon` | `sides` = 5 |
| `hexagon` | plane | `regular_polygon` | `sides` = 6 |
| `heptagon` | plane | `regular_polygon` | `sides` = 7 |
| `octagon` | plane | `regular_polygon` | `sides` = 8 |
| `nonagon` | plane | `regular_polygon` | `sides` = 9 |
| `decagon` | plane | `regular_polygon` | `sides` = 10 |
| `hendecagon` | plane | `regular_polygon` | `sides` = 11 |
| `dodecagon` | plane | `regular_polygon` | `sides` = 12 |
| `pentagram` | plane | `star_polygon` | `points` = 5, `step` = 2 |
| `hexagram` | plane | `star_polygon` | `points` = 6, `step` = 2 |
| `octagram` | plane | `star_polygon` | `points` = 8, `step` = 3 |
| `plus` | plane | `cross` | - |
| `channel` | plane | `u_section` | - |
| `i_beam` | plane | `h_section` | - |
| `angle_section` | plane | `l_section` | - |
| `disc` | plane | `circle` | - |
| `disk` | plane | `circle` | - |
| `half_circle` | plane | `semicircle` | - |
| `circular_sector` | plane | `sector` | - |
| `pie` | plane | `sector` | - |
| `quadrant` | plane | `sector` | `angle` = 90 |
| `ring` | plane | `annulus` | - |
| `crescent` | plane | `lune` | - |
| `moon` | plane | `lune` | - |
| `vesica_piscis` | plane | `lens` | `separation` = 1 |
| `pill` | plane | `stadium` | - |
| `obround` | plane | `stadium` | - |
| `rounded_rect` | plane | `rounded_rectangle` | - |
| `squircle` | plane | `superellipse` | `radius` sets rx, ry, `exponent` = 4 |
| `egg` | plane | `moss_egg` | - |
| `drop` | plane | `teardrop` | - |
| `raindrop` | plane | `teardrop` | - |
| `arch` | plane | `round_arch` | - |
| `gothic_arch` | plane | `pointed_arch` | - |
| `equilateral_arch` | plane | `pointed_arch` | `radius` = 1 |
| `reuleaux_triangle` | plane | `reuleaux_polygon` | `sides` = 3 |
| `trefoil` | plane | `foil` | `lobes` = 3 |
| `quatrefoil` | plane | `foil` | `lobes` = 4 |
| `cinquefoil` | plane | `foil` | `lobes` = 5 |
| `rose` | plane | `flower` | - |
| `cardioid` | plane | `limacon` | `ratio` = 1 |
| `nephroid` | plane | `epicycloid` | `cusps` = 2 |
| `deltoid` | plane | `hypocycloid` | `cusps` = 3 |
| `astroid` | plane | `hypocycloid` | `cusps` = 4 |
| `gielis` | plane | `superformula` | - |
| `cove` | plane | `cavetto` | - |
| `cove_moulding` | plane | `cavetto` | - |
| `ogee_moulding` | plane | `cyma_recta` | - |
| `crown_moulding` | plane | `cyma_recta` | - |
| `reverse_ogee` | plane | `cyma_reversa` | - |
| `quarter_round` | plane | `sector` | `angle` = 90 |
| `listel` | plane | `fillet` | - |
| `reed` | plane | `bead` | - |
| `half_round` | plane | `bead` | - |
| `doorway` | plane | `arch_portal` | - |
| `archway` | plane | `arch_portal` | - |
| `stair_side` | plane | `stair_profile` | - |
| `grille` | plane | `grate` | - |
| `grid_panel` | plane | `grate` | - |
| `warren_truss` | plane | `truss` | - |
| `girder` | plane | `truss` | - |
| `swallowtail` | plane | `banner` | - |
| `pennon` | plane | `banner` | - |
| `petal` | plane | `leaf` | - |
| `snowflake` | plane | `koch_snowflake` | - |
| `menger_carpet` | plane | `sierpinski_carpet` | - |
| `segment` | curve | `line_segment` | - |
| `polyline_zigzag` | curve | `zigzag` | - |
| `circular_arc` | curve | `arc` | - |
| `chain_curve` | curve | `catenary` | - |
| `sine` | curve | `sine_wave` | - |
| `wave` | curve | `sine_wave` | - |
| `spiral` | curve | `archimedean_spiral` | - |
| `equiangular_spiral` | curve | `logarithmic_spiral` | - |
| `figure_eight` | curve | `lemniscate` | - |
| `rhodonea` | curve | `rose_curve` | - |
| `cube` | solid | `box` | `size` sets width, height, depth |
| `hexahedron` | solid | `box` | `edge` sets width, height, depth |
| `d6` | solid | `box` | `size` sets width, height, depth |
| `cuboid` | solid | `box` | - |
| `rectangular_prism` | solid | `box` | - |
| `brick` | solid | `box` | - |
| `plank` | solid | `box` | - |
| `ramp` | solid | `wedge` | - |
| `d4` | solid | `tetrahedron` | - |
| `d8` | solid | `octahedron` | - |
| `d12` | solid | `dodecahedron` | - |
| `d20` | solid | `icosahedron` | - |
| `d10` | solid | `trapezohedron` | `sides` = 5 |
| `great_rhombicuboctahedron` | solid | `truncated_cuboctahedron` | - |
| `small_rhombicuboctahedron` | solid | `rhombicuboctahedron` | - |
| `great_rhombicosidodecahedron` | solid | `truncated_icosidodecahedron` | - |
| `small_rhombicosidodecahedron` | solid | `rhombicosidodecahedron` | - |
| `buckyball` | solid | `truncated_icosahedron` | - |
| `football` | solid | `truncated_icosahedron` | - |
| `soccer_ball` | solid | `truncated_icosahedron` | - |
| `triangular_prism` | solid | `prism` | `sides` = 3 |
| `pentagonal_prism` | solid | `prism` | `sides` = 5 |
| `hexagonal_prism` | solid | `prism` | `sides` = 6 |
| `octagonal_prism` | solid | `prism` | `sides` = 8 |
| `square_antiprism` | solid | `antiprism` | `sides` = 4 |
| `square_pyramid` | solid | `pyramid` | `sides` = 4 |
| `triangular_pyramid` | solid | `pyramid` | `sides` = 3 |
| `pentagonal_pyramid` | solid | `pyramid` | `sides` = 5 |
| `hexagonal_pyramid` | solid | `pyramid` | `sides` = 6 |
| `truncated_pyramid` | solid | `pyramid_frustum` | - |
| `dipyramid` | solid | `bipyramid` | - |
| `triangular_bipyramid` | solid | `bipyramid` | `sides` = 3 |
| `pentagonal_bipyramid` | solid | `bipyramid` | `sides` = 5 |
| `deltohedron` | solid | `trapezohedron` | - |
| `stellated_octahedron` | solid | `stella_octangula` | - |
| `ball` | solid | `sphere` | - |
| `globe` | solid | `sphere` | - |
| `uv_sphere` | solid | `sphere` | - |
| `geodesic_sphere` | solid | `icosphere` | - |
| `geosphere` | solid | `icosphere` | - |
| `spherified_cube` | solid | `cube_sphere` | - |
| `spheroid` | solid | `ellipsoid` | `radius` sets rx, rz |
| `oblate_spheroid` | solid | `ellipsoid` | `radius` sets rx, rz |
| `prolate_spheroid` | solid | `ellipsoid` | `radius` sets rx, rz |
| `half_sphere` | solid | `hemisphere` | - |
| `zone` | solid | `spherical_segment` | - |
| `spherical_lune` | solid | `spherical_wedge` | - |
| `disc` | solid | `cylinder` | - |
| `disk` | solid | `cylinder` | - |
| `coin` | solid | `cylinder` | - |
| `rod` | solid | `cylinder` | - |
| `half_cylinder` | solid | `cylinder_sector` | `angle` = 180 |
| `pipe` | solid | `tube` | - |
| `hollow_cylinder` | solid | `tube` | - |
| `washer` | solid | `tube` | - |
| `truncated_cone` | solid | `frustum` | - |
| `conical_frustum` | solid | `frustum` | - |
| `double_cone` | solid | `bicone` | - |
| `pill` | solid | `capsule` | - |
| `spherocylinder` | solid | `capsule` | - |
| `donut` | solid | `torus` | - |
| `doughnut` | solid | `torus` | - |
| `elbow` | solid | `torus_sector` | - |
| `pipe_elbow` | solid | `torus_sector` | - |
| `lemon` | solid | `spindle` | - |
| `egg` | solid | `egg_of_revolution` | - |
| `drop` | solid | `teardrop_of_revolution` | - |
| `raindrop` | solid | `teardrop_of_revolution` | - |
| `cooling_tower` | solid | `hyperboloid` | - |
| `rounded_cube` | solid | `superellipsoid` | `radius` sets rx, ry, rz |
| `rounded_cuboid` | solid | `rounded_box` | - |
| `spring` | solid | `helix` | - |
| `coil` | solid | `helix` | - |
| `trefoil_knot` | solid | `torus_knot` | `p` = 2, `q` = 3 |
| `cinquefoil_knot` | solid | `torus_knot` | `p` = 2, `q` = 5 |
| `moebius_band` | solid | `mobius_band` | - |
| `mobius_strip` | solid | `mobius_band` | - |
| `bicylinder` | solid | `steinmetz_solid` | - |
| `arrow_solid` | solid | `round_arrow` | - |
| `puck` | solid | `rounded_cylinder` | - |
| `tablet` | solid | `rounded_cylinder` | - |
| `bevelled_box` | solid | `chamfered_box` | - |
| `beveled_box` | solid | `chamfered_box` | - |
| `staircase` | solid | `stairs` | - |
| `steps` | solid | `stairs` | - |
| `urn` | solid | `vase` | - |
| `toadstool` | solid | `mushroom` | - |
| `gemstone` | solid | `gem` | - |
| `jewel` | solid | `gem` | - |
| `brilliant` | solid | `gem` | - |
| `link` | solid | `chain_link` | - |
| `tankard` | solid | `mug` | `profile` = 2, `base_ratio` = 1, `rim_ratio` = 0.85, no `turn_ratio`, no `neck_ratio`, no `neck_height_ratio`, no `rim_angle` |
| `tyg` | solid | `mug` | `profile` = 3, `rim_ratio` = 1, `base_ratio` = 0.75, `handles` = 2, no `turn_ratio`, no `neck_ratio`, no `neck_height_ratio`, no `rim_angle` |
| `double_cup` | solid | `cup` | `handles` = 2 |
| `bucket` | solid | `beaker` | - |
| `pail` | solid | `beaker` | - |
| `flowerpot` | solid | `beaker` | - |
| `chalice` | solid | `goblet` | - |
| `wine_glass` | solid | `goblet` | - |
| `pitcher` | solid | `jug` | - |
| `lighthouse_jug` | solid | `jug` | `profile` = 2, `base_ratio` = 1 |
| `ginger_jar` | solid | `jar` | `profile` = 10, `rim_angle` = -15 |
| `handled_jar` | solid | `jar` | `handles` = 2 |
| `plate` | solid | `dish` | `height_ratio` = 0.16666666666666666, `profile` = 3, no `rim_ratio`, no `turn_ratio` |
<!-- formae-table: end -->
