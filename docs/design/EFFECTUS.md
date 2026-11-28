# Design: the library of effects (`specula-effectus`, `specula-elementa`)

Status: **designed; Elementa's pure crate built (stage 5, below), the rest not built** (lane `m6-effectus`, 2026-11-24). Nothing in this note exists yet
except where it says "I read" or "exists". Foundations F1 (an agent finds and changes an effect by
name and numbers, in a batch, bounded), F2 (behaviour is simulation and holds its rules; looks are
reproducible), F3 (the Intel iGPU is the reference; every cost known before spawning), F5 (every
entry reachable through the protocol and as files a human can edit) and F6 (the same entry in 2D
and 3D, no keyboard, no desktop assumed).

The owner, 2026-11-21: "Are there plans to set up SFX library, like lightning, fire, explosions,
fire spread, laser, freeze, wind, etc?", then "Add it in the plan. This will be part of M6. any
part of the system." On 2026-11-24: "sfx meaning like lightning, fire, and all that". About the
libraries in general: "to help you and other AI agents build stuff and reuse, not just completely
re-create. Think of it like a base template".

## The names, and why two

- **Effectus** (Latin: an effect; what is brought about, a performance) is the **library**: the
  table of named effects, each a generator from a few numbers to everything the effect needs
  (particles, a flash and its light, a decal, a sound, and where it has one a behaviour), the
  catalogue an agent searches, and what each costs before it is spawned. It is presentation data,
  pure and deterministic, and decides nothing in the simulation.
- **Elementa** (Latin: the elements; first principles) is the **behaviour**: fire that spreads,
  cold that freezes, water that wets and quenches, wind that pushes, a strike that conducts. It is
  simulation, with every determinism rule, its own saved state and its own hash.

Two crates because the line between them is the line F2 draws: what changes the world over time
is simulation, what is drawn and heard is not (DETERMINISM.md, "What is deterministic and what
isn't"). One name still offers both: `fire` with `spread: true` is the look from Effectus and the
spreading from Elementa (below, "Cosmetic and behaviour").

**A clash of words to keep clear.** Lex already has a kind called `effect`: a gameplay status in
the manner of Unreal's Gameplay Ability System (slow, poison: LEX.md, table of kinds, line 111;
I read it there). The library never calls itself "effects" where Lex is in play: its tools are
`effectus_*`, its file kind is `effectus`, and a frozen *creature* is a Lex or module status that
Elementa's events let the rules apply, not something Elementa decides (below).

## What exists, read for this design

- **Scintilla** (`crates/specula-scintilla`, docs/design/VFX.md; I read `lib.rs`, `effect.rs`,
  `component.rs`, `library.rs`, `check.rs`, `textures.rs`, the `Particle` and `Instance` types in
  `eval.rs`, and VFX.md whole). Effects as JSON: up to 8 emitters (rate and bursts, lifetime,
  spawn shape point, sphere, box, disc, cone or line, direction along a vector or radial,
  gravity, linear drag, curl noise, size, colour and alpha curves, flipbooks, additive to alpha
  blend, soft edges, lit, `stretch` along velocity, local or world space, collision with a plane
  or the ground grid), and one point light (colour, intensity, range up to 100 m, flicker, a
  `duration` that makes it a flash). **Particles are a closed-form function of time** (no state,
  nothing saved, captures repeat). Analytic summaries exist: `Effect::peak`, `Effect::reach`,
  `Emitter::fill_area`, `eval::work_per_particle`. `check::check` gives `peak_particles`,
  `overdraw`, `reach`, `visible`, `blowout`, `trail_track`, `flash_rate`, `flash_unchecked` and,
  with a palette, `palette`. `flash::flash` refuses at parse time any effect that flashes more
  than 3 times a second at the 3 m reference view. The component `vfx: {effect, params, start}`
  has a **fixed set of params** (rate, size, speed, alpha, intensity, tint, light, seed); a
  `decal` component has `life`, `fade_in`, `fade_out` and `start`. Eight built-in effects
  (`fire`, `embers`, `smoke`, `motes`, `trail`, `dust_puff`, `impact`, `sparks`), seven built-in
  particle textures (`soft`, `spark`, `smoke`, `flame`, `ring`, `rune`, `dust`) and five decal
  textures (`scorch`, `rune_circle`, `cracks`, `cracks_normal`, `soft`), all procedural.
- **Drawing** (`crates/specula-gpu/shaders/particle.vert`, read): every particle of every effect
  is **one instanced draw**; a particle is a camera-facing quad, or a quad **stretched along any
  world vector** `r.c.xyz` (its length on screen plus `size`), which is what makes beams possible
  without a new draw path (below). Decals are one or two instanced draws, **3D only** (VFX.md,
  "Seams for later": "decals on the 2D path" is not built).
