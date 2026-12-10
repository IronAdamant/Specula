# Design: particles, effects and decals (VFX)

Status: designed 2026-10-22 (M4 lane "Particle/VFX system; decals"), implemented in the same lane. Code:
`crates/specula-scintilla` (effects as data, the particle evaluator, decal specs, built-in textures, checks),
`crates/specula-gpu/src/effects.rs` and `shaders/particle.*`, `shaders/decal.*` (drawing), `crates/specula/src/vfx.rs`
and `vfx_tools.rs` (the engine: components, the effect library, frames, sight, tools). Proof: `scripts/vfx_check.py`.
Foundations **F3** (the Intel iGPU is the reference), **F2** (determinism: effects never touch the simulation) and
**F1** (agents author effects as data, with the same journal, claims and checks as everything else).

**Scintilla** (Latin: a spark) is the crate's name.

## What agents get

- **Effects are data.** An effect is a JSON object: up to 8 emitters (rate and bursts, lifetime, spawn shape,
  velocity, gravity, drag, curl-like noise, size, colour and alpha over life, rotation and spin, flipbooks, additive or
  alpha blending, soft edges, optional collision) and an optional light. Every field is validated with structured
  errors (`{error, field, value, allowed, message}`) that say what to change.
- **A library.** Built-in effects (fire, embers, motes, trail, dust puff, impact, smoke, sparks: since the library of
  effects these are entries of its table, free to change; Sepulcra plays its own copies of the old ones, EFFECTUS.md) plus the world's own:
  `vfx_set` writes an effect as a world entity under `/vfx/` (tag `vfx_effect`, `props.vfx_effect`; only `/vfx`'s
  children are effects, so a claim on `/vfx` covers the library), so it is journaled, claim-aware, undoable and saved
  with the world like every other edit. `vfx_get` reads one (or lists them). The library is **reserved data of the
  write policy** ([WRITE_POLICY.md](WRITE_POLICY.md)): `vfx_set` commits under its own `Rule::Vfx`, and every other
  checked writer (agents' world tools, what agents ask the game, a module or a live Lex run to do, modules' requests)
  is refused with `reserved` if it writes in `/vfx` (making, changing, moving in or out, deleting) or gives an entity
  the `vfx_effect` tag anywhere. Claims on `/vfx` hold for `vfx_set` too. An effect entity a loaded world holds outside
  `/vfx` isn't an effect (`vfx_info`'s library problems say so) and may be deleted by anyone.
- **A component.** `vfx: {effect, params, to?, to_entity?}` on any entity plays the effect there (`to`, `to_entity`:
  where its beams go). `params` are a fixed set of
  overrides every effect understands (rate, size, speed, tint, alpha, intensity, light on/off, seed). `decal: {...}`
  projects a texture onto the opaque surfaces inside the entity's box. Both go through `world_spawn` / `world_set` /
  `world_batch`, so claims, versions, the journal and undo apply unchanged.
- **Tools.** `vfx_preview` renders an effect over time as a filmstrip with facts per frame (live particles, estimated
  overdraw, world bounds, screen box); `vfx_check` runs budget and readability checks as data; `vfx_info` reports the
  library, live instances, budgets and the last frame's counts. Answers are concise by default.
  A preview is queued with the asset studio's renders and runs a step at a time (one frame evaluated, one tile
  rendered, then the effect's checks) within the studio's render budget, taking turns with studio renders; the
  finished sheet is PNG-encoded, written and base64-encoded on a thread of its own. A step starts while there is
  credit and is charged afterwards, so one step (about 1-6 ms on the Intel iGPU) may overrun a frame's share, never
  the whole sheet. At most 4 are queued or encoding, 2 per agent (`studio_busy` with `retry_after_s` past that). A
  playtest's preview outlives its starter's session, as the playtest does (its deadline still bounds it). (M4 audit:
  rendered in one go, 16 tiles of 320 px took Sepulcra's iGPU frame p95 from 8.5 to 43.5 ms; the review of the fix:
  encoding the sheet in one step still cost a 36 ms frame.)
- **Sight.** Capture packets list the effects and decals in view (entity, effect, live count, bounds, screen box).
  Particles and decals **never write the ID buffer** (see below), so `visible_px` and `occluded` stay facts about
  geometry. The `effects` overlay draws their boxes.

## Cosmetic, yet reproducible

Effects are presentation, outside the simulation (DETERMINISM.md: rendering reads simulation state, never writes it).
Nothing the particle system computes is written back to the world: `world_hash` is identical with effects on or off
(`--vfx off`), which `vfx_check.py` proves on a scripted world and on Sepulcra. The *components* (`vfx`, `decal`) are
world data like `light`: hashed when present, saved, journaled. A game's own presentation effects go on its transient
entities (never hashed), so turning a game's effects on or off doesn't change its hash either.

They are still **reproducible**: the same world at the same time renders the same particles, so captures and sight
packets repeat bit for bit (`vfx_check.py` compares two fresh engines' captures). That comes from one decision:

### Particles are a pure function of time

A particle's state is computed from scratch every frame, in closed form, from:

- the effect (data), the emitter's **seed** (from the entity id, the component's start time and `params.seed`) and the
  particle's **index** `i`;
- the time `t` (world time: the clock agents and captures already use, which follows `time_control`);
- for world-space emitters, the emitter's **track**: where its entity was at each tick (see below).

Particle `i` of a rate emitter is born at `start + (i + jitter_i) / rate`; a burst's particles at the burst's time.
Its lifetime, spawn offset, velocity, size and spin come from a counter-based hash of `(seed, i)`. Its position is the
ballistic solution with linear drag:

```
v(a) = v0·e^(−k·a) + (g/k)·(1 − e^(−k·a))
p(a) = p0 + (v0 − g/k)·(1 − e^(−k·a))/k + (g/k)·a        (a = age; k → 0 gives p0 + v0·a + ½·g·a²)
```

plus a noise displacement (below) and optional collision. Size, colour, alpha and the flipbook frame are curves of
`a / lifetime`. The live particles at `t` are exactly the indices born in `(t − max lifetime, t]`, so the work is the
live count, never the history.

**Why not a stateful simulation.** Stepping particles per frame makes the image depend on frame timing (a 144 Hz
window and a capture see different smoke); stepping per tick at 30 Hz looks steppy and still needs sub-steps for
captures between ticks. The closed form gives:

- captures that repeat at any `time_s`, with no warm-up and no history to replay (`vfx_preview` jumps to any time);
- zero cost for emitters out of view (nothing to step while culled; they are exactly right when they come back);
- pause, slow motion and `time_control` for free (time stops, particles freeze);
- nothing to save, nothing to journal, nothing to desync;
- a **GPU seam**: the same function can run in a compute or vertex shader later (the state is the inputs).

**What it costs.** Forces must be integrable: gravity and linear drag are exact; noise is a displacement field, not an
integrated force; collision clamps instead of bouncing. Bounces, attraction to moving targets and particle-particle
effects need a stateful simulation (the later GPU simulation; the effect format leaves room for it).

### Curl-like noise

Our own deterministic hash noise (`specula_scintilla::noise`): 3D value noise on an integer lattice hashed with a
fixed 32-bit mix, quintic interpolation with analytic derivatives. Three such fields form a vector potential; its
curl is divergence-free, so smoke swirls without bunching. The displacement at age `a` is
`strength · a · curl(p_ballistic(a) · frequency, t · speed)`: sampled where the particle would be, it bends smoothly
along the path. Only `+ − × ÷` and `dmath::floor` are used, so it is identical on every platform.

### Tracks for world-space emitters

A world-space emitter (a wraith's trail) needs where its entity *was* when each live particle was born. The engine
records each emitter entity's world position once per **tick** (a ring of up to 128 samples, enough for the longest
lifetime at 30 Hz; longer lifetimes clamp to the oldest sample) and the current position as the live head. A tick is
deterministic, so headless runs and paused captures repeat exactly. In the window, a hosted game moves its transient
entities per frame (interpolated), so the window's trails follow what was shown, which is what a viewer expects; only
captures that need to repeat must be taken on a stepped or paused clock, as for animation. Local-space emitters (a
brazier's fire, a rune's motes) need no track.

### Seeds

`seed = hash(entity id, bits of the component's start time, params.seed)`; particle `i` hashes `(seed, i, field)`.
Hashes, not a stateful RNG: a particle's numbers don't depend on how many came before it, or which were culled.

### Beams, flat particles, orbits, the plane variant and wind (M6, for the effects library)

Added 2026-11-24 for `specula-effectus` (docs/design/EFFECTUS.md, changes E1 to E4, E7, E8). Each is an optional field
whose default is what was there before: every older effect parses, evaluates, draws and hashes bit for bit as it did
(`eval::tests::the_built_in_effects_evaluate_exactly_as_before` pins every particle of the eight built-ins;
`component::tests::components_without_a_target_hash_as_before` and the engine's
`vfx::tests::a_saved_world_with_effects_hashes_as_before` pin the components and a saved world). Each stays a closed
form of time, and every particle still joins the one instanced draw.

- **Beams** (`"beam": {segments, jag, branches, branch_length, reshape, length}`, or `true` for the defaults 16, 0.25,
  0, 0.3, 0, 1 m). Every birth of a beam emitter (its rate or bursts, as for particles) is a **stroke**: a path from the
  emitter to the instance's target (below), or `length` metres along its `direction` without one, cut into 4 to 64
  `segments` whose midpoints are displaced sideways by seeded midpoint displacement (each by up to `jag` × the span it
  splits, on both perpendiculars), with up to 8 `branches` leaving the middle half of the path 20° to 50° off it, half
  to all of `branch_length` × the path long, at 0.6 of its width, cut in half as many segments (at least 2). The path
  takes a new shape `reshape` times a second of the stroke's age (0: one shape for its life); its ends stay on the
  emitter and the target, so it **follows a moving target** frame by frame. Each segment is drawn as **one particle at
  its middle, stretched along it**: the vertex shader lays a quad of `size + |stretch on screen|` along a world vector
  (`particle.vert`), which also covers each joint by half a width. **Drawn as a capsule** (`Particle::capsule`, the
  record's last float `4 + additive`): a stretched quad shows its whole texture stretched, and the first pictures
  showed what that does to a round texture along a path, a string of lenses pinched at every joint; a capsule shows
  the texture's middle column along its body and its two halves as round ends (`particle.frag` unfolds the
  coordinate and samples with the unfolded footprint), so the segments join into one even line. Only beams' segments
  are capsules; every other particle samples exactly as before. **Paths are shared** by beam emitters born on the same
  schedule (the same rate and delay, or the same burst time and interval) with the same `segments`, `jag` and
  `reshape`: a path's seed is the instance's, the schedule's and the stroke's place in it, never the emitter's, so a
  wide faint glow lies under its bolt (in the first pictures the glow took a path of its own). The size curve
  is the stroke's width, colour and alpha are over its life; a beam takes no motion fields, spawn shape, world space or
  flat facing (each refused by name). **Cost before spawning:** a stroke is `segments + branches × max(2, segments/2)`
  particles, so `Effect::peak`, `expected` and `fill_area` count strokes × that. **Thinned** (the budget), a stroke
  keeps every other point of its main path and loses its branches; it is never left out, so a beam on screen never
  vanishes for seconds (review 1 of 2026-11-24, finding 8: one stroke a second at a keep near a half drew nothing in
  every other second), and beam emitters are never strided.
  **Lightning** (the owner, 2026-11-24: "lightning capped at three flashes is good. Use maths to make each lightning
  random in appearance, but they're always struck at their targets"). Every stroke is a new bolt: its path, fine
  jitter and branches come from a seed that changes with the stroke (the instance, the schedule and the stroke's place
  in it: the same instance, schedule and time give the same bolt), and the main path's last point **is** the target,
  to the bit, every stroke, following it if it moves; only the path between the ends is random. A bolt is a branching
  process, and its look is in optional fields whose defaults draw exactly as before: `taper` (the main path's width
  at its end as a share of the source's), `brightness_end` (its brightness there), `branch_width` (a branch's width at
  its root as a share of the trunk's there; 0.6), `branch_taper` (a branch's width and brightness at its tip as a
  share of its root's: 0 thins and fades it to nothing), `branch_brightness` (its root's brightness as a share of the
  trunk's: side channels carry less), `branch_from: [from, to]` (branches spread evenly over that stretch of the
  trunk, one to each part, instead of at random in its middle half; they leave forward, 20° to 50° off it) and
  `roughness` (every point moved sideways by up to that share of a segment: rough at every scale on top of the
  midpoint displacement, so 64 segments are not a zigzag of sticks). A glow under the bolt is a second, wide, faint
  emitter on the same schedule with the same `segments`, `jag`, `reshape` and `roughness`: it shares the path.
  `eval::tests::every_bolt_is_new_and_strikes_its_target` (40 seeds × 10 strokes) holds it. Every bolt is a new
  shape, which is what the measured flash check counts (below): a strike more often than three times a second over
  enough of the view is refused.
  Culling grows the box from the emitter to the target by the path's sway (at most `√2 × jag × length`), its branches
  and a width.
- **A target** on the component: `vfx: {effect, to: [x, y, z]}` (a world point) or `to_entity: id` (that entity's
  position now, followed as it moves). Hashed only when present, so worlds without targets hash as before. The
  evaluator takes it as `Instance::target`; `crate::vfx::aim` says where an instance aims. **`to_entity` is held as
  the id, as a parent and a joint's bodies are**, because that is what survives: a save and a load keep every
  persistent id (so a world replaced wholesale by a saved one aims where it did when saved), a world never hands an
  id out twice, and an undone delete brings the same id back. **While the target is gone** (deleted, or not in the
  world loaded) **the instance's beam emitters are dropped** (its other emitters play on; the frame's problems say
  so), and the beams come back with the entity: a bolt at a monster that died does not swing up to its free length.
  Transient ids restart with every world, so the effect rules (`write_rules`, every checked writer) refuse a target
  that isn't there (`not_found`: the next spawn would take its id) and a saved instance aiming at a transient entity
  (`transient_target`); a transient instance may aim at one. One that got there another way (an exempt writer) is
  dropped at evaluation the same way. Tested: `vfx::tests::a_beam_keeps_its_target_through_a_load_a_delete_and_an_undo`
  and `a_target_must_be_there_and_saved_like_its_beam`. Not covered: an exempt writer (the hosted game, a module's
  tick) aiming at an id no entity has yet, which the next spawn would take.
