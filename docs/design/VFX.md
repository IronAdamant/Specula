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
add up to more than 24 s of frames. **The estimate is a closed form at the check's own view, the same at every
seed** (2026-12-11, F2 of the effects lane's triage; built, not reviewed). Frame by frame over the frames the check
draws, at each of its views: the evaluator's work in closed form (each emitter's visits and particles alive then, at
its own cost per particle); the texels drawn, for each emitter alive, as the most particles the evaluator can give at
the engine's thinning of that frame (`pictura::drawn_bound`: a stream's indices over its longest life,
`((to − from)·rate + 3) / stride + 1`, and its bursts' alive cycles, `cycles × count / stride + 1`, by the
power-of-two stride `rarus::stride(keep)` the evaluator steps by; each birth all its particles) times the texels one
particle writes **on the mean** (`particle_texels`: its root-mean-square size and streak at the view's centre depth,
widened to `MIN_TEXELS`, a texel of rounding each way, half again for the particles nearer the eye) times the share of
its texture a particle at its peak alpha writes, plus one, **held to the texels of its emitter's rect on the canvas**
(2026-12-11, a mend of F2: until then held only to the whole canvas); the frame's particles held to the evaluator's
12,000, the emitters whose particles write the most charged first; and the texels watched, the projected reach of every emitter
alive then or the frame before, plus the watch's cells (a window's first frame watches the whole view). Nothing in it
reads a particle, so it is the same value whatever the instance's seed or its emitters' names. Until then it sampled
one instance's own particles ten times a second, and whether a composition was called unverifiable changed with the
seed (twelve fire corners at radius 5 or 0.03, height 3 and size 10 were estimated at 55.2 to 56.2 M at one seed and
under the 55 M ceiling at another).

**Why the clamp by the emitter's rect is sound.** A particle writes only the texels of the canvas whose centres lie
inside its quad, and its quad lies inside its emitter's rect (`pictura::emitter_rect`: the projection of the sphere
about the emitter whose radius is its reach, `Emitter::reach`, which holds the farthest a particle travels, its streak
and its quad's half diagonal at the budget's largest size boost of 1.5, times the instance's scale and its `speed`
and `size` multipliers where above 1; the check places no track and no wind; the whole view when the sphere reaches
the near plane), except that a thin particle widened to `MIN_TEXELS` reaches at most √2/2 of that past its centre. So
one particle is charged at most its emitter's rect grown by one texel each side, and `MIN_TEXELS` more where the
check widens thin particles (half a texel of rounding and the widening), and clipped to the canvas; the texture's
written share is applied before this clamp, never after, since the part of a quad larger than the canvas that is in
view may be all written. **Measured, it moves none of the figures below** (the twenty sets, every corner, the
corners' table and the tests' ratios are the same to the unit): at the emitter's own view the rect is larger than one
particle's mean charge or is the whole canvas, so it binds only where the view's edge cuts an emitter's rect (the
beam's view).

**It is an estimate held by tests, not a proven bound; the run's stop bounds the check's time.** One particle may
write more than its emitter's mean, so the drawn part is not a bound on one frame; only its count of particles is
(`pictura::tests::the_estimates_count_bounds_the_particles_drawn`, frame by frame and emitter by emitter). A check
stops itself once its work passes the ceiling whatever the estimate said, and is answered unverified
(`the_runs_stop_answers_unverified_when_the_estimate_is_short`: an estimate given as one unit, a ceiling at a third of
the work; `a_check_stops_at_the_ceiling_while_it_runs`). Held: every word of the library at its defaults estimates bit
for bit the same at eight seeds (seeds made as a game's instances key them, each emitter's name suffixed:
`the_measured_checks_estimate_is_the_same_at_every_seed`); at those eight seeds every word and the three fire corners
below are never estimated under their work (`the_measured_checks_estimate_is_never_under_the_work_at_eight_seeds`),
and the three corners are verifiable at every seed alike (`the_fire_corners_are_verifiable_at_every_seed`).