- **The engine side** (`crates/specula/src/vfx.rs`, `vfx_tools.rs`, read in part): the library
  resolves a name to a built-in or a world effect under `/vfx` (written by `vfx_set`, under
  `Rule::Vfx` of the write policy); instances come **only from entities' `vfx` components**; the
  `[vfx]` budgets of `perf.toml` (`max_particles` 4,000 on an integrated GPU, `max_work`,
  `max_emitters`, `max_decals`, `fill_cap` 1.5 screens integrated, `lights` 4 of the frame's 16).
  Tools: `vfx_get`, `vfx_set`, `vfx_preview`, `vfx_check`, `vfx_info`. `View` has an `ortho`
  case, so particles already draw under a 2D game's orthographic camera.
- **2D** (`crates/specula/src/two_d.rs`, `crates/specula-gpu/src/sprite.rs`, read): 2D lives in
  the XY plane, y up, seen down −Z. Sprites draw inside the scene pass; **cutout sprites write
  depth, blended ones do not**; sprites are unlit unless `lit`. Particles draw after the scene,
  with their own depth test against the scene's depth.
- **Sound** (docs/design/AUDIO.md, `crates/specula/src/module_sounds.rs`, `logic/handler.rs`,
  read): sounds are JSON recipes (`games/sepulcra/assets/sounds/obelisk_zap.json` is a typical
  one: layers of oscillators and noise, envelopes, filters, a `loudness` in LUFS, `vary` ranges);
  a module asks with `Cx::sound(name, at, gain)`, which the module host queues as a cue
  (**presentation only**, outside the hash); renders run off the engine thread and are cached;
  a sound rendered more than 500 ms late is skipped. `audio_preview` measures LUFS and peaks.
- **Wind** (docs/design/FOLIAGE.md, read): `world_env {wind: {direction, strength 0..4,
  frequency, gust, ...}}`, deterministic in simulation time, used only by shaders to sway
  foliage. Nothing in the simulation reads it today.
- **Light** (docs/design/LIGHT.md, read in part): no quality preset; the engine measures.
  Bloom exists (an emissive above 1 blooms). I found **no volumetric pass, no screen-space
  distortion or heat haze, and no refraction outside water** (`grep` for refract, distort,
  volumetric over `crates/specula-gpu`: only `shaders/water.frag`). World fog exists
  (`FogSettings`: density, height falloff, sun scatter).
- **Simulation order** (`crates/specula/src/lib.rs`, `advance_clock_ticks`, read): each tick runs
  the game, the modules, the game after modules, live Lex, timelines, navigation, physics, then
  tells the modules what physics saw (heard next tick), then records effects' tracks
  (read-only), then hashes. **Saves** (docs/design/SAVES.md, read) have one section per system
  (`physics`, `logic`, `nav`, `lex_live`, `sounds`), each versioned.
- **Modules** (`crates/specula-sdk/src/module.rs`, `crates/specula/src/logic/handler.rs`, read):
  every SDK call is a request with an `op` on one channel (`ask`); the engine answers a list of
  ops and refuses an unknown one with "is the module's SDK newer than the engine?". **A new op
  is not a change of the ABI**: `sound` was added that way.
- **The pattern to follow** (docs/design/FORMAE.md, `crates/specula-formae/src/table.rs`, read):
  an entry is a row with a name, family, one line, parameters (name, words, unit, default, min,
  max, integer), aliases; `nearest` by edit distance; `formae_list` answers every name by family
  in under 3 KB; `formae_get` one entry under 3 KB with snippets to paste; counts exact before
  building; a test runs over the whole table so a new entry is tested by being there; a test
  holds the document's table to the crate's.
- **How Sepulcra made its effects** (`games/sepulcra-app/src/scene_vfx.rs`,
  `games/sepulcra/assets/recipes/brazier_fire.json`, read): each effect by hand for that game:
  transient entities with `vfx` and `decal` components, a list of one-shots the game deletes
  when their time is up (at most 64), sounds played separately by name, colours from STYLE.md
  passed as tints. The palette in `games/sepulcra/assets/style.json` already names its fire
  colours `fire_core`, `fire_flame`, `fire_ember`, which is the convention this design takes up.

## What an entry is

An entry is **a name, changed by numbers**: one row of a table in `specula-effectus`, as a form
is in `specula-formae`.

| Field | What it is |
|---|---|
| `name` | snake_case, unique over names and aliases (`explosion`) |
| `family` | what it is listed with (`fire`, `explosion`, `lightning`, ...) |
| `about` | one line |
| `args` | each with `name`, a few words, `unit` (`m`, `s`, `m/s`, `deg`, `count`, `ratio`, `hz`, `db`, `colour`, `bool`), `default`, `min`, `max`, `integer` |
| `roles` | the colours it is drawn in, by role (`core`, `flame`, `ember`, `smoke`), each with a default sRGB colour (below, "The look is the project's") |
| `aliases` | other words, perhaps with numbers set (`torch` is `fire` with `size: 0.15`; `bonfire` with `size: 1.6`; `boom` is `explosion`) |
| `kind` | `loop` (plays until removed: a torch), `oneshot` (ends by itself: a blast), `beam` (from here to a target: a laser) |
| `parts` | which parts it can make: particles, light, decal, sound, behaviour |
| `behaviour` | `none`, or which Elementa behaviour it can start and the args that start it (`spread`) |
| `compose(args) -> Composite` | the generator |

`Composite` is everything one play of the entry needs, all of it data the engine already takes:

- `effect`: a Scintilla `Effect` (particles and the light), validated by `Effect::parse` like any;
- `decal`: an optional `DecalSpec` with its `life` and fades (a scorch, frost, a splat);
- `sound`: an optional sound recipe (JSON, the format `specula-audio` reads), generated from the
  args (a larger explosion is lower and longer), or the name of the project's own recipe;
- `shake`: an optional number, metres of camera shake it would suggest, **data only**: the
  camera is the game's, so the engine never moves it (a game may read it);
- `behaviour`: an optional Elementa start (`ignite {radius, heat}`, `chill`, `wet`, `blast`,
  `strike`, `wind_zone`), only when the caller asked for one (below).

**Counted before it is built.** `cost(args)` answers, without composing the frames: the peak of
live particles (`Effect::peak` × rate), the CPU work units at that peak (`work_per_particle`),
the fill at the reference view (`fill_area`, as `vfx_check` does), lights (0 or 1), decals (0 to
2), **draw calls added: 0** for particles (they join the one instanced draw) and at most one
decal batch, the sound's length and its render cost, the flash rate and the flash energy of its
onset (for the governor, below), and for a behaviour its bounds (cells, work per tick). The
same numbers come from the composed effect, and a test holds them equal.

**Every entry is deterministic**: the same args give the same bytes on every machine; the crate
uses only `+ − × ÷`, `sqrt` and `dmath`, and carries the determinism `clippy.toml` (it is listed
under `SIMULATION` in `crates/specula/tests/determinism_lints.rs`, as `specula-formae` and
`specula-scintilla` are: the safe side, since it is pure).

**The eight built-ins become entries.** `fire`, `embers`, `smoke`, `motes`, `trail`, `dust_puff`,
`impact` and `sparks` are entries of the table whose composition **at default args is byte for
byte the effect `library.rs` holds now**, held by a test. So Sepulcra, every saved world and
`vfx_check.py`'s hashes see nothing change, and the old names gain args.

## The first table

Common to every entry (not repeated in the rows): `size` (a multiplier on its natural size,
ratio 1, 0.1..10; the rows give the natural size), `intensity` (ratio 1, 0..4: emissive and the
light), `seed` (count 0, 0..2^32−1), `sound` (bool, true), `volume` (db 0, −40..6), `light`
(bool, true), one colour per role, and `plane` (bool, false: the 2D variant, below). Loops take
`duration` (s, none = until removed, 0.1..3600).

Parts: **P** particles, **L** light, **D** decal, **S** sound, **B** behaviour it can start.
"Needs" names the Scintilla changes of the build plan (E1 to E8, below) an entry waits for; an
entry with no need can be built on Scintilla as it is.

| Family | Entry (aliases) | Kind | Its own args (unit default, range) | Parts | Behaviour | Needs |
|---|---|---|---|---|---|---|
| fire | `fire` (torch, campfire, bonfire, brazier) | loop | `radius` m 0.16 (0.03..5), `height` ratio 1 (0.3..3), `smoke` ratio 0 (0..1), `embers` ratio 0.3 (0..1), `flicker` ratio 0.22 (0..0.6) | P L S | ignite (`spread`) | none |
| fire | `burning` | loop | `extent` m [1,1,1] (0.1..20 each), `fuel` ratio 1 (0..1: how fierce) | P L S | (drawn by Elementa for a burning thing) | none |
| fire | `fireball` | loop | `radius` m 0.3 (0.05..3), `trail` s 0.6 (0..2) | P L S | ignite on `impact` | none |
| fire | `candle` | loop | `height` m 0.03 (0.01..0.2) | P L | none | none |
| fire | `embers` | loop | `rate` /s 5 (0.5..60), `rise` m/s 0.8 (0..4) | P | none | none |
| explosion | `explosion` (blast, boom, grenade) | oneshot | `radius` m 2 (0.2..30), `smoke` ratio 0.6 (0..1), `debris` count 24 (0..200), `fireball` ratio 1 (0..1), `shockwave` bool true, `scorch` bool true | P L D S | `blast` (push, heat, event) | E2 for the ground ring |
| explosion | `firework` | oneshot | `radius` m 6 (1..30), `stars` count 80 (10..300), `trail` s 0.8 (0..2) | P L S | none | none |
| explosion | `energy_burst` (magic_burst) | oneshot | `radius` m 1.5 (0.2..10) | P L S | none | E2 |
| smoke | `smoke` | loop | `rate` /s 4 (0.5..40), `darkness` ratio 0.5 (0..1), `rise` m/s 0.4 (0..3), `spread` m 1.5 (0.2..10) | P | none | E8 for wind drift |
| smoke | `smoke_puff` | oneshot | `radius` m 0.6 (0.1..5) | P | none | none |
| smoke | `steam` | loop | `rate` /s 6 (0.5..40) | P S | none | none |
| smoke | `smoke_column` | loop | `height` m 12 (3..60) | P | none | E8 |
| lightning | `lightning` (thunder, strike) | oneshot | `from_height` m 30 (5..300), `branches` count 3 (0..8), `strikes` count 2 (1..3), `jag` ratio 0.25 (0..0.6), `thunder` bool true | P L D S | `strike` (conducts, ignites) | E1, E4 |
| lightning | `arc` (zap, electric) | beam | `jag` ratio 0.3 (0..0.6), `reshape` hz 12 (1..30), `width` m 0.03 (0.005..0.3) | P L S | `strike` per contact, optional | E1, E4 |
| lightning | `spark_shower` | oneshot | `count` count 40 (5..200), `speed` m/s 3 (0.5..12) | P S | none | none |
| beam | `laser` | beam | `width` m 0.02 (0.002..0.5), `glow` ratio 1 (0..3), `impact` bool true, `hum` bool true | P L S | heat at the end, optional | E1, E4 |
| beam | `bolt` (blaster, tracer) | loop (a projectile) | `length` m 0.8 (0.1..5), `width` m 0.04 (0.005..0.3) | P L S | none | E1 |
| cold | `frost` | loop | `extent` m [1,0.2,1] (0.1..20 each), `glints` ratio 0.5 (0..1) | P D | `chill` | E5 |
| cold | `freeze_burst` (ice_blast) | oneshot | `radius` m 1.5 (0.2..10), `shards` count 30 (0..200), `mist` ratio 0.6 (0..1) | P L D S | `chill` | E5 |
| cold | `ice_shards` | oneshot | `count` count 20 (1..200) | P S | none | E5 |
| cold | `breath` (cold_breath) | oneshot | `length` m 0.6 (0.1..3) | P | none | none |
| wind | `wind_gust` | oneshot | `direction` deg 0 (0..360), `length` m 8 (1..50), `streaks` count 30 (0..200), `debris` bool true | P S | `push` (a gust) | none |
| wind | `whirlwind` (dust_devil, vortex) | loop | `radius` m 1.5 (0.3..10), `height` m 5 (1..30), `turn` hz 0.8 (0.1..3) | P S | `wind_zone` (swirl) | E3 |
| wind | `leaves` | loop | `rate` /s 3 (0.2..30), `area` m 10 (1..50) | P | none | E5, E8 |
| sparks | `sparks` (welding) | loop | `rate` /s 18 (1..200), `speed` m/s 3 (0.5..12) | P | none | none |
| sparks | `metal_hit` | oneshot | `count` count 20 (1..150) | P L S | none | none |
| weather | `rain` (drizzle, downpour) | loop | `rate` ratio 1 (0.1..4), `area` m 20 (5..60), `angle` deg 0 (−45..45), `splashes` bool true | P S | `wet` over its area | E8 |
| weather | `snow` (snowfall, blizzard) | loop | `rate` ratio 1 (0.1..4), `area` m 20 (5..60), `drift` m/s 0.5 (0..10) | P S | `chill` over its area, optional | E8 |
| water | `splash` | oneshot | `radius` m 0.5 (0.05..5), `ripple` bool true | P D S | `wet` | E2 |
| water | `drips` | loop | `rate` /s 2 (0.1..20), `height` m 2 (0.2..20) | P S | none | none |
| water | `mist` (spray, waterfall_mist) | loop | `extent` m [2,1,2] (0.2..30 each) | P | none | none |
| dust | `dust_puff` | oneshot | `radius` m 0.35 (0.05..5) | P | none | none |
| dust | `dust_cloud` | oneshot | `radius` m 3 (0.5..20) | P S | none | none |
| dust | `debris` (rubble) | oneshot | `count` count 20 (1..150), `chunk` m 0.08 (0.01..0.5) | P S | none | E5 |
| dust | `footstep` | oneshot | `ground` ratio 0 (0 dust .. 1 snow) | P S | none | none |
| magic | `motes` (aura, glimmer) | loop | `radius` m 0.55 (0.1..5), `rate` /s 7 (0.5..60) | P | none | none |
| magic | `portal` | loop | `radius` m 1 (0.2..6), `turn` hz 0.4 (0.05..2) | P L S | none | E2, E3 |
| magic | `charge_up` | oneshot | `radius` m 1 (0.2..5), `time` s 1 (0.2..5) | P L S | none | E3 |
| magic | `teleport` | oneshot | `height` m 2 (0.5..5) | P L S | none | E2 |
| impact | `impact` (hit) | oneshot | `radius` m 0.3 (0.05..3) | P L S | none | none |
| impact | `bullet_hit` | oneshot | `surface` ratio 0 (0 stone, 0.33 metal, 0.66 wood, 1 dirt) | P D S | none | E5 |
| impact | `blood_hit` | oneshot | `amount` ratio 0.5 (0..1), `splat` bool true | P D S | none | E5 |
| impact | `slash` (swipe) | oneshot | `arc` deg 120 (20..300), `radius` m 1 (0.2..4) | P S | none | E5 |
| heal | `heal` | oneshot | `height` m 1.8 (0.3..5) | P L S | none | none |
| heal | `buff` (power_up, level_up) | oneshot | `radius` m 0.8 (0.2..4) | P L S | none | E2 |
| heal | `shield` (bubble, barrier) | loop | `radius` m 1.2 (0.2..8) | P L S | none | E5 |
| heal | `poison` (toxic) | loop | `rate` /s 4 (0.5..30) | P | none | none |
| trail | `trail` (ghost_trail) | loop | `width` m 0.4 (0.05..3), `life` s 1 (0.2..4) | P | none | none |
| trail | `projectile_trail` | loop | `width` m 0.08 (0.01..1), `life` s 0.5 (0.1..3) | P | none | none |
| ambient | `fireflies` | loop | `area` m 6 (1..40), `count` count 20 (1..200) | P L | none | none |
| ambient | `pickup_sparkle` (sparkle, coin) | oneshot | `count` count 16 (1..100) | P S | none | none |

That is 51 entries in 16 families, 18 of them buildable on Scintilla as it is. Every entry is
cosmetic unless its caller asks for its behaviour; the behaviours are seven: `ignite`, `chill`,
`wet`, `blast`, `strike`, `push`, `wind_zone` (Elementa, below).

**Left out, and why:**

- **Fluids** (pouring water, lava flows, blood pools spreading): no fluid simulation in the
  engine, and none planned in M6. A splash, drips and mist are particles; a pool is a decal.
- **Volumetric smoke, clouds, god rays and fog banks that light passes through:** the renderer has
  no volumetric pass (I found none). Smoke is lit camera-facing particles; a "fog bank" made of
  many large soft particles costs fill the iGPU does not have, so it is not offered; world fog is
  `world_env`'s.
- **Heat haze, shock distortion, refraction:** no screen-space distortion pass exists. A
  shockwave is a ring (E2), not a ripple of the image behind it.
- **Mesh effects** (a dome of energy as a mesh, a tornado as a mesh): Effectus composes what
  Scintilla draws. A `shield` is a camera-facing bubble texture, which reads as a sphere from
  every side; a mesh dome is a model recipe's work.
- **Destruction and fracture:** physics and models (part 5's libraries). `debris` is cosmetic
  chunks that die on the ground.
- **Ribbons** (continuous strips for sword trails): the drawing path has none (VFX.md, seams).
  `slash` is a crescent texture, trails are particles, beams are stretched segments (E1).
- **Gore:** no dismemberment, no gibs. `blood_hit` is droplets and a splat whose colour is an arg
  (green for a beetle, ink for a squid); whether it ships at all is a question for the owner
  (below).
- **Screen effects** (a white-out flash of the whole screen, a camera shake): the frame's image
  and the camera belong to the game. An entry's `shake` is data a game may use; a full-screen
  flash is never offered (photosensitivity, and the game's UI owns the screen).
- **Nuclear-size explosions, forest-wide fire as one effect:** past the budgets of the reference
  device. A large fire is many burning things drawn by Elementa within the budget, nearest first.

## Cosmetic and behaviour: designed apart, offered under one name

**The line.** Anything an entry draws or plays is cosmetic: it is never hashed, never written
back, and the same world at the same time draws it the same (VFX.md, "Cosmetic, yet
reproducible"). Anything that changes over time and that the rules can see (a thing burning, a
thing burnt out, a frozen pond, a body pushed) is behaviour: Elementa's state, in the simulation.
**An entry never starts a behaviour unless asked**: `fire` draws flames; `fire` with
`spread: true` (or a module's `ignite`) also starts heat in Elementa. A designer who wants a
pretty brazier never meets the simulation; one who wants a burning forest asks for it by one arg.

**Elementa's model: one temperature, fuel, wetness, and two impulses.** Rather than a system per
element, Elementa keeps for each thing it tracks (a **node**):

| State | Unit | What moves it |
|---|---|---|
| `heat` | ratio, −1 (frozen solid) .. 0 (ambient) .. 1 (white hot) | burning, a blast, a strike, a laser (up); cold, wet, time back towards 0 |
| `fuel` | s of burning left | burning (down) |
| `wet` | ratio 0..1 | rain, a splash, water near (up); heat and time (down) |
| `phase` | `intact`, `burning`, `burnt`, `frozen` | crossing a material's thresholds |
| `since` | tick | when the phase began (for the look and for events) |

So **fire and freezing are one field** (heat above a material's `ignite` with fuel left burns;
below its `freeze` it freezes, for materials that can), fire melts ice and cold puts fire out
without a rule written twice. Two impulses act once rather than over time: a **blast** (heat in a
radius and a push to bodies) and a **strike** (lightning: heat at a point, carried through
conducting nodes). **Wind** is a vector field: the world's wind (`world_env.wind`, read from the
world, so world data, journaled and hashed) and wind zones (entities with an `element` component
of kind `wind`).

**What it reads from the world, and how a project says so.** A project's `elements.json` (a new
project file kind, validated on write, as `sounds/*.json` are) names its materials and which
things are made of them:

```json
{
  "elements": 1,
  "materials": {
    "wood":  {"ignite": 0.35, "burn_s": 40, "heat_out": 0.6, "conducts": false},
    "grass": {"ignite": 0.2,  "burn_s": 6,  "heat_out": 0.4},
    "water": {"freeze": -0.5, "quench": 1.0},
    "metal": {"conducts": true}
  },
  "tags": {"tree": "wood", "crate": "wood", "pond": "water", "fence_iron": "metal"},
  "cell_m": 0.5, "spread_hz": 10,
  "limits": {"nodes": 4096, "burning": 512, "work": 262144}
}
```

Built-in materials (wood, grass, cloth, oil, flesh, stone, metal, water, ice, snow) need no
listing; a project overrides any number. A thing joins Elementa by a tag the file maps, or by an
`element` component on the entity (`"element": "wood"`, or `{"material": "wood", "fuel_s": 90}`),
both world data. Its node's position and size are its entity's world bounds, refreshed from the
world's change feed (only entities that moved), never by walking the world each tick (rule 15).
A thing with no material is not there for Elementa: stone walls stop fire by not being fuel.

**Spreading** runs `spread_hz` times a second (10 by default, a whole number of ticks): each
burning node gives heat to nodes within its reach (its size plus `cell_m`), falling off with
distance, more downwind (the wind's component along the gap) and upward (+Y, the same in 2D and
3D); wetness takes heat first. Neighbours come from a grid of cells (`BTreeMap` keyed by cell,
nodes in id order). Ignition is a threshold, not a dice roll; where chance is wanted (an ember
jumping a gap), it comes from Elementa's own seeded stream, one draw per (node, step) in id
order. All arithmetic in `f32` with `dmath`; containers ordered; the crate carries the
determinism lints.

**Bounded, and said before it runs.** `elements.json` limits: nodes tracked (4,096 by default,
16,384 at most; past it the newest by id are left out and the count is reported), nodes burning
at once (512 by default; a node that would ignite past it waits: as built, the longest
waiting catch first, below), work per step
(32,768 neighbour checks by default in the note; as built 262,144 units, a cell lookup costing
its two binary searches; a step that would pass it is cut at a node boundary in id
order and the rest carried to the next step: still deterministic, and reported as `deferred`;
as built, a cut query resumes where it stopped and heat the budget could not give is not
given: with the same nodes burning a node then catches no sooner, but over a whole fire the
limit can change what catches; below, "What a limit may change").
Each limit is checked when the file is written, with the worst case it allows (nodes ×
neighbours), and `elementa_check` answers the cost of a scenario before it is run (below).

**State, save and hash.** Elementa's state (nodes, phases, fuel, heat, wet, since, its stream,
its step counter) is a save section `elementa` with its own version, its own subsystem hash in
the save header, and is part of the tick hash. A load restores it whole and the run goes on bit
for bit (a test saves at tick T, loads, and compares hashes at T + 600 with an unbroken run).

**Where it runs.** After physics in each tick (it reads where things ended up) and before the
tick hash; what it has to tell the rules is heard at the next tick, as physics' events are
(`tell_modules_of_physics` is the model).

**What it writes.** In the first stages, **nothing in the world**: its state is its own, and the
world changes only by what the rules do with its events. Two things act outside its state:
pushes to dynamic bodies (a blast, a gust, a wind zone), through the physics bridge as
`Cx::push` already does; and, in a later stage and only if the lead or owner wants it, an
opt-in `on_burnt: "delete" | "keep"` per material, which would be a named exemption of the
write policy (`Exempt::Elementa`, a row in the regression table: AGENTS rule 13). I would rather
leave destruction to the rules (question 1, below).

**How rules hear it.** Events to modules, at the next tick: `element.ignited {id, at}`,
`element.burnt {id}`, `element.extinguished {id, by}`, `element.frozen {id}`,
`element.thawed {id}`, `element.shocked {id, amount}`, `element.blast {id, distance, push}`
(at most 64 named per event kind a tick, the rest counted). A module asks a node's state with a
new request op `element` (`Cx::element(id)`), and starts behaviour with ops `ignite`, `chill`,
`wet`, `blast`, `strike` (`Cx::ignite(at, radius, heat)` and so on), each inside its tick, as
`Cx::push` is. **What a frozen or burning creature does is the rules' decision**: Elementa tells
them it is in a `frozen` cell; a Lex `effect` such as `slow` or a module's own status does the
rest.

## Elementa as built (stage 5, the pure crate)

Built in `crates/specula-elementa` (lane `m6-elementa`, 2026-11-24): std and `specula-core`
only, `[lints] workspace = true`, the determinism `clippy.toml`, listed under `SIMULATION`.
Nothing of the engine calls it yet (stage 6). What the note above left open, decided here:

**Changed from the note, and why.**

- **`cell_m` and `reach_m` are two numbers.** The note's "reach is its size plus `cell_m`" gave
  one number two jobs. `cell_m` (default 2 m, 0.25..64) is the neighbour grid's cell;
  `reach_m` (default 0.5 m, 0..`cell_m`) is the gap between two things' boxes that heat
  crosses. Holding the reach within one cell is what keeps a query inside its cells (below).
- **Nodes: 32,768 at most**, not 16,384 (the default stays 4,096): the forest this stage was
  asked to hold is 20,000 nodes. The worst case at 32,768 is said before a run (below).
- **Past the node limit**, `add` refuses the node with the limit's number (`limit`, `max`,
  `asked`) and `add_many` keeps the lowest ids of the batch and reports how many were left
  out. Both count into `refused`, which is saved and shown.
- **Acts in stage 5: `ignite`, `chill`, `wet`**, on a node or a sphere (radius up to 64 m), at
  most 64 between two ticks. `blast`, `strike`, `push` and wind zones are stages 9 and 10; the
  materials already carry `conducts` for the strike. Water does not wet its neighbours yet
  (stage 8: rain wetting its area).
- **A node's box is its entity's world bounds** (centre and half size), not a sphere: gaps are
  box to box, so a long log and a wall are what they look like.

**The state and the step.** Each node keeps `heat` (−1..1), `fuel` (seconds), `wet` (0..1), a
phase (intact, burning, burnt, frozen) and `since` (the tick it began). The world gives a wind
(m/s; `world_env.wind.strength` 1 is 4 m/s, question 6) and an ambient heat (−1..1; below the
freezing line of a material it freezes). `step()` is called every tick; every
`tick_hz / spread_hz` ticks (6 at 60 Hz) a spread step of `dt = 1 / spread_hz` s runs:

1. **Heat given.** The burning nodes, in id order from a cursor and round to the start, each at
   most once a step and within the work budget, give each neighbour within the reach
   `heat_out × (1 − gap / reach) × lean × dt`, where
   `lean = max(W_MIN, 1 + K_WIND × (wind · u) + K_UP × u.y)` and `u` is the unit vector from
   the burning centre to the neighbour's. One walk of a node's neighbour query is a **pass**:
   every neighbour reached in it is given exactly that, once, whichever step of the pass
   reaches it. A query the budget cuts resumes at the next step where it stopped (the cursor
   holds the node, the query's cell, and the id of the next neighbour in that cell), and the
   next step starts there, so the rotation is fair. **Heat a burning node could not give
   because the budget ran out is not given**, then or later: a node the budget does not reach
   in a step gives nothing that step, and a pass that spans k steps gives its neighbours one
   step's heat in those k. With room in the budget every pass is one step and this is the
   plain rate. (Built twice before: on `b4e2012f` the heat was dropped and a cut query
   restarted, so the same neighbours were always left out; on `52be4bf7` each node was "owed"
   the steps it missed and gave them in one lump, which gave the first part of a cut query
   half the heat of the rest and let a lump cross a gap the plain rate never crosses: see
   "What a limit may change".) Gains are summed first and applied after, so no node's place in
   the order changes another's result. A burning node of a material with `embers` throws, as
   its query's pass ends, with chance `embers × dt` (only in a wind of at least 1 m/s), an
   ember downwind past its box by `reach + U(0,1) × 3 m × min(wind / 4 m/s, 4)`; it gives 0.25
   heat to what it lands in. The draw is a hash of the run's ember key (from the seed), the
   node's id and the tick, never a stream read in the order the budget reached nodes, and an
   ember lands whole or, when the budget left cannot look at every node of its cell, not at all
   (`embers_dropped`).
2. **Taken in.** Wetness takes heat first (`LATENT`: 0.5 heat dries wet 1 to 0); the rest
   raises heat, to at most 1. Ice's water is held: a frozen node warms without drying.
3. **What ends**, in id order: a burning node at wetness 0.5 or more goes out (`by: wet`),
   below its `ignite` goes out (`by: cold`; it keeps its fuel), with no fuel left burns out;
   an intact node at or below its `freeze` freezes; a frozen one above `freeze + 0.1` thaws.
4. **What catches**: every intact node with fuel, heat at or above its `ignite` and wetness at
   most 0.05 is ready; while fewer than `limits.burning` burn, the ready catch **longest waiting
   first** (the tick each became ready, kept per node and saved), then hottest, then in an
   order drawn afresh each step from a hash of id and tick; the rest wait (counted). Never by
   id itself: on `b4e2012f` the lowest ids caught first, so under the limit the fire ran the
   way the entities' ids ran, against the wind (the reviewer's forest: 3,017 caught on one
   side, 295 on the other, mirrored when the ids were). Now the same forest with the ids
   rising or falling gives 1,441 and 1,835, or 1,415 and 1,862 (more downwind, as the wind has
   a +z part), and a field with the wind across it gives 151 and 150 either way
   (`under_the_burning_limit_the_fire_does_not_follow_the_ids`).
5. **Time.** A burning node burns `dt` of fuel, moves `min(1, 2 × dt)` of the way to its
   `flame` heat and dries 0.1 a second; any other moves `min(1, cool × dt)` of the way to the
   ambient heat and dries `1/600 + 0.05 × max(heat, 0)` a second, never below its `quench`.
6. **Events**, sorted by node id and then kind (ignited, burnt, extinguished, frozen, thawed),
   queued for the engine to take; at most 64 of a kind named, the rest counted.