- **Flat particles** (`"facing": "camera" | "up" | "plane"`): `up` lies in the emitter's local XZ (a shockwave ring on
  the ground, a ripple), `plane` in its XY (a 2D game's marks); rotation and spin turn it about its normal. The one
  shader change: a flat particle's record holds its unit normal where the stretch was and `2 + additive` in the last
  float (`additive` is 0..1, so the shader reads 1.5 and above as flat). A flat particle isn't stretched (refused). Its fill
  is its footprint: its square seen at its own distance and slant, at most the whole view (`vfx::quad_px`; before
  review 1 of 2026-11-24, finding 6, it was priced as a square facing the camera, so a ring 30 m across on the ground
  was over the fill cap from 6 m and dropped whole as the player reached it; `vfx::tests::flat_particles_cost_their_footprint`
  holds near, far and edge-on). The counts are true: what the evaluator's stride steps over is counted live and
  thinned (finding 7: twenty fires reported `thinned 0` while three quarters were).
- **Orbit** (`"orbit_deg": [min, max]`, degrees a second per particle): the ballistic position (relative to the emitter)
  turned by ω × age about the emitter's local Y (local Z in the plane variant), the velocity turned with it plus ω × r
  (streaks follow it). A turn keeps the distance from the axis, so the reach is unchanged but for a streak's length.
  **Inward** (`"direction": "inward"`): towards the centre from the spawn point (charge-ups, gathers).
- **The plane variant** (`"plane": true`, for 2D games): spawn points, velocities (at the same speed), gravity, noise,
  orbit, wind and beams' sway all kept in the emitter's local XY plane, so nothing moves along its Z. Under a 2D
  game's orthographic camera layers are planes parallel to the quads, so **two things change and only for this
  variant (3D looks as it did):** its soft edge is off (`Emitter::soft_edge`: a fade measured against a sprite in the
  same plane faded the whole effect, as the designer's probe saw), and it is drawn 1 cm in front of its plane
  (`PLANE_LIFT`), so an effect at a sprite's depth is drawn over that sprite instead of fighting it. An effect placed
  *behind* a cutout sprite is still hidden by the sprite's opaque pixels and drawn past its edge: that is the right
  layering, and kept; blended sprites write no depth, so effects draw over them whatever their z, as before.
  **LOD under an orthographic view** (every 2D view, plane variant or not): an effect's LOD distance is where a
  perspective view of the same angle draws a metre as large (`vfx::View::lod_distance`), not the eye's distance.
  `Camera::view_2d` puts the eye 100 m back, past every default `lod.end` (90 m), so until 2026-11-24 every effect in a
  2D view drew `lod.min` (a quarter) of its particles, and the report said nothing of it: the evaluator visits only
  every fourth index at that keep, so the three it never looks at are counted neither `live` nor `thinned` (seen in the
  third pass's 2D pictures: 33 of 135 expected; one fire alone, 6 of 23). A 5 m tall 2D view now draws everything; a
  200 m tall one thins as a far 3D view does. Test: `vfx::tests::an_orthographic_view_thins_by_its_scale_not_its_eye`.
- **Wind drift** (`"wind": factor`, 0..2): the world's wind **integrated over the particle's own age** × the factor is
  added to its position (and the wind now to its velocity, for streaks). The wind is `world_env.wind`: its direction's
  horizontal part × `strength` × 4 m/s (strength 1 is a 4 m/s breeze: FOLIAGE.md) × the foliage's slow gust envelope
  (`eval::wind_at`). The engine keeps its last 8 changes as frames saw them (`eval::Wind`, `Vfx::wind`), and the
  drift is the integral change by change, the gust envelope in closed form, so a change acts on a particle only from
  when it changed: no particle jumps (review 1, finding 9: the wind now × the whole age moved a 3 s old particle 24 m
  in one frame when the wind rose from 0 to 8 m/s; `eval::tests::wind_drifts_particles_by_the_wind_over_their_age`
  steps the wind and bounds every particle's move in a frame by its speed and the wind's). Before the oldest change
  kept, the oldest wind is taken. **A wind set at world time 0 is the wind for all time** (the lead, 2026-11-28): a
  world's wind history starts with it at minus infinity, so a world whose wind was set at its start and never changed
  drifts its particles by that wind over their whole age, as before the history, and hashes as before (Sepulcra's
  worlds); only a change after the start acts from when it was made. Culling grows by the strongest wind kept, its gusts at their highest, × the factor ×
  the longest life. **A plume in wind** stays a plume when each puff is longer along the wind than the gap between
  puffs: `stretch` already lengthens a quad along its velocity, which includes the wind, so `"stretch": 1 / rate`
  (seconds) joins consecutive puffs at any wind strength (the beads the picture check saw at strength 0.5 and the row
  of discs at 1.5 are 8 puffs a second at 2 and 6 m/s, with no stretch).
- **Noise centred** (`"noise": {..., "centred": true}`): the field's value on the emitter's axis at each particle's
  height is taken away. A field a metre or more across moves every puff of a column the same way: the smoke the
  picture check saw leaning about 30° in still air was the effect's own noise (64 seeds: 29° a seed on average, the
  direction averaging out, no bias; without noise 2.5°), not the drift; centred, 3.8°
  (`eval::tests::centred_noise_keeps_a_plume_upright`). The built-in smoke is unchanged (it is pinned).

## Drawing (F3)

### Particles: one draw call for all of them

The engine evaluates every visible emitter into one reused array of particles, sorted **globally far to near** (one
`sort_unstable` of `(depth bits, index)` keys; keys are unique so the order is deterministic). The GPU draws them with
**one instanced draw** of camera-facing quads: every particle names its material (texture, flipbook grid, softness,
lit) in a small table, textures are bindless, so different effects still batch. Blending is premultiplied alpha, where
**additive is alpha 0**: `src + dst·(1 − a)` with `a = 0` adds. So alpha smoke and additive fire share one pipeline,
one draw and one correct back-to-front order (per particle `additive` 0..1 even lets fire turn into smoke over its
life).

The pass runs **after the scene** (`particles`): it reads the scene's depth as a texture and does its own depth test
in the fragment shader, which also gives **soft particles** (a fade over `soft` metres where a particle meets
geometry) without a second depth read. Reading the depth as a texture needs no depth attachment in the pass, so the
graph only adds the depth → shader-read barrier (free of stores on the Intel iGPU, which isn't a tile GPU; on a tile
GPU the depth is stored once, as for SSAO). The cost is that there is no early-Z: a particle behind a wall still runs
its fragment shader (one depth fetch, then discard). Fill is bounded by the budgets below instead.

- **No vertex buffers:** the vertex shader reads the particle record (48 bytes) and its material through buffer
  device addresses, builds the quad (camera-facing, rotated, or stretched along a world vector for sparks), and passes
  everything as flat varyings (the sprite path's rule: reading records per fragment costs integrated GPUs dearly).
- **Lighting per particle, not per pixel:** lit particles (smoke, dust) get ambient, sun and point lights at their
  centre in the vertex shader; fog likewise.
- **HDR:** colours are linear and may exceed 1 (fire blooms); the pass writes the same values the scene does
  (exposed HDR, or tone mapped when the frame has no post chain).
- **Half resolution:** not built. The fill-rate cap keeps overdraw bounded on the iGPU; a half-resolution particle
  target (drawn at ¼ the pixels, upsampled with a depth-aware composite) is the next step if a game is fill-bound
  (measure with `perf_frame` `gpu_passes.particles` first).

### Budgets, LOD and culling (no per-frame allocations)

`perf.toml` `[vfx]` (overridable per adapter kind, like `[streaming]`):

| Key | Default | Meaning |
|---|---|---|
| `max_particles` | 6000 (integrated 4000) | particles drawn per frame, all effects together |
| `max_work` | 160000 (integrated 100000) | CPU work evaluating them per frame, in work units (below) |
| `max_emitters` | 512 | emitters evaluated per frame (nearest first) |
| `max_decals` | 256 | decals drawn per frame |
| `fill_cap` | 3.0 (integrated 1.5) | particle pixels per frame, in screens (estimated, then checked on what was evaluated) |
| `decal_fill_cap` | 3.0 (integrated 1.0) | screen area decal boxes may cover per frame, in screens, `lit` ones counting double (nearest first; about 2.7 ms per lit screen on the iGPU at 720p) |
| `max_per_effect` | 1500 | what `vfx_check` allows one effect instance at its peak |
| `lights` | 4 | point lights effects may add (the frame's 16 are shared with the world's) |

Per frame, deterministically:

1. **Cull** emitters whose bounds (track box grown by the effect's analytic reach) are outside the view or smaller
   than `cull_px` pixels on screen.
2. **LOD**: past an effect's `lod.start` metres, a growing fraction of its particles is skipped (down to `lod.min`
   at `lod.end`); the survivors grow slightly so the effect keeps its weight.
3. **Budget**: each emitter's expected live count is known analytically. If the total exceeds `max_particles`, emitters
   keep a fraction, highest `priority` and nearest first. A particle is kept when its **rank** is below the fraction
   (`specula_scintilla::rarus`, 2026-11-28): a number in [0, 1) fixed for its life and the same on every machine, from
   its index in its emitter's stream and its own hash, so thinning is stable (the same particles stay), needs no
   state, and is **monotone**: a particle dropped at a lesser thinning stays dropped at a greater, so as the thinning
   rises and falls the drawn set changes at its edge only (between two frames, by the particles whose rank lies
   between the two fractions). The same pass holds the CPU to `max_work`: a particle's cost is known from its emitter
   (`eval::work_per_particle`), so dear effects thin first.
4. **Fill cap, held steady**: each emitter's screen area (live × the mean over life of size² × alpha, so a spiking
   size curve counts by its square; never more than the view) is estimated, and past the cap the biggest contributors
   are thinned first, by water-filling. **The share is not taken anew each frame** (it was, and at the measured
   check's 3 m view a dense explosion's large dark puffs dropped out and came back from frame to frame, the cause of
   most of its counted flashes): it is computed at moments 0.05 s apart from time zero (`rarus::STEP_S`), from each
   instance's expected counts at those moments as the view is now; at each moment an emitter's share is the least
   over the moments about it of what they need, held flat 0.1 s either side (`HOLD_S`) and allowed to change by at
   most 1 a second beyond (`RATE`); between two moments it is interpolated. So it falls before a burst that needs it,
   rises slowly after, and has no dip narrower than 0.2 s: while the view stands still, no particle is drawn in one
   frame, dropped in the next and drawn in the one after. The share is taken against the cap divided by 1.25, and a
   share `f` draws ranks below `1.25 f`, the top quarter of them **fading** (alpha scaled down to nothing at the
   edge): a particle leaves and comes back over at least 0.2 s (twelve frames at 60 Hz), never at full opacity. A fade
   is one change of light: one particle's thinning makes at most one flash (out and back) in 0.4 s, under the three a
   second the rule allows. After evaluation the cap is checked again on the particles actually produced (a burst
   whose size spikes together escapes any mean): past it, the particles of highest rank are dropped (`fill_cut`,
   `fill_thinned`). That cut is per frame, the one place a particle's being drawn can still change from frame to
   frame at its edge, and it acts only where the expected fill misses what is drawn.

   **The measured check thins by the same functions** (`pictura::Thin`: `budget::allocate_steady`, the ranks, the fade
   and `rarus::fill_cut`, at its own view with its own cap of 6,000 particles and the engine's fill cap), so it
   measures what the engine draws; `vfx::tests::the_frame_and_the_measured_check_thin_alike` holds the two to the same
   plans, bit for bit, frame by frame. **The check's fill cap is an option of the measure whose default is the
   engine's** (2026-12-11; built, not reviewed): `pictura::Options::fill_cap` (and `pictura::Thin::fill_cap` for the
   thinning scratch), by default `specula_scintilla::pictura::MAX_FILL`, 3 screens, the engine's `fill_cap` on a
   discrete adapter. It was 4 until then while the engine's was 3, so the check thinned less than the frame it
   speaks for. Every caller passes the default today: the engine's `effectus_compose::caller_flash` (an agent's
   spawn, set, check and preview), `Effect::check_measured` and the library's tests; the engine reading its own
   `[vfx]` setting into the option at a spawn (1.5 on an integrated adapter) is the next slice's (F3). Measured with
   the cap given as 4, every word of the effects library at its defaults over eight seeds gives what the check gave
   before, verdict for verdict and unit of work for unit (`the_check_at_a_cap_of_four_draws_what_it_drew_before`).

**Work units.** About 10-20 ns each on the reference laptop's CPU (`eval_cost_by_kind`, release): an index looked at
(1), a position (2), the curl noise on top of a position (15), finishing a drawn particle (8). A plain particle costs
11, one with noise 26, with `stick` (9 positions to find the touch) 29, with both 179. Measured: 16 instances of a
noise + stick effect (300 a second, 5 s lives) took 8-8.6 ms a frame before this budget; with it, 1-2 ms on that shared machine
(`vfx_check.py` part 3b, which also checks the work stays within twice the budget).

`vfx_info` and `perf_frame` report particles drawn, thinned and culled, emitters culled, the fill estimate and the
pass time. Every buffer is reused frame to frame (`frame_alloc` tests hold the line).

**Bounded work.** The evaluation follows what is drawn, not what would live: a thinned emitter visits only the
indices that can rank below its keep (the multiples of a power of two, at most twice what it keeps; nested, so a
greater thinning visits a subset), an emitter
with nothing kept isn't visited, an emitter stops once the output is full (a dropped particle is never positioned), a
frame stops evaluating at twice `max_work` (reported as a problem; checked inside an emitter, not only between
instances), `vfx_preview` frames are thinned and capped like window frames (each frame reports its work), a repeating
burst's cycles × count are
thinned as one index (so a fast burst of one is thinned like a rate), a repeating burst may fire at most 120 times a
second, and an effect whose analytic peak exceeds 50,000 particles is refused when parsed (a safety limit far above any
budget; `vfx_check`'s `max_per_effect` is the budget).

**Textures.** Built-in textures are generated at first use **on the effect textures' loader thread, never the
engine thread** (2026-11-25; a texture's function can take seconds: the look lane's `splatter` 3 to 4 s in a release
build), their mip levels made there too, and uploaded queued; until a texture an instance draws with is ready the
instance is not drawn, the frame says so (`texture NAME: still loading`) and a capture waits for it, as a
`vfx_preview` waits a frame at a time. Nothing simulated reads a texture; the flash check's coverage of the built-in
textures is made once per process by whoever checks first (a worker at start-up, `warm_effects`), never by a frame.
`tests/engine_thread_guard.rs` refuses a call of a built-in texture's function anywhere but the loader thread.
PNGs under the assets folder are decoded on the same loader thread (their mip levels made there too),
keyed by the file's canonical path (case-folded on Windows: `FX/a.png` and `fx/A.png` share one texture) and their
colour space (decal normal maps load linear, colour textures sRGB), reloaded when the file changes
(window frames look once a second; a capture looks first and waits, and `vfx_preview` loads what it needs on the spot,
so the same call gives the same images) and retried when a missing or broken file is fixed. A texture a world effect
or decal names stays loaded, in view or not (no reload hitch when the camera turns back); one nothing names (a
preview's, a removed effect's) is freed after about ten scans unused. At most 64 distinct asset textures and 256 MiB
(with mips) are held; past that, more are refused as data (`texture_budget` in the frame's problems).

Particles out of view are culled twice: emitters whose conservative bounds (the track box grown by the analytic reach,
inherited velocity and its stretch included) miss the view aren't evaluated, and an evaluated instance whose
particles' quads (half diagonal plus half the stretch) all miss the view isn't drawn (reported as `offscreen`).

### Decals: projected boxes after the opaque geometry

A decal is a box (the entity's transform × `size`); it paints its texture onto whatever opaque surface lies inside
the box, projected along the box's −Y axis (straight down for a decal lying on the ground). It respects reversed Z:
positions are reconstructed from the depth buffer with the inverse view-projection, whatever the depth convention.

**Where:** between the opaque part of the scene and the rest. When a frame has decals, the scene pass is split:
`scene` (opaque meshes and the sky) → `decals` (reads the depth, blends into the colour) → `scene_blend` (2D items and
blended meshes, depth test against the same depth) → `particles`. Decals land on stone and the slab, never on glass or
particles drawn after them. Frames without decals keep the single scene pass, bit for bit.

**How:** each decal draws its box's back faces (so it works with the camera inside the box), and the fragment shader
reconstructs the world position under the pixel, moves it into the box, discards it outside, and samples the decal's
textures at the box's XZ. The surface normal comes from the depth (nearer neighbours, as SSAO does), which also fades
decals on walls the box crosses (`angle_fade`). Two modes:

- `lit`: albedo (and optional tangent-space normal map, roughness, specular, emissive) **re-lit** in the decal shader
  with the frame's ambient, sun (with its shadow map) and point lights, blended over the surface by its alpha. Runes,
  chalk, moss.
- `multiply`: the surface's colour times the texture (no lighting: multiplying lit colour by an albedo ratio is exact
  for darkening). Scorch marks, soot, wet patches. Cheapest.

All decals are one or two instanced draws (consecutive decals of one mode merge; bindless textures), sorted by
`order`, then entity id. `max_decals` nearest win; decals smaller than 2 pixels are skipped.

**Why not forward decals.** Applying decals in the mesh shader (clustered forward decals) means a decal loop in every
opaque pixel's shader, a specialization of every mesh pipeline, and a per-tile decal list on the CPU. On the iGPU the
deferred-style pass costs only the pixels the decal boxes cover (a scorch mark is a few thousand pixels), plus one
depth → shader-read barrier the frame pays once. Its limits: the re-lit surface's own normal map and material aren't
known (the decal's own are used), and decals land on anything opaque inside the box, creatures standing in it
included; keep boxes thin (Sepulcra's are 0.5-0.6 m tall) and fade them with `angle_fade`. Receiver masks (stencil bits
per entity) are the later fix.

### The ID buffer

Neither particles nor decals write entity ids, and they never hide anything in the ID buffer: smoke in front of a
stone doesn't make sight report the stone `occluded`. That keeps sight's per-subject facts about geometry, which is
what agents check (is the tower there, is it hidden by the cliff). What the effects themselves cover is reported
separately: each entry in a packet's `effects` has its screen box and estimated covered pixels, so an agent can tell
"the stone is visible but behind fire" from the two lists.

### Lights from effects

An effect may carry a point light (`light: {color, intensity, range, offset, flicker}`), placed at the emitter,
flickering with deterministic noise of time. Effects add at most `[vfx] lights` lights (nearest to the camera first)
after the world's own, within the frame's 16.

**An effect that ends dims its light with its particles** (2026-11-24; `vfx::light_fade`, the world and
`vfx_preview` alike): from its last particle's birth the light's level is the light the particles still give over
what they gave then (closed form: each emitter's stream and bursts, every particle fading to nothing over its life,
weighted by its emissive brightness; a burst's cycles summed in closed form, for any count Scintilla allows, up to
1,000: until 2026-11-25 only the first 64 were counted, and a 200-cycle burst's light went from full to nothing in
one frame), so it falls as they die and is out with the last one, never a step. The emitter that only keeps an
effect's time with its gore left out (`specula_effectus::GORE_KEEPER`) is never evaluated, drawn or counted here.
`perf_light` reads no effect light (its budgets and counts are the scene's lights), so a reach that follows
`params.size` changes none of its figures; the frame's own effect-light count is by number (`[vfx] lights`), not
by reach. Before,
it stayed at full until the last particle died and then went out at once (a pop). A light's reach also follows the
flame as drawn: the entity's scale **and `params.size`** (it followed the scale only). Both are the engine's light
code, not an effect's definition: every effect that ends, Sepulcra's own copies among them, now fades its light out
where it popped, and a Sepulcra fire drawn at `params.size` 1.15 lights 15% further; the effects still compose byte
for byte. A light's own range and intensity at an entry's arguments are composed by the library of effects
(`specula-effectus`: `size` scales the range; the entries' other arguments, such as a fire's `radius`, are each
entry's own).

### Photosensitivity

Player safety (WCAG 2.3.1: no more than three flashes in any one second, general and red). Two layers: per-effect
checks are the early warning agents see first; the **flash watch** on the final image covers what no effect can know.

**Per effect, two steps.** (1) A fast analytic first refusal (`specula_scintilla::flash`, refused when parsed with the
`photosensitive` code, wherever the effect comes from: `vfx_set`, props, a loaded world). (2) **The measured check**
(`specula_scintilla::pictura`, below), which decides: an effect is accepted when written only if its own particles,
drawn and scored by the flash watch's own measure, pass. The analytic rule stays only as a margin in front of it: what
it passes is then measured; what it refuses and the measured check would pass stays refused (its light flicker, which
the drawing does not see, and flicker faster than 60 frames a second, which the drawing would alias). The analytic
model: At a close reference view (3 m, 60°, 720 lines) three signals are summed
over everything one instance plays at once, then sampled 120 times a second in windows around every onset (each
emitter's start, each burst's first and last cycle) and in the steady state, so late strobes are seen:

- **brightening:** area × alpha × luminance (capped at white), over a dark background;
- **darkening:** area × alpha × (1 − luminance) of the alpha-blended share, over a bright background;
- **red:** the area × alpha of saturated red (`R / (R + G + B) ≥ 0.8`, red value `(R − G − B) × 320` of 20 or more).

Area is the quad (`size² × E[random²] × params.size²`) times the texture's coverage (frame by frame for built-in
flipbooks); colour is the gradient × tint per channel × emissive × intensity, linear. Every burst cycle at its time,
every rate emitter's births at regular `i / rate` times (the worst phase), and the light (its range's area, at most
the view, × 15% reflected × its flicker level) go into the same timelines; random lifetimes are mixed (half the
shortest, half the longest). A transition is a change of half the significant area at full brightness (a quarter of
the 10° central field) that is also a tenth of the larger side; a flash is a pair; more than three in any second fails.
Each particle's own life (curves, built-in flipbook frames) and a flipbook's frame sequence at its frame rate are
checked too. Bounded: under a millisecond for any legal effect (`flash_cost`, a work-count test).

**Per instance, in the write policy** (`crate::vfx::write_rules`, run by every checked writer: agents' commits
under every `Rule`, what agents ask the hosted game, a module or a live Lex run to do, and modules' own requests). **A
write is judged only by what is the same whenever it is asked** (the lead, 2026-11-25): an instance made or changed
must name an effect there is (`unknown_effect`, `invalid_effect_file`) with arguments in their ranges
(`invalid_effect_args`); a **world effect** played with params must stay within three flashes a second by the
analytic rule (`photosensitive`), and an effect `vfx_set` adds or changes must stay so for every instance already
playing it with params (`photosensitive`, naming them); one write asks for at most 64 distinct effect-and-params
checks (`too_many_effect_params`). A library entry or a project effect with params is accepted on names, units and
ranges (the rule needs the composed effect: it is made on a worker, where the rule's figure is recorded with the
composition and reported in `vfx_info`'s `rule_flashing` and the frame's problems, never a gate). **A write never
composes** (until 2026-11-25 it composed inline, and a `world_batch` of 64 torches held the engine thread half a
second). **Nothing at drawing waits for or is refused by a flash check** (no verdict, no pending state: the particle
lane's second review showed a verdict made on a worker deciding what a capture drew and whether a module's write
succeeded by the worker's timing, and still not making play safe): **the guarantee that a player is not shown a
flash is the governor's** (stage 1c), which measures the frame about to be shown. Until it is built, an instance a
module, a game or a loaded world plays with params that flash is drawn (the flash watch reports it). An agent's own
call is checked on its connection thread before it is handed over (`crate::effectus_compose::on_caller`, its check
`caller_flash`, the measured check above) and refused when what it plays flashes at the reference view. The regression table (`write_policy/tests.rs`) has a row for each path.

**Beams.** A stroke's area is its width × its drawn length, the length taken as the reference view's diagonal with its
branches at their longest (a target can be anywhere, so the longest a beam can show there), capped at the view. A beam
that takes new shapes (`reshape` once a stroke lives long enough to see one, or new strokes born one after another)
changes pixels while its total light stays the same, which the summed timelines can't see. **Every new shape is
counted as a transition throughout the band the path sways in**, so a beam flashes `floor((ceil(new shapes a second)
+ 1) / 2)` times a second wherever that band is a significant change (its changing area, the band, or for a path
wider than its sway only its two edges, × the drawn length × the stroke's peak signal, at any of 48 lengths from the
diagonal down; cause `beam`). New shapes a second are births × the shapes one stroke takes in its life (overlapping
strokes add up), and at least one stroke's reshapes. Strokes from bursts that fire once (a strike of several bolts)
count the same way: the most strokes born less than a second plus a life apart, each with the shapes it takes in at
most a second (before 2026-11-24's third pass they counted for nothing, so three one-off bursts of three short
bolts, nine shapes in 0.4 s, passed). **So a visible jagged beam takes at most 6 new shapes a second**
(7 changes in any one second at most, 3 flashes); a straight one (`jag` 0) and one too faint to be a significant change
anywhere are free, and so (until review 1 of 2026-11-24) was a straight one: wrongly, since its branches move at
every shape (the watch failed such a beam over 35% of the frame); a straight beam is free only without branches.
`flash::tests::beams_count_every_new_shape` and `beams_at_every_corner` hold it. **This rule has holes the measured
check closes** (the review's: two beam emitters on different paths judged one at a time, not summed; a beam's shapes
and the summed timeline judged apart, so a beam at its limit plus a pulse or a pop passed): three builders wrote three
hand-made rules and each was shown to pass something the watch fails, so the lead's decision was to stop modelling
and measure.

**The measured check** (`pictura::measure`; refusal `photosensitive` with what it measured, or `flash_unverified`
past its ceiling). The effect's own particles as the evaluator gives them, drawn on the CPU at the reference view
(eye 3 m from the emitter, 60°, 1280 × 720) at 60 frames a second, then scored by the watch's own code
(`specula_scintilla::vigil`, which the window and the captures run on real frames: one implementation). Drawn as the
shader draws: camera-facing, stretched, capsule and flat quads, each emitter's built-in texture and flipbook frame
(an asset texture drawn from its own pixels, which the caller reads from the engine's assets folder; with its pixels
unknown it is taken as a solid square, and a flipbook over it, whose frames could flash, is refused as unverifiable:
`flash_unverified`), the display transform both ways at the world's exposure (`world_env`'s, as the engine last
published it; 1 for a new world; the answer says which: ACES, and linear, as a world that does not tone-map shows it:
the frame clamps at white only when shown), premultiplied blending in linear
light. Two placements (the emitter at the centre; for beams, a beam corner to corner over 80% of the view's
diagonal, the longest whose sway stays in view), two seeds for beams, over black and (blended particles) over white.
Windows of 2 s from every onset and end and the steady state, each fed to a fresh watch. The grid is coarse: texels
8 pixels across, sampled at their centres, a particle narrower than 1.5 texels drawn that wide at full brightness.
Each frame is evaluated once and rasterised once into every background and curve at once (each layer's values made
by the same operations as if it were drawn alone, so the verdicts are those of four separate drawings); a slanted
quad is tried only over the texels of each row it can reach; a texel whose value did not change is not stepped (exact:
stepping is idempotent, `vigil::tests::skipping_is_exact` holds it against stepping every texel over 4,000 frames).

**How coarse it may be, measured:** against the watch's own resolution (2-pixel texels, nothing widened) on the
same drawing, 120 random effects weighted to the dangerous ones: never looser, 19 stricter
(`pictura::tests::coarse_never_looser_many` runs 400); against the engine's own frames, "Measured (2026-11-24, the
measured check)" below. **Why it reads the review's 0.3 m jagged beam at 6 shapes a second higher than the review
did:** the review's probe drew it at one length and one seed and measured 1.6%; the check also draws it corner to
corner, and there it fails at the watch's own resolution too: 4.5% (one seed) and 5.2% (two), against 6.0% at
4-pixel texels and 10.9% at the check's 8. So the refusal is right, and the coarse grid reads about twice the area
of the fine one on beams (a texel of 8 pixels flips whole where the watch's 2-pixel texels flip in part); 4-pixel
texels would read closer for four times the cost, so the check keeps 8.

**Cost**, release, this laptop with other lanes building (all four cores busy): the built-ins 18 ms (impact) to
650 ms (smoke, whose big puffs are drawn over two backgrounds and two curves), most of them 50 to 150 ms, after a
one-time 180 ms to decode the built-in textures; a lightning bolt (`bolt` in the pictures) about a second. **The
ceiling is said before the work:** `pictura::estimate` must be at most `MAX_WORK`, **55 million units**; past it the
effect is refused as unverifiable (`flash_unverified`, with `estimate` and `max_work`), and so is one whose windows
add up to more than 24 s of frames. **The estimate comes from the effect's own extent at the check's own view**
(2026-11-28; before, it charged every frame the full fill cap, 25 times a thin beam's work, and refused the plain
single-stroke beam at 60 million: it is 14 million now): frame by frame over the frames the check draws, the
evaluator's work in closed form (each emitter's visits and particles alive then, at its own cost per particle); the
texels drawn and the texels watched from the particles themselves, sampled ten times a second (each emitter's texel
box and the texels its quads can write, a texture's share of texels opaque enough to be written, the fill cap's
thinning), between samples grown by how far its particles can move and what it can have given birth to, and from the
emitter's reach where nothing was sampled; a window's first frame watches the whole view. The sampling costs about a
sixth of the evaluation, and is skipped for an effect whose evaluation alone is over the ceiling. **It is never under
the work done, and within a factor of 10 of it where the work is a tenth of the ceiling or more (where it refuses),
within 20 below**: the stated factors are what is measured (2026-11-28): over the particle lane's set (built-ins,
24 random effects, the review's beams, the full view) 1.38 to 3.35 at a tenth of the ceiling or more and up to 5.44
below; over the library's words at their defaults and every corner (1,915 sets, 2026-11-28), least 1.22, median
2.29; at a tenth of the ceiling or more (663 sets) 1.31 least, 2.15 median, **8.77 greatest** (a fire of radius 5
and size 10 laid flat, whose sheets live up to ten seconds, fewer drawn, while the estimate's draw part stays at the
fill cap: the factor was 8 until then); 19.0 below (a small effect's reach, with worst-case speeds, is drawn far
smaller than the box watched). A check still stops itself at the ceiling whatever the estimate said.
A particle's texels are charged as the share of its texture's frame the view can show, of its whole quad: an
unstretched quad by the rings of its frame its visible part reaches; a flat or stretched one, whose visible part is
not known, by its frame's whole share of its whole quad, up to its box in the view. (The factor was 5 and 16 until a smoke corner whose few puffs were each larger than the
view, which showed their fuller middles, was found estimated at 12.88 M for 13.83 M of work.)
(`pictura::tests::the_estimate_bounds_the_work`, `specula-effectus`
`the_measured_checks_estimate_holds_over_the_library`, every corner in the ignored
`the_measured_checks_estimate_holds_over_every_corner`). The ceiling also holds while a check runs: one whose work
passes it stops and is unverified (`a_check_stops_at_the_ceiling_while_it_runs`). `Measured::work_parts` and
`pictura::estimate_parts` give both by their parts (evaluated, drawn, watched). On the Intel reference without other
load: not measured. (It was 300 million, about 11 to 16 s here, until 2026-11-27.)
**The estimate still depends on the seed** (open, the lead's decision): it samples one instance's own particles,
and a particle's stream is keyed by its emitter's name and the instance's seed, so another seed's particles can
take more work than the estimate said (a fire at radius 5, height 3 and size 10 was estimated at 55.2 to 56.2 M
over seeds against the 55 M ceiling). A bound over every seed from the emitters' declared ranges alone (each
emitter's most particles visited at the frame's keep, by the stride the evaluator steps by, times the most texels
its largest particle can write at the nearest depth its reach allows) was measured on 2026-12-11 and refuses nine
of the library's words at their defaults (smoke 89 M, explosion and its aliases blast and boom 98 M, sparks 147 M, welding 58 M, campfire 130 M,
bonfire 258 M, grenade 65 M: 7.5 to 77 times their work), so it is not built.

**Where it runs: on an agent's own connection thread, and nowhere else** (the lead, 2026-11-25: "the flash check
is an author's tool; the governor is the guarantee"). `crate::effectus_compose::caller_flash` is its one entry in the
engine, called by `on_caller` before an agent's call is handed to the engine: for `vfx_set`'s effect (at its default
params: refused with what it measured), for `vfx_check`'s and `vfx_preview`'s subject (an inline definition, or an
entry or effect by name with its args and params: the result is the answer's `flash_measured`; `vfx_check` is not
`ok` when it is refused), for `effectus_get`'s entry with its args, and for the component of an agent's own
`world_spawn`, `world_set` and each op of a `world_batch` (an entry or a built-in at its default params is held by
the library's own tests instead; `explosion` and `bonfire` (an alias of `fire`) fail them today and is listed in
`every_entry_passes_the_measured_check_at_its_defaults` until it is calmed), up to 64 distinct checks and 110 million units of estimated work a call (about four
seconds); past that the rest are written with the analytic rule only and the answer says how many
(`effects_unmeasured`). Its results are remembered by the effect's content, the params (the seed left out), the
exposure and its asset textures' files (1,024 kept, the least recently used let go) in a store only callers'
threads read. **Nothing in the engine's loop measures, waits for or looks up a flash verdict**: no instance waits to
be drawn for one, no write is accepted or refused by one, no capture waits for one (there is no pending state; the
particle lane's second review showed that one made on a worker decided what a capture drew, whether a module's write
succeeded, and stalled the engine thread past 1,024 distinct effects). A write is judged only by the analytic rule,
which is a pure function of the write; an effect written another way (`world_set` on `/vfx`, a module, a world
loaded from disk) is held to the analytic rule only. **A check that did not measure does not say `ok`** (the
lead, 2026-11-28): an agent's `vfx_check` answers `ok: true` only when the measured check ran and passed. Its
`{entity}` subject is measured too: the engine's answer carries what the entity plays (its effect as composed, its
params and seed) to the agent's connection thread, which measures it there as any other subject and takes the
hand-over out of the answer (`vfx_tools::finish_entity_check`); a subject that cannot be measured (past the call's
budget, or its effect not read back) is answered `ok: false` with `flash_measured: {code: "unmeasured", why}`. A
playtest's or the editor's step, which runs on the engine thread, stays analytic: its `ok` is the analytic checks'
and its `flash_measured` says `measured: false` with how to measure it (the governor is its guarantee). Test:
`vfx_tools::tests::an_agents_check_of_an_entity_is_measured_and_never_ok_unmeasured`.

**Both checks, and what each covers.** An effect, and an instance with its params, must pass both. The analytic rule
(`flash`) is cheap and runs everywhere (parse, the write rules, every instance as it is first evaluated); it sees
what the drawing cannot: flicker faster than 30 Hz (sampled 120 times a second; at 60 frames a second the drawing
would alias it), the flicker of an effect's light on the surfaces round it (not drawn), a flipbook's frame rate, and
each particle's own life curves. The measured check sees what the analytic rule models badly: several emitters
together, a beam's shapes with a pulse or a pop, branches, patterns, red, the real coverage of textures, both curves
and both backgrounds.

**What is and is not guaranteed today.** The measured check covers **one instance, still, at scale 1, at the
reference view, at one stated exposure**, and its answer says so; it is an author's tool. It does not cover several
instances together, a camera nearer than 3 m (the built-in fire passes at 3 m and fails the engine's own watch at
1.2 m: 4.9% of the view), an entity's scale, an emitter or a target that moves (a straight laser whose target swings
across the view fails 30% of the frame at 2 Hz), bloom, grading or LUTs: the flash watch sees those on the final
image, and only warns. **Only the governor (the effects library's stage 1c, not built yet), which measures the frame
about to be shown with everything in it, will be able to say that nothing that flashes is shown**; nothing in the
engine says it today. A governor that dims one-shots when together they would
flash (the next stage of the effects library) needs from the engine, at runtime, the watch's own per-frame result
fed back: which cells are failing or close to it (the cells' flash counts in the last second, 40 × 23 values at
720p) and which effects cover them (each instance's screen box, already in the frame report); the window's watch
already runs every frame on the GPU and is read back a frame or two late, so the cost is reading its cells into the
effects' build (about 1,000 values a frame) and a lag of two frames; for captures, the per-view history already
exists.

*Measured, 2026-11-24.* The first model counted a pixel's mean: lit with chance `p = width / band` at each shape, it
flashes `shapes × p(1 − p)` times a second, which never passes 3 below 12 shapes a second. Checked against frames: a
probe outside the repository evaluates beams with this crate, draws every segment
as the shader does (the `soft` texture, additive, colour clamped at white, over black: the most contrast) at the
reference view (1280 × 720, 60°, 3 m), at 60 frames a second for 5 s, along the view's diagonal at the lengths where
`p` is 0.5, 0.25 and 0.12 and the whole diagonal, and measures them by the flash watch's own rules (`flashwatch.rs`,
copied: 2x2 texels, 32-pixel cells by their mean and their pattern, a cell failing over 3 flashes in the trailing
second, the frame failing when failing cells cover 2.78% of it), and also the share of texels that themselves flash
more than 3 times. White beams, `emissive` 6, 16 segments; "worst" is the worst length:

| beam (width, jag, branches) | shapes/s | first model | watch: failing area, worst frame (frames over / 240) | texels over 3 a second |
|---|---|---|---|---|
| 0.3 m, 0.6, 0 | 12 | accepted (3.00) | **7.9% (193)** | 3.6% |
| 0.1 m, 0.15, 0 | 12 | accepted (3.00) | **6.2% (139)** | 1.0% |
| 0.1 m, 0.6, 8 (64 segments) | 12 | accepted (2.98) | **58.9% (240)** | 33.7% |
| 0.1 m, 0.6, 0 | 12 | accepted (2.98) | 2.1% (0) | 0.4% |
| 0.02 m, 0.6, 0 | 20.5 | accepted (2.97) | 0.3% (0) | 0.06% |
| 0.01 m, 0.6, 0 | 30 | accepted (2.41) | 0.1% (0) | 0.03% |
| 0.1 m, 0.6, 0 | 12.5 / 15 / 20 / 30 | refused | 2.4% (0) / 3.3% (20) / 5.9% (240) / 13.2% (240) | up to 3.1% |
| 0.02 m, 0.6, 0 | 21 | refused | 0.3% (0) | 0.06% |

So the first model was **not safe**: it accepted beams that fail the watch in most of their frames (wide ones, and
branched ones, whose lit share of the band is far above `width / band`), and it also refused thin ones that measure
far under the limit. A second model counted, exactly, the chance that a pixel changes at least 8 times among the
shapes of a second (`ceil(shapes) + 1` independent shapes); it still accepted wide beams at 7 shapes a second that
failed the watch in single frames (3.0% to 4.6% failing area: 0.3 m wide at `jag` 0.15 and 0.3, 0.2 m at 0.15),
because the watch's cells count a pattern transition whenever a quarter of their texels change, which a beam wider
than a few pixels does at nearly every shape, and a 1 s window can hold one shape more than the rate. Counting every
new shape is the rule that holds by construction; measured at 6 shapes a second (0.3 m at `jag` 0.15, 0.3 and 0.6;
0.1 m and 0.3 m with 8 branches over 64 segments; 0.2 m; 0.01 m), **no texel and no cell flashed more than 3 times in
any second (failing area 0 in all 240 frames of every case)**. What it refuses that measured safe: thin beams (0.01 to
0.05 m at the reference view, failing area under 2.7%) at 7 to 30 shapes a second. That is kept refused: the watch's
cells are 32 pixels at any resolution, so a beam 2 pixels wide at 720 lines is 6 at 2160 and changes a cell's mean by
the threshold. Not measured: the engine's own window and captures of these cases (the probe's drawing is the
shader's, by hand), resolutions above 720 lines, frame rates other than 60.

**For a flash governor**, `flash::coverage(effect, params)` (now `pictura::coverage`) answers from the measured
check's own frames, 60 times a second over the effect's first second (or until it ends): `cover` (the share of the
view it shows on), `changed` (the share that changed by a transition's worth since the frame before: starts, ends,
flicker, a beam's new shape), `up` and `down` (the mean luminance it adds over black and takes over white), `red`
(the share it makes saturated red) and `onset`. The model it replaced read a particle's light only to half its life
(the end of a pulse was dropped), counted brightening only, and took every beam at the view's diagonal (review 1,
finding 5); `flash::tests::coverage_follows_the_effect_while_it_shows` holds the new one. **Against the engine's own frames**
(2026-11-24, integrated GPU, release engine, a world over black with the ACES curve at exposure 1, no bloom; each
effect alone at the reference view, 61 captures over its first second, measured per 8-pixel texel at its centre
pixel as the coverage measures over black; the engine's instance has its own seed, so the particles are not the same ones): for effects that brighten (additive, or bright alpha-blended) the
covered share agrees to within 0.004 of the view at every frame (most within 0.0015: fire 0.0098 / 0.0090 at its
largest, check / engine; trail 0.0143 / 0.0149; impact 0.0336 / 0.0331; a random alpha-blended effect 0.1508 /
0.1503), the changed share to within 0.0023 of the view at its largest (column 0.0196 / 0.0219), `up` to within 0.0015, and red to within
0.0005 (fire, the only red one: 0.0014 / 0.0019). Two kinds differ by design: an effect that darkens (smoke,
dust_puff) shows `cover` over white, which a capture over black cannot see; and a beam's figures are the larger of
the centre and the beam across the view, which the captures did not draw (arc: 0.087 against 0.015 at the centre
alone). The darkening side (`down`, cover over white) is not compared with engine frames: a world's white background
goes through the curve (ACES maps 1 to 0.80), the check's white does not.

**Not covered per effect** (the flash watch covers them, and warns): several instances together, an entity's scale, a
camera closer than 3 m, bloom, grading and LUTs, flipbooks over asset PNGs in the analytic rule (`flash_unchecked`, a
warning; the measured check draws them from their pixels), sizes and lifetimes beyond the mixes above,
what is behind an effect (backgrounds are taken as dark for brightening and bright for darkening), and everything
that isn't an effect (lights the world sets, the interface, game code).

**The flash watch** (`crates/specula/src/flashwatch.rs`, `shaders/flash_*.frag`) reads the final image whole,
interface included:

- **The window:** after the overlay, a half-resolution pass (`flash`) moves each texel's state on from the previous
  frame's. A texel stands for a 2x2 block of pixels, read with one bilinear tap at its shared corner (the exact mean
  of its linear colours; a partial block at an odd edge clamps onto its own pixels). It keeps its luminance and red
  value at their last extremes, the direction they were moving, this frame's means and whether it made a transition,
  in one of the window's two RGBA16F images (about 1.8 MB each at 720p; frames alternate between them, so nothing is
  copied). A second pass (`flash_cells`) reads only that state: each 8x8 block's mean (every pixel weighted once,
  partial blocks counting only their own pixels) and the share of its pixels whose texel made a transition. The
  blocks (8 bytes each, `flash_copy`) are read back a frame or two late and summed into 32-pixel cells, each block
  weighted by its pixels, so every pixel counts exactly once at any window size (a unit test checks the weights at
  1280x720, 1920x1080, 1366x768 and odd sizes). Means are kept to 1/255 (the thresholds are 0.1 and 20/320). The
  window needs SAMPLED, linearly filterable swapchain images; without them, or past 4096 x 2304,
  `flash.window_unsupported` says why.
