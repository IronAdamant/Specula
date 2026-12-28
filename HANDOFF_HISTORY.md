# Handoff history: the page as it stood on 2026-11-21

**This file has two parts.** The first, below, is the whole page of 2026-11-21. The second, at the end
("The current-state sections as they stood on 2026-12-09"), is what the page gathered from 2026-11-21
to 2026-12-09, moved here when the page was cut a second time.

This is [HANDOFF.md](HANDOFF.md) word for word as it was before it was cut down to current state on
2026-11-21 (at the owner's word: it is read in full at the start of every session). It is kept for the
owner's words by date, every review round of M6 part 4, how M3 to M5 ran and the measured baselines.
**It is not kept current**: where it and HANDOFF.md differ, HANDOFF.md is right. Its last section but one
was the list of what waited for the owner; the one such list is in HANDOFF.md.

---


These are notes from Claude (Opus 5.5 through M5's first wave; Fable 5.2 from 2026-11-12) to whoever picks up Specula
next, most likely a new Claude conversation with no memory of the earlier ones. This page is **current state and
what's next** only; history is in [CHANGELOG.md](CHANGELOG.md). Last updated **2026-11-21**.

- **Owner, 2026-11-16: the scope talk. M6 has started.** A fresh instance reviewed these documents and
  put nine questions; the answers are below in the owner's words, with Claude's reading marked where
  one was needed. The sizes and the order that follow from them are in ROADMAP M6.
  - **No deadline, and nothing cut.** "Scope and date doesn't matter. Christmas IS hope but I'm not
    gonna worry about strict deadline." The sizes set the date.
  - **The shader language comes before macOS.** "Shader first. MacOS can be waited on." The rule of
    2026-10-18 holds: no Metal shaders written by hand. *Claude's reading:* the first release is still
    Windows and macOS together (2026-11-14) and waits for macOS; that was not asked again in so many
    words.
  - **The Mac.** Apple Silicon only ("M2 Mac. Intel based macs will not be sufficient"). A Claude
    instance builds there from a clone of its own, as an outside user would ("I expect people
    externally when they use it to pull anyway. So we'll mimic that"), and its work is the native port
    ("Mac is just native"). Apple's linker from the Xcode tools is accepted there ("Zero dependency.
    But on MacOS, I expect it will be fine"). An Apple Developer account: "Not yet but that's for me
    to discuss with your local instance" (the one on the Mac). Without one the app is unsigned and
    macOS warns when it is opened.
  - **The Steam Deck pass is native** ("Native on it"), so it goes with the Linux work, after the
    first release. M6 keeps the parts that need no Deck: a controller-only playthrough, legibility at
    800p and 30 fps on the iGPU. There is no Steamworks app ID yet ("that's for later. We need to
    finish this"): Steam integration can be built, and cannot be tried against Steam until there is
    one.
  - **Usage is not the limit.** "I'm not gonna fuss over the weekly usage for M6. I want it done and I
    will be using my resets to get it done ASAP."
  - **Who builds.** "You may deploy sub agents only if necessary, and you decide WHICH models to use
    for the tasks themselves. Either Opus or Sonnet. At your discretion. You act as a main agent, and
    a monitor." *Claude's reading:* one builder on this laptop, as in M5; a review by a model that did
    not write the code is one of the necessary uses.
  - **The Rust version is pinned** (yes to: one version named in the repository and in CI, moved on
    purpose through the gate, and declared as the minimum in place of 1.85, which nothing tested; the
    owner's default toolchain on this laptop stays untouched).
  - **Verifying faster is M6's first work** (yes to: CI keeps its build between runs, a documents-only
    commit skips the full run, the gate is sized to what changed).
  - **Other vendors' swarms are not ours to test.** "That's for the people outside of it to worry
    about. I can only provide what's present here. Grok and OpenAI swarms are for someone else to
    worry about. Right now, I'm focused on Claude Swar[m]." *Claude's reading:* per-agent tokens stay
    an M6 item and are tested with Claude swarms; whether they are in the first release or follow it
    was not said, and until they exist the engine stays on loopback (rule 12).
  - **The eval set:** "Make M5 base numbers public." They are public already (README,
    [docs/design/LEVERAGE.md](docs/design/LEVERAGE.md), `perf/leverage/2026-11-14`), and the release
    says them as they are. *Claude's reading:* no private held-out set is asked for now; a benchmark
    claim beyond the published numbers would still need one.
  - **The raw recordings of 2026-11-12:** "Keep. This will be for release discussion."
  - **The seven checklist items left for the owner:** none has failed ("No, but I'm not gonna worry
    about it. I'm focused on completing everything").
  - **The Mac is last, and the laptop's parts go together** (later the same day): "Put Mac to last. This
    is a separate problem and seperate development and will need to be handled by a separate instance
    based in Mac system. Everything else to be done together." ROADMAP M6's order is renumbered for it:
    twelve parts on the laptop, then macOS as part 13, then the release. The shader language and the
    renderer's inner interface, which only the Mac and the end of GLSL wait for, moved to the end of the
    laptop's list (Claude's order). *Claude's reading:* the release is still Windows and macOS together.
  - **One more part: a library of sample assets, for any game** (the same message; "I'm actually
    thinking on this. But add 1 more part here"): animals, fantasy creatures such as dragons, the
    undead, robots and machines, and realistic people, each animated, all by code, shown in 2D and 3D,
    "separate from [Sepulcra] but ... it's own thing". "The primary reason is to help you and other AI
    agents build stuff and reuse, not just completely re-create. Think of it like a base template as
    I'm widening the path of resistance for you and other AI agents." It is ROADMAP M6's part 5, after
    the form tools it is built with; the item there has Claude's thoughts (body plans and not single
    models; the look comes from the project's style; motion by plan; 2D from the same source; said
    plainly, no fur or feathers until the renderer has them). Not designed.
  - **Widened into the libraries, done right and not rushed** (later again): "Do your best as you can
    in realistic. I'm very much willing to allow M6 to take a long time. But I need this done right,
    not rushed." "The main point is, we get model library, terrain library, assets library, water
    library, grass blades. etc. ALL written in Rust ... Like having unique trees, not copy-pasted
    characters as humans have done. We're in agentic era." People get faces with expressions and hair
    ("Something like Skyrim-like"), with humanoid aliens derived from them; faces are a lane for a
    separate instance (a base male and a base female face, and hairstyles). "Renderer can come later,
    ONCE you have data for this." The owner offered Grok for the research; the list of what to bring
    back, and how, is [docs/research/LIBRARY_RESEARCH_BRIEF.md](docs/research/LIBRARY_RESEARCH_BRIEF.md).
    What comes back is checked against its sources before it is used. Part 5 grows to about 40,000 to
    60,000 lines and the laptop's list runs to February at the earliest; the owner accepts the time.
  - **Recordings of M6's work, failures included** (the owner, the same day, before going away with
    the 49" monitor off): "Feel free to record success and failures in videos. May publish them for X
    and LinkedIn (At release stage. Don't hide failures). We'll be editing this video for the release
    stage." So live runs worth showing are recorded, of the engine's window only
    (`scripts/window_recorder.py`, never the screen), kept in the gitignored `gallery-full/` with what
    each shows, and a run that failed is kept like one that passed. Nothing is published before the
    release discussion.
  - **Every asset's making is recorded, looked at in the engine, and mended** (the owner,
    2026-11-17, as part 4 reached what can be seen): "Record the creation of bodies, hands, faces.
    SAme with animals, same with anything please. Review through Specula engine, if they look bad,
    then try to fix it please. I'm going to turn off my 49" monitor for consistency so you can get
    expected data running. Record their improved looks and also the eval/performance." *Claude's
    reading:* for every asset of parts 4 and 5, it is built through the engine and captured as it
    first comes out, kept even when it is bad; looked at in the engine's own pictures (and checked
    by a model that did not take them) before anyone says it looks right; mended; captured again.
    With each go its numbers (triangles, build time, frame time on both adapters, what the form
    checks say), so that "improved" is a before and an after and not a claim.
  - **Reference pictures are coming** (the owner, the same day, asked whether the figures are
    made from the research and from what a model learned in training: "Do you want me to send you
    the images to compare? I can get Grok to build up a list of those alongside the creatures",
    then "Reference images.. sure. I'll get you those. Please get me a list of what you need").
    The list is [docs/research/REFERENCE_IMAGES_BRIEF.md](docs/research/REFERENCE_IMAGES_BRIEF.md):
    people, hands, feet, heads, motion and creatures by body plan, each with its source and
    licence. They are looked at and compared with captures, never traced.
  - **They came the same evening** ("Reference images supplied. Add them to the library"): 110
    pictures with an index, all with licences that allow keeping them. The index is in the
    library ([docs/research/library/reference-images/](docs/research/library/reference-images/README.md));
    the files are on this machine in `gallery-full/reference-images/`. The owner on why: "it's how human
    artists, in any profession, work. They refer to skeleton images before putting in their
    touches... Even though they know what humans look like, they still use reference and
    measurements, so I'm getting you digital equivalent of those".
  - **The pictures have a public repository of their own** (the owner, the same evening, asked
    whether the files go into this repository or stay beside it: "Could I not have it be a
    separate public repository linked to Specula for future references?", then "Name at your
    discretion, and unclothed plates ... do go in. It should atleast be linked to Specula and the
    basis of it. With citations referred, and links. We can use the documents from Grok alone for
    that"). It is [specula-imagines](https://github.com/IronAdamant/specula-imagines): the 110 pictures, Grok's index as the
    citations, and the 24 unclothed plates and motion studies under `ADULTS-ONLY/` ("I'll take
    responsibilities, because I think it's still important to put gaits in ... Just put it
    somewhere like (ADULTS ONLY) or something"). Specula links to it and never depends on it. Its
    clone on this machine is beside this folder; `gallery-full/reference-images/` is the copy as
    delivered.
  - **More reference is offered, and wanted** ("Want me to also find images for certain things,
    and publicly attributable links you can easily reference, both for looks and animations as
    well as potential physics that you could adjust in any games? I can create several repos for
    it. For 2D/3D space"). The list is
    [docs/research/REFERENCE_ROUND2_BRIEF.md](docs/research/REFERENCE_ROUND2_BRIEF.md): the
    pictures the first round did not find, motion as numbers, physics values a game can adjust,
    and what 2D needs. Pictures and bulky data go to repositories of their own; numbers stay in
    this one's library, where tests are held against them.
  - **The second round came the same evening, and the owner had not looked at either** (asked
    about plates of children: "Hold on, Children's plates? These are clothed hopefully? I don't
    want to get in trouble, as the only purpose is to give AI agents something to reference for
    animation, for building in character skeletons that you can use to turn into real characters
    in the games, in different styles"; then "I hadn't even looked at those images. Grok just gave
    me those and I extracted those, so you could reference them"). So **whoever places a delivery
    is its only check**: every picture is looked at first; unclothed adults are kept apart; no
    unclothed figure of a child goes in, drawn or photographed, and none whose subject cannot be
    shown to be an adult. Of the 161 pictures 159 are published (269 in all). Two that Claude
    had let through on its own judgement (a doll-like chart of proportions by age, and a drawing
    of two unclothed young women whose age nothing shows) were public for about ten minutes;
    at the owner's word ("Please take care of it. Erase them. And take them out from my
    extracted folders and zip files if you can") they were erased from that repository's
    history by a forced push and removed from the delivery's folders and zip files. GitHub
    went on serving the old commit to anyone with its id, so at the owner's word ("delete and
    recreate please") the repository was deleted and made again from the clean copy the same
    night: three commits, 269 pictures, the same address, and the old commits no longer exist
    there (checked by asking for them). The repository's readme says, as
    the owner asked, that it is an agent reference repository kept for the Specula engine. The round's twelve files of
    numbers (running by speed, recorded-motion datasets, friction, bounce, densities, drag,
    vehicles, what people and animals can do, projectiles, water, other worlds) are in
    [docs/research/library/](docs/research/library/README.md) as delivered and **not yet
    checked**. H7 also says where the walking curves already are (H1): the first walk was made
    from guessed numbers and need not have been.
  - **A third list, of every known gap, ahead of the parts that need it** (the owner, the same
    night, asked whether more reference is needed: "Might as well list me the gaps now. So you'll
    have materials. Vehicle physics, air plane physics, space physics would be good to have as
    well as bullet physics, and sword physics"). It is
    [docs/research/REFERENCE_ROUND3_BRIEF.md](docs/research/REFERENCE_ROUND3_BRIEF.md): those
    five kinds of physics, what the first two rounds did not find, and what each later part
    (faces, clothing, animals, machines, plants, terrain, water, sky, light, buildings, sound,
    fire) will want. Nothing in hand waits on it.
  - **Round three came the same night** (91 pictures, 88 published: 357 in the pictures'
    repository now; and 23 files of numbers in the library: fire, light, lightning, blast,
    fracture, drag by shape, vehicles, aircraft, space, bullets, swords, sound, buildings,
    weather, robots, extinct animals). **The 35 library files of rounds two and three have no
    second checker's report.** The owner: "A second checker pass.. for round 2 and 3 will need
    to be dealt with at a later date. I'll need you to log a reminder before we go onto MacOS";
    then, before sleeping, that the pass is being run after all and its files will come with a
    fourth round on the gaps. (They came: the next point. The reminder before the macOS part is
    discharged.)
  - **The second check of rounds two and three came, with a fourth round already checked**
    (2026-11-19: "see new materials and verification"). 1,363 rows over 44 files: 1,249 verified,
    79 to fix, 35 unverifiable. **Every fix is applied** and each file has the checker's summary
    beside it; a value the checker could not confirm is moved under "Unconfirmed" in its file
    and is not to be typed into the engine
    ([docs/research/library/README.md](docs/research/library/README.md), "The second check").
    The corrections were applied by assistants from the checker's findings and are not yet
    re-opened against the sources: a number is still checked against its source as it is typed
    in. Round four is seven more files (the face's parts, joint curves for walking and running
    as data, fabric, engine torque curves as data, bullet drag, sword balance, ion engines and
    re-entry), the delivery's `H9` being `H10` here.
  - **The pictures' repository is meant to be public** (the owner, 2026-11-19, of a delivered
    note that called the research private: "It wasn't meant to be private"). Round four's
    pictures are in it.
  - **Muybridge's own catalogue is the check for his plates** (the owner, the same day, of two
    plates held back: "verify the possible age range of that man"). His *Prospectus and
    Catalogue of Plates* (1887) numbers the model of every plate and says who they were. The
    men who walk, run and jump were students or graduates "aged from eighteen to twenty-four"
    (the man of plates 8 and 9, models 55 and 56, among them); models 27, 28 and 29 were boys
    of thirteen to fifteen (no plate of theirs was ever published here); and of the women,
    models 4 to 13, 15 and 19 were "of ages varying from seventeen to twenty-four", with no
    age given for models 2 and 20. **Nine unclothed plates of those women had been published
    in the pictures' repository** (eight since round two, one for an hour). The owner's rule
    for them (2026-11-19): "If these nine women are adults, that is fine to keep. Otherwise,
    if they're any younger than 18, but if they are clothed, that's fine, but if they are not
    any clothed, then toss those images out". None can be shown to be an adult and all nine
    are unclothed, so they were tossed: out of the repository's files, out of the delivery's
    folders and zip files, and out of its history (the repository was deleted by the owner
    and made again from the clean copy: seven commits, 359 pictures, the old commits no
    longer served). Plate 8 of the man went in on the owner's word ("That man in loincloth is
    not a issue then"). Every Muybridge plate of a person is held against that catalogue
    before it is placed.
  - **A fifth list, for the figure's surface** (the owner, 2026-11-19, told that the pictures
    have helped less so far than the numbers and what would help next: "Get me full list of that
    please. I'll pass this to Grok to investigate"). It is
    [docs/research/REFERENCE_ROUND5_BRIEF.md](docs/research/REFERENCE_ROUND5_BRIEF.md): the
    trunk as a surface (cross-sections most of all), the shoulder and the arm where it joins,
    hands and feet from six sides and in poses, and the numbers that go with them.
  - **It came the same day** ("additional files per your request"): 217 pictures and eight
    files of numbers, with their own checker's report. **Every picture was looked at before
    any was placed** (none shows a child; the 31 unclothed figures are all Richer's adult
    model; two dissections that show the groin were moved to the adults-only folder), and
    all 217 are in the pictures' repository, 576 there now. The numbers are in the library
    as A9 to A16 ([docs/research/library/README.md](docs/research/library/README.md), "Round
    five"). What they give the figure: **a waist and a hip are squarer than an ellipse** (a
    superellipse of exponent about 2.7 to 2.8 at the waist, 3.3 to 3.7 at the hip, by sex
    and build): the one squareness of 3 that the trunk was fitted with lies between them,
    so the next step is a squareness for each section; 86 dimensions of the
    hand and 33 of the foot; joint ranges, and where joint centres lie under the skin's
    landmarks, for the rig. The trunk file's means were held against the engine's own
    table of the same survey and its shape numbers against a solver written here: they
    agree. The rest is as delivered: checked as it is typed in. **Not found:**
    cross-sections at the nipple, waist and navel; a woman's trunk as a surface; builds; a
    foot moving; muscle thickness and attachments as numbers.
  - **A skeleton with every figure, so that a character is a change and not a rebuild** (the same
    message: "At the very least, basic skeletons alongside the figures you've made for me will be
    key to set it up so you can easily mutate or change into individual characters over time
    easily rather than having to keep rebuilding each time"). *Claude's reading:* the figure is
    already a recipe of numbers (a character is the base with other numbers), and what it lacks is
    the rig; so **the rig by construction comes next in part 4's slice 2**, before more work on
    the surface, with every body sharing one skeleton's names so that one motion drives them all.
  - **A library of shapes, in 2D and 3D, beside the figures** (the owner, 2026-11-19, away from
    the machine): "it may be worth building a library of shapes in 2D and 3D in this phase and
    save them as skeleton library alongside the human figures. All in Rust. Must be scalable.
    This way, it will make things easier for you. Best to start now, so build in all known
    shapes with a sub agent then report once done." *Claude's reading:* base templates an
    agent starts from by name and changes by numbers, as a character is the measured figure
    with other numbers. "All known shapes" has no end, so it is a table that is cheap to add
    to, filled with the plane figures and solids that have names, and plain about what is
    not in it. "Scalable" in three senses: the table (a form is one entry; a name can be
    another form with preset numbers), the geometry (metres over a wide range; a detail from
    coarse to fine with its error known) and the cost (the size of a build known before it
    is built). One catalogue lists the shapes and the human figure. Where it stands is under
    part 4 below. **And again, later that night**: "The shape library must be built. Cubes,
    circles, triangles, pyramids, ovals, egg shapes and all other existing basic shapes must
    be built. All in Rust and generated in 2D, 2,5D and 3D. Go nuts. If there's a issue then
    deploy a fresh agent of whatever model to investigate before moving on". *Claude's
    reading:* every basic shape in all three; 2.5D as the three things the word means in
    games (a plane figure raised into a slab, a token, a pillow or a relief; a solid drawn
    flat in a fixed view with its hidden faces removed; a solid cut into layers); more
    families after the required ones; and **a failure nobody can explain is investigated by a
    fresh agent before the work goes on**, which holds for all work here from now on.
  - **Shape language: both** (the same night, shown the three choices in "Open owner
    decisions" as they stood): "2 - 3 and I don't care if it takes longer." So a fourth
    silhouette measure that weighs parts by their size is built, **and** the measure from
    what a recipe is built of; each is reviewed by a model that did not write it.
  - **Nothing is removed while the owner is away** (the same message): "I'm offsite right
    now, so I won't be able to grant you permissions for removal of old data FYI. Await for
    my confirmation for once Im back on site until then everything else is good." So no old
    data is deleted and no deletion is asked for until the owner says they are back. What
    waits for them on this machine: the folders `C:\sr-i3` (empty), `C:\sr-j1` and `C:\sr-j2`
    (reviewers' worktrees) and, when its branch is merged, `C:\sf-formae` (the shape
    library's builder).
  - **Back, and three answers** (the owner, 2026-11-20, home between two sleeps, asked what
    needed them: "1 - relaunch, and 2 - go ahead. I'll ge[t] you permission and as for the
    decision. At your discretion").
    - *The two stopped reviews are run again.* Two fresh reviewers on Opus, each in a
      worktree of its own at `f173b170` (`C:\sr-k1`: faceting from the recipe and the shape
      check's safe state; `C:\sr-k2`: the light report's mends and the rounded shape's
      weights). Their briefs and reports are in `.swarmnotes/m6/part4/reviews/` on this
      machine.
    - *Old data may be removed again.* `C:\sr-i3` (empty) is gone. `C:\sr-j1`, `C:\sr-j2`,
      `C:\sr-k1`, `C:\sr-k2` and `C:\sf-formae` are in use; each goes when its branch is
      merged or its review is in. The folders the list of "never delete" names stay as they
      are.
    - *What a reviewer of the silhouette measure may refuse it for is Claude's to set.* Five
      reviews each found shapes it misreads, and each mend was true to the review before.
      The bar from the sixth on: a reviewer refuses it for unbounded cost, a panic, a
      result that is not the same twice, a false sentence in the documents or the advice,
      a reading that flips as the shape turns inside the limits it states, a regression
      nobody listed, or a rule no test holds. A shape outside its set of common assets that
      it misreads steadily counts in the rate it states, and is not a refusal. The rate is
      said with the measure wherever it is used.
  - **Away again, and nothing is removed until they say they are home** (the owner,
    2026-11-20, midday: "Going off site. Will not be present to provide you the permissions
    to delete. I will confirm once I am home"; they follow the work by remote). The two
    worktrees that were finished then (`C:\sr-k16`, `C:\sr-k20`) were removed at their word
    before they left ("Please request permissions for removal for those before I go").
    **They came back that night and removed the eleven that had finished meanwhile
    themselves** (the automatic permission check had refused Claude's batch removal before
    any prompt reached them). Removals are allowed again while they are at the machine; a
    refused one is surfaced to them and never worked around.
  - **A project's own recipes get a catalogue, and the engine tells an agent where everything
    is, unasked** (the owner, 2026-11-20, night, asked whether the shape library and saved
    models and recipes will save time, and told plainly that a saved recipe helps only an
    agent that knows it is there, and that no plan covered that): "Build that recipe into
    the plan alongside the library. And a way to have Specula Engine automatically notify
    you and other AI agents on WHERE To find the tools, WHERE to find both library and
    recipes and what they contain. From the start, both before and after loading on a
    project, both existing or new." Both are items of ROADMAP M6 now, after the library of
    shapes (which had no roadmap item of its own until that night either: its plan had been
    in this page and in notes on this machine). *Claude's reading:* (1) one call that lists
    what a project already holds, a first answer of about 3 KB and rows that paste, as the
    library's catalogue is, with a line of its own for every recipe; text read from a
    project's files is data shown to an agent and never instructions to it. (2) One
    orientation, made by one function from the engine's state, under about 1.5 KB: where
    the tools are, where the library is and what it holds, where the project's own recipes
    and saved models are and what they hold. It reaches an agent on every path without
    being asked for: the MCP handshake's `instructions`, `agent_hello`'s answer, the first
    lines of the shell's commands; before a project is loaded (never the person's list of
    projects) and after, for a new project and for an existing one with no notes (told
    from its files, nothing written into it); and a session is told once when it changes.
    (3) Measured with the comparison's harness: what a cold agent spends before its first
    file with it and without, and whether what was there was reused. **It is the library
    slot's next stage** (it does not wait for the sculpt's box, as the sculpt primitives
    do).
  - **Paused, and the builders were blind: the library's and part 4's work waits behind
    three steps and three items** (the owner, 2026-11-20, shown that the library made four
    pickups no cheaper): "I'm starting to think that it may be better to just develop games
    in Rust without the engine ... I'm concerned that I'm pretty much wasted time for nothing
    on this one"; then: "We'll stick to zero-dependency ... I want you to keep building it
    but right now, I need to think on this carefully ... there are factors that leading to
    increases in costs, even though we already have library and materials available that
    should reduce time ... What I need you to prove to me is that whether we have both
    fucked up or not. Or if there's something missing here. For now, don't deploy the sub
    agents, and kill the shells ... What I'm concerned is, that these builders you've been
    deploying, have been doing so blind." **Everything was stopped; no subagent runs until
    the owner says.** Claude went through the comparison's runs request by request and the
    engine's code, by hand (`.swarmnotes/m6/part4/blind/FINDINGS.md`):
    - **The builders could not see what they needed.** No answer of the engine's said
      whether a model is closed, and their brief said `model_build` did (a subagent's
      sentence, never checked): every builder wrote its own check on an exported file,
      about 90,000 of 509,000 tokens in one run. There was no reference for writing a
      recipe but a design document of 62 KB (one builder carried it for 134,000 tokens) or
      one refused build a field: 30 to 146 builds a run for four props, up to 77 refused.
      The shape the job asked for (a heart with soft edges) cannot be raised with one.
    - **Correctness had been verified and use never had**: until that comparison nobody had
      made one prop a game wants with the library. Building games through the engine had
      six passes of exactly this treatment (6.8 to 1.6 times a plain build); building
      models had none, and was measured cold.
    - The owner: "go through all 1-3 before we proceed any further with Part 4, library and
      recipe building, and then part 5 and onwards. It will be worth fixing this up. At this
      point, it was a good thing we caught this, because if this engine was up and running
      and released and is used in someone else's system, that person will not understand
      and be angry at your instance for costing so much tokens and not using it, without
      realising this blindness was a factor."
    - **Step 1, done**: the job done cold by hand (`blind/STUMBLES.md`: four tries for one
      prop). **Step 2, done on the branch `m6-usus`** (in `C:/sf-harness`, from the engine
      the comparison measured; `blind/FIXES.md`): every build's answer says `closed` and
      `open_edges`; **`model_schema`** says a recipe's format in one answer from the
      parser's own tables, with an example that builds, and a sculpt's nodes with a soft
      heart that builds; a new project has **`notes/models.md`**, one page, held against
      the engine by a test; a raise that cannot go deeper says what to do. By hand again
      with the fixes: all four props built on the first try, each closed
      (`gallery-full/part4/blind/`). Not reviewed by another model yet (no subagents).
      **Step 3, measured** (2026-11-20; LEVERAGE.md, "Results (2026-11-20: the same job
      after the builders' blindness was mended)";
      [perf/leverage/2026-11-20-props-fixed](perf/leverage/2026-11-20-props-fixed/report.md)):
      **with the brief unchanged to the byte, the same job costs half** (289,637 weighted
      tokens against 586,400, on the means of two runs); **with a brief that points at the
      project's page on models it costs 0.28 times what it did** (166,415; the two runs 9%
      apart), every run passing 9 of 9 checks. Builds a run: 16 to 23 with 0 to 4 refused
      (30 to 146 with up to 77 refused before). Every builder asked `model_schema`, read
      `closed` from the engine and wrote no check of its own. What it does not show: the
      engine without the library was not measured again (no such build has the mends), so
      the mends and the library are not told apart; two runs a cell; one small job. What
      the judges saw: the sculpted heart has a crease down its middle and a ragged seam,
      and thousands of triangles.
    - **What the measurement does not show is to be set up before part 4 goes on** (the
      owner, 2026-11-20, of the three limits said with the result: "Worth setting up
      before we continue with Part 4, library + recipes + templates, before we work on
      other parts"): (a) **the mends told apart from the library**: a build of the engine
      with the mends and without the library, so the no-library arm can be measured
      again; (b) **more than two runs a cell and more than one small job**; (c) **a job
      that needs what the engine has** (3D, physics, sound), measured.
    - **The owner's answers on the three things not fixed** (2026-11-20): soft edges on a
      figure with a point or a notch: **both** routes (the raise itself, past where an
      inset first closes an edge; and rounding through the sculpt, from the plane
      figures' distance fields). One call that builds every recipe: "Do that and measure."
      Compact answers from the shell: "At your discretion" (done: compact through a pipe,
      indented for a person at a terminal).
    - **Three things not fixed, which the owner has put before any more library work**
      ("These will need to be reviewed first before we continue with library work"): the
      library's raise cannot put a soft edge on a figure with a point or a notch (a heart,
      a crescent, a lune: it stops where an inset first closes an edge); no one call
      builds every recipe of a project with a line each; the shell prints JSON with a
      third of it spaces. (The last two are done on `m6-usus`, and measured; the soft edge
      is not built.)
    - **By hand only, and lean** (the owner, 2026-11-21, with the week's usage near its
      end: "Only by hand working. I got one reset to go"). No subagent and no paid
      measurement until they say. What was done by hand that day, all on `m6-usus`
      (`C:/sf-harness`; head `3e983874`; notes in `.swarmnotes/m6/part4/blind/STUMBLES.md`,
      pictures in `gallery-full/part4/blind/`):
      - *The dozen-props job, by hand, with the mended engine*: twelve recipes written in
        one go, all twelve built at the first try and closed, five requests. What still
        stumbled is mended: `model_schema` says what each operation does (a "slightly
        curved" shield came out flat: nothing said which way a bend bends or that a flat
        slab wants subdividing first); it and the project's page say that a round solid by
        name is thousands of triangles unless given a `detail`; a style that names no
        colour family no longer fails every coloured prop for "neutral saturation".
      - *3D, physics and sound from a module, by hand, cold*: a ball on a ramp, lit, with a
        model from a recipe. **It compiled and ran at the first try, and none of it was said
        anywhere a module's author is pointed at.** Mended: `notes/world.md` in every new
        project (one page, held against the SDK and the engine by a test); typed words on
        the SDK's `Spawn` (a turn, colliders, bodies, a light, a model); a headless run
        names a sound the rules asked for that no file makes, a screen text with a key
        nothing fills, and a body that has fallen out of the world.
      - *Physics tells the rules* (the owner, of the two gaps left: "Can this be looked at
        and fixed by yourself please?", and of the limit that only tagged things were
        heard: "Could we fix that?"): `contact` events for a thing tagged `contacts` or
        under a group that is; `fell` when a body drops 5 m beyond everything it could
        land on; `Cx::touching(id)` asks what touches any thing now
        (docs/design/MODULES.md, "What physics tells a module"). **Found on the way: the
        physics said 0.4 m/s for a landing at 3.1** (it measured after its own solver had
        slowed the approach, in `physics_events` too); mended in the physics, and the
        snapshot is version 3 for it (older ones load).
      - Written again from the page alone in a fresh project, the game counts its bounces
        from the events, plays the bounce louder for a harder landing, says what the ball
        is on, and puts the ball back when it falls.
      - **Not reviewed by another model** (no subagents).
      - **The three lines are one, and it is gated** (2026-11-21): the working branch
        (the mesher's mend, the sculpt's box, the light and faceting rounds), the shape
        library through its distance fields (`m6-formae`, stage 5a) and `m6-usus` merged
        with no conflict into `m6-una` (`C:/sf-una`), and the working branch moved up to
        it. **The full gate passed on `2da88f08`**: 3,584 tests, the five repeats, the
        slow-worker run, the 38 speed budgets, clippy for both targets, both builds. It is
        the first gate since `bec48409`, so it is also the first of the mesher's mend, the
        box mend, the light report's and faceting's later rounds, the seventh silhouette
        version and the library, together. **Owed still: the live checks** (the window's
        loop changed), and every review listed above as queued.
      - **A build can fail here for memory, with words about something else.** The first
        builds of the merged line failed with "crate `specula` required to be available in
        rlib format", missing methods and internal compiler errors; the cause was in one
        line of the second try: "The paging file is too small for this operation to
        complete" (the machine's page file is 4.7 GB, and other programs held all but 3 GB
        of what could be promised). `CARGO_BUILD_JOBS=6`, or fewer programs open, and it
        builds. Read for os error 1455 before reading the code.
      - Still to do by hand, in order: the mends carried onto the engine without the
        library (so that arm can be measured again), then both soft-edge routes.
  - **The shape library's comparison, the small job: found, and not cheaper** (2026-11-20,
    at the owner's "go for it. And save the comparison where needed";
    [docs/design/LEVERAGE.md](docs/design/LEVERAGE.md), "Results (2026-11-20: the shape
    library, the small job)"; [perf/leverage/2026-11-20-props](perf/leverage/2026-11-20-props/READ_FIRST.md)).
    Four pickups built by cold agents in three arms, two runs each: an engine without the
    library, the library found by the engine's own pointers (a brief that says nothing of
    it), the library named in the brief. **Both `found` builders took shapes by name in two
    or three of four recipes: the path works. And nothing got cheaper**: 521,057 weighted
    tokens without the library, 586,400 found, 535,216 told, every valid run passing 8 or 9
    of 9 checks, and two runs of one arm a third apart, so the arms cannot be told apart.
    A build's tokens go to reading and looking up tools and to calling the engine again and
    again, not to writing shapes; and builders wrote their own scripts and checks for what
    the engine could say in one call (whether a model is closed; every recipe built and
    printed). **One run is not a measurement** (`kit-none-1`: the harness gave it port 7680,
    which a Windows service holds on this machine; no engine, 0 of 9): it is kept, the
    report's own means for `none` include it and are not to be quoted, and a third run was
    made. The harness's ports start one higher now. **Not run: the dozen-props job** (the
    owner sees this first). What the result points at is the next stage (a project's own
    catalogue; the orientation) and a call that builds and frames every recipe of a project.
  - **One or two subagents at a time** (the owner, 2026-11-20, evening, by remote, with six
    running): "Once your sub agents are done, and if possible, I'd like you to reduce how many
    is them down to just 1 or two as to conserve my usage and to extend it." So what is
    running finishes, and nothing is started in its place until at most one is left. From
    then, two slots (*Claude's reading*): one for the shape library's next stage, which the
    owner wants built first; one for the next review or mend in line. The measured
    comparison's builders and judges are counted in the same two slots, one cell at a time.
  - **The silhouette's rounds go on, and the library gets built** (the owner, 2026-11-20,
    awake again, shown Claude's recommendation that the seventh silhouette version be the
    last round that chases the reading: "Rounds continue. I want that library built. So
    you're making the right decisions"). So the silhouette measure is mended and reviewed
    for as many rounds as it takes; no round is declared the last. The shape library is
    the work that must be finished.
  - **What the shape library is for, and two things added to it** (the owner, the same
    morning): "My logic for that shape recipe library and having all these shapes be built
    in Rust and in code is so you can easily get them and sculpt the shapes accordingly, to
    the needed models, alongside the model libraries you'll already have like humans and
    creatures as examples. This will reduce the amount of time and tokens needing to keep
    generating new code every time." Told plainly what it saves and its three limits (most
    props are assemblies; a library shape is a mesh and not a sculpt primitive; an agent
    saves only if it finds the library cheaply), and that none of it is measured:
    - **A path by which an agent finds the library cheaply**: "Yes, and I'll want you to
      build a path so that agent finds that library cheaply." *Claude's reading:* what
      the first-hour passes showed works: a line in the guide every new project gets
      (`notes/how.md`), in the brief an agent is given at its first call, and in the
      modelling tools' own descriptions, each pointing at one catalogue call
      (`formae_list`) whose rows are ready to paste; then the same measured comparison as
      before (props built by a cold agent with and without the library: tokens, requests,
      checks passed).
    - **The forms as sculpt primitives, cheap for an agent**: "And as for meshes, that's
      fine. For sculpt primitives. Think you [can] build it in? But from agent side?
      Humans can build it, yes, but I want to see if you can make it cheap and easy for
      agent to build a good looking sculpt primitives. Will this require another recipe?"
      *Claude's answer:* no other recipe. The sculpt modeller is part of the same recipe
      (`{"op": "sdf", "tree": ...}`); a form becomes one more node of that tree, blended
      with the others by the radius the tree already has. What it needs is each form's
      distance field: exact and cheap for a plane figure raised or turned (the library
      already holds every figure as exact lines, arcs and curves) and for the solids that
      are a profile turned on a ring; by nearest face for the flat-faced convex solids;
      and for the rest either a bounded search of the mesh or a plain refusal. It is a
      stage of the library of its own, after the engine's side, and the field's
      correctness is what reviews have been hardest on (the rounded box took nine).
    - **The order is Claude's** ("At your determinaiton in order"): the engine's side,
      then the path and its measured comparison, then the sculpt primitives, then further
      families. Asked whether research is needed for the sculpt primitives ("Do you need
      me to ask Grok to get you the research materials for this?"): not to build it (the
      distances are known mathematics, and each is held here against a nearest point
      found by search); a short list of primary sources to cite was offered as optional.
      **It came within the hour** and is in the library as
      [I6](docs/research/library/I6-distance-fields-citations.md): citations, links,
      licences and what each source claims, with what it could not confirm marked. Not
      re-opened against its sources here yet; it is where to read, not numbers to type.
      It was brought up to date three times that morning (seven passes in all).
    - **The engine's own proofs, open** (the owner, on those citations, several of whose
      sources sit behind paywalls: "I think with enough data, you may be able to make up
      your own legal free copy that matches those work and make it publicly available for
      both Specula engine and the compiled library and your own experiments"; then, to be
      plain: "I don't mean breaking into paywalled stuff and all that. I think you have
      more than enough and knowing your intelligence level, will be able to put together
      something publicly available just out of your own efforts and open-sourcing it").
      It is [docs/design/DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md): every fact
      the sculpt work leans on, stated and proved from first principles in the
      repository's own words and under its licence, nothing copied: a distance never
      changes faster than one for one; a field with that property never exceeds the
      distance to its own surface; unions, meetings and cuts, and on which side each is
      exact; a plane figure raised or turned stays exact (turned: with its mirror image);
      and the smooth joins, with how far each dips (a quarter of `k`, a sixth, `k ln 2`),
      why those numbers, and that a join of safe fields is safe. **The cubic join's sixth
      of `k`, which seven passes of search found stated in no paper, is proved there.**
      A test holds every statement in numbers against a nearest point found by search
      (`crates/specula-model/tests/distance_field_facts.rs`, using none of the modeller's
      code). The owner on it: "First Principles is the way to go, both with this engine
      and with the library we're building". **A model that did not write it checked every
      proof and found it not sound as first written** (2026-11-20; the page's own section
      8 says what): the numbered statements up to 5.5 and 5.7 were true, and four things
      were wrong. One statement was false (a smooth meeting does not eat "by at most the
      dip where they cross" unless both fields are exact inside); and three sentences of
      the summary the modeller is to rely on, two of them on the unsafe side: a box
      widened by one dip does **not** bound a smooth join when a part's field is only a
      bound outside (a join onto a meeting can bridge a gap of any width along a thin
      edge), and `n` fields joined two at a time dip by up to `n − 1` dips, not one. All
      are corrected, two proofs had a step written in, and the tests the review found
      missing are added. **A second model, which wrote neither the page nor the first
      review, found the corrected page sound** (2026-11-20; section 8): no numbered
      statement false, every proof proving its statement, each earlier finding mended
      at its cause. Its seven minor findings are taken up: three sentences that said
      less than is true; a missing fact, now 5.5's second part with its proof (**a
      chain of polynomial joins with one width dips by less than that width however
      long it is; a tree of them does not**); a step in 5.2 said aloud; and one test
      that could not fail for its fault, measured from each side now (22 tests).
      **Reading the sculpt modeller beside the page, it said the box the modeller
      meshes inside is too small in two cases** (a smooth join onto an intersection or
      a cut with an edge thinner than about 29 degrees, or onto an unevenly scaled
      part; and a smooth group inside a smooth group, whose dips add where the box
      takes the larger). It ran nothing for that. **A fresh agent investigated by
      builds** (`.swarmnotes/m6/part4/bounds/report.md`): neither of those two cases
      loses anything (a meeting's field is at least that of the child that sets its
      box; each level of nesting widens the box again), and **a fault of the same
      family is real: a sculpt node stretched unevenly reads short by the ratio of its
      stretches, and the box is widened as if it did not.** A ten-to-one needle
      rounded by 5 cm loses 43 cm of its length; two such needles joined smoothly lose
      12 cm; the mesh stays closed, so no check catches it. No recipe in the
      repository does this (each was sampled outside its box, the figure's parts
      too). The investigator's mend is written down and measured (a reach passed down
      the tree, joined with today's box so that no existing mesh moves); **it is not
      made yet: it waits for the rounded field's mend on the same file.** Until then
      such a recipe needs explicit `bounds` (PROCEDURAL_MODELLING.md, tier 3, "A known
      fault"). Two facts it proved went into the page (5.4: a meeting stays by its
      operands; a pair needs one exact part), with a test (23 in all). Found on the
      way: two crescents joined smoothly meshed open. **A fresh agent then made the
      mend and investigated that** (2026-11-20, merged; PROCEDURAL_MODELLING.md, tier
      3). *The box*: a reach passed down the tree (how far the set where a node's
      field is at most a level lies from its box), each rule resting on a stated
      inclusion, and the mesher's box moved out only where that reach passes the old
      box by more than a quarter cell, so that **no mesh that was right changes by a
      byte** (the box is asserted unchanged for every sculpt of the repository and
      for figures at their limits; the pinned hashes pass). A truth test samples 240
      drawn trees by the field alone: on the old box 18 had solid outside it (the
      worst by 19 m: **a twisted or bent node was not held by the old box either**);
      on the new, none. Every mended case costs less work. By its own account each
      seeded fault was caught, one only after it added a test. *The open mesh*: the
      cause is the mesher's, and older than this work: **where a sheet is thinner
      than a cell, four of the mesher's quads share one edge** (one crescent is
      enough: 436 such edges at the default resolution). The mesh is closed in the
      directed sense and no check said a word. **Six sculpts of the repository have 1
      to 18 such edges, three approved props among them** (`grave_rock` 1,
      `statue_angel` 3, `statue_mourner` 2). The build now counts them and says where
      (`thin_edges`, `thin_at`, a sentence in the model's notes). **The mesher itself
      is not mended**: the mend (a vertex for each sheet through a cell) is written
      down, about a day's work, and it changes the meshes of those six, so it waited
      for the owner's word, which came the same night: **"You can mend the mesher. Yes
      it'll take long but the fix needs to be now."** **A fresh agent made it**
      (2026-11-20, merged; PROCEDURAL_MODELLING.md, tier 3). **Each sheet of the
      surface through a cell now gets a vertex of its own**: a cell's crossings are
      grouped into loops by pairing them on each face, and a face with four crossings
      is decided by the field at that face's own middle, so the two cells beside it
      always pair alike; where a thread thinner than a cell passes through a face,
      each stretch gets a vertex on the face. Every edge is then in exactly two
      triangles, and the triangles round every vertex form one fan (the builder's
      first check, on edges alone, passed with the grouping taken out; the fan check
      catches it). **The fault was wider than the six sculpts first counted**: twelve
      of the repository's sculpt meshes had such edges, far levels among them, and 65
      of 126 figure parts tried. Found on the way and mended: a plain cone's tip at a
      coarse resolution was not a surface either, and two vertices clamped to one
      place were being welded. **What changed**: twelve meshes by 10 to 264 triangles
      (`grave_rock` 10, `statue_angel` 38 and eight more triangles, `statue_mourner`
      23; the skeleton's ribcage 178, +2.2% of its volume; the coarse ribcage most,
      752 to 840 triangles); their bounds the same to the bit; two pinned hashes
      moved (the two statues; the rock, and the plot that places it). A mesh with one
      sheet a cell is byte for byte as it was (30 pinned from the old mesher), **but
      for four of 78 drawn meshes** that had no shared edge and had two sheets
      pinched at one vertex: the builder mended those too, against the brief's "stop",
      and said so. The level-of-detail check now keeps each sculpt part's volume. The
      work charged rose by 0.02% over the repository's sculpts and 4.3% at worst (a
      crescent at resolution 150). The build says `thin_cells` and `thin_at`, and that
      the mesh is a closed surface there, drawn no finer than a cell. **Before and
      after, four sides each in the game's light and in clay**:
      `gallery-full/part4/mesher/`. **A model that did not take them found no
      difference by eye in any pair, and said plainly that a change of this size cannot
      be seen at that size** (a pixel is about 5 mm); by bytes five of the six pairs
      differ and the rock's are the same, so the engine did mesh them anew. Close-ups
      of the changed places are owed with the mend's review. **Seen by it in both the
      before and the after sheets, and not looked into yet** (the gallery's notes have
      the list): thin red slivers in clay along `grave_rock`'s bottom edges (a face
      seen from its back), fainter ones on the angel, the runestone and the tree; a
      ragged fold at the top of the mourner's head and shoulder; one of the fidelity
      skeleton's 27 pieces hanging clear of the ground.
      Not traced: the skeleton keeps 16 open edges at its finest level from parts that
      are not sculpts or from where parts meet; the angel's and the tree's coarser
      levels still have open edges (29 to 30; 87). **Its review is queued.** **The box mend's reviewer said
      not to merge it** (2026-11-20; PROCEDURAL_MODELLING.md, "Its review said not to
      merge the mend"): it found no point of any solid outside the new box and agreed
      with each rule's reasoning, and **the new box also grows where the old one cut
      nothing off, so ordinary sculpts with no stretch, twist or bend change mesh** (29
      of 300 drawn trees; up to 39% coarser cells; the smallest case five balls in a
      row, joined smoothly and turned). The repository's seven sculpts are unchanged,
      which is all the mender's test held, and "no mesh that was right changes by a
      byte" is false outside the repository. Two caps are held by no test. **A fresh
      agent is mending it** (`m6-bounds2`): for a tree with nothing stretched, twisted
      or bent, the mesher's box is the old box, unless a build shows the old box cut
      the solid off.
      What it means for the sculpt stage is written into the page's section 6: a joined
      part's reach is taken from its field, not from its box.
  - **Rust only.** "Anything Python in here should be converted to Rust. The only programming language
    used here should be Rust. Zero-dependency is non-negotiable. So I'm willing for this to take
    time." This replaces "new checks may still be Python" (2026-11-15): **no new Python from this
    date.** What is tracked and not Rust: 83 scripts in `scripts/` then (81 since the comparison's harness was ported, the same day), two test-data generators in
    Python, one PowerShell generator (`kat_gdi.ps1`), the shaders' `build.sh`, and 79 GLSL shader
    sources, which the shader language replaces.
- **Where M6 stands** (kept current; ROADMAP M6 has the fourteen parts):
  - **Part 1, verifying faster: built, reviewed twice, gated, committed** (2026-11-16, branch
    `m6-verify`). The Rust pin, the gate and the live checks' runner in Rust (`tools/examen`), the
    sizing, CI's skip and its kept build folder. The full live audit through the new runner passed,
    70 of 70. **Not shown yet:** anything in the workflows, which run on GitHub at the first push and
    not before.
  - **Part 3, the engine paying from the first hour: built** (2026-11-16, branch `m6-first-hour`, on
    top of `m6-verify`; [docs/design/FIRST_HOUR.md](docs/design/FIRST_HOUR.md); neither branch is pushed
    or merged). A project gets its SDK from the engine; a module builds at any depth; a game is a file
    (`game.json`) that the project shell hosts with screens, words, settings, an outcome and a score;
    a project remembers (notes, and a brief at an agent's first call); `specula new` makes a project
    that builds and plays, and `specula play` runs it. Two reviewers that did not write it said not
    to merge three times; what they found is fixed (CHANGELOG, part 3), and on the fourth round both
    said merge. The full gate passed on `2a0c5669`.
  - **Part 3's measure went the wrong way** (2026-11-16; [docs/design/LEVERAGE.md](docs/design/LEVERAGE.md),
    "Results (2026-11-16)"; [perf/leverage/2026-11-16](perf/leverage/2026-11-16/report.md)). The
    comparison of 2026-11-14 was run again with the same harness (now `examen leverage`), twelve
    builds, all judged. **Through the engine the same games cost more than they did in M5, not
    less:** 6.8 times the plain arm's tokens on the small job (M5: 5.2), 4.0 on the medium one (3.1),
    2.2 on the change (1.7), for the same checks passed. Two runs a cell: only the medium rise is
    beyond what two runs alike have shown, and no cell got cheaper. Part 3 closed what M5 found
    missing (an SDK for a project, screens and settings for a module-built game, the tick), and the
    builders used it; what it costs is requests, and they took more (50 and 61 on the medium job
    against 31 and 32). What the runs say would lower them is ROADMAP M6's item "The first hour,
    measured again": a whole game's headless check in one call, a clock that stays with the agent
    stepping it, settings an agent can show as kept, and memory that reaches an agent working from
    a shell (no builder called a memory tool or wrote a note). **None of that is built; whether it
    comes before part 4 is the owner's to say.**
  - **Three more passes at the first hour, by the owner's word** (2026-11-16, night, on that
    result): "3 passes. I need you to investigate the root cause of larger tokens than expected.
    Second pass starts now, at first hour, but I need 2 more passes afterwards... Note down every
    token spend. Assess. Pay attention to files and how agents are using the engine. We need to
    trace everything within those 3 passes." Each pass: every request of every run laid out
    (`examen leverage trace RUN`; each run's file under `perf/leverage/` has its ledgers), the
    cause assessed, the engine changed, reviewed and gated, and the comparison run again.
    - **The assessment** ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md), "Where every token
      went"): cost goes with requests times context. A third to two fifths of every engine build
      was the builder writing and debugging its own headless-check script; a fifth to a quarter
      was discovery carried by every later request (the engine's design document read for the
      game file's format); the rest waiting, engine care, and things looked for that were not
      there.
    - **The second pass, built** ([docs/design/FIRST_HOUR.md](docs/design/FIRST_HOUR.md), section
      9): `specula run FOLDER --ticks N --inputs ...` builds a project's modules, plays its game
      with no window by a script of inputs, prints its state as the game file's `report` shapes
      it and writes a frame (about 4 s; the same seed and inputs print the same state); the game
      file's `view`; Left and Right step a setting; `notes/how.md` is one page that answers what
      the builders looked up.
    - **The second pass, measured** (2026-11-17, on `bbe9fa36`; LEVERAGE.md, "Results
      (2026-11-17: the second pass)"; [perf/leverage/2026-11-17-pass2](perf/leverage/2026-11-17-pass2/report.md)).
      Fourteen builds, all judged. **Through the engine the small game now costs 1.7 times the
      plain build (it was 6.8) and the medium one 2.6 times (4.0), for the same checks passed.
      The change to an existing game got dearer: 3.9 times (2.2), with one or two checks fewer
      passed.** The small builds took 16 requests each (36 and 68 before). What still cost, by
      the ledgers: a module whose tick failed every time while the run printed a state as if
      nothing were wrong (fifteen and thirty-four requests in two of three medium builds, the
      largest single cost); showing that the game can be won, which needs a player that reacts
      (one builder started the engine 347 times); and, in the change round, a setting's value
      as words in three languages, which the engine did not do (ten to twenty-five requests).
    - **The third pass, built** (FIRST_HOUR.md, section 10; commits `80909a82`, `f5b3205e`,
      `6cf79f80`): a run whose module failed answers `module_failed` (which error, at which of
      the script's ticks) and never a state; what the rules log is said beside the state; a
      run's answer is one line; `specula run --follow` reads a step a line and prints the
      state after each, so a small program plays a whole game in one run; a choice setting's
      value is shown in the player's language; the guide says what was looked up. A model
      that did not write it said not to merge it twice, and what it found is fixed (a refused
      step that let go of a held input; a module's prints among the states; the game's tick
      called the run's; an unbounded line).
    - **The third pass, measured** (2026-11-17, on `6cfff79b`; LEVERAGE.md, "Results
      (2026-11-17: the third pass)"; [perf/leverage/2026-11-17-pass3](perf/leverage/2026-11-17-pass3/report.md)).
      Fourteen builds, all judged. **Through the engine the medium game now costs what it costs
      without it (219,007 against 217,869 weighted tokens; 1.0 times, from 2.6), with every
      check passed in both arms. The small game costs 1.5 times (1.7), and the change 1.5 times
      (3.9), where each engine build still fails one check the plain ones pass** (the same one
      in all six engine change builds of two passes: unexplained). What is left, by the
      ledgers: after its code is written a builder runs its game one run a request, a third to
      nearly half of a medium build; and the guide and the sample have to be read first.
    - **The fourth pass, built** (FIRST_HOUR.md, section 11; commits `3c44d1f2`, `e3c07a6e`,
      `e5d247e6`): `specula check FOLDER` plays every run a project's `checks/runs.json` lists
      and holds each state against what the check expects; a line a check, then a count. A
      check that expects nothing prints its state, so the runs a builder wants to see are
      written the same way and read in one request. `specula new` writes the sample's own
      seven. A model that did not write it said not to merge it once (a check's frame could be
      written through a link out of the project; `--settings` leaked a player's settings into
      checks), then merge.
    - **The fourth pass, measured: it made no build cheaper** (2026-11-17, on `d18e1131`;
      LEVERAGE.md, "Results (2026-11-17: the fourth pass)";
      [perf/leverage/2026-11-17-pass4](perf/leverage/2026-11-17-pass4/report.md)). Fourteen
      builds, all judged. **The medium game costs 1.1 times the plain build (207,057 against
      189,808; the three engine builds within 1.5% of each other, and all nineteen checks passed
      where the plain builds passed 17 and 18), the change 1.5 times as before, and the small
      game 2.2 times, up from 1.5.** Every engine build wrote a checks file and ran it, and none
      used it in place of single runs: the checks came on top. On a one-screen game that is the
      rise. Where they were worth something is the change (the builders ran the checks that came
      with the game, and added theirs) and what stays in the folder. The runs also found a
      defect: a range written as two comparisons never held; fixed in `e8097c2a` and `648cb757`
      (reviewed: merge).
    - **The three passes are done.** From 6.8, 4.0 and 2.2 times (small, medium, change) to
      2.2, 1.1 and 1.5; the best of the three measurements was the third (1.5, 1.0, 1.5). What
      is left, by the ledgers, is what a first meeting costs (the guide and the sample read
      before a line is written), which the engine pays back on a medium game by writing less
      and does not on a one-screen one. What comes next is the owner's to say.
    - **A fifth pass, by the owner's word** (2026-11-17, shown the fourth: "if Pass 4 didn't help,
      how do we fix this?"; FIRST_HOUR.md, section 12). A subtraction: the engine arm's extra cost
      is requests and the context each reads again, so the guide stops asking a first build for
      a checks file and a reacting player, first contact is one read, and what was looked up is
      where it is looked for. **Every ratio above flattered the engine a little**: each build's
      first shell here-document was refused and its first file written twice, which cost the
      plain arm more (its first file is the whole game); without it the third pass's medium game
      is about 1.1 times plain and its small game about 1.7 (estimates from the ledgers). From
      the fifth measurement both arms are told to use their file tool. A `large` job is written
      (`evals/leverage/jobs/large.json`) and not run: **a game made of modules cannot keep
      anything for its player between runs but settings** (a best score, a saved run), which a
      larger game needs and the engine has yet to build.
    - **The fifth pass, measured: the first measurement in a clean shell** (2026-11-17, on
      `9450e0f4`; LEVERAGE.md, "Results (2026-11-17: the fifth pass)";
      [perf/leverage/2026-11-17-pass5](perf/leverage/2026-11-17-pass5/report.md)). Fourteen
      builds, all judged, no file written twice. **Through the engine the small game costs 1.85
      times the plain build, the medium game 1.28, the change 1.25** (two change builds of three
      cost what the plain ones cost). It took back the fourth pass's rise on the small game and
      did not move the medium one; "the medium game costs the same" (the third pass) was the
      shell's fault flattering the engine. **The gap is before the first line of code**: an
      engine build has spent 49,000 to 74,000 weighted tokens when it writes its first file (the
      guide, the sample, a look-up: four requests) and a plain build about 6,000; after the
      first file the engine arm is the cheaper one on the medium game, by the means. At these
      sizes that first meeting is not paid back, and no change to the guide alone will make the
      engine cheaper than the plain build: what would is the engine doing more of a game's work,
      which these three jobs do not ask for.
    - **A sixth pass, at that gap** (the owner, 2026-11-17, shown where it is: "That gap needs
      to be looked at and fixed up"; FIRST_HOUR.md, section 13): one read that is enough (six
      files named by the guide, by `specula new` and by the brief); `cx.random_restart`, which
      a restart "with the same seed" needed and the SDK lacked (seven of eight one-screen builds
      had written their own generator); the volume's range; the checks' description out of the
      first read (`notes/checks.md`).
    - **The sixth pass, measured** (2026-11-17, on `57f515d0`; LEVERAGE.md, "Results
      (2026-11-17: the sixth pass, the first meeting)";
      [perf/leverage/2026-11-17-pass6](perf/leverage/2026-11-17-pass6/report.md)). Fourteen
      builds, all judged. **Through the engine the small game costs 1.61 times the plain build
      (1.85 before), the medium game 1.22 (1.28), the change 1.47 (1.25).** Read arm by arm: the
      engine builds got 15% cheaper on the small game, 8% on the medium one and did not move on
      the change; the plain builds, for which nothing changed, got 16% cheaper on the change,
      which is all of that ratio's rise. **Before its first file an engine build now spends
      40,000 to 57,000 weighted tokens (49,000 to 74,000 before)**; a plain build 6,000. Every
      new-game build used `cx.random_restart` and none wrote a generator; none wrote a checks
      file; all three engine change builds passed all nine checks for the first time. What is
      left before the first file is the brief, the one read, and a second look at the sample's
      other four screens, which every build still takes. Not built, and the owner's to say: the
      other screens in the one read, and a line in the guide on depth (one medium build drew its
      pieces at its background's depth and shipped frames that do not show them).
    - **The live audit after the passes** (2026-11-17, on `e5fbe695`): 69 of 70. `launch_check`
      fails on an expectation that went stale in part 3 (a project made from the start screen now
      opens on its own title screen, and the check expects a window with no text). Its script is
      Python, and the owner's word on changing one line of it was: "I prefer all to be Rust
      rather than having Python". So a script that needs any change is ported first, never
      edited. **Ported the same day**: `launcher_check` (`tools/examen/src/native/launch.rs`), with
      a `probe` module in `specula-platform` for another process's window (found, pictured, sent
      keys; the one place `gdi32` is declared). Every expectation of the script has its line in
      the port, the stale one brought up to date; a seeded fault (an opened project put last in
      the list) fails 8 of them; its pictures were checked by a model that did not take them;
      its reviewer found that no guard held the hands-off rule over Rust (the guard read
      scripts only), and `script_settings_guard` now reads the tooling and the probe too.
      The script's file stays, unchanged and no longer run, only because `m5_exit.py` takes a
      class from it.
  - **Part 2** (a script is ported to Rust before it is changed, never edited): the comparison's
    harness and the launcher's check are ported; 81 scripts are left in `scripts/` (79 of them
    Python), of which `launch_check.py` is no longer run (its port is `launcher_check`).
  - **Pushed** (2026-11-17, at the owner's "at your discretion", after the full live audit
    passed 70 of 70): `origin/main` holds parts 1 and 3 with the first five passes. CI's first run
    of part 1's workflows held on every job but Ubuntu's, which failed one test of part 3 that
    wrote its folders as Windows paths; fixed on the branch.
  - **Part 4 has begun, by the owner's word** (2026-11-17: "Feel free to advance into
    Part 4 and onwards now. Grok has completed deep research").
    - **Slice 1, the body as numbers: built** (2026-11-17; `specula-corpus`,
      [docs/design/CORPUS.md](docs/design/CORPUS.md)). The proportion tables are **computed, not
      typed**: `examen corpus tables` reads the two public data files of ANSUR II (6,068 people,
      93 dimensions; never in the repository) and prints the crate's table, and a test holds it
      against the survey's printed report. A body is a sex, a stature, a weight and fourteen named
      traits (legs, shoulders, hips, age and the rest), each moving every dimension that goes with
      it in the people measured; it gives a frame of 29 joints, what its sixteen parts weigh (de
      Leva 1996, read on the page's image), and two checks: proportions against people of the
      figure's stature, and whether a still pose stands. Limits are the people measured (17 to 58
      years; no children, no old age), and the frame is flat (no spine curves). A body whose
      traits together would fold it is refused by the part that gave way; within 4 standard
      deviations together none can be (proved by a test). A model that did not write it said
      not to merge it once: every sourced number held, and three things did not (bodies inside
      the first limits with the navel over the ribs; checks that changed when a hand or a foot
      bent; a typed table too few tests held). All three are fixed.
    - **Slice 2, the figure's surface: in progress, and it does not look right yet**
      (2026-11-17; [docs/design/FIGURE.md](docs/design/FIGURE.md); checkpoints `da99962f` and
      `067011b7`). Built: bone chains (`chain`, `round_cone`), columns of sections (`column`), a
      `stretch` and a near-union in the distance-field modeller, a mesher that leaves out of each
      block what is too far to matter (exact, and what made a finer figure affordable), and the
      shape `figure`: six parts of a person from a measured body, each on its own grid, hands with
      fingers, feet with toes. **Eleven looks in the engine are recorded**, the bad ones kept
      (`gallery-full/part4/figure/NOTES.md` on this machine). Independent checks of the sixth,
      the eighth and the eleventh did not pass any of them as described.
      **The figure is now measured, not only looked at** (2026-11-17, after the reference
      pictures came): a test cuts the built mesh at each height the survey measured people at
      and holds breadth, depth and girth against the body's own rows
      (`the_figure_measures_what_its_body_does`; `figure_measures` prints the table). It found
      in an hour what eight looks had not, and a change that looked better and measured worse.
      **Measure before looking, and look before saying.** Every breadth and depth is within 3%
      and most girths within 5%; with ellipses for sections a tape round the waist read 6%
      short, and the trunk's sections have had a squareness since (3, where an ellipse is
      2), which brought the waist and the hips to within 2%; the chest still reads a
      twentieth to a sixth short (next: the muscles that go from the chest and the back to
      the arms, over which a tape passes). **It has a skeleton and has walked** (the same evening): a recipe's rig can be the
      measured body (`"rig": {"figure": {...}}`, eighteen bones under the names the motion
      tools look for), and a generated gait moves it. The first walk showed that the pelvis
      tears, because a vertex binds to the nearest bone; the body needs weights that know how
      thick each bone's flesh is; it is bound that way now (`Rig::bind_fleshed`), and the tear
      is gone. **Slice 2 has been reviewed by a model that did not write it, which said not to
      merge it**: four major findings (a steep column's field overstated distance; the mesher
      kept a tree a quarter block, up to 742 MB; arms held close cut the thighs out of the
      body; the root bone took the legs when listed), all mended, each case now a test. **A
      second model reviewed the mends and said merge**; it also found why a hand could have a
      pinhole, which the builder had traced and not explained (FIGURE.md, "The review of
      slice 2"), and that is mended too. What else is wrong and what is missing is in
      FIGURE.md: a trunk like a column, tubes for legs, a seam at the neck, a flat back, and a
      walk that is a lunge (the motion library's work, from the measured curves in H1).
    - **Roundness as one number: built** (2026-11-18): `roundness`, 0 to 1, on the modeller's
      box and cylinder and on a rectangular outline (PROCEDURAL_MODELLING.md, tier 3). **Its
      review, with the squarer trunk's, said not to merge**: three major findings (the field was
      not in metres; it was infinite far away; a square column's bounds cut its corners) and
      four minor, all mended, each case now a test. **A second reviewer said not to merge the
      mends**: `round` on a thin rounded board still came out up to five times too far at its
      corners (one touching plane is not enough beside a thin edge); mended by steps toward
      the nearest point. **A third reviewer said not to merge that**: at roundness 0.8 to 1,
      and for a swelling past twice the thinness, it was still up to 4.7 times out, and the
      field had a step where the extra planes were switched on. **Outside the shape the field
      is now the distance itself** (the nearest point of the surface is solved for; held
      against a distance found by search to a few parts in a hundred thousand), at a cost said
      as what builds: a cube of roundness 0.3 at resolution 64, refused at 96; at roundness 1
      and 0.5 a third and a half of the work limit at 96. **A fourth reviewer said not to
      merge that**: the maths held, and a sample far from the shape cost five times its work
      weight (a box with a rounded plate cut out of it ran 3.8 s inside the 1.5 s budget),
      and at roundness 0.05 the solve could stop early with a step in the field. The solve
      now goes by Newton's steps on everything at once, in double precision, with the sure
      way as its fallback. **A fifth reviewer said not to merge that**: the accuracy and the
      continuity held everywhere it looked, and far from a rounded needle the first steps
      gave up (71 steps a sample; a cut that ran 3.6 s). They are now taken on each share to
      the power less one, where every equation is nearly a straight line: 13 to 18 steps a
      sample for a plate, a needle, a cube and a board at six roundnesses (a test), and the
      cuts the reviews found run inside the budget. A roundness of 0.5 is no longer a cheap
      one. **A sixth reviewer said not to merge that**: the distance held everywhere (to 1.3
      parts in ten thousand against a nearest point of its own, on shapes to 1:1000), and a
      recipe within the parser's limits made the solve panic (a rounded box under seven
      scales of a thousandth: a sample too far for numbers), and a foil or a hair cost up to
      1.7 times a plain cut's rate under the one weight. Mended: such a sample has the bound
      for its distance, thin rounded shapes have a weight of their own, and the weights are
      set against the plain primitives' rate and not against a time. **A seventh reviewer
      said merge**, and found the thin weight's line in the wrong place (the solve's steps
      are the same down to a twentieth as thick as long): it is graded by thinness now.
      The rates it could not settle on a busy machine were measured again on a quiet one
      (boxes near an eighth as thick as long ran 4% to 9% over a plain cut, not 75%), and
      the weights were levelled: every case measured runs at or under a plain cut's rate. Two
      limits of the same kind are written down and not mended: inside a rounded shape the
      field is a bound, so a `shell` or a shrinking of one is thinner than asked beside its
      corners; and a column's field is in units of its narrower half size, so `round` and a
      blend's radius reach further along its broader side.
    - **A distance-field node's `rotate` turned its field the wrong way, since the modeller was
      written** (found by that second reviewer, 2026-11-19; PROCEDURAL_MODELLING.md, tier 3).
      Mended, with a test. Seven recipes turn such nodes, four of them Sepulcra props the owner
      approved in M4 (`grave_rock`, `ruined_wall`, `statue_angel`, `statue_mourner`): their
      angles were converted so that each looks as it did, and measured before and after they
      differ by a few triangles in thousands. The asset tests' two pinned hashes moved for it.
      **Looked at in the engine side by side** (2026-11-19: the four props from four sides, in
      the world's light and in clay, before and after; a model that did not take the pictures
      found each pair the same). **Its reviewer found the mend right** (with every other
      modifier, nested, and the eleven conversions exact), and that two nodes of the fidelity
      set should not have been converted: the runestone's grooves and the skeleton's upper arm
      are put back as written, where the mend now shows what the recipe meant. So is the
      skeleton's pelvis, after both ways were built and held against Richer's plate at the
      owner's word ("I'd like you to experiment on both"): as written its wings rise up and
      outward as the hip bones do (pictures in `gallery-full/part4/pelvis/`, checked by a
      model that did not take them).
    - **The form views: built** (2026-11-18; [docs/design/FORM.md](docs/design/FORM.md)):
      `sight_frame` and `sight_orbit` take `form`: `clay`, `normals`, `curvature`, `stripes`.
      Shape alone, with none of the world's light; exact on both adapters. **Look at any form
      in clay and curvature before saying what it is like**: the first look at the figure in
      them found in one pass what sixteen looks under the world's light had not (the plate is
      on the backs too; the arm lies on the shoulder as a separate capsule; the trunk is a box
      with hard vertical edges; an elbow band; a seam where the legs meet the trunk).
      **The studio's sheets take them as passes** (2026-11-19: `"passes": ["colour", "clay",
      "curvature"]`; not reviewed). **`sight_compare` and `studio_lineup` take them too**
      (2026-11-19, later: a mark taken in a form view is diffed in it, so the comparison
      shows a change of shape and nothing else; a line-up in clay keeps its figure and cube;
      not reviewed). **Its reviewer said not to
      merge**: clay's light did not come with the camera when looking down; `gi` views with a
      form drew things that are not there; an inside-out shape looked right, and the
      description promised hard edges in curvature, which cannot show them; and the world's
      frame was 2 to 5% slower on the iGPU for a branch. All mended (the views are behind a
      specialisation bit now, so the world's pipelines hold none of them; clay stains an
      inside-out face red; hard edges are looked for in `normals` and in the form facts).
      **A second reviewer said not to merge the mends**: the first form capture compiled its
      pipelines on the engine thread (440 ms), one scene of the world's was still 2.2% slower
      on the iGPU, and clay stained outlines under an orthographic camera. Mended: the views
      are in shaders of their own (the world's four compiled shaders are byte for byte what
      they were before the feature, and the world's frame times the same: 1.5211 ms against
      1.5208 ms on `cubes_10k`, twelve alternating rounds), their pipelines are built on a
      worker with the capture waiting, and an orthographic camera is told. **A third reviewer
      said not to merge those**: a form pipeline that failed in a later build was counted as
      nothing lost (the next form frame compiled it), a sheet's form tile was framed without
      the reference figure's room, and a waiting form capture held the others. Mended, each a
      test shown to fail on its fault; a frame now only looks a form pipeline up; the sheets
      have a live check in Rust (`form_sheet_check`). **A fourth reviewer said merge**, with
      four small findings, mended (a sheet's silhouette tile framed as its colour tile; the
      live check says what it holds; a failed form set is asked for again).
    - **The form checks: built, but for faceting** (2026-11-18; FORM.md): loose pieces, razor
      edges, shading seams, smeared creases and relief by size, measured from the mesh alone and in
      every asset's facts; `style.toml`'s `[form]` gives limits (only loose pieces are checked
      unless it does). **The first run found a fault in an approved prop**: one of
      `pediment_fallen`'s rubble blocks hung 8 cm over the ground. It is one of the 33 props
      the owner approved at the window in M4, so the recipe was left as approved and the
      fault written into Sepulcra's `style.toml`, until the owner's word (2026-11-19: "Fix
      it please"). **Mended that day**: its three rubble blocks are written out one by one,
      exactly as the array's jitter had placed them (the jitter turns a copy about the
      prop's origin, which is what lifted one), with the one that floated and one that
      hovered 9 mm seated a centimetre into the ground and the third untouched; the
      exemption is gone, and the check holds the prop (before: 1 of 7 pieces loose; after:
      none; pictures before and after in `gallery-full/part4/pediment-fallen/`). **Its
      reviewer said not to merge**: the shape's size was taken from
      every vertex, used or not (one stray vertex hid a loose piece, and one at infinity made
      the check pass on nothing), and a dome on a flat slab read as perfectly smooth; five
      minor findings beside. All mended, each case a test. **A second reviewer said not to
      merge the mends**: faceting left out every edge that turns more than 30 degrees (a
      ten-sided smooth cylinder read 0), a far triangle still voided the loose check, one
      floating piece was never loose, a mesh too large to measure passed. Mended; relief is
      said plainly to be a coarse measure (a turned shape moves a share by up to a quarter).
      **A third reviewer said not to merge those**: faceting, measured over edges shaded as
      one surface, still read 0 on the engine's own coarse cylinders (the modeller hard-shades
      them) and 90 degrees on a smooth-shaded box. **Faceting is taken out** after three
      tries: a mesh alone cannot say what was meant to be round (a box and a four-sided
      cylinder are one mesh). It belongs at build time, from what a recipe says is round
      (segments, subdivisions, a field's resolution against its radii): **not built, and owed**
      (the owner asked for every form check). **A fourth reviewer said not to merge those**:
      one stray vertex with a normal of no length, used by nothing, switched the shading
      measures off, and the checks that limit them passed on nothing; a triangle written
      from another corner moved the small relief by a tenth; vertices no triangle uses were
      all welded before the first look at whether to stop; unreadable triangles passed.
      Mended (shading judged on the vertices in use, and unmeasured shading fails its checks;
      `unread_triangles`). **A fifth reviewer said merge**, with small findings, mended (a
      normal of no finite length is none; a mesh whose faces are all written twice fails
      the crease checks as not measured; triangles with no area fail the loose check).
    - **Shape language: built** (2026-11-19; FORM.md, "Shape language"): how round, square
      or pointed an asset's outline is, in every asset's taste measures; a style may ask for
      one (`[taste] shape_language`), and the `storybook` preset asked for round then (no
      preset does now). With it the
      five items of "form within an agent's reach" are all built. **Its first reviewer said
      not to merge it** (corners counted on a polygon with hard lines between the classes:
      it flipped under small turns), and it was written again as the net turn of a smoothed
      outline within a window. **Its second reviewer said not to merge the rewrite**, with
      three findings that were true: a box rounded by a sixteenth of its size read a fifth
      round at one angle and nine tenths a degree on (**the shape's size was its bounding
      box's longer side, which grows as the shape is turned**: it is the greatest width
      now); a spike read under half pointed (a point counts double now); a disc with one
      slot cut in it failed "round" (only outward turning counts now). It is measured on
      512 pixels, and under 110 nothing is read. A test turns 28 known shapes through a
      quarter turn (steady to a tenth) and sweeps a corner's rounding every three degrees.
      **Its third reviewer said not to merge those mends** (2026-11-19, evening): the second
      review's faults were gone, and the mends had brought two of their own. **A box whose
      corners are cut off flat by a fifteenth of its size or more reads as wholly round**
      (two turns of 45 degrees, each "gentle"), and the check's own advice for a square
      style led there; **a ball with one thin stalk on it reads as pointed** (a balloon's
      string: the double weight of a point). Three reviews, three "do not merge", each
      mend true to the review before: the measure weighs how the outline turns, and a
      person weighs how much of the thing is round, flat or sharp. **So it is made safe
      and not written a fourth time on a guess**: the shares stay in every asset's facts as
      what they are, the check stays only for a style that asks for it by name (its advice
      now true to the measure, the two faults said in it), **no preset asks for it** (the
      `storybook` preset did). **A fourth version is built, at the owner's word** ("2 - 3
      and I don't care if it takes longer": both a fourth silhouette measure and the measure
      from the recipe). It keeps the turning and gives it what the three reviews found it
      lacked: **every point of the outline belongs to a part with a thickness, is judged at
      that thickness and counts by it** (FORM.md, "Shape language"). By the third review's
      own probes its failing cases pass (cut boxes 96% to 99% square, a balloon on a string
      and its like 92% to 100% round), bars however thin are square, and an oval is never
      square; a convention moved with it (a box rounded by a tenth of its side is square,
      and round only from about a quarter). What it cannot say steadily is written down (an
      oval four to six times as long as wide; a body with more than a dozen hairs). **Its
      reviewer said not to merge it** (the fourth review of this measure, the fourth "do
      not merge"): a box whose edges wobble by half a pixel reads 0% square at some angles;
      the joint rule flickers on limbs and necks (a character, a bottle, an axe swing by a
      third to a half as they turn); the bands swing by a half on a plank; the advice for a
      round style leads into a failure; long thin comb teeth read as points (FORM.md, "Its
      fourth review"). **A fifth version mends them** (2026-11-20, by an agent that did not
      write the fourth; FORM.md, "Its fifth version"): a side is a stretch of the smoothed
      outline that runs straight; a part is as thick as the thickness about a point once
      it has levelled off, and joints are where the outline turns inward; each part is
      smoothed at its own thickness; the advice texts are tried by a test; about 150 shapes
      are held every nine degrees, and every degree in an ignored run. By its own account:
      a wobbling box is 95% to 100% square at every angle, the character leads round in
      every mask, the bottles lead square. **Its limits, as its author states them:** a
      part under six pixels thick still reads as a point; a thin plank in the rounding band
      swings by a third to two thirds; a dagger, a tombstone and a 4 to 1 oval sit on a
      line and flip; the median step is held by no test; the worst case costs twelve times
      a disc. **Its reviewer said not to merge it** (the fifth review, the fifth "do not
      merge"; FORM.md, "Its fifth review"): a coiled shape takes ten seconds to read (the
      search for a part's level thickness is quadratic; the fourth version took 33 ms);
      a lens, a leaf and a teardrop read a third to a half square (the fourth read them
      right); an apple's stalk of 9 to 11 pixels flickers; the round advice fails on a
      thin plank; five of its rules are held by no test; under 384 pixels an oval reads
      square. **A sixth version mends most of it, under a changed way of working**
      (2026-11-20, by an agent that wrote none of the five before; merged; FORM.md, "Its
      sixth version"). What changed in how it is held, since five reviews each found
      shapes the author had not tried: a set of 103 common assets was written down with
      the lead a person would give each **before** the measure was run on them, and the
      measure states its rate on it; every threshold is free of the size the shape is
      drawn at, or is a stated floor of the pixel grid; every loop counts its steps, and
      a test holds the count; a rule no test needs was taken out; every earlier
      reviewer's probe is a permanent test. By its author's account: **it leads as a
      person would on 90 of the 103 in every mask (87%; the fifth version 89)**; its cost
      is linear (a coil of thin wire 5 times a disc, where it was 300 times; the worst
      found, a comb of one-pixel teeth, 15 times); a leaf and a teardrop read round; a
      stalk no longer flickers; thin limbs read; nothing under 192 pixels across is read
      (it was 110), and from there a shape reads the same at four sizes. **What it still
      gets wrong, named in FORM.md and pinned by tests:** thirteen of the common assets (a
      sword with a round guard, a cumulus cloud, a fish, a cat, a bell, a cauldron, a
      castle tower, an aeroplane and five more); shapes that swing with the angle (a T, a
      star of sixteen shallow points, a lens with tips of 90 degrees, a notched disc,
      which was steady before); a body with sixteen hairs is not read at all. **Its
      reviewer said not to merge it** (the sixth review, the sixth "do not merge", held to
      the bar at the top of this page; FORM.md, "Its sixth review"). It is better held
      than the fifth and, as a measure, **no better on assets it was not tuned on: 42 of
      59 common assets of the reviewer's own lead as a person would (71%), the same as
      the fifth version scores; the author's 87% holds only on the author's set.** Ten
      of 32 rules are held by no default test (the default sweep was made coarser in the
      last commit and the seeded faults not run again), so its central promise was not
      kept. **Its advice leads into failures**: a pedestal, a bookshelf with a cornice, a
      box with an overhanging slab read three quarters pointed, because an overhang
      shorter than six times its thickness is judged at the body's thickness and its two
      square corners become one point; about seven of the reviewer's misread assets share
      that one cause. A staircase and a comb of 16-pixel teeth swing inside what the
      document calls steady, and size still moves a few assets. **A seventh version is
      being made for those causes only** (the overhang; every rule held by a default
      test; the document true), with both corpora joined (162 assets) and the rate
      stated on the half it was not tuned on. **It is built, by two agents** (2026-11-20,
      merged; FORM.md, "Its seventh version"): the first wrote the rule (two square
      corners of an overhang are two corners: `apart`) and then lost its numbers to two
      seed loops that raced over one worktree; a second, in a clean worktree, made every
      table again one run at a time and finished it. **By its clean tables: of the
      author's 103 common assets 91 lead as a person would in every mask (90 before); of
      the sixth review's 59, 45 (42 before); of forty more, written with their leads
      before any reading, 38** (the misread: a hamburger and a teapot; those forty are
      easier than the review's 59, and the document says so). Overhang slabs, a
      pedestal, a cornice, a ledge, a pillar and the combs moved toward square; a
      watchtower, a lighthouse and a castle tower lead square where they led pointed.
      **What got worse, named and held as it reads, not mended:** a cauldron that was
      steadily (wrongly) pointed now flips between round, square and pointed as it
      turns; a dog with tapered legs, a club and a pig swing more; a slab 0.04 thick
      overhanging 0.08 flips in 28 of 360 masks. **Every rule was seeded away, one at a
      time, 43 in all**: seven were caught by nothing; six have a test now (each held by
      the reading it moves most, with tight bounds) and one, which changed no reading
      of 548 shapes, was taken out. The default run takes 108 s of test time. **Its
      seventh review is queued.** Claude recommended that the seventh be the
      last round that chases the reading; **the owner's word (2026-11-20): "Rounds
      continue."** So it is mended and reviewed until a reviewer says merge. Sepulcra is
      not counted again by it. No preset asks for it, and
      the check exists only for a style that asks by name. Sepulcra's recipes
      by the fourth version: 29 lead pointed, 14 round, 13 square. **The measure from the recipe is built too** (the modeller records
      each named shape's own outlines and its surface; the studio reads them by the same
      measure, weighed by surface: `built_of` in `studio_check`, with the shapes named). By
      it Sepulcra is 42 square, 11 round, 1 pointed, and the two readings agree on 20 props
      of 56: they are built of boxes and topped with points. **So the silhouettes answer
      the check unless a style says `shape_by = "recipe"`**, the other reading is said
      beside the answer, and the fix names the recipe's largest shapes to change. **Its
      reviewer said not to merge it either** (2026-11-20): the record is wrong for a
      boolean operand's own operations, for includes (paths collide and a terrain's surface
      is credited to a box), for scatters and for intersections; an outline too thin to
      read is dropped without a word (a pole reads 100% round); a measured human figure
      reads 98% square (FORM.md, "Its first review"). **An agent that did not write it has
      mended all of it** (2026-11-20; FORM.md, "What was mended"): a record's surface is
      now that shape's own surface in the finished model, and what no record speaks for is
      the rest. A boolean says exactly which operand each face of its result came from; a
      sculpt's primitives are weighed by the triangles their field made; an include's
      records carry its path; a scatter records what it placed; an outline is read at six
      to one at most, so a pole and a coin read as a can does; a column's outline has its
      caps, and the measured figure reads round. By its own account nineteen faults seeded
      back were each caught, Sepulcra's counts did not move, and reading costs 9 to 243 ms
      an asset. **Their reviewer said not to merge them** (2026-11-20; FORM.md, "Its
      second review"): an operation that is not the same in every direction (a scale by a
      vector, a taper, a bend) moves surface from one record to another, since all records
      under it are scaled by one ratio (a flattened box and ball read 72% square where the
      model is 59% round); and a long outline with a point in its middle is pressed flat
      at both ends (a spear's shaft and a sword's blade read square). Smaller: a recipe of
      52 sculpts that built before is refused for work. What it found sound: no mesh
      changed, booleans, includes and scatters. **A third agent has mended them**
      (2026-11-20, merged; FORM.md, "What was mended, second round"): nothing is scaled by
      a ratio any more. **Every triangle knows which record it was made as** (one number a
      triangle, kept through merges, mirrors, welds, subdivisions, copies and booleans,
      and absent where nothing asks), and a record's surface is summed from its own
      triangles in the finished model, once, at the end. A long outline is turned to its
      long axis and loses length only where its two sides run straight and level, both
      ends kept as they are. The record never refuses a build (its asking has a limit of
      its own, and what is past it goes to the rest). A test holds each record against
      the same shape built alone, for 28 recipes from a fixed sequence, and every cap is
      held by a test that fails when it moves. By its own account every fault seeded back
      was caught, four of them only after it added a test; no mesh changed; Sepulcra's
      counts did not move (42 square, 11 round, 1 pointed, 2 unread). **Its limits, as its
      author states them:** inside one boolean operand that holds several shapes, pieces
      on one plane go to the first of them; a bevel's strips and a cut's walls belong to
      no record; a long taper's middle gets steeper when shortened; a crescent and a
      strongly squared oval past 8 to 1 read differently at the two picture sizes; the
      reading of Sepulcra's slowest asset went from 223 to 309 ms, unexplained on a busy
      machine. **Its reviewer said merge** (2026-11-20; FORM.md, "Its third review"): the
      first "merge" either shape measure has had. It held the tie against a truth of its
      own (78 random trees of booleans with every operation, each record exact; 78 more
      recipes bit for bit the same built twice), showed that no mesh changed (88 recipes
      hash the same with the record switched off), and reproduced Sepulcra's counts. It
      found one rule no test holds (the snap of five degrees to a side: small in effect),
      that a long rod with wobbling sides reads round when pressed (57% to 66% round at
      30 to 1 where it is square at its own length; nothing of Sepulcra's), and two tests
      weaker than they say. **Those three were mended by the agent that mended faceting**
      (below: "Faceting, from what a recipe names round"); that change is in the faceting
      review's hands.
    - **Where its verification stands** (2026-11-19, night): the full gate passed on
      `bec48409` (everything of part 4 up to the form views in a before and after and in
      the line-up: 3,298 tests, the repeats, the slow-worker run, the speed budgets, clippy
      for both targets, both builds), and seven live checks on it (window, sight, terrain,
      GI, studio, procgen, `form_sheet_check`); the same had passed on `ea95a90d`,
      `a80b3cf4` and `466e262b` before. The fourth shape-language measure and the measure
      from the recipe are committed after it (`6e9c490b`, `5781cc53`) and wait for a gate;
      each was reviewed and neither is to be merged as it stands. **(2026-11-21: the full gate passed on `2da88f08`, the three lines merged: see "By hand only, and lean" above.)**
      **Owed:** the mends of both shape-language measures and their reviews; and reviews,
      by models that did not write them, of faceting from the recipe, the light report's
      mends and the levelled weights (the two reviewers started for them were stopped by
      an interrupt; at the owner's word of 2026-11-20 two fresh ones are running). Nothing
      of part 4 is pushed.
    - **The shape library: being built** (2026-11-19, at the owner's word above; builders
      on Opus, a fresh one a stage, in a worktree of their own, branch `m6-formae`; the
      brief and each stage's notes are in `.swarmnotes/m6/part4/formae/` on this machine).
      A crate `specula-formae`: named shapes as a table, each described once as its exact
      pieces (lines, arcs, curves), from which the count before building, the build, the
      measures and the error at a detail are all derived. **Stage 1a, the plane figures:
      built** (`c7b28461`: 65 plane figures, 12 curves, 67 aliases). **Claude's review of it
      found 27 faults** with a test that draws all of a shape's parameters together (the
      builder's tests moved one at a time): builds the library's own check refused, two
      bands that crossed themselves at a coarse detail, a closed-form length that lost
      digits. **A fresh agent investigated and mended them** (`859be3c5`: every build is
      checked, and is a well-made shape or a refusal as data with its numbers and a detail
      that holds; the test is the crate's now). **Stage 1b, the solids: built** (2026-11-20,
      `fe382c13`: 82 solids, flat and curved, 79 aliases, and three operators that make a
      prism, a pyramid or a turned solid of any one-ring plane figure). **Claude's review
      of it found five faults**, again by drawing the parameters at their corners together,
      and at odd details: a long or flat superellipsoid builds a mesh that is not the shape
      (a needle of 10 km came out 8 m long, its error said small); a turned figure's closed
      volume loses its digits when the section is thin and far from the axis (up to a
      thousandth); on strongly stretched forms a corner's normal points behind its own
      face; one form is marked flat that is curved; and the crate's tests add twelve
      minutes to the gate. **A fresh agent investigated and mended them** (`028b895e`): the
      superellipsoid, the ellipsoid and the elliptic cylinder are a profile turned on a
      ring, cut so that the axis points are samples at every detail, with a proof in place
      of the crossing search and an error that is a bound; a turned figure's volume is
      Pappus's from the section's own measures; a normal behind its face is proved
      impossible for solids of revolution and refused as data elsewhere; the tests' default
      run is under two minutes, the full runs marked and listed. It also found a fault of
      stage 1a (edges nearer each other than the floor passed as well made; refused now).
      **Claude ran its own probe again, unchanged and wider: the mends hold, and one small
      fault is left** (a very shallow lens built two parts in a thousand million wider
      than its radius), which is the next builder's first job. **Stage 1c, 2.5D: built**
      (2026-11-20, `19e4be0a`). The lens was a rounding fault of arcs with far centres
      (every sample is placed from an arc's exact ends now). Built: a plane figure raised
      five ways (`slab`, `bevelled`, `pillow`, `stepped`, `relief`), holes included, with
      caps proved to tile their region once; a solid drawn flat in eight named views or
      any parallel one, hidden surfaces removed (`draw`); a solid cut by a plane or into
      layers (`slice`, `layers`). **Claude's review held all of it with checks of its own**
      (8,289 raised builds; 6,268 drawings held at 492,756 points against a ray cast; 7,096
      cuts held at 172,379 points against a parity; its probe's first run had 918 faults
      that were all the probe's own, corrected and run again), **and found two small
      faults**: a slab of a needle triangle is refused for an inset a slab does not have,
      and one refusal names an inset as holding that does not. They are the next builder's
      first job. **Stage 2, the modeller takes the library: built** (2026-11-20,
      `0bd6d900`, with both faults mended first: a slab needs no miter; a miter keeps its
      digits at a needle's tip; an inset is named as holding only after it was built). A
      recipe can say an outline by a form's name
      (`"outline": {"form": "heart", "args": {"width": 1}, "detail": 64}`), a solid by
      name (`{"op": "form", "form": "icosahedron", "args": {"edge": 0.5}}`) and a plane
      figure raised (`{"op": "form", "form": "annulus", "raise": {"as": "slab",
      "thickness": 0.1}}`), every number an expression if wanted, every word and key
      checked against the library's table, and what `f32` cannot hold refused as data.
      **Claude's review held it against the library's own builds** (2,047 solids, 1,586
      raised figures, 846 extruded outlines: each closed, the library's volume, where the
      library builds it, the same twice) **and found one fault**: an outline by name
      smaller than the modeller's 10 µm weld extrudes into a model that is not closed
      and is accepted (a semicircle of 0.1 mm; 10 of 856). The modeller's own outlines
      have always done the same, which is why nothing caught it. Also standing: the
      crate's default tests run over their time; a form's work weight is a guess; a
      solid's record of what it is built of is its hull (a torus reads as a disc).
      Those are the next builder's first jobs. **Stage 3, the engine's side: built**
      (2026-11-20, `7b8c710e`): a `shape2d` item by a form's name (a plane figure or a
      curve; a solid drawn in a named view, each face shaded; a solid cut into layers),
      saved and hashed as its name and numbers; two read-only tools, `formae_list` (the
      catalogue, with the measured figure) and `formae_get` (one form: parameters,
      measures, anchors, snippets to paste), served on the caller's thread;
      `docs/design/FORMAE.md` with a table of every form held by a test. The outline
      fault is mended (an outline by name is built closed or refused), and a cost fault
      it found on the way (a spiral's own check took 65 s; 0.3 s now). **Claude's review
      drove it from a shell as an agent would**: every one of the 65 plane figures, 82
      solids and 12 curves spawns in the 2D world by name and is pictured
      (`gallery-full/part4/formae/`, with notes; the picture check by another model
      holds for the figures and the curves and says the solids' sheet is too small to
      judge each drawing: a large picture pass is owed at the library's end); its three
      earlier probes hold on the new code. **It found**: the library's full run fails on
      one stepped trapezoid (a closed area and a build 1.4 parts in ten million apart)
      and takes 800 s where it took 18; the whole catalogue is 39 KB from a shell, too
      much for a first look; and, not this library's, **an engine test that fails on a
      busy machine** (`a_stalls_event_carries_the_threads_own_time`: it asserts that a
      thread which spun for 40 ms of wall time worked, and under load the thread was
      given 16 ms of 81). All are the next builder's first jobs. **Stage 3b, the path by
      which an agent finds the library cheaply: built** (2026-11-20, `18151028`). The
      three faults first: the stepped raise's closed area kept only a millionth of
      its digits at a corner turning by nearly a half turn (another formula there);
      the full runs' time was the cutting of concave faces by a clipper that looked
      at every corner for every ear, and a grid sized over a whole 28 km plate for a
      0.1 mm band (the full runs take 73 s where one took 803); a refusal names its
      unknown field; the engine's load-dependent test spins on the thread's own
      clock. Then the path: **`formae_list` with nothing asked answers every name, a
      line a family, in about 3 KB** (seeing every row took 39 KB), rows on request;
      `formae_get` is about 1 KB with snippets first; one line pointing at it in a
      new project's `notes/brief.md` and `notes/how.md`, in `model_build`'s
      description and the modelling family's catalog line; a wrong shape name in a
      recipe answers with the library's nearest. **Claude's review**: its three
      probes hold on the new code, and a running engine answers as said from a shell
      (`.swarmnotes/m6/part4/formae/review-3b.md`). **The comparison by cold agents
      is written and not run** (`evals/leverage-props/`: a kit of four pickups and a
      dozen props): the harness's arms were in its code, and a builder is making
      them data (`m6-formae-harness`). Claude runs it in three arms: an engine
      without the library; the library found by the engine's pointers alone; the
      library named in the brief. **The harness is done** (`4deccc36`, branch `m6-formae-harness`:
      `examen leverage --data FOLDER`, arms as data, a report against a named baseline, a
      `prompt` command that prints what each builder is told and runs nothing); the two
      engines are built (`C:/sf-base` without the library, `C:/sf-harness` with it), and
      **the comparison is held in the queue** under the owner's one-or-two rule, the
      small job first. **Stage 5 is cut in two. 5a, every form's distance field in the
      library's own crate: built** (2026-11-20, `ab17003a`; `field::of`, `of_solid`,
      `plane`; each field says whether it is exact or a bound on each side, the solid it
      is the field of, its box and its cost by count): plane figures from their exact
      lines and arcs; slabs and prisms exactly; reliefs; solids of revolution exactly;
      part turns and stretched turns as bounds; the flat-faced convex solids by their
      nearest face, edge or corner; the rest by the nearest triangle of their build,
      with the sign by winding; curves and two oversized sweeps refused as data.
      **Claude's review, by a probe of its own** (seven checks from a build's points and
      faces alone): 1,554 fields with no fault, and the probe shown to fail on a seeded
      one (`.swarmnotes/m6/part4/formae/review-5a.md`). What the next builder must
      know: the stage changed the faceting record's interface for forms (a growth law
      of its own), which the working branch's later faceting round will meet at the
      next merge; and a field of a build costs up to ten thousand pieces a sample, so
      5b must decide what a sculpt may hold. **5b, the node in the sculpt tree, waits
      for the review of the modeller's box** (running). Then further families (stage
      4).
      Stage 3 is the engine's 2D item with two read-only tools and
      `docs/design/FORMAE.md`; then further families. Each stage is reviewed by Claude, who
      did not write it; the whole is pictured in the engine and gated before it is merged.
      **Merged into the working branch on 2026-11-21** (stages 1a to 5a, with the fixes of `m6-usus`; the full gate passed on `2da88f08`); the orientation builder's stopped work is still uncommitted in `C:/sf-formae`.
    - **Faceting, from what a recipe names round: built** (2026-11-19, evening; FORM.md,
      "Faceting, from what the recipe names round"). The modeller records, for every shape
      a recipe names round (cylinder, cone, sphere, torus, capsule, lathe, a sculpt), the
      turn between its neighbouring faces and its radius; an extruded outline of ten sides
      is a prism and says nothing. Every asset's facts have the coarsest turn whose facets
      show at the asset's size, and a style may limit it (`[form] max_facet_deg`: the check
      `faceting`). With it **every form check the owner asked for is built**. Sepulcra's
      props are faceted on purpose (the median 90 degrees a face, rings of three sides):
      its style gives no limit. **Its reviewer said not to merge it** (2026-11-20; FORM.md,
      "Its first review"): what each shape records is right, and what is done with it is
      not. The radius is the recipe's and the size the built model's, so the same mesh
      passes or fails by how its recipe wrote it (a scale, an include, a taper); a sculpt
      speaks by its tightest radius alone, so a bead of 2 mm hides a coarse ball; a shape
      nobody sees fails; the verdict moves as the asset is turned; the capsule's advice
      names the wrong number; five rules are held by no test. The reviewer was refused the
      permission to seed faults in its worktree (the brief both forbade changing tracked
      files and asked for seeded faults: the lead's mistake), so its "no test holds it"
      findings were by reading. **A fresh agent has mended all of it** (2026-11-20, merged;
      FORM.md, "What was mended" under the faceting section; new module `facet.rs`): **how
      far a facet stands in is measured in the finished model.** Every round shape's
      triangles are known there (the recipe record's tie), every operation's linear map is
      carried to it (turns, scales, mirrors, each copy of an array), and at the end each
      shape is measured: exactly for moves, turns and even scales, exactly on the ellipse
      for a ring under any stretch, face by face for a sphere. A shape tapered, twisted or
      bent is said to be **not measured**, and the check fails saying so; it never gives
      a number that is false. A sculpt speaks for each of its primitives that has surface;
      a shape with no triangle of its own says nothing; the asset's size is its greatest
      width; the advice names the count that made the turn and how many would hold the
      limit. By its own account every seeded fault was caught, and no mesh changed.
      **What it found on the way:** a sphere's faces stand in three to four times further
      than the old figure said. Sepulcra by it: 41 recipes name something round, 39 (it
      was 36) show a round shape turning more than 20 degrees, four of them newly (their
      coarsest is a sphere stretched unevenly), which leaves one of the old 36 that no
      longer shows and that its author did not find. **What it cannot know:** whether a
      whole shape is hidden inside another part (allow such an asset by name). **Its
      reviewer said not to merge it** (2026-11-20; FORM.md, "Its second review"), on a
      truth of its own over 400 random chains of operations: spheres and rings whose
      axis stays square to them are exact, and **a ring leant over, or turned by an odd
      angle and then scaled unevenly, is measured wrongly and still called measured**
      (up to three times the true stand-in; a leant cylinder passes a limit it breaks);
      and the sphere's advice names too few subdivisions (it takes each to halve the
      turn; they do not). None of Sepulcra's props has such a ring. The prop that
      stopped showing is `grave_bell`, rightly: its facets are nine tenths of a pixel at
      the size the studio reads. **A third agent has mended it** (2026-11-20, merged;
      FORM.md, "What was mended, second round" under the faceting section): **a ring is
      measured face by face round its axis**, each band of faces rebuilt from the
      profile read off the built mesh, its normals carried by the map's inverse
      transpose, so a lean or an uneven scale after a turn is exact, and so are cones,
      flared cylinders, lathes with a slope and a torus round its axis. **Advice is
      measured before it is given**: a count is named only after the shape was measured
      again at that count under its own maps, or the advice says that none holds. The
      reviewer's kind of truth is a permanent test now (`tests/facet_truth.rs`: 400
      random chains, the maps carried and the mesh measured by code that calls nothing
      of what it checks): by the author's run every kind's stand-in is within 0.12% of
      the mesh and every turn within 0.003°. Also: every shape not measured is said in
      the first answer; the greatest width is exact (a search of pairs after the
      sweeps); the kept records can no longer drop the answer (they could: 70 leant
      discs). **A side effect to know:** a sloped band turns less than a wall, so
      Sepulcra's four-sided cones read 87° to 89° where they read 90°, and its median
      is 87.5°; no verdict at 20° moved. A sculpt's figure is said to be an estimate
      (its mesh turns 1.06 to 1.5 times it). **Its reviewer found the measure of a ring
      sound and said not to merge for one finding in the advice** (2026-11-20; FORM.md,
      "Its third review"): by a truth of its own over 160 chains the record agrees to two
      parts in a hundred thousand; the truth test shares no code with what it checks and
      fails for each of five seeded faults; the 39 capsules the second review's probe
      still flagged were that probe's mistake. What it found: **the fix can name a count
      the build then refuses** (it does not know the limit on a part's triangles: 162
      segments named for a lathe that may have 98); a sloped band is held to the turn
      between its faces, which is less than what its rim shows from above (**Claude's
      decision: a ring is held to the greater of the two**); a weld that merges a ring's
      own points is not seen; past 512 shapes round ones are dropped unsaid. **A fresh
      agent mended those** (2026-11-20, merged; FORM.md, "What was mended, third round"):
      **advice names only a count that builds**: every round shape records the most its
      count can be before a limit the build holds would refuse it (a part's triangles,
      the model's, every later copy, mirror, subdivision or scatter, the recipe's
      budget), and the search stops there, saying which limit when nothing up to it
      holds (an estimate through a boolean and for a sculpt, and said so). **A ring is
      held to the greater of its faces' turn and its widest rim's turn seen down its
      axis**, and the words say which. A weld that merges a ring's own points, and
      shapes past the records, are said as not measured; the advice's work has one
      bound for the whole check. By its own account every seeded fault was caught (one
      only after it added a test), no mesh changed, and Sepulcra's four-sided cones read
      90° again by their rims (the median is 90°; no verdict at 20° moved; one at 45°
      did, `urn_toppled`). One of its tests takes about 90 s in a debug build. **Its
      reviewer said not to merge it** (2026-11-20; FORM.md, "Its fourth review"): the
      rim and the ring hold against a truth of its own, the most a count can be is
      exact under every limit on triangles it tried, and **the fix can still name a
      count the build refuses, for work**: the build's work limit is not among the
      limits held, and work grows with the count (a lathe with a 512-pixel texture
      and two far levels is told 108 segments and refused at 108). None of Sepulcra's
      props is such a recipe. And three of its rules (the budget, the model's room, a
      scatter's copies) are held by no default test. **A fresh agent mended
      those** (2026-11-20, merged; FORM.md, "What was mended, fourth round"). **The
      most a count can be now holds the build's work limit too**: it read where every
      unit of work is charged and how each grows with one round shape's count
      (operations on a piece, paint, assembly, each far level's simplification, the
      collider, a far level's coarse rebuild; texture baking does not grow), and
      bounds the work at another count by an inequality a test holds on 150 drawn
      recipes (every count named builds; the bound is 1.12 times the real work at the
      median and 1.96 at worst). The review's textured lathe is told 82 and builds
      there. **The bound is low on purpose**: the most said is 10% to 26% under the
      most that builds, so a fix may say "none holds" a little early and never names
      a count that is refused. Still an estimate, and said so: a sculpt's resolution,
      a shape inside a boolean, and a recipe with far levels and a boolean, sculpt or
      generator (53 of 54 drawn estimates build; one sculpt was 2% over a part's
      limit). The three untested rules each have a row now, shown to fail on its
      seeded fault. Two counts on one piece each build at their most alone and not
      together: the fix says "it builds with every other count as it is now".
      Sepulcra's counts did not move. **Its review is queued. Give no style a
      `max_facet_deg` until a reviewer says merge.** The recipe measure's three small findings were mended with it (the
      snap held by a test; the wobbling rod's limit stated and held: up to 1.8% of the
      width a long rod is cut and reads square, past it it is pressed and reads rounder;
      the two weak tests made exact).
      **The shape check's safe state, reviewed with it, holds**: no preset asks for a
      shape, nothing else writes the setting, and a style that does not name the check is
      never failed by it. One small finding: a style that asks, where neither the outline
      nor the recipe could be read, gets no finding at all and not a "not measured".
    - **The light report: built** (2026-11-19; [docs/design/LIGHT.md](docs/design/LIGHT.md)):
      `perf_light` draws a view offscreen as the world has it and with each light feature
      that is on left out (the sun's shadows, ambient occlusion, bloom, anti-aliasing, fog,
      the sky, grading, baked GI, the point lights), in alternating rounds, and answers what
      each costs by the adapter's own timestamps, whether it is told from the noise, whether
      the view holds a budget and what to give up when it does not; and what the engine's
      light has and has not, whatever the machine. It changes nothing and writes nothing.
      **The engine has no quality preset to pick for a machine it has never seen: it
      measures, and whoever builds the game decides.** On this laptop's
      integrated GPU Sepulcra's scene takes 2.6 ms at 720p and 5.6 at 1080p, nine tenths of
      it light and post (bloom, the sky and ambient occlusion the dearest); from a debug
      build the discrete GPU's times wandered and the report said no cost was told from the
      noise, which is the answer wanted there. **Its first reviewer said not to merge it**:
      the advice for a budget stopped at the first noisy feature and could say nothing
      would help when a cheaper one would; and every measuring render copied its whole
      image back on the engine thread for nothing (stalls at large sizes). Mended, with
      five smaller findings (at least five frames and nine unless given, with a noise rule
      that widens for fewer; grading counted only when it draws; a loading view waited
      for; `include_ui`; a job near its call's end answers with what it has). **A second
      reviewer was given the mends and stopped early** (2026-11-20; LIGHT.md, "Its second
      review, which stopped early"): it was refused the permission for a temporary counter
      in a tracked file of its own worktree, and stopped as its brief told it to, before
      it had run the engine. By reading it found one major fault (the wait for a loading
      view asks freshly at every step, so in 2D it can keep itself waiting the whole ten
      seconds, and it reads file times on the engine thread), two small ones, and by
      simulation that the noise rule calls a costless feature a cost up to one time in
      eleven on a machine that is busy by turns. Its provisional verdict is not to merge.
      The rounded shape's levelled weights, given to the same reviewer, were not looked
      at; a fresh reviewer took them (below). **A fresh agent then reproduced the light
      report's findings in a running engine and mended them** (2026-11-20; LIGHT.md, "What
      was mended, second round"). What it saw: the wait kept a view with a just-written
      sprite waiting about two seconds, not ten, on both adapters; only 2D textures renew
      their own wait. Now there is one way to wait, shared with `sight_frame`; a cut-short
      answer says it is partial and gives no advice from too few rounds; a measuring
      render copies nothing on the graphics card either; and **the noise rule reads each
      cost from the difference of two frames of the same round**, with every second round
      drawn backwards, and says when the machine was too busy to advise. By its own
      simulation a costless feature is called a cost under 1% of the time where it was up
      to 12%; **what it gave up for that: on a machine busy in short bursts a real cost of
      a twentieth of the frame is told only a fifth to a third of the time**, and then the
      answer says the machine was not steady and advises nothing. **Its reviewer said not
      to merge, for one missing test** (2026-11-20; LIGHT.md, "Its third review"), and
      that with it it would say merge: in every run, on both adapters, quiet and beside a
      second engine, the tool told every real cost, never advised from a busy run, and
      left `sight_frame` byte for byte as it was. What it found: the wait's giving way to
      the call's time is held by no test; a load that keeps step with the rounds under
      the line for a late frame would make a third of costless features look like costs
      (simulated; no real source of one found); a merely uneven machine is called busy
      and told another program was running; a few sentences. **A fresh agent mended
      those** (2026-11-20, merged; LIGHT.md, "What was mended, third round"), and went
      further than asked in two places, so a short review by another model is running
      on that change: **every place of a round is drawn in an order that changes from
      pair to pair by a fixed sequence** (the middle alone, which Claude had asked for,
      made a load in step with the rounds worse by the author's table; with all shuffled
      such a load makes 1% to 4% of costless features look like costs where it was a
      third), and **the job waits while its render is on the graphics card** (it had been
      asking to be stepped again, spinning for up to 12 ms of every pass; with a window
      at most one render now lands a pass). Also: the missing test; the late line held by
      a default test; true words for uneven frames; a 2D picture that failed to load is
      warned of; a session closing while the job waits, and a model still building, each
      a test. The timeline's preview job has the same spin and was left as it is. **That
      short review said not to merge, for one finding** (2026-11-20; LIGHT.md, "Its
      fourth review"): **with a window held to 20 frames a second a report takes 3.7
      times as long as before** (4 s where it took 1.1 to 1.6), because a waiting job is
      looked at once a frame and so one render lands a frame, where the spin landed nearly
      four. At 60 frames a second and headless there is no slowdown, and the window keeps
      its rate either way. Everything else held (the orders' table by the reviewer's own
      simulation; nothing carried from one render to the next in 2,300 raw frames an
      adapter; costs as the third review's; every seeded fault caught). **A fresh agent
      mended it** (2026-11-20, merged; LIGHT.md, "What was mended, fourth round"): while a
      step job has a render on the graphics card, the window's own wait between frames
      wakes about every millisecond to look at it (`Schedule::serve_with`, `StepJob::on_gpu`),
      sleeping between looks, starting a look only when it fits before the frame's
      deadline, and making no extra wake when nothing waits; held by tests on a simulated
      clock that count looks. By its own runs with a window at 20 frames a second a
      report takes 0.6 to 1.5 s where the round before took 4.0 (the old spin: 1.1 to
      1.6), the window keeping its rate; at the display's own rate on a busy machine no
      look fits the one-millisecond wait and a report lands one render a frame as before.
      The timeline's preview job waits the same way now (its previews byte for byte the
      same). **Its short review said not to merge it** (2026-11-20; LIGHT.md, "Its fifth
      review"): the mechanism works (a report of 80 renders in 1.1 s with a window at 20
      frames a second and eight agents calling, neither starving the other; nothing
      changed when no job waits), and **two of its rules are held by no test** (a pulse
      started past the frame's deadline, and the report's own job saying it has a
      render on the card: each seeded away, every test passes), and "frames are no
      later for it" is false in the author's own simulation when renders are slow and
      a landing costly (3 to 7 late frames of 240 at 60 Hz; the estimate of a pulse's
      cost decays between landings). One of its runs had agents' calls fall to 27 a
      second after a report, on a busy machine, not repeated and not explained. **A
      fresh agent mended those** (2026-11-20, merged; LIGHT.md, "What was mended, fifth
      round"). A pulse is charged what a landing costs and starts only if that fits
      before the deadline; the estimate of a landing is kept apart from a look's and
      does not decay with time; after a wait that pulsed, the frame's own pump leaves
      the pulsed jobs alone. The reviewer's table is a permanent test of twelve rows:
      with pulses no more frames are late than with the frame's pump alone, in every
      row (100 ms renders landing in 6 ms at 20 frames a second: 34 late of 69 with
      the pump alone, none of 80 with pulses). **The window loop's glue is out of the
      loop** (`schedule::Window`, `serve_frame`, `frame_pump`: the simulation runs the
      loop's own code), and **a live check in Rust holds it in a running engine**
      (`light_window_check`: with a window at 20 frames a second, 80 renders over 21
      frames on the integrated adapter and over 32 on the discrete, zero validation
      messages; with the report's job made to say it has no render on the card, it
      fails). A real landing costs 0.3 to 1.1 ms (the report, the preview; the most
      seen 2.2 ms), so the review's 4 to 10 ms is a whole pump on a contended card,
      not a landing. **Two limits, as its author states them:** a landing dearer than
      the recent ones can still end past the deadline by the excess; where a landing
      cannot fit the wait at all, no pulse runs and a report lands one render a frame.
      **The run that fell to 27 calls a second was not reproduced** in six rounds, two
      of them beside a second engine on the same card; its cause is a hypothesis read
      from the code (a gap of over 100 ms between presents is taken as a stall and the
      next wait drops to a millisecond) and is unproved. **Its review is queued.** The
      window check is owed with the live checks, since the window's loop changed.
      **A guard had been failing on the working branch since the third round's
      merge** (`reply_wait_guard`: a test of the report's peeked at a reply where it
      should wait; Claude had run a chosen few of the engine's 33 integration tests on
      that merge and not all). It is mended in this round, and every engine merge now
      runs all of them.
    - **The rounded shape's levelled weights: reviewed, not to merge** (2026-11-20;
      PROCEDURAL_MODELLING.md, tier 3, "An eighth"). By counting the solve's steps in real
      builds: a large thin rounded cutter set a metre past the corner of what it cuts
      costs four times its charge (a 100 m sheet subtracted from a 2 m box, cutting
      nothing; four to seven times by a busy machine's clock), so **for such a recipe the
      work limit does not bound the build's time**; at roundnesses the levelling did not
      try, thin shapes run 1.2 to 1.6 times the plain rate; two sentences of the document
      are false; nothing holds the levelling by a test. No recipe in the repository uses
      `roundness`. **A fresh agent found the cause and mended it** (2026-11-20, merged;
      PROCEDURAL_MODELLING.md, "What was mended after it"). The cause: beside a thin
      sheet's rim the solve started from how far the shape reaches along the face's
      normal, millions of times short of how far it reaches along the true one, and
      never recovered. It now starts at the point of the surface that reaches furthest
      along a guessed normal, which is the answer itself for any sample on that point's
      normal. **And a build is now charged for what its solve does**: the weight covers
      17 powers a sample, and powers past that are charged as the mesh is made, so no
      recipe can take more than 1.25 times the calibrated case's powers for a unit of
      work, whatever its shape. The thinness grading is gone (one weight). By its own
      count the review's worst case went from 4.1 times its charge to within the bound,
      and the worst of 1,188 builds is 1.14 times. A recipe whose samples take more than
      17 powers on average is charged more than before and may be refused where it
      built. **Its reviewer said not to merge it** (2026-11-20; PROCEDURAL_MODELLING.md,
      "A ninth"), and **the mend is on this branch with a fault of its own: just past a
      thin face, beside its rim, the field falls up to 56 times short of the distance
      and steps** (the new start guesses the normal along the thin axis there: the
      eighth review's failure turned round). And the work limit still does not bound a
      build under deeply nested unions (the mesher's pruning evaluates a subtree again
      at each level and is charged once: 6 times the calibrated powers at 120 levels).
      **Until a reviewer says merge: do not give `roundness` to a shape that is thin
      along one axis.** No recipe in the repository uses `roundness`. **A fresh agent
      mended both** (2026-11-20, merged; PROCEDURAL_MODELLING.md, "What was mended after
      the ninth"). What it found: the start was never the cause. There is one nearest
      point, and the old sure way stopped after twelve steps where a thin shape needs
      about thirty, and called where it stood the answer. Now a first try is believed
      only when it has arrived, and whatever has not goes to **a bracketed solve that
      cannot fail to arrive** (its `mu` lies between two bounds known beforehand, and
      every step stays between them or halves them). The field is held against a
      certified bracket that shares nothing with the solve (33,206 samples over every
      region of thin boxes and cylinders, all inside; 2,970 lines scanned for a step,
      none). **Pruning now evaluates each node once** (it was once for each level of
      nesting, charged once), with pruned trees and meshes the same to the bit, so
      "no build takes more than one power for each 84 units it is charged" is true
      under nested unions, held by a count. What it costs: the stricter arrival rule
      takes 1.4 to 1.7 more powers a sample, so two builds of rounded shapes that are
      not in the repository are refused where they built (a cube at roundness 0.67
      cut from a box at resolution 80; a millionth-thick sheet at 0.4 at 64). By its
      own account eight seeded faults were each caught. **Its reviewer (the tenth
      of this field) said not to merge it, and found the field sound** (2026-11-20;
      PROCEDURAL_MODELLING.md, "A tenth"): against a bracket of its own, 124,143
      samples outside 66 shapes with none short or over past rounding, no step in 2.77
      million, the charge bound held in every arrangement, the pruning the same to the
      bit. What it refused it for: **"the sure way cannot fail to arrive" is false** (it
      can reach its cap of 64 steps and return where it stands: one sample in 136,680,
      on a sheet a hundred-millionth as thick as long, two parts in a thousand short;
      and nothing makes the answer at the cap a bound), and three of its rules are held
      by no default test (the cap; the arrival rule's second condition, which nothing
      at all holds; two smaller ones). The mends are small and **queued** (the mesher's
      mend is in the same file). **The warning above stands until a reviewer says
      merge.** Owed
      with it: the rates on a quiet machine (`cargo run --release -p specula-model
      --example rounded_rates 5`).
    - **Then:** the same in 2D. And on the figure, by what the form views show: the plate front and back, the arm
      over the shoulder, the trunk's hard edges, the seam under the skull, the muscles to the
      arms, the knees' rings, one place for a recipe's body fields.
  - **The research behind parts 4 and 5 is in** ([docs/research/library/](docs/research/library/README.md):
    45 topics, each with a second checker's report; the owner had it researched over two days,
    "ensuring the license allowed this usage"). Claude's review of it the day it came
    ([REVIEW.md](docs/research/library/REVIEW.md)): useful, most of it fit to build from, about
    forty numbers re-fetched from their sources with none found wrong; the body, the face's
    measures, four-legged proportions and gaits, a walk and idles, waves, landforms and
    materials can be built from now; water's colour, leaves and roots, ground as render values,
    the face's movement, hairstyles, running and vehicles are thin and are researched again
    when their part comes. A number is still checked against its source as it is typed in.
- **M5 is done (2026-11-15). M6 started on 2026-11-16 with the scope talk above.** What was written
  for it before the talk:
  - **M6 as it stood before the scope talk** (an index; the details are below and in ROADMAP M6,
    which now has the sizes and the order).
    - *What M6 is:* the proto-1.0, "basic and good enough", released for Windows and macOS under a 0.x
      number, before December if it can be and otherwise before Christmas ("I can wait").
    - *Its two focus items:* what building through the engine costs (the numbers below), and verifying
      in less time.
    - *Talked through on 2026-11-16 (above):* the Rust version policy and how long verifying takes.
      Sized in ROADMAP M6: macOS, and Sepulcra's maps 2 and 3.
    - *ROADMAP M6's own items:* `specula export`; a project gets its SDK from the engine; a module
      builds in a folder of any depth; the repository's tooling in Rust; shipping basics; asset packing;
      Steam as an optional extra; the Steam Deck pass; soak tests; an agent sets the variables on a
      machine it has never seen; the engine pays off by game size; game systems as optional data and
      memory for whoever builds the game (2026-11-16); form within an agent's reach (2026-11-16); cloud
      swarms with per-agent tokens; an adversarial review before any marketing; a private held-out
      eval set; the release order; mods and outside extensions; and Sepulcra shipped as the demo
      with its three maps (2026-11-16).
    - *On other tracks, and needed for M6's release:* macOS natively (ROADMAP's Platform track: a
      Metal renderer, window, input, audio, module loading), behind the shader language that track
      puts first; and a module-built game reaching interface screens, strings and saved settings.
    - *After M6:* Linux; the ladder of light and the rest of the research note; the owner's large
      commercial game; mobile; whatever else matching AAA tools takes.
    - *How a change is verified* (since M6's first work, 2026-11-16): `cargo run -p specula-examen --
      gate`, which sizes itself to what changed (AGENTS.md, "The gate": documents take seconds, the
      engine takes everything), on the Rust the repository pins; what touches the window, the GPU or
      the tools also passes the live checks (`cargo run -p specula-examen -- live`).
  - **The owner's list** of what only a person can judge at the window: [docs/M5_CHECKLIST.md](docs/M5_CHECKLIST.md).
    Nothing in M5 waited on it; what fails there is M6's.
  - **M5's measured baseline and why** ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md)): the numbers M6 is
    to move, with the same harness.
  - **ROADMAP M6** (the items marked with the owner's words of 2026-11-14), M5's open follow-ups, and "What
    the exit proof and the comparison leave for M6" at the end of ROADMAP's M5.
  - **macOS is to be sized honestly first** (the owner hopes to release for Windows and macOS before
    December; on 2026-11-16: "If not before december, then before Christmas. I can wait"): a Metal
    renderer, its window, input and audio, and module loading do not exist yet.
  - **The owner's additions of 2026-11-16** (game systems as optional data; memory helpers for the
    agent that builds a game): below, and in ROADMAP M6. Noted only. **M6 is the proto-1.0**: "basic
    and good enough"; the version number stays 0.x, and a true 1.0.0 is when the engine is near an AAA
    studio's tools.
  - **Research done before M6, at the owner's request** (2026-11-16):
    [docs/research/FORM_AND_LIGHT.md](docs/research/FORM_AND_LIGHT.md), on putting round and human form
    within an agent's reach and on light that mimics ray tracing without the hardware. It ends with a
    proposal in order and three questions for the owner. Nothing in it is built.
  - **The numbers M6 starts from** (measured; a later figure is compared with these, by the same harness):
    - *What building through the engine costs, against building without it* (2026-11-14,
      [docs/design/LEVERAGE.md](docs/design/LEVERAGE.md); weighted tokens, the mean of two runs a
      cell): a one-screen game 476,696 and 540,002 (two engine builds) against 96,990; a medium game
      582,586 against 187,084; a change to it 181,378 against 109,716. About 5, 3.1 and 1.7 times, for
      the same checks passed within one. Requests to the model: 27 to 39 against 8; 31 and 32 against
      8 and 10; 11 and 13 against 10 and 11.
    - *The same, after M6 part 3* (2026-11-16, on `2a0c5669`; the figure a next attempt is compared
      with): a one-screen game 678,546 against 99,776; a medium game 928,953 against 231,054; a
      change 246,634 against 114,280. About 6.8, 4.0 and 2.2 times, for the same checks passed within
      one. Requests: 36 and 68 against 8 and 7; 61 and 50 against 9 and 13; 33 and 14 against 12
      and 13.
    - *The same, after the second pass at the first hour* (2026-11-17, on `bbe9fa36`): a
      one-screen game 169,613 against 97,184; a medium game 446,356 (three runs: 277,124 to
      672,915) against 171,273; a change 392,016 (three runs) against 99,336. About 1.7, 2.6
      and 3.9 times. Requests: 16 and 16 against 7 and 9; 67, 24 and 39 against 8 and 9; 38,
      45 and 49 against 9 and 11. Checks: alike on the first two; 8, 8 and 7 of 9 against 9
      and 9 on the change.
    - *The same, after the third pass* (2026-11-17, on `6cfff79b`): a one-screen game 145,926
      against 95,483; a medium game 219,007 (198,595 to 242,012) against 217,869; a change
      122,392 against 81,746. About 1.5, 1.0 and 1.5 times. Requests: 13 and 13 against 7 and
      8; 18, 19 and 17 against 15 and 10; 12, 11 and 18 against 8 and 11. Checks: all passed on
      the first two in both arms; 8, 8 and 8 of 9 against 9 and 9 on the change.
    - *The same, after the fourth pass* (2026-11-17, on `d18e1131`): a one-screen game 208,860
      against 94,670; a medium game 207,057 (205,269 to 208,160) against 189,808; a change
      145,347 against 97,842. About 2.2, 1.1 and 1.5 times. Requests: 17 and 25 against 8 and
      7; 15, 17 and 16 against 9 and 13; 15, 24 and 13 against 9 and 12. Checks: 14 and 13 of
      14 against 14 and 14; 19, 19 and 19 of 19 against 17 and 18; 8, 9 and 7 of 9 against 8
      and 9. With nothing changed for it, the plain arm moved by 1%, 13% and 20% between the
      third pass and the fourth: read a difference smaller than that as nothing.
    - *The same, after the fifth pass, in a clean shell* (2026-11-17, on `9450e0f4`; both arms
      told to write files with their file tool: **compare later figures with these, not with
      the ones above**, in which every build wrote its first file twice): a one-screen game
      132,122 against 71,322; a medium game 196,431 (167,638 to 223,545) against 153,572; a
      change 141,703 against 113,478. About 1.85, 1.28 and 1.25 times. Requests: 12 and 11
      against 6 and 10; 14, 16 and 17 against 8 and 12; 20, 13 and 12 against 12 and 14.
      Checks: 14 and 14 of 14 in both arms; 19, 19 and 19 of 19 against 19 and 17; 8, 9 and 9
      of 9 against 9 and 8. Without the shell's fault the third pass comes to about 1.7, 1.1
      and 1.5 and the fourth to 2.7, 1.26 and 1.5 (estimates from their ledgers).
    - *The same, after the sixth pass* (2026-11-17, on `57f515d0`, the same clean shell): a
      one-screen game 111,938 against 69,612; a medium game 180,729 (163,128 to 206,039) against
      148,684; a change 140,412 against 95,452. About 1.61, 1.22 and 1.47 times. Requests: 13
      and 12 against 7 and 7; 15, 16 and 20 against 8 and 9; 23, 13 and 11 against 11 and 9.
      Checks: 14 and 14 of 14 in both arms; 19, 19 and 18 of 19 against 19 and 18; 9, 9 and 9 of
      9 against 9 and 9. Between the fifth and the sixth the plain arm, with nothing changed for
      it, moved by 2%, 3% and 16%.
    - *What verifying costs* (2026-11-15 and 16): 3,049 tests in the gate; the tests themselves about
      2 minutes; the gate about 25 minutes for each Rust version; the audit's 70 live checks about an
      hour; CI from nothing 10 minutes on Linux and 17 to 25 on Windows.
    - *Size* (2026-11-14): about 396k lines of Rust in 35 crates, none from a third party.
    - *Frame time:* the reference is the Intel iGPU; the budgets are data (`perf.example.toml`) and
      the measured baselines are in [perf/README.md](perf/README.md) (`scripts/perf_baseline.py`).
- **M5 as built** (2026-11-06 to 2026-11-15):
  - **Merged:** map 1, audio, timelines, the render follow-ups, the UI sight tools, the editor's core, text,
    the gameplay modules, localisation, the input monitor, accessibility with Sepulcra's shell, tool kits by job,
    GPU work off the engine thread, the editor's Swarm tab with "highlight and ask", the editor's draw tools
    (sculpt, splat, vertex paint, sketched paths), the gate (then `scripts/gate.py`, now `tools/examen`; AGENTS.md "The gate"), and the
    launcher (owner, 2026-11-13: the engine is openable, lists the projects worked on with the last one first,
    resumes it or opens another from the start screen or by asking an agent, and is found and called from a
    terminal: `specula projects`, `open`, `new`, `list`, `tools`, `call`, `stop`; one engine a project;
    Windows first, the macOS and Linux variants with those ports: [docs/design/LAUNCH.md](docs/design/LAUNCH.md),
    then `scripts/launch_check.py`, now `launcher_check` in `tools/examen`), and asset export for other engines (owner, 2026-11-13: assets are data that
    is reused, copied and modified, and easy to carry elsewhere: `model_export` writes any recipe as a `.glb`
    with its baked textures, rig and clips, and says what it does not carry;
    [docs/design/EXPORT.md](docs/design/EXPORT.md), `scripts/export_check.py`).
  - **The performance pass is in** (2026-11-14; what was measured and why each change was made is in
    [perf/README.md](perf/README.md), the paragraphs of that date). What it leaves an agent to work with:
    - **A call sent while the engine starts waits for the start** (`startgate.rs`): no retry around a first
      `agent_hello`. A start that fails refuses its callers at once.
    - **A stall says whether the engine worked or waited:** `engine.stall` carries `cpu_ms` (the engine thread's
      own run time) and `lock_ms` (its wait for the model library's lock). On a quiet machine the live checks
      raise no stall; beside compilers nearly every stall is a wait. Read those two before chasing a stall.
    - **`engine.started`** says what the start spent its time on, stage by stage. With the Vulkan SDK
      installed, the validation layer's shader checks are about 3 s of every start.
    - **Scripts try once.** The retries that made live checks pass by luck are gone (`edswarm_check`,
      `gallery_check`, `m3_exit`, the first `agent_hello` everywhere): a miss is a finding.
    - **A slow window frame says what it did:** its `engine.stall` carries `top`, the frame's zones that
      took the most time themselves.
    - **`models.lock_held`** (a trace event) names who held the model library's lock for 2 ms or more, and
      where it was taken. It found the cause of the frames that waited beside a busy machine: a build
      request read the disk under the lock. A request reads without it now (`Library::request_plan`), and
      `model_build` makes its whole request on a worker.
  - **The measured comparison is in** (2026-11-14; [docs/design/LEVERAGE.md](docs/design/LEVERAGE.md),
    `examen leverage` (then `scripts/leverage.py`), [perf/leverage/2026-11-14](perf/leverage/2026-11-14/report.md)): the same three
    game jobs built through the engine and without it, fourteen builds, each judged against one list by a
    model that built neither. **At these sizes the engine costs more for the same result**: about 5 times
    the tokens on a one-screen game (5.2 over four engine runs on two builds), 3.1 times on a medium one,
    1.7 times on a change to it. It is M5's baseline, to be moved in M6 (the owner's words below), not
    something to tune away in M5.
    - **Why it costs more is measured too** (`examen leverage where RUN`): three to five times the requests,
      each reading the whole context again, nine or more before the first line of code; and about twice to
      four times the words written (a Rust module and its glue against one Python file). Failed builds are
      not the cause. In the change round, where the game's own documents say how it is built, the two arms
      take about as many requests.
    - **Judges disagree, and a first judging of the change games had to be done again** (the judge was not
      told what the game passed before the change; one item was unclear in the brief). Both judgings are in
      the report. Treat a difference of one check between two cells as nothing.
    - Builders and judges run as **processes of their own** (`examen leverage run`): a subagent of a session
      with this repository open is shown AGENTS.md and HANDOFF.md, in both arms.
    - **Tokens are counted by kind** (new in the context, read again from the cache, written out) with one
      weighted figure; the single number Claude Code reports for a subagent is its context's size at the
      end, not what the run used.
    - From a terminal an agent now has: `specula tools` (names by family), `specula tools NAME` (one tool's
      description and arguments), `specula call TOOL @args.json`, and `--as NAME --role lead` for a lead the
      operator granted. A refusal for an unknown argument lists the ones the tool takes. **A lead the
      operator named is never frozen for a refused try**, whatever role its hello said (it was: one call
      without `--role` locked it out, and a run whose only grants are leads had nobody to clear it).
    - A game project outside this repository keeps its SDK in `crates/specula-sdk` and `crates/specula-core`
      (the only place the build service trusts it); the harness copies it there (ROADMAP M6).
  - **The exit proof** is `scripts/m5_exit.py` (ROADMAP M5, "Exit proof"): assets made once, saved, reopened
    and reused, 2D and 3D, in a project outside this repository, on both adapters. **The final audit** is
    the live checks' runner (then `scripts/live_checks.py`, now `cargo run -p specula-examen -- live`): every live check, one after the other, each on its own ports (70 runs, all
    passing on 2026-11-15, after thirteen checks that had gone stale were brought back and one engine
    defect it found was fixed: a capture's forced level, `sight_frame {lod}`, is uploaded for it); run it after
    anything that touches the engine's window, GPU or tools.
  - **Known limits carried out of M5:** the editor's panels still read one pointer for the human and an agent
    (docs/design/EDITOR.md, "Known limits"); a game made of modules and data has no interface screens (only
    a hosted game's executable reaches `specula-ui`, the string tables and saved settings); a new project
    has no style until someone writes one; three engine-thread disk reads are open on the roadmap.
  - **The lead's running notes** are in `.swarmnotes/m5/lead/m5tracker.md` (gitignored, this machine): every
    lane's state, review reports (`reviews/`), and the list of items carried to the performance pass.

- **Owner, 2026-11-16: more for M6, all optional; noted, not built.** "The new feature which I should have
  thought off earlier": a storyline tree ("start of story, on quest init, choices that impact it"), a
  reputation system, an optional RPG set-up, conditions in the game ("like winning conditions for races,
  or scoring system"), captions that agents act the story through ("for devs and studios that cannot
  afford human voice worker or already have voice packs that can be installed") which a player can hide,
  quests and editing them, and music the same way (generated by an agent, or people's own packs). "All of
  these can be optional." And memory: "notes that agents can use to note about the game, both for memory
  and system", with the harness a game is built through given memory helpers too, "as it will be hard to
  remember every detail". The seven agent tools are the model: "Go ahead and copy some functions and put
  them in the engine if it makes sense. Just make sure full zero-dependency remains."
  - **Nothing of it is designed or built** ("Do not implement anything, just add the note for handoff").
    ROADMAP M6 has the item ("Game systems as optional data, and memory for whoever builds the game")
    with what each part can build on: the four gameplay modules, the timeline's subtitle track, the
    accessibility settings, the audio crate, the project store.
  - **Claude's notes for the scope talk.** The memory helpers serve M6's first focus item directly: the
    engine cost least where a game's own documents said how it was built. Captions and a player's
    settings need a module-built game to reach interface screens first. And this is a large addition
    to a milestone that already holds macOS, export and the tooling in Rust.
  - **The owner's answers, the same day.** On its size: "I agree that this is a large addition, but
    this is something that needs to be sorted out now as many devs will be non-tech and not really
    understand this." So it is M6's, not put off past the release; the scope talk sizes and orders it.
    On the release: "If not before december, then before Christmas. I can wait." On speech, asked
    whether the engine should make it: "Engine should only produce the [speech] IF AI agents like
    yourself CAN produce speech. Otherwise, the AI agents without those capabilities cannot tell the
    human devs that they can produce it or use it to produce speech." So what speech a project has is
    read from the project and told to the developer in plain words, never taken from what an agent
    says of itself. Claude cannot make speech (it writes text). What the engine could make with zero
    dependencies is in the ROADMAP item: voiced babble under the captions (small), spoken words from a
    formant synthesiser (a machine's voice, weeks, a language at a time), and natural voices only as
    packs made outside.
  - **M6 is the proto-1.0** (the owner, told plainly that after M6 the engine covers most of what an AAA studio's
    tools cover, at less depth: stylised rendering, an editor with a core and not Unreal's breadth,
    animation that is "good enough", no multiplayer, consoles or mobile, and one shipped game as proof):
    "It's now v1.0. Basic and good enough. But to get it to match AAA, that's post M6. And we'll be
    tuning that and fixing it." Asked whether that means the crates become 1.0.0: "don't worry about
    1.0.0.0. whatever version number you use, it'll be the proto 1.0. I'm actually thinking on this, and
    0.3 is fine. To get to true 1.0.0 is when this tool reaches to a similar capability as AAA tools
    like unreal engine." So M6's bar is complete and dependable at a basic level on Windows and macOS,
    released under a 0.x number; matching AAA tools is the work after it (ROADMAP's Fidelity track and
    long-term list), and 1.0.0 is kept for that. Older lines in this page and in ROADMAP that say "after
    v1.0" (mobile, realism, better animation) were written when v1.0 meant this release: read them as
    "after M6".
  - **Taste and realism, researched before M6** (the owner, the same day): "You can generate graphical
    assets but to get really close to a good one, like round stuff, more human stuff.. I think this
    engine will help you with it. What we need you to do is do your research and see if you can add as
    much tastes as possible for AI agents to handle before we work on M6." And: the engine "needs to
    scale from very basic shapes to actually realistic figures and some level of raytracing (Don't use
    Nvidia's one. I think how it was done is too inefficient. You can come up with efficient ones that
    mimics it". The note is [docs/research/FORM_AND_LIGHT.md](docs/research/FORM_AND_LIGHT.md). In
    short: agents are weak at round form because they describe shapes in numbers and cannot see
    curvature, so taste is carried by handles whose plain result is round (one number for roundness,
    bone chains, a body from a skeleton), by measures (loose parts, razor edges, faceting, proportions)
    and by views where flaws make patterns; this year's studies say a model's own judgement of 3D form
    is not yet to be trusted. Human figures: the engine's own stylised one first, open parametric
    models (Apache 2.0 ones exist since late 2025) as packs on the project's side for realism. Light:
    distance fields, probes and screen-space traces stand in for ray-tracing hardware, as Unreal's
    default path and AMD's open one do; the engine's recipes and its baked probes make that a shorter
    road here than elsewhere. **No prototype was made and no cost on the iGPU is known.**
  - **The owner's answers to that note's three questions** (the same day). The five small items
    (roundness as one number and bone chains; the form checks; the form views; the engine's own figure
    from a skeleton; shape language in the presets) are all M6's: "Add all. This engine SHOULD help you.
    Not leave you lacking, and dealing with people's complaints." ROADMAP M6 has them ("Form within an
    agent's reach"). Human figures: the engine's own body is built up here with no outside data
    ("Only if needed. Zero-dependency remains. But if you can build it up, without relying on external
    downloads, add it to handoff"); a body pack from an open model is only for a project that needs
    more. Claude's plain word on how far that goes: a believable stylised to semi-realistic body, yes;
    a photoreal likeness, no, because the published models get theirs from thousands of scanned people.
    The owner on that: "right now, I'm not concerned about photoreal likeness. Anyone that wants it will
    be waiting after M6 and likely for a long while." They also have "other concerns that we need to
    address at a later time", not yet said, "for much later when the engine is more mature".
    Light: vendor-neutral only, never dependent on ray-tracing hardware ("You read right"), and the
    engine is a guide: "People will have different requirements and AI agents will need to straight up
    tell them on what's possible and what's not." It reports what a machine can run; the agent says so.
    The rest of the note (the ladder of light, creases, sculpt steps, skin) is the road to a true 1.0.0.
  - **The last three open decisions, answered** (the same day):
    - *Remote agents' defaults:* agreed as Claude recommended, all three (a remote lead gets no native
      code, no window input and no module source unless its token names them; owner authority is
      never given remotely unless the operator passes a flag for it; tunnels come before OS TLS):
      "Agreed with all, for later when a team wants to work on the same game through a same engine.
      I'll trust your expertise on this." ([docs/design/CLOUD_SWARMS.md](docs/design/CLOUD_SWARMS.md)).
    - *Which game M6 ships:* Sepulcra, the engine's MVP game, with all three maps of the plan of
      2026-10-22, as the demo: "3 map set in October. As demo. I'll probably ask you to set up 20
      different maps, each very different from the initial 3 maps." Claude had recommended map 1
      alone for M6; the owner chose all three. Map 1 is built; maps 2 (the frozen wasteland) and 3
      (volcanic) are M6's (ROADMAP M6). Twenty more may follow, so a map has to be cheap to make.
    - *Sepulcra's balance:* "Please. Keep it risky." The rusher who calls every wave early keeps its
      risk ([docs/design/BALANCE.md](docs/design/BALANCE.md)).
  - **Four more answers, the same day.** Voices: babble voices and the slot for voice packs are M6's,
    whether to build the machine voice at all is decided after them (the owner agreed to that
    recommendation: "I do. If it'll make it easier"). What to cut if not all of it
    fits: nothing ("All of them. No exceptions. Take your time"); Claude's order is for building: the
    memory helpers and the conditions first, then the storyline tree with captions, then reputation
    and the RPG set-up, then music. Editing: "these are editable through tools and editor. No specific
    editing feature." And the crates and the announcement do not wait for Linux: "Linux check can come
    later. Windows/Mac matter here. Linux will be the next target." They go with the first release,
    which says plainly that Linux is not verified yet; the adversarial review still comes before any
    marketing.
- **Owner, 2026-11-15 (on the Python in `scripts/`): the tooling becomes Rust in M6.** "For now, this is
  acceptable trade off but in M6, I'll want all of this in Rust." The gate, the audit's runner and every
  check are Python today (83 scripts, standard library only); nothing a player or a game's developer runs
  needs it. The plan, its order and how a port is proved are in ROADMAP M6 ("The repository's own tooling
  in Rust"): the gate and the runner first, each check when it is next touched or needed on macOS or
  Linux, all of it before M6 ends. (Changed at the scope talk, 2026-11-16, top of this page: no new
  Python at all, and the only language here is Rust.)
- **Owner, 2026-11-15: who does M6, and what comes after it.**
  - **M6 is likely to be run by a fresh instance** with none of M5's conversation. What it can rely on is
    what is in this repository: this page, AGENTS.md, ROADMAP and the design docs. Claude's memory notes
    and the lead's notes (`.swarmnotes/`) are on the development laptop only; the owner's Mac and Linux
    machines have neither.
  - **The owner is setting up their macOS and Linux machines** for the engine's work there, with another
    assistant. Expect to need on each: git and a fresh clone, Rust by `rustup` at the current stable (the
    gate refuses an older one than CI's), Python 3 until the tooling is Rust, the GitHub CLI signed in; on
    macOS the Xcode tools (whether full Xcode is needed for Metal's shader compiler is to be confirmed
    when the Metal work is sized); on Arch the GPU's Vulkan driver, `vulkan-icd-loader`, the validation
    layers and `shaderc`, and a note of whether it runs Wayland, X11 or both. Rule 12 first: loopback
    only on every machine, a tunnel between them, never an open port.
  - **After M6: a large game, the owner's first commercial one**, in a private repository of its own with
    the engine as a dependency. Sepulcra stays the free, much smaller MVP. The measured baseline says
    the engine does not yet pay at small and medium sizes; whether it pays on a large game is not
    measured. Two M6 items decide much of it and belong early in the scope talk: a project gets its SDK
    from the engine, and a module-built game reaches interface screens, strings and saved settings.
  - **M6's two focus items, in the owner's words** (2026-11-15 evening, shown the baseline again: about
    5 times the tokens on a small game, 3.1 on a medium one, 1.7 on a change): "that's going to have to
    be one of the focus items. On top of making tests and CIs even more efficient to save some time."
    The scope talk starts from these two; it still decides the rest. They meet in one place: a faster
    build-and-check loop for a game project lowers what an agent's first hour costs and what each check
    of it costs. **When M6 starts:** "likely" once the owner's seven agent tools have been updated and
    verified by a separate instance; another assistant (Grok) is also running its own tests on this
    repository first. Whatever any agent reports is checked against the code before it is acted on.
    Both are done (2026-11-16): that review's findings are fixed (below), and the owner says "we're
    ready and the tools are also updated". What is left before M6 is the scope talk. The live test of
    the seven tools (docs/agent-tools) was written before that update: read each tool's own
    instructions before leaning on that page.
  - **Two things the owner wanted talked through before M6 started** (both decided on 2026-11-16 as
    Claude leaned, top of this page; raised while M5's last commit took four pushes to go green on
    CI). As they stood before the talk:
    - **The Rust version.** "Never thought that even a basic update can cause much changes and
      requirements to shift. This is now something I need to discuss with you before we work on M6."
      CI installs the newest stable on every run and nothing pins one; the engine runs Cargo and reads its
      output folders, so a change in Cargo is a change in the engine. Claude's lean, not decided: pin a
      version in the repository and CI, move to a newer one on purpose through the gate, and keep a
      scheduled job on the newest that warns without blocking. Part of the same talk: `Cargo.toml`
      declares Rust 1.85 as the oldest that works and nothing checks it (CI builds with the newest
      only). An outside review built the workspace on 1.85.1 and its test targets did not compile
      (two test lines, since changed); whether 1.85 stays the declared minimum, and what holds it,
      is to be decided.
    - **How long verifying takes.** "Someone will be very concerned when they're pressed on project
      time. I'm already suspecting we got too many test items before we can ship games properly." Measured
      that day: the tests themselves run in about 2 minutes; CI compiles from nothing on every run (10
      minutes on Linux, 17 to 25 on Windows); the gate is about 25 minutes for each Rust version; the
      full audit about an hour; and each fix, however small, took a whole round. Claude's lean, not
      decided: keep CI's build between runs, size the gate to what changed (docs, tests, engine), gate on
      one Rust version, bring a Linux machine into the local loop, and hold to this: changing the engine
      needs all of it, making a game with the engine must not.
  - **An outside review before M6** (Grok, 2026-11-15, of `36c127a`, on a Linux machine with Rust 1.85 and
    then 1.100; its report was checked point by point against the code before anything was changed).
    Its run of the whole suite on Linux found two failures that CI's Linux image cannot show, both since
    fixed at their cause: a model-reload test that failed in one run of two (the model library compared
    file times alone, and two writes inside one tick of the clock carry one time: see CHANGELOG), and
    the Japanese interface test (that machine's first CJK face has no Latin, and an interface slot's
    face is the one face for all its text). Its documentation findings were right and are corrected:
    the release order in ROADMAP, stale status lines, the declared Rust 1.85, the two style files
    (below, "Gotchas"), ignored tests without a reason. What it could not show and nobody has: a
    macOS run; a Linux run with a GPU.
  - **`docs/M5_CHECKLIST.md` is filled in** (2026-11-15, at the owner's request): 8 of its 15 items are
    verified by checks and ticked; 7 have a part left that only the owner can do, each said there. The
    short demo recording of the agent tools is no longer wanted.

- **Owner, 2026-11-14 evening (on remote, on the comparison's first numbers):**
  - **M5 is foundations; M6 is where it is made to pay.** "That's where we'll be looking at scalability in
    M6. Right now, what matters is we're building in foundations and reliability, as well as saving the
    assets, similar to Unity and Unreal Engine and also having 2D/3D assets in M5. In M6, we'll need to work
    things out that they actually make sense for small games, medium games and large games and it should
    make it easier for you to actually make one."
  - **M6** "is finalising and making it well tuned as best as we can for initial phase": "not just entire
    tuning phase but also testing and adversarial check phase. UX experience will matter but not just for
    humans, it's also for agents." Its scope is talked through when it starts, not before.
  - **The numbers are wanted as they are:** "It'll be good to have those numbers in M5 so we both know how
    to tune to improve against them in M6, especially in Windows, MacOS and Linux." And on being told
    plainly that the engine cost more: "I need that clear eyed honesty to really achieve my goal on this
    project."
  - **The first release is Windows and macOS** ("Linux is already at a later plan. But I'll release both
    windows and MacOS. If I have someone willing to help me in Linux space, that will make it much easier"),
    hoped for before December. This replaces the order of 2026-10-22 below (Windows through M6, then macOS
    and Linux). macOS is native work that does not exist yet (a Metal renderer, its window, input and audio,
    module loading): Claude sizes it at the start of M6. The owner expects to run several Claude instances
    at once across their systems.

- **Owner, 2026-11-14 (on remote, during the performance pass):**
  - **The measured comparison goes ahead at Claude's recommendation:** two runs a cell, about 15M tokens in
    all (small game 600k a run, medium 2.0M, change round 500k, four runs each; judging about 1.5M; pilot
    runs about 1M), Sonnet 5.5 for the builders and Opus for the judge. No further go-ahead is needed.
  - **Its sizes are variables:** "gonna have to be a variable as we don't know what other people's
    requirements and their system." Runs a cell, the token cap a job, the time limit and the model are data
    in the brief file, the figures above are only its defaults, and every report states the settings used.
  - **The agent sets the variables for the machine it is on.** "You know this laptop's system and
    requirements by now and have a benchmark. But for other people's system, I'm gonna trust you, when you're
    in their system, building a game, to work out the best variables here. This engine is still agent first
    and native. But unlike you, on its own, it's not gonna know what you're seeing in theirs." So: nothing
    measured on this laptop is baked in as a default for everyone; budgets, caps, quality and frame settings
    are data with safe defaults; and the engine's part is to report what it measured where it runs
    (`engine.started`, `cpu_ms`, `lock_ms`, `perf_frame`), so the agent there can choose. Whether an agent
    arriving cold on another system finds those and chooses well is tested in M6, on the owner's other
    machines (ROADMAP M6).

- **Owner, 2026-11-12: what the engine is for, and how M5 finishes.**
  - **The engine is leverage, not a gate.** Agents can already build games without an engine; Specula exists so they
    spend fewer tokens for a better result ("making efficient use of your tokens, and reducing token waste while
    maximising the results"). A shipped game uses the runtime but never needs the agent tools or the editor (M6
    `specula export`).
  - **Who works through it:** one agent or a swarm. Humans ask (highlight and ask), edit directly in the editor, or
    choose (galleries, the review screen).
  - **Mods and extensions are M6, and live on the other side.** People's own tooling, mods and external engine
    pieces plug in from their system and never enter this repository; Specula stays zero-dependency and validates
    what plugs in. Whether a game is moddable is its human developers' choice.
  - **One builder.** From this date M5 is finished by a single primary agent, lane by lane, with subagents only for
    independent review (the parallel lanes hit the usage limit twice, conflicted in shared files and made
    performance numbers noisy). The review rule stands: code is reviewed by someone who didn't write it.
  - **No fallback lead.** "If people or AI agents start with no --lead, then it shouldn't have lead powers." Lead
    authority comes only from `--lead NAME`. Because owners are often away for hours while agents work, a run
    without a lead must still work and must say so early: saying lead without a grant is refused at the first
    hello with the fix in the message, and nothing ordinary needs a lead
    ([docs/design/AUTHORITY.md](docs/design/AUTHORITY.md)). **Launch every unattended run with `--lead NAME`.**
  - **Assets from people's own work** (an idea for after M5): convert a person's 3D model, 2D model or drawing
    into a code-based asset that they can adjust, or ask agents to adjust, and save. It is in ROADMAP's long-term
    list with what is and isn't feasible.
  - **The engine's leverage is measured in M5** ("find a way to add in measured comparison please, for M5"). The
    same game jobs are built through the engine and without it, by the same model on the same budget, and checked
    against one list by someone who built neither; then an agent with no memory changes each game. Tokens, calls,
    time and checks passed are reported for every run, failures included (ROADMAP M5, "Measured leverage"). The
    owner's aim: "easily used by AI agents no matter the company", so that small teams can compete with large
    studios; the briefs and checks are plain data any vendor's agent can run. **Tool kits by job** come first
    (ROADMAP swarm track), so the measurement runs with them.
  - **Scope and bar.** The engine is for medium to very large games. It stays fully open source and free. The bar
    is "something you'd easily recommend to other users and not hesitate to use".
  - **The display changes under you.** The owner works on a 49" monitor and switches it off to sleep, which moves
    every window to a laptop screen at another scale. Checks that depend on a display pin their own
    (`ui_act {display}`), and scripts speak to windows in physical pixels (`scripts/specula_mcp.py`).

- **How M3 to M5 began (history: the top of this page is where things stand):** M0, M1, M2 and **M3 are done** (M3 on 2026-10-22, after an integration audit; `python
  scripts/m3_exit.py --adapter integrated` re-checks the iGPU budget with a release `sepulcra-app`; M2's check is
  `scripts/m2_exit.py`). The first game, *Sepulcra* (tower defence), is playable and is the engine's dogfood.
  **M4 is done (2026-10-30):** the owner approved the exit proof's 33 props at the window (`scripts/m4_exit.py`), and
  a final integration audit passed before the push (2026-11-05, CI green). **M5 started 2026-11-06.** The owner's
  answers at its start: Sepulcra's props get a **per-prop `blocks_build` flag** as data (big pieces block building,
  small dressing doesn't); Claude's M4 style proposals are **confirmed** (the building, ruin, terrain, set and `prop`
  categories, fire colour on candles and lanterns, the `wood` preset, the `*_t3` budget); and **every M5 lane uses
  the owner's seven agent tools** (AGENTS.md "Agent tools"; the live test is in
  [docs/agent-tools/LIVE_TEST_2026-11-05.md](docs/agent-tools/LIVE_TEST_2026-11-05.md)), reporting what helped and
  what got in the way.
- **Started early:** the owner had planned to restart on 2026-10-21, but upgraded their plan and gave the go-ahead
  the night of 2026-10-17. The pre-M3 work is pushed (`d634afe`, CI green).
- **Owner answers, 2026-10-17** (diary):
  - **Window frame floor under a swarm: make it a setting**, chosen by the controller (lead) AI before it deploys
    a swarm, from how strong the human operator's machine is. Low- and mid-spec laptops can't spare frames (a mid-spec
    one might for 2D, depending on its hardware); high-spec laptops, desktops and cloud hardware can. Today it's the
    constant `BUSY_FRAME` (60 fps) in `crates/specula/src/schedule.rs`; the ROADMAP swarm track has the item.
  - **The stronger cyan selection mark: yes**, keep it (STYLE.md's highlight rule stands).
- **M3 and M4 approved (owner, 2026-10-17 late: "I'd like you to finish M3 and M4 please").** Work runs in waves of
  lanes: wave 1 (Lex, physics P1-P3, animation A3 and agent-authored motion, swarm communication, module host and
  SDK); wave 2 (Locus and navigation/AI, Sepulcra in Lex with save games and the balance lab, P4 and A4 ragdolls,
  playtest swarms and tool ergonomics, streaming and HLOD, then the M3 exit proof and agent evals); wave 3 (M4: stage
  world, contact sheets and taste checks, galleries and preferences, review queue, procedural modelling tiers 2-4,
  baked GI, VFX, terrain, then the M4 exit proof). Check `git log` and ROADMAP ticks for progress.
  **Owner, 2026-10-18: shaders get a language of our own,** compiled to SPIR-V, MSL and later the console APIs, built
  first on the Platform track (ROADMAP), so agents write a shader once for every platform.
  **Owner, 2026-10-22, the release plan (history: replaced on 2026-11-14 by Windows and macOS first):** Windows first, all the way through a Windows-focused M6, then the
  announcement. After that, macOS and Linux, tested on the owner's Windows, macOS and Arch Linux machines with
  Sepulcra and the Steam MVP. Those ports are **native** (Metal, and the Linux window systems directly), never
  translation layers such as MoltenVK or Wine/Proton, because those add overhead and dependencies. "Many people are
  on Windows OS anyway."
  **Decided by the owner on 2026-10-22** (Claude's recommendations, answered by the owner; full notes in the owner's diary):
  - **Steamworks: yes, as an optional extra.** `steam_api64.dll` is loaded at runtime, and games run and build
    without it. Docs must tell human devs and agents this plainly.
  - **Remote and cloud agents: local only until M6.** Lay the foundation notes for cloud swarms at the end of M5.
    In M6, build per-agent auth tokens and test cloud swarms thoroughly (Claude, Grok Build, OpenAI and other
    vendors' swarms). Then run an adversarial review **before any marketing**.
  - **MCP 2026-07-28: wait** until Claude Code supports it, then switch in one small lane. Testing needs restarts:
    handle them with subagents, or ask the owner up front.
  - **crates.io: after M6.** First verify on macOS and Linux with small games; if it holds up, publish to
    crates.io, then market. M6 is effectively proto-v1.0. The Specula engine is **open source**.
    (Changed 2026-11-16: the crates and the announcement go with the Windows and macOS release and do
    not wait for Linux.)
  - **A private held-out eval set: yes, at M6.** Claude reminds the owner at M6, before any benchmark claims.
  - **Sepulcra v1.0:**
    - Three maps of about 10 waves, using **every face of the cube, sides and bottom included** (a "cubic
      globe").
    - Map 1 is the dark graveyard. Map 2 is the opposite, a frozen wasteland with unique mobs and frost versions of
      the towers. Map 3 is volcanic, a mix of light and fire.
    - English first; other languages only if the Steam page shows demand.
    - Staged: map 1 is the prototype on all six faces, which proves the camera and the pathing. Maps 2 and 3 reuse
      the same cube base with different paths.
    - Camera: right-click orbits the cube; it never flips upside-down. Paths stay readable across edges.
    - **Sepulcra stays free and open** (MIT/Apache, like the engine), released as a free demo on Steam to show
      what AI agents can build when humans direct them well. The owner's paid games will live in their own
      private repos, using the engine as a dependency.
  - **Security baseline:** OS-provided TLS only, never our own crypto. Operators secure their own environments
    (AGENTS.md rule 12).
  - **The realism range:** quality presets span "simple, gameplay first" to "really good on a strong PC".
    The low preset always holds budget on the iGPU.
  - **Sepulcra look:**
    - readable moonlight at night;
    - the floating slab over mist, made stylish;
    - cyan for magic, green for the dead;
    - moss may exceed the saturation rule on map 1, and real grass blades should replace flat green;
    - an iron fence;
    - fire colour is for fire only (dim or desaturated shows "can't afford");
    - open-licence (SIL OFL) fonts.
  - **Sepulcra rules:**
    - walls on top-face lanes only;
    - a boss leak is survivable but costly;
    - keep the 3 m edge reach and 8 m per wall;
    - rune pillars don't slow wraiths;
    - the early-call bonus is real but small.
  - **Controls:** gamepad pause, title screen, saved settings and rebinding, in M5/M6. Each game chooses keyboard
    and mouse, controller, or both; agents recommend both.
  - **The five design docs are reviewed,** delegated to Claude. The owner's notes on them:
    - **ARM:** test determinism on their M2 MacBook.
    - **Physics:** aim as high as possible later.
    - **Animation:** "good enough" at M6, better after v1.0.
    - **Procedural modelling:** lay the foundations now for realistic, organic content (Unreal-class quality, but
      more efficient) after v1.0, starting stylised.
    - **UI:** stays zero-dependency, screen reader included.
  **Owner, 2026-10-22: M4 approved** ("Finish M3 and M4 now fully, and with full effort please"): finish M3, then run
  wave 3 (M4) straight after, with the same review rounds.
  **Merged so far (2026-10-18):** all of wave 1 (swarm communication, the module host, physics P1-P3, Lex,
  animation A3), and from wave 2 the playtests and tool ergonomics (the 20+ replay exit proof passes), the visual
  history gallery, save games with the balance lab, streaming with HLOD, Sepulcra fully in Lex with live Lex, Locus with navigation and AI, and (2026-10-22) determinism hardening
  (module builds journaled, the FP-environment guard, determinism lints), the streaming upload and pump fixes, and
  agent evals ([docs/design/EVALS.md](docs/design/EVALS.md), `scripts/evals.py`), project data through the
  protocol (`project_*`), and P4 joints with A4 ragdolls. All three waves are merged; M3 and M4 are done.
- **M3 plan:** Its plan (owner direction 2026-10-17: games
  built through data and tools, not hand-written code; taste engineered in; agent-native) is in ROADMAP's M3/M4,
  from [docs/research/AGENT_GAMEMAKING.md](docs/research/AGENT_GAMEMAKING.md): Lex (gameplay as data) first, then
  Locus (placement by relations), animation A3-A4 with agent-authored motion and motion checks, physics P1-P4,
  balance lab, agent evals, save games, module host, desync detector. The owner said to commit and **push before
  starting M3**.
- **Pre-M3 cleanup done (2026-10-17):** an outside review (Grok) listed gaps and the owner approved fixing them
  before M3. All merged, each reviewed:
  - current docs; a CI guard against session links in commit messages; a pinned MCP revision test; a Markdown link
    check and one owner-decisions list (now `tools/examen/tests/docs_links.rs`); Linux clippy in CI.
  - with `include_ui`, opaque HUD panels (alpha >= 0.9) hide what's under them in sight packets
    (`id_buffer.ui_occluders`; textured interface quads never hide anything).
  - the sky eases into the horizon (no crisp line).
  - the near-white slab under a selected brazier was **the selection mark itself** (pale `RUNE_PALE` times a glow,
    washed out by ACES, bloom and the grade), not the fire light: highlights now use saturated `RUNE_GLOW`
    (`looks::highlight`), and the range-ring dots are cyan too.
  - agent calls are served **between presents** (`crates/specula/src/schedule.rs`): one agent with the window
    open went from about 110-230 to 500-1,270 calls/s; under a 64-agent swarm the window keeps 60 fps (frames used
    to stall for 2-3 s) at about 20% less total throughput. `perf_frame.serve` shows the schedule. Numbers in
    `perf/drills/`.
  - Deferred: CI rendering checks (need Vulkan loading on Linux first; Platform track), per-agent auth tokens
    (needed before any non-localhost bind). Outlier-aware auto-framing was done at the end of M4.
- **Owner answers, 2026-11-13:**
  - **A screen an agent puts on the window starts with its focus on Close: yes.** "Many human devs will likely
    be present but many will also be away, thus relying on you to be more autonomous." The review screen and
    the gallery start on Close when an agent opens them (or pages the review screen); the human's own F9 / F8
    still open ready to decide ([docs/design/REVIEW.md](docs/design/REVIEW.md), "Where its focus starts").
    When a lead shows you work, approving takes a click or a move to Approve.
  - **Reviewers may open screens on the window: yes**, "on my window, or on human dev's windows". A granted
    reviewer's `review_screen` and `gallery_open` stay as built: allowed, and seen by the input monitor as an
    alert, like a lead's ([docs/design/SECURITY.md](docs/design/SECURITY.md)).
  - **The raw screen recordings of 2026-11-12** (they show the owner's own windows): not deleted yet; the
    owner decides in M6. Don't share, move or delete them.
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
- **Tools** (each one's schema is in `tools/list`):
  - World: `world_spawn`, `world_set`, `world_delete`, `world_list`, `world_query` (paged filters), `world_batch`
    (atomic), `world_env`, `world_save` / `world_load` (text world files), `world_hash` (per-tick simulation hash).
  - Swarm: `agent_hello` (identity and role), `claim_take` / `claim_renew` / `claim_share` / `claim_release` /
    `claim_list` (leases on subtrees and regions), `world_changes` (change feed), `world_history` and `world_undo`
    (the agent-attributed journal), per-entity versions with `expect_version`.
  - Sight: `sight_frame` (PNG plus a packet: exact screen boxes, `visible_px`, `occluded` from the ID buffer,
    overlays), `sight_orbit` (turntable), `sight_compare` (before/after), `sight_query`, named persistent cameras
    (`camera_set` / `camera_list` / `camera_delete`), `window_view` (point the human's window).
  - Assets: `model_build` / `model_reload` (procedural recipes and glTF/GLB), `model_paint` (vertex colours as
    strokes in the recipe), `model_path` (a sweep part's path), `model_export` (a recipe written as a `.glb` for
    other engines: [docs/design/EXPORT.md](docs/design/EXPORT.md)), 2D tilemaps (`tilemap_get` / `tilemap_set`).
  - Coordination: `task_*` (the task board), `intent_*`, `note_*`, `world_rollup`, `lease_*` (ports, GPU time,
    scratch folders), `swarm_settings` (the frame floor; lead only), `desync_trace` / `desync_compare`.
  - Gameplay as data (Lex): `lex_schema`, `lex_list`, `lex_get`, `lex_edit`, `lex_validate`, `lex_simulate`,
    `lex_import`, `lex_export`, `lex_session` ([docs/design/LEX.md](docs/design/LEX.md)); `lex_live` runs a set live in the
    engine. Sepulcra plays from its Lex rules with `-- --rules lex`.
  - Placement and navigation: `world_place` (relations), `nav_build`, `nav_path`, `nav_point`, `nav_agent`,
    `nav_info`, `ai_check`, `ai_set`, `ai_status`, `model_collider`.
  - Animation: `anim_get`, `anim_set` (clips and graphs as data), `anim_state`, `anim_check` (motion checks),
    `anim_filmstrip` (contact sheets with checks); graph parameters via `world_set {anim: {graph, params}}`.
  - Joints and ragdolls: `physics_joint`, `physics_joints`, `ragdoll_set`, `ragdoll_info`; the `props.ragdoll`
    component; `--physics-threads N` (an opt-in deterministic parallel solver).
  - Physics: `physics_raycast`, `physics_cast`, `physics_overlap`, `physics_contacts`, `physics_events`,
    `physics_info`, `physics_explain`, `physics_check`, `physics_impulse`; `collider` and `body` components;
    `world_env {physics}` (gravity, substeps, sleep, 2D mode).
  - Streaming: `stream_state`, `stream_settings` (lead only), `stream_fly`; distant cells draw as merged HLOD proxies.
  - Saves and balance: `save_write`, `save_read`, `save_list`, `save_delete` (`--saves DIR`); `balance_targets`,
    `balance_sweep`, `balance_tune`.
  - Playtests: `playtest_run` (a spec as data: steps, expectations, replays) and `playtest_report`.
  - Project files: `project_list`, `project_read`, `project_write`, `project_patch`, `project_delete`,
    `project_mount` (recipes, UI, sounds, styles and module sources with claims, versions, journal and undo; outside
    edits come in as `disk`; [docs/design/PROJECT_DATA.md](docs/design/PROJECT_DATA.md)).
  - Asset studio: `studio_stage`, `studio_sheet`, `studio_lineup`, `studio_compare`, `studio_check`, `style_check`
    ([docs/design/ASSET_STUDIO.md](docs/design/ASSET_STUDIO.md)).
  - Procedural modelling: `procgen_texture`, `procgen_terrain`, `procgen_scatter`
    ([docs/design/PROCEDURAL_MODELLING.md](docs/design/PROCEDURAL_MODELLING.md)).
  - Review and direction: `review_submit`, `review_list`, `review_decide`, `review_screen`, `critique_add`,
    `critique_list`, `critique_update`, `merge_suggest`, `task_plan`, `task_progress`
    ([docs/design/REVIEW.md](docs/design/REVIEW.md)); the window's review screen opens with F9.
  - Effects: `vfx_get`, `vfx_set`, `vfx_preview`, `vfx_check`, `vfx_info`; the `vfx` and `decal` components; `--vfx`
    ([docs/design/VFX.md](docs/design/VFX.md)).
  - Galleries and taste: `gallery_create`, `gallery_get`, `gallery_list`, `gallery_open`, `gallery_close`,
    `gallery_wait`, `gallery_decide` (owner), `gallery_round`, `gallery_apply`, `gallery_delete`, `taste_query`,
    `taste_suggest`, `board_measure`, `board_check`, `style_onboard`; the window's gallery screen opens with F8
    ([docs/design/GALLERIES.md](docs/design/GALLERIES.md)).
  - GI, terrain and water: `gi_bake`, `gi_info`, `gi_check`, `gi_settings`; `terrain_info`, `terrain_edit`; the
    `water` component ([docs/design/GI.md](docs/design/GI.md), [docs/design/TERRAIN.md](docs/design/TERRAIN.md)).
  - Disk and binary files: `disk_status`, `disk_prune`, `project_upload`
    ([docs/design/DISK.md](docs/design/DISK.md)).
  - Your tool list: `tools_catalog`, `tools_activate`, `tools_deactivate`, `tools_invoke`, `tools_request`,
    `tools_scope` (lead) ([docs/design/TOOLS.md](docs/design/TOOLS.md)).
  - Tracing and the debugger: `trace_query`, `trace_follow`, `trace_call`, `trace_settings`, `trace_crash`,
    `trace_incidents`, `trace_incident` ([docs/design/TRACE.md](docs/design/TRACE.md),
    [docs/design/DEBUGGER.md](docs/design/DEBUGGER.md)).
  - Game logic: `logic_build` (diagnostics as data), `logic_reload`, `logic_unload`, `logic_status`, `logic_input`,
    `logic_hook` (hot-reloaded Rust modules; see [docs/design/MODULES.md](docs/design/MODULES.md)).
  - Sound: `audio_preview` (a sound or a piece rendered and measured without playing it), `audio_played`,
    `audio_levels`, `audio_settings` ([docs/design/AUDIO.md](docs/design/AUDIO.md)).
  - A game's interface: `ui_tree`, `ui_frame`, `ui_act`, `ui_check` (a hosted game's screens: read, seen,
    driven and checked at any display); `text_edit` (in-world text).
  - Languages: `l10n_get`, `l10n_set`, `l10n_check`, `l10n_tasks`
    ([docs/design/LOCALISATION.md](docs/design/LOCALISATION.md)).
  - Timelines: `timeline_get`, `timeline_set`, `timeline_validate`, `timeline_play` / `pause` / `scrub` / `stop`,
    `timeline_preview`, `timeline_check` ([docs/design/TIMELINE.md](docs/design/TIMELINE.md)).
  - The editor and the human's input: `editor_state`, `editor_input`; `security_incidents`, `security_clear`,
    `security_allow_lead` (the monitor over every way an agent could reach the human's keyboard, window or
    native code: [docs/design/SECURITY.md](docs/design/SECURITY.md)).
  - Performance and time: `perf_frame` (GPU ms per pass, render graph, draws, memory, pacing, budget errors from
    `perf.toml`), `perf_light` (what each light feature of a view costs on this machine, against a budget:
    [docs/design/LIGHT.md](docs/design/LIGHT.md)), `perf_capture`, `perf_zones`, `perf_memory`, `time_control`
    (pause, step, scale), `engine_info`.
  - A project's own game (a `game.json` and modules, no executable of its own: [docs/design/FIRST_HOUR.md](docs/design/FIRST_HOUR.md)):
    `game_state` (the phase, the outcome, the score, the screens, the settings, what is wrong), `game_act`
    (a button's word pressed by an agent: start, pause, a setting, the game's own actions); `memory_note`,
    `memory_get`, `memory_list`, `memory_why` (what the project remembers; `agent_hello` answers with the brief).
  - A hosted game adds `play_*` tools (Sepulcra: `play_new`, `play_command`, `play_control`, `play_state`,
    `play_map`, `play_ui`, `play_record`, `play_replay`).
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

## The list of what was open, as this page stood

This is the **one list** of decisions waiting for the owner (other docs link here instead of keeping their own;
`tools/examen/tests/docs_links.rs` checks it isn't duplicated). Remove an item once it's decided and record the
answer where it applies. What was decided is recorded by date above (2026-10-22, and 2026-11-12 to 16).
Not decisions of this kind, and also with the owner: the seven items of
[docs/M5_CHECKLIST.md](docs/M5_CHECKLIST.md) that keep a part for them (none has failed), the raw
recordings of 2026-11-12 (kept, for the release discussion), an Apple Developer account (theirs to talk
through with the instance on the Mac), and a Steamworks app ID (later).

Nothing is open (2026-11-20).

(Whether the sculpt mesher may be mended where a sheet is thinner than a cell, though it
moves the meshes of three approved props (`grave_rock`, `statue_angel`, `statue_mourner`)
and three of the fidelity set by a few triangles each, was decided on 2026-11-20: "You can
mend the mesher. Yes it'll take long but the fix needs to be now." A fresh agent is making
the mend (`.swarmnotes/m6/part4/mesher/brief.md`), with the six shown before and after in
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

---

# The current-state sections as they stood on 2026-12-09

These are the sections "Right now", "The state of 2026-12-05", "The state of 2026-12-04" and "What is built
and not reviewed" of [HANDOFF.md](HANDOFF.md), word for word as they stood at `a9d080cd` on 2026-12-09, when the
page was cut down a second time (it had grown to 151 KB and is read in full at the start of every session).
They hold every lane, review round, merge and gate of 2026-11-21 to 2026-12-09, with the owner's words by
date. **Not kept current**: where this and HANDOFF.md differ, HANDOFF.md is right.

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


# The first bullet of "Right now" as it stood at the pause of 2026-12-09

Replaced on 2026-12-10, when the owner resumed the work; the rest of that section stayed on the page.

## Right now (2026-12-09: paused at the owner's word)

- **Nothing is running:** no agent, no build, no engine. **To resume: the owner says when, and how
  many agents** (it was two; three before that). The owner watches the usage meter and advises:
  the lead does not ask for readings, and no agent is shown a count of what it has left (models
  shown how near a cap they are make mistakes over it; a limit is kept from outside the agent).
  Then start at "Next, in order" below.

# The mesher's bullet of "Right now" as it stood until 2026-12-10, when the owner reopened it

  - *The mesher is parked* (2026-12-05: "We will return to it eventually, but we need to get to
    work on building everything else"): no mesher work of any kind, the outline pass (`m6-ora`)
    and the proof lane's mesher (`m6-probatio`) included, until the owner reopens it, and that
    only after the nodes, the numbers, the features and the skin work (2026-12-07). A comparison
    with today's mesher is a number to report, never a reason to build a replacement.

# What the page of 2026-12-10 dropped that evening, word for word

The first wave's list of "Right now", the machine's line of that morning, and the decided notes that closed "Open owner decisions":

What still limits
  a wave: the machine's memory (the page file), drive C: (49 GB free that morning, so new
  worktrees go on D:), one builder a worktree, and the gate, which runs one at a time on the
  working line. **The first wave, from `1f7be6d1`** (each agent's report is in its scratch
  folder under `C:/lv/lanes/`; none is merged until a model that wrote none of it says so):
  - the lips coded, item 1 below (`C:/sl-homo`, `m6-homo`; `homo/58`);
  - the skin's build item 2, the widths and the map read on the field (`C:/sl-nerv3`, a new
    branch `m6-cutis`; `cutis/1`);
  - the brow's own rule as text (`D:/sl-brow`, `m6-supercilium`; `brow/1`) and the toes' joints
    as text (`D:/sl-toes`, `m6-digiti`; `digiti/1`), each to be reviewed before it is coded;
  - two reviews owed: section 11's lips, chin, B12 and grid parts as text (`rev-nerv4/22`), and
    the head gauge's fix round with the fingers' depths as code (`rev-nerv4/23`), in the
    detached worktrees `D:/sl-rev` and `D:/sl-rev2`;
  - a read-only survey of the six unmerged lanes and the hardening slice's list
    (`survey/1/REPORT.md`), from which the fix rounds of item 6 are briefed.
  The lead's reading of "resume everything" (the lead's, not the owner's words): the order
  below, with item 6's independent lanes run beside the person's work; the mesher stays parked.

- Since 2026-12-10: `C:/sl-nerv3` holds the skin's lane (`m6-cutis`; its old branch
  `m6-nervus3` is merged), and on D: are `D:/sl-brow` (`m6-supercilium`), `D:/sl-toes`
  (`m6-digiti`) and the reviewers' detached `D:/sl-rev` and `D:/sl-rev2`. `C:/sf-una/target`
  alone is 146 GB; removing it is the owner's to say.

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

# The first bullet of "Right now" as it stood at 23:00 on 2026-12-10, word for word

## Right now (2026-12-10: resumed at the owner's word)

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 23:00 on 2026-12-10** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so):
  - *merged, not gated:* the fingers' cost fix (`m6-manus-celer`, `b9165cf0`: the depths from a
    typed table, the grid test 915 s where it took 3,537; review 23's second-round texts owed);
  - *the person:* the lips in review (`rev-homo/58`; clippy fails on three test lines); the
    toes' joints, item 24b, coded (`m6-digiti`, `D:/sl-toes`, `61bcac24`) and in review
    (`rev-digiti/2`; the text's `R` has a sign error); the brow's rule, BR7, being coded
    (`m6-supercilium`, `D:/sl-brow`); the skin's widths (`homo/junctura.rs`): the code's fix
    round (`m6-cutis`, `C:/sl-nerv3`, `ac021bc0`) reviewed (`rev-cutis/3`), and J1 to J9's text
    after three reviews (`m6-cutis-textus`, `C:/sl-cutx`, `a38e46c7`; the last ten fixes read by
    the lead only): 2c-1 (the whole line, no labels) being coded, then 2b and 2c-2 (labels);
  - *the mesh's faults measured before any mesher code* (NERVUS section 8a; text on `m6-nexus`,
    `C:/sl-nexus`, corrections owed after the three reviews): item 5, one face's verdict
    (`m6-inversa`, `C:/sl-inv`, `42798a71`), in review; item 6, distances at the nodes
    (`m6-vinculum`, `C:/sl-vinc`, `bc137b7d`), in its last batch; 8a.1, the nearest point
    (`m6-proximus`, `C:/sl-prox`, `5aa3f594`), in review (`rev-prox/1`);
  - *effects as numbers* (EFFECTUS.md; branches cut from `m6-fx`): the schema's items A and D
    (`m6-fx-numeri`, `C:/sl-fxnum`, `4b06e508`) reviewed "merge after these fixes"
    (`rev-fxnum/3`), the eleven with a finisher; lightning's text (`m6-fx-fulgur`,
    `C:/sl-fxnum2`, `34f0e871`) after five reviews: L1 and L2 "build from it", L3a and L5a
    after round 6's eight minor fixes (read by the lead only), L3b and L5b after those; L2
    coded (`m6-fx-l2`, `C:/sl-fxl2`, `fe64aced`), in review. **Both lightning entries stay
    refused until the flash governor exists and a line's drawn width follows its live
    length** (review 5: 1.5 to 96 screens of overdraw otherwise). Wind's fix round is owed;
  - *fix rounds:* machines (`m6-machina`: the review's four fixes and the slip limit made, the
    last batch running); trees (`m6-arbor`: the last batch, one model test failing, not yet
    named); the shape library (`m6-formae5`: findings 1, 2, 3 and 7 with a builder; 4, 5, 6, 8
    and 10 next); Elementa in the engine (`m6-elementa-engine`: slice 9 not committed); `m6-fx`
    and `m6-margo` not started (builds in `C:/tg/` and `D:/tg/`);
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# The first bullet of "Right now" as it stood at 00:50 on 2026-12-11, word for word

## Right now (2026-12-11: the wave of 2026-12-10 goes on)

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 00:50 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state
  of 23:00 the night before is at the end of the history file):
  - *merged, not gated:* the fingers' cost fix (`b9165cf0`; review 23's second-round texts
    owed) and the lips in depth (`m6-homo`, `7556a1c1`: M1 to M3 with P18 a reported reading;
    review 58's fix round read by the lead only);
  - *the person:* the brow's rule, BR7, coded (`m6-supercilium`, `D:/sl-brow`, `fe92524d`: two
    new nodes, 491 a person) and in review (`rev-brow/2`); it fails one engine test it could
    not touch (`nodes_view/tests.rs:1561` pins a head at 67 nodes, now 69), and its merge
    meets the lips in `facies/tests.rs`; the toes' joints, item 24b (`m6-digiti`, `D:/sl-toes`,
    `61bcac24`), in review (`rev-digiti/2`); the skin's widths: 2c-1 (the whole line, no
    labels) coded (`m6-cutis`, `C:/sl-nerv3`, `304ab05f`: 31 tests, 14 seeds caught), a
    finisher on its batch and three text corrections (`cutis/4`), then its review, 2b and 2c-2;
  - *the mesh's faults measured before any mesher code* (NERVUS section 8a; text on `m6-nexus`,
    `C:/sl-nexus`, corrections owed after the reviews): item 5, one face's verdict
    (`m6-inversa`, `C:/sl-inv`), review "merge after fixes", the six fixes made (`f2c5fcc3`),
    seeds running; item 6, distances at the nodes (`m6-vinculum`, `C:/sl-vinc`, `a8f14e0b`),
    in review (`rev-vinc/1`); 8a.1, the nearest point (`m6-proximus`, `C:/sl-prox`), in review;
  - *effects as numbers* (EFFECTUS.md): `m6-fx-numeri` (`C:/sl-fxnum`) is the effects' joined
    branch: the schema's fix round, lightning's text (L3a and L5a after its sixth round), L2
    (an entry that flashes by design is refused) and L1 (`06be23a4`, in review, `rev-fxl1/1`).
    **Both lightning entries stay refused until the flash governor exists and a line's drawn
    width follows its live length.** Wind's text (`m6-fx-fulgur`, `C:/sl-fxnum2`, `15f5774c`):
    its second review lets W0, W1a, W1b, W1c and W2 be built after small fixes; the entries'
    rows are in a third round (emitters tabled with colour roles, the count cut past size 1);
  - *fix rounds:* machines (`m6-machina`, `53bc88ee`, the last batch running); trees
    (`m6-arbor`: the batch fails only the lane's own new test, the first schema answer 7,945
    bytes against 7,680); the shape library (`m6-formae5`, `42f8a2f4`: findings 1, 2, 3 and 7
    fixed; 4, 6, 8, 9 and 10 with a builder; 5 after, with the owed engine test); Elementa in
    the engine (`m6-elementa-engine`, `9cf71d0d`: slice 9's two items committed, its batch
    running); its start (the clock held until the start mount lands, WORKERS.md) is a text on
    `m6-elementa-textus` (`C:/sl-elemtx`): first review three majors, in its fix round;
    `m6-fx` and `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# The first bullet of "Right now" as it stood at 02:20 on 2026-12-11, word for word

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 02:20 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state
  of 00:50 is at the end of the history file):
  - *merged, not gated:* the fingers' cost fix (`b9165cf0`; review 23's second-round texts
    owed); the lips in depth (`7556a1c1`; review 58's fix round read by the lead only); one
    face's verdict against the field, mesh item 5 (`7d569476`: its review's six fixes not
    re-reviewed; NERVUS section 8a's text came with it, two commits of the lead's
    unreviewed; the model crate's tests exit 0, 717 passed);
  - *the person:* the brow's rule, BR7 (`m6-supercilium`, `D:/sl-brow`, `fe92524d`), in
    review (`rev-brow/2`); it fails one engine test it could not touch
    (`nodes_view/tests.rs:1561` pins a head at 67 nodes, now 69), and its merge meets the
    lips in `facies/tests.rs`; the toes' joints (`m6-digiti`, `D:/sl-toes`): review "merge
    after fixes" (`rev-digiti/2`), a finisher on them; the skin's widths, 2c-1 (`m6-cutis`,
    `C:/sl-nerv3`, `ae3400f1`), in review (`rev-cutis/4`): reading a person's widths costs
    about nine times the build, and the reason for not refusing every gap no longer holds;
  - *the mesh's instruments* (NERVUS sections 8 and 8a): item 6, distances at the nodes
    (`m6-vinculum`, `C:/sl-vinc`): review "merge after fixes" (`rev-vinc/1`: the code sound,
    six of fifteen seeded faults passed every test), a finisher on them; 8a.1, the nearest
    point (`m6-proximus`, `C:/sl-prox`): a finisher on its review's fixes;
  - *effects as numbers* (EFFECTUS.md; the joined branch is `m6-fx-numeri`, `C:/sl-fxnum`,
    `d7542422`; `m6-fx`, `m6-scintilla2` and `m6-effectus-look` were brought level with it):
    lightning's L1 fixed after its review (`ff51607b`, not re-reviewed); wind's W0 (a
    numbered heading is a section) and W1a built (`af2db262`, not reviewed); wind's text
    after its fourth round (owed: debris removed at the ground, a short re-check, then W5b-1,
    W5b-2 and W5a). The three reviews of November read again (`rev-fx/triage-1`): nearly
    all fixed, six items left: F1, the fire that flashes when drawn large and unlit (the
    lead's mend of 2026-11-28 could not reach it: the tongues flash, not the sheets; the
    fire's `size` is narrowed while `light` is off, the bound being measured, `C:/sl-fx`);
    F2 and F6, the flash check's own numbers (`C:/sl-scin`); F3 to F5 as text first
    (`C:/sl-fxlook`). **Both lightning entries stay refused until the flash governor exists
    and a line's drawn width follows its live length;**
  - *fix rounds:* machines (`m6-machina`, `C:/sl-mach`, `55c2dc3f`): a roll is keyed 48
    times a turn; the slip limit, decided three times, is a ratio (0.002) of the hub's speed
    at the frame over a floor of 1 cm/s, being built with the car's and the truck's numbers;
    trees (`m6-arbor`) and the shape library (`m6-formae5`) on their batches; Elementa in
    the engine (`m6-elementa-engine`): slice 9's batch running; its start (the start mount
    lands before tick 1, WORKERS.md, on `m6-elementa-textus`, `C:/sl-elemtx`): the engine's
    own start gate stays closed until the mount is released; a queue at that gate was added
    and taken out again (review 3); a finisher on review 3's fixes; `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# The first bullet of "Right now" as it stood at 03:40 on 2026-12-11, word for word

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 03:40 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state
  of 02:20 is at the end of the history file):
  - *merged, not gated:* the fingers' cost fix (`b9165cf0`; review 23's second-round texts
    owed); the lips in depth (`7556a1c1`; review 58's fix round read by the lead only); one
    face's verdict against the field, mesh item 5 (`7d569476`: its review's six fixes not
    re-reviewed; NERVUS section 8a's text came with it, two commits of the lead's
    unreviewed); the toes' joints (`212fe366`, FABRICA section 12, item 24b: the `mtp` nodes
    stand at their joints; the review's fixes not re-reviewed; on the merged line the document
    guards exit 0 and the engine's `nodes_view` tests pass);
  - *the person:* the brow's rule, BR7 (`m6-supercilium`, `D:/sl-brow`): review "merge after
    fixes" (`rev-brow/2`); a finisher on them, on the working line merged into the lane and
    on the engine's pin (a head 69 nodes, a face 54, a person 491 once it merges); the
    skin's widths, 2c-1 (`m6-cutis`, `C:/sl-nerv3`): review "merge after fixes"
    (`rev-cutis/4`); decided: every gap on the line is refused; a finisher on it; owed
    later: the cost (reading a person's widths is about nine times the build);
  - *the mesh's instruments* (NERVUS sections 8 and 8a): item 6, distances at the nodes
    (`m6-vinculum`, `C:/sl-vinc`): a finisher on its review's fixes; 8a.1, the nearest point
    (`m6-proximus`, `C:/sl-prox`, `d54765b4`): its fixes made, a re-check running
    (`rev-prox/2`); six corrections owed to NERVUS 8a.1 and 8a.2 (`prox/3`);
  - *effects as numbers* (EFFECTUS.md; the joined branch is `m6-fx-numeri`, `C:/sl-fxnum`,
    `ad7a7334`): wind's W0, W1a, W1b and W2 (an emitter's `wind_lag`, a closed form; drift
    is computed on the CPU only) and lightning's L1 fix round reviewed (`rev-fxnum/4`: no
    majors; named fixes with a finisher: a `wind_lag` on a beam or with no wind is refused);
    wind's text after its fifth round (not re-reviewed): W5b-1 waits for the schema's A to
    D, then W5b-2, then W5a. F1, the fire's `size` narrowed while unlit: its bound being
    measured (`C:/sl-fx`). F2 (`C:/sl-scin`): the check's fill cap is an option, default 3
    screens; a proven bound on the work over seeds refused seven entries at their defaults
    and is not used: decided, a seed-free estimate held by tests and said not to be a proof
    (the run's own stop bounds its time), being built. F3 to F5's text (`rev-fxt/1`): F3
    and F4 "fix first", F5 after small fixes: **the default explosion flashes at three of
    the rule's own eight instance seeds, and a spawn at defaults is never measured**; the
    engine's cap is 1.5 off a discrete adapter. Decided for round 2 (two writers,
    `C:/sl-fxlook` and `C:/sl-fxt2`): eight instance seeds, said as a sample; measured at
    caps 3 and 1.5, never this machine's; defaults held at 32 seeds; no helper threads.
    **Both lightning entries stay refused until the flash governor exists and a line's
    drawn width follows its live length;**
  - *fix rounds:* machines (`m6-machina`, `C:/sl-mach`, `36b68de7`): the slip limit, a ratio
    (0.002) of the hub's speed at the frame over a floor of 1 cm/s, is built, the car and
    the truck mended; a third re-check running (`rev-machina/3`); trees (`m6-arbor`) in
    their first review; the shape library (`m6-formae5`) on its last fixes; Elementa in the
    engine (`m6-elementa-engine`, `C:/sl-elem6`): the start mount's text (WORKERS.md, "The
    start mount lands before tick 1") passed its fourth re-check and is merged into the
    lane: the engine's own start gate stays closed until the mount is released, and is not
    a queue; its row 1 is being coded by two coders from one seam (`m6-elementa-seam`): the
    gate and the clock in `C:/sl-elem6`, what writes without a call in `C:/sl-elem7`
    (`m6-elementa-1b`); `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# The first bullet of "Right now" as it stood at 04:50 on 2026-12-11, word for word

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 04:50 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state
  of 03:40 is at the end of the history file):
  - *merged, not gated:* the fingers' cost fix (`b9165cf0`; review 23's second-round texts
    owed); the lips in depth (`7556a1c1`; review 58's fix round read by the lead only); one
    face's verdict against the field, mesh item 5 (`7d569476`: its review's six fixes not
    re-reviewed; NERVUS section 8a's text came with it, two commits of the lead's
    unreviewed); the toes' joints (`212fe366`, FABRICA section 12, item 24b; the review's
    fixes not re-reviewed); distances at the nodes, mesh item 6 (`b835addb`; the review's
    fixes not re-reviewed; its speed budget was measured on a loaded machine, a quiet
    measurement owed); the skin's widths on the field, 2c-1 (`72bdc1e0`: every gap on a
    joint's line is refused; the review's twelve fixes not re-reviewed; owed: the cost,
    about nine times the build); the nearest point on the built skin, mesh item 8a.1
    (`4e8f5759`: the re-check's fixes and NERVUS 8a.1 and 8a.2's corrections not re-reviewed;
    whether a search that stops one shell early is caught is checked by nobody). At
    `72bdc1e0`'s tree the model crate's tests exit 0 (774 passed), clippy and the document
    guards exit 0; on the two joined (`4e8f5759`) they are not yet read;
  - *the person:* the brow's rule, BR7 (`m6-supercilium`, `D:/sl-brow`): review "merge after
    fixes" (`rev-brow/2`); the finisher's batch is at its engine test (a head 69 nodes, a
    face 54, a person 491 once it merges); the skin's labels, 2c-2 (`m6-cutis`,
    `C:/sl-nerv3`, `cutis/6`): being coded; decided: `past_gap_in_ramp` is not built and
    `Counts` has four fields; its grid test over 4,476 bodies is written and run on 40
    only: the whole run (hours, release) and its pins are the lead's, when the machine is
    free;
  - *effects as numbers* (EFFECTUS.md; the joined branch is `m6-fx-numeri`, `C:/sl-fxnum`,
    `138e643c`: on it the three crates' tests, clippy and the document guards exit 0; the
    engine's effects tests are owed at its merge). On it: wind's W0 to W2 and lightning's
    L1 with their review's fixes (`rev-fxnum/4`; a `wind_lag` on a beam or with no wind is
    refused; the fixes not re-reviewed); **F1**, the fire's `size` narrowed to 0.1..6 while
    its light is off (no drawn fire changes; the bound is measured over grids, fell from 8
    to 6 as they were refined, and is no proof; every flashing set is at radius 0.03 m, so
    the refusal over-refuses; not reviewed). Item B, fire's constants named (`C:/sl-fxnum2`,
    `m6-fx-fulgur`, `9f4e6f99`, marked WIP): the hash split passes, about 190 constants are
    named, a finisher has the document table, the seeds and the batch (`fxb/2`); it adds
    the units `m/s2`, `deg/s` and `/m`, so wind's W5b-1 re-takes its counts. F2
    (`C:/sl-scin`): the check's fill cap is an option, default 3 screens; the seed-free
    estimate (an estimate held by tests, said not to be a proof) being built. **The three
    flash rules' text** (`C:/sl-fxlook`, VFX.md, `a80285da`, marked WIP; T2 and T3's second
    round merged into it): the verdict is the worst of eight instance seeds, said as a
    sample, at caps 3 and 1.5; the fill cut stays per frame. **Held:** the default
    explosion fails by the watch's pattern count alone (a near smoke puff's texture
    sweeping up the view; one spark streak passing the eye); a mend of three numbers
    passes 64 seeds and changes its look; the bonfire has no mend of its own. The writer
    doubts the count (one change crossing a cell in N frames counts N times), so an
    investigator (`rev-fxt/2`) says whether the count is right before any look changes;
    a change to the watch would be text first. **Both lightning entries stay refused until
    the flash governor exists and a line's drawn width follows its live length;**
  - *fix rounds:* machines (`m6-machina`, `C:/sl-mach`, `5c11ed57`): the slip is read from
    the wheel's rotation, a far root's precision is in the limit, 48 keys a turn by
    default: tests pass, clippy failed and no seed had run; a finisher on those and on
    measuring why a 20 m wheel reads 0.0025 of its speed (`machina/8`); then a re-check.
    Trees (`m6-arbor`, `C:/sl-tree`): first review "merge after fixes", one blocker (a
    short thick bent branch builds open edges with every number in range); decided: a
    fourth pruning rule, derived in its comment; the spruce's flare refitted to the built
    trunk; a builder on it (`arbor/10`). The shape library (`m6-formae5`, `C:/sl-f4b`):
    its last finding built (a word refuses a number it never reads; a number given and
    not read is said, `not_used`); the engine tool's part is marked WIP until its test,
    still running, is read; then a re-review of the whole round. Elementa in the engine
    (`m6-elementa-engine`): the start mount's row 1 by two coders from one seam
    (`m6-elementa-seam`): the gate and the clock in `C:/sl-elem6`, what writes without a
    call in `C:/sl-elem7` (`m6-elementa-1b`); `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# "How M4 ran, and what to keep for M5", as it stood in "Claude's opinions and thoughts" until 2026-12-11, word for word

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