So the time for heat to cross one gap is a recurrence, not a guess: `steps_to_ignite(from, to)`
runs the same arithmetic in the same order and a run equals it exactly (the line test holds
every one of 40 gaps to it, both ways), when the work budget has room.

**What a limit may change.** The promise is narrow, and stated exactly: **with the same nodes
burning, a tight work budget never makes a node catch sooner, or catch at all where it would
not with room.** It is not a promise about a whole fire. Over a whole fire, a tight budget can
change what catches as well as when, either way.

- *What is promised, and why it holds.* With the same nodes burning, the work limit gives every
  node, at every step, at most the heat it is given with room. Each burning node gives each
  neighbour at most one step's heat a step (exactly that with room), and embers are a subset of
  room's (the same draws, keyed by node and tick, taken only on the steps whose pass ends). A
  node's heat is a monotone function of what it is given: wetness takes heat first, the rest
  raises heat, relaxing keeps the order, and drying is faster when hotter. So, with the same
  nodes burning, a node under a tight budget is no hotter and no drier than with room, catches
  no sooner, and catches only if it catches with room. Within one step, heat from several
  burning nodes is summed in the order they are reached, so a tight budget may add the same
  terms in another order: a difference of a rounding, which no test has met. Held by
  `a_tight_budget_never_crosses_a_gap_that_room_cannot` (the second reviewer's case: a target
  the model says never catches caught at tick 174 on `52be4bf7` under a tight budget) and
  `in_random_worlds_a_tight_budget_catches_no_more_and_none_sooner` (60 random worlds of
  sources that burn for an hour, targets that catch and give no heat, wind and embers, and 80
  to 200 burning decoys that eat the budget: every world that differs differs by catching
  fewer or later). The third reviewer's own 200 such worlds (targets with random thresholds,
  half of them frozen at the start, wet, in a winter) found none sooner and none caught only
  under the tight budget.
- *What is not promised: a whole fire.* Once what catches burns in turn, the burning nodes are
  no longer the same: a tight budget changes when each catches, so when each burns out, so
  which fires burn at the same time. Two fires that miss each other with room can meet under a
  tight budget and together light a node that neither lights alone. The third reviewer built
  one (`over_a_whole_fire_a_tight_budget_can_change_what_catches`, held as a test of what
  happens, so that a change to it is seen): a line of brush (front B) runs at a target from one
  side, a single brush (A) on the other side is lit by an act at a set tick, and the target
  catches only if both burn at once; far-off decoys eat a tight budget. With room, B reaches the
  target at tick 4,704 and has burnt out by 5,904, long before A is lit at 8,322, and the
  target never catches. Under a work limit of 1,024, B reaches it at 8,262, both burn at once,
  and the target catches at 8,904. The same can come of a wind change or a second fire at a set
  time. Random chains (probe `chains`, 400 worlds whose catches give heat and throw embers, 30 s
  each) showed 603 nodes caught only with room and none only under the tight budget: such
  meetings are rare in random worlds, not impossible, and the count is no guarantee.
- *The burning limit* chooses which ready nodes catch; holding a node back can let it cool
  below catching, and changes which fires burn at once. It is under no promise of this kind,
  only that it does not steer a fire by id (below).
- *Fairness.* No neighbour is left out for ever: a cut query resumes where it stopped, at the
  next step, first (`a_crowded_cell_is_heated_whole_across_steps`: 2,000 tufts in one cell at
  the smallest budget all catch), and nothing but its own node, or more than 1,024 changes
  the pass must remember, ends it (next item). Nothing
  leans by id or place: every sink at one gap from one torch, 2,000 of them in one cell, is
  given the same heat under a budget that cuts the query every pass
  (`every_neighbour_of_a_cut_query_is_given_the_same_heat`; on `52be4bf7` the first half of the
  query had half the heat of the second), and a forest with its ids mirrored burns the same
  (below).
- *A cut query when the world changes before it resumes.* It resumes by ids, not by places in
  a list, so a node added or removed in between moves nothing. What a change does is decided by
  **whether the pass has given the node its heat**, not by where the node is when it moves. A
  node on neither of the pass's two lists was given its heat exactly when it lies where the pass
  has been (a query cell before the cursor's, or in it at a lower id than the next) and within
  the cut node's reach by the heating's own test (`box_gap` at most the reach): the pass gave
  it heat when it looked there, and nothing it has not looked at. The lists hold the nodes whose
  place says the wrong thing, and every add, move and remove keeps them so:
  - the **skip list**: nodes given their heat that are now somewhere the pass may meet them
    again (ahead of the cut, out of its reach, or gone). The rest of the pass passes over them,
    so none is heated twice, even removed and added again ahead of the resume point. A listed
    node that comes back where the pass has been is taken off.
  - the **missed list**: nodes not given their heat that are now where the pass has been (moved
    or added behind the cut, within its reach), so that one that goes ahead again is given its
    heat once when the pass meets it. Off it when it leaves.

  So a move that changes nothing the pass would see lists nothing: a passed node jiggling where
  it is, or any node beyond the reach (the fourth reviewer's `jitter`: 1,100 nodes two metres
  out of the reach jiggled by 0.1 mm after every cut ended 149 of 299 passes on `b2d675d4`,
  1,289 of 2,000 sinks were never heated and the lowest ids got twice the heat; now no pass
  ends and every sink is given exactly what it is with no crowd). A node moved behind the cut
  and back (the reviewer's `wrongskip`: 0 heat on `b2d675d4` against 0.005148 for a sink that
  stayed) is given exactly what a staying sink is. A node that sits behind the cut while the
  pass goes on misses that pass (the pass had looked there before it came), and is given its
  heat in every other. Two cases are counted on the safe side: a node that was burning when
  the pass looked at it (given nothing) counts as given; and once the cut node itself has moved
  within its query's cells (`cut_moved`, saved), "where the pass has been" is every place before
  the cursor in its query, reach or not, since its reach was elsewhere when it looked.
  The query goes on to its end. Its own node ends it: removed, no longer burning, or moved so
  that its query's cells change. **And the one bound:** more than 1,024 nodes on either list at
  once (`MAX_SKIP`) end it. Only nodes within the cut node's reach (once it has moved, any in
  its query's cells before the cursor) are ever listed: 1,025 nodes it had given heat to moved
  ahead of the cut, out of its reach or removed, or 1,025 it had not moved or added behind the
  cut within its reach. The lists accumulate over the whole pass, not between two spread steps,
  less the nodes that came back. Nothing is heated twice in a pass, and the result is a
  function of the saved state (the cursor, both lists and `cut_moved` are saved and hashed, and
  changed only by these calls). **The order of the calls matters in two cases.** When the cut
  node moves within its cells in the same gap as another node: a node beyond its reach in a
  passed cell that moves ahead of the cut is heated in that pass if it moves first, and counted
  as given (skipped) if the cut node moves first, so the worlds differ (the fifth reviewer's
  `cutorder`, held as `the_order_of_the_change_feed_matters_when_the_cut_node_moves`). And
  near the list bound, where a removal from a list and an insertion into it in one order or the
  other decide whether it overflows. Both err toward less heat and neither is a determinism
  fault (the same calls in the same order give the same world), but the engine must feed its
  changes in one fixed order (by entity id, say) so that a run, its replay and a prediction
  meet them in the same order. Otherwise, calls on different nodes commute.
  `cut_moved` is held by `a_cut_node_that_moves_never_lets_a_node_it_heated_be_heated_again`
  (the reviewer's `zz_moved`: without the flag a sink was heated a second time in every such
  pass, 0.0108 against 0.0012) and `whether_the_cut_node_moved_is_part_of_the_hash_and_the_save`;
  the reach in "where the pass has been" by
  `a_node_out_of_the_reach_where_the_pass_has_been_is_heated_when_it_comes_ahead`.
  Tested: `a_cut_query_heats_no_neighbour_twice_when_nodes_come_and_go`, `..._when_nodes_move`
  (the mover against a staying sink of the same run: exactly equal; with the skip list taken
  out it had exactly twice, which the comparison with room it made before could not see),
  `a_mover_cannot_starve_a_cut_query` (the third reviewer's `starve`),
  `a_node_removed_and_added_again_ahead_of_the_cut_is_not_heated_twice` (the reviewer's
  `readd`), `a_crowd_moving_out_of_the_reach_neither_ends_a_cut_query_nor_tilts_it`,
  `a_node_moved_behind_the_cut_and_back_is_still_given_its_heat_once`, and
  `whatever_ends_a_cut_pass_the_state_it_leaves_saves_and_loads` (a pass finishing with both
  lists in use, its node removed, put out or moved out of its cells, 1,024 and 1,025 on each
  list, a batch add of 1,024 and 1,025 behind the cut: the state's save loads at every tick; on
  `b2d675d4` the reviewer's mutants that kept the list past its pass, or let it grow past 1,024,
  left saves that load refused, and no test said so).
- *Embers and crowded cells.* An ember lands whole or not at all: partly landing would give the
  lowest ids in its cell the heat and leave the rest, the lean by id this design removes. So an
  ember never lands in a cell holding more nodes than the work limit can look at after the
  lookup, whatever else burns (the third reviewer's `crowdember`: 1,500 grass tufts in one 2 m
  cell all catch from embers with room and none at a work limit of 1,024). It keeps the promise
  (less heat is given), and it is said before a run: `Elementa::crowded_cells()` counts such cells,
  and a prediction answers `crowded_cells` and `most_in_a_cell`
  (`an_ember_never_lands_in_a_cell_more_crowded_than_the_work_limit_and_check_says_so`). A
  project that wants embers to reach a crowded place gives it a smaller cell or a larger work
  limit. (A resumable ember would need a queue of pending embers in the saved state, for a case
  a project fixes by its cell size; not built.)

**Elementa's numbers.** None is measured from real materials; each is the engine's own, chosen
so that a fire reads at game speed and an agent can predict it. The shape of the wind's effect
follows what fire science reports (a head fire runs many times faster than a fire backing into
the wind; Rothermel's 1972 spread model is the usual reference), but no number is taken from it.

| Constant | Value | Why this value |
|---|---|---|
| `K_WIND` | 0.25 per m/s | a 4 m/s wind (strength 1, a breeze) doubles the heat given downwind |
| `W_MIN` | 0.1 | a fire backing into a strong wind still creeps, at a tenth |
| `K_UP` | 0.5 | heat rises: a thing above gets 1.5 times, below 0.5 times (+Y up, 2D and 3D alike) |
| `LATENT` | 0.5 | a soaked thing takes 0.5 heat to dry, more than catching dry wood takes (0.35): wet visibly resists |
| `WET_BLOCK` | 0.05 | damp is not wet: a nearly dry thing catches |
| `DOUSE` | 0.5 | half soaked puts a fire out |
| `DRY_BASE`, `DRY_HOT` | 1/600 s⁻¹, 0.05 s⁻¹ per heat | wet dries in ten minutes alone, in seconds beside a fire |
| `BURN_DRY` | 0.1 s⁻¹ | a fire dries itself; a douse under 0.5 is beaten in a few seconds |
| `FLAME_RATE` | 2 s⁻¹ | a burning thing settles at its flame heat in about a second |
| `THAW_MARGIN` | 0.1 | a thing at its freezing line does not freeze and thaw every step |
| `SETTLE_HEAT` | 2^-14 (6.1e-5) | a thing that cools, is given no heat and neither burns nor waits comes to the ambient once within it, unless a threshold of its material (`ignite`, `freeze`, `freeze` + `THAW_MARGIN`) lies on or between its heat and the ambient; 164 times below the least rise that can change anything at the starting ambient (`ignite` is at least 0.01, `freeze` at most −0.01), so it changes when a node reaches the ambient and never what any comparison of its heat says; without it a fire that has gone out is looked at for thousands of steps |
| ember heat, range, wind | 0.25, 3 m, 1 m/s | one ember warms; two close together light dry wood; calm air carries none |

The built-in materials (a project overrides any field and adds its own; a new burning material
with no `flame`, `burn_s` or `heat_out` gets midway to 1, 10 s and 0.5):

| Material | ignite | burn_s | heat_out | flame | cool | embers | conducts | freeze | quench | starts at |
|---|---|---|---|---|---|---|---|---|---|---|
| cloth | 0.25 | 12 | 0.5 | 0.7 | 0.2 | 0.03 | | | | 0 |
| flesh | 0.6 | 8 | 0.2 | 0.7 | 0.3 | | | | | 0 |
| grass | 0.2 | 6 | 0.4 | 0.6 | 0.2 | 0.02 | | | | 0 |
| ice | | | | | 0.006 | | | −0.2 | 1 | −0.6 (frozen) |
| metal | | | | | 0.3 | | yes | | | 0 |
| oil | 0.15 | 20 | 1.0 | 0.95 | 0.1 | | | | | 0 |
| snow | | | | | 0.012 | | | −0.15 | 0.5 | −0.4 (frozen) |
| stone | | | | | 0.05 | | | | | 0 |
| water | | | | | 0.1 | | yes | −0.5 | 1 | 0 |
| wood | 0.35 | 40 | 0.6 | 0.8 | 0.1 | 0.05 | | | | 0 |

**Ambient 0 is a mild day**: everything frozen thaws, since every built-in's freezing line
plus the thaw margin is below 0 (a test holds it). Ice thaws in about five minutes (measured:
between 4 and 6) and snow in about three (2 to 4); in a world at ambient −0.5 neither thaws in
20 minutes. A world that keeps its ice sets its ambient heat below −0.2. (On `b4e2012f` ice
thawed in 89 s and snow never did: its line plus the margin was exactly 0, which heat only
approaches from below.) Water never warms from a fire (its quench of 1 takes the heat as
drying), so a pond is never lit and never boils.

**`elements.json`**, as parsed: `{"elements": 1, "materials": {...}, "tags": {...}, "cell_m",
"reach_m", "spread_hz", "limits": {"nodes", "burning", "work"}}`. At most 64 KB (refused
before parsing), 64 materials, 1,024 tags, names of 1 to 32 bytes of `a-z0-9_`; every key
known (`unknown_key` lists the known ones), every number finite and in its range
(`out_of_range` names the path, the value and the range), a key given twice refused, a tag
naming no material refused, `"ignite": null` takes a threshold away, and a burning material's
`flame` must be above its `ignite` (or it would put itself out). The engine's tick rate must be
a whole multiple of `spread_hz` (1..60). An object of the file has at most 1,024 keys (refused
before its duplicates are looked for, which is a sort, not a comparison of every pair), and the
JSON parser stops at 128 levels of nesting.

**Near, without hashing.** Space is cut into cubes of `cell_m`. Each node is entered in every
cell its box overlaps, at most 64 (refused at `add` as `too_large`, with the count, otherwise:
a tree 1 × 10 × 1 m covers at most 2 × 6 × 2 cells of 2 m); the entries are one `Vec` of
(cell, node) sorted by cell, and within a cell by node, which is id order. A cell's nodes are a
binary search away; a query walks its cells in x, y, z order and counts a node met in several
cells once, in the first cell the two boxes share, so no set is needed. A burning node's query
covers, on each axis, at most `a + 2k` cells where the node covers `a` and `k = ⌊d / cell⌋ + 1`
cells hold `d`, the reach plus the rounding margin at its largest (below) plus the two roundings
that subtract them; so at most the most of `(a+2k)(b+2k)(c+2k)` over `abc ≤ 64` lookups
(`config::query_lookups`, said before a run as `worst_case().query_lookups`). At the default
cell 2 m and reach 0.5 m `k = 1`: 594, the figure before the margin. With the reach equal to the
cell `k = 2`: 1,700 for a node 64 cells long, 216 for one over two cells on each axis (a unit cube
at whole coordinates at a 1 m cell, which looks up 125). At a 0.25 m cell the margin far
from the origin is two cells and `k` reaches 4. A crowded cell has no cap of its own, so one
query can be longer than the work budget: it is resumed where it stopped, at the next step
(above).

**The exact test decides, never the cells.** A query's and an act's cells are their box grown
by the reach (or the radius) **and by a rounding margin**, `reach_pad = (|centre| + 2 half +
2 reach + 10,000) × 2^-21` m on each axis (`grid::reach_box`): about 5 mm near the origin, 0.5 m
at 1,000 km. Its comment proves, from f32's rounding, that every node `box_gap` puts within the
reach has an entry in those cells, so the grid's candidates hold every node the exact test
accepts and that test alone decides. Without it, on `b2d675d4`, a node touching an act's sphere
at a cell boundary was missed by the grid and reached by the scan an out-of-date grid takes:
the fourth reviewer's `actgrid` reached 0 nodes live and 1 after a load of the same state, the
hashes parted after 60 ticks, and `check` (which makes the grid current) predicted another run
(573 such nodes in 18 million samples near the origin). The spread query had the same fault
without a second path to show it: a neighbour within the reach whose top corner rounded into
the cell below was never heated (973 of 18 million boundary samples near the origin, 41,000
hundreds of km out; the test below, run on `b2d675d4`, fails on a sink at gap 0.8833394 within a
reach of 0.8834 that should have had 3.43e-6 of heat and had 0. A reach that is a round fraction
of the cell rounds exactly far more often and hides it, so the test uses 0.4417 of the cell). An ember holds a point by the corners the grid enters a node by
(`grid::holds`), so the one cell it looks in holds every node that test accepts. Held by
`tests/boundaries.rs`: the reviewer's case live, after a load and in a prediction; acts in 90
random worlds of 64 spheres with nodes within four places of each sphere's bottom and top
boundary, out to 980 km and at cells of 0.25, 2 and 64 m, live (walking the grid) and after a
load (looking at every node) against a look at every node, the same nodes and the same saved
bytes; the spread query in 60 such worlds, every sink's heat exactly the model's for its gap,
or 0 past the reach; and the ember's cell for 600,000 points at boundaries. Cost: a box
within the margin of a cell boundary looks up one more cell on that side.

**The grid kept up to date, not rebuilt.** The grid is derived: never saved or hashed. A node
that moves within the cells it already covers changes nothing in it (the common case: a thing
walking at 2 m/s crosses a 2 m cell boundary about once a second). An add, a remove, or a move
into other cells records the node's id; **only a spread step** brings the grid up to date, once,
and without sorting it again: the changed nodes' entries are made and sorted on their own, and
merged in one pass with the entries kept (renumbered in the same pass, as an add or a remove
shifts the nodes after it). Its cost is
`old nodes + nodes + sort(changed ids) + sort(new entries) + old entries + entries`, where
`sort(k) = k × (1 + ⌈log2 k⌉)` (`grid::update_ops`), said before it runs by
`pending_grid_ops()` and counted in the step's `grid_ops` (a test holds the two equal). Past
`max(nodes, 1,024)` changes waiting, the update makes every entry afresh (one sort, the old
rebuild's cost), so the list of changes never grows past that. An act never updates the grid:
when the grid is out of date it looks at every node once instead (`ActReport::scanned`),
within its bound. So acts interleaved with adds and moves cost no grid work at all (on
`52be4bf7` each act after a change rebuilt the whole grid: a tick of 64 acts and adds cost
9.4 million grid operations where its largest single rebuild cost 147,000), and the grid is updated at most
once a tick.

**What moving things cost** (the probes `grid` and `moving` in a release build on the
development laptop, an i7 with other lanes building at the same time, one run each, so a time
here can be off by a factor of two either way; a spread step's time, the grid's part, with no
fire unless said; "moved" is into other cells every tick, so with a spread step every 6 ticks
about six times the share has changed by the step):

| World | Moved a tick | `52be4bf7` | now | grid ops now |
|---|---|---|---|---|
| forest of 20,000 (cell 2 m, 64,416 entries) | none | 1.1 ms | 0.4 ms | 0 |
| | 1% | 21.6 ms | 2.1 ms | 240,170 |
| | 10% | 19.2 ms | 12.2 ms | 878,023 |
| | 100% | 25.6 ms | 14.1 ms | 1,283,904 |
| 32,768 nodes, cell 2 m (73,734 entries) | 1% | 50.0 ms | 2.3 ms | 306,946 |
| | 10% | 46.3 ms | 9.4 ms | 925,952 |
| | 100% | 24.2 ms | 20.5 ms | 1,572,984 |
| 32,768 nodes, cell 0.25 m (1,166,544 entries) | 1% | 325 ms | 29 ms | 3,358,245 |
| | 10% | 335 ms | 124 ms | 12,133,812 |
| | 100% | 297 ms | 235 ms | 28,095,360 |

With a fire as well (`moving`: the 32,768 nodes at cell 2 m with the default limits, work
262,144 and 512 burning): a spread step about 4 to 17 ms with nothing moving or moving within
their cells, 10 ms with 1% moving into other cells, 15 ms with 10%, 55 ms with all; the moves
themselves about 1 µs a call (25 to 55 ms a tick for 32,768 calls). The grid's part of these is
the table above; the rest is the work budget and the node passes.

**For the engine's stage, therefore:** feed `move_node` only for nodes that moved (the change
feed), and expect what crosses cells to cost: at the default limits a world of 20,000 to
32,000 nodes affords about 1% of its nodes crossing cells a tick (2 to 10 ms a spread step,
once every 6 ticks), not 10% (9 to 15 ms, most of a frame on the reference device); a cell of
2 m, not 0.25 m (sixteen times the entries); the default work limit. A world that needs more
movers should track only those that matter to fire as nodes, or give them a larger cell. Every
figure here is a time on one machine; what the tests hold is the counts.

**The rule a project checks before a run** (the practical ceiling): with `c` the nodes expected
to cross into other cells between two spread steps (those crossing a tick, times
`ticks_per_step()`, at most the nodes), `moving_grid_ops(c)` plus `ops_per_step` is a spread
step's counted cost. The grid's part grows with the entries (a node covers at most
`(⌊2h/cell⌋ + 2)` cells on each axis, at most 64: a 0.5 m thing at a 0.25 m cell is 64 entries,
at 2 m one to eight) and, past a few crossings, is a pass over all of them. Here an operation
of a grid update cost about 10 to 20 ns, so keep `moving_grid_ops(c)` under about a million
for a step within a frame on this laptop (about 10 to 20 ms here; measure the reference
device), and expect a tenth of a second at 10 million. A world over it moves fewer tracked
things, or tracks them at a larger cell.

**What it costs for 20,000 nodes** (counted by the test `a_forest_of_20000_steps_within_the_
stated_work_bound`, never timed: a 141 × 142 m forest at 1 m spacing, wood 0.7 × 3 × 0.7 m and
grass 0.6 × 0.4 × 0.6 m, `reach_m` 1, a 4 m/s wind, the default limits): 64,416 grid entries
(3.2 a node; about 1 MB, and 1.1 MB of nodes); every spread step 20,000 node updates, the ready
nodes and the events sorted (counted as sorts), and at most the work limit (262,144); about
281,000 ops a step on average over 120 s. **Work** is cell lookups plus neighbour checks, and a
cell lookup costs what it is: `lookup_cost(entries) = 1 + 2⌈log2(entries + 1)⌉`, the two binary
searches over the whole grid that find where the cell's entries begin and end (35 in this
forest), and resuming inside a cell its binary search. (On `17a5a593` and before, a lookup was
counted 1, so the counts were not proportional to time: a still world at the node limit spent
about 400 to 500 ms on one spread step of a million counted operations.) A burning node's
heating costs about 540 work in this forest, so the default work limit heats about 490 burning
nodes a step. `StepReport` says the cells looked up (`cells`), the work spent finding them
(`lookups`) and on neighbours (`checks`); `work ≤ limits.work` every step is what the test
asserts, and `a_cell_lookup_is_counted_as_its_two_binary_searches` holds the lookup's price.

**What a setting of the work limit costs in time** (one machine's figure: the development
laptop, release build, nothing moving, 32,768 nodes all allowed to burn and burning, the budget
spent every step; two runs of five steps each, the range of all ten, with other lanes building):

| `limits.work` | cell 0.25 m (30,925 burning) | cell 2 m (13,085 burning) |
|---|---|---|
| 32,768 | 4 to 8 ms | 2 to 4 ms |
| 65,536 | 5 to 12 ms | 3 to 4 ms |
| 131,072 | 2 to 9 ms | 3 to 5 ms |
| 262,144 (the default) | 7 to 13 ms | 5 to 16 ms |
| 524,288 (the most allowed) | 10 to 21 ms | 6 to 17 ms |

So the work limit's maximum is now 524,288 (`MAX_WORK`; it was 1,048,576 counted the old way,
which measured 400 to 500 ms a step in a still world at the node limit and 1.6 s in a churned
tick): in a **still** world no work setting the crate accepts means much more than a frame's
worth of one core on this laptop for the spread step, with a spread step every 6 ticks. That
does not hold once the step updates the grid: **what holds is the counted bound**
(`ops_per_step + grid_ops`, and the grid's part said before by `pending_grid_ops()` or, before
a run, `moving_grid_ops`), which every figure below stayed within; its time is the world's
choice of cell size and motion. The fourth reviewer's figures (one machine: this laptop,
release, other work possibly running; probes `timing`, `allmove` and `t10`), 32,768 nodes all
burning, a spread step:

| Cell | Crossing cells a tick | A spread step | Grid ops |
|---|---|---|---|
| 2 m | none | 5.3 to 6.3 ms (default work), 9.7 to 12.2 ms (524,288) | 0 |
| 2 m | 1% | 6.9 to 10 ms | |
| 2 m | 10% | 36 to 130 ms in one run, 11 to 35 ms in another | 760,064 |
| 0.25 m (1.52 million entries) | none | 7.4 to 17 ms | 0 |
| 0.25 m | 1% | 48 to 153 ms | 4.8 million |
| 0.25 m | 10% | 208 to 307 ms | 22.6 million |
| 0.25 m, every node 64 cells (2,097,152 entries) | every node | 304 to 1,015 ms | 50.95 million (bound 53.15 million) |

So **at small cells a spread step that updates the grid can cost hundreds of milliseconds**, and
a second when everything crosses; the rule for a project is under "For the engine's lane"
(below). A whole tick can still cost far
more where the world asks for it: the third reviewer's churned tick at the node limit (cell
0.25 m, 64 acts each after an add, a remove or a move, so each act looks at all 32,768 nodes;
its busiest tick also made the grid's 1.2 million entries) counted 29.8 million operations, and
the slowest such tick took 445 ms here, about 15 ns an operation; `tick_ops` says that count before it runs. The default rose from 32,768 to 262,144, because the
same work counted honestly is about eight times the number: at 32,768 the forest's work limit
alone let 2,750 catch in two minutes, at 262,144 it lets 9,563, against 9,761 at the old
default counted the old way. The times are not in `worst_case()`, which holds counts only, the
same on every machine; the engine measures its own (`perf_frame`).

**What the limits do to a large fire** (the same forest, 120 s, lit in its middle; the probe
`forest` in a release build; caught counts every node that burned or burns):