- **Captures:** the same state on the CPU from their own pixels (every second pixel across and down), at simulation
  time, kept per view (up to 8, least recently used out first), so the same captures give the same report.

A texel *transitions* when it moves back from an extreme: relative luminance by 0.1 with the darker side under 0.8
(general), or the red value `(R − G − B) × 320` by more than 20 while saturated red. Each cell is watched two ways: its
mean luminance and red value (a uniform strobe), and its **pattern** (a checkerboard, stripes or dots inverting, a
red/green checker: their means don't move). **As built until item FW**, the pattern counts frames: a frame where at
least a quarter of its pixels transitioned counts one, whichever texels made it and whichever way they moved, so a
change that takes several frames to cross a cell is counted in each, and changes that do not oppose are paired
(`rev-fxt/2`). **The rule FW builds** ("The pattern rule, corrected to its source", below; FW-a for the check and
the captures, FW-b for the window, which keeps the old rule until then) counts each texel's own transitions, and a
cell fails by its pattern when texels standing for a quarter of its pixels each made more than three flashes of
either kind, general or red, in the last second. A flash is a pair of transitions, an odd one counting as a flash; a cell fails
with more than three in the last second (seven transitions); the frame fails when the cells failing by either kind,
general or red, together cover 2.8% of the view (a quarter of 341 × 256 on the 1024 × 768 screen WCAG assumes,
scaled to the viewport).

**The thresholds against the standards** (checked once, 2026-11-28, against the research note R8-C5: WCAG 2.2's
glossary and its Understanding page for 2.3.1, ITU-R BT.1702-3, and EA's IRIS as an open description of an
analyser). Two were laxer and were made as strict as the standards, with a test each (`vigil`'s
`seven_transitions_in_a_second_fail_and_six_pass` and `general_and_red_flashes_are_weighed_together`); the rest
are equal or stricter, or differ where only a decision can settle them (below the table).

| What | The engine measures | The standard says | Where the engine stands |
|---|---|---|---|
| Relative luminance | L = 0.2126 R + 0.7152 G + 0.0722 B on linearised sRGB (C ≤ 0.04045: C / 12.92, else ((C + 0.055) / 1.055)^2.4) | WCAG 2.2 glossary: the same | equal |
| A general transition | a move back from an extreme by ΔL ≥ 0.1, the darker side L < 0.8 | WCAG: opposing changes of 10% or more of the maximum, darker image below 0.80; BT.1702: 20 cd/m² below 160 cd/m² on a 200 cd/m² SDR white (the same in relative units) | equal |
| The first transition from rest | counts (a steady dark cell that lights is one transition) | WCAG note 2: a transition is between adjacent peaks and valleys | equal |
| A flash | two transitions; an odd transition counts as one more (rounded up) | WCAG: a pair of opposing changes; BT.1702: "more than three flashes (six changes)"; IRIS: 4 to 6 transitions are 2 to 3 flashes | equal for the mean track and for each texel, whose transitions oppose by construction (it was laxer: rounded down, a cell failed only at eight transitions). **Not equal for the pattern track as built until FW**, which pairs frames whose transitions need not oppose (this row said "equal" until 2026-12-11: `rev-fxt/2`) |
| The count | more than three flashes in the last second, a sliding window of 1 s at every frame | WCAG: no more than three in any one-second period; BT.1702: flashes 334 ms apart at 60 Hz always pass (at most three a second) | equal in the count; **not in the second as built**: times compared in f64 put 61 frames in the window at 53 of 341 frames (`rev-fxw/1`), so a 3 Hz strobe can fail. Mended with FW-a: the second counted in frames where the rate is known, from times with half a frame's tolerance elsewhere ("The pattern rule, corrected to its source", rule 4) |
| The area | the share of the view whose cells (32 px) fail, of either kind together, against 25% of 341 × 256 on 1024 × 768 = 2.78% of the view | WCAG: all flashes at the same time together within any 10° field, 0.006 sr, about 25% of a 10° field, 341 × 256 on 1024 × 768 for 15-17 in at 22-26 in; BT.1702: 25% of the whole screen | stricter: summed over the whole view, not one 10° window, and over cells that failed at any time in the last second, not at the same time (it was laxer: general and red were each weighed alone) |
| Red | the red value (R − G − B) × 320 in linear light changing by more than 20 while R / (R + G + B) ≥ 0.8 | WCAG 2.2 note 3 (informative, after ISO 9241-391): one state with R / (R + G + B) ≥ 0.8 and the two differing by more than 0.2 in CIE u′v′; WCAG 2.0's working definition: the engine's | differs (for the lead, below) |
| The pattern of a cell | as built until FW: a frame where a quarter of its pixels made a transition counts one. FW: the cell fails when texels standing for a quarter of its pixels each made more than three flashes in the last second | WCAG: the area of the pixels that flash; a fine balanced pattern (squares under 0.1°) is exempt | differs: FW counts at each location, which is the engine's reading of the source (R8-C5's per-pixel analyser is its writer's sketch; IRIS works from a frame-average difference over the flashing area), and its area by the cell (whole at a quarter, nothing under it); fine balanced patterns are not exempt (stricter). "The pattern rule, corrected to its source", below |
| Long runs | not measured | BT.1702: flashing over 5 s may be a risk even if it complies; IRIS: 2 to 3 flashes a second over 5 s fails its own extended rule | not a threshold of either standard; not measured |
| HDR | not applicable: frames are clamped at white before they are scored | BT.1702: a Michelson contrast of 1/17 above 160 cd/m² | equal for SDR |

**Where the engine differs, for a decision, unchanged:**

- **The viewing distance and the frame's size.** 2.78% of the view is WCAG's own share only when the view fills a
  15-17 in screen seen from 22-26 in. A 27 in monitor at 60 cm puts a 10° field at about 82 cm² of its 2,009 cm², so
  a quarter of it is about 1.0% of the screen (the engine is laxer there by about 2.7 times); a television at 2 m
  under BT.1702 allows 25% of the screen (the engine is far stricter). Which display a game is judged for is a
  decision, not a measurement.
- **Red.** The engine counts a change of the red value within saturated red, WCAG 2.0's working definition; WCAG 2.2's
  informative note counts a change of chromaticity by more than 0.2 in u′v′ with one state saturated red. The
  engine is stricter where a red brightens or dims without changing hue (2.2 counts none: same chromaticity) and
  where red turns orange (linear (1, 0, 0) to (1, 0.2, 0): a red value change of 0.2, 0.13 in u′v′); it is laxer where a dim
  red, (R − G − B) under 0.0625 in linear light (an sRGB red under about 71 of 255), turns to another hue: 2.2's
  note, read literally, counts it whatever its brightness (even a red of 1 of 255). Taking both would change the
  window's shader (`flash.glsl`) as well as this crate.
- **Sparse flashing pixels.** A cell counts when its mean moves by a transition or a quarter of its pixels move
  together. Flashing pixels spread thinly over many cells (under a tenth of each cell's mean, under a quarter of its
  pixels) count nowhere, though their sum could pass 2.78% of the view; WCAG counts the pixels. (This said until
  2026-12-11 that "the quarter is what keeps a fine balanced pattern, which WCAG exempts, from counting": false as
  measured, since a 2-pixel checkerboard at 5 Hz, inverting every 6 frames (10 inversions a second), fails the
  window's 2-pixel texels, `rev-fxt/2` case (e).) Under FW the same holds of texels: those flashing more than three
  times a second, spread under a quarter of every cell, count nowhere; FW catches what the old rule missed when a
  quarter flash out of step (case (g) of "The pattern rule, corrected to its source"). The default sparks fail it at
  the check's 8 pixels (`fxw/2`: 16 of 32 seeds) and pass at 2 pixels; the cause, the texel or the check's widening
  of thin particles, is not separated yet ("The sparks under FW").
Reported in `perf_frame` (`flash`, and an `errors` entry), `vfx_info` and sight packets (`flash`, once a view has a
history), with an event recorded when a failure starts; a minimised window's report goes `stale` and clears. **Warn
only for now;** a *protect* mode that dims what flashes in the failing cells for shipped games is reserved
(`Mode::Protect`) and is an M6 shipping item.

**The watch's limits, honestly:**

- The area is summed over the whole view, not any one 10° field: stricter than WCAG (two small strobes at opposite
  corners can fail together), so expect false positives there. Not "never the reverse": a cell's pattern is whole or
  nothing, so a field of cells each just under a quarter (with a few full ones) can hold more flashing pixels than
  the source allows and pass (case (h) of "The pattern rule, corrected to its source").
- Patterns finer than 2 pixels average out in the half-resolution state; captures read every second pixel. The red
  value is taken from each 2x2 block's mean colour, so red and another colour mixed inside one block count as less
  red.
- Red changes are counted as changes of the red value within saturated red; a change of hue that never reaches
  saturated red isn't a red flash.
- State changes that agents or game code make every tick (a `world_set` loop toggling a light or a material) are seen
  only by the watch, on the final image; no per-effect check can know them.

#### The pattern rule, corrected to its source (build item FW)

*Status: written 2026-12-11 (`ac8a325a`) on the investigation `rev-fxt/2` and the lead's decision of the same day
(its candidate K1); reviewed (`rev-fxw/1`: "code from it after these named changes"); the changes it named are made
in this round, by the lead's decisions on the review (2026-12-11), and are **not re-reviewed**; nothing built. FW is
two build items: **FW-a** (the CPU: `vigil`, `pictura`, the captures' path) **waits for the measurement `fxw/3`**
(lane scratch, taken beside this round: the sparks' texel against the check's widening, K5 over the library, the
chase below); **FW-b** (the window's GPU form) is **owed as text**: its details are written and reviewed in a round of
its own before it is coded. Code places are at `a80285da` (`m6-effectus-look`). A figure marked "`rev-fxt/2`" is that
investigation's, read for general luminance only, at instance seeds 0 to 7, with texels taken as the mean of their
pixels; a figure marked "`fxw/2`" is the measurer's table (instance seeds 0 to 31, caps 3 and 1.5, red included, on
the check's own drawing), placed under "What moves".*

**Why.** As built, a cell's pattern counts *frames* (`vigil.rs` 509-514): every frame in which texels standing for a
quarter of the cell's pixels make a transition is one mark in the cell's ring (329-352), and the marks are paired
into flashes whatever their direction and whichever texels made them. The engine reads the source as counting
flashes *at a location*, from peak to valley (below). That is the engine's reading, not the source's words: the
source defines a flash and a transition on "the luminance-against-time plot" of nothing named; the per-pixel analyser
of the research note (R8-C5, C5-6) is its writer's sketch, "not taken from any source"; and IRIS, the one open
analyser, works from a frame-average difference over the flashing area ("What FW misses", the chase). So a change that takes several frames to cross a cell is counted once in each of them,
and changes that do not oppose are paired: an edge that crosses a cell and comes back, 4 frames each way, is 8 marks,
read as 4 flashes, and fails the cell, though each texel turns twice (case (b) below); 8 frames each way fails with
the check's 8-pixel texels and passes with the window's 2-pixel ones. In the default explosion's failing runs
(`rev-fxt/2`: instance seeds 1, 3 and 4 at cap 3, 1 and 4 at cap 1.5) every failing cell fails by its pattern and
none by its mean; of the 416 to 448 texels of the failing cells, 1 to 31 (0.2 to 7.5%) make more than three flashes
in the second, and at most 3 of the 26 to 28 failing cells have a quarter of their texels over three flashes, against
the 26 the area needs. Cell (34, 5) at seed 1: every texel goes and comes back once (one flash each), 7 marks, read as
4 flashes.

**The rule, as a person applies it by hand** (luminance and red alike, each kind's transitions counted on its own
and the quarter taken over both kinds together; `step` is unchanged):

1. *A texel.* The window's is a 2 × 2 block of pixels, its value the exact mean of their linear colours; a capture's
   is the top-left pixel of each 2 × 2 block; the measured check's is 8 pixels across, sampled at its centre (a
   particle narrower than 1.5 texels drawn that wide). Each frame it has a relative luminance `L` and a red value
   `r = R − G − B` (linear) while `R / (R + G + B) ≥ 0.8`, else 0 (× 320 is WCAG 2.0's red value).
2. *Its state:* for each kind an extreme `E` and a direction (none, up, down). Its first value is its extreme, with no
   direction.
3. *A transition* (`vigil::step`, 170-195). With no direction, a value that differs from `E` by the step is a
   transition: the direction becomes the move's, and the value the extreme. Moving up, a higher value raises `E`
   (no transition); a value the step or more below `E` is a transition, turns the direction down and becomes the
   extreme. Moving down is the mirror. **The step** is `|E − L| ≥ 0.1` with `min(E, L) < 0.8` for luminance
   (`counts_lum`, 161-163), and `|E − r| > 20/320` for red (`counts_red`, 165-167). So every transition is the
   opposite of the one before it (a peak to a valley or a valley to a peak), a change in one direction is one
   transition however many frames it takes, and the first move from rest counts.
4. *A texel's flashes:* `n`, its transitions in the frames of the last second; its flashes `⌈n / 2⌉`. It flashes
   more than three times when `n ≥ 7`. **The last second** is counted in frames where the frame rate is known (the
   measured check, which draws at a fixed rate): the last `round(rate)` frames, the current one included (60 at
   60 Hz). For captures and the window, which are fed times, a frame is in the second when its time `tᵢ` satisfies
   `tᵢ > t − 1 s + h / 2`, `h` a frame's time at the nominal rate: times are compared with a tolerance of half a
   frame, so a frame that is a second old, give or take a rounding, is out. **The cell's mean track uses the same
   window.** As built, the window is `(t − 1 s, t]` compared in f64 on times `a + i / 60` (`vigil.rs` 345, 517;
   `pictura.rs` 1343), and frame `i − 60` falls inside it at 53 of the 341 frames `i = 60` to `400` (`rev-fxw/1`,
   recomputed in IEEE doubles): a second of 61 frames, in which a 3 Hz strobe (a turn every 10 frames, BT.1702's
   always-acceptable 334 ms) reads seven turns at those frames and fails. Today's code already does this, on the mean
   track and the pattern ring alike; it is mended with FW-a.
5. *A cell's pattern* (32 × 32 pixels, partial at odd edges): its pattern flashes are the largest `k` from 0 to 4
   such that texels standing for at least a quarter of its pixels each made at least `k` flashes (`n ≥ 2k − 1`); 4
   reads "more than three" (each kind's pattern flashes are reported on their own). **A cell fails by its pattern
   when texels standing for at least a quarter of its pixels each made seven or more transitions of either kind,
   general or red, in the last second**: a texel counts toward the quarter when either of its two counts reaches
   seven, as the source weighs "all the flashes ... together" and as the engine decided for the cells on 2026-11-28
   (`general_and_red_flashes_are_weighed_together`). So a cell with 20% of its pixels flashing general and another
   20% red fails; with 12% and 12% it passes. A texel weighs the pixels it stands for (fewer at an odd edge).
6. *Unchanged:* the cell's mean track (its mean luminance and red value followed as a texel's are, from the range it
   has seen while it has no direction), the cell's limit (it fails with more than three flashes by its mean or its
   pattern, general or red), and the frame's area (the cells failing of either kind together cover at least `AREA`,
   a quarter of 341 × 256 on 1024 × 768: 2.775% of the view). *Older than FW, and owed:* every cell weighs 1/n of
   the view (`vigil.rs` 521), so a part cell at an odd edge (the last row at 1280 × 720, half height, of 920 cells)
   counts as a whole one when it fails; "cover" is true only of whole cells. Weighing a cell by its pixels is not FW's.

By hand, for one cell: for each of its texels, write down the frames in which it turned (rule 3) and count those in
the second just past, general and red apart; mark the texels with seven or more of either kind; if the marked
texels stand for a quarter of the cell's pixels, the cell fails. Which way each texel turned needs no checking: rule 3 makes every turn oppose the one before.
The research note's sketch of an analyser (R8-C5, C5-6, marked "(mine)": its writer's, "not taken from any
source") does the same at each pixel and then sums the area in each 10° window, as the source's area clause reads;
the engine keeps its cells and sums the whole view (below). Counting at each location is the engine's reading of
the source, as "Why" says.

**What is kept per texel, and its memory.** For each kind, the sequence numbers of its last seven transitions and
how many of them are in the window (0 to 7). Seven are enough and needed: seven or more transitions in the window is
the same as the seventh newest being in it, and when a newer one comes the oldest goes. A sequence number is the
frame counter of the texel's own `History` (16 bits, wrapping); the window is given in frames: the `History` is told
how many of its frames, this one included, are in the last second by rule 4 (`Watch::frames_in(t)`, new: `round(rate)`
where the rate is known; else the frames it accepted whose time is over `t − 1 s + h / 2`, plus this one). A number
is in the window when `(now − seq) mod 2^16 < frames_in`. The comparison is exact in frames; which frames are in the
second is rule 4's (counted, or read from times with half a frame's tolerance). The wrap is safe while no kept
number is 65,536 frames old when it is read: captures and the window visit every texel of the hull every frame and
drop a number as it leaves the window, and a check's `History` lives one window of the check, at most 24 s (1,440
frames). **The `History` and the `Watch` count the same frames:**
- the `History`'s frame counter advances only on a frame the `Watch` accepts: a repeated capture time, which
  `Watch::feed` returns from early (`vigil.rs` 501), advances neither the `Watch` nor the `History`'s frame number;
- a `Watch` reset (time going back, a new grid) resets the `History`'s numbers, its counts and its hull;
- the drop of numbers that leave the window runs for every texel of the hull, the texels whose value did not change
  included: it runs before the test that skips an unchanged texel (`t.last`, `vigil.rs` 291), so a still texel's
  count falls as its turns grow old.

That is `2 × (7 × 2 + 1) = 30` bytes a texel, 32 with alignment (the CPU's `Texel`, 20 bytes today,
becomes 52), allocated with the texels at a new size and never per frame. The cell keeps, per kind, four sums (the
pixels whose texels made at least 1, 3, 5 and 7 transitions), and one more, the pixels whose texels made 7 or more
of either kind (the verdict's), where it keeps one share today; the watch's per-cell pattern rings go (two rings of
16 times, 288 bytes a cell), except for the window's path until FW-b (below). On a 1920 × 1080 view:

| texels | where | texels | today | added by FW |
|---|---|---|---|---|
| 8 px | the measured check, per layer (it draws at 1280 × 720: 14,400 texels, +0.46 MB a layer, four layers +1.84 MB) | 32,400 | 0.65 MB | +1.04 MB |
| 2 px, CPU | one capture view (up to 8 kept) | 518,400 | 10.4 MB (8 views: 83 MB) | +16.6 MB (8 views: +133 MB, so 83 MB become 216 MB) |
| 2 px, GPU | the window (FW-b) | 518,400 | 8.3 MB (two RGBA16F images, alternating) | +33.2 MB, the history alternating as the state does (decided: no compute pass; per frame two RGBA32UI, each a kind's seven numbers and a spare: FW-b's round states the formats); +0.5 MB for the counts |

The capture views' 216 MB at 1080p is not bounded by anything written for the low-end reference: **the bound (the
memory, or fewer kept views) is the lead's to set with FW-b's text.**