| set (at its defaults unless given) | estimate, every seed | work, least to greatest of 8 seeds | estimate over work |
|---|---|---|---|
| fire, brazier | 10.27 M | 0.96 to 1.03 M | 9.96 to 10.72 |
| smoke | 36.10 M | 10.21 to 11.84 M | 3.05 to 3.54 |
| steam | 13.78 M | 2.36 to 2.68 M | 5.14 to 5.84 |
| explosion, blast, boom | 13.90 M | 6.94 to 7.85 M | 1.77 to 2.00 |
| sparks | 6.37 M | 1.67 to 1.91 M | 3.34 to 3.80 |
| welding | 5.13 M | 0.80 to 0.91 M | 5.61 to 6.39 |
| embers | 8.12 M | 1.21 to 1.37 M | 5.91 to 6.73 |
| motes, aura | 7.58 M | 0.83 to 0.95 M | 8.02 to 9.12 |
| trail, ghost_trail | 7.47 M | 1.16 to 1.19 M | 6.25 to 6.45 |
| dust_puff | 8.32 M | 1.62 to 2.04 M | 4.09 to 5.14 |
| impact, hit | 3.51 M | 0.65 to 0.82 M | 4.29 to 5.39 |
| blood_hit | 8.55 M | 0.69 to 0.75 M | 11.37 to 12.48 |
| torch | 9.56 M | 0.79 to 0.83 M | 11.59 to 12.11 |
| campfire | 21.50 M | 4.26 to 5.03 M | 4.27 to 5.04 |
| bonfire | 47.84 M | 15.03 to 16.78 M | 2.85 to 3.18 |
| grenade | 9.93 M | 3.34 to 3.65 M | 2.72 to 2.97 |
| glimmer | 7.51 M | 0.67 to 0.73 M | 10.22 to 11.24 |
| fire {radius 0.03, size 10} | 15.31 M | 5.04 to 5.86 M | 2.61 to 3.04 |
| fire {radius 0.03, height 3, size 10} | 33.01 M | 12.99 to 15.32 M | 2.15 to 2.54 |
| fire {radius 5, height 3, size 10} | 45.39 M | 0.90 to 6.65 M | 6.83 to 50.64 |

Over the twenty sets, the least ratio is 1.77 (explosion) and the greatest 50.64 (the wide fire at a seed whose work
was 0.90 M; 12.48 is the greatest among the words at their defaults). No word is refused at its defaults (bonfire,
47.8 M, is the nearest the ceiling).

