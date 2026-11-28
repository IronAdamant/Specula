# Design: form within an agent's reach

The owner, 2026-11-16, on the five small items of [the research note](../research/FORM_AND_LIGHT.md):
"Add all. This engine SHOULD help you. Not leave you lacking, and dealing with people's complaints."

An agent describes shapes in numbers and cannot see curvature. So round and human form is carried by
three things: **handles** whose plain result is round, **views** in which a flaw makes a pattern, and
**measures** that say what a picture cannot. This page says where each of the five items stands.

| Item | State | Where |
|---|---|---|
| Roundness as one number; bone chains | built | [PROCEDURAL_MODELLING.md](PROCEDURAL_MODELLING.md), tier 3 |
| The engine's own figure from a skeleton | built, and not yet right to look at | [FIGURE.md](FIGURE.md), [CORPUS.md](CORPUS.md) |
| The form views | built (this page) | `sight_frame`, `sight_orbit` |
| The form checks | built (this page) | `style.toml` `[form]`; every asset's facts |
| Shape language in the presets | built (this page) | `[taste] shape_language`; every asset's taste measures |

## The form views

`sight_frame` and `sight_orbit` take `form`: `clay`, `normals`, `curvature` or `stripes` (`world`, the
frame as it is, unless given). A form view draws the same surfaces from the same camera and shows
**shape alone**: nothing of a surface's own colour, texture, metal or glow, and nothing of the world's
light, sky, fog, post effects, particles or decals. The ground behind is a dark neutral. The packet's
`form` says which view it is and what was left out, and the image's colours say nothing about materials.

Why they exist: twice an independent check of the figure could not say whether its trunk was flat or
round, because the world's light came from the front and the surface was one even grey. A picture
lit that way cannot show form, however long it is looked at.

| View | What it shows | What to look for |
|---|---|---|
| `clay` | every lit surface as the same matte clay, under a studio's light that comes with the camera whichever way it looks: a key from the upper left, a fill from the right, the glow of a pale ceiling and a dim floor, a soft shine. A surface whose normal points away from the side of it that is seen is stained red (a smooth normal that only leans past an outline is not) | the first look at any shape: it reads the same from every side and under any world's light; flat where it should be round shows as an even tone; **red is an inside-out face** (or the inside of an open shape) |
| `normals` | each surface's own normal as colour: world x, y, z as red, green, blue (128 is 0). Not turned toward the viewer, as the lit frame turns it | normals that point the wrong way; **hard edges and flat-shaded faces, as steps of colour**; a seam, where two neighbours differ by a step; shading that does not follow the shape |
| `curvature` | how fast a **smooth-shaded** surface's normal turns: mid grey where it is flat, lighter where it turns away (a ridge, a ball), darker where it turns in (a groove) | where a form that should swell is flat; a ledge or a soft crease as a light or dark band. **A hard edge does not show here**, and a flat-shaded shape reads flat however coarse it is: the normal does not turn within a face. Look for those in `normals`, and in the asset's facts (`crease_m`, `razor_share`, and `faceting` for what its recipe names round) |
| `stripes` | the level bands a mirror of this shape would show of a striped room | bands that run evenly on an even surface, and kink, pinch or break where the surface has a dent, a ridge or a seam too slight to see otherwise (how a car's body is checked) |

- **The curvature view's scale** (`form_scale`, metres, 0.001 to 1000): the radius of the ball that
  shows halfway from mid grey to white (191). The turn is eased and never cut off: a ball a tenth of
  that radius is nearly white, and a limb and a finger on it both show. Without `form_scale` the
  capture takes a twentieth of the view's half height where the camera looks. The packet says the
  scale it drew at (`form.scale_m`). Smaller shows fine detail; larger the big forms.
- **Stripes fade where they would be narrower than a few pixels** (a finger, a toe): drawn, they are
  a shimmer that says nothing. Mid grey in a stripes view means "too fine to band at this size".
- **They are exact.** The frame is drawn with no tone curve, grade, bloom or anti-aliasing, so a
  colour means what the table says: a wall facing +z reads (128, 128, 255) in `normals`, and a flat
  wall reads 128 in `curvature`, on every adapter (held by a test on each).
- **Meshes and the ground take them** (terrain's shader calls the same views). **What is not a lit
  surface is drawn as ever** or not at all: water and glass are drawn as water and glass, under a
  plain light; sprites, tiles and in-world text are drawn as they are; a shadow's disc, particles and
  decals are left out, and the packet says so (its `effects` say they were not drawn, its `lights`
  count none, and its `gi` says no baked light was drawn and why). The ID buffer is the world's, so
  `visible_px` and the boxes are the same as in the world's frame (a test).
- **Not with the views of baked light.** `gi: "irradiance"` or `"probes"` with a `form` is refused:
  the one shows light and the other none.
- **A form view is for one capture.** The window is never drawn as one, and the capture after it is
  the world's again, to the byte (a test).
- **Normals are the shading normals**: a normal map shows in `normals`, `curvature` and `stripes`,
  since it is what a light would follow.
- **Cost to the world's frame: none, by construction and by measurement.** The views are in
  fragment shaders of their own (`mesh_form.frag`, `mesh_tex_form.frag`, `terrain_form.frag`), and
  the world's four compiled shaders are byte for byte what they were before the views existed (a
  comparison with the commit before them). Measured on the reference iGPU at 1600 x 900, twelve
  rounds of each build alternating: the scene pass of `cubes_10k` 1.5211 ms against 1.5208 ms
  before the feature (ranges 1.5190 to 1.5249 and 1.5195 to 1.5226), `game` 4.2317 against 4.2332,
  `mixed_1000` 5.0224 against 5.0222. (They were first a branch on a value of the frame in every
  lit pipeline: 2 to 5% slower. Then a branch behind a specialisation constant in the same shader:
  the Intel driver still charged one scene 2.2%. Two reviewers measured those.)
- **A form view's pipelines are built on a worker, the first time one is asked for**, and the
  capture or the sheet that asked waits for them, a pass at a time: no frame ever compiles one.
  (`Variants::form`, `Gpu::request_form_pipelines`; a frame drawn as a form view before they exist
  draws no mesh and no ground. Compiled inside the first form capture's render they held the engine
  thread 440 ms and left a budget error for the rest of the run.) A set that failed to build is
  reported by the call (`gpu_failed`, step `form_pipelines`; the studio: `render_unavailable`).
- **Under an orthographic camera** every pixel is seen along the camera's own direction (told as
  the renderer tells it: the projection's bottom row). Taken from the camera's place, clay stained
  a ring of true outline red.

How they are made: the frame carries the view and the scale in two spare slots of its uniform
(`FrameData::sky_params.z` and `.w`); the views are in `shaders/form.glsl`, which `mesh_frag.glsl`
and `terrain_frag.glsl` include only under `#ifdef FORM` (the form entry points define it) and
return from before any light is gathered; a pipeline whose features have `FEAT_FORM` takes those
shaders; `sight::form_frame` turns a capture's frame into the plain one a view is drawn in. Clay's light takes the camera's own right and up from the frame's inverse projection.

**The review of the form views** (a model that did not write them, 2026-11-19) said not to merge
them: clay's light was built from the world's up and each pixel's own direction, so four balls seen
from above were lit from four sides; `gi: "probes"` with a form drew the probes' markers as clay
balls and every form capture in a world with baked light said its light "was not ready"; an
inside-out ball was the same picture as a right one, and the description promised hard edges in
curvature, which cannot show them; and the world's frame was slower. Each is mended and is a test;
shadows' discs are left out and the packet's lights count what was drawn.

**A second review, of those mends** (another model, 2026-11-19), said not to merge them: the first
form capture compiled its pipelines on the engine thread (440 ms, and a budget error that never
cleared); on the iGPU one scene of the world's was still 2.2% slower (twelve alternating rounds,
no overlap; isolated to the branch in `shade_lit`); and clay stained outlines under an
orthographic camera. All three are mended as said above; the orthographic case is a test that was
shown to fail on the fault. It found sound: the camera's axes in every projection and roll,
terrain (no stain along ridges), frames to the byte after form frames, the pipeline keys, the
packet.

**A third review, of the second mends and the sheets** (another model, 2026-11-19), said not to
merge: a form pipeline that failed in a later build (the ground's, asked for after the form set
was built) was counted as nothing lost, so the set stayed "built" and the next form frame
compiled the missing pipeline itself; with `references` a sheet's form tile was framed without
the reference figure's room while its box was the colour tile's; and a form capture that waited
for its pipelines held every other capture behind it. Mended: a failed form pipeline loses the
set whether or not the set was new to that build, and a retry makes what is missing; a frame only
ever **looks up** a form pipeline, so no bookkeeping can make it compile one; a form tile is
framed as its colour tile is; a waiting form capture stands behind the others. Each is a test
that was shown to fail on the fault, and the sheets have a live check of their own
(`form_sheet_check`). It found sound: the shaders' bytes, the variant set on both adapters, the
orthographic rule, the waits' bounds.

**A fourth review, of those** (another model, 2026-11-19), **said merge**, with four small
findings, all mended: a sheet's silhouette tile was still framed without the references' room
(as its form tiles had been); one line of the live check could not fail (every tile of a view
is given the one box, so only its test of the pixels holds the framing: it says so now, and
holds the silhouette tile too); the pass ends at the second form view put back in it, which the
comment had said otherwise; and a failed form set gave no way back, so the capture that meets
one now asks for it again and says so (`recovery`). It traced the failure's bookkeeping in every
order, found no way for a frame to compile a form pipeline, and both seeded faults failing
their tests.

What the first looks through them taught (the figure, 2026-11-18; an independent check of each):
curvature cut off at white lost limbs and fingers alike, so the turn is eased; clay under an even
key showed form faintly, so its key rakes; stripes on a finger were a shimmer, so they fade. Of the
three, curvature finds the most and is the noisiest, clay is the one to trust first, and stripes
are for broad surfaces.

**How not to misread them** (from the check of the second look, which did not pass every claim made
for it):

- **Curvature shows the mesh's normals, triangle by triangle.** Blocks in steps on a flat trunk and
  rings on a head are how the mesh's own normals turn at its resolution: clay shows the same
  surface smooth, and nobody would see them on it. Read curvature for lines and bands that follow
  the form, not for its grain.
- **Easing costs contrast in the middle.** Rings at the knees that were bright under the first,
  cut-off curve are pale bands under the eased one, and a finger seen end-on is still nearly white.
  `form_scale` is the handle: larger for the broad forms, smaller for the fine ones; one scale does
  not show both at full strength.
- **Mid grey in stripes is not a band.** It means "too fine to band here", and its edge follows the
  stripes' width on screen, not the surface. Stripes say nothing of hands, feet or wrists.
- **Clay's raking key brings out small ripples** (a diamond pattern on an upper arm) that normals,
  read by eye, show as smooth: both are right, and the ripple is slight.

**On the studio's sheets** (2026-11-19): `studio_sheet` and `studio_compare` take the four views as
`passes` beside `colour`, `value` and `silhouette` (`"passes": ["colour", "clay", "curvature"]`):
a row a pass, the same camera as the colour tile (with `references` the room the reference figure
takes is kept, so a form tile's box is its colour tile's), the subject alone on the neutral ground
(no floor, no reference figure). Each form pass is a render of its own for every view; a standard
shot is shown at the shot's own size and level. Not measured: the taste checks read the colour and
silhouette passes as before.

**In a before and after** (2026-11-19): `sight_compare`'s `mark` takes `form` (and `form_scale`),
and its `diff` is drawn in the mark's view, never one of its own. So a mark taken in clay answers
one question, "did the shape change?": a cube that only turned red leaves the clay diff with no
changed pixel and the world's diff with thousands; a cube that changed size changes both. The
mark's answer, the diff's packet and the list of marks say which view a mark is in. (Not
reviewed.)

**In the line-up** (2026-11-19): `studio_lineup` takes `form`. The siblings stand as shape alone
on the neutral ground with no floor, **with the 1.8 m figure and the 1 m cube beside them**: a
line-up is for scale, so its references stay (a sheet's form tile leaves them out). No `rig`
goes with it, and the packet says the view and no rig. The distinctness matrix is measured as
before, from silhouettes. `form_sheet_check` holds it live. (Not reviewed.)

**Not yet:** a filmstrip does not take `form`. A view of the surface's thickness, and the
silhouette alone, are not built (the studio's silhouette frames are the nearest).

## The form checks

What a trained eye sees in a mesh's shape, as numbers (`specula-studio`, `form.rs`). They are read
from the finest level of the built mesh alone (positions, normals, triangles: no picture, no GPU), so
they run wherever the studio's other rules do, CI included, and they are in **every asset's facts**
(`form`, in `studio_check`, `style_check` and the sheets' answers) whether or not a style limits them.

| Measure | What it is | A limit in `[form]` |
|---|---|---|
| `loose_pieces` | pieces of the mesh (triangles joined through shared corners) whose bounds touch no other piece's and do not reach the ground, each with where it is, how large and how far from anything | `max_loose_pieces` (0 unless given: checked in any style) |
| `razor_share` | of the creases (edges whose faces turn more than 30°), the share by length that turn more than 75° with nothing to soften them. A bevel splits a right angle into two of 45°, which pass | `max_razor_share` |
| `seam_m` | length of the edges that are not creases across which the two sides are shaded more than 15° apart: a line in the light where the surface has none | `max_seam_share` (of the shape's size) |
| `smeared_crease_m` | length of the creases shaded as if they were round (one normal for both faces): the dark smear along a hard edge | `max_smeared_share` (of the creases) |
| `relief` | how the shape's relief is shared between `big`, `medium` and `small` form: how much the surface's facing varies within a box a quarter, a sixteenth and a sixty-fourth of its size, sheet by sheet | `max_small_relief` |

Also in the facts, with no check of their own: `pieces`, `pieces_clear_of_ground`, `open_edge_m` (the
rim of an open sheet: grass cards, cloth), `tangled_edge_m` (edges more than two triangles share),
`crease_m`, `razor_m`, `edge_m`. A mesh in which a vertex in use has no normal (or one of no
length) has `shading: "not measured"` in place of the two measures of shading, and **a style that
limits them is failed by it, saying so**: a share of nothing is never a pass. `unread_triangles`
counts the triangles that could not be read (an index past the vertices, a corner whose place is
not a finite number): they are no part of what is measured, and a mesh that has any fails the
loose check, because it was not all looked at.

- **Only loose pieces are checked unless the style says more.** A piece that hangs in the air and
  touches nothing is a fault in any style; how sharp and how busy a shape may be is the
  style's to say (Sepulcra's assets have a median razor share of 0.18: its look, not a fault). `[form.allow]` exempts a subject from a check, with the reason in a comment, like
  `[taste.allow]`.
- **Loose means beyond doubt.** Two pieces touch when their bounds come within a hundredth of the
  shape's size of each other (and never more than 5 cm, however large the shape), so a ring round a
  post it never touches counts as touching; a piece whose bounds reach the ground (y = 0, give or
  take that much) rests on it (a coffin's lid lying beside it, rubble). What is left hangs in the
  air, or lies wholly under the ground. A shape of one piece has no other to be apart from:
  whether the whole of it may hang clear of the ground is the `float` check's to say, which knows
  the band its category allows.
- **The shape is its triangles.** Its size is taken from the corners of the triangles that are
  measured: a vertex no triangle uses (an importer keeps every vertex of a file) and a corner at
  infinity, or past a million kilometres, are no part of it.
- **Slivers are left out.** A triangle half a million times longer than it is broad (an area under
  a millionth of the square of its longest side) has a facing that
  is noise, and the edges it would make razors of are edges nobody sees. By its own sides, not the
  shape's size: one far triangle made slivers of every other.
- **Relief is by boxes, sheet by sheet.** A triangle is in every box a point of it is in; what is
  in a box is taken sheet by sheet (triangles joined through edges in it), so the two sides of a
  thin plate are not taken for one surface that turns right round. A ball's relief is all big; bumps
  a thirtieth of its size across put most of it in the small; a ribbed sheet nearly all. **It is a
  coarse measure:** the boxes lie along the axes and are sized by the bounds, so the same shape
  turned moves a share by up to a quarter (a ball on a block turned 37° about a slanted axis: 0.88
  big upright, 0.73 turned; a reviewer found 0.26 for two boxes turned 15° and 0.25 for a plank
  turned 45°). Set `max_small_relief` with that in mind.
- **Bounds:** a mesh of more than 600,000 triangles is not measured (the facts say `skipped`), and
  only pieces clear of the ground are compared with the others: over 50 million comparisons the
  pieces are counted and the facts say `not compared`. In both cases **the loose check fails
  saying so**: it never passes on what it did not look at. The relief has a budget of 200,000
  points for each of its three sizes, and every triangle keeps one, so a mesh of 600,000 triangles
  takes 600,000. A 600,000-triangle ball takes 1.4 to 1.6 s (release, this laptop); the studio
  hands the measure its call's deadline, and a measure given up says `skipped` (the call answers
  `timed_out`).

**What the first run found** (2026-11-18, on assets that had passed every earlier check):

- Sepulcra: three tier 3 towers wear a halo that floats (deliberate: exempted with the reason); and
  **one of the fallen pediment's rubble blocks hangs about 5 cm over the ground**, in a prop the
  owner approved at the window in M4. It is written into `style.toml` as a fault and left as
  approved until the owner says to mend it.
- The fidelity benchmark's skeleton warrior: at T0 six of its eight blocks touch nothing (a
  blockout of bones), and at T3 one hand bone is 4 cm clear of the forearm (a fault of the recipe).
  Both written down in that set's `style.toml`.

**The review of the form checks** (a model that did not write them, 2026-11-19) said not to merge:
two major findings and five minor, all mended, each case now a test
(`the_review_of_the_form_checks`).
- *Major:* the shape's size was taken from every vertex, used or not: one stray vertex a kilometre
  off made a floating block "near" the rest, and one at infinity dropped every triangle, so the loose
  check passed on nothing. And `facet_deg` was taken over every edge that is not a crease: a coarse
  dome (18°) on a flat slab read 0.
- *Minor:* more than 2,000 pieces passed the loose check unlooked at; the measure could not be
  stopped and cost a small asset 175 ms (the relief's sampling: the studio's tests took four times
  as long; they take what they did before now); a piece wholly under the ground was never loose; a
  mesh with no normals had every crease called smeared; lengths summed in `f32` came out 0.6% off
  over 600,000 edges.
- It found sound: the measures under a turn and a move, a ball's facets by its bands, equal facts
  bit for bit over two runs, pathological meshes, the three halo exemptions (each hides the halo and
  nothing else), and `pediment_fallen`'s fault (a 0.19 m block, its bottom 5.5 cm off the ground).

**A second review, of those mends** (another model, 2026-11-19), said not to merge: `facet_deg`
left out every edge that turns more than 30° as a crease, so a smooth cylinder of ten sides read 0
and passed a limit that one of 64 sides failed, and one folded diagonal in a flat sheet set it;
one far corner of a real triangle still voided the loose check (the sliver's floor and "near"
both went by the shape's size); a shape of one floating piece was never loose; a mesh too large
to measure passed the loose check; the relief's turn was understated (0.15, where 0.26 was
found); and the sample budget was called a cap. Each is mended as said above and is a test
(`the_second_review_of_the_form_checks`). It found sound: the relief's sampling (inside each
triangle, shares summing to 1, three times faster, bit for bit over two runs), the comparison's
boundary, stopping, and the first review's other findings closed.

**A third review** (another model, 2026-11-19) said not to merge those. Faceting, mended to
count the edges shaded as one surface, still read 0 on the engine's own coarse cylinders, because
the modeller shades an edge that turns more than a recipe's `smooth_angle` as two faces: a
ten-sided cylinder was hard-shaded and "had no facets", a smooth-shaded box "was faceted by 90°",
and finer tiers of an asset read more faceted than coarse ones. A normal of no length counted as
shading; and one piece hovering on purpose, counted as loose since the second review, failed
whatever float band its category allowed. Mended: **faceting is taken out** (below); normals of
no length are no shading; one piece alone is the `float` check's again.

**A fourth review, of those** (another model, 2026-11-19), said not to merge them. With faceting
gone it found nothing of it left that parses or is reported, and the earlier findings closed. It
found: **one stray vertex with a normal of no length, used by no triangle, switched the shading
measures off**, and the two checks that limit them then passed with "0% of its creases" on a
mesh whose every crease was smeared (shading is now judged on the vertices in use, and
unmeasured shading fails those checks, saying so); a triangle written from another of its
corners was sampled elsewhere, and a shape's small relief moved by a tenth (two sides as short
as each other are now told apart by where they are, not by their turn in the triangle); twenty
million vertices that no triangle used were welded before the first look at whether to stop,
three seconds of them (only vertices in use are looked at now, and the stop is asked every
65,536 triangles); a mesh whose indices are all out of range, or a floating box whose places are
not numbers, passed the loose check on nothing (`unread_triangles`, above); and two lines of this
page said a sliver is a thousand to one where the code's is half a million to one. All mended,
each a case of a test (`the_fourth_review_of_the_form_checks`, and the check's own).

**A fifth review, of those** (another model, 2026-11-19), **said merge**, with small findings,
mended: a normal whose length is not a finite number still counted as shading, and its angles,
which are no numbers, read as neither seam nor smear (it is no normal now); **a mesh whose
faces are all written twice** (back to back, as some tools write a double-sided sheet) has
every edge shared by four triangles, no crease between two faces, and passed "0% of its creases
are razors" (when more of the edge length is shared by more than two triangles than by two, the
three checks of the creases now fail saying they could not be measured); a mesh of triangles
with no area passed the loose check with "0 of its 0 pieces" (it fails on nothing to measure);
and the line of this page that still named the old faceting fact. It found the earlier findings
closed by their own reproductions, the facts exactly the same under every reordering of
triangles, corners and vertices (the relief to a billionth), 600,000 separate triangles
measured in 1.8 s with a stop honoured in a twentieth of a second, and unread triangles
failing the loose check in the default style.