**Cost a frame: an estimate**, scaled from what the same work costs today (VFX.md, "Measured (2026-10-22)"); nothing
was measured for it.
- *Captures* (CPU, on an encode worker, never the engine thread): 2.5 to 3 ms at 1280 × 720 today, 11 to 13 ns a
  texel (reading the pixel, decoding it, `measure`, two `step`s, adding it to its cell). FW adds to each texel, per
  kind, one comparison of its oldest number with the window (a shift when it leaves), a push when it turns, and one
  sum's add: about 2 to 4 ns by that count. So +0.5 to 0.9 ms at 1280 × 720; at 1920 × 1080 about 5.6 to 6.8 ms today
  (scaled by texels) and +1.0 to 2.1 ms. **That count is under the one measurement there is:** the measurer's
  analyser (`fxw/2`, CPU, release, a loaded machine), which computes the coded rule, K1 and the means together, cost
  1.3 to 1.8 times the coded watch; on 11 to 13 ns a texel that is 4 to 10 ns more, +2.1 to 5.2 ms at 1920 × 1080. An
  upper bound for K1 alone, not a measurement of it. No frame budget holds it; a capture's report comes that much
  later.
- *The window* (GPU; the Intel reference): today `flash` 0.13 to 0.14 ms, `flash_cells` 0.05 ms and `flash_copy`
  0.005 ms at 1280 × 720. Per texel the state pass moves about 32 bytes (the frame's 2 × 2 pixels read, the state
  read and written) and the cells pass reads 8. FW adds the history read and written (64 bytes) and the counts
  written and read (2), and the blocks read back grow from 8 to 16 bytes or more (FW-b). **Assuming the passes are
  bandwidth-bound, which nobody has measured** (their time following their bytes: they read and write each texel
  once), about 0.5 ms at 1280 × 720 and 1.1 ms at 1920 × 1080 (about 0.45 ms there today, scaled): 6.6% of a 60 Hz
  frame on the reference. FW-b's round measures them. **No budget is written for the watch;** whether
  1.1 ms fits one is the lead's. The cheaper choice weighed: the window's history kept at 4-pixel texels (a quarter
  of the history's bytes, about 0.5 ms less at 1920 × 1080), which makes the window's watch no longer the 2-pixel
  reference the check is measured against.
- *The window's CPU side* (`from_blocks` and `Watch::feed`, 0.15 to 0.3 ms at 1280 × 720 today, on the engine
  thread): blocks of twice the bytes, four sums for a ring per cell: about the same, within 0.1 ms.
- *The measured check:* the texels stepped are today's; FW adds the visits below and the sums. Its work and the
  estimate's change; measured when built (and the count of sets refused as unverifiable taken again).

**Skipping stays exact.** The check steps only the texels its particles can reach in this frame or the last
(`region`), and not one whose value did not change (`History::update_texels`, 219-235). Under FW a texel's count can
fall while its value stands still (a transition leaves the window), so the `History` widens the region it is given
to the box hull of its regions over the frames in the window (kept in a ring that grows to the most frames a second
it has seen and then never allocates). A texel outside that hull made no transition in the last second (it was
outside every region, so its value stayed `outside` and it was not stepped): its count is 0, and leaving it out is
exact. The estimate charges the hull as texels watched (`pictura::estimate`, "watched").

**The window: FW-b, owed as text.** Decided here:
- the state pass (`flash_state.frag`) keeps each texel's history beside its state in **alternating colour
  attachments**, as the state alternates today, and writes the two counts (0 to 7 each) to one byte. No compute pass:
  `specula-gpu` has no compute dispatch, and the state pass is one fullscreen pipeline of one format
  (`render.rs:1384`, `fullscreen(Shader::FlashStateFrag, FLASH_STATE_FORMAT, ...)`), so it becomes a pass with
  several colour targets;
- the history and count images are **cleared when created and when resized** (counts left from another size, or
  never written, would read as transitions);
- the blocks pass (`flash_cells.frag`) sums, per 8 × 8 block, the pixels whose texels reached 1, 3, 5 and 7
  transitions of each kind and 7 of either kind (one count per block more than the eight per kind), read back as
  whole numbers beside the block's two means, so that a cell's quarter is compared on whole pixel counts, never on
  half-float shares;
- the engine gives the state pass the frame's sequence number and `frames_in` by rule 4, and feeds its watch each
  frame's blocks at that frame's render time (today `feed_window` feeds the wall time of the read-back);
- the texels' counts are kept on the GPU every frame, so the window **loses no transition; a verdict at the margin
  can still fall between read-backs** (a cell's verdict is read only on frames read back, and a texel's count can
  stand at seven for a single frame). The mean track still sees only the frames fed.

**What FW-b's round must state before it is coded:** how the two counts pack into one byte, and its format; the
attachment count and the formats of the state pass (the state RGBA16F, the two kinds' histories, the counts), against
the device's limit on colour attachments; the blocks' layout with nine counts of at most 64 (16 bytes held eight);
how the frame number and `frames_in` given to the shader follow rule 4's times; the memory (+33.2 MB at 1080p, above)
and the capture views' bound (the lead's); the passes' time measured on the reference iGPU; the tests (the GPU test,
the count image left uncleared on a resize, `feed_window` fed at the read-back time instead of the render time), and
the window's live checks after it (`window_check`, `vfx_check`'s part 3c).

**Between FW-a and FW-b the window keeps today's pattern rule.** `vigil` keeps the frame-mark ring for the window's
path only, named as temporary in the code and in FW-a's report ("window: frame-mark pattern until FW-b"); captures
and the check judge by FW. That is **a known difference between the window and the check** in the gap, by the hand
cases and the measurer's table: the window (the old rule, 2-pixel texels) is the stricter on a change that crosses a
cell over several frames (case (b), 4 + 4 frames, fails it; the default explosion's failures were of that kind: 5 of
32 seeds under the old rule at the check's 8 pixels, none under K1, `fxw/2`); the check under FW is the stricter on a
quarter of a cell's texels flashing out of step (case (g) passes the old rule at both texel sizes and fails FW; the
default sparks pass the old rule at every seed and fail K1 at 16 of 32 at the check's 8 pixels). A window that
passes what the check refuses, or the reverse, in that gap is this difference until shown otherwise.

**Each clause against its source** (R8-C5, rows of its second check, `.verify.md`, all VERIFIED):

| clause | the source | FW |
|---|---|---|
| a flash | row 3, "Flash: a pair of opposing changes in relative luminance" | equal at each texel, the location being the engine's reading (R8-C5's per-pixel analyser is its writer's sketch; IRIS reads a frame-average difference over the flashing area): a pair of its transitions, which oppose by construction |
| its size | row 5, "General flash: a pair of opposing changes in relative luminance of 10% or more of the maximum relative luminance (1.0), where the darker image's relative luminance is below 0.80. 'Opposing' means an increase then a decrease, or the reverse." | equal: the step, 0.1 with the darker side under 0.8 (red: more than 20/320, WCAG 2.0's working definition: "Red", above) |
| a transition | row 9, Note 2: "a transition is the change in relative luminance ... between adjacent peaks and valleys of the luminance-against-time plot. A flash is two opposing transitions." | equal at each texel, the location being the engine's reading (the source's plot is of nothing named): a transition is a move back from an extreme by the step; a monotone change is one, in however many frames |
| the count | row 4: no more than three flashes "in any one-second period"; BT.1702 (row 23): "more than three flashes (six changes)" | equal to BT.1702's six changes, and the engine's reading of WCAG's pairs: seven transitions in the last second fail, six pass, the second as rule 4 counts it (in frames where the rate is known; from times with half a frame's tolerance elsewhere) |
| the area | row 4: "all the flashes happening at the same time together cover no more than 0.006 steradians within any 10 degree visual field" | differs: a cell counts whole when a quarter of its pixels' texels flash more than three times, and not at all under a quarter; the failing cells are summed over the whole view against a quarter of one 10° field (as today, the lead's decision of 2026-11-28, until the governor's design) |
| the exception | row 7: "a fine, balanced pattern (white noise, or a checkerboard whose squares are smaller than 0.1 degree on a side) does not violate the thresholds" | stricter: not exempt |