**Where the stated factors no longer hold** (the lead's to decide: the factors moved, or the estimate made tighter):
over every corner of the library (1,915 sets, `the_measured_checks_estimate_holds_over_every_corner`, 2026-12-11)
it is never under the work, and estimate over work is 1.23 least, 5.67 median, **67.0 greatest** (smoke at rate 40,
darkness 1, rise 3, spread 0.2, night 1, size 10, intensity 4: 524 M charged to its drawn part for 0.13 M of texels
drawn); where the work is a tenth of the ceiling or more (581 sets) 1.43 least, 3.90 median, 67.0 greatest, against
the stated factor of 10. Over every 37th corner (82 sets, `the_measured_checks_estimate_holds_over_the_library`)
26.7 where the work is under a tenth (smoke laid flat at size 10, its puffs seen edge on and charged face on),
against 20; and a flat quad's drawn part is charged 10.51 times what it writes
(`pictura::tests::a_flat_quad_is_charged_its_own_area`, against 7). The excess is in the drawn part: every particle
is charged face on and at its emitter's peak alpha, while the engine's fill cut weighs each quad by its alpha (why
the faint size-10 smoke is charged so many screens a frame is not traced further). With this estimate and the cap at
3, the corners' table (`every_entry_passes_the_measured_check_or_is_refused_at_every_corner`) refuses 468 of 1,888
corners at spawn, 352 of them `flash_unverified` (fire 144, smoke 128, explosion 32, embers 16, steam 16, sparks 8,
motes 4, trail 4), where it refused 300 with the sampled estimate and the cap at 4 (fx11, 2026-12-10: fire 60, smoke
64 and sparks 4 unverified); which of the two changes moved how many is not measured. The twelve fire corners that
were unverifiable at some seeds and not others are gone; the ten accepted corners that flash at another seed are
the ten fx11 found (the caller measures one seed: F3's).

**A proven bound was measured and is not used.** A bound over every seed from the emitters' declared ranges alone
charges each emitter's most particles (as above) the most texels its largest particle can write: its width the size
curve's top times the largest random size, the instance's size and scale and the plan's size boost; its longest streak
(its fastest speed at its longest life; a beam segment's share of its path) projected longer off the view's axis by up
to the view's widest slope (one plus half the view's diagonal over the focal length, about 2.18); both at the nearest
depth its reach allows (3 m less its reach), widened to `MIN_TEXELS`, rounded as `(len/t + 1.5)(size/t + 1.5)`; a
flat quad face on, by the same slope; the whole view when its reach passes the near plane; the evaluator's 12,000 a
frame charged to the largest first. It refuses seven entries at their defaults (smoke 89 M, explosion 98 M, sparks
147 M, welding 58 M, campfire 130 M, bonfire 258 M, grenade 65 M: 7.5 to 77 times their work, 2,400 times on sparks'
drawn part). Where it is loose, as a starting point for a tighter one: every particle is charged the largest size at
the nearest depth; its reach is spherical, so a puff that rises 3 m counts as if it came 3 m toward the eye; and the
off-axis slope multiplies every streak.

**The drawn part by where the particles are** (derivation, 2026-12-11, the next item of F2; written and probed, not
built, not reviewed). Today's drawn part charges every particle its emitter's mean texels as if it sat at the
emitter's depth, on the view. In the worst corner (smoke at rate 40, darkness 1, rise 3, spread 0.2, night 1, size 10,
intensity 4) the composer gives a disc 1.5 m across throwing puffs up at 7.1 to 11.9 m/s for 7.4 to 10 s under curl
noise of strength 0.95 (its reach 182.7 m): of the particles the evaluator gives, 34% are behind the near plane, 63%
have their quad off the view and 2.9% are in view (the last build's probe). The rule below charges each particle what
its quad can write where the evaluator puts it.

*What one particle can write.* A particle of emitter `k` at a view is fixed by its age `a` and its draws `ξ` (the
evaluator's uniform numbers: life, shape point, direction, speed, size, rotation, spin, orbit, flipbook start, a
direction in the plane variant; and the time of its birth, which the noise's phase reads). The evaluator's formulas
give its position `P(a, ξ)`, velocity, side (the size curve at `a / L` × the size draw × `params.size` × scale × the
plan's size boost), alpha `α = alpha(a / L) × params.alpha` and facing. It writes nothing when `a ≥ L` (dead), when its
depth `3 − P_z` is under the near plane 0.05 m (`Canvas::draw` returns; a flat quad with a corner behind it is the
whole view), when its quad's screen box holds no texel centre of the canvas, or when `α < 1/512`. Otherwise it is charged

`T(a, ξ) = min(C, O × σ(α) + 1)`

where `C` is the number of texel centres in its quad's screen box clipped to the canvas (the box `Canvas::draw` and
`Canvas::draw_flat` take, counted as `Canvas::texels` counts), `O` its own quad's texels with a texel of rounding each
way (`(len/t + 1)(w/t + 1)` for a camera-facing quad of width `w` and drawn length `len` on screen, widened to
`MIN_TEXELS`, `t` the texel's pixels; for a flat quad the projected polygon's area over `t²` plus half its perimeter
over `t` plus one), and `σ(α)` the share of its texture written at alpha `α`: today's share, taken at the particle's
own alpha rounded up to the next of the levels `2^(−l/4)`, `l = 0..36`, where today takes the emitter's peak. The
share is applied inside the min, never to it: the part of a quad on the view may be its opaque middle (as for the
clamp above). **Proved** of one particle: `T = 0` exactly in the four cases named, and `C` is at least what it writes
(every texel it writes is a centre inside its box, on the canvas). **Not proved:** that `O × σ + 1` is at least what it
writes (`σ` is the share of the texture's texels, not of the quad's texel centres that land on them: as today, it is
held by tests).

*(a) A closed form.* The drawn work of a frame is at most `Σ_i T(a_i, ξ_i)` over the particles the evaluator gives; its
expectation over the draws is `Σ_i G_k(a_i)` with `G_k(a) = E_ξ[T(a, ξ) · 1(a < L)]`. Of that, `P(L > a)` is closed
form (a life is uniform between its two ends). The rest is not, in general: `C` and `O` follow from `P` through the
perspective division and the clip by the view's four edges and the near plane, so over the cap of directions, the
speeds, the shape's points and the life the integrand is piecewise rational, its pieces bounded by where a quad's box
crosses an edge; and the curl noise (`noise::curl`) is a fixed function of the instance's seed, not a distribution, so
where an emitter has noise there is no law to integrate. Exact in elementary terms only for an emitter with a point
shape, no spread, noise, orbit or drag, whose quads stay wholly in view; none of the worst sets is one. Two pieces are
closed form and sound, and are what (c) builds on: **zero** over the ages whose support box (below) projects wholly off
the view or lies wholly behind the near plane; and an **upper bound** where the support box lies wholly in view and in
front of the near plane, `P(L > a) × (O at the box's nearest depth and the largest size × σ(peak) + 1)`, which is the
proven bound above restricted to those ages, and as loose. So the estimate takes `G` by quadrature.

*(b) The quadrature.* For each view and each emitter that is not a beam: `A` ages `a_j = l_max × ((j + ½)/A)²` (spaced by their square: why, under its errors below) and `M`
draws `ξ_m`, the first `M` points of the R₁₇ sequence (Roberts' additive recurrence: coordinate `d` of point `m` is
`frac(½ + m × φ^(−d))`, `φ` the root of `x¹⁸ = x + 1`; the seventeenth coordinate is the birth, over the check's
span), the same for every effect, emitter and seed. Each pair is placed by the evaluator's own formulas (one function,
build item 1) for the instance the check places (its own instance seed, `seed_of(1, 0, 0)`, with which the check draws
at every seed: a game's seeds of an effect rename its emitters' streams, which the samples do not read, and the noise
field is keyed by the instance seed alone), at the largest size boost the engine's plans give the emitter over the
check's frames, with the rank's fade weight at 1 (it only lowers alpha), and charged `T`. Then
`Ĝ_k(a_j) = (1/M) Σ_m T(a_j, ξ_m) · 1(a_j < L_m)`. A frame charges each emitter alive, in place of today's count ×
mean: for its stream, `drawn_bound`'s stream count `(((to − from) × r + 3)/s + 1) × per_birth` times the mean of `Ĝ`
over the ages its indices can have, `[local − to, local − from]` (births are uniform over the stream's window; a dead
index is in `Ĝ` as a zero); for each burst, over its alive cycles, `count/s × Ĝ(the cycle's age)` plus one particle at
the cycles' largest `Ĝ`, times `per_birth` (a cycle's age is exact: no averaging). The evaluator's 12,000 a frame and
the order of charging stay as they are; a beam keeps today's charge (its path is placed by the view, not drawn from a
cone). It reads no particle of the check and no stream seed, so it is **the same at every seed by construction**.