**Faceting cannot be read from a mesh, after three tries.** How coarsely a round surface is
faceted cannot be read from a mesh alone: a box and a four-sided cylinder are the same mesh, a
hard-shaded prism is a coarse cylinder or a prism by what its maker meant, and the modeller's
own shading follows the coarseness it would be measuring. Each definition that satisfied one
reviewer's cases failed another's: over every edge that is not a crease (a dome on a slab read
smooth), over curved edges that are not creases (a ten-sided cylinder read smooth), over edges
shaded as one surface (the modeller's coarse cylinders read smooth, and a smooth-shaded box
faceted). It was taken out of the mesh's measures, and built where it belongs (below).

### Faceting, from what the recipe names round

**A recipe says what is meant to be round, by the name it gives a shape** (2026-11-19). A
`cylinder` is round and an extruded outline of ten sides is a prism, whatever their triangles;
so the modeller records, for every shape a recipe names round, how coarsely it was built
(`specula_model::Round`, in the built model's extras, the 64 that sag the most):

| The recipe's shape | The turn between neighbouring faces | At the radius |
|---|---|---|
| `cylinder`, `cone` | 360° over `sides` (12 unless given: 30°) | its larger radius |
| `sphere` | 41.8° halved for each of its `subdivisions` (one unless given: 20.9°) | its radius |
| `torus` | twice: 360° over `segments` at the ring's outer radius, and over `sides` at the tube's | each its own |
| `capsule` | twice: 360° over `segments`, and 90° over `rings` (its ends) | its radius |
| `lathe` | 360° over `segments` (16 unless given: 22.5°) | its profile's widest |
| `sdf` (a sculpt) | for each primitive: what a cell of its grid turns the surface by round that primitive's tightest curve, twice the arc sine of the cell over twice that radius | that radius |

Not counted: boxes, extruded and swept outlines (their corners are their maker's), a rounded
box's or cylinder's own roundness, and the coarse far level of a model, which halves every count
on purpose. (This is what each shape notes as it is built; what the facts say is measured in
the finished model: "What was mended", below.)

- **In every asset's facts** (`faceting`, beside `form`): `turn_deg`, the coarsest turn among the
  round shapes **whose facets are seen at the asset's size**; that shape (`worst`: where in the
  recipe, what it is, its turn, its radius, and `sag_m`, how far the middle of a facet stands in
  from the true curve); the eight that sag the most; and how many round shapes the recipe has.
  A facet is seen when it stands in by a 512th of the asset's size or more: the six sides of a
  candle on a table of candles are not counted, and the six sides of the table's leg are. (That
  is a pixel of the studio's silhouettes for a wall. A sloped band's faces stand in less than
  its outline does seen from above, so a ring is also measured by its widest rim seen down its
  axis, and is held to the greater: "What was mended, third round", below.)
- **The check `faceting`**, when a style gives `[form] max_facet_deg` (degrees, 0 to 180; none
  unless given): fails an asset whose `turn_deg` is over it, naming the shape and where it is,
  with how many sides would hold the limit in its fix, and that a shape meant to have flat sides
  is an extruded outline. `[form.allow]` exempts as for the other form checks. An asset with no
  round shape, or none whose facets show, passes saying so; an imported mesh has no recipe and
  nothing to say. It is checked whether or not the mesh's own form was measured.
- **What it says of Sepulcra** (2026-11-19, its 56 recipes through `studio_check`): 41 name
  something round, and in 36 of them a round shape whose facets show turns more than 20° a face;
  the median is 90°. Rings of three sides (`torus`, `sides: 3`, on six props: 120°), cones of four
  sides, capsules of one ring, and two statues whose sculpts' cells are larger than their thinnest limb
  (`statue_angel`: 116° at a radius of 5 cm). That is its look, low and faceted, approved at the
  window in M4: Sepulcra's `style.toml` gives no limit and nothing fails. A style that wants
  round things round sets one (20° is a cylinder of 18 sides).
- **Limits** (as first built; the first and second were mended: "What was mended", below). The radius was not scaled by the part's own transform, so a shape scaled up in
  place was judged at its written size. An arch outline's `segments` and a rounded outline's are
  not counted. A sculpt's figure was its tightest radius against its cells, so one thin limb
  spoke for the whole sculpt.

#### Its first review

**A model that did not write it said not to merge it** (2026-11-20, of the code as it stood
at `f173b170`). What each kind of shape records was found right: the recorded turn matched
the largest turn measured on the built mesh to about a degree, for the cylinder, the cone,
the sphere, the torus at both its radii, the capsule, the lathe and a sculpt at three
resolutions. What is done with the record was not. Each finding was shown by a recipe the
reviewer built; **none is mended yet, so the check is not to be given a limit until it is.**

1. **The radius is the recipe's, and the asset's size is the built model's.** A part's
   `scale`, an include's scale, the finish and a taper change how far a facet stands in and
   leave the record as written. With a limit of 20°: a six-sided cylinder of radius 1 m
   fails; a six-sided cylinder of radius 0.1 m scaled by ten, which is the same mesh,
   passes; and a twelve-sided cylinder of radius 100 m scaled by a thousandth (a column a
   tenth of a metre across, its facets 3.4 mm in and not seen) fails, with a message that
   its facets stand 3.4 m in. The limit written above ("the radius is not scaled") said
   this as a limit; a recipe that scales its parts is ordinary, so it is a fault.
2. **A sculpt speaks by its tightest radius alone**, and the tightest radius is the largest
   turn but not the facet that shows. A coarse ball of radius 1 m fails a limit of 10°; the
   same ball with a bead of 2 mm joined to it, or with a ball of 2 mm cut from it three
   metres away where it cuts nothing, passes with nothing said to show.
3. **The 64 records kept are those that stand in the most; the answer is the largest turn.**
   With 64 twelve-sided columns and one three-sided spike the spike is dropped, and the
   check answers 30° where the truth is 120°. The facts give the count kept as if it were
   the count there is.
4. **The advice for a capsule names the wrong number.** A capsule of 256 segments and one
   ring fails at 90° and is told to have at least twelve round it; the mend is `rings`,
   which the advice never names.
5. **A shape nobody sees fails the check.** A three-sided cylinder wholly inside a box
   fails at 120°, and so does a three-sided cutter nine metres from the box it is cut
   from. (A cutter that does cut leaves faceted walls, and those are rightly counted.)
6. **The verdict moves as the asset is turned.** The asset's size is the longest side of
   its box along the axes: a ten-metre bar beside a twelve-sided column passes straight and
   fails turned by 45°, where the box is 7.4 m.
7. **Rules that no test holds**, by reading the tests (the reviewer was refused the
   permission to seed faults, so none of these was shown by a failing run): that the answer
   is picked by turn; the cap of 64; every branch of a sculpt's tightest radius but a plain
   ball's; the greater of a capsule's two terms; a cone's radius.

Smaller: an included recipe's round shapes keep their own paths, so two records can carry
one path and the message can name the wrong part; the sphere's advice says one more
subdivision where two or three are needed; a cone's "turn between neighbouring faces" is
its base's.

Found sound beside the recording: a part switched off records nothing, nor does the coarse
far level; values that are not finite are dropped; the record is the same every time and
costs at most 64 steps a round shape; the limit is bounded and can be allowed by name; an
asset that names nothing round says so. **Not checked:** bends, twists, mirrors and
displacements on the record; scatters; the measured figure's own record; Sepulcra's recipes
again; the levels of detail between the finest and the far one.

#### What was mended

(2026-11-20, by a model that wrote none of it; each finding seen first with the reviewer's
probes, each mend held by a test, and each fault below seeded back once and seen to fail its
test. Not reviewed yet.) The table above still says what each shape records as it is built;
**what the facts say is now measured in the finished model** (`specula_model::facet`).