**Where FW is stricter or laxer than the source, and why.**
- *Fine balanced patterns: stricter, plainly.* A checkerboard of 2-pixel squares at 5 Hz (inverting every 6 frames,
  10 inversions a second) fails the window (each texel turns 10 times in a second, 11 in today's 61-frame second;
  every cell fails) as it does today; WCAG exempts squares under
  0.1°, which on the engine's scaling is `(341 / 1024) × width / 100` pixels: 3.4 on WCAG's 1024-pixel screen, 4.3
  at 1280 and 6.4 at 1920. The texel sees the squares' changes and not their size. Whether to honour the exemption
  (it needs a measure of a pattern's scale and balance) is not decided here.
- *A cell rounded up: stricter by up to four times.* A cell with a quarter of its pixels flashing counts its whole
  area. The default `sparks` fail K1 at the check's 8 pixels (`fxw/2`: 16 of 32 seeds, 2.83 to 3.04%) and pass it at
  2 pixels; what makes them fail is not separated yet ("The sparks under FW", below).
- *Under a quarter: laxer.* Texels flashing more than three times a second, spread under a quarter of every cell,
  count nowhere. With the whole-view sum this misses a 10° field whose pixels flash past the source's quarter while
  its cells stay under theirs: a field in which full cells cover just under a quarter and every other cell flashes
  in just under a quarter of its pixels holds nearly `0.25 + 0.75 × 0.25 = 44%` flashing pixels and passes, when
  nothing else in the view fails (case (h): 37%). It also passes widespread sparse twinkle
  (case (g′)), which the source, judging one 10° field at a time, passes too. **Owed as a question to the lead:**
  K4 (below) would count every such texel by its area, at no more cost than FW (the same per-texel counts; the cell's
  share summed by area where FW compares it with a quarter), and would never be laxer than the source's area under
  the whole-view sum; but the same sum makes it up to nine times stricter than the source on twinkle spread over the
  view (2.78% of the view where the source needs 25% of a 10° field: case (g′)). The rule the research note's
  sketch describes (each 10° window's flashing area against a quarter of it: "K5", below) is neither, and waits for the
  governor's decision on the viewing field.

**What FW misses, with its case.**
- *A flicker that moves* (`rev-fxt/2` case (f2)): a 16-pixel bar blinking at 10 Hz with a contrast of 0.15, carried
  across a cell at 2 pixels a frame. Each texel is under it for 8 frames and turns at most 4 times in a second
  (2 flashes); the cell's mean moves under 0.1. By the engine's reading of the source, at each location, it is not a
  flash anywhere,
  and FW passes it at both texel sizes. The old rule failed it with 8-pixel texels only (7 marks, read as 4 flashes)
  and passed it with 2-pixel ones: **a known difference from the coded rule**, not from the source. A viewer whose
  eyes follow the bar sees it blink 10 times a second; neither standard counts that. At full contrast (case (f3))
  the cell's mean catches it, at both sizes.
- *A flash that moves from place to place: the chase* (`rev-fxw/1`, finding 4). At 1280 × 720, four bars of
  320 × 720 (a quarter of the view each) lit in turn, each for 3 frames, ten lightings a second (one every 6
  frames): each location flashes 2.5 times a second (5 transitions), every cell lies in one bar and its mean makes the
  same 5, so every cell passes under FW (and under K4 and K5, which also count at each texel); a frame-level reading
  (IRIS's frame-average difference over the flashing area; BT.1702's "flashes together cover more than 25% of the
  screen") sees 10 changes a second over a quarter of the view. Chase lights, alarm panels with four or more
  positions, strikes "in the general direction" are of this kind. **Owed, as an open question:** whether the engine
  must count it, and how. A measurement is being taken beside this round (lane scratch `fxw/3`), and a question goes
  to the research side: what the IRIS accumulator does with a flash that moves.
- *What the old rule missed and FW catches:* a quarter of a cell's texels flashing out of step (case (g)): no frame
  has a quarter of the pixels turning at once, so the old rule made no marks; each texel flashes 5 times a second.

**The sparks under FW** (`fxw/2`, table 5: cap 3, instance seeds 0 to 7; verdict and worst area in %):

| entry | seed | old rule 8 px | old rule 2 px | K1 8 px | K1 2 px |
|---|---|---|---|---|---|
| explosion | 0, 2, 5 to 7 | pass 0.98 to 1.74 | pass 0.33 to 0.65 | pass 0.22 to 1.52 | pass 0.11 to 0.65 |
| explosion | 1, 3, 4 | **fail** 2.83 to 2.93 | pass 1.41 to 1.74 | pass 0.33 to 0.65 | pass 0.11 to 0.22 |
| sparks | 1, 2, 6, 7 | pass 2.07 to 2.50 | pass 0.33 to 0.54 | pass 2.50 to 2.61 | pass 0.54 to 0.65 |
| sparks | 0, 3, 4, 5 | pass 2.07 to 2.39 | pass 0.33 to 0.54 | **fail** 2.83 to 3.04 | pass 0.54 to 0.76 |
| bonfire | 0 to 7 | pass 0.76 to 2.28 | pass 0.11 to 0.54 | pass 0.11 to 0.54 | pass 0.00 to 0.33 |

The sparks fail K1 on the check's canvas (16 of 32 seeds at both caps over seeds 0 to 31, 2.83 to 3.04%) and pass
at 2 pixels (0.54 to 0.76%); under the old rule the explosion did the same (fails at 8 pixels, passes at 2). Every
run that differs fails at 8 pixels and passes at 2. But the check at 8 pixels also widens every particle to at least
12 pixels (1.5 texels; 3 pixels at 2-pixel texels), at full brightness, and samples each texel at its centre: **the
cause is not separated yet** (the texel's size against the widening: being measured, `fxw/3`). **Decided** (the lead,
2026-12-11): FW-a does not land until that measurement is read; no look of the sparks changes on this reading; if the
widening is the cause, the mend is in how the check weighs a widened particle, written as text first.

**Texel size: what is and is not guaranteed.** One implementation of the rule runs everywhere: the same texel values
give the same verdict in the window, a capture and the check. The texels are not the same: the window's are 2-pixel
means, a capture's are every second pixel, the check's are 8-pixel centre samples of a drawing whose thin particles
are widened. A texel's count is not monotone in its size, either way: averaging removes transitions (a 2-pixel
checkerboard inverting is flat in an 8-pixel mean: case (e)) and adds them (two pixels of one texel, one rising at a
frame and the other falling two frames later, give their mean a rise and then a fall: two transitions where each
pixel makes one). So **no ordering between the check's verdict and the window's is guaranteed**: they agree where the
drawing is constant over each 8-pixel texel, and otherwise only as measured. Under the old rule the check was
measured never looser than the watch's own 2-pixel resolution on 120 and then 400 random effects
(`pictura::tests::coarse_never_looser_many`); that is taken again under FW, and its result written here (owed with
the build). Under FW-a that test is **kept as a measured regression over its sets, not a guarantee**: a failure is a
set on which the check at 8 pixels read looser than the 2-pixel watch, reported with its figures, and not a broken
rule; the gated `the_coarse_grid_is_never_looser_than_the_watchs_own` (`pictura/tests.rs:155`) asserts the same order
over its own sets and is read the same way. On the hand-made cases below, **with texels as means**, FW gives the same
verdict at 2 and 8 pixels on every case but the 2-pixel checkerboard, where the 8-pixel mean texel is the looser;
under the old rule (b, 8 + 8) and (f2) differed as well, the 8-pixel texel the stricter. Those verdicts are for mean
texels only: the check's real 8-pixel texel is a centre sample, which on the 2-pixel checkerboard sees one pixel
invert and fails it, so for the check the 8-pixel texel is not the looser there. `vigil.rs` 3-5's "One implementation, so the check at writing time and the watch on the
final image judge alike" says more than holds; its correction is in "As built until FW".

**Hand-made cases** (`rev-fxt/2` cases (a) to (f3): one 32-pixel cell at 60 frames a second, texels the mean of
their pixels, run through the real `History` and `Watch`; (g) to (h) are worked by hand for this text and run by
nobody yet). Verdicts at 2-pixel and 8-pixel texels:

| case | old rule (2 / 8 px) | FW (2 / 8 px) | the source, as the engine reads it at each location |
|---|---|---|---|
| (a) a dark edge across once, in 1, 2, 4 or 8 frames | pass / pass | pass / pass | one transition, no flash |
| (b) across and back, 1+1 or 2+2 frames | pass / pass | pass / pass | one flash |
| (b) across and back, 4+4 frames | **fail / fail** (4 flashes) | pass / pass | one flash |
| (b) across and back, 8+8 frames | pass / **fail** | pass / pass | one flash |
| (c) lobes a third of a cell across, rising 9 px a frame | fail / fail | fail / fail (each texel 33 / 41 transitions) | flicker at every location: fail |
| (c′) lobes 100 px across, the same motion | pass / pass | pass / pass | one flash |
| (d) a bright streak 4 or 8 px thick across a lit cell in 4 frames; (d′) over a cell lit 0 to 0.5 to 0.2 | pass / pass | pass / pass | one flash |
| (e) a whole-cell strobe at 5 Hz | fail / fail | fail / fail | fail |
| (e) a checkerboard of 2-px squares inverting at 5 Hz | **fail** / pass | **fail** / pass | exempt (squares under 0.1°) |
| (e) a checkerboard of 8-px squares inverting at 5 Hz | fail / fail | fail / fail | fail |
| (f1) 8-px blocks strobing at 5 Hz in 8 staggered groups | fail / fail | fail / fail | fail |
| (f2) a 16-px bar blinking at 10 Hz, contrast 0.15, carried across at 2 px a frame | pass / **fail** | pass / pass | 2 flashes at each location: pass |
| (f3) the same bar from 0 to 1 | fail / fail (by the mean) | fail / fail (by the mean) | pass at each location; the cell's mean flashes 4 times |
| (g) 5 of a cell's 16 eight-pixel blocks blinking 0.2 / 0.5 at 5 Hz, 6 frames on and 6 off, started one frame apart; the rest at 0.2; every cell of the view alike | pass / pass (at most one block turns in a frame: a sixteenth; the mean ranges 0.2 to 0.294) | **fail / fail** (31% of the pixels at 10 transitions) | fail (31% of every 10° field flashes 5 times a second) |
| (g4) the same with 4 of 16 | pass / pass | fail / fail (a quarter, exactly) | passes (25%: "no more than") |
| (g′) the same with 3 of 16 | pass / pass | pass / pass | pass (19%); K4 fails it once the cells cover 14.8% of the view |
| (h) one 10° field (22 cells of a 640 × 320 view): 5 cells of an 8-px checkerboard inverting at 5 Hz, 17 cells as (g′) | pass / pass | pass / pass (5 cells, 2.5% of the view) | **fail** (37% of the field flashes): FW's known miss; K4 fails it (4.1%) |

**K1 stays the decision** (the lead, 2026-12-11, after `rev-fxw/1`). It removes the defect that was found (marks
counted per frame and paired without opposing) and changes nothing about the area, which stays the whole-view sum of
the lead's decision of 2026-11-28. Its only laxity against the source, case (h), needs failing cells already within a
cell or two of `AREA` in that field, and no library set is known to fall in that class. **What would overturn it:** a
library set that K5 fails and K1 passes, a realistic miss; K5 over the library is being measured (`fxw/3`).

**Considered and not taken** (`rev-fxt/2`, section 5):
- **K4**, texels without the cell: the texels flashing more than three times, with the cells failing by their mean,
  summed by area against 2.78% of the view. The investigation's reasons: it has FW's risks (the moving flicker (f2)
  passes; the fine pattern fails), and it also counts sparse flashing pixels that no cell holds, "closer to WCAG's
  'flashes ... together'", and it failed nothing it measured (the explosion 0.67%, `sparks` 2.74%). Not taken by
  the lead's decision; what weighs against it is above: with the whole-view sum it is up to nine times stricter
  than the source on twinkle spread wide. It is owed as a question, beside the viewing field.
- **K3**, marks that carry their direction (only alternating marks count): not defensible. It misses (f1), a
  staggered strobe in which every texel flashes 5 times a second (the marks alternate in no order), and it fails (d)
  with 8-pixel texels, one streak that is one flash at each texel.
- **K5**, the research note's sketch (and the source's area clause read literally): each texel's flashes as FW counts them, the area summed in every 10° window and
  failed past a quarter of it. Not FW's to choose: the whole-view sum is the lead's decision of 2026-11-28, kept
  until the governor's design says otherwise. It costs a sum over the cells' shares per window position (a
  summed-area table over 60 × 34 cells at 1920 × 1080), not more per texel.

**Tests, each with the fault that must fail it.** In `specula-scintilla` (`vigil`'s tests) unless named; values fed
through `History::update_texels` as texel values (the mean of their pixels, as `rev-fxt/2` took them), so the tests
hold the rule and not a sampling.
- `the_pattern_counts_each_texels_own_flashes`: every case of the table above at texels 2 and 8, asserting `over`
  and `pattern_flashes` as FW's column says ((g) to (h) as worked here: a case that reads otherwise when run is
  reported, not fitted). Seeds: **the quarter applied to marks again** (the ring of frames as built: (b) 4+4 fails at
  both sizes, (b) 8+8 and (f2) at 8, (g) passes); the share compared with `>` instead of `≥` ((g4) passes).
- `a_turn_in_many_frames_is_one_transition`: in every cell half the texels ramp from 0.1 to 0.7 in steps of 0.15 a
  frame (0.1, 0.25, 0.4, 0.55, 0.7: every step well over the step of 0.1 in f32, so no count rests on a rounding)
  while the other half ramp down, then back (the cell's mean stays 0.4): two transitions a texel, passes. Seed:
  **the count taken without the direction** (`step` counting a further move of 0.1 in the texel's own direction from
  the last value it counted at: eight, and the cell fails). It passes under the old rule as well, so it also asserts
  what separates FW from it: the same ramps with the texels' starts staggered so that a quarter of each cell turns
  in each of four frames, each way, still pass (the old rule makes 8 marks of them, 4 flashes, and fails).
- `six_transitions_of_a_texel_pass_and_seven_fail`: an 8-pixel checkerboard of 0.2 and 0.5 (mean flat) inverting 6
  and 7 times, 0.1 s apart, at both texel sizes: 6 passes, 7 fails. Seed: **the limit of three flashes read as three
  transitions** (`n ≥ 4`; 6 fails). It passes under the old rule as well, so it also asserts what separates FW from
  it: 7 inversions made by a quarter of the cell's texels started one frame apart, so that no frame has a quarter
  turning (case (g4)'s stagger), fail (the old rule makes no marks and passes).
- `a_texels_second_is_one_second`: the same checkerboard turning every 10 frames (a 3 Hz strobe, BT.1702's flashes
  334 ms apart) **passes at every frame** for 3 s; turning every 8 frames it fails. Run twice: in frames, as the
  check counts them (`round(rate)` = 60), and fed times `a + i / 60` as `pictura` feeds them (`pictura.rs` 1343)
  with rule 4's half-frame tolerance. Seeds: **the window of one second cut short** (0.8 s, 48 frames, or six numbers
  kept: every 8 passes); the second compared without the tolerance, as built (61 frames at some frames: every 10
  fails, at the frames where frame `i − 60` is a turn); `frames_in` one more (every 10 fails).
- `skipping_is_exact`, extended to the four sums and the verdicts, with boxes that move away from texels that were
  flashing. Seed: the `History` stepping the frame's region alone, not the hull (the sums differ in a frame after a
  box leaves).
- `a_texels_count_holds_across_the_sequence_wrap`: a texel turns seven times in its first second, then stands still
  to frame 66,000: never over after the window; and a strobe across frame 65,536 fails as one started at frame 0.
  Seed: numbers left in place when they leave the window (an old number read as new after the wrap).
- `pattern_flashes_are_the_cells_upper_quartile`: a quarter of a cell's pixels at 5 transitions and the rest at 1
  reads 3; a quarter at 7 reads 4; one texel at 9 and the rest at 1 reads 1. Seed: the cell's most flashing texel
  taken (the third reads 4).
- `a_repeated_capture_time_advances_nothing`: a strobe fed with every frame's time given twice reads as the same
  strobe fed once (the same counts, the same `over` at every frame). Seed: the `History`'s frame counter advanced on
  a time the `Watch` refused (the window holds fewer real frames, and a strobe turning every 8 frames passes).
- `a_watch_reset_resets_the_history`: seven turns, then time going back (and, a second case, a new grid): the next
  frame reads no texel over, and the hull is the new frame's region alone. Seed: the `History`'s numbers and hull
  kept across the reset (the old turns read as recent).
- `general_and_red_patterns_are_weighed_together`: in one cell, 20% of the pixels' texels turning seven times general
  and another 20% seven times red fails; 12% and 12% passes. Seed: the quarter taken per kind (20% and 20% passes).
- `a_red_pattern_fails_as_a_general_one`: case (g) in saturated red, its red value changing by more than 20/320 and
  its luminance by under 0.1, fails by red. Seed: red's transitions counted through the general history (it passes).
- `odd_edge_texels_weigh_their_pixels`: at a view of odd size (1283 × 721), an edge cell whose part texels stand for
  fewer pixels fails at a quarter of its own pixels and not before, in the new sums. Seed: an edge texel weighed as a
  whole texel (the cell fails early).
- `pictura`'s tests: `first_seed_measures_that_instance_seed`: `Options::first_seed` is the instance seed itself (the
  `s` of `eval::seed_of(1, 0.0, s)`, the "instance seed" every table here names), and the estimate's instance
  (`pictura.rs` 925, drawn today at seed index 0) follows it. The test compares drawn results, not a label: an
  effect measured with `first_seed` 3 gives the work and the worst area of a run drawn at instance seed 3, and differs
  from the run at `first_seed` 0. Seed: the option reported in `Measured::seed` but not drawn (the figures are seed
  0's). `the_estimate_follows_first_seed`: the estimate at `first_seed` 3 is the estimate of an instance drawn at seed
  3 (until F2's seed-free estimate, which is the same at every seed, replaces it). Seed: the estimate's instance left
  at seed 0. And `coarse_never_looser_many`, run and its figures written above (a measured regression, not a
  guarantee).
- `specula-effectus`: `the_default_explosion_passes_at_the_seeds_it_failed`: the default explosion at instance seeds
  1, 3, 4, 10 and 18 at cap 3 and 1, 4, 10, 14 and 18 at cap 1.5 (the old rule's failing seeds, `fxw/2` table 2)
  passes the measured check. Seed: the quarter applied to marks again (it fails at all of them). Its expectation is
  measured: K1 fails the unmended explosion at none of 32 seeds at either cap, red included (worst 1.52%), on an
  analyser that matched the watch's own verdicts and areas bit for bit under the old rule.
- `specula` (`flashwatch`'s tests, FW-a's captures' path): `checkerboards_stripes_and_dots_that_invert_fail` asserts
  `pattern_flashes == 4` for the captures (at most 4 now; it was `>= 6`), and adds case (g) at the captures' texels;
  the window's path keeps the old reading until FW-b, and the test says which path each assertion holds.
- FW-b's, written in its own round: `specula-gpu` (skips cleanly without Vulkan): the window's passes over (g) and
  the checkerboard of the limit test give, block by block and frame by frame, the counts the CPU `History` gives on
  the same frames' 2-pixel means. Seeds: the shader's window one frame short; the history or count image left
  uncleared after a resize (garbage read as turns). `flashwatch`: `feed_window` fed at the read-back's time instead of
  the frame's render time. After it, the window's live checks (`window_check` and `vfx_check`'s part 3c) are run.

**What moves.** Every verdict of the measured check, the captures and the window may move, in both directions:
FW passes what the old rule failed for marks no location makes, and fails what it missed (a quarter flashing out of
step). **The measurer's table** (lane scratch `fxw/2`, tables 2 to 5: the check's own runs, at its 8-pixel texels,
instance seeds 0 to 31, fed to the real `History` and `Watch` and to an analyser of K1 that agreed with the watch's
verdict and area bit for bit on 2,648 runs under the old rule, red included). In short, "fails (seeds)" and the
worst area in %, cap 3 then cap 1.5 where they differ:

| set | old rule | K1 (FW) |
|---|---|---|
| `explosion`, `blast`, `boom` (each), defaults | 5 [1, 3, 4, 10, 18], 2.93; 5 [1, 4, 10, 14, 18], 3.04 | 0, 1.52 |
| `explosion` with F3-0's three-number mend | 0, 2.39 | 0, 1.09 |
| `sparks`, defaults | 0, 2.72 | **16** [0, 3, 4, 5, 8, 13, 15, 16, 17, 18, 19, 22, 23, 26, 27, 31], 3.04 (both caps) |
| `steam`, defaults | 0, 2.72 | 0, 2.39 |
| `campfire`, defaults | 0, 2.61 | 0, 2.72 |
| `bonfire`, defaults (radius 1.6) | 0, 2.28; 0, 1.63 | 0, 0.54 |
| `bonfire` radius 1.2 | 6 [2, 7, 8, 17, 21, 31], 3.37; 1 [31], 3.15 | 0, 1.85; 0, 0.87 |
| `bonfire` radius 0.9 | 22, 4.78 | 0, 2.72 |
| `grenade`, defaults (with or without the mend) | 0, 0.76 | 0, 0.43 (0.54 with) |
| every other word, defaults | 0, at most 0.87 | 0, at most 0.98 |
| `fire` unlit, F1's set (radius 0.03, height 1.5, intensity 0.85, flicker 0.5, embers 1, smoke 0), size 6 | 32 (all), 15.00 | 32 (all), 11.85 |
| `fire` unlit, radius 0.03, other defaults, size 6; size 8 | 25, 3.48; 32, 6.63 | 10 [0, 1, 12, 17, 19, 22, 24, 29, 30, 31], 3.26; 32, 5.22 |
| an entry given `#ff0000` (the explosion, sparks, campfire) | every seed | every seed |
| every eleventh corner (176), seed 0, cap 3 | 14 fail; 11 unverified | 13 fail, all of them among the old rule's 14 (`blood_hit` #22 fails the old rule alone, 3.59% against 0.00%) |
| table 5 (8 against 2 pixels, seeds 0 to 7, cap 3) | the explosion fails at 8 px only (seeds 1, 3, 4) | the sparks fail at 8 px only (seeds 0, 3, 4, 5); "The sparks under FW" |

At the defaults red decides no K1 verdict; for the unlit fire at size 6 it decides 6 of the 10.

**The claims that waited for it:**
- the default explosion passes under FW at the seeds it fails today, red included: **true** (0 of 32 at both caps);
- `sparks` fail under FW: **true**, at 16 of 32 seeds (worse than `rev-fxt/2`'s 4 of 8), at the check's 8 pixels;
  passing at 2 pixels, with the cause not separated (`fxw/3`). FW-a does not land until that is read;
- the bonfire at radius 0.9 passes under FW: **true as a pass** (0 of 32), but at 2.72%, over the defaults test's
  margin of 0.9 of the limit (2.50%): radius 0.9 is no mend (F3-0, below);
- the defaults nearest the limit under FW: **measured**: `campfire` 2.72% (25 cells of 920; one more cell fails it),
  `steam` 2.39%; `sparks` fail;
- the corners: **measured at seed 0, cap 3, one corner in eleven**: K1 fails a subset of what the old rule fails;
- T1's figures of the 1,900 sets (146 refused as flashing, 30 caught at seeds 1 to 7, the welding case held out) and
  its test's impact at radius 3, size 10, intensity 4 (failing at seeds 5 and 6): **still unmeasured** under FW;
- "coarse never looser": **partly**: consistent on the 24 runs of table 5 (every verdict that differs fails at 8
  pixels and passes at 2), and not separated from the widening;
- the beams' analytic rule ("count every new shape", above), fitted against the old cells' pattern marks: kept, as
  stricter, **unmeasured** under FW.

**FW does not mend the unlit fire:** at radius 0.03 and size 6 it fails the measured check under both rules (F1's
set at every seed, the plain unlit fire at 10 of 32 under K1). And **any entry given pure red** (`#ff0000`, measured
on the explosion, sparks and campfire) fails both rules at every seed. The per-frame cut's figures (T2, and T1's cut
clause) are of fill, not flash, and do not move.

**Golden hashes that hold flash verdicts, to re-take when coded:** `the_check_at_a_cap_of_four_draws_what_it_drew_before`
(`specula-effectus/src/tests.rs:885`, `18310db19adc964c`: each default's `over`, flashes, red flashes, area, work
and frames at eight seeds). The table's composition (`GOLDEN`, `tests.rs:462`) holds compositions and their notes,
whose repairs come from the analytic rule (`flash`), not `vigil`: it does not move with FW. No other pinned digest
reads `vigil` (`grep` over `specula-scintilla`, `specula-effectus` and the engine's `flashwatch`, `vfx` and
`effectus_compose` at `a80285da`).

**As built until FW** (what the coder changes, with the words that become untrue; FW-a's first, then FW-b's):
- FW-a: `crates/specula-scintilla/src/vigil.rs`: lines 3-5, "One implementation, so the check at writing time and the
  watch on the final image judge alike", become "One implementation of the rule: the same texel values give the same
  verdict; the check's texels, the window's and a capture's differ (VFX.md, 'Texel size'), and so can their
  verdicts"; 15-19 (the pattern), `KEEP`'s comment (30: now the mean track's only), `PATTERN_SHARE` (36-37: "texels
  standing for at least this share of its pixels each made more than three flashes"), `Cells` (49-60: per kind the
  four sums for `lum_events` and `red_events`), `Texel` (148-159: the seven numbers and the count per kind),
  `update_texels_with` (241-303: `frames_in`, the hull; its `weight` and `outer` vectors, allocated at every call
  today, kept in the `History`), `CellWatch` (394-401: the pattern rings go from the captures' and the check's
  paths; the window's path keeps them until FW-b, named "window: frame-mark pattern until FW-b"),
  `Report::pattern_flashes` (413-414: the cells' upper quartile, at most 4), `Watch::feed` (345, 501-530: the second
  by rule 4, the `History` told of every frame it accepts and of a reset), `Watch::frames_in`, new.
- FW-a: `crates/specula-scintilla/src/pictura.rs`: `Options::first_seed` (default 0; the instance seed itself, the
  run draws from it and so does the estimate's instance; F3's one-seed run is built on it), the estimate's texels
  watched (the hull), and the frames counted by the rate (rule 4).
- FW-a: `crates/specula/src/flashwatch.rs`: the captures' path (their `History` and `Watch` under FW, the test at 394
  for the captures).
- FW-a: this text's paragraph "How coarse it may be, measured" (in "Photosensitivity": never looser, 19 stricter;
  about twice the area on beams) is a measurement **under the old rule**, and says so when FW-a lands;
  `pictura::tests::coarse_never_looser_many` and the gated `the_coarse_grid_is_never_looser_than_the_watchs_own`
  (`pictura/tests.rs:155`) assert an order this text does not guarantee ("Texel size"): under FW-a both are kept as
  measured regressions over their sets, not guarantees, and their comments say so.
- FW-b: `crates/specula-gpu/shaders/flash.glsl` (the state's layout in its header), `flash_state.frag`,
  `flash_cells.frag` and their `.spv` (compiled by hand, `glslc --target-env=vulkan1.3`); `src/render.rs` (the history
  and counts images, alternating and cleared, the state pass's several attachments, the blocks' layout;
  `FLASH_STATE_FORMAT`'s neighbours) and `src/stats.rs` (`FlashGrid`, 309-323: "the share of its pixels that made a
  flash transition this frame" becomes the counts).
- FW-b: `crates/specula/src/flashwatch.rs`: `from_blocks`'s new layout (through `vigil`), `feed_window` at the
  frame's render time, the window's part of the test at 394; the frame-mark ring for the window removed from `vigil`.
- `docs/design/VFX.md`: this text's own lines (the pattern above, the table's rows "A flash", "The count" and "The
  pattern of a cell", "Sparse flashing pixels", the first of "The watch's limits") say "as built until FW" and are
  made plain when each item lands (the window's words with FW-b); "Measured (2026-10-22)" gains the passes' times
  measured after FW-b.

**FW is two build items** (the lead's decision on `rev-fxw/1`, finding 6 and its smallest first slice).
- **Build item FW-a (the CPU).** `vigil` (the per-texel numbers, the second by rule 4, the hull, the sums, the
  `Watch`, the old frame-mark ring kept for the window's path alone), `pictura` (`first_seed`, the hull in the
  estimate, the frames counted by the rate), the captures' path in `flashwatch`; the tests above that are not FW-b's.
  The text is reviewed (`rev-fxw/1`), and this round's changes are not re-reviewed. **Waits for `fxw/3`** (the sparks'
  texel against the widening; K5 over the library; the chase): it does not land until that measurement is read, and
  not while the defaults test fails. **Built before F3-0** (F3-0's flash mends were fitted to the old count) and so
  before F3; it touches `pictura.rs` (`Options`, the estimate) where F3 and F4 do, and nothing of
  `effectus_compose.rs`.
- **Build item FW-b (the window's GPU form): owed as text.** The shaders, `render.rs`, `stats.rs`, `from_blocks`,
  `feed_window`, the GPU test and the window check. What is decided and what its round must state are in "The
  window: FW-b, owed as text"; that round is written and reviewed before it is coded. Until it lands the window
  judges by the old pattern rule, a known difference from the check (said there).

### Three rules the measured check owes

*Status of this opening (but for its P3) and of T1: second round on the lead's decisions of 2026-12-11 after review
`rev-fxt/1`; not re-reviewed. Nothing built.*

The effects' triage (`rev-fx/triage-1`, on `a42ff61b`) left three questions of the measured check that the code
leaves open (its T1 to T3, items F3 to F5). Each rule below serves one demand of the
owner's: an agent gets **the same answer to the same call** (AGENTS.md, "The gate": no result may depend on when a
worker ran; rule 10), and an effect is a named thing an agent generates by its numbers, so what the check says of
those numbers must hold for the effect, not for one draw of it. Code places are at `a42ff61b` (`m6-effectus-look`)
in T2 and T3, and at `d5b6df90` in T1 (the same branch with F2's first commits: the check's fill cap an option,
`pictura::Options::fill_cap`, by default `pictura::MAX_FILL`, 3 screens).

**What was measured for this text** (probes outside the repository: scratch tests in `specula-effectus`, release,
never committed; their sources and figures are in the lane's scratch folders `fxt/1`, `fxt/2` and `fxt/4`). The first round
(`fxt/1`: its P1, P1b and P2, now withdrawn) made "seed `s`" by suffixing every emitter's name with `~s`, as the long
corner test does (`tests.rs:903`, `at_seed`). That keys each particle stream anew and nothing else: the curl-noise
field (`eval.rs:853`, `:857`) and the beam paths (`:696`, `:744`) are keyed by the instance's own seed, which stayed
`seed_of(1, 0, 0)`, so those "seeds" were not draws of what an instance plays (review `rev-fxt/1`, finding 1). The
second round (`fxt/2`) measures **instance seeds**, `Instance::seed = eval::seed_of(1, 0.0, s)`, through the check's
own run (`pictura::run`, one seed a run), with F2's seed-free estimate (the mean closed form of
`fxf2/1/closed_form_estimate_and_cap.patch`, applied in the probe only) held against `MAX_WORK` before each run.
Over the 1,888 corners of every entry's numeric arguments (`corners`, `tests.rs:41`) and the 12 entries' defaults:

- **Q1:** every entry and alias (23 words) at its defaults, at instance seeds 0 to 31, at caps 3 and 1.5: the
  verdict, the area, the run's work, and two peaks: the most expected fill at any moment the planned thinning read,
  and the most pixels any frame evaluated (what `fill_cut` compares with the cap).
- **Q2:** all 1,900 sets: the analytic rule, then instance seeds 0 to 15 at cap 3, then at cap 1.5 each of seeds 0
  to 7 that passed at 3 and whose peaks passed the bounds of "The cap" below; F2's estimate and today's sampled one.
- **Q3:** the defaults that fail Q1 (the explosion and its aliases; for the per-frame cut, also the bonfire and
  smoke): each emitter alone and removed, and candidate changes of one number each, at instance seeds 0 to 63 at
  both caps (0 to 31 to choose by, 32 to 63 held out); and the scintilla built-ins at their defaults, as Q1.
- **Q4** (`fxt/4`): the default explosion's failing runs traced frame by frame (each cell's mean, its transitions and
  its pattern transitions, in each of the four layers; each particle's place, size, colour and alpha), every failing
  (seed, cap) at 0 to 63 with each emitter removed and alone; F3-0's candidates, each at instance seeds 0 to 63 at
  both caps, through the check's own run (the flash) and through two replays of the per-frame cut (the check's own
  windows, and T2's: the first 2.5 s from the start with one fresh thinning state); and the check's times, each
  procedure alone on one core.
- **P3** (taken again in the second round, `fxt/3`, on `m6-fx-t23` with F2's cap option merged): the engine's frame
  thinning replayed (the steps of `pictura::plans` written out with the sight and the cap as parameters,
  `eval::evaluate`, `rarus::quad_px`, `rarus::fill_cut`; source `fxt/3/probe_module.rs`) at caps of **3.0 and 1.5** screens, one instance at each of the **eight instance seeds**
  `seed_of(1, 0, s)`, s in 0 to 7, the first 2.5 s at 60 frames a second, from three eyes on the emitter's axis: 3 m
  (the reference), the framing distance (the bounds' half diagonal at 1 s over tan 30°, clamped to 0.3 to 200 m) and
  0.5 m (inside most effects); a cut particle's **return** counted as T2 defines it. Over every entry and alias at its
  defaults, the 64 corners of the explosion at radius 30 and size 0.1 (48 of them cut at cap 3, as in the first round),
  and the other 1,824 corners; with the remedy T2 weighs ("a cut particle stays cut") run beside it wherever the cut acted.

#### T1. Which seeds the caller's check measures

*Second round on the lead's decisions of 2026-12-11 after review `rev-fxt/1`; not re-reviewed. One choice is left to
the lead: the bonfire, which no number of its own mends (F3-0, below).*

**The rule.** A spawn's, a set's and a check's measured verdict is the **worst over a fixed, stated set of eight
instance seeds**, `eval::seed_of(1, 0.0, s)` for `s` in 0 to 7, the same set for every effect and every call. The
caller's thread measures them **in order, one after the other, and stops at the lowest seed that fails** (or cannot be
measured), which the refusal names. Each seed is measured by one or two *runs* (one instance, one seed, one fill cap):
at **3 screens** (`pictura::MAX_FILL`), then at **1.5 screens** (`pictura::LOW_FILL`, new) unless the run at 3 shows
that the cap cannot change what is drawn ("The cap", below). So the verdict is a pure function of the effect, its
params and the runs of seeds 0 to `k`, `k` the lowest that failed (or 7): nothing in it depends on when a thread ran,
and **no machine's cap enters it**. The seed an instance will play is not measured for a spawn or a set and is not
part of the verdict's key, which stays the effect's content, its params (seed left out), the exposure and its asset
files (so a thousand torches with a thousand seeds are still one check). The answer says what it measured: "measured
at instance seeds 0 to 7 of one instance, still, scale 1, 3 m away (60 degrees, 1280x720), at fill caps 3 and 1.5
(or: at a fill cap of 3; 1.5 draws the same frames), exposure E: 8 of 8 seeds pass: a sample; no instance is
promised", and on a refusal "seed 3 of 0 to 7, at a fill cap of 1.5: 5 flashes a second over 4.1% of the view". It
never says "passes" alone.

**What eight seeds give: a sample, never a bound** (the review's finding 2). Let `p` be the share of an effect's
instances (its seeds, as the hash `seed_of(id, start, seed)` deals them) that fail at the reference view. If the
eight fixed seeds fall like independent draws of that hash, the effect passes all eight with chance `(1 − p)^8`, and
8 passes of 8 bound `p` from above only as a one-sided confidence bound: **`p` is under 25.0% at 90% confidence and
under 31.2% at 95%** (`1 − 0.10^(1/8)` and `1 − 0.05^(1/8)`); 32 of 32 would give 6.9% and 8.9%. Less than that is not
known. Even this holds **only for an effect not tuned against the eight**: an agent that changes numbers after each
refusal until the eight pass, as the library's own entries were mended against their seeds, has chosen the effect on
those draws, and nothing of other seeds follows. So an agent with a thousand instances of an accepted effect is told
"8 of 8 seeds: a sample; no instance is promised": by the bound, as many as a quarter of them could flash at the
reference view and the answer would read the same. **The guarantee is the governor's** (stage 1c, not built: it
watches what is drawn, at every view, scale and count); the check is an author's tool, which says that the effect was
not seen to flash at eight stated draws.

**What was read** (at `d5b6df90`). An instance plays `eval::seed_of(e.id, start, seed)` (`vfx.rs:2351`), with `seed`
the params' seed XOR the `seed` argument or the composition's (`effectus.rs:443`, `vfx.rs:805`): a 32-bit hash of the
entity's id and its start time. The caller's check forces params seed 0 (`effectus_compose.rs:225`) and `pictura`
draws `seed_of(1, 0.0, s)` for one `s` (`pictura.rs:1333`), or two for an effect with beams (`seeds`, `:1268`; `SEEDS`
2). The analytic rule reads no seed (`flash.rs` has no reference to one): it is already a statement over all seeds, of
a model. Each emitter's particle stream is `hash3(inst.seed, emitter_key(..))` (`eval.rs:656`), the noise field
`curl(.., inst.seed)` (`:853`, `:857`) and a beam's path `inst.seed ^ PATH_RATE` or `PATH_BURST` (`:696`, `:744`): an
instance seed varies all three.

**The cap: 3, and 1.5 only where it can matter** (finding 4). The engine draws with its adapter's cap
(`Budget::defaults`, `vfx.rs:108-119`: 3 screens on a discrete adapter, **1.5 on every other, the Intel reference
included**; `perf.toml`'s `[vfx] fill_cap` sets 0 to 100, `vfx.rs:131`). A check that read this machine's cap would
give the integrated laptop and the discrete desktop different verdicts on one call, so the check reads no machine:
each seed is run at 3 and again at 1.5 unless the frames drawn at 1.5 are those drawn at 3, which the run at 3 tells.
**The condition**, from the code:

- *the planned thinning idles at 1.5*: at every moment `allocate_steady` reads for every frame of the run (moments
  `STEP_S` apart within `HOLD_S + 1/RATE + STEP_S` = 1.15 s of the frame, `budget.rs:204-206`), the expected fill
  `Σ_k values_k` is at most `1.5 × screen / (1 + FADE)` = 1.2 screens (1,105,920 pixels); and
- *the per-frame cut idles at 1.5*: in every frame drawn, the evaluated pixels `Σ quad_px` are at most 1.5 screens
  (1,382,400 pixels).

*Proof.* `fill_cap_px` enters `allocate_steady` only as `cap = fill_cap_px / (1 + FADE)` in `fill_level` at each
moment (`budget.rs:203`, `:219`). `fill_level` returns infinity when the moment's total is at most `cap` (`:120`), so
`over` stays false and every share is the one distance LOD and the particle and work budgets gave, which read no cap
(`:158-195`). A total of at most 1.2 screens is at most `cap` at 1.5 and so at 3: the plans at both caps are equal.
The evaluator reads the plans and not the cap (`eval::evaluate` in `frame_particles`, `pictura.rs:1577-1583`), so the
particles are equal. `fill_cut` returns infinity when their pixels total at most its cap (`rarus.rs:162-165`), which
holds at 1.5 and so at 3: no particle is cut at either, and the canvas, the watch, the work and every field of
`Measured` are equal. `Thin`'s other fields (`ppm`, `long`) read no cap, and the estimate reads the cap only through
the same plans. The plans read no seed (`eval::bounds`, `eval::expected`, `budget::px_per_particle`, `beam_ends`: no
`inst.seed`), so the first clause is the same at every seed; the second is the seed's own. ∎ So a run at 3 that passes
with both peaks within their bounds has the verdict, the figures and the work of the run at 1.5, which is then not
made. Where either peak passes its bound the seed is run at 1.5 as well, and the worse of the two is the seed's
verdict, naming its cap. A run at 3 that fails ends the check (a refusal); one that cannot be measured ends it as
`flash_unverified`. The run records both peaks (`Measured::peak_planned`, `peak_drawn`, in screens; the first from
`BudgetStats`, which `allocate_steady` fills with the most any moment read, the second summed in `draw_frame` before
`fill_cut`), and a test holds the condition against the run at 1.5 it stands for. **A machine whose cap is neither**
(a `perf.toml` value) gets one line in the answer, outside the verdict and its key: "this machine's fill cap is X:
not measured at it".

**What was measured** (Q1, Q2, release, at `d5b6df90` with F2's estimate applied in the probe; every flash verdict
here is the old pattern count's, and is taken again under FW: "What moves", in "The pattern rule, corrected to its
source").

*The library's defaults* (Q1, 23 words, instance seeds 0 to 31, both caps: 1,472 runs). Twenty pass at every seed at
both caps. **`explosion`, `blast` and `boom` fail** (one effect: the aliases set nothing): at cap 3 at seeds 1, 3, 4,
10 and 18 (2.83 to 2.94% of the view against 2.78%, over white at 0.75 to 1.97 s); at cap 1.5 at seeds 1, 4, 10, 14
and 18 (2.83 to 3.04%). Their peaks (1.39 screens planned, 1.74 drawn) put them among the five defaults that need the
second cap; the others are `smoke` (1.39, 1.76) and the `bonfire` (3.62, 3.12); every other default stays under 0.5
and 0.63. Passing, but nearest the limit over the 32 seeds: `sparks` and `steam` 2.72%, `campfire` 2.61%, the
`bonfire` 2.28%. **The per-frame cut** acts on four defaults (the lead's second clause for F3-0, below): the explosion
and its aliases at 1.5 at seeds 3, 13, 14, 16, 18, 24, 25 and 29 (at most 1.57 screens drawn against 1.5); the
bonfire at 1.5 at seeds 13, 17, 24, 25 and 31 (1.86) and at 3 at seeds 16 and 30 (3.11); `smoke` at 1.5 at seeds 5
and 6 (1.70). (The other writer's replay, T2's, read the bonfire cut at seeds 0 and 3: it draws the first 2.5 s from
the start, the check its own windows from every onset, end and steady state, so the two see other frames.)

*Every set* (Q2, 1,900: 1,888 corners and the 12 entries' defaults). The analytic rule refuses none. F2's estimate
refuses **352 as unverifiable** (today's sampled estimate, at cap 3: 114; the 238 more are fire 90, smoke 72,
explosion 32, steam 16, embers 16, sparks, motes and trail 4 each: an owed figure, below). Of the 1,548 measured, **146
are refused as flashing**, first at seed 0 for 116, then at seed 1 for 15, 2 for 8, 3 for 1, 4 for 2 and 5 for 4,
none first at cap 1.5; **1,402 are accepted**. The rule as it is today (seed 0, cap 3, today's estimate) accepts
1,670, of which **30 flash at instance seeds 1 to 7**: the eight refuse them. **Held out, seeds 8 to 15 at cap 3**:
4 of the 1,402 accepted fail, all one case, welding at rate 200, speed 8, size 10, intensity 4, lasting 0.1 s
(brightness 0.2 or 2, laid flat or not), at seeds 8 and 12 (2.94 to 3.37%). Nothing else of the 1,402 fails at 8 to
15. **The second cap**: 164 of the 1,548 measured sets need it at some seed in 0 to 7; 147 of the accepted pay all 16
runs. Where both caps were run, 28 (set, seed) pairs read differently, all passing at both: lower at 1.5 in 27 (the
impact at radius 3, size 10, intensity 4: 2.61% at 3, 1.74% at 1.5), higher in one (the default explosion at seed 0:
1.09% at 3, 1.74% at 1.5); the default explosion fails at 1.5 alone at seed 14.

**The library's defaults are held on a wider set, at both caps** (finding 0, the blocker). An entry or alias asked
for at its defaults is exempt from the caller's check (`effectus_compose.rs:471`, `:478`, `at_library_defaults`), and
that exemption is sound only while the defaults test holds at the draws a spawn plays. So the test
(`every_entry_passes_the_measured_check_at_its_defaults`) measures **every entry and alias at instance seeds 0 to 31,
at caps 3 and 1.5, every run in full** (no seed's run is skipped by the cap's condition), and asserts for each word:
**0 of 32 seeds fail at either cap; the worst area at most 0.9 of the limit (2.50%); and the per-frame cut never acts
at the reference view alone (`cut_frames` = 0 at every seed and both caps)** (the lead's decision of 2026-12-11: the
cut stays per frame, a frame a function of the world and the time; an entry at its defaults is never cut, so what it
looks like at its defaults does not change from frame to frame by the cut). **The cut clause is held by two replays,
and fails if either finds a cut frame:** the check's own windows (`pictura::windows`, the frames the verdict is drawn
from, with the run's one thinning state carried across them), and T2's replay (the first 2.5 s from the start, or to
the effect's end if sooner, at 60 frames a second, one fresh thinning state). They see other frames: the bonfire is
cut at seeds 0 and 3 at cap 1.5 in the replay (27 and 16 frames, as T2 reports) and in none of the windows' frames,
and at seeds 16 and 30 at cap 3 in the windows (19 and 14 frames) and in none of the replay's. Every figure of the
cut below gives both, and F3-0's mends are measured against both. The exemption rests on that test and the
text says so with its bound: 0 of 32 seeds, so at 90% confidence fewer than 6.9% of a default's instances flash at
the reference view, for an entry not tuned against those 32 (F3-0's mends are chosen on them: the held-out seeds 32
to 63 below are their check). The three words that fail today, and the two the cut acts on, are mended first (F3-0).

**What the default explosion's flash is** (Q4: its failing runs traced frame by frame; **read under the old pattern
count**, which the investigation `rev-fxt/2` found counts frames, not flashes at a location: under FW none of these
runs fails by its reading, and their texels turn 2 to 6 times, not once, so "a change that crosses a cell ... counted
in each of those frames" is the mechanism and the one-way sweep is not what these cells hold; "The pattern rule,
corrected to its source"). It is not one event, and not the smoke's colour. At every failing seed the failing cells fail by their **pattern** count (a frame in which at least
a quarter of a cell's texels turn, `vigil::PATTERN_SHARE`), never by their mean: a change that crosses a cell over
three or four frames is counted in each of those frames, so one darkening and one lightening of a cell can count as
three flashes. And the default sits at the threshold: its failures are 26 to 28 failing cells of the view's 920
against 25.5 (2.83 to 3.04% against 2.78%), so any one near event tips it. Two kinds, by what removing each emitter
does at each of the 16 failing (seed, cap) runs in 0 to 63:
- *Smoke rising past the eye* (seeds 1 and 53 at both caps, at 1.95 to 1.98 s, over white; the smoke alone fails,
  and the rest without it passes). A puff born on the near side of the smoke's 1 m sphere stands 1.6 m from the eye
  (1.4 m in front of the centre), 1.56 m across: 600 pixels on the screen. It rises at 1.4 m/s (its buoyancy,
  1.1 m/s², against its drag of 0.9), 9 pixels a frame, and its billow texture's lobes and gaps slide up across the
  top of the view. A cell there (seed 1, cell (24, 0)) goes dark as the puff's edge comes in (from 1.00 s, its mean
  luminance over white 1.00 to 0.46), lightens by a quarter as a gap passes (1.20 to 1.27 s, to 0.71) and darkens
  again (to 0.27 by 1.40 s); its pattern count holds eight transitions in the second to 1.30 s. Nothing in the
  puff's own curves moves fast: over that window its colour is soot turning slowly toward the cloud (relative
  luminance 0.042 to 0.054 in 0.17 s), its alpha 0.64 to 0.60, its size 1.55 to 1.63 m. *What a person would see:*
  a large dark puff close in front of them rising past, its lobes and holes sweeping up across the view.
- *A spark at the eye, over the fireball's cells* (seeds 3, 4, 10, 14 and 18, held out 37, 38 and 42; 0.50 to
  0.97 s; over black or white; 10 and 38 also pass without the smoke). No emitter alone fails; removing the sparks, the fireball or the debris passes most
  of them. At seed 4 one spark thrown toward the eye passes 14 to 8 cm from it (0.68 to 0.75 s): a streak of
  relative luminance 1.3 sweeping down the whole view in four frames, over cells the fireball lit and left in the
  same second (its rise and flicker there, 0.15 to 0.35 s, are four pattern transitions). The sparks reach
  0.3 + 12/3.5 = 3.7 m from the centre; the entry's own "held back within about one and a half radii" is 3 m at the
  default radius, where the check's eye stands. *What a person would see:* a spark flying straight past their face
  just as the fireball dies.
- **The last writer's hypothesis is refuted** (the smoke's ramp darkening and then lightening over white,
  `explosion.rs:156-173`): with every colour key after the shell's last held at soot, a ramp that only darkens, the
  explosion fails at cap 3 at seeds 1, 3, 4, 10, 14 and 18 (2.83 to 2.93%) and at cap 1.5 at 1, 4, 10, 14 and 18:
  the same seeds as before and one more.

**What a single number does** (each at 0 to 63, both caps; "fails" lists the seeds 0 to 31, then held out):
| change | flash, cap 3 | flash, cap 1.5 | cut at 1.5 (frames, both replays) |
|---|---|---|---|
| none | 1, 3, 4, 10, 18; 38, 53 | 1, 4, 10, 14, 18; 37, 38, 42, 53 | 43 and 24 |
| sparks' drag 3.5 to 6 | 1, 10; 53 | 1, 10; 38, 53 | 43 and 24 |
| sparks' drag 3.5 to 5 | 1, 10; 37, 53 | 1, 10, 13; 37, 53, 57 | 43 and 24 |
| sparks' speed × 0.7 | 1, 10; 53 | 1, 10; 53 | 43 and 24 |
| smoke's buoyancy 1.1 to 0.6 m/s² | 4, 18; none | 4, 18; 37, 38, 42 | 43 and 24 |
| smoke's speed × 0.5 | 4, 14; 37 | 4, 14, 18; 37, 42 | 43 and 24 |
| smoke's sphere 1 to 0.6 m | 4 (3.59%); 37 | 4, 18; 37, 42 | 43 and 24 |
| smoke's size × 0.75 | 1, 3, 4 (3.70%), 10, 18; 37, 38, 50 | the same | 0 |
| debris' speed × 0.8 | 1, 4, 18; 53 | 1, 4, 18, 19; 34, 53 | 43 and 24 |

So no one number mends it: the sparks' and the smoke's are two causes, and the cut is a third (the per-frame cut
compares pixels at the centre's depth times alpha, `rarus::quad_px`, so where a particle stands does not move it;
only the smoke's size and alpha do). Pairs fail too: the sparks' drag 6 with the smoke's size × 0.75 fails seed 1
(2.93%) and 38; with the smoke's sphere 0.6 it passes the flash at all 64 seeds (worst 2.39%) and is cut as before
(43 frames); with the sphere 0.6 and the smoke's size × 0.75 or 0.8 it fails seed 1 (3.15%, 3.04%) and 58.

**F3-0's proposals** (a proposal for the reviewer and the lead to judge; every number is the engine's own, chosen
against the check at instance seeds 0 to 31, seeds 32 to 63 held out and reported, not chosen by). **The explosion's
three-number mend is not needed for the flash under FW:** unmended, the default explosion fails K1 at 0 of 32 seeds
at both caps (worst 1.52%; `fxw/2`, "What moves"). Its row stays as the record of what the old rule would have
needed. Of its three numbers, the smoke's size
× 0.75 is also what cleared the explosion's cut at cap 1.5 (fill, not flash), so it may be what is left of the mend
under FW. The smoke's own `size` × 0.9 (a cut of fill, not a flash) is not held.

| word | the change | flash, seeds 0 to 31 (cap 3; cap 1.5) | held out, 32 to 63 | the cut at 1.5, both replays (frames; peak screens) |
|---|---|---|---|---|
| `explosion`, `blast`, `boom` | **three numbers of the template**, one change: the sparks' `drag` 3.5 to **6** (`explosion.rs:121`); the smoke's `gravity` 1.1 to **0.6** m/s² up (`:133`); the smoke's `size` × 0.75, keys 1.0, 2.2, 2.8 m to **0.75, 1.65, 2.1** (`:134`) | before: fail at 1, 3, 4, 10, 18 (2.83 to 2.94%); at 1, 4, 10, 14, 18 (to 3.04%). After: **0 fail; worst 2.39%; 2.39%** | before: fail at 38, 53; at 37, 38, 42, 53. After: 0 fail; worst 2.72%; 2.72% | before 43 at 3, 13, 14, 16, 18, 24, 25, 29 (1.568), held out 24 (1.555); after **0** (1.439; 1.400 held out), the same in both replays; at cap 3, 0 before and after |
| `grenade` | the same template (its radius 1.2, debris 16) | before: 0 fail; worst 0.76%; 0.76% | **not measured after the change** (the run was stopped by a hand-back; owed before F3-0 is built) | not measured |
| `smoke` | its `size` × 0.9, keys 0.3, 0.9, 2.0, 3.0 m to **0.27, 0.81, 1.8, 2.7** (`smoke.rs:143`) | before and after: 0 fail; worst 0.11%; 0.11% | before and after: 0 fail; worst 0.33%; 0.33% | windows: before 156 at seeds 5, 6 (1.696), held out 207 at 57, 59 (1.575); after **0** (1.423; 1.326 held out); T2's replay 0 before and after (0.295: the plume has not grown in its first 2.5 s); at cap 3, 0 |
| `bonfire` | **none of its own numbers mends it** (below) | before: 0 fail; worst 2.28%; 1.63% | 0 fail; worst 1.96%; 1.74% | windows 137 at 13, 17, 24, 25, 31 (1.863), held out 97; replay 247 at 0, 3, 13, 17, 24, 25, 31, held out 127; **at cap 3 too**: windows 33 at 16, 30 (3.115), held out 100; replay 65 at 0, 17, 18, 23, 24, 25, 31, held out 29 |

*The explosion's look after.* The sparks stop within 0.3 + 12/6 = 2.3 m of the centre (1.15 radii) where they flew
to 3.7 m: a tighter spray that falls short of anyone standing at one and a half radii. The smoke's cap rises at its
terminal 0.6/0.9 = 0.67 m/s where it rose at 1.22: a heavier cap that climbs about half as high over its 4.5 to 7 s.
Its puffs are a quarter smaller (2.1 m across at the end before `size_random`, where they were 2.8): a cap about three
quarters as wide. Its peaks fall under the second cap's bounds, so at its defaults the explosion draws the same frames
at 3 and at 1.5. *The smoke's look after:* each puff 10% narrower at every age, the plume 2.7 m across at the top
where it was 3.0. Both readings are the check's at the reference view; the pictures are owed (F3-0's row).

*Where the numbers are written.* None of the three explosion numbers nor the smoke's size has a row in EFFECTUS.md's
tables (only fire's constants have one, its section 2.4); their record is the templates and, for the explosion, the
bullet "The explosion is one flash as a whole, under the measured check too" (EFFECTUS.md, "The look, round 4",
"the sparks are held back by a drag of 3.5"), the engine's own. F3-0 changes that sentence, adds the smoke's two
numbers to it, and labels all three "the engine's own, chosen against the measured check at instance seeds 0 to 31
(F3-0)"; the smoke's size gets the same label in `smoke.rs`'s notes.

**The bonfire: no number of its own clears cap 1.5, and the lead chooses.** The cut is fill and does not move with
FW. The flash figures below are the old count's, the record of what the old rule would have needed: under K1 the
bonfire fails no seed at radius 1.6, 1.2 or 0.9 (`fxw/2`: worst 0.54, 1.85 and 2.72%). **Radius 0.9 is no mend under
FW either:** its 2.72% is over the defaults test's margin of 0.9 of the limit (2.50%). Its own numbers are the alias's
(`entries/mod.rs:21`; EFFECTUS.md's table of words, "`bonfire` (radius 1.6, smoke 0.4, embers 0.6)"). Its cut comes
from the fire's `sheets` emitter (alone it is cut at both caps; without it the peak is 0.79 screens). Measured, at
0 to 31 (held out 32 to 63), both replays:
| change | the cut at 1.5 (windows; replay) | at 3 (windows; replay) | flash |
|---|---|---|---|
| radius 1.5, 1.4, 1.3 (`fxt/2`, windows only) | cut | 1.5, 1.4: cut; 1.3: none | 1.4: passes at seeds 0 to 28 at cap 3 (the run was stopped there) |
| radius 1.2 | 77; 162 | 0; 0 | not run |
| radius 1.1 | 92; 0 | 0; 0 | not run |
| radius 1.0 | 185; 0 | 0; 0 | not run |
| radius 0.95 | 25; 0 | 0; 0 | **fails** at 7 of 32 seeds (2.83%), held out 6 |
| radius 0.9 | **0; 0** (1.464), held out 0; 0 | 0; 0 | **fails** at 22 of 32 seeds (2.83 to 3.04%), held out 15 (to 3.26%) |
| `height` 0.85, 0.7, 0.55, 0.4 (set by the alias) | 175, 197, 156, 70; 279, 311, 218, 0 | 0.85: 287; 0.7: 0 (held out 32); 0.55, 0.4: 0 | 0.55 fails seed 31 at 1.5; 0.85, 0.7 and 0.55 fail a held-out seed (35 or 55) at 3 |
| smoke 0.2, 0; embers 0.3 (`fxt/2`, windows only) | cut | | not run |

Its fire's own constants (`fire.sheets.*`, EFFECTUS.md section 2.4, the engine's own; they change every fire past a
radius of 0.4 m, not the bonfire alone): the sheets' size × 0.6 (`fire.sheets.size`, `fire.rs:394-396`) clears the
cut at seeds 0 to 31 in both replays at both caps and passes the flash there (worst 2.61% at cap 3: above the mend's
aim of 2.50%), and held out it is cut at seed 48 (10 frames at 1.5) and flashes at seeds 35 and 55 at cap 3 (2.83,
2.93%); × 0.7 is cut 69 frames in the replay; × 0.5 is cut 39 frames at seed 13 in the windows (less fill lets the
planned thinning idle and more is drawn) and flashes held out; more, smaller sheets (rate × 2 or × 3 at the same
fill), their rate × 0.6 and their life × 0.7 are all cut. **The alternative the brief foresaw does not hold:** the
largest default radius that clears the cut at both caps in both replays is 0.9 m (of 0.9, 0.95, 1.0, 1.1 and 1.2),
and at 0.9 the bonfire flashes at 22 of 32 seeds (its fire is then in the blend from tongues to sheets, radius 0.4 to
1 m, where the check's eye stands among them). So the lead chooses among: (i) the bonfire left out of the cut clause,
named, with its figures above, until a text on the sheets mends them (the exemption at its defaults stays, its
flash being 0 of 32 at both caps, worst 2.28%); (ii) `fire.sheets.size` × 0.6 for every large fire, failing the
mend's aim and its held-out seeds as above; (iii) the bonfire refused its exemption at defaults, so that a spawn
measures it like any other set. This text recommends (i): neither number tried is a mend, and the sheets' fill is
the fire's derivation's to change (EFFECTUS.md section 2.4), as text first.

**Near the limit, not mended** (the lead's decision: 0.9 of the limit is a mend's aim, not a pass mark): `sparks`
and `steam` (worst 2.72% at 0 to 31) and `campfire` (2.61%) pass at 32 of 32 at both caps; the test asserts their
pass and the text lists them with these readings. These are the old rule's readings; under K1 (`fxw/2`) `campfire`
reads 2.72% and `steam` 2.39%, both passing, and `sparks` fail ("The sparks under FW").

**The estimate** (decision of 2026-12-11; finding 5). Each run is held against `MAX_WORK` by F2's seed-free estimate
(being built on `m6-scintilla2`: each particle charged its rms size at the centre's depth times 1.5, the count from
the stride bound, the region in closed form), the same value at every seed by construction, at the run's cap (it
reads the plans, so at 1.5 it differs only where the condition above fails). It is an estimate held by tests, not a
proven bound; the run's own stop at `MAX_WORK` bounds its time whatever it said. No bound over seeds is needed: the
set of seeds is fixed, and each run's figure is its own. **Owed:** with F2's estimate the 1,900 sets have 352
unverifiable where today's has 114 (above); the count is taken again when F2 is merged, from its code, and the lead
decides then whether the 238 stand.

**Time, on the caller's thread and nowhere else** (finding 6). No threads in this item: the caller's thread runs the
seeds in order and stops at the first that fails, so `Measured` is a function of seeds 0 to `k` alone. Measured on
one core of this laptop, each run alone, no other probe running (other lanes building beside it):
each procedure (seeds 0 to 7 in order, cap 3 then 1.5 where the peaks pass the bounds, stopped at the first failure) run twice, alone on one core, release, five to eight other lanes' `rustc` running beside it (8 at its start, 5 at its end; not a quiet machine, and not the Intel reference):
- the dearest pass by time (smoke at rate 40, darkness 0, rise 3, spread 10, night 1, size 10, intensity 0, lasting 0.1 s, laid flat; 16 runs, 173 M units of work): **12.2 s and 10.4 s**;
- the dearest pass by work (steam at rate 1, rise 0.2, radius 2, size 10, intensity 4, laid flat; 16 runs, 200 M): 9.6 s and 9.2 s;
- the smoke at its defaults (16 runs, 128 M, before F3-0's change to its size): 12.9 s and 11.6 s;
- the median pass by work (steam at rate 1, rise 5, radius 2, size 0.1, intensity 0, standing; 8 runs, 7.2 M): 0.28 s and 0.26 s;
- a refusal at seed 0, the median one by work (welding at rate 200, speed 0.5, brightness 0.2, size 10, intensity 4): 28 ms and 40 ms; the dearest refusal at seed 0 (fire at radius 5, height 3, smoke 1, embers 1, flicker 0.6, size 0.1): 0.41 s and 0.46 s.
The figures of the round before (32.1 s for the dearest pass) were taken beside eleven probe threads. **The dearest pass is under 15 s, so both caps stay and nothing is dropped** (the lead's decision of 2026-12-11), and it ends inside `APPLY_DEADLINE` (25 s, `tools.rs:98`), which a spawn's check precedes.
**A later cost item, not built:** helper threads in the engine's `caller_flash` (never in `specula-scintilla`, a
simulation crate whose `clippy.toml` refuses threads), a measure per seed and a join in order over seeds 0 to `k`, and
a process-wide cap on helpers (`balance_tools.rs:38-40`'s `BUSY` is the precedent), so that 256 connection threads
cannot become a thousand busy threads on a four-core laptop.

**The call's budget** follows the runs a check needs: `CALLER_MEASURE_WORK = SEEDS × 2 × MAX_WORK` (880 M units, 16
runs at their ceiling), each check charged, before it runs, `Σ` over its possible runs of their estimates (eight at 3,
eight at 1.5; the two equal where the planned clause holds), as T3 counts. Over Q2's 1,900 sets, F2's estimate charges the median accepted set 84 M before it runs and the dearest 878 M, under the 880 M; the work the dearest pass actually does is 200 M (16 runs), in about 9 to 12 s on one core (above). A call of several checks spends its 880 M once.

**Alternatives, and why not.**
- *(a') Fewer or more seeds* (finding 3: **N is a cost choice**, and the text no longer says that eight is "the least
  set that catches every failure seen", which was circular). Q2's figures: seed 0 alone accepts 30 sets that flash at
  seeds 1 to 5; the eight catch all of them, and seeds 8 to 15 catch 4 more of the 1,402 (one case, 0.3%). Sixteen
  seeds would catch those 4 for twice the time of every pass (the dearest pass, 10.4 to 12.2 s today, about 21 to 24 s: at `APPLY_DEADLINE`); four would let through
  the 6 sets first failing at seeds 4 and 5. Eight is chosen for its cost: a pass of the median set costs 7.2 M units and 0.26 to 0.28 s on one core, the dearest 10.4 to 12.2 s (above).
- *(b) A closed-form bound over seeds.* Possible for the quantities that are sums over particles' expected counts and
  sizes: the work estimate (F2), the expected fill and the planned thinning (`eval::expected`,
  `budget::px_per_particle`: already seed-free, the cap's first clause above), an emitter's bounds (`eval::bounds`),
  and the analytic rule. Not possible for the verdict itself: a cell's transitions depend on where each particle falls
  in the 32-pixel grid, frame by frame, which is what the seed decides; the analytic rule is the closed form and has
  holes the measured check exists to close ("This rule has holes the measured check closes", above).
- *(c) The id reserved before the write, and the played seed measured.* The played seed hashes the entity's id and
  its start. The id comes from the world's counter at the commit (`World::next_id`, `world.rs:3103`), which a write
  handle cannot set (WRITE_POLICY.md, point 4) and which other writers move between a call's arrival and its commit;
  the start, when the call gives none, is the world's time at the commit (`world.rs:3483`; 3794 for a set), which
  the caller's thread does not know either. Reserving both would be a new write path through the policy, a round trip
  to the engine thread before the caller's check, and ids skipped by refused calls. It would answer one instance's
  question, and a game plays the effect at every seed (a module's spawns, a loaded world's, the agent's next spawn),
  none of them measured; the key would hold the seed, so 64 torches of one kind in a batch would be 64 checks. And
  even for that instance it would not be exact: the check stands the instance at the reference view, and a
  world-space noise field is read at the absolute position (`eval.rs:851`), so the played instance's noise there is
  not what it plays where it stands (finding 13). `vfx_check {entity}` measures the played seed anyway, as a ninth
  run (below), where the id and start are known.
- *(d) Instances draw their seed from the measured eight* (finding 14: `seed_of(1, 0, h mod 8)`, `h` from the entity,
  its start and the params' seed). Weighed, and not taken (the lead, 2026-12-11). Its guarantee would cover one still
  instance at 3 m, scale 1, alone, and nothing a player sees: other views, scales and several instances are the
  governor's either way. Its price: eight looks per composition (a batch spawned on one tick shows groups in step),
  the owner's "every strike a different bolt" broken (a beam's path is keyed by the instance's seed), and world-space
  noise still read elsewhere than it plays.
- *(e) The check at this machine's cap.* One number, as the decision of 2026-11-28 said; but the same call would then
  be refused on the Intel reference and accepted on a discrete desktop, against the first demand above. Measuring both
  caps where the cap can matter costs 147 of the 1,402 accepted sets twice the runs and keeps one answer.

**Where this departs from the lead's decision of 2026-11-28** ("the check measures the seed that will be played ...
No margin stands in for this"; "the check's fill cap is the engine's ... read from the engine's own setting at the
spawn"): it keeps "no margin" (a margin on seed 0's figure would not have told: the impact at radius 3, size 10,
intensity 4 reads 2.61% at seed 0 and fails at seeds 5 and 6, 3.04% and 3.15%; the default explosion reads 1.09% at
seed 0 and fails at seed 1), replaces the played seed by the eight (for (c) and (d)), and replaces "the
engine's cap, read at the spawn" by both caps (for (e)). The corner test's question becomes "is every accepted corner
accepted on the eight at both caps", and what other seeds do is written beside it, not promised.

**Build item F3-0 (the library's defaults), built before F3.** **Held (2026-12-11):** waits for FW-a (the flash watch's pattern rule, "The pattern rule, corrected to its source"), which waits for the measurement `fxw/3`. The library is measured under it (`fxw/2`, "What moves"): **under FW no flash mend of the explosion or of the bonfire is needed** (the explosion unmended fails K1 at 0 of 32 seeds at both caps; the bonfire at 0 at radius 1.6, 1.2 and 0.9); the explosion's three numbers and the bonfire's radii below are kept as the record of what the old rule would have needed. **`sparks` fail K1** at 16 of 32 seeds on the check's 8-pixel canvas (2.83 to 3.04%) and pass at 2 pixels; the cause, the texel's size or the check's widening of every particle to at least 12 pixels, is not separated (`fxw/3`); **no look of the sparks changes on this reading**, and if the widening is the cause the mend is in how the check weighs a widened particle, written as text first ("The sparks under FW"). The smoke's `size` × 0.9 (a cut of fill, not a flash) stands, and the cuts (fill) do not move with FW. Waits also for the lead's choice on the bonfire (above) and for the grenade's figures after the change (owed). Text first in the same commit as the numbers.
- `crates/specula-effectus/src/entries/explosion.rs`: the sparks' `drag` 6 (`:121`), the smoke's `gravity` `[0, 0.6, 0]` (`:133`) and `size` `[[0, 0.75], [0.5, 1.65], [1, 2.1]]` (`:134`); the module's notes (`:23-25`, "within about one and a half radii", becomes "within about 1.15 radii"; the smoke's rise and width) and their labels. `entries/smoke.rs`: `size` `[[0, 0.27], [0.2, 0.81], [0.6, 1.8], [1, 2.7]]` (`:143`). EFFECTUS.md: the round-4 bullet on the explosion (the sparks' drag, the smoke's two numbers, labelled the engine's own, F3-0).
- `crates/specula-effectus/src/tests.rs`: `every_entry_passes_the_measured_check_at_its_defaults` takes the form above (instance seeds 0 to 31 through `pictura::Options` with one seed a run and the run's seed set, caps 3 and 1.5, every run in full; 0 fail; worst area at most 2.50% for the three mended words, the others asserted to pass; `cut_frames` 0 in both replays, through a new `pictura::measure_seed` (one instance seed, one cap) and `Measured::cut_frames` (frames in which `fill_cut` dropped anything), and T2's 2.5 s replay as a test helper); the bonfire is in it or named out of its cut clause as the lead chooses. Seeds: the sparks' drag back to 3.5 (the explosion fails at seed 4); the smoke's gravity back to 1.1 (seed 1); the explosion's smoke size back (43 cut frames at cap 1.5); the smoke's size back (156 cut frames at seeds 5 and 6); `cut_frames` counted only in the windows (the bonfire's seed-0 cut, if it is in the clause, unseen).
- Golden hashes that move, each re-pinned with a comment naming F3-0: the table's composition `GOLDEN` (`tests.rs:462`: the explosion, its aliases blast, boom and grenade, and smoke move, nothing else); the cap-four digest `18310db19adc964c` (`tests.rs:885`), whose loop measures every default. Any test that pins the explosion's or the smoke's composed numbers (the builder lists them from `cargo test -p specula-effectus` after the change, and says which moved).
- Owed with it: the pictures of the explosion and the smoke before and after (the reference view and one from 8 m), to a model that did not take them, with the numbers above beside them; and the grenade measured as the explosion is (0 to 63, both caps, both replays).

**Build item F3.** Built after F5 and after F2 and F3-0 are merged, before F4: all three edit
`crates/specula/src/effectus_compose.rs` (`caller_flash`, `measured_answer`), so they are built one after the other
(finding 9).
- `crates/specula-scintilla/src/pictura.rs`: `SEEDS` = 8 and `Options::seeds` applies to every effect, not only
  beams (`seeds`, `:1268`); `LOW_FILL` = 1.5 and `Options::second_cap: Option<f32>` (default `Some(LOW_FILL)`); the
  run takes one instance seed and one cap; `measure_in` runs seeds 0 to 7 in order, each at `fill_cap` and then at
  `second_cap` unless the peaks are within the condition, and stops at the first failure; `MAX_WORK` held per run by
  the estimate at that run's cap; `Measured` gains `seeds` (how many were measured), `cap` (the worst run's),
  `second_cap` (whether one was run), `peak_planned` and `peak_drawn`, and names the lowest failing seed in `seed`.
  `crates/specula-scintilla/src/budget.rs`: `BudgetStats::peak_moment_px`, new: the most expected fill
  (`Σ_k values_k`, before `fill_level`) any moment `allocate_steady` read for the frame (the engine ignores it); held by
  `the_planned_peak_is_the_most_any_moment_read` (scintilla, `budget.rs`'s tests): over a hand-built plan of three
  moments whose totals are 0.9, 1.4 and 1.1 screens, the field reads 1.4 screens (seed: the last moment's total kept
  in place of the most). `crates/specula-scintilla/src/pictura/tests.rs`: `DRAWN` and the beam test that asserts `SEEDS == 2`
  (`:213-215`) take the new options.
- `crates/specula/src/effectus_compose.rs`: `CALLER_MEASURE_WORK = SEEDS × 2 × MAX_WORK`; a check is charged the
  estimates of its possible runs; `measured_answer`'s words name the seeds, the caps and "a sample; no instance is
  promised", and a machine whose cap is neither 3 nor 1.5 gets its line (the cap read from `Published`, which gains the
  budget's `fill_cap`: the line only, never the verdict or its key). `crates/specula/src/vfx_tools.rs`: the hand-over
  for `vfx_check {entity}` (`:790`) carries the instance's played seed, `eval::seed_of(id, start, seed)`, and
  `finish_entity_check` measures it as a ninth run, both caps as the eight are, named in the answer apart from the
  effect's verdict ("and this instance's own seed, at the reference view, not where it stands: passes" or its
  figures), its result remembered under a key that holds the seed; a failure of the ninth makes `vfx_check`'s `ok`
  false and changes nothing of the effect's remembered verdict.
- `crates/specula-effectus/src/tests.rs`, converted to instance seeds (`pictura::Options` with the seeds and caps;
  no emitter is renamed): the defaults test (F3-0's form), `at_seed` (`:903`, now an instance seed), `spawn_decision`
  (the eight-seed check at both caps), `explosion_measured` (`:1414`), and the long corner test (`:921`), which
  asserts that a corner is accepted only if it passes at the eight at both caps, **asserts nothing of other seeds**,
  and writes beside its table, as a figure, how many accepted corners fail at seeds 8 to 15 at cap 3 (4 today: the
  welding case above). `the_check_at_a_cap_of_four_draws_what_it_drew_before` takes `seeds: 1, second_cap: None`;
  its hash is kept only while no default word has a beam emitter (with a beam, `seeds: 1` draws one seed where today
  draws two), so the test first asserts that none has (`e.emitters.iter().all(|m| m.beam.is_none())` over every
  entry and alias at its defaults; seed: a beam emitter added to `sparks`'s defaults in the test: the assertion
  fails). True at `d5b6df90` (no entry of this branch writes a beam); if F3 is built after the lightning entries
  (`m6-fx-numeri`, whose defaults are beams, refused until the governor but composed by `compose_unguarded`), the
  assertion fails there and the builder takes the beam words out of the hash's loop, saying so in the commit. The
  hash itself moves with F3-0 (below).
- The lines elsewhere it makes untrue, changed with it (finding 15): VFX.md "two seeds for beams" (in "The measured
  check", its paragraph on placements, line 508 here); "up to 64 distinct checks and 110 million units of estimated
  work a call (about four seconds)" and "`explosion` and `bonfire` ... is listed in
  `every_entry_passes_the_measured_check_at_its_defaults`" (lines 574-575, already stale); "the check's two seeds"
  (line 1174); EFFECTUS.md "110 million units of measuring a call" (line 534) and "at the worst of eight seeds; one
  entry fails it today and is listed there: `explosion` and its aliases ... accepted unmeasured" (lines 544-548). The
  "4 screens" of line 312 is T2's writer's.
- The engine crate is built: `cargo test -p specula --lib effectus` and `vfx_tools`.
Tests, each with its seed (the fault that must fail it):
- `a_spawn_is_refused_when_any_of_the_eight_seeds_flashes` (engine): the impact at radius 3, size 10, intensity 4,
  which passes at instance seeds 0 to 4 (2.61% at seed 0) and fails at 5 (3.04%) and 6 (Q2, at `d5b6df90` with F2's
  estimate: confirmed again when built on F2's code), spawned by an agent: refused, naming seed 5. Seed:
  `Options::seeds` back to one.
- `the_second_cap_is_measured_only_where_it_can_change_a_frame` (scintilla): over the library's defaults and the
  sets Q2 found needing it, a run at 3 whose peaks are within the condition gives `Measured` equal, field for field,
  to the run at 1.5; and the default explosion, whose peaks pass them, is run at both. Seeds: the planned bound
  written 1.5 screens instead of 1.2 (the bonfire's runs differ); `peak_drawn` taken after `fill_cut` instead of
  before (the explosion at seed 3 skips a run whose frames differ).
- `the_verdict_is_a_function_of_seeds_0_to_k` (scintilla): an effect failing first at seed 3 is measured twice, once
  with seeds 4 to 7 made to panic if run: the same `Measured`, byte for byte, and `seeds` = 4. Seed: run all eight
  and report the worst.
- `a_machine_with_another_cap_is_told_and_judged_alike` (engine): one call with `fill_cap` 3, 1.5 and 2.2 in the
  published budget: the same verdict and key, and the 2.2 answer alone carries the line. Seed: the check given the
  published cap.
- `an_entity_check_measures_its_own_seed_apart` (engine): an entity whose own seed fails where the eight pass (found
  by a search over entity ids in the test, recorded with it): `flash_measured` passes for the effect, names the
  instance's seed as failing, `ok` false; a later spawn of the same effect is not refused. Seed: the ninth run folded
  into the effect's verdict.
- The long corner test, with `accepted_failing` empty. Seed: as the first.

**What an agent reads.** The words above in `flash_measured` and in a refusal's `measured` field; the failing seed
as `seed` and its cap as `fill_cap` in a refusal's details; for an entity, the ninth run apart. **What is not
promised:** that an instance with any other seed passes (a game's instances draw their own; at most a quarter of an
untuned effect's instances, at 90% confidence, by the bound above); anything of other views, scales, several
instances, bloom or motion; anything at a machine's cap other than 3 or 1.5. Only the governor, which does not exist
yet, will be able to say that nothing that flashes is shown.

#### T2. The per-frame cut: measured where it acts, its returns counted

*Second round on the lead's decisions of 2026-12-11 after review `rev-fxt/1`; not re-reviewed. P3 was taken again
for it (`fxt/3`). One choice is left to the lead: keep the cut per frame and warn (the rule as written), or the
remedy "a cut particle stays cut" (below, with its table).*

**The rule.** `rarus::fill_cut` stays per frame, as the fill cap's backstop on what was evaluated, and is not given
a steady rule. Instead: (1) the measured check cuts at the caps T1 names (3.0, and 1.5 wherever the frames at 1.5
could differ), the same function as the engine's frame, so at the reference view whatever the cut does is drawn
into the measured verdict: a return of cut particles that makes a flash over the limit's area is a flash the check
counts and refuses; (2) the check counts the frames in which the cut acted and the cut's **returns** (defined next),
and the answer reports both with a meaning and a warning (below); (3) the library's own test holds the figures this
text gives, measured, at the eyes, seeds and caps it names: it promises nothing past them. What the cut does
nearer than 3 m, the eye inside an effect, is the governor's case and is said so.

**A return, and a blink.** A particle is known by **(emitter, id)**: its emitter's index in the effect (the plan's
`material`) and `Particle::id`, a 32-bit hash of its own emitter's stream, so two emitters' ids can be equal and are
counted apart. A *return* is a particle that was drawn in one frame, was then evaluated and cut by `fill_cut` in each
of the next `g` frames (alive and kept by the steady share throughout: a frame in which it is not evaluated at all
ends its run, since the share's own departures fade), and is drawn again. It is a **blink** when `g` is 1 to 19
frames: at 60 frames a second a gap that short can repeat three times a second or more, the photosensitivity
limit's rate. A gap of 20 frames or more is counted apart, `cut_returns_slow`, and is not a flash by itself (it
cannot repeat three times a second). The first round counted only `g` = 1, and so missed nearly all of what is below.

**When the cut acts, in numbers.** It acts in a frame when the alpha-weighted pixels of everything evaluated,
`F = Σ quad_px`, pass `C = fill_cap × width × height` (at 1280 × 720, 2,764,800 pixels at a cap of 3 and 1,382,400
at 1.5; `rarus.rs:161-165`, `vfx.rs:2498`). The steady share (`budget::allocate_steady`) holds the *expected* fill at
or under `C / 1.25` wherever it thins (the fade's room, `rarus::FADE`), and does not thin where the expectation is
under it; so the cut acts only where the drawn fill passes its expectation by more than a quarter (or by `C / E`
where nothing was thinned): a burst whose particles share one age and so one size (the mean over a life misses it),
flat quads near the eye (`quad_px` takes their own depth, `px_per_particle` the instance's distance), a count above
its mean, or an expectation that rises between two of the steady share's moments 0.05 s apart. The threshold is a
rank and moves each frame, and a cut particle goes at full opacity, with no fade (`rarus.rs:161-175`, against the
share's fade, `rarus.rs:25-32`): that is why a return can be seen.

**What was measured (P3, second round).** One instance, still, each of T1's eight instance seeds, caps 3.0 and 1.5,
the first 2.5 s at 60 frames a second (at most 150 frames a run), three eyes on the emitter's axis. "Defaults" are
the 23 words (every entry and alias) at their defaults; "explosion r30" the 64 corners of the explosion at radius 30
and size 0.1 (48 of them cut at cap 3, as in the first round); "corners" the other 1,824 corners. A run is
one set at one seed. Blinks by gap: 1 / 2-4 / 5-9 / 10-19 frames.

At **3 m, the reference view**:

| sets | cap | sets cut (runs) | frames cut | blinks (by gap) | slow returns | sets with a blink (runs) | greatest `F / C` |
|---|---|---|---|---|---|---|---|
| defaults (23) | 3.0 | 1 (1): `bonfire`, seed 0 | 1 | **0** | 0 | 0 | 1.01 |
| defaults (23) | 1.5 | 4 (5): `explosion`, `blast`, `boom` at seed 3; `bonfire` at seeds 0 and 3 | 55 | **75** (0 / 41 / 9 / 25) | 4 | 4 (5) | 1.09 |
| explosion r30 (64) | 3.0 | 48 (352) | 10,008 | **23,624** (48 / 912 / 2,456 / 20,208) | 3,432 | 48 (336) | 1.42 |
| explosion r30 (64) | 1.5 | 40 (192) | 5,120 | **6,880** (376 / 1,464 / 2,752 / 2,288) | 3,592 | 40 (184) | 1.09 |
| corners (1,824) | 3.0 | 4 (4): `motes` at radius 5, rate 60, size 10, seed 7 | 8 | 0 | 0 | 0 | 1.01 |
| corners (1,824) | 1.5 | 4 (28): `impact` at radius 3, size 10, at seven of the eight seeds | 212 | 0 | 0 | 0 | 1.15 |

At the **framing distance** the cut acts in no run of any set at either cap (greatest `F / C`: 0.56 at cap 1.5, among
the corners). At **0.5 m, inside**:

| sets | cap | sets cut (runs) | frames cut | blinks (by gap) | slow returns | sets with a blink |
|---|---|---|---|---|---|---|
| defaults | 3.0 | 3 (13) | 262 | 44 (6 / 11 / 18 / 9): `fire`, `brazier`, `dust_puff` | 16 | 3 |
| defaults | 1.5 | 7 (40) | 335 | 85 (8 / 30 / 26 / 21): `torch`, `fire`, `brazier`, `steam` | 2 | 4 |
| explosion r30 | 3.0 | 8 (56) | 1,080 | 2,376 | 1,576 | 8 |
| explosion r30 | 1.5 | 8 (16) | 80 | 312 | 0 | 8 |
| corners | 3.0 | 140 (412) | 4,356 | 4,848 | 400 | 136 |
| corners | 1.5 | 228 (920) | 16,692 | 4,116 | 1,680 | 224 |

So **blinks are counted at the reference view**: in the runs above, 75 at the library's defaults at cap 1.5 (the
explosion and its two aliases at one seed, the bonfire at two) and none at cap 3; 23,624 and 6,880 at the explosion's
radius-30 corners; none at the framing view. At seed 0 and cap 3 alone, the first round's own runs, the 48 make
3,320 blinks where the one-frame count saw 0. Whether those returns flash is the measured verdict's (it draws them);
the figures say only that particles come back within a third of a second at the views the check answers for. Not
measured: several instances, other scales, motion, a camera off the axis, seeds past 7, more than 2.5 s.

**The remedy weighed: a cut particle stays cut.** Once the per-frame cut has dropped a particle of an instance, that
particle is not drawn again in its life; the cut then chooses among the rest. Run beside the per-frame cut in every
run where the cut acted (held ids kept for the 2.5 s, never let go):

| eye, sets | cap | blinks | frames with a particle withheld (per-frame cut's) | fill drawn, of the per-frame cut's | worst run | worst frame | ids held at most |
|---|---|---|---|---|---|---|---|
| 3 m, defaults | 1.5 | 0 | 410 (55) | 99.3% | 99.1% (`explosion`, seed 3) | 93.9% | 100 |
| 3 m, explosion r30 | 3.0 | 0 | 37,536 (10,008) | 94.7% | 76.8% | 33.6% | 249 |
| 3 m, explosion r30 | 1.5 | 0 | 19,824 (5,120) | 97.4% | 74.3% | 32.3% | 138 |
| 3 m, corners | 1.5 | 0 | 4,200 (212) | 74.0% | not kept | 45.3% | 4 |
| 0.5 m, defaults | 3.0 | 0 | 804 (262) | 95.9% | not kept | 0% | 18 |

(At 3 m the defaults at cap 3 and the corners at cap 3 draw the same as with the per-frame cut.) It ends every
return by construction, and pays for it in fill and look: what was cut at the burst's peak stays out after the peak
has passed and the cap no longer binds, so the frames with something withheld are about four to twenty times as many,
the effect is thinner for the rest of those particles' lives (at the library's defaults by under 1% of its fill;
at the explosion's radius-30 corners by up to a quarter of a run's fill and two thirds of a frame's; at the impact's
size-10 corners by a quarter, its held particles being few and large), and in the worst frame at 0.5 m nothing at all
is drawn where the per-frame cut draws something. In words: a burst at the cap loses its highest-ranked particles
for good instead of letting them flicker back; the smoke and fireball of a large explosion seen from inside look
sparser after their peak, and a default explosion or bonfire looks as it does now.

What it would cost to build:
- *State:* a set of `(emitter, id)` per instance, a sorted `Vec<u64>`. An id is let go when its particle is not
  evaluated in a frame (dead, or left by the steady share, whose return fades), so the set is bounded by the
  particles the instance evaluated in the frame before, and all instances' sets together by the frame's particle cap
  (`max_particles`, 4,000 on an integrated adapter, 6,000 on a discrete one): at most 48 KB. P3 held at most 249 ids
  an instance, letting none go (the figures above are for that form; with ids let go when unevaluated, a particle
  that left by the share and came back is drawn again, faded in).
- *Where:* `crates/specula/src/vfx.rs`, the frame's cut (`vfx.rs:2491-2529`), with the set kept per instance beside
  its other state; and the check's replay, `pictura::Thin` and `draw_frame`.
- *What it breaks:* what an instance draws stops being a function of the world and the time alone. A capture, a
  paused engine or a replay that seeks to `t` draws without the frames before it; another frame rate cuts at other
  moments and holds other particles; the cut is across every instance in view (`vfx.rs:2499-2508`), so another
  instance or a camera that passed by removes particles from this one for good. And the check must draw every frame
  from the instance's start to know what is held, where today it draws only its windows (`pictura::windows`).

**The lead's choice (2026-12-11): (a), and no library default is cut.** The cut stays per frame, counted and
warned. (b) is not taken: with it what is drawn would depend on which frames were drawn before, and so on where the
eye has been, and a frame would stop being a function of the world and the time (what a capture, a paused look and
a replay rest on). The 75 blinks of the library's defaults at cap 1.5 do not stay either: **a library entry or alias
at its defaults, alone at the reference view, is never cut at either cap** (`cut_frames` 0 at instance seeds 0 to
31, caps 3.0 and 1.5), a clause of the defaults' test and of build row F3-0 under T1, which mends the defaults that
break it. Neither touches the framing view, where the cut never acted. The builder's item below is (a).

**Why not a steady rule.** The steady form is the share's own: the cut's level at `t` would be
`H(t) = min over moments s of c(s) + RATE × max(0, |s − t| − HOLD_S)`, interpolated between moments, with a fade
band at its edge, where `c(s)` is the level `fill_cut` finds for the particles evaluated at moment `s`. The share's
properties hold for any per-moment level (they are properties of that min-plus form, `rarus.rs:16-32`, stated and
tested for the share in `pictura/tests.rs:377`, `thinning_past_the_fill_cap_never_blinks`): no dip narrower than
`2 × HOLD_S` = 0.2 s, a change of at most `RATE` (1) a second beyond the plateaus, a particle leaving and coming back
by fading. But `allocate_steady` takes its moments' needs from expected counts in closed form, and the cut's need is
the drawn particles themselves: every moment within `HOLD_S + 1 / RATE + STEP_S` = 1.15 s either side
(`budget.rs:204`), 48 of them, would be a full evaluation of every instance in view, with the view as it is now (a
level kept from earlier frames would make what is drawn depend on which frames were drawn, as the remedy above
does). That is some 48 evaluations a frame, exactly when the frame is heaviest, and the cap would hold only at the
moments, not between them. If the governor needs the cut steady, this is its form.

**Alternatives, and why not.** A proof that the cut never acts on the library: false (the defaults at cap 1.5 and the
explosion's corners at 3 m). Making the expected fill a bound on the drawn one (each emitter at its largest size, its
count at its most): then the cut could not act, but the share would thin every effect by its worst case where the cap
binds (the fire's sheets by `size_random`'s top squared over its mean square, and so on): a change of look, not a
rule of the check. A refusal at spawn for an effect whose cut returns particles: the measured verdict already draws
the returns and refuses what flashes over the area; refusing a return that is not shown to flash would refuse the
library's own default explosion and bonfire at cap 1.5 on a count, not a measurement.

**Build item (F4)**, for choice (a). Built third, after F5 and F3 (all three edit `effectus_compose.rs`; the order
and what each touches are under T3, "Build order of the three items"). Files and functions:
- `crates/specula-scintilla/src/pictura.rs`: `Measured` gains `cut_frames`, `cut_blinks` and `cut_returns_slow`, and
  the seed and the cap of the run they come from (fields of their own, beside the verdict's `seed`); `Thin` gains the sight it thins at (by default `rarus::Sight::check()`,
  read by `plans` and `draw_frame` where they now call `Sight::check()`, `pictura.rs:1546` and `:1588`; no caller's
  signature changes) and the return counter: the previous frame's `(emitter, id, drawn, gap)` sorted by key,
  reused; `draw_frame` feeds it the frame's drawn and cut particles; `run` starts it afresh at each span (each
  window's frames are contiguous at the check's 60 a second, and between windows they are not) and keeps, over the
  runs T1 makes, the worst.
- `crates/specula-scintilla/src/pictura/tests.rs`: the counter's test, below.
- `crates/specula/src/effectus_compose.rs`: `measured_answer` adds the figures and the warning (below).
- `crates/specula-effectus/src/tests.rs`: one ignored test over the library, below.
- `docs/design/VFX.md` line 312 ("at its own view with its own cap of 6,000 particles and the engine's fill cap",
  "4 screens" before F2): the caps become T1's, 3.0 and 1.5, and the check counts its cut's returns.
The engine crate is built for `measured_answer`'s words (`cargo test -p specula --lib effectus_compose`).
Tests:
- `the_cut_counts_its_returns_by_emitter_and_gap` (scintilla, not ignored): the counter fed by hand, frame by frame:
  drawn, cut once, drawn: one blink; cut 19 frames: one blink; cut 20: one slow return, no blink; drawn, absent from
  evaluation, drawn: nothing; the same id drawn in emitter 0 while cut in emitter 1, then both drawn: one blink, not
  two and not none. Seeds: 19 written as 1 (the gap of 19 is not counted); the key without its emitter (the
  collision case fails); a frame of absence not ending the run.
- `the_libraries_cut_figures_are_the_texts` (effectus, ignored; P3 took about 200 s a third, in release on three threads, for both
  caps, eight seeds and three eyes): over every word at its defaults and every corner, at the reference and framing
  views, seeds 0 to 7, caps 3.0 and 1.5, it writes the tables of this section beside the corner table and asserts
  them: no run cut at the framing view; at the reference view, the defaults' figures as given (cap 3.0: one run cut,
  one frame, no blink; cap 1.5: 75 blinks in the five runs named) and the corners' totals as given. A mend that moves
  them moves this text with it. Seed: a blink counted only at a gap of one frame (the defaults' 75 become 0).
Waits for: F3 (T1's seeds and caps in the check) and this text's review.

**What an agent reads.** In `flash_measured` and in a refusal's figures, when the cut acted: `cut_frames`,
`cut_blinks` and `cut_returns_slow`, each **the worst over the runs the check made** (its views at T1's eight seeds
and each cap it measured), with the seed and the cap of the worst run, as figures **of the reference view** (3 m,
one instance, still), never of a game's view. `cut_blinks` over 0 adds a warning with a code, `fill_cut_blinks`,
never a refusal by itself (a flash it causes at the reference view is already in the measured verdict, which draws
the cut): "the fill cap's cut drops and returns particles within a third of a second at the reference view (K
returns, worst at seed S, cap C): fewer or smaller particles keep it under the cap; lower params.size or
params.rate", followed, for a library entry, by the arguments the call gave whose unit is a length, a count or a rate
(the entry's sizes, counts and rates). `cut_returns_slow` alone gets no warning.

**What is not promised.** Anything at a view other than the reference (the framing figure is a test of the library,
not a promise for an agent's own effect); anything with several instances in view (the engine's cut is across all of
them, `vfx.rs:2499-2508`); seeds, times or scales other than those measured; and that a blink nearer than 3 m is not
a flash: that is the governor's, which does not exist yet.

#### T3. The call's measuring budget counts what the call asks for

*Second round on the lead's decisions of 2026-12-11 after review `rev-fxt/1`; not re-reviewed.*

**The rule.** Whether an agent's call is refused is a function of the call, of the world as published and of the
asset files' stamps, **never of what the composition store (`STORE`) or the measured store (`MEASURED`) holds**.
(The stamp is a file's path, size and time, not its content: what that leaves open is said below and owed as its
own item, F5b; F5 does not close it.) The caller's measuring budget is charged by **what the call asks for**: the
first `CALLER_COMPOSE_BUDGET` (16) distinct compositions of a call (in op order, a repeated name and arguments
counted once) are composed and flash-checked whether or not the store already holds them, and every component after
them is answered **not measured, by its op**, every time; each measured check is charged its estimate whether or not
its answer is remembered, so the same components pass or fall past `CALLER_MEASURE_WORK` alike. That budget is
110 M today (`2 × MAX_WORK`) and at most `8 × 2 × MAX_WORK` = 880 M once F3 has widened it to T1's eight seeds at
two caps; the rule and its tests are written against the constant, never a number. A store may make the same
answer cheaper and nothing else.

**What was read.** Two places on the caller's thread decide by cache today:

- `effectus_compose.rs:235-244` (`caller_flash`): a check found in `MEASURED` returns at once and charges nothing;
  one not found is charged its estimate and, when that is over what the call has left (`estimate > *work_left`) and
  under `MAX_WORK`, is answered `Flashed::Unmeasured` (accepted on the analytic rule alone). So in a call whose first
  check is remembered, a later check is measured (and may be refused); in the same call against the same world after
  the first was let go from the store, the later one is accepted unmeasured.
- `effectus_compose.rs:458-466` (`on_caller`): an op whose composition `stored(..)` finds costs nothing; one not found
  is composed while `composed_here < 16`, and past that is counted `waiting` and skipped: not composed, not
  flash-checked, written on names, units and ranges. The store is shared with the engine's workers
  (`Engine::compose_effects_later`), other agents' calls and previews (`MAX_STORED` 512, least recently used out), so
  op 17 of a batch is checked or not according to what a worker or another agent happened to compose, and when.

**What changes.** (1) `caller_flash` looks up or works out the estimate first: `MEASURED` keeps it with the figures
(the key's value becomes `(used, estimate, Measured)`: the measurement, not its words; see (3)), and an evicted
entry's estimate is worked out again (a pure function of the effect, its params and the options: the same number). Then, in this order and the same whether
remembered or not: `MAX_SECONDS` and the estimate over `MAX_WORK` refuse as `flash_unverified` (as `measure_in` does
now); an estimate over what is left is `Flashed::Unmeasured`; else the budget is charged and the remembered answer
is returned or the check runs. A remembered refusal past the budget is therefore **not** returned: the call is
answered "not measured" as it would be with nothing remembered. (2) In `on_caller` the composition budget counts the
distinct `(name, composed args)` keys of the call, found in the store or not; past 16 an op is `waiting` whether or
not the store has it (and a stored failure past 16 is not a refusal: the worker's composition says why the instance
is not drawn, as for any op past the budget). The flash-check budget (`CALLER_FLASH_BUDGET` 64, counted by distinct
`(key, params)` in the call) already counts the call alone and stays. (3) A remembered answer is said in this call's
words: `renamed` (`effectus_compose.rs:263`) rewrites the `effect` detail but not the message, which keeps the first
caller's `'{name}'` (`measured_answer`, line 286 and 297). Since the store keeps the `Measured` and not its words,
`measured_answer(name, &m)` makes the answer at every read, remembered or not, with this call's name, and `renamed`
goes: the same call reads the same words. (Whatever F3 and F4 add to `Measured` and to `measured_answer`, the seeds,
the caps, `cut_frames`, is then remembered and said alike with no change to the store.)

**What else on the caller's thread could change an answer, and does not after this rule.** The composition store
(`MAX_STORED` 512) and `MEASURED`'s 1,024 (`MAX_MEASURED_KEPT`) only decide cost once (1) and (2) hold, because
`compose_now` and `measure_in` are pure functions of what the keys hold: the effect's canonical JSON (numbers written
by `specula_core::json::write_number`, which round-trips, hashed by 64-bit FNV), the params' bits, the exposure's
bits and the asset files' stamp. Two residuals stay and are said: the asset stamp is a file's path, size and time
(`assets_stamp`, `effectus_compose.rs:189-201`), so a texture rewritten with the same size within one step of the
file clock is answered from memory for its old pixels (HANDOFF, "a file's time says less than it seems"; the stamp
by content is owed, F5b below, and is not part of F5); and "the same world" is the published one (`Published::seen`: its effects, palette and exposure), so a call that races the
engine's next publish reads the one before or after it, as any read from a connection thread does, and its answer
says the exposure it used.

**The queue's order (the triage's residual).** Compositions wanted by the world are taken in slot order
(`Library::take_wanted`, `vfx.rs:634-650`), not instances in view first. It changes how long a capture waits, never
what a capture that waited shows: at most `MAX_COMPOSED` (256) distinct compositions are held, at most
`MAX_IN_FLIGHT` (8) at once, the dearest about 17 ms (`effectus_compose.rs:34`), so at most 256 / 8 × 17 ms, about
0.55 s of a quiet machine, stands ahead of a composition in view, against the capture's wait of 10 s
(`CAPTURE_BUILD_WAIT`, `lib.rs:255`). Only a capture whose wait is cut (by the caller's deadline less 2 s,
`capture.rs:373`) can draw fewer instances, and its answer then says how many it did not draw and why
(`capture.rs:802`). Taking in-view first would shorten that wait; it is not needed for this rule and is not part of
its item.

**What an agent reads.** A spawn, set or batch whose components were not all measured gets, beside today's
`effects_checked`, `effects_waiting` and `effects_unmeasured`, the ops themselves: `effects_not_measured` (the op
indices, the first 64 and a count; a batch holds at most 1,000 ops, `bounds.rs:300`), each with why
(`compose_budget`: past the call's 16 compositions; `flash_budget`: past 64 flash checks; `work_budget`: past the
call's units of measuring), and the line: "these were written checked for names, units, ranges and (where composed)
the analytic flash rule only; measure one with vfx_check {entity: ID} after the write, or send it in a call of its
own". A `vfx_check` of an entity gets a fresh budget (`vfx_tools.rs:124`), so the agent can always have any one component measured.

**Alternatives, and why not.** A budget charged by time (milliseconds spent) depends on the machine and its load.
Raising the budgets until no call reaches them leaves a batch of 1,000 distinct effects unbounded on a connection
thread (rule 15). Refusing every component past the budget fails closed but makes a large batch of plain library
spawns impossible; the lead's direction is "not measured, by name", and the agent can measure them.

**Build order of the three items.** F5 first (it waits for nothing), then F3 (after F2 and F3-0, T1), then F4
(T2). **FW** (the flash watch's pattern rule: "The pattern rule, corrected to its source", in "Photosensitivity")
is two items: FW-a is built before F3-0, and so before F3 (F3-0's mends were fitted to the old count); FW-b, owed as
text, follows FW-a and touches none of F3-0, F3, F4 or F5's files. The rules are independent; the code is not: all three edit `crates/specula/src/effectus_compose.rs`, two of
them the same functions, so no two are built at once in separate worktrees. What each touches, by function, so
that the next builder knows what it will meet:

| item | `effectus_compose.rs` | `specula-scintilla/src/pictura.rs` | `specula-effectus/src/tests.rs` | other |
|---|---|---|---|---|
| F5 | `MeasuredStore` (its value), `caller_flash` (order of the estimate and the store), `renamed` (removed), `measured_answer` (called at every read; itself unchanged), `on_caller` (the composition count, 458-468; the note, 515-528), the `tests` module (three tests) | none | none | `vfx_tools.rs` `with_effect_note` read only (the note passes through it whole) |
| F3 (T1) | `caller_flash` (the options: seeds and caps), `CALLER_MEASURE_WORK`, `measured_answer` (the seeds' and caps' words) | per T1 | per T1 | per T1 |
| F4 (T2) | `measured_answer` (`cut_frames`, `cut_blinks`, the warning) | `Measured`, `Thin`, `plans`, `draw_frame`, `run` (the counter reset at each span) | one ignored test | `pictura/tests.rs` (one test); VFX.md line 312 |
| FW-a (before F3-0) | none | `Options::first_seed`; the estimate's texels watched (the hull); the frames counted by the rate | `the_default_explosion_passes_at_the_seeds_it_failed`; the cap-four digest re-taken | `vigil.rs` (the rule, its tests, the window's old ring kept); `flashwatch.rs` (the captures' path). Text reviewed (`rev-fxw/1`), its changes not re-reviewed; waits for `fxw/3` |
| FW-b (after FW-a) | none | none | none | `flash.glsl`, `flash_state.frag`, `flash_cells.frag` and their `.spv`, `render.rs`, `stats.rs` (specula-gpu); `flashwatch.rs` (`from_blocks`, `feed_window`); a GPU test that skips without Vulkan; the window's live checks. Owed as text: its round is written and reviewed before it is coded |

So F3 meets F5's `caller_flash` (estimate first, the store holding `Measured`) and F4 meets F3's `measured_answer`
(its words for seeds and caps), each as merged before it.

**Build item (F5).** `crates/specula/src/effectus_compose.rs`, the functions in F5's row above; the note's shape is
passed through `vfx_tools::with_effect_note` (`vfx_tools.rs:141`) unchanged. The engine crate is built: its tests
are `cargo test -p specula --lib effectus_compose`. Tests, each with the fault that fails it, and how each keeps
clear of the process-wide stores:

**Isolation.** `STORE` and `MEASURED` are statics every test thread in the process shares
(`effectus_compose.rs:87`, `:172`), each with a least-recently-used limit (512, 1,024). No test clears them, and no
test of F5 asserts what they hold. Instead (1) every composition and every effect a test sends is **content no other
test sends**: library entries with an argument value used nowhere else (as
`a_callers_batch_composes_up_to_its_budget_and_says_how_many_wait` does, line 580: `fire` with `radius` 0.0613 +
0.0007 i, so F5's tests take other values, written beside a comment that says so) and project or world effects
under names and with numbers of the test's own, so the test's first send meets none of its keys in either store,
whatever other tests did before; (2) every assertion is on the answers alone (`on_caller`'s note or error, and
`flash_json`), which the rule makes independent of what the stores hold, so another test's inserts or evictions
cannot fail it; (3) what another test can do is evict a key between the test's own sends (it takes 512 other
compositions, or 1,024 other measured checks, in that moment), which would leave the second send meeting fewer of
its keys: the test then still passes, and it is weaker, never flaky. The seeded fault is run with the test alone
(`cargo test -p specula --lib <name>`), where no other test shares the process's stores, so it fails every time.

- `the_same_batch_is_refused_alike_with_the_stores_empty_and_full`: a batch of 20 distinct compositions of the
  test's own, whose op 18 the measured check refuses and the analytic rule passes (a project effect file of the
  test's own, for example the dim pop of `the_measured_check_runs_on_the_callers_thread_at_the_worlds_exposure`,
  refused at exposure 8, under a name of its own; the other 19 are then chosen to pass at that exposure),
  sent first with none of its keys stored; then each of the 20 is sent in a call of its own (so all are composed
  and stored, and the 18th's refusal remembered); then the batch again. The two answers to the batch are
  byte-identical, and op 18 is in `effects_not_measured` with `compose_budget` both times. Seed: today's `stored(..)`
  short cut (the second answer refuses op 18).
- `a_remembered_check_is_charged_its_estimate`: a call of **three** checks of the test's own, `c1`, `c2`, `c3`, whose
  estimates as the check charges them (`pictura::estimate` with the options `caller_flash` uses) satisfy
  `e1 + e2 <= CALLER_MEASURE_WORK < e1 + e2 + e3`, each at most `MAX_WORK` (two can never do it: each estimate is at
  most `MAX_WORK`, 55 M, and the budget is `2 × MAX_WORK`; today each of the three is between 36.7 and 55 M). The
  test asserts that condition first, from the constant, so a change of the estimates or of the budget (F3's) fails
  it there with the numbers rather than passing on a call that no longer reaches the budget. Sent twice: the first
  time `c1` and `c2` are measured (and pass, and are remembered) and `c3` is answered `Unmeasured`; the second time
  `c1` and `c2` are remembered and `c3` is again `Unmeasured`, and the two answers are byte-identical. Seed: the
  early return at line 235 (remembered checks charged nothing: `c3` measured the second time).
- `a_remembered_refusal_names_this_call`: one flashing definition of the test's own checked under the name `a`, then
  `b`: the second message names `b`, and is the message a first check under `b` would give. Seed: the stored words
  returned as stored, with `renamed` (the message keeps `a`).
Waits for: nothing but this text's review.

**Owed, not built here (F5b): the asset stamp by content.** `assets_stamp` (`effectus_compose.rs:189-201`) keys a
remembered check by each asset texture's path, size and modification time. A texture rewritten at the same size
within one step of the file clock (1 to 16 ms here, a second on some file systems) is answered from memory for its
old pixels. The mend is a hash of the file's bytes in the stamp (read on the caller's thread, at a read of each
asset file a check, bounded by the asset size limit), with a test that rewrites a texture at the same size and
sets its time back (as `models::tests::set_time` does): measured again. It is its own row because it costs a read
of every asset texture at every check, which F5 does not weigh.

**What is not promised.** That every component of a large call is measured; that a component answered "not
measured" does not flash (the analytic rule is all that held it, and only the governor, which does not exist yet,
can say that nothing that flashes is shown); and anything of a module's, a game's or a loaded world's writes, which
are never measured (the write policy judges them by the analytic rule alone).

*Status of the three rules: written 2026-12-11 and reviewed as text (`rev-fxt/1`); T2 and T3 rewritten in a second
round (each says so under its heading), T1 and this section's opening apart; nothing built.*

## Effect format

```json
{
  "duration": null,            // seconds of emission; null = forever (loops)
  "emitters": [{
    "name": "flames",
    "rate": 40,                // particles per second (0 with bursts only)
    "bursts": [{"time": 0, "count": 30, "cycles": 1, "interval": 0}],
    "lifetime": [0.5, 0.9],    // seconds, min..max
    "shape": {"kind": "cone", "radius": 0.15, "angle_deg": 15},   // point, sphere, box, disc, cone, line
    "speed": [0.6, 1.2], "direction": [0, 1, 0], "spread_deg": 10,
    "gravity": [0, 0.5, 0], "drag": 1.5,
    "noise": {"strength": 0.4, "frequency": 1.2, "speed": 0.8},
    "size": {"keys": [[0, 0.25], [0.3, 0.35], [1, 0.05]]},          // metres over life
    "size_random": [0.8, 1.2],
    "color": {"keys": [[0, "#ffd27a"], [0.4, "#ff7a1f"], [1, "#c2410c"]]},
    "alpha": {"keys": [[0, 0], [0.1, 1], [1, 0]]},
    "emissive": 3.0,           // HDR multiplier (blooms above 1 after exposure)
    "rotation_deg": [0, 360], "spin_deg": [-90, 90],
    "texture": "flame",        // built-in name, or a PNG under the assets folder
    "flipbook": {"cols": 4, "rows": 4, "fps": 16},  // or "over_life": true
    "blend": "additive",       // additive | alpha; "additive": 0..1 mixes
    "soft": 0.3,               // metres of depth fade (0 = hard)
    "lit": false,
    "stretch": 0,              // sparks: quad stretched along velocity × this (seconds)
    "space": "local",          // local | world (world: particles stay where they were born)
    "inherit_velocity": 0,
    "collide": {"plane": 0, "mode": "kill"},  // or {"ground": true, ...}: the world's ground grid
    "lod": {"start": 25, "end": 70, "min": 0.25}, "priority": 1, "cull_px": 1.5,
    "facing": "camera",        // camera | up (flat in local XZ) | plane (flat in local XY)
    "orbit_deg": 0,            // degrees a second about the local Y (local Z with plane), min..max
    "plane": false,            // the 2D variant: everything kept in the local XY plane
    "wind": 0                  // drift with the world's wind × age × this
    // "beam": {"segments": 16, "jag": 0.25, "branches": 0, "branch_length": 0.3, "reshape": 0, "length": 1}
  }],
  "light": {"color": "#ff7a1f", "intensity": 2, "range": 4.5, "offset": [0, 0.6, 0], "flicker": 0.25}
}
```

Limits (each a structured error): 8 emitters, 16 keys per curve, rates up to 2000/s, lifetimes up to 10 s, bursts up
to 1000 particles, analytic peak per instance ≤ `[vfx] max_per_effect` (a `vfx_check` failure, not a parse error, so
a budget change never makes a saved world unreadable).

## Measured (2026-10-22, Intel RaptorLake-S iGPU, the reference device)

- **Offscreen, 1280x720 HDR frame** (shadows, SSAO, bloom, FXAA; 400 boxes, 600 particles in two materials, 12
  decals; `cargo test --release -p specula-gpu --test effects effects_cost -- --ignored --nocapture`): the
  `particles` pass 0.10-0.14 ms, `decals` 0.14-0.16 ms; on an RTX 4090 Laptop 0.05 ms each. The scene split adds
  nothing measurable to `scene` on the iGPU (its time swings more between runs than with or without decals); on the
  discrete GPU it costs about 0.03 ms.
- **Sepulcra in the window, wave 5 with 12+ enemies** (30-80 particles, 7-10 decals): `particles` 0.02-0.07 ms,
  `decals` 0.04-0.14 ms; the effects' CPU time (evaluation, budget, sort; `vfx_info` `cpu_ms`) 0.1-1.3 ms on that
  shared machine with 9 instances, 150-220 particles. Frame pacing with `--vfx on` and `off` overlaps
  run to run on a shared machine; the order of the runs moved it more than the effects did.
- **Flash watch** (Sepulcra mid-wave, 1280x720 window): on the iGPU `flash` (the half-resolution state) 0.13-0.14 ms,
  `flash_cells` 0.05 ms and `flash_copy` 0.005 ms, about 0.2 ms in all (the first exact version read the final image
  twice and copied its state: 0.83 ms); on the RTX 4090 Laptop 0.02, 0.01-0.02 and 0.01-0.03 ms. The window's
  detector takes 0.15-0.3 ms of CPU a frame; a capture's 2.5-3 ms at 1280x720 (every second pixel), 0.13 ms at
  320x180. A calm Sepulcra wave never trips it (at most 2 flashes in any cell, no pattern flashes); a two-instance
  strobe, an 8-pixel checkerboard inverting and grey bars in the rows the old halving blits missed are all reported
  from the window (`vfx_check.py` part 3c).
- **Determinism:** `scripts/vfx_check.py` (both adapters) shows `world_hash` identical with `--vfx on` and `off`,
  captures byte-identical across fresh engines, and Sepulcra's hashes equal on and off over 40 checkpoints.

## Measured (2026-11-24, the beams, flat particles, orbits, the plane variant and wind)

Captures of 960 × 540 through `sight_frame` (headless release engine, both adapters, `perf_frame` and `vfx_info` read
after each; other engines shared the GPUs, so the passes' times are a shared machine's). Budget: `max_particles`
6000 / 4000 (integrated), `max_work` 160,000 / 100,000, `fill_cap` 3 / 1.5 screens. Every scene is far under all three
and nothing was thinned:

| scene | particles drawn | work units | fill (screens) | `particles` pass, RTX 4090 Laptop / Intel iGPU (ms) | effects CPU (ms) |
|---|---|---|---|---|---|
| jagged beam, 24 segments + 4 branches, and a glow on its path, to a target | 96 | 962 | 0.05 (0.38 close up) | 0.01-0.05 / 0.06-0.14 | 0.04-0.34 |
| a ring flat on the ground (one particle) | 1 | 11 | 0.01-0.04 | 0.005-0.05 / 0.02-0.08 | 0.02-1.2 (first frame of the scene) |
| an orbiting column and an inward gather | 231-330 | 2,543-3,632 | 0.01 | 0.04 / 0.04 | 0.11-0.34 |
| smoke in wind (`lit`, alpha) | 14 | 369 | 0.01 | 0.006-0.05 / 0.03-0.08 | 0.05-0.08 |
| 2D: four fires and three spark fountains, plane variant, around a cutout sprite | 132-134 | 2,603-2,687 | 0.13 | 0.04-0.05 / 0.08-0.09 | 0.19-0.32 |

What the pictures showed (the frames are kept outside the repository): the capsule bolt reads as one even line with no
knots at its joints, even close up; its glow lies under it on the same path; it ends on its target as the target
moves, and is gone while the target is deleted (`vfx_info` says why; the `sight_frame` answer's own `problems` do
not); the ring lies flat (a circle from above, an ellipse on the ground from the side); the 2D fires at and in front
of the sprite draw over it, one behind it is hidden by it, and one behind its edge is cut at the edge; smoke leans
smoothly at wind strengths 0.3 and 0.5 (1.2 and 2 m/s), and at 1.5 (6 m/s) with 8 puffs a second it becomes a row of
separate puffs along the ground: an effect meant for strong wind needs more puffs a second (about the wind's speed
over the puff's size). The two adapters' frames differ only at a few edge pixels (under 0.06% of the pixels by more
than 15 of 255), and the 3D frames are byte-identical across fresh engines. A world's wind is a 4 m/s breeze until
`world_env` says otherwise (strength 1, the foliage's default), so an effect with `"wind": 1` drifts in a new world.

## Measured (2026-11-24, the measured check)

**The check against the engine's own frames.** 150 random effects on each adapter (integrated and discrete GPU,
the same 150 on both, fresh headless engines, the release engine of `61040436`, which draws what the analytic rule
accepts and so also what the measured check refuses; the drawing of particles is the same as now for every key those
effects use), weighted to the dangerous kinds: of the 135 compared, 48 with beams, 39 with saturated red `#ff1010`, 78 with
alpha-blended emitters (dark puffs), and bursts, pulsing alpha and several emitters throughout. Each placed as the check places it (the emitter at the centre;
a beam corner to corner too), captured at 60 a second over the check's windows, each capture's own flash report read
from its packet (a camera nudged per window, so each window has a fresh watch), the effect deleted after. 15 the
older engine's analytic rule refused were skipped; 135 compared on each adapter:

| | integrated | discrete |
|---|---|---|
| both fail | 11 | 11 |
| both pass | 108 | 108 |
| the check stricter (refuses, the watch passes) | 16 | 16 |
| **the check looser (passes, the watch fails)** | **0** | **0** |

The adapters agree on every verdict. Of the 16 stricter, 6 have alpha-blended emitters, which the check also draws
over white (what darkens), and a capture never showed them over anything but the world's dark background. The other
10 are additive only. Drawn again at the watch's own resolution (2-pixel texels, nothing widened): 6 pass there, so
they are refused by the coarse grid alone ("How coarse it may be"); 4 fail there too (4.5% down to 2.8% of the
view), on the ACES curve, which the captured world (a new world: no tone mapping) did not use, or on one of the
check's two seeds, where the engine's instance had a seed of its own. Each stricter effect's file and the probe's
log are kept outside the repository.

**What it refuses that was accepted before.** Every built-in effect, the fidelity stage's three effects and the
saved-world fixture's three instances with their params pass. Of the probe effects of the third pass, the
orbiting column (90 small bright sparks a second, `emissive` 3) is refused: 8 flashes a second over 9.1% of the view
on the check's grid and 5.3% at the watch's own resolution, so a real flash by the watch's measure (moving bright
dots flip texels and whole cells' patterns); at 30 a second it passes. Dimmer (`emissive` 0.6) and larger did not.

**Pictures and frame costs** (2026-11-25; a debug engine of this branch for the pictures, captures of 960 x 540,
both adapters; frames and their list kept outside the repository). Lightning (`bolt2`: 64 segments, `jag` 0.5, six
branches from 10% to 85% of the path, `taper` 0.25, `branch_width` 0.45, `branch_taper` 0, `branch_brightness` 0.5,
`roughness` 0.5, `brightness_end` 0.75, and a glow on the same path at alpha 0.18): from 7.5 m a bright, thin,
tapering, rough channel whose branches leave forward, thin out, dim and end; a row of ten emitters on one target
draws ten different bolts, every one ending on it. Close up (2 m) the path is still a polyline of straight pieces
(64 segments over 6 m are 10 cm each) and the branches are one-pixel lines: there it reads as a wire, not a bolt.
The glow's lumps at the corners are not visible at this glow's alpha (no shader change made). The column and the
gather are told apart from above (tangential streaks round a circle against radial ones). Smoke with
`noise.centred` rises straight in still air; in wind 0.5 both plumes lean smoothly; at 1.5 the plain one breaks into
a row of puffs and the stretched one (`stretch` 0.125, about 1 / rate) stays one band; at 3 the stretched one too
separates into long ovals with gaps.

| scene | particles drawn | work units | fill (screens) | `particles` pass, Intel iGPU / RTX 4090 Laptop (ms) | the measured check of its effect |
|---|---|---|---|---|---|
| one lightning stroke, 7.5 m | 320 | 3,202 | 0.017 | 0.044-0.048 / 0.035-0.060 | 0.65 s |
| one lightning stroke, close | 320 | 3,202 | 0.10 | 0.063-0.082 / 0.038-0.044 | (the same) |
| ten strokes on one target | 3,200 | 32,061-32,512 | 0.11 | 0.24-0.25 / 0.09-0.10 | (the same) |
| orbiting column, 30 a second | 60-90 | 660-991 | 0.004 | 0.023-0.030 / 0.031-0.035 | 0.45 s |
| two smoke plumes in wind 3 | 58-62 | 2,394-2,554 | 0.03 | 0.035-0.092 / 0.042-0.054 | 1.2 s and 1.7 s |
| 2D: twenty fires and spark fountains, a 200 m view | up to 193 | up to 3,670 | 0 | up to 0.019 / 0.065 | 0.32 s and 0.20 s |
| 2D: one fire close, an 8 m view | up to 38 | up to 742 | 0.015 | up to 0.028 / 0.039 | (the same) |

Budgets (integrated / discrete): 4,000 / 6,000 particles, 100,000 / 160,000 work units, a fill of 1.5 / 3 screens:
every scene is far under them. The check's times are this laptop's with all four cores busy (other lanes' builds);
the ring, the gather and the arc took 0.49 s, 0.28 s and 1.9 s.

## Seams for later

- **Flash protect mode (M6, shipping):** the flash watch knows the failing cells; protect mode would dim the
  contributions there (particles and effect lights whose screen boxes overlap them, then the whole image's change if
  that isn't enough) instead of only warning. The seam: `flashwatch::Mode::Protect` and the report's `region`.

- **GPU simulation:** the evaluator's inputs (effect, seed, track, time) are a few hundred bytes per emitter; a
  compute shader can evaluate the same closed form, and a stateful GPU simulation (bounces, attractors) can replace it
  per emitter behind the same `ParticleMaterial` drawing path.
- **Half-resolution particles** (above), **ribbons** (trails as strips instead of particles), **decal receiver
  masks**, decals on the 2D path, and texture atlases for effect textures.