Its errors, three. (1) The count is a bound (its `+ 3`, `+ 1` and the stride's rounding): never under the indices
visited, held by `the_estimates_count_bounds_the_particles_drawn`. (2) The quadrature's own, `|Ĝ − G|`: the integrand
jumps where a quad leaves the view, so it behaves as a random sample's, about the spread of `T` over `√M` at each age;
`A × M` of 16 × 32 and 32 × 128 give the same figures to within 6% (the table below: the smoke reads 2.18 and 2.06 at its worst seed, the bonfire 2.19 and 2.12, the library test 16.31 and 16.33). (3) A seed's own
particles about their mean: the drawn work is a sum over the check's distinct particles of what each writes in its
life, within about its coefficient of variation over `√N` of the mean for `N` particles, so a few huge particles (a
fire's sheets) can lie well above it. **Nothing in the drawn part covers (3) by itself**, and the stated factors (10
and 20) bound over-estimates, not under-estimates: what covers it is the count's slack and the other two parts, which
are bounds. Measured: the whole estimate was never under the work at any set tried (the twenty at eight seeds, every corner at seed 0, the ten worst at eight seeds); **the drawn part alone was under what was drawn in 52 of the 1,915 corners** at 16 × 32 with ages evenly spaced (the smoke at spread 0.2 and size 10: 67,612 charged for 129,403 drawn; at rate 40 for 0.1 s, nothing charged for 1,552 drawn), because its puffs are in view only in their first fraction of a second and the evenly spaced ages (0.31 s apart at the first) miss it. **So the ages are spaced by their square**, `a_j = l_max × ((j + ½)/A)²` (the first 0.02 s, the cells growing with age): with it the worst smoke's drawn part is 2.86 times what is drawn and the twenty sets' 1.30 to 11.95 times; that the 52 are all mended by it was not measured (the probe of every corner by it did not run before the hand-back). A second construction would cover (3) seed-free: each draw `ξ_m` followed through the
`A` ages is one particle's whole life (the draws are common to the ages), so the whole-life texels `W_m`, their mean and
their spread are known from the samples, and `N × mean(W) + z × spread(W) × √N` bounds the sum at a stated `z` for
independent particles; it costs nothing more, but is looser where `N` is small and depends on an independence the
hashed draws only approximate. Not recommended unless a test finds the first under.

Its cost: `A × M` samples an emitter and view, each the evaluator's work for one particle (`eval::work_per_particle`,
11 to 179 units) and the clip (counted as 6 units), and per frame a table read an emitter and `A` reads a burst (the
alive cycles' ages fall in the `A` cells of the table, each cell's count of cycles in closed form). **Its ceiling** at
`A × M = 512`: `512 × 8 emitters × 2 views × (179 + 6)` = 1.52 M units, 2.8% of `MAX_WORK`; measured over the twenty sets at 16 × 32, 512 to 3,584 samples and 8.7 k to 85.5 k units, 0.16% (smoke) to 6.8% (impact: 44.0 k of 0.65 M) of the work of their own check; at 32 × 128 the same sets cost up to 54% of it (impact: 352 k), for figures within 6%, so **the estimate takes 16 × 32**. Its time as built is not measured (the probe computed the plans twice and the shares level by level).

