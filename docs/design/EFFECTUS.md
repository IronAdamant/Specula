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
`impact` and `sparks` are entries of the table, and the old names gain args. They were first
built byte for byte the effects `library.rs` holds at their defaults; **since 2026-11-24 they are
free to change** (the picture check found the old looks not good enough). **Sepulcra keeps its
look by carrying its own copies** (`games/sepulcra/assets/effects/<name>.json`, whole effects,
found before the table), and a test holds that every effect Sepulcra plays composes byte for byte
what it did before the library existed (`every_effect_sepulcra_plays_composes_byte_for_byte_as_before_the_library`,
its reference pinned in `crates/specula/tests/data/sepulcra_effects_before.json`). A saved world of
another project that names an old built-in looks different once the table changes them (effects
are cosmetic and never hashed); a project that wants the old look copies the effect.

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
| lightning | `lightning` (`lightning_shot`) | oneshot | `from_height` m 30 (0..300), `reach` m 10 (0.1..100), `temperature` K 30,000 (8,589..30,000), `power` W/m 7.12e5 (3.9e5..1.3e6), `strikes` count 2 (1..3), `turn` deg 16 (0..about 38.8), `scatter` m 0 (0..50), `width` m 0.1 (0.005..1), `branches` count 3 (0..8), `branch_depth` count 2 (1..2), `lean` deg 20 (0..45), `fade_top` ratio 0.15 (0..0.5); the drawn width held at 0.1 of the line's length and the glow at 0.3; refused (`governor_missing`) until the flash governor exists and the drawn width follows the live length | P L (D, the scorch, and S, `thunder`: deferred, "Lightning, as numbers", "Also left out") | `strike`: deferred to stage 10 (same) | E1, E4, L3 |
| lightning | `arc` (zap, electric, `lightning_stream`) | beam | `reach` m 1 (0.05..30), `temperature` K 30,000 (8,589..30,000), `turn` deg 16 (as `lightning`), `restrike` s 1.5 (1.0..10), `width` m 0.003 (0.0005..0.3), `glow` m 0.05 (0..0.3), `branches` count 0 (0..8), `branch_depth` count 1 (1..2), `scatter` m 0 (0..5), `duration` s none (0.1..1,000, the `arc`'s own); the drawn width held at 0.1 of the line's length and the glow at 0.3; refused (`governor_missing`) until the flash governor exists and the drawn width follows the live length | P L | `strike`: deferred to stage 10 ("Lightning, as numbers", "Also left out") | E1, E4, L3 |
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

## The table as built

Stage 1a (`crates/specula-effectus`): nine entries, the four of stage 1 (`fire`, `smoke`,
`explosion`, `sparks`) and the other old built-ins (`embers`, `motes`, `trail`, `dust_puff`,
`impact`). The table below is written from the crate and held by a test
(`crates/specula-effectus/tests/doc_table.rs`); every entry also takes the common arguments
(`size`, `intensity`, `seed`, `plane`; `light` with a light, `sound` and `volume` with a sound,
`duration` for a loop) and one colour argument per role. Where it differs from the design's table
above, this one is what is built:

- `fire`'s `embers` defaults to 0 (a brazier or a torch throws few); `campfire` and `bonfire`
  set it.
- **How the looks are made (2026-11-24, lane `m6-effectus-look`).** Each entry is composed from
  a model of what it physically is, written beside it in its module: fire as a buoyant diffusion
  flame (flame length as size^0.8, speeds and times as its square root, more tongues rather than
  bigger ones), smoke as an entraining plume (puffs widen and thin as they rise), sparks as hot
  ballistic bodies streaked by their speed, an explosion as a pressure front, a fireball and a
  rising cap of smoke on three timescales. Colour comes from temperature (`heat.rs`: Newton's
  cooling through the role colours, brightness falling with it). The particle textures they use
  are functions in Scintilla's `textures.rs` (`flames`, `puff`, `streak`, `chunk`); no picture
  is drawn by hand.
- A colour role may not share an argument's name: `fire`'s smoke colour is the role `soot`, and
  `explosion`'s are `cloud` (its smoke) and `rubble` (its debris).
- `explosion`'s ground ring is dust thrown out along the ground (`shockwave`) until E2 gives it a
  flat ring (stage 3).
- **The explosion is one flash as a whole, under the measured check too** (2026-11-28, lane
  `m6-fx`, the ninth builder). It failed the measured check at its defaults at all eight seeds
  (8 flashes a second over 23% to 38% of the view, over white at about 1 s), though every part
  but the dust and the debris passed alone. Measured frame by frame at the check's view (the eye
  3 m from the centre, at ground height): its particles came to ten screens of fill, past the
  frame's cap of four, so the cap's thinning by each particle's hash dropped and restored large
  dark puffs from frame to frame; the dust skirt (reaching 3.1 to 4.4 m), sparks and debris
  passed through the eye (one particle at the eye is a screen of fill); and the charring shell's
  own puffs faded out while the smoke's faded in over the same pixels. Now: the shell is the
  smoke's first second (no `char` emitter: the smoke is born at 0.03 s round the fireball with
  the shell's heat ramp over its first 0.15 of life, then the cloud), the skirt is held back by a
  drag of 8 (1.6 to 2.1 m) and thinner (alpha 0.45, at most 1 m across), the debris is thrown at
  2.5 to 5.5 m/s within 50° of the vertical and is 0.04 to 0.12 m (it was 4 to 9 m/s, 65°, 0.09
  to 0.29 m), the sparks are held back by a drag of 3.5. Peak fill at the check's view 10.3
  screens to 3.1; it passes at every seed (at most 2.2% of the view; the grenade 0.4%). Where the
  eye stands inside the blast (radius 3 m and more, or size 10) it still fails: not narrowed, an
  ignored test names them.
- `fire`'s `spread` and `explosion`'s `blast` name their Elementa behaviour in the composite;
  nothing runs it until Elementa is in the engine.
- `size` scales an entry as Froude scaling does: lengths by `size`, times by its square root (so
  speeds by the square root and gravity unchanged), so a large fire rises and a large blast falls
  as large ones do. Every number is held inside Scintilla's limits, and a number held is said in
  the composite's `notes`.
- **An entry keeps the flash rule by its own formula** (2026-11-27): no entry needs the
  composer's repair at its defaults, at any corner of its numbers or over 150 drawn sets a word
  (a test; 2,000 a word in an ignored one), and the probe's sweep of 1,500 drawn sets a word,
  harsh colours among them, needed no repair either (the table under "The look, round 4"). The
  repair (fade in, then grey a red or dim, last leave a part out, each said in `notes`) stays
  as the composer's last line for a project's whole effect files and is a fault of an entry if it
  ever acts on one.
- **A colour given is never moved, stop by stop** (the lead, 2026-11-27 and 2026-11-28). The
  library's own colours keep the rule's saturated red out **by their own values**: every role's
  own colour and every constant an entry draws with has a red share under the hold's (the fire's
  ember is #a05b08, not #a02808), so the hold changes nothing at the library's colours and a
  colour a step off its own draws a step off, at the same flash rate (a test, every entry and
  role). The hold is still there, **per colour stop**: a stop no given colour reaches (the
  composition at the library's own colours has it the same) is held exactly as it is with no
  colour given, and a stop a given colour reaches (the call's, the palette's, the gore
  setting's, or one the entry made from it) is drawn as given, bit for bit, on every emitter;
  giving one colour changes no other stop, emitter or light (a test, every entry, role and harsh
  colour). If a composition then flashes, **whose fault it is is tested:** the given colours are
  put back to the library's own one at a time (then together), and only if the flash goes so is
  it the caller's: the composition is drawn as composed and its `notes` say so in fixed words
  (`RED_GIVEN`, or `FLASH_GIVEN` for a flash of brightness) naming the role and its colour with
  Scintilla's measured figure, and the caller's check (`vfx_check`, `effectus_get`, an agent's
  own spawn or set, measured on its own thread) refuses it. Any other flash would be the
  library's fault: a test over the drawn sets (150 a word, and 2,000 by hand) fails on one, and
  on a note that blames a colour whose reset does not cure it.
- **Black is black: no colour is added to a key at compose time** (`heat::curve_of`; the lead,
  2026-11-28). A curve is its stops' colour at each key's θ times the curve's own brightness
  there, and nothing else. That brightness is θ^power and, where the two cooling laws act on the
  library's own keys (never brighter than the key before, never darker than θ⁴ of the first),
  a gain in linear light worked out from the library's own stops alone and kept with the curve
  (`heat::Ramp`): it belongs to the curve as its `power` does and acts the same on every colour.
  So the library's defaults are drawn exactly as the laws made them (the table's golden hash did
  not move), a key a caller's colours alone reach is the cooling model of those colours (a black
  given is black at every key it reaches, a white given for the first stop is white at θ = 1),
  the default given explicitly is the default, and a colour a step of a byte off a default draws
  at most a step off it in every key (an offset added at compose time did that before, and drew
  a caller's black as the library's lifted glow). A key no given stop reaches is the library's,
  byte for byte. A role the entry also draws times a gain over one is said in the table below
  (fire's `soot` is the smoke's tail × 1.6, the explosion's `cloud` its haze × 1.25): one step
  of such a role is up to two steps of that colour.
- `cost` answers the fill at `vfx_check`'s own view (8 m) and at a view that frames the effect
  whole (two and a half times its reach): at its defaults and as every alias each entry passes
  `vfx_check` at 8 m, and at every corner its framed fill is within one screen. A 30 m blast seen
  from 8 m is many screens of fill by nature; the frame's fill cap thins it.
- A generated sound's loudness is held where the synthesiser meets it under its −1 dBFS peak
  ceiling: a fire from −40 to −25 LUFS, an explosion from −24 to −20, an impact from −30 to −20.

<!-- effectus-table: begin -->
| Family | Entry (aliases) | Kind | Its own args (unit default (range) nature source) | Colour roles | Parts | Behaviour |
|---|---|---|---|---|---|---|
| fire | `fire` (`torch` (radius 0.08, height 1.2, carried 1), `campfire` (radius 0.35, smoke 0.3, embers 0.3), `bonfire` (radius 1.6, smoke 0.4, embers 0.6), `brazier`) | loop | `radius m 0.16 (0.03..5) physical own`, `height ratio 1 (0.3..3) look own`, `smoke ratio 0 (0..1) look own`, `embers ratio 0 (0..1) look own`, `flicker ratio 0.22 (0..0.6) look own`, `carried bool false choice own`, `spread bool false choice own` | `core` #ffe6b0, `flame` #ff902a, `ember` #a05b08, `soot` #2e2a28 (also the smoke's tail × 1.6) | P L S B | ignite (`spread`) |
| smoke | `smoke` | loop | `rate /s 7 (0.5..40) look unsourced`, `darkness ratio 0.5 (0..1) look unsourced`, `rise m/s 0.4 (0..3) physical unsourced`, `spread m 1.5 (0.2..10) physical unsourced`, `night ratio 0 (0..1) look own` | `body` #5a5e64, `tail` #4a4e56 | P | none |
| smoke | `steam` | loop | `rate /s 10 (1..40) look unsourced`, `rise m/s 1.4 (0.2..5) physical unsourced`, `radius m 0.1 (0.02..2) physical unsourced` | `vapour` #f4f6f8 | P | none |
| explosion | `explosion` (`blast`, `boom`, `grenade` (radius 1.2, debris 16)) | oneshot | `radius m 2 (0.2..30) physical unsourced`, `smoke ratio 0.6 (0..1) look unsourced`, `debris count 24 (0..200) look unsourced`, `fireball ratio 1 (0..1) look unsourced`, `shockwave bool true choice unsourced`, `scorch bool true choice unsourced`, `scorch_s s 30 (1..3600) look unsourced`, `blast bool false choice own` | `core` #fff4d8, `flame` #ffb347, `ember` #e2801c, `char` #5a2a18, `cloud` #4a4542 (also the smoke's haze × 1.25), `soot` #221c1a, `rubble` #3e3632, `dust` #8a8072 | P L D S B | blast (`blast`) |
| sparks | `sparks` | loop | `rate /s 90 (1..400) look unsourced`, `speed m/s 3.75 (0.5..12) physical unsourced` | `hot` #fff0b0, `cool` #ff902a | P | none |
| sparks | `welding` | loop | `rate /s 45 (1..200) look unsourced`, `speed m/s 2.2 (0.5..8) physical unsourced`, `brightness ratio 1 (0.2..2) look unsourced` | `arc` #dce8ff, `hot` #fff0b0, `cool` #ff902a | P L | none |
| fire | `embers` | loop | `rate /s 8 (0.5..60) look unsourced`, `rise m/s 0.7 (0..4) physical unsourced` | `core` #ffd27a, `flame` #ff921f, `ember` #c26f0c | P | none |
| magic | `motes` (`aura`, `glimmer` (rate 3)) | loop | `radius m 0.55 (0.1..5) look unsourced`, `rate /s 7 (0.5..60) look unsourced` | `glow` #ffffff, `fade` #a8b8c0 | P | none |
| trail | `trail` (`ghost_trail`) | loop | `width m 0.4 (0.05..3) look unsourced`, `life s 1 (0.2..4) look unsourced` | `wisp` #ffffff, `fade` #9aa4a8 | P | none |
| dust | `dust_puff` | oneshot | `radius m 0.35 (0.05..5) physical unsourced` | `dust` #9c937e, `shade` #5b6470, `grit` #7d7564 | P | none |
| impact | `impact` (`hit`) | oneshot | `radius m 0.3 (0.05..3) physical unsourced` | `spark` #ffffff, `cool` #c8d8e0 | P L S | none |
| blood | `blood_hit` | oneshot | `radius m 0.25 (0.05..1.5) physical own`, `amount ratio 1 (0..2) look unsourced`, `mark_s s 60 (1..3600) look unsourced` | `blood` #7a0a0a, `dark` #3c0404, `dust` #9a948a | P D S | none |
<!-- effectus-table: end -->

### The look, round 4 (2026-11-27, lane `m6-effectus-look`)

Every particle texture and decal the entries use is a function in Scintilla's `textures.rs`
(`flames`, `blaze`, `billow`, `wisp`, `shard`, `drop`, `glare`, `streak`, `burn`, `splatter` and
the older ones); no entry draws on an image a person made. Where a look is weak, the mend is in
the mathematics of its model or its texture.

**Each entry's light, and why.** A light's range is where its intensity falls to a twentieth
(r = sqrt(I / 0.05)), written divided by `size` because the common `size` multiplies a light's
range when it scales the entry; the intensity is not in physical units (the engine's sun and
point lights are not), so each law below is the engine's own estimate fitted by eye on the
reference stages and said as such.

| Entry | Intensity | Why |
|---|---|---|
| `fire` (and its aliases) | 0.6 × A(S) × `height`, S = `radius` / 0.16 × `size`; A(S) = S^1.8 up to a brazier (S ≤ 1), S^1.2 above; at most 1,000 | The flame's projected area as drawn (radius × flame length, L ~ S^0.8 by Heskestad's law) up to a brazier; above it a compromise, said: the full law would let a bonfire outshine the sun on the ground around it. One law for `radius` and `size` (a fire of radius 1.6 m lights as a brazier at size 10, a test). 0.6 at a brazier is the most that leaves the ground under it orange, not cream, by day. The ceiling of 1,000 (the effect format's) is reached only past a drawn radius of about 31 m with the tallest flames. It breathes at the flame's puffing frequency, 1.5/√D (D the base's diameter; a bonfire 3.2 m across: 0.84 a second), held at 2.6 a second where a small fire would puff faster. |
| `explosion` (and its aliases) | 40 × S² up to the natural radius (S = `radius` / 2 × `size` ≤ 1), 40 × S above, × (0.25 + 0.75 `fireball`) below a full fireball; dims over 0.6 s; at most 1,000 (reached at S = 25: `radius` 30 at `size` 1.67 or more) | The fireball's glowing area up to the natural radius; above it linear, a compromise (a 30 m blast at the area law would white out a yard). One rise and one fall: at most one flash a second at every radius and size (a test). |
| `welding` | 0.2 × `brightness` | An arc's light is hard and small-ranged; its waver (2.8 changes a second, at most a half) is under the rule. |
| `impact` | 0.12 for a quarter of a second, reaching sqrt(0.12 / 0.05) = 1.55 m at every radius and size | The glow's, a few centimetres up: it lights what is beside the blow, not the yard; a larger hit is not a brighter one (its glow scales down as the burst grows), so its light reaches no further. |
| others | none | Smoke, steam, sparks, embers, motes, the trail, the dust puff and blood_hit bring no light of their own. |

**What follows a physical law, and what is the engine's own estimate.** Laws: flame length as
size^0.8 (Heskestad), speeds and times as its square root and `size` as Froude scaling (lengths
by `size`, times by its square root); colour from temperature by Newton's cooling through the role
colours, brightness as θ^power and, on what the library draws, never below θ⁴ of the first key (radiance as T⁴; worked out on the library's own colours and kept as the curve's brightness, the same for a colour given); sparks,
drops, debris and grit ballistic under gravity and drag (evaluated exactly by Scintilla);
blood's spray as a sheet that breaks into drops (Rayleigh-Plateau) and its stain waiting for the
drops' ballistic landing time from 1 m; **a fire's puffing**, f = 1.5/√D (Cetegen and Ahmed, as quoted
in research note R8-C3; Zukoski's 0.5 √(g/D) within 4%), which sets its light's breathing and the rate
of a large fire's sheets (their rate falls as 1/√D from radius 0.4 m, each living as much longer, so
that as many are alive), so that what varies over a large area varies as a real flame does and fast
change is left to what is small on the screen. The engine's own estimates, labelled where they are made:
how much slower the eddies are that swirl a large fire's sheets, embers and smoke and the steam's puffs
(their curl field changes slowly where it is, as turbulence carried with a plume does: Taylor's frozen
turbulence; the factors are held by the measured flash check, not measured);
every light's intensity (above); a tongue's size as L^0.48 (fitted by eye: more tongues, each
smaller); the blend from tongues to sheets between radius 0.4 m and 1 m; a lit cloud thinning as
1/sqrt(`size`) past the natural size (its fill grows as size^1.5, not size², a compromise of look
and cost); the opacity of a flame as its emissivity (blend 0.55); a burn's albedos (char about
0.05 to 0.09, ash about 0.3).

**Particles and fill at the ends.** For each word, with its own numbers and `size` all at their
minimum, at the defaults, and all at their maximum (flags and colours at their defaults, gore
on): the peak particles alive, the fill at `vfx_check`'s reference view (8 m, 1280 × 720, 50°)
and at a view that frames the effect whole (two and a half times its reach), measured by the
crate's own `Cost` (the probe's `costs`):

<!-- costs: begin -->
| Word | Set | Peak particles | Fill at 8 m (screens) | Framed fill (view m) | Light I | Light range m | Flash /s |
|---|---|---|---|---|---|---|---|
| fire | min | 8 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| fire | default | 41 | 0.02 | 0.01 (11) | 0.60 | 3.46 | 0.0 |
| fire | max | 743 | 459.37 | 0.01 (1882) | 1000.00 | 100.00 | 0.0 |
| smoke | min | 5 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| smoke | default | 66 | 0.34 | 0.01 (49) | 0.00 | 0.00 | 0.0 |
| smoke | max | 760 | 452.41 | 0.07 (634) | 0.00 | 0.00 | 0.0 |
| steam | min | 2 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| steam | default | 17 | 0.01 | 0.00 (19) | 0.00 | 0.00 | 0.0 |
| steam | max | 68 | 25.97 | 0.00 (580) | 0.00 | 0.00 | 0.0 |
| explosion | min | 41 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| explosion | default | 124 | 0.72 | 0.00 (104) | 40.00 | 16.00 | 1.0 |
| explosion | max | 508 | 2644.84 | 0.01 (4074) | 1000.00 | 100.00 | 1.0 |
| sparks | min | 1 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| sparks | default | 108 | 0.00 | 0.00 (36) | 0.00 | 0.00 | 0.0 |
| sparks | max | 480 | 0.15 | 0.00 (706) | 0.00 | 0.00 | 0.0 |
| welding | min | 5 | 0.00 | 0.00 (8) | 0.04 | 0.09 | 0.0 |
| welding | default | 45 | 0.00 | 0.00 (19) | 0.20 | 2.00 | 0.0 |
| welding | max | 184 | 0.07 | 0.00 (387) | 0.40 | 28.28 | 0.0 |
| embers | min | 16 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| embers | default | 38 | 0.00 | 0.00 (21) | 0.00 | 0.00 | 0.0 |
| embers | max | 193 | 0.37 | 0.00 (767) | 0.00 | 0.00 | 0.0 |
| motes | min | 2 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| motes | default | 24 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| motes | max | 209 | 4.71 | 0.01 (189) | 0.00 | 0.00 | 0.0 |
| trail | min | 41 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| trail | default | 41 | 0.01 | 0.01 (8) | 0.00 | 0.00 | 0.0 |
| trail | max | 27 | 33.10 | 0.06 (186) | 0.00 | 0.00 | 0.0 |
| dust_puff | min | 30 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| dust_puff | default | 39 | 0.07 | 0.02 (17) | 0.00 | 0.00 | 1.0 |
| dust_puff | max | 61 | 99.26 | 0.00 (2126) | 0.00 | 0.00 | 0.0 |
| impact | min | 42 | 0.00 | 0.00 (8) | 0.12 | 0.02 | 0.0 |
| impact | default | 42 | 0.00 | 0.00 (17) | 0.12 | 1.20 | 0.0 |
| impact | max | 42 | 6.56 | 0.00 (1732) | 0.12 | 100.00 | 1.0 |
| blood_hit | min | 31 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| blood_hit | default | 125 | 0.01 | 0.00 (96) | 0.00 | 0.00 | 0.0 |
| blood_hit | max | 219 | 12.91 | 0.00 (1820) | 0.00 | 0.00 | 1.0 |
| torch | min | 35 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| torch | default | 35 | 0.01 | 0.01 (8) | 0.21 | 2.03 | 0.0 |
| torch | max | 68 | 2.96 | 0.00 (235) | 4.97 | 9.97 | 1.0 |
| campfire | min | 59 | 0.00 | 0.00 (8) | 0.01 | 0.48 | 0.0 |
| campfire | default | 103 | 0.13 | 0.00 (66) | 1.53 | 5.54 | 0.0 |
| campfire | max | 127 | 78.64 | 0.01 (898) | 72.98 | 38.20 | 1.0 |
| bonfire | min | 164 | 0.00 | 0.00 (8) | 0.18 | 1.90 | 0.0 |
| bonfire | default | 268 | 0.95 | 0.00 (164) | 9.51 | 13.79 | 1.0 |
| bonfire | max | 276 | 210.59 | 0.01 (1255) | 452.14 | 95.09 | 1.0 |
| brazier | min | 8 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| brazier | default | 41 | 0.02 | 0.01 (11) | 0.60 | 3.46 | 0.0 |
| brazier | max | 743 | 459.37 | 0.01 (1882) | 1000.00 | 100.00 | 0.0 |
| blast | min | 41 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| blast | default | 136 | 0.99 | 0.01 (111) | 40.00 | 16.00 | 1.0 |
| blast | max | 544 | 6997.28 | 0.03 (4074) | 1000.00 | 100.00 | 1.0 |
| boom | min | 41 | 0.00 | 0.00 (8) | 0.00 | 0.30 | 0.0 |
| boom | default | 136 | 0.99 | 0.01 (111) | 40.00 | 16.00 | 1.0 |
| boom | max | 544 | 6997.28 | 0.03 (4074) | 1000.00 | 100.00 | 1.0 |
| grenade | min | 76 | 0.00 | 0.00 (8) | 0.04 | 0.48 | 0.0 |
| grenade | default | 104 | 0.27 | 0.00 (66) | 14.40 | 9.60 | 1.0 |
| grenade | max | 110 | 21.60 | 0.00 (663) | 240.00 | 39.19 | 1.0 |
| aura | min | 2 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| aura | default | 24 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| aura | max | 209 | 4.71 | 0.01 (189) | 0.00 | 0.00 | 0.0 |
| glimmer | min | 10 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| glimmer | default | 10 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| glimmer | max | 10 | 0.24 | 0.00 (189) | 0.00 | 0.00 | 0.0 |
| ghost_trail | min | 41 | 0.00 | 0.00 (8) | 0.00 | 0.00 | 0.0 |
| ghost_trail | default | 41 | 0.01 | 0.01 (8) | 0.00 | 0.00 | 0.0 |
| ghost_trail | max | 27 | 33.10 | 0.06 (186) | 0.00 | 0.00 | 0.0 |
| hit | min | 42 | 0.00 | 0.00 (8) | 0.12 | 0.02 | 0.0 |
| hit | default | 42 | 0.00 | 0.00 (17) | 0.12 | 1.20 | 0.0 |
| hit | max | 42 | 6.56 | 0.00 (1732) | 0.12 | 100.00 | 1.0 |
<!-- costs: end -->

The camera at 8 m is inside the largest settings (a fire of radius 5 m at size 10 is 100 m
across): their fill there is hundreds or thousands of screens by nature, and the framed column is
what the entry holds.

**The fill cap holds for the framed view.** At every corner and over the drawn sets, the framed
fill (the camera far enough back to see the whole effect) is within one screen (a test). A camera
inside a large effect (a bonfire at size 10 seen from 8 m is hundreds of screens of particle
pixels) is not held by the entry: the frame's fill cap in the engine thins the nearest and
largest particles first, so such a view costs the cap and looks thinner than the framed one.

**Stage 1b, the engine** (`crates/specula/src/effectus.rs`, `effectus_tools.rs`, `vfx.rs`):

- The `vfx` component takes `args` (`{"effect": "explosion", "args": {"radius": 1}}`): at most
  32, each a number, a boolean, a short text (a colour) or `[r, g, b]`; hashed only when present,
  so every world without them hashes as before. The write policy's effect rules check them
  against the entry (`invalid_effect_args`) and name the nearest words for an unknown name.
- A name is found in `assets/effects/<name>.json` (the file kind `effectus`), then `/vfx`, then
  the table; the eight old built-in names stay the table's, as before. While the write policy
  lends the project files away from a writer, the effect rules still read the effect files and
  the palette: the policy reads them once per change of the files into one immutable, shared
  `effectus::Effects`, and a lend is a pointer's copy (`effectus::lend`; a thread-local, because
  a module's own requests reach the rules from inside the module host with nothing but the
  world's handle, and the world may hold no field for it, AGENTS rule 13).
- An effect file is parsed where it is read (the project watcher's thread) and kept by its text.
  **A write never composes, and is judged only by what is the same whenever it is asked** (the
  lead, 2026-11-25, after the engine side's second review measured a `world_batch` of 64 torches
  holding the engine thread 497 ms, and the particle lane's second review showed a verdict made on
  a worker deciding writes and captures by its timing): names, units and ranges
  (`effectus::check`), and the analytic flash rule only where it needs no composition (a world
  effect under `/vfx` played with params, and a `vfx_set` change against the instances already
  playing it: `specula_scintilla::flash`, a pure function of the effect and the params, at most 64
  a write). A library entry or a project effect played with params is accepted on its names,
  units and ranges; **the rule's figure for a composition is worked out where it is made (on a
  worker) and kept with it, and reported** (`vfx_info`'s `rule_flashing`, the frame's problem
  "this effect flashes by the rule: N a second against 3"), **never a gate.** Nothing is ever
  pending a flash verdict: an instance waits for its composition only, and **the guarantee that a
  player is not shown a flash is the governor's** (stage 1c). An argument set inside its ranges
  that then fails to compose shows as not drawn, with the composition's words, in the frame's
  problems (the regression table's row "in-range arguments nobody composed"). **An agent's own
  call gets its refusal off the engine thread:** its connection thread composes and checks, before
  the call is handed over, what a spawn, a set, each op of a batch, a preview's and a check's
  subject play (`effectus_compose::on_caller`), up to 16 compositions (the dearest measured is
  17 ms), 64 flash checks and 110 million units of measuring a call; it refuses a composition
  that fails (`invalid_effect_args`) or what flashes (`photosensitive`, with the figures, and in a
  batch `op`). The check it runs is one function, `effectus_compose::caller_flash`: the analytic
  rule (`flash_hz`, `limit_hz`), then the particle lane's measured check (docs/design/VFX.md, "The
  measured check"), which covers **one instance, still, at the reference view (3 m), at the
  world's exposure, with its asset textures' own pixels**, and says so in its answer (`measured`,
  `exposure`, `area_pct`, `flashes`; `flash_unverified` with `estimate` and `max_work` past its
  ceiling). It is an author's tool: **only the governor (stage 1c, not built yet) will be able to
  say that nothing that flashes is shown.** An entry or a built-in at its default params is held
  by the library's own tests over its arguments instead of being measured at each call
  (`every_entry_passes_the_measured_check_at_its_defaults`, at the worst of eight seeds; **one
  entry fails it today and is listed there: `explosion` and its aliases**, over white at about
  1 s, 8 flashes a second over 9% to 38% of the view; the bonfire and steam were mended on
  2026-11-28 by the puffing law and slower eddies; until the explosion is, an agent's spawn of it
  at its defaults is accepted unmeasured). Past the budget the rest are accepted
  checked for names, units and ranges only and wait to be composed on a worker, as a module's
  writes do, and the answer's `effect_note` says how many were checked, how many by the analytic
  rule only and how many wait (`effects_checked`, `effects_unmeasured`, `effects_waiting`; always
  for a batch). **Nothing on the engine thread
  composes:** one file composes (`effectus_compose.rs`: a worker's job, or the caller's thread),
  and `tests/engine_thread_guard.rs` refuses a composing call anywhere else.
- **A composition is keyed by the name and its arguments without `seed` and `volume`**
  (`effectus::split`): neither changes what is composed (the seed varies an instance's pattern,
  the volume its sound's gain), so a thousand torches with a thousand seeds are one composition.
  Each instance plays its particles and its light with its own seed. **Its sound is not played
  yet** (stage 1c): the stored composite's sound recipe is made with seed 0 and the volume's
  default gain, so stage 1c must take each instance's own `seed` and `volume` again (its
  arguments, `Split::seed` and `Split::volume`) when it plays one, or every torch sounds alike at
  one volume. An instance's key is worked out **once when its arguments change** and kept by the
  effect library (by entity id, checked each pass by a hash of its arguments made where they are):
  per tick and per frame an instance allocates nothing (`tests/effects_alloc.rs`: 2,000 instances
  with arguments, 100 ticks, no allocation). A composition is made once per key, **off the engine
  thread** (the effect library asks, the engine offloads it, the answer comes back in a cheap
  `then`), at most 8 jobs of the library's on the workers at once (compositions and flash checks
  together, the rest waiting oldest first: a flood of distinct compositions never floods the
  queue), kept in one shared store (at most 512) that the refresh, the preview and the caller's
  thread all read, and held by the world's effect library until a file or the palette changes.
  **An instance whose composition is not ready is not drawn for a frame or two**, and a capture
  waits for it as for a texture. **What a capture shows once everything is back does not depend on
  when a worker returned:** particles are evaluated in closed form at the frame's time from the
  instance's own start (a late composition draws the effect at its true age, bursts that fired
  before it came back included); a composite's decal lies from the effect's start; and a moving
  instance's track is recorded **from its first tick whether or not its composition is back**
  (at most 128 samples an instance, dropped as soon as a composition says the effect keeps
  nothing where it was born), so a late composition draws the whole trail (held by
  `a_frames_particles_are_the_same_whatever_the_workers_speed`, which compares the frame record's
  particles, and by the gate's run with every worker late).
- At most 256 compositions are held for what a world plays; when full, those no instance plays
  any more go first (least recently needed, then by key), never all at once, and instances still
  past it are not drawn and are said, by path, in `vfx_info`'s library problems and each frame's.
- Text from a file reaches an agent only under its own field (`project_says`, in refusals and in
  `vfx_info`'s `project_effects.problems`): at most 200 characters, control characters dropped, a
  quoted word at most 32; never inside the engine's sentence.
- **Gore is the project owner's choice** (the owner, 2026-11-24): `assets/style.json`'s
  `"effects": {"gore": "on" | "off" | "#rrggbb"}` (recoloured), **unset in a new project**. The
  style is where it lives because every project has one under its assets (a hosted game such as
  Sepulcra has no game file), the effects already read their colours from it, and a change of
  it re-composes (it is part of what a composition is made from) while, like colour, it is never
  hashed. An entry marks its blood and gore parts (`specula-effectus`'s `entries::GORE`: emitter
  names, and `"decal"`; a whole project effect lists its own, `"gore": [..]`); `off` leaves them
  out, recoloured gives them (a gore decal too) the colour at their own brightness, and **unset leaves them out and
  the answer (`world_spawn`'s `effect_note`, `effectus_get`, `vfx_check`) says, in the engine's
  fixed words, that the project has not chosen and its owner should be asked, with the one call
  that sets it** (`gore`, `gore_set`); `vfx_info`'s `project_effects.gore` is the one line of
  the project's state. The engine never asks a person and never blocks. **An effect keeps its own
  timing whatever the setting:** two players with different settings share a world, so an effect
  that ends must end at the same tick for both. When a part left out outlasted every part kept, a
  copy of it that nobody sees keeps the time (`specula_effectus::GORE_KEEPER`: never evaluated,
  drawn or counted in the light's fade); an effect that is all gore, with gore off or unset, has
  no particles, no light, no decal, no sound and no shake, and its `ends_after` is the one it has
  with gore on. The colour is six digits (`#rrggbb`) in both readers of the style (an alpha is
  refused, never read as unset). Tests hold it over every entry of the table with all its parts,
  and with its first emitter only, marked as gore, through the same code path an entry with blood
  takes (on, off, unset and a colour: the same end; off and unset: nothing seen); over a one-shot
  project file all of blood with a red light; in the engine's frames (nothing drawn, no light, the
  same end tick); and a test fails if an entry whose name, line or emitters say blood, gore,
  gibs, viscera or the like is not in the gore list (the table has none yet: the look lane brings
  `blood_hit` and its kin). Sepulcra's is on. **Not wired yet:** a player's own choice in its place at
  run time would come from the project shell's saved player settings (a game file's setting
  named `gore`, `crate::shell`'s `Settings`) through a `Game` method read by the effect
  library's refresh, overriding the style's value before the fingerprint.
- A component plays the composition's particles, light and decal (the scorch lies level under
  the effect's origin, from its start, **turned by the entity's yaw** as its particles are, never
  tilted; until 2026-11-25 it always lay along world +Z). **A decal's variant is the instance's
  own, chosen at play time:** a composition's decal may carry `decal_variants: {cols, rows,
  mirror}` (`specula_effectus::DecalVariants`: its texture rect is an atlas of `cols × rows`
  cells, `mirror` doubling them by a flip in x); the engine takes `hash(instance seed, "decal")`
  through `specula_core::hash`, the cell is that mod the cells (in reading order) and the mirror
  the next bit, the same in the world, a preview and a capture; with none the decal is drawn
  whole. (The seed is not part of a composition's key, so an atlas cell picked when composing
  would make every scorch the same.) An entry's code sets `Made::decal_variants`; its sound plays with a cue (stage 1c, not built). The
  instance's seed is its params' seed mixed with its own `seed` argument (or a project file's);
  `vfx_preview` and `vfx_check` of `{effect, args}` show what the world would play for the same
  call, seed included.
- `effectus_list` and `effectus_get` (family `effectus`, read-only, answered on the caller's
  thread); `vfx_preview` and `vfx_check` take `{effect, args}`. A new project's `notes/world.md`
  says how a module plays one.

## Each number's source

Status: **round 2, text only; nothing below is built.** Round 1 (written 2026-12-10, lane
`m6-fx-numeri`) was reviewed (`C:/lv/lanes/rev-fxnum/1/REPORT.md`, verdict "fix first": eight majors,
fourteen minors). This round rewrites it on the lead's decisions of 2026-12-10. **Round 2 reviewed**
(`C:/lv/lanes/rev-fxnum/1/round2.md`: all 8 majors met; "fix first" on four small points), its fixes
made by a finisher, to be checked by the lead from the diff: each piece of the schema built by the
item that first produces it, the literal guard's Rust rule, a `Calculated` source's filed tag, the
filed-id grammar against the real library, D's seed at A's time, `deg`, an `Owed` against its
provisional constant, `Value::At`'s units, the reviewer's corrected figures, the drawn
`flame_length`, and `colour_k_*`'s source. What changed in round 2, by round 1's findings (in
brackets below where each is met):
the flame's colour temperature is a measure only (`colour_k_*`), and `flame_k`, the argument round 1
proposed, a later text item, G [1]; the default heat release
rests on a flame length L₀ that is owed, worked out by a new item, L, before C [2]; the torch's row is
corrected [3]; C's golden-hash test is split and given seeds that can fail [4]; a physical argument
is taken before `size`, and every measure says what is drawn [5, 9-11]; the literal guard reads the
templates, which take their numbers by placeholders [6]; an argument's nature is declared, never read
from its unit [7]; filed ids have a grammar, and the check finds the section [8]; the minors 12 to 22;
and room for what the lightning and wind text needs (its own review, `rev-fxnum2/1`, finding 6).

The owner, 2026-12-10: "as for effects like lightning, fire, wind blow and all. Good to see it in code
but also. I'd like you to use numbers as well so you have something to generate them in the near
future as well for any games, not just for me but for other people too", and, of the lead's reading:
"your reading of 'use number' is correct... I know you will easily be able to get physical
measurements through calculations." The reading: each effect is a named thing with a table of named
numbers, each with a unit, a range, a default and a source (a research file's row, or "the engine's
own" with its reason or its calculation), which an agent starts from by name and changes by numbers,
as the shape library works for shapes.

What the table as built already has: a name, aliases, and every argument's unit, default and range
(`table::Arg`), read by `effectus_list` and `effectus_get`. What it lacks, and this section adds: a
source on any number; physical arguments (kW); the model's internal numbers by name; physical outputs
reported before building. Lightning and wind are another writer's item on this schema (1(i)).

Every number below was read from the code (file and line on branch `m6-fx` at `96a9ab30`), from a
filed research file (by the id grammar of 1(a)), or from the review of round 1, or is worked out here
and marked **(calculated)**; this round's calculations are kept in the lane's scratch folder
(`C:/lv/lanes/fxnum/2/r2.py`, beside the reviewer's `check.py` and `reach.py`). J11, J12, J13 and J18
are filed on this branch; R8-C3 and R8-C5 are filed on the working line only (`m6-una`) and come
across before B and D are coded (part 4).

### 1. The schema

**(a) Every argument declares its nature, and every number has a source.** `table::Arg` gains:

- `nature: Nature`, **declared by the entry, never inferred from its unit** [7] (the field cannot be
  `kind`, which is the entry's `loop`, `oneshot` or `beam`):

  | Nature | What it is | Its unit | What it must carry |
  |---|---|---|---|
  | `physical` | a quantity of the thing itself: a length, a time, a heat release, a temperature, a current, a power a metre, an angle a source measures, a count of the thing's own parts that a source measured | an SI unit or SI multiple: `m`, `s`, `m/s`, `/s`, `hz`, `kW`, `K`, `kW/m2`, `W/m`, `kA`; `deg`, the degree accepted for use with the SI, where a filed or calculated source measures the angle (a wind's direction); or the SI's unit one, written `ratio` (a radiated fraction) or `count` (a flash's strokes) | `means`: a `Filed` or `Calculated` source saying which physical quantity it is (fire's `radius`: half of J11-4's base diameter D); `Unsourced` only in an entry on the unsourced list |
  | `look` | a knob of appearance: a multiplier on a natural size, how much smoke, a colour, a rate of particles, an angle that only orients what is drawn, how long it plays | any unit (`ratio`, `count`, `colour`, `db`, `/s`, `deg`, `s`, `m/s` and the rest) but `class` | no `means` |
  | `choice` | a switch, a seed, or a count that selects (a variant, a pattern) | `bool`, `count` | no `means` |

  So a rate in `/s` or an angle in `deg` is `look` unless a source says what physical quantity it is.
  An angle in `deg` is `physical`, with `means`, where a filed or calculated source measures it: a
  wind's direction orients the simulated wind (Elementa's lean, the Sepulcra wind stone's push), not
  only what is drawn, so it is physical with the source that gives it; an angle that only orients
  what is drawn (a flipbook's turn, a spray's cone drawn by eye) is `look`. **A count belongs by what it counts:** the thing's own parts as a source measured them (a
  lightning flash's strokes, J13) are `physical`, unit `count`, with `means`; how many of a drawn
  part the look wants (puffs, tongues) is `look`; a count that picks (a variant's index, the seed) is
  `choice`.
- `means: Option<Source>`, for a physical argument only (above).
- `source: Source`, for the default, and `range_from: Source`, for the range (they differ often: a
  default chosen by eye inside a range set by a budget). As item A built them, a boolean's and a
  colour's `range_from` is a `Limit`, the format's: `a switch: true or false` (`table::BOOL_RANGE`)
  and `sRGB #rrggbb, each channel 0 to 255` (`table::COLOUR_RANGE`). An `Own` may say that no
  reason was ever written (`table::OWN_UNWRITTEN`, which prints `own` as every `Own` does): it is
  the engine's choice, not a number that claims a source, and every such number is listed, entry by
  entry, by a test (`the_numbers_whose_reason_was_never_written_are_exactly_the_list`), so that the
  list only shrinks on purpose.
- `narrowed: Option<Narrowed>`, a range a choice narrows (1(g)).

Each definition of this schema is built by the build item named for it in part 4, with the test that
first holds it; the definitions stand here whole so that every item builds to one schema.

```rust
pub enum Source {
    /// A filed research file's section, and words of the row read there (the grammar below).
    Filed { file: &'static str, section: &'static str, row: &'static str },
    /// Worked out by a stated calculation: the formula, naming every filed id and constant it uses.
    /// It contains at least one filed tag (`J11-4`, `R8-C5/C5-3`) that resolves under the grammar
    /// below: what it was calculated from. A calculation from nothing filed is `Own`.
    Calculated(&'static str),
    /// The engine's own, with its reason.
    Own(&'static str),
    /// A limit of the engine or of a format (Scintilla's, the effect format's), by name.
    Limit(&'static str),
    /// Not sourced yet: the entry is on the unsourced list.
    Unsourced,
}
```

**The grammar of a filed id** [8]:

- **The file id** has the form `[A-Z][0-9]+(-[0-9A-Z]+)*`: `J11`, `J12`, `R8-C3`, `R8-C5`, and in
  the library as it stands also `R10-A`, `R10-MATH`, `R7-2A` and `R7-00`, which the pattern must
  match. A file `docs/research/library/<file>.md` (not a `.verify.md`) has as its id **the longest id
  of that form, read from the start of its name, that is followed by `-` and a lower-case letter**
  (`J11-fireballs-and-flames.md` is `J11`; `R7-2A-Q8-footfalls.md` is `R7-2A-Q8`, so `R7-2A` is
  `R7-2A-quadruped-body-bulk-Q1-Q8.md` alone). A cited file id must be the id of exactly one file,
  whose `.verify.md` (`<file>.md.verify.md`, or `<file>.verify.md` as R10's are written) exists beside
  it: the checker's verdict. **An id that names two files is refused by name**, listing both; in the
  library on the working line (`m6-una`) those are `R8-D3` (`R8-D3-drinking-vessel-proportions.md`
  and `R8-D3-vessel-forms-MPRG-1998.md`), `R7` (`R7-blocked-downloads-ALL.md` and
  `R7-blocked-downloads-ALTERNATIVES.md`) and `R7-CHECK` (`R7-CHECK-animals.md` and
  `R7-CHECK-rest.md`). Checked against the file lists of the working line and of this branch: every
  other file has one id, and four files have none (`R7-3b-`, `R7-4b-` and the two `R7-5b-` files,
  whose ids end in a lower-case letter), so they cannot be cited; no number here cites them. A row
  its checker marked unverifiable is never a `Filed` source: **this is held by review only**, by no
  test (the verify files' verdicts are prose, not a form a test reads).
- **The section id** is the id that follows a heading's `#`s and an optional `Table`: `## J11-4.`
  gives `J11-4`, `### Table J11-4a.` gives `J11-4a`, and `## C3-1.` in R8-C3 gives `C3-1`. **A
  section id has the id form**, the file id's, its last part perhaps ending in one lower-case letter
  (`J11-4a`), **and is not the file's level-1 title** (`# R8-C3.` is R8-C3's title, no section of
  it). **A heading that is not an id is not a section** (`## Sources`), though it ends the section
  before it. **Except a numbered level-2 heading**, which is the one heading not of the id form that
  is a section: a heading `## <n>. ` whose `<n>` is digits alone (`[0-9]+`) followed by a full stop
  and a space is the section `<file id>-<n>` of its own file, the file id being the file's own and no
  other (G1's `## 6. Wave height against wind, and the Beaufort table` is the section `G1-6`), where
  the file has no heading of the id form for that id; where it has both, the id-form heading is the
  section. A number that names two numbered headings in one file is refused, naming the lines of
  both. `Resolved.numbered` says that a section was found by its number. A heading whose number is
  not followed by a full stop and a space is not of this kind and stays no section, as today:
  `## 6.1 Volcano slopes by type` (F1), `## 5b. Plastics and everyday objects` (I3) and
  `## 3.1 File C10` to `## 3.5 to 3.7` (R7-3). An id-form heading, a short one such as R8-C3's
  `## C3-1.` included, is read as before. A section's text runs from its heading to the next heading of the same or a higher
  level. **A section heading that appears twice in one file is refused**, naming the lines of both.
  A table
  that is not a heading (R8-C3's bold "Table C3-1a") is cited by the section it sits in, with its
  name as the row.
- **The row** is **the opening words of a table row's first cell, of a list item, or of a bold
  phrase** in the section's text, as written (read after the `|`, after the list marker, or after
  the `**`; the cited files need no reading past an opening bracket or label), **at least two words
  and six characters** (so `the` and `0.2` cannot pass); words in the middle of a sentence or of a
  cell are not a row: `Same, simplified` (J11-4, a table's first cell), `Table C3-1a` (R8-C3, C3-1,
  a bold phrase), `L = 0.2126 R + 0.7152 G + 0.0722 B` (R8-C5, C5-3, a list item), `Note 3` (R8-C5,
  C5-2, a list item's bold phrase). **A row that opens two row heads is refused, naming both**, as an
  id that names two files is (`General flash` opens both of C5-2's `General flash:` and `General
  flash and red flash thresholds:`). Every row this section cites was checked so against the files
  (J11 on this branch, R8-C3 and R8-C5 on the working line). Nothing is cited from the note under
  C5-3's matrix.
- **The printed tag** is the section id where it begins with the file id and a dash (`J11-4`), and
  `<file id>/<section id>` otherwise (`R8-C3/C3-1`). So `Filed { file: "J11", section: "J11-4", row:
  "Same, simplified" }` prints `J11-4`, and `Filed { file: "R8-C3", section: "C3-1", row: "Table
  C3-1a" }` prints `R8-C3/C3-1`.

**What is not a source.** The design's own text, the first table (2026-11-24), another entry and "the
emitter's own" are not `Source`s. A number the design chose is `Own` with the reason it gives (the
first table's numbers that were built are the engine's own, part 3). A field Scintilla fills when a
template leaves it out is Scintilla's, named in that crate as the sRGB transfer is (2.4), and is not
an entry's number; an entry that writes a value into such a field has a constant with its own source.

**The unsourced list.** `Unsourced` is a label, never a default: it says the work is owed, as
FABRICA's "not sourced" does. A test holds, entry by entry, the arguments and constants that still
carry it. Once an entry is built its row may only shrink; a new entry (lightning, wind) arrives with
its own row, written in its own commit [22].

**`table::Default` gains `Auto(&'static str)`:** a default worked out from the entry's own physical
arguments by the named formula (`fire`'s `heat_release`, 2.2). An `Auto` never reads a common
argument (`size`, `intensity`): it is the default of the effect at `size` 1 [5]. It prints `auto`,
and the value it came to is one of the entry's measures.

**(b) The model's own numbers are named constants.** Today they are literals in the composers. Each
becomes a `table::Constant`:

```rust
pub struct Constant {
    /// `<entry>.<part>.<field>`: `fire.flames.rate`, `fire.cooling.flames.k`, `fire.light.brazier`.
    pub name: &'static str,
    /// One number, or the ends or keys of a pair or a curve, as the code uses them.
    pub values: &'static [f64],
    pub unit: Unit,
    /// The law it is multiplied by, in words: "√L", "n", "radius" ("" when none).
    pub times: &'static str,
    pub source: Source,
}
```

An entry gains `constants: &'static [Constant]`. **The name is mechanical:** the entry, the emitter
(or `light`, `cooling.<curve>`, `law`), and the emitter's field as Scintilla's format names it, so an
agent that reads a composed effect (`effectus_get` with `full`) finds the constant behind any number
by the field it sits in. The Rust item that holds it may be named as the code likes
(`FLAMES_RATE`); its `name` is the mechanical one. An arithmetic guard (a floor against division by
nothing, a rounding to 1/1000, a byte step of 1/255) is not a number of the model and is not named;
2.4 lists the guards, so that a reader knows they were looked at.

**A composer and its templates hold no number of the model** [6]. About half of 2.4's constants are
written today inside the JSON templates (`r##"..."##`) that `format!` fills, not in Rust. Two ways
were weighed:

- **placeholders:** every number in a template is a named placeholder (`"emissive": {f_em}`), bound
  in the `format!` call to its constant;
- **matching:** a template keeps its numbers, and the guard finds a constant of the same value for
  each.

**Chosen: placeholders.** Matching cannot tell a number written back from a number read: a literal
put back with its constant's own value matches and passes, and the golden hash does not move either.
With placeholders the guard asks that a number be absent, which a number written back is not.

**The guard** (B, test 2) reads `fire.rs` and `heat.rs` as text (and each entry's file once that
entry is sourced):

- **Rust tokens.** Every numeric literal outside comments, `Constant { .. }` initialisers and
  `#[cfg(test)]` code is one of 2.4's listed guards, each listed by its literal and the expression
  it sits in (`1e-3` in `.max(1e-3)`). A literal with no listed row fails, and so does a listed row
  the file no longer has. **As built after review rev-fxb/1:** a `Constant { .. }` initialiser is
  exempt only inside a `const` or `static` item at the file's top level, never inside a function's
  body; a `#[cfg(test)]` exemption ends where the one item it marks ends (a `mod` or a `fn` at its
  closing brace, any other item at its `;`); a row also says how many times its expression stands
  whole in the file (not inside a longer name or number: `s.max(1e-3)` is not found in
  `hs.max(1e-3)`), and any other count fails naming the row. **Exempt by rule, and so not listed:** an integer literal that is an index
  (`a[0]`, `a[2]`, `(n - 1)` as the last key's index, `heat.rs:64`), an array's length (`[f32; 3]`,
  the `3` of `[1.0; 3]`) or a range's end (`0..n`, `heat.rs:63`); and the entry's `Entry`/`Arg` table
  (`num("radius", .., 0.16, 0.03, 5.0)`, `fire.rs:72-76`), whose numbers are the arguments' and
  carry `Arg.source` and `range_from` (1(a)). The 0s and 1s that are not numbers of the model are
  listed the same way: a comparison with nothing (`b > 0.0`), a complement (`1.0 - b`), a floor at
  the default fire, whose scale is 1 by definition (`n.max(1.0)`, and the comparison `s <= 1.0`), an
  identity factor (a hold's scale of 1, the uncarried sway), a floor at nothing, and a value held to
  its unit range (`.clamp(0.0, 1.0)`, `.min(1.0)`); any other 0 or 1 is a constant. **Which is
  which** follows (b)'s rule above: a number of the model is a `Constant`; an arithmetic guard, a
  structural identity or a hold to a range by definition is a guard row. So, read from the code
  (each a guard row by its expression and line unless it says constant):
  - `fire.rs`: in `hold()` (`:418-430`), the nine factors `1.0` (identities: the hold only clamps)
    and the minimums `0.0` (floors at nothing); the lifetime's floor `0.01` (`:418`) is **a
    constant**, `fire.hold.*`'s least lifetime (Lim: the effect format's own, `specula-scintilla`
    `effect.rs:636`); smoothstep's `.clamp(0.0, 1.0)` (`:445`); `(x * 1.6).min(1.0)` (`:253`), a
    channel held at its top (the 1.6 is `fire.smoke.tail_gain`); `(sm / 0.25).min(1.0)` (`:263`), the
    ramp held at full (the 0.25 is `fire.smoke.rate`'s); `s <= 1.0` (`:318`); the uncarried sway
    `(1.0, 1.0)` (`:131`); the white `[1.0; 3]` (`:436`); `unwrap_or(2.2)` (`:385`) is **a constant**:
    it reads `fire.bed.emissive`'s 2.2;
  - `heat.rs`: in `n.clamp(2, 16)` (`:54`, `:135`), the 16 is **a constant**, `heat.max_keys`
    (`MAX_KEYS`), and the 2 a guard row (a curve has at least its two ends); `.clamp(0.0, 1.0)`
    (`:102`, `:227`) and `.min(1.0)` (`:100`, `:182`, `:207`, `:224`, `:225`, `:235`, `:278`, `:291`,
    `:338`), each a channel held to its range; the white `[1.0; 3]` (`:61`, `:136`).
- **Templates.** In every string literal of the file, with `{{` and `}}` read as braces and each
  `{placeholder}` taken out, every JSON number must stand in one of these structural forms:
  - `"direction": [0, 1, 0]`: straight up;
  - the two 0s of `"gravity": [0, {..}, 0]` and of `"offset": [0, {..}, 0]`: a vector along y only;
  - a curve's first key's place 0 and its last key's place 1 (`[0, {..}]`, `[1, {..}]`; a quoted
    placeholder counts as the key's value, so the colour curves' `[0, "{core}"]` and `[1, "{tail}"]`
    are key ends), and the value 0 at either end of an `alpha` curve (`[0, 0]`, `[1, 0]`: born and
    dying unseen);
  - `"rotation_deg": [0, 360]`: any angle;
  - `"fps": 0`: each particle keeps the one frame it starts on (`random_start`).

  Any other number (a flipbook's 4 × 4, a priority, an emissive, a key's place inside a curve) is a
  placeholder bound to a constant. **As built after review rev-fxb/1:** a string is read value
  after value, not only its first: at its top level placeholders and commas between items, each a
  value or a `"key": value` member, so a fragment (`{space}, "emissive": 3.4`) and two objects in
  one string are read whole; a brace that is no `format!` placeholder (a name, a position or
  nothing, with an optional `:spec`), or a token left over, makes a string with a digit one the
  guard cannot read, which fails by name. A string that begins with a word other than JSON's own
  (`true`, `false`, `null`) is prose (a source's words, a description) and is not read.
- **Numbers from elsewhere** (as built after review rev-fxb/1). A numeric `const` or `static` (a
  number, or an array, slice or tuple of numbers) declared in any other file of the crate and read
  by `fire.rs` or `heat.rs` fails, unless the guard's list `LIMITS_READ` names it with its reason;
  so does an all-capitals item read by a path into Scintilla or the core (`fx::MAX_SIZE`), which the
  list names today: Scintilla's six limits that `hold()` holds each emitter to. A `Constant` is read
  by its name and is no such number. A use of the standard library's `f64::consts` or `f32::consts`
  (`std::`, `core::`, or imported) is read as a literal, which a guard row must cover.
- **What the guard does not see, by design.** It is a net for a number written back by habit, not a
  proof against one hidden on purpose. An integer as an array's length (`[(); 30].len()`) or a
  range's end (`(..30).end`) is exempt by the rule above, whatever it stands for. A byte or char
  literal (`b'\x1e'`, `'\u{1e}'`) is read as a character, not a number. A string's length
  (`"abcd".len()`) is a count of its characters, which the guard does not count. A number inside
  prose, parsed out of it (`"x30"[1..].parse()`), is prose's (a string that begins with a digit is
  read as a template, and its number found). A constant of the standard library's number types
  (`f64::EPSILON`, `f32::INFINITY`) is not one of `consts`, and is not read. Each of these stays in
  the guard's own test as a form it passes, so that a change that starts seeing one is noticed.
- **Every `Constant` the file defines is in its entry's `constants`**, and no constant's name is
  defined twice in the crate's code outside its tests (an inline `Constant` that took a listed name
  would hide a second value under it).
- **Seeds that must fail:** `26.0` written back in Rust in place of `fire.flames.rate`; `"emissive":
  3.4` written back in a template in place of its placeholder, with the constant's own value (the
  guard fails on the number's presence); a listed guard row whose expression the file no longer has.

**Owed numbers.** A number the model needs and nobody has worked out is not a `Constant`, which
always has values. It is an `Owed`:

```rust
pub struct Owed {
    /// The name the constant will take: `fire.law.flame_length_ref`.
    pub name: &'static str,
    pub unit: Unit,
    /// What must be worked out, in words.
    pub what: &'static str,
    /// The item of this document that owes it.
    pub by: &'static str,
    /// The provisional constant it will replace, by that constant's name, or `None` when the
    /// composer needs no number before it is worked out.
    pub replaces: Option<&'static str>,
}
```

An entry gains `owed: &'static [Owed]`. No composer and no measure reads an owed number: it has none.
The constants page (1(e)) lists each as `owed`, with `what`, `by` and what it replaces. Where a
composer needs a number before it is worked out, that number is a `Constant` with an `Own` source
saying it is provisional, named `<the owed name>_provisional` (`lightning.channel.glow_provisional`),
so that **the two never share a name**, and the `Owed` row's `replaces` names it. When the owing item
delivers, the `Owed` row and the provisional constant go, and a constant with the `Owed`'s name takes
the item's source. Fire's one owed row, `fire.law.flame_length_ref` (L₀), is written by B (its
`replaces` is `None`: no composer reads L₀ before C) and goes with item L, which delivers it.

**(c) An entry reports its measures before it is built,** as the shape library reports a shape's
measures: physical outputs computed from its arguments in closed form, with no composition. An entry
gains `measures: fn(&Args) -> Vec<Measure>`:

```rust
pub struct Measure {
    /// snake_case. A measure of a parameter that is not an argument names it: `thunder_delay(d)`.
    pub name: &'static str,
    pub unit: Unit,
    /// Of the effect at `size` 1, from the arguments as given (an `Auto` default worked out first).
    pub given: Value,
    /// Of the effect as drawn: with `size`, and with every hold the composer makes; `None` when it is `given`.
    pub drawn: Option<Value>,
    /// The formula, in one line.
    pub formula: &'static str,
    pub source: Source,
    /// Said where a formula is outside its source's stated range, or a hold makes the drawn value
    /// differ from the law's; `None` otherwise.
    pub outside: Option<String>,
}

pub enum Value {
    Num(f64),
    /// The ends of a range, where a filed number is a range (a radiated fraction).
    Range(f64, f64),
    /// An sRGB colour, printed `#rrggbb` (unit `colour`).
    Colour([u8; 3]),
    /// One word of a closed list the measure names (unit `class`, which no argument may take).
    Class { is: &'static str, of: &'static [&'static str] },
    /// A function of a parameter that is not an argument, at the measure's own listed points
    /// (at most 8): (the parameter's value, the measure's value). `param_unit` is the parameter's
    /// unit (`m` for a distance d); the value's unit is the measure's own `Measure.unit` (`s` for
    /// `thunder_delay(d)`).
    At { param: &'static str, param_unit: Unit, points: Vec<(f64, f64)> },
}
```

**As built for `Colour`, `Class` and `At`** (lightning's L1, `table.rs`; `Num` and `Range` come with
item C). The code names the enum `MeasureValue` (`args::Value` is an argument's). Its printing is
`to_json(unit) -> Result<Json, MeasureError>`, `unit` the measure's own, and it calls `check()`
first, so a value written as a literal that the constructors would refuse is never printed. The
unit is the one 1(i) allows a kind: `colour` for a `Colour`, `class` for a `Class`, one of 1(a)'s
physical units for an `At`'s value; any other is refused (`wrong_unit`). The shapes: a colour
`"#rrggbb"`, **lower case** as an argument's colour prints (`hex_of`), so a pin written upper case
(L5a's `#A2BBFF`) is compared by its three bytes, never as text; a class `{"is": word, "of":
[words]}`; an `At` `{"at": param, "points": [{"param": x, "param_unit": u, "value": y, "unit":
v}, ...]}`, each point with both units. `check()` refuses, each with a code and the part it is
about (`MeasureError`): a class with an empty list (`empty_class`), a word named twice in it
(`repeated_class_word`) or a word not in it (`not_in_class`); an `At` with an empty parameter name
(`empty_param`), a parameter unit that is not physical (`param_unit_not_physical`: `class` is a
`Class` measure's only, 1(i)), no point (`no_points`) or more than 8 (`too_many_points`), a point
whose parameter or value is not finite (`not_finite`, naming `points[i]`), and parameters that do
not strictly increase (`params_not_increasing`, naming `points[i]`).

- **Given and drawn** [5, 9-11]. A physical argument is given for the effect at `size` 1. A measure
  reports the effect as given and, where they differ, as drawn: `size` applied as the composer
  applies it, and every hold the composer makes. The drawn value is worked out the way the composer
  draws, not the way a law would scale: the light's breath, for one, is held at the flash rule's 3 Hz
  after `size` has slowed or quickened it (2.3).
- **A parameter that is not an argument** (a distance to the listener) is reported at the measure's
  own points, which are the entry's own (`Own`, with the reason they were picked) and printed with
  the formula; it never becomes an argument by being a measure's.
- **A correlation's value is not a certified reading.** Once the working line's number record reaches
  this crate (`specula_core::numerus`, not on this branch), a measure becomes a `Reading::estimate`
  with its source; until then it is a plain number that says its formula.

**(d) A physical argument is the truth, and the look follows it.** Where a physical quantity decides
a look number, the entry takes the physical one as its argument and derives the look number from it
by a stated formula; the look number is then no argument (it is reported among the measures, so an
agent sees what it came to). One number is never set two ways. For `fire`: `heat_release` (kW) is the
argument, and the flame's `height` ratio is derived from it (2.2).

**`size` is a look scale, not a physical one** [5]. A physical argument is the effect's at `size` 1;
`size` scales the drawing as Froude scaling does (lengths by `size`, times by its square root: above),
and a heat release with it as `size`^(5/2) **(calculated:** Heskestad's Q* = Q / (ρ c_p T √g D^(5/2)),
R8-C3/C3-2, is unchanged when D scales by `size` and Q by `size`^(5/2), and the flame's length then
scales by `size`). The way to make a fire physically larger is its physical argument (`radius`, or
`heat_release`); one drawn base reached by `radius` or by `radius` × `size` is two different fires
(2.2).

**(e) How `effectus_get` prints it, inside its ceilings** (`catalogue.rs:14-18`: the short answer
under `MAX_SHORT_BYTES`, 3 KiB; a page of rows under `MAX_ROWS_BYTES`, 8 KiB; any answer under
`MAX_ANSWER_BYTES`, 64 KiB):

- **An argument's line** gains its nature and its default's source tag, after the range:
  `radius m 0.16 (0.03..5) physical own`, `heat_release kW auto (0.25..1000000) physical own`,
  `flicker ratio 0.22 (0..0.6) look own`, `carried bool false choice own`. The tag is the filed tag
  (`J11-4`, `R8-C3/C3-1`), `calc`, `own`, `limit` or `unsourced`; a narrowed range follows the range
  (`(lo..hi; lo2..hi2 when plane)`). The same line in `effectus_list`'s rows.
- **The short answer** gains `measures`, one line each, the drawn value after the given one where
  they differ: `flame_length m 1.00 drawn 10.0 (0.23 Q^0.4 - 1.02 D; J11-4)`; and `sources`, an
  object naming each filed tag it used once, with its file's title and the row (`"J11-4": "J11
  Fireballs and flames: Same, simplified"`). The reasons of `own`, the calculations of `calc` and
  the argument's `means` are not in it.
- **`full`** adds, besides what it adds today, every argument's `means`, every argument's and
  measure's reason or calculation in words, and the entry's `owed` rows.
- **The constants** are in no answer above: `effectus_get {name, constants: true, cursor}` answers a
  page of them (`fire.flames.rate 26 /s × nf/√max(√L,1)·(1-b) own`), the owed rows after them, at
  most `MAX_ROWS_BYTES` a page, with `next_cursor`. Fire has about 150 numbers; at about 60 bytes
  each that is two pages. A cursor at or past the entry's count of rows (constants and owed rows
  together) is one no page gave, and is refused as data (`cursor_past_end`, with the cursor and the
  count: `catalogue::CursorError`, as built after review rev-fxb/1), but for 0 on an entry with no
  constants, whose one page is empty.
- **The ceiling holds by a test, not by an estimate.** Today's short answer for `fire` is not
  measured here; by counting its parts it is about 1.4 KiB, and the additions (19 argument lines at
  about 12 bytes, 13 measures at about 80, three sources at about 80) about 1.5 KiB more. If a test
  finds an entry's short answer over 3 KiB, its measures past the first six move behind `full` and
  the answer says so; the test that holds every entry under 3 KiB stays.

**(f) A project's own effect carries its numbers, and may derive from another.** A project file
`assets/effects/<name>.json` (the folder is `effectus.rs:49`'s `FOLDER`; `project.rs`) keeps an entry
with given numbers: `{"effectus": 1, "from": "fire", "args": {...}}`. Its numbers' sources:

- a number the file gives prints the tag `project`. The file may give its reasons in an optional
  `"sources": {"<argument>": "<text>"}`: at most 32 entries, each at most 200 characters, cleaned as
  every project text is (`effectus.rs:63-67`). They reach an agent only in `full`, under
  `project_sources`, which is the project's words as `project_says` is (text from a file is never in
  the engine's sentence: above), and never in the short answer, which carries the tag alone [19]. A
  test holds `full` under 64 KiB for a file with 32 sources of 200 characters;
- a number it does not give is the entry's, with the entry's source;
- the measures are worked out from the file's numbers as for the entry, and a `heat_release` given in
  a file is a physical argument like any.

**Chains: proposed, with a limit.** Today `from` names an entry of the table, never another file
(`project.rs:9`: "there are no chains"). A file may derive from another file by a separate key,
`"from_file": "<name>"` (the other file's name under `assets/effects/`), so that a project's torch
family (`my_torch`, then `my_torch_blue` from it) follows one change, as a `from` file already
follows the library's improvements: the owner's "generators within generators" (FABRICA.md), for
effects. The rules: a file gives `from` or `from_file`, not both; a chain is at most 4 files long
before an entry (the engine's own bound, enough for a family and its variants; past it the file is
refused by name); a loop is refused naming every file in it; a file's numbers are over its parent's;
the chain is resolved where the project's effects are read (the watcher's thread builds
`effectus::Effects`), never at a write or on the engine thread; each number says where it was set
(`given in assets/effects/my_torch_blue.json`, `from assets/effects/my_torch.json`, or the entry's
own source). `from_file`, not `from`, because a project's file may share an entry's name (a project's
names resolve before the table's: above) and `from: "fire"` must keep meaning the table's fire.
Against it: one change recomposes every file below it (each still one composition a key, cached as
today). **After the merge, at low priority, and only once `sources` and chains have their ceilings**
(item F; the reviewer's answer to round 1's question 6).

**(g) A range another argument narrows.** An argument's range is static, and validation reads it
first. A `choice` argument may narrow it, never widen it:

```rust
pub struct Narrowed {
    /// The boolean choice that narrows it (`plane`).
    pub by: &'static str,
    /// The choice's value at which the narrower range holds.
    pub when: bool,
    pub min: f64,
    pub max: f64,
    pub source: Source,
}
```

One narrowing an argument. A value outside the narrowed range is refused naming the choice, with
a code of its own, `out_of_narrowed_range`, and the choice as data in the refusal's `narrowed_by`
(`ArgError`, `args.rs`), so a caller of the library tells it from a static `out_of_range` without
reading the message (AGENTS rule 5); its `allowed` is the narrowed range (`0.3..=0.5 when plane is
true`), and its message gives the narrowed range first and the static one after it. A project
file's override carries the code into `ComposeError` unchanged (`project.rs`, `check_args` and
`compose`); `ComposeError` has no `narrowed_by`. **An agent does not receive either as data
today** (rev-fxnum/4, finding 3): the engine folds an `ArgError` from a table entry into a
`Refusal` with the code `invalid_effect_args`, field `vfx.args`, and the message `'vfx.args': {e}`
(`crates/specula/src/effectus.rs`, `check`; `effectus_compose.rs`, `compose_now`), and
`ArgError`'s `Display` prints neither `code` nor `narrowed_by`, so the agent reads the narrowing
from the words alone; a project file's refusal is `invalid_effect_args` too, its code only inside
the message's parentheses and in `project_says` (`effectus.rs`, `check`; `effectus_compose.rs`,
`compose_now`). The one place that passes the code as data is a project file's check on writing
(`project_kinds.rs`, the `Effectus` kind: a `Problem`'s `code` is `ComposeError.code`), and it
carries no `narrowed_by`. Nothing is narrowed until L5a narrows `turn`, so none of this is met yet;
L5a's engine half carries `code` and `narrowed_by` into the refusal as fields (its build row). A number
never narrows another number's range: what one number does to
another is an `Auto` default or a hold, said in a measure's `outside`.

**(h) What an entry may not do.**

- Infer an argument's nature from its unit, or give a physical argument no `means` (outside the
  unsourced list).
- Set one quantity two ways (a physical argument and a look argument for it).
- Give a `Constant` no value, or read an `Owed` in a composer or a measure.
- Cite as a source anything but a filed section's row, a stated calculation, the engine's own reason
  or a named limit (not the design's text, the first table, another entry, or "the emitter's own").
- Write a number of the model as a literal in a composer or a template.
- Report a measure of a free parameter at more than 8 points, or a class outside its closed list; or
  report a measure at `size` 1 alone where what is drawn differs from it.
- Narrow a range by a number, or widen one by anything.
- Let an `Auto` default read `size` or any common argument.

**(i) Room for the lightning and wind text** (its review's finding 6, decided within this schema):

- **Units.** `Unit` gains `kW` (`KiloWatts`), `K` (`Kelvin`), `kW/m2`, `W/m` (`WattsPerMetre`, a
  channel's power a metre) and `kA` (`KiloAmperes`, a stroke's current: J13's "Sources disagree",
  most measurements 5 to 20 kA, 30 kA for an average negative flash), all physical; `deg`, which
  exists, is physical or look by 1(a)'s rule; and `class`, for a `Class` measure only. `K` serves a channel's temperature too (the same part of J13: about
  30,000 K as the round figure).
- **A thunder delay at a distance d** (and any measure of a parameter that is not an argument) is a
  `Value::At` measure named with its parameter (`thunder_delay(d)`), at the entry's own listed points.
- **A colour and a class** are `Value::Colour` and `Value::Class`; a class names its closed list, and
  what overrides it (a caller's or a palette's colour) is said in its formula, never promised away.
- **A range that depends on `plane`** is a `Narrowed` range (1(g)).
- **A number owed** (a channel's glow with no value yet) is an `Owed`, or, where the composer needs a
  number now, a provisional `Own` constant with the `Owed` row naming it.
- **"The first table's" and "the emitter's own"** are not sources (1(a)): `Own` with the reason, or
  the field left to Scintilla.
- **What that text must also follow:** the mechanical constant names (`lightning.<part>.<field>`,
  whatever the Rust items are called); `source` and `range_from` apart; booleans are `choice`; a
  flash's count of strokes is `physical` with `means` from J13 if the stroke count is a measured one;
  measures given and drawn; a derived look number (its `jag`) reported as a measure, as fire's
  `height_ratio` is. A wind is two scalar arguments, a speed (`m/s`, physical, with `means`) and a
  direction (`deg`, physical, with `means` from the source that gives it: it orients the simulated
  wind, 1(a)), not a vector type: every argument of the table is one number, and how they
  map to `world_env.wind` is that writer's. Elementa's constants (`K_WIND` and the rest, "Elementa as
  built" below) are `Constant`s of the same shape, sourced by that writer.

### 2. Fire, in full

#### 2.1 Its arguments

As built, before build item C, fire's arguments are the table below, every one `args_of(entry("fire"))`
gives (its own, its colour roles and the common ones), each source in the words `full` prints. The
table is generated from the crate: `cargo test -p specula-effectus --test doc_table -- --ignored`
writes it again between its markers, and `the_documents_table_of_fires_numbers_is_the_crates` fails,
naming the first line that differs, when the document and the code part.

<!-- effectus-numbers: fire begin -->
| Argument | Unit | Default | Range | Nature | Means (physical only) | Source of the default | Source of the range |
|---|---|---|---|---|---|---|---|
| `radius` | m | 0.16 | 0.03..5 | physical | calculated: D / 2, D the base's diameter in J11-4's Heskestad mean flame height | own: a brazier's bowl (fire.rs, RADIUS) | own: the top: a fire wider than 10 m is many burning things, drawn by Elementa (EFFECTUS.md, "Left out"); the foot: no reason in the code |
| `height` | ratio | 1 | 0.3..3 | look |  | own: 1: the flame's natural height, its length as Heskestad's L ~ Q^(2/5) with Q ~ area (fire.rs, make) | unsourced |
| `smoke` | ratio | 0 | 0..1 | look |  | own: no smoke yield is filed; J18-2 gives soot's extinction, not how much a fire makes | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) |
| `embers` | ratio | 0 | 0..1 | look |  | own: a brazier or a torch throws few; campfire and bonfire set it | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) |
| `flicker` | ratio | 0.22 | 0..0.6 | look |  | own: the default the sway is scaled from (fl = flicker / 0.22, fire.rs, make) | own: no reason in the code |
| `carried` | bool | false |  | choice |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | limit: a switch: true or false |
| `spread` | bool | false |  | choice |  | own: an entry never starts a behaviour unless asked | limit: a switch: true or false |
| `core` | colour | #ffe6b0 |  | look |  | own: judged by the look lane's picture checks | limit: sRGB #rrggbb, each channel 0 to 255 |
| `flame` | colour | #ff902a |  | look |  | own: judged by the look lane's picture checks | limit: sRGB #rrggbb, each channel 0 to 255 |
| `ember` | colour | #a05b08 |  | look |  | own: judged by the look lane's picture checks | limit: sRGB #rrggbb, each channel 0 to 255 |
| `soot` | colour | #2e2a28 |  | look |  | own: judged by the look lane's picture checks | limit: sRGB #rrggbb, each channel 0 to 255 |
| `size` | ratio | 1 | 0.1..10; 0.1..6 when light is false | look |  | own: the knob of Froude scaling (the scaling is the law, the multiplier a choice) | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1); when light is false: own: measured: with no light, size past 6 draws few, large, slow tongues that flash at up to 8 Hz (radius 0.03; the worst over the fire's other arguments, three grids, is 1 Hz up to size 6 and 4 Hz at 6.5); for a larger fire give radius |
| `intensity` | ratio | 1 | 0..4 | look |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) |
| `light` | bool | true |  | choice |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | limit: a switch: true or false |
| `sound` | bool | true |  | choice |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | limit: a switch: true or false |
| `volume` | db | 0 | -40..6 | look |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) |
| `duration` | s | none | 0.1..3600 | look |  | own: the caller's (until removed) | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) |
| `plane` | bool | false |  | choice |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | limit: a switch: true or false |
| `seed` | count | 0 | 0..4294967295 | choice |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1) | limit: a 32-bit word |
<!-- effectus-numbers: fire end -->

**The fire's mend, as built** (F1, 2026-12-11; built `5de98cf6`, not reviewed). **The cause, in
numbers:** a fire at `radius` 0.03 and `size` 10 with its `light` off flashed 4 to 7 times a second
on the analytic rule (`flash::flash`), and the composer repaired it. The emitter is `flames`, the
tongues; no `sheets` emitter exists at that radius (the sheets' blend is 0 below s = 2.5). `size`
scales the whole fire by Froude (the rate divided by √`size`, lifetimes times √`size`, sizes times
`size`), so the small fire drawn ten times larger has about a third as many tongues a second as a
fire of radius 0.3 at `size` 1 (6.96 against 22.5), each about 3.5 times larger (3.2 m against
0.91 m): few, large, slow tongues, which the light steadies when it is on. So the lead's decision
of 2026-11-28 ("the sheets scale with the fire's drawn radius") is withdrawn: it names an emitter
that is not drawn there, and making the tongues follow the drawn radius would make `size` a second
`radius`, against 2.2 [5] ("one drawn base reached two ways is two different fires"), and move
every fire at `size` ≠ 1. No drawn fire changes: **`size` is narrowed to 0.1..6 while `light` is
false** (1(g): `Narrowed { by: "light", when: false, min: 0.1, max: 6, source: Own(..) }`), refused
past it with `out_of_narrowed_range` and `narrowed_by: "light"`, its line in the catalogue
`size ratio 1 (0.1..10; 0.1..6 when light is false) look own` and its reason in `full`
(`narrowed_from`). Fire declares its own `size`, the shared one with the narrowing, and `args_of`
lists it where `size` always stands (`table::own_args`; it is no number of the behaviour); every
alias inherits it, and no alias sets `size` or `light`.

**The measurement** (release build, the analytic rule unrepaired, default colours), over three
grids and a random draw: (A) every corner and a middle, 37,800 sets a size (`radius` 0.03, 0.05,
0.08, 0.16, 0.5, 2.5, 5; `height` 0.3, 1, 1.465, 2, 3; `smoke` and `embers` 0, 0.5, 1; `flicker` 0,
0.3, 0.6; `intensity` 0, 0.42, 1, 2, 4; `spread`, `carried` and `plane` both ways; `sound` off;
seed 0); (B) a finer one where the tongues flash, 67,032 a size (`radius` 0.03 and 0.05, `height`
by 0.15, `intensity` 0 to 2 by 0.1, `flicker` by 0.1, `smoke` 0, 0.5, 1, `embers` 0 and 1,
`carried` both ways); (C) a local one round B's worst, 78,750 a size (`radius` 0.03 to 0.04,
`height` 1.2 to 1.8 and `intensity` 0.5 to 1.1 by 0.025); (D) 60,000 sets drawn over the whole
ranges, half of them at `radius` 0.03 to 0.05, every flag and the seed drawn. Worst flashes a
second:

| `size`, light off | 0.1 to 6 | 6.5 | 7 | 7.5 | 8 | 8.5 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|
| A | 1 | 1 | 1 | 1 | 1 | 3 | 7 | 7 |
| B (4 to 8) | 1 | 3 | 7 | 7 | 8 | | | |
| C (5 to 6.5) | 1 | 4 | | | | | | |
| D (5.5 and 6) | 2 | | | | | | | |

With the light on the worst is 2 at every size from 0.1 to 10 (A at 13 sizes, B at 1, 5, 8, 9 and
10, D at 10). Every set over 3 is at `radius` 0.03 (none at 0.05 or above in A or B). C's worst set
(`height` 1.5, `intensity` 0.85, `flicker` 0.5, `embers` 1, `smoke` 0) passes 2 from `size` 6.46 and
3 from 6.5 on a scan by 0.01, and reads 1 at `size` 6 at seeds 0 to 7 alike. The bound is the
largest whole or half `size` at which the worst over every grid is at most 2 (a margin under the
rule's 3): 6. The coarse grid alone gave 8, and the finer grids lowered it: the bound is a
measurement over grids, not a proof, and the test
`every_corner_and_middle_of_the_fire_reads_at_most_3_hz_unrepaired` holds the worst sets found.
**What it refuses that would not flash:** every unlit fire past 6, whatever its radius: of grid A's
unlit sets at 6.5 to 10 (eight sizes, 302,400 sets), 302,088 (99.9%) read 3 or less. A limit by
`radius` (`size` narrowed only for small fires) would need a range narrowed by a number, which the
schema does not have (1(h): "Narrow a range by a number"). For a larger unlit fire, give `radius`.

Build item C puts `heat_release` in place of `height` (before C, `height` stays as it is and is
`look`); until C generates them, its two rows as C builds them are these:

| Argument | Nature | Unit, default (range) | Means (physical only) | Source of the default | Source of the range |
|---|---|---|---|---|---|
| `heat_release` (new: replaces `height`) | physical | kW auto (0.25..1,000,000) | J11-4, row `Heskestad mean flame height`: Q, the fire's heat release rate in that row's formula (not `radius`'s quantity: `radius`'s means is D / 2, half the base's diameter D in the same formula) | own, pending the drawn flame's height (2.2): the heat release whose flame is the radius's natural flame | own, pending the drawn flame's height (2.2): every flame the old `height` range drew at any radius |
| `height` | (no longer an argument) | | | derived from `heat_release`: the measure `height_ratio` (2.2) | |

`duration` is `look`: it is how long the effect plays, not a burning time any source gives.

#### 2.2 Its physical arguments

**`heat_release` (kW): the flame's length from Heskestad's correlation.**

- **The law:** L = 0.23 Q^(2/5) − 1.02 D, L and D in metres, Q in kW, D the base's diameter (J11-4,
  row `Same, simplified`: the ATF paper, and the Wiley appendix's Eq. A.6). Why 0.23 and not J11-4's
  first row, 0.235: R8-C3/C3-3 finds 0.23 is what Heskestad's non-dimensional form L/D = 3.7 Q*^(2/5)
  − 1.02 (R8-C3/C3-2, NIST SP 1018-3 Eq. 3.3) gives in air at 293 K (0.224 to 0.225), and 0.235 is 4
  to 5% above it; J11's own "Sources disagree" puts the two forms 2% apart. 0.235 is printed beside it
  in `full` as a comparison (the reviewer's answer to round 1's question 3). **A check**
  (calculated): Q 1,000 kW and D 1 m give 0.23 × 1000^0.4 − 1.02 = 2.625 m; the ATF worked example in
  J11-4 prints 2.6 m for that fire.
- **Its range of validity** is 7 < Q^(2/5)/D < 700, not in a crosswind: the same row's words, from the
  Wiley appendix's search-result extract, which J11 lists as "Not opened"; J11's checker confirmed
  the ATF paper's 0.23 form, not the range [16]. Where a fire is outside it, the measure
  `flame_length` says so, naming that source.
- **The look it decides:** the composer's flame length today is h = s^0.8 × `height`, s = `radius` /
  0.16 (`fire.rs:102-103`), in units of the default flame. With L₀ the default flame's drawn length in
  metres, `height_ratio` = L(Q, D) / (L₀ s^0.8), and the composer takes `height_ratio` where it took
  `height`. `height_ratio` is held to 0.3..3, the old `height` range the composer's sizes were made
  for, and a hold is said in the composite's notes as every held number is, and in the measure
  `flame_length`'s `outside`.
- **L₀ is owed** [2]. L₀ is the drawn default fire's flame length in metres, as the experiments define
  a flame's height: the height at which luminous flame is seen 50% of the time (R8-C3/C3-2, row
  `Definition of flame height`). Round 1 took L₀ = 1 m from where the code places the light ("at the
  flame's centre of brightness (0.6 of the flame length up)", `fire.rs:22`; 0.6 h, `fire.rs:199`). The
  review found the drawn flame shorter: from the flames emitter's closed form (Scintilla's
  `ballistic`, `eval.rs:547`, with `fire.rs:166-179`'s numbers), without the curl noise, the
  alpha-weighted median of the tongues' tops is 0.44 m, 95% are under 0.56 m and the highest is
  0.62 m; licks reach about 0.75 m. Build item L (part 4) works out the drawn flame's 50% height, as
  text first, and measures it over seeds 0..1023; build item C waits on it. **L's text is 2.5**
  (reviewed, `rev-fxl/1`, and revised; the revision not re-reviewed): L₀ is the 50% height of the
  drawn default fire's luminous image over black, at the convention τ = 0.1
  (`fire.law.luminous_floor`). On that image the review's raster read 0.2787 m and a specification
  run 0.2812 m (reading (A)); neither is the measurement. It is `Owed`
  (`fire.law.flame_length_ref`) until then, and **every figure below computed with L₀ = 1 m is
  round 1's, tagged own, pending the drawn flame's height.**
- **What depends on L₀:** the auto default Q_auto (and so every measure at an auto heat release, and
  the range below), `height_ratio` for any given heat release, and the flame drawn in metres. A
  measure of a heat release the caller gives (the law's flame length, the persistent and intermittent
  heights, the thin-fuel distance) does not; nor do the puffing frequencies.
- **The default is a formula** (`Default::Auto`): Q_auto = ((L₀ s^0.8 + 1.02 D) / 0.23)^(5/2), the heat
  release whose flame is the radius's natural flame, so that `height_ratio` is 1. It reads `radius`
  only, taken before `size` [5]. **When `heat_release` is not given, the composer takes
  `height_ratio` = 1 exactly**, without the round trip through Q, so every composition at the
  defaults is byte for byte today's (C, test 1).

  | `radius` m (alias) | D m | Natural L m, with L₀ = 1 m | Q_auto kW, with L₀ = 1 m (own, pending) | Q^(2/5)/D (valid 7..700) |
  |---|---|---|---|---|
  | 0.03 | 0.06 | 0.262 | 2.34 | 23.4 |
  | 0.08 (`torch`'s radius) | 0.16 | 0.574 | 18.4 | 20.0 |
  | 0.16 (default, `brazier`) | 0.32 | 1.000 | 79.9 | 18.0 |
  | 0.35 (`campfire`) | 0.70 | 1.870 | 423 | 16.1 |
  | 1.6 (`bonfire`) | 3.2 | 6.310 | 11,180 | 13.0 |
  | 5 | 10 | 15.70 | 134,600 | 11.3 |

  **The torch** [3] is its radius's row above only at `height` 1, which it does not have: today it
  sets `height` 1.2, a flame of 0.689 m with L₀ = 1 m, which is 26.4 kW (Q^(2/5)/D 23.2): the value
  its alias sets (below), not its radius's Q_auto.

  **Beside round 1's 79.9 kW, the reviewer's estimate, without the curl noise:** a default flame of
  0.44 m (the median) to 0.56 m (95%). With the same law, L₀ 0.44, 0.50, 0.56 and 0.60 m give 20.27,
  24.47, 29.16 and 32.56 kW, so the estimate's 0.44 to 0.56 m is **20 to 29 kW, 2.7 to 3.9 times
  under 79.9** (the review's second round, `round2.md` (b); its first "24 to 33 kW" took 0.5 m at its
  low end, not 0.44 m). Item L settles it. For comparison, not as a source: J11-4a's illustrative rows (with 0.235) put a 1 MW
  fire 1 m across at 2.7 m and a 5 MW fire 2 m across at 5.1 m.
- **The range** 0.25..1,000,000 kW (calculated with L₀ = 1 m, pending): the least Q the old range drew
  is 0.288 kW (radius 0.03 at `height` 0.3), the most 979,550 kW (radius 5 at `height` 3). Inside it,
  a Q too small or too large for a radius is held through `height_ratio`, and said. **Where the old
  range leaves the law's validity** [12]: at `height` 0.3, every radius above 1.62 m is under 7 (Q^(2/5)/D
  7.0 at 1.62 m, 6.48 at 5 m, where Q is 33,834 kW); at radius 5, every `height` under 0.376.
- **A hold, in a measure** [11]: at radius 0.16 and Q 5,793 kW (Q^(2/5)/D 100), the law's flame is
  7.03 m, `height_ratio` 7.03 is held at 3, and the flame drawn is 3 L₀ (3 m with L₀ = 1 m, pending).
  The measure `flame_length` reports 7.03 given and the held flame as drawn, and its `outside` names
  the hold.
- **`size`, and one base reached two ways** [5]. A heat release is given for the fire at `size` 1, and
  is drawn as Q × `size`^(5/2) (1(d)): `heat_release` 1,000 kW at `size` 2 prints 1,000 given and
  5,657 kW drawn. The auto default reads `radius` only. So **one drawn base reached two ways is two
  different fires:** a base 3.2 m across drawn as radius 0.16 at `size` 10 is an auto fire of
  25,256 kW drawn, with a flame drawn 10.0 m long; as radius 1.6 at `size` 1 it is 11,178 kW, with a
  flame of 6.31 m (both with L₀ = 1 m, pending). The reason is the code's look law: a larger
  `radius` is taken as a larger bed of the same fuel, its heat release growing with the area and its
  flame as s^0.8 (`fire.rs:103`; `fire.law.flame_length_exp`, 2.4), while `size` scales the whole
  fire with its flame, Q as `size`^(5/2) and L as `size`, as Heskestad's law does under Froude scaling
  (R8-C3/C3-2). Each is a family of fires the law allows; they are not the same family. **`radius` is
  the physical way to size a fire;** `size` draws the whole effect larger, smoke and light with it.
- **The aliases:** `torch` sets `heat_release` 26.4 kW (with L₀ = 1 m; recomputed with item L's L₀)
  in place of `height` 1.2; its `height_ratio` comes to 1.199 against 1.2, so the torch's composition
  moves in the last rounding of a few numbers, and its pin is taken again with that reason (C, test 1).
  `campfire` and `bonfire` set no height and stay `auto`.
- **`height` given is refused** [18], with the nearest word and the heat release that draws the same
  flame at the radius given (`invalid_effect_args`), not taken silently: two ways to set one number is
  what (d) forbids. **A `height` already saved** (a `VfxSpec`'s args persist with a world and in its
  journal: `scintilla component.rs:139`) **is refused the same way, not translated at load:** that
  instance composes nothing, and a problem names the entity, the word and the heat release to write
  in its place. Why refused: an effect is cosmetic (never hashed: "Cosmetic and behaviour", below), so
  a world's hash and its journal's replay do not change when one is not drawn; the effects crate is on
  no line but `m6-fx`'s branches, so no world outside them holds a fire's `height` (Sepulcra plays
  whole copies; the engine's two tests that give one, `effectus.rs:721` and `effectus_compose.rs:694`,
  are rewritten by C); and a translation would keep a second way to set the number for good, through
  L₀ besides.

**The flame's colour temperature: a measure only** [1, 14].

- **The method** (calculated): the role's colour as drawn, taken to linear light by the WCAG transfer
  and to XYZ by the sRGB matrix (both R8-C5/C5-3), then to CIE 1960 (u, v) = (4X, 6Y) / (X + 15Y +
  3Z); the nearest point of the polyline through J12-2's 23 blackbody rows, each row's (x, y) taken to
  (u, v) the same way, straight between rows; reported, the temperature there and the distance off
  the locus in (u, v). **Its source is `Calculated` from R8-C5/C5-3** (row `Chromaticity for the red
  test`: u = u′ and v = (2/3)v′ from C5-3's own u′ and v′) and J12-2. Only the choice of (u, v) as
  the space a colour temperature is read in is not from a filed row: that is the engine's own reason,
  "CIE 15, not filed", said in the calculation. A research request to file CIE 15's definition of
  correlated colour temperature is listed (questions); it does not block C.

  | Role | Default | x, y | u, v | Nearest in (u, v) | Distance in (u, v) | For comparison: nearest in (x, y) (round 1); McCamy's formula (the review) |
  |---|---|---|---|---|---|---|
  | `core` | #ffe6b0 | 0.3667, 0.3839 | 0.2134, 0.3351 | 4,452 K | 0.0077 | 4,155 K; 4,430 K |
  | `flame` | #ff902a | 0.5139, 0.4118 | 0.2973, 0.3574 | 2,119 K | 0.0005 | 2,128 K; 2,078 K |
  | `ember` | #a05b08 | 0.5163, 0.4228 | 0.2933, 0.3603 | 2,173 K | 0.0030 | 2,106 K; 2,135 K |
  | `soot` | #2e2a28 | | | none: soot is not a glow | | |

  The library's flame colour lies 0.0005 off the locus at 2,119 K; J11-3 puts a sooty diffusion
  flame's peak at about 2,000 K (Wikipedia "Flame", secondary): about 6% apart. McCamy's formula is
  printed as the reviewer's comparison, "not a source".
- **`flame_k` as an argument is taken out** (the lead, 2026-12-10, on the review's finding 1). Below
  the flame colour's own temperature no role colour kept at its luminance is in the sRGB gamut (the
  flame's red is already 1.000 at the default; in linear light the flame comes to (1.152, 0.237,
  −0.006) at 1,800 K and (1.913, 0.013, −0.035) at 1,000 K: the review's figures, recomputed), so
  round 1's "brightness is kept" could not hold, and it gave no gamut rule. **Gone with it:** the
  argument, its default (round 1's `fire.law.colour_ref_k`), the measure `radiance_ratio` (and minor
  15 with it), the claim that the role colours' defaults move along the blackbody locus, and C's
  parts and tests for it (the colour formula, the corner test over its ends, a given colour drawn as
  given at any temperature, the round trip at the reference temperature). It is text item G (part
  4).
- **θ is not T/T₀, and the text does not make it so.** The brief for round 1 asked for a temperature
  in place of the fraction θ (`heat.rs:1-16`). Read against J12, the library's stops at θ = 1, 0.75
  and 0.5 sit at 4,452, 2,119 and 2,173 K (in (u, v); 4,155, 2,128 and 2,106 K in (x, y)): not in the
  ratio 1 : 0.75 : 0.5. Making θ a fraction of an absolute temperature would redraw every approved
  colour (at T₀ 2,000 K the stops would be J12-2's #FF8B16, #FF6600 and #FF1700, the last a saturated
  red). So θ stays the cooling model's own coordinate (look, named per curve in 2.4), and kelvin
  enters as a measure only.

#### 2.3 Its measures

Given: the fire at `size` 1, D = 2 × `radius`, Q as given or Q_auto(`radius`). Drawn: with `size`
and the composer's holds. A figure that depends on L₀ is round 1's (L₀ = 1 m), tagged own, pending the
drawn flame's height (2.2).

| Measure | Unit | Given | Drawn | Source | At the defaults (calculated) |
|---|---|---|---|---|---|
| `heat_release` | kW | as given, or Q_auto | Q × `size`^(5/2) | 2.2 (auto: own, pending) | 79.9 (pending) |
| `flame_length` | m | 0.23 Q^(2/5) − 1.02 D; outside 7 < Q^(2/5)/D < 700 said, naming the range's source (2.2) | L₀ s^0.8 × `height_ratio` as held × `size`: the composer's own law of its flame, which item L measures at the default, and which the drawing follows within a few hundredths at the campfire's 0.35 m (the review's); **× ρ(s), read from the constant `fire.law.flame_length_drawn` (2.5 (8)): 1 at radius 0.4 m and under; above it, the drawn flame's measured ratio to the law, read straight in s between item L's measured radii** (at radius 1.6, where the sheets have taken over, the drawing reads about 0.65 to 0.68 of the law on small runs, below and 2.5 (9); item S); a hold said | J11-4 (`Same, simplified`); R8-C3/C3-3 | 1.00, Q^(2/5)/D 18.0 (pending) |
| `flame_persistent` | m | 0.08 Q^(2/5): the continuous flame | × `size` | J11-4 (`McCaffrey persistent (continuous) flame`) | 0.461 (pending) |
| `flame_intermittent` | m | 0.20 Q^(2/5): the flame tip's reach | × `size` | J11-4 (`McCaffrey intermittent flame tip`) | 1.153 (pending) |
| `height_ratio` | ratio | L / (L₀ s^0.8), held 0.3..3 | (a look number: `size` does not change it) | 2.2 (the look derived) | 1 |
| `puffing_hz` | hz | 1.5 / √D | 1.5 / √(D × `size`) | R8-C3/C3-1 (`Table C3-1a`: Cetegen and Ahmed, as quoted by Taha et al.) | 2.652 |
| `puffing_hz_zukoski` | hz | 0.50 √(g / D), g = 9.81 m/s² | 0.50 √(g / (D × `size`)) | R8-C3/C3-1 (`Zukoski's form`: NIST SP 1018-3 Eq. 6.7) | 2.768 |
| `light_breath_hz` | hz | min(`puffing_hz`, 2.6) | min(given / √`size`, 3) where the light's `flicker` is at least 0.1, else at most 30 | own: under the flash rule's 3 (`fire.rs:201-203`); the hold, `edit.rs:106-107` (Scintilla's `MAX_FLASH_HZ`, 3, `effect.rs:39`) | 2.6 |
| `ignites_thin_within` | m | √(χ Q / (4π × 10)), χ from 0.15 to 0.60; a distance under 2 D is "not stated" | the same of Q × `size`^(5/2), against 2 D × `size` | calc: J11-4's rows `Point-source radiant flux` (beyond about two flame diameters), `Radiated fraction of fire power` and `Ignition thresholds` (thin fuels from about 10 kW/m²) | 0.309 to 0.618: both under 2 D = 0.64 m, so not stated (pending) |
| `light_reach` | m | max(√(I / 0.05), 0.3), I = min(0.6 × A(`radius` / 0.16) × `height_ratio`, 1,000) | min(max(√(I / 0.05), 0.3), 100), with I at S = `radius` × `size` / 0.16 | own ("The look, round 4": the engine's light is not in physical units); `fire.rs:294-312`, `edit.rs:104` | 3.464 |
| `colour_k_core`, `colour_k_flame`, `colour_k_ember` | K | each role's colour as drawn, nearest in (u, v) on J12-2's locus, with its distance (2.2) | the same (`size` changes no colour); a colour the composer's flash hold repaired is measured as held | calc (2.2): R8-C5/C5-3 (u = u′, v = (2/3)v′) and J12-2; the choice of (u, v), own: "CIE 15, not filed"; McCamy's formula a comparison, not a source | 4,452 (0.0077 off), 2,119 (0.0005), 2,173 (0.0030) |

**Where drawn and given differ** [9, 10, 11]: at radius 0.16 and `size` 0.5, `light_breath_hz` is 2.6
given and 3.0 drawn (2.6 × √2, held at 3); at radius 0.03 and `size` 4, 2.6 given and 1.3 drawn.
`light_reach`'s composer value is divided by `size` (`fire.rs:312`) and the Froude step multiplies the
range by `size` again (`edit.rs:104`, held to 100 m), so the reach drawn is √(I / 0.05) with I at the
drawn scale, at least 0.3 m and at most 100 m. `flame_length` drawn is the held flame (2.2) by the
composer's own law, L₀ s^0.8, at radius 0.4 m and under, where item L measures the default and
reports the law against the drawing (the review's: 0.99 to 1.02 at the campfire). **Above radius
0.4 m it is not the law's:** on the drawn image the bonfire's flame (radius 1.6) reads about 0.65 to
0.68 of L₀ s^0.8 (small runs: 1.182 m at 8 seeds, 1.165 at 16, 1.145 at 32; 2.5 (9)); only radius
1.6 has been drawn, so "about a third short" is said of it alone until L's curve is measured.
**Decided (the lead, after `rev-fxl/2`): C's `flame_length` drawn is the measured one, from a
third constant.** It is L₀ s^0.8 × ρ(s) × `height_ratio` as held × `size`, s = `radius` / 0.16,
with ρ from `fire.law.flame_length_drawn` (`Own`, unit `ratio`, six pairs (s, ρ) at s = 2.5, 3.75,
6.25, 10, 18.75 and 31.25, the radii 0.4, 0.6, 1.0, 1.6, 3 and 5 m; 2.5 (8)). **One rule,
continuous:** at radius 0.4 m and under, ρ = 1 (the law's flame); at 0.4 m and over, ρ is read
straight in s between the pairs, the pair at 0.4 m being exactly 1 (2.5 (8) says when it may be);
the last pair is at the radius limit, 5 m (`fire.rs`'s range of `radius`), so nothing is read
past the pairs. `flame_length` is the one reader of the constant. Item S settles whether the
sheets are mended or the law restated; when it does, the constant goes or becomes all 1.

At the bonfire (radius 1.6, `size` 1, auto Q 11,180 kW with L₀ = 1 m, pending), calculated:
`flame_length` given 6.31 m, `puffing_hz` 0.839 (the light breathes at it: under 2.6), and
`ignites_thin_within` 3.65 to 7.31 m, of which the part under 2 D = 6.4 m is not stated. The flame
**drawn** there is not the law's L₀ s^0.8 (6.31 m here; a forecast with the image's L₀ of the
specification run, 0.2812 m × 10^0.8, about 1.77 m): on the image it reads about 0.65 to 0.68 of
that (small runs: 1.182 m at 8 seeds, 1.165 at 16, 1.145 at 32), and L-4 states it from the
measurement through `fire.law.flame_length_drawn`.

**Determinism** [20]: Q^(2/5), Q^(5/2) and every other power of the measures go through the
composer's `pw` (`fire.rs:450-452`: `dmath::exp_f64(y × dmath::ln_f64(x))`), square roots through
`f64::sqrt` as the composer's do today, the sRGB transfer's power through Scintilla's
`specula_scintilla::curve`, and the (u, v) conversion is arithmetic. The crate's `clippy.toml` forbids
`powf`, so the lint holds the rest.

#### 2.4 Its named constants

Every number `fire.rs`'s composer uses, by its name. As built (item B), the table below is the
crate's: `tests/doc_table.rs` writes it from fire's `constants` and `owed` between its two markers
and fails when they differ. A row this section once gave several kinds of number in is split by a
suffix (`fire.cooling.flames.k`, `fire.bed.size.cap`), and a curve's constant holds every key as
(place, value) pairs, one after the other, named as the table shows: a key's place is a share of
the particle's life (a ratio, 0 at its birth and 1 at its death), and the unit the table gives is
the values' alone (`fire.bed.size`'s `m` is its sizes', not its places'). The line numbers in this
section are `fire.rs`'s and `heat.rs`'s before B (138e643c). The letters in "times" are the code's
own laws: s = `radius` / 0.16; h = s^0.8 ×
`height_ratio` (the flame length in L₀, `fire.rs:103`); √L is the code's `v` and `tm`, both √h
(`fire.rs:104-105`); ts = h^0.48, hs = h^0.3 (`:106-107`); n = √max(s, 0.25), nf = max(s, 0.25)^0.12
(`:108-109`); big = min(max(s, 1)^0.25, 2) (`:110`); fl = `flicker` / 0.22 (`:111`); b the blend from
tongues to sheets (`:114`); eddies = 1 − 0.7 b (`:411-413`).

Reasons, as the code gives them (a reason the code does not give is not invented here):

- **E1**: a size, time, speed or count of the default fire chosen by eye; the module says "the factor
  of the eddies, the sheets' count and every size are the engine's own" (`fire.rs:39-40`).
- **E2**: held so that the measured flash check passes (the code's comments at the line, and the lead's
  decisions of 2026-11-28 above).
- **E3**: counts held under one instance's fill at 8 m (`fire.rs:7-8`, `:108`).
- **Lim**: Scintilla's limit or the effect format's.

**Against the hand table this section held before B** (review rev-fxb/1, finding 10):

- Its row `fire.sheets.puffs` ("puffing at the radius over puffing at 0.4 m", law: R8-C3/C3-1) is
  no constant: it is the quotient `puffing_hz(radius) / puffing_hz(sheets_from × radius_ref)` that
  `sheets_of` works out, whose numbers are `fire.law.puffing`, `fire.law.sheets_from` and
  `fire.law.radius_ref` (0.4 m = 2.5 × 0.16), and it is the "puffs" in `fire.sheets.rate`'s and
  `fire.sheets.lifetime`'s "times".
- Its "law" for `fire.light.area_exp`'s 1.8 is a calculation this document makes: the flame's
  projected area as drawn, radius × flame length with L ~ S^0.8 by Heskestad's law (J11-4), so
  S^1.8 ("The look, round 4", fire's light row). The constant's source is `Calculated` with the tag
  J11-4, and its words say that its other value, 1.2 above a brazier, is the engine's own (one
  `Source` holds both, as one constant holds both values).
- Its "law" for `fire.law.buoyant_exp` (0.5: speeds and times as √L, Froude) was a label with no
  source behind it: this document states Froude scaling as a law ("What follows a physical law",
  after the table of lights) but neither derives the exponent nor cites a filed row for it, and no
  research file of the library does (R8-C3's Zukoski form f = 0.50·√(g/D) is the puffing's, not
  the flame's speeds). So its source is `own`, as built.
- `fire.law.puffing`'s 1.5 is a frequency times the square root of a length (f = 1.5 / √D, D in
  metres): its unit is `hz·√m` (`Unit::HertzRootMetres`, in `Unit::ALL` and not in `PHYSICAL`),
  not `hz`, which the first build gave it.

<!-- effectus-numbers: fire constants begin -->
| Name | Values | Unit | Times | Source |
|---|---|---|---|---|
| `fire.law.radius_ref` | 0.16 | m |  | own: a brazier's bowl |
| `fire.law.flame_length_exp` | 0.8 | ratio | s | calculated: Heskestad's L ~ Q^(2/5) (J11-4) with Q ~ area, a larger bed of the same fuel: L ~ s^0.8; with heat_release it serves only height_ratio's natural flame (EFFECTUS.md 2.2) |
| `fire.law.buoyant_exp` | 0.5 | ratio | h | own: the law of buoyancy (Froude): speeds and times as √L |
| `fire.law.tongue_exp` | 0.48 | ratio | h | own: an exponent fitted by eye, not a law |
| `fire.law.puff_exp` | 0.3 | ratio | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.law.count_floor` | 0.25 | ratio | s | own: E3: a count held under one instance's fill at 8 m |
| `fire.law.count_exp` | 0.5 | ratio | max(s, count_floor) | own: E3: a count held under one instance's fill at 8 m |
| `fire.law.flames_count_exp` | 0.12 | ratio | max(s, count_floor) | own: E3: a count held under one instance's fill at 8 m |
| `fire.law.big_exp` | 0.25 | ratio | max(s, 1) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.law.big_max` | 2 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.law.flicker_ref` | 0.22 | ratio |  | own: the default flicker |
| `fire.law.sheets_from` | 2.5 | ratio | s (radius 0.4 m) | own: where the tongues begin to give way to sheets (EFFECTUS.md, "The look, round 4") |
| `fire.law.sheets_to` | 6.25 | ratio | s (radius 1 m) | own: where the flame is all sheets (EFFECTUS.md, "The look, round 4") |
| `fire.law.puffing` | 1.5 | hz·√m | 1/√D, D = 2 radius in metres | R8-C3/C3-1, row 'The coefficient 1.5' |
| `fire.law.eddies_slow` | 0.7 | ratio | b | own: Taylor's frozen turbulence in kind: the engine's own estimate of the factor, held by the measured flash check |
| `fire.bed.radius` | 0.75 | ratio | radius | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.dark.mix` | 0.55 | ratio | ember to soot | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.dark.mix` | 0.5 | ratio | ember to soot | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.carried.sway` | 1.6, 0.6 | ratio | the tongues' curl: strength, frequency | own: a slower, wider curl for a torch held |
| `fire.cooling.bed.stops` | 1, 0.6 | ratio | θ of core, flame | own: the bed is the hottest and cools little |
| `fire.cooling.bed.k` | 1 | ratio | u | own: the bed is the hottest and cools little |
| `fire.cooling.bed.ambient` | 0.75 | ratio |  | own: the bed is the hottest and cools little |
| `fire.cooling.bed.power` | 1.5 | ratio | θ | own: the bed is the hottest and cools little |
| `fire.cooling.bed.keys` | 3 | count |  | own: the bed is the hottest and cools little |
| `fire.cooling.flames.stops` | 1, 0.75, 0.5, 0.25 | ratio | θ of core, flame, ember, dark | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.flames.k` | 2.4 | ratio | u | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.flames.ambient` | 0.12 | ratio |  | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.flames.power` | 1.4 | ratio | θ | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.flames.keys` | 7 | count |  | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.licks.stops` | 1, 0.55, 0.3 | ratio | θ of flame, ember, dark | own: a lick or an ember starts cooler |
| `fire.cooling.licks.k` | 2 | ratio | u | own: a lick or an ember starts cooler |
| `fire.cooling.licks.ambient` | 0.15 | ratio |  | own: a lick or an ember starts cooler |
| `fire.cooling.licks.power` | 1.4 | ratio | θ | own: a lick or an ember starts cooler |
| `fire.cooling.licks.keys` | 5 | count |  | own: a lick or an ember starts cooler |
| `fire.cooling.embers.stops` | 1, 0.6, 0.35 | ratio | θ of flame, ember, dark | own: a lick or an ember starts cooler |
| `fire.cooling.embers.k` | 1.4 | ratio | u | own: a lick or an ember starts cooler |
| `fire.cooling.embers.ambient` | 0.3 | ratio |  | own: a lick or an ember starts cooler |
| `fire.cooling.embers.power` | 1.2 | ratio | θ | own: a lick or an ember starts cooler |
| `fire.cooling.embers.keys` | 4 | count |  | own: a lick or an ember starts cooler |
| `fire.cooling.sheets.stops` | 1, 0.8, 0.5, 0.25 | ratio | θ of core, flame, ember, dark | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.sheets.k` | 1.8 | ratio | u | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.sheets.ambient` | 0.2 | ratio |  | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.sheets.power` | 1.2 | ratio | θ | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.cooling.sheets.keys` | 6 | count |  | own: the cooling law's form is Newton's (heat.rs); its numbers by eye |
| `fire.bed.rate` | 30 | /s | n | own: E3: a count held under one instance's fill at 8 m |
| `fire.bed.lifetime` | 0.25, 0.45 | s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.speed` | 0.05, 0.15 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.size` | 0, 0.2, 1, 0.16 | m | ts, at most fire.bed.size.cap × radius | own: no glow wider than the bowl, whose few large blobs would each flash at a large size (E2) |
| `fire.bed.size.cap` | 1.25, 1 | ratio | radius | own: no glow wider than the bowl, whose few large blobs would each flash at a large size (E2) |
| `fire.bed.size_random` | 0.8, 1.2 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.alpha` | 0, 0, 0.25, 0.6, 1, 0 | ratio | 1 / √max(n, 1) (the middle key's value) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.emissive` | 2.2 | ratio | 1 / max(n, 1)^fire.bed.emissive.exp | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.emissive.exp` | 0.35 | ratio | max(n, 1) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.emissive.sheets` | 1.6 | ratio | b (the glow the sheets' bed is drawn at) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.blend` | 0.6 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.soft` | 0.08 | m | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.bed.priority` | 3 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.rate` | 26 | /s | nf / √max(√L, 1) × (1 − b) | own: E3: a count held under one instance's fill at 8 m |
| `fire.flames.lifetime` | 0.5, 0.9 | s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.speed` | 2, 3 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.spread_deg` | 6 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.gravity` | 0.9 | m/s2 | height (up) | own: buoyancy, by eye |
| `fire.flames.drag` | 9 | /s | 1/√L | own: held near the bed by drag, so the base stays put |
| `fire.flames.noise.strength` | 0.25 | m/s | sway × fl^exp × √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.noise.strength_exp` | 1.5 | ratio | fl | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.noise.frequency` | 2 | /m | sway / h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.noise.speed` | 1.6 | /s | 1/√L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.size` | 0, 0.22, 0.35, 0.42, 1, 0.3 | m | ts × √height (× big at the middle key) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.size_random` | 0.6, 1.4 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.alpha` | 0, 0, 0.12, 1, 0.5, 0.85, 0.8, 0.35, 1, 0 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.emissive` | 3.4 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.rotation_deg` | -16, 16 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.fps` | 2.5 | /s | fl | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.blend` | 0.55 | ratio |  | own: the opacity of a flame as its emissivity, e = 1 - exp(-k w): more cover than glow; the blend's number by eye |
| `fire.flames.flipbook` | 4, 4 | count | cols, rows | limit: the flames texture's atlas (specula-scintilla textures.rs) |
| `fire.flames.soft` | 0.12 | m | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.flames.priority` | 3 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.rate` | 9 | /s | n × (1 − b) | own: E3: a count held under one instance's fill at 8 m |
| `fire.licks.lifetime` | 0.3, 0.5 | s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.speed` | 1.2, 1.8 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.spread_deg` | 12 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.disc` | 0.5 | ratio | radius | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.gravity` | 1.2 | m/s2 | (up) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.drag` | 1.5 | /s | 1/√L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.noise.strength` | 0.3 | m/s | min(fl, cap)^exp × √L | own: held under the tongues' own curl, so a high flicker does not set pieces drifting off on their own |
| `fire.licks.noise.strength_cap` | 1.8 | ratio | fl | own: held under the tongues' own curl, so a high flicker does not set pieces drifting off on their own |
| `fire.licks.noise.strength_exp` | 1.2 | ratio | fl | own: held under the tongues' own curl, so a high flicker does not set pieces drifting off on their own |
| `fire.licks.noise.frequency` | 2.2 | /m | 1/h | own: held under the tongues' own curl, so a high flicker does not set pieces drifting off on their own |
| `fire.licks.size` | 0, 0.07, 0.3, 0.1, 1, 0.03 | m | h (× big at the middle key) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.size_random` | 0.7, 1.3 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.alpha` | 0, 0, 0.2, 0.8, 0.7, 0.4, 1, 0 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.emissive` | 3 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.flipbook` | 4, 4 | count | cols, rows | limit: the billow texture's atlas (specula-scintilla textures.rs) |
| `fire.licks.blend` | 0.8 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.soft` | 0.1 | m | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.licks.priority` | 2 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.light.brazier` | 0.6 | ratio | A(S) × height | own: the most that leaves the ground under it orange, not washed to cream, by day |
| `fire.light.area_exp` | 1.8, 1.2 | ratio | S = radius / radius_ref × size: to a brazier, above it | calculated: 1.8: the flame's projected area as drawn, radius × flame length with L ~ S^0.8 by Heskestad's law (J11-4, as fire.law.flame_length_exp), so S × S^0.8 (EFFECTUS.md, "The look, round 4", fire's light); 1.2: the engine's own, a compromise, said (the engine's lights are not in the units of real daylight) |
| `fire.light.max` | 1000 | ratio |  | limit: the effect format's ceiling of a light's intensity |
| `fire.light.fall` | 0.05 | ratio |  | own: the reach where the light falls to a twentieth (EFFECTUS.md, "The look, round 4") |
| `fire.light.min_range` | 0.3 | m |  | own: the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.4) |
| `fire.light.offset` | 0.6, 0.03 | m | h, at least the second | own: the flame's centre of brightness |
| `fire.light.breath_max` | 2.6 | hz |  | own: under the flash rule's 3 a second |
| `fire.head.rate` | 24 | /s | n | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.lifetime` | 0.25, 0.4 | s |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.sphere` | 0.55 | ratio | radius | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.speed` | 0.02, 0.08 | m/s |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.size` | 0, 1.5, 1, 1.1 | ratio | radius (the values) | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.size_random` | 0.8, 1.2 | ratio |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.alpha` | 0, 0, 0.3, 0.9, 1, 0 | ratio |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.emissive` | 2.6 | ratio |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.blend` | 0.35 | ratio |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.soft` | 0.5 | ratio | radius | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.head.priority` | 3 | ratio |  | own: a compact knot of the hottest flame, so the fire has a source |
| `fire.embers.caps` | 3, 3 | ratio | √L, h: each at most | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.rate` | 9 | /s | embers × n | own: E3: a count held under one instance's fill at 8 m |
| `fire.embers.lifetime` | 1.2, 2.4 | s | capped √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.spread_deg` | 20 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.speed` | 1, 2.2 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.gravity` | 0.3 | m/s2 | (up) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.drag` | 0.8 | /s | 1/√L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.noise.strength` | 0.5 | m/s | √L | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.embers.noise.frequency` | 0.9 | /m | 1/h | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.embers.noise.speed` | 0.7 | /s | eddies | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.embers.size` | 0, 0.035, 1, 0.018 | m | capped h (the values) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.embers.size_random` | 0.4, 1.8 | ratio |  | own: a coal's glow, not a spark's white |
| `fire.embers.alpha` | 0, 0, 0.05, 1, 0.7, 0.8, 1, 0 | ratio |  | own: a coal's glow, not a spark's white |
| `fire.embers.emissive` | 2.2 | ratio |  | own: a coal's glow, not a spark's white |
| `fire.embers.stretch` | 0.025 | s |  | own: a coal's glow, not a spark's white |
| `fire.embers.priority` | 2 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.cap` | 2 | ratio | √L: at most | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.tail_gain` | 1.6 | ratio | soot | own: the smoke's tail, the soot's colour brightened (DERIVED_BY_A_GAIN) |
| `fire.smoke.tail_gain.fallback` | 0.18, 0.16, 0.16 | colour | a soot colour that does not read | own: a dark grey for a soot colour that does not read |
| `fire.smoke.rate` | 2, 5 | /s | (the first + the second × smoke) × min(smoke / full_at, 1) × nf / (1 + sheets × b) | own: from none at smoke 0 (no base rate that would appear at once), full by a quarter |
| `fire.smoke.rate.full_at` | 0.25 | ratio | smoke | own: from none at smoke 0 (no base rate that would appear at once), full by a quarter |
| `fire.smoke.rate.sheets` | 0.6 | ratio | b | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.lifetime` | 3, 4.5 | s | capped √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.spread_deg` | 10 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.disc` | 0.6 | ratio | radius | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.speed` | 1.4, 2 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.drag` | 1 | /s | 1/√L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.gravity` | 0.15 | m/s2 | (up) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.noise.strength` | 0.2 | m/s | √L | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.smoke.noise.frequency` | 0.5 | /m | 1/h | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.smoke.noise.speed` | 0.25 | /s | eddies | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.smoke.size` | 0, 0.3, 0.4, 0.9, 1, 1.8 | m | hs (the values) | own: the plume widens as it entrains (smoke's model, smoke.rs), by eye |
| `fire.smoke.alpha` | 0, 0, 0.3, 0.3, 0.55, 0.2, 1, 0 | ratio | (the middle keys' values + fire.smoke.alpha.smoke × smoke) / max(hs, 1) | own: fades in slowly, so it is thin while it rises through the fire's own light |
| `fire.smoke.alpha.smoke` | 0.3, 0.15 | ratio | smoke (the middle keys) | own: fades in slowly, so it is thin while it rises through the fire's own light |
| `fire.smoke.size_random` | 0.7, 1.35 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.spin_deg` | -12, 12 | deg/s |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.emissive` | 1 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.flipbook` | 4, 4 | count | cols, rows | limit: the billow texture's atlas (specula-scintilla textures.rs) |
| `fire.smoke.soft` | 0.5 | m | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.smoke.priority` | 0.5 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.rate` | 14 | /s | (s / scale)^exp × b / √height × puffs | own: as many alive at any height (E2) |
| `fire.sheets.rate.scale` | 10 | ratio | s | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.rate.exp` | 0.5 | ratio | s / scale | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.lifetime` | 0.52, 0.8 | s | √L / puffs | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.disc` | 0.56 | ratio | radius | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.speed` | 0.64, 1.04 | m/s | √L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.spread_deg` | 6 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.gravity` | 0.9 | m/s2 | height (up) | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.drag` | 5 | /s | 1/√L | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.noise.strength` | 0.12 | m/s | fl^exp × √L | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.noise.strength_exp` | 1.5 | ratio | fl | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.noise.frequency` | 1.2 | /m | 1/h | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.noise.speed` | 1.6 | /s | 1/√L × eddies | own: E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28) |
| `fire.sheets.size` | 0, 0.3, 0.3, 0.5, 1, 0.44 | m | h / √height (the values) | own: a sheet grows as the square root of the flame's height |
| `fire.sheets.size_random` | 0.8, 1.25 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.alpha` | 0, 0, 0.35, 0.5, 0.6, 0.44, 0.85, 0.18, 1, 0 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.emissive` | 2.6 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.rotation_deg` | -8, 8 | deg |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.flipbook` | 4, 4 | count | cols, rows, over each sheet's life | limit: the blaze texture's atlas (specula-scintilla textures.rs) |
| `fire.sheets.blend` | 0.6 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.soft` | 0.12 | m | h | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.priority` | 3 | ratio |  | own: E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own) |
| `fire.sheets.bed_colour` | 0.4, 0.7, 0.3 | ratio | b: flame to ember at the middle key, at the last, and the last darkened | own: a bed of embers glowing orange to deep red with dark between |
| `fire.sheets.bed_colour.at` | 0, 0.4, 1 | ratio | the keys' places | own: a bed of embers glowing orange to deep red with dark between |
| `fire.hold.lifetime` | 0.01 | s | the least, to Scintilla's MAX_LIFETIME | limit: Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said |
| `fire.hold.noise.strength` | 50 | m/s | the most | limit: Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said |
| `fire.hold.noise.frequency` | 0.001, 20 | /m | the least, the most | limit: Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said |
| `fire.hold.noise.speed` | 20 | /s | the most | limit: Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said |
| `fire.hold.soft` | 10 | m | the most | limit: Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said |

The cooling model's own (`heat.rs`), listed under fire, the entry it was first named for; `explosion`, `sparks`, the old built-ins and the flash rule's hold of every entry read them too:

| Name | Values | Unit | Times | Source |
|---|---|---|---|---|
| `heat.radiance_floor_exp` | 4 | ratio | θ (no key dimmer than the first × θ to it) | calculated: radiant exitance as T^4 (J12-2's note), applied to θ, the model's coordinate, not T over its first value (EFFECTUS.md 2.2) |
| `heat.luminance` | 0.2126, 0.7152, 0.0722 | ratio | linear R, G, B | R8-C5/C5-3, row 'L = 0.2126 R + 0.7152 G + 0.0722 B' |
| `heat.red_share` | 0.8 | ratio | linear R + G + B | R8-C5/C5-2, row 'Note 3' |
| `heat.held_share` | 0.78 | ratio | linear R + G + B | own: under the rule's 0.8, with room for rounding |
| `heat.max_keys` | 16 | count |  | limit: Scintilla's most keys a gradient may have |

Owed (1(b): a number nobody has worked out; no composer reads it):

| Name | Unit | What | By | Replaces |
|---|---|---|---|---|
| `fire.law.flame_length_ref` | m | L0, the drawn default flame's 50% height in metres (EFFECTUS.md 2.2): the height the flame's top passes half the time, worked out from the emitters' closed form and measured over seeds; 1 m read from the light's place is not a source | item L | none |
<!-- effectus-numbers: fire constants end -->

The sheets' own template (in `sheets_of`) is read by B's guard as the others are; its flipbook,
4 × 4 over each sheet's life, is `fire.sheets.flipbook`, Lim: the `blaze` texture's atlas
(`textures.rs:105`).

**The guards, looked at and not named** (each a row of the literal guard's lists in
`src/tests/numeri.rs`, `FIRE_GUARDS` and `HEAT_GUARDS`, by its literal, its expression and how
many times the file holds it: 1(b)). In `fire.rs`: the rounding to 1/1000 (the closure `r` in
`make` and `sheets_of`); the floors at the default fire, whose scale is 1 by definition
(`s.max(1.0)`, `n.max(1.0)`, `tm.max(1.0)`, `hs.max(1.0)` in `make`, and the comparison
`s <= 1.0` in `light_area`); the uncarried sway, an identity factor `(1.0, 1.0)`; the complements
`1.0 - b` (`make`), `1.0 - bc[2]` (`sheets_of`) and `1.0 - EDDIES_SLOW` (`carried_eddies`); the
divisor with no sheets, `1.0 + SMOKE_RATE_SHEETS`; a channel held at its top and the smoke's ramp
held at full (`.min(1.0)` in `make`); the comparisons with nothing (`b > 0.0`, `k > 0.0`,
`sm > 0.0`, `x > 0.0`); the floors against nothing 1e-3 (`fl.max`, `fl.clamp` in `make` and
`sheets_of`; `s.max` in `light_area` and `puffing_hz`; `radius.max` in `puffing_hz`); the
scale's clamp at 400 (`light_area`); the factor 2 that makes a diameter of a radius
(`puffing_hz`); in `hold`, the nine scales of 1 (identities: the hold only clamps) and the
minimums 0 (floors at nothing); the white a colour that does not read falls back to (`rgb`); the
clamp to the unit range and the polynomial 3t² − 2t³ (`smoothstep`); the exponent one half,
which `pow_of` takes as a square root; and a curve's key as a (place, value) pair
(`as_chunks::<2>()` in `curve` and `keys`). In `heat.rs`: a curve's two ends at least
(`n.clamp(2, max_keys())` in `curve_of` and `library_curve`); the complement in `theta`; the white
a colour that does not read falls back to, and the white a black key takes its hue from before
any key (`library_curve`); the comparisons with nothing (in `stops_at`, `library_curve`,
`saturated_red`, `keys_red_between`, `hold_red` and `hold_gradient_traced`, the first key's
`i == 0` and the luminance not yet read, `0.0f32`, among them); the floors 1e-4, 1e-5 and 1e-6
(`curve_of`, `library_curve`, `stops_at`) and the tolerance 1e-4 in comparing two luminances
(`hold_gradient_traced`); the rounding of a key's place to 1/1000 (`curve_of`, `library_curve`,
`hold_gradient_keys`); a channel held to its range (`.min(1.0)`) and a value to its unit range
(`.clamp(0.0, 1.0)`); the byte step 1/255 and its 8 tries (`hold_red`, `hold_gradient_traced`);
the 32 steps of a blend's search, from its first (`hold_gradient_keys`); and a curve's pairs of
keys (`.windows(2)`, `keys.len() > 1`, `saturating_sub(1)`). The sRGB transfer itself is
Scintilla's (`specula_scintilla::curve`), whose numbers R8-C5/C5-3 gives; it is that crate's to
name. The structural forms of the templates are 1(b)'s list. Besides its rows the guard lists the
numbers `fire.rs` and `heat.rs` may read from elsewhere (`LIMITS_READ`: Scintilla's six limits
that `hold` holds to) and the spans it does not read (`EXEMPT_OPENERS`, `EXEMPT_STATEMENTS`: the
argument table and the narrowed range; a top-level `Constant`'s initialiser; a `#[cfg(test)]`
item).

Not in this list: `sound.rs`'s fire recipe (`crate::sound::fire`, called at `fire.rs:289`): a sound's
numbers are a part of their own and an item of their own.

#### 2.5 The drawn flame's height, L₀ (build item L: the text)

Status: **text only; nothing measured or coded.** Written 2026-12-11 (`b0300ac8`, lane
`m6-fx-flamma`); reviewed (`rev-fxl/1`: "measure and code from it after these named changes");
revised the same day after that review and the lead's decisions on it (`7be75c71`); re-checked
(`rev-fxl/2`: "measure and code from it after these named changes"); and changed again after the
re-check and the lead's decisions on it (this text). **This round's changes are not re-reviewed.**
A figure says where it comes from: **"the review's"** are rev-fxl/1's own probes (its raster of the
composited image, its quadrature, its runs of the evaluator: `C:/lv/lanes/rev-fxl/1/`); **"the
re-check's"** are rev-fxl/2's (its raster with the engine's filter modelled on the CPU, 32 seeds ×
32 instants: `C:/lv/lanes/rev-fxl/2/`); **"the first text's"** are this section's first version's
sanity run (64 seeds, `C:/lv/lanes/fxl/1/`); **"a specification run"** are this revision's probe
(`C:/lv/lanes/fxl/2/sprobe.rs`, compiled in and removed), made only to settle the image's pixel and
its sampling. None is the measurement (7). The code read: `fire.rs` (`make`, `sheets_of`, the
constants of 2.4), Scintilla's `eval.rs` (`evaluate`, `emitter`, `particle`, `spawn`, `cap`,
`ballistic`), `noise.rs` (`curl`, `value_noise`), `curve.rs` (`Curve::eval`, `Gradient::eval`,
`srgb_to_linear`), `textures.rs` (`builtin`, `flames`, `billow`, `blaze`, `levelled`, `sheet`); the
GPU's `particle.vert`, `particle.frag`, `effects_light.glsl` (`display`) and `composite.frag`,
`effects.rs` (its module notes state the particles' blend) and `render.rs` (the blend state); and
the engine's `vfx.rs` (the frame's far-to-near key, `order_bits`; the particle textures'
`sampler()`).

**What the experiments measure.** S1's words (R8-C3/C3-2, row `Definition of flame height`):
"experiments use the height where luminous flame is seen 50% of the time". Read as a procedure: film
the flame from the side against a dark background; at each height z, the **intermittency** I(z) is the
fraction of frames in which luminous flame is seen at z; the flame height is the z where I(z) = 0.5.
The filed sources give neither the camera's nor the eye's threshold for "luminous", nor what counts as
"at z" for a flame torn into pieces; (2), (3) and (5) say what the engine takes for each, as its own.

**How the result is worded, everywhere** (this text, the constant's source, a report, an answer):
"L₀(τ = 0.1) = x m, the 50% height of the drawn default fire's luminous image (pixels 2.5 mm ×
s^0.8, nearest texel); a m at τ/2, b m at 2τ". Never "the fire's flame height" bare: the number is
a property of the engine's drawing, read through a floor and a pixel that are conventions ((2),
(3)).

**(1) Which emitters are the flame.** From the composer, by emitter name:

- `make` writes `bed`, `flames` (the tongues) and `licks` always, and `sheets_of` adds `sheets` when
  b > 0, b = smoothstep(`fire.law.sheets_from`, `fire.law.sheets_to`, s) = smoothstep(2.5, 6.25, s),
  s = `radius` / 0.16: from radius 0.4 m. The tongues' rate is `fire.flames.rate` × … × (1 − b) and
  the licks' `fire.licks.rate` × n × (1 − b), so from s = 6.25 (radius 1 m) they are 0 and `make`'s
  last `retain` drops them. **The flame is `bed`, `flames`, `licks` and `sheets`, those of them the
  composition holds:** at radius 0.03, 0.08, 0.16 and 0.35 (s ≤ 2.19, b = 0) the bed, the tongues
  and the licks; at 1.6, 3 and 5 (b = 1) the bed and the sheets; above 0.4 m and under 1 m all
  four; at 0.4 m itself b = 0, so no sheets yet, and the three of the small fire.
- **The bed is flame:** it is drawn as the flame's base (`fire.cooling.bed`: "the bed is the hottest
  and cools little"), on the burning surface the experiments measure height from. It can decide I(z)
  only low down (its top, by its numbers: the disc at y = 0, speed at most 0.15 m/s up for at most
  0.45 s, half its largest quad, 0.24 m, so under 0.19 m at the default), where the tongues stand
  anyway.
- **Not the flame:** `head` (only with `carried`: "the burning wrap the flame leaves from",
  `fire.head.*`): the torch's fuel glowing, not flame above it; its top is under the sphere's radius
  plus its fastest speed times its longest life plus half its largest size, 0.55 r + 0.08 × 0.4 +
  ½ × 1.5 r × 1.2 = 1.45 r + 0.032 m (0.148 m at the torch's radius 0.08; the review checked the
  bound). That is not far under the torch's flame (0.157 m by the first text's sanity run, one
  particle at a time, at its radius and `height` 1, without `carried`), so for the torch the choice
  matters, and the torch is a report only (7): no number rests on it, and at the default fire there
  is no head. `embers` (`texture` `spark`, additive, stretched): hot specks carried up the plume,
  firebrands, not the continuous luminous flame (no observer counts a spark); an ember above the
  flame would otherwise be read as flame. `smoke`: soot, `lit`, alpha-blended, emissive 1 (it shows
  the scene's light, it does not glow). At the default fire `embers` and `smoke` are 0 and their
  emitters are not composed; the campfire and the bonfire set both, and the rule leaves them out
  there too: **they are composed and not drawn into the image** (2).
- **The set is held by name** ((8), test 4): the emitter names fire composes are exactly these seven,
  four flame (`bed`, `flames`, `licks`, `sheets`) and three not (`head`, `embers`, `smoke`); an
  emitter added or renamed fails that test until this list classifies it.

**(2) The image.** L₀ is read off one image an instant: the flame's particles drawn as the engine
draws them, over black, from the side. (The review's finding 1: a camera thresholds a picture, in
which overlapping particles add; the first text tested each particle's light alone. That rule is
kept only as a named stand-in, (6).) **The image is specified so that two people draw the same
one:**

- **The view:** orthographic, level, looking along −Z: the view's forward (0, 0, −1), its right +X,
  its up +Y; the fire placed at the origin, its disc in the XZ plane. *Why orthographic:* a pixel's
  row is then one height at every depth, so the image's rows are heights in metres; through a
  perspective camera a tongue nearer the eye stands higher on the screen than its height, and the
  top read would be the camera's, not the flame's. *Why level and from the side:* the experiments
  film a flame so (S1). *Why −Z:* any horizontal axis gives the same distribution (the fire's draws
  are symmetric about Y; one seed's curl field is not, and the seeds average it); one axis is fixed
  so that the image is one image. `particle.vert` builds an upright quad on the camera's right and
  up in every view (`particle.vert:60–63`; `ortho_view()` gives only a stretched quad's forward), so
  in this view it places a quad of side `size` turned by r with its right (cos r, sin r) and its up
  (−sin r, cos r) in (x, y); no flame emitter is stretched or flat.
- **The pixels:** square, of side **p = 0.0025 m × s^0.8**, s = `radius` / 0.16 (2.5 mm at the
  default, 15.8 mm at the bonfire's radius), on a grid anchored at the origin: pixel (i, j) is
  [i p, (i + 1) p) × [j p, (j + 1) p) in (x, y), its centre ((i + ½) p, (j + ½) p), **row j at
  height z_j = (j + ½) p**. The image is every pixel a flame quad reaches: it has no frame edge.
  *Why s^0.8:* the composer's law draws the flame L₀ s^0.8 long, so the flame spans about the same
  number of rows at every radius where it follows the law (about 110 at the default; about 72 at
  radius 1.6, where the drawing falls short of it, (9)). At the default a pixel is finer than most texels it
  shows (a tongue's texel is its side over 96: 1.4 to 6.1 mm over `fire.flames.size` and
  `size_random`; the bed's is its side over 64, 2.5 to 3.1 mm). **The pixel is part of the
  convention, as τ is** (the re-check's judgement, adopted): p = 2.5 mm × s^0.8 and the nearest
  texel ((2) below) are in L₀'s definition, so L₀ is specified at that pixel, and the halved pixel's
  L is printed beside it (7). The stop at **0.0015 m × s^0.8** guards against a pixel too coarse for
  the flame (halving it moves L₀ by more: item L stops for the lead, and the coder does not choose
  a smaller pixel); it claims no convergence. A specification run (32 seeds × 32
  instants, the instants of (7)): at the default, L₀ (A) 0.2812 m at 2.5 mm and 0.2819 at 1.25 mm
  (+0.0007); (B) 0.2818 and 0.2823; at radius 1.6 (8 seeds × 32 instants), (A) 1.1823 m at 15.8 mm and 1.1860 at 7.9 mm (+0.0037, under the bound's 0.0095); (B) 1.1863 and 1.1917.
- **What is drawn:** the flame emitters' particles ((1)), as `eval::evaluate` gives them with no
  thinning; over black, with no geometry, so `particle.frag`'s scene distance is "far" at every
  pixel: nothing is discarded behind geometry, and the `soft` fade is 1.
- **Which pixels a particle covers:** those whose centre is inside its quad. With (dx, dy) the
  centre's offset from the particle's (x, y) (`Particle.position`, the curl noise's push included),
  q_x = (dx cos r + dy sin r) / size and q_y = (−dx sin r + dy cos r) / size, r the particle's
  `rotation` and `size` its quad's side; covered when |q_x| < ½ and |q_y| < ½ (a test at the
  pixel's centre, as the GPU's; a centre exactly on an edge is left out, **a convention of this
  image**, not the GPU's rule, whose top-left rule keeps some edges). cos and sin by `dmath` (the crate's
  determinism lints).
- **The texel: nearest, at the texture's base level.** In the particle's flipbook cell f = `frame`
  mod (cols × rows), the texel at column ⌊(q_x + ½) w⌋ and row ⌊(½ − q_y) h⌋, w × h the cell's
  texels, each held to the cell (`particle.vert`'s `v_uv`: "the quad's top (q.y = 0.5) shows the
  cell's top"); its alpha α_t = byte / 255 (the textures are `srgb`: their alpha is linear) and its
  grey g = `curve::srgb_to_linear`(byte / 255) (the four textures are grey: the review asserted it on
  every texel). *Why nearest:* as the pixel shrinks the image tends to the texels' own picture, which
  no GPU decides. *The engine's sampler, sized:* `vfx.rs`'s `sampler()` is `TextureSampler::default()`
  with clamp to edge (bilinear, trilinear mipmaps, anisotropy), which in this view is bilinear at the
  base level wherever a pixel is smaller than a texel, and a coarser mip level wherever a texel is
  smaller than a pixel. **The gap, sized by the re-check** (`rev-fxl/2`: its CPU model of the
  engine's filter, the trilinear filter over box mips as `specula_gpu::generate_mips` makes them,
  lod = log₂(p × cell texels / size), grey mips kept in float; **no GPU capture**), 32 seeds × 32
  instants:

  | L₀ (A), m | nearest | bilinear at the base level | the engine's trilinear |
  |---|---|---|---|
  | the default (p 2.5 mm) | 0.2812 | 0.2798 | 0.2797 (−1.5 mm) |
  | radius 1.6 (p 15.8 mm) | 1.1453 | | 1.1323 (−13 mm, 1.1% of L) |

  At the default it is not only the licks (100% of them) whose texel is under the pixel: 13.7% of
  the tongues' particles and 23% of the bed's are too; at radius 1.6 the sheets are magnified (lod
  ≤ 0 in every one), so the gap there is nearest against bilinear. **The measuring prints the
  engine-filter reading** ((7) 6) at the default and at item S's radii, so that C's drawn value and
  S can say how far the engine's own filter differs. Nearest stays the convention (above).
- **What a covered pixel takes.** a = clamp(α_t · clamp(α_p, 0, 1), 0, 1), α_p the particle's
  `color[3]` (`particle.vert` clamps it, `particle.frag` multiplies and clamps); **when a < 1/512
  the fragment writes nothing** (`particle.frag`'s discard). Otherwise it writes the light
  a · Y(rgb_p ⊙ (g, g, g)) = a · g · Y(rgb_p), rgb_p the particle's `color[0..3]` (`eval.rs`'s
  `particle`: the gradient's linear colour × the tint × `emissive` × `intensity`) and Y(c) =
  0.2126 c_R + 0.7152 c_G + 0.0722 c_B (`heat.luminance`, R8-C5/C5-3), and it covers what is behind
  by a · (1 − additive), additive the emitter's `blend` (`fire.bed.blend` 0.6, `fire.flames.blend`
  0.55, `fire.licks.blend` 0.8, `fire.sheets.blend` 0.6). That is `particle.frag`'s output
  (`display(v_color.rgb × tex.rgb) × a`, its alpha `a × (1 − additive)`) through the pipeline's
  premultiplied blend (`render.rs`: source factor one, destination factor one minus the source's
  alpha), as `effects.rs` states it ("Premultiplied blending with alpha × (1 − additive)"), on the
  HDR path, where `display` multiplies by the exposure (1, the default) and clamps at 60,000:
  scene-linear light. The blend is linear in each channel and Y is linear, so a pixel's luminance
  blends as its colour does: **with L = 0 (black) before the first particle, each particle k that
  covers the pixel, in the order below, makes**

  **L ← a_k · g_k · Y(rgb_k) + (1 − a_k (1 − additive_k)) · L.**

- **The order:** far to near, as `vfx.rs` sorts a frame (the key `!order_bits(d) << 32 | index`, d
  the particle's distance along the view's forward): here d falls as z rises, so **the particles go
  by z ascending, and particles of equal z by their index in `evaluate`'s output, the lower
  first.**
- **Precision, sized:** the GPU's record packs the colour as half floats (`particle.vert`,
  `unpackHalf2x16`), a relative step of at most 2⁻¹¹ in a particle's light where the image uses the
  evaluator's f32: by L₀'s slope in τ (about τ^(−0.3), (3)), under 0.1 mm of L₀. The GPU's cos and
  sin are not `dmath`'s: a difference of the order of f32's step, far under a texel.
- **A pixel is luminous when L ≥ τ** ((3)).

**(3) τ, a convention.** **τ = 0.1, the fire constant `fire.law.luminous_floor`** (2.4; `Own`; unit
`ratio`: a pixel's scene-linear luminance as a ratio of display white, 1.0, at exposure 1, before
the tone map; of the table's units, `ratio` is the one whose meaning, a number of a reference, fits).
The measuring and the test read it from fire's constants; no composer reads it.

- *Why a floor at all:* in a dark laboratory the luminous zone of a sooty flame is soot glowing far
  above its background, and its edge is where the eye's or the camera's threshold falls; S1 names no
  threshold. A drawn flame has no physical edge: its tongues fade by their alpha curves and cool by
  their colour curves, so any floor cuts them somewhere, and the cut is a choice.
- *What 0.1 is, and is not:* **a convention**, a round number. R8-C5/C5-2's 10% (row `General
  flash`: "10% or more of the maximum relative luminance") is the size of a *change* that counts
  toward a flash, a seizure risk, on the *displayed* pixel; it is no threshold of seeing (a patch at
  1% of white over black is plainly seen). **τ borrows the number and nothing else.** Where it cuts
  the default fire is a reading of the numbers, not a reason for it: by the evaluator's curves a
  tongue's own brightness P = clamp(α_p) · Y(rgb_p) is 1.27 at a tenth of its life, 0.58 at 0.2,
  0.27 at 0.3, 0.12 at 0.4 and 0.05 at 0.5, and its texels' T = α_t · g is at most 0.34 to 0.89 by
  frame (the first text's), so alone a tongue is luminous in about the first 40% of its life; on
  the image tongues that overlap add, and their cooled tails pass the floor together.
- *What the display shows* (scene light is not what a person sees):
  - **The HDR path** (`display` linear; `composite.frag` adds the bloom, then applies ACES when
    `sky.w > 0.5`): a pixel at τ shows as aces(0.1) = 0.126. The display's 0.1 is scene light
    **0.0852** (aces⁻¹(0.1)), where L₀ is 0.2832 m against 0.2706 m at 0.1 (the review's, one
    particle at a time: +0.013 m); the measuring takes it again on the image (7).
  - **Bloom** is added before ACES (`composite.frag`: the bloom blur × `bloom`); it lifts the pixels
    near bright ones, so the top seen through the post is higher than the image's. Not sized ((10)).
  - **The LDR path with the tone map** (`sky.w > 0.5`: `display` applies ACES to each particle's
    colour before the blend): a texel writes α_p α_t · aces(rgb_p ⊙ g), as if τ were between about
    0.7 τ (dim texels) and 2.9 τ (the hottest) (the first text's, per texel); the measuring's τ/2
    and 2 τ bracket most of it.
  - **The LDR path without it** (`sky.w ≤ 0.5`: `display` returns linear light, and the 8-bit
    target clamps each blend's result at 1): at the top, where pixels stand near τ, the image of (2)
    up to that clamp and the target's 8-bit steps. Not sized.
- *Over a lit background* (not what the experiments do, and not measured): a pixel of luminance Y_bg
  under a particle reads (1 − a (1 − additive)) Y_bg + a · Y_disp, brighter than the background only
  where Y_disp > (1 − additive) · Y_bg, whatever the alpha: by day a tongue's cooled tail darkens the
  ground behind it (as `fire.rs`'s notes intend) and its young core brightens it. A flame height by
  day would be a contrast floor with the background as a number, a second definition; L₀ is the
  dark laboratory's.
- *How L₀ moves with τ:* the review's, one particle at a time (256 seeds × 64 instants): 0.3224,
  0.2832, 0.2706, 0.2067 and 0.1273 m at τ = 0.05, 0.0852, 0.1, 0.2 and 0.4; on the image (the
  review's raster, 16 seeds × 32 instants, the median of the highest luminous row): 0.336, 0.281 and
  0.221 m at τ = 0.05, 0.1 and 0.2. About τ^(−0.3) near τ: halving τ raises L₀ by a fifth and
  doubling it lowers L₀ by a quarter, far more than the spread over seeds. **The floor is the
  largest uncertainty in L₀, and a convention: so it is a named constant, printed beside L₀
  wherever L₀ is.**

**(4) The curl noise enters the image, and is sampled.** In `particle` the noise moves the drawn
position by c × `strength` × a × `scale`, c = `curl`(q · `frequency`, (birth + a) · `speed`, the
instance's seed), q the particle's place before the push (its offset from the emitter; its world
place when `carried` makes the emitter's `space` the world). So it moves every particle's quad.

- *A bound in closed form exists and is useless.* `value_noise`'s gradient has |∂v/∂x_i| < 1.875 × 2 =
  3.75 (the quintic fade's slope is at most 30/16 = 1.875, at the cell's middle; the difference of
  two lattice values in [−1, 1) is under 2, and the bilinear blend of four such differences no more);
  `curl`'s vertical part is 0.7 × [0.236 (g_z − g_x) + 0.707 (g_z + g_x)] over the two fields, so
  **|c_y| < 0.7 × (0.236 + 0.707) × 7.5 = 4.95** (the review checked it). For the tongues
  (`strength` 0.25 at the default) that allows 1.24 a metres at age a: 0.62 m at half a second, more
  than the flame. Its typical size is far smaller (the first text's: over 200,000 random places and
  phases, c_y's root mean square is 0.565 and the largest seen 2.31), but a typical size is no bound.
- *Nor are the pushes independent.* At one instant every particle of an emitter reads one field (its
  phase is the emitter's own time × `speed`; only the place differs), so tongues near one another are
  pushed together.
- *So the measuring samples it,* with the evaluator's own `curl` at every particle, over seeds (each
  seed its own field), and draws the fire once more with every flame emitter's `noise` set to none:
  the difference is the noise's share of L₀, reported (7).

**(5) The statistic: reading (A), on the image.** At an instant t the image is L_t ((2)).

- **I_A(z_j) = the share of the instants measured at which row j has a luminous pixel**: luminous
  flame seen at the height z_j, S1's "seen 50% of the time".
- **L₀ = the 50% crossing of I_A:** j* the greatest row with I_A(z_j*) ≥ ½, and
  **L₀ = z_j* + p · (I_A(z_j*) − ½) / (I_A(z_j*) − I_A(z_j*+1))**, read linearly to the next row up
  (the first text's crossing rule). **Decided (the lead, after `rev-fxl/2`): the linear reading**
  (without it L₀ is a row's centre, quantized to 2.5 mm against a test tolerance of 4 mm: the
  specification run's 0.2787 m by rows against 0.2812 m read linearly). It is exact where I_A
  crosses ½ once: the re-check (`rev-fxl/2`, its probe, 1,024 instants each) found I_A monotone
  with one downward crossing of ½ at the default, at radius 1.6 and at 1.6 with τ/2, and "the
  greatest row with I_A ≥ ½" and "the first row from below with I_A < ½, less one" the same row in
  each. **The measuring prints, for every run and every floor it reads, the number of downward
  crossings of ½ by I_A ((7)); item L stops for the lead if any run has more than one at τ** (at
  τ/2, 2 τ and 0.0852 the count is printed, and the reading stays the greatest row's). **No closed
  form is claimed for L₀: it is measured** (7).
- **Reading (B), printed beside it:** Z(t) the height z_j of the highest luminous row at t (with no
  luminous pixel, below every row); I_B(z_j) the share of instants with Z(t) ≥ z_j; L₀(B) the
  median of Z, read by the same crossing on I_B. I_A ≤ I_B at every row, so L₀(A) ≤ L₀(B).
- **Why (A) is the experiments' quantity, and where the two part.** (A) counts a height when flame is
  seen *at* it, (B) when flame is seen at it *or above*. With the crossing taken from the greatest
  row with I_A ≥ ½, a gap under a torn-off piece does not separate them; they part when detached
  pieces stand at heights that vary more than the top piece's luminous span. The review's
  constructed case: flame to 0.10 m always, and one piece 5 cm tall always present at a height
  uniform in 0.2 to 0.6 m: (B) reads 0.425 m (the median of the piece's top), (A) 0.10 m (no height
  above 0.10 m is lit half the time), and a person filming it would say a flame 0.10 m tall with a
  piece flying above it. At the default fire they agree: the review's raster read 0.2787 m for both
  (rows' centres, 32 seeds × 64 instants); the specification run, read linearly, 0.2812 (A) and
  0.2818 (B). **The measuring shows |L₀(A) − L₀(B)| ≤ 0.001 m at the default**, or item L stops for
  the lead, and prints both at every radius.
- *Why not a median over particles:* the experiments ask, frame by frame, whether flame is seen at a
  height, so one instant counts once, however many tongues it has; a median of particles' tops (the
  first review's alpha-weighted 0.44 m) is where a typical tongue ends, and it does not count
  instants.

**(6) The per-particle stand-in, and the formula that bounds it.**

- **The stand-in** (named; used for nothing but the check of (8), test 3): the first text's rule. A
  particle's texel is luminous by its own light alone, P · T ≥ τ (P = clamp(α_p, 0, 1) · Y(rgb_p),
  T = α_t · g); a particle's luminous top is the highest z(i, j) = y_p + size · (q_x sin r +
  q_y cos r) over its frame's texels with T ≥ τ / P, (q_x, q_y) the texel centre's place in the quad
  (x − ½, ½ − y), y_p the particle's height; Z_pp(t) the highest top over the flame's particles, and
  L_pp the median of Z_pp (reading (B)). **The threshold is exact:** a frame's texels sorted by T,
  the convex hull of the texel centres of every prefix kept where it changes, so the support at any
  r is the largest of q_x sin r + q_y cos r over the corners of the hull of the texels with T ≥ τ / P.
  (The first text's ladder of floors, 2^(−k/16) rounded to the larger set, lowered the threshold by
  up to 4.4% and read about 1.7 mm high, the review's; it goes.) For `soft` (the bed), T = (1 − ρ²)²
  in closed form, so the top is y_p + (size / 2) · √(1 − √(τ / P)), whatever r (none when P ≤ τ);
  the stored texels give the same to a texel.
- **Its error, the review's:**

  | radius | the stand-in, L_pp m | the image (B) m | pixel, instants |
  |---|---|---|---|
  | 0.16 | 0.2712 | 0.2787 (+0.0075; the particles' light summed with no cover: 0.3012) | 2.5 mm, 32 seeds × 64 |
  | 0.35 | 0.517 | 0.532 | 5 mm, 16 × 32 |
  | 1.6 | 0.705 | 1.165 (at 2 τ: 0 against 0.715) | 1 cm, 16 × 32 |

  At the bonfire a frame's brightest pixel is 0.19 by one particle alone and 0.81 on the image
  (medians over instants): the sheets light each other. **The stand-in is no measure of the drawn
  flame**, and nothing rests on it. It is kept because the formula below computes it exactly, from
  code written apart from the evaluator's, which checks the evaluator and the instants ((8), test
  3); the top rule, the one function the two share, is held by the brute scan ((8), test 2 (i)).
- *What the stand-in's top is, by the textures* (the first text's readings, upright, r = 0, the
  luminous top above the centre in sides): `flames` (16 frames of two to four tongues, levelled to
  equal cover): at T ≥ 0.1, 0.189 on average (0.016 to 0.349), never above 0.38; a frame's brightest
  texel is T = 0.34 to 0.89. `billow` (the licks): at T ≥ 0.1, 0.343 (0.245 to 0.443); brightest
  0.45 to 0.76. `blaze` (the sheets, by life): at T ≥ 0.1, 0.085 (−0.224 to 0.182); brightest 0.92
  young to 0.16 old. `soft`: 0.414 at T ≥ 0.1, the closed form's √(1 − √0.1) / 2 = 0.4135.
- **The formula.** Particles of a rate-emitter are born one to a slot of 1 / R seconds: particle i
  at (i + U_i) / R, U_i uniform in [0, 1) (`emitter`: `birth = (i + unit(id, F_JITTER)) / rate`), and
  each draws its life ℓ, speed v, direction, size factor ρ, start frame and rotation from fields of
  its own hash (`F_LIFE`, `F_SPEED`, `F_D1`, `F_D2`, `F_SIZE`, `F_FRAME`, `F_ROT`), taken as
  independent uniforms; θ names all of a particle's draws. **With the noise left out**, a particle's
  top at age a < ℓ is

  Z_top(a; θ) = y(a) + size(a / ℓ) · ρ · S(frame(a), r; τ / P(a / ℓ)),

  y(a) = v cos φ · S₁(a) + g · S₂(a), S₁ = (1 − e^(−k a)) / k, S₂ = (a − S₁) / k (`ballistic`: the
  disc spawns at height 0; g the emitter's upward `gravity`, k its `drag`; cos φ uniform in
  [cos `spread_deg`, 1], `cap`),

  P(u) = clamp(`alpha`(u), 0, 1) · Y(`color`(u)) · `emissive` (the curves of `Curve::eval` and
  `Gradient::eval`, linear between keys),

  S(f, r; t) the texture's support at the exact threshold, as above; for `flames`, frame(a) =
  ⌊a · `fps` + 16 · start⌋ mod 16, uniform at every age; for `billow` fixed and uniform; for `blaze`
  ⌊16 a / ℓ⌋. Let A_z(θ) be the set of ages at which Z_top ≥ z, and C_e(z, a) = ∫₀^a P_θ(a′ < ℓ and
  Z_top(a′; θ) ≥ z) da′ for emitter e. At an instant t of the steady fire, slot i of emitter e has a
  particle above z with probability **q_i(t, z) = R_e · [C_e(z, t − i/R_e) − C_e(z, t − (i + 1)/R_e)]**
  (ages held to [0, ℓ_max]), and, the slots tiling the time line, Σ_i q_i = R_e · E_θ |A_z(θ)|
  exactly, at every t. Summed over the flame emitters (each its own stream of hashes):

  **μ(z) = Σ_e R_e ∫₀^(ℓ_max,e) P_θ(a < ℓ and Z_top(a; θ) ≥ z) da,**

  the mean number of flame particles whose top is at or above z.
- **The bounds, and what each needs.** **I_B(z) ≤ min(1, μ(z)) under any dependence between the
  particles** (the union bound: the chance that some particle is above z is at most the sum of each
  one's; the curl noise's coupling included). **I_B(z) ≥ 1 − e^(−μ(z)) only when the slots are
  independent** (the noise off): the chance that none is above z is then Π_i (1 − q_i) ≤ e^(−Σ q_i).
  So L_pp lies under the z where μ = ½ always, and over the z where μ = ln 2 = 0.693 with the noise
  off; a Poisson count would sit on the lower bound.
- **The exact value with the noise off** (the review's finding 4): with independent slots,

  **I_B(z) = 1 − E_t Π_(e, i) (1 − q_i(t, z)),**

  the product over every slot of every flame emitter, E_t the mean over instants t of the steady fire
  (over one second when every flame emitter's rate is a whole number, their common period; otherwise
  over 10 s, at 1,000 instants a second). It is a point value, computed from the same quadrature as μ,
  and it can fail at the millimetre: **it is the check of the stand-in** ((7) 2; (8), test 3).
- *The quadrature:* C_e by draws of θ at each age (a deterministic sequence of draws, ages at 1/300 of
  the longest life, 4,000 draws an age), z on a 1 mm grid; its own error is taken by computing it
  again with twice the draws. **What it assumes:** the noise left out; the hash's fields independent
  and uniform; reading (B) of the stand-in; a particle's colour, size and alpha as the evaluator
  gives them at `Params::default()`, and no thinning.
- **Its values, the review's quadrature at τ = 0.1, beside the evaluator's stand-in** (256 seeds ×
  64 instants):

  | flame counted | z(μ = ln 2) | z(μ = ½) | the product's 50% | the stand-in, noise off | with noise |
  |---|---|---|---|---|---|
  | all | 0.2664 | 0.2760 | 0.2690 | 0.2684 | 0.2706 |
  | the tongues alone | 0.2664 | 0.2761 | 0.2691 | | |
  | the licks alone | 0.0731 | 0.1062 | 0.1008 | 0.1019 | 0.1004 |
  | the bed alone | 0.0948 | 0.0964 | 0.0951 | | |

  **The tongues decide the stand-in's L**, the bed and the licks standing under it. The first text
  said the licks alone read 0.101 m "against the formula's 0.073 ... the licks' curl is the likely
  cause": that was wrong. 0.073 is the bracket's lower end; with the noise off the evaluator reads
  0.1019, inside the bracket and 1.1 mm from the product, and the noise moves it by 1.5 mm. The
  licks are about one luminous particle at a time, far from a Poisson count, so the lower bound is
  loose for them.
- **What the formula is not:** a value of the image's L₀. No closed form is claimed for the image;
  the formula bounds and computes the stand-in, which the image is not ((6)'s table of errors).

**(7) The measuring**, so that two people get the same number:

- **What is evaluated:** at radius r, the composition `compose_word("fire", {"radius": r})`, every
  other argument at its default (`height` 1, `flicker` 0.22, `smoke` and `embers` 0, `carried`
  false, `size` and `intensity` 1, `light` on), as `Composite::effect`; at an alias, the alias as
  composed. `Instance::new(&effect, Params::default(), seed, 0.0, Placement::at([0, 0, 0]))` with the
  seed itself as the instance's seed (which the hashes and the curl read; not `seed_of`);
  `eval::evaluate` with one `EmitterPlan` an emitter, `keep` 1 (no thinning: the fire as composed)
  and `material` the emitter's index (to tell the emitters apart), no limit on particles or work. No
  canvas, no GPU: the image of (2), drawn from the flame emitters' particles, each flame emitter's
  texture from `textures::builtin`.
- **The instants:** t = T₀ + j / 8 s, j = 0..63 (8 s of each seed), T₀ = ℓ_max + 0.1 s, ℓ_max the
  longest life of the unseeded composition's flame emitters at that radius or alias (T₀ = 1 s at
  the default: the tongues live up to 0.9 s, so every particle alive then belongs to the steady
  stream). **At the default T₀ is fixed at 1 s**, for the test and for the seeded blocks too (a
  seed that changes a lifetime does not move the instants). The step is no multiple of the
  tongues' slot (1/26 s) or of their flipbook's frame (0.4 s). They are the test's instants ((8)),
  so that the test's sample is a block of the measurement.
- **The runs, and their seeds: the least set that feeds a decision this text names** (the re-check's,
  adopted; it replaces the first revision's 32 runs):
  - **The default at seeds 0..1023** (65,536 instants): sixteen disjoint blocks of 64 seeds, block b
    being seeds 64 b..64 b + 63, and block 0 the test's own sample. The constant, the blocks' SD, e,
    and L₀ at τ/2, 2 τ and 0.0852 come from these same images.
  - **The radii 0.4, 0.6, 1.0, 1.6, 3 and 5 at seeds 0..255** (16,384 instants each): item S's curve
    and `fire.law.flame_length_drawn`'s pairs.
  - **The pixel halved, at the default and at radius 1.6, at seeds 0..63, paired:** both pixels
    drawn on the same instants, the shift read as the difference of the two L on those instants.
  - **The engine's filter, at the default and at each of S's radii, at seeds 0..63, paired** the same
    way against nearest (the re-check's finding 2; the trilinear filter over box mips as
    `specula_gpu::generate_mips` makes them, lod = log₂(p × cell texels / size)).
  - **The seeded blocks** (seeds 0..63, the default, T₀ 1 s; (8) below).
  - **At seeds 0..63 only, with no decision resting on them:** the noise off; each flame emitter
    alone, with and without its noise; the aliases `campfire` and `bonfire`; the torch.
  - **Not drawn:** the bare radii 0.03, 0.08 and 0.35 (no decision rests on them; 0.08 and 0.35 are
    drawn as the torch and the campfire).
  *Why these sizes:* the review's runs (one particle at a time) read a standard error near 0.0004 m
  at 256 seeds × 64 instants and a standard deviation of 0.0007 m over blocks of 64 × 64; 1,024
  seeds bring the constant's own standard error near 0.0002 m, under the millimetre it is written
  to, and give the sixteen blocks the test's tolerance is taken from; 256 seeds give a ρ a standard
  error of about 0.0015 at the default's spread (0.0065 m a seed over √256, over 0.28 m), more at
  1.6, where the seeds spread more (printed at each radius, below);
  pairing on the same instants takes the seeds' spread out of a shift (the specification run's
  paired shifts were clean at 32 × 32).
- **The rows drawn:** from z_lo = 0.4 × 0.2812 m × s^0.8 × `height` (four tenths of the
  specification run's L₀ by the law, at that radius and height) up to every row a flame quad
  reaches (reading (B) needs the rows above the band). A pixel takes only the particles that cover
  it, so these rows are the whole image's. **If I_B at the lowest row drawn is under 0.95** (the
  printed range would start under the drawing), **the run is drawn again from z = 0 and said.**
  The runs of each flame emitter alone are drawn from z = 0 (the licks and the bed stand near 0.1 m).
- **The threshold** is exact: a pixel is luminous when L ≥ τ, compared as f32 with τ as f32. One set
  of images serves every floor (τ / 2, τ, 2 τ, 0.0852), each counted on the same images.
- **What is printed**, in one table (every L by reading (A) unless said):
  0. **In every run, at every floor:** the number of downward crossings of ½ by I_A over the rows
     drawn; more than one at τ in any run stops item L for the lead ((5)).
  1. **The default:** I_A and I_B on every row from where I_B is 0.95 to where it is 0.05; L₀ by (A)
     and by (B) and their difference (at most 0.001 m, (5)); L₀ at τ/2, 2τ and the display's 0.0852;
     each seed's own L (A) over its 64 instants, their mean, standard deviation σ_s, least and
     greatest, and the pooled L₀'s standard error σ_s / √1024 (instants of one seed are correlated,
     seeds are not); **the sixteen blocks' L (A), their standard deviation and range, and e = L(block
     0) − L₀, the test's own offset**; and beside them, as a comparison and not a check, McCaffrey's
     persistent and intermittent heights (J11-4) at the Q_auto the measured L₀ gives.
  2. **The noise off** (every flame emitter's `noise` set to `None` after composing): the image's L₀
     at 64 seeds (the noise's share, against 1); and **the stand-in's L_pp (B), over seeds 0..255 as
     in test 3 (seconds), beside the exact product's 50%
     height and the bracket** ((6)), the quadrature done twice (4,000 and 8,000 draws an age): the
     two agree within 0.001 m plus three times the quadrature's own change, or the evaluator, the top
     rule or (6) is wrong, and it is said. (The review's: 0.2684 against 0.2690.)
  3. **Each flame emitter alone** (the bed, the tongues, the licks), with and without its noise: the
     image's L, and the stand-in's beside the product.
  4. **The pixel halved:** the default and radius 1.6 at p / 2, paired on seeds 0..63: L by (A) and
     (B) at both pixels, printed beside L₀, and the shift with its standard error over the seeds;
     the image stands when each shift is at most 0.0015 m × s^0.8 ((2)), or item L stops.
  5. **The radii**, each at `height` 1: **0.4, 0.6, 1.0, 1.6, 3 and 5** (where the sheets take over:
     the curve item S starts from), at 256 seeds; and the aliases as composed at 64 (`torch`:
     radius 0.08, `height` 1.2, `carried`, its `head` not drawn; `campfire`; `bonfire`), the
     campfire's and the bonfire's flame emitters checked to have the same numbers as at their bare
     radius (their smoke and embers are emitters of their own), and said. At each: L(r) by (A) and
     (B) at τ/2, τ and 2 τ, **σ_s and the standard error σ_s / √n** (n its seeds), and the ratio
     ρ = L(r) / (`flame_length_ref` × s^0.8) against the composer's law (`fire.law.flame_length_exp`)
     with its standard error; at 0.4 m, whether |ρ − 1| ≤ 0.01 + 3 standard errors ((8): the pair
     written 1, or item L stops). These are `fire.law.flame_length_drawn`'s pairs ((8)).
  6. **The engine's filter**, paired on seeds 0..63 at the default and at each of S's radii: L by (A)
     with the trilinear filter over box mips beside nearest's on the same instants, and the
     difference with its standard error (C's drawn value and S say how far the engine's own filter
     differs; the re-check's CPU model of it read −1.5 mm at the default and −13 mm at 1.6, (2)).
  7. **The stand-in at every radius of 5**, beside the image: its error on record.
  8. **The seeded faults, forecast on the image:** block 0 drawn again (T₀ 1 s) with each of five
     changes made to the tongues of the composed effect after composing: `speed` × 1.1, `emissive`
     × 1.15, `lifetime` × 1.05, `size` × 1.1 (the curve's values), `gravity` × 1.5; each one's
     shift (its L minus block 0's) and whether |e + shift| > 0.004 m. **These are forecasts:** a
     change after composing does not pass through the composer's holds (`hold_reds` re-holds a large
     emitter's gradient as a function of its `emissive`), so it can differ from the same change to
     `fire.rs`'s constant; what decides is test 1 run with the seed built in (L-3; (8)).
- **What it costs:** the image is the work. The review's raster drew an instant of the default in
  about 30 ms on one thread at 2.5 mm; the specification run in 20 ms (release; the bilinear reading
  of (2) took 50 ms); at 1.25 mm, 69 ms. At larger radii the pixel grows with the flame, so an
  instant costs about the same (the specification run: 37 ms at radius 1.6 and 15.8 mm; 154 ms at
  7.9 mm). Drawing only the rows from z_lo up costs less: the specification run drew the band
  0.22 to 0.34 m in 5.6 ms an instant against 20. Counted in runs of 16,384 instants (the
  re-check's count): the default's 1,024 seeds, 4; the six radii, 6; the pixel halved at two radii
  on 64 seeds, each about four times the work, 2; the five seeded blocks, 1.25; at 64 seeds the noise
  off, the three emitters alone with and without noise and the three aliases, 2.5: **about 16 runs,
  1 to 2 hours on one thread** (the re-check's estimate). The engine's filter on 64 seeds at seven
  places costs about 2.5 times nearest's image (the specification run's bilinear 50 ms against 20),
  about 4 runs more: **about 1.5 to 2.5 hours in all**, an estimate, not measured. The stand-in and
  the quadrature are seconds beside it.
- **Threads, and why they change nothing.** Seeds run on threads (`std::thread::scope`, under an
  `allow` of the crate's determinism lint with its reason: the crate is a simulation crate, whose
  `clippy.toml` disallows it unless allowed with a reason). Each seed's result is integer counts
  (per row and floor, the instants with a luminous pixel there; per instant, the highest luminous
  row), kept by seed and summed in seed order after every thread has ended, so **the result does
  not depend on thread timing**; (8)'s test 5 asserts it by drawing one block on one thread and on
  several and comparing bit for bit. **The run's time is taken outside the test** (the batch's
  clock around the command): the crate's lints refuse `Instant::now`, and no second `allow` is
  made for it.

**(8) What L ends with.**

- **The constants** (2.4), all three in fire's `constants`:
  - `fire.law.luminous_floor`: 0.1, unit `ratio`, times "" , source `Own("a convention: the least
    scene-linear luminance, as a ratio of display white at exposure 1 and before the tone map, of a
    luminous pixel of the drawn flame's image over black (EFFECTUS.md 2.5 (2), (3)); R8-C5/C5-2's 10%
    of a flash's change borrowed as a number, not as a threshold of seeing")`. Read by the measuring
    and the test, by no composer.
  - `fire.law.flame_length_ref`: the measured L₀ by reading (A), rounded to the millimetre, unit `m`,
    times "s^0.8: the default flame the law scales", source `Own("L₀(τ = fire.law.luminous_floor):
    the 50% height, reading (A), of the drawn default fire's luminous image over black (the bed, the
    tongues and the licks drawn as the engine blends them, orthographic from the side, 2.5 mm
    pixels, nearest texel), over seeds 0..1023 at 64 instants each (EFFECTUS.md 2.5); a m at τ/2
    and b m at 2τ")`,
    a and b the measured values. It replaces item B's `Owed` row of the same name: fire then owes
    nothing. Until C no composer reads it (the light stays at `fire.light.offset`'s 0.6 h).
  - **`fire.law.flame_length_drawn`** (decided by the lead after `rev-fxl/2`): unit `ratio`, times
    "L₀ s^0.8: the drawn flame's ratio to the law, by s", `values` six (place, value) pairs (s, ρ),
    as a curve's keys are written (`Constant.values`), at s = 2.5, 3.75, 6.25, 10, 18.75 and 31.25
    (the radii 0.4, 0.6, 1.0, 1.6, 3 and 5 m); source `Own("the drawn flame's height L(r) by
    reading (A) at τ = fire.law.luminous_floor, over fire.law.flame_length_ref × s^0.8, s = radius
    / 0.16, on the drawn fire's luminous image over black (pixels 2.5 mm × s^0.8, nearest texel),
    seeds 0..255 at 64 instants each (EFFECTUS.md 2.5 (7), (8)); 1 at radius 0.4 m, where no sheets
    are drawn yet")`.
    - **Each ρ:** the run at that radius ((7) 5) gives L(r) by reading (A) at τ; ρ = L(r) /
      (`fire.law.flame_length_ref` × s^0.8), the image's own L₀ as written in the constant (rounded
      to the millimetre, so that at a pair's radius the drawn value is the measured L(r) to ρ's
      rounding); each ρ written to three decimals. Its standard error: (σ_s / √256) /
      (`fire.law.flame_length_ref` × s^0.8), σ_s the standard deviation of the seeds' own L(r)
      ((7) 1's statistic at that radius).
    - **The pair at 0.4 m is written as exactly 1 when |ρ(0.4) − 1| ≤ 0.01 + 3 × its standard
      error,** and **item L stops for the lead otherwise** (at 0.4 m b = 0 and no sheets are drawn,
      so the law should hold there; a ρ off it is a finding, not a join to smooth).
    - **The reading, one rule:** for radius ≤ 0.4 m, ρ = 1; for 0.4 m ≤ radius ≤ 5 m, ρ is read
      straight in s between the two pairs that bracket s. Continuous, since the first pair is 1;
      nothing is read past the last pair, which is at the radius limit.
    - **Read by C's measure `flame_length` (drawn), and by nothing else** (no composer; the light
      and the drawing do not change for it). Until C nothing reads it; the guard allows that ((8)
      below). **When item S settles the sheets, the constant goes** (the sheets mended to the law:
      every ρ 1, the row removed and `flame_length` drawn the law's again) **or becomes all 1**
      (the law restated, the restated law carrying the measured flame) (section 4, S).
- **The guard, as built, allows all three.** B's test 3 (`every_constant_is_sourced_and_listed`, with
  `constant_faults` and `defined_twice` in `src/tests/numeri.rs`) asks that every constant have a
  source other than `Unsourced`, finite values and a mechanical name of its entry, be defined once
  in the crate, and that every `Constant` `fire.rs` and `heat.rs` define be in fire's `constants`. No
  rule asks that a constant be read by a composer, and a `const` named in the `CONSTANTS` list is
  used, so the compiler's dead-code lint is silent. The literal guard leaves a top-level `Constant`'s
  initialiser. **No change to the guard.**
- **B's test 4 is rewritten by L's build** (`the_constants_pages_list_every_constant_and_then_the_owed_rows`
  asserts fire's one owed row, which L removes): fire's pages, followed by their cursors, list every
  constant once and no owed row, each page at most `MAX_ROWS_BYTES`, and `full` has no `owed`; the
  owed rows' machinery is held on fire's entry with one `Owed` row added (`Entry { owed: .., ..*fire }`,
  as `an_owed_row_never_shares_a_constants_name_and_replaces_one_of_its_own` builds one): its pages
  list every constant and then that row, by its line `<name> owed <unit>: <what> (by <item>;
  replaces none)`, and `full` lists it while the short answer does not. Its seeds stay: leave the
  owed row out of the built entry's `owed` (fails); end the pages one page early (fails); give a
  constant the owed row's name (fails).
- **2.4's table** is written again by `cargo test -p specula-effectus --test doc_table -- --ignored`,
  never by hand. The three hashes of B do not move (no composer reads any of the three constants).
- **The third constant's seeds.** *For the guard* (L-2, as for the floor): give
  `fire.law.flame_length_drawn` the source `Unsourced` (B's test 3 fails); leave it out of
  `CONSTANTS` (B's test 3 fails: defined, not listed); change one pair's ρ in code only (D's test 1
  fails: 2.4's generated table prints the pairs). *For the measure* (with C, which writes its
  reader; C's test 10, section 4): the reader takes a bracket's ρ from the next pair up (fails);
  the 0.4 m pair's exact 1 replaced by the measured ρ(0.4), or by 1.005 when that rounds to 1.000
  (fails: the first pair is not 1, and the drawn value at 0.4 m is not the law's). **No seed "read straight in radius where s is said":** s = `radius` /
  0.16 is proportional to the radius, so a reading straight in the radius between the same pairs is
  the same reading, not a fault a test could see; it is left out for that reason.
- **The tests** (`crates/specula-effectus/tests/flamma.rs`, five functions; the measuring is a sixth,
  ignored, in the same file, so the test and the measuring draw one image with one code):
  1. **`the_drawn_default_flame_is_l0`:** the default fire, block 0 (seeds 0..63) at the instants
     t = 1 s + j / 8 s, j = 0..63 (**T₀ fixed at 1 s**, the unseeded default's ℓ_max + 0.1, not
     derived from a lifetime a seed may change), the image of (2) at p = 2.5 mm drawn only on the rows within 0.06 m of
     `fire.law.flame_length_ref` (a pixel takes only the particles that cover it, so those rows are
     the whole image's), reading (A) at τ read from `fire.law.luminous_floor`; asserts that I_A is at
     least ½ at the band's lowest row and under ½ at its highest (the crossing is inside the band; the
     measuring shows I_A under ½ on every row above it, (7) 1), and **|L_test − `fire.law.flame_length_ref`| ≤ 0.004 m**. *The tolerance:* over sixteen
     disjoint blocks of 64 seeds × 64 instants the review's stand-in had a standard deviation of
     0.0007 m (0.2705 to 0.2732), so 0.004 m is about six of them, with room for e. **It is final
     only when the measuring, on the image, finds |e| + 3 · SD ≤ 0.004 m**, SD the sixteen blocks'
     standard deviation and **e = L(block 0) − `fire.law.flame_length_ref`, taken against the
     rounded constant** (not the unrounded L₀: the rounding adds up to 0.5 mm) (the re-check's
     finding 4: separate stops on SD and |e| would trip by chance, about one run in five at a true SD
     of 0.0007 m); otherwise item L stops for the lead (the coder does not widen it). A redraw of the
     hashes (a refactor, a new noise hash) behaves as another block: no false failure at a tolerance
     above about 0.003 m (the review's). *Its seeds go in by one route:* each is a change to a
     constant in `fire.rs`, built, and reaching the image through the composer as any change of
     fire's numbers does (`compose.rs`'s `hold_reds`, which re-holds a large emitter's gradient as a
     function of its `emissive`, included), the test run unchanged at its fixed instants. **Required
     to fail:** `fire.flames.speed` × 1.1, `fire.flames.emissive` × 1.15 and `fire.flames.lifetime`
     × 1.05; **reported, not required:** `fire.flames.size` × 1.1 and `fire.flames.gravity` × 1.5,
     each failing or not as it does. Their shifts are **forecasts**: the review's, one particle at a
     time (+0.0218, +0.0111, +0.0069, +0.0046 and +0.0038 m), and (7) 8's on the image, made to the
     composed tongues after composing, which `hold_reds` does not see. **The seeded runs of L-3
     decide: a required seed that does not fail test 1 stops item L for the lead.** *What it does
     not hold:* τ itself (written in the constant
     and read here, so a change to it moves both: the reviewer reads it against this text); the other
     radii (reports).
  2. **`the_image_top_is_the_texels_own`** (not resting on the image's code): constructed frames, each
     drawn by the image's code and read by a brute scan written apart, which walks every texel of
     every particle (not every pixel), maps the texel's cell to its rotated square in (x, y), and
     finds the highest pixel centre inside a luminous texel's square. Pixels of p = 2.5 mm on the
     grid of (2), τ = 0.1; colours white (Y = 1) unless said.
     - **(i) Two tongues** (`flames`, side 0.6 m, so a texel is 6.25 mm, 2.5 pixels: a texel larger
       than a pixel), additive 1, apart: one upright (r = 0, frame 0) centred at (0.1013, 0.2013),
       one turned (r = 0.7 rad, frame 5) at (−0.6013, 0.2013), so that no texel edge falls on the
       pixel grid. Each one's P is set so that its top texel is barely luminous: P = τ / (0.99 T*),
       T* the largest α_t · g in the frame's highest texel row with any α_t > 0 (its alpha, `color[3]`,
       is P, its colour white); the test asserts that row is not the cell's top row (so the texel
       above it is transparent, and inside the cell). Asserted: the image's top row is the scan's;
       and **the stand-in's hull top ((6)) is the scan's highest luminous texel centre** (the
       largest y_p + size · (q_x sin r + q_y cos r) over the texel centres with T ≥ τ / P, which the
       scan finds on its way) within 10⁻⁶ m, for both tongues; and the same, as the support alone (in
       sides), for every frame of `flames`, `billow` and `blaze` at the thresholds 0.1, 0.2 and 0.4
       and the angles 0, 0.7 and 2.0 rad.
     - **(ii) Two `soft` quads** at the same place, additive 1, each with P = 0.06 (under τ alone):
       the image's top is y + (size / 2) · √(1 − √(τ / (2 P))) to a texel and a pixel, where the scan
       of either alone finds none.
     - **(iii) A dark quad over a lit one.** The lit: `soft`, side 0.1 m, centred at (0, 0.5), z = 0,
       alpha 1, additive 1 (P = 1; `soft`'s grey is 1 and its alpha (1 − ρ²)², ρ = 2 d / side, d the
       distance from the centre). Alone, its top is 0.5 + 0.05 × √(1 − √0.1) = **0.5413 m**. The
       dark: `soft`, side 0.2 m (twice), on the lit one's centre, colour black, alpha 1 (its centre
       texel's alpha is 1), additive 0, at z = +0.1 (nearer the eye: drawn after the lit one). Drawn
       so, a pixel at distance d keeps L = (1 − (d / 0.05)²)² × (1 − (1 − (d / 0.1)²)²), at most
       **about 0.071** (at d ≈ 0.028 m) by the closed forms, the texels' values within a few
       thousandths of them: **no luminous pixel** (asserted). Drawn with the dark one at z = −0.1
       (farther: drawn first, over black, it leaves 0), the lit one's top is 0.5413 m to a texel
       (1.6 mm) and a pixel (asserted).
     Seeds: the order turned (near to far) fails (iii); the cover written a · additive fails (ii) and
     (iii); q_y's sign turned (the texel row read bottom to top) fails (i); **sample bilinear** (the
     image reads the texel by bilinear interpolation at the base level, clamped to the cell, in place
     of the nearest) fails (i): the top texel is barely luminous and the texel above it transparent,
     so the pixel centres in its upper half, of which a texel 2.5 pixels tall always holds one, are
     expected to fall under τ (expected, not proved: the interpolated grey may differ from the top
     texel's); the hull built from the threshold's prefix one texel short fails (i)'s support check.
     A seed that does not fail its case stops item L for the lead.
  3. **`the_stand_in_without_noise_is_the_product_formula`:** the stand-in of (6), noise off, over
     seeds 0..255 at the instants of (7), against the exact product's 50% height computed in the test
     by the quadrature of (6); asserts **|L_pp − z_product| ≤ 0.002 m** (the stand-in's standard
     error at 256 seeds is about 0.0004 m, the review's per-seed spread of 0.0065 m over √256; the
     review's pair differs by 0.0006 m). Seeds: the quadrature's S₂ written (a − S₁) without its
     1/k (fails: the tongues' drag is 9 /s); Scintilla's `ballistic` S₂ halved (fails here as the
     evaluator moves and the quadrature does not, and the main test fails with it). **What the
     stand-in and the quadrature share, and why it is safe** (the re-check's finding 7): one
     function, the hull support S(f, r; t) of (6), which both call (the quadrature reads it at every
     draw of every age, and a brute maximum over a frame's 9,216 texels there would cost about 10¹⁰
     reads); it is held apart by test 2 (i), against the brute scan, at the two tongues and at every
     frame of the three textures. Both also read the texels (`textures::builtin`) and the curves
     (`Curve::eval`, `Gradient::eval`): inputs, held by Scintilla's own tests, not what test 3
     checks. Nothing else is shared: the quadrature's ages, draws, `ballistic` form and product are
     written in the test apart from the evaluator. So test 3 checks the evaluator's particles and
     the instants, and test 2 the top rule.
  4. **`the_flame_emitters_are_the_classified_seven`:** the emitter names fire composes at radius
     0.03, 0.08, 0.16, 0.35, 0.6, 1.6 and 5, with `carried` true, `embers` 1 and `smoke` 1, and at
     each alias as composed: every name is one of the seven of (1), and over them all the names are
     exactly the seven; an unclassified name fails, naming it. Seeds: rename `licks` in the template
     (fails); drop `head` from the test's list of names not flame (fails).
  5. **`the_counts_are_the_same_on_any_number_of_threads`:** the default fire, seeds 0..8 (nine, so
     that four threads do not divide them) at the instants of test 1, on test 1's band, drawn by the
     measuring's code on one thread and on four: every row's integer counts and the L₀ read from
     them are equal, bit for bit. Seed: the seeds split among k threads in chunks of ⌊9 / k⌋ in place
     of ⌈9 / k⌉ (seed 8 left out on four threads and not on one: fails).
  *Their cost* (the coder measures it from outside the test, by the batch's clock around each
  test's command, and says so; no `Instant::now` in the crate): the test profile builds this crate
  and Scintilla at opt-level 2, so an instant of the default costs about what the specification
  run's did, 20 ms: test 1's 4,096 instants on the band about 23 s on one thread (the specification
  run drew the band in 5.6 ms an instant, release, and read the same L₀ as the whole image); test
  3's stand-in and quadrature a few seconds, not measured in the test profile; tests 2, 4 and 5
  under a second each, forecast.

**(9) What follows for C, and what L's build recomputes.**

- **Recomputed by L's build from the measured L₀, not in this text** (the review's finding 9): in
  2.2, the table's columns "Natural L" and "Q_auto" at all six radii (and its heading's "with L₀ = 1
  m"), and Q^(2/5)/D with them; the torch's paragraph (its flame 1.2 × L₀ × 0.5^0.8, its heat release
  and its Q^(2/5)/D) and the alias bullet's 26.4 kW and `height_ratio` 1.199; the paragraph "Beside
  round 1's 79.9 kW", which L settles; the range (0.288 and 979,550 kW, and where it leaves the law's
  validity); the hold's example; `size`'s example; in 2.3, the column "At the defaults" of
  `heat_release`, `flame_length`, `flame_persistent`, `flame_intermittent` and
  `ignites_thin_within`, and the bonfire's paragraph; and in 4, C's tests 1, 3, 7 and 8 where they
  print a figure of L₀. Not changed: `flame_length` of a heat release given (the law alone), the
  puffing frequencies, `light_reach`, the colour temperatures.
- **Q_auto moves with τ, and C states it with its range.** Q_auto at the default is 13.4, 10.8 and
  8.2 kW at τ = 0.05, 0.1 and 0.2 (the review's, from the per-particle L₀ 0.323, 0.270 and 0.208 m;
  **taken again from the image's L₀ at τ/2, τ and 2τ by L's build**). Item C prints Q_auto with that
  range.
- **The law's validity moves with τ.** Q_auto's Q^(2/5)/D is (3.125 L₀ s^(−0.2) + 1.02) / 0.23, at
  least 7 only while L₀ s^(−0.2) ≥ 0.189 m. With L₀ = 0.270 m every auto fire above radius 0.957 m
  is under 7 (above 0.968 m with 0.2706 m), the bonfire at 6.75; with L₀ = 0.323 m (τ/2) the bonfire is at 7.20, inside the range,
  and with 0.284 m (τ = 0.085) at 6.87 (the review's arithmetic; the image's L₀ is higher than the
  per-particle one, which moves these again, and L's build prints them from the measurement). So
  whether the large auto fires are inside the range the law's source states turns on τ: **the lead
  decides before C** whether that stands (the range read as the source's caution, which J11 never
  confirmed [16]), or C's auto default is held to the range; τ is a convention and is not moved for
  it.
- **The bonfire, measured, not mended** (the review's finding 3). The first text's "the bonfire's
  sheets draw 0.40 of the law" is struck, with the finding for the look it built on: one particle at
  a time the bonfire's ratio to L₀(τ) s^0.8 swings 0.57, 0.39 and 0.00 at τ = 0.05, 0.1 and 0.2, an
  artefact of the stand-in. **On the image the bonfire (radius 1.6) reads about 0.65 to 0.68 of L₀
  s^0.8 (small runs: 1.182 m at 8 seeds, the specification run; 1.165 at 16, the review's; 1.145 at
  32, the re-check's; ratios 0.67, 0.66 and 0.65 of 0.2812 m × 10^0.8)**; the campfire holds at 0.99
  to 1.02. The seed spread at 1.6 is large (the 8-seed and 32-seed means differ by 3.7 cm), so
  (7) prints each radius's standard error. At radius 1.6, where the sheets have taken over, the
  drawing falls about a third short of the composer's own s^0.8; the other radii above 0.4 m are
  not drawn yet, and "a third short" is said of 1.6 alone until L's curve is measured. That is a
  fault of the drawing against the composer's law, not of Heskestad's law. Nothing is mended in L.
  **2.3's `flame_length` drawn above radius 0.4 m is the measured one, through
  `fire.law.flame_length_drawn`** ((8); 2.3), and **item S** (section 4) settles the sheets against
  the law, from the measured curve at 0.4, 0.6, 1.0, 1.6, 3 and 5 m.
- **B's test 4** is rewritten by L's build ((8)).

**(10) Left out, and not sized** (one line each; none is in L₀):

- **Mipmaps at a distance:** a camera far enough that a tongue's texel is under a pixel takes a
  coarser mip level, which blurs the tongues' thin tips and lowers the top the GPU draws (sized by
  the re-check's CPU model at the image's own pixel only, (2); at other distances not).
- **Bloom:** added before ACES in `composite.frag`; it lifts the pixels round bright ones and raises
  the top a person sees through the post.
- **Fog:** `particle.vert` fades an added particle's light into the fog by its distance; in fog the
  drawn flame is dimmer and its top lower.
- **The engine's thinning:** `vfx.rs` can draw an instance with `keep` under 1 (its budget's
  `max_particles`, `max_work` and `fill_cap`, and the distance's `lod_keep`); the image draws with
  `keep` 1 and no limit ((7)), so a thinned fire's drawn flame can stand lower than L₀ says.

**Where the item's words and the code part** (for the lead):

- The item cites `ballistic` at `eval.rs:547`; on this branch it is at `eval.rs:603` (547 is
  `turn`). Cited here by name.
- The item lists the radii 0.03, 0.08, 0.35 and 1.6 as "the aliases' radii"; 0.03 is the range's
  foot, not an alias (`torch` 0.08, `campfire` 0.35, `bonfire` 1.6, `brazier` the default).
- "Which point of a particle is its top (the review took its centre plus half its size)": on the
  image no particle has a top of its own; the stand-in's is its highest luminous texel ((6)).
- "Luminous ... its alpha and its glow against a named threshold": the floor is on the image's
  pixel, the particles' light blended ((2)); a floor on each particle alone is the stand-in.
- 2.3's `flame_length` drawn was "held to the flame actually drawn only at the default radius":
  above radius 0.4 m it is now stated from the measurement ((9)).

**What this text's reviews did not check.** *rev-fxl/1's own list:* the HDR post's exposure and
bloom defaults in a running engine, and any GPU capture; the torch's alias measured, and radii 0.03
and 0.08; the sources behind S1, which are not filed (how Heskestad's observers thresholded
"luminous"); the test's debug cost; the image at τ = 0.4. *rev-fxl/2's own list:* no GPU capture
(its engine-filter figures are its CPU model, grey mips kept in float with no 8-bit
requantisation); whether `hold_reds` moves the colour stops for `fire.flames.emissive` × 1.15 (it
would need `fire.rs` edited; L-3's seeded run decides, (8)); the radii 0.4 to 1.0, 3 and 5, and
the torch; the LDR paths; the quadrature's run time in the test profile. **Closed by this round:**
the first review's finding 5 (two independent checks): the stand-in's top rule, the one function
it shares with the quadrature, is now held by the brute texel scan in test 2 (i) ((8)), as the
re-check asked (its finding 7). **This round's changes are not re-reviewed:** the two decisions
written as decided (the linear reading; `fire.law.flame_length_drawn` and its rule, seeds and C's
test 10), the pixel as part of the convention, the sampler's table, the bonfire's range, test 1's
stop and route of seeds, test 2's numbers and seeds, test 5, the least measuring, and the nits.

### 3. Where the design's first table and the code disagree

The first table above is the design as first written (2026-11-24); "The table as built" says that
where they differ, the built one is what is built. The survey of 2026-12-10 named three differences;
read row by row there are more. Every one is the code's on purpose: `fire`'s `embers` was 0 from the
crate's first commit (`3cdbbc95`), for the reason in its row; for the old built-ins `smoke`, `sparks`
and `embers` the crate's first commit had the first table's numbers (the old effects', byte for byte,
decision 2), and the look lane changed them on 2026-11-24 (`8fcf1661`, after Sepulcra carried its own
copies); `steam` and `blood_hit` were first built with their numbers by the look lane's second round
(`0349d6e5`, the same day), so the first table's were never built. Since then all of them passed the
measured flash check at eight seeds and are held by the golden hash. (The review checked this
history and found it sound.)

| Entry | Argument | First table | Built | Which the text holds, and why |
|---|---|---|---|---|
| `fire` | `embers` | 0.3 | 0 | built: "a brazier or a torch throws few; `campfire` and `bonfire` set it" (above) |
| `smoke` | `rate` | 4 /s | 7 /s | built: the look lane's plume of widening puffs (`8fcf1661`); 4 was the old built-in's, which Sepulcra keeps in its own copy |
| `steam` | `rate` | 6 /s (0.5..40) | 10 /s (1..40) | built (`0349d6e5`) |
| `sparks` | `rate`, `speed` | 18 /s (1..200), 3 m/s | 90 /s (1..400), 3.75 m/s | built: a shower of hot streaks (`8fcf1661`; the picture check had read the old sparks "like dust or insects"); 18 and 3 were the old built-in's |
| `embers` | `rate`, `rise` | 5 /s, 0.8 m/s | 8 /s, 0.7 m/s | built (`8fcf1661`) |
| `blood_hit` | `amount` | 0.5 (0..1) | 1 (0..2) | built (`0349d6e5`) |

**The code's numbers hold, and the first table gains a line under it** saying that its rows for these
six entries are the design's first numbers and that "The table as built" is the current one (the doc
test holds only that one). No number changes in code for this. (Round 1's question 7, answered yes by
the reviewer; the line is a document commit of its own, with A or before it.)

### 4. The build list

One coder an item. Each names its files, its tests and a fault to seed for each test (seen to fail,
then put back, as every builder does). **What waits for what:** `m6-fx` is 584 commits behind the
working line with three reviews' blockers open (survey 3); items that touch only
`crates/specula-effectus` add little to the merge's conflicts. **The fire's mend is built**
(`5de98cf6`, not reviewed; 2.1, "The fire's mend, as built"): it changes no line of `fire.rs`'s
composer, only fire's own `size`, narrowed to 0.1..6 while `light` is off, so B and C no longer wait
for it (the lead's decision of 2026-11-28, "the sheets scale with the fire's drawn radius", is
withdrawn there). **R8-C3 and R8-C5 are not filed on this
branch** until R8-C1 to R8-C5 and their checks are brought across, a commit of new files only (round
1's question 5, answered yes by the reviewer).

**The order:** A and D now, before the merge; L's text now (re-checked, `rev-fxl/2`: "measure and
code from it after these named changes", the changes made in 2.5), and its build, L-1 to L-4, when
the lead says (the fire's mend is built and moved no composition);
B after the R8 files; C after B, L and the merge; E and F after the merge; G and S after C.

**A builds only what a test of A's holds** (the lead's decision on round 2's finding 1): each piece
of 1's schema arrives with the item that first produces it, and that item's tests and seeds hold it.
Measures (`Measure`, `Value::Num`, `Value::Range`, `Entry.measures`, `Default::Auto`, and the short
answer's `measures` and `sources`) arrive with C; `Constant`, `Entry.constants`, the constants page,
`Owed`, `Entry.owed` and the owed rows with B, which writes the first owed row (fire's L₀); `Narrowed`,
`Arg.narrowed` and the `Value` kinds `At`, `Class` and `Colour` with the lightning text's first build
item (its own text, `rev-fxnum2`), which also teaches `corners()` (`tests.rs:27-43`) about narrowing:
today it sets every numeric argument to its static ends with `plane` both off and on, so a narrowed
argument at a static end with `plane` on would be refused and every corner-driven test would unwrap
the refusal.

- **A. The arguments' natures and sources** (before the merge, with D). `table.rs`: `Nature`, `Source`
  (with `Filed { file, section, row }`), `Arg.nature`, `Arg.means`, `Arg.source`, `Arg.range_from`,
  `Unit` `kW`, `K`, `kW/m2`, `W/m`, `kA` and `class` (held by test 1's list of physical units and its
  refusal of `class`); the filed-tag grammar's use on arguments (an argument's `means`, `source` and
  `range_from`, through D's one resolver: A and D land together); `catalogue.rs`: the argument's line
  with its nature and its default's tag, and under `full` each argument's `means`, `source` and
  `range_from` in words; every `entries/*.rs` and the common arguments (`table.rs:185-199`): each
  argument's nature declared, and `fire`'s existing arguments 2.1's sources (with `height` as `look`;
  nothing of `heat_release` yet). As built, the common arguments carry 2.1's sources in every entry;
  every other entry's own numbers are `Unsourced` but three defaults that are `Own` with the reason
  the code gives (`smoke.night`, `blood_hit.radius`, `explosion.blast`); and fire's `height` range is
  `Unsourced` until C (fire's row of the unsourced list); **and this document's table
  of built entries written again** (`cargo test -p specula-effectus --test doc_table -- --ignored`),
  since `arg_line` changes the lines `tests/doc_table.rs` holds [21]. Tests:
  1. **The declaration holds:** a physical argument's unit is one of 1(a)'s physical units and its
     `means` is `Filed` or `Calculated` (`Unsourced` only in an entry on the unsourced list); a
     `Calculated` source, wherever it stands, contains at least one filed tag that resolves under
     D's grammar; a look or choice argument has no `means`; a choice's unit is `bool` or `count`; no
     argument's unit is `class`. Seeds: give `radius` the nature `look`, keeping its `means`; give
     `radius` the unit `db`; make `radius`'s `means` `Own`; make `radius`'s `means` a `Calculated`
     with no filed tag in it.
  2. `fire`'s `radius` line is exactly `radius m 0.16 (0.03..5) physical own` (seed: leave the nature
     out of the line).
  3. Every entry's short answer stays under 3 KiB (exists; seed: print every argument's `means` and
     every source's reason in the short answer; judged to fail through fire's long reasons and not
     measured: if it does not, the coder writes one that does and says so).
  4. The unsourced list: the arguments carrying `Unsourced`, entry by entry, are exactly the test's
     list (seed: mark `fire`'s `smoke` `Unsourced`). B extends the list to constants. A change that
     adds to a built entry's row is a review's finding; a new entry brings its own row.
- **D. The document's numbers held to the code, and filed ids checked** (with A, before the merge).
  `tests/doc_table.rs`: a second generated table between `<!-- effectus-numbers: fire begin -->` and
  its end marker. **It grows with the items:** at A's time it holds every argument with its nature
  and source tag (2.1's hand table is replaced by it for the arguments as they stand before C, with
  `height` as `look`); B adds every constant with its values, unit, law and tag, and every owed row
  (2.4's hand table goes); C adds every measure with its formula and tag (2.3's hand table goes) and
  2.1's rows for `heat_release` and `height`. The reviewer of each item reads the generated table
  against this text. Tests:
  1. The document's numbers are the crate's (seed, at A's time: change an argument's default in
     code only; once B is built, a constant's value in code only also fails it).
  2. **Every `Filed` source, and every filed tag inside a `Calculated` one, holds the grammar of
     1(a):** its file id is the id of exactly one file, with its verify file beside it, and an id of
     two files is refused naming both; the file has the section's heading; the row, at least two
     words and six characters, is the opening words of a table row's first cell, a list item or a
     bold phrase in the section's text. Seeds that must fail: cite the row `ignite from about 10
     kW/m²` under `J11-4` (it occurs there, in the middle of the `Ignition thresholds` row's cell);
     cite `J11-9`
     (no `## J11-9.` heading in J11); cite `R8/C3-1` (`R8` names one file on the working line,
     `R8-blocked-downloads-ALTERNATIVES.md`, which has no verify file and no `C3-1`; none on this
     branch); cite the row `Same, simplified` under `J11-3`; cite the row `0.2` under `J11-4`. The
     grammar's own unit test takes the real file names 1(a) prints, as a list in the test (R10's and
     R8's files are on the working line, not on this branch), and finds `R8-D3`, `R7` and `R7-CHECK`
     refused by name, `R10-A`, `R10-MATH`, `R7-2A` and `R7-00` each the id of one file, and the
     `R7-3b-` file with no id (seed: the pattern `[A-Z][0-9]+(-[A-Z][0-9]+)?` of round 2, which
     matches no `R10-MATH`).
  3. The generated table is the crate's whole list (seed: delete one row from the document).

  Its filed-id check passes for J11 and J12 at once, and for R8's once they are on the branch.
- **B. Fire's constants named, and the golden hash split** (after F1 (built) and the R8 files;
  before the merge if those come first). `table.rs`: `Constant`, `Entry.constants`, `Owed` (with
  `replaces`) and `Entry.owed`; `catalogue.rs`: the constants page (1(e): a page of constants, the
  owed rows after them, at most `MAX_ROWS_BYTES`, with its cursor; E puts it behind the tool's
  arguments) and the owed rows under `full`; `tests/doc_table.rs`: the constants and owed rows in
  D's generated table. `fire.rs`, `heat.rs`: 2.4's tables as `Constant`s, the composer reading each
  from its constant and every template number a placeholder (1(b)); round 1's L₀ is not among them:
  **B writes fire's one `Owed` row**, `fire.law.flame_length_ref` (`by` item L, `replaces` none).
  Nothing drawn changes. **Its first commit splits
  `the_table_at_its_defaults_is_held_by_a_golden_hash` (`tests.rs:332-358`) into three hashes, each
  taken on today's code:** (i) every entry and every alias at its defaults but `torch`, and the
  textures; (ii) every entry's corners (`corners`, `tests.rs:22-43`) but fire's; (iii) fire's corners
  and `torch` [4]. Tests:
  1. B moves none of the three (seed: `fire.flames.rate` 26 to 27: (i) fails).
  2. The literal guard of 1(b) (seeds: `26.0` written back in Rust; `"emissive": 3.4` written back in
     a template, the constant's own value; a guard row whose expression the file no longer has).
  3. Every constant has a source other than `Unsourced` and a unit, and every `Constant` the file
     defines is in fire's `constants`; A's unsourced list (test 4) covers constants (seeds: set one
     `Unsourced`; define one and leave it out of the list).
  4. **The constants page and the owed rows:** fire's pages, followed by their cursors, list every
     constant once and then `fire.law.flame_length_ref` as `owed` with its `what` and `by`; each page
     is at most `MAX_ROWS_BYTES`; no `Owed` shares a name with a `Constant` of its entry, and an
     `Owed`'s `replaces`, when given, names a constant of its entry (seeds: leave the owed row out of
     fire's `owed`; give a constant the owed row's name; end the pages one page early, so the owed
     row is never reached).

  **Status (2026-12-11): built; reviewed (`rev-fxb/1`: "merge after these fixes"); the fixes
  made, not re-reviewed** (lane `m6-fx-fulgur`): the hash split (`dd9a9b56`); `Constant`, `Owed`,
  `Entry.constants` and `Entry.owed`, the units `m/s2`, `deg/s` and `/m` (in `Unit::ALL`, not in
  `PHYSICAL`: no physical argument is in them), the constants page and the owed rows under `full`,
  fire's 188 constants (heat's five among them) read by the composers and its one owed row, and
  tests 2 to 4 in `src/tests/numeri.rs` (`9f4e6f99`, `3b357fa8`); 2.4's tables generated by
  `tests/doc_table.rs`, with every constant's filed citation resolved (`f2444ed5`); the text
  (`743b8ab1`, `dc7d244e`); a curve's keys read by `as_chunks` (`a6674cf6`). The review's fixes:
  the guard reads every value of a template, ends a `#[cfg(test)]` exemption with its item and
  counts its rows (`ab31c4bb`); a `Constant` exempt only at item level, a name defined twice,
  numbers from other files and the standard library's constants, the review's 24 forms as a test
  (`a7e95858`); `constant_faults`' cases and `pow_of`'s square root held (`ddbd6844`); a cursor
  past the end refused (`31c188b0`); the arguments' unwritten reason in its old words
  (`3afde893`); `hz·√m`, `area_exp`'s calculation and this section's text (`f3877b69`); and this
  line (the commit that writes it). The three hashes and F1's
  `the_narrowing_moves_no_fires_composition` did not move.
- **L. The drawn flame's height** (new [2]; text first, in this document, reviewed; then measured,
  after F1 (built), which may change the emitters it reads; before C). The text works out the
  drawn fire's flame height as the experiments define one (luminous flame seen 50% of the time,
  R8-C3/C3-2) from the emitters' closed form (Scintilla's `ballistic`, `eval.rs:547`, with fire's
  numbers). It must say: which emitters are the flame (the bed, the tongues and the licks; the sheets
  above radius 0.4 m); when a particle is luminous (its alpha and its glow against a named threshold,
  the engine's own with its reason); which point of a particle is its top (the review took its
  centre plus half its size); whether the curl noise enters and how it is bounded or sampled (the
  review's estimate leaves it out); and the statistic, the height the flame's top passes half the
  time over time and seeds, which is not the review's alpha-weighted median of particles' tops. The
  measuring: seeds 0..1023, at times past the longest lifetime (the fire steady), for the default fire,
  with the spread over seeds; the same at the other aliases' radii (0.03, 0.08, 0.35, 1.6), reported
  against the composer's s^0.8 (a report; nothing changes for it). It ends with L₀ as a constant
  (`fire.law.flame_length_ref`, `Own` with its calculation: it is a property of the engine's own
  drawing), and with a test its text designs, holding L₀ to the drawn fire with a seed that can fail.
  **Changed by the review (`rev-fxl/1`, finding 9):** 2.2's table, the torch's value and 2.3's pending
  figures are recomputed **by L's build from the measured number** (L-4), not in this text; 2.5 (9)
  lists them.

  **Status (2026-12-11): its text is 2.5, written (`b0300ac8`), reviewed (`rev-fxl/1`: "measure and
  code from it after these named changes"), revised after the review and the lead's decisions
  (`7be75c71`), re-checked (`rev-fxl/2`: "measure and code from it after these named changes"), and
  changed after the re-check and the lead's decisions on it (lane `m6-fx-flamma`); this round's
  changes are not re-reviewed.** L₀ is read off the drawn image (2.5 (2): pixels 2.5 mm × s^0.8,
  nearest texel, part of the convention) by reading (A) (2.5 (5), read linearly to the next row) at
  the convention τ = 0.1, a fire constant (2.5 (3)); the drawn flame above radius 0.4 m is the
  measured one, through a third constant, `fire.law.flame_length_drawn` (2.3; 2.5 (8)). L-2 writes
  three constants. Nothing measured or coded. Not checked by either review: 2.5's closing
  paragraph lists it (no GPU capture; `hold_reds` under the seeds; radii 0.4 to 1.0, 3 and 5 and
  the torch; the LDR paths; the quadrature's time in the test profile). **Its build, in order, one coder an item** (nothing in it is
  the coder's to choose; where the text says "stops for the lead", the coder reports and stops):

  - **L-1. The measuring.** `crates/specula-effectus/tests/flamma.rs`: the image of 2.5 (2), the
    statistic of (5), the stand-in and the quadrature of (6), and an ignored test `measure_l0` that
    runs 2.5 (7) and prints its table (Rust, rule 16; in the crate's tests, beside the test that
    draws the same image with the same code: an `examen` command would need the effects crates as the
    tooling's dependencies and a second copy of the image). The constants it reads are not built yet:
    τ is a constant of the file until L-2, read from `fire.law.luminous_floor` after it. Checks of
    L-1 (`#[test]`s in the file): 2.5 (8) tests 2, 4 and 5 (the image against the brute scan, the
    hull support with it; the classified seven; the same counts on any number of threads), with
    their seeds. Seeds on threads under the lint's `allow` with its reason; its time taken outside
    the test (2.5 (7)). Its output: the
    table, kept in the lane's scratch folder and quoted in the report; the stops of 2.5 (2), (5) and
    (8) read from it.
    *Status (2026-12-11): built and measured* (`c275bc4d`; the table: `C:/lv/lanes/fxl/4/TABLE.md`).
  - **L-2. The constants, three.** `fire.rs`: `fire.law.luminous_floor`,
    `fire.law.flame_length_ref` and `fire.law.flame_length_drawn` (2.5 (8)) in `CONSTANTS`, the
    second with L-1's measured L₀ (A) rounded to the millimetre and its a and b, the third with
    L-1's six pairs (s, ρ) by 2.5 (8)'s rule (the pair at 0.4 m exactly 1, or item L stops for the
    lead); `OWED` emptied; the measuring and the tests read τ from fire's constants. B's test 4
    rewritten (2.5 (8)), with its three seeds seen to fail; the guard unchanged (2.5 (8): it allows a
    constant read by no composer); 2.4's table written again by `doc_table`'s ignored test; B's three
    hashes and F1's `the_narrowing_moves_no_fires_composition` seen not to move. Seeds: give
    `fire.law.luminous_floor` the source `Unsourced` (test 3 fails); leave it out of `CONSTANTS`
    (test 3 fails: defined, not listed); and the third constant's guard seeds of 2.5 (8) (`Unsourced`;
    left out of `CONSTANTS`; a pair's ρ changed in code only: D's test 1 fails). Its measure seeds
    are C's (test 10), since C writes its one reader.
  - **L-3. The test.** 2.5 (8) test 1, `the_drawn_default_flame_is_l0`, and test 3,
    `the_stand_in_without_noise_is_the_product_formula`, with their seeds: the three required seeds
    of test 1 seen to fail, each built into `fire.rs`'s constant and run through the composer (a
    required seed that does not fail stops item L for the lead), and the two reported ones'
    outcomes said; test 3's two seeds. Test 1 is final only when L-1's table shows |e| + 3 SD ≤
    0.004 m (2.5 (8)). Test 1 draws
    only the rows within 0.06 m of `fire.law.flame_length_ref` (a pixel takes only the particles that
    cover it, so those rows are the full image's), and asserts that I_A is at least ½ at the band's
    lowest row and under ½ at its highest, so that the crossing is inside the band; the measuring's
    I_A (L-1) shows I_A under ½ on every row above. Its cost is measured from outside the test and
    said (a specification
    run drew the band in 5.6 ms an instant against 20 ms for the whole image, release: about 23 s for
    4,096 instants).
  - **L-4. The tables recomputed.** This document: 2.2's table and its heading, the torch's
    paragraph and alias bullet, the paragraph beside round 1's 79.9 kW, the range, the hold's and
    `size`'s examples; 2.3's column "At the defaults", the bonfire's paragraph and `flame_length`
    drawn above radius 0.4 m from `fire.law.flame_length_drawn` as L-2 wrote it (L-4 writes no
    constant; it recomputes the tables from it); C's tests 1, 3, 7, 8 and 10 where they print a figure of
    L₀; Q_auto with its τ range (2.5 (9)); 2.5's own figures marked "the review's" or "a
    specification run" replaced by the measurement's where it has them. Text only; every number
    from L-1's table, computed by 2.2's formulas, each formula's inputs printed beside it in the
    report.
- **C. Fire's physical argument and measures** (after B, L and the merge). `table.rs`: `Measure`,
  `Value` with `Num` and `Range` (its other kinds come with lightning), `Entry.measures` and
  `Default::Auto`; `catalogue.rs`: `measures` and `sources` in the short answer, the measures'
  formulas and reasons under `full`; `tests/doc_table.rs`: the measures in D's generated table.
  `fire.rs`: `heat_release` in place of `height`, its `auto` default with the short-cut at the
  defaults, the hold of `height_ratio`, the measures of 2.3, `torch`'s alias; J12-2's blackbody rows (x, y by temperature,
  800 to 30,000 K) and R8-C5's sRGB-to-XYZ matrix as data in the crate with their sources, for
  `colour_k_*`; `tests.rs`'s `inside` leaves an `Auto` argument out half the time, as it does a
  `None`; the tests that give fire a `height`: the crate's `tests.rs` at lines 412, 1176, 1229, 1511
  and 1538, and two in the engine, `crates/specula/src/effectus.rs:721` and `effectus_compose.rs:694`.
  Tests:
  1. **The split hashes** [4]: (i) and (ii) do not move; (iii) is taken again in C's commit, with its
     reason (fire's `height` replaced by `heat_release`, whose corners are other fires; the torch's
     `height_ratio` 1.199 against 1.2). Seeds: the short-cut's `height_ratio` 1 written as 0.999
     ((i) fails); the torch's heat release 26.4 written as 26.0 ((iii) fails).
  2. The measures at filed points: `flame_length` at 1,000 kW over 1 m is 2.625 m (ATF's 2.6, J11-4);
     `puffing_hz` at D 0.1, 0.3, 1, 3 and 10 m is R8-C3's table C3-1a to its printed 0.01 (4.74,
     2.74, 1.50, 0.87, 0.47) (seed: 1.5 to 1.55).
  3. Q_auto at the six radii of 2.2's table, to three digits, as this text prints them after L
     (seed: s^0.8 to s^0.75). **C states Q_auto with its τ range** (2.5 (9)): its `full` answer prints
     Q_auto at the default beside the values at τ/2 and 2τ that L-4 writes into 2.2, with
     `fire.law.luminous_floor` named.
  4. Giving `heat_release` = Q_auto(radius) composes within one rounding step (0.001) of not giving
     it, at every alias's radius (seed: drop the 1.02 D term in the inverse).
  5. `colour_k_*` of the library's colours are 2.2's (4,452, 2,119 and 2,173 K within 5 K, and
     their distances within 0.0005; the coder recomputes and reports any difference rather than
     changing this text's numbers) (seeds: swap two rows of the matrix; take the nearest in (x, y):
     the core goes to 4,155 K).
  6. `height` given is refused, in a call and in saved args, naming `heat_release` and its value
     (seed: take `height` silently).
  7. **`size`** [5]: `heat_release` 1,000 at `size` 2 reports 1,000 given and 5,657 kW drawn; Q_auto
     at radius 0.16 and `size` 10 is Q_auto at radius 0.16 (seed: work the auto default out from
     `radius` × `size`).
  8. **A measure the composite also carries is the composite's** [9-11]: at every corner,
     `light_breath_hz` drawn is the composed light's `flicker_hz` and `light_reach` drawn its
     `range`, after the Froude step (so 3.0 at radius 0.16 and `size` 0.5, 1.3 at radius 0.03 and
     `size` 4); and at radius 0.16 and 5,793 kW, `flame_length` is 7.03 m given and the held flame
     drawn, with its `outside` naming the hold. Seeds: report the breath as min(`puffing_hz` of the
     drawn D, 2.6); report the reach as √(I / 0.05) / `size`; leave the hold out of the drawn flame.
  9. **What C prints:** fire's short answer at the defaults has `heat_release`'s argument line with
     `auto`, one `measures` line a measure in 1(e)'s form (`ignites_thin_within` printed as a
     `Range`), and `sources` naming each filed tag once (`J11-4`, `R8-C3/C3-1`, ...). Seeds: print
     `auto`'s value in place of `auto`; name a tag in `sources` once a measure that uses it.
  10. **`flame_length` drawn follows `fire.law.flame_length_drawn`** (2.3; 2.5 (8)): (i) the
     constant's places are exactly 2.5, 3.75, 6.25, 10, 18.75 and 31.25 and its first ρ exactly 1;
     (ii) at radius 0.16, 0.35 and 0.4 (`size` 1, `height_ratio` 1) the drawn value is
     `fire.law.flame_length_ref` × s^0.8 within 0.001 m; (iii) at each pair's radius it is
     `flame_length_ref` × s^0.8 × that pair's ρ, and at radius 2.2 (s = 13.75, between the pairs at
     10 and 18.75) `flame_length_ref` × 13.75^0.8 × (ρ₁₀ + (13.75 − 10) / (18.75 − 10) × (ρ₁₈.₇₅ −
     ρ₁₀)), the test's own reading written apart from the measure's, each within 0.001 m. Seeds
     (2.5 (8)): the reader takes a bracket's ρ from the next pair up ((iii) fails); the 0.4 m pair's
     1 replaced by the measured ρ(0.4), or 1.005 when that rounds to 1.000 ((i) and (ii) fail).
- **E. `effectus_get`'s `constants` and `cursor`** (after the merge).
  `crates/specula/src/effectus_tools.rs`: the two arguments with their limits in the schema, the
  page's ceiling, the owed rows after the constants, the existing tests of limits and ceilings
  extended. Tests: the page is at most 8 KiB and `next_cursor` reaches every constant and owed row
  (seed: drop the last page); an unknown key is still refused. Depends on A and B (an engine file;
  rule 15's limits; the tool registration lists other lanes add to).
- **F. Chains of project effects** (`project.rs`, and the engine's reading of a project's effects;
  after the merge, at low priority): first the ceilings of `sources` (1(f), with its test of `full`
  under 64 KiB) and of chains (4 files, loops refused by name), then `from_file`.
- **G. `flame_k` as an argument** (a text item, after C; nothing is built for it before its text is
  reviewed) [1]. Its text must define: (1) the gamut mapping below the flame colour's own temperature
  (2,119 K in (u, v)), where no role colour at its luminance is in the sRGB gamut, and that luminance
  then falls; (2) which glow the flash rule's hold uses for a role drawn at several (six emitters at
  glows 2.2 to 3.4, and as the light's colour, `fire.rs:196`); (3) how per-call derived defaults reach
  the library's own colours, which today are fixed (`Role.default` is a `&'static str`;
  `Colours::own` takes no arguments; `edit::recolour` matches `r.default`, `compose.rs:389-393`;
  `heat::curve_of` treats as given any stop that differs from the library's own colour,
  `heat.rs:57`); (4) a test of the round trip at the reference temperature without a short-cut, with
  a seed that can fail (a δ or the matrix perturbed); (5) the measure `radiance_ratio` with the
  argument's ceiling (round 1's 8.19 at 3,600 K is over `intensity`'s 4 [15]); and (6) pictures at its
  ends and its default, checked by a model that did not take them.

- **S. The sheets' height against the composer's law** (owed; text first; after C). On the image
  the bonfire's flame (radius 1.6) reads about 0.65 to 0.68 of L₀ s^0.8 (small runs: 1.182 m at 8
  seeds, 1.165 at 16, 1.145 at 32; 2.5 (9)): at radius 1.6, where the sheets have taken over from
  the tongues, the drawing falls about a third short of the composer's own s^0.8 law; the other
  radii above 0.4 m are not drawn yet (L-1 draws them). Until S, C's `flame_length` drawn carries
  the measured ratio through `fire.law.flame_length_drawn` (2.5 (8)); **when S settles the sheets,
  that constant goes** (the sheets mended to the law) **or becomes all 1** (the law restated to the
  drawn flame), and C's test 10 with it. The text must settle, from L-1's measured curve at radii
  0.4, 0.6, 1.0, 1.6, 3 and 5 m (at τ/2, τ and 2 τ): **either the sheets' numbers are mended** so
  that the drawn flame follows L₀ s^0.8 (which numbers, by how much, and the flash rule and the
  frame's darkness checked again at the large sizes), **or the law the composer uses above 0.4 m is
  restated** to the drawn flame (and `flame_length` drawn, `height_ratio` and Q_auto with it); and
  which, with its reason. Nothing is mended before its text is reviewed.

### Questions for the lead, each with my recommendation

Round 1's seven are answered: 1 (`heat_release` in place of `height`): yes, once [2] and [5] are met,
which this round does in text, C waiting on L; 2 (`flame_k`): a measure only (the lead's decision 1);
3: 0.23, with 0.235 beside it in `full`; 4 (L₀): item L before C (decision 2); 5: the R8 files across
first, new files only; 6: chains after the merge, at low priority, ceilings first, in
`assets/effects`; 7: a line under the first table. What is left:

1. **Answered in round 2's review** ((e) 1): `colour_k_*` is `Calculated` from R8-C5/C5-3 (u = u′,
   v = (2/3)v′, both from C5-3's own row) and J12-2; the choice of (u, v) as the space a colour
   temperature is read in is the engine's own reason, "CIE 15, not filed"; McCamy's formula stays
   printed as the reviewer's comparison, "not a source". **Listed, not blocking C:** a research
   request to file CIE 15's definition of correlated colour temperature, with its source and a
   check.
2. **R8-C5's own remark "(mine) The Y row matches the luminance weights to four decimals" is off**
   (0.2126729 rounds to 0.2127 against WCAG's 0.2126; minor 13). This text no longer repeats it.
   Recommended: a one-line correction to the research file on the working line, by the lead or the
   research side; it changes no number here.
3. **A saved `height` is refused, not translated** (2.2). Recommended: refused, for the reasons there;
   if a world worth keeping turns out to hold one, a one-off translation is a tool's job, not the
   composer's.
4. **Where the hash split lands:** recommended as B's first commit (so A and D, which move no
   composition, keep the single hash, and B holds all three unchanged); the other way is a commit of
   its own before B.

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

- **Before spawning.** `cost(args)` (above) is answered by `effectus_get` (in the project's
  palette) and by `vfx_check`; a spawn's answer does not repeat it (settled 2026-11-24: it would
  cost a composition on every spawn), except that a component accepted past `vfx_check`'s
  `overdraw` error at its 8 m view says so (`effect_note`: it is drawn and the frame's fill cap
  thins its particles). The table's test holds every entry, at its default args and at every corner of its args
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
  the entry is built to the rule: `strikes` is at most 3 and the strokes' leading edges are at
  least 0.40 s apart: BT.1702's 360 ms (R8-C5/C5-5) is between leading edges on the screen, and a
  stroke shown one frame late with the next on time are 0.40 s less a frame apart, which is 0.36 s
  at 25 frames a second (the 0.34 s written here before was 0.36 s less a 50 Hz frame, under
  BT.1702's spacing at 50 Hz; review `rev-fxnum2/1`, minor 12). An `arc` restrikes every 1.0 to
  10 s and between restrikes takes whole new shapes at least 0.55 s apart, its restrikes, new shapes
  and light counted together, so that any one second holds at most three of its transitions (the
  section "Lightning, as numbers" holds the arithmetic, S1 to S5). Both refuse to compose
  (`governor_missing`) until the governor below exists.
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
  **Added 2026-12-10 for lightning** ("Lightning, as numbers", S6, holds the arithmetic; reviews
  `rev-fxnum2/1`, finding 2 and answer (c), and `rev-fxnum2/2`, finding 4): the governor covers
  **loops** as well as one-shots (an `arc`'s restrikes and new shapes are a train with known times,
  entered as a one-shot's onset is, each restrike once), and a line's transitions (its strokes, its
  new shapes and its light's changes) are counted together in any one second; **light pulses**
  across every instance in view are at most three in any second, each past the third dimmed so that
  its change is under 0.1 of relative luminance (R8-C5/C5-2), since a stroke's light covers the
  whole view; **changing areas** (the new shapes and strokes of every line in view) are summed
  **over the whole view**, as these decisions keep the governor's sums until its own design reasons
  otherwise, against a threshold read **in the viewer's 10° field** (R8-C5/C5-2 "Note 1": 341 × 256
  px on 1024 × 768, and its 25%: 2.775% of the view; R8-C5/C5-4: G176's 21,824 px², the same share),
  never in the camera's degrees; and the **extended clause**: the
  view may not hold four or more transitions in every second of a five-second run (IRIS's extended
  failure, R8-C5/C5-6; BT.1702's caution on runs over 5 s, C5-5), a loop's restrikes dimmed first.
  `specula-effectus`'s `GOVERNOR` is set true, which lifts `governor_missing`, only once this
  governor is built and a line's drawn width follows its live length ("Lightning, as numbers",
  "Not shown before the governor").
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

**Cost.** `effectus_get {name, args}` answers the cost before anything is spawned; a spawn's
answer says only when it is past the overdraw error (`effect_note`), and `vfx_check` / `vfx_preview` take `{effect, args}` as they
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
- every effect Sepulcra plays composes byte for byte what it did before the library (its own copies of the old built-ins);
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
| A new project's pages | `notes/world.md` gains a line: `effectus_list` (stage 1b; `elements.json` with Elementa) | changed |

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
| **1b** | The engine takes it: the component's `args`, names resolved through `effects/*.json` then `/vfx` then the table; `effectus_list`, `effectus_get`; `vfx_preview` and `vfx_check` take `{effect, args}`; the `effects/` file kind; `notes/world.md` | tool tests (bounds, ceilings, access, family), a world with every stage-1 entry hashes the same with effects on and off | filmstrips of the four entries at onset, peak and tail | 1,200 |
| **1c** | One-shot cues: `Cx::effect`, `effectus_play`, cue instances with decal and sound, the `effects` save section, sight packets list cues, the flash governor; **note:** `volume` allows +6 dB, and recipes peak as high as −1.07 dBFS (the explosion at radius 30, size 10): a cue's gain must hold the −1 dBFS ceiling, by limiting or by capping `volume` at the recipe's headroom | a module's cue plays and ends by itself; save and load show the same frame; the governor dims the fourth explosion in a second and reports it; cues never change `world_hash` | a burst of explosions, before and after the governor | 1,200 |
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
model; the frame is kept outside the repository, with the lane's other probe pictures):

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

## Lightning, as numbers

Status: **fifth review (`C:/lv/lanes/rev-fxnum2/5/REPORT.md`): the hold works, the fill's closed
form is right; L3b and L5b build from it after L3a and L5a; L3a and L5a after eight minor fixes;
those made in round 6 and read by the lead from the diff, not re-reviewed.** The fourth review
(`C:/lv/lanes/rev-fxnum2/4/REPORT.md`) said build L1 and L2 from it; its ten fixes were made in
round 5 on the lead's decisions (the drawn width held by the line's length). Round 3 was reviewed (`C:/lv/lanes/rev-fxnum2/3/REPORT.md`)
and fixed by a finisher on the lead's decisions of 2026-12-10. L1 is built (`06be23a4`; its review, `C:/lv/lanes/rev-fxl1/1/REPORT.md`, merge after fixes; the fix round reviewed in `rev-fxnum/4`, which holds it after one named fix made in the text); nothing else of it is built. Round 2 (lane `m6-fx-fulgur`, `a879cee5`) was reviewed
(`C:/lv/lanes/rev-fxnum2/2/REPORT.md`: six majors, ten minors) and narrowed on the lead's decision
of 2026-12-10: the text keeps what can be built on the engine's safety model as it stands and moves
the rest to texts of their own (below). The lightning lines of "Budgets and safety" and the first
design table's `lightning` and `arc` rows are in line with it. The wind is
the next section, "Wind, as numbers", and is not part of this text.

The owner, 2026-12-10: "a temporary line would be linked between a caster and a character, or from
the sky to the ground, the lightning would be linked, and the appearance would be random during it's
lifetime of the line before disappearing. So there could be multiple lightning effects, depending on
what's decided by the human owner or AI agent operating on the Specula Engine, and the effect would
be realistic"; the examples "from a lightning gun to strike at targets, or it can be from sky to
ground, or it can be 2 wizards battling each other"; and "a lightning effect doesn't need to be shown
striking in the same place, maybe in general direction". On 2026-11-24 (VFX.md, "Beams"): "Use maths
to make each lightning random in appearance, but they're always struck at their targets". **"No two
consecutive strikes share a path" is not the owner's**: it is the lead's wording of a test under
those words (Relatum `m6/part4/lanes-2026-11-24/effectus-decisions`, the owner's answers, item 3),
which round 1 attributed to the owner (its question 2; review finding 3).

**What this round delivers of those words:** a discharge linked between two followed ends (a point
or an entity), from the sky to the ground and between two things; a new random shape every stroke,
and new shapes during a held line's life at the rate the flash rule allows (S5); `scatter`, a miss
"in general direction" by a stated radius, 0 striking the target to the bit; several bolts at once,
held together by the flash governor's count (S6); and both entries refused until that governor
exists and the drawn width follows the live length (deferral (iv)). **What it defers**, each to a named text of its own ("Deferred", below): (i) re-seeding
only the finest levels of a line between its strokes; (ii) two bolts that meet, the duel; (iii)
where a strike attaches, and the striking distance; (iv) an end at a named node of a skeleton (a
caster's hand); (v) a width floor in the shader. Until (ii) and (iv), the duel is two held lines
whose targets are a point the game moves, each from an entity the game keeps at a hand.

Every number below is read from a research file (by the filed-id grammar of 1(a)), from the code
(this branch at `523eadbe`), from the reviews, or calculated with the calculation shown
(`C:/lv/lanes/fxnum2/3/calc3.py` and its output `calc3.out`, beside the reviewer's
`C:/lv/lanes/rev-fxnum2/2/scratch/`; none committed). A number that is none of these is not typed: it
is pinned by the item that builds it, from a run whose record that item keeps (L5a, L5b). R8-C1 and
R8-C5 are filed on the working line (`m6-una`) only and come across before L5a is coded; J12 and J13 are on
this branch.

**Round 2's review, finding by finding:** 1 (the fine band is √2 larger in 3D) is deferral (i); 2 (the
refusal reached no file) is L2, with every file and test named; 3 (end A in no build item) is L3's
end offset and the table of ends; 4 (the 10° field in the camera's degrees) is S6, rewritten in the
viewer's field and summed over the whole view; 5 (S5 not derived in combination) is S5, derived with
every change of a held line counted together; 6 (the duel) is deferral (ii); minors 7 to 9 (rows,
owed numbers, names) are the tables below; 10 and 11 are L5's tests; 12 (the shorter last tail) is
gone (one life for every stroke); 13 is `scatter`'s two laws; 14 is the first design table's two rows;
15 is said under the ends; 16 is deferral (iv).

**Round 3's review, finding by finding** (fixes on the lead's decisions of 2026-12-10; numbers
recomputed in `C:/lv/lanes/fxnum2/5/c5.py`, output `c5.out`, none committed; the reviewer's
`r3.py` rerun, its output unchanged): 1 (extents) is L3a's `reach()`, `bounds()` and pictura's
framing; 2 (corners Scintilla refuses) is "`size` scales the look" under the ends, the ranges fitted
to Scintilla's limits and the new fields' limits in L3a; 3 (the particle limit) is one burst a
stroke train, `lightning.channel.bursts.interval`; 4 (`duration` on an `arc`) is the strokes'
`cycles` and `edit::duration` in L5a; 5 (the corner count) is "Which arguments are cornered"; 6 is
L1's test entry and where the narrowing is checked; 7 is `MeasureValue`; 8 is L2's files and its
engine half moved into L5a; 9 is S5's wording; 10 is the constants' names; 11 the citations of
R8-C5; 12 the named noise streams; 13 the fallback of a line of length 0; 14 `power`'s default; 15
`power_w`'s `outside`; 16 the aliases and "R8-C1's source L3".

**Round 4's review, finding by finding** (round 5, on the lead's decisions of 2026-12-10; not
re-reviewed; the arithmetic is `C:/lv/lanes/fxnum2/6/k6.py`, output `k6.out`, the code's own
formulas evaluated in Python, not a run of the engine; none committed): 1 (overdraw: a short wide
line fails `fill_framed ≤ fill_cap`) is "The drawn width, held by the line's length" under the
ends, with the fill in closed form in "At every corner"; 2 (the bounds on the look constants are
clamps no test sees) is the no-"held at" assertion of L5a's corner and inside tests, the test of the
provisional constants, `light.range`'s lower bound and L5b's seed; 3 (`reach()` does not bound a
risen line) is L3a's length terms on `max(length, rise / cos lean)`, the area readers among its
files and its bounds test at the risen corner; 4 (`bolt`) is gone: no lightning entry has that
alias; 5 (the arc's `duration`) is the `arc`'s own argument; 6 (the cornered list) is a `const`
table beside the entries and three arguments held at their worst ends; 7 (`froude`) is the
corrected sentence under the line's life and L5a's froude test; 8 (`SIZE`'s `about`) is the two
entries' `size` rows; 9 the stale references; 10 L2's filter left out and `describe`'s key.

**Round 5's review, finding by finding** (round 6, eight minor fixes and one decision of the lead's
of 2026-12-10; read by the lead from the diff, not re-reviewed; the new figures recomputed in
`C:/lv/lanes/fxnum2/7/c7.py`, output `c7.out`, the rest taken from the reviewer's `r5.out` and
`r5c.out`; none committed): 1 (no seed isolates the no-"held at" assertion) is each `_provisional`
constant written at its bound, in the constants' table's last row, and L5a's seed, the brightness
factor written on `power`'s low end; 2 (the hold not said to be strict) is "strictly greater, in
`f64`" under "The drawn width" and in the two measures' rows, with L5a's test that no default and
no alias reports a hold; 3 (a risen line's `length`) is the composer's `length` = `reach` and `ℓ`
stated for each entry and case under "The drawn width", with the line's extent read 3.1 times its
length where `reach` is the longer; 4 (the arc's worst met by no composed test) is L5a's composed
case at it and the sentence beside "the arc's 1,024"; 5 is L3a's risen-corner test with a target;
6 is pictura's framing on the line's ends plus `grow`, with the seed's expected failure; 7 is the
seed "the hold removed" named certain for the corner test only; 8 is the three figures under
`lightning`'s measures ("What the hold and L3a change in this entry's figures") and the 8 m check
under "At every corner". **The lead's decision on a target nearer than `reach`** (the review's
check 2): L2's refusal stands until both the flash governor and deferral (iv)'s drawn width
following the live length exist; it is written under "With a target", in deferral (iv) and under
"Not shown before the governor".

### What exists

Read on this branch:

- **The beam emitter** (`specula-scintilla`, `effect.rs:115-166`, `Beam`): `segments` 4 to 64, `jag`
  (at most `MAX_JAG`, 0.6), `branches` 0 to 8, `branch_length`, `reshape` (0 to `MAX_RESHAPE_HZ`, 30),
  `length`, `taper`, `branch_width` (default `BRANCH_WIDTH`, 0.6), `branch_taper`,
  `branch_brightness`, `branch_from`, `roughness`, `brightness_end`. Each birth of a beam emitter is a
  **stroke**, its path drawn from a seed made of the instance, the schedule and the stroke's place
  in it, never the emitter's (`eval.rs:1040-1045`), so every stroke is a new path and a glow on the
  same schedule shares it (`every_bolt_is_new_and_strikes_its_target`, `eval.rs:1543`). A reshape
  (`eval.rs:1071-1073`) draws a new seed for the whole path. A branch leaves its parent at 20° to 50°
  (`eval.rs:1150`): **Scintilla's own hard-coded number**, not an entry's, and no field.
- **The ends** (`beam_ends`, `eval.rs:966-980`): end A is the holder (`inst.placement.position`); end
  B is the target (`vfx.to`, a point, or `vfx.to_entity`, that entity's position now, read at every
  evaluation: `crates/specula/src/vfx.rs`, `aim`), or with none `length` × the holder's scale along
  the emitter's direction turned by the holder's rotation (the holder's +Y when none is given). Its
  path's ends are set, not computed (`displace`, `eval.rs:986-1011`): **the last point is end B to
  the bit, every seed.** An emitter has no offset (the only one is the light's, `effect.rs:400`).
- **The light** (`effect.rs:394-415`): one an effect, at the holder plus `offset`, its level its
  flicker times a dimming over `duration` from the effect's start (`Light::level`).
- **The checks.** `flash.rs` (`flash::flash`, applied by `Effect::parse`, refusing above 3 flashes a
  second, `MAX_FLASH_HZ`) and `pictura` (the measured check, an author's tool on the caller's thread)
  judge one instance at the reference view (3 m, 60° high, 1280 × 720: 207.85 px a metre); the
  engine's watch (`vigil`) sees the drawn frame and only warns; the flash governor (stage 1c) is not
  built.

### What the sources give

- **J13-1:** "Channel air temperature", about 50,000 °F (NOAA); "Channel temperature range",
  15,000-60,000 °F (HyperPhysics, citing Uman); "Peak current, typical", most measurements 5,000-20,000
  A, and "Peak current, average negative flash", 30 kA, large positive flashes up to 120 kA; a
  stroke under a millisecond; a cloud-to-ground channel over 5 km long.
- **J13-3a:** the flash-to-bang table, computed at 343 m/s (its heading); its rows' first cells ("1
  s") are too short to cite, so the speed is a calculation from its rows: 10.3 km at 30 s, 343 m/s.
- **J12-2:** blackbody colour against temperature, linear sRGB, rows 8,000 to 30,000 K (the table's
  last, `#A2BBFF`). A row's first cell is one word ("30,000"), so the colour is a calculation from the
  section, not a filed row.
- **R8-C1/C1-2:** a dart leader follows a stroke after about 30 ms. **R8-C1/C1-3:** "The 16 degree
  figure", in two readings: Hill's mean absolute angle between adjacent short segments, independent
  of height (S3 p. 90), and a branch's mean angle from its parent (S3 p. 91, L3, S4); L2, which would
  settle it, was not read. No ratio of a branch's length to its parent's. **R8-C1/C1-4:** the main
  channel radiates 3.9 × 10⁵ to 1.3 × 10⁶ W/m (a list item under the one-word label "Wattage:"); the
  plasma is a few centimetres across and the thick look is the glow; side channels are dim, with no
  data. **The lead (2026-12-10, question 2):** `power` stays `Calculated`, and a two-word label for
  the wattage's item is asked of the research side in R-fulgur-1 (deferral (iii)).
- **R8-C5/C5-2** (WCAG 2.2): a flash is a pair of opposing changes of 10% of relative luminance; no
  more than three flashes in any second; "Note 3", a saturated red is R/(R+G+B) ≥ 0.8; "Note 1",
  the 10° field is 341 × 256 px on a 1024 × 768 screen at desktop distance; and its second
  condition, a flash over 25% of that field. **R8-C5/C5-4:** the block in pixels, and G176 passes
  any one flashing area under 21,824 px² there, a quarter of it. **R8-C5/C5-5** (BT.1702-3):
  flashes whose leading edges are 360 ms apart (50 Hz) or 334 ms (60 Hz) are always acceptable; a
  run over 5 s may be a risk even if it complies. **R8-C5/C5-6** (IRIS): "Extended flash failure",
  2-3 flashes a second (4-6 transitions) sustained over any 5 consecutive seconds.
- **Not filed:** branching statistics; the number of strokes in a flash; thunder's loudness;
  the striking distance, the share of flashes with several ground contacts and a channel's
  inclination (all in request R-fulgur-1, deferral (iii)).

**Why not the DBM** (R8-C1/C1-1): it solves Laplace's equation after every cell grown (5.5 to 10 CPU
hours for 900 to 1,600 points), where an entry is composed on a caller's thread under a budget and a
stroke is evaluated in closed form every frame. The emitter's seeded midpoint displacement is kept
and held to the one statistic it can be held to, Hill's 16°.

### One generator, two entries, and where each end is

**One composer, `fulgur`** (`specula-effectus/src/entries/fulgur.rs`), draws a discharge between two
ends, both followed for the line's life. **Two entries**, because a kind is an entry's and an alias
only sets numbers (`Alias::sets`, `table.rs:181`: `&[(&str, f64)]`, so an alias cannot set a bool; no
alias here sets one): `lightning`, a `oneshot` (a flash that ends by itself), and `arc`, a `beam` held
until removed or for `duration`. Every other case is an alias.

**The end offset** (L3a: `Beam::rise`, metres): with `rise` above 0, end A stands `rise` above end B
and the line runs down to it; with `rise` 0, end A is the holder, as today. `lightning`'s
`from_height` is its `rise`; `arc` has none.

**`size` scales the look, never a length between the ends or a time** (the lead, 2026-12-10, on
review 3's finding 2; the schema's rule that `size` is a look scale, applied: a line's ends are
places in the world). For both entries `size` multiplies the width, the glow and the light's range
only; `reach`, `from_height`, `scatter`, `lean` and every time are the caller's own numbers at any
`size`. The shared `SIZE`'s `about` ("a uniform scale, with time as the square root",
`table.rs:185`) is therefore false of these two entries, and the schema has no field in which an
entry gives a common argument an `about` of its own (`args_of` pushes the shared `SIZE`,
`table.rs:201-224`); so each entry's `size` row below carries the sentence "scales the width, the
glow and the light's range; no length between the ends and no time", and L5a prints it in each
entry's own `about` (`Entry.about`, which `effectus_get` and the catalogue print, `catalogue.rs:82`,
`:147`; review 4, finding 8). Where each end is (every length below is the same at any `size`):

| Name | Is | `rise` | End B, with a target | End B, with none | End A |
|---|---|---|---|---|---|
| `lightning` | entry, `oneshot` | `from_height`, 30 | the target, followed, moved by `scatter` | the holder (the place struck: a cue played there, or an entity standing there), moved by `scatter` | end B + `from_height` up the world's +Y, moved sideways by `lean`: always above the place struck |
| `lightning_shot` | alias of `lightning`: `from_height` 0, `strikes` 1, `width` 0.02, `branches` 1, `branch_depth` 1, `fade_top` 0, `scatter` 0.25 | 0 | the target, moved by `scatter` | `reach` (10 m) along the holder's direction | the holder (the muzzle) |
| `arc` (`zap`, `electric`) | entry, `beam` | 0 | the target, moved by `scatter` | `reach` (1 m) along the holder's direction | the holder |
| `lightning_stream` | alias of `arc`: `width` 0.1, `glow` 0.3, `branches` 3, `branch_depth` 2 | 0 | the target (the other caster) | `reach` along the holder's direction | the holder (an entity the game keeps at the caster's hand, until (iv)) |

A `lightning` given `from_height` 0 by its caller is the shot's geometry. **A line's length:** with a
rise it is at least `from_height`, and without one and without a target it is `reach`, whose range
starts above 0. It is 0 only when a target stands at the holder with no rise (two casters that
meet): the line's direction then falls back to the holder's +Y, as `eval.rs:1077` does today, and
`scatter`'s axis falls back the same way (review 3, minor 13). "The holder's direction" is today's (`eval.rs:970-973`): the
composer gives the emitter no direction, so a line with no target and no rise runs up the holder's
+Y, and a game aims a gun by turning its holder: **the lead's choice** (2026-12-10), until the text
on an end at a named node (iv) says otherwise. **The lead (2026-12-10, question 3):** `reach` stays,
the engine's own: 10 m for the shot, 1 m for the arc. The values the aliases set are the engine's own (a
shot is thin, one stroke, from the muzzle at full brightness; a stream is a bolt's width), each said
in the alias's `about`; `lean` is not set by the shot, since it acts only with a rise. No
lightning entry or alias is called `bolt`: that word is the beam family's own entry (the first
design table) and names are unique over names and aliases (`table.rs:152`; review 4, finding 4).

**The drawn width, held by the line's length** (the lead, 2026-12-10, on review 4's finding 1; the
schema's rule for a relation between two numeric arguments, "an `Auto` default or a hold, said in a
measure's `outside`", never a refusal and never a silent clamp). A spark across a short gap is
thin: the channel's drawn width is

    width_drawn = min(width × size, ℓ × width_share)
    glow_drawn  = min(G, ℓ × glow_share)

with `G` = `lightning.glow.size` × `width_drawn` for `lightning` and `glow` × `size` for `arc`;
`width_share` 0.1 and `glow_share` 0.3 (`K_w` = 10, `K_g` = 10/3, derived in "At every corner";
the constants `lightning.law.width_share` and `.glow_share`, which `arc` shares). **The hold acts
only when the given value is strictly greater than `ℓ × share`**, the two compared in `f64` from
the arguments (`lightning_stream`'s default sits exactly on both shares: a `≥`, or a width stored
in `f32`, whose 0.1 is above `f64`'s, would report a hold that changes nothing; review 5, finding
2). **The composer writes each beam's `length` as `reach`**, in every case: a risen line's
`length` cannot be `from_height / cos(lean)`, which reaches 424.26 m, since `length` parses 0.01
to 100 m (`effect.rs:1231`; review 5, finding 3). `ℓ`, the length the hold reads, at composing:
for `arc` and for a `lightning` with `from_height` 0, `reach`; for a `lightning` with a rise,
`from_height / cos(lean)`, the longest a stroke is. **It never depends on a target** (the
composer cannot see one: `compose_now` has none; "With a target", below). **What the bound needs
of `ℓ`:** never more than the length `fill_area` and `quad_area` read, L3a's `L = max(length,
rise / cos lean)`, here `max(reach, from_height / cos lean)`; so `ℓ ≤ L`, equal with no rise or
when `reach ≤ from_height / cos(lean)`. Where `reach` is the longer, L3a's area readers read
`reach` and the hold the risen line: at `reach` 100 and `from_height` 30 (`lean` 20°) they read
100 m and `ℓ` is 31.93 m, so the bounds, the view and the culling box cover 3.1 times the line
(c7.out), and the fill is under the bound, not over it.
`lightning`'s glow needs a hold of its own: with the width's alone it could be 5 × 0.1 = 0.5 of
the line (`lightning.glow.size`'s bound, 5), and the worst of the box is then 1.557 screens; with
both holds, 0.791 (k6.out). The hold is the composer's, at composing: it writes each beam
emitter's `size` as the drawn width ÷ `size`, so that `froude`'s × `size` (`compose.rs:394-397`)
lands on it, as `fire`'s light range is written (`fire.rs:309-312`). The measures `width_drawn` and
`glow_drawn` report it, their `outside` saying when the line's length held it, and every reader of
the width reads the drawn one (`flash_class`'s area, the measured check). **At every default, at
its default reach, it holds nothing** (k6.out, at `size` 1): `lightning` 0.1 m against 3.19 m
(`ℓ` 31.93 m) and its glow at most 0.5 m against 9.58 m; `lightning_shot` 0.02 m against 1 m;
`arc` 0.003 m and its glow 0.05 m against 0.1 m and 0.3 m; `lightning_stream` 0.1 m and 0.3 m
against 0.1 m and 0.3 m, on both shares exactly and held by neither, so its look is today's. At
`size` 10 the stream's 1 m and 3 m are drawn 0.1 m and 0.3 m on its 1 m line (the review's cases,
before and after, are in "At every corner"). What the drawn width does
when the true line is shorter than `reach` (a target nearer at the spawn, or two followed ends coming
together during the line's life) is deferral (iv)'s: there it follows the live length at drawing,
by the same shares.

**With a target** (the lead, 2026-12-10): `ℓ` is at composing what it is without a target
(`reach`, or a risen line's `from_height / cos(lean)`, above); no signature changes and the spawn
does not rewrite `reach`. A line drawn shorter than `reach` (a target nearer than `reach` at the
spawn) is wider than its share until deferral (iv) is built; the fill check's guarantee is on the
composed effect, and it still holds, because the view and the area readers read the composed
length, L3a's `L`, which is never shorter than the length the hold read. **What a target nearer
than `reach` costs today** (review 5, check 2, `r5.out` and `r5c.out`: the same estimator at the
view that frames the drawn line): `lightning` at `reach` 100, `width` 1, `size` 10
(`lightning.glow.size` 5, 8 branches, depth 2) drawn on a 0.1 m line is 23.4 screens framed on
it (2,328 at 8 m); `arc` at `reach` 30, `width` 0.3, `glow` 0.3, `size` 10 (8 branches, depth 2),
96 (117 at 8 m); `lightning_shot` at `reach` 100, `width` 1, 6.0, and at `reach` 30, `width` 0.3,
1.5. At the defaults' widths it stays at 0.17 to 0.59 (the stream at `reach` 30, and at its
default `reach` 1 and `size` 10; an `arc` of `width` and `glow` 0.3 at `size` 1, `reach` 30): a
caller who widens the line and sets a long `reach` gets 1.5 to 96 screens whenever the target is
nearer than `reach`. **So the lead (2026-12-10, on that check): L2's refusal stands until both
exist, the flash governor and the drawn width following the live length (deferral (iv))**; "Not
shown before the governor" says so where `GOVERNOR` is set. The text says nothing
else of a target's distance against `reach`, so for these entries today a line is **drawn to the
target; `reach` is then only the length the hold and the bounds assume** (`reach()` and the fill's
view, `Cost::view_m`; the drawn bounds of a beam with a target follow the target, `eval.rs:1193-1204`).
What the drawn width does when the true line is shorter than `reach`, and what a target beyond
`reach` does, are deferral (iv)'s.

**`scatter`** (m, `look`): end B is moved, once a stroke, from the aim `S` (the target, or the
no-target end above) by a draw across the line: the axis is from the unmoved end A (the holder, or
`S` raised by `rise`) to `S`. In 3D the point is uniform on the disc of radius `scatter` at right
angles to the axis, `r = scatter √u₁`, `φ = 2π u₂`; in the plane variant it is uniform on the
segment across the axis in the drawing plane, `x = scatter (2u₁ − 1)` (review minor 13: the disc's
law on a segment is not uniform). `u₁`, `u₂` are `noise::unit` of the stroke's path seed in the
stream `END_SCATTER` (a named constant in `eval.rs`, beside `PATH_RATE` and `PATH_BURST`), `sin` and
`cos` `dmath`'s, so the glow on the same schedule lands with its channel. **0 means it strikes the
target to the bit**: the offset is not applied. Once a stroke, not once a flash: every stroke is
already a new path (a real flash's strokes share their channel, R8-C1/C1-2, which no drawn stroke
does), and one law serves both entries. **The lead (2026-12-10, question 4):** once a stroke stays;
the owner's words fit it ("a lightning effect doesn't need to be shown striking in the same place,
maybe in general direction"). **Why a radius, not an angle:** a game asks "within 2 m of the
target", the same at any range.

**`lean`** (deg, `look`: it orients what is drawn; no source measured it), with a rise only: each
stroke's end A moves sideways by `rise × tan λ`, `λ` uniform in [0, `lean`], `φ` uniform round the
vertical (in the plane variant, left or right in the plane), from the stroke's path seed in the
stream `END_LEAN`, distinct from `END_SCATTER`, so that lean's `φ` is never scatter's (review 3,
minor 12). At 20° a 30 m line's top moves at most 10.92 m and its length grows to 31.93 m
(calc3.out); at the corner (300 m, 45°) 300 m sideways and 424.26 m long (c5.out).

**A parameter is never a mode in disguise:** `from_height` 0 is a rise of 0, `scatter` 0 a radius of
0, each the quantity at 0.

### The line's life: strokes, shapes and brightness

- **A stroke is a new shape and one flash.** Each stroke is a birth of the channel's emitter with a
  new path seed (as today). Its alpha rises to its peak at birth, falls over 0.08 s (`alpha.decay`, a
  fraction of the stroke's life: 0.2 of `lightning`'s 0.40 s) to
  `alpha.between` of the peak and holds that level flat to the stroke's end; the glow is the same
  curve on the same schedule; **the light follows the channel** (L3b: `Light::follows`), its level the
  channel's curve and its place the channel's end B (**the lead's choice**, 2026-12-10), so it
  changes only when the channel does. Every
  stroke lives as long as the gap to the next, so the line is linked from its first stroke to its
  last, and steady between strokes (a continuing current, J13-1, drawn as a flat glow). The last
  stroke ends from `between` to nothing at the end of its life.
- **`lightning`:** `strikes` strokes, born 0.40 s apart, each living 0.40 s; nothing else changes
  (its `reshape` is 0). They are **one burst** of the channel's emitter, `{count 1, cycles strikes,
  interval 0.40}` (and the glow's the same), never one burst a stroke: `Effect::peak` counts a
  one-time burst whole for the effect's life (`effect.rs:1095-1105`), so three one-time bursts at
  the particle corner were 1,920, over the limit (review 3, finding 3). Round 2's shorter last tail (0.12 s) is gone (review minor 12): one emitter
  has one lifetime range, drawn at random per particle (`eval.rs:1055`), and a second emitter for the
  last stroke would need a second glow and be judged apart by `flash.rs`. So a flash lasts `strikes` ×
  0.40 s (0.80 s at the defaults, where J13-1's median is 0.52 s): the safety's gap, not nature's (a
  dart leader follows after about 30 ms, R8-C1/C1-2), said in the entry's `about`.
- **`arc`:** a restrike every `restrike` seconds (`P`), each a stroke as above, living until the next
  (one burst `{count 1, cycles c, interval P}`: `c` 0, for ever, or with `duration` `d`, `⌈d / P⌉`,
  and the last stroke lives `P` as any stroke, so the line ends at `⌈d / P⌉ × P`, in `[d, d + P)`;
  L5a, review 3's finding 4);
  between restrikes the whole path takes `n − 1` new shapes at even times `q = P / n` apart, with
  `n = max(1, ⌊P / 0.55⌋)`, at the steady level (Scintilla's `reshape`, written so that it never
  takes an extra shape: S5). So a held line is random during its life at the rate the flash rule
  allows when every change of it is counted together.
- **Every stroke's timing and every end are held at any `size`.** Today's Froude scaling
  (`edit::froude`, `edit.rs:98-150`) never touches an emitter's `beam` object, so `length` (and
  L3a's `rise`, `scatter` and `lean`) are already the caller's at any `size`; on a beam emitter it
  scales `lifetime` (× √`size`), the bursts' `time` and `interval` (× √`size`), `delay` and
  `duration` (× √`size`), `lod` (× `size`) and `size`, the width (× `size`), and on the effect the
  light's `range` and `offset` (× `size`) (review 4, finding 7). L5a holds a beam emitter's times
  (`lifetime`, the bursts' `time` and `interval`, `delay`, `duration`) and leaves the rest as
  today: the width and the light's range by `size` (these entries write no `lod` and no light
  `offset`: their light follows end B, L3b). Without it, an `arc` of `restrike` 1.0 at `size` 0.1
  would restrike every 0.32 s and a `lightning`'s strokes would be 0.126 s apart (S1 broken); and
  were `lifetime` alone scaled with the bursts' times held, a stroke at `size` 10 would live 1.26 s
  across three 0.40 s gaps (the peak's overlap 4, 2,560 particles; at 0.1 it would live 0.126 s and
  the line would not stay linked).

**Realism, as numbers.**

- **Branches that branch again:** `branch_depth` (1 or 2): at 2 every branch has
  `channel.branch_children` (2) of its own, each `branch_length` (0.3) of its parent's length,
  `branch_width` (0.6) of its width and `branch_brightness` (0.5) of its brightness: the same ratios
  a level, so all three fall geometrically with depth. A stroke draws `64 + B × 32 + B × 2 × 16`
  particles at depth 2 (256 at the defaults, 576 at 8 branches), and its glow 64 more (the glow has no
  branches). `Effect::peak` counts one repeating burst as `min(lifetime / interval, cycles) + 1` births
  alive at once: 2 at `strikes` 2 or 3 (0.40 / 0.40 = 1 in `f32`), 1 at `strikes` 1; so the corner
  (3 strikes, 8 branches, depth 2) is 2 × 576 + 2 × 64 = 1,280, under `[vfx] max_per_effect`'s 1,500,
  and an `arc` at 8 branches and depth 2 the same 1,280 at every `restrike` (c5.out). No narrowing
  is needed.
- **The top comes out of the cloud:** `fade_top` (ratio): the main path's brightness rises from 0 at
  end A to full at this share of its length (`Beam::fade_from`: parsed in L3a, drawn in L3b). 0.15 for the sky; 0 for a shot,
  which leaves the muzzle at full brightness.
- **Not vertical on average:** `lean`, above.

### `lightning` (oneshot): sky to ground, and the shot

Parts: the channel (beam particles), its glow (a wide faint beam emitter on the same schedule, so
the same path and ends), and its light (following the channel). The scorch, the thunder's sound and
the `strike` behaviour are later items ("Also left out", below).

**Arguments.** Source tags as `effectus_get` prints them (1(e)); `means` for each physical one.

| Argument | Unit | Nature | Default (source) | Range (`range_from`) | `means` |
|---|---|---|---|---|---|
| `from_height` | m | look | 30 (own: the part of a channel a scene shows; a real one is over 5 km, J13-1) | 0 .. 300 (own: 0 is no rise, the shot's geometry; 300 the most a scene frames, and `Beam::rise`'s parse limit, L3a) | |
| `reach` | m | look | 10 (own: a gun's line with no target, as far as a scene's near action) | 0.1 .. 100 (limit: a beam's `length` parses 0.01 .. `MAX_EXTENT`, 100 m, `effect.rs:1231`; review 3, finding 2) | |
| `temperature` | K | physical | 30,000 (calc: J13-1 "Channel air temperature", (50,000 − 32) × 5/9 + 273.15 = 28,033 K, to one significant figure, as J13's own advice rounds it) | 8,589 .. 30,000 (calc: J13-1 "Channel temperature range"'s 15,000 °F is 8,589 K; J12-2's last row is 30,000 K, and 60,000 °F, 33,589 K, lies past it) | `Filed { J13, J13-1, "Channel air temperature" }` |
| `power` | W/m | physical | 7.12 × 10⁵ (calc: √(3.9 × 10⁵ × 1.3 × 10⁶), R8-C1/C1-4's two figures; the file gives no central value, and the range spans a factor of 3.33, so its middle is taken on a ratio scale, 1.826 times from either end, where the arithmetic mean, 8.45 × 10⁵, is 2.17 times the low end and 1/1.54 of the high: c5.out) | 3.9 × 10⁵ .. 1.3 × 10⁶ (calc: R8-C1/C1-4's two figures in order; R8-C1's source L3 prints them high to low) | `Calculated`: the main channel's radiated power a metre, R8-C1/C1-4 (question 2) |
| `strikes` | count | physical | 2 (own) | 1 .. 3 (calc: R8-C5/C5-2's three flashes in any second; a stroke is one flash, S2, and three fit in 0.80 s, S1) | `Unsourced`: no filed source gives the strokes of a flash (J13); `lightning` is on the unsourced list for it |
| `turn` | deg | physical | 16 (`Filed { R8-C1, C1-3, "The 16 degree figure" }`, in Hill's reading) | 0 .. `turn_of_jag`'s last 3D row (about 38.8°); **narrowed** when `plane`: 0 .. its last plane row (about 28.2°) (own: L5a's simulation; the review's 400 seeds gave the figures in brackets) | Hill's mean absolute angle between adjacent segments, `Filed { R8-C1, C1-3, "The 16 degree figure" }`; its other reading, a branch's angle, is not taken |
| `scatter` | m | look | 0 (own: the owner's "always struck at their targets") | 0 .. 50 (own: more than the default line's height; `Beam::scatter`'s parse limit, L3a) | |
| `width` | m | look | 0.1 (own: the glow's width, not the plasma's few centimetres, R8-C1/C1-4) | 0.005 .. 1 (own; at 1 and `size` 10 the channel is 10 m wide and the glow 10 × `lightning.glow.size` m, within a particle's `MAX_SIZE` 50 because that ratio is pinned at most 5: c5.out); drawn at most 0.1 of the line's length and the glow at most 0.3 (`width_drawn`, `glow_drawn`; review 4, finding 1) | |
| `branches` | count | look | 3 (own: nothing filed) | 0 .. 8 (limit: `MAX_BEAM_BRANCHES`) | |
| `branch_depth` | count | look | 2 (own: branches of branches read as lightning, a fishbone does not) | 1 .. 2 (own: 640 particles a stroke with its glow at the corner) | |
| `lean` | deg | look | 20 (own) | 0 .. 45 (own; `Beam::lean`'s parse limit, L3a) | |
| `fade_top` | ratio | look | 0.15 (own) | 0 .. 0.5 (own; `Beam::fade_from`'s parse limit, L3a) | |
| `size` | ratio | look | 1 (the shared `SIZE`) | 0.1 .. 10 (the shared `SIZE`, `table.rs:185`) | none; its `about` for this entry: "scales the width, the glow and the light's range; no length between the ends and no time" (printed in the entry's `about`, L5a; review 4, finding 8) |

`size` (the row above), `intensity`, `seed`, `light` and `plane` are every entry's (no `sound` or
`volume`: no sound part). `jag` is no argument: it is `turn` through `turn_of_jag`, reported as a measure (1(d)).
**What the physical arguments drive:** `temperature`, the channel's, glow's and light's colour (J12-2's
linear sRGB, interpolated linearly in 1/T between the two nearest rows: the engine's own choice);
`power`, brightness, the emissive and the light's intensity × `power` / 7.12 × 10⁵ × `intensity`
(linear: radiated power at one colour and one geometry; at the default `power` they are the pinned
constants below); `strikes`, that many strokes; `turn`, `jag`.

**A colour given** (question 3 of round 2, answered by the review): the role `core` given by the
caller, else the project palette's `core` for the family `lightning`, else `temperature`'s colour, in
that order, by the colour rule (effectus decisions, 2026-11-28: a stop the caller gave is drawn as
given). The `colour` measure says which in its `outside`, and `flash_class` reads the colour as drawn.

**Named constants** (`<entry>.<part>.<field>`, the part the emitter's name, `light` or `law`, the
field as Scintilla's format names it, a curve's key after its field).

| Constant | Value | Unit | Source |
|---|---|---|---|
| `lightning.channel.bursts.interval` | 0.40 | s | calc: R8-C5/C5-5's 360 ms between leading edges plus one frame at 25 frames a second (40 ms): 0.40 − 1/25 = 0.360 on the screen at 25 Hz, 0.367 at 30, 0.383 at 60 (calc3.out). The one burst is `{time 0, count 1, cycles strikes, interval 0.40}`: its count and cycles are not constants |
| `lightning.channel.lifetime` | 0.40 | s | own: a stroke lives until the next is born, so the line stays linked |
| `lightning.channel.alpha.decay` | 0.2 | fraction of the stroke's life | own: 0.08 s of the 0.40 s life; a stroke is under a millisecond (J13-1), its fall on the screen is the eye's |
| `lightning.channel.alpha.between` | 0.25 | ratio of the peak | own: a continuing current follows strokes (J13-1) but no luminance is filed; a quarter keeps the line visible |
| `lightning.channel.reshape` | 0 | /s | own: three strokes are the three flashes a second allows (S1), so no shape changes within one |
| `lightning.channel.segments` | 64 | count | own: Scintilla's most, the finest path a stroke draws within the particle count above |
| `lightning.channel.taper`, `.brightness_end` | 1, 1 | ratio | own: the main channel carries the stroke whole (R8-C1/C1-4 gives it one class of brightness) |
| `lightning.channel.roughness` | 0 | ratio | own: Hill's angle is the channel's whole wiggle |
| `lightning.channel.branch_from` | 0.3, 0.9 | share of the main path from end A | own, after R8-C1/C1-3's words (segments shorten near the ground, so it branches more there) |
| `lightning.channel.branch_length` | 0.3 | ratio of the parent's length | own: no ratio is filed (R8-C1/C1-3); under a third keeps a branch subordinate |
| `lightning.channel.branch_width` | 0.6 | ratio of the parent's width | own: a branch reads thinner (the beam lane's value by eye, kept) |
| `lightning.channel.branch_brightness` | 0.5 | ratio of the parent's | own: side channels are dim, with no data (R8-C1/C1-4) |
| `lightning.channel.branch_taper` | 0 | ratio at the tip | own: "tapering brightness" (R8-C1/C1-4), no law filed: linear to nothing |
| `lightning.channel.branch_children` | 2 | count | own: branches of a branch at depth 2 |
| `lightning.glow.branches` | 0 | count | own: the glow lies on the main path (its particle cost) |
| `lightning.glow.bursts.interval`, `.lifetime`, `.segments`, `.reshape`, `.alpha.decay`, `.alpha.between` | 0.40, 0.40, 64, 0, 0.2, 0.25 | as the channel's rows | own: the channel's, so that the glow is born on the same schedule with the same `segments`, `jag` and `reshape` and so takes the same path (`eval.rs:1040-1045`) |
| `lightning.law.width_share` | 0.1 | ratio of the line's length `ℓ` | calc: "At every corner", the closed form of `fill_framed`: the largest round share that, with `glow_share`, keeps every default as drawn (the stream's 0.1 m at 1 m sits on it) and the worst of the box at 0.791 of the fill cap |
| `lightning.law.glow_share` | 0.3 | ratio of the line's length `ℓ` | calc: as `width_share` (the stream's glow, 0.3 m at 1 m, sits on it) |
| `lightning.law.sound_speed` | 343 | m/s | calc: J13-3a's rows, computed at 343 m/s: 10.3 km at 30 s is 343.3 m/s |
| `lightning.law.turn_of_jag` | 13 rows × 2 | deg | own: pinned by L5a, which simulates `displace` at 64 segments over seeds 0..1023 at `jag` 0 to 0.6 by 0.05, in 3D and in the plane, and takes the mean absolute angle between adjacent segments; `jag` is read from it by linear interpolation. The review's 400 seeds give 16° at `jag` 0.168 (3D) and 0.27 (plane), 38.8° and 28.2° at 0.6 |
| `lightning.channel.emissive`, `lightning.glow.size`, `lightning.glow.alpha`, `lightning.light.intensity`, `lightning.light.range` | pinned by L5b, within the bounds that keep every corner parsing: `emissive` ≤ 13.69, `glow.size` ≤ 5, `glow.alpha` ≤ 1 (an alpha curve's parse limit, `effect.rs:756`), `light.intensity` ≤ 136.9, `light.range` 0.1 .. 10 m | ratio; ratio of the channel's width; ratio; ratio; m | own: set by L5b against a picture check at the reference exposure (the screen's brightness depends on the game's exposure, LIGHT.md, and R8-C1's source L3 did not use the real power because it washes the image out), the pictures kept and looked at by a model that did not take them; each constant's source names that record. The bounds (c5.out): the brightness factor reaches 1.3 × 10⁶ / 7.12 × 10⁵ × 4 (`intensity`'s top) = 7.303, against `MAX_EMISSIVE` 100 and a light's intensity limit 1,000 (`effect.rs:1287`); width 1 × `size` 10 × the glow's ratio against `MAX_SIZE` 50; the range × `size` 10 against a light's 100 m (`effect.rs:1288`), and × `size` 0.1 against `froude`'s lower limit 0.01 m (`edit.rs:104`): 0.1 × 0.1 is 0.010000000000000002 in `f64`, and `edit::clamp` holds only a value below 0.01 or above 100 (`edit.rs:25-35`), so neither end is held (k6.out). Past a bound nothing refuses: `froude` (`edit.rs:104`, `:117`) and `edit::intensity` (`:185`, `:191`) hold the value with the note "… held at …" (`edit.rs:25-35`) and parse then accepts it, the silent repair the effectus decisions forbid, which no test reads today (review 4, finding 2). So L5a's corner and inside tests of these two entries assert that no such note appears, and a test asserts that each `_provisional` constant lies inside its bound. **L5a writes each `_provisional` constant at its bound** (review 5, finding 1): for `lightning` `emissive` 13.69, `glow.size` 5, `glow.alpha` 1, `light.intensity` 136.9, `light.range` 10 m; for `arc` (below) `emissive` 25, `glow.alpha` 1, `light.intensity` 250, `light.range` 10 m. At those values every corner stays unclamped (13.69 × 7.303 = 99.98 against 100, 136.9 × 7.303 = 999.8 against 1,000, 25 × 4 = 100 and 250 × 4 = 1,000 exactly, which `edit::clamp`, holding only a value above its top, does not hold; c7.out), so a seed that moves the composition, not a constant, is seen by the no-"held at" assertion alone (L5a) |

**What is owed.** Each number round 2 owed is pinned by the item that builds the entry (review
minor 8: pinned or owed, not both), or went with a deferral (`fine_reshape` with (i), the striking
distance with (iii), the path's length factor with (i), whose band measure alone read it). Since the
build list's split (review 3), the look constants of each entry (five for `lightning`, the table's
last row; four for `arc`, whose glow size is its `glow` argument) are the only numbers not pinned
when the entries are first composed: L5a, which needs them to compose, writes each as an `Owed` row with a `_provisional` constant at its bound
(the schema's rule for a number the composer needs now), and L5b pins each from its picture check
and removes the row and the provisional name. Nothing else is owed.

**Measures** (closed form, before composing; given at `size` 1, drawn as the composer draws).

| Measure | Unit | Formula | At the defaults (`lightning_shot`) | Drawn | Source |
|---|---|---|---|---|---|
| `jag` | ratio | `turn` through `turn_of_jag` | about 0.168 | = given | own (L5a's simulation) |
| `channel_m` | m | with `from_height` above 0: `from_height / cos λ`, a `Range` over λ in [0, `lean`]; with 0: `reach` | 30 .. 31.93 (10) | = given (`size` scales no length); `outside`: with a target and no rise the length is the distance to the target, the world's | own (the ends' geometry) |
| `width_drawn` | m | given `width × size`; drawn `min(given, ℓ × width_share)`, `ℓ` as under "The drawn width" | 0.1 (0.02) | as composed; `outside`: "held by the line's length, ℓ × 0.1" when the hold acts (the given value strictly greater than `ℓ × 0.1`, in `f64`), and nothing when it does not | calc: "At every corner" |
| `glow_drawn` | m | given `lightning.glow.size × width_drawn`; drawn `min(given, ℓ × glow_share)` | `lightning.glow.size` × 0.1 (× 0.02) | as composed; `outside`: "held by the line's length, ℓ × 0.3" when the hold acts (strictly greater than `ℓ × 0.3`, in `f64`), and nothing when it does not | calc: "At every corner" |
| `power_w` | W | `power × channel_m` | 2.14 × 10⁷ .. 2.27 × 10⁷ (7.12 × 10⁶) | = given; `outside`: with a target and no rise it is `power` × the distance to the target, the world's, as `channel_m`'s | calc: R8-C1/C1-4 |
| `flash_s` | s | `strikes × 0.40` | 0.80 (0.40) | = given; `outside`: the timing is held at any `size` | calc: R8-C5/C5-5 |
| `flashes` | count | `strikes` | 2 (1) | = given | |
| `colour` | colour | J12-2 at `temperature`, 1/T between rows | `#A2BBFF` | the order of "A colour given", said in `outside` | calc: J12-2 |
| `flash_class` | class of `small`, `general`, `red` | `red` when the drawn `core` has R/(R+G+B) ≥ 0.8; else `general` when `light` is on with a range of at least 0.434 m (its area at the reference view, capped at the view by `flash.rs`'s `light_of`, is then 2.775% of it or more), or when the line's area at the reference diagonal, `width_drawn` × 207.85 × 1,468.6 px, is 2.775% of the view or more (a width of 0.0838 m); else `small` | `general` (`general`) | as drawn | calc: R8-C5/C5-2 ("Note 3", its first condition; the second, a chromaticity difference over 0.2, is not asked, which is stricter), R8-C5/C5-2 "Note 1" and its second condition, 25%: 0.25 × 341 × 256 / (1024 × 768) = 0.027751; R8-C5/C5-4: G176's 21,824 of 786,432 px², the same share |
| `thunder_delay(d)` | `At`: d in m, value in s | `d / 343`, d the listener's distance to the line's nearest point; points d = 100, 343, 1,000, 3,000, 10,000 m (own: J13-3a's span) | 0.292, 1.0, 2.915, 8.746, 29.155 | = given | calc: J13-3a |
| `rumble(D)` | `At`: D in m, value in s | `(√(D² + ℓ²) − D) / 343`, ℓ = `channel_m`'s least, heard from D at right angles to the line through end B: how long its sound takes to arrive whole; points D = 0, 10, 100, 1,000 m (own) | 0.0875, 0.0630, 0.0128, 0.0013 (0.0292, 0.0121, 0.0015, 0.0002) | = given | calc: J13-3a's speed; J13-3's cause |

`flash_class` at the library's own colours is never `red`: over `temperature`'s range the channel's
R/(R+G+B) is at most 0.287 linear (at 8,589 K, `#DBE3FF`, calc3.out). A caller's or a palette's red
makes it `red`, and the caller's measured check judges that composition. The governor is given the
class as drawn, never a promise.

**What the hold and L3a change in this entry's figures** (review 5, finding 8; `r5.out`, `r5c.out`,
c7.out). `flash_class` reads the drawn width, so it changes with `reach`: at `width` 0.1, `light`
off and no rise, the class is `small` below `reach` 0.838 m (the drawn width `0.1 × reach` is then
under the threshold's 0.0838 m). The default `lightning`'s fill at 8 m
(`every_entry_and_alias_as_named_passes_vfx_check_at_8_m`, cap 1.0) goes from 0.557 to 0.956 at
L5b's bounds (`lightning.glow.size` 5, `glow.alpha` 1) once L3a's area readers read the 31.93 m
line in place of `length` 10: the test passes, 4.4% under the cap, and L5b's batch reports the figure with
the pinned values. And the default's `reach()`, 68.7 m (86.0 m with L3b's children), draws
`vfx_check`'s `reach` warning (25 m) at the default.

### `arc` (a held line): the small arc and the casters' bolt

A discharge held between end A and end B until removed or for `duration`. Its strokes are
restrikes; between them its whole shape changes at the slots of S5. The same composer, its constants
under `arc.` where they differ.

| Argument | Unit | Nature | Default (source) | Range (`range_from`) | `means` |
|---|---|---|---|---|---|
| `reach` | m | look | 1 (own: an arc between two contacts) | 0.05 .. 30 (own) | |
| `temperature` | K | physical | 30,000 (calc: as `lightning`'s; the library files no arc's temperature, so a lightning channel's is taken) | 8,589 .. 30,000 (calc: as `lightning`'s) | `Filed { J13, J13-1, "Channel air temperature" }` |
| `turn` | deg | physical | 16 (`Filed { R8-C1, C1-3, "The 16 degree figure" }`, taken for a spark: no arc's is filed) | as `lightning`'s, narrowed the same | as `lightning`'s |
| `restrike` | s | look | 1.5 (own) | 1.0 .. 10 (calc: S5, `P + 0.08` ≥ 1 + 1/25 needs `P` ≥ 0.96, R8-C5/C5-2 and C5-6; 1.0 keeps 0.04 s over it) | |
| `width` | m | look | 0.003 (own) | 0.0005 .. 0.3 (own); drawn at most 0.1 of the line's length (`width_drawn`) | |
| `glow` | m | look | 0.05 (own: 10 px at 3 m) | 0 .. 0.3 (own); drawn at most 0.3 of the line's length (`glow_drawn`) | |
| `branches` | count | look | 0 (own: one channel between two contacts) | 0 .. 8 (limit) | |
| `branch_depth` | count | look | 1 (own) | 1 .. 2 (own) | |
| `scatter` | m | look | 0 (own) | 0 .. 5 (own: an arc lands near its contact) | |
| `duration` | s | look | none: held until removed | 0.1 .. 1,000 (limit: `⌈duration / restrike⌉` cycles within Scintilla's `MAX_CYCLES` 1,000, `effect.rs:18`, at every `restrike` from 1.0 s; the lead, 2026-12-10; the shared `DURATION`'s top, 3,600 s, `table.rs:195`, is not the `arc`'s) | |
| `size` | ratio | look | 1 (the shared `SIZE`) | 0.1 .. 10 (the shared `SIZE`) | none; its `about` for this entry as `lightning`'s (printed in the entry's `about`, L5a) |

`size` (the row above), `intensity`, `seed`, `light` and `plane`. **`duration` is the `arc`'s own
argument** (its row above, in the entry's own `args`; the lead, 2026-12-10, on review 4's finding
5), not the shared `DURATION` extended to beams: `args_of` pushes `DURATION` for a `loop` only
(`table.rs:217`) and keeps doing so, `build`'s `loop` branch (`compose.rs:406-410`) and
`edit::duration` (`edit.rs:196-204`, rate emitters only) are untouched, and the `arc`'s composer
reads its own `duration` and writes the strokes' burst's `cycles` as `⌈d / P⌉` itself. So `Args`
refuses 2,000 s with the range 0.1 .. 1,000 in its error, before anything is composed. An arc meant
to last longer than 1,000 s is spawned with no `duration` and removed by the game. Constants as `lightning`'s
under `arc.` (the glow's schedule rows included), except: the strokes' one burst is `{time 0, count 1,
cycles 0 or ⌈duration / restrike⌉, interval restrike}`, and `arc.channel.lifetime` is `restrike`
(arguments, not constants); `arc.channel.alpha.between` 0.5 (own: a held arc reads as steadily lit;
the fall from 1 to 0.5 is still one transition); `arc.law.decay` 0.08 s (own, `lightning`'s fall),
from which the alpha's key is written as the fraction `0.08 / P` of the stroke's life;
`arc.law.shape_gap` 0.55 s, the least time between two shapes, from which the field `reshape` is
written as the rate `⌊1000 n / P⌋ / 1000 − 0.001` a second with `n = max(1, ⌊P / 0.55⌋)` (calc: S5,
R8-C5/C5-6); `arc.glow.size` is `glow`; pinned by L5b as `lightning`'s: `arc.channel.emissive` (≤ 25:
`intensity`'s top 4 against `MAX_EMISSIVE` 100, with no `power`), `arc.glow.alpha`,
`arc.light.intensity` (≤ 250) and `arc.light.range` (0.1 .. 10 m), `arc.glow.alpha` ≤ 1;
`turn_of_jag`, `width_share` and `glow_share` are `lightning.law`'s, shared. `arc` has no `power` and no thunder: nothing filed gives an
arc's.

Measures: `jag`, `colour` and `flash_class` as `lightning`'s (at the defaults: about 0.168, `#A2BBFF`,
`general` with its light; `small` with `light` off, its line 916 px against 25,575); `width_drawn`
as `lightning`'s (0.003) and `glow_drawn` with given `glow × size` (0.05); `channel_m` =
`reach` (1 m; the same `outside`); `restrikes_per_s` = 1 / `restrike` (0.667); `shapes_per_s` = `n /
restrike` (1.333: `n` = 2 at 1.5 s).

### Safety

Written against the engine's checks as they are coded. The reference view (`flash.rs:46-49`): 3 m,
60°, 1280 × 720, 207.85 px a metre, the diagonal 1,468.6 px. A stroke and a new shape are counted as
`flash.rs` counts them (a transition is a change of the summed signal that turns, `changes`,
`flash.rs:277-313`; a new shape is a transition over the band the path sways in, `beam_shapes`,
`flash.rs:697-773`).

- **S1. The count.** A oneshot's strokes are at most 3 (`strikes`), their leading edges 0.40 s
  apart: any second holds at most three flashes (R8-C5/C5-2, whatever their area), and on the screen
  at any frame interval up to 40 ms they stay at least 0.36 s apart (BT.1702's spacing, R8-C5/C5-5).
  Not strokes on whole frames: which frames are presented is the display's timing, and an effect's
  time is the world's (F2). In `flash.rs`'s summed timeline, three strokes are six transitions within
  0.88 s: three flashes, the most it passes. Holds at every corner and every `size`, by construction.
- **S2. One flash a stroke, no flicker.** Over a stroke the channel's luminance (colour × alpha ×
  emissive), the glow's and the light's each have one maximum, at its birth, and are flat after
  `alpha.decay` until the stroke ends; the light has no `flicker` and no `duration` (refused beside
  `follows`, L3b). At a stroke's end the line steps to the next stroke's peak (that stroke's own rise)
  or, for the last, to nothing (the same fall continued, not a transition). So a stroke is two
  transitions, its rise and its fall, in the sum and in any one pixel. Held by the composer's
  curves at every corner.
- **S3. Shapes, as `beam_shapes` counts them today** (as coded, `beam_shapes_per_s`,
  `flash.rs:756-773`; a beam is refused at 7 shapes a second at any width, `flash.rs:974-978`).
  `lightning`: `reshape` 0, so a stroke is one shape; 3 strokes are 3 shapes, `⌊(3 + 1)/2⌋` = 2
  flashes (2 strokes: 1). `arc`: `1/P` births a second, each taking `⌈r P⌉ = n` shapes, so `n / P ≤ 1 /
  0.55 = 1.82` shapes a second and `⌊(2 + 1)/2⌋` = 1 flash, at every `restrike` (calc3.out: 1.0, 1.05,
  1.1, 1.2, 1.5, 1.7, 3.3 and 10 s each give 1).
- **S4.** Deferred with (i): no fine re-seed is drawn, so none is counted.
- **S5. A held line, every change counted together** (review finding 5). In any one second the
  `arc`'s restrikes' transitions, its new shapes and its light's changes are counted as one series.
  Over a period `P`: the restrike's rise at its birth and its fall `d` = 0.08 s later (2), then `n − 1`
  new shapes at the slots `k / r` (`k` = 1 to `n − 1`, `r` the written rate below; 1 each); the light
  follows the channel and has no change of its own (S2; the welding light's 2.8 Hz waver is not
  taken). With the exact rate `n / P` the slots would be `q = P / n` apart, the last a whole `q`
  before the next restrike, and `q` ≥ 0.55 s by the choice of `n`; the written rate is a little
  slower, so every slot comes a little late: the gaps between shapes grow, and the gap from the
  last shape to the next restrike shrinks below `q` (review 3, minor 9: 0.5398 s at `P` = 9.901,
  `n` = 18). With `n` = 1 the gaps are `d` and `P − d`. **The span of four successive transitions,
  swept** (the reviewer's sweep, `r3.py`, rerun with its output unchanged: `restrike` 1.000 to
  10.000 by 0.001 and 20,000 random `P`, in `f32`, the formula as written): **at least 1.0800 s**
  (`n` = 1, `P` = 1.0), and 1.0904 s with `n` ≥ 2 (`P` = 9.901). On the screen each is shown at most
  one frame late, 40 ms at 25 Hz: still at least 1.04 s (1.05 s with `n` ≥ 2). **So any one-second
  window holds at most three transitions: at most one flash in any second, and never the four a
  second that IRIS's extended failure sustains** (R8-C5/C5-6, over 5 s or any run), nor BT.1702's
  long run of flashing (C5-5); `beam_shapes` reads 1 flash at every value of the sweep. **Rounding**
  (the review's `P` = 1.05, 1.2, 1.7): the composer writes `reshape` as `⌊1000 n / P⌋ / 1000 −
  0.001`, so `r P ≤ n − 0.001 P` and `⌈r P⌉ = n` in `f32` (no extra shape just before a restrike, as
  `1.905 × 1.05 = 2.00025` gave in round 2): at all 9,001 values (calc3.out, r3.out). With `r = n /
  P` and no margin, 837 of those values take an extra shape (the seed L5a's test catches). At the defaults (1.5 s): `n` = 2, `q` = 0.75 s, `r` = 1.332, the least span 1.50 s.
  **The lead (2026-12-10, question 5):** these limits (restrike 1.0 to 10 s, new shapes at least
  0.55 s apart) stay until deferred text (i) is measured.
  `lightning` is not held: its strokes are S1, and a game that repeats it is S6's.
- **S6. Several at once: the governor's** (stage 1c; "Budgets and safety"). In the drawn frame, at
  the real camera, summed over every instance: (a) **light pulses**: at most three in any second,
  each past the third dimmed so that its change is under 0.1 of relative luminance (R8-C5/C5-2),
  because `flash.rs`'s `light_of` caps a light's area at the view, so every stroke's light counts over
  the whole view (two default `lightning`s 0.18 s apart rise at 0, 0.18, 0.40 and 0.58 s: four in a
  second, the review's case (c) of round 1); (b) **changing areas**: the new shapes and strokes of
  every line in view, summed **over the whole view**, as the effectus decisions keep the governor's
  sums (2026-11-28: stricter than the standard's 10° field, until the governor's own design reasons
  otherwise), against a threshold read **in the viewer's 10° field**, as R8-C5/C5-2 "Note 1" gives
  it: 341 × 256 px on 1024 × 768, which with C5-2's 25% the watch reads as 0.25 × 341 × 256 / (1024
  × 768) = 2.775% of the view (25,575 px at 1280 × 720, `vigil.rs:28-37`; G176's 21,824 px² there,
  R8-C5/C5-4, is the same share); never in the camera's degrees, which a narrow camera
  (a zoom) would shrink with no change to the viewer's eye (review finding 4); (c) **sustained**: the
  view never holds four or more transitions in every second of a five-second run (R8-C5/C5-6;
  C5-5's 5 s), a loop's restrikes dimmed first; (d) **repeated shots**: a gun's shots are instances,
  held by (a) to (c). What the governor's own threshold is (the watch's 2.775%, or half of it as
  `flash.rs` halves its own) is its design's.

**Which check governs.** The entry is held to both `flash.rs` (at `Effect::parse`: a refusal named
`photosensitive`) and the measured check, at the reference view, one instance; both must pass, so
the stricter governs. By S3 and S5 `flash.rs` reads these entries at 1 or 2 flashes, so the measured
check is the one that can fail; a corner it fails is refused at a spawn with its figure, or the
entry's range is narrowed (the effectus decisions, 2026-11-28). **Where the measured check runs**
(review minor 10): at the defaults, over eight seeds, in the ordinary suite (`tests.rs:754`); at
the corners **only in the ignored test beside it**, which L5a's batch runs; and at a spawn **library
defaults are exempt** (`effectus_compose.rs:446-450`), which is sound only because the defaults test
holds them.

**Which arguments are cornered** (the lead, 2026-12-10, on review 3's finding 5). `corners()` takes
every 2ⁿ combination of the numeric arguments, with `plane` off and on (`tests.rs:27-43`): 32,768 for
`lightning` and 8,192 for `arc` if every argument were taken, against about 1,900 for the whole table
today. So the corners are taken only over the arguments that enter a relation, a refusal or a count;
**every other argument is tested at its two ends alone, the rest at their defaults, with `plane` off
and on**; at most 2,048 corners an entry (c5.out).
- `lightning`, 10 cornered, 2¹⁰ × 2 = **2,048**: `size` (the width, the glow and the light's range
  against their limits; the drawn area); `intensity` and `power` (the brightness factor against
  `MAX_EMISSIVE` and a light's intensity limit; the measured luminance); `width` (the glow against
  `MAX_SIZE`; `flash_class`'s area threshold); `strikes` (the particle overlap; S1's count);
  `branches` and `branch_depth` (the particle count); `turn` (narrowed by `plane`); `from_height` and
  `reach` (the line's length, which the fill and the measured area read with the width). At their
  ends alone (16 compositions): `temperature` (it moves only the colour, never `red` over its range,
  and no limit or count reads it), `scatter` and `lean` (they move end B and end A within the box
  L3a adds to the bounds, and no limit or count reads them; `lean` also sets the hold's `ℓ`, and the
  fill's bound holds at every `ℓ`), `fade_top` (it only dims the top).
- `arc`, 10 cornered, **2,048**: `size`, `intensity`, `width` and `glow` (as above, `glow` against
  `MAX_SIZE` itself); `branches` and `branch_depth`; `turn`; `restrike` (S5's `n` and rate, the stroke's
  life against `MAX_LIFETIME`, the overlap); `duration` (the strokes' `cycles`, `⌈d / P⌉`, with
  `restrike`); `reach` (the length). At their ends alone (8): `temperature` and `scatter`.

**Where the list lives** (the lead, 2026-12-10, on review 4's finding 6): a `const` table in the
crate beside the entries, `entries/fulgur.rs`'s `pub(crate) const CORNERED: &[(&str, &[&str])]`
(an entry's name, then its cornered arguments' names), read by `tests.rs`'s `corners()`; an entry
with no row there is cornered over every numeric argument, as today, so no `Entry` literal gains a
field. A test asserts that every name in it is an argument of its entry (`args_of`; seed: a name
misspelt in the table, `branch_dept`). **Three arguments outside the cornered set are held at their worst ends inside
it**, not at their defaults, and are still tested at their two ends alone with the rest at their
defaults: `temperature` at 8,589 K (the brightest colour, relative luminance 0.772 against 0.504 at
30,000 K, r4.out, so the measured check's worst corner joins it with the widest, largest, most
intense composition), in both entries; `lean` at 0 (the line framed largest, and the shortest
`ℓ`, so the hold at its strictest); `fade_top` at 0 (nothing dimmed). `scatter`'s worst, 0, is
already its default. Held values are not corners' bits, so the counts stay 2,048 an entry.

The whole-table test grows by 4,096 corners and 24 compositions, about three times today's. The
measured check's corner test, ignored, takes the same corners; L5a's batch times one corner of it
and reports the time.

**At every corner** (round 1's finding 5; re-derived after review 3's finding 2). S1 and S2 hold by
construction; S3 by `reshape` 0 and the `arc`'s formula; S5 by `restrike`'s range and `n`'s formula,
with no clamp; `turn` takes its narrowed ends under `plane` (L1's `corners()`). Scintilla's limits,
each at its corner (c5.out): every length is the caller's at any `size` and within its own limit
(`reach` 100 and 30 against `MAX_EXTENT` 100; `from_height` 300, `scatter` 50 and 5, `lean` 45°,
`fade_top` 0.5 against L3a's parse limits); the widths at `size` 10 are 10 m and 10 × 5 m for
`lightning`, 3 m and 3 m for `arc`, against `MAX_SIZE` 50; the light's range 10 × 10 m against 100 m;
the brightness within the pinned bounds of the constants' table; no time is scaled, and `restrike`'s
10 s is a lifetime within `MAX_LIFETIME` 10; the particles are 1,280 against 1,500; an `arc`'s
strokes are `⌈duration / restrike⌉` cycles against `MAX_CYCLES` 1,000 (`effect.rs:18`, parsed at
`:615`): at `duration` 1,000 s and `restrike` 1.0 s, `⌈1000 / 1.0⌉` = 1,000 cycles, ending at 999 ×
1.0 + 1.0 = 1,000 s; at 1,000 s and 10 s, `⌈1000 / 10⌉` = 100 cycles, ending at 99 × 10 + 10 = 1,000 s;
and at most 1,000 over `restrike` 1.000 to 10.000 by 0.001 in `f32` (c5.out). **The fill**, in
closed form below (round 4 found it over the cap at corners and inside the box; review 4, finding 1).
The measured check is judged by its ignored corner test. Of the relations computed here, with the
drawn width held, **none refuses a corner of its own box** (k6.out). **The 8 m check, as it is**
(review 5, check 1): `vfx_check`'s overdraw at its fixed 8 m (an error severity) reads 1.9 to 2,571
screens at the long-reach corners, whose own view frames the line from much farther; nothing
refuses them there, since at a spawn the engine turns that error into an "accepted and drawn, but"
note only (`effectus_compose.rs:494-503`), and `holds` does not assert it.

**The fill in closed form** (review 4, finding 1; the code's formulas, each from its line; k6.py
evaluates them, k6.out its output, not a run of the engine). Write `W` and `G` for the channel's
and the glow's drawn widths, `ℓ` for the line's length as the area readers read it (L3a's `L`;
the hold's `ℓ` is at most it, "The drawn width", so the drawn widths are at most the shares of it), `B` for
`branches`, `o` for the bursts' overlap and `a_g` for the glow's alpha peak.

- `fill_framed = Σ fill_area(1) × ppm(d)² / (1280 × 720)` over the two emitters
  (`compose.rs:776-781`), `ppm(d) = 720 / (2 d tan 25°)` (`check.rs:83-86`, `Limits::default`'s 50°
  and 720 lines, `check.rs:35-40`), `d = max(2.5 R, 8)` (`view_distance`, `compose.rs:766-768`),
  `R` the larger emitter's `reach()`.
- `fill_area(1) = o × per_birth × max_area`, the beam emitters having no rate (`effect.rs:1078-1092`);
  `o = min(lifetime / interval, cycles) + 1`, or 1 when `cycles` is 1: 2 for `strikes` 2 and 3 (0.40
  / 0.40 = 1 in `f32`) and for an `arc` with `cycles` 0 or above 1 (`P / P`), 1 for `strikes` 1 or
  an `arc` whose `duration` is at most one `restrike`.
- `max_area = W (W + ℓ / 64) × alpha's peak` (`quad_area`, `effect.rs:827-831`, the channel's size
  curve the constant `W`, `size_random` [1, 1], `max_area`, `:1062-1076`), alpha's peak ≤ 1
  (`effect.rs:756`); the glow's is `G (G + ℓ / 64) × a_g`.
- `per_birth = 64 + 32 B` at depth 1 and `64 + 64 B` at depth 2 (`Beam::particles`, `effect.rs:175`;
  L3b's `64 + B × 32 + B × 2 × 16`); the glow's 64.
- `R ≥ ℓ (1 + 0.3 B + 1/64) + 1.0607 W` and `R ≥ ℓ (1 + 1/64) + 1.0607 G` (`Emitter::reach`,
  `effect.rs:1011-1017`, on L3a's `ℓ`: `drawn_length`, `:187-189`, with `branch_length` 0.3; the
  sway `√2 × jag × ℓ`, at least 0; the half size `0.5 × √2 × MAX_SIZE_BOOST 1.5 = 1.0607` a metre of
  width, `budget.rs:8`; `ℓ / segments`; L3a's `scatter` and L3b's children only add).

With `W = w ℓ`, `G = g ℓ`: while `2.5 R ≤ 8` the view is 8 m and the fill is less than at `2.5 R`, and
beyond it `ℓ` cancels, so over every `ℓ`

    fill_framed ≤ c × o × (per_birth × w (w + 1/64) + 64 a_g g (g + 1/64))
                  / max(1 + 0.3 B + 1/64 + 1.0607 w, 1 + 1/64 + 1.0607 g)²

with `c = 720² / (4 × 2.5² × tan² 25° × 1280 × 720) = 0.103475`. At every `B` and depth it is
largest at the largest `w` and `g` (k6.py: a 101 × 101 grid over `w` 0 to 0.1 and `g` 0 to 0.3),
so its worst over the box is at the holds, `w = 0.1`, `g = 0.3`, `o` = 2, `a_g` = 1, `jag` 0 (`turn` 0, a corner), over `B` 0 to 8 and
both depths: **0.791 at `B` 0, depth 1** (`c × 2 × 64 × (0.1 × 0.115625 + 0.3 × 0.315625) / (1 +
1/64 + 0.3182)²`). `plane` does not enter it (no term reads it; it narrows only `turn`, whose least
`jag`, 0, is the worst). **The margin is a fifth of the cap** (0.791 against `fill_cap` 1.0): the
arithmetic needs none (it is the supremum over the box, and `f32`'s rounding is about 10⁻⁶ of it),
but a corner at the cap would pass or fail on that rounding, which "no pass by luck" forbids, and
the margin keeps the bound's own test (L5a) independent of the corner test. The shares are the
largest round shares with that margin that keep every default as drawn: without a glow share the
width's alone must be at most 1/16 of `ℓ` (0.784; 1/12 gives 1.226), since `lightning`'s glow may
be 5 times its width, and the `arc`'s glow, an argument, would be held by nothing;
`width_share` 0.1 with `glow_share` 0.3 gives 0.791, 0.2 and 0.2 give 0.758 but hold the stream's
default glow, 0.3 m at 1 m, to 0.2 m (k6.out).

**The review's cases, the code's formula before and after the hold** (k6.out; strikes 2, the glow's
ratio over 0 to 5 and its alpha 0 and 1, `jag` at the corner's 0.6 and at 0, the larger shown):

| Case | Before (screens) | After | Drawn width, glow |
|---|---|---|---|
| `lightning`, `reach` 0.1, `from_height` 0, `width` 1, `size` 1, 8 branches, depth 2 | 22.54 | 0.003 | 1 m → 0.01 m; up to 5 m → 0.03 m |
| the same at `size` 10 | 110.52 | 0.003 | 10 m → 0.01 m; up to 50 m → 0.03 m |
| `lightning`, `reach` 0.1, `width` 0.1, `size` 10 | 22.54 | 0.003 | 1 m → 0.01 m |
| `arc`, `reach` 0.05, `width` 0.3, `glow` 0 to 0.3, `size` 1, 8 branches, depth 2 | 1.17 | 0.001 | 0.3 m → 0.005 m; 0.3 m → 0.015 m |
| the same at `size` 10 | 106.07 | 0.001 | 3 m → 0.005 m; 3 m → 0.015 m |
| `lightning_stream` at `size` 10, `reach` 1 | 9.85 | 0.182 | 1 m → 0.1 m; 3 m → 0.3 m |

(The review's own figures, at `jag` 0.6 alone: 21.8, 108.8, 1.17, 103.4 and 8.83; k6.out gives the
same at 0.6.) **Over the whole box after the hold** (k6.out): every combination of the ends of
`size`, `width`, `strikes`, `branches`, `branch_depth`, `jag`, `reach`, `from_height`, `lean`,
`scatter`, the glow's ratio and alpha (4,096 for `lightning`) gives at most 0.791, and the `arc`'s
1,024 at most 0.243: **the `arc`'s worst, the bound's 0.791, lies only inside its box**, at `size`
10 with `reach` about 2.4 to 10 m, where both holds act and the view is past 8 m (for example
`reach` 5, `size` 10, `width` 0.3, `glow` 0.3, `branches` 0, depth 1, `turn` 0, no `duration`:
0.7910 at the glow's alpha 1, 0.4385 at 0.5; r5c.out, c7.out), which the corners' `reach`, 0.05 and
30, miss, so L5a meets it with a composed case of its own; 200,000 draws inside each box at most 0.596 and 0.647, none over the cap
(before the hold, 176 of those `lightning` combinations and 140 of the `arc`'s were over it, and
2.8% of the `arc`'s inside draws; the review's draws, with the overlap always 2 and the glow's alpha
always 1, 6.8%). **The tests that failed before:** `every_entry_holds_inside_its_box`
(`tests.rs:158`: 32 draws an entry, each `arc` draw failing with a chance of about 0.068, so the
test fails with a chance of about 0.9) and `every_entry_holds_at_its_defaults_and_every_corner`
(`tests.rs:128`). **Seed: the hold removed** (`width_drawn` = `width × size`): certain to fail
the corner test (the `arc` at `reach` 0.05, `size` 10, `width` 0.3 is 106 screens); the inside
test's 32 draws are fixed (`Rng::named(7, name)`), so whether they catch it cannot be told by
reading, and L5a's coder runs the seed against that test and reports whether it fails (review 5,
finding 7). L5a's own
test of the bound evaluates the closed form over `B` 0 to 8, both depths and `o` 1 and 2 at the
shares and asserts at most 0.8 (seed: `glow_share` 0.5: 1.557).

### Not shown before the governor, enforced (L2)

**`lightning` and `arc` are refused until the flash governor (stage 1c) exists, by every public
path, and still answer their numbers.** An `Entry` gains `flashes_by_design: bool` (true for these two,
and so for their aliases and for a project file `from` either); the crate gains `pub const GOVERNOR:
bool = false` and the named predicate `pub fn refused_until_governor(e: &Entry) -> bool`
(`e.flashes_by_design && !GOVERNOR`). Every `Entry` literal gains the field (false):
`entries/{blood,explosion,fire,legacy,smoke,sparks}.rs` and `src/tests/old_explosion.rs`. Where:

- **`specula-effectus`:** `compose` and `compose_unrepaired` (`compose.rs:293`, `:308`, both public)
  answer `ComposeError { code: "governor_missing", field: "effect", message }`, the message naming
  the entry or alias as given, stage 1c, and "it flashes by design; it is not drawn before the
  flash governor holds the frame" (the code is in `code` only, so `Display` shows it once; review
  `rev-fxl2/1`, finding 4); `Entry::flashes_by_design` is private to the crate, read through a
  getter, so no caller outside can clear the flag on a copy (finding 1); a crate-private `compose_unguarded` composes without the check. **The public
  `cost()`** (`compose.rs:835`, `compose` then `Cost::of`) is therefore refused for a flagged entry
  too, with the same error; the entry's cost is answered only through `describe`.
  `catalogue::describe` (`catalogue.rs:135-136`, `effectus_get`) composes through
  `compose_unguarded` for the `cost` and answers the entry's numbers (arguments, sources, measures,
  cost, the paste, which it says is refused until stage 1c) as for any entry; for a flagged entry it
  **never hands back the composed effect, decal or sound, `full` included**: in their place,
  with `full` (the only answer that carries them), `"composed": "governor_missing"`; a test holds
  the flagged answer's exact keys; and its answer carries the key **`refused`**, holding the
  sentence, **with and without `full`** (review 4, finding 10), so an agent that asks for the short
  answer reads the refusal too. A project file `from` a flagged entry composes
  through `compose` (`project.rs:175`) and is refused by it.
- **The engine** (coded and tested in L5a, where the first flagged names are: nothing ships
  untested across a merge): `effectus::check` (`effectus.rs:406`, a write's check of names and
  ranges, which never composes) refuses a flagged name, alias or project file with the code
  `governor_missing` by calling `refused_until_governor` (never by reading `flashes_by_design`
  alone, so that `GOVERNOR` true lifts the refusal here as everywhere), so an agent's and a module's
  writes are refused alike, at the write, whenever it runs (F2); `compose_now`
  (`effectus_compose.rs:49` and `:59`) keeps `governor_missing` as its own code instead of folding
  it into `invalid_effect_args`; `effectus_get`'s `flash_measured` (`entry_flash`,
  `effectus_compose.rs:338-345`) composes through `compose_stored` and so answers `ok: null`,
  `measured: false`, with the refusal's sentence as its `why`.
- **Tests:** `tests.rs`'s own import (`tests.rs:5`) takes `compose_unguarded as compose`, one line, so
  every whole-table test still composes the flagged entries at every corner; the test crate
  `tests/sound.rs` is left as it is: neither flagged entry has a sound part, so a filter there could
  fail no test (review 4, finding 10); it comes with the sound's own text (W6), which tests
  `lightning`'s sound inside the crate through `compose_unguarded`; `effectus.rs:801` spawns every entry
  but a flagged one and asserts each flagged one is refused `governor_missing`;
  `effectus_tools.rs:187-191` keeps "no error", `cost` and `world_spawn` for every entry and adds,
  for a flagged one, that `full` holds no `effect` and says `governor_missing`.

`GOVERNOR` is set true only by a change that, with the governor (stage 1c) in place, also builds
deferral (iv)'s drawn width following the live length (the
lead, 2026-12-10, on review 5's check 2: a caller who widens the line and sets a long `reach` gets
1.5 to 96 screens of overdraw whenever the target is nearer than `reach`, where the defaults stay
at 0.17 to 0.59; "With a target"). A raw Scintilla effect with a
beam is not the library's and is not refused: only the governor can guard what is drawn (effectus
decisions, 2026-11-25). **What L2 tests:** no flagged name is in the table until L5a, so L2 is the
crate half alone, held by a flagged test entry in `tests.rs` (a `static Entry`, `fire`'s fields with
`flashes_by_design` true: `Entry::make` is `pub(crate)`, so only the crate can build one); the engine
half (`check`, `compose_now`, `entry_flash`'s answer, the two engine tests) moved into L5a (the lead,
2026-12-10, on review 3's finding 8), where its tests run against the real names.

### Deferred, each to a text of its own

- **(i) "Lightning's fine re-seed".** What it must settle: re-seeding only the finest `m` levels of a
  line between its strokes, with branches rooted on coarse points; the term `flash.rs`'s
  `beam_shapes` would need so that such a re-seed is not a new shape when its band is under the
  significant change; that term's field, read in the viewer's field as S6 reads it; `k` lines in one
  field; and the path's length factor (`len_of_jag`) its band uses. **What the review found**
  (finding 1): in 3D `displace` moves a midpoint along two axes (`eval.rs:1003-1006`), so its move on
  the screen is up to √2 × `jag` × the segment (`sway_per_m`, `effect.rs:179-183`, already says √2):
  at the defaults (64 segments, `jag` 0.168, `m` = 1, at the reference diagonal) `A₁` = 1,961 against
  1,800, counted; the largest `jag` left uncounted is 0.154 (about 14.7°, under the default 16°); in
  the plane variant 16° is `jag` 0.27 and `A₁` = 2,231, counted (passing only below about 13°). So at
  the defaults the fine re-seed would be clamped to S3's rate in both variants: the term buys nothing
  until the measured check says otherwise, and the text is written only with that measurement.
- **(ii) "Two bolts that meet".** What it must settle: an emitter placed at the meeting point M (the
  knot and the sparks thrown from it); what a line drawn in halves is when `vfx.meet` is absent; the
  halves' path seeds (a seed is the schedule's, never the emitter's, `eval.rs:1040-1045`, so the
  halves share a path unless the half is hashed in); the count of two lines' new shapes near M, which
  `beam_shapes` cannot see since it judges each emitter alone (`flash.rs:587-589`) and `meet` is not
  composed, so a clamp for duels must hold for every `arc` and `lightning_stream`; `meet` at 0 or 1;
  three casters (finding 6). Until then: two `lightning_stream`s, each with `to` a point the game
  writes, held together by S6.
- **(iii) "Where a strike attaches".** What it must settle: research request **R-fulgur-1** (the
  strokes of a flash; the striking distance against the peak current, which the lead recalls in the
  form `r = 10 · I^0.65` m with I in kA, not filed; the share of flashes with several ground
  contacts; and a channel's inclination from the vertical, which would source `lean`), each from an
  open source; then `attach`, the end at the first thing the leader would meet, a physics query once
  a flash at the tick it starts (F2), bounded, off the engine thread when it walks (rule 15).
  **R-fulgur-1 is to be sent** (the lead, 2026-12-10, question 6), with the channel's inclination
  and a two-word label for R8-C1/C1-4's wattage added to it. **What
  the review found** (minor 7): J13-1's row is "Where it attaches", and its 90 m is one typical
  height, not a bound.
- **(iv) "An end at a named node".** To be written soon: a caster's hand is the owner's own case.
  **It blocks showing either entry to a person:** L2's refusal stands until both the flash
  governor and this text's drawn width following the live length exist (the lead, 2026-12-10, on
  review 5's check 2; the figures are under "With a target").
  What it must settle: which pose an end reads (the animation player keeps each bone's model-space
  transform every update, `specula-anim` `play.rs:1263`; the ragdoll reads world bone poses,
  `crates/specula/src/physics/ragdoll.rs:962-965`; the nerve's nodes, NERVUS.md, `vinculum`), read
  in world space at every evaluation, deterministically, on which thread; and what is drawn when the
  bone or the skeleton is gone (as a target that is gone: the beams dropped); and **the drawn
  width follows the live length, by the same shares** (`width_share`, `glow_share`), at drawing,
  wherever the true line is shorter than `reach`: a target nearer than `reach` at the spawn, or two
  followed ends coming together during the line's life (the hold by the line's length, "The drawn
  width", is by `ℓ` at composing, `reach` or a risen line's `from_height / cos(lean)`; the lead, 2026-12-10, on review 4's finding 1); and what a
  target beyond `reach` does (today it is drawn to the target, `reach` being only the length the
  hold and the bounds assume).
  **What the review found** (minor 16): the poses are there; nothing anchors an effect to them yet, so the deferral is a
  choice.
- **(v) "A line's width on the screen".** What it must settle: a floor on a beam's drawn width in
  `particle.vert` (and its `.spv`, compiled by hand), so that a line under a pixel does not break into
  dots (a 0.1 m line is 2.1 px at 30 m, 1.0 px at 62 m and 0.2 px at 300 m at the reference
  projection: round 2's figures); its value (round 2 proposed 1.5 px at 720 lines, own); `flash.rs`
  and `pictura` taking the larger of the width and the floor; the window check.

**Also left out** (not deferrals of this text): the **scorch** (a decal is placed at its entity,
`component.rs:302`, so a mark at end B needs a decal placed elsewhere: a later item); the
**thunder's sound** (W6, the next section's build list), with the alias `thunder` (gone until then:
an entry with no thunder is not named for it; review 3, minor 16), `sound` and `volume`, which
arrive with it; the **`strike` behaviour** (stage 10), with `current`, its only reader, whose rows are
written now so that the stage takes them as they stand: default 30 kA (`Filed { J13, J13-1, "Peak
current, average negative flash" }`), range 5 .. 120 kA (calc: J13-1 "Peak current, typical"'s 5,000
A and "Peak current, average negative flash"'s 120 kA; the first row's 100,000 A tower strike lies
inside, its "over 200,000 A reported" is a report of an extreme), `means` the same filed row.

### The build list

One coder an item, in the order L1, L2, L3a, L3b, L5a, L5b (review 3's split, the lead's decision of
2026-12-10: round 3's L3 is L3a and L3b, its L5 is L5a and L5b). L4 and L6 of round 2 went with (i)
and (v), L8 with (iii); L7 is stage 1c, the governor, in "Budgets and safety". The names are kept so
that the reviews' references still find them. "Before the merge" means coded on this branch before
the effects lane is merged with the working line.

**What each item waits for**, one line an item:

- **L1:** the schema's A and D.
- **L2:** nothing.
- **L3a:** the effects lane's review findings closed (they touch `effect.rs`, `eval.rs`, `pictura.rs`).
- **L3b:** L3a.
- **L5a:** L1, L2, L3a and L3b; the schema's B (`Constant`, `Entry.constants`, `Owed`) and C (`Measure`, `MeasureValue::Num`, `Entry.measures`), which build those pieces (the schema's build list, opening paragraph; question 1).
- **L5b:** L5a.

| Item | Files | Tests, each with a seed that fails it | Before the merge |
|---|---|---|---|
| **L1. The schema's parts lightning needs** | `specula-effectus/src/table.rs` (`Narrowed`, `Arg.narrowed`; the measure's enum, which the schema's part 1 writes `Value` and the code names **`MeasureValue`**, since `args::Value` is public already, `args.rs:12`, re-exported at `lib.rs:35`: its kinds `At` with `param_unit`, `Class` and `Colour`, each with its `to_json` in `table.rs`; no answer prints them until the schema's item C adds the measure line to `catalogue.rs`, so L1's tests call `to_json` directly), `args.rs` (`Args::set` refuses a value outside a narrowed range naming the choice, whichever of the pair is set last: setting the argument checks it against the choice as it stands, and turning the choice on checks the argument as it stands; a call that sets several values, `Args::parse` and the project's override loops `project.rs:119-122` (`check_args`) and `:170-173`, sets them all and then judges the narrowing once, so the order of an object's keys never decides), `tests.rs` (a test entry with a narrowed argument, a `static Entry` as L2's, since no table entry has one until L5a; `corners()` sets a narrowed argument to its narrowed ends when the choice is on; `inside()` keeps the catalogue's draw order and applies the booleans first, drawing a narrowed argument inside its narrowed range when its choice is on (as built: so no entry without a narrowing draws anything else, and every existing entry's samples are unchanged: the review's dump of defaults, descriptions, hashes, corners, draws and flips, 2,862 lines, was byte-identical before and after); the boolean flips of the corner test, `tests.rs:145-150`, and `no_repair_over` move a narrowed argument to its narrowed end when they turn its choice on). **As built and fixed after its review** (`C:/lv/lanes/rev-fxl1/1/REPORT.md`; its fix round reviewed (`rev-fxnum/4`): holds after one named fix, made in the text, 1(g)): `to_json(unit)` returns a `Result` and refuses an unchecked value and a unit 1(i) does not allow the kind (1(c), "As built"); `check()` also refuses what 1(c)'s "As built" lists beyond the text (an empty parameter, a parameter unit that is not physical, a word named twice, parameters that do not strictly increase); a narrowing's refusal is `out_of_narrowed_range` with `narrowed_by` (1(g)); the test entry has a second narrowing at `when: false` (`height` inside 0.5..2 while `carried` is off), and the tests' checks read every narrowing's `source` (`declaration_faults`) and refuse a whole-number argument's narrowed ends that are not whole (`narrowing_faults`) | on the test entry: a value in the static range and outside the narrowed one is refused naming `plane`, set before or after `plane` (seeds: compare with the static range; the check in the argument's own `set` only, so `plane` set last passes); an override that turns `plane` on and brings the argument inside the narrowed range, over a base at its static top, is accepted in both key orders, and one that ends outside is refused in both (seed: the loops judging each `set` as it comes: one order refused); `corners()` gives the narrowed ends with `plane` on (seed: the static ends: the corner test panics on the refusal); `inside()` and the flips compose every draw (seed: today's `inside()`, whose `unwrap` at `tests.rs:62` panics); `At`'s `to_json` gives each point with both units and `At` refuses a 9th (seed: 9 accepted); `Class` refuses a word outside its list (seed: no check); `Colour` gives `#rrggbb` (seed: a byte off). **The fix round's** (review 1's seeds, each now failing a test): the whole refusal held, its message and `allowed` (seeds: the two ranges swapped in the message; `allowed` naming the static range); a refused `set` of a key given 0.4 and a refused `set_all` whose third key fails its static range each leave the arguments as they were (seeds: the key reset to its default; `set_all` returning before it puts them back); both narrowings judged, `when: false` included (seeds: only the first narrowed argument judged; a `when: false` narrowing never judged); a non-finite parameter and a non-finite later point refused (seeds: the parameter not checked; the first point alone checked); each new refusal of `check` and `to_json` (seed: each removed); a narrowing's unresolvable or empty source and a count narrowed to 1.5 refused by the tests' checks (seeds: the narrowing's source not read; the whole-ends clause removed); the code `out_of_narrowed_range` through `Args` and a project's override (seed: `out_of_range`) | yes; built (`06be23a4`), reviewed (`C:/lv/lanes/rev-fxl1/1/REPORT.md`: merge after fixes), fixed; the fix round not re-reviewed |
| **L2. Not shown before the governor: the crate** | `specula-effectus/src/table.rs` (`flashes_by_design`), every `Entry` literal (`entries/{blood,explosion,fire,legacy,smoke,sparks}.rs`, `src/tests/old_explosion.rs`), `compose.rs` (the check in `compose` and `compose_unrepaired`; `compose_unguarded`; `cost()`, `:835`, refused through `compose`), `lib.rs` (`GOVERNOR`, `refused_until_governor`), `catalogue.rs` (`describe`, the key `refused`), `tests.rs` (its import, the test entry); not `tests/sound.rs` (its filter waits for W6, review 4, finding 10). The engine half is L5a's | on the test entry: `compose` and `compose_unrepaired` answer `governor_missing` (seeds: the check removed from each, one at a time); `cost()` answers it (seed: `cost()` through `compose_unguarded`); `describe` with `full` holds no `effect`, says `governor_missing` and still has `cost` (seed: `describe` pushes the effect for every entry); `describe` with and without `full` carries `refused` holding the sentence (seed: `refused` written only with `full`); `refused_until_governor` is true for the test entry and false for every table entry (seed: `GOVERNOR` true); the whole-table tests compose every corner (seed: `tests.rs` imports the public `compose`, and the test entry's corner test fails) | yes |
| **L3a. The ends** | `specula-scintilla/src/effect.rs` (`Beam::rise` 0 .. 300 m, `scatter` 0 .. 50 m, `lean` 0 .. 45°, `fade_from` 0 .. 0.5, each parsed with its limit and written by `to_json`; `Emitter::reach()`, `:1011-1017`, applies today's length terms to `L = max(length, rise / cos(lean))` and adds `scatter`: `drawn_length(L) + sway_per_m × L + half + L / segments + scatter`, with `drawn_length(L) = L (1 + branches × branch_length)` (`:187-189`), `sway_per_m = √2 × jag` (`:181-183`) and `half` the half size (`:1013`); `Emitter::mean_area` and `max_area` (`:1041-1043`, `:1062-1076`) pass `L` to `quad_area` where they pass `b.length`, so `fill_area` reads the same `L`: review 4, finding 3), `eval.rs` (`beam_ends` with the end offset, `lean` and `scatter`, drawn from the stroke's path seed in the streams `END_LEAN` and `END_SCATTER`; a line of length 0 and `scatter`'s axis fall back to the holder's +Y as `:1077` does; `bounds`, `:1193-1204`: its length terms, `grow` at `:1198`, read `L = max(len, rise / cos(lean))`, `len` the distance between the unmoved ends, and it grows by `rise × tan(lean)` and `scatter` besides, with or without a target, since `beam_ends` has no stroke seed and cannot know a stroke's lean or scatter), `pictura.rs` (the beam view, `:783-791`, frames a line with a rise **on the line's two ends plus `grow`** (the target branch of `bounds`, `eval.rs:1193-1204`), both ends in view, where today it puts the target at the top right; not on `eval::bounds` whole, which always holds a sphere of radius `reach()` about the holder, `eval.rs:1184-1191`, and would frame the line too small: review 5, finding 6; `emitter_rect`, `:1165-1185`, reads the grown reach); the readers of the extent, which take it unchanged and are named so that the review finds them: the engine's culling and its `cull_px` size cull (`crates/specula/src/vfx.rs:2352-2356`), `Cost::view_m` (`specula-effectus/src/compose.rs:773-774`); and the fill estimate (`fill_area` through `mean_area` and `max_area`, which now read `L`, above); VFX.md "Beams" | each new field accepted at its limit and refused one past it (seeds: each limit moved, one at a time); every older effect evaluates bit for bit (`the_built_in_effects_evaluate_exactly_as_before`, `eval.rs:1290`; seed: `rise` 0 read as a rise of `length`); with `rise` above 0 and a target, end B is the target to the bit with `scatter` 0 and end A lies `rise` to `rise / cos lean` from it over 1,000 seeds (seed: end A the holder, as today); with `rise` above 0 and none, end B is the holder (seed: `length` along the direction); with `rise` 0 and none, end B is `length` along the direction (seed: the holder: a line of length 0); a target at the holder with no rise draws along the holder's +Y, `scatter` included (seed: `scatter`'s axis from the zero vector: ends not finite); `scatter` 0 leaves the target to the bit (seed: the radius floored at 0.01 m); over 4,096 seeds the disc's mean square is `R²/2` and the segment's `R²/3`, each within 5% (the mean's spread is 0.9% and 1.4%: calc3.out) and every end within `R` (seeds: `r = R u`, 33% low; the disc's law in the plane, 50% high); lean's `φ` and scatter's `φ` differ (seed: both drawn from `END_SCATTER`); `lean` 20 never moves end A more than `rise × tan 20°` (seed: `tan` of the degrees as radians, 2.24 against 0.364); every evaluated particle lies inside `bounds` over 1,000 seeds, with and without a target, at `rise` 30, `lean` 45 and `scatter` 5 (seed: `bounds` without the rise term); **at the risen corner** (review 4, finding 3), `reach` 0.1, `rise` 300, `lean` 0 and 45, `branches` 8, `jag` 0.6 (and L3b's depth 2 when L3b lands), over 1,000 seeds, every evaluated particle lies inside `bounds`, with and without a target, and **without a target** also within `reach()` of the holder (with a target and a rise the line stands at the target, end A above it, so nearness to the holder is no property of the design: review 5, finding 5): `reach()` is then `(1 + 8 × 0.3 + √2 × 0.6 + 1/64) L` = 4.2642 `L` plus the half width, 1,279.2 m at `lean` 0 (`L` 300 m) and 1,809.1 m at 45° (`L` 424.26 m), which leaves 3.2642 `L` (979.2 m and 1,384.9 m) over the line's own length, the code's bound counting every metre drawn rather than the line's geometry; and `fill_area` reads `L` (seed for all three: the length terms on `b.length`: `reach()` 0.43 m plus the half width at that case, so every particle past it fails, and `quad_area` reads 0.1/64 m where the segments are 300/64 m and more); pictura measures a risen line's pixels, in a view framed on the box of its two ends grown by `grow` (seeds: the old top-right framing, which draws it above the view; the line framed on `eval::bounds` whole, where it is about 12% of the frame at the risen corner, 9% with L3b's children, and 19% at the default, and the measured flash area is read about five times too small: the framing assertion fails) | no |
| **L3b. Branches of branches, the fade, the followed light** | `specula-scintilla/src/effect.rs` (`Beam::branch_depth`, `branch_children`; `Light::follows`, an emitter's name, refused beside `flicker` or `duration`; parsing and `to_json`), `eval.rs` (branches of branches; the fade from end A to `fade_from`; the followed light's level and place), `flash.rs` (the followed light's timeline from its emitter's trains; `Beam::particles` and `drawn_length` with children), `crates/specula/src/vfx.rs` (`light_level` and the light's place, `:1218`, `:2576-2581`, for a followed light), VFX.md "Beams" | the fade is 0 at end A and full at `fade_from` (seed: fading from end B); `particles()` is `64 + B × 32 + B × c × 16` at depth 2 and equals the evaluated count (seed: children not counted); a followed light's level equals its emitter's alpha at the newest stroke's age and its place is end B (seed: the light at the holder), and `flash.rs` refuses an effect whose line is too faint to count and whose light follows four strokes 0.40 s apart, at 4 flashes (seed: `flash.rs` reading a followed light as steady: it passes) | no |
| **L5a. `lightning` and `arc`, with their tests** | `specula-effectus/src/entries/fulgur.rs` (new), `entries/mod.rs`, `fulgur.rs` also holds the drawn width (`width_drawn`, `glow_drawn`, `lightning.law.width_share` and `.glow_share`, each beam emitter's `size` written as the drawn width ÷ `size`), writes the `arc`'s strokes' `cycles` from its own `duration`, gives each entry's `about` the `size` sentence (printed by `effectus_get` and the catalogue, `catalogue.rs:82`, `:147`; review 4, finding 8) and holds `CORNERED`; `table.rs` (the rows, `flashes_by_design`; `:217` untouched, `duration` being the `arc`'s own argument, review 4, finding 5; `compose.rs:406-410` and `edit::duration` untouched too), `edit.rs` (`froude`: a beam emitter's times held, `lifetime`, the bursts' `time` and `interval`, `delay` and `duration`; its width and the light's range scaled as today), `tests.rs` (`corners()` over `CORNERED`, the others at their ends alone, `temperature`, `lean` and `fade_top` held at their worst ends in the cornered set; the no-"held at" assertion in these two entries' corner and inside tests), the doc table's rows (its ignored test writes them), `catalogue.rs` (an argument's line in `effectus_get` and `effectus_list` gains its narrowed range after its static one, 1(e)'s `(lo..hi; lo2..hi2 when plane)`: no row owned it before; L1 review, finding 7), the unsourced list's row for `strikes`; the five look constants of each entry as `Owed` rows with `_provisional` constants written at their bounds (the constants' table; below; what item B left for this row, review rev-fxb/1, finding 9: `constant_faults` in `src/tests/numeri.rs` refuses a constant's name that does not begin with its entry's name, `heat.` alone excepted, so an entry that lists the shared `lightning.law.width_share` and `.glow_share` (`arc`, or whichever lists them) adds `lightning.` to that exception with its reason, the literal guard, test 3 and the doc-table writer read fire, `fire.rs` and `heat.rs` only and this item widens them to `fulgur.rs` and its entries' constants, and a `_provisional` constant's bound has no field on `Constant`, so the bounds are a table in this item's own test); **L2's engine half**: `crates/specula/src/effectus.rs` (`check`, calling `refused_until_governor`; the test at `:801`), `effectus_compose.rs` (`:49`, `:59`; `entry_flash`'s answer), `effectus_tools.rs` (the test at `:187`); **and the refusal an agent receives for a value outside a narrowed range carries `code` (`out_of_narrowed_range`) and `narrowed_by` as fields of the engine's `Refusal`** (`effectus.rs`, `check`; `effectus_compose.rs`, `compose_now`: today an `ArgError` is folded into `invalid_effect_args` with neither in it, and a project file's refusal keeps the code only inside the message's parentheses), 1(g) and rev-fxnum/4's finding 3 | every argument, constant and measure above as data, each `Filed` row resolved by D (seed: a row's words changed: D refuses); `turn_of_jag` recomputed over seeds 0..1023 equals the pinned rows, and `turn`'s ends are its last rows (seed: a row moved by 1°); `turn`'s line in `effectus_get` and in `effectus_list`'s rows carries its narrowed range as 1(e) writes it, `(lo..hi; lo2..hi2 when plane)` (seed: the narrowed range left out of the line: the static one alone); the colour at 30,000 K is `#A2BBFF`, at 20,000 K `#ABC1FF`, at 12,000 K `#C1D1FF`, compared by their three bytes (a `MeasureValue::Colour` prints lower case, 1(c)) (seed: interpolating in T gives `#C4D3FF` at 12,000 K; at 25,000 K both give `#A6BEFF`, so that point cannot be the seed: calc3.out); **S1**: the strokes are born at `k × (0.36 + 1.0/25.0)` s, written in the test as those two literals, at every corner and at `size` 0.1 and 10 (seeds: `bursts.interval` 0.3; `froude` scaling them, 0.126 s at 0.1); `froude` at `size` 0.1 and 10 leaves `reach`, `rise`, `scatter` and `lean` as given (seed: `froude` scaling the `beam` object's lengths by `size`, as it scales a spawn shape's: `arc`'s `reach` 30 is held at 100 with a note, and the comparison with the value given fails), holds each stroke's `lifetime` (seed: `lifetime` × √`size`, the old way: 0.126 s at 0.1, 1.26 s at 10, where the peak alone would catch only 10's, overlap 4 and 2,560 particles) and multiplies the width up to the hold, and the light's `range`, by `size` (seed: the light's range left unscaled; review 4, finding 7); **the hold**: `width_drawn` and `glow_drawn` as their formula at `reach` 0.05 and 0.1 and `size` 1 and 10, and equal to the width given at every default (k6.out; seed: the hold removed: `every_entry_holds_at_its_defaults_and_every_corner` fails on `overdraw`, for certain; whether `every_entry_holds_inside_its_box`'s 32 fixed draws catch it the coder runs and reports, review 5, finding 7), no default and no alias with an `outside` on `width_drawn` or `glow_drawn`, the hold acting only when the given value is strictly greater than `ℓ × share` in `f64` (seed: `≥`: `lightning_stream`'s default gets both; review 5, finding 2), the composed effect's width equal to `width_drawn` to `f32`'s rounding (seed: the width written undivided by `size`, so that `froude` multiplies the held width by `size` again), and the closed form of `fill_framed` at the shares at most 0.8 over `branches` 0 to 8, both depths and the overlap 1 and 2 (seed: `glow_share` 0.5: 1.557); **one composed case at the `arc`'s worst inside its box** (`reach` 5, `size` 10, `width` 0.3, `glow` 0.3, `branches` 0, depth 1, `turn` 0, no `duration`, `arc.glow.alpha` at its provisional 1): `Cost::of`'s `fill_framed` equals the closed form within 10⁻⁴ relative, 0.7910 (seed: `glow_share` 0.5: the glow 2.5 m, the fill 1.493; review 5, finding 4; c7.out); **no "held at" note** in any of these two entries' corner and inside compositions, each `_provisional` constant written at its bound (seed: the composer's brightness factor written as `power / 3.9 × 10⁵`, `power`'s low end, in place of `power / 7.12 × 10⁵`: at `power` 1.3 × 10⁶ and `intensity` 4 the factor is 13.33, the light's intensity 136.9 × 13.33 = 1,825.3, held at 1,000 with "light intensity held at 1000" (`edit.rs:191`), and the emissive 13.69 × 13.33 = 182.5, held at 100 (`edit.rs:185`); no listed test reads the factor and every constant stays inside its bound, so this assertion alone sees it: review 5, finding 1; c7.out; whether `holds` can assert it for every entry cannot be told by reading, since `explosion.rs:191-277` and `fire.rs:418-425` hold values with `edit::scale` and its notes, so **L5a's coder first** runs the whole table's corner and inside compositions and counts those notes by entry: none, and `holds` asserts it for every entry; some, and they go to the lead as a finding while the assertion stays in these two entries' tests), and each `_provisional` constant inside its bound (seed: one moved past it; review 4, finding 2); `CORNERED`'s names are each an argument of its entry (seed: `branch_dept`); each entry's `about` holds the `size` sentence (seed: the sentence left out); **S2**: each stroke's alpha has one maximum and a flat level after `alpha.decay` (seed: a key above `between`); **S3**: `Effect::parse` accepts every corner (seed: `lightning`'s `reshape` 5.1: 9 shapes, 5 flashes, refused); **S5**: for `restrike` 1.000 to 10.000 by 0.001, `⌈r P⌉ = n` in `f32` and every four successive transitions of the composed schedule are at least `1.0 + 1.0/25.0` s apart, written as those literals (seeds: `restrike`'s least 0.9, 0.98 s; `arc.law.shape_gap` 0.45 s, 0.90 s; `r = n / P` with no margin, 837 values); `duration` on an `arc`: `finished_after` is `⌈d / P⌉ × P`, 3.0 s at `d` 2 and `P` 1.5 (seed: the composer leaving `cycles` 0: `None`), and `Args` refuses `duration` 2,000 with the range 0.1 .. 1,000 in its error (seed: the `arc`'s row with the shared `DURATION`'s top, 3,600: accepted, and refused only at compose by `MAX_CYCLES`; review 4, finding 5); a stroke and its glow at the corner are 640 particles and the effect's peak 1,280 (seeds: the glow with branches, 1,152; one one-time burst a stroke, 1,920); `thunder_delay(d)` and `rumble(D)` against the hand values above (seed: 340 m/s); `flash_class` is `red` for a red `core` (seed: the class from `temperature` alone) and `small` for `lightning_shot` with `light` off, 6,105 px (seed: the threshold read as 0.25 × 120² = 3,600 px, the camera-degree field: `general`); the measured check at the defaults over eight seeds (`tests.rs:754`) and **the ignored corner test beside it, which L5a's batch runs, timing one corner and reporting it**; L2's engine half: `check` refuses `lightning`, `lightning_shot`, `lightning_stream` and a project file `from` `arc` with `governor_missing` (seed: the call removed from `check`: `Ok`), and with `GOVERNOR` set true accepts them (seed: `check` reading `flashes_by_design` alone: still refused); `compose_now` answers the code `governor_missing` (seed: today's `invalid_effect_args`); `entry_flash` answers `ok: null` with the refusal (seed: `entry_flash` through `compose_unguarded`: a measurement); a project file `from` `lightning` is refused by `ProjectEffect::compose` (seed: `project.rs:175` through `compose_unguarded`); `effectus.rs:801`'s refusal assertion (seed: the filter dropped: the spawn's `unwrap` panics); `effectus_tools.rs:187`'s `full` assertion (seed: as `describe`'s); `a_narrowed_refusal_reaches_the_agent_as_data`: `lightning` with `plane` true and `turn` past its narrowed range, through `check` and through `compose_now`, is refused each time with `code` `out_of_narrowed_range` and `narrowed_by` `plane` as fields of the refusal (seed: the fields left out, the code in the message only, as today) | no (after L3b) |
| **L5b. The picture round** | `specula-effectus/src/entries/fulgur.rs` (each entry's five look constants pinned from the picture check, their `Owed` rows and `_provisional` names gone; each constant's source names the record) | every corner parses with the pinned values and no "held at" note appears, L5a's assertion (seed: `lightning.glow.size` 6: at `width` 1, `size` 10 and `from_height` 300 the glow is 60 m, under the glow's share of 90 m, which `froude` holds at `MAX_SIZE` 50 with the note "particle size m held at 50": the assertion fails, where before round 5 the corner parsed and the seed passed, review 4, finding 2); L5a's measured-check tests, at the defaults and the ignored corners, run again with the pinned values; the pictures kept and looked at by a model that did not take them, with the numbers beside them | no (after L5a) |

Every item's batch runs the effects crate's whole-table tests, which pick the entries up by their
being in the table. **The lead (2026-12-10, question 1):** L5a waits for the schema's items B and C
as well as L1, L2, L3a and L3b; L2's engine half is coded and tested in L5a (review 3, finding 8).

### Questions for the lead, each with the answer I would choose

All six were answered by the lead on 2026-12-10, each as the writer would choose; each answer is
written where it belongs: 1 under the build list, 2 under "What the sources give", 3 under the
ends, 4 at `scatter`, 5 in S5, 6 in deferral (iii).

1. **Where L2's engine half and L5's schema pieces fall.** L2 has nothing to refuse until L5 puts a
   flagged name in the table, and L5 needs `Constant` and `Measure`, which the schema's list gives to
   its items B and C (C comes after the merge). I would keep the order L1, L2, L3, L5 with L2's engine
   half tested in L5's batch, and let L5 wait for B and C rather than build those pieces a second
   way; if lightning must come first, L1 could take `Constant` and `Measure` as "the item that first
   produces them", which changes the schema's list and is the lead's to say.
2. **R8-C1/C1-4's wattage has no citable row:** its list item opens with the one-word bold label
   "Wattage:". `power`'s range and `means` are therefore `Calculated` naming R8-C1/C1-4. I would keep
   that rather than widen the grammar (as the review advised for J13's "Sources disagree"), or ask the
   research side to give the item a two-word label.
3. **`reach` is a new argument** (the line's length with no target and no rise), forced by "no line
   of length 0". I would keep it, as today's beam `length`, at 10 m for a shot and 1 m for an arc.
4. **`scatter` once a stroke, not once a flash** (round 2 drew it once a flash for `lightning`). I
   would keep once a stroke: one law for both entries, and drawn strokes are new paths anyway; a
   flash with one ground contact is (iii)'s to bring back with the striking distance.
5. **The arc's restrike between 1.0 and 10 s with new shapes at most every 0.55 s.** Counting every
   change together (finding 5) allows a held line about 1.8 new shapes a second, against round 2's
   2.0 counted alone. I would keep it, and let the measured check say whether faster is safe when
   (i) is written.
6. **Request R-fulgur-1 to the research side** (strokes per flash, the striking distance against the
   peak current, the share of flashes with several ground contacts, and a channel's inclination),
   each from an open source: I would send it now, so that (iii) can be written when it answers.

## Wind, as numbers

Status: **first review (`C:/lv/lanes/rev-fxnum2/1/REPORT.md`): fix first; fixed in two rounds on the
lead's decisions of 2026-12-10 and 2026-12-11; second review (`C:/lv/lanes/rev-ventus/2/REPORT.md`):
W0, W1a, W1b, W1c and W2 build after small fixes, W5b and W5a fix first; fixed in a third round on the
lead's decisions of 2026-12-11; third review (`C:/lv/lanes/rev-ventus/3/REPORT.md`): W0, W1a, W1b, W1c,
W2 build from it; W5b-1, W5b-2 and W5a build after the named fixes, made on 2026-12-11 by a finisher (and, by the lead after them, the debris removed at the box's base)
and not re-reviewed; W5a also waits for deferral (d) written, reviewed and built; a short re-check of
round 4 (`C:/lv/lanes/rev-ventus/4`): W5b-1 build from it once the schema's A to D are built; W5b-2 and
W5a after its named fixes, made by a finisher and not re-reviewed.** W0, W1a, W1b and W2 are
built (`2001d82f`, `a6b6294a`, mended by `af2db262`; `05707161`; `6688792b`) and reviewed (`C:/lv/lanes/rev-fxnum/4`): W1a and W1b hold; W0 and W2 hold after its named fixes, made by a finisher and not re-reviewed; nothing else of it is built. Written 2026-12-10 (lane
`m6-fx-fulgur`) in one section with the lightning and reviewed with it; the lightning half is the
section above and is not part of this text. What is still left is "What is left", at the end, each
with what it waits for. Round 1's figures are recomputed in `C:/lv/lanes/ventus/1/ventus.py` (output
`ventus.out`), round 2's in `C:/lv/lanes/ventus/2/ventus2.py` (`ventus2.out`), round 3's in
`C:/lv/lanes/ventus/3/ventus3.rs` (`ventus3.out`, and `ventus3-nocut.out`, the same run without the
count rule of "What `size` scales"), round 4's in `C:/lv/lanes/ventus/4/calc/ventus4.rs`
(`ventus4.out`; `ventus4-s2.out` is the same run with round 3's cut by `size` squared and
`ventus4-nocut.out` with no cut, for the seeds), and round 5's in
`C:/lv/lanes/ventus/5/calc/ventus5.rs` (`ventus5.out`; `ventus5-oldleaf.out` is the same run with
round 4's leaf lives, `[0.8, 1] × L_l`); none is committed. g = 9.80665 m/s²
(`ventus.law.g`).

**Round 1's review, finding by finding** (its wind findings; the others were the lightning's): 5
(the gust's time and the whirlwind's rim refuse corners of their own boxes) is two holds, "`gust_time`,
a hold" and "The rim, a hold", each shown at every corner of its box under "At every corner", where
no corner is refused; 6 (the schema) is every table below; 8 (W1's premise and its first seed) is
"One unit, and what it drives" and the items W1a to W1c; 9 (the reason given for the linear lag) is
"The drift of a thing that falls" and question 7, answered.

**Round 2, on the lead's answers of 2026-12-11** to round 1's "What is left" and question 5: (a) G1
is cited once the grammar reads a numbered heading (W0); (b) `direction` is where the air goes, turned
by the engine's yaw, and `from_deg` gives where it comes from; (c) `size` scales the drawn particles
only, in all three entries; (d) the gust's motion is a Scintilla change deferred to a text of its own;
(e) `Unit` gains a unit in the row that first uses it. W2b was dropped (c).

**Round 3, on the lead's decisions of 2026-12-11 on the second review**, finding by finding.
1: `direction`'s `means` is `Unsourced`, and `wind_gust` is on the unsourced list for `length` and
`direction`; the convention is said in its `about`. 2 and 3: every emitter of the three entries is
tabled as constants, with its colours as roles ("`wind_gust`: its emitters", "`leaves`",
"`whirlwind`"); `size` cuts the count past 1 ("What `size` scales"), and the cost is computed at every
corner by `Cost::of`'s rule ("The cost at every corner"): every corner holds, and without the cut
`leaves` would not (1.339 screens). 4: the gust's box is centred where the effect stands, raised and
turned, and deferral (d) gives the yaw and the offset; the gust's reach is recomputed (75 m). 5: the
behaviour scaling skips these entries, and the gust's `push`, the whirlwind's `wind_zone` and its
sound are deferred to stage 9 ("Deferred"). 6: the `beaufort` test is off the 0.1 grid, with the half
rule. 7 and 8: W0's sentence and tests are rewritten. 9: W1b's test reads the core constant. 10: the
rim's hold compares first and names a pair at exactly 32.6. 11: `wind_lag`'s limit is named and W2's
seed made one that fails. 12: W5b waits for W2 with no fallback. 13: the 2D sentence says what the
code does. 14: the switch is `Entry.look_size`, so `size`'s printed source is true. 15: `intensity`
is said as the code applies it ("What `intensity` does"). 16: nothing in wind reads an Elementa
constant now, so the Elementa table goes; how one is read when it returns is said. 17: the wording and
citations are fixed (`lean` dropped from the gust, and so from the text; the Hurricane row; the line
numbers; the measures each entry reports; the extent; `speed`'s range on the `OWN_UNWRITTEN` list;
the sources after W0; VFX.md and `eval.rs:1187`; G1 section 12).

**Round 4, on the lead's decisions of 2026-12-11 on the third review**, finding by finding. 1: past
`size` 1 the count is divided by `size`, not its square, and the text says that the floor bounds the
emitter's peak, not what is drawn at an instant, with each entry's expected count alive and longest
gap at `size` 10 ("What `size` scales", "When nothing is drawn"). 2: `leaves` gains `height`. 3: the
rim's named pair is radius 1.76. 4: the look edit runs after `edit::duration`, so the count rule reads
the loop's `duration`. 5: `count_drawn` is stated in closed form. 6 and 7: deferral (d)'s items 1 and
3, and W5a's streak test. 8: every number of the model is a named constant ("Shared constants" and
each entry's), the units they need are added, and straight down is a constant. 9: `soft` on the dust
and the streaks; no `collide` (taken back for the debris after round 4: "Where the debris ends"). 10: the dust's size reads the height too. 11: W5b is split into W5b-1
and W5b-2. 12: every `about` is written ("The words an agent reads"); W1a says `f32`. The line
numbers of `specula-effectus`'s `table.rs` and `tests.rs` were those at `a42ff61b`, where lightning's
L1 moved them; round 5 reads them again at `6ac92f46`.

**Round 5, on the fourth review's named fixes** (`C:/lv/lanes/rev-ventus/4/REPORT.md`, with the
lead's decisions of 2026-12-11), finding by finding. 1: the debris' gap is taken with the `collide`'s
kill (its shortest life 0), and its expected count alive with a bit's life cut at the base ("When
nothing is drawn"). 2: the debris' alpha constant says a bit vanishes as it lands. 3: the plane is
the constant `wind_gust.debris.collide_plane`. 4: W5a's test reads the particle's centre. 5: the
plane is the box's base for an effect placed upright ("Where the debris ends"). 6: a leaf lives
exactly `L_l`, so it ends at the ground ("Where the leaves are born, and where they end"). 7: the gap
note is written at every `size` where its bound is over 1 s. 8: the line numbers of `tests.rs`, and
1(i)'s "Units.", are read again at `6ac92f46` (W0's tests moved `tests.rs`'s by 46 lines; `table.rs`
and the entries did not move). 9: W5b-2 is built before W5a.

The owner, 2026-12-10: "as for effects like lightning, fire, wind blow and all. Good to see it in code
but also. I'd like you to use numbers as well so you have something to generate them in the near
future as well for any games, not just for me but for other people too", and "I know you will
easily be able to get physical measurements through calculations."

**What this text follows.** The schema of "Each number's source", 1(a) to 1(i), in its words. Each
argument has a nature (`physical`, `look` or `choice`), a `means` when physical, a `source` for its
default and a `range_from` for its range. Sources are printed as `effectus_get` prints them (1(e)): a
filed tag, `calc`, `own`, `limit` or `unsourced`. **"own, unwritten"** is `table::OWN_UNWRITTEN`: a
number round 1 took from the design's first table (2026-11-24), which gives no reason and is not a
source (1(a)); each is on that test's list (`tests.rs:2076`, `OWN_UNWRITTEN_OWN`) until a reason is
written, and each entry below gives its row. The constants are named `<entry>.<part>.<field>`, the
part the emitter's name or `law`, the field as Scintilla's format names it; the measures are
`MeasureValue::Num` or `At` (`MeasureValue` is the code's name for 1(c)'s `Value`: L1). A source
written "by eye" is `Own` with that reason: the engine's own, not a measurement.

**What exists** (read on this branch at `a42ff61b`; Scintilla, `compose.rs` and `edit.rs` are
unchanged since `d54ceb3a`, and `specula-effectus`'s `table.rs` and `tests.rs` carry lightning's L1): no
`wind_gust`, `whirlwind` or `leaves` entry. The particles' wind: `eval::Wind`, `wind_at`
(`eval.rs:276-290`) and `effect::WIND_M_PER_S` (`effect.rs:390`). Elementa's wind (`sim.rs`):
`K_WIND` (`:17`), `EMBER_M` (`:41`), `EMBER_WIND` (`:43`), `MAX_WIND` (`:45`), `set_wind` (`:1027`)
and `ember_at` (`:1445-1462`). Stage 6's engine side, on `m6-elementa-engine` only (`C:/sl-elem6` at
`9cf71d0d`): `crates/specula/src/elementa.rs:1574`. Scintilla's E3 orbit is on this branch
(`orbit_deg`, `effect.rs:378`); E5's leaf texture is not (the built-in particle textures are
`textures.rs:17`'s seventeen, from `soft` to `shard`).

### One unit, and what it drives

**One unit for the strength** (review 1, finding 8; the lead's decision 3). `world_env.wind.strength`
1 is 4 m/s (effectus decision 6; FOLIAGE.md, "Its unit"). Two places convert by that unit:
Scintilla's `WIND_M_PER_S` (`effect.rs:390`, read by `wind_at` at `eval.rs:288` and at `:1340`), and
stage 6's `(w.strength * 4.0)` (`elementa.rs:1574` on `m6-elementa-engine`). Both read one constant,
`WIND_M_PER_S`, in `specula-core`, which both crates depend on (W1a to W1c). Two documents say the
number in words: FOLIAGE.md's "Its unit" and VFX.md's "Wind drift" (`VFX.md:214`, "× 4 m/s"); W1a and
W1b make each name the constant. The gust envelope's 0.4 (below) is a second number of the same wind,
read in three places: `wind_at` (`eval.rs:287`), the drift's bound (`eval.rs:1187`, `1.0 + 0.4 *
g.abs()`) and `frame.glsl`'s `wind_offset`. W1 does not touch it; it is named here so that a change
of it is known to have three readers.

**Elementa works in m/s and stays as it is.** Its `(speed * 0.25).min(4.0)` in `ember_at`
(`sim.rs:1459`) takes the wind in m/s, as `K_WIND` does, and reads no unit. A change of the unit
therefore never changes how far embers fly or how fire leans in the same m/s wind. Its numbers were
chosen for "a 4 m/s wind" ("Elementa's numbers"), not for strength 1. W1 changes nothing in
`specula-elementa`.

**Nothing in wind reads an Elementa constant** (review 2, findings 16 and 17). Round 2 named six of
Elementa's wind numbers as `elementa.*` constants, for one use: `lean`, `1 + K_WIND × u`. Nothing
applies Elementa's lean to a gust (its air reaches Elementa only through stage 9's wind zone), and
neither `leaves` nor `whirlwind` reports a lean, so `lean` is no measure of any wind entry, and by the
lead's rule ("one that nothing in wind uses is dropped") the table goes. Elementa's numbers stay its
own, named by Elementa's text as 1(i) asks ("sourced by that writer"). **When a wind measure reads one
again** (stage 9's lean in a gust's wind zone), `specula-effectus` reads the original,
`specula_elementa::sim::K_WIND`, by a path dependency, never a second copy held equal by nothing.
Checked on this branch: both crates are in the simulation class (`crates/specula/tests/determinism_lints.rs:59-61`)
with byte-identical `clippy.toml`; `specula-elementa` depends on `specula-core` alone (its
`Cargo.toml`), so no cycle arises; the workspace's `[workspace.dependencies]` (`Cargo.toml:99` lists
`specula-effectus`) gains `specula-elementa` beside it, and `Cargo.lock` stays workspace-only (rule 1).
The row that brings it is stage 9's.

**A known difference, not changed in this slice** (decision 3). Elementa is given the steady wind,
`strength × WIND_M_PER_S` with no envelope (stage 6). Particles drift under the gust envelope
`1 + 0.4 × gust × sin(2π × 0.07 t)` (`wind_at`). At `gust` 1 a particle therefore drifts at 0.6 to
1.4 times the wind by which Elementa leans fire and carries embers: 2.4 to 5.6 m/s at strength 1,
against 4.

**The steady wind** is the world's, not an entry: `world_env.wind` (FOLIAGE.md). Its numbers are
the world's settings, not an entry's arguments, so they carry no `Arg` fields.

| Number | Unit | Range | What it is |
|---|---|---|---|
| `strength` | ratio | 0 .. 4 (`specula_gpu::MAX_WIND_STRENGTH`) | × `WIND_M_PER_S`: 0 .. 16 m/s |
| `direction` | a vector | its horizontal part, made unit length (`wind_at`) | where the air goes |
| `gust` | ratio | 0 .. 1 | the envelope above: ±40 % at 1, a period of 1 / 0.07 = 14.3 s; its two numbers are Scintilla's (`wind_at`) and the foliage's (`frame.glsl`), not an entry's |
| `frequency` | hz | 0 .. 4 | the foliage's sway only |

**The engine's convention for a wind's direction** (the lead, 2026-12-11, on round 1's (b)): the
way the air goes. `world_env.wind.direction` is a vector, "`direction [x,y,z] -1..1` (its horizontal
part)" in the tool's schema (`crates/specula/src/tools.rs:2796`), and `wind_at` drifts a particle
along that horizontal part, made unit length, times the strength (`eval.rs:276-289`: `[direction[0]
* k, 0.0, direction[2] * k]`, `k` positive). Neither names an angle: the world's wind has no zero
and no sense of turning. An entry's `direction` in degrees is therefore turned into that vector by the
engine's yaw about +Y, the one angle about the vertical the engine already has (`specula-locus`
`geom.rs:19-22`, `yaw_axes`: `R(yaw)·Z = (sin, cos)` in (x, z)): the angle θ is the vector
`(sin θ, 0, cos θ)`, so 0 is +Z, 90 is +X, 180 is −Z and 270 is −X. It is read in the frame the effect
is placed in, as every emitter's direction is (`eval.rs:76`), and so in the world's when it is placed
unturned. No source measures it: it is a convention, so the argument is physical with `means`
`Unsourced` (1(a), 1(h); finding 1).

**Measures of a wind of speed `u`.** Functions the entries share (W5b-1 builds them). Which entry
reports each, and at which speed, is the table's last column; the entries' own tables list the same.

| Measure | Unit; kind | Formula | Values | Source | Reported by |
|---|---|---|---|---|---|
| `beaufort` | count; `Num` | the force whose interval of the wind at 10 m holds `u` rounded to 0.1 m/s, a half away from zero (`dmath::round_f64(u × 10) / 10`; the two 10s are a guard row, a rounding, as "a rounding to 1/1000" is under (b)), that is, the first force whose top in `ventus.law.beaufort_top` is at least the rounded `u`, and 12 past the last: 5.44 m/s is 5.4 (force 3), 5.45 is 5.5 (force 4), 32.64 is 32.6 (force 11), 32.65 is 32.7 (force 12, Hurricane, "32.7 and over", which has no top) | 4 m/s: 3 (3.4 .. 5.4); 8: 5 (8.0 .. 10.7); 16: 7 (13.9 .. 17.1); 22.4: 9 (20.8 .. 24.4); 32.6: 11 (28.5 .. 32.6) | until W0 is built `Unsourced` (printed `unsourced`); after W0, `Calculated("the force whose interval in G1-6's table of the wind at 10 m holds u, rounded to 0.1 m/s")`, printed `calc`, its tag `G1-6` resolved as a tag is (`fontes::resolve_tag`, no row). G1-6's rows cannot be a `Filed` row: their first cells are the forces' numbers (`3`, `11`), one word each, under 1(a)'s two words and six characters. G1 section 12 ("Sources disagree") says the Beaufort speeds differ between sources: W4's forecasting equivalents (force 8 is 17.8 m/s) against the observers' intervals used here (force 8 is 17.2 to 20.7 m/s), observers overestimating high winds and underestimating low ones | `wind_gust` at `speed`; `whirlwind` at the rim, as a name of its speed only |
| `at_1m` | m/s; `Num` | `u × (1/10)^(1/7) = 0.7197 u`, with `u` read as the wind at 10 m (question 5, answered) | 4: 2.879; 8: 5.757; 16: 11.515 | calc: J23-6's power law, α = 1/7 | `wind_gust` at `speed` (a whirlwind's rim is no wind at 10 m) |
| `pressure` | Pa; `Num` | `q = ½ ρ u²`, ρ = 1.225 kg/m³ | 4: 9.8; 8: 39.2; 16: 156.8; 32.6: 650.9 | calc: J23-1's sea-level density. J4's `F_D = ½ ρ C A v²` stands in J4's opening paragraph, under no section, so it cannot be cited | `wind_gust` at `speed`; `whirlwind` at the rim |

`leaves` reports none of the three: it has no wind of its own (it rides the world's).

**Shared constants** (review 3, finding 8). The numbers of these measures, and the g every lag reads,
are constants of `entries/ventus.rs`, named under the part `ventus.law`, as `heat.rs`'s are named
`heat.*` (`heat.max_keys`, guard B above), and listed in the `constants` of each entry that reads
them: `wind_gust` all five, `whirlwind` `air_density` and `beaufort_top`, `leaves` `g` alone.

| Constant | Value | Unit | Source |
|---|---|---|---|
| `ventus.law.air_density` | 1.225 | kg/m3 | `Calculated("the sea-level density of J23-1's International Standard Atmosphere")`: J23-1's rows begin with a number (`0`), so, as G1-6's, they cannot be a `Filed` row |
| `ventus.law.shear_exponent` | 1/7 (0.142857142857142857, written `1.0 / 7.0` in the initialiser) | ratio | `Calculated("J23-6's power law u = u_r (z / z_r)^α, α ≈ 1/7 for neutral stability")` |
| `ventus.law.reference_height` | 10 | m | `Calculated("the height of G1-6's column 'Wind at 10 m'")`, which `beaufort` reads `u` at and from which `at_1m` steps down |
| `ventus.law.beaufort_top` | 0.2, 1.5, 3.3, 5.4, 7.9, 10.7, 13.8, 17.1, 20.7, 24.4, 28.4, 32.6 | m/s | the tops of forces 0 to 11 in G1-6's table; force 12 has none ("32.7 and over"). Until W0 `Unsourced`, after it `Calculated` with the tag `G1-6`, as the `beaufort` measure's. One constant holding a table: `values` is a slice (the `Constant` struct above), and guard B exempts a `Constant { .. }` initialiser's literals whatever their number, so the 12 tops are one constant and not 12. The 13 lower ends are not stored: a force's interval begins 0.1 m/s above the top before it, which the rounding to 0.1 m/s makes the same test |
| `ventus.law.g` | 9.80665 | m/s2 | `Calculated("the standard gravity J19-4's terminal speeds are computed with")`: every `lag_s`, `drift` and `wind_lag` reads it (`τ = fall / g`) |

The units `kg/m3` and `m/s2` are new, beside `Pa` (W5b-1's row): by decision (e) of round 2, `Unit`
gains a unit in the row that first uses it. The `Constant` struct has a `unit: Unit` and no other way
to write one.

**The wind's height** (question 5, answered by the lead, 2026-12-11, as proposed):
`strength × WIND_M_PER_S` is read as the wind at 10 m for the `beaufort` measure only, `at_1m` is
reported beside it, and the simulation gets no height profile now (Elementa's numbers were chosen for
"a 4 m/s wind" with no height).

**What the world's wind drives, as built.** Particles of emitters with a `wind` factor drift with
it (`eval.rs`, E8): the drift is the wind integrated over the particle's age, times the factor, with
no lag (W2 adds the lag). Foliage sways. Elementa leans fire and carries embers once stage 6 calls
`set_wind`. A push on bodies is stage 9's ("wind zones pushing bodies and leaning fire"): the design
names it and does not give its formula, and this text does not either; `pressure` is the measure
stage 9's text would start from.

**The drift of a thing that falls** (review 1, finding 9; question 7, answered by the lead: the linear
lag stays). A particle of terminal speed `v_t` in a steady wind `u` lags it with `τ = v_t / g`:
`drift(a) = u (a − τ (1 − e^(−a/τ)))` after `a` seconds. **Why the linear lag** (recomputed in
`ventus.out`): a leaf of `v_t` 3 m/s, born falling at 3 m/s into a 4 m/s wind, is carried 14.94 m in
4 s by quadratic drag with the fall included, that is, drag on the air's whole speed past the leaf,
across and down (integrated step by step; 14.73 m when born at rest). The linear lag gives 14.78 m,
1.1 % short. Round 1 took as its reference the quadratic with the fall left out,
`u a − L ln(1 + u a / L)` with `L = v_t² / g`, which gives 13.33 m, 10.8 % short: it is the worse
model. The linear lag is the nearer of the two closed forms, and because it is linear it adds in
closed form over `eval::Wind`'s changes, which no quadratic does (W2). Source: calc: J19-4's terminal
speed, `v_t = √(2 m g / (ρ A C_d))`; the lag's form is the engine's own.

### What `size` scales: the look only

The lead, 2026-12-11, on round 1's (c) and the second review's findings 2 and 14, for all three
entries: `size` scales **the drawn particles only**: each emitter's particle size, and a streak's
drawn length (its `stretch`; its width is the particle's size). It never scales the gust's box or
`length`, the leaves' `area` or `height`, the whirlwind's `radius` or `height`, any speed, any turn or any time.
**Past `size` 1 it divides the count by `size`** (the lead, 2026-12-11, on the third review's
finding 1), so that what the framed view fills grows only as `size` does and not as its square.

- **The switch is on the entry** (finding 14). `Entry` gains `pub(crate) look_size: bool`, read from
  outside by `Entry::look_size()`, crate-private as `flashes_by_design` is (`table.rs:502`, `:509`), and
  true for `wind_gust`, `leaves` and `whirlwind` only. A flag on `Made` could not reach `args_of`; this
  one does.
- **`size`'s printed source is true for these entries.** `args_of` (`table.rs:553-586`) pushes, in
  place of `SIZE` for an entry with `look_size()`, `table::SIZE_LOOK`: the same name, unit, default
  and range as `SIZE`, its `about` "multiplier on the drawn particles' size only; past 1 fewer are
  drawn", its `source` `Own("scales the drawn particles only: their size and a streak's length; no
  extent, speed, turn or time; past 1 the count is divided by size, never below 1 (EFFECTUS.md,
  \"What size scales\")")`, and its `range_from` `OWN_UNWRITTEN`, as `SIZE`'s is. `SIZE`'s own source
  ("the knob of Froude scaling", `table.rs:532-533`), which `full` prints (`catalogue.rs:41-48`), is
  then never printed for these entries.
- **The edit the composer uses.** `froude` (`edit.rs:98-150`) is not applied to these entries, nor
  is `thin_clouds` (`compose.rs:437`, whose premise is a volume made larger): when `entry.look_size()`,
  the composer skips `compose.rs:433-439` and calls a look edit, `edit::look_size(effect, s, notes)`
  (new, in `edit.rs`), **after `edit::duration` (`compose.rs:446-450`) and before `plane`
  (`:451-454`)**, so that the emitter's `duration` it reads is already a loop's `duration` argument
  where one is given (`edit::duration` sets each rate emitter's `duration` to the lesser of its own
  and the argument, `edit.rs:196-204`). Nothing between the two places reads `size` (`intensity` and
  the light's removal, `:440-445`). For each emitter, it:
  1. multiplies `size` and `stretch` by `s`, held to the bounds `froude` holds them to (`MAX_SIZE` 50;
     `stretch` 0 .. 1 s, `effect.rs:766`), which no corner reaches ("The cost at every corner");
  2. **past `s` = 1 only, cuts the rate**: with `D` the emitter's `duration` as `edit::duration` left
     it (the lesser of its own as made and the loop's `duration` argument; none when it has neither)
     and `N = rate × min(D, lifetime[1])` (`Emitter::peak`'s count, `effect.rs:1095-1106`), the rate
     becomes `max(rate / s, min(rate, 1 / min(D, lifetime[1])))`, so that the count drawn is
     `max(N / s, min(N, 1))`: divided by `s`, never below one particle where the count given is at
     least one, and never above the count given. At `s` ≤ 1 the rate is unchanged. Every emitter of
     the three entries is a rate emitter (none has bursts), so no count is rounded and the rate moves
     smoothly with `size`.

  Nothing else of the effect changes. Because the cut reads `D`, "never below one" holds with a
  `duration` too (review 3, finding 4). At `size` 10, `duration` 0.1 s: `leaves` is given 0.3 and
  draws 0.3 (it was given under one, and the cut never raises a count), and `whirlwind` is given 4 and
  draws 1 (round 3's order, the cut before `edit::duration`, drew 0.1 and 0.04). At `duration` 1 s the
  whirlwind is given 40 and draws 4 (round 3: 0.4) and `leaves` 3 and 2 (`ventus4.out`).
- **Why the cut.** A particle's area grows as `s²` (`quad_area`, `effect.rs:827-829`), and here
  nothing else grows with `s`: the reach, and so the framing view (`compose.rs:803-805`), grow only by
  the particles' own half size and a streak's length. Without the cut the framed fill grows about
  `s²`: at `size` 10 `leaves` at `rate` 30, `area` 1, `fall` 0.1 fills 1.339 screens, over `holds`'
  one (`ventus4-nocut.out`). Cut by `s`, it fills 0.134, and every corner holds ("The cost at every
  corner"). Round 3 cut by `s²`, which also held, but left every entry with one or two particles at
  `size` 10 (review 3, finding 1).
- **What it is said in: the measure `count_drawn`** (count; `Num`), in each entry's measures, **in
  closed form** from the arguments, as 1(c) asks of every measure (`fn(&Args)`, with no
  composition; review 3, finding 5). Over the entry's emitters `e`, with `N_e = rate_e × min(D_e,
  lifetime_e[1])` as above (each entry's table gives its `N_e`): given, `Σ N_e`; drawn, at `size` `s`
  over 1, `Σ max(N_e / s, min(N_e, 1))`, and at `s` ≤ 1 the given. It equals the composed effect's
  `Effect::peak` (that is, `Cost.particles`), which W5b-1's test holds it to. When the cut acts
  (`size` over 1), its `outside` says "N given at size 1; N' drawn: past size 1 the count is divided
  by size, never below 1; this is the most alive at once, not what is drawn at every instant (see
  the entry's about)". **At every `size` where the longest gap ("When nothing is drawn") is over
  1 s**, at `size` 1 and under as well as past it, its `outside` also says the gap, alone where the
  cut does not act (review 4, finding 7). It is a measure, not a note of `edit::clamp`'s: no "held
  at" note is written by it.
- **When nothing is drawn: the floor bounds the peak, not an instant.** "Never below one" is a bound
  on `Emitter::peak`, the most alive at once. Births fall at `(i + jitter) / rate` (`eval.rs:689`),
  the jitter in [0, 1): two births are at most `2 / rate` apart and the first is at most `1 / rate`
  after the start, so one emitter has nothing alive for up to `max(1 / rate, 2 / rate − ℓ)`, with
  `ℓ` the shortest life a particle born can have, and never longer than its `duration` where it has
  one (`ventus5.rs`, `gap`). `ℓ` is `lifetime[0]`, except for the gust's debris: its `collide` kills a
  bit born at the box's base at once (`eval.rs:890-896`), so its `ℓ` is 0 and its bound is
  `min(2 / rate, duration)` (review 4, finding 1). The entry draws nothing only while every emitter
  does, so its longest gap is at most the least of its emitters', reached when their jitters line up.
  At the defaults and `size` 10 (`ventus5.out`):

  | Entry | Rates drawn (/s) and lives (s) | Expected alive (rate × mean life) | `Effect::peak` | Longest gap with nothing alive |
  |---|---|---|---|---|
  | `wind_gust` | streaks 1.5, [0.5, 1]; debris 1.5, [0.333, 0.667] drawn, each cut at the base | 1.583 (1.125 + 0.458: a bit lives the lesser of its drawn life and its height at birth over `fall`, 0.4583 `L_d` on the mean) | 2.5 | 0.833 s (the streaks'; the debris' alone 1.33 s) |
  | `leaves` | each colour 0.5, [2, 2] | 2 | 2 | **2.0 s** |
  | `whirlwind` | 4, [1.875, 2.5] | 8.75 | 10 | 0.25 s (the start; never between births) |

  At every corner (`ventus5.out`, the same corners as the cost's): `whirlwind` never shows nothing
  for longer than 0.25 s. **`leaves` does**: at its defaults from `size` 3 on (2.0 s; 1.33 s at `size`
  2), and at `size` 1 whenever `rate` is under 2 (2.0 s at `rate` 1, 18.0 s at `rate` 0.2), up to
  19.95 s (`rate` 0.2, `fall` 20, `height` 1). **`wind_gust` does** where its own counts are small: up
  to the whole gust, 10 s, at `streaks` 1 with `debris` off; with `debris` on at `streaks` 1, `speed`
  0.5, `length` 50 (`T` 10 s), `width` 4, `fall` 3, `size` 1, the debris' 1.67 s (it would be 1.33 s
  with `ℓ` taken as `lifetime[0]`). So both say it, in their `about` and in `count_drawn`'s `outside`,
  which adds, **at every `size`** where the bound is over 1 s: "at times nothing is drawn for up to X
  s"; X is that bound, from the drawn rates and lives, in closed form.
- **So no physical number passes a limit by `size`**: no extent reaches `MAX_EXTENT` 100 and no speed
  `MAX_SPEED` 100 (`effect.rs:30`, `:19`), and `size` enters neither hold ("At every corner").
- **What else in the composer reads `size`.** A started behaviour's metres arguments are multiplied
  by `size` (`compose.rs:525-528`): for an entry with `look_size()` they are not, since `size` is no
  extent of it. No wind entry starts a behaviour until stage 9 ("Deferred"), so that line is written
  and tested with stage 9's behaviours, where a test can reach it. A sound recipe is made at `scale`
  (`compose.rs:519`): no wind entry has a sound until W6, whose text says what `size` does to it. A
  decal and a shake (`:495-502`, `:537`) are no wind entry's.
- **`orbit_deg` is not scaled**, because nothing physical is: the whirlwind turns at `turn_used` at
  every `size`. Beside this: `froude_emitter` scales `spin_deg` by 1/√`size` (`edit.rs:118`) and not
  `orbit_deg`, and after W2 would not scale `wind_lag` either; that is a gap in `froude` for entries
  that do scale by size, owed outside this section, and wind does not meet it.
- **Schema 1(d) gains one sentence** (written by W5b-1's coder, after the paragraph "`size` is a look
  scale, not a physical one", as written here): "**An entry may scale its drawn particles only**
  (`Entry.look_size`, read by `Entry::look_size()`: wind's three entries, "Wind, as numbers"): there
  `size` scales each emitter's particle size and stretch through `edit::look_size` in place of Froude
  scaling, divides the count past 1 by `size` (never below 1, a bound on the most alive at once and
  not on every instant), scales no extent, speed, turn or time, and its argument's source says so
  (`table::SIZE_LOOK`)."

### `wind_gust`: a gust that passes

A oneshot: air that rises to a peak and falls again over a box, drawn as streaks and debris. The
first table (2026-11-24) gave it the `push` behaviour and a sound (`P S`, `push`): both are deferred,
the push to stage 9 and the sound to W6 ("Deferred").

**Its profile** (the engine's own). Everywhere in its box at once,
`u(t) = speed × ½ (1 − cos(2π t / T))` for `0 ≤ t ≤ T`, then nothing. It rises from nothing to
`speed` at `T/2` and falls back, with no jump in its speed or in its rate of change at either end.
Its integral is closed: a mote carried by it moves `x(t) = speed × (t/2 − T sin(2π t/T) / (4π))`, and
`speed × T / 2` over the whole gust. **It does not travel.** A pattern that moved at its own peak
speed would hold a mote at its peak for ever (a mote there moves with it), so a travelling gust
needs a speed of travel of its own, which no filed source gives.

**Arguments.** Source tags as `effectus_get` prints them (1(e)); `means` for each physical one. A
source written "G1 section 6" is written so until W0 is built; W0's row says what it becomes.

| Argument | Unit | Nature | Default (source) | Range (`range_from`) | `means` |
|---|---|---|---|---|---|
| `speed` | m/s | physical | 8 (`Own("twice the strength-1 breeze (4 m/s), force 5 by G1 section 6")`; after W0, `Own("twice the strength-1 breeze (4 m/s), force 5 by G1-6")`) | 0.5 .. 32.6 (`OWN_UNWRITTEN`: a range is one source, and its lower end has no reason; its top is force 11's, the reason `whirlwind.law.rim_most` gives, said in the argument's `about`) | `Calculated`: the air's speed at the gust's peak, everywhere in its box, read as J23-6's `u` at 10 m for `beaufort` (question 5) |
| `direction` | deg | physical | 0 (own, unwritten) | 0 .. 360 (own: a full turn) | `Unsourced`, on the unsourced list: a convention no source measures. Its `about`: "where the air goes: the vector (sin θ, 0, cos θ) in the effect's frame, 0 is +Z and 90 is +X (the engine's yaw); from_deg gives where it comes from" |
| `length` | m | physical | 8 (own, unwritten) | 1 .. 50 (own, unwritten) | `Unsourced`: the run of the air, how far a mote carried by the whole gust moves when `gust_time` holds nothing. No filed source gives a gust's run |
| `width` | m | look | 4 (own: half the run, so that a gust reads as a stream) | 0.5 .. 50 (own, unwritten) | |
| `streaks` | count | look | 30 (own, unwritten) | 1 .. 200 (`Own("1: with debris off the streaks are all a gust draws, and an emitter that emits nothing is refused (effect.rs:629-630); 200: by eye, a dense stream, 100 alive at its peak")`) | |
| `debris` | bool | choice | true (own, unwritten) | a switch (limit: `table::BOOL_RANGE`) | |
| `fall` | m/s | physical | 3.0 (`Filed { J19, J19-4, "Card plate" }`: 20 × 20 cm, 1 mm, 700 kg/m³, falling flat, `C_d` 1.28; the nearest filed flat thing, since no leaf's mass a square metre is filed) | 0.1 .. 20 (own, unwritten) | `Calculated`: the debris' terminal speed, J19-4's `v_t` |

Its colour roles: `air` (the streaks) and `grit` (the debris), below. The common arguments are
`args_of`'s: `size` (`SIZE_LOOK`), `intensity`, `plane` and `seed`. There is no `light`, `sound` or
`volume`. `width`, though a look, is the box's and is not scaled by `size`. **Its rows in the test
lists:** the unsourced list (`tests.rs:1865`, `UNSOURCED`): `("wind_gust", &["direction: means",
"length: means"])`; the `OWN_UNWRITTEN` list (`tests.rs:2076`, `OWN_UNWRITTEN_OWN`): `("wind_gust", &["speed: range_from",
"direction: source", "length: source range_from", "width: range_from", "streaks: source", "debris:
source", "fall: range_from"])`, in the arguments' order. The `streaks` range moved from round 2's 0 ..
200: at 0, with `debris` off, the effect would have no emitter that emits, which Scintilla refuses
(`effect.rs:629-630`), and the whole-table tests flip `debris` at the extreme corners.

**`gust_time`, a hold** (the lead's decision 1 on finding 5, written on the arguments as given by the
lead's answer (c) of 2026-12-11; the schema's rule, 1(g)'s last sentence: what one number does to
another is an `Auto` default or a hold said in a measure's `outside`, never a refusal). The gust's
time is

    T = clamp(2 × length / speed, wind_gust.law.time_least, wind_gust.law.time_most)
      = clamp(2 × length / speed, 0.5 s, 10 s)

The composer writes the profile's times as `T`: no Froude scaling reaches them.

- **What it keeps:** the peak speed (`speed`) and the box.
- **What follows from it:** the run, `speed × T / 2`, which is `length` whenever the hold does not
  act.
- **Why the speed is kept, and not the run:** the speed is what every measure a game asks of a wind
  reads (`beaufort`, `pressure`, stage 9's push). A gale held into its time stays a gale. Keeping the
  run instead would have turned a 1 m gust of 32.6 m/s into a 4 m/s breeze.
- **When it acts:** only when `2 × length / speed` is strictly outside [0.5, 10] s, compared in
  `f64` before `T` is computed: where `length / speed` is under 0.25 s or over 5 s, at every `size`.
  At the defaults `T` is 2 s and nothing is held. At `speed` 8, `length` 2 the time from the
  arguments is exactly 0.5 s in `f64` and is not held.

The limit at 10 s also keeps every particle, which lives at most `T`, within `MAX_LIFETIME` (10 s).

**Its box** (finding 4; the lead's decision): `length` along `direction`, `width` across and
`h = wind_gust.law.box_height × width` (0.5: `width / 2`) high, **centred where the effect stands**
in plan (Scintilla's box is centred on its emitter, `effect.rs:49-50`) and **raised by `h / 2`**
(`width / 4`; the half is the centred box's, structural) so that its base is on the ground where the
effect stands and its top `h` above it, **turned to `direction`** about +Y. In Scintilla's terms:
`Shape::Box { size: [width, h, length] }`, with deferral (d)'s offset `[0, h / 2, 0]` and yaw
`direction`, so that the box's local +Z, along which the air moves, is `(sin θ, 0, cos θ)`. Its spawn
sizes are at most 50 m and its offset at most 12.5 m, inside `MAX_EXTENT` 100.

**Its emitters** (findings 2 and 3; the lead's decision: tabled as lightning's are). Two, `streaks`
always and `debris` when `debris` is on. Neither has a light, an emissive part (see `intensity`), a
`noise`, an `orbit_deg` or a `wind` factor (they show the gust's own air, not the world's). Each is
moved by the profile through deferral (d): its Scintilla `speed`, `gravity` and `drag` carry only
what the table says. **A 0 in the emitter tables of the three entries** (a `speed`, `gravity`,
`drag`, `spread_deg`, `stretch`, `soft`, `orbit_deg`, `wind` or a streak's rotation and spin) is
Scintilla's default (`effect.rs:740-777`) and is left out of the template, so that it is neither a
number guard B reads nor a constant. **The debris' `collide` plane is not one of them** (review 4,
finding 3): an emitter has no `collide` by Scintilla's default, so its 0 is no default and is not
left out; it is the constant `wind_gust.debris.collide_plane`, written `"plane":
{collide_plane}` in the template, as straight down is.

| Emitter | Spawn | Rate, over `duration` | Lifetime | Motion | Size, `size_random` | `stretch` | Alpha over life | Rotation, spin | Texture, blend, lit, `soft` | Colour role |
|---|---|---|---|---|---|---|---|---|---|---|
| `streaks` | the box | `streaks / T` over `T`: `streaks` born uniformly over the gust | `[0.25, 0.5] × T` | tracers: `x(t) − x(t₀)` along the box's +Z from birth `t₀` (d); `speed` 0, `gravity` 0, `drag` 0 | 0.04 m, `[0.75, 1.25]` | 0.05 s | 0 at 0, 0.5 from 0.2 to 0.8 of life, 0 at 1 | 0, 0 | `streak`, alpha (`additive` 0), lit, `soft` 0.1 m | `air`, `#e4ebef` |
| `debris` | the box | `wind_gust.debris.count / T` (12 / `T`) over `T` | `[0.5, 1] × L_d`, `L_d = clamp(h / fall, 0.25 s, T)`: the time to fall the box's height, at least a quarter second, never past the gust | born falling at `fall`: `direction` `wind_gust.debris.direction` (straight down), `speed` [`fall`, `fall`], `spread_deg` 0, `gravity` 0, `drag` 0 (at its terminal speed already, as a leaf is); across, the gust's air with the lag `τ = fall / ventus.law.g` (d); `collide` `{"plane": wind_gust.debris.collide_plane (0 m), "mode": "kill"}`: removed at the box's base, for an effect placed upright ("Where the debris ends") | 0.05 m, `[0.6, 1.4]` | 0 | 0 at 0, 1 from 0.1 to 0.8, 0 at 1 | `[0, 360]` deg, `[−540, 540]` deg/s | `chunk`, alpha, lit, `soft` 0 (Scintilla's default) | `grit`, `#6b5a42` |

**Where the debris ends** (the lead, 2026-12-11, after round 4, taking back the decision made on
review 3's finding 9: that one rested on the debris's life ending at the ground, which round 4's own
figures show is untrue). A bit is born anywhere in the box, not only at its top, and lives up to
`L_d`, the time to fall the whole height, so without a rule a bit born low would pass below the box's
base before it died: by up to `fall × L_d`, which is `h` (2 m at the defaults; 25 m at `width` 50,
`fall` 20) or, where the quarter-second floor acts, `fall × 0.25 s` (5 m at `width` 0.5, `fall` 20)
(`ventus4.out`). So **the debris is removed at the box's base: `collide` `{"plane":
wind_gust.debris.collide_plane, "mode": "kill"}`**, the plane 0 m, the form blood's spray and drops
take (`entries/blood.rs:79`, `:83`) with the entry's own plane in place of the world's ground: what
is drawn then does not depend on what the world has under the effect. **The plane is the box's base
for an effect placed upright** (review 4, finding 5). Scintilla's plane is horizontal in the world
through the placement's origin, at `origin[1] + plane × scale` (`eval.rs:886`): it is not turned with
the placement, while the box and straight down are (`eval.rs:819-820`). Placed upright, with (d)'s
offset `[0, h / 2, 0]` in the emitter's frame, the box's base is at the origin's height and the plane
at 0 is that base (the streaks are born down to it); below it a bit moves only straight down, since
the gust's across motion is horizontal, so killing it at the sampled position is the same as killing
it where it crosses. Placed tilted, the plane stays level through the origin while the box tilts.
The look edit leaves the plane at 0: `edit::look_size` changes nothing but the size, the stretch and
the rate ("Nothing else of the effect changes", "What `size` scales"). A bit's life is then the lesser
of its drawn life and `y₀ / fall`, its height at birth over its fall speed. **The peak, the fill and
the reach**, which never read `collide` (`effect.rs:1011-1106`), stay upper bounds; **the gap does
not**: a bit born at the base dies at once (`eval.rs:890-896`), so the gap is restated with the kill
("When nothing is drawn", review 4, finding 1). W5a's tests gain one: at each corner of `width` and
`fall`, no debris particle's **centre** is below the box's base at any sampled time (seed: the
`collide` left out fails it at `width` 50, `fall` 20). It reads the centre because the kill does,
with `radius` 0 (`eval.rs:891-892`): a quad still reaches below the base by up to its half diagonal,
0.49 m at `size` 10 (0.05 × 1.4 × 10 / 2 × √2; review 4, finding 4). The leaves keep none: a leaf
ends within half the spawn layer's depth (0.5 m) of the ground ("Where the leaves are born, and where
they end").

**Its `streaks.soft`** (finding 9; the lead's decision, by eye): 0.1 m, so that a streak born with its
centre on the ground (the box's base is at 0) fades into it over a tenth of a metre and is not cut
with a hard edge. Labelled the engine's own until a picture round.

**Named constants** (`<entry>.<part>.<field>`):

| Constant | Value | Unit | Source |
|---|---|---|---|
| `wind_gust.law.time_least` | 0.5 | s | own: under it the rise is a blink of a quarter of a second |
| `wind_gust.law.time_most` | 10 | s | own: past it the gust is a steady wind, which is the world's; it also keeps every particle within `MAX_LIFETIME` |
| `wind_gust.law.box_height` | 0.5 | ratio of `width` | own, by eye: a gust hugs the ground, half as high as it is wide; the offset is half of it |
| `wind_gust.streaks.soft` | 0.1 | m | own, by eye (the lead, 2026-12-11), until a picture round: a streak meets the ground with no hard edge |
| `wind_gust.streaks.lifetime` | 0.25, 0.5 | ratio of `T` | own, by eye: a streak is a flick, not a line that lasts the gust; half the gust at most keeps 100 alive at `streaks` 200 |
| `wind_gust.streaks.size` | 0.04 | m | own, by eye: a thin line, 3.9 px at the reference view (8 m), a pixel past 30 m |
| `wind_gust.streaks.size_random` | 0.75, 1.25 | ratio | own, by eye: lines of one family |
| `wind_gust.streaks.stretch` | 0.05 | s | own: a streak a twentieth of a second of its travel long, as `sparks` draws its streaks (`sparks.rs:75`); 0.4 m at the default peak |
| `wind_gust.streaks.alpha` | 0.5; keys 0.2, 0.8 | ratio; share of life | own, by eye: half seen through, so that many cross without a wall; in and out over a fifth of a life each, never a hard appearance |
| `wind_gust.streaks.texture` | `streak` | name | own: Scintilla's built-in line (`textures.rs:17`) |
| `wind_gust.debris.count` | 12 | count | own, by eye: a few bits in the air, not a cloud; 4 alive at the defaults |
| `wind_gust.debris.life_least` | 0.25 | s | own, by eye: under it a bit is seen for less than a quarter second |
| `wind_gust.debris.lifetime` | 0.5, 1 | ratio of `L_d` | own, by eye: bits let go at different heights |
| `wind_gust.debris.size` | 0.05 | m | own, by eye: a bit of leaf or grit, 4.8 px at 8 m |
| `wind_gust.debris.size_random` | 0.6, 1.4 | ratio | own, by eye |
| `wind_gust.debris.alpha` | 1; keys 0.1, 0.8 | ratio; share of life | own: opaque bits; a bit fades in, and where it does not reach the base it fades out; a bit that lands vanishes as it lands, at the base, as blood's drops do (`collide` `kill`; `stick`, which would hold it on the base while it fades, costs ten times the position work, `eval.rs:597-601`) |
| `wind_gust.debris.spin_deg` | −540, 540 | deg/s | own, by eye: tumbling (J19-3 says a falling flat thing tumbles or flutters, with no rate filed). `rotation_deg` `[0, 360]` is guard B's structural "any angle" and no constant |
| `wind_gust.debris.direction` | 0, −1, 0 | ratio (a unit vector) | own: straight down, a bit born at its terminal fall. A constant, not a guard row: guard B's templates admit only `[0, 1, 0]` as a direction (line 855), and "any other number ... is a placeholder bound to a constant", so the template writes `"direction": {down}` and the guard is unchanged |
| `wind_gust.debris.texture` | `chunk` | name | own: Scintilla's built-in fragment |
| `wind_gust.debris.collide_plane` | 0 | m | own, the entry's geometry: the box's base, at the origin's height for an effect placed upright ("Where the debris ends"). A constant, not left out as a 0: `collide` is absent by Scintilla's default, so this 0 is no default |
| role `air` | `#e4ebef` | colour | own, by eye: a pale blue-grey that reads against grass and stone and is no colour of its own |
| role `grit` | `#6b5a42` | colour | own, by eye: dry earth and dead leaf |

**Its colours are an agent's to change.** `air` colours every streak and `grit` every bit of debris
(`edit::recolour`, `compose.rs:427-432`): a sand storm is `grit` sandy and `air` the sand's paler
tone; snow blown off a roof is both white. Both are drawn lit: `intensity` scales them as said under
"What `intensity` does".

**What it drives.** Its streaks are tracers: born uniformly in its box over `0 .. T`, each moves
`x(t) − x(t₀)` from its birth `t₀` (the closed form above). Its debris moves in the same air with the
lag of `fall` (`τ = fall / g`, 0.306 s at the default). How a Scintilla emitter draws either motion is
deferral (d). **Not today:** other effects' particles, Elementa's lean, and bodies. `eval::Wind`
holds only the world's wind (one history of changes), and Elementa reads only `set_wind`. A gust
reaches them as stage 9's wind zone: its `u(t)` over its box, in m/s, added to the world's wind there.
Elementa's lean takes that through `K_WIND` (`sim.rs:17`) unchanged, and how a body is pushed is
stage 9's. For other effects' particles, `eval::Wind` would need a local term, which is not designed
here.

**Measures.** Closed form, before composing: given, and drawn as the composer draws. Every measure
is `MeasureValue::Num`. Only `streak_m` and `count_drawn` differ between the two at `size` other
than 1.

| Measure | Unit | Given | Drawn | At the defaults | Source |
|---|---|---|---|---|---|
| `gust_s` | s | `2 × length / speed` | `T`; `outside`, when the hold acts: "held: X s from the arguments, Y s used" | 2 | own: the profile's |
| `run_m` | m | `length` | `speed × T / 2`; `outside` as `gust_s`'s, when the hold acts | 8 | own: the profile's integral |
| `from_deg` | deg | `(direction + 180) mod 360`: where the air comes from, as a wind is named by where it blows from, in the same angle as `direction` (0 is +Z; the engine has no north, so it is not a compass bearing) | = given | 180 | own: the meteorological reading of the engine's convention (the lead, 2026-12-11) |
| `beaufort` | count | at `speed` | = given | 5 | unsourced until W0 is built; then calc: G1-6 |
| `at_1m` | m/s | at `speed` | = given | 5.757 | calc: J23-6 |
| `pressure` | Pa | at `speed` | = given | 39.2 | calc: J23-1 |
| `streak_m` | m | `speed × wind_gust.streaks.stretch` | `speed × stretch × size` (`edit::look_size` scales `stretch` by `size`) | 0.4 | own |
| `lag_s` | s | `fall / ventus.law.g` | = given | 0.306 | calc: J19-4 |
| `count_drawn` | count | `N_streaks + N_debris`, with `N_streaks = (streaks / T) × min(T, 0.5 T) = streaks / 2` and, with `debris`, `N_debris = (12 / T) × min(T, L_d) = 12 L_d / T` | at `size` `s` over 1, `max(N_streaks / s, min(N_streaks, 1)) + max(N_debris / s, min(N_debris, 1))`; `outside` past `size` 1, and the gap at every `size` where its bound is over 1 s, as under "What `size` scales" | 19 (15 streaks, 4 debris); 2.5 at `size` 10 (1.5 and 1) | own: the count rule |

### `leaves` and `whirlwind`: what is drawn when the air is not

Air cannot be seen; what is drawn is what it carries. Dust is a tracer: no terminal speed of a grain
is filed, and a fine grain falls slowly and follows the air. Leaves lag. Streaks are the gust's.
Neither entry waits for deferral (d): the leaves ride the world's wind (`eval::Wind`, with W2's lag),
and the whirlwind's dust turns by E3's `orbit_deg`, both already Scintilla's, and neither needs a
turned or raised spawn.

**`leaves`** (a loop). Its turning is a look, the engine's own: J19-3 (`Filed { J19, J19-3, "Falling
disks" }`) says that a falling flat thing flutters, tumbles or falls steadily according to its I* and
its Reynolds number, and gives the boundaries only as a plot. Each leaf is born already falling at
`fall`, the engine's own choice (it starts at its terminal speed), and drifts with the world's wind
with the lag `τ = fall / g`.

| Argument | Unit | Nature | Default (source) | Range (`range_from`) | `means` |
|---|---|---|---|---|---|
| `rate` | /s | look | 3 (own, unwritten) | 0.2 .. 30 (own, unwritten) | |
| `area` | m | look | 10 (own, unwritten) | 1 .. 50 (own, unwritten) | |
| `fall` | m/s | physical | 3.0 (`Filed { J19, J19-4, "Card plate" }`, as the gust's) | 0.1 .. 20 (own, unwritten) | `Calculated`: a leaf's terminal speed, J19-4's `v_t` |
| `height` | m | physical | 6 (`Own("the engine's own choice of a crown's height: a tall bush to a small tree")`) | 1 .. 30 (`Own("the engine's own: a low bush's crown to a tall tree's")`) | `Unsourced`: the height of the crown above the ground, how far a leaf falls. No filed source gives it, so `leaves` joins the unsourced list (review 3, finding 2; the lead's decision) |

Its colour roles: `leaf` and `leaf_other`. The common arguments are `args_of`'s, with `duration` (a
loop's). `area`, `rate` and `height` are not scaled by `size`. **Its rows:** the unsourced list:
`("leaves", &["height: means"])`; the `OWN_UNWRITTEN` list: `("leaves", &["rate: source
range_from", "area: source range_from", "fall: range_from"])` (`height`'s two sources are written).

**Where the leaves are born, and where they end** (review 3, finding 2; the lead's decision). In a
box `area` across, `area` deep and `leaves.leaf.spawn_depth` (1 m) high, **centred where the effect
stands, which is the crown, `height` above the ground**: a game places `leaves` where leaves let go,
a crown or an eave, as it places `smoke` at a chimney's top, and gives `height` as the distance down
to the ground. This needs no offset, so `leaves` does not wait for deferral (d). Each leaf lives as
long as it takes to fall `height`, at most `MAX_LIFETIME`:

    L_l = min(height / fall, 10 s)

2 s at the defaults; 0.05 s at `fall` 20, `height` 1; 1.5 s at `fall` 20, `height` 30; 10 s wherever
`fall` is under `height / 10`. **There the 10 s cuts the drop short**: a leaf falls `fall × 10 s`
and dies in the air (1 m at `fall` 0.1, 5 m at `fall` 0.5 with `height` 6), which the measure
`drop_drawn` says in its `outside`. **Where it does not act, a leaf ends at the ground** (review 4,
finding 6; the lead's decision): every leaf lives exactly `L_l` (`lifetime` `[1, 1] × L_l`), so a
leaf born in the spawn layer falls exactly `height` and ends within half the layer's depth (0.5 m)
of the ground: above it when born in the layer's upper half, below it, where the depth test hides
it, when born in its lower half. It fades over the last fifth of its fall (its alpha's key at 0.8).
Round 4's `[0.8, 1] × L_l` ended a leaf up to `0.2 × height` + 0.5 m above the ground, fading out
in the air (1.70 m at the defaults, 6.50 m at `height` 30; `ventus5-oldleaf.out`). No `collide`
(the lead, 2026-12-11, on finding 9).

| Emitter | Spawn | Rate | Lifetime | Motion | Size, `size_random` | Alpha over life | Rotation, spin | Texture, blend, lit, `soft` | Colour role |
|---|---|---|---|---|---|---|---|---|---|
| `leaf` | the box | `rate / 2` | `[1, 1] × L_l` | `direction` `leaves.leaf.direction` (straight down), `speed` [`fall`, `fall`], `spread_deg` 0, `gravity` 0, `drag` 0; `wind` 1 with `wind_lag` `fall / ventus.law.g` (W2); no `collide` | 0.07 m, `[0.7, 1.3]` | 0 at 0, 1 from 0.05 to 0.8, 0 at 1 | `[0, 360]` deg, `[−180, 180]` deg/s | `leaf` (E5), alpha, lit, `soft` 0 | `leaf`, `#a87a2e` |
| `leaf_other` | the box | `rate / 2` | as `leaf` | as `leaf` | as `leaf` | as `leaf` | as `leaf` | as `leaf` | `leaf_other`, `#7e8c34` |

| Constant | Value | Unit | Source |
|---|---|---|---|
| `leaves.leaf.spawn_depth` | 1 | m | own, by eye: a crown's lower layer |
| `leaves.leaf.direction` | 0, −1, 0 | ratio (a unit vector) | own: straight down, as `wind_gust.debris.direction` (a placeholder bound to a constant, guard B unchanged) |
| `leaves.leaf.lifetime` | 1, 1 | ratio of `L_l` | own: every leaf lives the time to fall `height`, so it ends at the ground; the spread of where leaves let go is the spawn layer's depth (`spawn_depth`), not a spread of lives |
| `leaves.leaf.size` | 0.07 | m | own, by eye: a leaf of 5 to 9 cm, 6.8 px at 8 m |
| `leaves.leaf.size_random` | 0.7, 1.3 | ratio | own, by eye |
| `leaves.leaf.alpha` | 1; keys 0.05, 0.8 | ratio; share of life | own: opaque leaves, faded in and out so that none appears or vanishes in one frame |
| `leaves.leaf.spin_deg` | −180, 180 | deg/s | own, by eye: the flutter and tumble J19-3 names, with no rate filed; a leaf falls straight (`spread_deg` 0), so that `fall_time` is exact, and its turning is drawn by its spin. `rotation_deg` `[0, 360]` is guard B's "any angle" |
| `leaves.leaf.texture` | `leaf` | name | own: E5's leaf, drawn by a function (effectus decisions: no image a person drew) |
| `leaves.leaf_other.*` | as `leaves.leaf.*` | | the same emitter with the other colour |
| role `leaf` | `#a87a2e` | colour | own, by eye: a dry ochre leaf |
| role `leaf_other` | `#7e8c34` | colour | own, by eye: an olive leaf, so that the default fall is mixed |

**Recolouring a fall of leaves.** Half the leaves take `leaf` and half `leaf_other`: autumn red and
yellow is `leaf` `#b0412a` and `leaf_other` `#d9a62e`; one colour is both roles the same. The two
defaults differ from each other and from every other colour the entry draws, as `edit::recolour`
needs (it changes every colour written exactly as the default).

| Measure | Unit; kind | Given | Drawn | At the defaults | Source |
|---|---|---|---|---|---|
| `lag_s` | s; `Num` | `fall / ventus.law.g` | = given | 0.306 | calc: J19-4 |
| `drop_drawn` | m; `Num` | `height` | `fall × L_l`; `outside`, where the 10 s acts (`height / fall` over 10 s): "a leaf lives at most 10 s (MAX_LIFETIME): it falls Y m of the X m given and dies in the air" | 6 | own: the life's rule |
| `drift(a)` | `At`: `a` in s, the value in m | `u (a − τ (1 − e^(−a/τ)))` in the strength-1 wind, `u` = `WIND_M_PER_S`. It is linear in `u`, so at strength `s` it is `s` times these. Points `a` = 1, 2, 4, 8 s (own: a leaf's first seconds of drift). `outside`, where a point is past the drawn life (`a` over `L_l`): "points past L_l s are never drawn: a leaf lives L_l s", naming them | = given | 2.823, 6.778, 14.776, 30.776; `outside` names 4 and 8 s (past 2 s) | calc: J19-4 |
| `fall_time(h)` | `At`: `h` in m, the value in s | `h / fall`; points `h` = 1, 2, 5, 10 m (own: a bush to a tall tree). `outside`, where a point's time is past the drawn life (`h / fall` over `L_l`): "points past L_l s are never drawn: a leaf lives L_l s", naming them | = given | 0.333, 0.667, 1.667, 3.333; `outside` names 10 m (3.333 s, past 2 s) | calc: J19-4 |
| `count_drawn` | count; `Num` | `2 N`, with `N = (rate / 2) × min(D, L_l)` a colour (`D` the `duration` argument, none when not given) | at `size` `s` over 1, `2 × max(N / s, min(N, 1))`; `outside` past `size` 1, and the gap at every `size` where its bound is over 1 s, as under "What `size` scales" | 6; 2 at `size` 10 | own: the count rule |

**`whirlwind`** (dust_devil, vortex; a loop). Its dust orbits as tracers (E3's `orbit_deg`). No dust
devil's size or speed is filed, so its three physical arguments are on the unsourced list. The first
table gave it a sound and the `wind_zone` behaviour (`P S`, `wind_zone` (swirl)): both are deferred to
stage 9 ("Deferred").

| Argument | Unit | Nature | Default (source) | Range (`range_from`) | `means` |
|---|---|---|---|---|---|
| `radius` | m | physical | 1.5 (own, unwritten) | 0.3 .. 10 (own, unwritten) | `Unsourced`: the radius of the dust's orbit, the rim |
| `height` | m | physical | 5 (own, unwritten) | 1 .. 30 (own, unwritten) | `Unsourced`: the height of the column |
| `turn` | hz | physical | 0.8 (own, unwritten) | 0.1 .. 3 (own, unwritten) | `Unsourced`: turns a second at the rim |

Its colour role: `dust`. The common arguments are `args_of`'s, with `duration`. The radius, the height
and the turn are the same at every `size`. **Its rows:** the unsourced list: `("whirlwind",
&["radius: means", "height: means", "turn: means"])`; the `OWN_UNWRITTEN` list: `("whirlwind",
&["radius: source range_from", "height: source range_from", "turn: source range_from"])`.

**The rim, a hold** (the lead's decision 1 on finding 5, written on the arguments as given by the
lead's answer (c); finding 10). **It compares first and computes second:**

    if 2.0 * PI * radius * turn > whirlwind.law.rim_most   (compared in f64, multiplied in this order)
        turn_used = whirlwind.law.rim_most / (2.0 * PI * radius)
    else
        turn_used = turn                                      (bit for bit)

and the dust's `orbit_deg` is `360 × turn_used`, at most 1,080 deg/s, inside `orbit_deg`'s ±3,600
(`effect.rs:775`). **The product's order is part of the rule:** `2.0 * PI * radius * turn`, left to
right (as `std::f64::consts::TAU * radius * turn` gives the same); `2.0 * PI * (radius * turn)` rounds
differently. **The named pair** (review 3, finding 3): `radius` 1.76 and `turn` 2.94798360499760737
(`f64` bits `0x400795786da4df0a`). There the product is exactly 32.6 (32.60000000000000142, the `f64`
of 32.6), so the turn is not held and `turn_used` is that turn bit for bit, while
`32.6 / (2.0 * PI * 1.76)` is 2.94798360499760692, below it. Written with `≥`, the hold would act and
use 2.94798360499760692; written as `min(turn, 32.6 / (2.0 * PI * radius))` it would return the
lesser, 2.94798360499760692 too. In the other order, `2.0 * PI * (1.76 × turn)` is
32.60000000000000853, over 32.6, and the hold would act (`ventus4.out`). **Why this pair and not
round 3's** (`radius` 1.74): `min` differs from the rule only where the quotient is below the turn,
since it returns the lesser of the two, and at 1.74 the quotient (2.98186847402056809) is above it, so
`min` returned the turn and passed the test. Over a 0.01 m grid of radii with each quotient's four
`f64` neighbours either side, 1,335 pairs give exactly 32.6; `≥` uses another turn at 364 of them and
`min` at 178 (`C:/lv/lanes/rev-ventus/3/calc/rim.out`).

- **What it keeps:** `radius`. The radius is where the whirlwind stands and what it covers: its
  footprint on the ground, the box a wind zone (stage 9) would push in, and what a game places it to
  reach. The turn is only how fast its dust is drawn going round. At the limit, a slower turn is the
  same whirlwind at the fastest rim the table allows.
- **When it acts:** only when `2π × radius × turn` is strictly greater than 32.6 m/s, in `f64`: where
  `radius × turn` is over 5.188 m/s, at every `size`. At the defaults the rim is 7.54 m/s and nothing
  is held.

**Its emitter.** One, `dust`: born on the ground disc and rising up the column while it turns.

| Emitter | Spawn | Rate | Lifetime | Motion | Size, `size_random` | Alpha over life | Rotation, spin | Texture, blend, lit, `soft` | Colour role |
|---|---|---|---|---|---|---|---|---|---|
| `dust` | `Shape::Disc { radius }`, on the ground where the effect stands | 40 /s | `[0.75, 1] × 2.5 s` | `direction` +Y, `speed` [`height / 2.5`, `height / 2.5`] (0.4 .. 12 m/s), `spread_deg` 0, `gravity` 0, `drag` 0; `orbit_deg` [`360 × turn_used`, `360 × turn_used`]; `wind` 0 | `0.3 × min(radius, height)`, `[0.6, 1.4]` | 0 at 0, 0.35 from 0.15 to 0.7, 0 at 1 | `[0, 360]` deg, `[−90, 90]` deg/s | `dust`, alpha, lit, `soft` 0.3 m | `dust`, `#b39c7a` |

**The dust's size reads the height too** (review 3, finding 10; the lead's decision): a puff is
`0.3 × min(radius, height)`, so that a squat column is not drawn in puffs taller than itself. At
`radius` 10, `height` 1 it is 0.3 m (round 3: 3 m in a column 1 m tall); at the defaults (1.5 m, 5 m)
it is 0.45 m as before. **Its `soft`** (finding 9; the lead's decision, by eye): 0.3 m, so that the
puffs, born with their centres on the ground disc, fade into it and are not cut with a hard edge;
every lit dust or smoke emitter of the library sets one (`smoke.rs:101`, `:145`; `explosion.rs:131`,
`:136`; `legacy.rs:195`). Labelled the engine's own until a picture round.

| Constant | Value | Unit | Source |
|---|---|---|---|
| `whirlwind.law.rim_most` | 32.6 | m/s | own: the top of force 11, the last force with an upper bound (G1 section 6; after W0, G1-6); force 12, Hurricane, is "32.7 and over" (G1's row 12, line 134), with no top to take |
| `whirlwind.dust.rate` | 40 | /s | own, by eye: 100 puffs alive fill a column at alpha 0.35 |
| `whirlwind.dust.lifetime` | 1.875, 2.5 | s | own, by eye: a puff rises the column in a few seconds; the rise is `height` over the longest life, so the longest-lived reach the top |
| `whirlwind.dust.size` | 0.3 | ratio of `min(radius, height)` | own, by eye: the same column at every radius (0.45 m puffs at the default), and no puff taller than a squat column; at most 3 m, 30 m at `size` 10, inside `MAX_SIZE` 50 |
| `whirlwind.dust.size_random` | 0.6, 1.4 | ratio | own, by eye |
| `whirlwind.dust.alpha` | 0.35; keys 0.15, 0.7 | ratio; share of life | own, by eye: thin dust, faded in at the ground and out near the top |
| `whirlwind.dust.spin_deg` | −90, 90 | deg/s | own, by eye. `rotation_deg` `[0, 360]` is guard B's "any angle" |
| `whirlwind.dust.soft` | 0.3 | m | own, by eye (the lead, 2026-12-11), until a picture round: puffs born on the ground fade into it |
| `whirlwind.dust.texture` | `dust` | name | own: Scintilla's built-in dust |
| role `dust` | `#b39c7a` | colour | own, by eye: dry sandy dust; snow is white, ash grey |

| Measure | Unit; kind | Given | Drawn | At the defaults | Source |
|---|---|---|---|---|---|
| `rim_speed` | m/s; `Num` | `2π × radius × turn` | `2π × radius × turn_used`; `outside`, when the hold acts: "held: turn X hz given, Y hz used" | 7.54 | own: the orbit's geometry |
| `beaufort` | count; `Num` | at the rim given | at the rim drawn | 4 (5.5 .. 7.9) | unsourced until W0 is built; then calc: G1-6 |
| `pressure` | Pa; `Num` | at the rim given | at the rim drawn | 34.8 | calc: J23-1 |
| `count_drawn` | count; `Num` | `N = 40 × min(D, 2.5)` (`D` the `duration` argument, none when not given: 100) | at `size` `s` over 1, `max(N / s, min(N, 1))`; `outside` past `size` 1 as under "What `size` scales" (its gap is never over 1 s, so it adds none) | 100; 10 at `size` 10 | own: the count rule |

### At every corner

Each relation's argument box, corner by corner, before and after its hold (`ventus2.out`, checked
again in `ventus3.out`: every corner of each entry's physical arguments, with the look arguments that
set an extent at their ends, at `size` 0.1, 1 and 10). **`size` enters no relation**: every figure
below is the same at the three sizes. No corner is refused.

| Relation | Corners | Before (round 1, at `size` 1) | After |
|---|---|---|---|
| `gust_time` (`speed` 0.5, 32.6; `length` 1, 50) | 4, the same at each `size` | the time from the arguments 0.0613 .. 200 s; 2 of the 4 corners refused | `T` 0.500 .. 10.000 s, held at 2 of the 4: (32.6 m/s, 1 m) from 0.0613 s to 0.5 s, running 8.150 m; (0.5 m/s, 50 m) from 200 s to 10 s, running 2.500 m. Not held: (0.5 m/s, 1 m) 4.000 s, run 1 m; (32.6 m/s, 50 m) 3.067 s, run 50 m |
| the rim (`radius` 0.3, 10; `turn` 0.1, 3) | 4, the same at each `size` | 0.1885 .. 188.5 m/s; 1 of the 4 corners refused | 0.1885 .. 32.600 m/s, held at 1 of the 4: (10 m, 3 hz) at 0.5188 hz, 186.8 deg/s. Not held: (0.3 m, 0.1 hz) 0.1885 m/s; (0.3 m, 3 hz) 5.655 m/s; (10 m, 0.1 hz) 6.283 m/s. The least `turn_used` is 0.1 hz, the argument's own least |

**The cost at every corner** (findings 2 and 3; the lead's decision). By `Cost::of`'s own rule: the
framing view stands `max(8, 2.5 × reach)` m away (`compose.rs:803-806`), where the reach is the
largest `Emitter::reach` (`effect.rs:1011-1021`: spawn extent, travel, half the largest particle's
diagonal with the budget's 1.5, and the streak); the fill is each emitter's `fill_area` (alive ×
the mean over life of size² × alpha × the random size's mean square, `effect.rs:1039-1092`), at
96.50 px a metre at 8 m (`particle_px`, 50°, 720 px), over the 1280 × 720 screen: one screen at 8 m is
98.96 m² of particle area. `holds` (`tests.rs:154`) asks of every corner a framed fill of at most 1
screen and a peak of at most 1,500 (`Limits::default`, `check.rs:31-44`). For the gust, the reach is
what deferral (d) must give it (below): the offset's length plus the box's half diagonal, plus the
run, plus the debris' fall, plus the streak. Computed in `ventus4.rs` (round 4: the count divided by
`size`, the look edit after `edit::duration`, `leaves`' `height`, the dust's size by
`min(radius, height)`) at every corner of every entry's numeric arguments, `size` 0.1, 1 and 10, with
`debris` on and off for the gust and `duration` none, 0.1 s and 3,600 s for the loops: 192
compositions of `wind_gust`, 144 of `leaves` and 72 of `whirlwind`, each at `intensity` 0 and 4 in
the tests (384, 288 and 144). `intensity` enters no term of the cost (it sets `emissive`, which
`fill_area` and `peak` do not read): each figure is the same at its two ends, so the script runs one.
**Every corner holds**, and every emitter stays inside Scintilla's limits (size 50 m, `stretch` 1 s,
lifetime 10 s, rate 2,000 /s, speed 100 m/s, orbit 3,600 deg/s). Round 5's two changes, the debris'
kill at the base and the leaves' lives `[1, 1] × L_l`, move no figure below: the fill and the peak
read `lifetime[1]` alone (`effect.rs:1078-1106`) and nothing of the cost reads `collide`
(`ventus5.out` prints every figure of the table as `ventus4.out` did).

| Entry | Worst framed fill (screens) | Its corner | Worst peak | Its corner | At the defaults: peak; fill at 8 m; framed fill |
|---|---|---|---|---|---|
| `wind_gust` | 0.00886 | `speed` 0.5, `length` 1, `width` 0.5, `streaks` 200, `fall` 0.1, `debris` on, `size` 10: the view at 8 m, 10 streaks and 1 bit of debris alive at most (100 and 7.5 given), each ten times the size | 112 | `streaks` 200 (100 alive) and the debris' 12 born over 4 s, all alive (`length` 1, `width` 50, `fall` 0.1, `speed` 0.5, `size` 1 or under) | 19; 0.00019; 0.000008 |
| `leaves` | 0.1339 | `rate` 30, `area` 1, `fall` 0.1, any `height` (the 10 s life holds the drop to 1 m), `size` 10, no `duration`: 30 leaves of ten times the size alive in a 1 m box seen from 8 m | 300 | `rate` 30 at `fall` 0.1 (10 s lives), `size` 1 or under | 6; 0.00027; 0.000016 |
| `whirlwind` | 0.0372 | `radius` 10, `height` 30, any `turn`, `size` 10, no `duration`: 10 puffs of 30 m in a column 84.5 m in reach, seen from 211.4 m | 100 | every corner at `size` 1 or under without a short `duration` | 100; 0.0585; 0.0117 |

**What was changed to make every corner hold.** With the emitters as tabled and `size` scaling only
the particles, one corner would not hold without the count rule, `leaves` at `size` 10 (`rate` 30,
`area` 1, `fall` 0.1) at 1.339 screens, and the whirlwind's (10 m, 30 m, `size` 10) would hold at
0.372 (`ventus4-nocut.out`; 0.863 in round 3, before the dust's size read the height). With the
count divided by `size`, the worst at `size` 10 is 0.134 for `leaves` (ten times its 0.0134 at
`size` 1: the count falls by `size` and each leaf's area grows by its square), 0.037 for the
whirlwind and 0.0089 for the gust (`ventus4.out`; the review's own figures, `rv3.out`, are the same
for `leaves` and the gust, 0.134 and 0.0089). Round 3's cut by the square gave 0.0134, 0.0037 and
0.0029 and left one or two particles. Two constants were chosen against the cost and say so: the
streaks' lifetime (half the gust at most, so that 100 are alive at `streaks` 200) and the dust's size
as a share of the lesser of radius and height (so that a narrow or squat column is not a wall of
large puffs). Nothing else needed changing; the fill is far under the cap at every corner because
these entries' particles are small against what they span. **Counted by `Cost::of`'s rule, a
streak's quad is `size²`** (`quad_area`, `effect.rs:827-829`), not its stretched length: counted
stretched (width × (width + `stretch` × speed)), the gust's worst is 0.0122 screens (`ventus4.out`),
still far under. That the fill rule leaves the stretch out is Scintilla's (noted here, not changed).

**The largest extent and speed of each entry, at every corner, against `MAX_EXTENT` 100 and
`MAX_SPEED` 100** (`effect.rs:30`, `:19`). `MAX_EXTENT` bounds a spawn shape's sizes; nothing holds a
reach to it. Each is inside its limit with nothing held by `froude`'s "held at".

| Entry | Spawn extent | Farthest a particle gets from the origin | Largest speed |
|---|---|---|---|
| `wind_gust` | the box's sizes at most 50 m (`length`, `width`) and 25 m (`width / 2`); its offset at most 12.5 m | **along `direction`, a bound: half the box's length plus the run**, 75 m at (32.6 m/s, 50 m); 27.5 m at (0.5 m/s, 50 m, held), 8.65 m at (32.6 m/s, 1 m, held), 1.5 m at (0.5 m/s, 1 m). Were the box to start at the origin it would be 100 m. **No streak reaches it** (review 3, finding 7): a streak lives at most `T / 2`, and the farthest the profile carries anything in `T / 2` is over `[T/4, 3T/4]`, `(1/4 + 1/(2π)) × speed × T`, 0.818 of the run, so a streak born at the downwind end gets at most 65.9 m at (32.6 m/s, 50 m) (27.05, 7.17 and 1.32 m at the other three). The bound is approached only by a bit of debris born at the start that lives the whole gust (where `h / fall` is at least `T`), short of it by its lag (`ventus4.out`). `Cost::of`'s reach, a bound in every direction with the particles' half size and the streak, is at most 125.7 m (`size` 10, (32.6, 50, 50), `fall` 20), which frames the view at 314 m | 32.6 m/s, the peak; the debris' `fall` at most 20 m/s. A streak's drawn length is at most 32.6 × 0.05 × 10 = 16.3 m at `size` 10, its `stretch` 0.5 s inside its 1 s |
| `leaves` | the box: `area` at most 50 m across, 1 m high | the box's half diagonal (35.36 m) plus the drop drawn, `fall × L_l = min(height, 10 s × fall)`, at most 30 m; the world's wind carries them further, a number of `eval` (its drift bound, `eval.rs:1185-1189`), not of the entry. `Cost::of`'s reach is at most 66.3 m (`area` 50, `fall` 20, `height` 30, `size` 10), which frames the view at 165.8 m | 20 m/s, `fall` at its top (the world's wind they ride is at most 16 m/s × 1.4 = 22.4 m/s under its envelope, `eval`'s) |
| `whirlwind` | the disc: `radius` at most 10 m | the rim plus the column: 10 m out and 30 m up; `Cost::of`'s reach at most 84.5 m (`radius` 10, `height` 30, `size` 10, with the half size of a 30 m puff) | 32.6 m/s at the rim, by the rim's hold; the rise at most 12 m/s |

### What `intensity` does, and nothing in wind flashes by design

**`intensity`** (finding 15). `edit::intensity` (`edit.rs:180-186`) sets every emitter's `emissive`
to `k` (from its absent default 1): the colour's HDR multiplier. On these entries, whose emitters are
all lit and have no glow of their own, it scales how bright the streaks, debris, leaves and dust are
drawn: at 0 they are drawn black, at 4 four times as bright as at 1. It changes no count, size or
fill, so the cost is the same at its two ends ("The cost at every corner"). The entries have no light
for it to reach.

**Nothing in wind flashes by design**, and this text promises no more than what holds it. No wind
entry has a light, and none is `flashes_by_design` (L2). The flash rule still reads them: `flash.rs`'s
model counts darkening (area × alpha × (1 − luminance), the alpha-blended share over a bright
background) as well as brightening, so leaves and debris crossing a bright sky are within its reach,
and so is `intensity` 4. **What holds them is:** the parse-time rule (`Effect::parse` refuses
`photosensitive`, `effect.rs:446-462`) at every corner of the arguments, `intensity`'s ends and `size`
0.1 and 10 included, through the whole-table tests (`every_entry_holds_at_its_defaults_and_every_corner`
and `every_entry_holds_inside_its_box`, which also assert `flash_hz` at most 3); and the measured check
at the defaults over eight seeds (`every_entry_passes_the_measured_check_at_its_defaults`) and at every
corner, passed or refused by name (`every_entry_passes_the_measured_check_or_is_refused_at_every_corner`).
A corner that flashes is calmed in the entry's own formula, or its range is narrowed (effectus
decisions, 2026-11-28). This text computes no flash figure: those are the tests'.

### The words an agent reads

Review 3, finding 12. Each entry's one line (`Entry.about`, at most 200 bytes, `tests.rs:281`) and
each own argument's `about`, written for an agent that knows nothing else: what the number does to
what is drawn. The coder writes them as here; the common arguments keep `args_of`'s words (`size`
takes `SIZE_LOOK`'s, "What `size` scales").

- **`wind_gust`** (199 bytes; 180 before round 5 added "(stand it upright)", review 4, finding 5:
  the debris' plane is level through the origin, the box's base only when the effect is upright):
  "Air that rises to a peak and dies away along a box on the ground (stand it upright), drawn as
  pale streaks and blown debris; with few streaks, or past size 1, it can show nothing for a second
  or more".
  - `speed`: "the air's speed at the gust's peak, m/s: how fast streaks and debris are carried; at
    most 32.6, the top of Beaufort force 11".
  - `direction`: as under its arguments ("where the air goes: ...").
  - `length`: "how far the air runs, m: the box is this long along direction, and a bit carried by the
    whole gust moves this far".
  - `width`: "the box's width across direction, m; it is half as high, with its base on the ground".
  - `streaks`: "how many streaks the whole gust draws; about half are alive at its peak".
  - `debris`: "whether bits of debris tumble in the gust".
  - `fall`: "how fast the debris falls, m/s; it also sets how far behind the air it lags".
- **`leaves`** (180 bytes): "Leaves let go from a crown and fall, turning, drifting with the world's
  wind; stand it at the crown, height above the ground; at a low rate or past size 2 none may show
  for seconds".
  - `rate`: "leaves let go a second (half in each colour)".
  - `area`: "the width and depth of the crown they let go from, m".
  - `fall`: "how fast a leaf falls, m/s; slower leaves drift further and live longer, at most 10 s".
  - `height`: "how far the leaves fall; stand the effect at the crown, this far above the ground"
    (the lead's words).
- **`whirlwind`** (128 bytes): "A column of dust turning about the vertical, born on a ground disc and
  rising to its height; its rim is held to at most 32.6 m/s".
  - `radius`: "the radius of the turning column, m; the puffs are 0.3 of the lesser of radius and
    height".
  - `height`: "how high the dust rises, m".
  - `turn`: "turns a second at the rim, hz; held so that the rim moves at most 32.6 m/s".

### Deferred, to a text of its own, or to a stage

- **(d) "A gust's motion"** (the lead, 2026-12-11, on round 1's (d); finding 4): a Scintilla change,
  written as a text item of its own and not designed here. **What it must give:**
  1. an emitter whose particles are moved by a profile in the effect's own time, so that the gust's
     streaks move `x(t) − x(t₀)` from their birth (the closed form under "Its profile"), and its
     debris moves across in the gust's air with the lag of `fall`, which is the linear lag of W2 taken
     over `u(t)` in place of the world's wind. **The profile's velocity is the particle's velocity
     for its stretch** (review 3, finding 6): Scintilla draws a streak as a quad stretched along the
     particle's velocity times `stretch` (`eval.rs:942`), and a streak's Scintilla `speed` is 0, so a
     profile that only moved the particle would draw 0.04 m squares and `streak_m` would report a
     length that is not drawn. The velocity `eval` stretches by is therefore the profile's `u(t)`
     along the box's +Z (with the debris' lagged velocity for the debris), added to what the
     emitter's own motion gives;
  2. **an emitter's yaw and offset**: a spawn box turned about the emitter's +Y by a yaw in degrees
     (the engine's yaw, `(sin θ, 0, cos θ)`) and moved by an offset in metres, so that a box can be
     centred where the effect stands, raised by `h / 2` and turned to `direction`, and the
     profile's motion turned with it. No field of Scintilla's emitter does either today
     (`effect.rs:320-384`: speed, gravity, drag, noise, orbit, the world's wind; `Shape::Box` is
     axis-aligned and centred on the emitter, `effect.rs:49-50`);
  3. **a reach that frames it**: `Emitter::reach` (`effect.rs:1011-1021`) counts the offset's length
     plus the shape's extent, a profile's run (`speed × T / 2`) in the travel, and **the streak
     term `stretch × speed`**, the profile's peak velocity, which `travel_and_streak`
     (`effect.rs:1026-1037`) takes today from `speed[1]` and gravity alone (0 for a streak moved by
     a profile). Its readers are the culling bounds, `eval::bounds` (`eval.rs:1184`, through
     `Effect::reach`) and `pictura`'s screen box (`emitter_rect`, `pictura.rs:1168`), as well as
     `Cost::of`'s framing view ("The cost at every corner"): a reach short of the drawn streaks
     would cull a gust that is on screen.

  **What waits for it:** `wind_gust` whole (W5a). Its numbers, holds and measures could be tested
  without the drawn motion only if an entry could stand in the table undrawn, and the schema gives no
  such entry: every entry's `make` composes an effect, and the whole-table tests compose every entry
  at every corner (the one entry that is answered and not composed, a `flashes_by_design` one, is
  refused for the flash governor, which a gust is not). So W5a waits whole, and what the three entries
  share is built with W5b-1, which does not wait for it.
- **Stage 9, the wind's behaviours** (finding 5). The first table (lines 198-199) gave `wind_gust` the
  `push` behaviour (a gust pushing bodies) and `whirlwind` the `wind_zone` behaviour (a swirl) and a
  sound (`P S`). None is in W5a, W5b-1 or W5b-2: a behaviour's numbers and its push are stage 9's text, and so
  is the whirlwind's sound (a sound of a wind that does not pass, unlike the gust's of W6). Stage 9
  brings with them: `compose.rs:527` skipping the scaling of metres arguments by `size` for an entry
  with `look_size()` (`length`, `width`, `radius` and `height` reach the behaviour as given), with its
  test; Elementa's lean in a gust's wind zone, read from `specula_elementa::sim::K_WIND` ("Nothing in
  wind reads an Elementa constant"); and `Parts.behaviour` and `Parts.sound` set on these entries.
  Until then their `parts` are `P` alone, and `catalogue` says so.
- **W6, the gust's sound**: a rush that rises and falls with `u(t)`, owed a text of its own, as
  thunder is. It says what `size` does to the recipe (`compose.rs:519`).

### The build list

One coder an item. "Before the merge" means coded on this branch before the effects lane is merged
with the working line. `specula-effectus` does not exist on the working line, so an item that
touches only that crate adds no conflict. Scintilla's `effect.rs` and `eval.rs` carry the effects
lane's open review findings, so items that touch them wait. Round 1's W2b (`froude` scaling
`wind_lag`) is dropped: no wind entry goes through `froude` now. W5b-1 is built before W5b-2 and W5a,
and W5b-2 before W5a (review 4, finding 9).

**What each item waits for**, one line an item, in the order they are built:

- **W0:** nothing.
- **W1a:** nothing.
- **W1b:** W1a; the effects lane's review findings closed (`effect.rs`).
- **W1c:** W1a; `m6-elementa-engine` merged (its line is on that branch only).
- **W2:** the effects lane's review findings closed (`effect.rs`, `eval.rs`); after W1b when both are
  open at once (both touch `effect.rs`: W1b its `WIND_M_PER_S`, W2 the emitter's `wind_lag`).
- **W5b-1** (review 3, finding 11; the lead's decision: W5b is split): of the schema's items A to D,
  `Constant` and `Entry.constants`, measures on an entry, `MeasureValue::Num`, `Owed`,
  `Default::Auto` and guard B, none of which is built on the joined branch yet (review 4, Q4: `Arg`'s
  fields `nature`, `means`, `source` and `range_from` are built); L1's `MeasureValue::At` (with
  `param_unit`; built, `table.rs:280-288`); W0 (`beaufort`'s source; built). It needs none of W2, E5
  or deferral (d): the size machinery and the whirlwind need none of them.
- **W5b-2:** W5b-1; **W2** (the leaves' `wind_lag`: no fallback; finding 12 of review 2); E5 (a `leaf`
  texture).
- **W5a:** W5b-1 (the shared measures and constants, the look edit, the units, `count_drawn`);
  W5b-2 (review 4, finding 9: both edit `entries/ventus.rs`, `entries/mod.rs`, the two lists in
  `tests.rs` and the golden-hash pin, so `leaves` is built first); W2,
  whose linear lag deferral (d)'s debris takes over `u(t)`; deferral (d)'s text, reviewed, and its
  Scintilla change built.
- **W6:** a text first.

| Item | Files | Tests, each with a seed that fails it | Before the merge |
|---|---|---|---|
| **W0. The grammar reads a numbered heading** (a build item of the schema's, listed here because wind is the first to need it). **Built (`2001d82f`) and reviewed (`C:/lv/lanes/rev-fxnum/4`): holds after its named fixes (the tests of a numbered section's end and of `### 6.`), made by a finisher and not re-reviewed**, as the row says, but: the numbered heading is read by two new functions of `fontes.rs`, `numbered_at` (public, beside `sections_at`, which is unchanged) and `section_number`; tests 1 to 3 read the real library and are in `src/tests.rs` (`g1s_numbered_heading_6_resolves_as_g1_6`, `f1_6_is_the_heading_6_and_not_6_1`, `i3_5b_stays_no_section`), 4 to 6 in `fontes.rs`; a refusal names the file as every refusal of `resolve` does (`G1-ocean-waves.md has no heading of the section G1-6`, where the row writes "G1 has no heading"). Every heading of the id form in the library and every citation of the table resolves as before W0 (same file, title, verify file and line); what changed, of the tags `<id>-<n>` for `n` 0 to 40 over every file, is 285 tags of 42 files, refused before and numbered sections now (the 43rd file with such headings, I6, has no verify file, so its tags are refused as before). One of those 285 is `C3-9` (C3's `## 9. Sources disagree`), which two faults of `the_declaration_check_refuses_each_fault` (`tests.rs`) cited as a tag of no file; they now cite `Z9-1`, the id of no file, and are refused as before | `specula-effectus/src/fontes.rs`: the function `resolve`, where `sections_at` finds no section of the id, looks for a numbered heading of the file's own id; the struct `Resolved` gains `line: usize` (the section heading's line, from 1) and `numbered: bool` (true when the section was found by its number), every construction of it updated; its tests. One sentence in "Each number's source", 1(a), in the item on the section id, after "though it ends the section before it.", which the coder adds as written here: "**Except a numbered level-2 heading**, which is the one heading not of the id form that is a section: a heading `## <n>. ` whose `<n>` is digits alone (`[0-9]+`) followed by a full stop and a space is the section `<file id>-<n>` of its own file, the file id being the file's own and no other (G1's `## 6. Wave height against wind, and the Beaufort table` is the section `G1-6`), where the file has no heading of the id form for that id; where it has both, the id-form heading is the section. A number that names two numbered headings in one file is refused, naming the lines of both. `Resolved.numbered` says that a section was found by its number. A heading whose number is not followed by a full stop and a space is not of this kind and stays no section, as today: `## 6.1 Volcano slopes by type` (F1), `## 5b. Plastics and everyday objects` (I3) and `## 3.1 File C10` to `## 3.5 to 3.7` (R7-3). An id-form heading, a short one such as R8-C3's `## C3-1.` included, is read as before." | (1) G1's `## 6.` resolves as `G1-6` by `resolve_tag` over the real file, with `line` 114 and `numbered` true (seed: a numbered heading read as no section, as today: refused, "G1 has no heading of the section G1-6"); (2) `F1-6` resolves over the real F1 to `## 6.` at line 147, not `## 6.1` at line 158 (seed: the number read as the heading's leading digits, so that `## 6.1` is also 6: refused, naming lines 147 and 158); (3) `I3-5b` is refused over the real I3, as today (seed: a letter allowed after the number: `## 5b.` at line 148 resolves); (4) in a fixture with both `## X1-6.` and `## 6.`, `X1-6` resolves to the id-form heading's line with `numbered` false (seed: the numbered heading taken first: its line, and `numbered` true); (5) a fixture with `## 6.` twice refuses `X1-6`, naming both lines (seed: the first one taken); (6) in a fixture library holding X1, with `## 6.`, and X2, without it, the tag `X2-6` is refused at the section step ("X2 has no heading of the section X2-6"), and so is the citation file `X1`, section `X2-6` (seed: the number read after the section's last `-` whatever precedes it: the second resolves to X1's `## 6.`) | yes: `specula-effectus` only |
| **W1a. The unit, in one place**. **Built (`a6b6294a`) and reviewed (`C:/lv/lanes/rev-fxnum/4`): holds**, as the row says: `pub const WIND_M_PER_S: f32 = 4.0` (an `f32`, review 3's nit), and a line in `math.rs`'s list of conventions naming it; its test is `math::tests::the_winds_unit_is_4_m_per_s`. Nothing reads it yet (W1b, W1c) | `specula-core/src/math.rs` (`WIND_M_PER_S`, 4.0, its doc naming effectus decision 6 and FOLIAGE.md's "Its unit"; `math.rs` is where the engine's conventions are written, AGENTS rule 6); FOLIAGE.md's "Its unit" names the constant | the constant is 4.0 (seed: 5.0) | yes: one new line in `specula-core` |
| **W1b. Scintilla reads it**. **Built (`05707161`) and reviewed (`C:/lv/lanes/rev-fxnum/4`): holds**, as the row says: `effect.rs`'s `WIND_M_PER_S` is `pub use specula_core::math::WIND_M_PER_S`; its readers are `eval.rs`'s `wind_at` and the tests' `steady` (none outside the crate); its test is `eval::tests::a_strength_of_8_over_the_cores_unit_drifts_at_8_m_per_s` | `specula-scintilla/src/effect.rs:390` (`WIND_M_PER_S` becomes the core's, re-exported under the same path, so that `eval.rs:288`, `:1340` and every reader outside the crate are unchanged); VFX.md's "Wind drift" (`VFX.md:214`) names the constant where it says 4 m/s. The envelope's 0.4 (`eval.rs:287`, `:1187`, `frame.glsl`) is not touched | a `wind` 1 particle in a steady world wind of strength `8.0 / specula_core::math::WIND_M_PER_S`, with `gust` 0, drifts at 8 m/s × its age, to 10⁻⁴ relative; the test takes the strength from the core's constant by that path, never from `crate::effect::WIND_M_PER_S` and never as the literal 2.0 (seed: the core's constant set to 5.0 while `effect.rs` keeps its own literal 4.0: the strength is 1.6 and the drift reads 6.4 m/s) | no: `effect.rs` |
| **W1c. The engine reads it** | `crates/specula/src/elementa.rs:1574` (on `m6-elementa-engine`): `w.strength * WIND_M_PER_S` in place of `* 4.0`, and the comment at `:1570` names the constant | with `world_env.wind` at strength `8.0 / specula_core::math::WIND_M_PER_S` along +X, `sim.wind()` is 8 m/s along +X, to `f32`'s rounding (seed: the literal 4.0 left and the core constant set to 5.0: 6.4 m/s); `specula-elementa` is unchanged by W1 (the item's diff names no file of it) | no: that lane's file, after it merges |
| **W2. The lag in wind drift**. **Built (`6688792b`) and reviewed (`C:/lv/lanes/rev-fxnum/4`): holds after its named fixes (findings 1, 2, 4 and 5), made by a finisher and not re-reviewed**, as the row says: the closed form is `eval::Wind::lagged`, which gives the velocity at the particle's age as well as its drift (a streak's velocity lags with it); its tests are `eval::tests::a_lagged_particle_in_a_steady_wind_drifts_as_the_closed_form`, `a_lagged_drift_through_changes_and_gusts_equals_a_1_ms_integration`, `wind_lag_0_is_bit_for_bit_todays_drift` and `wind_lag_is_held_to_its_limit` | `specula-scintilla/src/effect.rs` (an emitter's `wind_lag`, seconds; 0 is none, as today; at most `effect::MAX_WIND_LAG`, 10 s, a new constant: a chosen bound, which holds `fall` 20's τ, 20 / 9.80665 = 2.0394 s, with room; a longer lag would still change the drift `u (a − τ (1 − e^(−a/τ)))` (at `a` 10 s, 3.679 `u` at τ 10 s and 2.131 `u` at τ 20 s), but only by moving a particle less, at most `u a² / (2τ)` at age `a` (rev-fxnum/4, finding 2); parsed with that limit and written by `to_json`; refused where it does nothing, `invalid_value` at the emitter's `wind_lag` as `stretch` on a flat particle is: with `wind` 0, and on a beam's strokes, rev-fxnum/4's finding 1), `eval.rs` (the linear lag in closed form over `Wind`'s changes and its gust envelope), VFX.md "Wind drift" | a steady wind's drift equals `u (a − τ (1 − e^(−a/τ)))` to 10⁻⁴ (seed: `e^(+a/τ)`); a changing wind's equals a 1 ms step-by-step integration to 10⁻⁵ relative, floor 1 mm (10⁻³ with a floor of 1 m until rev-fxnum/4's finding 5), with a wind of nine changes whose oldest kept holds before its time (finding 4) (seed: the lag applied to the last change only); `wind_lag` 0 is bit for bit today's drift (seed: τ = 0.306 s applied when `wind_lag` is 0: the drift at 1 s is 2.823 m in place of 4 m); `wind_lag` 10 and 2.0394 are accepted and the next `f32` above 10 is refused (seed: the limit set at 2.0 s: 2.0394 refused); a `wind_lag` with `wind` 0, and one on a beam stroke, are refused at `emitters[0].wind_lag`, each with its own words (the same test; seeds: either refusal left out) | no: `effect.rs`, `eval.rs` |
| **W5b-1. The size machinery, the shared measures and `whirlwind`** | `specula-effectus/src/entries/ventus.rs` (new: the shared measures `beaufort`, `at_1m`, `pressure`, `drift` and `count_drawn` as functions the entries share, `count_drawn` in closed form, `fn(&Args)`, per emitter; the shared constants `ventus.law.*`; `whirlwind`, its emitter, constants, role and measures, the rim's hold); `entries/mod.rs`; `edit.rs` (`look_size`, with the count rule by `size`); `compose.rs` (when `entry.look_size()`: `:433-439` skipped, and `edit::look_size` called after `edit::duration`, `:446-450`, before `plane`, `:451-454`); `table.rs` (`Entry.look_size`, `pub(crate)`, with `Entry::look_size()`, false for every other entry; `SIZE_LOOK`, pushed by `args_of`, `:553-586`, for such an entry; `Unit` gains `Pa` (`Pascals`), `kg/m3` (`KilogramsPerCubicMetre`) and `m/s2` (`MetresPerSecondSquared`), in `Unit::ALL` and `Unit::PHYSICAL` after `kA`, and `deg/s` (`DegreesPerSecond`, the spin constants' unit: `Constant` carries `unit: Unit`, the struct under (b), so a `deg/s` value needs it) in `Unit::ALL` after them and **not** in `PHYSICAL`, since no physical argument is in it (the whirlwind's `turn` is `hz`); `ALL` becomes `[Unit; 21]` and `PHYSICAL` `[Unit; 16]` (item B, built after this row was written, added `m/s2`, `deg/s` and `/m` to `ALL` and not to `PHYSICAL`, and its review's fix round `hz·√m` (`HertzRootMetres`, `fire.law.puffing`'s unit) to `ALL` alone, after `/m`: this count, `ALL`'s order and this row's own list of units to add are to be taken again when W5b-1 is built; what else item B left for this row, review rev-fxb/1, finding 9: `constant_faults` in `src/tests/numeri.rs` refuses a constant's name that does not begin with its entry's name, `heat.` alone excepted, so the entry that lists the shared `ventus.law.*` constants adds `ventus.` to that exception with its reason, `m/s2` is in `ALL` and not in `PHYSICAL` until this row puts it there, and the literal guard, test 3 and the doc-table writer read fire, `fire.rs` and `heat.rs` only, and this item widens them to `ventus.rs` and its entries' constants); `Unit::name`'s doc comment, `table.rs:55-56`, lists every unit's name); **the 13 `Entry` literals**, each given `look_size: false` beside its `flashes_by_design: false`: `entries/blood.rs:51`, `entries/explosion.rs:89`, `entries/fire.rs:98`, `entries/legacy.rs:46`, `:59`, `:72`, `:85`, `:98`, `entries/smoke.rs:56`, `:73`, `entries/sparks.rs:39`, `:56` and `src/tests/old_explosion.rs:42` (read at `a42ff61b`, unmoved at `6ac92f46`; `tests.rs:2134` and `:2271` copy fire's entry with `..` and need nothing; lightning's entries take the field when they land); `tests.rs` (the units test, `the_units_print_their_names_and_the_physical_ones_are_1as_list`, `:2023`, and its doc comment, `:2019-2021`, with the four units in `ALL`'s list and the three physical ones in `PHYSICAL`'s, after `kA`; the `UNSOURCED` row for `whirlwind`; the `OWN_UNWRITTEN_OWN` row for `whirlwind`; the golden hash of the table at its defaults, `the_table_at_its_defaults_is_held_by_a_golden_hash`, `:395`, pinned again with the reason "one entry added"); "Each number's source": 1(a)'s list of physical units (line 683), where the coder adds `Pa`, `kg/m3` and `m/s2` after `kA`; 1(i)'s "Units." item (line 1085), where the coder adds "and `Pa` (`Pascals`, a wind's dynamic pressure), `kg/m3` (the air's density) and `m/s2` (gravity), all physical, and `deg/s`, a constant's spin rate, not physical ("Wind, as numbers")"; 1(d)'s sentence as written under "What `size` scales"; the doc table's rows (its ignored test writes them) | (1) every argument, constant, role and measure of `whirlwind` and every `ventus.law.*` constant as data, each tag resolved by D (seed: `beaufort_top`'s tag written `G1-60`: refused); (2) `beaufort` off the 0.1 grid and on its half: 5.44 is 3, 5.45 is 4, 5.46 is 4, 32.64 is 11 and 32.65 is 12 (seed: rounding up, `ceil(u × 10) / 10`: 5.44 gives 4, 32.64 gives 12; at the 25 ends of the intervals the two agree, which is why the test is off them), its source `calc` with the tag `G1-6`; (3) `pressure` at 4, 8 and 16 m/s is 9.8, 39.2 and 156.8 Pa (seed: `air_density` 1.2: 9.6); `at_1m` at 4 m/s is 2.879 (seed: `shear_exponent` 1/6: 2.725); `drift(a)` at `fall` 3 and `a` 1, 2, 4, 8 s is 2.823, 6.778, 14.776, 30.776 m (seed: `τ = v_t² / g`: 1.564 at 1 s); (4) the units: `Pa`, `kg/m3`, `m/s2` and `deg/s` print so, the first three physical and `deg/s` not (seeds: `Pa` left out of `PHYSICAL`; `deg/s` put in it); (5) the rim's hold at its 4 corners at `size` 0.1, 1 and 10: drawn at most 32.6 m/s, the same at each `size`, and equal to `2π × radius × turn` wherever not held (seeds: the hold made on `radius`: the radius moves; the hold written on `radius × size`: at `size` 10 the turn used is 0.0519 hz); (6) at `radius` 1.76, `turn` 2.94798360499760737 (bits `0x400795786da4df0a`) the product `2.0 * PI * radius * turn` is exactly 32.6 and `turn_used` is the turn bit for bit (seeds: `≥`; `min(turn, 32.6 / (2.0 * PI * radius))`; the product as `2.0 * PI * (radius * turn)`, 32.60000000000000853: each gives 2.94798360499760692); (7) `outside` names both turns when held (seed: left out); (8) **the look edit**: at `size` 10 the dust's `size` is 10 times that at 1, its rate is cut by the count rule, and every other number of the composed effect is equal (seed: `froude` applied: the dust's longest life 7.91 s in place of 2.5 s); (9) **the count rule**, `count_drawn` equal to the composed `Effect::peak` at every corner and at the defaults: 100 at `size` 1, 10 at `size` 10 (seeds: the cut left out: 100; divided by `size` squared: 1), 100 at `size` 0.1 (seed: the cut applied below 1: 1,000), and 1 at `size` 10 with `duration` 0.1 (seed: the look edit run before `edit::duration`, as round 3 had it: 0.4); (10) the dust's size at `radius` 10, `height` 1 is 0.3 m (seed: `0.3 × radius`: 3 m), and its `soft` is 0.3 m (as data, test 1); (11) `args_of` gives the entry `SIZE_LOOK`, whose `full` words say "scales the drawn particles only" (seed: `SIZE` pushed for it: the words name Froude scaling); (12) every other entry's `look_size()` is false and its compositions are unchanged (the golden hash, seed: `look_size` true for `fire`); the whole-table tests pick the entry up (no seed of this row fails them through the cut: without it the whirlwind holds at 0.372 screens, so the cut's seeds are test 9's) | no: it waits for the schema's A to D (W0 is built) |
| **W5b-2. `leaves`** | `entries/ventus.rs` (`leaves`, its arguments with `height`, emitters, constants, roles and measures, `drop_drawn` and the `outside` notes of `drift`, `fall_time` and `count_drawn`); `entries/mod.rs`; `tests.rs` (the `UNSOURCED` row and the `OWN_UNWRITTEN_OWN` row for `leaves`; the golden hash again, "one entry added"); the doc table's rows | (1) every argument, constant, role and measure as data, each `Filed` row resolved by D (seed: `"Card plates"`: D refuses); (2) `height` is physical with `means` `Unsourced` and `leaves` on the unsourced list (seed: `leaves` left off the list: `declaration_faults`, `tests.rs:1935-1938`, refuses it); (3) the life: every leaf's `lifetime` in the composed effect is `[L_l, L_l]` (review 4, finding 6; seed: round 4's `[0.8, 1] × L_l`: 1.6 s at the defaults), 2 s at the defaults; 10 s at `fall` 0.5, `height` 5, where `height / fall` is exactly 10 s, with `drop_drawn` 5 m and no `outside` (seed: the cap compared with `≥`: an `outside` appears); 10 s at `fall` 0.5, `height` 6, with `drop_drawn` 5 m and its `outside` naming 5 and 6 m (seeds: `outside` left out; the cap left out: a 12 s life, which Scintilla refuses past `MAX_LIFETIME`); (4) at the defaults `drift`'s `outside` names 4 and 8 s and `fall_time`'s names 10 m (seeds: `drift` compared with `≥`: it also names 2 s; `fall_time`'s `outside` left out); (5) `fall_time(h)` at its four points (seed: `h × fall`); each `At` holds its 4 points with both units (seed: a fifth point given as `size`'s); (6) **the count rule**: `count_drawn` at `size` 10 is 2 at the defaults (seeds: the cut left out: 6; the floor left out: 0.6), at `size` 0.1 is 6 (seed: the cut applied below 1: 60), and at `size` 10 with `duration` 0.1 is 0.3 (seed: the look edit run before `edit::duration`: 0.1); its `outside` at the defaults and `size` 10 names a gap of 2.0 s (seeds: the gap taken as `2 / rate`, the life left out: 4 s; round 4's lifetime `[0.8, 1] × L_l`: 2.4 s), and at `size` 1, `rate` 1, where the cut does not act, it names a gap of 2.0 s (review 4, finding 7; seed: the gap note written only past `size` 1: none appears); (7) `holds` at every corner (seed: the cut left out: `leaves` at `rate` 30, `area` 1, `fall` 0.1, `size` 10 fills 1.339 screens); (8) `lag_s`, `drift` and `fall_time` drawn equal given at `size` 10 (seed: `τ × √size`); (9) no "held at" note in any corner composition (seed: `froude` applied: `area` 50 composed at 500 m, "spawn shape m held at 100"); the whole-table tests pick the entry up | no: it waits for W5b-1, W2 (`effect.rs`, `eval.rs`) and E5 (a Scintilla texture) |
| **W5a. `wind_gust`** | `entries/ventus.rs` (`wind_gust` with its arguments, emitters, constants, roles, measures, the hold and the motion, yaw and offset of deferral (d)); `entries/mod.rs`; `tests.rs` (the `UNSOURCED` row and the `OWN_UNWRITTEN_OWN` row given under its arguments; the golden hash again); the doc table's rows | every argument, constant, role and measure as data (seed: a row's words changed: D refuses); `direction` is physical with `means` `Unsourced` and the entry on the unsourced list (seed: `means` `Own`: `declaration_faults`, `tests.rs:1935-1938`, refuses it); at the 4 corners and at `size` 0.1, 1 and 10, `gust_s` drawn is the clamp, lies in [0.5, 10] s and is the same at each `size` (seeds: no upper hold: 200 s at 0.5 m/s, 50 m; the hold written with √`size` as in round 1: 10 s in place of 4 s at 0.5 m/s, 1 m, `size` 10); not held where the time from the arguments is exactly 0.5 s, at `speed` 8, `length` 2 (seed: `≥`: an `outside` note appears); `outside` names both times when held, and no default holds (seed: `outside` left out); the composed profile's times equal `T` to `f32`'s rounding at `size` 0.1 and 10 (seed: `froude` applied: × √`size`); `run_m` is `length` wherever not held (seed: `T = length / speed`); `direction` 90 moves the streaks along +X and 0 along +Z (seed: `(cos θ, 0, sin θ)`: 90 along +Z); the box: at `direction` 0 every streak is born with \|x\| ≤ `width / 2`, 0 ≤ y ≤ `h` (`width / 2`) and \|z\| ≤ `length / 2` (seed: the offset left out: y down to −`width / 4`), and at 90 its long side lies along X (seed: the yaw applied to the motion and not the box); **(d)'s motion function itself** (review 3, finding 7: no streak lives the whole gust, so a streak cannot be tested there): `x(T) − x(0)` is the run, 50 m at (32.6 m/s, 50 m) (seed: the integral taken as `speed × T`: 100 m), and `x(3T/4) − x(T/4)` is `(1/4 + 1/(2π)) × speed × T`, 40.915 m there, so that a streak born at the downwind end gets at most `length / 2` plus that, 65.9 m (seed: `x(t)` without its sine term, `speed × t / 2`: 25.0 m); a motion born at the downwind end at `t₀` 0 and carried to `T` ends `length / 2 + run` from the origin, the bound 75 m (seed: the box starting at the origin: 100 m); `from_deg` at `direction` 0, 90, 180, 270 is 180, 270, 0, 90 (seed: `direction − 180` with no modulo: −90 at 90); `streak_m` drawn at `size` 10 is 10 times given (seed: left unscaled) and `lag_s` drawn equals given (seed: × √`size`); `count_drawn` in closed form equals the composed `Effect::peak` at every corner, and at the defaults is 19 at `size` 1 and 2.5 at `size` 10 (seeds: the cut left out: 19; divided by `size` squared: 2), and its `outside` at `streaks` 1, `debris` off, `speed` 0.5, `length` 50 names a gap of 10 s, the whole gust (seed: the gap not held to the emitter's `duration`: 17.5 s), and at `streaks` 1, `debris` on, `speed` 0.5, `length` 50, `width` 4, `fall` 3, `size` 1 names 1.67 s, the debris' (review 4, finding 1; seed: the debris' shortest life taken as `lifetime[0]`, 0.5 `L_d`, though the `collide` kills a bit born at the base at once: 1.33 s); with `streaks` 1 and `debris` off the effect composes (seed: the range's least 0 kept: refused, "emits nothing"); no "held at" note in any corner composition (seed: `froude` applied: `length` 50 held at 100 at `size` 10); the whole-table tests (corners, cost, flash) pick the entry up by its being in the table; **added after round 4:** no debris particle's **centre** is below the box's base at any sampled time, at each corner of `width` and `fall`, with the effect placed upright (seed: the `collide` left out: fails at `width` 50, `fall` 20; "Where the debris ends"). It reads the centre, as the kill does (`radius` 0, `eval.rs:891-892`): a quad reaches up to its half diagonal below the base, 0.49 m at `size` 10 (review 4, finding 4); **added in round 5:** the constant `wind_gust.debris.collide_plane`, 0 m, is in the entry's constants and the template binds the `collide`'s `plane` to it (review 4, finding 3; seed: the plane written as the literal 0 in the template: guard B refuses it) | no: after W5b-1, W5b-2, W2 and deferral (d)'s Scintilla change |
| **W6. The gust's sound** (and thunder's, the lightning's) | a text first | | text only |

Every item's batch runs the effects crate's whole-table tests (corners, cost, flash).

### What is left, each with what it waits for

- **Deferral (d), "A gust's motion":** a text of its own (the motion, the yaw and offset, the reach),
  then its Scintilla change. W5a waits for both.
- **Stage 9:** the gust's `push`, the whirlwind's `wind_zone` and sound, the size scaling skipped in
  `compose.rs:527`, and Elementa's lean read from its original ("Deferred").
- **`direction` and the plane variant** (finding 13). The composer's `plane` (`compose.rs:451-454`,
  `edit::plane`, `edit.rs:233-245`) removes soft edges and turns a ground disc into a line along X; it
  never sets Scintilla's emitter `plane` (`effect.rs:379-381`), and its own note says particles still
  move along Z until stage 3 (E7). So with `plane` on, today: a gust's streaks and debris move along
  `(sin θ, 0, cos θ)` exactly as in 3D (at 0 and 180 along ±Z, which a 2D game's camera looking along
  Z sees as no sideways motion; at 90 and 270 across its view); the leaves fall and drift as in 3D;
  the whirlwind's dust is born on a line `2 × radius` long along X (its disc made a line) and orbits
  about Y as in 3D. **Undecided, and stage 3's:** once the composer sets the emitter's `plane` (whose
  2D variant keeps motion in the local XY plane, `eval.rs:1418-1422`), which axis of the plane the
  angle's 0 names, and how a whirlwind turning about local Z in the plane is drawn. W5a's coder asserts
  the 3D convention only and says so in the entry's notes.
- **The gap in `froude`** (`orbit_deg`, and `wind_lag` after W2, not scaled for entries that scale by
  Froude): owed outside this section ("What `size` scales"). Wind does not meet it.
- **A fill rule that counts a streak's length** (`quad_area` counts `size²`): Scintilla's, noted under
  "The cost at every corner"; wind is far under the cap either way.
- **W6:** the gust's sound, a text of its own.

### Questions for the lead, each with the answer I would choose

Numbered as in round 1 (its questions 1 to 4 and 6 were the lightning's).

5. **The wind's height.** *Answered by the lead, 2026-12-11, as proposed:* `strength × WIND_M_PER_S`
   is read as the 10 m wind for the `beaufort` measure only, `at_1m` is reported beside it, and the
   simulation gets no height profile now (under "The wind's height").
7. **The lag: linear or quadratic?** *Answered by the lead, 2026-12-10:* the linear lag. Its reason
   is under "The drift of a thing that falls": it is 1.1 % from quadratic drag with the fall
   included, and it adds over the wind's changes in closed form.
8. **`lean` and the Elementa constants.** With `lean` dropped from the gust (finding 17) no wind entry
   reports a lean, so the Elementa table went with it and `s/m` is no longer a unit wind adds. *The
   answer I would choose:* as written; `lean` returns with stage 9's wind zone, read from
   `specula_elementa::sim::K_WIND` by the path dependency checked under "Nothing in wind reads an
   Elementa constant". If the lead wants a lean reported now (the lean a gust's air would give once
   stage 9 brings it, said so in its `outside`), it is one measure and the dependency in W5b-1.
