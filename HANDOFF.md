# Handoff: read this first

Notes from Claude (Fable 5.2 since 2026-11-12) to whoever picks up Specula next, most likely a new
Claude conversation with no memory of the earlier ones. This page is **current state and what's
next** only. Last updated **2026-12-09**.

**The full record is [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md)**: this page as it stood on
2026-11-21 before it was cut down (the owner's words by date, every review round of M6 part 4,
how M3 to M5 ran, the measured baselines). It is not loaded into a session; open the part you
need. Older history is in [CHANGELOG.md](CHANGELOG.md). The page was cut because it is read in
full at the start of every session and had grown to 228 KB, most of it the history of review
rounds.

## Right now (2026-12-09: paused at the owner's word; the last bullet of 2026-12-09 below is the current one)

- **Two lanes landed on 2026-12-06, and the owner said to go on: "maths as focus for all of this.
  Generator on generator, libraries and all that." Read this first; the mesher stays parked (the
  bullet "The owner's answer" below).** The full gate passed on `e46338ce` (4,151 tests). Not
  pushed. Weekly usage 33% (the owner's reading; part of it is another project of theirs).
  - **Section words and the first person (`m6-homo`, merged as `e631f2a4`).** A bone's section
    may differ front and back, sit off its bone and have its own squareness (`caro`: `Form`,
    rows of 3, 4, 6 or 7 numbers; DISTANCE_FIELDS.md 7.12 and 7.13, both proofs re-derived by a
    reviewer; the 4k term of 7.12's slope bound is safe and maybe loose, not settled).
    `homo` builds a person from a measured body on the old figure's rig; every body the corpus
    accepts builds; the forty hold their tolerances. **At the corpus's limits of stature and
    weight it does not hold**: the measures known to be out are a public table
    (`homo::OUT_AT_THE_LIMITS`, held by a test that fails when a row moves or comes back), and a
    body outside the held range gets a note in the build's answer naming them. No tolerance was
    widened. Reviews: `C:/lv/lanes/rev-homo/1` to `3`. The last round of small fixes (the
    shoulder's floor, the note, the resolution search by a square law, charged) was checked by
    the lead from exit codes, not by another reviewer.
  - **A project's catalogue and the orientation (`m6-formae`, merged as `89111e63`, seven
    reviews).** A mount holds every call that touches the store (`store_use` names every
    command, no catch-all; `tests/mount_hold_guard.rs` counts every place that reaches the
    store) and lands in slices; a hosted game's timeline requests are kept until the mount
    lands (only a game that holds its run from the request, as Sepulcra does, sees the ticks it
    would without the mount). Live checks passed, Sepulcra's intro among them. Reviews:
    `C:/lv/lanes/rev-cat/6` and `7`. Review 7's small fixes were checked by the lead, not by
    another reviewer. Seen and not this lane's: `project_list` took 4.46 ms against 4 ms on a
    4,096-file store; `asset_streams` 16.8 s at a 19,990-recipe start.
  - **A merge of two lanes can cross a ceiling neither crossed alone** (the recipe format's
    first answer, a new project's models page: `e46338ce` tightened the wording). After a merge,
    run the touched crates' tests before the gate.
  - **Landed later the same day, each gated (not pushed; weekly usage 44% at the owner's last
    reading):**
    - *The skeleton and the outline as numbers* (`m6-nervus2`, merged as `45be2a3e`; NERVUS.md,
      "The skeleton and the outline as numbers"): a bone's place, length and direction, and at a
      station the breadth, the depths and the tape round the section's hull, calibrated in the
      gate. **Area is not measured off a mesh** (a gear-shaped section read 1.51 times outside
      its bound). The mesh instrument's bound on a real mesh is the engine's estimate, not a
      proof. Reviews: `C:/lv/lanes/rev-nerv2/1` and `2`; the fix round was checked by the lead.
    - *A trace test that passed by timing, and two faults behind it* (`m6-trace-fix`, merged as
      `dce9e504`, reviewed): the test asserted a lock was free that a sibling test could hold
      (4 of 50 whole-crate runs at 32 threads); a thread's end left its events for a moment in
      neither its buffer nor the ring; the panic hook's read took the ring's last events by
      arrival, not by sequence (mended by the lead, `78e640a6`).
    - *The pelvis and the thighs, derived* (`m6-homo`, merged as `b53b9909`; FABRICA.md, "The
      pelvis and the thighs, derived"; reviews `C:/lv/lanes/rev-homo/4` to `6`, the mathematics
      re-derived twice by reviewers' own code). The fused thighs' cause was the trunk's weak
      field (divisor 4.3 to 5.0); the trunk under the waist is a column with divisor 1; where
      the legs part is a closed form, **proved on the field** for 54 bodies
      (`the_field_parts_the_legs_where_the_derivation_says`: `Flesh::range` on a quadtree, no
      sampling). The heavy short man's thigh girth: +52.9% to +0.21%. **The seat:** where its
      equation has no root (462 held bodies) the girth gives by a stated excess
      (`homo::seat_excess`, at most 1.904% held; ten held bodies built: hip girth +1.20% to
      +1.65%). **The widest join a body takes** is derived (k_max = f/φ; the median man 32.6 mm):
      a person's `smooth` above it is refused (0.1 and 0.2 used to build with fused legs).
      **A person now builds with the default levels of detail** (it built only with
      `"lods": []`): the grid search reserves what follows its mesh and a build past its work
      is tried again on a lower grid.
    - **Named faults of that lane, each held by a test as it is** (FABRICA, "The short room"
      and "The search's charge"): 48 of 4,476 accepted bodies, none held, have the waist too
      close to the crotch (the worst reads thigh girth +58.3%; the spine's cap passes the
      crotch on 35: not derived); two people in one recipe with default levels are refused
      though a build fits at grids (120, 48); a sculpted part after a person is refused and
      not retried; lowering is not monotone. **Owed: a budget planned across a recipe's parts**
      (the search grew by three rounds of patches; the lead stopped there and named the rest).
      Also seen: a person is shaded by its faces, not its field (vertices grow 16% to 63% at
      assembly).
  - **Landed last (`m6-nervus3`, merged as `383ecfe1`; the gate of the pelvis merge passed on
    `49d120c5`, 4,175 tests): the outline read from the field, and whose surface a point is
    on** (NERVUS.md, "The outline read from the field" and "Whose surface: own, joined,
    another's"; reviews `C:/lv/lanes/rev-nerv3/1` and `2`, both "merge after named fixes"; the
    last fix round, `C:/lv/lanes/nerv3/5/HANDOFF.md`, was checked by the lead from exit codes,
    not by another reviewer; one seeded fault, `within` returning its cap, is documented and
    not automated). `nervus::ambitus` reads breadth, depths and tape at a
    station from the body's field with no mesh, as certified intervals: chains of discs free
    of surface, no shape assumed for soundness. Two reviewers could not make an interval
    exclude the truth (240 readings). **All four of the median man's girth stations are
    certified within the 2% tolerance**; the mesh's tapes lie inside the intervals (0.04 to
    1.49 mm from their middles). `nervus::cujus` says whose surface a point is on (the bone's
    own, the join's fill, another part's), derived from DISTANCE_FIELDS 7.9 and checked on
    6.85 million points; a station with any point certainly another's is refused by both
    instruments. **"Certified" means given `caro`'s slack**, which is counted and tested, not
    proved, and is about 5,000 times the real error: it sets the floor (about 1 mm on the
    thigh, 2 mm on the chest). The owner said yes to bringing `intervallum` and `certa` from
    the parked proof branch onto the main line as instruments (no `textura`), to prove and
    tighten that slack: the next bullet.
  - **The night of 2026-12-06: the pictures, the owner's vision, and four lanes in hand. Read
    this before the order below, which it overtakes.** The gate passed on `dfd298a9`.
    - *The pictures were taken and the body is not showable as a human figure* (24 clay
      captures of the median man and woman in `C:/lv/pics/1/`, checked by a model that did
      not take them: it reads as a person "barely"). The legs part with no web and the
      proportions are in human ranges; the head is half a head, the trunk a slab, the hands
      mittens that end in spikes. **No walk was taken: a person has no rig** (`model_build`
      answers `"rig": null`). The lead had told the owner the existing motions still fit;
      the frame exists, the skin is not bound.
    - *The look faults as numbers* (`m6-homo`, merged as `dfd298a9`, reviewed to "merge";
      FABRICA.md, "What the person is held to, and what it is not"; `Homo::unheld`,
      `tests/homo_unheld.rs` pins each row and fails when one gets worse or comes within
      tolerance). Median man; woman: head height -49.2%; -46.9%; the rear crotch length
      -20.2%; -23.9%; across the malleoli +16.8%; +18.2%; chest girth -14.7%; -8.6%; foot
      breadth +7.6%; +14.6%. **The half head and the tube trunk are what the generator asks
      for, not faults of the mesh**: the head bone stops at the ear, and every trunk section
      is centred on one straight line. The row named for the cheek bones reads the join of
      neck and head (no face exists). The order the numbers give: the head below the ear, the
      trunk's profile, the ankle and foot.
    - **The owner's vision (2026-12-06):** "link the mesh with the numbers and make sure
      they're accurate and in one"; "a mesh skin linked to the nodes where numbers are that
      you can see them", so that a realistic face, an anime face of varying styles or a 2D
      pixel face is a change of numbers at the same named nodes, and the generator then makes
      models easily; picture and numbers both in the sight wiring. The rule every agent
      follows is the Relatum note `m6/part4/mesh-tied-to-field-2`. **It is an instrument: it
      reads a mesh and changes nothing about how one is made.** The owner: the mesher stays
      paused "until we get numbers and accuracy and your sight sorted out".
    - *The mesh tied to the field* (`C:/sl-nerv3`, `m6-nervus3`, `57376b18`; NERVUS.md, "The
      mesh tied to the field"; written, reviewed and corrected as text:
      `C:/lv/lanes/rev-nerv4/1/review1.md`). A record per vertex and face (`nervus::vinculum`),
      named nodes placed on the true surface and never picked off a mesh, and a nodes view
      (labelled nodes and links drawn, the same nodes returned as numbers). Proved: every
      point of the mesh is within a stated distance of the surface. Not proved: the converse,
      so volume and area are still not read off a mesh. The lead's decisions are in the text:
      the record is never charged to a build's work; shading a person from its field is out
      of the lane (it changes built models: the owner's to decide); the nodes view is for the
      rest pose until the skin is bound; the record and the skin weights read one interface
      on `caro`. Fourteen build items, one coder each, nodes and the view first; item 1 (the
      interface) is being coded. One sentence of the text, on what a mirror does to the
      turned-face test, is the corrector's own and unreviewed.
    - *The skin bound to the bones* (`C:/sl-homo`, `m6-homo`, `0cc51744` and a correction in
      hand; FABRICA.md, "The skin bound to the bones, derived"; review
      `C:/lv/lanes/rev-homo/8/review8.md`). Weights from every part's field value, joined over
      a skin width per joint; the rig is the old figure's 18 bones. A 90° bend loses 14.0% of
      girth at the joint's middle under linear blending (accepted for the slice, stated).
      The review's blocking findings, being written into the text: widths are read on the
      field per joint (the cylinder's fail the no-crossing condition on the real body);
      weights are defined on metric quantities (parts scale their fields by 1 to 6); the
      binding changes no normal, vertex buffer or mesh hash. A narrow re-review of those two
      comes before the widths are coded.
    - *The body's field enclosed* (`C:/sl-certa`, `m6-certa`, `9279bbae`; DISTANCE_FIELDS.md
      7.15, written, reviewed and corrected as text: `C:/lv/lanes/rev-certa/1/review1.md`).
      Each point read is evaluated once more in outward-rounded f64 intervals. A reading is
      then about the exact field's body, given the bounds a build computes (five named items,
      checked at build in item 7); the drawn mesh and whatever reads the f32 field are a
      different object. Items 1 to 3 of ten are built (`inclusio`, `intervallum::potentia`),
      not reviewed; the port itself (`97247d98`, `6041c56b`) has had no review on this line.
      Item 4 (a part's enclosure) is next.
    - **Kept from the night:** text first works (three derivations had their errors found on
      paper), and a slice of three build items overran as the paired slices did: **one build
      item for one coder**. `taskkill /PID` did not end a headless engine; `specula stop
      --settings DIR` did.
  - **2026-12-07, early: what the night's four lanes came to. It overtakes the four lane
    paragraphs above where they differ.** The gate passed on `662160fa`. Not pushed.
    - *Merged and gated:* `caro`'s one interface and the two reviewed design texts (`f07c838c`);
      interval arithmetic and the body's field enclosed, items 1 to 5, as instruments nothing
      but their tests use yet (`87f419bf`; review `C:/lv/lanes/rev-certa/2/review2.md`); **named
      nodes placed on the true surface from the field alone** (`662160fa`;
      `specula-model` `nervus::vinculum`; NERVUS.md, "Nodes, as built"; reviews
      `C:/lv/lanes/rev-nerv4/3` and `4`: no placed node found wrong; the interval's width, the
      cover and the labelling are each held by a seeded fault; the last fix round was checked by
      the lead from exit codes). The median man: 329 nodes (44 joints, 22 landmarks, 7 places,
      254 of 256 station rays placed, 177 flagged), 24 rays buried in a neighbouring part and
      listed apart, two head rays not certified (the field's floor there asks a band of about
      8 mm), widest interval ±2.0 mm, about 9,300 field readings.
    - *The nodes view, on `m6-nervus3` (`C:/sl-nerv3`, `b2d88e2a`), not merged, in review
      (`C:/lv/lanes/rev-nerv4/5/`):* the tool `sight_nodes` returns a person recipe's nodes and
      links as numbers (bone, parent and ring links with a length and a bound; a pixel for a
      camera), and with `"picture": {"entity": "/man"}` draws them over a form view of that
      entity; the frame record says what was drawn. It ran on a live engine: 254 dots, each at
      the pixel its numbers give (`C:/lv/pics/2/`). **The picture check did not pass it:** no
      placement was contradicted, but labels cover dots, two nodes at one pixel hide each other,
      the three-quarter view cannot be read, and a ring seen from the front reads as a bar.
      Nodes behind the body are not hidden (every node says `hidden: unknown`). Next slice:
      leader lines and labels off the dots, coincident nodes, a ring's depth, the depth test.
    - *The enclosure's cost* (`m6-certa`, `C:/sl-certa`, `54e1502c`, not merged, not reviewed):
      a culled reading fell from 71 to 78 µs to 41 to 48 (the root's search starts where one
      Newton step says; each end is still accepted only by its own test); the target was under
      20. The cull is unchanged: the text gives no cheaper bound, and one needs its own proved
      row first. The instruments' switch to the enclosure waits; this second round is queued
      behind the nodes view. One selector (7.13's segment) has no seeded fault of its own.
    - *The skin's weight rule* (`m6-homo`, `C:/sl-homo`, `4e7a9b49`, `cutis.rs`, not merged, not
      reviewed): built from the reviewed text. **The text's "farther than the skin width from
      every other part gives a weight of 255" is false where siblings join** (the join dips up
      to half its width below its least value): FABRICA.md is to be corrected before the widths
      and the binding are coded. The check after the reduction to four uses the coder's own
      bound.
    - **Kept:** every coder and finisher still overran (200k to 245k against 130k to 140k), on
      one item each with excerpts named; engine items most of all, where each build is slow. A
      new engine tool must be put in a kit (`toolkits.rs`): the lead's batch found it, the
      coder's narrow run could not.
  - **2026-12-07, later: features at the nodes. It overtakes the bullet above where they
    differ, and the order below.** The gate passed on `e6468d62` (4,374 tests). Not pushed.
    - **The owner (2026-12-07), after the first nodes pictures:** "Nodes do make sense for the
      body. I think you can do more, adjusting nodes alongside facial features like eyes, nose
      and mouth as well as fingers and feet, toes. Etc. All linked to original nodes and
      numbers"; the same system later for "creatures and fantasy/alien types". Decided: a
      feature with no measurement in the body data uses the filed measured sources, scaled and
      labelled; one rig bone per finger joint and one toes bone per foot ("Accuracy matters
      here"); what the whole body's grid cannot hold stays nodes and numbers, and **the mesher
      is reopened only after the nodes, numbers, features and skin work** ("once all of this is
      done before hand").
    - *Merged and gated:* the nodes view (`sight_nodes`, `87af8e42`); the skin's weight rule
      (`cutis.rs`; FABRICA's "exactly own" corrected where a bone has two or more children: the
      join dips by K(m-1)/(2m)); the design text FABRICA.md, "Features at the nodes: a face,
      fingers and toes" (reviewed, corrected; **the corrector's own parts are not re-reviewed**:
      the menton's re-derivation, the chin part, the breadth at sellion, the two new
      instruments' definitions); the node type's extension (`nervus::vinculum`: a parent by
      name, a numbers table with a source, numbers-only nodes, `Kind::Extreme`, twins by
      `mirror_twin`: the first rule mirrored front to back on the human's middle bones and a
      review caught it); the body data's pupil distance in millimetres (it was stored in
      tenths; rows scaled by hand, **no regeneration: the raw files are not on this machine**);
      **a group of parts with its own join width** (DISTANCE_FIELDS.md 7.16, text reviewed and
      corrected; `caro::Group`, `Flesh::with_groups`: the plumbing, with the safe ratio; a
      reviewer's reference, cull probe and five seeded faults run by a fixer who wrote none of
      it: all five had passed every test and are now caught). A body with no named group is
      bit for bit as it was. The enclosure refuses a body with a group that acts.
    - **What 7.16 says of the head, not yet built:** a group is a whole region (the whole head,
      skull included; a hand; a foot). Its narrow join holds for the group's own solid only:
      next to the border the body's join fills again, in a band of 20 mm times the neck's
      slope ratio. For the man that band always reaches the chin; a crease is kept only farther
      than about 31 mm (man) or 40 mm (woman) from the neck, at ratios of 1.54 and 2.00
      **that are not proved and must be read on the built body**. A 3 mm face join still fills
      a 1 mm lid crease: lids and lip lines need a narrower group or carving. The menton is
      buried at least 4.00 and 4.39 mm today (FABRICA's first figures were to the jaws' lowest
      points, not their nearest). Unreviewed in 7.16: Lemma 5, the band formula, (e) 5, the
      restated ratio and its proof.
    - *On `m6-homo` (`C:/sl-homo`, `a95c6c10`), in review (`C:/lv/lanes/rev-homo/12/`), not
      merged:* a plan's data (`nervus/planum.rs`: symmetry none, mirror or n-fold turn; digit
      chains; a feature list; order relations; `emit` makes the nodes and `twins_hold` holds
      every twin pair to the declared symmetry; tested on a three-fold body with seven digits)
      and the nodes view listing numbers-only nodes with their numbers and drawing them as
      hollow rings with `feature` links (**the ring has not been seen on the GPU**: no agent can
      pass a plan, and the human plan has no features yet).
    - **Next, in order:** the review's fixes and that merge; the face's numbers and nodes as
      plan data (build item 5: then a live picture of hollow dots through the picture check);
      7.16's item (B), the tighter ratio; a narrow review of the unreviewed parts of both texts
      **before the head is coded**; the extremum instrument and carving as text; study parts
      (a head, a hand, a foot alone at their own grid); the head. Beside it: the nodes view's
      readability slice (depth test, labels off the dots, coincident nodes, a ring's depth);
      the skin's widths on the field, the rig and the binding; the enclosure's second cost
      round. Reviews: `C:/lv/lanes/rev-homo/10` to `12`, `rev-nerv4/6` and `7`.
    - **Kept:** every coder, fixer and reviewer still overran (190k to 280k); a reviewer that
      builds in a worktree where the lead's batch is running loses its budget to the wait:
      one builder per worktree at a time. A reviewer's seeds are worth running even when it
      found nothing by reading: five of five survived.
  - **2026-12-07, evening: the face's numbers from measured sources, and readable nodes. It
    overtakes "Next, in order" in the bullet above.** The gate passed on `c23445d2` (4,440
    tests). Not pushed. Weekly usage 69% at the owner's last reading; **the owner (2026-12-07):
    slow down at 90%, pause at 95%**; a small project of theirs shares the meter.
    - *Merged and gated:* the plan's data and the face's 52 numbers-only nodes
      (`homo/facies.rs`; every number with its source: corpus, filed, or the engine's own); the
      join width's tighter ratio (DISTANCE_FIELDS 7.16 (i) (B); the wedge check of (h) is still
      owed); research file B10 (Grok's answer to the lead's request: measured landmarks for the
      face, fingers, toes, the ankle and the trunk's profile); FABRICA.md sections 11 ("The
      face's numbers re-sourced (B10)") and 12 (fingers and toes), reviewed twice; **a source
      range on a number** (`nervus::vinculum::SourceRange`: a human range of a named sample or
      a spread of design points, widened by the rounding rule; a person's own default outside
      an attached range refuses the plan, any other face's is reported); the nodes view's
      labels (`nodes_view/layout.rs`: off dots and each other, green leaders, the side kept,
      features first, a red mark where there is no room), its refusal of an entity not yet
      built (`entity_not_built`), and `picture.surface` (the level of detail and triangles in
      the capture's draw list). Reviews: `C:/lv/lanes/rev-homo/13` to `16`, `rev-nerv4/8` to
      `12`.
    - **Where the face's numbers stand:** attached and holding on all 4,476 accepted bodies:
      the gonion's `rise`, the eye's `height` and `tilt`. Owed with build item (c): the eye's
      `set` and corners' `back` (the fixed 12 mm is outside its range on 7 of the forty: **the
      lead's decision: `set` becomes a ratio of head length**), the nose tip's `rise`, the
      ear's `centre_rise`, the gonion's `depth`. Unresolved, no range until text items (f) and
      (g): `skull_forward`, the eye's `drop`, the chin. Our whole face lies about 5 mm in front
      of Young's measured from the tragion: not resolved (item (f)). Assumption A6 (the head
      bone's up is the Frankfurt normal) is unchecked.
    - **The owner's decisions (2026-12-07):** one baseline human form, and a population is a
      named set of numbers at the same nodes, each number with a default and a range ("we'll be
      going through multiple ethnicities"); the unclear-licence sources are used, labelled; the
      picture library is private now. The lead's default, said to the owner and not overturned:
      a non-commercial source (Gao 2025, Alabi 2016) is a comparison, never a number's source.
      **Open with the owner:** research file B10 on public `main` reproduces rows of those two
      papers' tables: trim them or not, and who.
    - **Two things the lead told the owner wrongly and corrected:** that the outer eye corner
      was 15 mm too far forward (it compared the pupil's depth), and that B10 confirmed the
      gonion's 10 mm (Robbins's heads are pitched 2.7° to 3.9° and must be levelled first).
    - **The labels were stopped at "usable with faults"** (four picture checks): a 12 cm view
      of the eyes names every node; the 36 cm view of the head leaves 15 unnamed, and only 7 of
      13 marks on the test layout can be seen. Known and left: one label about 50 px from its
      dot with no leader a checker could see while the record says none is missing; nodes
      behind the head draw over it (`hidden: unknown`); a faceted patch seen once in one
      capture and not reproduced (the answer now says what was drawn).
    - **Kept:** when `homo/facies.rs` changes, the lead's batch runs the ignored test over
      every accepted body (`cargo test -p specula-model --test homo_bodies -- --ignored
      the_face_emits_over_review_4s_grid`, four minutes): a range attached on the forty alone
      refused 15 bodies of a wider grid. Every coder and fixer overran again (160k to 277k
      against 90k to 130k), and two stopped with work uncommitted and no report.
    - **Next, in order:** build item (c) of section 11 (the six re-sourced defaults, the eye's
      `set` as a ratio, the ear's nodes moving with its centre, the burial figures redone),
      then (b), (d), (e); text items (f) and (g); fingers (item 23, from Greiner 1991) and toes
      as text first; the extremum instrument and carving as text; study parts; the head.
      Beside it: the depth test for hidden nodes; the skin's widths, the rig and the binding;
      the enclosure's second cost round (`m6-certa`, `54e1502c`, unmerged, unreviewed).
  - **2026-12-08: the face's defaults re-sourced, the hand as nodes, and a fault a picture found.
    It overtakes "Next, in order" in the bullet above.** The gate passed on `d0b5bea1` (4,479
    tests). Not pushed. Weekly usage 73% at the owner's last reading (2026-12-07); **the owner:
    three agents at a time until the weekly reset on Wednesday 2026-12-09; ask after it whether
    three still stands.**
    - *Merged and gated:* a sample on every filed number of research file B10 and a refusal of
      non-commercial sources (`nervus::vinculum`: `Sample`, `Compared`, `Extension`,
      `SAMPLED_FILES`); FABRICA section 11's build item (c), the face's re-sourced defaults (the
      eye's height and tilt by sex; the eye corner's depth as a ratio of head length with the
      pupil's set-back derived; the nose tip's rise; the gonion's depth; the ear's centre and
      tilt), every owed range attached and holding on all 4,476 bodies; the enclosure's cost slice
      (`intervallum::potentia`: 41 to 48 microseconds a culled reading, the 20 target not met; the
      search's inward walk is held by no test); **the four fingers and the thumb as numbers-only
      nodes** (`homo/manus.rs`: 29 nodes a hand, 463 a person; the thumb's angle is the engine's
      convention, unresolved under request 5); one rounding rule for the face and the hand
      (every printed value widened, the SD included); design texts reviewed and corrected: item
      (f) (the eye's drop and the skull's place: **the face moves up about 11.7 mm; the owner has
      not answered; nothing is built from it**), "The thumb, placed", "The fingers' thickness,
      derived", "The toes, placed". Reviews: `C:/lv/lanes/rev-homo/17` to `22`, `rev-nerv4/13` to
      `17`, `rev-certa/3` and `4`.
    - *Merged on `m6-una` (`f88f8e29`), not gated:* the nodes view charges a picture's share of
      its answer for what is shown, not for the caller's limits (reviewed: merge).
    - *On `m6-homo` (`C:/sl-homo`), not merged:* **the toes as nodes** (`homo/pes.rs`: 13 a
      foot, 489 a person; review 22 found the code right and seven of nine seeded faults passing
      every test; the fix round, `dd7e2099`, is checked by the fixer's runs only), and **the
      fingers' lengths being corrected in code** (below).
    - **A fault the first hand picture found, in merged and gated code.** Section 6 set each
      fingertip from the survey's height in its spread-hand photograph and took the finger's
      length from it: at the engine's 6 degree spread the little finger was 19% short, the index
      and ring about 5%. Three reviews had held the code to the text and the typed values to the
      source; none held the text's sentence "the segment lengths stay as filed" to its own
      arithmetic. Corrected as text (each chain from Greiner's links by one factor c, 0.9605;
      0.9631, which keeps the hand link and the frame's knuckle; review 17), being coded. **Not
      faults:** the end segment longer than the middle one is Greiner's own rows (his distal
      link runs to the fingertip's skin); the thumb's short middle piece is his landmarks. The
      nodes are his surface link points, not joint centres: the text now says so.
    - **The finger joints' girths may be regression predictions, not measurements** (research
      file R10-D, section D3): each finger's depth (an ellipse from breadth and girth: the
      engine's own shape, the deepest the body's sections allow) carries a computed range that
      stays unresolved until the source answers. The request file for Grok has six requests now
      (the lead added the sixth); FABRICA's "Requests to the research side" has eleven.
    - **Pictures** (`C:/lv/pics/4` and `5`, each through the picture check): the head, front and
      side, man and woman, after the new defaults: every dot at its answer's pixel, the changes
      as sized, nothing else moved. The hand: lays out as a left hand; the thumb and the outer
      fingertips lie outside the mitten form (it has no fingers). Known in the view: a finger's
      label shows only its last word ("tip" five times); the link from the hand bone's end to
      the thumb's base crosses the palm; a short-format head answer shows 48 of 67 nodes (ask
      detailed, or `max_nodes`); the design text's "concise under 16 KB" holds for the whole
      body only (the head's is about 43 KB with the samples).
    - **Two things the lead told the owner wrongly and corrected:** that the head's picture
      dropped 19 nodes because the samples overran the answer's ceiling (it was the short
      format's default of 48 nodes); and the first side pictures had two people in line with the
      camera (retaken one at a time).
    - **Open with the owner:** the face up 11.7 mm (item (f)); whether the hand's rest pose
      should be the survey's spread hand rather than 6 degrees; B10's non-commercial rows on
      public `main`.
    - **Kept:** a text placed on paper first and reviewed (the thumb, the toes) was coded to a
      thousandth of a millimetre; the fingers, coded from loose text, were not. A reviewer's
      seeds matter more than its reading: the toes' tests held two of nine. Every coder overran
      (250k to 334k against 130k to 140k); exact-list fixers on Opus medium ran 140k to 215k.
      A reviewer that stops mid-seed leaves the worktree changed: look at `git status` before
      the next agent.
    - **Next, in order:** the fingers' correction coded, batched, reviewed with the toes' fix
      round, merged, gated; the hand's and foot's pictures again; build items (d) and (e) of
      section 11; text item O (the orbit) and the head-height gauge before item (f) is built;
      text item (g) (the chin); the depths (`fabrica.12.thickness`) coded; the extremum
      instrument and carving as text; study parts; the head. Beside it: the nodes view's labels
      for digits and the depth test; the skin's widths, the rig and the binding; the enclosure's
      next cost round.
  - **2026-12-09: toes, depths, and the face on its measured anchor, built and gated. It
    overtakes "Next, in order" in the bullet above.** **PAUSED on 2026-12-09 at the owner's
    word (weekly usage 97%): nothing is running, no agent, no build, no engine. Pushed four times
    that day at the owner's word; the fourth push carries this line, so `origin/main` is the
    commit that holds it unless `git log origin/main..` shows more.** The last full gate
    passed on `7be43bf4` (4,513 tests); the two texts after it (the lips, the chin) passed
    the sized gate on `3a03cdf5` (the lips) and on `4eae7473` (the chin, and research file B12 with its reading; 4,513 tests). **To resume: the owner
    says when, and how many agents (it was two; three before that). The owner (2026-12-09)
    watches the usage meter and advises: the lead no longer asks for readings, and no agent is
    shown a count of what it has left (models shown how near a cap they are make mistakes over
    it; a limit is kept from outside the agent). Then start at "Next, in order" at the end of
    this bullet.** Worktrees: `C:/sf-una` (`m6-una`, the working line), `C:/sl-homo` (`m6-homo`,
    level with it), `C:/sl-certa` (`x-facies-three`, an experiment, never merged).
    - *Merged and gated (`6bec2728`, 4,496 tests):* the toes as nodes and the fingers' corrected
      lengths (reviews 22 and 23); FABRICA section 11's "The orbit, placed" and "The head-height
      gauge" (review 18, corrected; the fix round is not re-reviewed). Pictures of the foot and
      the corrected hand passed their check (`C:/lv/pics/6`): the little finger 66.2 to 81.7 mm,
      nothing else moved; the foot's nodes lie on the ground plane while the form's sole dips
      4 mm and the heel point floats 25 mm behind the form (the form's fault).
    - *Merged and gated (`79c336ca`, 4,502 tests):* **the fingers' depths**
      (`fabrica.12.thickness`: a girth and a depth at nine joints, unresolved under request 6;
      the finger breadths carry Greiner's ranges). Its coder ran no seeds and no batch; **the
      lead reviewed it by hand** (every typed value against A9's table; three seeds, each failed
      a test; the full batch) and corrected the text's breadth shares to the one rounding rule.
    - **The face's height.** The owner, shown three choices: "Best to wait. You can experiment
      by building 3 models". Built on a branch that is never merged (`C:/sl-certa`,
      `x-facies-three`, switch `SPECULA_X_FACE` 0 to 4; pictures `C:/lv/pics/7`, the woman's four
      front views spoiled by the man standing behind her). Then the research side answered
      (research file B11, on `origin/main` at `c573bd35`): ANSUR II's eye height is to the outer
      corner with the head level; in measured men the sellion stands 8.2 and 12.0 above that
      corner and the glabella 16.2 and 14.8 above the sellion; the chin stands 108 to 109;
      101.5 to 103.5 under the corner, where today's face has 122.4; 113.1. **So none of the
      three:** the corner on the survey per body, the sellion Young's 12 scaled above it, the
      glabella hung from the sellion, the lower face following. The owner: "Go ahead. At your
      discretion". Written as FABRICA section 11, "What research file B11 decides" and "Item
      (f) on B11" (K1 to K8), by the lead by hand. **Review 19 (the first agent the owner
      allowed again, at 93%): "do not build from it as written".** The lead had taken the
      largest of three measured figures (12) and left out the rows from the top of the head,
      which put the sellion and the glabella 4 to 6 too high; the per-body corner made the face
      ride on measurement noise (it is what refused 22 bodies); the gonion's proposed rule
      emptied its own check. **The anchor as it stands** (FABRICA section 11, "The anchor after
      review 19", L1 to L7; review 20: "build from it after these text fixes", made by the lead,
      not re-reviewed): the corner a fixed share of the head's height; the
      sellion and the glabella at the proportions of Kennedy's 1965 men under the vertex (the
      sellion 8.15; 7.80 above the corner, the glabella 16.10; 15.41 above it); the gonion's
      rule unchanged; the brow ends level with the glabella. Against today the sellion rises
      about 8, the chin about 7. All 4,476 bodies emit (the seventh switch of the experiment
      branch, `d0736630`). **Not settled:** the woman's figures are the men's proportions on
      her head (nothing measured on women either way); the sellion's height over the corner
      is uncertain by about 8 between three samples; the glabella now stands about 9 above
      the skull section that carries the head's length (the section stays until the head's
      form decides).
    - **The anchor is built** (build item (L-a): `homo/facies.rs`; merged as `e004baa2`, **the
      full gate passed on it, 4,507 tests**; not pushed). The coder's commit was reviewed to
      "merge after these fixes" (test gaps, closed by the lead: the reviewer's five surviving
      seeds each fail a test now) and the lead's batch was green before the merge. The median
      two match the experiment's print on all 26 values; all 4,476 bodies emit; P1 and F3 are
      guards by construction and named so. **Pictures** (`C:/lv/pics/8`, `la_*`): the picture
      check held every stated move within 0.01 and did not call it green, because the lead's
      list left out the nodes that ride along (the nose, the mouth, the chin's sides, the lids:
      all the construction's own); by eye it reads mixed, on recollected norms. **Unchanged and
      wrong:** the mouth's four points at one depth, 2 behind the subnasale (the engine's own
      `mouth_forward`; the filed lip figures stand 2 to 4 in front of the subnasale-to-pogonion
      line: the research side flagged the sign on 2026-12-09); the brow's three points at one
      height and depth. The research side also reads the gonion 4 to 5 lower than Robbins
      (not checked by the lead, before or after the rise).
    - **The face is read against what was measured** (build item (L-b): `specula-model`
      `nervus::caput`, the head-height gauge's asked layer; two instruments calibrated in the
      gate). Each row says what it is: a guard true by construction (H1, H2 and the four
      Kennedy shares of `V`, held tight, never evidence), a reference (Kennedy's 1950, 1965
      and 1967 men, his 1968 women, Young, Snyder: none held), or reported (H3: 103.8 to
      117.2 from the vertex to the corner over the forty). The coder stopped partway past its
      budget with no seed run; the review ("merge after these fixes") found a print that
      would have failed `print_guard`, four "by construction" rows that were not, and eleven
      faults no test caught; a fixer with an exact list closed them (twelve seeds each fail a
      test; **the fix round is checked by the lead's batch, not by another reviewer**).
      **L6's brow relation is not attached:** 4 of the forty bodies fail it at 1 mm. **Owed,
      named in FABRICA:** the split of `homo_unheld`'s head row; L6's count over the grid;
      the menton root's calibration case; Celebi's rows.
    - **A leftover found:** about a hundred `tail` processes and five shells from subagents of
      2026-12-05 to 07 were still alive on 2026-12-08; the owner ended them. List the machine's
      processes before saying nothing is running.
    - **Kept:** two agents in a row stopped "waiting on background work" with no report and
      their runs unfinished; a subagent's write of its report can be refused by the harness
      (its findings then exist only in its message). `!` in the owner's prompt runs Git Bash,
      not PowerShell.
    - **The lips in depth, as text** (FABRICA section 11, "The lips in depth: text item (g),
      first part"; by the lead, reviewed once to "build from it after these text fixes", the
      eight fixes not re-reviewed; nothing built). Built, the upper lip's middle stands 0.6;
      0.7 behind the line from the subnasale to the pogonion where Celebi's sample has it
      3.9; 2.8 in front. Proposed: each lip's middle gets a depth of its own from that line,
      the sublabiale from his sulcus depth, the stomion 1.2 behind the rearmost lip (the
      engine's own). The placed depths hang from the pogonion.
    - **The chin is left as it is** (the same section, "The chin against Celebi: text item
      (g), second part"; by the lead, reviewed once, the seven fixes not re-reviewed; nothing
      built). After the anchor the built face reads on Celebi's rows without a change: the
      subnasale 5.19; 5.06 in front of the glabella's vertical (his 5.2; 5.8), the pogonion
      −1.03; −0.73 (his −1.9; −3.5), inside one SD. P18 is to become that reading with his
      range (the count over the grid owed first). **The lead wrote that the menton's depth
      was the survey's; it is the 3D Facial Norms' mean, scaled: the review caught it.**
      Unsettled: his men's angle and distances disagree by 2.5°; `r_ch` is the one face
      length that does not scale.
    - **Request 19 answered the same day (research file B12, filed in the library; read into
      FABRICA section 11, "What research file B12 gives the chin and the lips", by the lead
      by hand after the pause was lifted to 98%, no agents: not reviewed; pushed with the
      third push).** His
      horizontal is ours to 0.3°; 1.1° on average (a measured angle from another sample);
      restated in our frame the woman's chin is 0.6 from his mean, and what is left sits at
      her subnasale, 1.9 behind his. The lips' landmarks are his (the vermilion's borders).
      His lengths may be uncorrected for a magnification of 1.09 (up to 0.5 on the numbers
      M1 and M2 use; filed as printed). The built man's lower face is 8.4 longer than his
      men's ratio gives: about half of the 2.5°. Nothing built changes.
    - **The chin's reading and the lips' placement counted over the grid** (FABRICA section
      11, the last part before section 12; `2f7e6bf1`, sized gate passed, 4,513 tests; by the
      lead by hand in the last hour before the weekly reset, with a throwaway test that was
      not kept: not reviewed; pushed with the fourth push). All 4,476 bodies emit. Celebi's range for the
      pogonion in front of the glabella's vertical leaves 16 of 2,244 women outside as
      printed (6 held) and one man outside by 0.07 as restated in our frame: **the lead's
      recommendation is to report P18 with his range beside it and not attach it.** The
      lips as proposed hold on every body; on receding chins the sublabiale is in front of
      the pogonion's depth, so no relation "the sublabiale behind the pogonion" is written.
      Libellus's state note and board were brought up to date the same hour (the board
      project "Next, in order (HANDOFF 2026-12-09)").
    - **Next, in order:** the lips coded from M1 to M3 with P18 as a reported reading (the
      grid's counts are in the text; the coder pins them with a grid test of its own), one
      coder; the
      brow's own rule; the split of `homo_unheld`'s head row. **The toes'
      joints as text** (FABRICA section 12, "What research file B11 gives the toes and the
      fingers", read by the lead, not reviewed: the built `mtp` nodes are points of the ball
      line, 10 to 25 mm behind the joints by the toes' measured bones, and the first two heads
      should stand level; Parham's lengths run along the foot's medial border; Greiner's finger
      points are a palm crease and the fingertip's silhouette, so rig item 27 needs a rule
      before it hinges a bone on `dip`). Build items (d) and (e) of section 11; text item (g);
      the nodes view's small round; the extremum instrument and carving as text; study parts;
      the head. Two request files of 2026-12-09 are with the research side; the second
      (request 18: Kennedy's tragion heights, a women's sellion) is not answered.
  - **The order from here (the owner's of 2026-12-04, the mesher's steps out):** (1) the person
    in small slices, each derived and written into FABRICA.md before it is coded: the upper arm
    under the acromion and the ankle (the forty's worst, +9.28%), then the skull, sex in the
    outline, the fit to the measured body (judged by the field instrument); (2) plans as data
    (generators within generators: FABRICA.md); (3) the fix rounds (the shape library's stage
    5, Elementa in the engine, effects and the flash governor); (4) trees, soft edges,
    machines. The outline pass (`m6-ora`) is treated as parked with the mesher (the lead's
    reading, said to the owner).
  - **Kept from the day:** nine builders ran past their context, every one on a slice that
    paired a derivation with code or pins. A derivation is written and reviewed as text first;
    a coder works from it; a finisher with an exact list does pins, texts and the batch (those
    finished under 210k tokens). The lead reruns a batch a builder did not, and reads exit
    codes. **The owner (2026-12-06): say at the time when a path is stalling and propose the
    change; do not grind on it.**

## The state of 2026-12-05

- **Three lanes landed on 2026-12-05, and the owner set a new direction. Read this first; it
  overtakes the order of 2026-12-04 below from its step 2 on.** Not pushed.
  - **Landed, each reviewed by models that wrote none of it and gated:** the hardening lane (the
    review's four majors: a body is set aside as it arrives, a request has deadlines for its head
    and its body, `specula find` never writes the player's kept values, Sepulcra's screens are read
    off the engine thread); **the nerve's number record** (`specula-core` `numerus`: a reading with
    unit, source and bound; instruments are private statics of each crate's `nervus` module,
    calibrated in the gate by `crates/specula/tests/calibratio.rs`; NERVUS.md is current); **the
    mesher's turned triangles and their measure** (`specula-model` `inversa`; no body at full
    detail has a turned face; 418 of 141,780 left over the 52 pinned sculpts, 504 before, each
    under a ceiling; DISTANCE_FIELDS.md 7.11). Reviews: `C:/lv/lanes/rev-dura`, `rev-nerv`,
    `rev-mesh2`.
  - **Owed from them:** a second hardening slice (the review's minors of 2026-12-04; Sepulcra's
    `tools.rs` disk work on the engine thread; `specula tune --settings DIR` writes kept values as
    `find` did; a broken `vision.json` at start should say to restart); pictures of the mesher's
    mended places (not taken; the owner said merge); `mesh.area`'s bound is loose by about 77
    times; the tool that exposes readings must emit only readings of calibrated instruments
    (NERVUS.md); turned faces are not yet an instrument on the number record.
  - **The owner's direction (2026-12-05): "We shouldn't be patch", and "At your discretion".** The
    lane showed the cause under the mesher's faults and the measure's alike: both read the field at
    single points and guess between them. The measure's crease rule is such a patch and is interim.
    **One design replaces the patches:** a figure is generated from named points, lines between
    them (the rig) and sections along each line, joined in one field (FABRICA.md's generators
    within generators); and its surface is **proved, not sampled**, by range (interval) evaluation
    of the field and of its slope over each cell: a cell is empty or solid, one smooth sheet, a
    crease or two sheets of named parts, or not proved (split in eight; at the floor, listed by
    place). The same machinery gives which part made a face, what the mesher did at a place, and
    proved bounds for facing, distance and volume. The owner: Claude works better generating and
    then adjusting numbers than shaping clay; "Maths is the key here".
  - **Next: a proof on one limb before any rework** (two round links and one smooth join, then
    the same limb as a body of two bones with sections), built beside the mesher, with numbers:
    how much proves at once, what is left at the join, triangles and time against today's mesher,
    measures that refer to the limb's own stations. The owner decides on those numbers whether the
    whole body follows. What exists (surveyed): guaranteed value ranges over a ball for every node
    (`field_range`, `Flesh::range_among`) and a kept active set from pruning; nothing bounds the
    slope (central differences only); the mesher is one uniform grid; sections are symmetric; no
    sample plan emits a body with sections. **The further mesher slice (two sheets within two
    cells) waits for these tools**: "Then we can go back to fully finishing mesher after we're
    done." The outline and skeleton as numbers, the person's second slice and step 3b are built on
    the proof's outcome; the fix rounds and step 5 stand as they were.
  - Weekly usage 19% on 2026-12-05 (13% at the start of the day).
  - **The proof lane as it stands (evening of 2026-12-05; `C:/sl-prob`, branch `m6-probatio`,
    `b936c8f4`, merged nowhere; scratch and tables `C:/lv/lanes/prob/1` to `5`, reviews
    `C:/lv/lanes/rev-prob/1` to `3`; the sources are
    [research round eleven](docs/research/library/R11-certified-meshing-sources.md)).**
    `specula-core` `intervallum` (f64 intervals rounded outward), `specula-model` `certa` (value and
    slope of round links, smooth joins and placements at a point and over a box, about the exact
    field of the stored f32 parameters; a box is empty, solid, skin, one sheet, a graph, two parts
    or unproved) and `textura` (a mesh from the proved octree). **On three shapes where today's
    mesher turns 267 faces, every one lies in a cell the proof could not prove.** A vertex inside
    each leaf (the lead's first choice, `Rule::Dual`) has no theorem: 8 turned faces in proved
    leaves. **Plantinga and Vegter's method as published (`Rule::Edges`: every two slopes in a leaf
    under 90° apart, a balanced octree, tetrahedra, a vertex on each edge whose ends differ) gives,
    on all eleven shapes, a closed manifold mesh with no turned face, no self-intersection, nothing
    left unproved and every vertex on the surface, re-measured by a reviewer.** It costs 11 to 43
    times the mesher's time and 4 to 15 times its triangles, with 5 to 9% slivers. Slices 5 and 6
    and their review are the next bullet, which overtakes "after it" here. **After it (as planned
    before that review):** thinning that keeps the guarantee (the reviewer's rule: inside a
    region where one axis component of the slope keeps its sign, the mesh stays a graph along that
    axis); a body's bone with sections (`caro.rs`: its creases and kinks will be listed leaves, and
    every new part needs its degenerate cases enclosed tightly); then the generator's points, lines
    and sections on top. What no source gives is worked out here and labelled the engine's own
    (certified sharp creases, triangle quality, a distance bound). **After the proof work (the
    owner, 2026-12-05):** reference pictures in the Specula Imagines library carry the generator's
    numbers that reproduce them; a number read off a picture is an estimate.
  - **Slices 5 and 6 and the fourth review (night of 2026-12-05; `m6-probatio` at `f38a18d9`,
    merged nowhere; tables `C:/lv/lanes/prob/6/run6.txt`, review
    `C:/lv/lanes/rev-prob/4/review4.md` with its probe `probe_review4.rs`). No building is started
    until the owner answers the design question below.**
    - *Built:* a ball link is decided by an exact sign; a lattice point whose interval holds zero
      is signed by the exact field at 320 bits; the paper's face table (`Tetra::Table`, a third
      fewer triangles than the engine's centre fan, `Tetra::Fan`); the Illinois root finder (under
      half the point evaluations); an f32 weld; a proved bound on the distance (`most_off`) and on
      the volume. A distance tolerance in place of a target cell is built and does not pay: its
      first-order bound asks 11 times the triangles.
    - *Measured (table, at the target):* on the eleven shapes and three more, closed, manifold, no
      turned face, nothing unproved; **5 to 10 times the mesher's triangles and 10 to 41 times its
      time.** On plain bent limbs the mesher is as close to the surface (largest |F| 1.2e-4 to
      6.3e-4 m against 1.4e-4 to 7.2e-4 m) and turns no face. The proved method wins only on the
      three shapes where the mesher is wrong (55, 191 and 21 turned faces; two limbs joined into
      one piece on two of them).
    - *The review's verdict: merge after fixes; and no cutting has an isotopy proof.* **The paper's
      tetrahedral cutting, as the dossier transcribes it, is refuted by a run in the engine**: a
      shape of the engine's own nodes (four large balls joined with a small join width, a pit
      narrower than a proved leaf) passes the 90° test with nothing listed and the table mesh grows
      a closed 12-triangle bubble the surface has not. It also happens under the paper's own
      subdivision (a leaf whose parent failed): two spheres where the surface is one. Any cutting
      of the faces from corners alone gives it. At 60° the same pits are listed, not mis-meshed
      (that 60° excludes every such bubble is not proved). **The fan: not settled**: about 70,000
      configurations through the real code found no failure inside the root (the same search
      found the table's 29 times); the cell's centre is never isolated (proved); an isolated corner
      is not ruled out. The per-leaf proof (the surface in a proved leaf is one graph along an
      axis), the exact signs, the enclosures and the distance and volume bounds were checked and
      hold. So the honest guarantee today is "closed, manifold, exact signs, the surface a graph in
      every proved leaf", not "isotopic".
    - *Owed before a merge:* `Weave::edges` defaults to the refuted table (`textura.rs:207`): the
      fan, or a guard (a closed component inside one proved leaf contradicts the per-leaf proof:
      list it or split); the module doc of `acies.rs` says the paper's case is "not constructed"
      and it now is; the f32 weld does not keep orientation (2 to 3 faces flipped at 60° on one
      shape: slivers thinner than an f32 step); `table_is_a_triangulation` does not hold the table
      against the paper's figure; "every other sign is F's own" is true only where `zero_signs`
      is 0.
    - **The owner's answer (2026-12-05, night): meshing is parked as an aside.** "We will return to
      it eventually, but we need to get to work on building everything else. Meshing will benefit
      on those." The lead had put a choice between three ways of meshing to them; they asked how
      the work had come back to meshing at all. It had drifted: the agreed proof was the cells'
      classification and the limb as a body with sections, and from slice 3 the lane built a mesher
      instead (the lead's choice, not the owner's). **So: no mesher work of any kind** (no new
      cut, no thinning, no cube algorithm, no hybrid, no further slice of today's mesher) until the
      owner reopens it. `m6-probatio` stays at `f38a18d9`, merged nowhere, with review 4 as the
      place to start from. **What goes on:** the proof as an instrument only (which cells are
      proved, which part made a face, what the mesher did at a place); the same limb as a body of
      two bones with sections under the proof, with measures at its stations and numbers for the
      owner; then the generator's points, lines and sections; then the rest of part 4. A
      comparison with today's mesher is a number to report, never a reason to build a replacement.
      No builder is started until the owner says.
  - **A test that passed by timing, mended (`f8abfdc5`, by a Sonnet builder, not reviewed).**
    `trace::tests::the_nonblocking_read_sees_buffered_events` failed once: the panic hook's read
    skips any lock that is held, and other tests' reads hold the registry, a thread's buffer and
    the ring for a moment each. The read now says what it skipped (`last_nonblocking_with`,
    `Skipped`), the test asserts only on a read that skipped nothing, and a second test holds the
    locks and shows the event missing with the reason given.

## The state of 2026-12-04

- **A whole-project review at `df415832`, and the optic nerve added to part 4 (2026-12-04). Read
  this first; it overtakes the order in the bullet below.** Five reviewers who wrote none of the
  code, read-only. The gate passes; the hard rules hold; determinism and the module host's
  protections are sound. **Owed, four majors:** (1) `specula-protocol/src/http.rs:204` sets aside
  a body's whole Content-Length (up to 16 MiB) before a byte of it arrives (64 connections took
  1 GiB in a probe); (2) `server.rs:274-289`'s idle timeout starts again at every byte, so slow
  clients can hold all 256 connections; (3) `specula find` can call a script a win that is not
  one: a save's load tells the rules the kept values as they are now, not as they were
  (`shell.rs`, `put_back`), and its replay check loads the same way; (4)
  `games/sepulcra-app/src/hud.rs:298` reads changed screens from disk on the engine thread with no
  size limit, and the guard scans only `crates/specula`. Minors: 1,024 `initialize` calls push out
  every other session and cancel its jobs; `tune` does not stop when it has converged; an older
  save can write a lower kept best over the player's; snapshot v4's `carried` changed meaning
  without a version; platform rounding in ragdoll fitting and timeline ticks; guard gaps (a
  lowered print allowance is not enforced, `dll_owners` misses `cfg_attr` forms, a vendored path
  crate passes `zero_dep`, `disk_guard`'s crate list, `authority_guard` stops at a one-line
  `#[cfg(test)] mod`). Lanes: `m6-ora`, `m6-homo`, `m6-formae5` and `m6-machina` merge without
  conflict; `m6-fx` has 10 conflicts, `m6-formae` 6, `m6-elementa-engine` 6, `m6-arbor` and
  `m6-margo` 2; the twelve branches wholly in `m6-una` were retired with their
  worktrees at the owner's word the same day (`m6-sculpt`, `-bounds2`, `-mesher`, `-body2`,
  `-turres`, `-exemplar`, `-sprite`, `-clock-tests`, `-formae4`, `-elementa`, `-fix-text`,
  `-usus`; so `C:/sf-harness`, `C:/sr-k29` and `C:/sr-k30` named below are gone; the body's
  review minors, queue item 28, are made in a new worktree). **The main checkout's branch
  `m6-first-hour` is fast-forwarded to `m6-una`** (it was 195 commits behind and loaded the
  HANDOFF of 2026-11-24): after a commit on `m6-una`, fast-forward it again.
  - **The owner, the same day, after asking how Claude sees:** the engine is to be the agent's
    optic nerve (low-order processing in the engine, a richer signal to the agent), with figures
    made stickman first and shapes put on in order, sculpting only for extreme detail; "make this
    so easily enough, that you can measure and actually trust the numbers, not just have to test
    them". The plan is [docs/design/NERVUS.md](docs/design/NERVUS.md), an item of part 4 in the
    roadmap, done before part 5.
  - **Generators within generators, decided the same day** ("This stays within Part 4 and shape
    libraries"): points joined by lines that are also the rig, a shape generated along each line,
    all merged in the body's one field, a fit "until they all match", details at anchors; realistic
    or anime by numbers; 2D and 2.5D from the same source. No new crate: `specula-exemplaria`'s
    plans become data, `specula-model` builds what they emit. [docs/design/FABRICA.md](docs/design/FABRICA.md),
    "Decided: generators within generators"; a part 4 item in the roadmap. **It comes in the order
    as (3b), after the person's second slice**, whose section words it generalises.
  - **The order when work resumes, approved by the owner on 2026-12-04 (their order of 2026-11-29
    kept, the nerve's slices beside it, the generators at 3b):** (0) the review's four majors, one small hardening lane;
    (1) the mesher's turned triangles, with the nerve's turned-face measure as its test, and beside
    it the nerve's number record and its calibration in the gate; (2) the nerve's outline and
    skeleton as numbers (N2 with N1), then the outline pass's review judged with it, then its merge
    (full detail only; the distance decided by the machine); (3) the person's second slice, judged
    by N1 and N2; (4) the fix rounds (catalogue, Elementa, shapes stage 5); (5) effects, trees,
    soft edges, machines; the nerve's attention (N5) and change and motion (N4) before part 5
    begins. Weekly usage 11% on 2026-12-04; the owner says when work starts.
- **Where the lanes stand at the pause of 2026-11-28 (midnight). It overtakes
  the bullet below it.** `origin/main` is `f0a322a6`. Landed on 2026-11-28, each reviewed by a
  model that did not write it and through the full gate: the fire simulation, the 2D baker,
  two rounds of test timing, the shape library's stage 4, the sample library's frame, the
  sculpt branch, the gate's speed step scaled by the machine's load, research rounds eight to
  ten, **Sepulcra's elemental stones** (furor; rubble that is temporary, with a health bar; the
  shipped game unchanged) and **the body's foundation** (`caro`: one distance field round a
  skeleton, a join of any number of parts, normals from the field's gradient; DISTANCE_FIELDS.md
  section 7).
  - **The owner's words of that day:** stop at 90% of the weekly usage and talk; slow down from
    80% (only finishers, picture checks, narrowed reviews, merges); **the outline pass keeps
    going until it is done** ("I want it in"); trees are open-grown only ("Open grown will
    do"); the mount's disk work goes to a worker and no guard's allowance is widened ("2 will
    do"), and the lead may bring the guards' written reasons up to date, wording only; the
    order of making a person is FABRICA.md's; "maths, not pictures": a form is made right by a
    rule and a measured number, and a picture is the check that finds what nobody measured.
  - **Decided with the owner at the pause (2026-11-29, 88% of the weekly usage; nothing was
    running), and the order when work resumes:** (1) **the sculpt's mesher hands over two
    triangles turned inside out** (the biped's armpits, the forked body near a prong): mended
    first ("Fix the mesher first. Important for the long term"); it limits the outline pass,
    shades dark, and trips the fold checks; (2) the outline pass's review, then its merge: it is
    **on, on the full-detail level only, and how far away full detail is drawn is decided by
    the machine** ("make it dynamic": far on a fast desktop, near on a laptop or a mid-range
    card): measured on the machine as the light report measures, within bounds the game's maker
    sets, never from a table of hardware names; (3) **the person's second slice**; (4) the three
    fix rounds one step from landing (the catalogue, Elementa, the shapes' stage 5); (5)
    effects (the governor), trees, soft edges, machines. **Builder slices are made much
    smaller, and the hand-over order goes at 320k tokens**: the outline pass took five
    builders. Before saying "nothing is running", list the machine's processes: five waiting
    loops and six file followers left by subagents were found only when the owner asked.
  - **A blind test the owner asked for** (one sculpted head, twelve faults, four controls, each
    as an image, an ASCII grid and numbers; Opus and Sonnet judges): against a reference, text
    found 9 or 10 of 12 faults and images 5 to 7; only images found a dent; image and numbers
    together 11 of 12. So a checker is given the form as numbers beside a picture, never a
    picture alone for proportion. Four times that day a picture misreported a fact (red
    "inside-out" faces twice: the camera's near plane, and the clay view's own stain, since
    mended on `m6-formae5`; a goblet's "gap"; the cause of an edge between two limbs).
  - **On branches, not merged, each with its decisions in
    `.swarmnotes/m6/part4/lanes-2026-11-24/*-decisions.md` (the last parts) and the lead's queue
    in `C:/lv/lanes/QUEUE.md` (items 32 to 48):** the body's outline pass (`C:/sl-ora`,
    `m6-ora`, `c680aedf`: a mesh follows its field to a stated tolerance, worst places first, so
    that running out of work is never a loss; inside a build every one of the five test bodies
    is improved for about 0.1 s; an independent off-and-on check is green: thin tips and the
    notch where limbs part are rounder, nothing is worse, and at a game's distance nothing
    differs; not reviewed; limited at the biped's armpits by two triangles the mesher hands
    over turned); **the first
    person** (`C:/sl-homo`, `m6-homo`: built from the measured body on the old figure's rig;
    every length within 1% and girth within 2% save the chest's; forty bodies build; **reads
    "barely" as a person**: a second slice is owed: a section with a front, a back and a place,
    a skull, a pelvis, sex shown in the outline, a bone's bound local to its pieces); the
    catalogue (`m6-formae`: review 5 "merge after these fixes", three majors); the shape
    library's stage 5 (`m6-formae5`: review "do not merge": a suggested value must pass when
    used; then its look slice); Elementa in the engine (`m6-elementa-engine`: review 3 "do not
    merge", incomplete); effects (`m6-fx`: the seed played is the seed measured; then the look;
    then the governor, without which no explosion over 2.25 m is accepted); trees (`m6-arbor`:
    the oak reads as an oak; needle cards vanish past 30 m; the birch has no character); soft
    edges (`m6-margo`: the star mended; the gear's teeth, the heart's notch, slivers); machines
    (`m6-machina`: slice 2).
  - **Not started:** the atlas in `specula-corpus` (round ten's angles and small parts); levels
    of detail 1 and 2 fold (`lod.rs`); `asset_streams` takes 36 s at 19,990 recipes before the
    loop; `sight_frame` saying when the near plane cut a model; a form probe that reports an
    outline as numbers; plans as data (FABRICA.md), to be raised when a third plan is written.
  - **Kept from the day:** every builder overran its context (slice smaller; the hand-over
    order goes at 320k); an agent "waiting on its own work" for forty minutes is stuck (lanes'
    rule 23); three lanes that looked ready were stopped by their reviews.

- **Where the lanes stand (2026-11-28, early morning). Read this before the table of
  2026-11-24 below, which it overtakes.** The owner, 2026-11-27: "Complete everything as before
  but do not push into part 5. I want libraries set up"; agents are Opus and Sonnet with a
  stated effort, used leanly (lanes' rule 18; the Relatum note `m6/part4/economy`); **at 90% (raised from 80% on 2026-11-28) of
  the weekly usage, pause and advise** (the lead cannot read the meter: the owner gives
  readings; 22% at 22:17 on 2026-11-27, about 3% an hour with ten agents; start nothing new
  past 80%).
  - **Merged, gated and pushed (`origin/main` is `f165302b`):** the fire simulation
    (`specula-elementa`), the timing tests' two rounds, the 2D sprite baker, the shape
    library's stage 4. **The full gate passed on `f165302b`** (3,756 tests, repeats, slow
    workers, speed, clippy for both targets, both builds). The gate before it failed on one
    speed budget (`specula-studio`, `reading_the_largest_record_is_bounded`: 467 ms against
    400; 220 ms quiet, 368 to 750 ms with other builds on the machine): the budget is now a
    second, with the measurements beside it (`bf0136dc`, by the lead, not reviewed). The live
    checks were not run whole.
  - **In review or a fix round, each in its own worktree:** the sculpt branch (`C:/sl-mesh`,
    `m6-sculpt`: a quick range for a flat ellipsoid and two weights at zero are with a second
    reviewer; the creature `body` lane waits on its merge); the sample library's stage S0
    (`C:/sl-tpl`: the relation check over the size, with a fourth reviewer); Sepulcra's
    elemental stones (`C:/sl-turres`: wind and frost are checked when content loads, with a
    fourth reviewer); soft edges (`C:/sl-edge`: the ordinary cases all build; a fifth builder
    has the heart at detail 256, a tip thinner than the floor, and a named refusal for
    parallel sides that meet at once); the catalogue (`C:/sf-formae`: a finisher is running
    its seeded faults, live checks and stall measurements); elements in the engine
    (`C:/sl-elem6`, third builder).
  - **Effects:** the particle and effects lanes are joined on `m6-fx` (`C:/sl-fx`): one
    pipeline, the measured flash check on the caller's thread, nothing ever "pending a flash
    verdict". The look lane (`m6-effectus-look`) is being merged onto it. **The look lane's
    colour rule is wrong** (one colour given turns the red hold off for the library's own
    reds beside it: `C:/lv/lanes/rev-fxlook/fxlook-review2.md`) and is the next job on that
    branch, then the Rust port of `scripts/vfx_check.py` (it fails against the new pipeline),
    one review of the whole branch, and the look's next round
    (`C:/lv/lanes/fxlook/4/picture-check-4.md`). **The flash governor is not built: lightning
    is shown to nobody before it is.**
  - **The lead's queue** is `C:/lv/lanes/QUEUE.md`; the decisions are the `*-decisions.md`
    files beside the lanes' rules (`sculpt-` and `margo-decisions.md` are new). Research round
    eight, section A (soft edges) is in `docs/research/library/R8-*`; sections B to D are
    asked for and not delivered.
  - **What the night taught:** four builders ran past the 350k-token hand-back (to between
    440k and 540k); two finishers stopped with work uncommitted and no report and had to be
    resumed; in four lanes a reviewer's seeded fault passed tests the builder had called
    able to fail. A narrowed re-review costs about 250k tokens; six of the seven tonight
    found something that had to change before a merge.
- **The measuring is over; part 4 and the libraries are next (the owner, 2026-11-24).** After
  two readers' assessments of Day Market again: "Fix them but after that, we're no longer
  doing any further testing. We did as much reduction as we can. We need to move on with
  finishing shape, sfx, recipe and template libraries, and then rest of part 4 and onwards."
  The corrections are made ([LEVERAGE.md](docs/design/LEVERAGE.md), the last part). No more
  `examen leverage` builders or judges, and no further debugging toward cost parity, unless
  the owner asks. Where the cost stands: about two to three times a plain build on jobs of
  this size, nearly the same game delivered; cheaper on one job (the 3D change, 0.68). The
  bullets below on the comparison are the record of how it got there, not work in hand. The
  pause on part 4 of 2026-11-22 ("We're still paused on shape, recipe, template, and sfx")
  is lifted by this.
  **Subagents, as many as the work needs (the owner, 2026-11-24):** "I want you to run as
  many sub agents as you need to get sfx (sfx meaning like lightning, fire, and all that),
  and then the template and so on. How you do it is at your discretion. But I want it done".
  This replaces "by hand only" below for part 4 and the libraries. Lanes in worktrees of
  their own, each reviewed by a model that wrote none of it before the lead merges, pictures
  checked by a model that did not take them; `model` always passed (Opus for builders and
  reviewers, Sonnet for picture checks). The machine's memory is the limit, not the owner
  (`CARGO_BUILD_JOBS=3` a lane). The lanes' shared rules:
  `.swarmnotes/m6/part4/lanes-2026-11-24/rules.md`. **Started 2026-11-24:** the sculpt's box
  mend, finished from where it stopped (`C:/sr-k30`, `m6-bounds2`; the shape library's forms
  as sculpt nodes wait for it); a project's catalogue and the orientation, finished from the
  18 uncommitted files (`C:/sf-formae`, `m6-formae`); the effects library, its design note
  and build plan first (`C:/sl-fx`, `m6-effectus`); the library of sample assets, its design
  note and build plan first (`C:/sl-tpl`, `m6-exemplar`). Scratch: `C:/lv/lanes/`. Probe
  ports 7800 to 7839, ten a lane.
  What part 4 had open is in the table below and under "Where M6
  stands".
- **Where the lanes stand (2026-11-24, late).** A lane is merged only on a "merge" from a
  model that wrote none of it; every builder's report so far claimed more than its review
  found. Reviews are in `C:/lv/lanes/rev-*/`, picture checks in each lane's scratch folder
  (`picture-check*.md`), the lead's decisions in the four `*-decisions.md` files beside the
  rules.

  | Lane (branch, worktree) | State |
  |---|---|
  | Elementa, the simulation of fire, cold and wet (`specula-elementa`) | **merged** after five reviews |
  | Tests that depended on the machine's speed, round one | **merged**; round two running in `C:/sl-clock` (three more seen failing under load: a lighting test, a thread-time test, a streaming test) |
  | Library research, round seven | **filed and checked** (`docs/research/library/`, the README's last part) |
  | Sculpt box (`m6-bounds2`, `C:/sr-k30`) and mesher (`m6-mesher-skip`, `C:/sl-mesh`) | each reviewed to "merge"; being joined as `m6-sculpt` in `C:/sl-mesh` (the box review's item M: the mesher's column ranges must read an outline, or they are charged about 770 times too little); one more review, then merge |
  | A `body` shape for creatures (`m6-body`, `C:/sl-body`) | **rejected by the lead** for visible rims between parts; a third builder after the sculpt merge: one field, one meshing, then simplify (`body-decisions.md`) |
  | Shape library stage 4, 25 more forms (`m6-formae4`, `C:/sl-f4`) | round 2 built (the cap cutter's three faults mended); second review running; pictures: 21 of 25 read as named, bell, baluster, cup and bead doubtful |
  | Soft edges past an inset's events (`m6-margo`, `C:/sl-edge`) | round 2 built (work bounded); second review running; **no new pictures taken**: the look findings wait for a third builder |
  | Catalogue and orientation (`m6-formae`, `C:/sf-formae`) | builder mending the first review |
  | Effects library, engine side (`m6-effectus`, `C:/sl-fx`) | round 2 built (compositions off the engine thread, gore setting, light fade); second review running |
  | Effects' look (`C:/sl-fxlook`) | second round of look work running; second picture check: fire, explosion, campfire, sparks read; bonfire, torch, blood, impact barely; welding no |
  | Particle additions: beams, rings, wind, measured flash check (`C:/sl-scin`) | fifth builder finishing the flash check, which scores an effect with the watch's own code |
  | Elementa in the engine, stage 6 (`m6-elementa-engine`, `C:/sl-elem6`) | built; first review running |
  | Sample library, stage S0 (`m6-exemplar`, `C:/sl-tpl`) | builder mending the first review |
  | Sprite baker (`m6-sprite`, `C:/sl-bake`) | first review: do not merge (a bake started from a shell loses its GPU pin and re-uploads the model every cell); fourth builder mending |
  | Sepulcra's elemental stones and the exploding dead, rules (`m6-turres`, `C:/sl-turres`) | builder mending the first review; maps, models, strings and balance are stage 2 |

- **The owner's decisions of 2026-11-24, for the lanes.**
  - *Effects are made by code and mathematics, never drawn images or sprite sheets* ("I believe
    those effects result better through maths, and code"); when one looks weak, the fix is
    better mathematics.
  - *Fire destroys things itself.* The lead's reading, put to the owner as theirs to overturn:
    of things; `flesh` is charred and the rules are told, so that a creature's death stays the
    game's.
  - *Blood on hit, with gore.* Gore is a project owner's setting, unset in a new project; the
    agent asks the owner. The owner's own: on.
  - *Lightning:* at most three flashes; every bolt random in shape and always ending on its
    target.
  - *Sepulcra tests the elements:* stones of fire, lightning, frost, wind (no damage: it pushes
    the dead back in their lane by physics and recharges each shot) and earth (rising spikes),
    and an exploding dead that breaks the walls of the lane beside it and still bursts when
    killed. They go on the shipped maps.
  - *Research gaps are filled by working them out* (derivation, scaling, reference pictures,
    building in the engine and looking), recorded as the engine's own estimate and never as
    measured.
  - Documents for the second reader go to the folder the owner named for them (not written
    here: it is private), and are announced only once they are there.
- **Disk and the person's own things (lanes' rules 13 to 16).** The drive fell from 317 GB free
  to 20 in a day from per-lane and per-reviewer build folders: lanes build with
  `CARGO_INCREMENTAL=0`, make no second target folder (a reviewer builds in the lane's own
  worktree) and stop under 15 GB free; a merged lane's `target` is deleted. Every `specula`
  command a lane runs names its own `--settings` folder and `specula new` its own `--in`: one
  lane's scratch project turned up on the owner's start screen and another made a project in
  their home folder (both removed, 2026-11-24).
- **By hand only, and lean.** The owner: "Only by hand working", then "For now we'll stick to 1
  agent". No subagent, and no paid measurement (`examen leverage` builders and judges) beyond what they ask for, until they
  say. When subagents come back: one or two at a time, and always with `model` passed (Opus for
  reviews and builders, Sonnet for picture checks; never Fable).
- **One line, gated.** The working branch `m6-first-hour` holds everything: the shape library
  (stages 1a to 5a), the mesher's mend, the sculpt's box mend, the light and faceting rounds, and
  the fixes of `m6-usus`. **The full gate passed on `2da88f08`** (3,584 tests, repeats, slow
  workers, speed budgets, clippy for both targets, both builds): the first full gate since
  `bec48409`. **The live checks: 71 of 72 passed on it** (2026-11-21, `C:/lv/live1`), the
  window's own among them. **`m3_exit` failed once and its cause is not proved**: on the
  integrated GPU the boss wave's frame pacing was 23.7 ms at the 95th percentile against a
  budget of 20.9. Run alone straight after, it passed with 7.6 ms (`C:/lv/live2`). In the run
  that failed the GPU's own time for the same scene was 1.7 times higher (9.8 ms a frame
  against 6.0) and a system process (`csrss`) was drawing on that GPU, which it was not in the
  run that passed: that points at the machine and not at the window's loop, and it is a
  reading, not a proof. Run the checks whole again on a quiet machine before calling the
  window's loop clean.
- **The pause of 2026-11-21 is lifted** (the owner, after a second reader's reports on the
  comparison: "Pause is now off. Build a plan around our findings and what you'd do, then
  execute it."). The reading both agreed on: the engine's cost is the number of requests after
  the first code, each reading the whole context again; the bridge's "fault" was a brief asking
  more than friction gives; the world page was wrong on bounce and friction; the guide
  prescribed "edit, run, read".
- **Built since, by hand, gated, not reviewed** (FIRST_HOUR.md, sections 14 and 15): the guide
  says "write the game whole, then run it"; the world page corrected; a slab that carries
  (`Spawn::carries`, snapshot version 4); a run that speaks a brief's own input words
  (game.json `inputs`) and is read on its way (`specula run --at T,T --keys a,b`), with the
  world's places and the sounds in the report; a number the rules read from the run
  (`Cx::param`, `--set NAME=v,v`); `specula tune` (a number bisected to a condition) and
  `specula find` (a script of inputs searched over the game's saves, played again from the
  start before it is answered; 90 s unless told); `specula run --sounds DIR`; the live check
  `search_check`. The owner's rule for the searches: whether a builder uses one is decided per
  task by the lead, who monitors the builder and may decide in its brief before it works (a
  job's `lead` lines in `evals/`; the report marks such runs as directed).
- **Three faults of the engine found on the way, all mended:** a test that passed by the
  machine's speed (`261e8d60`, the cause of CI's red on `349c9e64`); a save that lost the events
  the rules had still to be told, so a game put back from a save of its start ran a tick apart
  (found by the comparison's first builder: a script `find` called winning did not win); a
  carrier that gave nothing to what came to rest on it while it moved (found by a medium3d
  builder; mended after the runs, **not measured**).
- **The second six-job comparison (2026-11-22; the owner asked for it; the paid runs are
  done, 38.65 USD at list prices).** Engine over plain, weighted tokens, with the figure of
  2026-11-21 in brackets: small 1.69 (1.77), medium 1.44 (1.22), change 1.87 (1.18); small3d
  1.19 (1.62), medium3d 0.88 (1.71), change3d 0.80 (1.24); checks passed level on every job
  ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md), the results of 2026-11-22). **In 3D the
  engine came level with a plain build; in 2D it did not move.** Two runs a cell: the 3D
  ranges of the two arms lie over each other, and the plain arm alone moved by up to 29%
  between the two passes, so "level" is what the 3D figures support, not "cheaper". The engine
  builders were directed by the lead, not cold. In 2D, more ways to check brought more
  checking (twice the requests), and a plain build of that size is five to eleven requests: a
  project that must be read first cannot be cheaper than that. `specula find` found the change
  job's new board and did not find a winning script for the bridge board (in 90 s or 500 s).
  **Nothing further is paid for until the owner says.** Not built: hooks. Not measured: a
  cold engine builder on the mended engine, the carrying mend, a job larger than medium3d.
- **A second reader's bug list, mended (2026-11-22, by hand, not reviewed)**
  ([FIRST_HOUR.md](docs/design/FIRST_HOUR.md), section 16): a damaged save could hang the
  engine (a snapshot's settings are range-checked now, and a fuzzing test holds it); a
  `--set` name no rule reads is said; a check takes `set`; `Cx::take_events`;
  `run.sounds_heard`; every public word of the SDK and a sound recipe's fields on the two
  pages a builder reads. Found on the way by `search_check`, and mended: the sounds a run
  reports were no part of a save.
- **The owner's direction (2026-11-22):** "We're still paused on shape, recipe, template, and
  sfx, part 4 and onwards plan until we get this fixed. We're debugging until this engine
  makes sense to be used by you and other agents." Part 4 and everything after it wait; the
  work is faults and the cost of use, until a comparison shows the engine pays.
- **The owner's standing authority (2026-11-22) for one more full comparison** after these
  mends ("Cost are acceptable. Not a issue."). The design: **cold builders** (the jobs' lead
  lines left out: `"lead": false` in both settings files), five runs a cell on the six jobs,
  and the 2D `large` job (written 2026-11-17, never measured) at three. About 135 USD at
  list prices, said to the owner first. After that one pass, paid runs need their word again.
- **Linux is the second reader's side** (the owner, 2026-11-22: it works on a Linux machine,
  builds what the engine needs to start there, and its work comes to `main` by the owner's
  word; this checkout pulls when the owner says). [docs/design/LINUX.md](docs/design/LINUX.md)
  says what runs there, what does not, and where a Linux machine finds faults this one
  cannot. **`origin/main` may move without this session: fetch and look before any push.**
- **The cold comparison is done (2026-11-22; 66 builds, none failed to run; 110.35 USD at
  list prices, of which the judging is 76.91)**
  ([LEVERAGE.md](docs/design/LEVERAGE.md), the last results). Engine over plain, weighted
  tokens, five runs a cell: small 1.70, medium 1.65, change 1.29; small3d 1.38, medium3d
  1.01 (with fewer checks passed), **change3d 0.68** (four of five engine runs under every
  plain run: the one job the engine is cheaper on). **The 2D `large` job, measured for the
  first time, three runs: 5.92 times a plain build, and three checks fewer.** Its three
  engine builders spent 29, 47 and 23 requests reading the engine's documents and source
  for what no page says and, in one case, the engine cannot do: **a game has no way to keep
  anything of its own between two runs of the program** (a best score, a saved run; all
  three failed both items). So "the engine pays where a game is larger" is an aim and not a
  finding. Next by hand, from the ledgers: a game's own kept data; screens of the game's
  own opened, closed and named; a run's lines read by key without being in the report
  (`--keys run.sounds_heard`: four of five medium3d engine games failed "silent at volume
  0" because no builder wrote the line into the report). Then the large job again, engine
  arm only. The owner allowed a second full pass while away ("Full second pass is
  permitted"); none has been started. **Owed to the owner when they are back: the reminder
  on hooks that no harness owns** (they asked for it if the cold pass showed no savings;
  it showed one job in seven).
- **What counts as success, agreed with the owner on 2026-11-22** ("That's also my current
  definition of success"), set before the next measurement: (1) a game that outgrows one
  sitting costs no more through the engine than without, with as many checks passed: the 2D
  `large` job from 5.92 to 1.0 or under; above 1.5 after the mends means the design is wrong,
  not that more holes need filling; (2) both change jobs under 0.8 (cold: 3D 0.68, 2D 1.29);
  (3) the advantage grows with size, shown on a second large job and one larger still,
  written before they are measured; (4) never measured: three agents building one larger
  game finish for fewer tokens, or far less time, than one agent and than three sharing a
  plain folder; (5) no cold builder opens the engine's source (cold: 14 of 33 did). **Not a
  target:** a one-screen game (a plain build is six requests). Every report gives the
  builders' cost and the builders' with the judges' side by side.
- **A second reader's three passes over the cold comparison (2026-11-22)** recomputed every
  figure from the raw streams (all held) and corrected the lead's reading: the engine is
  never dearer a request, it loses by their number; the holes are about half the large
  job's loss (about 2.6 to 3 times is left without them, by subtraction, not measured);
  screens cost as much reading as kept data; the lead's aids went unused (`play` 353 times,
  `check` 9, `tune` 0 in 33 runs); builders still opened the SDK's source for types.
- **The plan, four stages, each ending in a measurement** (the owner: "Start the steps"):
  **1, the holes** (built, FIRST_HOUR.md section 17: a game's kept data, screens the rules
  put up, a key read by itself, `ui.texts` and `ui.focus`, what the engine does not do),
  then the large job again, engine arm, five runs; **2, the shape of a build**: a much
  smaller project to start from, an index of the SDK's signatures, one command that plays
  every check of a brief and says what changed (results handed over without a request, in
  a form no harness owns), then large and small again, both arms; **3**: a second large job
  and a larger one, and three agents on one game; **4**: back to part 4. The second reader
  reviews each stage from a bundle before its measurement.
- **Stage 1 measured (2026-11-22; 22.90 USD): the large job is 5.61 times a plain build, from
  5.92.** The mends fixed what was delivered (30.2 of 31 checks, from 28.3; the saved run and
  the best score pass in all five) and not what it cost: all five builders still read the
  engine's source, 20 to 41 requests each, now for the next things (a title button that
  begins a run another way, what `start` does, `keep` and `show` beyond the guide's lines,
  numbers in a text in three languages). **A hole closed uncovers the next**
  ([LEVERAGE.md](docs/design/LEVERAGE.md), the last results). Stage 2 as planned may bring
  it to three or four; it will not bring it to one. **The question put to the owner, not
  answered yet:** at this size the cost is that the project shell decides things a builder
  must find out, where a plain builder decides everything in code it wrote. Two ways on:
  (a) the rules may drive everything themselves (put any screen up, begin and end a run,
  hear every button and key), so that a builder who wants the shell's help takes it and one
  who does not never has to learn it; (b) the engine answers questions about itself in one
  command (what does this action do, what happens at a start), so that nobody reads its
  source. The lead's view: (a) first, then stage 2, then the large job again.
- **The large job is at 1.92 times a plain build (2026-11-23; 48.35 USD), from 5.61.** A
  second reader's review of stage 1 found faults (mended in `ff4b1298`: a settings file that
  was not read is never written over; Escape over the rules' own screen is the rules'; a
  guide that was wrong on Escape and silent on a title or menu of the game's own) and asked
  for two cheap measurements. Three cells, five cold runs each: the engine brief unchanged
  on the mended commit **1.92** (35 requests, 30.6 of 31 checks; the builders read the
  engine's source a fifth as often); with no path to the repository in the brief 1.98; told
  to check by one command 2.39 ([LEVERAGE.md](docs/design/LEVERAGE.md), the last results).
  **What moved it was what that commit put right, mostly about twenty lines of the guide**;
  the lead's reading of the day before ("the shell decides things a builder must find out",
  so the design must change) drew the wrong conclusion from a true half. The bar is 1.0,
  and 1.5 after stage 2: every engine run still costs more than every plain one. What is
  left is about 19 runs of the game a build at a context twice a plain build's. **Next:**
  the `resume` trap (below); then stage 2 as planned (a smaller project to start from,
  signatures, what changed handed over without a request); a larger job written before it
  is measured, since a plain build of this one is a four-minute sitting.
- **Two measurements, started 2026-11-23 on `3bb629b5`, and the rule written before either
  number** (the owner: "Yes. Go for it"; about 65 USD). **Night Market again**, the job
  unchanged, five engine and five fresh plain runs: a test of one mend (a word given again
  is pressed again) on the job that showed the fault, and of nothing more. **Day Market**,
  as the clean agent wrote it, five and five: a job nobody who knows the engine shaped. The
  lead has not read its text; the second reader has not yet re-assessed it (its bundle is
  with the owner), so a fault it finds in the job afterwards counts against the run, not
  for it. **The rule, for each job by itself:** engine over plain in the builders' weighted
  tokens at or under 2.2, the engine holds on that job; above 3.0, it does not; between, the
  runs are doubled before anything is said. The builders' cost and the builders' with the
  judges' are both reported, with the count of builders that opened the engine's source.
  For Night Market the figure to hold against is 7.39.
- **Day Market again, after the three mends (2026-11-24; about 160 USD, the lead had said
  85): 2.64 times a plain build (2.26 to 3.08), from 3.01.** Between the rule's bars, where
  it says to double; not doubled (twenty and twenty is the owner's to ask for). The interval
  lies above 2.2 and over the one before it: **the mends changed what is delivered, not what
  it costs** (the fall from 3.01 is noise: the middle engine run did not move, 870,002 then
  877,690). No game shows a placeholder or fails Quit; all ten builders used the `press`
  event and the `quit` key. **Judged twice:** each judge finding its own inputs, 55.9 against
  60.3 of 61; every game of both arms judged again from the shared pack, **59.0 against
  60.5** (the gap has an interval of 0.0 to 3.3; two judges of one engine game differ on 57 of
  610 items, of a plain one on 6: the gap is smaller than the first judging said, by how much
  is not measured). What the engine games still fail is mostly
  the drawn frame (no mark on the chosen row). Nine of ten builders opened the repository
  (ten of ten before; the lead first wrote seven, from a tool that missed a spelling of the
  path), for a screen with a list of rows of changing number, a text with
  numbers in two languages, a run's seed. With the judges counted: 1.75, and 2.07 with the five
  judges that ran out of time
  ([LEVERAGE.md](docs/design/LEVERAGE.md), the last results). **The two single builders**
  (read as one cold engine builder on each market, by the harness, in a root of their own):
  Night Market 304,256 weighted tokens, 18 requests, 34 of 34, about 2.3 times the plain arm
  of the day before and the second cheapest of six engine builds of it; Day Market 1,156,305, 55 of
  61. **Found on the way:** the judges' 60 minutes were never given (the limit is read from
  the data folder's settings, not from a run's file: a copy of the data folder with the
  limit raised gives them); a judge that stops process trees by id takes the harness with
  it; `examen leverage` cannot hand a judge a pack. **The lead's reading:** faults are no
  longer what the cost is; it is 39 requests against 14 at twice the context, and the next
  step that can move it is the shape of a build (stage 2) or a job a plain builder cannot do
  in a sitting. The owner chose neither: the measuring ends (the top of this page). The reminder on hooks
  that no harness owns was given on 2026-11-24, with this result.
- **The three faults mended (2026-11-24; by two subagents on Opus 5.5, reviewed in three
  rounds by a third that wrote none of it: "merge" at `b52ddcc0`)** (FIRST_HOUR.md, section
  17, the last three parts). *A long text:* a kept text of up to 4,096 bytes reaches its
  screen and a run's report whole (two more cuts stood behind the 256: a label at 512 bytes,
  a report's text at 160 characters); a value the screens are not given is said with why
  (`not_shown`), and "nothing keeps" only of a key truly not kept. *Quit:* under a script
  (`specula run`) the script's press on a Quit button is the player's, and the rules ask by
  a key (`"quit": "MODULE.KEY"` in game.json); the run ends on that tick, no later input is
  given, `run.quit` says the tick and `run.ticks` the ticks that played; an agent's quit by
  word is refused as before and the rules never close a window. *Several words at one
  tick:* a hold let go before a tick read it is still a press, and every press since the
  last tick reaches its module in order as the event `press` (no change to the SDK; the
  logic section of a save is version 2 and version 1 loads). **The guide changed by three
  statements** (words at one tick, the `quit` key, the `press` event), paid for by
  tightening; it is otherwise as frozen. **The reviews found, and the lanes mended:** a
  quit on the tick a run ends was seen late; a quit outliving a save's load in a search;
  a mend that dropped a person's presses while paused and with them the sign by which the
  window wins over an agent's hold. **Left open, not blocking:** a default report carries a
  long text three times; a rules-driven Quit chosen at tick T prints T+1 (the module reads
  a word in the next tick); a game that reads `.pressed` still counts one press for one
  action given twice at a tick; a word given in the same tick after the word by which
  the rules put an engine's screen up is not all given to that screen (Enter on a title of
  the rules' own with Down and Right at one tick: the focus moves, the Right is lost; found
  from a builder's README, tested by the lead on 2026-11-24). **A shared pack of scripts for judging Day Market**
  (`C:/lv/pack`, not tracked; 43 scenarios, validated on two plain and two engine games)
  reached every state the engine judges had called unreached, on both arms alike: those
  failures were the judging's, not the games'. **The owner (2026-11-23): "ten and ten" for
  Day Market again; standing authority to push and to judge; two blank-slate builders, one
  on each market, neither knowing of the other, the lead only watching.**
- **Both measured (2026-11-23; about 105 USD): by the rule the engine holds on neither job.**
  Night Market again: **3.60** (interval 2.74 to 4.41), from 7.39, checks level at 33.8 of
  34: the one mend halved the engine arm's cost. Day Market, doubled by the rule to ten and
  ten: **3.01** (2.49 to 3.67), 54.2 against 59.8 of 61 checks; all ten engine builders read
  the repository. With the judges counted: 2.13 and 1.84
  ([LEVERAGE.md](docs/design/LEVERAGE.md), the last results). A plain build of Day Market is
  still one sitting (11 to 17 requests), so the first bar is still untested. **Found, not
  mended, frozen until the second reader has read the runs:** a text a module keeps for a
  screen is dropped without a word past 256 characters and the warning says "nothing keeps"
  it (five of ten games failed an item so); the rules cannot end a headless run; judges
  reach fewer states in an engine game than in a plain one, so the checks understate the
  engine arm by an unknown amount; a builder stopped the harness by stopping `examen` by
  name (its run was recorded by hand from its stream). The job the guide was fitted to
  stands at 1.9; one it was not at 7.4, then 3.6 after one mend; a new one at 3.0. Both
  intervals reach into the band between 2.2 and 3.0. **The second reader confirmed the
  figures and the three faults (a long text dropped, quit, several words at one tick) and
  corrected four statements; the owner: "Fix all".** The mends are being made; then Day
  Market again, and its games judged again from one shared pack of scripts.
- **The second large job (2026-11-23; 25.83 USD): engine over plain 7.39. By the rule set
  before the number, 1.92 was fitted to one brief.** Night Market, written by the second
  reader and loaded as given; the engine and its guide frozen at `3207626c`; five engine and
  five plain runs the same afternoon. Plain: 148,378 weighted tokens, seven or eight
  requests, two minutes, 33.8 of 34 checks. Engine: 1,096,486, 61 requests, 32.2 of 34; all
  five builders in the engine's source ([LEVERAGE.md](docs/design/LEVERAGE.md), the last
  results). What they looked for was this job's own: **a word that acts once each time it is
  given** (the engine's scripts hold an action until the next input, so the same word twice
  is one press: three of five games failed the items it decides, and no line of a guide
  mends that), keys that do things with no button for them, a grid with a cursor.
  **The reading:** with a guide that answers a job's questions the engine arm costs about
  twice a plain build; with one that does not, five to seven times; a new game asks new
  questions. The first bar has not been tested at all: neither large job outgrows one
  sitting for a plain build (the second reader expected 22 requests for a plain Night
  Market; it took 7). The one job of eight where the engine is cheaper is still the 3D
  change. **The second reader's assessment corrected the lead on four statements** (the write-up's last part: the headline is 7.39 for builders and 3.64 with the judges; two builders did get a repeated press by a trick; "five to seven times" is two jobs; "stop mending 2D" went beyond one job). **Agreed with the owner next:** three faults of input mended in the engine (the same word twice is one press; a key reaches the rules only through a button; the rules cannot change a setting); Night Market again, unchanged, with a fresh plain arm, as a test of those mends only; a third job, Day Market, written for want of a third author by a clean agent (Opus 5.5) that was given the two job files as patterns and nothing of the engine or its guide, the lead only watching; **frozen before the mends are made**, sized by a pilot of its plain arm alone, re-assessed by the second reader before any engine run. 3D and several agents run beside this line. The owner: cost parity first, then savings.
- **The engine and its guide are frozen from the commit after `5207664e`** (the `resume` mend, below, and a kept value on a screen from the first frame: FIRST_HOUR.md, section 17) until a second large job is measured. Two reviews by the second reader confirmed 1.92 from the raw files (the runs do not overlap stage 1's; the builders' traces changed in kind) and asked for the one test that says whether it is the engine or a guide fitted to one brief: a different large job, written by the second reader and frozen before it is measured, five engine and five plain runs the same day. **The rule, set before the number:** at or under 2.2 the guide generalises; above 3.0 it was fitted; between, the runs are doubled. The lead does not write the job, does not see which of its requirements the guide leaves unanswered, and does not edit the guide or the engine until its runs are judged. Stage 2 is on hold: by the control's ledgers a smaller start is 6% of a build, and the batch check measured as a loss.
- **Found by those runs, mended since:** on a pause screen of the game's own (a shown screen),
  a button whose action is `resume` does nothing: it is the engine's word, and where the
  engine did not pause the game it answers nothing and the rules never hear it. Five of
  fifteen games failed the pause item so. The same holds for any engine word (`pause`,
  `title`, `start`) on a screen the rules put up.
- **The gate passed on `3bb629b5`** (2026-11-23, everything for an engine change; `search_check` and `new_project_check` passed on it).
- **The gate passed on `3207626c`** (2026-11-23, everything for an engine change), **at the second run.** The first failed on one speed budget in a crate the change does not touch (`specula-studio`, `reading_the_largest_record_is_bounded`: 565 ms against 400). Measured before running again: about 220 ms on a quiet machine, twelve times; about 750 ms with every core busy. So the machine was loaded by something outside the gate during that step; which, is not known. The budget is under twice the quiet time: thin for a laptop that had run comparisons, tests and gates since morning. If it fails again, look at the budget, not at the clock.
- **The gate passed on `ff4b1298`** (2026-11-23, everything for an engine change; the three cells ran on it).
- **The gate passed on `93c46983`** (2026-11-22, everything for an engine change; stage 1's runs were made on it).
- **The gate passed on `74007d71`** (2026-11-22, everything for an engine change; the comparison ran on it).
- **The gate passed on `c40f4732`** (2026-11-22, everything for an engine change: 3,600 tests, repeats, slow workers, speed, clippy for both targets, both builds; of the live checks, `search_check` and `new_project_check` were run and passed). Before it:
- **The gate passed on `8d172ace`** (2026-11-22, everything for an engine change: the workspace, repeats, slow workers, speed, clippy, both builds; the live checks were not run whole, `search_check` passed on the save mend). Before it:
- **The gate passed on `14c0d08c`** (2026-11-21, everything: 3,585 tests, repeats, slow workers, speed, clippy, both builds; the live checks were not run again). In it: `53985a95` (a module pushes a
  body and tells it to bounce: `Cx::push`, `Cx::place_at_rest`, `Spawn::bounce`, `friction`),
  `7f2167f8` (the 3D jobs). The mends are on the engine without the library (`C:/sf-base`,
  `4eb20e9e`), without the push words; that arm is not measured again.
- **Pushed on 2026-11-22 at the owner's word, twice: `origin/main` is `6d822aa0`** (plain fast-forwards; the cold comparison and everything before it). Anything after it is not pushed. Push only when the owner asks.
- **Part 4, the libraries and everything after them wait** behind what the owner set on
  2026-11-20, when a measured comparison showed the shape library made four props no cheaper and
  the cause turned out to be that the builders could not see what they needed ("the builders
  you've been deploying, have been doing so blind"):
  1. *The blindness mended* (done): a build says `closed` and `open_edges`; `model_schema` says a
     recipe's format, each operation and a sculpt's nodes in one answer; a new project has
     `notes/models.md` and `notes/world.md`; `model_build_all` builds every recipe with a line
     each; answers through a pipe are compact. Measured on the small job: 586,400 weighted tokens
     before, 289,637 with the brief unchanged, about 155,000 with a brief that points at the
     project's page ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md), the results of
     2026-11-20).
  2. *Soft edges on a figure with a point or a notch* (a heart, a crescent, a lune): **both
     routes, not built.** A: the library's raise past where an inset first closes an edge. B:
     rounding through the sculpt, from the plane figures' distance fields (stage 5a is merged, so
     B can be built now). The sculpted heart in `model_schema`'s example has a crease and a
     ragged seam.
  3. *What the measurement does not show* ("Worth setting up before we continue with Part 4"):
     (a) the mends told apart from the library: the mends carried onto the engine without the
     library (`C:/sf-base`, `8b67796d`) so that arm can be measured again: **not done**; (b) more
     than two runs a cell and more than one job: the dozen-props job was done by hand (twelve of
     twelve at the first try) and **not measured**; (c) a job that needs what the engine has: 3D,
     physics and sound were done by hand from a module, cold, and what was dark was mended
     (below); **not measured**.
- **Next by hand, in order** (set before the pause; the owner has not said what follows the second comparison)**:** the mends onto the engine without the library; soft edges, both
  routes; then, when the owner allows spending, the measurements of 3 (a) to (c) with a cost said
  first.

## What is built and not reviewed, and what each review said last

A model that did not write the code reviews it; with subagents off, these wait. "Merged" means in
the working branch.

| Work | State | Owed |
|---|---|---|
| By hand, 2026-11-21 (`m6-usus`): the schema's words, the two project pages, typed `Spawn` words, a run's warnings, what physics tells a module, the contact speed's mend (snapshot version 3) | merged, gated | a first review |
| By hand, 2026-11-21 and 22 (`m6-una`): the carrying slab and its mend, the corrected pages, a run that speaks a brief and is read on its way, `Cx::param`, `specula tune` and `find`, the save that keeps waiting events, `--sounds`, `search_check` | merged, gated | a first review; `search_check` shown to fail on a seeded fault (the engine before the save's mend failed it on a builder's game, which is the evidence so far) |
| Sculpt mesher: a vertex for each sheet through a cell | merged; twelve meshes changed by a few triangles | a first review; close-ups of the changed places |
| Sculpt's box (a reach passed down the tree) | merged; **review said do not merge**: the box also grows on ordinary sculpts with nothing stretched | the mend, stopped mid-work in `C:/sr-k30` (`d8b7a407` and one uncommitted file) |
| Rounded shape's field (`roundness`) | merged; tenth review: the field is sound; "the sure way cannot fail" is false at its 64-step cap, and three rules are held by no test | small mends (`.swarmwork/m6/part4/reviews/weights-review3.md`) |
| Faceting from the recipe | fifth round merged | its review |
| Shape language, the silhouette measure | seventh version merged | its seventh review; the owner: "Rounds continue" |
| Light report (`perf_light`) | fifth round merged | its review; one run that fell to 27 calls a second is unexplained |
| Shape library, stages 1a to 5a | merged; Claude reviewed each stage | 5b (the form as a sculpt node), stage 4 (more families) |
| A project's catalogue and the orientation an agent is given unasked | builder stopped: 18 uncommitted files in `C:/sf-formae` | finish or restart (brief: `.swarmwork/m6/part4/formae/brief-orient.md`) |

**Until a reviewer says merge:** give no style a `max_facet_deg`; do not give `roundness` to a
shape that is thin along one axis; no preset asks for a shape language.

Seen in pictures and not looked into: red slivers in clay under `grave_rock`, a ragged fold on
`statue_mourner`'s head, one loose piece of the fidelity skeleton
(`gallery-full/part4/mesher/NOTES.md`).

## Where M6 stands

ROADMAP M6 has the fourteen parts and their order; nothing in it may be cut and no date presses.

- **Parts 1 and 3: done** (pushed with the first five passes at the first hour). Verifying faster (the gate and the live checks' runner in
  Rust, the sizing, the pin); the engine paying from the first hour (a project gets its SDK, a
  game is a file, `specula new`, `run`, `check`, memory). Six measured passes took the cost of
  building through the engine from 6.8, 4.0 and 2.2 times a plain build (small, medium, change)
  to 1.61, 1.22 and 1.47 (LEVERAGE.md).
- **Part 2** (a script is ported to Rust before it is changed, never edited): 81 scripts are
  left in `scripts/`.
- **Part 4, form within an agent's reach: in progress, paused as above.**
  - The body as numbers (`specula-corpus`, [docs/design/CORPUS.md](docs/design/CORPUS.md)):
    built and reviewed.
  - The figure's surface ([docs/design/FIGURE.md](docs/design/FIGURE.md)): built, measured
    against its body, rigged, reviewed; **it does not look right yet** (a trunk like a column,
    tubes for legs, a seam at the neck, a walk that is a lunge). Measure before looking, and look
    before saying. The owner wants a skeleton with every figure, so that a character is a change
    and not a rebuild.
  - The form views (`clay`, `normals`, `curvature`, `stripes`) and the form checks
    ([docs/design/FORM.md](docs/design/FORM.md)): built and reviewed to "merge". Look at any form
    in clay and curvature before saying what it is like.
  - Shape language from the recipe: reviewed to "merge". The rest is in the table above.
  - The light report ([docs/design/LIGHT.md](docs/design/LIGHT.md)): the engine has no quality
    preset for a machine it has never seen; it measures, and whoever builds the game decides.
  - The engine's own proofs of the sculpt's mathematics
    ([docs/design/DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md)): found sound by a second
    reviewer.
  - The shape library (`specula-formae`, [docs/design/FORMAE.md](docs/design/FORMAE.md)): 65
    plane figures, 82 solids and 12 curves by name, in 2D, 2.5D and 3D; `formae_list` and
    `formae_get`; a recipe takes a form by name. It raises a figure only until an inset first
    closes an edge.
- **The research behind parts 4 and 5** is in
  [docs/research/library/](docs/research/library/README.md), with a second checker's report on
  each file; a number is still checked against its source as it is typed in. The reference
  pictures are in a public repository of their own,
  [specula-imagines](https://github.com/IronAdamant/specula-imagines); Specula links to it and
  never depends on it.

## The owner's standing decisions (their words are in the history file, by date)

- **Scope and time:** no deadline, nothing cut ("I need this done right, not rushed"). M6 is the
  proto-1.0, released under a 0.x number for **Windows and macOS** together; Linux follows. The
  shader language comes before macOS; the Mac is last, Apple Silicon only, and is the work of a
  separate instance on the Mac. The crates and the announcement go with the first release; an
  adversarial review comes before any marketing.
- **Rust only, zero dependencies** (AGENTS rules 1 and 16). No new Python, shell or PowerShell.
- **Who builds:** one builder; subagents only if necessary, and at present none (above).
- **A failure nobody can explain is investigated before the work goes on** (a fresh agent when
  agents are allowed; by hand now). When a number does not move after a fix, read the runs
  request by request. Verify use, not only correctness: do a job cold by hand before paying to
  measure it.
- **Permissions:** a permission refused to Claude is surfaced to the owner and never worked
  around. A subagent that was refused something and asks the lead to do it is refused. Removals
  of old data happen with the owner at the machine.
- **Recordings:** live runs worth showing are recorded, of the engine's window only, failures
  kept; nothing is published before the release discussion. Every asset's making is captured as
  it first comes out, looked at in the engine, mended, and captured again with its numbers.
- **Reference pictures:** whoever places a delivery looks at every picture first. No unclothed
  picture of anyone under 18 or who cannot be shown to be an adult; unclothed adults are kept
  apart; Muybridge's plates are held against his 1887 catalogue of models. Deleting a
  repository is the owner's to run.
- **The libraries** (part 5 and on): models, terrain, assets, water, grass, people with faces and
  hair, all by code, as base templates an agent starts from by name. The shape library must be
  found cheaply by an agent and its forms become sculpt primitives; a project's own recipes get
  a catalogue; the engine tells an agent where everything is, unasked.
- **The order a person or a creature is made in** (2026-11-28; [docs/design/FABRICA.md](docs/design/FABRICA.md)):
  numbers, then the skeleton (which is the rig), then one base surface round it, then detail sculpted on
  at named places, then one mesh; a resize is a change of numbers. The `body` stage is built with a
  person as its first test, and the figure's mends are made there. Noted and not designed: a plan as
  data ("procedurally generated generator"), drawn out of three plans written by hand first.
- **For M6 and noted, not designed:** a storyline tree, reputation, an RPG set-up, captions,
  quests, music, all optional data; speech only as the project really has it; Sepulcra ships
  with its three maps, and its balance stays risky; remote agents get no native code, window
  input or module source unless a token names them; light is vendor-neutral, never dependent on
  ray-tracing hardware.
- **Kept for the release discussion:** the raw recordings of 2026-11-12. The eval numbers are
  public as they are.

## On this machine

- `D:/Coding Projects/Specula`: the main checkout, branch `m6-first-hour`.
- `C:/sf-una`: the merged line's worktree (`m6-una`), where the gate of `2da88f08` passed.
- `C:/sf-harness`: `m6-usus` (merged); its release engine was used by the comparison's `found`
  and `guided` arms and has been rebuilt since. `C:/sf-base`: the engine without the library
  (`8b67796d`), the `none` arm.
- `C:/sf-formae` and `C:/sr-k30`: stopped work, uncommitted (above). `C:/sp-audit`: the audit
  worktree. `C:/sr-k29`: the mesher's, merged, removable when the owner is at the machine.
- `C:/lev-props*`: the comparison's runs. `C:/lv/`: scratch projects of the by-hand work.
- Working files that are not tracked: `.swarmwork/m6/part4/` (briefs, review reports,
  `blind/FINDINGS.md`, `STUMBLES.md`, `FIXES.md`). Pictures: `gallery-full/part4/`.
  Since 2026-11-27 `.swarmnotes/` holds Relatum notes only (the owner's notes tool lints every
  file in it): the lanes' rules and decisions (`m6/part4/lanes-2026-11-24/`), the token rule
  (`m6/part4/economy`) and M5's handoff notes. Everything else that used to sit there (briefs,
  review reports, the comparison runs' folders) is in `.swarmwork/`, at the same paths.
- **A build can fail here for memory, with words about something else** ("crate `specula`
  required to be available in rlib format", missing methods, internal compiler errors). The
  cause is one line: "The paging file is too small" (os error 1455; the page file is 4.7 GB).
  `CARGO_BUILD_JOBS=6`, or fewer programs open, and it builds.
- The comparison's harness takes ports 7681 to 7699 (7680 is held by a Windows service).

## Where things are

- **How work runs:** as **lanes**: one subagent per crate/area in a git worktree, each attacked by a
  `lane-reviewer` before merge (`.claude/agents/`), and visual claims checked by `sight-skeptic`. Check `git log`
  and the roadmap ticks for where things stand.
- **Lessons:** reviews keep finding real bugs (determinism leaks, unbounded work, device loss, stale caches), so
  keep the rounds; after round 3-4 the integrator verifies narrow final fixes. Measure with the game running, not
  only static worlds (the first draw cache was slower in play). Several sessions share the GPU and ports 7460-7499;
  stop engines by PID only. Usage limits interrupt lanes: resume each with SendMessage.
- **Game docs:** [DESIGN.md](games/sepulcra/DESIGN.md) (sim rules, numbers), [STYLE.md](games/sepulcra/STYLE.md)
  (Claude's style bible draft), in-game test plan [TESTPLAN.md](games/sepulcra/TESTPLAN.md). Capture:
  `docs/fidelity/sepulcra_slice_hud.png`. How the game was chosen: [docs/GAME_SELECTION.md](docs/GAME_SELECTION.md).
- **Measuring:** `python scripts/perf_baseline.py` (see [perf/README.md](perf/README.md)); the `perf_frame` tool
  in a running engine; `cargo run --release -p specula-gpu --example bench`; Sepulcra's headless sweep
  (`cargo run -p sepulcra --example headless --release -- --layout all --sweep 1000`); `scripts/swarm_drill.py`
  for agent throughput.
- **Scripts keep their hands off the machine's human** (owner, 2026-11-13: "I can see the agent moving my
  cursor around while I'm reading"). A script never moves the mouse pointer, presses keys or buttons for the
  person, or takes the keyboard from the window they are in: it posts messages to the engine's own window
  and uses the protocol; a pointer over the engine's window is handled by moving that window
  (`specula_mcp.clear_of_pointer`); script-started engines open with `--no-activate`.
  `crates/specula/tests/script_settings_guard.rs` holds it.
- **Recordings show the engine's window only.** `scripts/window_recorder.py` records one window as an
  animated PNG (it asks Windows for that window's contents, so the desktop and other programs can't be in the
  picture); `python scripts/eddraw_check.py --record` uses it. Never record the screen.
- **Visual history (owner, 2026-10-18, "for historical review"):** [docs/gallery](docs/gallery/README.md). After
  every live run (tests, playtests, assets, animation, physics, navigation), add 2-6 representative captures with
  `python scripts/gallery.py add ...` (`gallery.py subjects` lists the subjects; `dupes` and `drop` keep it lean). Thumbnails
  are tracked; full-size originals go to the main checkout's gitignored `gallery-full/`.
- **The plan with checkboxes:** [docs/ROADMAP.md](docs/ROADMAP.md).
- **Decisions and architecture:** [docs/ENGINE_PLAN.md](docs/ENGINE_PLAN.md).
- **Hard rules:** [AGENTS.md](AGENTS.md).
- **Open owner decisions:** the one list is [below](#open-owner-decisions).
- **Design research:** [docs/design/](docs/design/) (determinism, physics, animation, procedural modelling, UI).
- **Engine survey:** [docs/research/ENGINE_SURVEY.md](docs/research/ENGINE_SURVEY.md) compares Unreal, Unity and
  Godot with Specula, lists the gaps (now in the roadmap, marked ➕), covers Unreal's stutter problems, and explains
  where Specula can actually win.
- **Rust at scale:** [docs/research/RUST_AT_SCALE.md](docs/research/RUST_AT_SCALE.md) covers how compile times,
  unsafe code and the language's strictness become strengths (Rust track in the roadmap). Measured on 2026-10-13:
  clean build 8.2 s, incremental 1.2–2 s.

## The vision, in the owner's words

> "AI agents are meant to work through this engine, building multiple parts of a world/game in the real time."
>
> "I'd like to enable myself, as well as smaller studios to compete with entire larger companies via AI agent swarms."
>
> "The swarm track is the primary. This is meant to allow games to be iterated rapidly via AI agent swarms."
>
> "For devs that just want AI agents such as yourself and your swarm to complete entire game... This is it."
>
> "I'd like it to make it easier to make games that are actually optimised to run on lower platforms, as too many games
> are made through Unreal Engine and it's caused a lot of efficiency issues."
>
> "The reason you're working on this project is because unlike earlier generations, you have taste baked in and that's
> valuable to this project."
>
> "Figure out how we can bring this engine to full production stage as soon as possible."
>
> "What they got were tacked on, and I think this will be difficult, even with AI agents to convert it from original
> human tools that have a lot of issues in them, so getting there a-fresh from the slate is the key here. And Rust is
> fundamentally as efficient as C++ and safer even for games to be made that way."
>
> "Nothing is left out. I accept how long it will take it to push to live production."

Specula is a **zero-dependency, agent-native game engine and editor in Rust**. Agents are the primary users, and the
human editor is built on the same protocol they use. The owner (GitHub **IronAdamant**) is building an original game on
it with Claude, starting now.

In practice that means six **foundations** that apply to every change from M1 onwards (details in ROADMAP.md):
- **F1 Swarm-first.** The swarm track is the primary track.
- **F2 Determinism.**
- **F3 Low-end performance.** The Intel iGPU is the reference device.
- **F4 Physics and animation designed in** from the start.
- **F5 Humans optional, never locked out.** Devs can click, point, draw and drag in a Rust editor UI if they want to,
  but agents must be able to build the whole game without it.
- **F6 Portable by design.** Mobile comes after v1.0 (the owner isn't familiar with it yet), but nothing may assume a
  desktop, x86 or a keyboard, so the port stays cheap.

## What works today

- **Run it:** `cargo run -p specula` opens a window and serves MCP at `http://127.0.0.1:7471/mcp`; Claude Code opened
  in this folder connects through `.mcp.json`. With no argument the window shows the **start screen** (the
  projects worked on, the last one first); from a shell, `specula projects`, `open --last`, `new NAME`, `list`,
  `tools`, `call TOOL '{json}'` and `stop` do the same and find a running engine
  ([docs/design/LAUNCH.md](docs/design/LAUNCH.md)). Sepulcra: `cargo run -p sepulcra-app --release -- --port 7486 --
  --seed 7` (see its TESTPLAN.md).
- **Flags:** `--port N`, `--headless`, `--adapter discrete|integrated|<index>`, `--size WxH`, `--captures DIR`,
  `--worlds DIR`, `--world NAME` (autosaves to `worlds/NAME/`), `--cache DIR`, `--assets DIR`, `--style FILE`,
  `--perf FILE`, `--settings DIR|off` (a hosted game's player settings: per user with a window, none headless;
  scripts pass `off`), `--paused` (start with the clock stopped, for replays), `--response-format concise|detailed`,
  `--tools-default core|all` (agents list 6 core tools unless they ask; `.mcp.json` and the scripts ask for all),
  `--owner NAME` / `--lead NAME` / `--reviewer NAME` (operator grants: roles are never self-declared),
  `--trace DIR`, `--trace-file on|off`, `--strict-budget` (an engine-thread stall fails the run), `--terrain on|off`,
  `--no-activate` (the window opens behind the others without taking the keyboard from the window you are in:
  the scripts pass it), `--project DIR` (the engine starts in that folder, as a project), `--run` (a project's
  modules are loaded at start, as an owner or a granted lead last built them; `--run-as-is`: whatever is on
  disk now), `--script FILE` (a headless run by a script, then the engine ends: `specula run` writes the file
  and reads the answer), `--launcher` (the start screen, as with no argument), and `-- GAME ARGS` for a hosted game. Agent
  names are plain ASCII.
- **Answers are concise by default** on the heavy tools; pass `response_format: "detailed"` (per call, or once in
  `agent_hello`) for everything. Repo scripts use `scripts/specula_mcp.py` or `specula_mcp.detailed()`.
- **Tools:** `specula tools` from a shell, or `tools_catalog` in a running engine, lists them by family with
  a line each; every tool's schema is in `tools/list`. (The list by family that stood here is in the
  history file.)
- **Rendering:** Vulkan render graph, PBR-lite and stylised materials, directional and point lights, shadow maps,
  post (tone mapping, FXAA, LUTs), sky, glass, instancing, culling, LODs, GPU skinning, 2D sprites, tilemaps and
  vector shapes, a UI overlay. Reversed Z.
- **Simulation:** fixed-tick clock, seeded RNG streams, deterministic maths (`dmath`), ordered containers, a
  journal-replay test that reproduces `world_hash` in CI.
- **Game-side crates:** `specula-anim` (A1-A3: clips, graphs, IK, motion generators and checks), `specula-audio`
  (WASAPI, procedural 3D audio, Ogg/Vorbis, streamed music), `specula-input` (keyboard, mouse, XInput gamepads),
  `specula-text` (fonts, GPU text, editing), `specula-ui`, `specula-lingua` (string tables, plural rules),
  `specula-tempus` (timelines and camera rails), `specula-model` (procedural modelling), `specula-gltf` (import
  and export).
- **Size:** about 396k lines of Rust (2026-11-14): 370k in 27 engine crates and 26k in 8 game crates (Sepulcra's
  rules and app, the Ambulo example module and five gameplay modules); 3,049 tests in the gate (2026-11-16). **Zero
  third-party crates.** The Rust toolchain's own linker; Vulkan, XInput and AVRT are loaded at runtime.

**What it can't do yet:**
- **Pay for itself at small sizes.** A medium game (menus, settings, two languages, waves) built through the
  engine costs about a quarter more tokens than the same game built without it by the same model, with the
  same checks passed; a change to an existing game about a half more; a one-screen game about three fifths
  more (1.22, 1.47 and 1.61 times, measured 2026-11-17 after six passes at the first hour; the measurement
  before, the first without a fault of the builders' shell that had flattered the engine, was 1.28, 1.25
  and 1.85, and the plain builds alone move by a sixth between two measurements; it was 4.0, 2.2 and 6.8
  the day before). What is left is the first meeting: the guide and the sample read before a line is written, which
  these sizes do not pay back ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md)). M6's work, still.
- **Tell a story for a game.** A storyline tree, reputation, an RPG set-up, captions with voices and music
  packs are M6's, noted on 2026-11-16 and not designed. (Win and loss conditions, a score, and notes kept with a
  project were built in M6 part 3.) Round and human form still costs an agent far more than boxes do (the five
  form items, also M6's).
- **Give a module-built game more than the basics of an interface.** A project with a game file has screens,
  strings by language, saved settings, a title, pause, an outcome and a score without an executable of its own
  (the project shell). Not yet: key rebinding screens, colour-vision themes, captions, and conditions that read
  the world (a condition reads what the modules keep, the settings and the run).
- Sepulcra uses physics only for its shamblers' ragdoll deaths (gameplay is still rules, not physics). It runs on its
  Rust rules by default (`--rules lex` plays it from Lex). Modules can't load off Windows yet (no `dlopen`), and a
  module stuck in a loop that makes no requests can't be preempted.
- **Windows only** at runtime: other platforms compile but report "unsupported" (Vulkan loading isn't implemented
  off Windows yet). CI has no GPU, so rendering is checked by hand with `scripts/window_check.py`.
- **Localhost only:** no per-agent auth tokens yet, so the server must never bind beyond loopback.
- **The window's own auto camera** (no camera set) still fits every object, so one far-away object shrinks it; `sight_frame` leaves outliers out and names them.

## How the owner likes to work

- **Subagents:** they asked for subagents on milestone builds, with **adversarial review before advancing** a
  milestone. They want nothing left open.
- **Pushing:** push only when asked. They usually say "push please".
- **Honesty:** they value directness and corrections. When they believed Bevy was "the first editor that works with
  Rust", a gentle correction was welcome: Bevy is code-first, and Fyrox and Godot-rs exist.
- **Their own builds:** they asked for things built by us rather than borrowed ("full control"), for example their own
  linker. The agreed compromise: the toolchain linker plus raw-dylib already removes third parties, so the custom
  linker is parked as a long-term option.
- **Naming:** Latin-style names.
- **Test steps:** in-game test plans as `- [ ]` checklists (they use Obsidian).
- **Other work:** Fallout 4 mods in `D:\Coding Projects\AgentCreationKit`. A peer Claude session there once committed
  work by mistake, so check `git log` before committing.

## On the development laptop: what never to do

These held all through M5 and were written down nowhere in the repository until 2026-11-16.

- **Push only when the owner asks**, and only what that go-ahead named. A plain push of `main`; never a
  forced one.
- **Never run `rustup update` or change the default toolchain.** It is the owner's (1.99.1 when this was
  written). The repository's `rust-toolchain.toml` pins its own version (1.100.0), which rustup installs
  beside the default and uses in this checkout only.
- **Never delete** `target/m4-exit-approved/` and `target/m3-exit/` (the exit evidence the owner
  approved), `gallery-full/` (the gallery's full-size originals, and the raw recordings of 2026-11-12
  the owner has yet to decide on), or `.specula-cache/`. A `cargo clean` in the main checkout takes the
  first two with it: build into another folder with `CARGO_TARGET_DIR` instead of cleaning.
- **Nothing private in a tracked file or a commit message:** the owner's Windows user name, e-mail
  address, home folder paths and where their diary is kept. The repository is public.
  `tools/examen/tests/private_paths.rs` holds part of this; read a commit before it is pushed. No
  session or share links (AGENTS rule 11).
- **Hands off the person at the machine:** never move their pointer, press keys for them, take the
  keyboard's focus, raise a window over theirs or touch their clipboard. Never record or capture the
  screen: the engine's own window only.
- **An engine you start for a probe** gets `--settings DIR` or `--settings off`, and with a window
  `--no-activate`. Never start the executable with no arguments in a probe: that is the start screen,
  with the person's own list of projects, and that list never goes into a tool's answer, a capture or a
  trace.
- **Loopback only.** Never bind `0.0.0.0`, even to try a port.
- **Stop engines by their process id** (or `specula stop --settings DIR`), never by name: other sessions
  run engines too, on ports 7460 to 7499 and 7471. Take a range of your own (the live checks start at
  7720).
- **A probe that writes into assets works on a copy** of them in a scratch folder.
- **Leave the owner's other repositories alone** (their seven agent tools and the rest beside this
  folder): read them, never change them.
- **Never a bare `git stash`:** the stash is shared by every worktree and session. Set work aside with a
  commit on a branch.

## Gotchas that cost time

- **The gate's speed step failed for the machine's load** (four gates, 2026-11-23 to 28, none for the code:
  one test read 220 ms quiet and 1,254 ms beside ten builds). It now scales the budgets by a reference
  workload's time against this checkout's best (`<target>/gate/speed-reference.txt`). Its line says the
  factor. Past 8 it fails as too loaded. Deleting that file makes the next run the new best.
- **`RUSTFLAGS`:** an environment `RUSTFLAGS` *replaces* the config's flags. Use
  `RUSTFLAGS="-Dwarnings -C link-self-contained=yes"`.
- **One crate per DLL:** on windows-gnu, two crates importing the same DLL via raw-dylib → the second one's imports
  silently vanish.
- **Linker on PATH:** the LLVM-MinGW gcc first on PATH lacks libgcc (the bundled linker avoids it). In Git Bash, `link`
  is coreutils, not MSVC.
- **Shaders:** compile with `--target-env=vulkan1.3`, or you'll chase phantom shader mismatches. The SDK is at
  `C:\VulkanSDK\1.4.363.0`, and `VULKAN_SDK` isn't in the shell environment.
- **Python:** `-I` ignores `PYTHONIOENCODING`, so keep script output ASCII. Scripts that launch the engine must set its
  working directory or pass `--captures`.
- **Live check:** CI has no GPU. After GPU or window changes, run `python scripts/window_check.py` and **open the PNGs**.
- **MCP tool names:** no dots, because Claude Code rejects them.
- **Disk:** drive D: is nearly full; lane worktrees each grew 8-15 GB of `target/`. Build into C: with
  `CARGO_TARGET_DIR` (lanes use one folder each), and delete a merged worktree's `target/`.
- **An executable keeps the folder it was built from.** A game finds its assets there. A target folder moved
  to another worktree still holds the old worktree's executables until they are built again: M5's final audit
  ran 17 checks into failures on such a build (no recipes, no timelines, no grass) before it built its own.
  The live checks' runner (`examen live`) builds first; do the same before any live check in a new worktree.
- **Two style files, two jobs.** `style.json` is what models are built under (materials and palette for
  recipes): the nearest one from a recipe's folder up to the assets root, or the file `--style` names. A
  recipe's `model_build` is refused until there is one, and a new project has none yet (ROADMAP M6).
  `style.toml` is the studio's measurable rules (budgets, scale, palette distance, naming, motion
  thresholds) that `style_check`, `studio_check` and the galleries read. Sepulcra has both in
  `games/sepulcra/assets/`. Writing one where the other is wanted gives an error about a file that
  looks present.
- **A file's time says less than it seems.** It moves in steps of the clock (1 to 16 ms on Linux and
  Windows, a second on some file systems), and a copy carries the copying's time on Linux and its
  source's on Windows. A cache or a test that tells two writes apart by time alone works on one system
  and fails now and then on the other. The model library waits until a time is two seconds old before it
  compares with it; tests give files their times (`models::tests::set_time`) and hold the clock still
  (`NOW`) where "fresh" and "old" matter.
- **On Windows a module's build folder can be too deep to link.** rustc hands the linker a long list of
  arguments in a file inside the build (`<cache>/modules/<name>-<hash>/debug/build/<package>/<hash>/out/
  rustcXXXXXX/linker-arguments`), and the Rust toolchain's linker opens a path of at most 259 characters. One
  past that it reads none of its arguments and fails with words about something else (`liblto_plugin.dll not
  found`). For a module named `ambulo` that is a project folder deeper than about 150 characters: rare for a
  person's project, common for an agent's scratch folder. The engine names it (`logic_build` answers
  `build_path_too_long` with the file, its length and the limit); `--cache DIR` in a shorter folder, or a
  shallower project, builds. M5's last audit met it as one failed check out of 70, in an output folder
  one character deeper than the audit before it; the runner (`examen live`) refuses an `--out` that deep
  before it starts. Give an audit a short folder.
- **A newer Rust is a change, so the version is pinned** (`rust-toolchain.toml`, 1.100.0 since 2026-11-16;
  AGENTS rule 16). Why: the push that ended M5 passed the gate here on 1.99.1 and failed CI on 1.100.0,
  released six days before: its Cargo lays the target folder out differently (`build/<package>/<hash>/out/`
  where `deps/` was), the module build service looked for a module's dep-info in the old place, and every
  module build was refused. The engine reads both layouts now. CI used to install whatever stable was
  newest; it now installs the pinned version, and a weekly job tries the newest and blocks nothing.
- **The declared minimum Rust changes what clippy asks for.** Clippy leaves out a suggestion that needs a
  newer Rust than `rust-version` declares. Moving that from 1.85 to the pinned 1.100.0 switched two lints
  on at 153 places (`is_multiple_of`; `as_chunks` for `chunks_exact` with a constant size), in code nobody
  had touched: 134 fixed by `cargo clippy --fix`, 21 by hand. Expect the same at every move of the pin.
- **Clippy 1.99 flags thread-locals that are already `const` when the standard library's sources are
  installed.** On windows-gnu, with the `rust-src` component in the toolchain (an editor's rust-analyzer
  brings it), `cargo clippy` on 1.99.1 fails `specula-core` with "initializer for `thread_local` value can
  be made `const`" on initialisers written `const { .. }`. For the Linux target, and without `rust-src`, the
  same clippy passes. The last 1.99.1 gate after M5 met it on files nobody had changed: the component had
  been added to this machine's default toolchain that evening, by something other than the gate. One
  variable shows it: with a copy of the toolchain's `lib/rustlib/x86_64-pc-windows-gnu` as the sysroot
  (`SYSROOT=<copy>`) clippy passes, and with `lib/rustlib/src` copied beside it clippy fails. Not tried:
  1.100's clippy with `rust-src` (that toolchain has none here, and CI installs none). When clippy fails on
  code that did not change, read `<toolchain>/lib/rustlib/components` before the code.
- **Text files are LF in every checkout** (`.gitattributes`, held by `crates/specula/tests/line_endings.rs`).
  Before it, a file written on this machine kept its LF until git next touched it and was CRLF in every fresh
  checkout: a guard that matched a line with its `\n` passed the gate in the lane's tree and failed in a
  fresh one. A checkout made before 2026-11-15 keeps its CRLF files until git rewrites them; tests must pass
  with either. A script that edits a tracked source and puts it back handles bytes: Python writes text as
  CRLF here, and `trace_check.py` handed `games/ambulo/src/lib.rs` back changed while its own comparison,
  made as text, passed. The runner now fails a check that leaves the checkout changed (git's status
  after each one).
- **Python on Windows reads text in the system's code page.** Every script names `encoding="utf-8"`, for
  files and for processes read as text (`script_settings_guard.rs` holds it).
- **Python's connect with a timeout, on Windows, often takes 10 to 26 ms** (a connect takes 0.1 ms). Through
  `urllib.request.urlopen(req, timeout=...)`, a connection a call, about one call in seven waited, and a
  check that timed a call read it as the engine's. Scripts reach an engine through `specula_mcp`'s `urlopen`,
  `connect` and `Connection`, which set the timeout after the connect (the same guard). When a call looks
  slow from a script, read the engine's own record of it first (`trace_call`): it said 0.1 ms.
- **Firewall:** never bind `0.0.0.0`, even to test a port: Windows asks about every new binary that listens beyond
  loopback (leases read the OS listener table instead).

## Open owner decisions

This is the **one list** of decisions waiting for the owner (other docs link here instead of keeping their own;
`tools/examen/tests/docs_links.rs` checks it isn't duplicated). Remove an item once it's decided and record the
answer where it applies. What was decided is recorded by date in [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md).
Not decisions of this kind, and also with the owner: the seven items of
[docs/M5_CHECKLIST.md](docs/M5_CHECKLIST.md) that keep a part for them (none has failed), the raw
recordings of 2026-11-12 (kept, for the release discussion), an Apple Developer account (theirs to talk
through with the instance on the Mac), and a Steamworks app ID (later).

Open (2026-11-24), from the elemental stones of Sepulcra (lane `m6-turres`;
[games/sepulcra/DESIGN.md](games/sepulcra/DESIGN.md), "Elemental stones"):

- **The exploding dead's blast: how far?** 3 m as built (the wall it hits and any other within
  3 m: in a lane two walls thick both go; a wall across the neighbouring lane does not), or wide
  enough to reach the next lane's walls (about 4 to 5 m on map 1: the owner's first words were
  "destroys the walls that's placed other lane"). One number in `enemies.json`; it stays 3 m
  until answered.
- **Fire on the roots of nature** (the player's own slow, from wave 5): do the dead catch fire from
  rooted cells, and do the roots burn? As built: no (a fire there would burn the player's own
  stone's work).

Both decide numbers for the elemental stones' stage 2 (the stones on the shipped map), whose list
of work is in DESIGN.md, "Elemental stones": the data and the economy; the balance swept before and
after with `tests/balance.rs`, `tests/replay.rs` and "Balance so far" moved on purpose; players'
old saves, recordings and pinned replays refused by content hash (planned: an old save refused by
name, with a new run offered); `--rules lex` refused for elemental content until the elements are
ported to Lex; the HUD's placeholder strings, charge meter and gamepad picks for nine stones; the
flash governor before lightning is shown to a person; the engine's tests that read Sepulcra's
assets; the grass budget.

(Whether the sculpt mesher may be mended where a sheet is thinner than a cell, though it
moves the meshes of three approved props (`grave_rock`, `statue_angel`, `statue_mourner`)
and three of the fidelity set by a few triangles each, was decided on 2026-11-20: "You can
mend the mesher. Yes it'll take long but the fix needs to be now." A fresh agent is making
the mend (`.swarmwork/m6/part4/mesher/brief.md`), with the six shown before and after in
the engine and checked by a model that did not take the pictures.)

(An empty folder a reviewer made by mistake, `C:\sr-k2t`, was removed on 2026-11-20 at the
owner's word. The reviewer had been refused the permission and asked the lead to do it; the
lead does not do for an agent what the agent was refused, so it waited for the owner.)

(How long the silhouette measure of shape language is chased was decided on 2026-11-20: the
rounds go on, recorded at the top of this page.)
(Whether the two reviews an interrupt stopped are run again was decided on 2026-11-20: they
are, recorded at the top of this page with the owner's word on removals.)
(What shape language should become was decided on 2026-11-19: both a fourth silhouette
measure and the measure from the recipe, recorded at the top of this page.)
(The reference pictures' place was decided on 2026-11-17: a public repository of
their own, [specula-imagines](https://github.com/IronAdamant/specula-imagines); the three before it were answered on 2026-11-16. Both are
recorded at the top of this page.)

## Claude's opinions and thoughts

**What's strong:**
- **Zero-dep suits agents.** Every line is in this repo, so an agent can read and fix anything, with no version churn
  and no hidden behaviour in dependencies.
- **Sight from the engine's own data.** Agents check images against the engine's packets instead of trusting their
  own perception. That carried over from the Grok-Bevy research and is the project's most distinctive idea.
- **The base is solid.** Validation-clean on two GPU vendors, structured errors throughout, and three milestones
  that each survived several adversarial review rounds.

**What worries me (honestly):**
- **Scope.** Zero-dep means writing a TrueType rasteriser, a Vorbis decoder, physics, skeletal animation, a UI toolkit
  and three platform backends. Agents make that feasible, but it's still years of work. The owner knows and accepts
  this. Keep every feature in the plan, but **let the game decide the order within each milestone**, and never break
  a foundation (F1–F6) to go faster.
- **Coordination is the real bottleneck for swarms, not rendering.** That's why M1 (claims, versions, journal) matters
  more than pretty pixels, and why I added a swarm track to the roadmap.
- **Content is where small studios lose.** The biggest leverage is M4: procedural modelling tools, `style.toml` hard
  checks and contact sheets. These let agents produce on-style assets while the owner approves in batches.
- **The human stays the director.** Swarms multiply output, not taste. The engine should make the owner's judgement
  cheap to apply: style rules, review queues, and a journal showing which agent built what.
- **Competition is real.** Unity and Unreal shipped MCP servers in 2026, so "agents can drive the engine" is no
  longer unique. Specula wins only on what bolt-ons can't retrofit: swarm concurrency, verification as data,
  deterministic headless playtests, an engine small enough for agents to read, and efficiency by default. Guard
  those six advantages (engine survey §1).
- **Tokens are a cost.** Every tool response should stay bounded. `max_subjects` was the first example of this rule.

**How M4 ran (2026-10-28 to 2026-10-30), and what to keep for M5:**
- **The process changes held:** the one write policy, an integration check after every 3-4 merges, every reviewer
  probe becoming a permanent test, at least one independent review per lane, and dogfooding in the real game.
- **Recurring bug classes were fixed structurally,** not one at a time. Investigators reproduced each class, then a
  structural lane removed it: authority and jobs (AGENTS rule 14), bounds, workers and traces (rule 15). The
  checklists in the lane brief come from them.
- **The lead picks each agent's tools** (`tools_scope`). Agents start with the 6 core tools.
- **Traces and incidents first:** a debugger agent watches `trace_incidents` beside builders, and files critiques.
- **The final audit still found bugs between lanes** (a reply read without waiting, a call that made two commits, a
  field read after it moved). Keep the final audit.
- **Disk:** delete a lane's target folder when it merges, and build with `CARGO_INCREMENTAL=0` when space is short.

**How M5 ran (2026-11-06 to 2026-11-15), and what to keep for M6:**
- **One builder, reviewed by models that did not write the code,** held up: no lane merged on its first
  review, and the last three reviews each found something a test suite of 3,000 could not (a lockout the
  builder's own new error message led into, judges that disagreed, a write-up that said more than its data).
- **Let an agent that has never seen the engine use it, early.** A pilot and fourteen runs by cold builders
  found in a day what months of use by an agent that knew the engine had not: a tool's arguments could not
  be read from a shell, a granted lead could not lead from a terminal, a project could not get its SDK.
- **Measure before tuning, and keep the measurement.** `examen leverage where` says where a builder's tokens
  went; run it again after every change meant to make the engine cheaper to use.
- **Read exit codes, not the end of a log.** Twice a commit went in over a failing guard because the last
  lines looked fine; commits are chained on the exit codes of the suite, the guards and clippy.
- **A check's own figure may not mean what its name says.** The harness's token count for a subagent was its
  context's size; a subagent's "no other context" was untrue. Look at the record.
- **What only CI runs is found by CI, one push at a time, unless it shows everything at once.** M5 was
  pushed green on this machine and was red three times on CI: first a newer Rust; then what that failure
  had kept from running (three text tests that had never run on Linux, behind a package that failed first)
  and a test that fails once in three runs on a busy machine, named without its message; then, in the
  first run that showed the whole workspace on Linux, one test that took two events' times to differ
  (they were one microsecond there, in one run of three). CI now runs every test binary (`--no-fail-fast`)
  and the gate ends with what each failed test said. No machine here runs Linux: until one does, CI's
  Ubuntu job is the only run of the `cfg(not(windows))` side, and it has no CJK font and no GPU. **A test
  that passes here can still depend on this machine's clock or speed:** read two times as possibly equal,
  and a file another thread makes as possibly not yet written.

**Recommendations for the next session:**
1. **M6 is under way** (the scope talk of 2026-11-16 is at the top of this page). Work in ROADMAP M6's
   order; nothing in it may be cut, and no date presses. The owner described M6 (2026-11-14) as
   finalising and tuning for the first release, with testing and adversarial checks, the experience
   judged for agents as well as people, on Windows and macOS.
2. **Still owed before the release:** the adversarial review before any marketing, and the release
   discussion, where the raw recordings of 2026-11-12 are decided. The list of open decisions below was
   emptied on 2026-11-16.
3. **Keep Sepulcra the dogfood, and add a second game built by a cold agent** as the measure: Sepulcra shows
   what the engine can hold, the comparison shows what it costs to start.
4. **Before any non-localhost bind**, build per-agent auth tokens (ROADMAP swarm track). Before CI can check
   rendering, Vulkan loading must work on Linux (Platform track).
5. **Walk the owner through the research that is still unreviewed** when there's a natural pause: the engine
   survey, Rust at scale, and the note on form and light (ROADMAP, "Design research"; the five design docs
   were reviewed by delegation on 2026-10-22).