*(c) The watched part.* What the check watches is the box of every quad that wrote this frame and the last; a mean
over samples cannot bound a box (one particle at an edge widens it), so the union of the samples' own quads is cheap and
not sound, and is not used. What can be sound is a **support box**: a world box holding every particle of the emitter
aged `0` to `min(local, l_max)`, in closed form: the shape's box, plus the cap's box (on each axis the largest of
`d_i y + ρ_i √(1 − y²)` over `y` in `[cos spread, 1]`, `ρ_i` the axis' part across the direction; every direction for
radial and inward) times the fastest speed times `S₁(a)`, plus gravity times `S₂(a)` (`S₁` and `S₂` the ballistic
factors of `eval::ballistic`, both increasing with age), an orbit as the cylinder about its axis, plus the noise's ball
(2, or 4 when centred, × strength × age × scale), the plane's lift, a sliding or sticking floor, the quad's half
diagonal at the size boost 1.5 and the streak at its fastest; projected as `screen_box` projects (the whole view when
it reaches the near plane), grown by a texel and the widening as `most_texels` grows a rect. It is sound on the grounds
`emitter_rect` is (the noise field's bound; the check places no wind, track or ground; the same doubt about a streak's
mirrored far end), and tighter than the reach's sphere where an emitter throws one way (the watched part over what was watched: the torch 13.10 today against 7.72, the fire 11.55 against 7.48, the motes 8.63 against 6.86, the glimmer 10.65 against 8.47), and looser where it throws every way (a cube about a point projects larger than the sphere it holds: the trail 7.23 against 8.46). **So each emitter is charged the part of the view both hold**, its rect and its support box's, each sound, so their common part is (not measured as such: it is at most the less of the two figures, emitter by emitter). Where the travel
or the noise reaches the eye it is the whole view, as today (the smoke at size 10).

*(d) Flat quads seen edge on.* A sample's flat quad is charged its projected polygon, its four corners as `draw_flat`
projects them, so the slant is in `O` sample by sample (edge on, `O` falls to half the perimeter and one). The flat-quad
test's three quads: 2.06, 2.28 and 1.83 times what they write at 32 × 64 samples, 2.08, 2.29 and 1.83 at 16 × 32 (10.51 today on the first, against the test's 7).

*(e) What stays loose.* The count's slack stays: it is the one part of the drawn charge that is a bound, and it is what
absorbs error (3). The `+ 1` a particle stays (a texture's rounding): among many tiny particles it is most of the drawn
part (welding at rate 1, speed 8, size 0.1, intensity 4: its drawn part charged 453 times what it draws, the whole estimate 9.34 times the work), where the evaluated and watched parts are most of the estimate
anyway. The alpha is the particle's own, rounded up by at most `2^(1/4)` (today's peak alpha was 2.7 to 3.2 times the
drawn particles' mean in the worst smoke); the fade weight stays at 1. The product form `min(C, O) × σ + 1` (the share
applied to the clipped part) is tighter by at most 17% over the twenty sets (the bonfire 2.12 against 1.75 at its worst seed) and by 1% over the library test, and is not sound for a quad whose middle alone is on the view: not
used. The watched part stays loose where the support box reaches the eye.

