# Part 4's exit test (set for now by the owner, 2026-12-11)

Drafted by the lead at the owner's word ("Draft it up, and assess") and taken as it stands the
same day ("You have exit test ready to go for Part 4"). Part 4 ends when every row is true and
has been seen: a row is shown by a command, a number or a picture, never by a statement. The
lead's assessment of each row as of `4e56c8bb` is beside it.

**The look that is asked** (the owner, 2026-12-11): "I was not expecting anything completely
realistic ... Just close enough is good enough. I don't need utterly photographic real. That one
is later work. What we need is just a base style that can be easily be morphed. Anime,
artistic, later realistic, or any other style can then be easily applied to it." So the
baseline is a plain figure that reads cleanly as human, and realism is a later style on the
same nodes.

## A. One system: skeleton, nodes, mesh and animation from the same numbers

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 1 | One call with a measured body's numbers gives the skeleton, the nodes, the surface, the mesh and the bound skin, and gives the same bytes twice | a hash test over two runs | partly: all but the binding; a person has no rig |
| 2 | The rig's joints are the skeleton's joints, by the same numbers, and every vertex is bound to the part the field says owns it, with weights that sum to one | a test over the grid of bodies | not started (the weight rule exists, nothing is bound) |
| 3 | Every node that has a surface lies on the built mesh within a stated distance | `mesh_at` over all nodes | partly: 4.8 mm off under the skull; 99 feature nodes have no surface to lie on |
| 4 | A resize is a change of numbers: stature, weight or a trait changes, and everything follows with no hand step, the binding included | the grid of 4,476 bodies builds closed, none refused inside the declared ranges | partly: the bodies build; 48 have the waist too close to the crotch; two people in one recipe are refused |

## B. It bends and moves

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 5 | Each joint through its range keeps its parts' volume, passes no face through another, and stays under a stated fold and stretch | the bend's measures (to be written) | not started |
| 6 | A walk and one other motion play on the person in the engine and pass the motion checks | `anim_check`, a recording of the engine's window | not started for this person |

## C. It looks right

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 7 | Read cold, the captures are a plain human figure in the base style, close enough and not photographic: a bald head with eyes, nose, ears, cheeks, a mouth with lips, a chin and a jaw in proper proportion (the owner's list), a trunk with a chest, waist and hips, hands with fingers, feet with toes | a sight-skeptic with the numbers beside the pictures, then the owner's own look | not met: half a head, a trunk like a slab, mittens |
| 8 | Outline, girths and proportions lie within a stated distance of the reference models and the measured body | a comparison as numbers | not started (the outline can be read; nothing is compared) |

## D. The mesh

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 9 | Closed, no turned faces, and within a stated distance of the field on every part | the turned-face count; the cover by part | not met: 418 turned faces on the median man; the head and thighs stand 1.5 to 2.5 mm off |
| 10 | Within the low-end budget: triangles, build time, levels of detail that fold | the perf baseline on the integrated GPU | partly: 21,112 triangles at the first level; levels 1 and 2 fold badly |

## E. Generators within generators

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 11 | A second form (a creature, or a body far from the first) goes through the same stages with no change to the stages' code | its build and its pictures | not started |
| 12 | The person's plan written as data reproduces the hand-written plan byte for byte | a hash test | not started |

## F. Within an agent's reach

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 13 | An agent reaches the person by name and changes it by numbers through the engine's tools, without opening source | a cold agent's transcript (what it costs is measured in a later part, by the owner's word) | not checked |

## G. The libraries of part 4

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 14 | Shapes, effects as numbers, trees, machines and the elements in the engine are each merged on a reviewer's word, with a picture seen where there is something to see | the merges; the pictures | none merged: one in a finisher's round, one awaiting review, one "do not merge", two part built; nobody has looked at the trees |
| 15 | Nothing that can flash is shown to a person without the flash governor | the governor's test | held: both lightning entries are refused |

## H. Nothing left open

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 16 | The full gate with `--all` passes, and the live checks pass whole | their summaries | owed: the last full gate was ten merges ago; the live checks whole on 2026-11-21 |
| 17 | No lane is open, the "owed a review" list is empty, and every "known wrong" of part 4 is mended or moved to a named later part by the owner's word | HANDOFF | 17 lanes open; about twenty items owed a review |

## I. A style is a change of numbers

| # | Must be true | How it is shown | Today |
|---|---|---|---|
| 18 | One style far from the base (larger head and eyes, shorter trunk, as a drawn style has) is applied as numbers at the same nodes, with no change to code, and the result is still closed, bound, and passes the bend's measures | its build, its numbers and its pictures | not started (a style is defined as numbers at the nodes; none has been applied) |

## The lead's reading

Of eighteen rows: none is met, six are partly met, twelve are not started or not met. What is
most complete is not on the list, because it is a means: the instruments. They are why rows 3,
9 and 10 can be stated with numbers at all.

Rows 2, 5 and 6 are the binding and the bend: step 1 of the order. Rows 3, 9 and 10 are the
mesher: step 2. Rows 7 and 8 are the form: step 3. Rows 11 and 12 are step 4. Rows 14 and 15
are the lanes beside. Row 18 follows step 3. Each row needs a number where it says "stated": those are the owner's to
set or to leave to the lead.