1. **How far a facet stands in is a fact of the finished model.** Every round shape is given a
   slot of the build's record as it is built (`Shape::owners`, as the record of what a recipe
   is built of has; a cutter's and a sculpt's taken-away primitive's slots speak for nothing
   in that record). Every operation that moves its triangles afterwards carries the linear map
   it applied, copies each their own (`Ctx::apply`; an array's and a radial's copies, a
   mirror that keeps both halves, a scatter's places; an include's ops and a finish are ops
   like any other). At the end, a shape under similarities (moves, turns, mirrors, uniform
   scales, copies) turns as built, and its radius and how far its facets stand in scale by
   the largest factor. Under a scale that is not the same every way, or a lean, **a ring** (a
   cylinder's, a cone's, a lathe's, a torus's round its axis, a capsule's round its axis) is
   mapped corner by corner, and its largest turn and the furthest any side stands in from the
   mapped curve are measured on the ellipse in the ring's own plane. (That was said to be exact
   under any linear map; **it is not**: it holds only while the map keeps the axis square to
   the ring, and the second review showed it false under a lean or a turn followed by an
   uneven scale. A ring is now measured face by face round its axis: "What was mended, second
   round", below.) **A sphere** is
   measured face by face on its own icosphere, mapped: a face's furthest point of the curve
   is the mapped sphere's point along the face's own normal (exact, for the same reason). That
   found that a sphere's faces stand in **3.1 to 4.4 times further than its edge turn
   said** (3.12 at none, 3.97 at one, 4.27 to 4.38 past it) (the twenty faces of none by a fifth of the radius; the table's turn is right, the
   old sag was not), and that a subdivided icosphere's largest turn is up to a tenth above the
   nominal one (22.5° at one subdivision, not 20.9°). **Not measured, and said:** a taper, a
   twist and a bend (not affine); a torus's tube, a capsule's ends and a sculpt stretched
   unevenly; past what one build records (512 shapes' records, 8,192 slots, 4,096 round
   shapes: the third review found this said nothing, and it was mended in the third round). A displacement moves the facets and the
   curve they stand for together: the facets are measured as they were and how far it moved
   them is said (`displaced_m`). The same mesh now gets the same answer however its recipe
   wrote it (a cylinder of radius 1, one of 0.1 scaled by ten as a part's op, an include's or
   the finish; one of 100 scaled by a thousandth reads 0.1 m and 3.4 mm in).
2. **A sculpt speaks for each primitive that has surface of its own**, each with its own
   radius against the cell (`sdf::round_radii`: a ball's, a capsule's, a cylinder's, a
   torus's tube, a round cone's thin end, a column's narrowest section, an ellipsoid's
   tightest curve, its least radius squared over its greatest; a swelling, a scale and a
   stretch above it each bear on it), at `parts[0].shape.tree#3`, the primitive's number
   depth first. A bead of 2 mm no longer hides the coarse ball of 1 m (it shows nothing at
   that size, and the ball's 14.4° does); a ball cut three metres from the sculpt says
   nothing, and a dimple that does cut speaks for its walls. The measured figure reports by
   its limbs and trunk the same way.
3. **The records kept are the ones the answer needs, in one order**: the ones not measured
   first (up to eight), then every shape that is the answer at some size of the asset (the
   shapes no other both stands in further and turns more than), the furthest standing first,
   then the rest by how far they stand in; at most 64. The facts say how many there were
   (`round_shapes`) and were kept (`round_kept`). With 64 fine columns and a three-sided
   spike, the spike is kept and is the answer (120°).
4. **The fix names the number that made the turn**, and how much of it holds the limit: a
   capsule's `rings` or `segments` (each recorded apart), a torus's `sides` (its tube) or
   `segments`, a cylinder's, a cone's or a lathe's; a sphere's `subdivisions` to the number
   that holds it (or, past five, that none does); a sculpt's `resolution` to the number that
   holds it. (A cone's message said its base turns, from one side to the next; since the second
   round it says what its faces turn, measured.)
5. **A shape nobody sees says nothing**: one with no triangle of its own in the finished
   model (a cutter that cuts nothing, a shape cut wholly away, a part switched off), exact,
   from the tie. A cutter that cuts speaks for the walls it left (`parts[0].shape.of[1]`).
   **A shape whole and wholly inside another part is still said**: no sound test of it is
   cheap. Its points all inside another closed part proves it hidden only when that part is
   convex (a concave one can let an edge out between two points inside it), and a part's
   finished mesh is many pieces merged, whose closure and convexity would each have to be
   found first. The fix says to allow such an asset by name.
6. **The verdict does not move as the asset is turned**: the size a facet is seen against is
   the asset's greatest width (`width_m`: as first mended, from its first point to the one
   furthest from it, and on, four times, and since the second round the greatest distance to a
   millionth; it depends on distances only, is never more than the true greatest
   width and never less than half of it, and is it for a bar, a box, a ball and a disc), not
   its box's longest side. The ten-metre bar beside a twelve-sided column holds its verdict
   at every turn from nothing to a quarter in steps of 7.5°.
7. **Every rule has a test that fails when it is broken** (`facet_record.rs`, `facet.rs`,
   `sdf::tests::each_primitive_has_its_own_radius`,
   `check::tests::faceting_says_what_shows_and_what_holds_it`,
   `facts::tests::faceting_does_not_move_as_the_asset_is_turned`): the pick by turn among
   what shows (a spike that turns more than a column that stands in further is the answer);
   the cap and the order; every branch of a sculpt's radius alone; each term of a capsule's
   turn alone (3 and 32, 256 and 1, 5 and 9, 101 and 23); a cone's and a flared cylinder's
   radius; copies, jitter, scatters, leans, eggs; the taper, twist and bend said; the
   displacement said. Seeded, each caught by the tests named: the front not kept first and
   the cap at 63 (the records kept); a linear map not carried, or a copy's maps dropped (the
   same mesh, the ellipse, what cannot be measured); a ring's stand-in taken as built (the
   ellipse, both); an unseen shape kept (nobody sees, the sculpt); the ellipsoid's least
   radius for its curve, a stretch, a scale or a swelling ignored, a column's count ignored, a
   round cone's point taken (each primitive's radius); a capsule's rings dropped (every
   count); a cone's and a cylinder's bottom radius only (every count); the pick by stand-in,
   the unmeasured left unsaid, the count asked from 360° over the limit (the check's test);
   the size from the box (the turn test). One seed that did not compile is not counted.
8. An included recipe's round shapes carry their include's path (they hang on its record of
   what the recipe is built of, whose path is rewritten).
9. (The shape check) a style that asks for a shape language where neither the silhouettes
   nor the recipe could be read gets a finding that fails saying it was not measured; a
   style may allow it by name.

**Which level the facts speak for:** the finest. The far level is coarse on purpose and
records nothing; the levels between are the finest's triangles thinned by the LOD builder
and no record speaks for them (their facets are coarser than the finest's: what is said is
the finest level's).

**What it cannot know:** the facets of a shape tapered, twisted or bent after it was built;
of a torus's tube, a capsule's ends or a sculpt stretched unevenly; a sculpt's facets beyond
its cell against its tightest curve (a node's twist, bend, displacement and repetition are not
counted, and a primitive whose triangles were not asked within the record's limit is not
seen); whether a shape, or any part of it, is hidden inside another part (a ring is held to
its widest rim whether or not that rim can be seen: a cone whose base is sunk in a wider part
is held to its rim all the same, and the fix's way out for such an asset is to exempt it by
name in `[form.allow]`, which its words say); and a sculpt primitive past the 16,384
triangles asked whose every asked triangle went to its neighbours.

**Sepulcra again** (its 56 recipes, as before): 41 name something round, and in **39** (was 36)
a round shape whose facets show turns more than 20° a face; the median is still 90°; none is
not measured. Newly seen: `brazier_fire`, `chest_tomb`, `rune_obelisk` and `skeleton_runner`,
whose coarsest showing shape is now a sphere stretched unevenly (an egg, a skull): measured face
by face, its faces stand in three to four times further than the old figure from the edge turn
said, and over a 512th of the asset. Which recipe of the first 36 no longer shows was not
found (the size each is judged against is now its greatest width, and a sculpt speaks by each
primitive). Their coarsest showing shapes: a torus's tube in 14, a cone in 9, a sphere in 6,
a sculpt in 4, a capsule's ends in 3, a lathe in 2, a cylinder in 1. Its style still gives no
limit, so nothing fails.

#### Its second review

**A second model said not to merge the mends** (2026-11-20, of `9677811c`). Its truth was its
own: it carried each operation's map itself through 400 random chains of part operations,
includes and a finish (rings of 3, 5, 9, 31 and 101 sides), then measured the finished mesh
itself: how far each facet stands in from the true surface, and the turn between
neighbouring facets. **Spheres under any linear map are exact** (95 cases; the "three to
four times further in" above is true, 3.12 to 4.38), and **rings whose axis stays square to
them are exact** through includes, mirrors and the finish (141 cases). The verdict holds
under ten turns of every one of Sepulcra's props, the greatest width not moving at all.
**None of what follows is mended yet.**

1. **Major: a ring whose axis is no longer square to it is measured wrongly, and is still
   called measured.** Under a `lean`, or a turn by an angle that is not a quarter followed
   by an uneven scale, the ring is measured in its own plane, while its side faces follow
   the section square to the axis. Over 164 such cases the stand-in read up to 3.16 times
   the truth and the turn was off by up to 41° either way. With a limit of 20°: a cylinder
   of 24 sides leant by one records 15.00° where the mesh turns 20.75° (it passes and
   should fail); one turned 45° about z and then scaled twofold in y records 22.96° where
   the mesh turns 18.72° (it fails and should pass). "Exact on the ellipse for a ring under
   any linear map", above, is false for these. None of Sepulcra's 56 has such a ring.
2. **Major: the sphere's advice names too few subdivisions.** It takes each subdivision to
   halve the turn; the turns are 41.81°, 22.46°, 11.45°. A plain sphere held to 21.5° is
   told one subdivision and still fails; an egg (a sphere scaled threefold in y) held to
   20° is told two, still fails at 31.3°, and needs three. The other counts' advice held
   when followed (a cylinder, a lathe, a sculpt).
3. *Minor:* a shape that was not measured is said only once the measured ones pass (a torus
   scaled unevenly fails on its segments, and after that advice is followed fails again as
   not measured for its tube).
4. *Minor:* the wobbling rod's line is held from one side only (a tolerance of 0.017, which
   puts the stated 1.8% case past the line, passes both tests).
5. *Minor:* the greatest width reads short on some shapes (a plus of a bar of 1 m and one of
   1.6 m reads 1.0004 m; on 14 of Sepulcra's 56 up to 4.2% under a search), inside its
   stated bound, which only makes the check stricter.
6. *Minor:* past eight shapes not measured, the others are left out of the counts.

**The prop that stopped showing is `grave_bell`.** Its bell, a lathe of twelve segments 0.135 m
in radius, stands 4.60 mm in. Against the longer side of its box (2.010 m) the line was
3.93 mm and it showed; against its greatest width (2.648 m) the line is 5.17 mm and it does
not, which is right by the rule (about nine tenths of a pixel at 512).

Not settled: whether the kept order can drop the answer (it needs more than 56 records in
front, which only a contrived recipe gives). Not checked against the mesh: cones, lathes
with a slope, a torus's ring of segments, copies with jitter or by scatter, a sculpt's
stand-in.

#### What was mended, second round

(2026-11-20, by a model that wrote none of it; each finding seen first with the reviewer's
probes, each mend held by a test that fails on the code before it, and each fault seeded back
once. Not reviewed yet.)

1. **A ring is measured face by face round its axis, under any linear map.** The cause: the
   ring's polygon was mapped and measured in its own plane, while the faces that show run
   between edges along the profile, so they follow the section square to the *mapped axis*,
   which a lean, or a turn followed by an uneven scale, tilts away from the ring's plane. Now
   a ring keeps its profile, read off the built mesh (the edges of the column of vertices at
   its first vertex's angle; one edge for each direction, the widest), and every band of faces
   is rebuilt from it: each face is planar (an isosceles trapezoid, or a triangle at the axis),
   its normal is carried through the map by the map's inverse transpose, **the turn is the
   angle between neighbouring faces' normals**, and **a face stands in** by its gap as built
   (from the chord at its wider rim to the arc, along its normal) over the length of its
   carried normal: exact for planar faces under an affine map, since parallel planes stay
   parallel and the distance between two goes as one over that length. For a wall that is the
   reviewer's projection along the mapped axis; and it says what a sloped band is, which the
   projection did not: **a cone, a flared cylinder, a lathe's slope, a capsule's ends round its
   axis and a torus round its axis are measured the same way**, their faces' own turn and their
   own stand-in from the surface of revolution between their two rims. A consequence, as built
   and not only under a map: a sloped band's faces turn less than a wall's
   (`2·asin(cos a · sin(180°/n))`, `a` the faces' slope from the axis): a tall cone of four
   sides turns 87° to 89°, not 90°, and a torus round its axis turns by its band nearest the
   equator. The cone's message says what its faces turn, no longer its base. **Still not
   measured, and said:** a capsule's ends from one ring to the next and a torus's tube from
   one side to the next, stretched unevenly (the model could measure them the same way and
   does not yet), and a sculpt stretched unevenly. A limit of the definition: looked at down
   its axis, a flat cone's base outline turns a full side at each corner while its faces turn
   much less; what is measured is the faces. (Mended in the third round: the rim is measured
   too, and a ring is held to the greater.)
   **Held** by `tests/facet_truth.rs`, the reviewer's probe kept with a truth of its own (it
   carries every map from the operations' definitions and measures the finished mesh; it calls
   nothing it checks): one chain in four of the 400 by default, all 400 `#[ignore]`d, now drawn
   over cylinders, flared cylinders, cones, spheres, capsules, a lathe with a wall, a bell
   lathe that slopes every way, and tori; the review's named cases (a cylinder of 24 sides
   leant by 1 and by 0.4, and one turned 45° about z then scaled twofold in y: 20.75°, 16.10°,
   18.72°, record and mesh alike); copies whose maps come from a seed (an array with a jitter of
   turns and scales then an uneven scale; a radial with jittered turns then a lean; a scatter
   then a lean), each copy's map fitted to the mesh from the shape built alone. Over all 400
   every case is measured, the stand-in within 0.12% of the mesh and the turn within 0.003°
   (record over mesh: cylinders, 95 cases, 0.99885 to 1.00000; lathes, 90, 0.99896 to 1;
   cones, 55, 0.99974 to 1; tori, 57, 0.99969 to 1; capsules, 51, 0.99995 to 1; spheres, 52,
   0.99995 to 1.00002: the f32 of the mesh). The reviewer's own probe, unchanged, now finds
   every leant cylinder and lathe exact; it still flags 39 leant capsules, every one where the
   record is the higher: its truth counts a capsule's walls only, and the record also counts
   the faces of its ends round its axis, which a lean can make turn more (the probe here counts
   them).
2. **Advice is measured before it is given.** The cause: the fix assumed that each subdivision
   halves a sphere's turn and that every other count's turn goes as one over it; neither holds
   (41.81°, 22.46°, 11.45°; an egg's falls more slowly; an ellipse's does not go as one over its
   count). Now every record carries what measures it again (`Round::turn_at`: the same maps and
   the same faces; a sphere rebuilt at that count; a ring's bands at that count, its first
   vertex where its builder puts it), and the fix names a count only once that count has been
   measured to hold: it starts where a turn going as one over the count would hold, steps down
   while the count below holds too and up while it does not, within a work limit (40 million
   faces measured; past it, and for a record made by hand, it names no count and says why).
   When no count up to the most a shape takes holds the limit, it says so, with the turn at
   the most. The fix reads "give the sphere 2 "subdivisions" (it has 0; at 2 it turns 11.4° a
   face, measured as this was)". **Held** by `tests/facet_advice.rs` (specula-studio): every
   kind's advice followed at limits just above and just below the turn of several of its counts
   (a plain sphere, and spheres scaled `[1,3,1]`, `[2,1,0.5]` and turned then scaled; a cylinder
   scaled, leant, and turned then scaled; a cone scaled; a torus's segments scaled unevenly and
   its tube scaled evenly; a capsule's segments turned and scaled, and its rings; a bell lathe
   scaled and leant; a sculpt), each failure's advice followed once and passing; and where no
   count holds, the most allowed still turning more than the limit.
3. **Every shape not measured is said in the first answer**, beside a measured one that fails:
   all of them by path (the eight kept) and how many more there are.
4. **The wobbling rod's line is held from both sides**: within it (1.8%, at each wavelength)
   the rod's length is cut out, its points meeting; past it (3% and 6%) it is pressed.
5. **The greatest width is the greatest distance between two points**, to a millionth. The
   cause: four sweeps from the first point find a local greatest; from an end of a plus's
   shorter bar the furthest point is that bar's other end, and the sweeps stay on it (1.0004 m
   for 1.6003 m). Now sweeps from the first point and from the point furthest from the centroid
   give a lower bound, and every pair that could beat it is compared: with the points in order
   of their distance from the centroid, two are no further apart than the sum of those two
   distances, so a pair whose sum is within a millionth of the best found is not looked at, nor
   any after it. It costs the sweeps (eight passes), a sort, and the pairs left (none for a ball
   or a box), at most 20 million; past them it is never less than the sweeps'. It depends on
   distances only. Held by the plus, by sixty drawn clouds (bars, crosses, stars), and by 3,000
   small clouds of which the test counts those where sweeps from every start stop short, all
   against every pair.
6. **The counts are true whatever is kept**: `round_shapes`, and `not_measured` from the
   model's own count (`ModelExtras::round_not_measured`); and item 1 of the first round now
   says 3.1 to 4.4 for the sphere, and no longer that a ring's measure was exact under any
   linear map.

**Seeded back, each once, and what caught it:** faces' normals carried by the map and not its
inverse transpose (the drawn chains, the named cases, the seeded copies); the narrower of two
alike profile edges kept (the drawn chains, by a torus); a cylinder's first vertex put at a
lathe's (`a_ring_knows_where_it_starts_at_any_count`); a count named without being measured to
hold (all three advice tests); a sphere measured again without its maps (the sphere's advice); a
shape not measured said only when the measured ones pass (the check's test); the rod's line at
1.7% (the rod's test); the not-measured count capped at eight (`what_cannot_be_measured_says_so`);
the answers cut at 64 (`the_answer_is_kept_however_many_shapes_are_answers`); the pairs after the
sweeps left out (first not caught: the second sweep found the plus and the drawn clouds; caught
since by the small clouds).

**The kept order could drop the answer, and no longer can.** Built: seventy six-sided discs on
one spot, each leant a little more and scaled a little smaller than the one before, so that
each turns more and stands in less, and all show. Every one is the answer at some size; with 64
kept, the one that turns the most, the answer at the asset's own size, was left out. Now every
record that is the answer at some size is kept, past the 64 if it must be (those past it keep
no means of being measured again, so their advice names no count); only a recipe like this one
reaches it. Held by `the_answer_is_kept_however_many_shapes_are_answers`.

**A sculpt's figure is an estimate**, now held against its mesh
(`a_sculpts_figure_is_held_against_its_mesh`): a ball's facets turn 1.06 times the figure at a
resolution of 8 and up to 1.5 times at 48, and stand in 0.94 to 1.4 times as far (the dual
contouring's corners are off the surface by up to 1.5% of the radius at 8, and its faces are
not one cell wide). The check reads the figure, and its advice is measured by the figure, so
following it passes the check; that the mesh then turns no more than the limit is not what it
says.

**Sepulcra again** (its 56 recipes): 41 name something round; in 39 a round shape whose facets
show turns more than 20°, as before; none is not measured; the median is 87.5° (was 90°: its
tall cones of four sides turn 87° to 89° face to face). No verdict at 20° moved. Where the
coarsest showing shape changed: `bone_colossus` and `gate_iron` (another of their cones),
`urn_toppled` (another band of its lathe), and `shambler` (its lathe, whose sloped bands under
its own uneven scale turn 71°, past its skull's 56°). Their coarsest showing shapes: a torus's
tube in 14, a cone in 9, a sphere in 6, a sculpt in 4, a capsule's ends in 3, a lathe in 2, a
cylinder in 1. The greatest width grew by more than a ten-thousandth on 10 props (up to 4.4%: `candle_cluster` 1.376 to
1.436 m, `wreath_stand`, `rune_obelisk`, `chest_tomb`), changing no verdict. (The before is the
old ring figure, 360° over the count, and the old width, both recomputed on the same build.)

#### Its third review

**A third model said not to merge the second round, for one finding in the advice; the
measure of a ring itself it found sound** (2026-11-20, of `08406a9c`). Its own truth (the true
band sampled densely over each face, and the turn over every edge two faces share) agrees
with the record over 160 chains of cones of four slopes, flared cylinders, a sloped lathe,
tori, capsules and cylinders under turns, uneven scales, mirrors and leans, to two parts in
a hundred thousand and 0.0003°. The permanent truth test shares no code with what it
checks, and fails for each of five faults seeded one at a time (the map in place of its
inverse transpose; the ring's own plane; a band's rims swapped; the stand-in from the
nominal radius; the chord's factor dropped). **The 39 leant capsules the second review's
probe still flags are that probe's**: it counted a capsule's walls and not its end faces
round the axis; the record is right. (What follows was mended in the third round, below.)

1. **Major: the fix can name a count that the build refuses.** The search for a count that
   holds the limit goes up to the count's range and does not know the limit on a part's
   triangles. A lathe of a 300-row profile and 8 segments, scaled unevenly, held to 1.2°: the
   fix says to give it 162 segments, "measured as this was", and building that is refused (a
   part of 97,848 triangles; at most 65,536). At 2° it names 98, which builds. None of
   Sepulcra's props reaches it.
2. *Minor, and a choice now made:* **a sloped band is held to the turn between its faces,
   which is not what its outline shows from above.** A cone of 8 sides, radius 1 and height
   0.2 records 9.3° and 16 mm in, where its rim from above turns 45° and stands 76 mm in; a
   round tower of 32 sides under a shallow cone of 8 passes a limit of 20° at 12.3°, though
   its roof from above is a plain octagon. Two sentences above are false for sloped bands
   (that the stand-in is "what is seen in a silhouette"; "a pixel of the studio's
   silhouettes"). In Sepulcra 7 records differ by a quarter or more and no verdict flips at
   20°, 30° or 45°. **The lead's decision: a ring is held to the greater of the two, the
   turn between its faces and the turn of its widest rim seen down its axis**, since the
   check is about facets that show and a rim shows from above.
3. *Minor:* a `weld` wide enough to merge a ring's own points leaves the record as it was and
   wrong (a cylinder of 64 sides and radius 0.5 welded by 0.15 turns 19.7° and still records
   5.6°). It needs a weld near the length of a side; Sepulcra uses none.
4. *Minor:* past 512 shapes made, round shapes are dropped with nothing said (of 4,098
   cylinders the facts count 512), where the text above says 4,096 and "said".
5. *Minor:* "at a radius of" gives the record's largest radius, not that of the band that
   turns (a torus with a three-sided tube).

Not settled: whether an ordinary recipe can drive one advice search to its work limit.
Not checked: booleans; the full run of 400 chains; sculpts.

#### What was mended, third round

(2026-11-20, by a model that wrote none of it; each finding seen first with the reviewer's
probes, each mend held by a test that fails on the code before it, and faults seeded back
once each. Not reviewed yet.)

1. **Advice is only ever a count the build takes.** The cause: the search for a count went to
   the count's range and knew none of the limits a build holds a part and a model to. Now
   **the modeller records, for every round shape, the fewest and the most of its count it can
   be built with** (`Round::least`, `most`, `most_by`): its builder's own range (the same
   numbers the builder reads, kept with the record; the studio no longer has a table of them),
   and the greatest count at which every limit the build held its triangles to would still
   hold: the shape itself by its builder's own prediction (which the build checks first:
   against a part's 65,536 triangles and the model's room when it was made); every piece of a
   part its triangles were in after it, as each operation's check counted them (an array's
   and a radial's copies, a mirror that keeps both halves, a subdivision, a scatter's copies,
   a boolean's result), its share grown as the shape's own triangles grow (a ring's go as a
   line with its count: its builder is asked once what it makes alone at its fewest, and the
   line runs through that and what it made); the model's triangles at their greatest since it
   was made; and the recipe's own `budget.max_triangles`. The fix's search stops there; when
   no count up to it holds the limit it says "at the most it can be built with (108; past it
   the triangles one part may have would be exceeded) it still turns 5.6°". **Estimated, and
   said in the fix:** a sculpt's resolution (what a mesher makes is known only once it has
   made it: taken to grow as the square of the resolution), and a shape whose triangles pass
   through a boolean (its share of the result taken to grow as its own do; a boolean's own
   work limit is not counted). **Held** by `the_reviews_lathe_is_told_only_what_builds`: the
   review's lathe (301 rows, 8 segments, scaled `[1,1.7,0.6]`) builds at 108 and is refused at
   109; at 1.2° and at 2° the fix names no count and says the most turns 5.6° (by its rim seen
   from above, an ellipse of 1 by 0.6: by its faces alone 2° held at 98, as the review found);
   at 6° the count named builds and passes. And by `every_kind_is_told_only_counts_that_build`:
   a cylinder, a cone, a torus's segments and its tube, a capsule's segments and its ends, a
   bell lathe leant, a sphere and a sculpt, each copied in one place until its part's limit
   bites below its range: the most builds and one more does not (but for the sculpt, whose
   most is an estimate), and at limits just above and just below what the most turns the
   advice is followed, built and checked.
2. **A ring is held to the greater of two turns**: between its faces, as before, and of its
   **widest rim seen down its axis** (`Round::rim`: the rim's polygon, mapped, less its part
   along the mapped axis; every rim of a ring falls on that polygon scaled, so the widest is
   the outline from above). Its turn is the angle between the outline's sides at each corner;
   its stand-in is how far the rim's true curve (a circle carried through the map and seen so:
   an ellipse) stands out of each side, at the arc's middle, where the curve runs parallel to
   the side (an affine map keeps that). For a wall it is the section, and agrees with the faces
   to 1e-9; for a cone of 8 sides and height 0.2 it is 45° and 76 mm where its faces turn 9.3°.
   A ring is seen where either stands in by a 512th of the asset's size; it is held to the
   greater turn of those seen, and the message says which: "its faces turn 12.3° from one to
   the next" or "its rim, seen along its axis, turns 45.0° at a corner ... (its faces turn
   12.3°)"; the fix holds both of those seen at the count it names. The facts give `rim` with
   each record and `by` beside the answer. **Held** by the truth test, which now measures the
   rim itself (`rim_truth`: the corners of the widest profile row on the finished mesh, by
   their angle in the shape's frame, seen along the mapped axis; the outline's turn where both
   neighbours are a side away; the curve's stand-in by a search of 200 steps along each arc,
   not its middle): every drawn chain, the copies, the review's cone table plain and leant and
   stretched (`a_cones_rim_is_measured_seen_down_its_axis`), and the booleans below, within
   0.02° and 0.2%. (The truth's first version took two corners above one another for two, by
   rounding their angles, and was wrong at a pentagon's corner: found, and mended there.) The
   two sentences the review found false for sloped bands (`Round::sag`'s; "a pixel of the
   studio's silhouettes") now say what they measure.
3. **A weld that merges a ring's own points leaves it not measured**, said as "welded: a weld
   merged points of it". Before and after a `weld`, the distinct points of every round shape's
   triangles are counted; fewer after means it is no longer what its count made. One that
   merges only points at one place (a seam) leaves it measured as it was. Held by
   `a_weld_that_merges_a_rings_points_is_said` (64 sides of radius 0.5 welded by 1 mm, by 6 cm
   and by 15 cm).
4. **Round shapes past what one build records are counted and said**
   (`ModelExtras::round_not_recorded`, in `round_total`): past 512 shapes' records, 8,192
   slots or 4,096 round shapes, each is counted; the facts say `not_recorded`, and the check
   fails on them as not measured ("65 round shapes made past what one build records were not
   recorded, so not measured"). Held by `round_shapes_past_the_records_are_counted` (nine
   includes of 64 columns and a tapered one: 577, of which 65 are not recorded).
5. **"At a radius of" is the radius of the band that turns** (`Round::turn_radius_m`: its
   wider rim's furthest from the axis, square to it): a torus with a three-sided tube reads its
   inner wall's. The rim's message gives the rim's.
6. **All the advice one check gives is bounded together**, at 8 million faces and rim corners
   measured (`MOST_ADVICE_WORK`; was 40 million for each search), counted before each is done
   and none done past it (then no count is named, and the fix says why). The search is now
   short by construction: it stops at the most a part can be built with, and a part's
   triangles bound its maps times its count times its profile. Counted
   (`faceting_advice_work`): on Sepulcra's 56 at limits of 20°, 5° and 1°, 246,763 in all, the
   most for one check 54,400 (`grave_mound`); a torus of three by three copied 21 ways each
   stretched its own way (21 maps, a count that builds up to 512), at 0.9°, 2° and 7°, within
   the bound and within a budget of 1.5 s a check. Held by
   `the_advice_work_is_bounded_for_the_whole_check`.
7. **Booleans in the truth test** (`booleans_keep_records_that_hold_against_the_mesh`): a
   nine-sided column with half of it cut away by a box, a box with a hole cut by a
   seven-sided column taller than it (the cutter's record speaks for the walls), and a union
   of a column with a narrower one turned and standing half inside it. Each record is measured
   and holds against the faces and rim corners the result kept, measured by the truth on the
   faces whose corners lie on the ring's profile and whose normals point from its axis (faces a
   cut crosses, which have corners inside them, are left out).

**Sepulcra again** (its 56 recipes): 41 name something round; in 39 a round shape whose facets
show turns more than 20°, as before; none is not measured; the median is 90.0° (87.5° before:
its four-sided cones, whose faces turn 87° to 89°, are held by their rims seen from above, 90°).
No verdict at 20° moved; at 45° one did (`urn_toppled`). The coarsest showing shape is now held
by its rim in 12: four-sided cones in `bone_colossus` (another cone than before, 89.0° to
90°), `candle_cluster`, `candle_shrine`, `fence_iron_broken`, `fence_iron_corner`, `gate_iron`
(another cone), `graveyard_fence` and `wraith` (87.1° to 89.4°, all now 90°); `lantern_dead`'s
six-sided cone (56.6° to 60°); `shambler`'s lathe (71.1° to 73.4°); `urn_toppled`'s lathe
(44.9° to 49.8°); and `mausoleum_domed`'s eight-sided cylinder (45° either way, now said by its
rim). Where Sepulcra's counts can be built with less than their range: its spheres in
`grave_marker_wood`, `grave_mound` and `wreath_stand` (4 subdivisions: a part's or the model's
triangles), and its recipes with a `budget.max_triangles` (`graveyard_fence`'s cone 19 sides,
`wraith`'s cone 31 and lathe 37, `shambler`'s lathe 30, `rune_pillar`'s torus 104 segments and
39 sides; their sculpts' resolutions, estimated).

**Limits that remain:** a sculpt's most resolution and a boolean's share are estimates (said
in the fix); a boolean's own work limit and the coarse far level's build are not counted
toward the most; the most leaves room for the model's triangles as the build logged them after
the shape was made, taking its share at the most a check counted; a cut ring is measured as the
whole ring (exact where what is kept still has neighbouring faces and corners, an overstatement
where it has none); the rim of a ring is its widest row's, and a lathe whose profile has
several rows at its widest is one rim seen from above.

#### Its fourth review

A model that wrote none of it (2026-11-20) **said not to merge it**. The measure of a ring and
its rim held against a truth of the reviewer's own (the convex hull of every finished vertex
seen down the mapped axis, the ellipse sampled at 20,000 points: over 200 random chains of
uneven scales, turns, leans and mirrors on cylinders, cones, a waisted lathe, tori and
capsules, the worst turn 0.0001° out and the worst stand-in five parts in a million), "the
widest rim" is the right outline to hold a ring to, and the most a count can be is exact
under every limit on triangles it tried (a radial copy, a mirror, a subdivision, a weld, the
budget, the model's room, a scatter, the third review's lathe: each builds at its most and is
refused one past it). Sepulcra's counts are as stated, twelve props held by the rim (the
eleven named above and `mausoleum_domed`), and no mesh changed. What it refused it for:

1. **The fix can still name a count the build refuses: for work.** The most a count can be
   holds every limit on triangles and not the build's limit on work (1,500 million units),
   and work grows with the count: the far levels' simplification, assembly, operations on
   every vertex, the collider, and a texture's baking, which gets what the rest leaves. One
   lathe of 301 rows and 8 segments with a 512-pixel texture graph of two noises and two far
   levels builds; the fix names 108; at 108 the build is refused ("needs 1555437000 work
   units; at most 1500000000"). The same with a 256-pixel graph of ten noises, and with no
   texture under four far levels, hard shading and eight or more `ao` steps. None of
   Sepulcra's 56 is such a recipe. "Limits that remain" above names a boolean's work and the
   coarse far level, and not this.
2. **Three of its rules are held by no default test**: with the budget's branch taken out
   the fix names 256 and the build is refused over its budget; with the model's room taken
   out, 129 and refused for the model's triangles; with a scatter's copies not counted, 256
   and refused at a part of 408,000 triangles; and every test passes under each. (As written
   all three are exact.) The test of counts that build covers copies limited by a part's
   triangles only.
3. *Minor:* a ring is held to its rim whether or not the rim can be seen (a cone's base
   sunk in a tower), and "what it cannot know" reads as a whole shape hidden.

Not settled by it: whether the slow test of advice (85 to 173 s for its file in a release
build on a busy machine) keeps inside the gate's time under sixteen threads; what the check
says at the advice's work bound on a real recipe. Not checked: booleans and sculpts at their
most, two round shapes that share a piece, an include with a budget of its own, the full
run of 400 chains, clippy.

#### What was mended, fourth round

(2026-11-20, by a model that wrote none of it; each finding seen first with the reviewer's
probes, each mend held by a test that fails on the code before it, and faults seeded back once
each. Not reviewed yet.)

1. **The most a count can be holds the build's work limit too** (`most_by`: "the build's work
   limit (1,500 million units)", and the fix says "past it the build's work limit would be
   exceeded"). Read where every unit is charged (`work.rs`, `recipe.rs`), a build's work is,
   charge by charge:
   - an operation on a piece (`ao`, `weld`, a displacement, a tint, a move: by the piece's
     vertices; a copy and a subdivision: by the triangles they make and the vertices);
   - the paint strokes (each the vertices of every untextured part), the assembly (every
     part's vertices) and each far level's simplification (every part's triangles);
   - the collider (its points: the finest level's vertices as assembled, split where faces
     turn past the smooth angle and at a texture's seams);
   - a coarse rebuild of the recipe, when a far level is one (the parts again with sides,
     segments and rings halved, no subdivision or displacement, and their assembly);
   - a boolean's, a sculpt's and a generator's own work, and a texture's bake, which is its
     graph's alone and does not depend on the model.

   With `n` the count built and `k` another, **`W(k) ≤ W(n) + (ρ(k) − 1)·S + P(k)`**, where
   `ρ(k)` is the most any count of the shape's own elements grows by from `n` to `k` (the
   greater of its triangles' growth as the triangle limits already bound it and `k/n`, which
   bounds a ring's vertices, rims, seams and edges, each a line in its count with nothing
   taken away; a sphere's are all `4^(k−n)`); `S` is every charge at `n` whose elements include the shape's:
   each operation on a piece holding its triangles, whole, and the paint, assembly and every
   far level's simplification of the parts holding them (charged at `n` or not); and `P(k)` is
   what may be charged at `k` and was not: the collider's points of those parts at three a
   triangle (the most there can be: how many a smooth angle splits moves either way with a
   count, and a turn at the angle itself splits by the rounding), less what they had; a far
   level's simplification where a coarse rebuild stood in at `n`; and the coarse rebuild,
   taken as the rest of it as it cost at `n` (or, where it was not made at `n`, as the parts
   and their assembly cost there) with what holds the shape at its coarse count grown whole.
   Each charge is by a count of elements, its elements other than the shape's do not change
   with its count, and a charge whose elements include the shape's grows by no more than
   `ρ(k)` times; so the inequality holds as long as every count of the shape's elements a
   charge sees grows by no more than `ρ(k)`: for every ring's builder, as built, subdivided and
   welded, at every pair of counts of a sweep, by `a_rings_vertices_grow_no_faster_than_its_count`;
   and against real builds by the drawn test below. **The most is the
   greatest `k` with `W(k)` at most 1,500 million**, safe and low: on every kind where work
   binds, the most said is 10% to 26% below the most that builds (a cylinder 132 against
   157, a cone 116 against 156, a lathe 87 against 97, a torus's segments 77 against 93 and
   its tube 28 against 33, a capsule's segments 75 against 92 and its ends 13 against 17, a
   sphere 4 against 4), most of it the coarse rebuild, which may be made at another count.
   **An estimate, and said** ("at another count its far level may be rebuilt coarse, and
   what a boolean, a sculpt or a generator costs there is known only once it is built"):
   where the recipe has far levels, no coarse rebuild was made whole at `n`, and a boolean, a
   sculpt or a generator was built (its coarse cost is not known before it is made); and, as
   before, a sculpt's resolution (its meshing's work is taken to grow as the cube of it) and a
   shape through a boolean (its work taken to grow as the shape's do). The bound is kept with
   each record (`Round::work_at`), and the build's own work is now in the model
   (`ModelExtras::work`).

   **Held** by `facet_work.rs`: `the_reviews_assets_are_told_counts_that_build` (the review's
   lathe with a 512-pixel graph of two noises: told 82, which builds; with a 256-pixel graph of
   ten noises: 73; with no texture, four far levels, hard shading and eight `ao`: 60; each
   built at its most within its bound, and the fix followed builds and holds);
   `every_kind_where_work_binds_is_told_counts_that_build` (the nine kinds stacked in one
   place under fourteen `ao` and four far levels: the most by work, built, the fix followed
   and built); and `the_work_bound_holds_on_drawn_recipes` (150 recipes from a fixed sequence,
   every kind, with operations, far levels, colliders, small textures, paint and a second part
   of a box, a column or a boolean mixed: at 443 counts from the one built to the most, every
   count builds and its work is within the bound; the bound is at the median 1.12 times the
   work and at the worst 1.96). Where the most is by work the test holds that it builds and
   not that one more is refused: the bound is low on purpose (`how_low_the_work_bound_is`,
   ignored, finds the most that builds by halving).
2. **The three rules no test held are held**: `every_kind_is_told_only_counts_that_build` has
   a row for the recipe's budget beside a second part, for the model's room after two more
   parts and for a scatter's copies (the review's recipes); each builds at its most, is refused
   one past it for the limit named, and the advice either side of what its most turns is
   followed and built.
3. **The slow test is cheap by what it builds**: each kind's row is under a budget that bites
   at a few thousand triangles (each kind's growth through the budget's branch) and one
   cylinder's copies hold the part's limit; the rows at a part's limit for every kind are
   `every_kind_is_told_only_counts_that_build_at_a_parts_limit`, ignored. Counted in
   triangles built: 1,378,436 before; 1,154,106 now, of which the nine kinds are 130,664
   and the review's row at the model's room (131,072 triangles a build) 678,250. In a debug
   build on a busy machine `facet_advice.rs` now runs in 32 s and `facet_work.rs` in 44 s
   (most of it the builds at the work limit, about 1.5 s of one core each by the limit's
   own calibration).
4. **A rim that cannot be seen is held all the same**, said in "What it cannot know" above and
   in the fix of a ring ("or if its rim is hidden (a ring is held to its widest rim whether or
   not it can be seen, as a cone's base sunk in a wider part)").

**Faults seeded back**, one at a time, each caught: the work limit's check taken out
(`every_kind_where_work_binds_is_told_counts_that_build` and the review's assets: the most
went back to the part's limit); the operations' work not charged to the shapes in their piece
(all three of `facet_work.rs`); the collider's points held to the counts' growth and not to
three a triangle (the drawn test: a torus of 12 sides at a smooth angle of 30° splits by the
rounding, and spent 3,721,520 where that bound said 3,706,040); the texture's bake left out of
the work at the count built (the drawn test and the review's textured lathe); the coarse
rebuild that was not made at the count built taken as nothing (the drawn test: a recipe whose
far level is rebuilt coarse at 7 and not at the count it was built with); `k/n` left out of
`ρ` (`the_growth_takes_the_counts_ratio`: no recipe drawn needs it, since every ring's
triangles grow at least as fast as its count does where its vertices grow faster, but the
rule is the code's); the budget's branch, the model's room and a scatter's copies each taken
out (`every_kind_is_told_only_counts_that_build`: the most went past the limit the row names).

**What the review did not check, checked** (probes, release builds):

- *A boolean and a sculpt at their most*, which the fix says are estimates: of 54 drawn (a
  column cut by a box, a lathe joined to a box with far levels, a sculpt's ball, a sculpt's
  ball and slab with far levels, each copied up to 60 times), 53 build at their most; one
  sculpt (said 19) is refused for a part of 66,804 triangles, 2% over: its triangles grew
  faster than the square of its resolution. That is what "estimated" says.
- *Two round shapes that share a piece*: each count's most is with every other count as it
  is. A torus copied eight times builds at 512 segments with its 8 sides, and at 64 sides
  with its 12 segments, and not at both. The fix names one count at a time, and now says so
  ("it builds with every other count as it is now"); the check on the rebuilt asset names
  the next. Two columns in two parts, each told 82 by its own part's limit, build together.
- *An include with a budget of its own*: an included recipe's budget is not checked by the
  build (a gem of 100 triangles' budget, included, builds at 156), so it holds nothing and
  the most is its range; as the build, so the advice.
- *The full run of 400 chains* (`facet_truth`, ignored): passes (release, 2.7 s).
- *What the check says at the advice's work bound*: on no recipe could the bound be reached.
  The search stops at the most a part can be built with, and a part's triangles bound its
  maps times its count times its profile: the review's heavy torus (21 maps, a count that
  builds to 512) at limits of 0.05° to 0.9° measures 53,760 faces and rim corners and says
  "cannot hold the limit: at its most (512) it still turns 2.5°", and Sepulcra's most is
  54,400 against the bound of 8 million. What it says past the bound ("could not be measured
  here, so no count is named") is held by the check's unit test.

**Sepulcra again** (its 56 recipes): as before. 41 name something round, 39 are held over 20°,
none is not measured, the median is 90.00°, 12 are held by their rims (the same twelve), and
the check fails 39 at 20°, 36 at 45° and 39 at 5°. None of them is near the work limit.

**Limits that remain:** the most by work is low by design, by 10% to 26% where work binds,
mostly for a coarse far level that may be rebuilt at another count; it is an estimate where a
recipe with far levels, a boolean, a sculpt or a generator made no coarse rebuild at its
count; the collider's points are taken at three a triangle; a sculpt's resolution and a
shape through a boolean remain estimates, and a sculpt can be 2% past its part's limit at its
most; two counts of one piece are each held with the other as it is.

**Not built:** pieces that pass through each other by
accident; a check for the figure's seams between its separately meshed parts (they share no edge, so
`seam_m` does not see them: the form views do).

## Shape language

How round, square or pointed an asset's outline is, as numbers (`specula-studio`, `shape`). Round
reads as friendly, square as sturdy, pointed as dangerous: a convention of character and prop
design, not a law. So it is **reported for every asset** (`studio_check`: `measures.thumbnails.shape`)
and **checked only when a style asks** for one.

- **The measure** (its sixth version, 2026-11-20, below: the fourth's **each part at its own scale,
  weighed by its thickness**, with the parts and the sides found from the shape). On three
  silhouettes of the asset (the taste checks' angles: front, side, three-quarter), each **512
  pixels** a side, the outline of the largest piece:
  1. **The parts.** The outline is smoothed by the shape's scale and its **joints** found:
     where it turns inward by 30° or more in one place (the foot of a stalk, an armpit, the
     gap between two teeth, a bottle's neck). Under each point of the outline the piece is as
     thick as the largest disc inside it that touches it there (an exact distance transform,
     and the discs no neighbour's disc holds). A point's part is as thick as **the most
     thickness about it once that has been level for six times itself** along the outline:
     from a box's corner the thickness rises to the box's and stays, so the corner is the
     box's; from the end of a limb it is level at once, so the end is the limb's, whether or
     not the outline turns inward where the limb meets the body; along a taper it keeps
     rising, to the taper's foot. It is not followed across a joint. (The level is tried on a
     ladder of thicknesses, each 1.05 times the last, with a table of range maxima: a pass over
     the part for each rung. Under four pixels a part is level only over 24 steps, with no half
     pixel to spare.)
  2. **The turning**: each part smoothed, and its direction taken along a chord, at its own
     thickness (a comb's tooth by the tooth, its back by the back), long straight runs
     straightened to within a pixel and a half first (a run that does not bow to one side,
     found in one walk round; its end is pulled back out of a corner's rounding where the next
     run turns from it by under 120°), and the net turn taken within a window
     **six tenths of the part's thickness** long. A box's window is three tenths of its
     shorter side; a plank's, three tenths of its width.
  3. **A corner or a curve.** A corner is turning in one place (15° to 45° within a window a
     third as long: each end of a corner cut off flat is wholly a corner). A curve is turning
     spread out, and is round however far it turns in all.
  4. **A corner's angle** is its window's net turn less the window's lopsidedness: what the
     two sides of the window turn counts only as far as both do. A box's corner is 90°; two
     kinks in one window (a cut corner) are one corner of their sum; the mouth of a slot in a
     disc is a right angle, the rim's own turn being on one side only.
  5. **Its class**: gentle under 45° (part of a curve, fading out by 80°: an octagon's
     corners), a point from 96° (wholly by 116°), square between. **A corner between two
     curves is never square**: the end of an oval or the horn of a crescent is part of a
     curve up to 70° and a point from 110°. "Between two curves" is two pieces of positive
     evidence, both read from the smoothed outline: no straight run near the corner (a
     window that turns under 3° to 6°), and the two sides of its window bending (by 3° to 7°
     over each side, out to twice the window). A corner with neither is read by its angle, so a
     side that was not found never makes a right angle a point.
  6. **Its weight.** Only outward turning counts (a notch, a slot, the inside corner of an L,
     the cusp between two bumps of a cloud count for nothing). A step's turn is the turn
     within its own window, and the window is as long as the part is thick: **a part's
     turning counts by its thickness.** A step takes its class from the corners near it of
     its own part, not across a joint, and only of parts at least half as thick as its own: a
     stalk's tip is not its rim's corner. A point
     counts double.

  The shares (`round`, `square`, `pointed`) sum to 1; `leading` names the largest; `convexity`
  is the outline's area over its hull's; `corners` counts its corners of 60° or more (an L has
  five). The three silhouettes' means are the asset's.
- **Held at every degree.** `crates/specula-studio/tests/shape_families.rs` turns some 340
  shapes through a quarter turn, every degree, plain, mirrored and shifted by part of a pixel
  (360 masks each), and holds what is said here (every fifteen degrees in the default run; every
  degree in its ignored test, and `table` writes the numbers); among them every probe shape of
  the fourth and fifth reviews. Beside them, a corpus of 162 common assets (the sixth version's
  103 and its sixth review's 59) and forty more held back and read once say how often it reads
  as a person would (below, "Its seventh version"). What the families read, by the least and
  most at every degree (the sixth version; what the seventh moved is in its section below):
  - **Round:** a disc, an egg, an oval of 2 or 3 to 1 (87% at the least), an octagon,
    capsules, a box rounded by a third of its shorter side or more (86% to 100%), a cloud, a
    disc with a slot (100%) or a notch (60%), a balloon on a string, a lollipop, a snowman with
    stick arms or thick ones, a disc with one to four whiskers, an apple with a stalk 6 to 16
    pixels wide and a disc with a whisker of 30 pixels (97% to 100%), a figure of a ball head,
    a box body and capsule limbs (70% to 81%; with diagonal arms 6 to 24 pixels wide, 81% to
    100%), in a T-pose (100%), with a round body (100%), a sheep (99%), a flask and a vase
    (80%), a tree of a ball on a trunk, a heart (69%), a disc with ten smooth lobes (98%), a
    star with rounded tips, lenses with tips of 110° and 130°. A hexagon is between round and
    square and stays there (61% round).
  - **Square:** a box, an L, a cross, bars to a fourteenth as thick as long, a table on thin
    legs (90%), a box rounded by a tenth of its shorter side or less or cut off by a seventh of
    it or less (87% to 100% on boxes of 0.6 by 0.6 to 0.8 by 0.2), a pentagon (86%), a house
    (75%), **a box whose edges wobble by half a pixel to three (93% to 100%)** and by four
    (leading, 55% at the least), a plank whose edges wobble (64% at the least), **combs whose
    teeth are 20 pixels or more (81% at the least)**, a box with a thick limb, a hammer, a barrel
    (83%), gears with square teeth, **bottles (with a square shoulder 90%, a curved one 66%, a
    long neck 53%)**, a mushroom (53%), a dome on a flat base (49%); since the seventh version
    a pedestal, a shelf with a cornice, a box with a slab overhanging it, a block with a ledge,
    square rolls on a box (100%) and a staircase (83% at the least).
  - **Pointed:** a triangle, stars of three to sixteen points, a spike of 15° (63%), crescents
    (70% to 74%), a mace (95%), a pine of three tiers, ovals of five to one and more, lenses with
    tips of 50° and 70°, a figure with tapered limbs.
  - **Between, and steady there** (no share moves by more than a quarter; which leads says
    nothing): a tombstone and a heater shield (50% round, 50% square), a dagger (47% to 52%
    square, the rest pointed), an axe (46% to 50% round, 46% to 52% square), a figure with its
    arms at its sides (48% round, 52% square), a key (49% to 55% round), a fence, a sword with a
    square guard (half square, half pointed), a sword with a ball pommel (a third of each).
- **Corners rounded and cut, on five proportions** (every degree, the sixth version):

  | box | rounded by a tenth of its shorter side | a sixth | a fifth | a quarter | a third |
  |---|---|---|---|---|---|
  | 0.6 by 0.6, 0.8 by 0.6 | square 99% to 100% | round 16% to 30% | 57% to 70% | 85% to 96% | 100% |
  | 0.8 by 0.4 | square 99% to 100% | round 12% to 26% | 51% to 67% | 81% to 92% | 99% to 100% |
  | 0.8 by 0.2 | square 98% to 100% | round 3% to 27% | 33% to 67% | 63% to 91% | 98% to 100% |
  | 0.8 by 0.1 | square 93% to 100% | round 1% to 46% | 20% to 61% | 46% to 92% | 86% to 100% |

  Cut off flat by a twentieth to a seventh of the shorter side, every box but the thinnest is
  87% to 100% square (0.8 by 0.1: 92% at a twentieth, 52% to 97% at a seventh); by a fifth,
  round (49% to 95%); by a third, eight-sided and round. A more rounded box is never the less
  round, a larger cut never the squarer. The thinnest, 25 pixels thick, rounded or cut by a
  pixel or so, reads up to 7% pointed at a few angles; no other rounded or cut box has
  anything of a point.
- **Ovals:** round to three times as long as wide (87% at the least); **four to one is on the
  line** (round 47% to 62%, leading round in 332 masks of 360, pointed in 28); pointed from five;
  **at no length and no angle more than a tenth square** (9%, an oval of five to one).
- **What it cannot say steadily**, measured:
  - In the bands above (a rounding of a sixth to a quarter of the side, a cut of a fifth) the
    share moves with the angle by up to a fifth on a box of 0.8 by 0.4 or squarer, by up to a
    third on a plank a quarter as thick as long, and **by up to a half on one an eighth as
    thick** (0.8 by 0.1, about 25 pixels thick at 512: its corner is a few pixels round, and the
    pixels decide). The thinner the part, the sooner a rounding or a cut takes it round.
  - **A part under about six pixels thick** (a comb's tooth under twelve pixels across, a
    fortieth of the silhouette) has its two corners smoothed into one end, and is read as a
    point (combs of teeth 6 and 8 pixels wide: 79% to 91% pointed). Teeth of twelve lead square
    in every mask (58% square at the least), of sixteen and more are square (87% at the least);
    until the seventh version short teeth of twelve led pointed in 5 masks of 360 and of
    sixteen in 9.
  - **A rounded stub on a body** (a sofa's arms, a scroll's rolls) shorter than six times its
    own thickness is judged at the body's thickness, and its round end, a half turn in one
    window, reads as a corner or a point: a sofa of parts each rounded by a third reads square.
    Two square corners have their rule since the seventh version; a round end has none. **The
    end of a slab under about a sixth as thick as the body it overhangs** may read as a point:
    a slab 17 pixels thick on a body of 113, overhanging by 0.08 of the picture, leads pointed
    in 28 masks of 360 (its square share 0.38 to 0.90).
  - **Five common assets with no thin part drift with the picture's size** (the sixth review's
    teddy bear, penguin, sunflower, pig and chess pawn): their mean share moves by up to 0.14 to
    0.24 at 256 to 384 pixels against 512, and the pawn leads square in a few masks at 256 and
    320. The cause is not traced.
  - **Shapes near half and half stay there**, and their lead says nothing (above).
  - **A body bristling with more than about a dozen hair-thin parts** (a disc with sixteen
    whiskers of one pixel) is not read at all. One to four hairs change nothing.
  - **Unsteady, and held as they read** (the most a share moves): a T, its stem on a bar,
    leads square or pointed by the angle (0.81); a star of sixteen shallow points (0.91), and
    one of twenty-four is wholly square, steadily (a person would say pointed); a
    lens with tips of 90°, between curve and point (0.64); a cumulus base of 3 to 1 (0.44); a
    club tapering to a half of its foot (0.26) or a third (0.55 since the seventh version,
    0.39 before); a box whose edges wobble by six pixels (0.54); a gear of eight triangular
    teeth (0.37); a disc with a notch, whose mouth's corners go between square and point (0.40:
    steady until its sixth version); since the seventh version a figure of a dog with tapered
    legs (0.20, 0.63 pointed at the least, where it was 0.09 and 0.74) and a cauldron (0.70).
  - A corner on a curve reads a few degrees over its own angle; holes are not traced. It reads
    outlines, not surfaces: a ball on a square plinth seen from the front is both.
- **It needs pixels.** A piece under 192 pixels across is not read at all (a thumbnail never
  is; it was 110 until the sixth version, and an oval on 160 to 200 pixels read up to 62%
  square), so the studio renders the three silhouettes again at 512 for it. From 192 up the
  sized shapes of the families test (26 of them since the seventh version, two ledges among
  them) read within 0.12 of 512 at pictures of 256, 320 and 384, and lead the same, but for a
  lens whose tips are right angles; the five assets above drift further. Thin parts are a
  limit of their own, in pixels and not in the shape's size: a comb's teeth under twelve
  pixels wide read as points at any size. Its cost is linear in the picture's pixels and the
  outline's length but for a table of range maxima, which grows as that length times its
  logarithm ("Its seventh version": at most 48 steps a pixel, 256 an edge pixel and about
  6e log2(6e) for e edge pixels, counted); a silhouette of 512 takes about as long as a disc for ordinary shapes, and fifteen
  times a disc at the worst found (a comb of one-pixel teeth, on a busy machine), on the
  caller's own thread, and is read anew
  at each call.
- **The rule.** `style.toml`: `[taste] shape_language = "round"` (or `"square"`, `"pointed"`),
  `shape_min_share` (0.5 unless given) and `shape_by` (`"outline"` unless given, or `"recipe"`:
  below, "From what the recipe is built of"): the check `shape_language` fails an asset whose
  share of that kind is under it, with both readings in its message and what to change in its
  fix; `[taste.allow]` exempts as for the other taste checks.
- **In the presets.** A base style may carry the ask (`Preset::shape`), and the style configurator
  writes it with the rest. **No shipped preset asks for one now**: `storybook` asked for round
  until the measure's third review (a ball on a string would have failed it), and a moonlit
  graveyard, a muted or a noir game and the neutral stage are not one shape.
- **What it says of Sepulcra** (2026-11-19, its 56 recipes through `studio_check`; **not counted again for the fifth version**, which was measured on drawn shapes only; by the
  fourth version): **29 lead pointed, 14 round and 13 square** (`grave_rock` wholly round,
  the wraith 0.80 pointed, the angel 0.63 pointed, the crypt 0.59 square, a tombstone 0.41
  pointed with the rest shared, the fallen pediment a third of each). (By the third version: 30 pointed, 20 square
  and 6 round; by the measure before its second review: 31 square, 18 pointed and 7 round.) A
  graveyard of crosses, spires and iron: no check is asked of it.
- **Its first review** (a model that did not write it, 2026-11-19) **said not to merge it.** The
  measure then counted the corners of a straightened polygon with hard lines between the classes:
  a box rounded by an eighth of its size was round upright and square turned six degrees; a
  capsule was pointed (its round end merged into one corner of 180°); a bar was square or pointed
  by the angle; a hexagon, whose corners sit on the line, flipped; and a failed check never
  reached the critique, because no pass of the critique owned it (nor the form checks: they have
  a pass of their own now, and a test holds every check to a pass). The measure was written
  again as above, and its test turns every shape through a quarter turn. One finding is left as
  it was: the style configurator cannot add a key to an existing `style.toml` that writes its
  tables as dotted keys at the root (`taste.thumb_px = 64`); it refuses with a structured error
  and leaves the file untouched, as it does for every key of a preset. **That rewrite's review is the next.**
- **Its second review** (another model, 2026-11-19) **said not to merge the rewrite**, with three
  major findings, each reproduced here with the reviewer's own probe before it was mended. **A
  box rounded by a sixteenth of its size read 21% round at one angle and 89% at another, a degree
  apart**: the shape's size was the longer side of the box round it, which grows by two fifths as
  a square is turned onto its corner, and every length of the measure is a share of the size (the
  same corner was a curve at one angle and a corner at another); the size is the greatest width
  now, the bands between the classes are wider (45° to 80°, where 50° to 70° was a cliff), a
  curve is no longer made a polygon before it is smoothed, and it is measured on 512 pixels,
  where what is left of the swing is half what it is on 256. **A spike read under half pointed,
  the sharper the less**: its tip turns under 180° and its base's two corners 90° each, so by
  turning alone no thin spike can lead pointed, and the check's own advice ("spikes") failed the
  check; a point counts double now. **A disc with one slot cut in it failed "round"**: the
  slot's four right angles outweighed the disc's whole turn; only outward turning counts now.
  Minor: the module's own text gave other numbers than its constants; a thumbnail of 64 pixels
  read a square as round at one angle in five where this page said it still told a disc from a
  box (under 110 pixels nothing is read now, and the taste measures no longer fall back on the
  thumbnails); two ranges on this page were narrower than what a finer sweep found. It found
  sound: every edge case (no panic, no share out of range), the cost (nothing quadratic), the
  wiring into the check, the critique and the studio's renders.
- **Its third review** (another model, 2026-11-19) **said not to merge those mends.** The second
  review's findings were gone by their own probes at 512 pixels (a box rounded by a sixteenth
  now moves by an eighth, a spike is 63% to 72% pointed, a slotted disc is round), and twenty
  kinds of shape held their lead at every degree of turn. And the mends had brought two faults
  of their own. **A corner cut off flat by about a fifteenth of the size or more read as
  round** (a chamfer is two turns of 45°, each gentle by the rule: a 0.8 by 0.6 box cut by 0.07
  of its size was 100% round at every angle), and the check's own advice for a square style
  led there ("bevels under a tenth"). **One thin part on a round body read as pointed** (its
  end turns right round, and a point counted double: a balloon on a string 52% pointed, a
  snowman with stick arms 71%, a disc with four whiskers 84%). Smaller: the greatest width tried one hull point in four
  and came out up to a fifth short on a sliver (every pair is tried now); a reading kept inside
  the measures went stale in a copy (it is read anew at each call); the time to read a
  silhouette was understated (4 to 13 ms each on a busy machine, and up to a second for a
  spiral or a comb of one-pixel teeth, on the caller's own thread).
- **Its fourth version** (2026-11-19; the owner, shown the three choices: "2 - 3 and I don't
  care if it takes longer": a fourth silhouette measure that weighs parts by their size, **and**
  the measure from what a recipe is built of). The three reviews shared one finding under
  their different ones: the measure weighed **how the outline turns**, with one window for the
  whole shape, and a person weighs **how much of the thing** is round, flat-sided or sharp. The
  fourth version keeps the turning and gives it what it lacked: every point of the outline
  belongs to a part with a thickness, is judged at that thickness and counts by it. It was
  tuned against one table of fifty-six shapes printed at every angle (the `table` test, which writes it to a file and is
  ignored), and then run through the third review's own probes before it
  was shown to anyone: sixty kinds of shape at every degree of a quarter turn, mirrored and
  shifted by part of a pixel, hold their lead in every mask at 512 pixels (boxes, bars to a
  fourteenth, an L, a cross, letters, crescents, stars, a gear, polygons, triangles of 30 to
  70 degrees, houses), but for a thick C with square-cut ends, which is a tenth pointed-led
  (its cut corners are of 77 degrees, on the line). (Three of that probe's shapes are cut by
  the picture's edge as they turn, and say nothing.) **What changed for the three reviews' cases**, by their probes:
  - the third review's cut boxes (0.05, 0.07, 0.09 of the size) pass a square style at 96% to
    99% square, and lead square in all 120 turned masks each (they read 0% square);
  - its balloon, cherry, lollipops, bomb and snowman pass a round style at 92% to 100% round,
    and lead round in all 72 masks each (they led pointed); two to sixteen whiskers of one
    pixel leave a disc wholly round;
  - bars to a fourteenth as thick as long, a table's legs and a comb's teeth are square (they
    read pointed, a documented limit of the third version);
  - **a convention moved**: a corner is judged at the scale of its part, so a box rounded by
    a tenth of its shorter side is square (it was round from a sixteenth of the whole size),
    and round only from about a quarter. A crate with softened edges is a crate.
  The check stays as it was made safe: for a style that asks by name, and no preset asks.
- **Its fourth review** (another model, 2026-11-19, of `6e9c490b`) **said not to merge the
  fourth version**: five major findings, each from a run at 512 pixels, mended in its fifth version (below).
  **What is written above this point is the author's account, and these are what it gets
  wrong:**
  1. **A plain box whose edges wobble by half a pixel reads 0% square at some angles** (at 36
     degrees: round 34%, pointed 66%; at 0, 9, 18, 45 and 72 it is 100% square). The
     straightening cuts its slanted sides into runs too short to be "sides", so its right
     angles take the rule for corners between curves, half curve and half point. What is a
     side must come from how the smoothed outline turns, and a missing side must never make
     a right angle a point.
  2. **The joint rule flickers on limbs and necks**, and where it misses, the limb is judged
     at the body's scale. A character (a ball head, a box body, capsule limbs) is 22% to 67%
     round as it turns and leads pointed in 102 masks of 360; a bottle with a curved shoulder
     leads round in 282, square in 76; an axe is 25% to 65% square. "Sixty kinds of shape
     hold their lead" does not cover a humanoid, a bottle or a tool. A part should be taken
     from the branches of the spine, not from the thickness along the outline.
  3. **The bands' stated swing of a fifth is false for a plank**: a bar of 0.8 by 0.2 with
     its corners rounded by 0.03 to 0.04 moves by a half as it turns, and its lead flips.
     Only the 0.8 by 0.6 box was tested.
  4. **The advice for a round style leads into a failure**: "a quarter of that part's
     thickness" (the thickness being the largest disc's radius) is an eighth of its width,
     where the measure asks for about a quarter of the width. A box rounded so fails "round"
     in every mask. (The third review's first finding, again.)
  5. **Thin parts on a thick body read as points**: a comb whose teeth are 6 to 16 pixels
     wide and a quarter of the picture long is 50% to 91% pointed. "A comb's teeth are
     square" holds for the test's short teeth of 20 pixels and not for these.
  Smaller: a short stalk (a tenth of its body's radius long) takes up to a quarter of a disc
  as "pointed", so "a thin stalk changes nothing" holds only for long ones; a sword and a
  dagger lead square, a mushroom and a dome on a flat base square, a ghost with a wavy hem
  pointed, and a tombstone and a heater shield sit at exactly half and half; two floors the
  tests assert hold only at the angles they sample; one step of the measure (the median of
  five) is held by no test; the worst case costs eight times a disc (a comb of one-pixel
  teeth: 137 ms), which this page did not say. It found sound: the distance transform
  (against a search on 3,000 masks), every edge case, the index arithmetic, the determinism,
  that nine single breaks of the code each fail a test, and about thirty game shapes that
  read as a person would. **Four reviews, four "do not merge".** The mends are the next
  work, by an agent that did not write the fourth version, and reviewed again.
- **Its fifth version: the fourth review's findings, mended** (2026-11-20, by an agent that
  did not write the fourth; each finding reproduced first with the review's own probe; every
  number here at every degree of a quarter turn, plain, mirrored and shifted). **Not reviewed
  yet.**
  1. **A box whose edges wobble: mended.** The cause was as the review read it: whether a
     corner "had a straight side" came from the runs the straightening kept within a pixel and
     a half, and a wobbling slanted side was cut into runs too short to count. A side is now a
     window of the smoothed outline that turns by under 4° to 8°, and a corner is read as one
     between curves only on two pieces of positive evidence (no straight run near it, **and**
     the sides of its window bending); with neither it is read by its angle. A box whose edges
     wobble by half a pixel to two is 95% to 100% square in every mask (it was 0% in some); a
     plank so, 59% at the least and leading square. Held by `tests/shape_families.rs` (eight
     noisy boxes, discs and planks); seeded with the old rule (a corner with no side found is
     soft) and sides found as strictly as the straightening found them, 15 of its claims fail
     and two of the module's tests.
  2. **Limbs and necks: mended, by a different cause than the review read.** The thickness
     profile along the outline was not the trouble so much as **what a part is**: a leg that
     continues a body's side leaves no joint at all in the outline, inward or by a leap, and so
     takes the body's thickness however the joint is found. A point's part is now as thick as
     the most thickness about it once that has been level for six times itself (a limb's end:
     at once; a box's corner: at the box's; a taper: at its foot), and joints are where the
     smoothed outline turns inward by 30° in one place (a property of the shape: it moves a
     pixel when the shape does). The review's suggestion, the branches of the spine, was not
     needed. The figure of a ball, a box and capsule limbs is 69% to 85% round and leads round
     in all 360 masks (it was 22% to 67%, pointed in 102); in a T-pose 100%; arms at its sides
     48% round, 52% square in every mask (between, and steady); the bottles lead square in
     every mask (a curved shoulder led round in 282, square in 76); an axe moves by under a
     quarter (it moved by 0.30 in a degree). Held by the families test; seeded with a part's
     thickness taken as the most along it (no plateau), 8 of its claims fail (the combs first).
  3. **The bands on a plank: mended where the cause was the code, and a limit where it is the
     pixels.** Most of a plank's swing came from a second source of corners: where two runs
     the straightening kept met at 30° to 40°, a corner for certain; the chords a small
     rounded corner is cut into meet so, or not, by the angle (a plank of 0.8 by 0.2 rounded
     by a sixth of its width was 6% to 61% round). It is gone, and a single turn of 45° is now
     wholly a kink (it was 0.68 of one), which is what the rule of certain corners was there
     for (a corner cut off flat). What is left grows as the part thins: up to a quarter on a
     box of 0.8 by 0.4 or squarer, a third to two fifths on a plank of 0.8 by 0.2, two thirds
     on one of 0.8 by 0.1 (above). Held by the families test, per proportion. **A convention
     moved:** a box is square to a sixth of its shorter side and round from about a quarter
     (it was round from a fifth); a corner cut by a seventh of the side is 95% square (it was
     79% to 98%).
  4. **The round advice: mended**, and every advice text is now tried: "a radius of a third of
     that part's width or more" for round; "rounded corners under a tenth of the part's width
     and corners cut off flat under a twentieth of it" for square; a spike of 30° for pointed.
     `the_checks_advice_leads_to_a_pass` does what each says to boxes of 0.8 by 0.6, 0.4 and
     0.2 (and the spike) and holds the check passing at the default share in every mask; the
     old "a quarter of that part's thickness" fails it.
  5. **Thin parts on a thick body: mended to a limit.** The cause was as the review read it:
     the smoothing and the chord were sized by the whole shape. Each part is now smoothed and
     its direction taken at its own thickness (in two looks: the first finds the parts, the
     second reads them). A comb's teeth of 12 pixels lead square (they led pointed), of 16
     with long teeth 96% square, of 20 and more square (79% at the least). Under 12 pixels (a
     part under six pixels thick) the smoothing's floor of two pixels still runs a tooth's two
     corners into one end, and it is read as a point: **a limit**, said above and held by the
     test as it is, so that a change to it is seen.
  Minor:
  6. **A short stalk: mended.** A step takes its class from the corners of its own part, not
     across a joint, and a stalk's tip is of the stalk's own thickness: an apple's stalk of 6
     pixels and a disc's whisker of 30 leave it 100% round in every mask of every degree (24%
     pointed before; a test). A rule that a step ignore the corners of parts under half its
     thickness was tried, and once the other mends were in, nothing at any degree needed it: it
     is not in the code.
  7. **Common assets**: a sword now leads pointed (in 348 masks of 360), a disc with ten smooth
     lobes is round (98%; it was wholly pointed), a heater shield leads square (57%). Not
     changed, and said above as what the measure is: a dagger is half square and half pointed,
     a mushroom and a dome on a flat base lead square (their brims are right angles), a ghost
     with a wavy hem is about half pointed, a tombstone sits at half and half.
  8. **Floors that held only at the sampled angles: mended.** The families test holds its
     claims at every degree, mirrored and shifted, in its ignored run (four minutes in release
     on a busy machine), and every nine degrees in the default one (half a minute in debug).
  9. **The median of five: not mended.** It is kept (now in the parts' first look as well),
     and still no test fails without it: seeded out, the module's tests and the families every
     nine degrees all pass. It is there for a disc that touches one step alone; whether it
     matters at every degree was not measured.
  10. **The cost: said.** On a busy machine, in one process: a disc 31 ms, a box 25 ms, a figure
     17 ms, a comb of 8-pixel teeth 32 ms, a box with wobbling edges 26 ms, the whole picture
     40 ms; **the worst found, a comb of one-pixel teeth, 354 ms: twelve times a disc** (a
     comb of one-pixel teeth with two-pixel gaps 7 times, a box with such a comb 5 times; the
     `cost` test writes them). The fifth version reads each outline twice and costs about
     twice the fourth for ordinary shapes.
- **Its fifth review** (another model, 2026-11-20, of `cf54bb37`) **said not to merge the fifth
  version**: four major findings, each from a sweep of a quarter turn at 512 pixels, plain,
  mirrored and shifted; two are worse than the fourth version, which it ran beside. None is
  mended in that version (its sixth, below, mends them). **What "Its fifth version" above gets wrong:**
  1. **The cost is not twelve times a disc: a coiled shape takes seconds.** The search for
     where a part's thickness levels off runs to the part's end for every step where it never
     does: a coiled wire three pixels wide takes 9.8 s, 303 times a disc (33 ms in the fourth
     version), and a comb of one-pixel teeth as tall as the picture 1.8 s. `studio_check`
     reads the measure twice on each of three silhouettes: a coiled rope or a spring costs
     about a minute.
  2. **"A corner between two curves is never square" is false for gentle curves.** The
     evidence asked of a curve is a bend of 0.4° to 1° a step, which an arc of a radius over
     about 140 pixels does not have: a lens with tips of 90° leads square in all 360 masks
     (38% to 59% square), a leaf is 35% square and a smooth teardrop 29%. The fourth version
     read all of them 0% to 4% square.
  3. **The short stalk is mended only at the widths that were tried.** An apple whose stalk
     is 9 to 11 pixels wide reads up to 30% pointed at some angles and round at others (the
     fourth version read it 22% pointed, steadily): a steady error became a flicker. The
     advice's "a stalk under half as thick as the body changes nothing" is false there.
  4. **The round advice fails the check again**, on a thinner part than the test tries: a
     plank of 0.8 by 0.05 with corners rounded by a third of its width is 39% to 91% round and
     leads square in one mask of ten.
  Smaller: a figure whose arms are capsules eight pixels wide still flips between round and
  pointed; a cloud (an oval with two bumps) leads pointed in every mask, a dog with tapered
  legs and a bell are two thirds pointed, a sunburst of 24 shallow points is wholly square;
  **five rules are held by no test** (the least length of a level stretch, the smoothing of
  each part at its own thickness, the median of five, a point's weight between 1.5 and 2,
  how straight a side must be), so that the mend of the comb's teeth is shown by none;
  **an oval drawn on 160 to 200 pixels reads up to 62% square** (the measure reads from 110
  pixels; everything holds at 384 and 512); the median is in the first look only, not "as
  well". It found sound: boxes with wobbling edges in other proportions and seeds; the
  square, cut and pointed advice; snowmen, pears, rings, lobes, crescents, stars, gears and
  combs of 12 to 16 pixels; about 28 of 38 common assets read as a person would; every edge
  case; no panic and the same answer twice. **Five reviews, five "do not merge".**
- **Its sixth version: the fifth review's findings, and how the measure is held** (2026-11-20,
  by an agent that wrote neither the fourth nor the fifth; each finding reproduced first with
  the review's own probe; every number here at every degree of a quarter turn, plain, mirrored
  and shifted, on a busy machine). **Not reviewed yet.** What changed in how it is held, not
  only in what it does:
  - **A held-out corpus, and a rate.** 103 common game assets as silhouettes (the fifth
    review's 39, the fourth's 24 not among the families, and 40 more across weapons, tools,
    containers, plants, animals, characters, vehicles, buildings, pickups and effects), each
    with the lead a person would give it, written down and committed before the measure was
    run on them (two letters where a person could say either: a chest, a barrel, a kite
    shield). **90 of 103 lead as a person would in every mask of every degree (87%), and 91 in
    most.** The fifth version, on the same corpus: 89 and 90. The misread
    ones are held as they read today (`MISREAD` in `tests/shape_families.rs`), so that a change
    to them is seen: a sword with a round guard and a ball pommel (leads round), a cumulus
    cloud, a fish, a cat sitting, a ghost with a scalloped hem, a bell, a club, a cauldron and
    an igloo and a castle tower (lead pointed), a tank (pointed in some masks), an aeroplane
    from above (square), and a disc with sixteen hairs (not read). Most are one convention: **a rounded end between two curves
    whose window turns 70° to 110° is half a point** (the soft band), and a cloud's, a fish's,
    a bell's, a club's and an igloo's ends are such. This is a heuristic: it is right about
    so often, not always.
  - **Every probe shape of the fourth and fifth reviews is a test** (183 more families, held at
    every fifteen degrees and in the ignored run at every degree, each to what leads, the least
    share and the most any share moves; the bounds are what this version measured at every
    degree, less 0.03 and plus 0.05).
  - **Thresholds free of scale, and a test of it.** The sized shapes (24 across the families)
    drawn at pictures of 256, 320, 384 and 512 read within 0.12 of 512 and lead the same
    (`a_shape_reads_the_same_at_every_size_it_is_read_at`), but for the lens with tips of 90°,
    unsteady at any size. The audit, a line a constant:
    - `ROUND_DEG`, `POINTED_DEG`, `SOFT_DEG`, `KINK_DEG`, `STRAIGHT_DEG`, `JOINT_DEG`,
      `CORNER_DEG`, `TRIM_TURN`: turns, within windows that are shares of a part's thickness:
      free of scale.
    - `WINDOW`, `KINK`, `SPAN`, `PLATEAU`, `PLATEAU_RISE`, `SIDED`, `THINNER`, `LADDER`,
      `POINT_WEIGHT`: shares and ratios: free of scale.
    - `CURVING_DEG`: was 0.4° to 1° **a step** (an arc of over 140 pixels never bent); now 3° to
      7° over each side of the window, which is a share of the thickness: free of scale.
    - `JOINT_EDGE`: was half a degree a step over the first look's reach (a share of the size),
      so the same neck needed 18° drawn large and 9° drawn small; now 15° over the reach.
    - `JOINT_MARGIN`: was six steps; now a third of the first look's reach.
    - `CHORD`, `SMOOTH`, `STRAIGHT_RUN`: shares of the shape's scale, with floors of the pixel
      grid (one step, two pixels of smoothing, eight pixels of run) for the pixels' steps.
    - The small window (`KINK`) was rounded to whole steps, at least two (a capsule's end
      read as a corner drawn small and a curve drawn large: the figure moved by 0.22 at 256);
      now read between steps, and at least `KINK_SMOOTH` (0.6) of the smoothing's deviation:
      as far as the smoothing spreads a corner, a floor of the pixel grid.
    - `STRAIGHTEN_PX` (1.5), `TRIM_PX` (0.5), `BOW_PX` (0.2): pixels, floors of the grid (a
      slanted side's pixels step by under a pixel).
    - `MIN_THICK` (4), `LEVEL_FROM` (1), `THIN_LEVEL` (24 steps): pixels and steps, floors of
      the grid: under four pixels the distances are too coarse to call a stretch level
      unless it is long. `PLATEAU_MIN` is gone (never bound: six times four is 24).
    - `MIN_SIZE`: 192 pixels across, measured (above, "It needs pixels").
  - **Every rule has a test that fails without it**, or it is gone. Seeded one at a time, the
    default test run: the median of five off, one smoothing for all parts, a point
    counting 1.5, straight windows of 4° to 8°, no rule of thinner parts, a level only from
    four pixels, no least length under four pixels, no bow test, no pulled-back ends, ends
    pulled back at sharp tips too (caught only by a test written after a first seeded run
    passed without it: `a_blades_tip_is_kept_at_every_degree`), no smoothing floor in the
    small window, a bend of 12° to
    30°, a joint's edge of 5°, no joint margin, the way round from the turning, a ladder of
    1.3 and kinks of 20° to 60° each fail at least one test (`seeds.txt` in the notes lists
    which). A guard meant to say nothing of an outline whose smoothing loops was never in
    force (a mistake of the fourth commit, said here because its message claims it) and is
    gone.
  - **Before and after**: the families' and the corpus's every-degree tables of the fifth
    version and of this one are compared, and every reading that moved by more than a tenth is
    listed in the version's notes: 48 families and 9 of the corpus moved by more than a tenth or changed which kinds lead (the largest are in the findings below and in "What it cannot say steadily" above).
  The findings:
  1. **The cost: mended, and shown linear.** The cause was as the review read it: the search for
     where a part's thickness levels off walked to the part's end from every step. It is now
     tried on a ladder of thicknesses (each 1.05 times the last), each rung a pass over the part
     with a table of range maxima: linear in the outline's length times the rungs. A second
     quadratic step the review did not name was found by counting work: **the straightening was
     Douglas and Peucker's rule**, which on a comb of one-pixel teeth peels one tooth at a time
     (63 million steps of 96). It is one walk round now (a run narrows the directions that keep
     every point within a pixel and a half, and goes on along its line). Every loop counts its
     steps (`of_mask_counted`), and a test holds the count under 48 a pixel of the picture and
     256 an edge pixel of the piece, on the coils, combs, spirals and fine branches of the
     reviews and since, the whole picture, and every family; and a coil of wire 2.5 pixels wide
     reads within a budget of half a second. On a busy machine a coil of wire takes 5.6 times a disc (303 before), a comb of one-pixel teeth as tall as the picture 15 times (34 before), the whole picture 2.6 times; counted, the most work found is 127 steps a pixel of the picture (that comb).
  2. **A corner between two gentle curves: mended.** The cause was as the review read it. The
     flanks' bend is now the turn in degrees over each flank (3° to 7°), which is free of the
     size, where it was degrees a step. A leaf is 0% to 17% square (35% before), a smooth
     teardrop 0%, lenses with tips of 110° and 130° round; **a lens with tips of 90° is not
     mended**: it is between point and curve and its square share moves from 0 to 0.58 with the
     angle, at every size (its flanks' windows turn by about 10°, the edge of "straight").
  3. **A short stalk 9 to 11 pixels wide: mended, and the cause found.** A stalk's own level is
     reached, or not, according as it is longer than six times its thickness, which a stalk of
     about ten pixels sticking out 31 just is; where it was, the stalk's tip was a corner of
     its own window, and the rim beside it, of the same part, took that corner's class at the
     rim's weight. A step now takes its class only from parts at least half as thick as its own
     (the rule the fifth version had removed as needed by no test: the stalks of every width by
     length are its test now). Stalks 6 to 16 pixels wide, 0.02 to 0.1 long: 97% to 100% round,
     at most 3% pointed, in every mask.
  4. **The round advice on a plank: mended** (by the other mends; the advice text is unchanged):
     a plank of 0.8 by 0.05 rounded by a third of its width passes a round style in every mask,
     and the advice is tried on boxes and planks from a square to sixteen to one, standing and
     lying, three crosses and an L, at a third, two fifths and a half of the width.
  5. **Thin limbs: mended.** A capsule arm 6 to 24 pixels wide on a figure: 82% to 100% round in
     every mask. The cause: an arm under four pixels thick could never be "level", so it took
     its body's thickness and window. A part may now be level from one pixel, over 24 steps at
     the least and with no half pixel to spare under four.
  6. **Common assets**: see the corpus above. Mended among the review's: a leaf, a teardrop, a
     mushroom with an oval cap (steady), a sword with a square guard (between, steady). Not:
     the cloud, the dog with tapered legs, the bell, the sunburst of 24 shallow points (wholly
     square), the kite shield and the chest with a round lid (steady leads now flip only at
     half and half).
  7. **Rules held by no test**: see "Every rule has a test" above. The least length of a level
     stretch (`PLATEAU_MIN`) is gone: six times the least thickness read was already its 24.
  8. **Smaller sizes: mended by not reading them.** A shape under 192 pixels across is not read
     (it was 110); from 192 the sized shapes hold. Thin parts are a limit of their own, by
     pixels and not by the shape's size (a comb's teeth under twelve pixels wide are points).
  9. **The documents**: this section and the module's header. The median of five is kept, and is needed: without it the families test fails.
  **Known and not mended** (held by the tests as they read, so that a change is seen): a T
  (its stem on a bar) leads square or pointed by the angle (a share moves by 0.81); a lens
  with tips of 90°; a cumulus base of 3 to 1 (moves by 0.44); a club tapering to a fifth of
  its foot (0.39); a box whose edges wobble by six pixels (0.54); a star of sixteen shallow
  points (0.47); a gear of eight triangular teeth (0.37); a disc with a notch, whose mouth's
  corners are now between square and point by the angle (0.40; it was steady: a regression of
  this version); a heater shield is half and half (it was 57% square).
- **Its sixth review** (another model, 2026-11-20, of `6f34a632`, held to a stated bar: it
  may refuse the measure for unbounded cost, a false sentence, a reading that swings inside
  what is called steady, a regression nobody listed, a rule no test holds, or a rate that
  is not what is stated; a steady misreading outside the corpus counts in the rate) **said
  not to merge it. None of this is mended yet.** Its judgement: better held than the fifth
  (its cost is bounded on the pictures the studio reads, its own numbers reproduce), and
  **as a measure no better than the fifth on assets it was not tuned on.**
  1. **Rules no default test holds**, and so "every rule has a test that fails without it"
     above is false. The seeds were caught by the families' sweep every nine degrees; the
     last commit made the default sweep every fifteen, and the seeds were not run again.
     Of 32 rules seeded one at a time, ten pass every default test: the median of five
     turned off and `STRAIGHT_DEG` at (4, 8) (both on the author's own list), and
     `CORNER_DEG` 45, `PLATEAU_RISE` 0.2, `JOINT_DEG` 40, `BOW_PX` 0.4, `STRAIGHT_RUN` 0.15,
     `MIN_THICK` 3, `CURVING_DEG` (2, 5), `ROUND_DEG` (50, 80).
  2. **The check's advice leads to failures.** Shapes that are all right angles, every part
     twenty pixels or more across (what the square advice asks for), read pointed at every
     degree: a pedestal (a box on a wider base) 77%, a bookshelf with a cornice 73%, a box
     with an overhanging slab 75%, a box with two rectangular rolls 100%. A sofa built as
     the round advice says reads 64% to 74% square. **The cause, traced: an overhang
     shorter than six times its thickness is judged at the body's thickness**, so its two
     corners of 90° fall in one window and become one point of 180°. The fifth version
     read them the same way.
  3. **Readings that swing inside what is called steady.** A staircase of five steps (the
     L's family, called square) leads pointed in 62 masks of 360, its square share from
     0.33 to 1.00. A comb of short teeth 16 pixels wide leads pointed in 9 of 360, where
     combs of twelve and more are called square. And **size still moves some assets** with
     no part under twelve pixels: a teddy bear's share by 0.24 at 256 pixels, a penguin's
     0.20, a sunflower's 0.20 at 320, a pig's 0.14, a chess pawn's 0.13 at 384 (the pawn
     leads square in 20 of 120 masks at 320). The claim holds for the 24 sized shapes it
     was tested on.
  4. *Minor:* wrong numbers above (the star of sixteen points moves by 0.91, not 0.47; the
     clubs' tips are a half and a third of their foot; the diagonal arms read 81% at the
     least). *Minor:* the stated bound on cost is passed by up to 1.15 times on long flat
     pictures (32,768 by 8), since a table in it grows as n log n; on 512 by 512 the worst
     of 70 masks is 0.91 of it, and the cost is bounded everywhere (four times a disc's).
     *Minor:* one long comment in the families' test swallows the notched disc's check, so
     it never runs.
  5. **The rate.** The author's 90 of 103 reproduces on its own set, whose leads were not
     changed after measuring; but its table was looked at in every pass of tuning, and 22
     of its 103 leads accept two kinds. **On 59 common assets of the reviewer's own, each
     with its lead written before measuring: 42 lead as a person would in every mask
     (71%), 45 in most; the fifth version scores the same.** Misread: a katana (round), a
     broom, a lantern, an owl, a duck, a submarine, a hot air balloon, a lighthouse, a
     watchtower on stilts, a saucer, a gold ingot and a scroll (pointed), a wardrobe
     (flips), a plump sofa (square). About seven share finding 2's cause; the rest follow
     the measure's stated conventions (a spike counts by its foot and a point double; an
     acute corner is a point; an oval past four to one comes to points).
  Found sound: both every-degree tables match the author's line for line; no mask passed
  the bound at the studio's size (coils, Koch curves, hatching, spirals, noise,
  checkerboards, single pixels); no panic and the same answer twice on 400 random masks;
  the fifth review's coil, stalk, thin arms and plank are mended; the earlier reviews'
  probes are in the tests. **Until it is mended, the rate to say beside this measure is
  "about 70% to 87% of common assets, lower on things with ledges, brims and overhangs".**
- **Its seventh version: the overhang's cause mended, and the measure held** (2026-11-20; made
  by one agent, which stopped before it could hold what it made, and finished by another that
  wrote none of it; neither wrote an earlier version). Every number below is from tables made
  on a clean tree, every degree of a quarter turn, plain, mirrored and shifted, release, on a
  busy machine, and both tables and every reading that moved are in the version's notes.
  **Not reviewed yet.**
  - **How it was held, and why that is said.** The first agent seeded faults into the source
    in loops that ran in the background beside its own last tables, and two of them raced; its
    last families table was read with a fault in the source (most likely `STRAIGHT_DEG` at 4
    to 8: with that fault seeded on clean code, a gear of eight triangular teeth reads down to
    0.75 round and a lens with tips of 90° 0.26 square, as that table had it). So its two
    "regressions" (the gear, 0.93 round to 0.82; the lens, 0.06 square to 0.20) were the
    fault's: **on clean code both read as before** (the gear 0.62 to 0.99 round, 0.93 on the
    mean, round in all 360 masks; the lens 0.06 square and pointed in 348). Its corpus table
    was clean (the clean run equals it byte for byte). Everything after was made again, one
    run at a time.
  - **The rates.** **On its own forty, the rate said beside the measure: 38 of 40 (95%) lead as a person would in every mask.** The forty were written by the first agent with the lead a person would give each, and committed (`3ea086c2`) before the measure was touched; they were read once on the final code (`fresh_table`, at `022af42e`, a clean tree). Misread, in every mask: a hamburger (pointed, 0.61) and a teapot (pointed, 0.64); why is not traced. The first agent had read them once before, on a build that may have held a seeded fault: 38 of 40 then too, the same two misread (two readings' least or most differ by up to 0.03). Nothing was changed after either reading. They are easier than the sixth review's 59: each has one lead (14 round, 14 square, 12 pointed), and they were written by an agent that knew the measure. On the corpus the tests hold (162: the sixth version's
    103 and the sixth review's 59 joined, the review's leads as it wrote them), which was read
    while this version was made: **91 of the 103** (90 before) and **45 of the 59** (42
    before) lead as a person would in every mask; 136 of 162 (`MISREAD` holds the 26 others as
    they read).
  - **The overhang: the cause, traced.** A slab, a base, a cornice or a stub is one part
    between the inward corners under it; the discs that touch its top and its underside are
    the body's, so `plateaus` finds no level at the slab's own thickness within six times it,
    and its end takes the body's thickness (132 pixels for a box of 0.44 by 0.51 at 512) and
    the body's window (a half of 40 steps, reaching 54). A 31-pixel end then lies wholly in the
    windows of its own middle steps, whose angle is its two right angles together, 151° to
    180°: a point.
  - **The rule** (`apart`). The corners are the peaks of the turn within the smoothing's own
    reach (0.6 of its deviation each way, at least a step), from 15°; two peaks of one sign are
    one corner unless the turn between them falls under half the lesser. Where two corners
    follow each other round the outline, no closer than the smoothing spreads either, and each
    is square at its own scale (its outward turn within half the distance to its nearer
    neighbour each way, by `ROUND_DEG`; an inward corner's is less than nothing), every step
    between them is also read in a window cut short of the farther corner, the middle of that
    window cut with it, and its angle and its weight move from the whole window's toward the
    cut one's by `s`, as square as the less square of the two corners is. **It is free of
    scale**: every length in it is a distance along the outline between two corners, or a
    share of one, or the smoothing's reach; every threshold an angle the measure already had,
    or a half; drawn twice as large, every distance doubles with the windows. Three tries
    failed first (in the first agent's notes): corners as runs of the body's small window,
    which holds both corners of a short end as one run; the cut made by shortening the window,
    which left windows that held both corners and not the inward one beside them, a point. (A
    separate test that both corners turn outward was in it; seeded away it changed no reading
    of 548 shapes, since each corner's own turn already asks it, and it is gone.)
  - **What it moved** (every reading whose mean share moved by more than a tenth, or whose
    leads changed, against the sixth version on the same shapes, every degree). **Better:** in
    the families, every box with an overhanging slab but one (below), the pedestal, the
    cornice, the ledge, the
    square rolls (63% to 100% pointed in every mask before; now square in every mask, 0.87 to
    1.00 on the mean), a
    pillar with a capital and base, the combs of short teeth twelve and sixteen pixels wide
    (square in every mask now); in the corpus, a watchtower on stilts, a lighthouse and a
    castle tower (pointed to square), a hot air balloon (pointed to round), a turtle and a pig
    (rounder: 0.65 to 0.83 and 0.90). **Steadier:** a staircase of five (square 0.72 to 1.00
    before, 0.83 to 1.00 now), a pillar (its swing 0.57 to 0.30), a turtle (0.26 to 0.02).
    **Worse, by how far a share moves as it turns** (the mean moved by less than a tenth or
    the other way): a box with a slab 0.04 thick overhanging by 0.08 (wholly pointed and
    steady before; now square in 332 masks, pointed in 28, square 0.38 to 0.90), and by 0.04
    (square 1.00 in every mask; now 0.86 at the least); a dog with tapered legs (pointed 0.74
    at the least, now 0.63); a club tapering to a third of its foot (its pointed share moves by
    0.55, 0.39 before); a pig (0.34, 0.20 before); and **a cauldron**, which a person reads
    round: wholly pointed and steady before, now round in 166 masks, square in 58 and pointed
    in 136 (pointed 0.02 to 0.72). A lantern a person reads square went from pointed to half
    round and half square (round in 258 masks), still misread. Each of these is the cut window:
    seeded away, the dog and the club read as before. They are held as they read now. No asset
    of the corpus that read as a person would reads otherwise. **`built.rs`'s readings did not
    move**: its tests' 120 outlines, each at 384 and 512 pixels, read the same to three places
    on the sixth version and the seventh.
  - **The sixth review's staircase was the picture's edge, not the measure.** Drawn as that
    review drew it, the staircase of five touches the picture's edge in 264 of its 360 masks,
    and all 62 in which it led pointed are among them; drawn at 0.8 of that size, wholly
    inside the picture, the sixth version reads it square in every mask (74% at the least).
    The review's ledge shapes reached past the edge in the same way. They are families now,
    drawn at 0.85, held as they read (at 0.85 the staircase still touches the edge in 71 masks,
    and reads square in all).
  - **Steady, or no longer called so.** The staircase and the combs of twelve and sixteen
    pixels are steady now (above). Not mended, and named in "What it cannot say steadily": the
    drift of five assets with the picture's size (cause not traced); a rounded stub on a body;
    the end of a slab under about a sixth of the body's thickness; and the readings above that
    the cut window made less steady.
  - **The advice is tried on what is not a box**: pedestals, a cornice, slabs, a pillar, a top
    hat, a ziggurat, staircases, a ledge, square rolls, a T, a U (square); stacked rounded
    boxes, a rounded pedestal and T, a chain of balls, a capsule figure, a balloon dog (round);
    a blade, spikes on a band, a star of 50° tips, a notched arrowhead (pointed); all pass in
    every mask. A sofa of parts each rounded by a third does not; the round advice says so, and
    the test holds that it does not, so that the sentence is changed if it ever reads round.
  - **The numbers and the bound.** The sixth review's wrong numbers are corrected above (a
    star of sixteen shallow points moves by 0.91; the clubs taper to a half and a third of their
    foot; the diagonal arms read 81% at the least); the sixth version's own section keeps them
    as it wrote them. The bound on the work counts the table of range maxima as what it is: at
    most 48 steps a pixel of the picture, 256 an edge pixel, and 6e times the number of binary
    digits of 6e for e edge pixels; a test holds it on every family, the costly masks and whole
    pictures of 16,384 by 16, 13,107 by 20, 21,845 by 12, 32,768 by 8, 8,192 by 32 and 4,096
    by 64.
  - **The default run.** The studio crate's default tests took 155 s to over five minutes in
    release on a busy machine; the advice and the corpus are now swept every thirty degrees in
    it (every nine before), every degree in their ignored runs, and no rule is held by a
    sweep's step alone: on the final code the studio crate's default tests ran in 108 s of test time on a busy machine (the module's own 31 s, the families' file 66 s, the rest 11 s), where the same run had taken 64 s and 337 s for those two before the change.
  - **Every rule is held by a default test.** Each rule's fault was seeded alone, one run at a
    time, against `cargo test --release -p specula-studio` as it is left; the test that failed:

    | rule | fault seeded | default tests that failed |
    |---|---|---|
    | the median of five on the thickness | off | `a_shape_reads_the_same_at_every_size_it_is_read_at` |
    | each part smoothed at its own thickness | every part smoothed as the whole | `families_hold_their_claims_every_fifteen_degrees` |
    | `STRAIGHT_DEG` (3, 6) | (4, 8) | `rules_that_move_few_readings_are_held_by_the_one_they_move_most` |
    | `LEVEL_FROM` 1 | 4 | families |
    | `TRIM_TURN` 120 | 0 (no trim) | families |
    | `TRIM_TURN` 120 | 181 (trim at tips) | `a_blades_tip_is_kept_at_every_degree` |
    | `JOINT_EDGE` 15 | 5 | families |
    | `JOINT_MARGIN` 0.33 | 0 | families |
    | `LADDER` 1.05 | 1.3 | sizes, families, corpus |
    | `KINK_SMOOTH` 0.6 | 0 | sizes, families, corpus, `known_shapes_speak_their_language_however_they_are_turned` |
    | `THINNER` 0.5 | 0 | `a_short_stalk_is_not_its_rims_corner`, families |
    | `SIDED` 0.2 | 0.4 | families, `a_corners_rounding_moves_the_answer_smoothly` |
    | `SOFT_DEG` (70, 110) | (60, 100) | families, `an_oval_goes_from_round_to_pointed_and_is_never_square`, known shapes |
    | `CORNER_DEG` 60 | 45 | `corners_are_counted_from_sixty_degrees` (new) |
    | `THIN_LEVEL` 24 | 12 | `built::a_thin_outline_is_read_as_what_it_is`, known shapes |
    | `PLATEAU_RISE` 0.1 | 0.2 | the rules test (new: a grass tuft) |
    | `JOINT_DEG` 30 | 40 | families |
    | `STRAIGHTEN_PX` 1.5 | 2 | sizes, families |
    | `BOW_PX` 0.2 | 0.4 | the rules test (new: a hedgehog) |
    | `TRIM_PX` 0.5 | 1.0 | families |
    | `STRAIGHT_RUN` 0.1 | 0.15 | the rules test (new: a star of sixteen shallow points) |
    | `PLATEAU` 6 | 5 | families, known shapes |
    | `MIN_THICK` 4 | 3 | the rules test (a grass tuft), `a_piece_under_the_least_thickness_is_not_read` (new) |
    | `CURVING_DEG` (3, 7) | (2, 5) | the rules test (new: a lens with tips of 90°) |
    | `POINT_WEIGHT` 2 | 1.75 | families, corpus |
    | `WINDOW` 0.6 | 0.5 | sizes, families, corpus, known shapes, the oval, the cut corner, `built::nothing_jumps_where_shortening_begins` |
    | `KINK` 0.18 | 0.14 | families, corpus |
    | `SPAN` 2.5 | 2.0 | sizes, families, corpus |
    | `CHORD` 0.02 | 0.015 | families, corpus |
    | `SMOOTH` 0.012 | 0.009 | sizes, families, corpus |
    | `ROUND_DEG` (45, 80) | (50, 80) | families |
    | `POINTED_DEG` (96, 116) | (100, 120) | sizes, families, corpus, `built::the_shapes_a_recipe_names_read_as_what_they_are` |
    | `apart`: the cut window | none cut | families, corpus, `the_checks_advice_leads_to_a_pass` |
    | `apart`: two peaks are one corner unless the turn between falls under half the lesser | a quarter | families |
    | `apart`: peaks within 0.6 of the smoothing's deviation | 1.2 | corpus |
    | `apart`: the window cut short of the farther corner | reaching it | families, corpus, advice |
    | `apart`: the blend by `s` | a step (wholly cut wherever `s` > 0) | families, `a_corner_cut_off_flat_is_a_corner_until_the_cut_is_a_side` |
    | `apart`: each corner square at its own scale | not asked (`s` = 1) | sizes, families, corpus, advice, the cut corner, `built::nothing_jumps_where_shortening_begins` |
    | `apart`: its own turn within half the distance to its nearer neighbour | the whole distance | the same six |
    | `apart`: no pair closer than the smoothing spreads either | any pair | `a_short_stalk_is_not_its_rims_corner`, families |
    | `apart`: the window's middle cut with it | not cut | sizes, families, corpus, advice |
    | `apart`: the weight read in the cut window | the whole window's | the rules test (new: a lantern, a lighthouse) |
    | `apart`: both corners of a pair turn outward | any pair | nothing: it moved no reading of 548 shapes, and is gone |

    ("families" is `families_hold_their_claims_every_fifteen_degrees`, "sizes"
    `a_shape_reads_the_same_at_every_size_it_is_read_at`, "corpus"
    `the_corpus_reads_as_a_person_would`, "the rules test"
    `rules_that_move_few_readings_are_held_by_the_one_they_move_most`; "known shapes", "the
    oval", "the cut corner" and "a corner's rounding" are the module's own tests.)

    Seven faults passed every default test when first seeded: `CORNER_DEG` 45, `PLATEAU_RISE`
    0.2, `STRAIGHT_RUN` 0.15, `MIN_THICK` 3, `CURVING_DEG` (2, 5), the weight read in the cut
    window, and the test that both corners of a pair turn outward. The last moved nothing and
    is gone; each other now has a test that fails without it (the table). Most of them move
    few readings by little: the most any moves a share of the families and the corpus, every
    fifteen degrees, is 0.05 (`STRAIGHT_RUN`), 0.11 (`PLATEAU_RISE`, `MIN_THICK`), 0.03
    (`CURVING_DEG`) and 0.08 (the weight), so they are held by the reading each moves most,
    with a bound between the two readings. Two claims were loosened to what the measure reads
    at every degree (the dog and the club, above), which left `STRAIGHT_DEG` (4, 8) and
    `BOW_PX` 0.4 caught by nothing; they are held the same way now, and every fault the
    families' claims had caught alone was seeded again against them.
- **From what the recipe is built of: the second measure, built** (2026-11-19;
  `specula-model` `made`, `specula-studio` `built`). The modeller records, for every shape a
  recipe names, **that shape's own outlines along its own axes and the surface it has in the
  model**: a box's three rectangles, a ball's circle, a cylinder's section and its side (a
  rectangle; a cone's, a triangle), an extruded outline and the box it is raised to, a lathe's
  section and its profile mirrored, a sweep's profile and its path laid out straight (a horn
  that narrows to nothing comes to a point), each primitive of a sculpt. What a boolean or a
  sculpt takes away is not recorded, and the wall a cut makes is its cutter's surface, which
  no record speaks for; a part's operations change the surface (three copies count three
  times; since the second round of mends it is measured on each shape's own triangles after
  them) and not the outlines. The studio reads each outline with the measure above (drawn on 384 pixels), weighs
  a shape's outlines as the recipe weighed them and **the shapes by their surface**, and
  answers `built_of` in `studio_check` (`measures.thumbnails.built_of`): the three shares,
  the share of the surface that was read, and the eight shapes with the most surface, each
  with its path in the recipe, what it was made as, its share and what it reads as.
  - **What it says that a silhouette cannot**: which part is what, so a failed check names
    what to change; and it is not moved by the angle the asset is seen from.
  - **What it cannot say**: anything of an imported mesh, a terrain or a building
    (`read_share` says how much was read; a scatter's items are recorded by what was
    placed of each); what a part's operations did
    to its form (a taper does not make a box's outline a wedge's); how the parts are put
    together. **A straight-sided cylinder is a third round and two thirds square** by it, as
    it is in silhouette from the side: a can is not a ball. (Since the mends below this holds
    at any proportions: a coin of a hundred to one and a pole of fifty to one too.)
    **A solid by name from the shape library** (`{"op": "form"}`, 2026-11-20) **records its
    convex hull** seen along each of its three axes, with its own triangles as its surface:
    exact for a convex solid, and only a hull for any other. **A torus reads as its disc**
    from above (the hole is not in its record) and a stellated solid as its hull; a raised
    plane figure records the figure's own outer ring and the boxes it is raised to, as an
    extruded outline does (its holes are not in its record either). Not reworked: said here so
    that nobody reads a ring's record as a ring.
  - **The two readings differ, and both are true.** Sepulcra's 56 recipes: by silhouette 29
    lead pointed, 14 round and 13 square; **by the recipe 42 lead square, 11 round and 1
    pointed** (two are generated and unread), and the two agree on 20. The props are built
    of boxes and few-sided cylinders, which is what the recipe says; they are topped with
    crosses, finials and gables, which make points in an outline and little surface, which
    is what the silhouette says. A chest tomb is 69% square by what it is built of and 86%
    pointed in outline; a domed mausoleum 62% square and 85% round.
  - **So the silhouettes answer the check, unless the style says otherwise**: shape
    language is a convention about what the eye sees. `[taste] shape_by = "recipe"` makes the
    recipe answer where one speaks for half of the surface or more. Either way the other
    reading is said beside the answer, and **the fix names the recipe's largest shapes that
    are not of the kind asked for**: `parts[0].shape (a box, 60% of the surface, square)`.
  - Tests: the record (surface after copies and scaling, a boolean's cutter left out, a
    sculpt's primitives, the same recipe saying the same); the outlines read as what they
    are (a box square, a ball and a capsule round, a can a third and two thirds, a cone
    pointed); the weighing and the naming; the check's two readings. Four seeded faults
    were each caught by one of them (a cutter recorded; surfaces left as generated; shapes
    not weighed by surface; the recipe answering unasked).
  - **Its first review** (another model, 2026-11-20, of `5781cc53`) **said not to merge it**:
    seven major findings, each shown by a probe, and none mended yet. **What is written above
    is the author's account, and these are what it gets wrong:**
    1. **A boolean operand's own operations are not counted in its surface.** A ball of 5 cm
       that its own `ops` scale by 20, unioned with a 1 m box, has 0.5% of the surface by the
       record and 68% as a part of its own; a cone arrayed 12 times inside a union counts
       once. The same in a sculpt: a mirrored or repeated primitive counts once, and
       `elongate` is ignored (a box with a row of nine balls reads 13% round, where the balls
       are about half of the surface).
    2. **A shape recorded inside an included recipe keeps that recipe's own path**, so paths
       collide (8 of Sepulcra's 54 recipes carry duplicates; `warding_stone`'s
       `parts[0].shape` is both its plinth and its included column's box) and the check's fix
       can name the wrong part.
    3. **An include's unrecorded surface is credited to its recorded shapes.** A 0.2 m box
       beside a 10 m terrain, included, is recorded at 100 m² (it has 0.24), and the reading
       says all of the surface was read.
    4. **A scatter records its items**, where this page says it records nothing, each
       template once whatever was placed (boxes at weight 1 and balls at weight 20: boxes
       66% by the record, balls about 86% in the model).
    5. **Every operand of an intersection is recorded whole.** A box intersected with a
       large sphere (the box itself, or a die with rounded corners) reads 95% round.
    6. **An outline too thin to read is dropped without a word, so "a cylinder is a third
       round and two thirds square" is false for a long or flat one.** A disc at 20 to 1
       reads as said; a coin at 100 to 1 and a pole at 50 to 1 read 100% round. Legs, rods and
       posts are past the line.
    7. **A measured human figure reads 98% square** (its columns' side outlines have flat
       ends, so every limb is a rectangle), where the same body sculpted of a ball, a capsule
       and cones reads 99% round.
    Smaller: a sculpt group's stretch is applied on the wrong axes; the cost has no ceiling
    (64 shapes of 96 views: 38 s, and 12.8 MB in the cached model; Sepulcra's assets take 5
    to 153 ms); no test holds the records of an extrude, a loft, a sweep, a torus, a capsule,
    a plane, the finish's scaling, an include, a scatter or an intersection; a loft's lean, a
    closed sweep's path and a sculpted cylinder's corner are not read; where the style does
    not ask for the recipe and the silhouettes cannot be read, the recipe answers, which this
    page did not say; a bucket and a mushroom cap read half pointed (the silhouette measure's
    reading of a trapezoid). It found sound: the check's every branch, the parsing, the
    determinism, the pinned props (no mesh changed), Sepulcra's 42, 11, 1 and 2, the
    cutters, and that a box, a crate and a table read square and a ball, a torus and a
    sculpted character round. The mends are the next work, by an agent that did not write
    it, and reviewed again.
  - **What was mended** (2026-11-20, by a model that did not write it; each finding seen first
    with the reviewer's own probe, each mend held by a test that fails without it:
    `specula-model`'s `tests/made_record.rs` and `specula-studio`'s `built` tests). The rule
    everywhere now: **a record's surface is that shape's own surface in the finished model,
    and what no record speaks for is `made_rest_m2`.** Not reviewed yet.
    1. **Operands after their own ops, and what is left of each.** A boolean operand's record
       is scaled by what its own `ops` did to it (the ball scaled by 20 has 12.5 m², as it
       does as a part; the twelve cones count twelve times, less what the slab hides). And
       the boolean now says which operand each triangle of its result came from (every face
       of the result is a piece of one operand's face, so this is exact): each operand is
       recorded with what is left of its surface, in a union, a difference and an
       intersection alike. A cutter has no record, and **the wall a cut makes is the
       cutter's surface: no record's** (the rest; this page said it was the cut thing's). A
       bevel's strips are its tubes': the rest too. (The reviewer's own probe, a ball of 3 m
       and a 1 m box, is not "exactly the box": a ball stands on the ground as a box does, so
       its bottom is the box's floor, and the record says so: the box 82%, the bowl 18%.)
    2. **Sculpts weigh each primitive by the surface it makes in the mesh**: every triangle of
       the mesh goes to the primitive whose field is the tree's at its middle (in a union the
       nearest, in an intersection the furthest, in a difference the first child or the cutter
       whose wall it is), at most 4,096 triangles asked, within a work limit charged to the
       build's (a measured figure: about 600 of its 8,000 triangles, in about half a
       millisecond). So a mirror's and a repeat's copies count, an elongation counts and
       widens the outlines it is along, and an intersection's primitive counts by what is left
       of it (a box with a row of nine balls: 58% round; a box inside a ball: the box). In a
       smooth blend the nearest primitive takes the blend: a stated rule, not a measure.
    3. **Includes** record under the including part's path, as their errors are written
       (`parts[1].include(kid).parts[0].shape`), and **one record a path** everywhere.
    4. **Part ops and a finish scale a record by what they did** to the part's pieces (area
       before against after), never to a total that holds surface no record speaks for: the
       0.2 m box beside an included terrain is 0.24 m², and the terrain is the rest (read
       share 0.11).
    5. **A scatter records each item by what was placed of it** (the probe: balls 88%, boxes
       12%), under its path in the items; a variant never placed has no record, and an item's
       variants are one record.
    6. **A thin outline is read at six to one at the most**: one straight along its middle (a
       rod's rectangle, a capsule's stadium, a spike's triangle) has length taken out of its
       middle and its ends kept; one curved along it (an oval, a profile) is pressed evenly,
       so an oval of a thousand to one is read as one of six (pointed). Rectangles, stadia,
       boxes rounded by four tenths, frustums, spikes and ovals from six to a thousand to one
       hold their lead at 384 and at 512 pixels (a test). And **what is not read counts as not
       read**: an outline the measure cannot read takes its share of its shape's surface out
       of `read_share`. Coin, disc, can and pole are all a third round and two thirds square.
    7. **A column's outline from the side closes in the caps its field has** (half an ellipse
       past each end, as high as the end's section is narrow), where it had flat ends. With
       the weights of (2) (the boxes the figure cuts its hands and feet with, recorded whole
       by an intersection before, are what is left of them: nearly nothing), **a measured
       figure reads 96% to 98% round** (it read 98% square; the whole male figure 96%, the female body 98%: corrected after the second review, which measured them; since the second round, 96% and 97%). A person reads round by this measure:
       it is made of limbs, a trunk and a head, each a column, a ball or a round cone.
    8. A group's stretch and elongation are put on each outline along its own axes.
    9. **The cost has a ceiling.** The record keeps at most 256 outlines of 128 points in all
       (a quarter of a megabyte; a shape whose outlines do not all fit keeps its heaviest that
       do, and the weight of the rest as an outline of no points, read as not read); the
       studio reads at most 32 distinct outlines for an asset, identical ones once, the
       largest shapes first, and what is past them is not read. Measured in release while
       other builds ran on the laptop (one outline 8 ms there): **the largest record a recipe
       can make** (64 sculpts of 32 primitives each, every outline different: 112 KB) reads
       in 0.27 s, and its read share says 1%; Sepulcra's assets read in 9 to 243 ms each;
       asking a measured figure's triangles which primitive made them takes about half a
       millisecond.
    10. Tests now hold the records of an extrude that tapers, a loft that leans, open and
        closed sweeps, a torus, a capsule (end to end), a plane, a frustum, a sculpted
        cylinder's corner, the finish's scaling, an include, a scatter, an intersection, the
        record's bounds, a group's stretch, and the check's three names out of four. The two
        guards the reviewer found redundant are gone (the far level's tally is its own and
        nobody reads it; nothing recovers from a failed shape on the same tally).
    11. **Read now**: a loft's lean (each side by its stations' shifts), a closed sweep's
        loop as smoothed (its plan, beside its profile: a ring of round tube is round, and a
        square frame of it would be half each), a sculpted cylinder's `corner` (its side's corners rounded by it; a frustum's
        are not). **Said here now**: when the style does not ask for the recipe and the
        silhouettes cannot be read, the recipe's reading answers, with "its silhouettes could
        not be read" in the message.
    **Still limits**: a node's turn (`rotate`), twist, bend, rounding and shell do not change
    its outlines; a smooth blend's surface goes to its nearest primitive; a generated
    building, a terrain and an imported mesh record nothing; a part's taper does not make a
    box a wedge. **For the next review of the silhouette measure**, not worked round here: a
    frustum (a bucket) reads half pointed and a mushroom's cap half pointed, which is that
    measure's reading of a trapezoid and of a dome on a rim, and not what a person would say.
    By the record after the mends, and read by the silhouette measure's fifth version,
    **Sepulcra is as it was: 42 lead square, 11 round, 1 pointed, 2 unread** (the crypt and
    the graveyard's ground, generated); its includes now carry their own paths, and
    `graveyard_plot` is read at 11% of its surface (its ground is the rest), where its terrain
    was credited to its headstones.
  - **Its second review** (another model, 2026-11-20, of `ead581da`) **said not to merge the
    mends**: two major findings, each shown by a probe, and neither mended yet. **What "What
    was mended" above gets wrong:**
    1. **"A record's surface is that shape's own surface in the finished model" is false
       under any operation that is not the same in every direction.** An operation scales
       every record under it by one ratio (the whole's surface after over before), and a
       scale by a vector, a taper, a bend, a twist or a subdivision changes each shape by
       another factor. A box of 0.6 by 3 by 0.6 unioned with a ball and flattened to a
       twentieth is 72% square by the record and 59% round in the model; a box beside a
       terrain, flattened, is recorded at nine times its surface. Sepulcra's `rune_column`
       scales its includes so.
    2. **A long outline with a point in its middle is pressed flat at both ends.** Whether an
       outline is "curved along its middle" is taken from whether a point lies there: a
       stadium with one more point on its straight side (the same polygon) reads 89% to 100%
       square where it read 100% round; a capped column of three sections (a spear's shaft,
       a limb) reads up to 98% square; a sword's blade, readable at its own length as 61%
       pointed, reads 63% square after the press.
    Smaller: a recipe of 52 sculpts that built before is refused for work now (the
    attribution is charged about a hundred times what it costs); a group's stretch still
    lands on the wrong axes for a round cone and for a column not along Y; a sculpt's shares
    from sampled triangles can be far off (30 balls with a displacement of 0.2 mm: up to 89%
    apart from the same mesh without it); a sculpt keeps its first 96 outlines in the tree's
    order and not its largest; a long outline on a diagonal is not shortened and its reading
    flips between 384 and 512 pixels; raising the reading's cap from 32 to 48 fails no test,
    and the test that the records add up cannot fail on a wrong record (the rest is defined
    as what is left); and three sentences above are false of the code as mended: a cut's
    wall is the rest's and not the box's, a scatter is recorded and not unread, and a whole
    male figure reads 96% round. It found sound: no mesh changed; a boolean's faces are
    given to the right operand exactly; operand ops, nested booleans, includes of every kind
    and scatters on cases of its own; the cost's ceiling; the determinism; Sepulcra's counts;
    and 15 of 23 ordinary recipes read as a person would.
  - **What was mended, second round** (2026-11-20, by a model that wrote neither the measure
    nor the first mends; each finding seen first with the second reviewer's probe, each mend
    held by a test that fails without it, and each such fault seeded back once to see its
    test fail). Not reviewed yet.
    1. **A record's surface is measured, not reckoned.** Every triangle of the finest level
       carries what it was made as (`Shape::owners`, a slot of the build's record), through
       every operation: a move, a turn, a scale by a vector, a taper, a twist, a bend leave
       it; a copy copies it; a subdivision gives a triangle's four pieces its owner; a weld
       drops it with the triangles it drops; every face a boolean makes keeps its input
       triangle's. A record's surface is summed from its own triangles in the finished model,
       once, at the end. No ratio is applied anywhere. The flattened union of the review is
       now exact (the box 1.080 m², the ball 1.578, as built alone), and so is the box beside
       an included terrain (0.096). A test builds 28 recipes drawn from a fixed sequence
       (shapes with their own ops; part ops that scale by vectors, taper, twist, mirror, copy,
       subdivide and bend; unions; includes; a finish) and holds every record against the
       same shape built alone, measured on that model's mesh: within a part in ten thousand,
       and in a thousand for a union's operand (whose truth is a union of it alone, since a
       boolean cuts faces into triangles of its own). **What cannot keep the tie**: inside one
       boolean, coplanar pieces of one operand, one colour and one tag are joined into one
       face before they are cut into triangles, and the face is its first piece's (only an
       operand that holds several shapes, a nested boolean with ops of its own or a sculpt,
       can blur so); a bevel's strips and a cut's walls belong to no shape (the rest). The
       far level and the LODs carry nothing and cost nothing for it.
    2. **A long outline keeps both its ends.** It is turned to the axis it is longest along
       (its area's moments, laid along a side of a quarter of its length or more within five
       degrees of that axis), and its length is taken out of its straight stretches, found
       from its geometry (its two sides straight and level within a fiftieth of its width,
       however many points lie on them), from all of them by what each can give. What is
       still too long (an oval, a taper, a horn, a round cone) is pressed evenly between its
       two ends, each as long as it is wide, which are kept as they are. Six to one stays the
       line: past it the readings of ordinary outlines at their own length begin to differ
       between 384 and 512 pixels (a horn at eight, a cut rectangle, a bottle and a club at
       twelve). The stadium with one more point reads round, columns of any number of
       sections round, the blade 61% pointed as at its own length; rods, stadia, columns and
       spikes at 10 to 45 degrees read as lying flat (they were not read past about forty to
       one, and flipped between sizes nearer). **What it cannot do**: a taper's middle is
       steeper after the press; a crescent of eight to one and more, and a superellipse of
       power 6, read differently at the two sizes (the latter at its own length too); the
       measure reads a round cone's round share unsteadily, at its own length as after.
    3. **The record never refuses a build.** Asking which primitive made each triangle spends
       a limit of its own for the build (120 million units, about an eighth of a second on
       the reference laptop at the most: a figure's tree takes about a nanosecond a unit),
       never the build's, and never passes it; a triangle not asked within it is the rest,
       and the sculpt's stat says how many (`owners_unanswered`). The review's 52 sculpts
       build, with 11% of their triangles unasked.
    4. **A round cone's and a column's outlines are laid along the axis they run on the most**
       (a column's breadth toward the axis its `side` points along), so a group's stretch
       lands on its length (tests: a round cone along Y stretched along Y, a column along X
       stretched along X).
    5. **Every triangle of a sculpt is asked, up to 16,384**, and every so many past that, each
       answer standing for the triangles after it (the mesher writes them block by block).
       The thirty displaced balls were sampling: the displacement's cost had cut the sample
       to about a hundred of 11,664 triangles, each standing for a hundred and twenty; with
       every triangle asked their shares are those of the plain balls. Asked every other
       triangle (a mesh of up to twice the count), a measured figure's primitives' shares of
       the surface move by at most 0.13% of the whole (8% of a primitive's own, for one of 1%
       or more): a test holds 0.2%.
    6. **A sculpt keeps its largest primitives' outlines** (by their own triangles' surface),
       up to 96; the rest's weight is an outline of no points, not read. Forty small balls
       before a large box keep the box's three rectangles.
    7. Long outlines on a diagonal: see 2.
    8. **Every cap is held by a test that fails when it moves either way**: 64 shapes kept,
       96 outlines a shape, 256 a record, 128 points an outline, 32 outlines read, 512 shapes
       and 8,192 slots while building, 16,384 triangles asked, the asking's limit. The
       twelve cones are twelve (within a part in a thousand of the alone truth).
    9. The sentences above that the second review found false are corrected where they
       stand (the cut's wall, scatters, the figure's share).
    **By the record now, Sepulcra is as it was: 42 lead square, 11 round, 1 pointed, 2
    unread**, and no recipe's reading moved by more than 0.01 (`rune_column`, whose includes
    are scaled by `["k", "k", 1]`, reads 46% round and 54% square before and after: every
    shape it records is a box, and surface moved between boxes moves the shares little). Of 23 ordinary
    recipes read as a person would, the swords now read square by the extrude's and the
    cone's convention (an extruded blade is its outline and two slabs, a cone its circle and
    a triangle), and a spear of a column and a cone reads round (a column is capped); the
    barrel, mug, bucket and rounded console disagree as before.
  - **Its third review** (another model, 2026-11-20, of `299d8639`) **said merge**: the
    first of this measure's reviews to. It held the tie between triangles and records
    against a truth of its own, not the author's: 78 random trees of unions, differences
    and intersections, nested, with their own operations, mirrors, arrays and radials,
    each operand's record against four or five other builds by set algebra (the worst
    error nothing); 78 recipes of single shapes under subdivisions, welds, tapers, mirrors,
    arrays and a finish against the surface of each colour (none off, and bit for bit the
    same built twice); includes of includes and scatters. **No mesh changed**: with the
    record switched off in its worktree, 52 of Sepulcra's recipes and 36 random ones hash
    the same as with it. Both earlier reviews' probes pass; Sepulcra's counts are
    reproduced; past 16,384 triangles a share moved by at most 0.2% of the whole; and no
    lead flipped between 384 and 512 pixels or under turns for S-curves, ladles, bones,
    keys, L and T shapes, rods, spikes and rings from 4 to 1 to 200 to 1. What it found:
    1. **A stated rule no test holds: the snap of five degrees.** A long outline is laid
       along a side within five degrees of its long axis; with that set to half a degree
       or to nothing every test passes. Its effect is small (an L at 30 to 1 is pressed
       half a percent longer; no lead changed).
    2. *Minor:* **a long rod whose sides wobble reads round when pressed.** Sides wobbling
       by 6% of the width: at 30 to 1 it reads 57% round at 384 pixels and 66% at 512, where
       at its own length it reads wholly square; at 3% and 20 to 1 a share moves by 0.37
       between the two sizes with the same lead. The documents said only that a taper's
       middle gets steeper. Tapered poles, a column's swelling and a spindle with rings are
       steady from 10 to 1 to 45 to 1, and nothing of Sepulcra's is touched by it.
    3. *Minor:* two tests are weaker than they say: an overlapping union's operand is held
       only to "no more than alone", which a record of nothing passes, and the cap of
       16,384 is held by comparing the constant with itself.
    Not this measure's, and listed apart: a sword's outline that is not pressed at all
    flips from 82% pointed at 384 pixels to 51% square at 512 (the silhouette reader's).
    Not settled: why reading time rose (every asset rose by a like share and the outlines
    counted did not change, which points away from the press).
  - **What was mended, third round** (2026-11-20, by a model that wrote none of it; each
    fault seeded back once and seen to fail its test):
    1. **The snap is held both ways** (`a_side_within_five_degrees_is_laid_level`): Ls of
       thirty to one whose feet tilt their area's axis by one to four degrees (and the same
       turned by 37°) come out with their long side level to a hundred-thousandth; a kite
       whose sides lean 4.5° off its axis is laid along a side, one whose sides lean 5.5°
       along its axis; an oval turned by 0.002° keeps its points' heights, one turned by
       0.02° does not. Seeded and caught: the slant at nothing and at half (30°); the axis's
       snap off, at a thousandth and at a hundred-thousandth.
    2. **A rod whose sides wobble: the line is stated, not moved.** Why the press rounds it:
       a wobble past `STRAIGHT` leaves no straight stretch, so the whole length is pressed
       evenly, which shortens the wobble's wavelength by the press (seven times at thirty to
       one) and steepens its bumps; the reader then sees round bumps. At its own length the
       same wobble is under a pixel (thirty to one is twelve pixels wide at 384), so it reads
       square there; at eight to one, where it can be seen, it reads much as the press does.
       Measured (sides wobbling with a wavelength of one width; round share at 384 and 512
       pixels): at 6% peak to peak, its own length at 8 to 1 reads 0.39 and 0.39, pressed
       from 30 to 1 0.57 and 0.64; at 3%, own 0.00 and 0.19, pressed 0.22 and 0.29; at 1%,
       nothing round anywhere. So "square at its own length" is a reading under a pixel, not
       one of the rod. **Up to `STRAIGHT` (a fiftieth of the width, peak to peak) a wobbling
       side is a straight stretch**: its length is taken out of it with its wobble as it was,
       and it reads as a rod (held at 1.8%, wavelengths of half, one and two widths, at 12,
       30 and 100 to one: square leads by three quarters or more; a wavelength of half a
       width shows at 512 pixels on the six-to-one outline, up to 0.16 round;
       `a_rod_that_wobbles_within_the_straight_line_reads_as_a_rod`). Past it the rod is
       pressed and reads as its wobble does at eight to one, or rounder. Not tried, for want
       of time: cutting a wobbling stretch in whole periods (between points where both sides
       stand where they stood), which would keep the wavelength and risk a step at the cut;
       no rule was changed, so the outline table of the second round does not move.
    3. **The two weak tests are strong.** An overlapping union's operand is held exactly by
       set algebra over three other builds, (|X ∪ U| + |X − U| − |U|) / 2, within two parts
       in a thousand of the whole (`an_overlapping_operand_is_held_exactly`: 24 unions of two
       and three shapes under scales, copies, subdivisions and a finish, with no face of one
       in another's plane, where which operand keeps the face is the boolean's choice).
       Seeded: a union's second operand recorded as nothing; caught (the old bound passed
       it). Under a taper, a twist, a bend or a mirror that keeps both halves no other build
       is a truth (each cuts and welds its own way; 5% off seen), and there the record is
       held to no more than alone. The cap of 16,384 is held by what a build's asking does
       (`Tally::ask_owners`, which the sculpt calls): 16,384 triangles all asked, 16,385
       every other one (`a_build_asks_up_to_its_cap`); seeded at 16,000 and 17,000, caught.