*Measured* (a probe outside the repository, 2026-12-11, on `18efe9af`: the rule as written, its watched part by the
support box alone, beside the code as it is). Over the twenty sets at eight seeds each, never under the work; with the
quadrature at 16 × 32, its ages evenly spaced (spaced by their square, every figure the same to within 0.06 but the wide
fire's greatest, 22.76; 32 × 128 within the 6% above):

| set (at its defaults unless given) | estimate today | by the rule, 16 × 32 | work, least to greatest of 8 seeds | today over work | the rule over work |
|---|---|---|---|---|---|
| fire, brazier | 10.27 M | 6.67 M | 0.96 to 1.03 M | 9.96 to 10.72 | 6.46 to 6.96 |
| smoke | 36.10 M | 25.84 M | 10.21 to 11.84 M | 3.05 to 3.54 | 2.18 to 2.53 |
| steam | 13.78 M | 13.25 M | 2.36 to 2.68 M | 5.14 to 5.84 | 4.94 to 5.61 |
| explosion, blast, boom | 13.90 M | 10.84 M | 6.94 to 7.85 M | 1.77 to 2.00 | 1.38 to 1.56 |
| sparks | 6.37 M | 5.78 M | 1.67 to 1.91 M | 3.34 to 3.80 | 3.03 to 3.45 |
| welding | 5.13 M | 5.01 M | 0.80 to 0.91 M | 5.61 to 6.39 | 5.49 to 6.24 |
| embers | 8.12 M | 7.07 M | 1.21 to 1.37 M | 5.91 to 6.73 | 5.14 to 5.86 |
| motes, aura | 7.58 M | 6.03 M | 0.83 to 0.95 M | 8.02 to 9.12 | 6.38 to 7.25 |
| trail, ghost_trail | 7.47 M | 8.53 M (its watched part by the support box alone; by the common part at most 7.47 M) | 1.16 to 1.19 M | 6.25 to 6.45 | 7.14 to 7.37 |
| dust_puff | 8.32 M | 7.91 M | 1.62 to 2.04 M | 4.09 to 5.14 | 3.89 to 4.89 |
| impact, hit | 3.51 M | 3.49 M | 0.65 to 0.82 M | 4.29 to 5.39 | 4.26 to 5.35 |
| blood_hit | 8.55 M | 8.52 M | 0.69 to 0.75 M | 11.37 to 12.48 | 11.33 to 12.44 |
| torch | 9.56 M | 5.67 M | 0.79 to 0.83 M | 11.59 to 12.11 | 6.87 to 7.18 |
| campfire | 21.50 M | 17.31 M | 4.26 to 5.03 M | 4.27 to 5.04 | 3.44 to 4.06 |
| bonfire | 47.84 M | 32.86 M | 15.03 to 16.78 M | 2.85 to 3.18 | 1.96 to 2.19 |
| grenade | 9.93 M | 9.01 M | 3.34 to 3.65 M | 2.72 to 2.97 | 2.47 to 2.69 |
| glimmer | 7.51 M | 5.97 M | 0.67 to 0.73 M | 10.22 to 11.24 | 8.12 to 8.94 |
| fire {radius 0.03, size 10} | 15.31 M | 13.96 M | 5.04 to 5.86 M | 2.61 to 3.04 | 2.38 to 2.77 |
| fire {radius 0.03, height 3, size 10} | 33.01 M | 25.92 M | 12.99 to 15.32 M | 2.15 to 2.54 | 1.69 to 2.00 |
| fire {radius 5, height 3, size 10} | 45.39 M | 20.88 M | 0.90 to 6.65 M | 6.83 to 50.64 | 3.14 to 23.29 |

Over the twenty, the least ratio is 1.38 (explosion), and the greatest 23.29 (the wide fire at its seed of least work:
its few large sheets make its work 0.90 M at one seed and 6.65 M at another, error (3) the other way); 12.44 among the
words at their defaults (blood_hit, whose watched part is the whole view by either rect). Every estimate is the same at
eight seeds, bit for bit. With the rule in the code, the two crates' library tests all pass, at 32 × 64 and at 16 × 32
(scintilla 102, effectus 79, exit 0): `a_flat_quad_is_charged_its_own_area` as above, and
`the_measured_checks_estimate_holds_over_the_library` at 16.33 greatest where its limit is 20 (smoke at rate 0.5 laid
flat at size 10, its watched part the whole view: 25.19 M against 1.52 M watched) and 5.33 greatest where the work is a
tenth of the ceiling or more (its limit 10). Over every corner of the library (1,915 sets at seed 0, the rule at 16 × 32 with even ages; `the_measured_checks_estimate_holds_over_every_corner`'s sets): never under the work; estimate over work 1.24 least, 3.26 median, **41.72 greatest** (embers at rate 0.5 for 0.1 s, size 10: at most one particle at a time, there at one seed and not another, its work 0.37 M to 2.65 M by seed: error (3) and the count's `+ 3` charged to a stream that has no particle), where today reads 67.00; where the work is a tenth of the ceiling or more (581 sets) 1.36, 2.32 and 6.62 (today 1.43, 3.90 and 67.00). **So that test still fails under the rule, on its factor of 20 for small work**, by the embers corner alone of the sets seen above 20 (its eight seeds by the rule with square-spaced ages read 6.12 to 43.58). The ten worst corners of today (eight of them the one smoke, by darkness, intensity and plane) at eight seeds: today 66.34 to 69.86, by the rule 3.64 to 3.84, never under. The count of the corners' table refused as unverifiable under the rule was not measured (its run was stopped at the hand-back). With the exact count of the indices the evaluator visits in place of the `+ 3` and `+ 1` (a third variant, probed), the embers read 3.26 to 23.18 and the flat quads 1.63, 1.80 and 1.37, but the library test's once-under smoke is charged 6,588,450 for 6,522,680 drawn: it takes away the only cover error (3) has in the drawn part, and is not recommended.

*The build, in order* (each item one coder's; the figures a test asserts are those above, measured by the probe):

1. **The evaluator places a particle from given draws.** `eval::Draws` (one particle's uniform numbers: life, the
   three of its shape point, the two of its direction, speed, size, rotation, spin, flipbook start, orbit, the plane
   variant's direction) with `Draws::of(id)` (each `unit(id, F_…, 0)`), and `eval::place(inst, emitter, draws, boost,
   age, birth) -> Option<Particle>`: the body of `particle` from its life test to the particle it pushes, the rank's
   fade weight applied by `particle` after. `particle` calls it; no output changes. Tests:
   `a_particle_placed_from_its_draws_is_the_evaluators` (every built-in effect over the check's windows at 60 frames a
   second: every particle equals `place(Draws::of(its id))` with its fade weight applied, bit for bit), and every golden
   hash as it is (`the_check_at_a_cap_of_four_draws_what_it_drew_before` at `18310db19adc964c`). Seeds: `Draws::of`
   reading `F_SIZE` for the speed (both tests fail); `place` without the plane's lift (the first fails).
2. **The support box and the watched part.** `pictura::support_box(inst, emitter, age)`, as (c) gives it, and the
   watched part charging each emitter alive this frame or the last the common part of its rect and its support box's
   rect over ages `0` to `min(local, l_max)`. Tests: `every_particle_lies_in_its_emitters_support_box` (every particle
   of `estimate_corpus(24)` at every frame of the windows, at both views, widened and not: its texel box lies in its
   emitter's support rect grown as `most_texels` grows a rect); `the_watched_part_is_charged_the_common_part` (every
   word at its defaults: the watched estimate at most today's and at least what is watched at seed 0; the torch's at
   most 7.8 times what is watched, today 13.10). Seeds: the noise's ball left out; the cap's bound taken as the axis's
   own component (`d_i`); gravity at age 0 (`S₂(0)`): each fails `every_particle_lies_in_its_emitters_support_box`.
3. **The drawn part by quadrature.** `pictura::charge` (`T`), the R₁₇ draws (`QUADRATURE_AGES` 16,
   `QUADRATURE_DRAWS` 32, the ages spaced by their square), the share by alpha levels, the table of each emitter and view, the stream's and the bursts'
   charges (the bursts' cycles counted by cell in closed form), the engine's plans of each frame computed once and
   read by both passes, a beam on today's charge (`particle_texels` kept for beams alone), and the estimate's
   documentation saying its samples and their units. Tests, kept and to pass unchanged:
   `a_flat_quad_is_charged_its_own_area` (2.08, 2.29, 1.83 against 7), `the_measured_checks_estimate_holds_over_the_library`
   (16.31 against 20; 5.33 against 10), `the_measured_checks_estimate_is_the_same_at_every_seed`,
   `the_measured_checks_estimate_is_never_under_the_work_at_eight_seeds`, `the_estimate_bounds_the_work`,
   `the_fire_corners_are_verifiable_at_every_seed`, `the_estimates_count_bounds_the_particles_drawn`; new:
   `a_particle_behind_the_eye_or_off_the_view_is_charged_nothing` (`charge` is 0 for a particle 0.04 m before the eye,
   one whose box is left of the view, one at alpha under 1/512 and a dead one; and the box's count for one half off the
   view); `the_charge_holds_what_a_particle_writes_by_its_box` (every particle of `estimate_corpus(24)` drawn alone at
   every frame, at both views: `C` at least what it writes); `the_burst_cycles_are_charged_at_their_own_ages` (an
   emitter bursting every 0.5 s whose size grows over its life: a frame's drawn part equals the sum over its cycles of
   the table at each cycle's age, computed apart); `the_worst_smoke_is_charged_where_its_puffs_are` (the smoke at rate 40, darkness 1, rise 3, spread 0.2, night 1, size 10, intensity 4: its drawn part at least what is drawn at eight seeds and at most 4 times it; 2.86 measured by the probe with square-spaced ages);
   `the_estimates_own_cost_is_counted_and_bounded` (samples `16 × 32 × emitters × views` exactly; at most 1.52 M units
   for eight emitters of the costliest kind at both views). Seeds: `charge` without the near plane (the depth taken
   whole: the first new test fails); `C` not clipped to the canvas (`the_worst_smoke_is_charged_where_its_puffs_are`
   fails); the draws made from the emitter's name (`the_measured_checks_estimate_is_the_same_at_every_seed` fails);
   every cycle charged at the first cycle's age (`the_burst_cycles_are_charged_at_their_own_ages` fails).
4. **A finisher:** the long tests once each on the built code (`the_measured_checks_estimate_holds_over_every_corner`,
   `every_entry_passes_the_measured_check_or_is_refused_at_every_corner`), this section's figures and table taken again
   from the built code, `ESTIMATE_FACTOR`'s documentation, the status lines; no factor, limit or test moved.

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
mean luminance and red value (a uniform strobe), and its **pattern**: a frame where at least a quarter of its pixels
transitioned counts one (a checkerboard, stripes or dots inverting, a red/green checker: their means don't move). A
flash is a pair of transitions, an odd one counting as a flash; a cell fails with more than three in the last
second (seven transitions); the frame fails when the cells failing by either kind, general or red, together cover
2.8% of the view (a quarter of 341 × 256 on the 1024 × 768 screen WCAG assumes, scaled to the viewport).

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
| A flash | two transitions; an odd transition counts as one more (rounded up) | WCAG: a pair of opposing changes; BT.1702: "more than three flashes (six changes)"; IRIS: 4 to 6 transitions are 2 to 3 flashes | equal (it was laxer: rounded down, a cell failed only at eight transitions) |
| The count | more than three flashes in the last second, a sliding window of 1 s at every frame | WCAG: no more than three in any one-second period; BT.1702: flashes 334 ms apart at 60 Hz always pass (at most three a second) | equal |
| The area | the share of the view whose cells (32 px) fail, of either kind together, against 25% of 341 × 256 on 1024 × 768 = 2.78% of the view | WCAG: all flashes at the same time together within any 10° field, 0.006 sr, about 25% of a 10° field, 341 × 256 on 1024 × 768 for 15-17 in at 22-26 in; BT.1702: 25% of the whole screen | stricter: summed over the whole view, not one 10° window, and over cells that failed at any time in the last second, not at the same time (it was laxer: general and red were each weighed alone) |
| Red | the red value (R − G − B) × 320 in linear light changing by more than 20 while R / (R + G + B) ≥ 0.8 | WCAG 2.2 note 3 (informative, after ISO 9241-391): one state with R / (R + G + B) ≥ 0.8 and the two differing by more than 0.2 in CIE u′v′; WCAG 2.0's working definition: the engine's | differs (for the lead, below) |
| The pattern of a cell | a frame where a quarter of its pixels made a transition counts one | WCAG: the area of the pixels that flash; a fine balanced pattern (squares under 0.1°) is exempt | differs (for the lead, below) |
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
  pixels) count nowhere, though their sum could pass 2.78% of the view; WCAG counts the pixels. The quarter is what
  keeps a fine balanced pattern, which WCAG exempts, from counting. Particles are large against a 32 px cell, so
  the effects library does not meet it, but a frame's watch can.
Reported in `perf_frame` (`flash`, and an `errors` entry), `vfx_info` and sight packets (`flash`, once a view has a
history), with an event recorded when a failure starts; a minimised window's report goes `stale` and clears. **Warn
only for now;** a *protect* mode that dims what flashes in the failing cells for shipped games is reserved
(`Mode::Protect`) and is an M6 shipping item.

**The watch's limits, honestly:**

- The area is summed over the whole view, not any one 10° field: stricter than WCAG (two small strobes at opposite
  corners can fail together), so expect false positives there, never the reverse.
- Patterns finer than 2 pixels average out in the half-resolution state; captures read every second pixel. The red
  value is taken from each 2x2 block's mean colour, so red and another colour mixed inside one block count as less
  red.
- Red changes are counted as changes of the red value within saturated red; a change of hue that never reaches
  saturated red isn't a red flash.
- State changes that agents or game code make every tick (a `world_set` loop toggling a light or a material) are seen
  only by the watch, on the final image; no per-effect check can know them.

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