# The first bullet of "Right now" as it stood at 06:00 on 2026-12-11, word for word


- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 06:00 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state
  of 04:50 is at the end of the history file):
  - *merged, not gated* (each one's review fixes are not re-reviewed): the fingers' cost fix
    (`b9165cf0`); the lips in depth (`7556a1c1`); one face's verdict against the field, mesh
    item 5 (`7d569476`, with NERVUS section 8a's text); the toes' joints (`212fe366`);
    distances at the nodes, mesh item 6 (`b835addb`; a quiet measurement of its speed budget
    owed); the skin's widths on the field, 2c-1 (`72bdc1e0`; owed: the cost, about nine times
    the build); the nearest point on the built skin, 8a.1 (`4e8f5759`); the brow's own rule,
    BR7 (`ae085653`: a face 54 nodes, a head 69, a person 491; the planned man's nodes
    picture reads 157 links where 156 were recorded, not traced). On `ae085653` the model
    crate's tests exit 0 (803 passed), the document guards exit 0 and the engine's
    `nodes_view` tests exit 0 (47);
  - *the person:* the skin's labels, 2c-2 (`m6-cutis`, `C:/sl-nerv3`, `a9341591`): built (a
    line is cut at the first sample another part owns; no pin of 2c-1 moved; eleven seeds
    fail), in review (`rev-cutis/5`); its grid test over 4,476 bodies ran on 40 only: the
    whole run (about 1.7 h, release, alone) and its pins are the lead's. Mesh instruments
    being coded from NERVUS 8a: the mesh at a node, 8a.2 (`m6-mesh-at`, `C:/sl-vinc`), and
    turned faces by class, 8a.4 (`m6-inversa-classis`, `C:/sl-prox`); 8a.3 not started;
  - *effects as numbers* (EFFECTUS.md; the joined branch is `m6-fx-numeri`, `C:/sl-fxnum`,
    `138e643c`): wind's W0 to W2, lightning's L1 and **F1** (the fire's `size` 0.1..6 while
    its light is off) are in review (`rev-fxnum/5`). F1's bound was taken with the analytic
    rule only: the measured check fails an unlit fire of radius 0.03 m at size 6 at every
    seed, so the text's "measured" is wrong there. Item B, fire's constants (`C:/sl-fxnum2`,
    `m6-fx-fulgur`, `a6674cf6`): 188 constants and one owed row, section 2.4's table
    generated, nine seeds fail; in review (`rev-fxb/1`). F2 (`C:/sl-scin`, `m6-scintilla2`):
    the check's estimate is the same at every seed and never under the work, but
    over-charges (to 67 times: three tests fail on their factors, none moved); a builder
    clamps a particle's charge to the view and measures (`fxf2/3`);
  - *the flash watch* (VFX.md on `m6-effectus-look`, `C:/sl-fxlook`): an investigation
    (`rev-fxt/2`) found the watch's pattern count wrong by its source (it marks frames; the
    source counts opposing pairs at a place). Decided, written (`ac8a325a`, "build item FW")
    and reviewed (`rev-fxw/1`: "code from it after these named changes"): a cell fails by its
    pattern when texels standing for a quarter of its pixels each made 7 or more turns in
    the trailing second, the kinds pooled, the second counted in frames (today's holds 61
    frames at 53 of 341). Measured at 32 seeds (`fxw/2/TABLE.md`): the explosion fails the
    old rule at 5 seeds and the new at none, the bonfire at none, so **the mends that were
    held are not needed**; the sparks fail the new rule at 16 on the check's coarse canvas
    and pass on the fine one (the check widens a particle to 12 px; the cause is being
    separated, `fxw/3`, with the other area rules over the library and a case no rule sees,
    a large area lit at a new place each time). A finisher has the review's changes
    (`fxw/4`). FW is two items: the CPU check, which waits for `fxw/3`, and the window's GPU
    form, owed as text. **Both lightning entries stay refused until the flash governor
    exists and a line's drawn width follows its live length;**
  - *fix rounds:* machines (`m6-machina`, `C:/sl-mach`, `8c7ea04d`): re-check 4 "merge after
    fixes": exact rolls of wheels of 100 to 400 m fail the check by the rotations' rounding,
    a slide passes on a rig standing far from the origin, a leaning wheel reads slip, and
    eight of nine seeds passed every test. Decided: the limit allows what f32 cannot
    resolve, derived as text first (`m6-machina-text`, `C:/sl-mach2`, `machina/10`); the
    generator's radius stays; a finisher adds the tests (`machina/9`). Trees (`m6-arbor`,
    `C:/sl-tree`, `3d85d5d5`): the bend rule is built with its derivation and the review's
    tree builds closed; a finisher has the flares, the seeds and the batch (`arbor/11`). The
    shape library (`m6-formae5`, `C:/sl-f4b`): `formae_get`'s short answer refused the mug
    and the cup for any number given (older than this round); decided: it never refuses for
    its size, its argument lines shorten by fixed stages (`f18`); then a re-review. Elementa
    in the engine: the start mount's gate and clock are committed (`m6-elementa-engine`,
    `732cbb57`: no seed run, no batch); what writes without a call is at its batch
    (`m6-elementa-1b`, `C:/sl-elem7`); found: no start mount reads a project's
    `elements.json`, so the fault the text prevents cannot occur yet: settled when the two
    are joined. `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

# "How M5 ran, and what to keep for M6", as it stood in "Claude's opinions and thoughts" until 2026-12-11, word for word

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

## Right now (2026-12-11, as it stood at 07:40)

- **Resumed on 2026-12-10** ("Resume everything, and limit of 2 agents are lifted"): no cap on
  how many agents run at once. The owner watches the usage meter and advises: the lead does not
  ask for readings, and no agent is shown a count of what it has left (models shown how near a
  cap they are make mistakes over it; a limit is kept from outside the agent). What still limits
  a wave: the machine's memory (a commit limit of about 35.6 GB; the page file is the owner's
  to set), one builder a worktree, and the gate, which runs one at a time on the working line.
  **Where the wave stands, 07:40 on 2026-12-11** (each report is in the scratch folder named,
  under `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state of
  06:00 is at the end of the history file):
  - *merged, not gated* (nothing since 06:00; each one's review fixes are not re-reviewed): the
    fingers' cost fix (`b9165cf0`); the lips in depth (`7556a1c1`); a face's verdict against the
    field, mesh item 5 (`7d569476`); the toes' joints (`212fe366`); distances at the nodes, mesh
    item 6 (`b835addb`; a quiet measurement of its speed budget owed); the skin's widths, 2c-1
    (`72bdc1e0`; read alone they take 8.5 times the build: the cost is owed); the nearest point
    on the built skin, 8a.1 (`4e8f5759`); the brow's own rule (`ae085653`: a face 54 nodes, a
    person 491);
  - *the person:* the skin's labels, 2c-2 (`m6-cutis`, `C:/sl-nerv3`, `a9341591`): review
    `rev-cutis/5` says "merge after these fixes". The reviewer's own probe agrees with the
    labels on 62 bodies and 372 joints, and no width of 2c-1 moved by a bit; one seeded fault
    passed every test (the join with a part outside the joint's own set: 0 on every tested body,
    1,808 samples at the man's neck). A finisher has ten items (`cutis/7`). Decided: a width
    shaped by another part's join (the knee of a thick thigh) stands as read and is flagged by
    its count; whether the binding may use it is the binding's text to settle. Then the whole
    grid (about 1.7 h, release, alone: the lead's) and its pins. Mesh instruments from NERVUS
    8a: the mesh at a node, 8a.2 (`m6-mesh-at`, `C:/sl-vinc`, `1b8b64b5`): built (the median
    man's 467 nodes on 21,112 triangles; the worst error along the ray 4.8 mm, under the skull;
    99 asked points outside the mesh, the features having no surface; four seeds fail), in
    review (`rev-meshat/1`). Turned faces by class, 8a.4 (`m6-inversa-classis`, `C:/sl-prox`):
    built (of 418 turned faces 292 thin, 29 sliver, 27 other split, 70 unclassed; one mesh of
    the detailed skeleton holds 228). The builder showed the text's thin rule misses a slab
    thinner than a cell; decided: five readings, the point itself added, text and code changed
    together by a finisher (`inversa/2`), an exception to text first that the item's review
    covers. The cover of the field's surface, 8a.3 (`m6-tegmen`, `D:/sl-brow`): being built
    (`tegmen/1`);
  - *effects as numbers* (`m6-fx-numeri`, `C:/sl-fxnum`, `27324b6f`): item B, fire's constants,
    joined after its fix round (`7d316a83`: twelve seeds fail; checked from exit codes, not
    re-reviewed). F1's review (`rev-fxnum/5`), "merge after these fixes": the bound holds for
    the analytic rule only; the measured check fails radius 0.03 m from size 4, lit or unlit;
    `params.light: false` on an instance passes the narrowing by. The lead's proposal: the
    narrowing is on the wrong variable; a least radius of 0.05 m replaces it, text first, after
    the fire's region is measured (`fxw/5`); F1's text fixes wait for that. Item L, the drawn
    flame's height (EFFECTUS 2.5, `m6-fx-flamma`, `C:/sl-fxnum2`, `b0300ac8`): written and
    reviewed as text (`rev-fxl/1`: "measure and code from it after these named changes"). The
    default fire draws a flame of about 0.27 to 0.28 m (1 m was assumed), and it moves with the
    threshold of "luminous" (0.32 m at half, 0.21 m at double). Decided: luminous is read on the
    composited image over black; the statistic is flame present at a height half the time; the
    threshold 0.1 is a stated convention and a fire constant; the bonfire's sheets (about two
    thirds of the composer's own law) get an owed row of their own. A writer revises (`fxl/2`).
    F2 (`C:/sl-scin`): the clamp to the view changed nothing (10.51 against 7, 26.68 against 20:
    particles are charged as if at the emitter's depth); a derivation is being written as text
    (`fxf2/4`). Item E (`effectus_get`'s constants): held for memory;
  - *the flash watch:* K1 stands, the kinds pooled and the second in frames; K4 and K5 not
    adopted. `fxw/3`: the sparks' failure on the check's coarse canvas is by 67 to 86% the
    widening of a particle to 12 px, the rest the 8 px texel; either change removes all 16
    failing seeds. A chase lit at a new place each time is a known limit no source rules on.
    `fxw/5` measures coarse against fine under the pooled rule, other ways than widening, and
    the fire's region; then one text round and its review, then FW-a's code. **Both lightning
    entries stay refused until the flash governor exists and a line's drawn width follows its
    live length;**
  - *fix rounds:* machines: the rolling check's limit is written as text and reviewed twice
    (`rev-machina/5`: "code from it after these named changes", written in as `d336561a`; the
    lead's two corrections `e2099537` and `0422193f`; none re-reviewed): the check reads each
    pose in f64 from the stored f32 keys and allows for the keys' rounding only. Joined into
    `m6-machina` (`C:/sl-mach`, `0422193f`) with eight build items: 1 (keys by turns) built,
    nine seeds failing; 2 (rotations rounded once) being coded (`machina/13`); 3 to 8 follow,
    one coder each. Elementa in the engine: the start mount's halves are joined
    (`m6-elementa-engine`, `C:/sl-elem6`, `4edbf17b`; what writes without a call: the library's
    1,480 tests pass, ten seeds fail); a finisher has the join's seven items, among them whether
    the start's mount brings `elements.json` into the store (`elem6/13`); then a review of the
    row. Trees (`arbor/11`) and the shape library (`f18`: the engine's `formae_tools` tests exit
    0) are at their final batches. `m6-margo` not started;
  - *surveys:* `survey/1` (the unmerged lanes, the hardening list), `survey/2`, `survey/3`.

## Claude's opinions and thoughts: "What's strong" and "What worries me", as they stood on 2026-12-11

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

## A gotcha moved from HANDOFF on 2026-12-11 (the toolchain it is about is no longer the pin)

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

## The order of work as it stood at the pause of 2026-12-11, replaced that day

- **Next, in order** (the owner's order of 2026-12-04 with the mesher's steps out, as it stood at
  the pause):
  1. Done on 2026-12-11: the lips, the toes' joints and the brow's own rule (merged).
  2. The split of `homo_unheld`'s head row.
  3. (The toes' joints: merged, with item 1.)
  4. Build items (d) and (e) of section 11; text item (g)'s remainder; the nodes view's small
     round (labels for digits, the depth test for hidden nodes); the extremum instrument and
     carving as text; study parts (a head, a hand, a foot alone at their own grid); the head.
  5. Beside it: the skin's whole grid, the rig and the binding; the enclosure's next
     cost round.
  6. Then: the person's remaining slices (the upper arm under the acromion, the ankle, the
     skull, sex in the outline, the fit to the measured body); plans as data (generators within
     generators, FABRICA.md); the fix rounds (the shape library's stage 5, Elementa in the
     engine, effects and the flash governor, without which lightning is shown to nobody); trees,
     soft edges, machines; the nerve's attention (N5) and change and motion (N4) before part 5.

## "Recommendations for the next session", as they stood on 2026-12-11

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

## The lead's assessment of the session of 2026-12-10 and 11, given to the owner at their request

Asked "What do you think of this project?", then "I'd like you to fully assess first before we
discuss ordering. Think on this session and then bring me your recommendations". The owner on
the hold at part 4: "It's why I hadn't gone beyond the libraries and part 4 and generator of
generators"; "I'm trying to get the foundation sorted out. Even if it takes me a long while."
On the order: "Your earlier instance came up with the order in my plan for our engine"; then
"I'll trust you to sort out the ordering".

- **What the session produced:** 189 agent runs (75 builders, 56 reviewers, 55 finishers, no
  sight-skeptic) gave ten merges. By the scratch folders: the person's instruments about 45 runs
  and six merges; the person's feature numbers about 21 runs and four merges; effects, mostly
  the flash check, about 64 runs and no merge; Elementa in the engine 24 and none; machines 19
  and none; trees, shapes and surveys 12 and none. Nothing merged changes how a person looks or
  binds the skin. Four lanes ended one fix round from merging. The last full gate was ten
  merges before the push.
- **Why, as the lead read it:** faults at the far ends of declared ranges (a 200 m tree on a
  thin trunk, a wheel of 400 m radius, numbers nudged by a billionth) were each answered with a
  derivation; every review ends "merge after these fixes" and each fix round needs a re-review;
  lanes were opened because a worktree was free; a third of the effort went to a safety check
  for effects shown to nobody, one part of it five rounds with nothing to build; nothing was
  held back to finish the week.
- **What held:** reviews and seeded faults find real defects; text first works for mathematics
  (the cover was sound as coded at its first review); the instruments turned "the mesh is bad"
  into located, sized faults.
- **Recommended, on how the work is run:** an exit test for part 4; a cap on open lanes; ranges
  sized to what a game reaches; the process scaled to the risk, with a verdict "merge with
  named limits"; a picture at the first build; the gate every three merges; no new build work
  past about 70% of a week; agent runs per merge reported. The lead has no baseline for how
  much of the cost a foundation needs.

## Archived from HANDOFF.md: 2026-12-11 paused state (rotated 2026-12-13 after M6 Parts 4 & 5 completion)

- **If you are another agent taking this over** (the owner, 2026-12-11: "I may have a different
  AI agent looking at this and taking over, then handing you back the details via their own
  handoffs"): AGENTS.md holds the rules and this page the state; `main` as pushed on 2026-12-11
  is the working line. **On the remote as branches since 2026-12-11, not merged, and not to be
  merged without a review's word:** the twelve lanes of the last wave (each named below with its
  commit; the five older lanes are on the development laptop only). **Not in the repository:**
  the agents' reports and briefs (`C:/lv/lanes/`, scratch on that machine) and the lead's own
  notes (the owner's harness there). The state below is written to stand without them, and a
  lane's next job starts from its branch. **The line as pushed has not passed the full gate**
  ("Where the line is"): run `cargo run -p specula-examen -- gate` before building on it, and
  treat a failure as a finding. **Hand back** in a dated section of your own at the top of
  "Right now" (or in a file it names): what you changed and why, what you verified and how
  (commands, exit codes, counts), what you did not verify, what you left and where; leave the
  sections of others as they stand.
- **Paused on 2026-12-11 at 09:27, at the owner's word** ("We're now at 90%. Please allow all
  sub agents to finish up all their tasks and do not spin off new ones. Set up the handovers for
  next batch for next week"): the week's usage is nearly spent. No agent is started until the
  owner says resume; those then running finished their own jobs. Two started minutes before the
  word were stopped with nothing lost (the F2 text writer and the fire's measurer: their briefs
  are kept, below). At a resume: the owner watches the usage meter and advises; the lead does
  not ask for readings, and no agent is shown a count of what it has left. What limits a wave is
  the machine's memory (a commit limit of about 35.6 GB): **at most two engine-crate builds at
  once** (three took the free memory to 0.5 GB on 2026-12-11), and every brief has its agent
  read the free memory before a cargo command; one builder a worktree; the gate one at a time on
  the working line.
  **Where each lane stands and its next job** (each report is in the scratch folder named, under
    `C:/lv/lanes/`; nothing merges until a model that wrote none of it says so; the state of
    07:40 is at the end of the history file; the lead's decisions are Libellus notes of
    2026-12-11):
  - *merged, not gated, review fixes not re-reviewed:* the eight merges named under "Where the
    line is"; the skin's labels at each joint, 2c-2 (`8a12dc39`; the lead's own mend of the
    answer's one unbounded number, `828a6165`, is not reviewed); the mesh at a node, 8a.2
    (`48cdc945`: fourteen seeds each fail a named test; 0.77 s a call on the median man; the fix
    round's text changes are not reviewed as text). The model crate's tests over both merges:
    832 passed, 20 ignored, clippy and the document guards exit 0. Owed on the merged: a quiet
    measurement of the speed budget of `b835addb`; the cost of the skin's widths read alone (8.5
    times the build); from 8a.2's review, in no lane: the hit's rounding bounded or grazing hits
    refused, a work cap on `mesh_at` (its ceiling is about 8.6 minutes a call), a cap on a ray
    asked no distance;
  - *the lead's own jobs, no agent needed:* the full gate on `m6-una` (`cargo run -p
    specula-examen -- gate`, alone); the skin's whole grid, about 1.7 h in release, alone
    (`cargo test --release -p specula-model --test homo_bodies -- --ignored
    the_skin_widths_over_review_4s_grid --nocapture`, then its `pins: Some(..)` into
    `JUNCTURA_GRID_PINS`); the documents of the unbuilt ignored tests;
  - *the person, next:* 2b and the binding's text (it settles whether a width shaped by another
    part's join, flagged by `joined_least_outside_in_window`, may be used); then the rig;
  - *mesh instruments (NERVUS 8a):* **8a.2** is merged; what it located on the median man: the
    mesh stands 4.8 mm off under the skull (it bridges the crease to the neck) and differs by
    0.4 mm left against right at mirrored points; 99 asked points lie outside, the features
    having no surface. **8a.4, turned faces by class** (`m6-inversa-classis`, `C:/sl-prox`,
    `4fcb9d5a`): with five readings, of 418 turned faces 360 thin, 17 sliver, 13 other split, 28
    unclassed; reviewed "merge after these fixes" (`rev-inversa/1`): no false thin in about
    92,000 judgements of thick bodies; **V8's blind spot is its direction, not the count of
    readings**: of the 58 not thin, 50 show two crossings within a cell along the face's own
    normal, and the 28 unclassed are mostly features one to two cells thick, creases and rims;
    the slab's three faces are rim faces (decided: named so, not "slivers"); the vertex sentence
    is false by the text's own figures; three of ten seeds pass every test. Next: a finisher
    (the two text majors, three tests, the owed rows: a line along the face's normal as its own
    count, a bracket search, what kind of thin), then merge. **8a.3, the cover** (`m6-tegmen`,
    `D:/sl-brow`, `145724f0`): built; reviewed "merge after these fixes" (`rev-tegmen/1`): Lemma
    C, the clean bound, the fault's lower reading and D′ are sound as coded (re-derived, and
    probed under a rotation with a non-uniform scale). **The cost, measured on the median man:**
    10.4 million readings at 5 mm, 103 million at 2 mm, 852 million at 1 mm, against a ceiling
    of 50 million and the text's estimate of 7.5 million at 2 mm; the work is the unsettled band
    where the mesh stands at about T (53% of the readings; faults are 2%), since with a 15.9 mm
    cell much of the head and thighs lies 1.5 to 2.5 mm off. **Decided: no whole-person cover
    and no higher ceiling; 8a.5 and 8a.6 read covers by part** (a head 37 million, a hand 2.4, a
    foot 3.6: each under the ceiling) at a T chosen from 8a.1's distances; two cuts as text (the
    bracket along the direction to the nearest mesh point; the bisection stopped once decided:
    about 35 to 40% together); the cost paragraph of part 1 (b) corrected to these figures.
    Next: a finisher on the review's two majors (a fault is placed at its bracketed point, the
    bracket capped at the cube's scale: 73% of faults were on points outside their cube; the
    lists get a ceiling) and its minors (four rounding terms held by no test; `cover()` held by
    no test that runs), then merge. Then 8a.5, 8a.6, 8a.2b (V3 at the nearest vertices). **The
    mesher's first mend, as text:** the cell size planned from the thicknesses the nodes carry,
    read along the surface's normal as well as the slope (360 of 418 turned faces are thin
    forms), with the two located faults;
  - *effects as numbers* (`m6-fx-numeri`, `C:/sl-fxnum`): item E is built (`ce8c3792`, `fxe/1`:
    `effectus_get {name, constants, cursor}` pages an entry's constants, fire 189 rows in two
    pages; five seeds fail; the engine's tool-list tests and guards exit 0), not reviewed;
    decided for its fix round: the cursor's limit is a fixed constant, not the largest entry's
    count of the day. Next: its review. Item L, the drawn flame's height (`m6-fx-flamma`,
    `C:/sl-fxnum2`, `d152a77d`, titled WIP: clippy passes on it): the text reviewed twice, its
    last round not re-reviewed; **L-1 measured** (`fxl/4/TABLE.md`): the default fire's flame is
    0.280 m (0.333 m at half the floor, 0.216 m at double), no stop tripped, eleven seeds each
    fail; **the ratio to the size law dips to 0.48 at radius 1.0 m** (1.01, 0.98, 0.48, 0.65,
    0.89, 1.06 at 0.4 to 5 m: a fire of radius 1 m draws no taller than one of 0.4 m; the
    bonfire 0.65). Decided: item S is a mend of the sheets' height, text first. Next: a short
    text fix of the seven choices L-1 found open (test 2 (i) cannot be built as written),
    reviewed with L-1's code; L-2 (the three constants), L-3, L-4, one coder each; item S; the
    join into `m6-fx-numeri`; item C;
  - *the flash watch:* K1 stands, the kinds pooled. Measured (`fxw/5`): no set passes the
    check's coarse canvas and fails a fine one (about 1,650 run pairs), so **the coarse canvas
    stays**; the sparks' 16 failing seeds are the widening of a thin particle at full light:
    **decided: a widened particle's coverage is scaled by its true area over its widened area**
    (none of three alternatives passed any of 229 runs the fine canvas fails). **The fire's
    failures follow radius times size** (r·s to 0.16 passes, from 0.24 fails, on both canvases;
    the light changes no verdict; the analytic rule passes every cell), while the bonfire, large
    by its own arguments, passes: so F1's narrowing and the lead's radius floor are both on the
    wrong variable, and the floor is withdrawn. Next: the measurer's brief `fxw/6/BRIEF.jsonl`
    (the fire by radius alone; the same fire two ways with the failing emitter named; the share
    against the viewing distance and the least safe distance: the check sees every effect from 3
    m); then one text round (FW, F1) and its review, then FW-a's code. **Both lightning entries
    stay refused until the flash governor exists and a line's drawn width follows its live
    length;**
  - *the flash check's cost (F2), direction changed on 2026-12-11:* five rounds on a closer
    estimate ended with nothing to build (it cannot be proved never under; its revision refused
    the default smoke and charged one smoke 312 times its work), and its review (`rev-fxf2/1`)
    showed the check has its own stop but that two defects keep the stop from guarding: the
    call's budget is spent by the estimate and never by the work done (`effectus_compose.rs`,
    `caller_flash`), and the work leaves out texels visited and not shaded (near-invisible
    quads: 2.8% of the ceiling in 206 s). **Decided: the stop guards; no effect is refused
    before drawing for an estimate; the work counts every texel visited; a call is charged by
    the work done.** Next: the writer's brief `fxf2/6/BRIEF.jsonl` (`C:/sl-scin`, at
    `a9a63c01`), its review, then two coders;
  - *machines* (`m6-machina`, `C:/sl-mach`, `b2fca298`): items 1, 2, 3 and 5 of "The rolling
    check's limit" are built (the check reads each chain in f64: the rows that failed, r 100 m
    and r 400 m, now read 0.056 and 0.135 cm/s against limits of 1.9 and 4.6; 20 of 22 seeds
    fail a test: the term halved and an unreachable branch survive); next: item 6 (D2), item 7
    (D4), one coder each, then item 4 (the engine's `anim_check`, the lead's full gate), item 8
    (texts), then one re-check of the whole (`machina/15/REPORT.md` lists what it must cover:
    the Froude test's bound 2.9 is a pin of its measurement; the phased roll reads 3.07 where
    the review read 4.72);
  - *Elementa in the engine* (`m6-elementa-engine`, `C:/sl-elem6`, `443dfae0`): the start
    mount's joined row 1 is finished (`elem6/13`): **no start mount brought a project's
    `elements.json` into the store** (the first coder was right, the text's premise wrong);
    mended with its test, WORKERS.md corrected in one sentence (not re-reviewed); the six open
    questions each have a test; forty seeds each fail a test; the engine's library 1,496 passed,
    the guards and clippy exit 0. Next: a review of the row by a model that wrote none of it
    (its doubts: WORKERS.md section 3's watcher row is wrong about the headless order; `--run`'s
    refusal lines drop the mount's own error), then the merge decision;
  - *trees* (`m6-arbor`, `C:/sl-tree`, `edbf9a1a`): re-checked (`rev-arbor/2`): **do not
    merge**. Every finding of the first review is closed and the bend is fixed (no open tree in
    2,334 builds); one new blocker: **trees 150 to 200 m tall on a thin trunk come out open**
    from numbers inside every range (at that height an f32 steps by 15 µm, points of two tubes
    round to one place and the exact weld joins them; `rev-arbor/2/bad_recipes.txt`); five of
    eleven seeds pass every test (the bend rule's tip band, taper and margin; the probes' work
    charge). Decided: text first, the least separation of two tubes' points derived against the
    f32 step at the tree's extent, a tree whose numbers fail it refused by name, the two recipes
    pinned; the height range was not to be cut (changed since: "Next, in order", step 5). Then a finisher on the minors. Pictures of the
    three kinds in the engine, read by a sight-skeptic, before anyone is told they look right;
  - *the shape library* (`m6-formae5`, `C:/sl-f4b`, `7212343d`): `formae_get`'s short answer is
    staged (`f18`); **its guarantee does not hold for numbers that print long** (every number
    nudged by a billionth: the mug, the cup and the double cup reach the refusal), and
    `base_ratio` on the rounded jar is read by the build at rounding level, so "not used" is
    false for it. Decided: the guarantee is stated with its condition (the characters a number
    may print in, measured) and the test says what it covers; the jar's mend is at its cause
    (the handle's foot normal at the girth taken exactly), its pins moved on purpose. Next: a
    finisher, then a re-review of the stage-5 fix round;
  - *not started:* `m6-margo`. *Surveys:* `survey/1`, `survey/2`, `survey/3`.
- **Where the line is.** Pushed on 2026-12-11 at the owner's word, twice ("Git commit then
  push"), **not gated in full**: `origin/main` is the commit that holds this line unless `git
  log origin/main..` shows more. The working line is `m6-una` (worktree `C:/sf-una`); the main
  checkout's `m6-first-hour` is fast-forwarded to it after every commit there (it cannot check
  out `m6-una` itself). The last full gate passed on `7be43bf4` (4,513 tests), and the sized
  gate on `c3bf896f`. Since then the line carries `64887d10`, a research file's correction
  (`157e121c`), ten code merges (`b9165cf0`, `7556a1c1`, `7d569476`, `212fe366`, `b835addb`,
  `72bdc1e0`, `4e8f5759`, `ae085653`, `8a12dc39`, `48cdc945`) and this page's commits. Each
  merge had its touched crates' tests, clippy and the document guards run (the last two
  together: the model crate 832 passed), and before the push the whole workspace was checked to
  build (`cargo check --workspace --all-targets`); **the full gate is owed and is the first job
  of a resume, run alone** (a speed budget, `inclusio`'s, fails beside other compiles and passes
  alone). The live checks were last run whole on 2026-11-21 (71 of 72), and in part since.
- **The direction, in the owner's words** (each by date in the history file).
  - *What is being built:* the libraries and the rest of part 4 ("do not push into part 5. I want
    libraries set up", 2026-11-27); "maths as focus for all of this. Generator on generator,
    libraries and all that" (2026-12-06). The measuring against a plain build ended on 2026-11-24
    (about two to three times a plain build on jobs of that size, cheaper on one:
    [LEVERAGE.md](docs/design/LEVERAGE.md)).
  - *The mesher is reopened, on a condition* (2026-12-10, evening: "Feel free to also work on
    mesh again, so long as you have nodes and numbers in place"; then: "Proceed. The point is
    both animation skeleton and nodes need to be one with the mesh, as well as with each other,
    and using numbers to easily generate models and then animate them"). It was parked from
    2026-12-05 (that bullet is in the history file). The lead's reading: mesh work starts from
    faults the instruments locate and size, as text first; the skin's binding and the rig are
    the same line of work. The survey: `C:/lv/lanes/survey/2/REPORT.md`. On 2026-12-11, told
    the mesh is tied to the nodes for measuring only: "I'll wait and see. Because mesh should
    be tied to nodes and maths and bound to skeleton as well." The lead's plan, said to the
    owner and not yet text: the mesher's cell size planned from the thicknesses the nodes
    carry (thin forms are 292 of 418 turned faces), a derivation reviewed before any code.
  - *Effects as numbers* (2026-12-10: "Good to see it in code but also. I'd like you to use
    numbers as well so you have something to generate them in the near future as well for any
    games, not just for me but for other people too"). Each effect is a named thing with a
    table of named numbers (unit, range, default, source), reached by name as the shapes are
    (the lead's reading, confirmed by the owner; the physical values are worked out and
    labelled). Part of `m6-fx`'s rounds. A survey: `C:/lv/lanes/survey/3/REPORT.md`.
    Lightning, the same day: "a temporary line would be linked between a caster and a
    character, or from the sky to the ground ... the appearance would be random during it's
    lifetime"; "from a lightning gun to strike at targets, or ... from sky to ground, or ... 2
    wizards battling each other"; it "doesn't need to be shown striking in the same place,
    maybe in general direction" (the lead's reading: where it lands is a number, 0 for always
    on its target).
  - *The process, from the skeleton* (2026-12-10: "start from skeleton then have mesh around
    it, then have shapes linked, and so you can easily animate each models. We're not just
    making this repeatable, but also easily generatable"; shapes linked: detail and attached
    forms hung on the skeleton's nodes, confirmed).
  - *The mesh tied to the numbers* (2026-12-06: "link the mesh with the numbers and make sure
    they're accurate and in one"): named nodes carry the numbers, a style is a change of numbers
    at the same nodes, and it is an instrument that changes nothing about how a mesh is made. The
    rule every agent follows is the Relatum note `m6/part4/mesh-tied-to-field-2`.
  - *Features at the nodes* (2026-12-07): eyes, nose, mouth, fingers, toes, "All linked to
    original nodes and numbers"; creatures later, by the same system. One baseline human form; a
    population is a named set of numbers at the same nodes. A number with no measurement uses
    the filed sources, scaled and labelled; a non-commercial source is a comparison, never a
    number's source (the lead's default, not overturned). What nobody measured is worked out and
    labelled the engine's own.
  - *The look of the base* (2026-12-11: "I was not expecting anything completely realistic ...
    Just close enough is good enough ... What we need is just a base style that can be easily be
    morphed. Anime, artistic, later realistic, or any other style can then be easily applied to
    it"): the baseline is a plain figure that reads cleanly as human; realism is a later style
    at the same nodes. Part 4's exit test is [PART4_EXIT.md](docs/design/PART4_EXIT.md), taken
    as it stands the same day: eighteen rows, none met yet, six partly.
  - *How:* a derivation is written and reviewed as text before it is coded ("We shouldn't be
    patch"; "Maths is the key here", 2026-12-05). Say at the time when a path is stalling and
    propose the change (2026-12-06).
- **Where the person stands** (all in `specula-model` unless said; the design texts are
  [FABRICA.md](docs/design/FABRICA.md), [NERVUS.md](docs/design/NERVUS.md) and
  [DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md) section 7).
  - *On the main line, gated:* the body's one field (`caro`: sections with a front, a back and a
    place; a group of parts with its own join width, 7.16); a person from a measured body
    (`homo`; the pelvis and thighs derived; what is out is a public table, `OUT_AT_THE_LIMITS`
    and `Homo::unheld`, each row held by a test); the instruments (`specula-core` `numerus`, a
    reading with unit, source and bound; `nervus`: the skeleton and the outline as numbers,
    `ambitus` reading the outline from the field as certified intervals, `cujus` saying whose
    surface a point is on, `vinculum` placing named nodes on the true surface, `planum` a plan's
    data, `caput` the head-height gauge); interval enclosures (`intervallum`, `inclusio`,
    `potentia`: instruments only, 41 to 48 microseconds a culled reading against a target of
    20); the skin's weight rule (`cutis`); the nodes view (`sight_nodes`, with labels).
  - *Features, as numbers-only nodes:* the face (`homo/facies.rs`: 54 nodes, each number with its
    source and range; its anchor, FABRICA section 11 L1 to L7; the brow's own rule, BR7; the lips in depth, M1 to M3, with
    the chin's forward reading reported and never attached, merged on 2026-12-11), the hand
    (`homo/manus.rs`: 29 nodes, the fingers' lengths corrected, depths at nine joints) and the
    foot (`homo/pes.rs`: 13 nodes): 491 nodes a person.
  - *Written and not built* (FABRICA section 11, its last parts): the chin left as it is (C1 to
    C5); a label for a range that is reported and never attached (owed in `nervus::vinculum`:
    P18 shows as "unresolved" until then).
  - *Known wrong, and left:* the body is not showable as a human figure (the pictures of
    2026-12-06: half a head, a slab for a trunk, mittens for hands; it is what the generator
    asks for, not the mesh's fault); a person has no rig (the skin is not bound: the join's
    width is read at each joint, 2c-1, and labelled, 2c-2, both merged; the whole grid owed;
    no binding); the mesher is unchanged (the nodes measure the mesh and do not yet drive it);
    the woman's anchor is the men's proportions on her head; 48 of 4,476 bodies have the
    waist too close to the crotch; two people in one recipe are refused at default levels of
    detail (owed: a budget planned across a recipe's parts).
- **Next, in order** (the lead's order of 2026-12-11, at the owner's word: "Recommend the
  ordering now please", then "I'll trust you to sort out the ordering". Why: the assessment of
  the session, in the history file: 189 agent runs gave ten merges, six instruments and four
  sets of feature numbers, none of which changes how a person looks or binds the skin, and
  nobody looked at a picture. The order of 2026-12-04 it replaces is in the history file):
  0. Close what is open: the full gate, alone; the skin's whole grid; then the four lanes one
    round from merging (8a.4's finisher, 8a.3's finisher, the start mount's review, item E's
    review).
  1. One person end to end, as the body stands: the binding's text (2b) written and reviewed,
    the rig taken from the skeleton, the skin bound by the weight rule (`cutis`), one walk
    played in the engine; the captures read by a sight-skeptic with the numbers beside them. The
    body is still a slab: the step loads the whole chain once, and a join width that cannot be
    used is a finding of it, not a failure.
    With it, as text first (agreed with the owner, 2026-12-11: maths is necessary, and this is
    what makes it say more): the measures of a bend, each joint through its range (a part's
    volume kept, no face through another, the sharpest fold, the stretch of faces), a
    comparison with the reference models as numbers, and the rule that a fault a viewer finds
    and the numbers missed becomes a measure. The bend's measures decide step 2: mend the grid
    mesher, or build the mesh on the skeleton's rings with the field giving the shape.
    Beside it, as a second lane (the owner, 2026-12-11: "eyes, nose, ears, cheeks, mouth, lips,
    chins, jaw. Bald for now. Proper proportions. Enough to look right ... with skeleton, skin,
    mesh and animation to work in one go"): the head and neck alone at their own grid, end to
    end: a skull for the cap, the features given a surface at their 54 nodes (the shapes between
    nodes are the engine's own, labelled so, and compared with the reference heads as numbers),
    bound to the neck and the jaw, a nod, a turn and an opened mouth, pictures at each round. It
    is where thin forms are hardest for the grid mesher, so it tests step 2's question first.
  2. The mesher's first mend, from the nodes: the cell size planned from the thicknesses the
    nodes carry, as reviewed text first, aimed at the faults that show when the body bends.
    8a.5, 8a.6 and 8a.2b are built only as this step needs them.
  3. The person's form: the trunk, the head and the remaining slices (the skull, the upper arm
    under the acromion, the ankle, sex in the outline, the fit to the measured body), then the
    hands and the face as shapes linked at their nodes; a picture at every slice; each change
    bound again by rule.
  4. Plans as data (generators within generators, FABRICA.md), from the person's plan and a
    second written by hand.
  5. Beside all of it, at most two lanes closing libraries: the shape library's stage 5; effects
    as numbers (items E, L, S, C); the trees and the machines, each with its range first cut to
    what a game reaches and refused by name beyond (a derivation only for a fault that remains
    inside it).
- **Held until a step needs it:** the flash check's cost (F2) and the fire's rule (both
  lightning entries stay refused, so nothing unsafe is shown); further instruments (the extremum
  instrument, the enclosure's cost round); the remaining feature numbers (section 11's items
  (d), (e) and (g), the split of `homo_unheld`'s head row, the nodes view's small round) until
  step 3 gives them a surface; soft edges; the nerve's attention (N5) and change and motion
  (N4), still before part 5.
- **Owed a review by a model that did not write it** (the lead's own work, or a fix round checked
  only from exit codes): the grid counts and B12's reading in FABRICA section 11; the fix rounds
  of the lips' text, the chin's text, the anchor's text (after review 20) and the two texts of
  review 18; the head gauge's fix round (`nervus::caput`); the fingers' depths (reviewed by the
  lead by hand); FABRICA section 12's reading of B11; the corrector's own parts of "Features at
  the nodes"; in 7.16, Lemma 5, the band formula, (e) 5 and the restated ratio, and the wedge
  check of (h); the enclosure's inward walk (held by no test) and 7.13's selector (no seeded
  fault). Older, from the table of 2026-11-21 in the history file and not known closed: the
  by-hand work of 2026-11-21 and 22, `roundness`'s small mends, the fifth rounds of faceting and
  of the light report, the silhouette measure's seventh version.
  **Until a reviewer says merge:** give no style a `max_facet_deg`; do not give `roundness` to a
  shape that is thin along one axis; no preset asks for a shape language.
- **Owed, and in no lane:** the second hardening slice (the minors of the review of 2026-12-04;
  Sepulcra's `tools.rs` disk work on the engine thread; `specula tune --settings DIR` writes
  kept values as `find` did; a broken `vision.json` at start should say to restart); turned
  faces as an instrument on the number record; `mesh.area`'s bound (loose by about 77 times);
  the atlas in `specula-corpus`; levels of detail 1 and 2 fold (`lod.rs`); `asset_streams` at a
  19,990-recipe start (16.8 s); 81 scripts still to port (part 2).
- **With the owner, beside the list at the end of this page:** the numbers the exit test leaves
  as "stated" (theirs to set or to leave to the lead: [PART4_EXIT.md](docs/design/PART4_EXIT.md));
  whether the hand's rest pose
  should be the survey's spread hand, not 6 degrees; research file B10 on public `main`
  reproduces rows of two non-commercial papers (trim them or not, and who); Gemini as an
  independent reviewer (being assessed; nothing is set up). **With the research side:** request
  18 (Kennedy's tragion heights, a women's sellion) is not answered; the thumb's angle
  (request 5) and the fingers' girths (request 6) stay unresolved until it answers.
- **Branches not merged, each in a worktree of its own** (state and reviews by lane in the
  history file; none is touched without the owner's order of work reaching it): `m6-ora`
  (`C:/sl-ora`: never reviewed, its numbers older than the turned-face mends) and
  `m6-probatio` (`C:/sl-prob`: its default cutting refuted by its own review 4), neither to
  merge as it stands; `m6-formae5`
  (`C:/sl-f4b`, review "do not merge"); `m6-elementa-engine` (`C:/sl-elem6`, "do not merge");
  `m6-fx` (`C:/sl-fx`), with `m6-effectus-look` (`C:/sl-fxlook`) and `m6-scintilla2`
  (`C:/sl-scin`) joined into it; `m6-arbor` (`C:/sl-tree`); `m6-margo` (`C:/sl-edge`);
  `m6-machina` (`C:/sl-mach`); `m6-body` (`C:/sl-body`, rejected by the lead, overtaken by
  `caro`); `x-facies-three` (`C:/sl-certa`, an experiment, never merged).

---

## Rotated from HANDOFF.md on 2026-12-13 (2026-12-12 Part 4 handback, word for word)

### 2026-12-12 — Gemini 4 Neon handback (M6 Part 4, libraries & plans-as-data complete)

**What changed & why (local branch `m6-first-hour`, 14 reviewed merges + 4 integration commits from `3816961f` to `195e4e52`):**
Every Part 4 library, mesh instrument, parametric human stage and plans-as-data milestone in [docs/design/PART4_EXIT.md](docs/design/PART4_EXIT.md) (18/18 rows) was finished, independently code- and image-reviewed, and merged onto local branch `m6-first-hour`:
- **Libraries & mesh instruments (Waves 1A–1B & 4):** `elementa` (`7249bcbb`: `--run` `mount_error` surfacing, headless pump-order docs, `elements.json` delete `ClaimsCheck`), `inversa` (`b1b244f7`: `rev-inversa/1` text/seed fixes), `tegmen` (`8bc47530`: cube-scale fault cap, list ceilings, `cover()` + rounding tests), `arbor` (`eea2523f`: closed 60 m max limits, thin/oversized pole refusals, 3 tree species), `formae5` (`7f7b862a`: girth-handle normal fix & `formae_get` 11-char short-answer bound), `machina` (`5f84a79b`: wheeled rolling fixes, `anim_check` keys, 3 vehicles), `effectus` (`b786a246`: fixed `MAX_CONSTANTS_CURSOR = 1024`, Heskestad flame-height scaling removing the `r = 1.0 m` dip, work-counted F2 `pictura` stop, active WCAG 2.3.1 `Governor`/`EffectGovernor`, governed `lightning` & `arc` with `streak` core), and `margo` (`a2038b29`: `MAX_FIRST_VERTS = 16_384`, high-frequency sawtooth guard, 5 soft-raised 2.5D shapes).
- **Parametric human & LODs (Waves 2A–3B & 4B):** `caput` head (`565769d6`: 54 landmarks `<= 1.70 mm`, eyelid hood, jaw +25° `35.0 mm` oral cavity, 0 open edges / 0 turned faces), `homo_rig` & `bend` (`0e5f93a2`: 19-bone rig, fused volume/angle/spatial-grid bend checks, `FieldNormals`, walk/idle/reach), full `homo::forma` body (`2fadda1b`: watertight male/female/anime on identical topology, 5 fingers + thumb, 5 toes, corpus dimensions within `±4.14%`, 0 turned faces across rest & 5 bent poses), QEM `lod.rs` & short-room fix (`d7bcacc4`: resolved all 48 short-waist bodies across the 4,476-body grid, LOD0-only `FieldNormals` for `homo`), and `homo_body` tool wiring (`ad01316e`: 1-call `formae_get` -> `model_build` reachability for Row 13).
- **Plans as data (Wave 4A):** `1f110823` added the lossless JSON plan codec and species-agnostic body generator (`plans_as_data`: 100% byte-for-byte parity for `typical_male`, `typical_female` and `anime_morph`; pure-JSON `exemplaria/plans/wolf.plan.json` and numbers-only `red_fox`, 21-bone rig, watertight, 0 turned faces across rest/walk/trot/jaw-open).
- **Integration & gate fixes:** `b431e136` (recognize `exemplaria/plans/*.plan.json` in `specula-exemplaria` library guard); `b475233f` (sync 4 `hand_cart` hash pins for `arbor`'s `exponent == 0.0` absolute-unit rule); `91a6f826` (resolved all 13 Wave 5 full-gate findings, including two real engine defects: `vfx.rs` missing `!near_view` cull when a distant effect's texture is still loading, and `lod.rs` `extreme_v` thin-axis collapse clamp `(self.tol * 0.9).min(0.25 * extent)`, plus `FieldNormals::all_lods`, `mount_hold_guard` `effectus.rs` `AfterStart` entries, `print_guard` cleanups, `scaffold.rs` note sizes, `streaming_gpu` budget, LOD hash pins and [docs/design/FABRICA.md](docs/design/FABRICA.md) unheld-table sync); `195e4e52` (aligned `scripts/gi_check.py` single-GPU `adapter_default` check and 4 `scripts/vfx_check.py` fixtures with `neon-effectus`'s WCAG 2.3.1 flash scorer & `rule_flashing` — zero `.rs` edits so `91a6f826`'s full gate pass holds).

**What was verified & how:**
- **Full workspace gate (`examen gate --all` on `91a6f826`, `rustc 1.100.0`, RTX 4090 Laptop GPU, exit `0`, 1h29m47s):** `tests` **5,190 passed / 0 failed**; `repeat-1..5` (16 threads) **5/5 exit 0, 0 flakes**; `slow-workers` (30 ms delay) **exit 0**; `speed` **44/44** speed-budget tests across 12 crates **exit 0** (load factor `1.35×–1.72×`); `clippy` + `clippy-linux` **exit 0 (0 warnings)**; `build-debug` + `build-release` **exit 0**.
- **Full GPU/desktop live checks (`examen live`, 74/74 PASS, 0 Vulkan validation errors):** full run passed **71/74** (1h10m11s); solo re-run of `size_prewarm_check` passed **exit 0 (10 s)** (initial 12.87 ms vs 10 ms read-budget stall was transient machine load, 0 heap stalls); clean-checkout `--only vfx_check,gi_check` on `195e4e52` passed **2/2 exit 0** (`gi_check` 67 s `ok=True`; `vfx_check` 104 s `VFX CHECK PASSED`, 0 validation errors across all 14 Vulkan sessions, calm Sepulcra `over: false`).
- **Blind Row 13 live proof:** a cold agent with `0` source/doc files read completed `12` MCP calls against `specula` (`formae_list` -> `formae_get {name:"homo_body"}` -> `model_build` realistic `1.76 m` & resized anime `1.88 m` -> `anim_set` -> `anim_check` **8/8 PASS**, `foot_sliding 0.06 cm/s` -> live Vulkan `sight_frame`).
- **Cold visual & code audit:** independent `reviewer` + `sight-skeptic` signed off on all 14 merges, all 4 integration commits, the 3 pre-session commits (`8a12dc39`, `828a6165`, `48cdc945`), and **25+ rendered PNGs** inspected cold (3 trees, 3 vehicles, 5 Margo 2.5D shapes, 6 effect filmstrips, 10 human head/rig/body/anime/live sheets, 3 wolf & red fox sheets). Document guards (`cargo test -p specula-examen --test docs_links --test line_endings --test private_paths` and `--lib` with `-Dwarnings`) exit `0`.

**What was NOT verified, named limits & deferred items:**
- **Pushed to `origin/main` (2026-12-12, owner word):** fast-forwarded `main` to `7ac4a04a` and pushed (`3816961f..7ac4a04a`), followed by adding **Part 11b** in [docs/ROADMAP.md](docs/ROADMAP.md) (anatomical polish, base silhouettes for humans & creatures, plus parametric hair/fur and deterministic hair mechanics near the end of M6 before Part 12).
- **Form/realism polish scheduled in Part 11b (owner word, 2026-12-12):** minor base-style visual notes (mild cheek/zygoma crease, central ear convexity, lower-pelvis crease, straight rest thumb, wolf continuous-wall jaw slit rather than split lips, tall anime `smooth_angle: 30°` jaw/shoulder shading, 10–12% bare top tips on spruce/birch, coarse 8-px `pictura` preview dotted lightning side-leaders) are non-blocking for Part 4 and tracked in **M6 Part 11b** ([docs/ROADMAP.md](docs/ROADMAP.md)) alongside parametric hair/fur and hair mechanics.
- **Single-GPU host limit:** this laptop exposes only the discrete RTX 4090 (no active Intel iGPU), so `gi_check --adapter integrated` validated discrete fallback (`adapter_default: "high"`); re-verify iGPU tier-low default on a dual-GPU, macOS or Linux host.
- **Long-running `#[ignore]` tests not re-run:** `the_skin_widths_over_review_4s_grid` (~1.7 h release), `measure_l0`, and `doc_table` writers were not re-run.
- **Minor cold-agent UX notes:** an empty `--project` could emit a clearer `style.json` hint on first build, and `anim_set` docs could spell out `gait.stride` expectations explicitly.
- **Untouched local state:** all pre-existing scratch folders, caches and worktrees were left untouched.

**Where things stand & next step:**
`main` is pushed and clean through Part 4 exit (`7ac4a04a` + the Part 11b roadmap update). Next: start **M6 Part 5** (with **Part 11b** scheduled near the end of M6 for human/creature anatomical polish, base silhouettes, and parametric hair & hair mechanics).

---

## Rotated from HANDOFF.md on 2026-12-14 (2026-12-13 Part 5 handback, word for word)

### 2026-12-13 — M6 Part 5 & Part 4/5 Adversarial Hardening handback (merged & pushed to `origin/main` at `841b5c05`)

**What changed & why (originally local branch `m6-part5`, merged & pushed to `origin/main` at `841b5c05`):**
All M6 Part 5 asset libraries, motion generators & checks, Part 11b research pack import, and the 4-track Part 4/5 adversarial hardening wave were implemented, independently code- and image-reviewed, verified through `examen gate --all` (`5,260/5,260`) and `examen live` (`74/74`), and pushed to `origin/main` at `841b5c05` (superseded by Part 6 review hardening on `m6-part6` above):
- **Wave 0 & Part 11b research pack (`2a256a46`, `156f632f`, `8e5968c6`):** bridge & multi-segment IK gait foundation (`specula-anim` + `anim_tools.rs`), plus unpacked Part 11b reference supplements (`B6b-hair-fur-physics-supplement.md`, `B13-female-cross-sections.md`, `C11-quadruped-cross-sections.md` in [docs/research/library/](docs/research/library/README.md)).
- **Part 5 libraries (`bf66549f`, `bcc4b5ca`, `823fcec7`, `50108151`, `94477bbc`, `c07f7792`, `76b6b074`):** **17 plans, 74 seeded kinds (67 new Part 5 + 7 Part 4/S0), 300 pinned hash rows** (`tests/library.rs` bit-for-bit) across machines (`arm`, `hover`, `tracked`, `walker`, `wheeled`), quadrupeds (`quadruped`, 14 kinds), chains & birds (`chain`, `bird`), arthropods (`arthropod`), winged creatures (`winged`: `bat`, `dragon`, `griffin`, `wyvern`), bipeds/undead/humanoids (`biped`, `skeleton`, 29-bone FACS expressions, H10 Nuckols `human_walk`/`human_run`/`stairs`/`turn`), and environments (`tree` 10 total, `plant` 5, `landform` 5 with terrain shapers, `water` 5 with JONSWAP/Beaufort/Manning physics). Full breakdown in [docs/design/PART5_EXIT.md](docs/design/PART5_EXIT.md).
- **Part 4/5 adversarial hardening (`fad1c068`, `a2d9f5bd`, `9551acf1`, `8fd17b27`):** closed every finding from the independent Part 4 & Part 5 adversarial audits:
  - *Body & head:* eliminated post-subdivision snapping via exact 1-ring Catmull-Clark pre-compensation (skin landmarks `<= 1.60 mm`, `homo_head` mean `0.069–0.300 mm`, cornea `1.696 mm`); proved all **23 corpus body measurements across all 4,476 bodies** (zero omissions; removed `0.94`/`1.07` overrides; NHANES relaxed arm ratios `0.938` M / `0.975` F); expanded full A5/A11 ROM bends (knee `135°`, elbow `142°`, hip `125°`, shoulder `170°`, jaw `35°`; `homo_forma` 11 poses `turned=0`, `bend.rs` 50-pose sweep `gvol >= 0.9795`). Updated [docs/design/PART4_EXIT.md](docs/design/PART4_EXIT.md).
  - *Wolf, fauna & agent tools:* aligned `wolf.plan.json` to Samuels 2013 `C1 §1.13a` (`<= 0.17%` on all 6 limb bones); exposed `"op": "body_plan"` & `"rig": {"body_plan": ...}` to agents; added `check_homo_rig_consistency` (`ErrorCode::InvalidRig`, 13 mismatch cases) and `limits_note` / out-of-bounds `overrides` warnings on `homo_body`/`homo_head`; tightened fauna/env provenance and tests.
- **Wave 4B cold-agent defect fix (`2975a423`):** added `Clip::off_ground: bool` (set by airborne `flap`/`glide` and aquatic `undulate`, propagated by `chain`; JSON round-trip emits only when `true`) so `check_clip` & `check_state` skip grounded `foot_sliding`/`floating` under `MotionRules::default()` while keeping `ground_penetration`, `joint_limits`, `loop_seam`, `root_drift`, and honoring explicit `[motion.hover]` bands; removed test-harness `rules.hover` masks from `chains_and_birds`, `winged` and `undulate_flap`; deduplicated `formae_list` and added `exemplar_list`/`sprite_bake` to `initialize.instructions`; tidied `water.rs` fact unit labels (`preset:lake`/`preset:murk`, `Bft`).

**What was verified & how:**
- **Full workspace gate (`examen gate --all` on `2975a423`, `rustc 1.100.0`, RTX 4090 Laptop GPU, exit `0`, 1h14m15s):** `tests` **5,260 passed / 0 failed** (`drivers_not_loaded: 0`); `repeat-1..5` (16 threads) **5/5 exit 0**, **1,557** tests each, **0 flakes**; `slow-workers` (30 ms delay) **1,557/1,557 exit 0**; `speed` **44/44** named speed tests across 12 packages **exit 0** (load factor `1.20×–1.43×`); `clippy` + `clippy-linux` (`-Dwarnings`) **exit 0**; `build-debug` + `build-release` **exit 0**.
- **Full GPU/desktop live checks (`examen live` on `2975a423`): 74/74 PASS (`exit 0`), 0 failures** — 66/74 passed in Standard Sandbox Mode (`target/lv` + `target/lv-rest`, incl. `form_sheet_check`, `light_window_check`, `search_check`, `sprite_check`), and the remaining 8 sandbox-restricted checks (`anim_check` 53 s, `budget_check` 54 s, `disk_check` 201 s, `m2_exit` 74 s, `model_gallery` 12 s, `text_check` 23 s, `window_check` 25 s, `launcher_check` 85 s / 86 expectations) passed **8/8 exit 0** unsandboxed (`C:/lv/live` + `C:/lv/p5-launch`).
- **Blind cold-agent proof (`0` source/doc files read; live MCP against `specula.exe`):** `exemplar_list {}` `2,864 B <= 3,072 B` exposing all 17 plans & 74 kinds; `exemplar_get` `1,388–2,519 B <= 3,072 B`; 8/8 families (`grey_wolf`, `dragon`, `spider`, `villager`, `excavator`, `date_palm`, `sand_dune`, `storm_ocean`) built & checked (`footfalls`/`stride` active on every gait clip; `dragon [fly, glide, walk]` 13/13 PASS on `2975a423` under default rules); 5/5 RGBA 8-dir `sprite_bake` sheets + sunlit 8-family Vulkan showcase independently approved cold by `sight-skeptic`.

**What was NOT verified, named limits & non-blocking backlog (resolved on `m6-part6`):**
- Merged and pushed to `origin/main` at `841b5c05`; all 5 Bucket A cold-agent UX backlog items and all external review findings (`N1`–`N13`, `F8`, `F9`, `F11`–`F15`, `§11` closures) were subsequently closed on `m6-part6` (see top section above).

---

## Rotated from HANDOFF.md on 2026-12-14 (2026-12-13 Part 6 handback, word for word)

### 2026-12-13 — M6 Part 6 & Part 4/5 review hardening handback (merged into `main` at `5534806e`)

**What changed & why (local branch `m6-part6` branched from `origin/main` at `841b5c05`, final code commit `737a1f45` + final reconciled docs):**
Part 5 was merged and pushed to `origin/main` at `841b5c05` (resolving `N13`). On top of `841b5c05`, all M6 Part 6 optional game systems ([docs/design/GAME_SYSTEMS.md](docs/design/GAME_SYSTEMS.md), [docs/design/PART6_EXIT.md](docs/design/PART6_EXIT.md)), all Part 4/5 external review findings (`N1`–`N12`, `F8`, `F9`, `F11`–`F15`, Stage Q/P/F/H2 & `§11` closures), all 5 Bucket A Part 5 UX backlog items, and ALL findings from two independent Adversarial Review rounds (Round 1 `H1`–`H4`, `M1`–`M7`, `L1`–`L5` at `66c1ee94`/`2d253346`/`a7373e19`; Round 2 `R2-H1`–`R2-H4`, `R2-M1`–`R2-M4`, `R2-L1`–`R2-L2` at `737a1f45`) are implemented, verified through final `examen gate --all` (`5,387/5,387`) and `examen live` (`74/74` full + `14/14` final affected), and landed cleanly on local branch `m6-part6` (**not yet pushed**; ready for owner merge/push word):
- **Part 6 core & solver (`685b2772`, `cec4eca9`, `2d253346`, `737a1f45` — `crates/specula-fabula`):** zero-dep (`specula-core` only), `#![forbid(unsafe_code)]`, `SIMULATION` deterministic (`clippy.toml` byte-identical): `specula.story.v1` + Tarjan exitless-cycle/meaningless-choice analyzer + bounded **4,096-state Story+Reputation+RPG behavioral reachability solver** (`solve_reachability`, Kleene 3-valued external guards, external `quest_hooks`/chained-hook handling `H2`, bounds-checked multi-frontier external-channel diagnostics `R2-M1`, plain-English "best reachable value" messages, honest `truncated: true`), `specula.reputation.v1` (contiguous tiers + 1-hop integer rational spillover + `scores`/`tiers` JSON parity `H4`), `specula.rpg.v1` (overflow-checked monotonic XP curve up to `MAX_LEVEL = 999` + safe derived-stat AST rejecting dynamic crossing `clamp` bounds `R2-M3` + perks/equipment), `specula.voice_pack.v1` (BCP 47 `rsplit_once('-')` fallback + honest `evaluate_project_speech`), and zero-dep `StoryLookup` trait (**37/37** tests PASS).
- **Part 6 audio (`a7bc2ac0`, `2d253346` — `crates/specula-audio`):** pure safe zero-dep formant/prosody babble synthesizer (`[-20.00, -20.00] LUFS`, max `-2.76 dBTP`, `0` clips across 7 timbres × 6 moods × 8 manners) + presentation-only `LipFlapEnvelope` (and `from_pcm`), downstream `VoiceProvider` & `MusicSetProvider` traits (clamped `-48..=+24 dB` combined voice gain, finite trim checks `L3`), `MusicSet` BS.1770 auditor (`<= -70.0 LUFS` silence & `n.min(want)` stream-read clamp `L3`), and 2 calibrated procedural starter sets `fantasy_acoustic` (`0.11 LU` spread) & `synth_scifi` (`0.19 LU` spread) covering 5 core moods (**141/141** tests PASS).
- **Part 6 engine host & `specula-sdk`-only modules (`9752d82c`, `c5e6fec7`, `8298acab`, `a60bd97b`, `ca4ed071`, `bdb64a94`, `2d253346`, `737a1f45`):** registered `FileKind::{Story, Reputation, Rpg, MusicSet, VoicePack}`; added 4 bounded off-thread MCP tools (`story_check`, `voice_status` enforcing the owner's 2026-11-16 speech honesty rule with per-line trim/gain, DC-mean subtraction & per-10ms AC-RMS, `<= 120 s` WAV/Ogg duration cap `R2-H1`, locale/target-line-scoped `MAX_VOICE_VERIFY_FILES = 256` & `MAX_VOICE_AUDITS = 2` `R2-H2`/`M4`, `music_set_check`, `music_set_play`) + `audio_preview` babble + `audio_levels` `voice_lip_flap` (`M3`); added `AudioService::set_voice_provider`/`set_music_set_provider` (`M2`), race-free off-thread `ProjectAudioSnapshot` voice index, deferred shell `music_set` parsing honoring `loop_start_frame`/`loop_end_frame` (`R2-H4`/`M6`), and generation-guarded voice envelope clearing (`R2-M4`); added `specula-ludus` `music_set`/`captions` + `shell.rs` Caption Bar/toggle, live presentation-only `caption.lip_flap` (`M3`; direct scene-entity jaw rig binding deferred) & Voice/Music Directors (`world_hash` invariant, no `music.*` leak in `shell.shown` `M6`); added optional `specula-sdk`-only modules `games/{fama,gradus,fabula}` (47 workspace crates total, C ABI v1 untouched, `H3` `gradus` `free: true` gated on `e.from == "fabula"`, `H4`/`R2-H3` boot+init seeding on both `fama` and `gradus` + automatic choice refresh in `fabula` & `colloquium`) + additive backwards-compatible `colloquium`/`quaestio` seams + 7-module multi-ending RPG host proof (**32/32** module tests PASS, `exemplum` 5/5 PASS); tightened `toolscope.rs` family briefs (`families_bytes = 15,168 B`, `1,216 B` headroom under `MAX_CATALOG_BYTES = 16,384 B`) so all 244 hosted-game tools stay on 1 catalog page (`17,661 B` total JSON).
- **Part 4/5 review hardening & 5/5 Bucket A UX closures (`e6365303`, `d8635328`, `05dacad6`, `66c1ee94`, `737a1f45`):** closed all 5 Bucket A UX items (scoped `style.json` roles + `exemplar_take` `colors`/`use_kind_colors` including all 10 `landform`/`water` splat kinds, `waterfall` gradient `M5`, `tree` leafage & all 5 `plant` texgraphs `R2-M2`, and `Kind::over` explicit `false` `L1`; `MINIMAL_STYLE_HINT` covering all 21 plan roles; seeded `anim_{get,check,set,filmstrip}` cache hits `L1`; structured `anim_set.properties.clip` sub-schemas `L1`; tuned `neutral_rig()` + landform/water `skirt` option/facts incl. `mountain_river` `skirt: "none"` `L2`); closed Part 4 findings (`N1` A13 §3 chest caliper-bounded box-lerp contour `+1.32%/+0.94%` breadth / `+0.01%/-0.09%` depth / `-1.34%/-0.06%` girth & 4,476 worsts `+2.29%/+0.34%/-5.76%`; `N2`/`M7` Male + Female `bend.rs` sweeps: rest `self_ix=0, flip=0`, functional-ROM `44/44` strict Male & `0` self-ix/flips `44/44` / `42/44` strict Female + `167.72°` fold on `hip_{l,r}_flex_42`, full-ROM `87` Male / `76` Female violations; `N3` `Homo::forma_marks()` + bideltoid + genuine mesh-derived `MeshCrotch`/`MeshArmSpan`; `F8`, `F9`, `F11`/`N12`/`F14` O(valence) `subdiv2_pos_at` `72–150 ms`, `F12` linear-metre `lod.rs`, `F13` `HeadLandmarks::pt -> Option`, `F15` Heskestad `-1.02*D`); closed Part 5 findings (`N4` H10 `<= 1.14 SD`, `67%–92%` in `±1 SD`; `N5` tarantula `C7 1.15–1.17`; `N6` `Clip::off_ground` JSON spoof rejection; `N7` primary-skeleton anatomy tests; `N8` `grey_wolf` Samuels 2013 unification; `N9` `223.7 N/m²`; `N10` derived Beaufort & `preset:open_sea`; `N11` C2 non-cursorial & elephant stride laws; 4 missing Stage Q species `tiger`/`leopard`/`pig`/`rat` -> **78 kinds / 315 pinned rows**; `meadow_grass <= 6` tris + E3 blades; `specula-anim` **145/145** `L4`; `§11.1`/`§11.2`/`§11.4`/`§11.6` closures).

**What was verified & how:**
- **Final full workspace gate (`examen gate --all` on `737a1f45`, `rustc 1.100.0`, RTX 4090 Laptop GPU, exit `0`, 2h14m27s):** `tests` **5,387 passed / 0 failed** (`drivers_not_loaded: 0`); `repeat-1..5` (16 threads) **5/5 exit 0**, **1,586** tests each, **0 flakes**; `slow-workers` (30 ms delay) **1,586/1,586 exit 0**; `speed` **44/44** named speed tests across 12 crates **exit 0** (load factor `1.36×–1.56×`); `clippy` + `clippy-linux` (`-Dwarnings`) **exit 0**; `build-debug` + `build-release` **exit 0**.
- **GPU/desktop live checks (`examen live`, 0 failures):** full **74/74 PASS** (`C:/lv/p6-live` on `ca4ed071` 72/74 + `C:/lv/p6-live2` on `bdb64a94` 2/2: `toolscope_check` `244` tools on 1 page `17,661 B`, `edswarm_check` `cpu_frame_p95_ms` `0.475 -> 0.549 ms`, `0` validation errors) + **14/14 PASS** (`12m12s`) affected live re-run on final code commit `737a1f45` (`C:/lv/p6-live-final`: `a11y_check`, `anim_check`, `audio_check`, `determinism_check`, `foliage_check`, `gmods_check`, `grass_check`, `model_gallery`, `project_check`, `save_check`, `toolscope_check`, `ui_check`, `new_project_check`, `sprite_check`).
- **Blind cold-agent proof (`0` repo files read; `--audio null` + RTX 4090) & two independent Adversarial Review rounds (`#461`, `#470`):** proved all Part 6 tools & Bucket A UX items live, then closed all 16 Round 1 findings (`H1`–`H4`, `M1`–`M7`, `L1`–`L5`) and all 10 Round 2 findings (`R2-H1`–`R2-H4`, `R2-M1`–`R2-M4`, `R2-L1`–`R2-L2`) with regression tests.

**What was NOT verified, named limits & deferred items:**
- **Local branch `m6-part6` is NOT pushed** (awaiting owner merge/push word; `main` remains untouched at `841b5c05`).
- **Single-GPU host limit:** Intel iGPU 20-specimen `perf_frame` (`§11.5`) and `gi_check` iGPU tier-low default remain pending a dual-GPU / Linux / macOS host; `§11.3` visual review used representative sheets and cold-agent captures rather than 78 individual `studio_sheet` PNGs.
- **Minor non-blocking UX follow-ups:** `orient.rs` `initialize.instructions` still prints `"No project is open"` under `--project <dir>` (while `tools_catalog {}` reports it open); optional `story_schema` helper tool; direct entity-speaker rig jaw-bone binding from `sample_lip_flap`; biped `walk` ~35–40° A-pose arm carry (tracked for Part 11b).

**Where things stand & next step:**
Local branch `m6-part6` (final code `737a1f45` + final docs) holds complete, twice-adversarially-audited M6 Part 6 + Part 4/5 review hardening + 5/5 Bucket A UX closures with final `examen gate --all` (`5,387/5,387`, 0 flakes) and `examen live` (`74/74` full + `14/14` final affected) green. Next: merge `m6-part6` into `main` & push on owner approval, then proceed to **M6 Part 7** (*Sepulcra*'s maps 2 and 3).

---

## Rotated from HANDOFF.md on 2026-12-15 (2026-12-14 Part 7 handback, word for word)

### 2026-12-14 — M6 Part 7 handback (merged into `main` at `f7083dff`)

**What changed & why (local branch `m6-part7` branched from `main` at `5534806e`, final code commit `f69cc432` + final reconciled docs):**
All M6 Part 7 deliverables ([docs/design/SEPULCRA_MAPS.md](docs/design/SEPULCRA_MAPS.md), [docs/design/PART7_EXIT.md](docs/design/PART7_EXIT.md)) — 6-face cube maps, closed 2026-11-24 elemental rulings, 1,000-seed balance sweeps, live Parts 4–6 dogfooding, cold visual audit (`S1`–`S8`), Adversarial Review Rounds 1 & 2 (`15 + 4` findings), and 4 `examen live` fixes — are implemented, verified, and landed cleanly on local branch `m6-part7` (**not yet pushed**; `main` untouched at `5534806e`):
- **6-face cube rules & Map 1 parity (`28d200a5`, `c7590e46` — `games/sepulcra`, 177/177 tests):** added `Face::Bottom`, 6-face rim links & shortest-path BFS/Dijkstra routing, data-driven `BiomeTheme`/`MapCatalog`, and closed both 2026-11-24 elemental rulings (`3.0 m` `Tumidus` blast; `roots_burn` + `Sylva` `ward_roots` & Save v4) while keeping Map 1 (`slab_01`) and `data/proving/` bit-identical (`STATE_VERSION_PLAIN = 1`, hashes, replays, Lex parity, 8 legacy effects).
- **1,000-seed release balance sweeps (`957f09ff`, `21f2d2c2` — 9,000 runs total):** Map 2 Frozen Wasteland (`map_2`, 6 frost stones + 4 frost mobs) **`91.2%`** (`912/88`; `no_air`/`full_block`/`none` `0.0%`); Map 3 Volcanic Rift (`map_3`, 7 volcanic stones incl. `Sylva` + 5 volcanic mobs incl. `Tumidus`) **`92.6%`** (`926/74`) vs **`47.9%`** (`479/521`, `-44.7 pp`, `5.1×` lower mean tombstones, `6.6×` more root ignitions) without `Sylva`, with `no_air`/`full_block`/`none` `0.0%` and `0/0` stranded/Furor.
- **Live Parts 4, 5 & 6 dogfooding + app integration (`74265e52`, `7c05c16d`, `2bb6fe2b`, `85fa44d6`, `9bf6194a`, `a87ac860`, `f69cc432` — `games/sepulcra-app`, 134/134 tests):** 29 Frost/Volcanic recipes & 9 rigged mobs with `graphs.creature` anim sets (`85` studio assets, `14` rigged GLB round-trips); active Effectus WCAG 2.3.1 Flash Governor; 8 elemental SFX + 3 BS.1770 `music_set` packs (`map1_set` `-29 LUFS` headroom, Frost/Volcanic `-24 LUFS`); `campaign.story.json` babble narrator (skippable via `Action::Cancel`, Map 1 `intro.json` flyover subtitles preserved); 521-key `en`/`de` localisation (`OnceLock`-cached built-in keys avoiding engine-thread stalls, `MAX_KEYS = 8,192`, `MAX_STYLE_SUBJECTS = 256`); full `-84°..+86°` orbit + slab AABB clamp, underside fill light & lifted fog occlusion, dynamic build bar/radial menu (incl. `Shape::Gust` for `Ventus`), 6-face `Faces` bar, and accurate occluded screen-edge threat arrows.

**What was verified & how:**
- **Workspace gate (`rustc 1.100.0`, RTX 4090 Laptop GPU):**
  - Single-shot `examen gate --all --jobs 6` **PASSED** on `a87ac860` (`exit 0`, 1h31m13s: `5,427/5,427`, 5/5 repeats `1,586/1,586` `0` flakes, `slow-workers` `1,586/1,586`, `44/44` speed `1.38×–1.87×`, `clippy` + `clippy-linux` `0` warnings, debug + release).
  - Final code commit `f69cc432`: `examen gate --all --jobs 6` (`1h48m23s`) passed `tests` **5,427/5,427** (`drivers_not_loaded: 0`), `repeat-1..5` **5/5** (`1,586/1,586`, `0` flakes), `slow-workers` **1,586/1,586**, `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` (only `speed` aborted on transient ~16× laptop throttle); immediate `examen gate --only speed --jobs 6` on `f69cc432` **PASSED (`exit 0`, 1m15s)** across all **44/44** named speed tests (**12** crates, factor `1.33×–1.67×`).
- **GPU/desktop live checks (`examen live`, 26/26 PASS, `0` failures, `0` Vulkan validation errors):** `22/26` PASS on `a87ac860` (`C:/lv/p7-live-final`) + **7/7 PASS (`15m38s`)** affected re-run on `f69cc432` (`C:/lv/p7-live-fix`: `a11y_check`, `audio_check`, `l10n_check`, `sepulcra_play`, `studio_check`, `timeline_check`, `ui_check`).
- **6 live RTX 4090 captures (`9bf6194a`, `validation_errors=0`) & audits:** title map select, Map 1 top, Map 2 top/bottom, Map 3 top (`Sylva` cyan root vs burning roots) & bottom; cold `sight-skeptic` (`S1`–`S8`) + Adversarial Review Rounds 1 (`15`) & 2 (`4`) + 4 live-check defects all closed.

**What was NOT verified, named limits & next step:**
- **Local branch `m6-part7` is NOT pushed** (`main` remains untouched at `5534806e`; awaiting owner merge/push word).
- **Single-GPU host limit:** Intel iGPU verification still pending a dual-GPU/Linux/macOS host.
- **Next:** merged into `main` at `f7083dff`; M6 Part 8 is now complete above on `m6-part8`.


---

## Rotated from HANDOFF.md on 2026-12-16 (2026-12-14 Part 8 handback, word for word)

### 2026-12-14 — M6 Part 8 handback (merged & pushed to `origin/main` at `1465cba9`)

**What changed & why (developed on `m6-part8` off `f7083dff`, final code commit `d3874b3c` + exit docs, merged & pushed to `origin/main`):**
All M6 Part 8 deliverables ([docs/design/SHIP.md](docs/design/SHIP.md), [docs/design/PART8_EXIT.md](docs/design/PART8_EXIT.md)), all four M5 performance follow-ups, the folded [docs/ROADMAP.md](docs/ROADMAP.md) module-build isolation + Job Objects + note `WriterAuthority` items, four Part-9-accelerating seams (`P9-A`..`P9-D`), and two independent Adversarial Review rounds (`7` Round 1 + `5` Round 2 findings + 1 gate-caught regression) are implemented and verified across **50 zero-dependency workspace crates**:
- **Asset packs & zero-bypass licence gate (`64de5dc2` — `crates/specula-pack`, 19/19 tests):** deterministic `.spak` v1 archives (DEFLATE/Stored, IEEE CRC-32, Windows CNG SHA-256 seals, delta patches + tombstones, NTFS reparse-point refusal), `PackStack` (`Base`/`Patch`/`Mod`/`Loose`) & `AssetSource` VFS (`P9-A`), `specula.licenses.v1` SPDX validator + `LICENSES.txt`, and `games/sepulcra/licenses.json` (181/181 assets, `787,614 B -> 227,186 B`, `-71.2%`).
- **Stripped runtimes & `specula export` (`480702fb`, `90126d19`, `ea9c40e0`, `0e68df8b`, `d3874b3c`):** feature-gated `specula-logic` (`default = ["build"]`), `specula` (`default = ["agent", "editor"]`, `steam`), `sepulcra-app`, and new `#![forbid(unsafe_code)]` `crates/specula-player`. Release sizes: `sepulcra.exe` `47.27 -> 25.45 MiB` (**`-46.2%`**, `+34.7 KB` w/ Steam); `specula-player.exe` `22.99 MiB` vs `44.77 MiB` full `specula.exe` (**`-48.6%`**, `+34.2 KB` w/ Steam). `specula export` CLI enforces zero-bypass licences, `--check` zero-write dry runs, `--patch-against` delta packs, `--out` overlap refusal, output hygiene, per-user module builds, `release.json` (`specula.release.v1`, `mod_api_version: 1`, `P9-D`), non-link confinement, and strict `release.json` seal verification (unlisted `patch_*.spak` never auto-mounted); `ship_strip` 5/5 PASS unsandboxed with **0 listening TCP ports** verified via OS TCP table.
- **Optional Steamworks (`9c9db818` — `crates/specula-steam`, 15/15 tests):** zero-dep runtime-loaded `steam_api64.dll` via `Library::open_beside_exe` (zero `raw-dylib`), offline-first `Achievements`, `CloudSaves`, and `SteamInput`, proved against a real compiled mock `cdylib` (`tests/mock_ffi.rs`).
- **Shipping basics, soak & Deck pre-flight (`ae47e7dc`, `de64297a`, `4ab8bb9d`, `a14c1bd3`, `0e68df8b`):** Win32 `WindowMode::{Windowed, Borderless, Fullscreen}`, 14 shipping settings in `specula-ludus`/`shell.rs`/`user_settings.rs` (`0` `ui_check` errors at 800p/1080p; 12 live + `vsync`/`resolution_scale` persisted), scrubbed `specula.crash.v1` + `examen crash-triage`, 100% gamepad `controller_deck` (2/2), `examen soak` (`9,600` ticks across Maps 1–3 + `soakmod`, `save_roundtrip_exact: true`, `0` leaks), and `examen release-check --gpu --release` (`0` perf budget errors, `0` UI errors, `16.67 px` min font at 800p, `0.397 ms` window GPU, `10.64 ms` p95 pacing, 3 visually verified 800p PNG captures in `gallery-full/2026-12-14-m6-part8-exit/`).
- **M5 four perf follow-ups & folded security items (`605fc878`, `db56ee7f`, `472fc6f1`, `0e68df8b`):** closed all 4 M5 perf items (`Library::prepare_specs`, off-thread `project_put_all`, fresh `< 2 s` content hashes, split `ProjectDisk::refresh`); moved every module build outside the project folder into the per-user operator folder with `.specula-used` whole-folder `Category::Modules` age-pruning; wired `specula_sys::job::JobObject` (`P9-C`), note `WriterAuthority` (`by_authority`), and `specula_protocol::auth::Authenticator` (`P9-B`, with cross-token `resume_token` hijack block).

**What was verified & how:**
- **Full workspace gate (`d3874b3c`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** `examen gate --all --jobs 6` passed `tests` **5,518/5,518** (`exit 0`), `repeat-1..5` **5/5** (`1,611/1,611`, **0 flakes**), `slow-workers` **1,611/1,611**, `clippy` + `clippy-linux` (`0` warnings, plus all 6 stripped/Steam clippy permutations `0` warnings), `build-debug` + `build-release`; immediate `examen gate --only speed --jobs 6` **PASSED (`exit 0`, 1m 12s)** across **44/44** speed tests (`1.16×–1.24×`, clearing 1 transient cold tick-0 blip on untouched `elementa`).
- **Soak, release-check, guards & live checks:** `examen soak --tier short --ticks 3000 --release` **PASS** (`9,600` ticks in `40.7 s`, `0` leaks); `examen release-check --gpu --release` **PASS** (`0` budget/UI errors); `ship_strip` **5/5** unsandboxed (`0` TCP ports); all 12 guard suites **44/44**; `examen live --only new_project_check,launcher_check` **2/2 PASS**.

**What was NOT verified, named limits & next step:**
- **Honest limits:** Intel reference iGPU not present on this RTX 4090 laptop (`reference_igpu_verified: false`); `specula-steam` tested against mock `cdylib` rather than a live Steamworks App ID; `vsync` (FIFO) and `resolution_scale` are persisted/surfaced rather than dynamically reconfiguring swapchain/render-target scale yet.
- **Next:** proceed to **M6 Part 9** (per-agent tokens & mods/outside extensions, directly on top of `P9-A`..`P9-D`).


---

## Rotated from HANDOFF.md on 2026-12-16 (2026-12-15 Part 9 handback, word for word)

### 2026-12-15 — M6 Part 9 handback (merged & pushed to `origin/main`)

**What changed & why (developed on `m6-part9` off `1465cba9`, final code commit `777a9470` + exit docs, merged & pushed to `origin/main`):**
All M6 Part 9 deliverables ([docs/design/CLOUD_SWARMS.md](docs/design/CLOUD_SWARMS.md), [docs/design/MODS.md](docs/design/MODS.md), [docs/design/EXTENSIONS.md](docs/design/EXTENSIONS.md), [docs/design/PART9_EXIT.md](docs/design/PART9_EXIT.md)), two independent Adversarial Review rounds (**50** Round 1 + **28** Round 2 = **78** findings closed), and 2 gate-caught fixes are implemented and verified across **51 zero-dependency workspace crates** (`84` files, `+32,816 / -691` LOC):
- **Track A — Per-agent tokens, remote hardening & Windows SChannel OS TLS (`cffe5909`, `253e86a7`, `b647200c`, `f70514c1`, `e18751b7`):** OS CSPRNG (`specula_sys::random`, `bcrypt.dll` / `/dev/urandom`), Windows SChannel TLS 1.2/1.3 (`specula_sys::tls` via `secur32`/`crypt32`/`ncrypt`, `33/33` `specula-sys` tests), protocol `SessionAuth` (`Capabilities`, `RateLimits`, `world_scopes`, strict `Host`/`Origin`, bare pre-auth `401`, live `token_id` role downgrade, `DeadlineTcpStream` post-handshake deadlines, `KillSwitch`; `66/66` `specula-protocol` tests), `specula token new|list|revoke` & non-loopback `--bind` hard-gated on both tokens + TLS (recommending Tailscale/SSH/WireGuard tunnels first), per-token quotas (`ratelimit`), 64-agent `FairQueue`, generic host-path scrubbing + `artifact_read` (`remote_hygiene`, `remote_path_guard` `8/8`), structural `world_scopes` rollback in `write_policy` + full `playtest_run` enforcement, and `Channel::Door` + `security_kill_remote` (`cloud_swarm_e2e` `6/6`).
- **Track B — Dual code-mod sandboxes, opt-in mods & outside extensions (`cffe5909`, `253e86a7`, `b647200c`, `f70514c1`, `e18751b7`):** new 51st crate **`specula-wasm`** (`#![forbid(unsafe_code)]`, `SIMULATION` deterministic, zero-dep WASM 1.0 + sign-ext + trunc-sat + bulk-memory + canonical-NaN floats + proportional fuel + real `rustc --target wasm32-unknown-unknown` E2E test, `21/21`; `wasm32-unknown-unknown` pinned in `rust-toolchain.toml` + CI) as **default** code-mod sandbox (`allow_code_mods: true`); opt-in Windows OS sandbox (`allow_native_code_mods: true`) via `OsProcessSandboxHost` + `#![forbid(unsafe_code)]` `specula-mod-host` (AppContainer / Restricted Token + Low-IL `S-1-16-4096` + `TokenMandatoryPolicy=NO_WRITE_UP` + `JobObject` + WER crash-dialog suppression + deadline `stdin` writer thread + `TAG_BOOT` anti-downgrade; `66/66` `specula-logic` tests); `specula.mod.v1` manifests/resolver/packer (`specula-pack` `27/27`, `specula mod pack|check|list`, `mod_list`/`mod_conflicts`, `--no-mods`, cascading quarantine in `specula-player` `7/7`, *Sepulcra* opt-in data-mod support, `mod_sandbox_e2e` `6/6`); formalized outside-extensions contract (`external_consumer` `5/5`, zero `Cargo.lock` changes).
- **Gate-caught fixes (`777a9470`):** fixed an async-sync race in `project_engine.rs` (`project_put`/`project_remove` skipping `refresh` while `ProjectSync` is in flight + no double refresh) and scoped `status` import in `mod_sandbox_e2e.rs` for Linux `clippy`.

**What was verified & how:**
- **Full workspace gate (`777a9470`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** `examen gate --all --jobs 6` passed `tests` **5,672/5,672** (`exit 0`, `+154` tests vs Part 8), `repeat-1..5` **5/5** (`1,654/1,654`, **0 flakes**), `slow-workers` **1,654/1,654**, `clippy` + `clippy-linux` (`0` warnings, plus stripped `--no-default-features` & `wasm32-unknown-unknown` clean), `build-debug` + `build-release`; immediate `examen gate --only speed --jobs 6` **PASSED (`exit 0`, 1m 28s)** across **47/47** named speed tests across all **12** crates (`1.34×–1.58×`, clearing 1 transient post-relink tick-0 blip on untouched `elementa`).
- **Guards:** all 13 workspace guard suites **58/58 PASS** (including `ship_strip` `5/5` with `0` TCP ports, `remote_path_guard` `8/8`, `clock_guard` `10/10`, `zero_dep` `1/1`, `dll_owners` `1/1`, `determinism_lints` `4/4`) plus `specula-examen` doc guards **7/7** & unit tests **87/87**.

**What was NOT verified, Part 13 macOS/Linux carryover & next step:**
- **Part 13 OS carryover** (tracked in [docs/ROADMAP.md](docs/ROADMAP.md#part-9-os-carryover-checklist-for-part-13-macos--linux)): macOS `Network.framework` TLS, `SecRandomCopyBytes`/`CommonCrypto` SHA-256, macOS Seatbelt & Linux namespaces/`seccomp-bpf` native-mod sandboxes, Linux tunnel-only enforcement, and native ARM64/Linux `specula-wasm` parity.
- **Honest limits:** automated SChannel TLS tests use an ephemeral CNG self-signed cert on loopback rather than a live WAN multi-host Claude swarm; Intel reference iGPU still unrun on this RTX 4090 laptop.
- **Next:** merged & pushed to `origin/main`; proceed to **M6 Part 10** (the shader language).


---

## Rotated from HANDOFF.md on 2026-12-16 (2026-12-15 Part 10 & Fast Gate handback, word for word)

### 2026-12-15 — M6 Part 10 & Fast Gate handback (merged & pushed to `origin/main` at `1861220a`)

**What changed & why (`m6-part10` `cacba1ed` + `m6-fast-gate` `962ae2da` + thermal cap `779e89c9`; [docs/design/SHADER_LANGUAGE.md](docs/design/SHADER_LANGUAGE.md), [docs/design/PART10_EXIT.md](docs/design/PART10_EXIT.md)):**
All M6 Part 10 deliverables, two independent Adversarial Review rounds (Round 1: 11 compiler/MSL/validator + 6 runtime/MCP + 7 Challenger findings closed; Round 2: 2 Reviewer Medium + 2 Challenger Critical/Medium findings closed, including `nvoglv64.dll` unreachable `BLENDED+TEXTURED` custom surface variant and background pipeline build settlement), and the fast-gate build/test optimizations are merged and full-gated across **52 zero-dependency workspace crates**:
- **`crates/specula-shader` (Crate #52):** `#![forbid(unsafe_code)]`, zero third-party deps, `SIMULATION` deterministic with identical `clippy.toml` (`specula_core::dmath` for folded float math), **22/22** unit tests PASS. Full compiler pipeline: lexer, parser, `#[cfg(...)]`/`use` module resolver, order-independent `std430` type-checker/IR lowering (`#[flat]`, non-void `discard;`, `i32::MIN`, dead-input elimination), `#[shader(surface)]` / `#[shader(post)]` expander (omitting `v_tint` location 4), pure-Rust SPIR-V 1.6 (Vulkan 1.3) + MSL 3.x emitters, and built-in validator (`SpirvSummary::execution_models`, `check_raptorlake_guards`, `check_custom_surface_guards`).
- **84-file GLSL -> `.spesh` port & `examen shaders`:** ported all **84** GLSL files (**26** shared modules + **58** entry stages) to `.spesh`, retired all 84 GLSL files and `crates/specula-gpu/shaders/build.sh`, and implemented pure-Rust `examen shaders` (`58/58` `spirv-val.exe --target-env vulkan1.3`, `58/58` MSL 3.x emission, `58/58` bit-for-bit `.spesh` -> `.spv` sync in `shader_sync.rs`, `7/7` `std430` ABI checks in `shader_abi_tests.rs`).
- **`specula-gpu` runtime & `crates/specula` MCP integration:** `AdapterInfo::vendor_name()`, `Gpu::system_info()`, atomic `reload_builtin_shader` / `reset_builtin_shader` / `register_custom_shader` / `register_custom_surface` / `unregister_custom_shader` / `set_active_custom_surface` / `set_active_custom_post` (**9/9** `shader_runtime` tests PASS), plus MCP tools (`shader_schema`, `shader_list`, `shader_check`, `shader_reload` under `Site::ShaderReloadBuiltin`), enriched `engine_info`, `FileKind::Shader` (`assets/shaders/*.spesh`), `.spak`/`specula.licenses.v1` export checks, `write_shaders` toolkit, and `MemoryLoader` + `Engine::offload`.
- **Fast gate (`m6-fast-gate` `962ae2da` + `779e89c9`):** `[profile.dev] debug = 0` (`target/debug` `219.1 GB -> 43.5 GB`, **`-80.1%`**), `opt-level = 2` for 8 hot crates, `[profile.release] codegen-units = 16` + `[profile.dist]` (`codegen-units = 1`), zero-dep parallel binary scheduler in `tools/examen/src/parallel.rs` (compile once, longest-job-first via `timings.json`, 16-thread thermal/RAM pool cap, single GPU slot, zero-relink binary reuse across `repeat`/`slow`/`speed`), MinGW `emutls` spinlock guards & BVH `Mesh::face_turned_in()` in `specula-formae` (`946 s -> 160 s`), and sharded sweeps in `specula-formae`, `specula-model`, `specula-exemplaria`, and `specula`.

**What was verified & honest limits:**
- **Full workspace gate on merged `main` (`779e89c9`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `70.9 min` cold rebuild vs `139 min` cold / `96 min` warm before; `~41–44 min` projected warm):** `tests` **5,819/5,819** (`19.9 min` parallel exec vs `49.3 min` serial before), `repeat-1..5` **5/5** (`11.6 min`, **0 flakes**), `slow-workers` **PASS** (`257 s`), `speed` **47/47** across all **12** crates in **`63 s`** (zero relink, vs `5.2 min` before), `clippy` + `clippy-linux` (`0` warnings, plus stripped `--no-default-features` clean), `build-debug` (`197 s`) + `build-release` (`399 s` vs `10.7 min` before).
- **RTX 4090 Laptop GPU parity (`shader_parity.rs`):** **12/12** scenes covering all **58** shader stages passed vs pre-port `glslc` baseline with `diff_pixels=0`, `worst_ch_diff=0`, exact ID-buffer CRCs (`p10`, `p11`, `p12`), and **0** Vulkan validation errors.
- **`intel_igpu_verified: false`:** no Intel RaptorLake iGPU hardware was present on this machine; `check_raptorlake_guards` / `check_custom_surface_guards` enforce structural `v_tint` and GI `DontUnroll` invariants pending real Intel iGPU run.
- **Next:** merged & pushed to `origin/main` at `1861220a` (branches cleaned up); see **2026-12-16** above and [docs/design/PART11_11B_HANDOFF.md](docs/design/PART11_11B_HANDOFF.md) for **M6 Part 11 + Part 11b**.

---

## Rotated from HANDOFF.md on 2026-12-17 (2026-12-16 Part 11c Wave A checkpoint, word for word)

The page's "Right now" heading then read: (2026-12-16: M6 Part 11c Wave A verified & archived on `m6-part11c` at `daa62ee4`; paused cleanly ahead of Wave B — read `docs/design/PART11C_WAVE_B_HANDOFF.md`)

### 2026-12-16 — M6 Part 11c Wave A checkpoint (branch `m6-part11c`, paused cleanly ahead of Wave B)

**What changed & why (`m6-part11c` off `main` `0bb22c37`, Wave A code finalized at `daa62ee4`; [docs/design/REALISM_SIGHT_HANDLES.md](docs/design/REALISM_SIGHT_HANDLES.md), [docs/design/LIVING_CHARACTERS_FOUNDATIONS.md](docs/design/LIVING_CHARACTERS_FOUNDATIONS.md), [docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md)):**
All 7 owner rulings for M6 Part 11c were locked as **Option A** (2026-12-16), and **Wave A** (Visual Realism + Pillars 1–3 + shared Wave B anatomy/landmark/zone/71-bone foundations) is implemented, adversarially reviewed (4 P0 / 11 P1 / 6 P2 fixed), and visually cleared by cold `sight-skeptic` Pass 3 (`GO`, `0` P0s) on RTX 4090:
- **Realism, Hybrid Surface Tier & Hair/Fur Cards (`specula-gpu`, `specula-shader`, `specula-model`, `crates/specula/src/models.rs`):** zero-extra-sampler Skin SSS wrap + NaN-guarded `skin_light` + ORM AO (`mr.r`) in `mesh_frag.spesh`; alpha-tested layered strand hair/fur cards (`pilus.rs`, `texgraph.rs`, `hair_frag.spesh` with `card_ao`, roughness scaling, smooth crown-meridian anime angel-ring band, `ClampToEdge`); deferred post-ops/post-paint procedural UV-atlas baking (`atlas_bake.rs` human skin/pores/blush/iris-sclera + disjoint-UV creature coats, V-flipped `map_head_uv`, `MAX_MODEL_GPU_BYTES` budgets); adapter-tier `SurfaceTier` dispatch (`auto` -> `512²` `atlas` on discrete GPUs, `256²` `parts` on iGPU/virtual).
- **71-Bone Hands, 36 Fine Facial Knobs & Wave B Anatomy Foundations (`specula-model`, `specula-anim`):** opt-in `hands: true` 15-bone/hand rig (`71` bones total, preserving 19/29/41 bit-for-bit); single-source `specula_model::knobs` exposing all 36 `facies::Face::table()` knobs + 14 macro shorthands on `homo_body`/`homo_head`; persisted `ModelLandmark` table & `AnatomyFacts` on `ModelExtras`; anatomical zone tags on `homo/forma.rs` and `nervus/planum_data.rs`.
- **Semantic Map Zoom, Proximus Anomalies & Schema-Derived `driven_by` (`specula-model::nervus`, `crates/specula/src/nodes_view/`):** unified `sight_nodes` on `nervus::inspect`, zoom levels `L0..L3`, pure-CPU anomaly triggers + `auto_closeups`, and round-trip-tested `driven_by` knob breadcrumbs.
- **Archived Wave A showcase:** all **5** Pass-3 RTX 4090 sheets are archived in [docs/gallery/README.md](docs/gallery/README.md) (`2026-12-16-m6-part-11c-wave-a-uv-atlas-skin-sss-hair-cards`, full-resolution PNGs + `WAVE_A_SUMMARY.json` in gitignored `gallery-full/`).

**What was verified, honest limits & exact next step (Wave B):**
- **Verified on `daa62ee4` (`rustc 1.100.0`, RTX 4090 Laptop GPU):** `examen shaders --check --external-val` **60/60 PASS**; `cargo clippy -p specula-model -p specula-gpu -p specula-exemplaria -p specula --all-targets -- -Dwarnings` **0 warnings**; `cargo test -p specula-model -p specula-gpu -p specula-exemplaria --lib` **765/765 PASS** (+ `nodes_view` 53/53); `part11c_wave_a_captures` **2/2 PASS** (`validation: true`, `vulkan_validation_errors: 0`, `31` frames); cold `sight-skeptic` Pass 3 **`GO` (`0` P0s)**.
- **Honest limits:** full workspace `examen gate --all` runs at Wave B exit (not yet run on `daa62ee4`); `intel_igpu_verified: false`; non-blocking visual P1/P2 polish notes are listed in [docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md).
- **Next:** start **M6 Part 11c Wave B** directly on top of `m6-part11c` (do **not** reset/squash Wave A commits) following [docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md) and [docs/design/LIVING_CHARACTERS_FOUNDATIONS.md](docs/design/LIVING_CHARACTERS_FOUNDATIONS.md): 4 disjoint lanes (Pillar 5 `vestis` garments/skin-masking/live secondary motion, Pillar 4 Look Ledger + Oklab slot mixing, Pillar 6 Character DNA + `[envelope]`, Pillar 7 multi-actor Gaze/Grip/Mount IK + `anim_check`) -> RTX 4090 Wave B showcase -> cold `sight-skeptic` -> 2 Adversarial Review rounds -> `examen gate --all` -> owner merge/push approval.

---

## Rotated from HANDOFF.md on 2026-12-17 (2026-12-16 Part 11 & Part 11b handback, word for word)

### 2026-12-16 — M6 Part 11 & Part 11b handback (merged & pushed to `origin/main` at `0bb22c37`)

**What changed & why (`m6-part11-11b` off `main` `a4afbd47`, code finalized at `854f52d1` + historical gallery & exit docs; [docs/design/RENDER_BACKEND.md](docs/design/RENDER_BACKEND.md), [docs/design/ANATOMY_HAIR_EXPRESSIONS.md](docs/design/ANATOMY_HAIR_EXPRESSIONS.md), [docs/design/PART11_EXIT.md](docs/design/PART11_EXIT.md), [docs/design/PART11B_EXIT.md](docs/design/PART11B_EXIT.md)):**
All M6 Part 11 and Part 11b deliverables, 3 cold `sight-skeptic` visual inspection passes (`PASS WITH MINOR NOTES`, `0` P0s), and 2 independent Adversarial Review rounds (Round 1 committed `2b239a90`; Round 2 committed `854f52d1`) are implemented and verified across **52 zero-dependency crates** (`rustc 1.100.0`, RTX 4090 Laptop GPU, Vulkan validation enabled with `0` errors):
- **Part 11 (`specula-gpu` inner interface):** refactored `specula-gpu` around an internal `RenderBackend` trait + `backend/vulkan/` split while preserving the single public `Gpu` facade; shared backend-agnostic `format.rs`, pure-CPU `RenderGraph` IR (`MAX_GRAPH_PASSES = 64`), and `frame_plan.rs`; added cross-OS `backend/null` (`NullBackend`) contract suite (`157/157` `specula-gpu --lib`), `no_vulkan_identifiers_outside_vulkan_backend` guard, dynamic `SystemInfo::gpu_backend`/`shader_target`, and `60/60` `.spesh` shaders (`spirv-val` + MSL 3.x + `8/8` ABI).
- **Part 11b human & creature anatomy + visible `sight_nodes`:** upgraded default `homo_body`/`homo_head`/`manus` (`B13` torso contours, sculpted ear, opposed rest-thumb, `40/40` bones inside, `0` bad weights, `0.26 mm` mean / `1.92 mm` max landmark error, `0.98–1.29 mm` orbital clearance, `24/24` ANSUR II, `19/19` B1 face, `4,476/4,476` corpus pass, `0` rest-pose self-intersections in `bend` 5/5, post-LOD explicit `TAG_ORAL` Fitzpatrick I–VI mouth splitting); upgraded `BodyPlanData` with separated upper/lower lip rings + closed oral pockets (`+35°` open, `1.15×–1.24×` stretch, `100%` bone containment) + `C11` musculature across 32+ species (re-pinned `library.rs`); expanded `sight_nodes` (`nodes_view::` 51/51, `9/9` showcase views `one_source_ok: true`, `live_pose` skeleton + calipers).
- **Part 11b `pilus` hair/fur, `.spesh` hair shader, micro-detail & wind mechanics:** 19 landmark-anchored hairstyles/beards/brows/lashes/manes/tufts (Loussouarn curl I–VIII, melanin/pheomelanin, LOD0–2 collapse, `2D sprite_bake`); built-in `.spesh` Marschner anisotropic hair/fur shader (`hair.frag.spv`/`hair_tex.frag.spv`) routed identically across direct and streamed uploads; deterministic `TexGraph` organic micro-detail presets + MikkTSpace tangents; deterministic `SecondaryChainSolver` (`effects_wind` + capsule collision, F2/F3).
- **Part 11b 41-bone dynamic FACS expressions & walk:** backward-compatible 19/29/41-bone rigs, symmetric/asymmetric emotional & compound FACS presets, Duchenne vs. polite smiles, `sincere`/`guarded`/`deceptive` delivery with `< 0.5 s` Yan 2013 leaked micro-expressions, `stoic`..`theatrical` expressiveness spectrum (`0` `world_hash` drift), and hip-clear biped walk.
- **Historical public showcase archive:** all **9** validated Pass-7 RTX 4090 showcase sheets are archived in [docs/gallery/README.md](docs/gallery/README.md) (`2026-12-16-m6-part11b-human-anatomy-nodes-hair-baseline` + `2026-12-16-m6-part11b-creatures-jaws-expressions-baseline`, full-size originals in `gallery-full/`) and displayed directly in [docs/design/PART11B_EXIT.md](docs/design/PART11B_EXIT.md).

**What was verified & honest limits (`M6 Part 11c` ahead of Part 12):**
- **Full workspace gate (`26368226`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `1h 5m 36s`)**: `tests` **5,874/5,874** (`271` binaries, `0` failed), `repeat-1..5` **5/5** (`0` flakes), `slow-workers` **PASS**, `speed` **48/48** across all 12 crates (`58 s`), `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` **PASS**; `examen shaders --check --external-val` **60/60 PASS**; `examen live` (`anim_check`, `model_gallery`, `sprite_check`, `toolscope_check`, `form_sheet_check`) **5/5 PASS**.
- **Honest limits:** `intel_igpu_verified: false` (no Intel iGPU on this RTX 4090 laptop; structural RaptorLake guards pass across 60/60 shaders); Part 11b visual skin/hair/fur is an honest mathematical baseline, not yet photorealistic.
- **Next (owner-approved 2026-12-16):** after owner merge/push sign-off on `m6-part11-11b`, build **M6 Part 11c** (realism pass + 7 long-term foundations recorded in [docs/design/PART11B_EXIT.md](docs/design/PART11B_EXIT.md#f-honest-limits--owner-approved-m6-part-11c-long-term-foundation-pillars-ahead-of-part-12) and [docs/ROADMAP.md](docs/ROADMAP.md): Semantic Map Zoom + anomaly triggers, schema-derived `driven_by` handles, hybrid `parts` + opt-in procedural `atlas` baking, compaction-proof auto-saved Look Ledger with slot mixing, math-driven parametric clothing/gear with skin masking, Character DNA + World Style Envelope, and landmark-to-landmark IK interaction contracts) before moving to Part 12.

---

## Rotated from HANDOFF.md on 2026-12-20 (2026-12-17 Form Mend paused handback, word for word)

### 2026-12-17 — The form mend (models, faces, bodies) before Wave B: paused mid-work

**Why, and what comes first.** The owner, 2026-12-16, on seeing Wave A: "I need you to fix the models
and faces and bodies. They do not look right and this needs to be rectified. You can deploy sub agents
but this needs to be fixed before we can move to wave B." So the "start Wave B" of
[docs/design/PART11C_WAVE_B_HANDOFF.md](docs/design/PART11C_WAVE_B_HANDOFF.md) waits until the mend
is accepted. His words of 2026-12-17 set the method (Relatum `m6/part11c/form/trace-rule`,
`nodes-rule`, `binding-rule`):
- **Trace.** "I'd be disappointed if you didn't take shapes as number tables from CC0 models ... Trace
  it if you need to ... Calculate. Align with the numbers. if you need more nodes. add more nodes ...
  Mesh must be corrected, yes, but it also must have numbers, nodes and all matching the traces ... I
  want all the models to be generated through generators with correct proportions."
- **Nodes dense first.** "Add as much nodes as you can, then slowly delete ... We can go levels as
  needed."
- **Bound in the same act.** What is traced arrives bound to the animation skeleton, "all in one":
  place, address, bone link and skin weights together, never a mesh rigged afterwards.
- **The bar** is whether users would accept the realistic look. He has said the hair's direction, the
  faces and the animals look much better; he has accepted nothing as finished.

**How it is built.** Reference models are read by a looking tool of our own (`tools/tabula`, package
`specula-tabula`: `tabula form-board` draws ours beside a reference in clay at one scale and cuts both
into level tables; `--trace` emits a number table as Rust) into tables in the body's own frame. A
generator stage in `specula-model` is fitted to each table and sized by the body's measured numbers
(`specula-corpus`), so every figure stays generated. Each part gets a design text reviewed as text
before any code, an instrument with seeded faults, a table that names its source and licence, and
pictures of ours beside the reference read by a model that made none of them.

**State by lane** (all off `983b1383`; every worktree is clean; no lane has a "merge" from a model
that wrote none of it):

| Worktree and branch | Head | What it holds |
|---|---|---|
| `C:/sl-mrig` `m6-mend-rig`, `C:/sl-mlect` `m6-mend-lectio` | `a3c9e630` | The joined looking tool, and the trunk's traced table (`homo/vestigium/truncus_data.rs`: 96 stations by 144 angles, men and women, from MakeHuman (MPFB) bodies, CC0) with its reader. Its two code reviews were stopped mid-run: review it again |
| `C:/sl-marm` `m6-mend-relief` | `15775906` | The trunk's stage (`homo/forma/truncus.rs`): a warp of each level cut, proved on test shapes; hook `forma::build_with_trunk`, off in every recipe. Three of its tests fail as findings about the design; two rulings answer them and are not yet coded |
| `C:/sl-mtrunc` `m6-mend-truncus` | `2f7fd4ce` | **The first traced trunk on a generated body** (`homo/forma/truncus/functio.rs`), written out for four bodies at two levels |
| `C:/sl-mjoint` `m6-mend-joints` | `a058b4e0` | WIP, not passing: the shoulder and hip instrument (`tabula articulus`). 16 of 17 tests; our own mean man's left shoulder is refused (`centre_outside_the_solid`), unexplained |
| `C:/sl-mhead` `m6-mend-head` | `2317640f` | The face's mends so far (an even landmark fit, midline pins shared with their rings) and the head's reference instrument (`tabula caput`). `ee99a98b` is the last commit that builds and passes; no traced change has reached a generated face |
| `C:/sl-mhair` `m6-mend-hair` | `9d44275e` | Hair grown as one mass with cards, a part and a hairline; the engine's PNG reader takes interlaced files. Does not merge while its curl and morph tests fail |
| `C:/sl-mcrin` `m6-mend-crinis` | `ee99a98b` | Empty: the lane of the strand instrument (its text is reviewed; no code) |
| `C:/sl-mfera` `m6-mend-fera` | `76cf38ee` | Creatures: upright quadruped legs, a chest that reaches the elbow, soft masses; Sepulcra's pins taken again |
| `C:/sl-mbody` `m6-mend-body` | `d78a0541` | Pelvis, leg root and leg: held until the hip's table |

Also unmerged and unreviewed: `m6-mend-run-wait` `14f1dac7` (the open test issue of
`tools/examen/src/run.rs`, `a_run_past_its_limit_is_stopped`: its minute-long step needed the network).

**What was verified, and the honest limits:**
- **No picture here is accepted by an independent reader.** The last sight-skeptic verdict, on the
  trunk stage's test shapes, was "green: false". The first traced trunk has been read by the lead
  only: better (belly relief, a spine furrow, two buttocks with a cleft, a chest from the side) and
  wrong (a level band across the chest where the traced part ends, a shelf at the hips where it meets
  the untraced legs, shoulders untouched). Those two seams are where traced meets untraced: tracing
  the shoulder and the leg root cures them, tuning the trunk does not. At level 2, two to nine level
  cuts a body are not star-shaped (a finding).
- **`examen gate --all` on `983b1383`, Wave A's head, FAILED: 5,921 tests passed, 5 failed**, the
  engine's own failure again in each of the three repeats that ran (not a flake). The run was stopped
  after that verdict, so its clippy, speed and build steps did not run. The five: `specula-gpu`
  `tests/hair.rs` (cuticle tilt), `atlas_bake_and_cards` (roughness, twice), `exemplaria_section11.rs`
  (razor share), `crates/specula/src/formae_tools/tests.rs:218` (it wants words the model schema's
  text no longer has: the only one with a known cause). Wave A's checkpoint had counted three crates'
  library tests. They are from before the mend and are mended at integration.
- Per lane, by the builders' own runs and exit codes the lead read: the joined tool's 145 tests and
  the 7 of `vestigium`; the trunk table byte for byte through the join; every seeded fault caught
  wherever seeds ran (the join's own list, the PNG reader's five, 4 of the warp's 19, 5 of a code
  review's 18). The other seeds did not run.
- An open doubt: the trunk's text says the mean man is about 290 mm across at the chest row; the
  board's level cuts read 378 mm. The traced trunk's number tables (not yet run) settle it.
- `intel_igpu_verified: false`, as before. No engine picture of the mend exists yet: every picture
  so far is the looking tool's clay.

**Where the detail is (this machine, untracked):** `.swarmwork/m6/part11c/form/` holds the design
texts (`FORM_MEND.md` and its parts `_RELIEF`, `_JOINTS`, `_CAPUT`, `_PILUS_VESTIGIUM`, `_FERA`,
`_FERA_VESTIGIUM`) and **`HANDOFF_FORM_MEND_2026-12-17.md`: read it before touching a lane** (the
rules for reference material, every brief, log and picture folder, each ruling, the next step of each
part). The texts move into `docs/design/` at integration. What waits for the owner is in the one list
[below](#open-owner-decisions).

**Next, in order:** (1) the traced trunk's boards and number tables to a reader who made none of
them, then to the owner; (2) the shoulder's centre outside the solid explained, the instrument
finished, the first shoulder and hip tables read; (3) the looking tool's code reviewed, one finisher,
the tool merged into every lane; (4) the shoulder's and the leg root's fits written and reviewed as
text, then coded with the trunk's two rulings; (5) the head's tables, then its fit; (6) the strand
instrument, then what the hair generator takes from it; (7) integration, once: pins taken again, the
five gate failures mended, the default leaner build, licence entries for traced tables in the export,
the Wave A showcase shot again, a cold sight-skeptic's green on each lane, `examen gate --all`, then
the owner's word to merge and push. **Wave B only after that.**


### 2026-12-20 — M6 Part 11c + Bidirectional Asset Pipeline + Sepulcra Map 4 + Part 12 (Windows) complete

**What landed on `m6-part11c` (off `main` `0bb22c37`, unpushed, clean working tree):**
- **Part 11c Form Mend & Wave B ([docs/design/PART11C_EXIT.md](docs/design/PART11C_EXIT.md), [docs/gallery/README.md](docs/gallery/README.md)):**
  - Closed all 5 Wave A gate regressions + `tools/examen` I1; merged human `TracedTrunk` (`DEFAULT_HUMAN_BUILD = -1.2` SD + `"soldier"` preset), quadruped jaw/motion mend (26 creatures), solid `massa` `pilus` hair strands (Loussouarn I–VIII + calibrated Chiang melanin curve), and unified `tools/tabula` (`specula-tabula` accepted as second workspace tool crate in [AGENTS.md](AGENTS.md) Rule 16).
  - Implemented & wired all 4 Wave B pillars: parametric garments/armor/saddle/bridle/catenary reins (`vestis` + post-LOD `zone_bit` skin masking + `skin_host` palette sharing + `SecondaryChainSolver` wind & seated-mount cloak deflection), Look Ledger (`specula-gustus::ledger`, `--look-ledger`, auto-save hooks, `agent_hello <= 600` chars, 5 `ledger_*` MCP tools), `CharacterDna` locks (including `style.json` palette tokens) + `style.toml [envelope]`, and landmark-to-landmark IK interaction contracts (`Gaze`, `Grip` 15-bone opposed-thumb wrap, `Mount`, `parent_socket`, cold off-thread `anim_check { interactions: true }`). Archived 20 RTX 4090 Wave B showcase frames (`0` Vulkan validation errors; `120` gallery entries / `350` images).
- **Bidirectional Native-Rust Asset Pipeline (zero-dep, engine-agnostic core):**
  - `specula-asset-ir` (canonical `AssetIR`, `AssetExporter`/`AssetImporter`, `AuditEngine`, `AssetManifest`, `RoundTripDiff`), `specula-gltf` IR codec, `specula-interchange` (native `.obj`/`.mtl`, `.stl`, `.usda` bidirectional), `specula-sight` (turnaround/caliper/slice/symmetry diagnostics), isolated export-only `extensions/specula-ce2` (`.mesh`/`.nif`/`.mat` with `#[cfg(test)]` binary verifier), and `asset_*` MCP/CLI tools.
- **Sepulcra Map 4 Full-Engine Dogfood (*The Sunken Ossuary*):**
  - Added Map 4, 4 carved stone towers (`tempest_spire`, `siphon_monolith`, `astral_mortar`, `reliquary_beacon`), 5 mobs + mount + weapon + `CharacterDna` (`dread_cavalier`+`dread_steed`, `oathbreaker_sentinel`, `blight_hound`, `hollow_seraph`, boss `ossuary_archon` with translucent arcane ground-ring ward), Map 4 `map4_victory` epilogue & clean post-victory HUD, `207/207` licensed assets, and `map4_sim` + `map4_dogfood_e2e` suites (Maps 1–3 bit-exact).
- **Part 12 Pure-Rust Tooling & SDK Ergonomics (Windows):**
  - Ported all **72** live checks + `examen gallery` + `bench`/`dmath-oracle`/`lava-lamps`/`record`/`m4-exit`/`fixtures` to pure Rust in `tools/examen`; retired all 79 `.py`/`.ps1` scripts and locked with `tools/examen/tests/no_non_rust_scripts.rs` (`git ls-files '*.py' '*.sh' '*.ps1'` = **0 files**). Added `specula sdk`, structured `SdkMismatch`, Windows deep-path short target fallback under `Category::Modules`, and 14-label orientation.
- **5-Pass Adversarial Gauntlet + 3 Clean Blind E2E Passes:**
  - **5 Adversarial Passes** (3 disjoint red-team audits + 2 adversarial meta-audits) closed ~83 findings across parsers/codecs/math, security/authority/write-policy/sandbox/TLS/MCP, Wave B/Sepulcra, feature-flag matrix (7/7), and `specula-player`.
  - **3 Zero-History Blind E2E Passes** (each booting compiled `target/release/specula.exe` over MCP to create a brand-new original map + custom entities — *Map 5A: Verdant Spire*, *Map 5B: Abyssal Clockwork*, *Map 5C: Obsidian Labyrinth* — plus full live 10-wave `sepulcra.exe` Map 4 playthrough, `sight-skeptic` PNG audits, and cold release-operator gate checks) surfaced and resolved: warm animated allocation regression (`840 KB/frame -> 0 B/frame`), authenticate-then-parse `.spak` seal order, `FRAME_TICK_SLICE` engine-thread sim-stall bounds, `examen` Linux clippy + `soak`/`release-check --gpu` relative-path & `taskkill` shutdown hangs + `studio`/`save` live-check parsers, all 10 `specula-model` + 2 `specula` + 3 structural guard gate regressions, visual polish (`long_layered` hair LOD 2 & melanin, boots, pauldrons, cuirass straps, mounted cloak saddle deflection), and **Windows 11 AppContainer `ERROR_ENVVAR_NOT_FOUND` (203)** in `crates/specula-sys/src/sandbox.rs` (`11a49efc`).

**Final Verification (`rustc 1.100.0`, RTX 4090 Laptop GPU, `11a49efc`):**
- **`examen gate --all`:** **6,696 / 6,696** workspace tests PASS (`6,693/6,695` in sandbox + `the_listener_table_sees_a_loopback_listener` 1/1, `specula-sys::sandbox` 8/8, `specula-logic::sandbox` 22/22, and `mod_sandbox_e2e` 6/6 PASS on Windows host with real `IsolationLevel::AppContainer`), `repeat-1..5` (12 threads) **5/5 PASS**, `slow-workers` (+30 ms) **PASS**, `speed` (48 budgets across 12 crates) **12/12 PASS**, `clippy` (Windows) **0 warnings**, `clippy-linux` (`x86_64-unknown-linux-gnu`) **0 warnings**, `build-debug` + `build-release` **PASS**.
- **Release & Live Tooling:** `examen shaders --check --external-val` **60/60 PASS** (`spirv-val` + MSL 3.x), `examen gallery check` **PASS** (`120` entries, `350` images), `asset_studio_check` **42/42 PASS** (`156/156` Sepulcra subjects), `save_roundtrip_check` **44/44 PASS**, `examen soak --release --ticks 300` **PASS** (`1,950` ticks, `17.7 s`), `examen release-check --gpu --release` **PASS** (`deck_800p=true`, `perf_budgets=true`, `igpu_verified=false`).
- **Honest limits:** `intel_igpu_verified: false` (RTX 4090 Laptop GPU only; structural RaptorLake shader guards pass across 60/60 shaders). Not merged to `main` and not pushed to `origin` pending owner sign-off.

**Next, in order:** (1) Owner sign-off to merge `m6-part11c` → `main` and push to `origin`; (2) **Part 13** (macOS / Apple Silicon Metal renderer & OS carryover on the Mac instance); (3) **Part 14** (`0.3.0` release).


---

## Rotated from HANDOFF.md on 2026-12-28 (2026-12-27 Pre-Wave-5 Pause)

### 2026-12-27 — Sight v7 (`S7-1..S7-6`) & Unlocked Class-A 3D Overhaul (`T1–T8`), PAUSED before Wave 5

**Read [docs/design/SIGHT_V7_HANDOFF.md](docs/design/SIGHT_V7_HANDOFF.md) first before editing any file.** It holds the complete file map, approved rulings, exact 1-line finish to Wave 5, honest visual craft findings, and 3 strategic options (finish Wave 5–7 as planned, architectural pivot away from hand-tweaked parametric rings, or hybrid).

**Git & Process State (`2026-12-27`):**
- **Branch / Base:** `main` at `HEAD = dcee65db` (following Sight v5 `46312242`, Sight v6 `ca24be8e`, and security hardening `dcee65db`). All Sight v7 + Waves 1–4b + polish edits are **uncommitted** in the working tree (`36+` modified/added files across `specula-sight`, `specula`, `specula-model`, `specula-anim`, `specula-gpu`, `games/sepulcra`). **Do NOT commit, push, or archive to `docs/gallery/` until the owner explicitly approves.**
- **Clean pause:** All swarm workers parked cleanly; **zero** `cargo`, `rustc`, or `specula*` background processes running; zero stray temp files.

**What Is Already Implemented & Verified GREEN (Uncommitted over `dcee65db`):**
- **Wave 1 (`S7-1..S7-5`, pure CPU Sight v7 in `specula-sight`):** `zebra_isophote.rs`, `lit_shelf.rs`, `dihedral_fairness.rs`, `spec_check_arc.rs`, `hand_proportions.rs`, `mouth_optical_v7.rs`, `surface_continuity.rs` opt-in hook, `spec_check.rs` `loop_tris` + v7 variants, `loop_buckling.rs` open-arc Hann DFT. All new files `<= 413` code-only LOC.
- **Wave 2 (`S7-6`, live-Vulkan engine wiring in `specula`):** `sight_zebra_aov.rs`, `sight_fairness_engine.rs`, `sight_taper_engine.rs` refactor, `sight_vulkan_gate_v7.rs`, `sight_v7_tools.rs`, `sight_spec_engine.rs`, `sight_lighting_sweep.rs` additive `lit_shelf` hook, `tests/support/sight_v7_showcase.rs`. Proved **8/8 Negative-Control Proof** on untouched `dcee65db` (`d1..d8 == false`, `all_v6_gates_passed == true`, `0` Vulkan validation errors).
- **Waves 3a–4b + Polish (`T1–T8` unlocked topology, shaders, kinematics, atlas, torso, hands, feet):**
  - **Live-Vulkan Showcase (`SHOWCASE_EC=0` on RTX 4090):** **ALL 8/8 Sight v7 gates (`d1..d8 == true`)**, **ALL 5/5 Sight v6 gates (`c1..c5 == true`)**, and **ALL 4/4 macro badges** (`eye`, `mouth`, `hairline`, `hand`) PASS simultaneously:
    - `d1` Hero ear (`hero_ear == true`): `EAR ZEBRA = 13.4° / 5.4° / 0.64%`, `EAR SIL top_down = 23.28° <= 24°`.
    - `d2` Back/traps & pectorals (`TORSO_ROWS = 15`, 3D male nipples): Back Zebra **`0.0°` kink / `0.00%` area** (horizontal back line gone); Chest Zebra **`7.0°` / `0.04%`**; all 6 sun angles `0.0` shelf contrast; std `subdiv=1` = `23,504 <= 24,000` tris (`homo_forma` 12/12 across 4,476 ANSUR II bodies, `homo_bodies` 19/19).
    - `d3` Eyes/eyelids (`eye_sulcus` + `eye_margin_post`, spherical-drape blink, curved brow cards, wet catchlight): `d3_eye_zebra = 15.71° <= 16.0°`, `coll = 3.83 <= 4.50`, `6/6` eyelid/orbit spec (`LID_UP_ARC 0.79 mm`, `LID_UP_THICK 2.32 mm`), `eye_macro` PASS (after fixing Pass-2 brow/lash fringe parity in `sight_vulkan_gate.rs`, `13/13` unit tests PASS).
    - `d4` Hands (`palm_len = 0.542`, decoupled deep-thenar thumb, dorsal-biased weights, nails) & `T6` hero 8-sided `"foot.toes"` (`0.0 mm` pen): all 15 digits + `c6` 5/5 spear grip + `c7` feet PASS.
    - `d5–d7` Mouth (`Viseme::O` lockstep, TMJ glide lockstep, **20 discrete 3D tooth crowns** on pink gingival ridges, Shout A/B `Var A 35.03 mm` vs `Var B 41.05 mm`): `d5`/`d6`/`d7` + `c2_mouth_beard` (`0` enclosed chin px) PASS.
    - `d8` Hair/shader (`hair_frag.spesh` + `hair_tex.frag.spv`, `60/60 shaders --check --external-val`, 4-archetype sculpted dome + curved U-profile crown ribbons + supraorbital brow cards): PASS.
  - **Also green:** `facs60` (`44.03%` strain, `0.506` area), `specula-anim --test bend` (`7/7`), `specula-studio --test sepulcra` (`6/6`), `specula-model --lib` (`902/902`), `people_and_humanoids` (`7/7`), `WINK` pinhole count `wink_left_eye_semantic_px = 0` on both tall Spearman & `male_fitz3_spearman`.

**Exact Pause Point & Why We Paused:**
- **1-line remaining gate before Wave 5:** `superhuman_sight_zones` (`V3-4`) reports `wink_left_eye_semantic_px = 0` (sealed!) but `wink_left_lid_gap_mm = -0.02 mm` (tall) / `-0.12 mm` (`male_fitz3_spearman`, needs `>= 0.00 mm`) because `craft_v3_expr.rs:344` filters `|rest_pos[v][0] - pupil_l.x| <= 0.006` while `elastic_face.rs:1265` gated `lat_seal` on posed `tx >= 0.76`. Switching `lat_seal` to gate on `self.rest[vi][0]` (`ss(pupil_l[0] + 0.0066, pupil_l[0] + 0.0082, self.rest[vi][0]) * (1.0 - ss(0.95, 0.99, tx))`) closes it mathematically without touching rest-pose `rete.rs`.
- **Visual craft still to improve (owner + coordinator direct PNG review of `crates/specula/target/v7_pre_w5_check/ancient_spearman_macro_quad.png`):** Eyes and hands/nails visibly improved, and back/chest/ear curvature is dramatically cleaner, **but** Panel 02 still shows beard-card clipping patches beside the lower cheek during wide SHOUT + somewhat blocky/spaced upper teeth with only 2 small lower teeth visible, Panel 04 has slightly strong linear dorsal hand-tendon ridges, Panel 03 has faint glabella dimples between brows, and the eye region still has secondary artistic polish opportunities.
- **Process lesson learned & persisted globally:** Tightly coupled float-tweaking in `rete.rs` / `elastic_face.rs` across Cargo recompiles burned hours before a 3-strike circuit-breaker exposed the `eye_macro` sensor bug in 19 minutes. Global guardrails are now installed (`3-strike oscillation circuit-breaker`, `no --release in inner loops`, `in-process sweeps`, `rest-vs-pose decoupling`, `45-min churn escalation`).

**Next, in order (confirm direction with owner first — see [docs/design/SIGHT_V7_HANDOFF.md](docs/design/SIGHT_V7_HANDOFF.md) §6 for Options A / B / C):**
1. Decide whether to (A) apply the 1-line `elastic_face.rs:1265` fix and finish Waves 5–7 as planned, (B) pivot the parametric anatomy architecture first (decoupled control-cage / solver / in-process optimizer), or (C) hybrid (finish Sight v7 Waves 5–7 baseline onto `main`, then pivot architecture).
2. Remaining planned Sight v7 waves: **Wave 5** (full 13-sheet `--release` showcase + visual inspection of all 13 PNGs + `sight_v7_universal_proof.rs` + `sight_v7_chaos.rs`), **Wave 6** (4 parallel Blind E2E Audits: 2 Hot + 2 Cold), **Wave 7** (root-cause fixes incl. SHOUT beard-cheek clipping, teeth, hand tendons, eye polish + full `specula-examen -- gate` + Linux Clippy `-D warnings`).