| Limits | Caught | With the ids mirrored | Steps the burning limit held nodes | Steps the work limit cut |
|---|---|---|---|---|
| the most work allowed (burning 20,000, work 524,288) | 12,858 | 12,865 | 0 | 1,147 |
| work 262,144 alone (the default) | 9,563 | 9,594 | 0 | 1,167 |
| work 32,768 alone (the old default's number) | 2,750 | 2,709 | 0 | 1,199 |
| burning 512 alone | 3,338 | 3,339 | 1,162 | 0 |
| both, the defaults (burning 512, work 262,144) | 3,346 | 3,343 | 1,161 | 1,167 |

So **the burning limit is what slows a large fire at the defaults**: at most 512 things burn at
once, and grass and wood burn for 6 and 40 s, so the front advances only as fast as old fires
burn out; with it, the work limit changes almost nothing (3,346 against 3,338). That is its
purpose (the look of 512 burning things is stage 7's budget on the reference device), and it
is said before a run. **The work limit alone** holds a large fire to about half of the forest
in two minutes at the default, and no setting the crate allows lets the whole forest burn at
full speed: with up to about 6,000 burning at once (as with room, 30 s in) at about 540 work
each that would need about 3 million a step (counted the old way, `52be4bf7` let it: all
20,000 caught at a work limit of 1,048,576, at a time its counts did not show). Followed over time (caught and burning
every 10 s), the fire does not stall or die; it advances steadily where more work lets it
accelerate:

| Work limit | 10 s | 30 s | 60 s | 90 s | 120 s |
|---|---|---|---|---|---|
| 524,288 (the most) | 1,745 / 1,446 burning | 4,884 / 2,590 | 8,142 / 2,376 | 10,804 / 1,880 | 12,858 / 1,418 |
| 262,144 (the default) | 1,232 / 940 | 3,150 / 1,648 | 5,692 / 1,817 | 7,967 / 1,651 | 9,563 / 1,159 |
| 32,768 | 359 / 249 | 785 / 406 | 1,363 / 406 | 2,056 / 484 | 2,750 / 478 |

A player would see a large fire, with the burning limit raised and the work limit not, spread
at about a constant pace rather than faster and faster, and not steered: with the ids mirrored
the counts are within 2%, and the front leans with the wind (4,003 below the lit row and 5,478
above it, downwind, with the ids rising; 4,056 and 5,456 mirrored). Which things catch can
differ from a fire with more work, as well as when (above, "What a limit may change"). A game
that wants a whole forest to burn at full speed raises the burning limit and accepts the work
limit's pace, or tracks fewer, larger nodes.

**Bounded, and said before a run.** `Config::worst_case()` says, before any run:

- `ops_per_step`: a spread step, `step_ops(n, work) = n + sort(n) + sort(2n) + work + 2 ×
  1,024 × (1 + ⌈log2(n + 1)⌉)` at `n = limits.nodes` (every node updated; at most every node
  ready, sorted; at most two events a node, sorted; the work budget, in which every lookup is
  counted at its price; a resumed query's skip list of at most 1,024 ids marked and unmarked):
  1,118,304 at 20,000 nodes and work 65,536 (a config test holds the arithmetic). Sorting is
  counted as a sort, `k × (1 + ⌈log2 k⌉)`; on `52be4bf7` the ready nodes' sort was counted as
  one operation each.
- `grid_ops`: the worst grid update, every node at the limit changed and covering 64 cells
  (`update_ops(n, n, max(n, 1,024), 64n, 64n, 64n)`: about 31 million at 20,000 nodes and 51
  million at 32,768). A real update after a few changes is far less (the table above).
- `act_ops`: one act, `3n + 1` (its work at most `2n + 1`, and one update a node it reaches).
- `query_lookups`: the most cells one neighbour query looks up at this cell and reach, the
  rounding margin included (`config::query_lookups`, "Near, without hashing"): 594 at the
  defaults, 1,700 with the reach equal to the cell.
- `call_ops`: one add, remove or move, `n + 3⌈log2(n + 1)⌉ + 2 + 2(⌈log2 1,025⌉ + 1,024)` (a
  binary search, the node list shifted by one place, and, while a query is cut, the cut node's
  search and each of its two lists searched and shifted). A move within its cells is a binary search and
  a few comparisons; `add_many` of `m` costs at most `m + sort(m) + m(⌈log2(n + 1)⌉ + 1) + n + m`,
  and while a query is cut `⌈log2(n + 1)⌉ + 1 + m(2⌈log2 1,025⌉ + 1) + 2(1,024 + m)` more for its
  lists (`Elementa::add_many_ops`), a merge, not a sort of the whole list.
- `WorstCase::moving_grid_ops(c)`: the grid update a spread step makes at worst when `c` nodes
  crossed into other cells since the last, at the node limit with 64 cells a node;
  `Elementa::moving_grid_ops(c)` the same for a world as it is (its entries, and the most
  cells a node of its largest size can cover). Said before a run, so a project knows what its
  motion costs at its cell size.
- **A tick**, with `a` acts (at most 64) and `c` adds, removes and moves made in it in any
  order: at most `ops_per_step + grid_ops + a × act_ops + c × call_ops` (`WorstCase::tick_ops`),
  since only the spread step updates the grid. `StepReport::calls_ops` says what the calls since
  the last tick cost, so `ops() + calls_ops` is the whole tick; the test
  `a_tick_of_acts_between_adds_removes_and_moves_stays_within_its_bound` runs 600 ticks of 64
  acts, each after an add, a move into another cell or a remove, and holds every tick to this
  bound with the grid's part as `pending_grid_ops()` said, and to the worst case.
- Memory: about 60 bytes a node plus 16 bytes an entry, twice for the entries (the grid keeps a
  second buffer to merge into); at 32,768 nodes the worst about 70 MB.

**Nothing allocated once warm.** A step and an act reuse their buffers (the gains, the ready
queue, the step's events, the act's hits and cells, the grid's entries and its merge buffers),
sized for every node when nodes are added; the grid's grow only when it holds more entries than
it ever has. Events can be taken by `swap_events(&mut buf)` (copied into the caller's buffer,
this state keeping its own) instead of `take_events()`, which hands over the list. The test
`a_warm_state_allocates_nothing_in_its_steps_and_acts` runs 1,200 ticks of a fire with moves,
acts and events, then 4,800 more, and holds every buffer's capacity unchanged. (On `52be4bf7`
the ready queue, the step's events, an act's hits and cells, and each grid rebuild's sort were
new each time.) A step that would pass the work limit stops at it, in the middle of a node's
query if it must, and the next step resumes there: deterministic, reported as `deferred` and
`truncated`. Between spread steps a tick does nothing but count (0 ops). An act's work is at
most twice the node count plus one: the sphere's cells are looked up only when the grid is up
to date and finding them (each lookup at its price) costs no more than the node count, and if
that and their entries cost more than the node count, or the grid is out of date, each node is
looked at once instead (on `b4e2012f` an act among nodes of 64 cells each cost 65 times the
node count; now at most 2,001 for 1,000 nodes, `an_acts_work_is_at_most_twice_the_node_count`). The clock stops at tick 2^62 (146 million
years at 1,000 Hz) and the refusal count saturates, so neither wraps.

**The prediction.** `Elementa::check(&Scenario {acts, wind, ambient, ticks, max_ops})` runs the
scenario on a copy (the state is untouched, and the copy starts with none of the live tick's
64 acts spent), at most 36,000 ticks and `max_ops` ops but never more than `MAX_CHECK_OPS`
(2^30, about a second or two of one core; the step that reaches the ceiling is the last), and
answers `Prediction`: how many caught, burnt out, were put out, froze and thawed; up to 64 burnt
ids; the peak burning; the first and last ignition and when the fire went out; the ops spent,
the worst step, the steps cut, the most that waited; `bound_ops` (`check_bound`: a pending
grid update, every act's worst case and every step's, said before it runs); `cut` when the
ceiling stopped it; `crowded_cells` and `most_in_a_cell` (where no ember can land, said before
the run); and the end state's hash. A test holds that a run of the same scenario
gives the same counts and the same hash, and that the state's hash and bytes are the same
before and after a prediction.

**The save section `elementa`, version 1.** Self-contained: the config it ran under (every
material, tag, the grid, the limits), the tick rate, tick, the ember key, the cursor (node,
cell, next neighbour's id), its skip list, its missed list and `cut_moved`, `refused`, wind, ambient, every node (id, material, centre, half,
heat, fuel, wet, phase, since, ready_at) in id order, and the events still waiting. Floats are
their bits. **Its layout changed on 2026-11-24 while staying version 1** (the per-node `owed`
went, the cursor's entry index became a neighbour id with a skip list, and the stream's two
words became the ember key; then, after the fourth review, the missed list and `cut_moved`
followed the skip list): nothing has shipped, so no save of the earlier layout exists to read. On load: a
tick past 2^62 is refused; every count against its cap and the bytes left before anything is
allocated (`r.count`), the config by the same `validate` a file passes, ids strictly rising,
materials in the table, every number in its range, a phase its material allows (only what can
burn burns, only what can freeze is frozen), no `since` or event after the save's tick, a wait
to catch only by an intact node and not after the save's tick, at most the burning limit
burning, a cursor part-way through a query only on a burning node and at a cell of that node's
query (`a_cursor_part_way_through_a_query_is_checked_on_load`; the neighbour id it resumes at
may be any id), the two lists and `cut_moved` only with such a cursor, each list rising, of at most 1,024 ids, and no id on both, at most 64 named events a kind, nothing left over. On `52be4bf7` a hand-made
save with `owed` at `u32::MAX` loaded and lit four soaked neighbours in two steps; the field is
gone. A load saves to the same bytes, gives the same step report on the next tick (on
`b4e2012f` it said `burning 0` until the next spread step) and continues to the same hash
(tested 600 ticks past a save taken mid-fire; its first spread step makes the grid whole, and
reports that in `grid_ops` where the live run does not). The fuzzing test cuts the section at
every length, flips every bit (and runs 60 ticks after every seventh flip that loads), and
makes 3,000 random edits with extreme values (stepping every edit that loads); and, aimed,
writes the tick at `u64::MAX` and past 2^62 (refused), at 2^62 (loads and steps without
wrapping), and the refusal count at `u64::MAX` (loads; a refused node leaves it there):
nothing panics or hangs, and a count of `u32::MAX` is refused before allocation.

**The hash** (`Elementa::hash`) covers the config's hash, tick rate, tick, ember key, the
cursor's three parts, its two lists and `cut_moved`, `refused`, wind, ambient, every node's every field, and the waiting
events. Tested: the same seed and inputs give the same hash at each of 10,000 ticks, twice, and
with the nodes added in a batch, one at a time in reverse, and in interleaved batches; another
seed differs; a grid kept up to date by merges gives the same hashes over 600 ticks as one made
whole after a load.

**For the engine's lane (stage 6).** What it calls, all in `specula_elementa`:

- *Setting up.* `Config::parse(&text)` for `elements.json` (or `Config::default()`), then
  `Elementa::new(config, tick_hz, seed)`. `config.tag(tag)` and `config.material(name)` map an
  entity to a material index. `config.worst_case()` (with `tick_ops(acts, calls)`) and
  `elementa.info()` (JSON, a few hundred bytes) for `elementa_info`.
- *The change feed.* `add(NodeDesc::new(entity_id, material, centre, half))` (with
  `.fuel(s)`, `.heat(h)`, `.wet(w)` from an `element` component), `add_many(&[...])` at a load
  or a project start, `move_node(id, centre, half)` for an entity that moved, `remove(id)` for
  one deleted. Errors are `ElementaError` (`code`, `message`, `details`; `to_json()`).
  `pending_grid_ops()` says what the next spread step's grid update will cost, and
  `moving_grid_ops(c)` what it costs with `c` nodes crossing cells between two steps (the rule
  before a run, under "What moving things cost");
  `grid_is_current()` whether there is one.
- *The world.* `set_wind(Vec3)` in m/s (strength × 4) and `set_ambient(h)` whenever
  `world_env` changes.
- *Module ops.* `act(Act { kind: ActKind::Ignite | Chill | Wet, target: Target::Node(id) |
  Target::Sphere { at, radius }, amount })` inside the tick that asks, as `Cx::push` is; the
  answer's `ActReport` says how many it reached, its work, and whether it looked at every node
  (`scanned`). `node(id)` answers `Cx::element(id)`.
- *The tick.* `step()` once per tick, after physics and before the tick hash; it answers a
  `StepReport` (for traces and `perf_frame`; `ops() + calls_ops` is the tick's cost). Then
  `swap_events(&mut buf)` (or `take_events()`): `Events { list, unnamed }`, each
  `Event { tick, kind, id, at, by }`, `kind.name()` is the module event's name
  (`element.ignited`, ...) and `Event::to_json()` its data; tell the modules at the next tick.
- *The hash.* `hash()` into the tick hash and the save header's subsystem hashes.
- *The save.* `save_state(&mut ByteWriter)` and `Elementa::restore_state(&mut ByteReader)`
  (or `save()` and `load(&bytes)` for a whole section), section version `SECTION_VERSION` (1).
  A load replaces the whole state, its config included; the engine compares the saved config's
  hash with the project's file and says so if they differ.
- *The prediction.* `check(&Scenario)` on a clone, on a worker (`Engine::offload`); it never
  reads the world. `check_bound(ticks, acts)` is the ceiling to say before it runs;
  `MAX_CHECK_OPS` caps it whatever a caller asks.
- *What the engine must decide:* how many moving things it tracks and at what cell (the costs
  above), and **one fixed order for the change feed** (by entity id, say, the same in a live run,
  a replay and a prediction): the initial population may come in any order below the node limit
  (past it `add_many` keeps the lowest ids, `add` the first given), but within a tick the order
  of moves matters when the cut node moves and near the list bound ("A cut query when the world
  changes", above). A spread step's cost falls on every sixth tick at 60 Hz; whether the engine
  spreads it over ticks is its decision.
- *Avoiding the margin's doubled cost.* A world whose things sit on whole coordinates, with the
  reach equal to the cell, puts every query box's sides on cell boundaries, and the margin then
  takes in one more cell on each low side: unit cubes at whole coordinates, cell 1 m, reach 1 m,
  look up 125 cells a query against 64 on `b2d675d4`, 1.93 times the work (the fifth reviewer's
  `cost`; acts at whole coordinates 15 to 36% more work). The same world fed with every
  coordinate offset by half a cell looks up 64
  (`a_world_on_whole_coordinates_pays_for_the_margin_and_half_a_cell_of_offset_takes_it_away`):
  the engine may add one fixed offset to every position and sphere it gives Elementa (the proof
  holds for any coordinates within `MAX_COORD`, so the offset must keep them there, and the
  same offset must be added to every act and taken from every event's `at`). A reach under the
  cell by more than the margin does too (the same cubes at reach 0.9 m look up 27). Unit cubes at
  a 2 m cell and reach 0.5 m, half-metre things at the defaults, and 1 m things on a 2 m lattice
  at reach 1 cost what they did.
- *What stage 6 must not assume* (the fifth reviewer's final list, each checked against the code
  and the tests named):
  - That a tight work limit only delays a fire. With the same nodes burning it never lights a
    node sooner or at all; over a whole fire it can change what catches, either way
    (`over_a_whole_fire_a_tight_budget_can_change_what_catches`).
  - That a cut query reaches every neighbour in its pass. Its own node removed, put out or moved
    out of its query's cells ends it, and so do more than 1,024 ids on either of its lists over
    the pass (`whatever_ends_a_cut_pass_the_state_it_leaves_saves_and_loads`).
  - That every neighbour is heated in every pass. A node that comes behind the cut while the pass
    goes on misses that pass; once the cut node moves within its cells, nodes counted as given
    can miss it too (`the_order_of_the_change_feed_matters_when_the_cut_node_moves`).
  - That the order of the change feed does not matter. When the cut node moves, and past the
    list bound, the same calls in another order give another world. Feed them in one fixed order.
  - That embers reach every cell. None lands in a cell holding more nodes than the work limit
    can look at; `crowded_cells()` and a prediction's `crowded_cells` say where.
  - That counted operations are time, or that a spread step is a few milliseconds whenever nodes
    move. At cell 0.25 m and the node cap a step with a grid update cost tenths of a second here,
    up to a second with every node crossing cells; `moving_grid_ops` and `pending_grid_ops` say
    the count before. Measure a spread step at the chosen limits on the reference device.
  - That acts see a current grid. After an add, a remove or a move into other cells, an act looks
    at every node until the next spread step (`ActReport::scanned`), so 64 acts in such a tick
    cost up to 64 times the node count. What it reaches is the same either way; its cost is not.
  - That a world on whole coordinates is cheap. Where a box grown by the reach lands on cell
    boundaries, a query looks up about twice the cells (the item above says how to avoid it).
  - That moves within a cell cost the cut lists nothing. They cost the grid nothing; within the
    cut node's reach they can put a node on a list.
  - That `add_many` is inside `tick_ops` (it is counted apart, `Elementa::add_many_ops`), or that
    `take_events()` allocates nothing (it hands over the list; `swap_events` copies into the
    caller's buffer and allocates nothing once warm).
  - That the margin's proof survives a change to `box_gap`, to how cells are computed, to
    `MAX_COORD`, `MAX_HALF` or the act radius limit. Any such change must redo it (the comment on
    `grid::reach_box`), and `tests/boundaries.rs` must still pass.

**Not done in stage 5, or unsure.** Insertion order changes nothing below the node limit; past
it, single `add`s keep what came first, so an engine that adds in id order should use
`add_many`. A burning node's heat to a node above it uses only the centres' direction, so a
wide flat thing below a tall one leans less than it might. Burnt nodes stay tracked (counting
against the node limit) until the engine removes them. The work limit's promise is for the
same nodes burning only; over a whole fire it can change what catches (the `meet` test). A cut
query ends early only by its own node, or past 1,024 ids on one of its two lists. An ember
never lands in a cell more crowded than the work limit allows (said before a run). The
grid update is linear in the grid's entries whenever anything crossed cells, not in what
changed: a single node crossing a cell boundary costs a pass over every entry (the 1% rows of
the table above are mostly that pass). Among nodes ready at the same tick and
equally hot, which catch first under the burning limit is a fixed hash of id and tick: no
spatial lean, but not chosen by anything physical either. Nothing here was run inside the
engine.

## Elementa in the engine (stage 6, as built)

Built in `crates/specula/src/elementa.rs` (the host), `elementa_tools.rs` (the two tools) and
`elementa/tests*` (lane `m6-elementa-engine`, 2026-11-24). What the note above left to this
stage, decided:

**What is tracked.** An entity with the prop `element` (`"element": "wood"`, or
`{"material": "wood", "fuel_s": 90, "heat": 0.5, "wet": 0.2, "size": [1, 3, 1], "fireproof":
true}`; `false` leaves out a thing its tag would put in), or a tag `elements.json` maps. A prop,
not a new entity field: world data as any prop is (journaled, saved, hashed, written through the
write policy), with no change to the world's types; the ragdoll's `ragdoll` prop is the
precedent. A wrong `element` (an unknown key or material, a number out of range, a thing larger
than 64 cells) is not tracked and is said by id in `elementa_info` (`problems`, at most 256
kept, every id counted). Transient entities never are. The tags `charred` and `fireproof` are
never looked up in `elements.json`, so charring a thing never changes what it is. The box is the
entity's world bounds; a **model's** is its unit box under its transform, since a model's built
bounds come from a worker at a time no run can repeat; a **text's** is a point (its laid ink
depends on the fonts a machine has, system CJK faces included: world data alone must decide a
box; give it `size` for more); a group is a point; `size` gives a box of its own on the entity's position. The
numbers in the prop are where a thing starts: changing them later changes nothing (a new
material removes and adds the node).

**The config** is the project's `elements.json` at its root (a new project file kind,
`elements`), read from the project store (world data, never the disk on the engine thread).
Written through `project_write`, it is checked as the crate parses it, refused whole if it does
not parse (`never_allowed`), warned of when its `spread_hz` does not divide a 30 or 60 Hz tick,
and answered with what its limits cost (an `info` problem, `elementa_cost`: the counted bounds
from `worst_case`). A **changed file starts Elementa again** from the world at the next tick (a
fire burning then is gone; traced `elementa.restarted` with how many burned); one that no longer
parses leaves what ran running and is said (`config_problem`). Without a file, the built-in
materials and limits; and **nothing runs at all** in a world with no tracked thing and no file:
its hashes and saves are as they were.

**The tick**, after physics and its events (it reads where things ended up), before the tick's
hash, once each tick, in one fixed order: the file; the change feed (only what changed since the
last tick, from the world's own change record of 1,024 changes; past it, from the entities' draw
stamps, one read of a number each, with the known ids that are gone; a load reads what the
saving run's next feed would have, kept in the save; and all ways give the same calls). **Every
entity is read only by a walk**: at the first tick, after a config restart, after a wholesale
replacement (and if the change record and the stamps both fall short), the feed walks the
world by id, `WALK_PER_TICK` (1,024 since review 2; 4,096 before) entities a tick, so a world of
32,000 tracked things comes in over 32 ticks and the engine thread never pays for the whole world at once (it was 45 ms
in one tick at 32,000 in release, against the 30 ms budget). Changes behind the walk's place
come through the change record; what is past it is read when the walk gets there, as it is
then; within a slice, what Elementa kept of an entity no longer there is let go. The walk's
place is state: hashed (only while a walk is under way, so a world fed whole hashes as before)
and saved (engine section version 3, a feed mark of its own; version 4 saves it with or without
a simulation, so a walk under way before anything is tracked keeps its place too: review 2 of
stage 6, M2), so a run, its twin and a load from a save taken at any tick of the walk agree
(tested at every tick of a three-slice walk with changes behind it and ahead of it, and through
the engine's own save and load at every tick of a walk that has tracked nothing yet). No worker
is involved: the walk's slices are the engine thread's, at fixed ticks. While a walk is under way `elementa_check` is refused
(`elementa_walking`, with the id it is past and `retry`): the ticks ahead read the world as it
will be then, which a copy cannot; `elementa_info` says `walk`. The
world's wind (`world_env.wind`: strength 1 is 4 m/s along its horizontal direction, so a world
that never set a wind has the default 4 m/s breeze); the acts modules asked for, in the order
asked; the step; fire's destruction (below). **The change feed in one fixed order**: one batched
remove (`Elementa::remove_many`, one pass over the nodes: removing a forest of 32,000 one at a
time shifted the list each time, 11 s on the engine thread), then moves by id, then one `add_many`
of the rest, lowest ids first; `WorstCase::batch_ops` bounds a batch and `tick_ops(acts, calls,
batches)` the tick. Past the node limit
nothing is refused by the crate: the lowest ids are in, the rest wait (`waiting_for_room`) and
come in, lowest first, as room comes; a run and a load of its save hold the same waiting set
(tested). A live run, a scripted run (`specula run`'s `play_ticks`), a playtest and a window all
step through `advance_clock_ticks`, so all meet this one path.

**A fixed offset** of 5/128 m on every axis is added to every position and act given to the
crate and taken from every place it reports: an odd multiple of 1/128 m, so that no box whose
sides lie on a grid of 1/64 m (whole, half and quarter coordinates and their reaches) lies on a
cell boundary of a cell that is a multiple of 1/64 m. The fifth reviewer's worst case (unit cubes
with sides on whole metres, cell 1 m, reach 1 m) looks up 64 cells a query with it and 125
without (`the_offset_keeps_whole_coordinates_off_the_cell_boundaries`).

**What the rules hear**, at the next tick, as the engine event `element` (event names are
`[a-z][a-z0-9_]*`, so the design's `element.burnt` is `element` with `kind: "burnt"`, as physics'
`contact` has its `kind`): `kind` one of `ignited`, `burnt` (with `then`: `gone`, `charred` or
`kept`, what fire does next), `extinguished` (with `by`: `wet` or `cold`), `frozen`, `thawed`,
`destroyed` (with `how`, and `entity`, the path it had); `id`, `entity`, `at` (world
coordinates), `tick` (the engine tick it happened at). **At most 64 a tick in all**: past that,
the first 63 and one `element` with `kind: "more"` and `counts` by kind (the crate's own
overflow and fire's `destroyed` included). With no module loaded nothing is told, and
`elementa_info` counts them as `no_module`, never as `no_room`. Like physics,
Elementa never takes the last 256 places of the modules' event queue.

**What a module asks** (new ops on the request channel, as `sound` was added: the SDK's ABI is a
`Value` map with an `op` word, so nothing of the ABI changes, and an older engine answers
`unknown_op`): `cx.element(id)` (its state as of the tick's start: material, phase, heat,
fuel_s, wet, for_ticks; `None` when not tracked), `cx.ignite(at, radius, heat)`, `cx.chill(at,
r, amount)`, `cx.wet(at, r, amount)` and `ignite_entity`, `chill_entity`, `wet_entity`. Acts are
queued by the call and kept only if it commits (a failed call asks nothing), given to Elementa in
the order asked after the modules' tick, so they show from that tick's step; at most 64 wait for
a tick (`too_many_acts` past it). Elementa is lent to the modules' calls of a tick, of a live Lex
tick and of an agent's `logic_*` call (as physics is lent), so `element` reads it; elsewhere it
answers `None`.

**Fire destroys what burns out** (the owner, 2026-11-24: "Fire destroys things itself": decision
1 reversed for fire; cold, wet and the rest still only tell the rules). What it leaves is the
material's word in `elements.json`, `"burnt"`: `gone` (deleted; the default for the built-ins that
burn, but `flesh`), `charred` (kept, coloured as ash, `#171412`, and tagged `charred`; its node stays
burnt out; the default for `flesh`, the lead's decision of 2026-11-24, the owner's to overturn: a
creature is the rules' to end, and they hear `burnt` and decide), or `kept` (left for the rules). A charred thing that needs a charred *model* (a
blackened mesh of the same recipe) is not built: it needs a recipe variant and a model build,
which is stage 7's look and the mesh effects of the earth family; designed only. **A thing is
never destroyed or charred** when it carries the tag `fireproof` or `"element": {"fireproof":
true}` (the player, a quest item): it still burns and is heard. A deletion takes the thing's
whole subtree (as `world_delete` does); one with a fireproof thing below it, or more than 4,096
things below it, is charred instead, so nothing marked is lost and nothing large is deleted
unseen.

- *The write path*: `Exempt::Elementa { kind }` (rule 13), only in `elementa.rs` (the guard's
  rule), journaled under the reserved writer name `elementa` (no agent may take it), kind
  `delete` for deletions and `set` for charring, one entry each a tick at most. **Reserved
  data**: each write is checked (`module_request`) and one that would touch it (`/lex`,
  `/project`, ...) is undone and refused, traced `elementa.destroy_refused`.
- *Claims* (the lead, 2026-11-25, after the first review's M1). **The simulation never reads a
  claim**: what burns and what fire leaves is decided by the world alone, so that a run, its
  replay, a prediction and a save agree whoever holds what. A claimed thing that burns out is
  destroyed or charred (WRITE_POLICY.md, "Why the exemptions"); the claim's holder is told, a
  notice a change (`claim_list` `notices`), each naming the journal `entry` and saying, with
  `undo`, that **the holder may undo it without `force`** and without being a lead
  (`Engine::fire_undo_by_holder`: every change of every entry named is fire's and inside a live
  claim the caller holds or shares; a lead and the owner may as before, with `force`). That holds
  whatever else burned that tick: **a tick's deletions are journaled by whose they are**, one
  entry for each claim holder's things and one for the unclaimed, a kind at a time (the lead,
  2026-11-28, after review 2's M3; which entry a deletion is in is the journal's, the simulation
  never reads it). **An undone
  thing comes back whole**, one rule for its subtree: it and every tracked thing below it are new
  to the feed and tracked afresh from their world data (their own `element` numbers, else their
  material's fuel and heat), and are not taken again unless fire reaches them again. A charred
  thing whose char is undone (its `charred` tag taken away) is tracked afresh the same way.
  **A write to `elements.json` after which fire could newly take or alter a thing under another
  agent's claim is refused** (`claimed`, naming the lowest such thing, its claim and owner, with
  `count`), unless a lead or the owner makes it (the lead, 2026-11-28, after review 2's m1). One
  rule decides it for tags and materials alike (`fire_newly_reaches`): what fire can do to a
  thing (nothing, burn it, char it, take it) under the new file is more than under the running
  one: a tag newly tracked, a material made burnable, its `burnt` from kept to charred or gone or
  from charred to gone, a tag mapped to a more dangerous material; and a thing nobody holds that
  fire would newly take, with a claimed path's root below it (fire takes what is below). **Region
  claims are checked as path claims are** (since the sixth builder): a thing inside a region
  another agent holds is decided by the same rule, and a thing nobody holds that fire would newly
  take whole is walked below, once the other sources are read, a step's budget at a time (a parent
  of very many children over several steps), and refused when something below it lies inside such
  a region (`fire_newly_takes`); a thing decided again between steps is looked for below what is
  taken by its parents. A lead's or the owner's write is not checked. **The check is a job with an
  owner** (AGENTS rule 14): one runs at a time (`Kind::ElementsCheck` in the engine's slot);
  another agent's write while it runs is refused `job_busy`, naming the owner, and the owner's own
  newer write replaces its older one (answered `replaced`); `elementa_check {"cancel": true}`
  cancels the caller's own (a lead's with `agent` and `force`), and anyone else naming it is refused
  `not_job_owner`; the write is answered through a `jobs::Reply` (`cancelled`, and nothing is
  written). The
  check (`ClaimsCheck`) reads only where such things can be: those whose `element` is wrong now,
  those carrying a tag the two files map differently (the world's tag index), the tracked and
  waiting things of a material made more dangerous, and, while Elementa is still reading the
  world, every entity; each is decided by a walk up its parent ids to the claims' root entities
  (resolved once) and a region test of its position, and only one under a claim is read under
  both files. **It runs in the steps of a step job** (`ElementsCommit`,
  `CLAIM_READS_PER_STEP` things a step; review 2's M6: done whole at the commit it held the
  engine thread 138 ms at 100,000 tagged things), at most `MAX_CLAIM_READS` (2^20) things, past
  which the write is refused `check_ceiling`, saying how far it read. **The world may change
  between its steps; the write is checked against the world as it is when it is applied:** every
  entity the world's change record names since the last step is decided again, and the last step
  makes the write in the same step that decides its last things (one commit or none). When the
  claims, the world's generation or Elementa's file change, a claim's root or an ancestor of one
  changes, or more changed than the record holds, the check starts again; past 3 restarts the
  write is refused `stale` (`retry: true`). A job the step queue refuses or drops answers the
  write with why (`job_busy`, `session_closed`, `timed_out`, else `not_checked`). The `element`
  prop on another's claimed thing is already a write on that thing and already refused. A thing its
  holder made burnable burns when fire reaches it, whoever lit it: that is the game.
- *When and how many*: after the step, at one place in the tick. **Every node that burnt out at
  the step** (taken from the simulation's state, `Elementa::burnt_now`, never from the events,
  which name at most 64 of a kind) whose material is not `kept` waits, by id; lowest id first,
  at most 64 things and **512 entities a tick** are taken (`MAX_TAKEN_PER_TICK`, the things below
  a deleted one counted: review 2 measured one tick deleting 16,004 entities in 156 ms, about
  10 us an entity, so 512 are about 5 ms), and the rest wait for the next ticks until none is left
  (`fire_destroys.waiting`). A deletion larger than what is left of a tick waits for the next, the
  things after it too; **one larger than a whole tick goes in parts**, 512 a tick of what is below
  it, what has nothing below it first (the deepest first, lowest id first at each depth, each
  deleted alone), and stays doomed (hashed and saved; what is still to go is the world's) until
  it goes itself, which is when the rules are told. A prediction does the same by counts and
  says, in `taken_over_ticks`, the step each such thing began to go and how many ticks it took;
  it is marked inexact when tracked things are below one (it cannot know which of them a part
  takes, and takes them when the thing itself goes). The nodes of what was deleted leave Elementa at the next tick's feed,
  and the room they leave takes in what waits under the node limit, lowest first.
- *The same everywhere*: the queue is saved and hashed; the journal's replay applies the
  deletions as entries (it replays world states, never module code or Elementa). **A prediction
  runs the run's own code** (`Fire`: `note_burnt`, `take_doomed`, `admit`): `Host::forecast`
  makes, on the engine thread, a copy as the next tick's feed leaves it and each burnable thing's
  fate (the waiting's too) from the world now; on the worker, after each step, what burnt out
  waits and fire takes its tick's share, and before the next step the deleted things' nodes go
  in one batch and what waits comes in as room comes (`Elementa::check_hooked`, a crate
  addition: a hook before each step after the first, one after each, and a stop asked each
  tick). Its state hash equals the run's at every tick (tested at several node limits with
  things waiting, with 200 burn-outs at one step, and with a forest of 3,000). The one case
  where it may not, a burnable thing with more than 4,096 things below it whose count fire
  brings under that, is answered `exact: false` with why.

**State, save and hash.** The save section `elementa` (engine framing version 3; versions 1
and 2 load; 3 adds the walk's place to the feed mark): the crate's
section (its own codec and every check it makes; its version 2 adds what fire leaves of each
material, and a version 1 section loads with each material's default), the acts asked for and
not yet given, the doomed, the charred, the things waiting for room with what each is, the ids
of the things whose `element` is wrong, and what the next feed has to read (the ids changed since
the last feed, or "everything"), so that **a load goes on as the saving run would without reading
every entity**. A version 1 engine section (with the ids fire destroyed, no longer used) loads and
its next feed reads every entity. A damaged section is refused with a structured error
(`bad_save`, `unsupported_version`, `in_section: elementa`), never a panic or a hang (fuzzed:
every cut, every bit flipped, 2,000 random edits, every loading one stepped). A save from before
Elementa has no section and loads; the run starts Elementa from the world at the first tick, as
a fresh one does. A load compares the saved config with the project's file and says when they
differ; the save's runs until the file changes. A wholesale world load resets it
(`wholesale_guard`: `Reset`). **One hash** (`Fire::hash`: the crate's, the acts waiting, the
waiting with what each is, the doomed and the charred), recorded after fire's destruction each
tick: `world_hash` answers it beside the world's (`elementa`: `state_hash`, and `recent` of the
same hash by tick), the desync detector and the save header record it as the subsystem
`elementa`, a playtest checkpoint as the part `elementa` (a late part: older replays are checked
without it), `elementa_info` as `hash`, and `elementa_check` answers the same hash at its end.

**The unchecked question, answered.** Neither the journal's replay nor a scripted run re-runs
module requests on physics: `Cx::push` is a world write (a body's velocity set), journaled as the
module's, and the journal's replay (`world_hash {verify}`) replays world states, never module
code or the physics step (DETERMINISM.md, "Module builds in the journal"). Elementa's path is
made identical: its acts never touch the world, the rules' reaction to its events is world
writes journaled as the module's, and fire's own destruction is journaled as `elementa`'s, so
the journal replays to the live `world_hash` (tested with a module lighting a row of crates and
fire destroying them). Elementa's own state, like physics' hidden state, is not in the world
hash: it is reproduced by a run from the same inputs (a twin run, a scripted run: both drive
`advance_clock_ticks`) and by a save and load, both tested at every tick.

**Tools.** `elementa_info` (read-only, on the engine thread, no pass over the nodes for its
summary: the counts by phase and the grid work pending are counted by each tick and by a load,
the grid's figures are the last update's, and the hash is the one the tick recorded after fire's
destruction unless an act was asked for since; a test holds each equal to the state computed
afresh between ticks, with an act waiting and after a load: what runs and from which config, the limits and whether each is biting, things
waiting for room, `crowded_cells`, the last step's counted cost, the worst case the limits allow,
this machine's step time as a reading, acts, events, fire's destructions, the first eight
problems; `id` for one thing; `list` for a page of up to 256 by phase; a ceiling of 64 KB).
`elementa_check` (a prediction on a copy, on a worker through `Engine::offload` as an agent's
job, its copy and fates made on the engine thread (`Host::forecast`: a clone of the nodes and a
fate a burnable thing); cancelled when its session closes, by its caller with `cancel: true`, and
by a lead with `force` and `agent`, and a cancel stops the worker at its next tick; at most 16
at once; bounded by `MAX_CHECK_OPS` whatever is asked; its
answer says `bound_ops` and the ceiling before the run). Both in the family `elementa`, access
read-only, a catalogue line each.

**Traces** (subsystem `elementa`, never a print, on a change only so that a fire under a biting
limit is not an event a step): `elementa.work_limit` / `_ended`, `elementa.burning_limit` /
`_ended`, `elementa.node_limit`, `elementa.crowded_cells`, `elementa.config_refused`,
`elementa.restarted`, `elementa.act_dropped`, `elementa.act_refused` (debug),
`elementa.destroy_refused`. The tick runs inside the profiler's zone `elementa`, so the frame's
record (`perf_frame`, `perf_zones`) shows its time.

**`fire` with `spread`**: `Engine::elementa_fire_spread(at, radius, heat)` (and the pure
`elementa::fire_spread_act`) queues the ignite a spawned `fire {spread: true}` makes, checked as a
module's act is; the effects library's lane calls it where the entry is spawned.

**What it costs.** The forest of 20,000 tagged things through the engine's change feed
(`a_forest_of_20000_things_steps_within_its_counted_bound`): every tick's counted cost within
`worst_case().tick_ops(0, 0)`, every step's work within `limits.work`, burning within its limit.
In its 1,200 ticks the most a tick counted was 1,442,954 ops against a bound of 32,394,912 (the
bound is dominated by the worst grid update, every node covering 64 cells, which a still forest
never makes). One machine's figure (the development laptop, the test's build at opt-level 1,
other lanes building at once, one run): the first tick, which feeds all 20,000 things, 99.9 ms;
a spread step's median 9.1 ms; the slowest tick 78.7 ms. 1,084 had caught and 512 burned (the
burning limit) at 20 s. This is the engine's change feed and step on a world with no engine
around it; in a running engine the tick shows in the profiler's zone `elementa`.

**Tried cold by hand once** (2026-11-24: a headless engine on a scratch project with an
`elements.json` mapping `crate` to wood and `tuft` to grass, 48 tagged boxes on a 1 m grid by
one `world_batch`, a burning brand spawned from the shell with `"element": {"material": "wood",
"heat": 1, "fuel_s": 20}`, 30 Hz; the transcript, 19 calls with their byte counts, is kept with
the lane's report). `elementa_info` answered 1.1 to 2.9 KB a call. At tick 302 the tufts had
burnt out and been destroyed and 25 things burned; `elementa_check {"ticks": 1800}` from there
predicted 25 burnt and the state hash `246d8c5f1fdee881`, and the run 1,800 ticks on reached
exactly that hash (its host hash, with the destroyed ids, beside it); a `save_write` at tick 302
and a `save_read` of it ran on to the same world and Elementa hashes; `world_hash {verify}`
matched the journal's replay; `world_history` showed fire's deletions under `elementa`. Found
on the way and mended: `elementa_info` said "built-in" for a project whose file no tick had read
yet.

**Measured through a release engine** (2026-11-28, the development laptop with other lanes
building, one run each: readings, not results). 32,000 tagged things spawned by `world_batch`,
then single ticks: the walk's ticks took Elementa 10.0 ms and at most 16.7 ms each (eight of
them; the one-tick first feed was 45 ms before the walk); a quiet tick 0.2 ms; a tick after
2,000 changes to untracked things 9.0 ms; the first tick after a load 2.4 ms; the tick after
deleting the forest 11.2 ms; `elementa_info` under its 4 ms budget (no incident; it was 5.15
ms). `elementa_check` from that world held the engine thread 48 ms in that run (its copy and
fates); with a thing that has nothing below it read without a walk, a second run of the same
probe showed no incident for it, the walk's ticks at most 12.6 ms, the tick after 2,000
untracked changes 5.0 ms and the tick after deleting the forest 7.1 ms. The incidents the
same probe shows are not Elementa's: on the merged line's release engine without this lane,
`world_delete` of the forest held the engine thread 455 ms (394 with it), `save_write` 188 ms
(158), `time_control` 31.7 ms (43 with it, of which Elementa's own tick was at most 16.7),
`world_batch` of 1,000 spawns about 30 ms. **Two corrections** (review 2 of stage 6): those
`last_tick_ms` figures were taken inside `Host::tick` alone and left out the tick's hash, fire's
destruction and what the rules are told, and the hash then walked the whole state each tick
(3 ms a quiet tick at 32,000 tracked things, 9 ms at 100,000), so "a quiet tick 0.2 ms" was not
Elementa's whole tick (it is now: below); and the third builder's "no zone over 5 ms around the
steps" came from a `perf_zones` call the engine refused (`response_format` is not one of its
arguments), so whose the `time_control` stalls are rests on the comparison with the line
without the lane alone. One scripted fire of 48 tufts reached the same
world and Elementa hashes, 48 destroyed, headless and windowed (`--no-activate`) and on the
integrated (Intel) and the discrete (NVIDIA) adapter. Through the engine, by hand: a camera
following a thing fire takes keeps its last view and frames on; a model taken while its build
was under way is gone with nothing left behind; `world_place` moves a burning thing and fire
goes on, and placing beside a thing fire took is `not_found`; `elements.json` rewritten every
tick for 200 ticks restarted Elementa 199 times with no stall (each restart a walk, the most a
tick 0.2 ms with 48 things).

**Elementa's budget on the engine thread** (the lead, 2026-11-28, after review 2's M1). A
quiet tick costs what changed, not what is tracked: the state's hash is kept as running sums
(the crate's nodes, the things waiting for room, the doomed and the charred: each a wrapping sum
of full-width 64-bit shares, updated where a node or an entry changes; `node_hash` says why two
different states agree with probability about 2^-64, as the ordered hash's did), so no tick and
no `elementa_info` walks the state to hash it; a test holds the kept sums to sums made afresh
at every tick of a fire, a walk and a load. The phases are counted on spread steps and feeds that
changed nodes only, the grid's pending work at `elementa_info`'s call. What `this_machine` says is
now the whole of Elementa's tick on the engine thread (feed, step, fire's destruction, hash,
events). **The hash is the kept sum's since this stage** (the fourth builder's mend of review
2's M1): its value changed then; no save outside this lane held an Elementa section.

**One budget: 4 ms on the engine thread at 100,000 tracked things** (the lead, 2026-11-28, after
the fourth builder) for every tick of Elementa's (a walk tick, a tick with nothing burning), for
`elementa_info` in any state and for a step of an `elements.json` write's claims check; measured
from outside the code (the engine's own record of each call, and the test's clock around each
call), held by `a_walk_tick_a_quiet_tick_and_info_after_a_load_keep_their_budgets_at_100000_things`
(32,768 nodes, 67,232 waiting). What made it fit:

- **A tick with nothing burning walks nothing.** The crate's spread step looked at every node
  four times (heat given, phases, catching, cooling) and brought the grid up to date over every
  node and entry whenever anything had moved or been added. It now looks only at the nodes that
  are stirred: added or acted on since the last step, burning, waiting for the burning limit,
  given heat, or changed by the last step; every other node is at rest (a step with no heat given
  leaves it the same to the bit: its phase, readiness and cooling read only the node, its
  material and the ambient; a new ambient or a load stirs every node once). The grid is brought up
  to date only at a step where something burns (only burning nodes and their embers read it), and
  a batch of new nodes is merged in place from the back (a walk adds in id order, so no node
  moves). States and hashes are the same as before: a twin made to look at every node at each step
  agrees tick for tick through a fire, a winter, a thaw, acts, moves, removes and adds, and the
  crate's golden tests hold. The counted work moved: a step's `node_updates` is what it looked at,
  and its `grid_ops` come at the first step something burns (`limits.rs`, `costs.rs` and
  `boundaries.rs` said so before and say this now). A node given heat stayed stirred until its heat
  had settled to the bit: in f32 near an ambient of 0 that took thousands of steps (a burnt forest
  of 3,000 came to rest 69,582 ticks after a winter, a thaw and a fire). **A node settles since the
  sixth builder** (`SETTLE_HEAT`, in the table of numbers): within 2^-14 of the ambient, with no
  threshold of its material between, it is at the ambient, so a fire that has gone out is at rest
  within the steps its slowest cooling takes to come that close (966 spread steps for wood, a
  test's bound), and a step then looks at nothing. This changed results once, on purpose: states
  and hashes of a run that cools near the ambient differ from before; the crate holds no literal
  hash (its golden tests are a run against its twin, a load, a prediction), and a test runs five
  scenarios settling and not (a calm fire, wind and embers, a tight work limit, a winter, a thaw,
  wetting, removes and adds, and an ambient set right at grass's `ignite`) and finds the same
  things ignite, burn out, freeze and thaw, and every node in the same phase at the end. An act between a change
  and the next burning step looks at every node (its own fallback, the same result).
- **What a walk tick cost was not the reading** (the 12 µs an entity of the fourth builder's
  figure was the whole tick in the test build): reading an entity's tag, box and material is about
  0.45 µs in the release engine (the control of the probe below: the same world with a tag
  nothing maps). The rest was work over everything held: the merge that moved every node at each
  batch, the grid's update and the crowded-cells and moving-cost passes at each spread step, a pass
  over every node for what left the slice, and the phases counted at every fed tick (now at
  `elementa_info`'s call). A walk tick is now about 3.6 µs an entity in the test build, every part
  counted, so **the walk reads 256 entities a tick** (`WALK_PER_TICK`): **a first feed of 100,000
  things takes 391 ticks**, 6.5 s at 60 Hz (it is once a load or restart, deterministic and saved,
  and `elementa_check` answers `elementa_walking` meanwhile).

Measured on the release engine from outside (each call's own record in the engine's trace, the
same world with a tag nothing maps as the control; the development laptop, 2026-11-28, other
lanes building), 100,000 tagged things, 32,768 tracked: a walk tick 0.37 ms on average (about
1.5 µs an entity), at most 4.6 ms, at the one tick the node limit is reached. **That tick was
the crate's buffers doubling** (the sixth builder; a probe timing `add_many` and `step` from
outside them: 1.9 ms at 8,448 nodes, 3.8 ms at 16,640, every other add 0.1 ms): past 1,024 nodes the
nodes and every buffer are now made for the node limit at once (at most 32,768: about 10 MB), and a
test holds that adding to the limit grows nothing again. Again from outside, after it: the tick
that reaches the limit 0.33 ms of Elementa's (0.62 the call), the worst walk tick 1.7 ms of
Elementa's and 3.5 ms the call (mean 0.5 and 0.8, other lanes building); 120 ticks with nothing burning 1.0 ms in all (the
review measured 1,100 ms before this stage's mends, 9 ms a tick); `elementa_info` 3.0 ms after
the walk and 1.7 to 2.6 ms after a load, which was its two passes over every node: the phases
counted, and the grid's pending work counted exactly. Since the sixth builder the crate keeps its
nodes by phase as they change, and the answer says the grid's pending work as a bound
(`pending_grid_ops_at_most`, labelled so: the most cells a changed node covers times the changed,
with the grid's own entries), never under the exact figure (a test holds the two through a run
and its loads): from outside, `elementa_info` 0.39 ms mid-walk, 0.48 after it, 0.3 to 0.87 after
a load, 0.37 in a fire of 512 burning and 32,768 alight; **not in budget, and not mended:** in that fire (every tracked thing at heat 1, so 32,256
waiting for the burning limit) each spread step took 11 to 21 ms of Elementa's once the walk was
over, and 150 ms at one walk tick (tick 299), the lead's to decide; the first tick after a load 0.013 ms of Elementa's (the call's 21 ms are the
engine's own, as in the control). In the test build, this test alone: a walk tick at most 3.6 ms
at 1,024 a tick (32.8 before), a tick with nothing burning 0.003 ms (5.5 before), `elementa_info`
after a load 1.4 ms, a claims slice of 2,048 things 0.8 ms (the claims check of p6 below: no
incident, where it held the engine thread 138 ms).

**Seeded faults** (each alone, the Elementa tests run, then reverted): steps before physics,
destruction highest id first, the 64 cap removed, the prediction skipping destruction, the
fireproof check removed and the reserved-data check removed each fail at least one test. The
burnt-out things waiting for fire left out of a save failed none until a test saved while more
than 64 waited (`the_burnt_out_waiting_for_fire_are_saved`). The moves given to the crate in
the reverse order fail none, and rightly: the order of the moves among themselves does not
change the crate's state (`the_feed_gives_the_crate_its_calls_in_the_one_order` holds the host
to the crate fed by hand under a tight work limit, and two worlds changed in opposite orders
reach one hash). **The order of the three batches does matter** (review 2, m4): a thing whose
material changed is in both the removes and the adds, so an add before its remove is a
duplicate id, and the room under the node limit is counted after the removes, so adds before
removes would admit fewer of the waiting.

**What stage 6 does not do, or is unsure of.** No ambient heat from the world yet (it stays 0:
stage 8). Acts asked by a live Lex run's staged hooks reach Elementa at the next return after the
stage is kept. A charred model is designed, not built. A `kept` material's burnt node stays
tracked (counting against the node limit) until the rules delete it. A loaded simulation has
its grid work pending again (a count, not hashed state: the next step's counted ops after a load
differ from the run's, its result does not). While the world is being walked no prediction is
offered. A text entity's box (a point) is untested. The one-machine figures are one run on the
development laptop with other lanes building.

## The look is the project's

As a recipe takes `style.json`'s palette and materials by name, an entry takes its colours by
**role**:

1. a colour given in the call's args (`"core": "#9cff4f"`) wins;
2. else the project palette's colour named `<family>_<role>` (`fire_core`, `fire_flame`,
   `fire_ember`: Sepulcra's palette has exactly these, so its fire is its own without a word), or
   a role map in `style.json`'s new optional `effects` section (`"effects": {"magic": {"core":
   "rune_glow"}}`) for palettes that name colours otherwise;
3. else the entry's own default.

`vfx_check`'s `palette` check runs on every composed effect against the project palette when
there is one, so an entry drawn in colours outside the style is a warning with the colour named.
Sizes are metres, the project's unit. A project that wants a different *shape* of fire saves
its own entry (below); it never edits the library.

## Budgets and safety

- **Before spawning.** `cost(args)` (above) is answered by `effectus_get` and by every spawn's
  answer. The table's test holds every entry, at its default args and at every corner of its args
  box, inside `[vfx] max_per_effect` (1,500 particles) and the `overdraw` fill cap at the
  reference view; most entries sit far under (an `explosion` at default is about 140 particles at
  its peak: fireball 40, smoke 24, debris 24, sparks 40, ring 1, glow 1; to be measured).
- **In the frame.** Effectus adds nothing to the frame's budgeting: what it makes is Scintilla
  effects, cut by the existing `[vfx]` budgets, LOD and fill cap, nearest and highest priority
  first. Lights stay within `[vfx] lights` (4 of 16), nearest first. Particles add no draw call.
  Elementa's look (every burning thing drawn as `burning`) is instances like any other and is
  thinned the same way: a forest fire on the iGPU shows its nearest fires whole.
- **Photosensitivity, per entry.** `flash::flash` already refuses at parse time an effect that
  flashes more than 3 times a second at 3 m. Every entry is composed and checked at its defaults
  and at every corner of its args box by a test, so no args an agent can give make an entry
  that flashes. Where real things flash faster (lightning's return strokes, an arc's flicker),
  the entry is built to the rule: `strikes` is at most 3 and the strokes are at least 0.34 s
  apart; an `arc` reshapes its path up to 30 times a second but keeps its brightness steady and
  its area under the significant change, which the per-entry check measures.
- **Photosensitivity, in combination** (many flashes at once). The per-effect check cannot see
  several instances (VFX.md says so); the flash watch sees the final image but only warns.
  Effectus adds a **flash governor** for one-shots: each entry's onset has a known flash energy
  (the fraction of the significant change its first transition makes at the reference view: a
  small addition to `flash.rs`, which today answers a rate and a cause, not this fraction, from
  the same timelines); one-shots started in any one second add their
  energies, and a cue that would take the sum past the equivalent of three flashes is played
  with its flash parts (the light and the additive brightening) dimmed to what is left, its
  particles of other kinds, decal and sound unchanged, and reported (`flash_governed` in
  `vfx_info` and the frame's problems). Deterministic: cues arrive on ticks, in order. The flash
  watch stays the last word on the image.
- **The low end.** The reference is the Intel iGPU: `max_particles` 4,000 and `fill_cap` 1.5
  screens there. Weather is the hard case: `rain` follows the camera in a box of `area` metres and
  its default rate is set so that it fits in a third of the integrated budget at 720p (to be
  measured, and lowered if it does not).

## 2D and 3D

The same entry plays in a 2D game and a 3D one; `plane: true` asks for the 2D variant (and a
project whose game file says it is 2D gets it by default; question 7, below). What I read and
what follows from it:

- **Axes.** Both use +Y up (two_d.rs: 2D lives in the XY plane, y up, seen down −Z), so gravity,
  rising smoke and falling sparks are the same numbers.
- **What differs.** A 3D burst throws particles in every direction; seen down −Z, the part of
  their speed along Z is lost and the burst looks smaller and slower. The 2D variant keeps every
  spawn point and velocity in the local XY plane (E7, a small change to the evaluator). Spawn
  shapes in the XZ plane (`disc`) are turned into the XY plane where the entry means a ground
  disc seen from the side (a fire's base is a line in 2D, which is right).
- **Depth.** In 2D everything sits near z = 0. Particles are drawn after the scene with their own
  depth test; cutout sprites write depth and blended ones do not (sprite.rs). So an effect at
  z slightly behind a cutout layer is hidden by it, and an effect is always drawn over blended
  sprites whatever their layer. The 2D variant sets `soft` to 0 (a soft edge measured against a
  coplanar sprite fades the particles: the probe at the end saw it).
- **Decals.** The decal pass is 3D only. In the 2D variant an entry's decal becomes a flat
  particle in the XY plane (E2) with the decal's life, up to Scintilla's 10 s; a mark that
  must stay longer is a sprite the game places.
- **Light.** An entry's light lights only sprites that are `lit` (sprites are unlit by default:
  sprite.rs). The 2D variant keeps the light and says so in its answer.

**Probe (2026-11-24, this lane):** see "What the probe showed", at the end.

## How an agent uses it

**Find.** `effectus_list` with nothing asked: every name by family, a line a family, and how to
ask for more, **in under 3 KB** (the table above is about 2 KB of names). With `family`, a
`word` or `rows: true`: rows with each arg, unit, default and range, and the snippet to paste,
at most 8 KB a page. `effectus_get {name, args?, plane?}`: one entry under 3 KB: what it is, its
args with units and ranges, its parts, its cost at those args, and three snippets to paste (the
component for `world_spawn`, the module call, the file to save as the project's own); `full:
true` adds the composed Scintilla effect and sound recipe. **An unknown name answers with the
nearest** (edit distance over names and aliases, as `formae::table::nearest`), and a word that
is an alias answers as its entry with the numbers it sets. Both tools read nothing of the world,
run on the caller's protocol thread, and have answer ceilings (64 KB).

**Play.** Three ways, by need:

- *On a thing, until removed* (a torch on a wall): the `vfx` component with an entry and args,
  `{"vfx": {"effect": "fire", "args": {"radius": 0.1, "smoke": 0.3}}}`, through `world_spawn`,
  `world_set`, `world_batch` (journaled, claims, undo: as now). `args` is the component's new
  optional field; `params` stay as the overrides every effect understands.
- *Once, at a place* (an explosion where a shell lands): a **cue**, not an entity. A module
  calls `cx.effect("explosion", at, args)`; an agent calls `effectus_play {name, at, args}` (for
  looking, in a live world). A cue is presentation, as `Cx::sound` is: queued with the tick that
  asked, never hashed or journaled, its sound and decal played with it, ended by the engine when
  the entry's end time passes (no list of one-shots for a game to keep, as Sepulcra keeps
  today). A cue's sound is rendered off the engine thread like a module's; since a render more
  than 500 ms late is skipped (`module_sounds.rs`, `STALE`), an entry's sound at the args a
  project names (in its files, components and modules' last cues) is rendered ahead, when the
  project loads and when a file changes. The live cues are kept in a small save section (`effects`, at most 256), so a capture
  after a load shows what it showed before.
- *From here to there* (a laser at a target, an arc between two pylons): the component or the
  cue with `to: [x, y, z]` or `to_entity`; the beam follows a moving target.

**Cost.** `effectus_get {name, args}` answers the cost before anything is spawned; every spawn
and cue answer carries it again, and `vfx_check` / `vfx_preview` take `{effect, args}` as they
take a built-in's name now.

**Change and keep.** A project's own effects are **files**, `effects/<name>.json` (a new
project file kind, validated on write; found by name after the world's `/vfx` library and before
the table): `{"effectus": 1, "from": "explosion", "args": {"radius": 4}, "roles": {"core":
"#9cff4f"}, "sound": "my_boom"}` keeps an entry with its numbers (the library's later
improvements reach it); `{"effectus": 1, "effect": {...}}` keeps a whole Scintilla effect for a
look no entry gives. A file is what a cold builder writes cheapest (one write, no tool call),
and a human edits it as text (F5). `vfx_set` and `/vfx` stay as they are.

**Two worked examples, as an agent would type them.**

1. A cold builder of a 2D tower defence wants a hit, a death and a burning tower.

   ```text
   specula call effectus_list '{}'
     -> fire: fire torch candle embers burning fireball | explosion: explosion firework ...
   specula call effectus_get '{"name": "explosoin"}'
     -> {"error": "unknown_effect", "nearest": ["explosion", "energy_burst"]}
   specula call effectus_get '{"name": "explosion", "args": {"radius": 1}, "plane": true}'
     -> {"name": "explosion", "cost": {"particles": 96, "lights": 1, "decals": 0, "draw_calls": 0,
         "sound_s": 1.1, "flash_hz": 1.0}, "module": "cx.effect(\"explosion\", at, ...)", ...}
   ```

   Then in the module: `cx.effect("impact", hit_at, Args::new())?;` when a shot lands;
   `cx.effect("explosion", at, Args::new().num("radius", 1.0))?;` when a creep dies; and for the
   tower that catches fire, `cx.spawn(Spawn::new("group").position(p).effect("fire",
   Args::new().num("radius", 0.4)))?` with `cx.delete(id)` when it is put out.

2. A builder of a 3D survival game wants grass fire that spreads with the wind and that rain
   puts out. It writes `elements.json` with `{"tags": {"grass_patch": "grass", "tree": "wood"}}`,
   then in its module on a lightning event: `cx.effect("lightning", strike_at,
   Args::new().flag("strike", true))?;` and reads the rules' side from events:

   ```rust
   for e in cx.take_events() {
       match e.name.as_str() {
           "element.burnt" => { cx.delete(Id(e.data.get("id").as_u64()))?; }
           "element.ignited" => { cx.sound("alarm", None, 1.0)?; }
           _ => {}
       }
   }
   ```

   Before shipping it asks `specula call elementa_check '{"ignite": [[10, 0, 4]], "ticks": 1800,
   "wind": [3, 0, 0]}'` and is told, without running the game, how many things would burn, how
   far, and the worst step's work against the limits.

**How a game's rules trigger one.** A module: `Cx::effect` (a cue), `Spawn::effect` (a
component), and the Elementa ops. Lex: a live run's `present` rules already spawn world
entities with any component (LEX.md, "Presentation"), so a `vfx` with an entry and args works
the day the component takes args; one-shots from Lex come with a `cues` map in `present`
(`{"died": {"effect": "explosion", "args": {...}}}`), in a later stage. A hosted game in Rust
calls the engine's API with the same three things. A timeline's vfx track takes the component.

## How an entry is verified

**Measured, for every entry, by tests that run over the whole table** (so an entry is tested by
being there, as in `specula-formae`):

- it composes at its defaults, at every corner of its args box and at 32 seeded points inside
  it, in both variants (3D and `plane`), and each composed effect passes `Effect::parse` and a
  round trip;
- `cost(args)` equals what the composed effect says (`peak`, work, fill, lights, decals);
- `peak_particles` within `max_per_effect` and `overdraw` within `fill_cap` at every corner;
  `flash_rate` at most 3 at every corner (an error fails the test);
- a one-shot ends: evaluated just after its declared end time it has no live particle, its light
  is out, its sound has ended;
- the evaluated live count at 16 times across its life never exceeds the predicted peak;
- its flash energy (for the governor) is computed and within (0, 1] for entries that flash;
- its sound recipe parses in `specula-audio`, renders within 10 s, and meets its declared
  loudness within 1 LU with a true peak at or under −1 dBFS (rendered in the test, off any
  engine);
- the bytes of the whole table's composition at defaults are held by a golden hash, so any
  drift is a decision;
- in 2D, no composed particle moves along Z;
- the eight old built-ins compose byte for byte as `library.rs` holds them;
- the document's table is written from the crate's and a test holds them equal.

**Looked at, for every entry, before it is called done:** `vfx_preview` filmstrips at named
moments (onset, peak, tail; for loops, three moments of the steady state), in 3D on the neutral
stage and in 2D under an orthographic camera, at default args and at two corners; a contact sheet
per family under `gallery-full/`. The lane looks first and says what it saw in each frame and
what it is unsure of; a model that did not take them checks them (AGENTS: `sight-skeptic`;
rules.md 9). A frame with the iGPU's numbers (`perf_frame` `gpu_passes.particles`) for ten
instances of each family's heaviest entry.

**Elementa, by tests:** two runs with the same seed hash the same every tick; a save at T and a
load continue bit for bit; a line of wood nodes burns at the speed its numbers predict; a wet
node does not catch; stone stops it; downwind spreads faster than upwind by the ratio the model
says; fire melts ice and cold puts fire out; the limits hold on a forest of 20,000 nodes (the
burning count never passes its limit, a step's work never passes its limit, the left-out count
is reported); events reach a module at the next tick; `elementa_check`'s prediction equals a
run's outcome. Then a live check in Rust in `tools/examen/src/native.rs` (rule 16): a project
with a module that lights a field and reads the events, played by `specula run`, its saves and
its hashes.

## Where it lives

| What | Where | New or changed |
|---|---|---|
| The table, args, roles, aliases, nearest, catalogue, compose, cost | `crates/specula-effectus` | new crate (std + `specula-core`, `specula-scintilla`, `specula-elementa`) |
| Behaviour: nodes, materials, spread, cold, wet, blast, strike, wind, its save codec and hash | `crates/specula-elementa` | new crate (std + `specula-core`); in `SIMULATION` with the determinism `clippy.toml` |
| Beams, flat particles, orbit and inward motion, the plane variant, wind drift, new textures | `crates/specula-scintilla`, `crates/specula-gpu/shaders/particle.*` | changed (E1 to E8 below) |
| `vfx` component `args`, `to`; name resolution through files and the table; one-shot cues; the flash governor; the `effects` save section | `crates/specula/src/vfx.rs`, `vfx_tools.rs`, `savegame.rs` | changed |
| `effectus_list`, `effectus_get`, `effectus_play`; `elementa_info`, `elementa_check` | new `crates/specula/src/effectus_tools.rs`, `elementa_tools.rs`; each with access in `authority::access`, a family and a catalogue line (`toolscope.rs`) | new |
| Elementa in the tick, its section, events to modules, module ops | `crates/specula/src/lib.rs` (one call in `advance_clock_ticks`), `logic/handler.rs`, a new `crates/specula/src/elementa.rs` | changed / new |
| File kinds `effects/*.json`, `elements.json` | `crates/specula/src/project.rs`, `project_kinds.rs` | changed |
| SDK | `crates/specula-sdk/src/module.rs`: `Cx::effect`, `Cx::element`, `Cx::ignite`, `chill`, `wet`, `blast`, `strike`; `Spawn::effect`; an `Args` builder | **new ops on the existing request channel: no change to the ABI** (`sound` was added the same way) |
| A new project's pages | `notes/how.md` gains two lines: `effectus_list` and `elements.json` | changed |

## What it does not do

- No fluid simulation, no volumetric rendering, no distortion or refraction (none exists in the
  renderer: above).
- No full-screen flash and no camera shake by the engine.
- Elementa does not model chemistry, pressure, oxygen or real temperatures: its heat is a ratio
  and its fuel is seconds of burning, chosen so that an agent can predict it, not to match a
  thermometer.
- Elementa does not destroy, damage or change anything in the world by itself (until and unless
  question 1 says otherwise): it tells the rules.
- The engine never flashes more than three times a second for any args, and no setting turns
  that off.
- In 2D: no decal pass (a flat particle stands in, up to 10 s), effects draw over blended sprites
  whatever their layer, and a light shows only on lit sprites.
- Particles in a wind take the wind as it is now for all their life (a drift in closed form);
  when the wind changes fast, a cloud of smoke moves as one (a stateful simulation would not).

## The changes to Scintilla, sized

Each keeps particles a closed-form function of time and keeps the one instanced draw.

| | Change | Why | Size (lines, estimate) |
|---|---|---|---|
| E1 | **Beam emitters**: a path from the emitter to a target, cut into 4..64 segments displaced by seeded midpoint displacement (`jag`), with up to 8 branches, reshaped `reshape` times a second; each segment drawn as **one particle at its middle stretched along it** (the vertex shader already builds a quad along `r.c.xyz` of length `size` + its length: particle.vert lines 31 to 42), so no shader change. The flash check counts a beam's area as length × width | lightning, arcs, lasers, tracers | 700 with tests |
| E2 | **Flat particles**: a `facing` of `camera` (now), `up` (a quad in the emitter's XZ plane: a shockwave on the ground, a ripple), `plane` (the emitter's XY: 2D marks) | rings, ripples, 2D decals | 250 (one flag in the record, a branch in `particle.vert`, the SPIR-V compiled by hand and committed; a window check after) |
| E3 | **Orbit and inward motion**: an angular speed about the emitter's axis (closed form: the ballistic position turned by ω·age), and `direction: "inward"` (towards the centre: charge-ups) | whirlwind, portal, charge_up | 250 |
| E4 | **A target on the component and the cue**: `to` (a point) or `to_entity`, hashed only when present so existing worlds hash as before | beams | 150 |
| E5 | **New built-in textures**: `beam`, `bubble`, `shard`, `drop`, `streak`, `leaf`, `chunk`, `crescent`; decals `frost`, `splat`, `soot` | cold, impact, shield, debris | 400 |
| E6 | **Instances without an entity** (cues) in `Vfx`, with an end, a follow entity, their decal and sound, at most 256, saved in a section | one-shots | 600 (engine side) |
| E7 | **The plane variant**: spawn points and velocities kept in the local XY plane | 2D | 80 |
| E8 | **Wind drift**: the current wind × age × a per-emitter `wind` factor added to position (closed form; smooth when the wind changes smoothly) | smoke, rain, snow, leaves | 120 |

## The build plan

Stages are small enough to review one at a time. Each ends with its tests passing, its gate
(`cargo run -p specula-examen -- gate`), its pictures looked at and handed to a checker, and a
note in this document of what was measured.

| Stage | Adds | Tests | Pictures | Size (lines) |
|---|---|---|---|---|
| **1a** | `specula-effectus`: the table's types (entry, args with units and ranges, roles, aliases, kinds), `nearest`, the catalogue text, `compose` and `cost`; entries `fire`, `smoke`, `explosion` (with its scorch decal, its light and a generated boom), `sparks`, and the eight old built-ins as entries byte for byte | the whole-table tests above (corners, cost equals effect, flash, peak, end, sound loudness, golden hash, the old built-ins, the document's table) | none (pure crate) | 1,800 |
| **1b** | The engine takes it: the component's `args`, names resolved through `effects/*.json` then `/vfx` then the table; `effectus_list`, `effectus_get`; `vfx_preview` and `vfx_check` take `{effect, args}`; the `effects/` file kind; `notes/how.md` | tool tests (bounds, ceilings, access, family), a world with every stage-1 entry hashes the same with effects on and off | filmstrips of the four entries at onset, peak and tail | 1,200 |
| **1c** | One-shot cues: `Cx::effect`, `effectus_play`, cue instances with decal and sound, the `effects` save section, sight packets list cues, the flash governor | a module's cue plays and ends by itself; save and load show the same frame; the governor dims the fourth explosion in a second and reports it; cues never change `world_hash` | a burst of explosions, before and after the governor | 1,200 |
| **2** | E1 beams, E4 targets, the `beam` texture: `lightning`, `arc`, `laser`, `bolt` | flash at every corner (the hard case), a beam follows a moving target, a beam's cost | each at three moments; an arc held still and moving | 1,400 |
| **3** | E2 flat particles, E3 orbit and inward, E7 the plane variant, E8 wind drift; the 2D variant of every entry so far; the ground ring of `explosion` | no Z motion in 2D; orbit closed form against stepping; a window check (`window_check.py`) after the shader change | every entry so far in 2D; a shockwave from above and the side | 1,000 |
| **4** | The rest of the cosmetic table (cold, wind, weather, water, dust, magic, impact, heal, trails, ambient), E5 textures, one family file each | the whole-table tests pick them up | a contact sheet per family, 3D and 2D | 2,500 |
| **5** | `specula-elementa`: nodes, materials, heat, fuel, wet, phases, spreading with wind, limits, save codec, hash; `elements.json` kind | the Elementa tests above, pure | none (pure crate) | 2,200 |
| **6** | Elementa in the engine: the tick, the save section, the change feed, events to modules, module ops and SDK calls, `elementa_info`, `elementa_check` (on a worker: `Engine::offload`), `fire` with `spread` | save and load; events at the next tick; prediction equals the run; limits under a 20,000-node forest; engine-thread guard | none needed | 1,400 |
| **7** | Elementa's look: burning things drawn as `burning` (start time from `since`, so frames repeat), charred and frozen as decals over the thing's box, thinned nearest first | frames repeat; the look's cost within budget for 512 burning nodes | a field burning in 3D and a tile-world burning in 2D, at three times | 800 |
| **8** | Cold and wet in full: `chill`, `wet`, rain wetting its area, fire drying and melting, water freezing | fire meets ice; rain puts a fire out | a pond freezing; rain on a fire | 900 |
| **9** | `blast` (pushes, heat, events), wind zones pushing bodies and leaning fire, `push` | pushes go through the physics bridge; a body in a zone drifts at the predicted speed | a blast among crates | 1,000 |
| **10** | `strike` (lightning conducts through metal and wet; ignites at the point) | a chain of metal nodes all shocked within the bound | a strike on a fence | 600 |
| **11** | Lex: `present` cues; Elementa's events as Lex events | a Lex run plays a cue and hears `element.ignited` | none | 600 |
| **12** | Fuel fields: a tile map's tiles and grass patches as fuel by tile id or density, so a field burns cell by cell | bounds; 2D and 3D alike | a meadow burning | 1,200 |
| **13** | The measurement: a comparison job that needs effects (`evals/`), with the library and without, written before it is measured | the harness's | none | job file only |

About 16,000 lines in all, of which 4,200 are stage 1.

**What can run at the same time without touching the same files.**

- **Elementa's pure crate (stage 5) beside everything of stages 1a to 4**: it is a new crate that
  Effectus only names. It needs nothing from them; Effectus's `behaviour` field can name its
  types once stage 5 has merged (until then a behaviour is a name and args, validated later).
- **Stages 2 and 3 in one lane, after 1a**: both change `effect.rs`, `eval.rs` and `flash.rs` of
  Scintilla, so not two lanes. They may run beside 1b and 1c, which change the engine's
  `vfx.rs`, `vfx_tools.rs` and `logic/handler.rs`, not Scintilla.
- **Stage 4 split by family** across lanes once 2 and 3 have merged: each family is its own file
  (`crates/specula-effectus/src/forms/<family>.rs`, as `specula-formae/src/forms/` does), and
  only the family list in the table is shared (one line each: merge by hand).
- **Stage 6 after 1c** (both change `logic/handler.rs` and the SDK); stages 7 to 10 one at a
  time after 6, since each changes `crates/specula-elementa` and `crates/specula/src/elementa.rs`;
  stage 11 after 6, beside 7 to 10 (it changes `lex_live`).

## Questions only the owner can answer, with the answer I would choose

1. **Does a behaviour change the world by itself, or only tell the rules?** I would choose: it
   only tells the rules (events, and state the rules ask for), in M6. Why: no new write path
   (AGENTS rule 13), every outcome is the game's, and a builder sees in its own code why a crate
   vanished. An opt-in `on_burnt: "delete"` can come later as a named exemption if the
   measurement shows builders writing the same three lines every time.
2. **Do the eight built-ins become library entries of the same names?** Yes, byte for byte at
   their defaults (a test holds it): nothing old changes and every old name gains args.
3. **Blood:** ship `blood_hit` with its colour an arg and no gore at all? I would ship it: games
   need hits that read, the colour makes it any creature's, and a game rated for children sets
   the colour or leaves it out. No dismemberment, no gibs, ever, without the owner's word.
4. **A project's own effects as files** (`effects/<name>.json`) beside the world's `/vfx`
   library? Files, as sounds and recipes are: cheaper for a cold builder than a tool call (the
   comparisons' finding that requests cost), and editable by a human. `/vfx` stays.
5. **Lightning and the three-flash rule.** Real lightning flickers faster than three times a
   second; the engine never will, for any args, and offers no switch to allow it. I would keep
   it so (WCAG 2.3.1 is the engine's floor already: VFX.md).
6. **Which units does the world's wind have?** `world_env.wind.strength` runs 0..4 and today only
   sways foliage. I would define strength 1 as 4 m/s (a gentle breeze, Beaufort 3), so 4 is
   16 m/s (a near gale), and say it in FOLIAGE.md; the foliage's look does not change.
7. **2D by default when the game is 2D.** I would have a project's game file say
   `"view": "2d"` once, and every entry take its 2D variant there unless told; until such a word
   exists, `plane: true` in the call.
8. **Sounds made by the library.** I would have every entry with a sound generate its recipe from
   its args, and let a project name its own recipe instead (`"sound": "my_boom"`). Why: an effect
   without its sound is half an effect, and the recipes are data a project can copy and change.
9. **The flash governor dims, it does not drop.** When one-shots together would pass three
   flashes a second, the extra ones play without their brightening parts and are reported. I
   would choose dimming over dropping: the game's event still shows and is heard.
10. **The names**: Effectus for the library, Elementa for the behaviour, tools `effectus_*` and
    `elementa_*`. The lead can decide this one.

Questions 2, 4, 6, 7, 8, 9 and 10 the lead can decide; 1, 3 and 5 touch what the engine is
(destruction by itself, violence, safety) and are the owner's.

## What the probe showed

A headless engine built from this branch's base (release, RTX 4090 Laptop GPU; not run on the
integrated GPU), port 7820, `--settings off`. One `world_batch`: a flat cutout sprite 4 × 3 m at
z = 0 (blue), a flat blended sprite 2.5 × 3 m at z = 0 (red), the built-in `fire` at z = 0 over
the cutout, at z = +0.5 in front of it, at z = −0.5 behind it at its edge, at z = 0 over the
blended sprite, and `sparks` in the open; one `sight_frame` with `view_2d` (centre [2, 0],
7 m high, 960 × 540). Seen in the frame (the lane's own reading; not yet checked by another
model; the frame is kept outside the repository, `C:/lv/lanes/fx/probe/2d_probe.png`):

- the fire coplanar with the cutout sprite is **faint and washed out**: its soft edge (0.12 m)
  fades it against the sprite's depth, as predicted. So the 2D variant sets `soft` to 0, or
  puts the effect a little in front (z + a few centimetres);
- the fire 0.5 m in front of the cutout draws whole;
- the fire behind the cutout is **cut at the sprite's edge**: hidden over the sprite, drawn past
  it. Cutout sprites do hide effects behind them by depth;
- the fire over the blended sprite at the same z draws whole over it (no depth from blended
  sprites);
- the sparks fall and streak under the orthographic camera as in 3D.

So particles already work in a 2D game; what the 2D variant needs is E7 (no motion along Z),
`soft` 0 and a small z offset, and E2 for marks; nothing in the drawing path.
